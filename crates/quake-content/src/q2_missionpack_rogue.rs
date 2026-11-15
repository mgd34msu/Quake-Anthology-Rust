// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rogue monster kernels. Pure core of
//! `src/content/q2/missionpacks/monsters/rogue-common.ts`. Duck/dodge state
//! machines and trace stay host-bound.

/// Rogue duck: hold 1s when free; next-duck delay 0.5s; shave 32 off height.
pub const ROGUE_DUCK_HOLD: f64 = 1.0;
pub const ROGUE_DUCK_DELAY: f64 = 0.5;
pub const ROGUE_DUCK_SHAVE: f64 = 32.0;
/// Rogue dodge eta window (0.1..5) and chance 0.25 * (skill + 1).
pub const ROGUE_DODGE_ETA_LOW: f64 = 0.1;
pub const ROGUE_DODGE_ETA_HIGH: f64 = 5.0;
/// Rogue dodge chance by skill.
pub fn rogue_dodge_chance(skill: i32) -> f64 {
    0.25 * (skill + 1) as f64
}
/// Rogue dodge duck height shave (33).
pub const ROGUE_DODGE_SHAVE: f64 = 33.0;
/// Rogue parasite drain muzzle offset.
pub const ROGUE_DRAIN_OFFSET: [f64; 3] = [24.0, 0.0, 6.0];

#[cfg(test)]
mod rogue_tests {
    use super::*;

    #[test]
    fn duck_and_dodge() {
        assert_eq!(ROGUE_DUCK_HOLD, 1.0);
        assert_eq!(ROGUE_DUCK_DELAY, 0.5);
        assert_eq!(ROGUE_DUCK_SHAVE, 32.0);
        assert_eq!(ROGUE_DODGE_ETA_LOW, 0.1);
        assert_eq!(ROGUE_DODGE_ETA_HIGH, 5.0);
        assert_eq!(rogue_dodge_chance(0), 0.25);
        assert_eq!(rogue_dodge_chance(1), 0.5);
        assert_eq!(rogue_dodge_chance(3), 1.0);
        assert_eq!(ROGUE_DODGE_SHAVE, 33.0);
        assert_eq!(ROGUE_DRAIN_OFFSET, [24.0, 0.0, 6.0]);
    }
}
