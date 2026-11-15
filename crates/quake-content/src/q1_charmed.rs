// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 charmed monster kernels. Pure core of
//! `src/content/q1/missionpacks/monsters/charmed-base.ts`.

/// Charmed health.
pub const CHARMED_HEALTH: i32 = 30;
/// Charmed gib threshold.
pub const CHARMED_GIB_HEALTH: i32 = -35;
/// Charm range gate.
pub const CHARM_RANGE_GATE: f64 = 10.0;
/// Charmed species.
pub const CHARMED_SPECIES: [&str; 2] = ["soldier", "zombie"];

/// Gib due by health.
pub fn charmed_gib(health: i32) -> bool {
    health < CHARMED_GIB_HEALTH
}
/// Charm target gate: dead.
pub fn charm_target_dead(health: i32) -> bool {
    health <= 0
}

/// Charmer present when the charmed flag is set (`charm.ts` `charmer`).
pub fn charmer_present(charmed: i32) -> bool {
    charmed != 0
}

/// Distance band driving `huntCharmer` from `findCharmedTarget`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CharmedBand {
    /// Flee the charmer (distance under 120).
    HuntFlee,
    /// Hunt the charmer (distance over 200).
    Hunt,
    /// Search for a target in between.
    Search,
}

/// `findCharmedTarget` distance bands.
pub fn charmed_band(distance: f64) -> CharmedBand {
    if distance < 120.0 {
        CharmedBand::HuntFlee
    } else if distance > 200.0 {
        CharmedBand::Hunt
    } else {
        CharmedBand::Search
    }
}

/// Target range gate shared by charmed and hipnotic targeting.
pub fn target_too_far(distance: f64) -> bool {
    distance >= 1000.0
}

/// Hipnotic field-of-view gate: beyond 120, a target outside the
/// forward cone (dot at most 0.3) is rejected unless it is hostile
/// and closer than 500.
pub fn hipnotic_fov_reject(distance: f64, dot: f64, hostile_active: bool) -> bool {
    if distance < 120.0 {
        return false;
    }
    (distance >= 500.0 || !hostile_active) && dot <= 0.3
}

#[cfg(test)]
mod q1_charmed_tests {
    use super::*;

    #[test]
    fn health() {
        assert_eq!(CHARMED_HEALTH, 30);
        assert_eq!(CHARMED_GIB_HEALTH, -35);
        assert!(charmed_gib(-36));
        assert!(!charmed_gib(-35));
        assert_eq!(CHARM_RANGE_GATE, 10.0);
        assert_eq!(CHARMED_SPECIES, ["soldier", "zombie"]);
    }

    #[test]
    fn targets() {
        assert!(charm_target_dead(0));
        assert!(charm_target_dead(-10));
        assert!(!charm_target_dead(1));
    }

    #[test]
    fn charm_bands() {
        assert!(charmer_present(1));
        assert!(!charmer_present(0));
        assert_eq!(charmed_band(100.0), CharmedBand::HuntFlee);
        assert_eq!(charmed_band(120.0), CharmedBand::Search);
        assert_eq!(charmed_band(200.0), CharmedBand::Search);
        assert_eq!(charmed_band(201.0), CharmedBand::Hunt);
        assert!(target_too_far(1000.0));
        assert!(!target_too_far(999.0));
        assert!(!hipnotic_fov_reject(100.0, -1.0, false));
        assert!(hipnotic_fov_reject(120.0, 0.3, false));
        assert!(!hipnotic_fov_reject(120.0, 0.31, false));
        assert!(!hipnotic_fov_reject(499.0, 0.0, true));
        assert!(hipnotic_fov_reject(500.0, 0.0, true));
    }
}
