// SPDX-License-Identifier: GPL-2.0-or-later
//! Startup rule resolution.
//! Port of `src/app/bootstrap/startup-source.ts` (`resolveStartupRules`
//! cvar/kernel rules).

use quake_contracts::common::CommandDialect;

/// Explicit rule switches from startup options.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ExplicitRules {
    pub skill: bool,
    pub mode: bool,
    pub capacity: bool,
}

/// Startup mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupMode {
    Singleplayer,
    Deathmatch,
    Coop,
}

impl StartupMode {
    /// Name as the source uses it.
    pub fn name(self) -> &'static str {
        match self {
            StartupMode::Singleplayer => "singleplayer",
            StartupMode::Deathmatch => "deathmatch",
            StartupMode::Coop => "coop",
        }
    }
}

/// Cvar values snapshot used by the resolver.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StartupCvars {
    pub g_gametype: f64,
    pub deathmatch: f64,
    pub coop: f64,
    pub capacity: f64,
    pub skill: f64,
}

/// Derive the startup mode.
///
/// Explicit options win; otherwise Q3 reads g_gametype and the other
/// dialects read deathmatch/coop.
pub fn startup_mode(dialect: &CommandDialect, cvars: &StartupCvars, explicit: Option<StartupMode>) -> StartupMode {
    if let Some(mode) = explicit {
        return mode;
    }
    match dialect {
        CommandDialect::Q3 => {
            if cvars.g_gametype == 2.0 {
                StartupMode::Singleplayer
            } else {
                StartupMode::Deathmatch
            }
        }
        _ => {
            if cvars.deathmatch != 0.0 {
                StartupMode::Deathmatch
            } else if cvars.coop != 0.0 {
                StartupMode::Coop
            } else {
                StartupMode::Singleplayer
            }
        }
    }
}

/// Clamp the skill cvar to [0,3] as an integer.
pub fn startup_skill(skill: f64) -> Result<i64, String> {
    let clamped = (skill.floor() as i64).clamp(0, 3);
    if !(0..=3).contains(&clamped) {
        return Err("Invalid source startup difficulty".to_string());
    }
    Ok(clamped)
}

/// Q2 native capacity floor for tiny requests.
pub fn startup_native_capacity(dialect: &CommandDialect, requested: i64, mode: StartupMode) -> i64 {
    if matches!(dialect, CommandDialect::Q2Classic | CommandDialect::Q2Rerelease) && requested <= 1 {
        match mode {
            StartupMode::Deathmatch => 8,
            StartupMode::Coop => 4,
            StartupMode::Singleplayer => requested,
        }
    } else {
        requested
    }
}

/// Requested capacity: explicit default, positive cvar, or caller capacity.
pub fn startup_requested_capacity(cvar_value: f64, default_capacity: i64, explicit: bool) -> i64 {
    if explicit || cvar_value <= 0.0 {
        default_capacity
    } else {
        cvar_value as i64
    }
}

/// Final client capacity, validated to [1, 64].
pub fn startup_max_clients(dedicated: bool, seats: i64, native_capacity: f64) -> Result<i64, String> {
    let max_clients = (if dedicated { 1 } else { seats }).max(native_capacity.trunc() as i64);
    if (1..=64).contains(&max_clients) {
        Ok(max_clients)
    } else {
        Err("Source startup client capacity must be between 1 and 64".to_string())
    }
}

/// Capacity cvar name for a dialect.
pub fn capacity_cvar_name(dialect: &CommandDialect) -> &'static str {
    match dialect {
        CommandDialect::Q3 => "sv_maxclients",
        _ => "maxclients",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cvars() -> StartupCvars {
        StartupCvars {
            g_gametype: 0.0,
            deathmatch: 0.0,
            coop: 0.0,
            capacity: 0.0,
            skill: 1.0,
        }
    }

    #[test]
    fn q3_mode_from_gametype() {
        let mut c = cvars();
        c.g_gametype = 2.0;
        assert_eq!(startup_mode(&CommandDialect::Q3, &c, None), StartupMode::Singleplayer);
        c.g_gametype = 0.0;
        assert_eq!(startup_mode(&CommandDialect::Q3, &c, None), StartupMode::Deathmatch);
        assert_eq!(
            startup_mode(&CommandDialect::Q3, &c, Some(StartupMode::Coop)),
            StartupMode::Coop
        );
    }

    #[test]
    fn non_q3_mode_from_dm_coop() {
        let mut c = cvars();
        c.deathmatch = 1.0;
        assert_eq!(startup_mode(&CommandDialect::Q1Netquake, &c, None), StartupMode::Deathmatch);
        c.deathmatch = 0.0;
        c.coop = 1.0;
        assert_eq!(startup_mode(&CommandDialect::Q1Netquake, &c, None), StartupMode::Coop);
        c.coop = 0.0;
        assert_eq!(startup_mode(&CommandDialect::Q1Netquake, &c, None), StartupMode::Singleplayer);
    }

    #[test]
    fn capacity_rules() {
        assert_eq!(startup_native_capacity(&CommandDialect::Q2Classic, 1, StartupMode::Deathmatch), 8);
        assert_eq!(startup_native_capacity(&CommandDialect::Q2Classic, 1, StartupMode::Coop), 4);
        assert_eq!(startup_native_capacity(&CommandDialect::Q3, 1, StartupMode::Deathmatch), 1);
        assert_eq!(startup_requested_capacity(0.0, 8, false), 8);
        assert_eq!(startup_requested_capacity(16.0, 8, true), 8);
        assert_eq!(startup_requested_capacity(16.0, 8, false), 16);
        assert_eq!(startup_max_clients(false, 1, 8.0).unwrap(), 8);
        assert_eq!(startup_max_clients(true, 5, 8.0).unwrap(), 8);
        assert_eq!(startup_max_clients(false, 1, 0.0).unwrap(), 1);
        assert!(startup_max_clients(false, 0, 0.0).is_err());
        assert!(startup_max_clients(false, 1, 100.0).is_err());
    }

    #[test]
    fn skill_and_names() {
        assert_eq!(startup_skill(1.9).unwrap(), 1);
        assert_eq!(startup_skill(-3.0).unwrap(), 0);
        assert_eq!(capacity_cvar_name(&CommandDialect::Q3), "sv_maxclients");
        assert_eq!(capacity_cvar_name(&CommandDialect::Q1Netquake), "maxclients");
    }
}
