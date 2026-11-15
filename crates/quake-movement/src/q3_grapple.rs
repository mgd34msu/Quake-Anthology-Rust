// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 grapple motion.
//! Port of `src/movement/q3/grapple.ts` (`q3GrappleVelocity`).
//!
//! Grapple motion from bg_pmove.c.

use quake_contracts::math::Vec3;
use quake_core::math::{add3, normalize3, scale3, sub3};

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

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }

    #[test]
    fn pulls_toward_point() {
        let origin = v(0.0, 0.0, 0.0);
        let point = v(50.0, 0.0, 0.0);
        let forward = v(1.0, 0.0, 0.0);
        let velocity = q3_grapple_velocity(origin, point, forward);
        // pull = (50-16, 0, 0) = (34, 0, 0); distance 34 <= 100 -> speed 340
        assert_eq!(velocity, v(340.0, 0.0, 0.0));
    }

    #[test]
    fn caps_at_full_speed() {
        let origin = v(0.0, 0.0, 0.0);
        let point = v(200.0, 0.0, 0.0);
        let velocity = q3_grapple_velocity(origin, point, v(0.0, 0.0, 0.0));
        let length = (velocity.x * velocity.x + velocity.y * velocity.y + velocity.z * velocity.z).sqrt();
        assert_eq!(length, Q3_GRAPPLE_SPEED);
    }

    #[test]
    fn zero_pull_is_zero() {
        let origin = v(5.0, 5.0, 5.0);
        // point offset 16 opposite the view direction so pull is zero
        let velocity = q3_grapple_velocity(origin, v(5.0, 5.0, -11.0), v(0.0, 0.0, -1.0));
        assert_eq!(velocity, v(0.0, 0.0, 0.0));
    }
}
