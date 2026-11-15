// SPDX-License-Identifier: GPL-2.0-or-later
//! Seat input profile.
//! Port of `src/app/bootstrap/startup-input-profile.ts`
//! (`StartupInputProfile`):

//! baseline tracking only.

/// Binding count limit per seat profile.
pub const SEAT_BINDINGS_MAX: usize = 256;

/// `StartupInputProfile` baselines.
#[derive(Clone, Debug, Default)]
pub struct StartupInputProfile {
    pub baseline_bindings: Vec<String>,
    pub baseline_tuning: Vec<String>,
    pub bind_local: bool,
    pub layered: bool,
}

impl StartupInputProfile {
    pub fn retained(bindings: &[String], tuning: &[String], layered: bool) -> Self {
        Self {
            baseline_bindings: bindings.to_vec(),
            baseline_tuning: tuning.to_vec(),
            bind_local: false,
            layered,
        }
    }

    /// Binding count check.
    pub fn check_bindings(&self, bindings: &[String]) -> Result<(), String> {
        if bindings.len() > SEAT_BINDINGS_MAX {
            return Err("seat binding overflow".to_string());
        }
        Ok(())
    }

    pub fn dirty(&self, bindings: &[String]) -> bool {
        self.baseline_bindings != bindings
    }

    pub fn tuning_dirty(&self, tuning: &[String]) -> bool {
        self.baseline_tuning != tuning
    }
}

/// `movementDialect` from `input.ts` (movement/network fallback).
pub fn movement_dialect(movement: &str, network: Option<&str>) -> &'static str {
    match (movement, network) {
        (_, Some("qw-client")) => "q1-quakeworld",
        ("q1", _) => "q1-netquake",
        ("q2", _) => "q2-classic",
        _ => "q3",
    }
}

/// `movementDialect` execution override: native Q2 APIs.
pub fn movement_dialect_for_api(api_kind: &str) -> Option<&'static str> {
    match api_kind {
        "q2-rerelease-game" => Some("q2-rerelease"),
        "q2-classic-game" => Some("q2-classic"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialect_selection() {
        assert_eq!(movement_dialect("q1", None), "q1-netquake");
        assert_eq!(movement_dialect("q2", None), "q2-classic");
        assert_eq!(movement_dialect("q3", Some("qw-client")), "q1-quakeworld");
        assert_eq!(movement_dialect("q3", None), "q3");
        assert_eq!(movement_dialect_for_api("q2-rerelease-game"), Some("q2-rerelease"));
        assert_eq!(movement_dialect_for_api("unknown"), None);
    }

    #[test]
    fn input_profile() {
        let profile = StartupInputProfile::retained(
            &["a".to_string()],
            &["t".to_string()],
            true,
        );
        assert!(profile.layered);
        assert!(!profile.bind_local);
        assert!(!profile.dirty(&["a".to_string()]));
        assert!(profile.dirty(&["b".to_string()]));
        assert!(profile.tuning_dirty(&["u".to_string()]));
        assert!(profile.check_bindings(&["a".to_string()]).is_ok());
        assert!(profile.check_bindings(&vec!["a".to_string(); 257]).is_err());
    }
}
