// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease monster-common kernels. Pure core of
//! `src/content/q2/rerelease/monsters/common.ts`.

/// Chainfist speed.
pub const CHAINFIST_SPEED: f64 = 550.0;
/// Melee mode for 256/512/768/1024.
pub const MELEE_MODES: [i32; 4] = [256, 512, 768, 1024];
/// Chainfist means of death.
pub const CHAINFIST_MEANS: i32 = 20;

/// Chainfist allow: blocked speed 0.
pub fn chainfist_allow(blocked: bool) -> bool {
    !blocked
}
/// Chainfist velocity scale.
pub fn chainfist_scale(blocked: bool) -> f64 {
    if blocked {
        0.0
    } else {
        CHAINFIST_SPEED
    }
}
/// Melee target by level.
pub fn melee_target(z_level: i32) -> i32 {
    let shift = (z_level as f64 / 256.0).floor() as i32;
    MELEE_MODES[shift.clamp(0, 3) as usize]
}
/// Gib check exception: chainfist means.
pub fn gib_means_exception(means: i32) -> bool {
    means == CHAINFIST_MEANS
}
/// Gib due: health below gib health, or dead by chainfist.
pub fn gib_due(health: i32, gib_health: i32, dead: bool, means: i32) -> bool {
    health <= gib_health || (dead && gib_means_exception(means))
}

#[cfg(test)]
mod q2_rerelease_common_tests {
    use super::*;

    #[test]
    fn chainfist() {
        assert_eq!(CHAINFIST_SPEED, 550.0);
        assert!(chainfist_allow(false));
        assert!(!chainfist_allow(true));
        assert_eq!(chainfist_scale(true), 0.0);
        assert_eq!(chainfist_scale(false), 550.0);
        assert_eq!(MELEE_MODES, [256, 512, 768, 1024]);
        assert_eq!(CHAINFIST_MEANS, 20);
    }

    #[test]
    fn melee() {
        assert_eq!(melee_target(0), 256);
        assert_eq!(melee_target(256), 512);
        assert_eq!(melee_target(768), 1024);
        assert_eq!(melee_target(2000), 1024);
        assert_eq!(melee_target(-1), 256);
    }

    #[test]
    fn gibs() {
        assert!(gib_means_exception(20));
        assert!(!gib_means_exception(21));
        assert!(gib_due(-50, -40, false, 0));
        assert!(gib_due(100, -40, true, 20));
        assert!(!gib_due(100, -40, true, 0));
    }
}
