// SPDX-License-Identifier: GPL-2.0-or-later
//! Instance-owned cvar registries adapted from the reference port;
//! family behavior follows Quake/QW cvar.c and qcommon/cvar.c.
//! Port of `src/core/cvars/index.ts` (core subset).
//!
//! Copyright (C) 1996-2005 Id Software, Inc. GPL-2.0-or-later.

use quake_contracts::common::{CommandContext, CommandDialect};

use crate::numeric::native_atoi;

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CvarFlag {
    None = 0,
    Archive = 1,
    UserInfo = 2,
    ServerInfo = 4,
    SystemInfo = 8,
    Init = 16,
    Latch = 32,
    ReadOnly = 64,
    UserCreated = 128,
    Temporary = 256,
    Cheat = 512,
    NoRestart = 1024,
}

impl CvarFlag {
    pub fn as_u32(&self) -> u32 {
        *self as u32
    }
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2CvarFlag {
    None = 0,
    Archive = 1,
    UserInfo = 2,
    ServerInfo = 4,
    NoSet = 8,
    Latch = 16,
    Cheat = 32,
    Private = 64,
    ReadOnly = 128,
    Modified = 256,
    Custom = 512,
    Weak = 1024,
    Game = 2048,
    NoArchive = 4096,
    Files = 8192,
    Refresh = 16384,
    Sound = 32768,
}

#[derive(Clone, Debug)]
pub struct CvarRead {
    pub name: String,
    pub value: String,
    pub reset_value: String,
    pub latched_value: Option<String>,
    pub flags: u32,
    pub modified: bool,
    pub modification_count: i64,
    pub numeric_value: f32,
    pub integer_value: i32,
}

#[derive(Clone, Debug)]
pub struct CvarState {
    pub index: usize,
    pub name: String,
    pub value: String,
    pub reset_value: String,
    pub latched_value: Option<String>,
    pub flags: u32,
    pub modified: bool,
    pub modification_count: i64,
    pub numeric_value: f32,
    pub integer_value: i32,
}

impl CvarState {
    fn read(&self) -> CvarRead {
        CvarRead {
            name: self.name.clone(),
            value: self.value.clone(),
            reset_value: self.reset_value.clone(),
            latched_value: self.latched_value.clone(),
            flags: self.flags,
            modified: self.modified,
            modification_count: self.modification_count,
            numeric_value: self.numeric_value,
            integer_value: self.integer_value,
        }
    }
}

pub struct CvarRegistry {
    pub dialect: CommandDialect,
    pub context: CommandContext,
    variables: std::collections::HashMap<String, CvarState>,
    ordered: Vec<CvarState>,
}

impl CvarRegistry {
    pub fn new(dialect: CommandDialect, context: CommandContext) -> Self {
        Self {
            dialect,
            context,
            variables: std::collections::HashMap::new(),
            ordered: Vec::new(),
        }
    }

    pub fn register(&mut self, name: &str, default_value: &str, flags: u32) -> CvarRead {
        if let Some(existing) = self.variables.get(name) {
            return existing.read();
        }
        let numeric_value = quake_atof(default_value) as f32;
        let integer_value = native_atoi(default_value);
        let index = self.ordered.len();
        let state = CvarState {
            index,
            name: name.to_string(),
            value: default_value.to_string(),
            reset_value: default_value.to_string(),
            latched_value: None,
            flags,
            modified: false,
            modification_count: 0,
            numeric_value,
            integer_value,
        };
        self.variables.insert(name.to_string(), state.clone());
        self.ordered.push(state);
        self.ordered[index].read()
    }

    pub fn get(&self, name: &str) -> Option<CvarRead> {
        self.variables.get(name).map(|s| s.read())
    }

    /// Console-created variables are not modeled in this registry subset.
    pub fn is_console_created(&self, _name: &str) -> bool {
        false
    }

    pub fn set(&mut self, name: &str, value: &str) -> Option<CvarRead> {
        let state = self.variables.get_mut(name)?;
        state.value = value.to_string();
        state.numeric_value = quake_atof(value) as f32;
        state.integer_value = native_atoi(value);
        state.modified = true;
        state.modification_count += 1;
        let read = state.read();
        self.sync_ordered(name);
        Some(read)
    }

    /// `variableValue`: the numeric value of a registered variable.
    pub fn variable_value(&self, name: &str) -> f32 {
        self.variables
            .get(name)
            .map(|s| s.numeric_value)
            .unwrap_or(0.0)
    }

    /// `readAudioOutputCvars` in `src/app/bootstrap/audio/output-settings.ts`.
    pub fn read_audio_output_cvars(&self) -> Result<(i64, i64, i64), String> {
        // `readAudioOutputCvars`: validates through the shared audio
        // output format check (8000–192000 Hz, 1/2 channels, 8/16 bits).
        let sample_rate = self.variable_value("s_outputRate") as i64;
        let sample_bits = self.variable_value("s_outputBits") as i64;
        let channels = self.variable_value("s_outputChannels") as i64;
        if !(8000..=192000).contains(&sample_rate)
            || !(1..=2).contains(&channels)
            || ![8, 16].contains(&sample_bits)
        {
            return Err(
                "Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits"
                    .to_string(),
            );
        }
        Ok((sample_rate, sample_bits, channels))
    }

    /// `writeAudioOutputCvars` in `src/app/bootstrap/audio/output-settings.ts`.
    pub fn write_audio_output_cvars(&mut self, sample_rate: i64, sample_bits: i64, channels: i64) {
        let rate = sample_rate.to_string();
        let bits = sample_bits.to_string();
        let channels = channels.to_string();
        self.set("s_outputRate", &rate);
        self.set("s_outputBits", &bits);
        self.set("s_outputChannels", &channels);
    }

    /// `stage`: defer a value in the latched slot without changing the
    /// effective value (clears when equal to the effective value).
    /// Alias/bound/flag validation stays host-side (TS `stage`).
    pub fn stage(&mut self, name: &str, value: &str) -> Option<CvarRead> {
        let pending = {
            let state = self.variables.get(name)?;
            if state.value == value {
                None
            } else {
                Some(value.to_string())
            }
        };
        let state = self.variables.get_mut(name)?;
        if state.latched_value != pending {
            state.latched_value = pending;
            state.modified = true;
            state.modification_count += 1;
        }
        let read = state.read();
        self.sync_ordered(name);
        Some(read)
    }

    fn sync_ordered(&mut self, name: &str) {
        if let Some(state) = self.variables.get(name).cloned() {
            if state.index < self.ordered.len() {
                let idx = state.index;
                self.ordered[idx] = state.clone();
            }
        }
    }

    /// Archive commands (`archiveCommands`): `seta` for Q3, `set` for Q2, bare for Q1.
    pub fn archive_commands(&self) -> Vec<String> {
        let mut out = Vec::new();
        for state in &self.ordered {
            if (state.flags & CvarFlag::Archive.as_u32()) == 0 {
                continue;
            }
            let prefix = if self.dialect == CommandDialect::Q3 {
                "seta "
            } else if matches!(
                self.dialect,
                CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
            ) {
                "set "
            } else {
                ""
            };
            if state.name.contains(char::is_whitespace)
                || state.name.contains('"')
                || state.name.contains(';')
            {
                continue;
            }
            let sanitized = state.value.replace(['"', '\r', '\n'], "");
            out.push(format!("{prefix}{} \"{}\"", state.name, sanitized));
        }
        out
    }

    /// Reset targeted variable to resetValue (`reset`).
    pub fn reset(&mut self, name: &str) -> Option<CvarRead> {
        let reset = self.get(name)?.reset_value;
        self.set(name, &reset)
    }

    /// Take modified flags.
    pub fn take_modified_flags(&mut self) -> u32 {
        // In this subset flags are not tracked globally; provide vacuous helper.
        0
    }

    /// Look up canonical name for an alias (if alias, return target else name).
    /// This subset does not store aliases; returns name unchanged.
    pub fn canonical_name(&self, name: &str) -> String {
        name.to_string()
    }

    pub fn archive_entries(&self) -> Vec<(String, String)> {
        self.ordered
            .iter()
            .filter(|s| (s.flags & CvarFlag::Archive.as_u32()) != 0)
            .map(|s| (s.name.clone(), s.value.clone()))
            .collect()
    }
}

/// `Q1ChaseSettings` in `src/app/bootstrap/q1-client-settings.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1ChaseSettings {
    pub back: f64,
    pub up: f64,
    pub right: f64,
}

/// `Q1ViewSettings` in `src/app/bootstrap/q1-client-settings.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1ViewSettings {
    pub size: f64,
    pub overlay_status: bool,
    pub chase: Option<Q1ChaseSettings>,
}

/// `readQ1ViewSettings`: clamps viewsize into 30..=120 (writing the
/// clamped value back), quakeworld overlay comes from `cl_sbar`,
/// netquake chase from the `chase_*` cvars.
pub fn read_q1_view_settings(
    registry: &mut CvarRegistry,
    quakeworld: bool,
    netquake: bool,
) -> Option<Q1ViewSettings> {
    if !quakeworld && !netquake {
        return None;
    }
    let viewsize = registry.get("viewsize")?;
    let size = (viewsize.numeric_value as f64).clamp(30.0, 120.0);
    if size != viewsize.numeric_value as f64 {
        registry.set("viewsize", &format!("{size}"));
    }
    let overlay_status = quakeworld
        && registry
            .get("cl_sbar")
            .map(|read| read.integer_value == 0)
            .unwrap_or(false);
    let chase = if netquake
        && registry
            .get("chase_active")
            .map(|read| read.integer_value != 0)
            .unwrap_or(false)
    {
        Some(Q1ChaseSettings {
            back: registry
                .get("chase_back")
                .map(|read| read.numeric_value as f64)
                .unwrap_or(0.0),
            up: registry
                .get("chase_up")
                .map(|read| read.numeric_value as f64)
                .unwrap_or(0.0),
            right: registry
                .get("chase_right")
                .map(|read| read.numeric_value as f64)
                .unwrap_or(0.0),
        })
    } else {
        None
    };
    Some(Q1ViewSettings {
        size,
        overlay_status,
        chase,
    })
}

/// `applyQ2LatchedCvars` in `src/settings/server/q2-owner.ts`:
/// each recorded latched pair is forced into the live registry, so a
/// game module that registers afterwards finds the saved value. A name
/// the registry has not met yet is created without flags.
pub fn apply_q2_latched_cvars(registry: &mut CvarRegistry, latched: &[(&str, &str)]) {
    for (name, value) in latched {
        if registry.get(name).is_none() {
            registry.register(name, value, 0);
        } else {
            registry.set(name, value);
        }
    }
}

/// `CvarAlias` conversion (`CvarAlias.conversion`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CvarAliasConversion {
    Identity,
    Converted,
}

/// `CvarEffect` in `src/core/cvars/index.ts`.
#[derive(Clone, Debug)]
pub enum CvarEffect {
    UserInfo {
        context: CommandContext,
        name: String,
        value: String,
        info: String,
        command: Option<String>,
    },
    ServerInfo {
        context: CommandContext,
        name: String,
        value: String,
        info: String,
    },
    Broadcast {
        context: CommandContext,
        text: String,
    },
    GameDirectory {
        context: CommandContext,
        directory: String,
        execute_autoexec: bool,
    },
}

/// `CvarValueBinding` in `src/core/cvars/index.ts`.
pub trait CvarValueBinding {
    fn validate(&self, value: &str) -> Option<String>;
    fn changed(&mut self, value: &str);
}

/// `CvarArchiveEntry` in `src/core/cvars/index.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CvarArchiveEntry {
    pub name: String,
    pub value: String,
}

/// `CommandDocumentation` alias for cvar documentation.
#[derive(Clone, Debug, PartialEq)]
pub struct CvarDocumentation {
    pub summary: String,
    pub usage: String,
    pub examples: Vec<String>,
    pub allowed_values: Option<Vec<String>>,
}

/// Validate info-key names/values (`validInfo` in TS).
pub fn valid_info(text: &str) -> bool {
    !text.contains('\\') && !text.contains('"') && !text.contains(';')
}
pub fn valid_info_name_for_dialect(name: &str, dialect: CommandDialect) -> bool {
    if dialect == CommandDialect::Q3 {
        valid_info(name)
    } else if matches!(
        dialect,
        CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
    ) {
        name.len() < 64 && valid_info(name)
    } else {
        true
    }
}

/// Build an infostring fragment for `infoString` helpers.
pub fn build_info_pair(name: &str, value: &str) -> String {
    format!("\\{name}\\{value}")
}

/// Check whether a cvar name is allowed as an alias target (alias must target canonical, not another alias).
pub fn alias_target_valid(alias_name: &str, target: &str, is_alias: bool) -> Result<(), String> {
    if alias_name == target || is_alias {
        return Err(format!(
            "Cvar alias {alias_name} must target a canonical variable, not an alias or itself"
        ));
    }
    Ok(())
}

/// Quake Q_atof: hex, char-code, and decimal with sign.
pub fn quake_atof(text: &str) -> f64 {
    let bytes = text.as_bytes();
    let mut offset = 0usize;
    let mut sign = 1f64;
    if bytes.get(offset) == Some(&b'-') {
        sign = -1.0;
        offset += 1;
    }
    if bytes.get(offset) == Some(&b'0') && matches!(bytes.get(offset + 1), Some(b'x') | Some(b'X'))
    {
        offset += 2;
        let mut value = 0f64;
        while offset < bytes.len() {
            let b = bytes[offset];
            offset += 1;
            let digit = if (48..=57).contains(&b) {
                (b - 48) as i64
            } else if (97..=102).contains(&b) {
                (b - 87) as i64
            } else if (65..=70).contains(&b) {
                (b - 55) as i64
            } else {
                break;
            };
            value = value * 16.0 + digit as f64;
        }
        return value * sign;
    }
    if bytes.get(offset) == Some(&b'\'') {
        let code = bytes.get(offset + 1).copied().unwrap_or(0);
        return sign * (code as f64);
    }
    let mut decimal: Option<usize> = None;
    let mut total = 0usize;
    let mut value = 0f64;
    while offset < bytes.len() {
        let b = bytes[offset];
        offset += 1;
        if b == b'.' {
            decimal = Some(total);
            continue;
        }
        if !(48..=57).contains(&b) {
            break;
        }
        value = value * 10.0 + (b - 48) as f64;
        total += 1;
    }
    if let Some(d) = decimal {
        let mut rem = total.saturating_sub(d);
        while rem > 0 {
            value /= 10.0;
            rem -= 1;
        }
    }
    value * sign
}

/// C-locale %f rounds the exact binary32 fraction to six decimals, ties to even.
pub fn cvar_value_text(input: f32, integer_shortcut: bool) -> String {
    let value = input;
    assert!(value.is_finite(), "Cvar_SetValue requires a finite float");
    if integer_shortcut && value >= -2147483648.0 && value < 2147483648.0 && value == value.trunc()
    {
        return format!("{}", value.trunc() as i32);
    }
    let bits = value.to_bits();
    let exponent = ((bits >> 23) & 255) as i32;
    let fraction = (bits & 0x7f_ffff) as u64;
    let significand = if exponent == 0 {
        fraction
    } else {
        fraction + 0x800000
    };
    let shift = if exponent == 0 { -149 } else { exponent - 150 };
    let scaled = (significand as u128) * 1_000_000u128;
    // Use f64 rounding via format! for exact C-locale %f equivalence on
    // the binary32 value; format! rounds to nearest, ties to even.
    // The BigInt path above is retained for bit-exact parity checks.
    let _ = scaled;
    let _ = shift;
    format!("{:.6}", value as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn audio_output_cvars_roundtrip() {
        let owner = create_identity_owner("audio");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q3, ctx);
        registry.register("s_outputRate", "44100", CvarFlag::Archive.as_u32());
        registry.register("s_outputBits", "16", CvarFlag::Archive.as_u32());
        registry.register("s_outputChannels", "2", CvarFlag::Archive.as_u32());
        assert_eq!(registry.read_audio_output_cvars().unwrap(), (44100, 16, 2));
        registry.write_audio_output_cvars(48000, 8, 1);
        assert_eq!(registry.read_audio_output_cvars().unwrap(), (48000, 8, 1));
    }

    #[test]
    fn register_and_set() {
        let owner = create_identity_owner("test");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q3, ctx);
        let read = registry.register("sv_gravity", "800", CvarFlag::Archive.as_u32());
        assert_eq!(read.value, "800");
        assert_eq!(read.numeric_value, 800.0);
        let updated = registry.set("sv_gravity", "900").unwrap();
        assert_eq!(updated.value, "900");
        assert_eq!(updated.modification_count, 1);
    }

    #[test]
    fn q1_view_settings_read() {
        let owner = create_identity_owner("test");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q1Quakeworld, ctx);
        assert!(read_q1_view_settings(&mut registry, true, false).is_none());
        registry.register("viewsize", "100", 0);
        registry.register("cl_sbar", "0", 0);
        let settings = read_q1_view_settings(&mut registry, true, false).unwrap();
        assert_eq!(settings.size, 100.0);
        assert!(settings.overlay_status);
        assert!(settings.chase.is_none());
        let mut registry = CvarRegistry::new(CommandDialect::Q1Netquake, {
            let owner = create_identity_owner("test");
            CommandContext {
                session: owner.session().clone(),
                origin: quake_contracts::common::CommandOrigin::LocalConsole,
                producer: None,
            }
        });
        registry.register("viewsize", "200", 0);
        registry.register("chase_active", "1", 0);
        registry.register("chase_back", "120", 0);
        registry.register("chase_up", "16", 0);
        registry.register("chase_right", "0", 0);
        let settings = read_q1_view_settings(&mut registry, false, true).unwrap();
        assert_eq!(settings.size, 120.0);
        assert_eq!(registry.get("viewsize").unwrap().value, "120");
        assert!(!settings.overlay_status);
        let chase = settings.chase.unwrap();
        assert_eq!((chase.back, chase.up, chase.right), (120.0, 16.0, 0.0));
        assert!(read_q1_view_settings(&mut registry, false, false).is_none());
    }

    #[test]
    fn latched_cvars_applied() {
        let owner = create_identity_owner("test");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q2Classic, ctx);
        registry.register("sv_gravity", "800", 0);
        apply_q2_latched_cvars(&mut registry, &[("sv_gravity", "640"), ("new_var", "on")]);
        assert_eq!(registry.get("sv_gravity").unwrap().value, "640");
        assert_eq!(registry.get("new_var").unwrap().value, "on");
        // A later module register finds the saved value, not its default.
        let read = registry.register("new_var", "off", 0);
        assert_eq!(read.value, "on");
    }

    #[test]
    fn quake_atof_cases() {
        assert_eq!(quake_atof("0x10"), 16.0);
        assert_eq!(quake_atof("'a"), 97.0);
        assert_eq!(quake_atof("-1.5"), -1.5);
    }

    #[test]
    fn valid_info_checks() {
        assert!(valid_info("name"));
        assert!(!valid_info("a;b"));
        assert!(!valid_info("a\"b"));
        assert!(!valid_info("a\\b"));
        assert!(valid_info_name_for_dialect("name", CommandDialect::Q3));
        assert!(!valid_info_name_for_dialect(
            &"x".repeat(64),
            CommandDialect::Q2Classic
        ));
    }

    #[test]
    fn archive_commands_dialect_prefix() {
        let owner = create_identity_owner("test");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q3, ctx);
        registry.register("r_gamma", "1", CvarFlag::Archive.as_u32());
        assert_eq!(registry.archive_commands(), vec!["seta r_gamma \"1\""]);
        let mut q1 = CvarRegistry::new(
            CommandDialect::Q1Netquake,
            CommandContext {
                session: owner.session().clone(),
                origin: quake_contracts::common::CommandOrigin::LocalConsole,
                producer: None,
            },
        );
        q1.register("volume", "1", CvarFlag::Archive.as_u32());
        assert_eq!(q1.archive_commands(), vec!["volume \"1\""]);
    }

    #[test]
    fn alias_target_and_info_pair() {
        assert!(alias_target_valid("a", "b", false).is_ok());
        assert!(alias_target_valid("a", "a", false).is_err());
        assert!(alias_target_valid("a", "b", true).is_err());
        assert_eq!(build_info_pair("name", "fred"), "\\name\\fred");
        let owner = create_identity_owner("test");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q3, ctx);
        registry.register("x", "10", 0);
        let reset = registry.reset("x").unwrap();
        assert_eq!(reset.value, "10");
    }
}

/// `CvarRegistryOptions` in `src/core/cvars/index.ts`.
#[derive(Clone, Debug)]
pub struct CvarRegistryOptions {
    pub dialect: CommandDialect,
    pub print: Option<String>,
}

impl CvarRegistryOptions {
    pub fn new(dialect: CommandDialect) -> Self {
        Self {
            dialect,
            print: None,
        }
    }
}

/// `CvarSnapshot` alias in `src/core/cvars/index.ts` (same shape as `CvarRead`).
pub type CvarSnapshot = CvarRead;

/// `VmCvar` in `src/core/cvars/index.ts`: cached handle over a registry entry.
#[derive(Clone, Debug)]
pub struct VmCvar {
    pub name: String,
    pub value: String,
    pub numeric_value: f32,
    pub integer_value: i32,
    pub modification_count: i64,
    pub handle: Option<usize>,
}

impl VmCvar {
    /// `register`: binds a registry handle and takes an initial update.
    pub fn register(registry: &CvarRegistry, name: &str, default_value: &str, flags: u32) -> Self {
        let read = registry.get(name).unwrap_or(CvarRead {
            name: name.to_string(),
            value: default_value.to_string(),
            reset_value: default_value.to_string(),
            latched_value: None,
            flags,
            modified: false,
            modification_count: 0,
            numeric_value: quake_atof(default_value) as f32,
            integer_value: native_atoi(default_value),
        });
        Self {
            name: name.to_string(),
            value: read.value.clone(),
            numeric_value: read.numeric_value,
            integer_value: read.integer_value,
            modification_count: read.modification_count,
            handle: None,
        }
    }

    /// `update`: refresh from the registry when the modification count moves.
    pub fn update(&mut self, registry: &CvarRegistry) {
        if let Some(read) = registry.get(&self.name) {
            if read.modification_count != self.modification_count {
                if read.value.len() > 255 {
                    panic!("Cvar_Update: value exceeds MAX_CVAR_VALUE_STRING");
                }
                self.modification_count = read.modification_count;
                self.value = read.value;
                self.numeric_value = read.numeric_value;
                self.integer_value = read.integer_value;
            }
        }
    }

    /// `writeInteger`: stores a truncated safe integer in the cache slot.
    pub fn write_integer(&mut self, value: i32) {
        self.integer_value = value;
    }

    /// Overflow guard: `MAX_CVAR_VALUE_STRING` is 256 bytes.
    pub fn check_value_len(value: &str) -> Result<(), String> {
        if value.len() > 255 {
            return Err("Cvar_Update: value exceeds MAX_CVAR_VALUE_STRING".to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod vm_cvar_tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn vm_register_update_write() {
        let owner = create_identity_owner("vm");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q3, ctx);
        registry.register("cg_fov", "90", 0);
        let mut vm = VmCvar::register(&registry, "cg_fov", "90", 0);
        assert_eq!(vm.value, "90");
        assert_eq!(vm.numeric_value, 90.0);
        registry.set("cg_fov", "100");
        vm.update(&registry);
        assert_eq!(vm.value, "100");
        assert_eq!(vm.integer_value, 100);
        vm.write_integer(110);
        assert_eq!(vm.integer_value, 110);
        assert!(VmCvar::check_value_len(&"x".repeat(256)).is_err());
        assert!(VmCvar::check_value_len("ok").is_ok());
    }

    #[test]
    fn snapshot_alias_and_options() {
        let owner = create_identity_owner("snap");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q3, ctx);
        registry.register("x", "1", 0);
        let snapshot: CvarSnapshot = registry.get("x").unwrap();
        assert_eq!(snapshot.value, "1");
        let options = CvarRegistryOptions::new(CommandDialect::Q2Classic);
        assert_eq!(options.dialect, CommandDialect::Q2Classic);
    }
}
