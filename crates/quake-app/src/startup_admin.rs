// SPDX-License-Identifier: GPL-2.0-or-later
//! Startup/admin kernel tables.
//! Port of `app/bootstrap/server-administration.ts`
//! (`sourceAdministrationCommandNames`, the `ServerOperatorHost` /
//! `ServerOperatorState` / `SourceAdministrationOptions` shapes,
//! `registerSourceAdministrationCvars`, `sourceServerAdministration`)
//! and the `readStartupCommand` shape in `startup-commands.ts`
//! (argv scanning only; the `+connect`/`set game` guards need
//! the command tokenizer and stay with it).
//!
//! The TS async surface is synchronous here: `ConfigStore` and
//! `endpoint::resolve_address` block, so a master refresh never
//! fails after returning — the TS deferred-failure rethrow has no
//! sync counterpart and the generation guards collapse to a
//! counter kept for the close/invalidation shape.

use quake_contracts::common::CommandDialect;
use quake_core::cvars::{CvarFlag, CvarRegistry, Q2CvarFlag};
use quake_core::numeric::native_atoi;
use quake_core::settings_store::ConfigStore;
use quake_network::endpoint::{address_key, ipv4_address, resolve_address, NetworkAddress};
use quake_network::q2_q3::q2_out_of_band;
use quake_network::services_admin::{
    source_ipv4_filter, IpFilterList, IpFilterMode, Ipv4Filter, RconResult,
};

/// `sourceAdministrationCommandNames` in
/// `app/bootstrap/server-administration.ts`.
pub fn source_administration_command_names(dialect: &str) -> Vec<&'static str> {
    match dialect {
        "q1-netquake" => Vec::new(),
        "q1-quakeworld" => vec![
            "setmaster",
            "heartbeat",
            "addip",
            "removeip",
            "listip",
            "writeip",
        ],
        "q2-classic" | "q2-rerelease" => vec![
            "setmaster",
            "heartbeat",
            "sv",
            "addlrconcmd",
            "dellrconcmd",
            "listlrconcmds",
        ],
        "q3" => vec!["heartbeat", "addip", "removeip", "listip"],
        _ => vec![],
    }
}

/// Rcon password cvar by dialect (`registerSourceAdministrationCvars`).
pub fn rcon_password_cvar(dialect: &str) -> &'static str {
    if dialect == "q3" {
        "rconPassword"
    } else {
        "rcon_password"
    }
}

/// One `+command` batch from `readStartupCommand`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupCommand {
    pub text: String,
    pub end: usize,
}

fn operand(value: &str) -> Result<String, String> {
    if value.contains(['"', '\r', '\n', '\0']) {
        return Err("Startup argument cannot contain quotes or line breaks; use a quoted +command batch or exec a cfg file.".to_owned());
    }
    Ok(format!("\"{value}\""))
}

/// `readStartupCommand` in `app/bootstrap/startup-commands.ts`:
/// collect a `+command` and its bare operands.
pub fn read_startup_command(argv: &[String], index: usize) -> Result<StartupCommand, String> {
    let Some(first) = argv.get(index) else {
        return Err("Expected +command".to_owned());
    };
    if !first.starts_with('+') || first.len() == 1 {
        return Err("Expected +command".to_owned());
    }
    let mut text = first[1..].to_owned();
    let mut end = index;
    while let Some(next) = argv.get(end + 1) {
        if next.starts_with('+') || next.starts_with("--") {
            break;
        }
        text.push(' ');
        text.push_str(&operand(next)?);
        end += 1;
    }
    Ok(StartupCommand { text, end })
}

/// `ServerOperatorHost` in `app/bootstrap/server-administration.ts`.
pub trait ServerOperatorHost {
    fn dialect(&self) -> CommandDialect;
    fn cvars(&self) -> &CvarRegistry;
    fn dedicated(&self) -> bool;
    fn print(&self, text: &str);
    fn send(&self, to: &NetworkAddress, bytes: &[u8]) -> bool;
    fn write_config(&self, name: &str, text: &str) -> Result<(), String>;
    fn heartbeat(&self);
}

fn filter_text(filter: &Ipv4Filter) -> String {
    [0, 8, 16, 24]
        .iter()
        .map(|shift| ((filter.compare >> shift) & 255).to_string())
        .collect::<Vec<_>>()
        .join(".")
}

struct RateUnsigned {
    value: u32,
    end: usize,
}

/// `rateUnsigned` in `app/bootstrap/server-administration.ts`:
/// the byte-oriented regex `^[\t\n\v\f\r ]*([+-]?)([0-9]+)`,
/// with the magnitude capped at `u64` max and the signed value
/// reduced mod 2^32 (`BigInt.asUintN(32, value)`).
fn rate_unsigned(text: &str, offset: usize) -> RateUnsigned {
    let bytes = text.as_bytes();
    let mut cursor = offset;
    while cursor < bytes.len()
        && matches!(bytes[cursor], b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | b' ')
    {
        cursor += 1;
    }
    let mut negative = false;
    if cursor < bytes.len() && (bytes[cursor] == b'+' || bytes[cursor] == b'-') {
        negative = bytes[cursor] == b'-';
        cursor += 1;
    }
    let start = cursor;
    while cursor < bytes.len() && bytes[cursor].is_ascii_digit() {
        cursor += 1;
    }
    if start == cursor {
        return RateUnsigned {
            value: 0,
            end: offset,
        };
    }
    let mut magnitude: u64 = 0;
    for digit in &bytes[start..cursor] {
        magnitude = magnitude
            .saturating_mul(10)
            .saturating_add((digit - b'0') as u64);
    }
    let signed = if negative {
        -(magnitude as i128)
    } else {
        magnitude as i128
    };
    RateUnsigned {
        value: signed as u32,
        end: cursor,
    }
}

/// `rateCredits` in `app/bootstrap/server-administration.ts`.
fn rate_credits(rate: f64) -> u32 {
    let unclamped = if rate > 4294967295.0 / 32000.0 {
        (rate / 10000.0).trunc() * 32000.0
    } else {
        (rate * 32000.0 / 10000.0).trunc()
    };
    unclamped.rem_euclid(4294967296.0) as u32
}

/// `limitedRcon` return in `app/bootstrap/server-administration.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitedRcon {
    pub password: String,
    pub prefixes: Vec<String>,
}

/// `ServerOperatorState` in `app/bootstrap/server-administration.ts`.
/// Session state survives world replacement; native Q3 retains its
/// own game filter list.
pub struct ServerOperatorState {
    filters: IpFilterList,
    master_addresses: std::collections::HashMap<&'static str, Vec<NetworkAddress>>,
    master_names: String,
    generation: u64,
    closed: bool,
    limited_prefixes: Vec<String>,
    rcon_rate_owner: Option<*const CvarRegistry>,
    rcon_rate_revision: i64,
    rcon_rate_text: Option<String>,
    rcon_rate_time: u32,
    rcon_credit: u32,
    rcon_credit_cap: u32,
    rcon_cost: u32,
    store: ConfigStore,
    scope: String,
}

impl ServerOperatorState {
    /// `ServerOperatorState.open` (sync: `ConfigStore.load_text` blocks).
    pub fn open(store: &ConfigStore, scope: &str) -> Result<Self, String> {
        let mut state = Self {
            filters: IpFilterList::new(IpFilterMode::DenyMatches),
            master_addresses: std::collections::HashMap::new(),
            master_names: String::new(),
            generation: 0,
            closed: false,
            limited_prefixes: Vec::new(),
            rcon_rate_owner: None,
            rcon_rate_revision: -1,
            rcon_rate_text: None,
            rcon_rate_time: 0,
            rcon_credit: 0,
            rcon_credit_cap: 0,
            rcon_cost: 0,
            store: store.clone(),
            scope: scope.to_string(),
        };
        let Some(text) = store.load_text(scope) else {
            return Ok(state);
        };
        let value: serde_json::Value =
            serde_json::from_str(&text).map_err(|error| error.to_string())?;
        let Some(document) = value.as_object() else {
            return Err("Invalid server filter profile".to_string());
        };
        if document.get("version").and_then(|v| v.as_f64()) != Some(1.0)
            || document.get("filters").and_then(|v| v.as_array()).is_none()
            || document
                .get("filters")
                .and_then(|v| v.as_array())
                .is_some_and(|filters| filters.len() > 1024)
        {
            return Err("Invalid server filter profile".to_string());
        }
        let filters = document
            .get("filters")
            .and_then(|v| v.as_array())
            .expect("filters validated above");
        for entry in filters {
            let filter = entry
                .as_str()
                .and_then(source_ipv4_filter)
                .ok_or_else(|| "Invalid saved server filter".to_string())?;
            state.filters.add(filter);
        }
        Ok(state)
    }

    fn save_filters(&self) -> Result<(), String> {
        let filters: Vec<String> = self.filters.snapshot().iter().map(filter_text).collect();
        let array = serde_json::to_string(&filters).map_err(|error| error.to_string())?;
        self.store
            .dump_text(
                &self.scope,
                &format!("{{\"version\":1,\"filters\":{array}}}\n"),
            )
            .map_err(|error| error.to_string())
    }

    /// `limitedRcon` in `app/bootstrap/server-administration.ts`.
    pub fn limited_rcon(&self, cvars: &CvarRegistry) -> LimitedRcon {
        LimitedRcon {
            password: cvars.variable_string("lrcon_password"),
            prefixes: self.limited_prefixes.clone(),
        }
    }

    /// `limitedRconCommand` in `app/bootstrap/server-administration.ts`.
    pub fn limited_rcon_command(
        &mut self,
        name: &str,
        raw_args: &str,
        print: &mut dyn FnMut(&str),
    ) -> bool {
        if !matches!(name, "addlrconcmd" | "dellrconcmd" | "listlrconcmds") {
            return false;
        }
        if name == "listlrconcmds" {
            if self.limited_prefixes.is_empty() {
                print("No lrconcmds registered.\n");
            } else {
                let mut text = String::from("id command\n-- -------\n");
                for (index, prefix) in self.limited_prefixes.iter().enumerate() {
                    text.push_str(&format!("{:<2} {prefix}\n", index + 1));
                }
                print(&text);
            }
            return true;
        }
        if raw_args.is_empty() {
            print(&format!(
                "Usage: {name} {}\n",
                if name == "addlrconcmd" {
                    "<command>"
                } else {
                    "<id|cmd|all>"
                }
            ));
            return true;
        }
        let value = if raw_args.starts_with('"') && raw_args.ends_with('"') && raw_args.len() >= 2 {
            &raw_args[1..raw_args.len() - 1]
        } else {
            raw_args
        };
        if name == "addlrconcmd" {
            if self.limited_prefixes.iter().any(|prefix| prefix == value) {
                print(&format!("Lrconcmd already exists: {value}\n"));
            } else {
                self.limited_prefixes.push(value.to_string());
            }
            return true;
        }
        if self.limited_prefixes.is_empty() {
            print("No lrconcmds registered.\n");
            return true;
        }
        if value == "all" {
            self.limited_prefixes.clear();
            return true;
        }
        let numbered = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
        let index: i32 = if numbered {
            native_atoi(value) - 1
        } else {
            match self
                .limited_prefixes
                .iter()
                .position(|prefix| prefix == value)
            {
                Some(index) => index as i32,
                None => -1,
            }
        };
        if index < 0 || (index as usize) >= self.limited_prefixes.len() {
            if numbered {
                print(&format!("No such lrconcmd index: {}\n", native_atoi(value)));
            } else {
                print(&format!("No such lrconcmd string: {value}\n"));
            }
        } else {
            self.limited_prefixes.remove(index as usize);
        }
        true
    }

    /// `initializeRconRate` in `app/bootstrap/server-administration.ts`.
    fn initialize_rcon_rate(&mut self, text: &str, now: u32, print: &mut dyn FnMut(&str)) {
        let limit = rate_unsigned(text, 0);
        let mut cursor = limit.end;
        let mut period: u32 = 1;
        let mut multiplier: u32 = 1;
        if text.as_bytes().get(cursor) == Some(&b'/') {
            let parsed = rate_unsigned(text, cursor + 1);
            period = if parsed.value == 0 { 1 } else { parsed.value };
            cursor = parsed.end;
            if let Some(unit) = text.as_bytes().get(cursor).copied() {
                let lower = unit.to_ascii_lowercase();
                match lower {
                    b's' => multiplier = 1,
                    b'm' => multiplier = 60,
                    b'h' => multiplier = 3600,
                    _ => {}
                }
                if matches!(lower, b's' | b'm' | b'h') {
                    cursor += 1;
                }
            }
        }
        if limit.value == 0 {
            self.rcon_rate_time = 0;
            self.rcon_credit = 0;
            self.rcon_credit_cap = 0;
            self.rcon_cost = 0;
            return;
        }
        if period as f64 > 4294967295.0 / (10000.0 * multiplier as f64) {
            print(&format!("Period too large: {period}\n"));
            return;
        }
        let rate = ((10000.0 * period as f64 * multiplier as f64) / limit.value as f64).trunc();
        if rate == 0.0 {
            print(&format!("Limit too large: {}\n", limit.value));
            return;
        }
        let burst = match text.as_bytes()[cursor..]
            .iter()
            .position(|byte| *byte == b'*')
        {
            Some(star) => rate_unsigned(text, cursor + star + 1).value,
            None => 5,
        };
        if burst as f64 > 4294967295.0 / rate {
            print(&format!("Burst too large: {burst}\n"));
            return;
        }
        self.rcon_rate_time = now;
        self.rcon_credit = rate_credits(rate * burst as f64);
        self.rcon_credit_cap = self.rcon_credit;
        self.rcon_cost = rate_credits(rate);
    }

    /// `rconRateAllowed` in `app/bootstrap/server-administration.ts`
    /// (`now` is the `>>> 0` millisecond clock, so `u32`).
    pub fn rcon_rate_allowed(
        &mut self,
        cvars: &CvarRegistry,
        now: u32,
        print: &mut dyn FnMut(&str),
    ) -> Result<bool, String> {
        let setting = cvars.find("sv_rcon_limit").ok_or_else(|| {
            "Register source administration cvars before accepting rcon".to_string()
        })?;
        let same_owner = self
            .rcon_rate_owner
            .is_some_and(|owner| std::ptr::eq(owner, cvars));
        if self.rcon_rate_text.as_deref() != Some(setting.value.as_str())
            || (same_owner && self.rcon_rate_revision != setting.modification_count)
        {
            self.initialize_rcon_rate(&setting.value, now, print);
        }
        self.rcon_rate_owner = Some(cvars);
        self.rcon_rate_revision = setting.modification_count;
        self.rcon_rate_text = Some(setting.value);
        self.rcon_credit = self
            .rcon_credit
            .wrapping_add(now.wrapping_sub(self.rcon_rate_time).wrapping_mul(32));
        self.rcon_rate_time = now;
        if self.rcon_credit > self.rcon_credit_cap {
            self.rcon_credit = self.rcon_credit_cap;
        }
        if self.rcon_credit < self.rcon_cost {
            return Ok(false);
        }
        self.rcon_credit -= self.rcon_cost;
        Ok(true)
    }

    /// `rechargeRconRate` in `app/bootstrap/server-administration.ts`.
    pub fn recharge_rcon_rate(&mut self) {
        self.rcon_credit = self
            .rcon_credit
            .wrapping_add(self.rcon_cost)
            .min(self.rcon_credit_cap);
    }

    /// `masters` in `app/bootstrap/server-administration.ts`.
    pub fn masters(&self, dialect: CommandDialect) -> Vec<NetworkAddress> {
        match dialect {
            CommandDialect::Q1Netquake => Vec::new(),
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease => {
                let mut all = vec![ipv4_address([192, 246, 40, 37], 27900, false)
                    .expect("built-in Q2 master address")];
                if let Some(stored) = self.master_addresses.get("q2") {
                    all.extend(stored.iter().cloned());
                }
                all
            }
            CommandDialect::Q3 => self.master_addresses.get("q3").cloned().unwrap_or_default(),
            CommandDialect::Q1Quakeworld => {
                self.master_addresses.get("qw").cloned().unwrap_or_default()
            }
        }
    }

    /// `rejects` in `app/bootstrap/server-administration.ts`.
    pub fn rejects(&self, address: &NetworkAddress, filterban: f32) -> bool {
        let NetworkAddress::Ipv4 { host, .. } = address else {
            return false;
        };
        let incoming = u32::from_le_bytes(*host);
        let matches = self
            .filters
            .snapshot()
            .iter()
            .any(|filter| (incoming & filter.mask) == filter.compare);
        if matches {
            filterban.trunc() != 0.0
        } else {
            filterban == 0.0
        }
    }

    /// `filterCommand` in `app/bootstrap/server-administration.ts`
    /// (sync: `ConfigStore.dump_text` blocks).
    pub fn filter_command(
        &mut self,
        host: &dyn ServerOperatorHost,
        name: &str,
        args: &[String],
    ) -> Result<bool, String> {
        if host.dialect() == CommandDialect::Q3 {
            return Ok(false);
        }
        let mut name = name;
        let mut args = args;
        if name == "sv"
            && matches!(
                host.dialect(),
                CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
            )
        {
            name = args.first().map(String::as_str).unwrap_or("");
            args = args.get(1..).unwrap_or(&[]);
        }
        if !matches!(name, "addip" | "removeip" | "listip" | "writeip") {
            return Ok(false);
        }
        if name == "listip" {
            let list = self
                .filters
                .snapshot()
                .iter()
                .map(filter_text)
                .collect::<Vec<_>>()
                .join("\n");
            host.print(&format!("Filter list:\n{list}\n"));
            return Ok(true);
        }
        if name == "writeip" {
            let prefix = if matches!(
                host.dialect(),
                CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
            ) {
                "sv "
            } else {
                ""
            };
            let ban = host.cvars().variable_value("filterban").trunc();
            let ban = if ban == 0.0 { 0.0 } else { ban };
            let mut text = format!("set filterban {ban:.0}\n");
            for filter in self.filters.snapshot() {
                text.push_str(&format!("{prefix}addip {}\n", filter_text(&filter)));
            }
            host.write_config("listip.cfg", &text)?;
            host.print("Wrote listip.cfg\n");
            return Ok(true);
        }
        let Some(text) = args.first() else {
            host.print(&format!("Usage: {name} <ip-mask>\n"));
            return Ok(true);
        };
        let Some(filter) = source_ipv4_filter(text) else {
            host.print(&format!("Bad filter address: {text}\n"));
            return Ok(true);
        };
        if name == "removeip" {
            let removed = self.filters.remove(&filter);
            if removed {
                self.save_filters()?;
            }
            host.print(if removed {
                "Removed.\n"
            } else {
                "Didn't find.\n"
            });
            return Ok(true);
        }
        if self.filters.snapshot().len() >= 1024 {
            host.print("IP filter list is full\n");
            return Ok(true);
        }
        self.filters.add(filter);
        self.save_filters()?;
        Ok(true)
    }

    /// `setMasters` in `app/bootstrap/server-administration.ts`
    /// (sync: `endpoint::resolve_address` blocks, so the TS
    /// generation guards between awaits have no effect here).
    pub fn set_masters(
        &mut self,
        host: &dyn ServerOperatorHost,
        names: &[String],
    ) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        if !matches!(
            host.dialect(),
            CommandDialect::Q1Quakeworld | CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        ) {
            return Err("This source uses master cvars instead of setmaster".to_string());
        }
        if host.dialect() != CommandDialect::Q1Quakeworld && !host.dedicated() {
            host.print("Only dedicated servers use masters.\n");
            return Ok(());
        }
        self.generation += 1;
        let quakeworld = host.dialect() == CommandDialect::Q1Quakeworld;
        let limit = if quakeworld { 8 } else { 7 };
        let mut addresses = Vec::new();
        for name in names.iter().take(limit) {
            if quakeworld && name == "none" {
                break;
            }
            match resolve_address(name, if quakeworld { 27000 } else { 27900 }, 4) {
                Ok(address) => {
                    addresses.push(address.clone());
                    host.print(&format!(
                        "Master server at {}\nSending a ping.\n",
                        address_key(&address, true)
                    ));
                    if quakeworld {
                        host.send(&address, &[107, 0]);
                    } else {
                        host.send(&address, &q2_out_of_band("ping"));
                    }
                }
                Err(error) => {
                    host.print(&format!("Bad master address {name}: {error}\n"));
                }
            }
        }
        self.master_addresses
            .insert(if quakeworld { "qw" } else { "q2" }, addresses);
        host.heartbeat();
        Ok(())
    }

    /// `refreshQ3Masters` in `app/bootstrap/server-administration.ts`
    /// (sync: the TS fire-and-forget resolve collapses to a blocking
    /// pass with no deferred failure to rethrow).
    pub fn refresh_q3_masters(&mut self, cvars: &CvarRegistry, print: &mut dyn FnMut(&str)) {
        if self.closed {
            return;
        }
        let names: Vec<String> = (1..=5)
            .map(|index| cvars.variable_string(&format!("sv_master{index}")))
            .filter(|name| !name.is_empty())
            .collect();
        let key = names.join("\n");
        if key == self.master_names {
            return;
        }
        self.master_names = key;
        self.generation += 1;
        let mut addresses = Vec::new();
        for name in &names {
            match resolve_address(name, 27950, 4) {
                Ok(address) => addresses.push(address),
                Err(error) => {
                    print(&format!("Bad master address {name}: {error}\n"));
                }
            }
        }
        self.master_addresses.insert("q3", addresses);
    }

    /// `close` in `app/bootstrap/server-administration.ts`.
    pub fn close(&mut self) {
        self.closed = true;
        self.generation += 1;
    }
}

/// `registerSourceAdministrationCvars` in
/// `app/bootstrap/server-administration.ts`.
pub fn register_source_administration_cvars(cvars: &mut CvarRegistry) {
    fn register(cvars: &mut CvarRegistry, name: &str, value: &str, flags: u32) {
        if cvars.find(name).is_none() || cvars.is_console_created(name) {
            cvars.register(name, value, flags);
        } else {
            cvars.add_flags(name, flags);
        }
    }
    let dialect = cvars.dialect;
    let q2 = matches!(
        dialect,
        CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
    );
    register(
        cvars,
        if dialect == CommandDialect::Q3 {
            "rconPassword"
        } else {
            "rcon_password"
        },
        "",
        if q2 {
            Q2CvarFlag::Private as u32
        } else if dialect == CommandDialect::Q3 {
            CvarFlag::Temporary.as_u32()
        } else {
            0
        },
    );
    if dialect != CommandDialect::Q3 {
        register(cvars, "filterban", "1", 0);
    }
    if q2 {
        register(cvars, "public", "0", Q2CvarFlag::Latch as u32);
        register(cvars, "lrcon_password", "", Q2CvarFlag::Private as u32);
        register(cvars, "sv_rcon_limit", "1", 0);
    }
    if dialect == CommandDialect::Q3 {
        for index in 1..=5 {
            register(
                cvars,
                &format!("sv_master{index}"),
                if index == 1 {
                    "master.quake3arena.com"
                } else {
                    ""
                },
                if index == 1 {
                    0
                } else {
                    CvarFlag::Archive.as_u32()
                },
            );
        }
    }
}

/// The `record` event in `src/network/services/admin.ts`
/// (`operation` is always `"rcon"`, so it carries no field).
#[derive(Clone, Debug)]
pub struct AdministrationRecord {
    pub address: NetworkAddress,
    pub result: RconResult,
}

/// `ServerAdministration` in `src/network/services/admin.ts`: the
/// slice `sourceServerAdministration` fills (the rcon guard lives
/// in `RconService`).
pub trait ServerAdministration {
    fn rcon_password(&self) -> String;
    fn execute(&self, command: &str, output: &mut dyn FnMut(&str)) -> Result<(), String>;
    fn rejects(&self, address: &NetworkAddress) -> bool;
    fn masters(&self) -> Vec<NetworkAddress>;
    fn record(&self, event: &AdministrationRecord);
}

/// `SourceAdministrationOptions` in
/// `app/bootstrap/server-administration.ts`.
pub struct SourceAdministrationOptions<'a> {
    pub dialect: CommandDialect,
    pub state: &'a ServerOperatorState,
    pub cvars: &'a mut CvarRegistry,
    pub dedicated: bool,
    pub execute: &'a dyn Fn(&str, &mut dyn FnMut(&str)) -> Result<(), String>,
    pub record: &'a dyn Fn(&AdministrationRecord),
}

/// `sourceServerAdministration` return in
/// `app/bootstrap/server-administration.ts`.
pub struct SourceServerAdministration<'a> {
    dialect: CommandDialect,
    state: &'a ServerOperatorState,
    cvars: &'a CvarRegistry,
    dedicated: bool,
    password: &'static str,
    execute: &'a dyn Fn(&str, &mut dyn FnMut(&str)) -> Result<(), String>,
    record: &'a dyn Fn(&AdministrationRecord),
}

impl ServerAdministration for SourceServerAdministration<'_> {
    fn rcon_password(&self) -> String {
        self.cvars.variable_string(self.password)
    }

    fn execute(&self, command: &str, output: &mut dyn FnMut(&str)) -> Result<(), String> {
        (self.execute)(command, output)
    }

    fn rejects(&self, address: &NetworkAddress) -> bool {
        // Q3 bans belong to game ClientConnect, not packet filtering
        // of established clients or queries.
        if self.dialect == CommandDialect::Q3 {
            false
        } else {
            self.state
                .rejects(address, self.cvars.variable_value("filterban"))
        }
    }

    fn masters(&self) -> Vec<NetworkAddress> {
        let q2 = matches!(
            self.dialect,
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        );
        if !self.dedicated
            || (q2 && self.cvars.variable_value("public") == 0.0)
            || (self.dialect == CommandDialect::Q3 && self.cvars.variable_value("dedicated") != 2.0)
        {
            Vec::new()
        } else {
            self.state.masters(self.dialect)
        }
    }

    fn record(&self, event: &AdministrationRecord) {
        (self.record)(event);
    }
}

/// `sourceServerAdministration` in
/// `app/bootstrap/server-administration.ts` (sync: the TS execute
/// bridge blocks on the caller's closure).
pub fn source_server_administration(
    options: SourceAdministrationOptions<'_>,
) -> SourceServerAdministration<'_> {
    let SourceAdministrationOptions {
        dialect,
        state,
        cvars,
        dedicated,
        execute,
        record,
    } = options;
    register_source_administration_cvars(&mut *cvars);
    SourceServerAdministration {
        dialect,
        state,
        cvars,
        dedicated,
        password: if dialect == CommandDialect::Q3 {
            "rconPassword"
        } else {
            "rcon_password"
        },
        execute,
        record,
    }
}
