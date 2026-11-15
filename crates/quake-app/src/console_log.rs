// SPDX-License-Identifier: GPL-2.0-or-later
//! Console log cvar registration.
//! Port of `src/app/bootstrap/console-log.ts` (`registerConsoleLogCvar`).
//!
//! Quake II and Quake III keep the `logfile` variable; Q1 dialects and
//! registries that already have it are untouched.

use quake_contracts::common::CommandDialect;
use quake_core::cvars::{CvarFlag, CvarRegistry};

/// `registerConsoleLogCvar`.
pub fn register_console_log_cvar(cvars: &mut CvarRegistry) {
    let is_q1 = matches!(
        cvars.dialect,
        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
    );
    if is_q1 || cvars.get("logfile").is_some() {
        return;
    }
    let is_q2 = matches!(
        cvars.dialect,
        CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
    );
    cvars.register("logfile", "0", if is_q2 { 0 } else { CvarFlag::Temporary.as_u32() });
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;

    fn registry(dialect: CommandDialect) -> CvarRegistry {
        let owner = create_identity_owner("test");
        CvarRegistry::new(
            dialect,
            CommandContext {
                session: owner.session().clone(),
                origin: CommandOrigin::LocalConsole,
                producer: None,
            },
        )
    }

    #[test]
    fn skips_q1_dialects() {
        let mut cvars = registry(CommandDialect::Q1Netquake);
        register_console_log_cvar(&mut cvars);
        assert!(cvars.get("logfile").is_none());
        let mut cvars = registry(CommandDialect::Q1Quakeworld);
        register_console_log_cvar(&mut cvars);
        assert!(cvars.get("logfile").is_none());
    }

    #[test]
    fn registers_for_q2_and_q3() {
        let mut cvars = registry(CommandDialect::Q2Classic);
        register_console_log_cvar(&mut cvars);
        assert_eq!(cvars.get("logfile").map(|c| c.value), Some("0".to_string()));
        let mut cvars = registry(CommandDialect::Q3);
        register_console_log_cvar(&mut cvars);
        assert_eq!(cvars.get("logfile").map(|c| c.value), Some("0".to_string()));
    }

    #[test]
    fn keeps_existing_logfile() {
        let mut cvars = registry(CommandDialect::Q3);
        cvars.register("logfile", "2", 0);
        register_console_log_cvar(&mut cvars);
        assert_eq!(cvars.get("logfile").map(|c| c.value), Some("2".to_string()));
    }
}
