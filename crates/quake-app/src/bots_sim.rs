// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared bot world shell.
//! Port of `src/app/bootstrap/simulation/bot-world.ts`
//! (`createSharedBotWorld` gate subset).

use crate::simulation_runtime::{SourceRuntime, SourceRuntimeKind};

/// Bot world requires an admitted Q1 or Q2 source.
pub fn bot_world_supported(runtime: &SourceRuntime) -> Result<(), String> {
    match runtime.kind {
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Q2
        | SourceRuntimeKind::Q2NativeClassic
        | SourceRuntimeKind::Q2NativeRerelease => Ok(()),
        _ => Err("Shared bot observations require an admitted Q1 or Q2 world".to_string()),
    }
}

/// Bot client slot gate: slots below max clients are valid.
pub fn bot_slot_valid(slot: usize, max_clients: usize) -> bool {
    slot < max_clients
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_gate() {
        let q3 = SourceRuntime {
            kind: SourceRuntimeKind::Q3,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        assert!(bot_world_supported(&q3).is_err());
        let q1 = SourceRuntime {
            kind: SourceRuntimeKind::Q1,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        assert!(bot_world_supported(&q1).is_ok());
        assert!(bot_slot_valid(0, 1));
        assert!(!bot_slot_valid(1, 1));
    }
}
