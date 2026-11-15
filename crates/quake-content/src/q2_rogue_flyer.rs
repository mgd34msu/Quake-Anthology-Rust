// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue flyer constants.
//! Port of the constants in
//! `src/content/q2/missionpacks/monsters/flyer.ts`: bounds and
//! kamikaze parameters.

/// Rogue flyer bounds.
pub const FLYER_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 16.0]);

/// Kamikaze mass cutoff.
pub const KAMIKAZE_MASS: f64 = 50.0;

/// Kamikaze trigger distance.
pub const KAMIKAZE_DISTANCE: f64 = 90.0;

/// Kamikaze damage.
pub const KAMIKAZE_DAMAGE: i32 = 50;

/// Move selection by mass.
pub fn flyer_run_move(mass: f64, stand_ground: bool) -> &'static str {
    if mass > KAMIKAZE_MASS {
        "flyer_move_kamikaze"
    } else if stand_ground {
        "flyer_move_stand"
    } else {
        "flyer_move_run"
    }
}

/// Kamikaze check.
pub fn kamikaze_detonates(distance: f64) -> bool {
    distance < KAMIKAZE_DISTANCE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flyer_constants() {
        assert_eq!(FLYER_BOUNDS.1[2], 16.0);
        assert_eq!(flyer_run_move(51.0, false), "flyer_move_kamikaze");
        assert_eq!(flyer_run_move(50.0, true), "flyer_move_stand");
        assert_eq!(flyer_run_move(50.0, false), "flyer_move_run");
        assert!(kamikaze_detonates(89.0));
        assert!(!kamikaze_detonates(90.0));
        assert_eq!(KAMIKAZE_DAMAGE, 50);
    }
}
