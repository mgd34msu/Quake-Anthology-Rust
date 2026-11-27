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
