// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server command kernels. Pure core of
//! `src/content/q3/team-arena/server-commands.ts` (g_svcmds.c): IP filter
//! parsing, ban-list rendering, and packet filtering.

pub const MAX_IP_FILTERS: usize = 1024;
pub const MAX_BAN_STRING: usize = 256;
pub const FREE_FILTER: u32 = 0xffff_ffff;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IpFilter {
    pub mask: u32,
    pub compare: u32,
}

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

fn is_digit(character: char) -> bool {
    character.is_ascii_digit()
}

/// Parse an IP filter address: up to four dot-separated octets, `*`
/// wildcards (or a trailing bare `*`), ASCII digits only.
pub fn string_to_filter(text: &str) -> Option<IpFilter> {
    let chars: Vec<char> = text.chars().collect();
    let mut offset = 0usize;
    let mut mask = 0u32;
    let mut compare = 0u32;
    for i in 0..4 {
        let first = chars.get(offset).copied().unwrap_or('\0');
        if !is_digit(first) {
            if first == '*' {
                offset += 1;
                if offset == chars.len() {
                    break;
                }
                offset += 1;
                continue;
            }
            return None;
        }
        let start = offset;
        while chars.get(offset).is_some_and(|c| is_digit(*c)) {
            offset += 1;
        }
        if offset - start >= 128 {
            return None;
        }
        let value: u32 = chars[start..offset]
            .iter()
            .collect::<String>()
            .parse::<i64>()
            .unwrap_or(0) as u32;
        compare |= (value & 255) << (i * 8);
        mask |= 255 << (i * 8);
        if offset == chars.len() {
            break;
        }
        offset += 1;
    }
    Some(IpFilter { mask, compare })
}

/// Render a filter back to dotted form: full octets as digits, others `*`.
pub fn render_filter(filter: &IpFilter) -> String {
    let mut address = String::new();
    for byte in 0..4 {
        let octet = (filter.compare >> (byte * 8)) & 255;
        if ((filter.mask >> (byte * 8)) & 255) == 255 {
            address.push_str(&octet.to_string());
        } else {
            address.push('*');
        }
        address.push(if byte < 3 { '.' } else { ' ' });
    }
    address
}

/// Parse a packet address for filtering: raw digit runs per octet with
/// & 255 byte accumulation; stops at ':' or end.
pub fn parse_packet_address(text: &str) -> (u32, i32) {
    let chars: Vec<char> = text.chars().collect();
    let mut offset = 0usize;
    let mut initialized = 0i32;
    let mut incoming = 0u32;
    while offset < chars.len() && initialized < 4 {
        let mut byte = 0u32;
        while chars.get(offset).is_some_and(|c| is_digit(*c)) {
            byte = (byte * 10 + (chars[offset] as u32 - 48)) & 255;
            offset += 1;
        }
        incoming |= byte << (initialized * 8);
        initialized += 1;
        if offset == chars.len() || chars[offset] == ':' {
            break;
        }
        offset += 1;
    }
    (incoming, initialized)
}

/// Initialized-octet mask: all ones for 4 octets, else low bytes.
pub fn initialized_mask(initialized: i32) -> u32 {
    if initialized == 4 {
        0xffff_ffff
    } else {
        (1u64 << (initialized * 8)) as u32 - 1
    }
}

/// Whether a filter matches an incoming address.
pub fn filter_matches(filter: &IpFilter, incoming: u32, initialized_mask: u32) -> bool {
    if (incoming & filter.mask & initialized_mask) != (filter.compare & initialized_mask) {
        return false;
    }
    if (filter.mask & !initialized_mask) != 0 {
        return false;
    }
    (incoming & filter.mask) == filter.compare
}

/// Admission decision: deny matches reject, otherwise the default flips.
pub fn filter_admits(match_found: bool, deny_matches: bool) -> bool {
    if match_found {
        !deny_matches
    } else {
        deny_matches
    }
}

// --- Live layer: GameServerCommandState / GameServerCommandRuntime ---
// Port of `src/content/q3/team-arena/server-commands.ts` (g_svcmds.c)
// (`GameServerCommandState`, `GameServerCommandRuntime`) over the IP
// filter kernels above. Cvar reads, console prints, entity-pool lookups
// and console delegation stay host-bound via `GameServerCommandHost`;
// ban-list updates, packet admission and command routing are real.

/// `CvarSnapshot` value needed by `g_svcmds.c` decisions.
#[derive(Clone, Debug, PartialEq)]
pub struct VmCvarSnapshot {
    pub integer: i32,
    pub modification_count: i32,
    pub value: String,
}

/// `ServerCommandCvar` (`server-commands.ts`): the `readVmCvar` names
/// this command surface may address (`"g_banIPs" | "g_filterBan" |
/// "g_gametype" | "dedicated"`). Variant names are the exact cvar
/// names, as in `ClientVmCvarSymbol` (`q3_config.rs`).
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ServerCommandCvar {
    g_banIPs,
    g_filterBan,
    g_gametype,
    dedicated,
}

impl ServerCommandCvar {
    /// The cvar name (identical to the variant name).
    pub fn as_str(&self) -> &'static str {
        match self {
            ServerCommandCvar::g_banIPs => "g_banIPs",
            ServerCommandCvar::g_filterBan => "g_filterBan",
            ServerCommandCvar::g_gametype => "g_gametype",
            ServerCommandCvar::dedicated => "dedicated",
        }
    }

    /// All symbols in `ServerCommandCvar` declaration order.
    pub const ALL: &[ServerCommandCvar] = &[
        ServerCommandCvar::g_banIPs,
        ServerCommandCvar::g_filterBan,
        ServerCommandCvar::g_gametype,
        ServerCommandCvar::dedicated,
    ];
}

impl std::fmt::Display for ServerCommandCvar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// `ServerCommandCapability` (`server-commands.ts`): the `available`
/// leg carries the `run(argv)` service and the `unavailable` leg its
/// `reason`. Here the run leg stays host-bound behind the
/// `run_bots`/`run_memory`/`run_podium` host methods (the existing
/// decomposition — a `&self` query cannot return a `&mut` host
/// closure); only the availability gate and its `reason` live in this
/// value, with the dispatch in `GameServerCommandRuntime`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerCommandCapability {
    Available,
    Unavailable { reason: String },
}

impl ServerCommandCapability {
    pub fn is_available(&self) -> bool {
        matches!(self, Self::Available)
    }

    /// The unavailable reason, when this capability is unavailable.
    pub fn reason(&self) -> Option<&str> {
        match self {
            ServerCommandCapability::Unavailable { reason } => Some(reason),
            ServerCommandCapability::Available => None,
        }
    }
}

/// Legacy alias: the pre-port `Capability` name.
pub type Capability = ServerCommandCapability;

/// `GameServerCommandHost` seam (cvars, prints, pool, console delegate).
pub trait GameServerCommandHost {
    fn read_vm_cvar(&self, name: ServerCommandCvar) -> VmCvarSnapshot;
    fn print(&mut self, text: &str);
    fn send_server_command(&mut self, client: i32, text: &str);
    fn execute_console_now(&mut self, text: &str);
    fn set_cvar(&mut self, name: &str, value: &str);
    fn set_team(&mut self, slot: usize, team: &str);
    fn bots_capability(&self) -> ServerCommandCapability;
    fn run_bots(&mut self, argv: &[String]);
    fn memory_capability(&self) -> ServerCommandCapability;
    fn run_memory(&mut self, argv: &[String]);
    fn podium_capability(&self) -> ServerCommandCapability;
    fn run_podium(&mut self, argv: &[String]);
    fn max_clients(&self) -> usize;
    fn client_connected(&self, slot: usize) -> bool;
    fn client_netname(&self, slot: usize) -> String;
    fn num_entities(&self) -> usize;
    fn entity_inuse(&self, index: usize) -> bool;
    fn entity_type(&self, index: usize) -> i32;
    fn entity_classname(&self, index: usize) -> Option<String>;
}

/// `GameServerCommandState` — module-owned filter table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameServerCommandState {
    pub filters: Vec<IpFilter>,
}

/// Captured save image (`captureSaveState` / `restoreSaveState`).
#[derive(Clone, Debug, PartialEq)]
pub struct GameServerCommandSave {
    pub filters: Vec<IpFilter>,
    pub ban_modification_count: Option<i32>,
    pub ban_value: Option<String>,
}

/// Entity-type labels for `entityList` (`EntityType` ordinals).
pub fn entity_type_label(entity_type: i32) -> Option<&'static str> {
    match entity_type {
        0 => Some("ET_GENERAL"),
        1 => Some("ET_PLAYER"),
        2 => Some("ET_ITEM"),
        3 => Some("ET_MISSILE"),
        4 => Some("ET_MOVER"),
        5 => Some("ET_BEAM"),
        6 => Some("ET_PORTAL"),
        7 => Some("ET_SPEAKER"),
        8 => Some("ET_PUSH_TRIGGER"),
        9 => Some("ET_TELEPORT_TRIGGER"),
        10 => Some("ET_INVISIBLE"),
        11 => Some("ET_GRAPPLE"),
        _ => None,
    }
}

/// Console command routing result (`consoleCommand` switch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerCommandRoute {
    Handled,
    SayToServer,
    Unhandled,
}

/// `GameServerCommandRuntime` — stateful `g_svcmds.c` command surface.
pub struct GameServerCommandRuntime {
    pub state: GameServerCommandState,
    ban_modification_count: Option<i32>,
    ban_value: Option<String>,
}

impl Default for GameServerCommandRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl GameServerCommandRuntime {
    pub fn new() -> Self {
        Self {
            state: GameServerCommandState::default(),
            ban_modification_count: None,
            ban_value: None,
        }
    }

    pub fn capture_save(&self) -> GameServerCommandSave {
        GameServerCommandSave {
            filters: self.state.filters.clone(),
            ban_modification_count: self.ban_modification_count,
            ban_value: self.ban_value.clone(),
        }
    }

    pub fn restore_save(&mut self, save: &GameServerCommandSave) -> Result<(), String> {
        if save.filters.len() > MAX_IP_FILTERS {
            return Err("too many IP filters".to_string());
        }
        // The JS `mask/compare > 0xffffffff` range check is inherent to
        // the Rust `u32` filter fields.
        self.state.filters = save.filters.clone();
        self.ban_modification_count = save.ban_modification_count;
        self.ban_value = save.ban_value.clone();
        Ok(())
    }

    /// `updateIPBans` — render the live table into `g_banIPs`.
    pub fn update_ip_bans<H: GameServerCommandHost>(&mut self, host: &mut H) {
        let mut list = String::new();
        for filter in self.state.filters.clone() {
            if filter.compare == FREE_FILTER {
                continue;
            }
            let address = render_filter(&filter);
            if list.len() + address.len() >= MAX_BAN_STRING {
                host.print("g_banIPs overflowed at MAX_CVAR_VALUE_STRING\n");
                break;
            }
            list.push_str(&address);
        }
        host.set_cvar(ServerCommandCvar::g_banIPs.as_str(), &list);
    }

    /// `addIP` — insert one filter into the first free (or next) slot.
    pub fn add_ip<H: GameServerCommandHost>(&mut self, host: &mut H, text: &str) {
        let index = self
            .state
            .filters
            .iter()
            .position(|f| f.compare == FREE_FILTER)
            .unwrap_or(self.state.filters.len());
        if index == MAX_IP_FILTERS {
            host.print("IP filter list is full\n");
            return;
        }
        let parsed = string_to_filter(text);
        if parsed.is_none() {
            host.print(&format!("Bad filter address: {text}\n"));
        }
        if index == self.state.filters.len() {
            self.state.filters.push(IpFilter {
                mask: 0,
                compare: FREE_FILTER,
            });
        }
        let slot = &mut self.state.filters[index];
        match parsed {
            None => slot.compare = FREE_FILTER,
            Some(filter) => {
                slot.mask = filter.mask;
                slot.compare = filter.compare;
            }
        }
        self.update_ip_bans(host);
    }

    /// `G_ProcessIPBans` — replay the `g_banIPs` string into filters.
    /// Ignores a final token lacking a trailing space.
    pub fn process_ip_bans<H: GameServerCommandHost>(&mut self, host: &mut H) {
        let snapshot = host.read_vm_cvar(ServerCommandCvar::g_banIPs);
        if self.ban_modification_count != Some(snapshot.modification_count) {
            self.ban_modification_count = Some(snapshot.modification_count);
            let nul = snapshot.value.find('\0').unwrap_or(snapshot.value.len());
            let raw = &snapshot.value[..nul];
            if raw.chars().any(|c| (c as u32) > 255) {
                host.print("Game console strings require source bytes\n");
                return;
            }
            self.ban_value = Some(raw.to_string());
        }
        let input = self.ban_value.clone().unwrap_or_default();
        if input.len() >= MAX_BAN_STRING {
            // Source rejects with RangeError; pure runtime surfaces it.
            host.print("g_banIPs exceeds the source256-byte vmCvar buffer\n");
            return;
        }
        if let Some(first_space) = input.find(' ') {
            self.ban_value = Some(input[..first_space].to_string());
        }
        let mut start = 0usize;
        while start < input.len() {
            let Some(space) = input[start..].find(' ') else {
                break;
            };
            let space = start + space;
            if space > start {
                self.add_ip(host, &input[start..space]);
            }
            start = space;
            while input.chars().nth(start) == Some(' ') {
                start += 1;
            }
        }
    }

    /// `filterPacket` — true rejects admission. Raw `g_svcmds.c`
    /// parser applied to the live filter table.
    pub fn filter_packet<H: GameServerCommandHost>(&self, host: &H, from: &str) -> bool {
        let (incoming, initialized) = parse_packet_address(from);
        let deny_matches = host.read_vm_cvar(ServerCommandCvar::g_filterBan).integer != 0;
        let initialized_mask = initialized_mask(initialized);
        for filter in &self.state.filters {
            if filter_matches(filter, incoming, initialized_mask) {
                return deny_matches;
            }
        }
        !deny_matches
    }

    /// `removeIP` (`sv removeip <ip-mask>`).
    pub fn remove_ip<H: GameServerCommandHost>(&mut self, host: &mut H, argv: &[String]) {
        if argv.len() < 2 {
            host.print("Usage:  sv removeip <ip-mask>\n");
            return;
        }
        let text = server_arg(argv, 1);
        let Some(parsed) = string_to_filter(&text) else {
            host.print(&format!("Bad filter address: {text}\n"));
            return;
        };
        for filter in self.state.filters.iter_mut() {
            if filter.mask == parsed.mask && filter.compare == parsed.compare {
                filter.compare = FREE_FILTER;
                host.print("Removed.\n");
                self.update_ip_bans(host);
                return;
            }
        }
        host.print(&format!("Didn't find {text}.\n"));
    }

    /// `clientForString` — numeric slot or case-insensitive name lookup.
    pub fn client_for_string<H: GameServerCommandHost>(
        &self,
        host: &mut H,
        value: &str,
    ) -> Option<usize> {
        if value.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            let slot = crate::q3_config::game_atoi(value);
            if slot < 0 || slot >= host.max_clients() as i32 {
                host.print(&format!("Bad client slot: {slot}\n"));
                return None;
            }
            if !host.client_connected(slot as usize) {
                host.print(&format!("Client {slot} is not connected\n"));
                return None;
            }
            return Some(slot as usize);
        }
        for slot in 0..host.max_clients() {
            if host.client_connected(slot) && host.client_netname(slot).eq_ignore_ascii_case(value)
            {
                return Some(slot);
            }
        }
        host.print(&format!("User {value} is not on the server\n"));
        None
    }

    /// `entityList` — one print line per in-use entity.
    pub fn entity_list<H: GameServerCommandHost>(&self, host: &mut H) {
        for index in 1..host.num_entities() {
            if !host.entity_inuse(index) {
                continue;
            }
            host.print(&format!("{index:>3}:"));
            let label = entity_type_label(host.entity_type(index));
            match label {
                Some(name) => host.print(&format!("{:<20}", name)),
                None => host.print(&format!("{:>3}                 ", host.entity_type(index))),
            }
            if let Some(classname) = host.entity_classname(index) {
                host.print(&classname);
            }
            host.print("\n");
        }
    }

    fn capability<H: GameServerCommandHost>(
        host: &mut H,
        capability: ServerCommandCapability,
        argv: &[String],
        run: fn(&mut H, &[String]),
    ) {
        match capability {
            ServerCommandCapability::Available => run(host, argv),
            ServerCommandCapability::Unavailable { reason } => {
                panic!("{} unavailable: {reason}", server_arg(argv, 0));
            }
        }
    }

    /// `consoleCommand` switch: entitylist / forceteam / game_memory /
    /// addbot / botlist / abort_podium / addip / removeip / listip,
    /// then the dedicated `say` fallthrough. Returns whether the
    /// command was handled.
    pub fn console_command<H: GameServerCommandHost>(
        &mut self,
        host: &mut H,
        argv: &[String],
    ) -> ServerCommandRoute {
        let command = server_arg(argv, 0).to_ascii_lowercase();
        match command.as_str() {
            "entitylist" => {
                self.entity_list(host);
                return ServerCommandRoute::Handled;
            }
            "forceteam" => {
                if let Some(slot) = self.client_for_string(host, &server_arg(argv, 1)) {
                    host.set_team(slot, &server_arg(argv, 2));
                }
                return ServerCommandRoute::Handled;
            }
            "game_memory" => {
                Self::capability(host, host.memory_capability(), argv, H::run_memory);
                return ServerCommandRoute::Handled;
            }
            "addbot" | "botlist" => {
                Self::capability(host, host.bots_capability(), argv, H::run_bots);
                return ServerCommandRoute::Handled;
            }
            "abort_podium" => {
                if host.read_vm_cvar(ServerCommandCvar::g_gametype).integer == 2 {
                    Self::capability(host, host.podium_capability(), argv, H::run_podium);
                }
                return ServerCommandRoute::Handled;
            }
            "addip" => {
                if argv.len() < 2 {
                    host.print("Usage:  addip <ip-mask>\n");
                } else {
                    self.add_ip(host, &server_arg(argv, 1));
                }
                return ServerCommandRoute::Handled;
            }
            "removeip" => {
                self.remove_ip(host, argv);
                return ServerCommandRoute::Handled;
            }
            "listip" => {
                host.execute_console_now("g_banIPs\n");
                return ServerCommandRoute::Handled;
            }
            _ => {}
        }
        if host.read_vm_cvar(ServerCommandCvar::dedicated).integer == 0 {
            return ServerCommandRoute::Unhandled;
        }
        let start = if command == "say" { 1 } else { 0 };
        let text = crate::q3_commands::concat_args(argv, start);
        host.send_server_command(-1, &format!("print \"server: {text}\""));
        ServerCommandRoute::SayToServer
    }
}

/// `argument(argv, index)` — missing yields empty, truncates to 1023
/// chars at the NUL.
pub fn server_arg(argv: &[String], index: usize) -> String {
    match argv.get(index) {
        None => String::new(),
        Some(text) => {
            let nul = text.find('\0').unwrap_or(text.len());
            text[..nul].chars().take(1023).collect()
        }
    }
}
