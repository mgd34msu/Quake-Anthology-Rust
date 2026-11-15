// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 source cvars.
//! Port of `src/app/bootstrap/q1-source-cvars.ts` (`registerQ1BotControls`).
//!
//! `cloneQ1SourceCvars` relies on registry world-transfer state capture,
//! which the Rust registry subset does not model, so only the bot-control
//! registration rule is ported here.

use quake_core::cvars::CvarRegistry;

/// `registerQ1BotControls`: register `bot_minplayers` (default "0") when
/// missing or console-created.
pub fn register_q1_bot_controls(cvars: &mut CvarRegistry) {
    if cvars.get("bot_minplayers").is_none() || cvars.is_console_created("bot_minplayers") {
        cvars.register("bot_minplayers", "0", 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;

    fn registry() -> CvarRegistry {
        let owner = create_identity_owner("test");
        CvarRegistry::new(
            CommandDialect::Q1Netquake,
            CommandContext {
                session: owner.session().clone(),
                origin: CommandOrigin::LocalConsole,
                producer: None,
            },
        )
    }

    #[test]
    fn registers_when_missing() {
        let mut cvars = registry();
        register_q1_bot_controls(&mut cvars);
        assert_eq!(cvars.get("bot_minplayers").map(|c| c.value), Some("0".to_string()));
    }

    #[test]
    fn keeps_existing_value() {
        let mut cvars = registry();
        cvars.register("bot_minplayers", "4", 0);
        register_q1_bot_controls(&mut cvars);
        assert_eq!(cvars.get("bot_minplayers").map(|c| c.value), Some("4".to_string()));
    }
}
