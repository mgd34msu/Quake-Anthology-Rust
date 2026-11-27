// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 slope stepping.
//! Port of the slope/friction in `src/movement/q3/move.ts`.

use quake_contracts::math::Vec3;

use crate::constants::PhysicsPreset;

/// Max slope for walking (unit-normal Z). Steeper slopes slide.
pub const MAX_SLOPE_Z: f32 = 0.7;

/// True when the ground normal is steep enough to slide.
pub fn is_steep_slope(normal: Vec3) -> bool {
    normal.z < MAX_SLOPE_Z
}

/// Friction with slope acceleration (Q3 step).
pub fn slope_friction(
    velocity: Vec3,
    normal: Vec3,
    preset: &PhysicsPreset,
    frame_seconds: f32,
) -> Vec3 {
    let mut out = crate::walk::friction(velocity, preset, frame_seconds, 1.0);
    if is_steep_slope(normal) {
        // Slide down the plane: remove the into-plane component.
        out = crate::walk::clip_velocity(out, normal, 1.001);
    }
    out
}
