// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 source cvars.
//! Port of `src/app/bootstrap/q1-source-cvars.ts` (`cloneQ1SourceCvars`,
//! `registerQ1BotControls`).
//!
//! `cloneQ1SourceCvars` stages a fresh registry with the source's
//! dialect and context and restores the source's world-transfer state
//! (`capture_world_transfer_state` / `restore_save_state`).

use quake_core::cvars::CvarRegistry;

/// `cloneQ1SourceCvars`: a staged world owns fresh storage while
/// retaining source declarations and console-created variables.
pub fn clone_q1_source_cvars(source: &CvarRegistry) -> CvarRegistry {
    let mut candidate = CvarRegistry::new(source.dialect, source.context.clone());
    candidate
        .restore_save_state(&source.capture_world_transfer_state())
        .expect("Q1 source clone restores same-dialect world-transfer state");
    candidate
}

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
