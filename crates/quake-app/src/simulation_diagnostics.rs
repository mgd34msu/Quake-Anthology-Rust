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
        let q3 = SourceRuntime {
            kind: SourceRuntimeKind::Q3Qvm,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        assert!(!grant_arsenal(&q3));
        assert_eq!(default_modes().tag, false);
    }
}
