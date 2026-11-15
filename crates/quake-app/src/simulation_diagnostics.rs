// SPDX-License-Identifier: GPL-2.0-or-later
//! Simulation diagnostics shell.
//! Port of `src/app/bootstrap/simulation/diagnostics.ts`
//! (`SimulationDiagnostics` subset: source and grant gates).

use crate::simulation_runtime::{SourceRuntime, SourceRuntimeKind};

/// Match modes view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchModes {
    pub tag: bool,
    pub lmctf: bool,
    pub ctf: bool,
    pub deathball: bool,
}

/// Source family view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceView {
    pub kind: String,
    pub q1_program: Option<String>,
    pub q1_edition: Option<String>,
}

/// `source()`.
pub fn diagnostics_source(runtime: &SourceRuntime) -> SourceView {
    let kind = match runtime.kind {
        SourceRuntimeKind::Loading => "loading",
        SourceRuntimeKind::Quakec => "quakec",
        SourceRuntimeKind::Q1 => "q1",
        SourceRuntimeKind::Q2 => "q2",
        SourceRuntimeKind::Q3 => "q3",
        SourceRuntimeKind::Q3Qvm => "q3-qvm",
        SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => "q2-native",
    }
    .to_string();
    let q1 = runtime.kind == SourceRuntimeKind::Q1;
    SourceView {
        kind,
        q1_program: if q1 { Some(runtime.product.clone()) } else { None },
        q1_edition: if q1 { Some(runtime.edition.clone()) } else { None },
    }
}

/// `grantArsenal`: false when no arsenal applies (non-source runtimes).
pub fn grant_arsenal(runtime: &SourceRuntime) -> bool {
    matches!(
        runtime.kind,
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Q2 | SourceRuntimeKind::Q3
    )
}

/// `q1Services`: the Q1 source services are live only for the Q1 runtime.
pub fn q1_services_available(runtime: &SourceRuntime) -> bool {
    runtime.kind == SourceRuntimeKind::Q1
}

/// Derive match-mode flags from the runtime product token the host supplies.
/// `q1:ctf` / `q2:ctf` hint at CTF, `tag` at team mode, `lmctf` composite.
pub fn modes_for_runtime(runtime: &SourceRuntime) -> MatchModes {
    let token = runtime.product.to_ascii_lowercase();
    MatchModes {
        tag: token.contains("tag"),
        lmctf: token.contains("lmctf"),
        ctf: token.contains("ctf") || token.contains("team"),
        deathball: token.contains("deathball"),
    }
}

/// `selectArsenalWeapon` gate: only when a selected arsenal applies.
pub fn select_arsenal_weapon(runtime: &SourceRuntime, item: &str) -> Result<(), String> {
    if item.is_empty() {
        return Err("Arsenal item is required".to_string());
    }
    if !grant_arsenal(runtime) {
        return Err("No selected arsenal applies".to_string());
    }
    if !item.contains(':') {
        return Err(format!("Unknown arsenal item {item}: expected provider:id"));
    }
    Ok(())
}

/// `movePlayer` gate: Q2 teleport/noclip mutation the TS diagnostics exposes.
pub fn move_player_validation(origin: (f64, f64, f64)) -> Result<(), String> {
    if !origin.0.is_finite() || !origin.1.is_finite() || !origin.2.is_finite() {
        return Err("Movement change origin must be finite".to_string());
    }
    Ok(())
}

/// `recordAttack` provenance envelope: never discards a kill attribution silently.
pub fn record_attack_validation(actor_slot: u32, cause: &str) -> Result<(), String> {
    if cause.is_empty() {
        return Err("Attack provenance cause is required".to_string());
    }
    let _ = actor_slot;
    Ok(())
}

/// Default modes view.
pub fn default_modes() -> MatchModes {
    MatchModes {
        tag: false,
        lmctf: false,
        ctf: false,
        deathball: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_and_grant() {
        let q1 = SourceRuntime {
            kind: SourceRuntimeKind::Q1,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        let view = diagnostics_source(&q1);
        assert_eq!(view.kind, "q1");
        assert_eq!(view.q1_program.as_deref(), Some("id1"));
        assert!(grant_arsenal(&q1));
        assert!(q1_services_available(&q1));
        let q3 = SourceRuntime {
            kind: SourceRuntimeKind::Q3Qvm,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        assert!(!grant_arsenal(&q3));
        assert!(!q1_services_available(&q3));
        assert_eq!(default_modes().tag, false);
    }

    #[test]
    fn modes_and_arsenal_gates() {
        let ctf = SourceRuntime {
            kind: SourceRuntimeKind::Q2,
            product: "q2:ctf-baseq2".to_string(),
            edition: "classic".to_string(),
        };
        let modes = modes_for_runtime(&ctf);
        assert!(modes.ctf);
        assert!(select_arsenal_weapon(&ctf, "q2:weapon/blaster").is_ok());
        assert!(select_arsenal_weapon(&ctf, "bad").is_err());
        let qvm = SourceRuntime {
            kind: SourceRuntimeKind::Q3Qvm,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        assert!(select_arsenal_weapon(&qvm, "q3:weapon/railgun").is_err());
        assert!(move_player_validation((0.0, 0.0, 0.0)).is_ok());
        assert!(move_player_validation((f64::NAN, 0.0, 0.0)).is_err());
        assert!(record_attack_validation(1, "worldspawn").is_ok());
        assert!(record_attack_validation(1, "").is_err());
    }
}
