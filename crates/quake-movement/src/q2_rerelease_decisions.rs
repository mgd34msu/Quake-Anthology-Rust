// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease categorize pure decisions.
//! Pure core of the rerelease-only branches in
//! `src/movement/q2/rerelease.ts` (`PM_CatagorizePosition` grapple clear,
//! slanted-ground recheck, TEMP_TRICK landing, n64/ducked landing timer).
//!
//! Shared classic branches live in `q2_air_categorize` and `q2_masks`.

use crate::q2_masks::{PMF_DUCKED, PMF_TIME_LAND, PMF_TIME_TRICK};

/// TIME_TRICK timer duration.
pub const TRICK_TIME: i32 = 64;
/// Landing timer when n64 or ducked.
pub const LAND_TIME_N64: i32 = 128;

/// Ground cleared while rising fast or while grappling.
pub fn clears_ground_on_rise(velocity_z: f64, grapple: bool) -> bool {
    velocity_z > 180.0 || grapple
}

/// Slanted-ground verdict after the secondary slant trace. Returns whether
/// the ground still counts as slanted (and therefore rejectable).
pub fn slanted_ground(
    fraction: f64,
    normal_z: f64,
    slant_fraction: f64,
    slant_start_solid: bool,
) -> bool {
    if !(fraction < 1.0 && normal_z < 0.7) {
        return false;
    }
    // Secondary trace along the plane normal: a clean hit clears the slant.
    !(slant_fraction < 1.0 && !slant_start_solid)
}

/// Ground accept for the rerelease categorization.
pub fn ground_accepts(fraction: f64, slanted: bool, start_solid: bool) -> bool {
    if fraction == 1.0 {
        return false;
    }
    !(slanted && !start_solid)
}

/// TIME_TRICK landing: fast fall onto a flat surface while not ducked,
/// classic physics only. Returns `(flag, timer)` when it applies.
pub fn trick_landing(
    n64_physics: bool,
    velocity_z: f64,
    normal_z: f64,
    ducked: bool,
) -> Option<(i32, i32)> {
    if !n64_physics && velocity_z >= 100.0 && normal_z >= 0.9 && !ducked {
        Some((PMF_TIME_TRICK, TRICK_TIME))
    } else {
        None
    }
}

/// Landing timer on becoming grounded: n64 or ducked forces 128.
pub fn landing_timer(n64_physics: bool, ducked: bool) -> Option<(i32, i32)> {
    if n64_physics || ducked {
        Some((PMF_TIME_LAND, LAND_TIME_N64))
    } else {
        None
    }
}

/// Whether the ducked flag is set (helper for callers holding raw flags).
pub fn is_ducked(flags: i32) -> bool {
    flags & PMF_DUCKED != 0
}

/// Air-branch acceleration choice: nonzero `airaccel` selects the air
/// kernel, otherwise ground accelerate with accel 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AirChoice {
    Air(f64),
    Ground(i32),
}

pub fn air_choice(airaccel: f64) -> AirChoice {
    if airaccel != 0.0 {
        AirChoice::Air(airaccel)
    } else {
        AirChoice::Ground(1)
    }
}

/// Gravity applies to air vertical velocity unless grappling.
pub fn air_gravity_applies(grapple: bool) -> bool {
    !grapple
}

/// Air vertical velocity after gravity (unchanged when grappling).
pub fn air_vertical(velocity_z: f64, gravity: f64, frametime: f64, grapple: bool) -> f64 {
    if grapple {
        velocity_z
    } else {
        velocity_z - gravity * frametime
    }
}

#[cfg(test)]
mod q2_rerelease_decisions_tests {
    use super::*;

    #[test]
    fn grapple_and_rise() {
        assert!(clears_ground_on_rise(200.0, false));
        assert!(clears_ground_on_rise(0.0, true));
        assert!(!clears_ground_on_rise(0.0, false));
    }

    #[test]
    fn slant_recheck() {
        // Not steep: never slanted.
        assert!(!slanted_ground(0.5, 0.9, 0.5, false));
        // No hit: not slanted path.
        assert!(!slanted_ground(1.0, 0.5, 0.5, false));
        // Slant trace cleanly hits: clears the slant.
        assert!(!slanted_ground(0.5, 0.5, 0.5, false));
        // Slant trace misses/start-solid: stays slanted.
        assert!(slanted_ground(0.5, 0.5, 1.0, false));
        assert!(slanted_ground(0.5, 0.5, 0.5, true));
    }

    #[test]
    fn ground_accept() {
        assert!(ground_accepts(0.5, false, false));
        assert!(!ground_accepts(1.0, false, false));
        assert!(!ground_accepts(0.5, true, false));
        assert!(ground_accepts(0.5, true, true));
    }

    #[test]
    fn trick_and_landing() {
        assert_eq!(trick_landing(false, 120.0, 0.95, false), Some((PMF_TIME_TRICK, 64)));
        assert_eq!(trick_landing(true, 120.0, 0.95, false), None);
        assert_eq!(trick_landing(false, 50.0, 0.95, false), None);
        assert_eq!(trick_landing(false, 120.0, 0.8, false), None);
        assert_eq!(trick_landing(false, 120.0, 0.95, true), None);
        assert_eq!(landing_timer(true, false), Some((PMF_TIME_LAND, 128)));
        assert_eq!(landing_timer(false, true), Some((PMF_TIME_LAND, 128)));
        assert_eq!(landing_timer(false, false), None);
        assert!(is_ducked(PMF_DUCKED));
        assert!(!is_ducked(0));
        assert_eq!((TRICK_TIME, LAND_TIME_N64), (64, 128));
    }

    #[test]
    fn air_branch() {
        assert_eq!(air_choice(10.0), AirChoice::Air(10.0));
        assert_eq!(air_choice(0.0), AirChoice::Ground(1));
        assert!(air_gravity_applies(false));
        assert!(!air_gravity_applies(true));
        assert_eq!(air_vertical(100.0, 800.0, 0.016, false), 87.2);
        assert_eq!(air_vertical(100.0, 800.0, 0.016, true), 100.0);
    }
}
