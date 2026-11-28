// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 grapple motion.
//! Port of `src/movement/q3/grapple.ts` (`q3GrappleVelocity`).
//!
//! Grapple motion from bg_pmove.c.

use quake_contracts::math::{Bounds, Vec3};
use quake_core::math::{add3, length3, normalize3, scale3, sub3, vec3};

/// Grapple pull speed.
pub const Q3_GRAPPLE_SPEED: f32 = 800.0;

/// Grapple lifetime in milliseconds.
pub const Q3_GRAPPLE_LIFETIME: i64 = 10000;

/// Grapple think interval.
pub const Q3_GRAPPLE_THINK_INTERVAL: i64 = 100;

/// `q3GrappleVelocity`: pull toward the grapple point, scaled by distance.
pub fn q3_grapple_velocity(origin: Vec3, point: Vec3, forward: Vec3) -> Vec3 {
    let pull = sub3(add3(point, scale3(forward, -16.0)), origin);
    let distance = (pull.x * pull.x + pull.y * pull.y + pull.z * pull.z).sqrt() as f32;
    let speed = if distance <= 100.0 {
        (10.0f32 * distance) as f32
    } else {
        Q3_GRAPPLE_SPEED
    };
    scale3(normalize3(pull), speed)
}

/// `q3GrappleTarget`: center of bounds relative to origin.
pub fn q3_grapple_target(origin: Vec3, bounds: &Bounds) -> Vec3 {
    add3(origin, scale3(add3(bounds.min, bounds.max), 0.5))
}

/// Grapple cable endpoints (`{ start, end }` in `q3GrappleCable`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3GrappleCable {
    pub start: Vec3,
    pub end: Vec3,
}

/// `q3GrappleCable`: cable from the view offset to the grapple point;
/// `None` when the start is too close to the point.
/// `view_height` is the `viewHeight` parameter (default `26` in TS).
pub fn q3_grapple_cable(
    origin: Vec3,
    up: Vec3,
    point: Vec3,
    view_height: f32,
) -> Option<Q3GrappleCable> {
    let start = add3(add3(origin, vec3(0.0, 0.0, view_height)), scale3(up, -6.0));
    if length3(sub3(start, point)) < 64.0 {
        None
    } else {
        Some(Q3GrappleCable { start, end: point })
    }
}
