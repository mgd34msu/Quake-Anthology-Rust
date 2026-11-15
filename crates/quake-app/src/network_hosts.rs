// SPDX-License-Identifier: GPL-2.0-or-later
//! Application network host gates.
//! Port of `network-q3.ts`/`network-q1.ts` (source admission subset).

use crate::simulation_runtime::{SourceRuntime, SourceRuntimeKind};

/// `createQ3ApplicationServerHost` source gate.
pub fn q3_host_supported(runtime: &SourceRuntime) -> Result<(), String> {
    match runtime.kind {
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => Ok(()),
        _ => Err("Q3 network requires a Q3 game provider".to_string()),
    }
}

/// `createQ1ApplicationServerHost` source gate.
pub fn q1_host_supported(runtime: &SourceRuntime) -> Result<(), String> {
    match runtime.kind {
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => Ok(()),
        _ => Err("Q1 network requires a Q1 game provider".to_string()),
    }
}

/// Restore requires a saved QVM source.
pub fn restore_requires_qvm(runtime: &SourceRuntime, mode: &str) -> Result<(), String> {
    if mode == "restore" && runtime.kind != SourceRuntimeKind::Q3Qvm {
        return Err("Restored Q3 client authority requires a saved QVM source".to_string());
    }
    Ok(())
}

/// Saved server id retention on restore.
pub fn server_id_valid(mode: &str, server_id: i64, saved: i64) -> Result<(), String> {
    if mode == "restore" && server_id != saved {
        return Err("Restored Q3 client authority must retain the saved server id".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gates() {
        let q3 = SourceRuntime {
            kind: SourceRuntimeKind::Q3,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        assert!(q3_host_supported(&q3).is_ok());
        assert!(q1_host_supported(&q3).is_err());
        assert!(restore_requires_qvm(&q3, "restore").is_err());
        assert!(restore_requires_qvm(&q3, "new").is_ok());
        let qvm = SourceRuntime {
            kind: SourceRuntimeKind::Q3Qvm,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        assert!(restore_requires_qvm(&qvm, "restore").is_ok());
        assert!(server_id_valid("restore", 1, 2).is_err());
        assert!(server_id_valid("restore", 1, 1).is_ok());
    }
}
