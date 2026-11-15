// SPDX-License-Identifier: GPL-2.0-or-later
//! Swept provider step.
//! Port of `src/movement/*/provider.ts` + `swept.ts` integration.

use quake_contracts::math::Vec3;

use crate::constants::PhysicsPreset;
use crate::slide::{slide_clip, slide_move};
use crate::step::{air_step, Q1_MOVE_WALK};

/// Swept step: air/water choice, gravity, slide against normals.
pub fn swept_step(
    origin: Vec3,
    velocity: Vec3,
    wish: Vec3,
    wish_speed: f32,
    preset: &PhysicsPreset,
    frame_seconds: f32,
    on_ground: bool,
    in_water: bool,
    normals: &[Vec3],
) -> (Vec3, Vec3) {
    let stepped = if in_water {
        let len = (wish.x * wish.x + wish.y * wish.y + wish.z * wish.z).sqrt();
        let dir = if len > 0.0 {
            Vec3 {
                x: wish.x / len,
                y: wish.y / len,
                z: wish.z / len,
            }
        } else {
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            }
        };
        crate::providers::water_step(velocity, dir, wish_speed, preset, frame_seconds)
    } else {
        air_step(
            velocity,
            wish,
            wish_speed,
            preset,
            frame_seconds,
            on_ground,
            Q1_MOVE_WALK,
        )
    };
    let _ = origin;
    let (slid, _) = if normals.is_empty() {
        (stepped, 0)
    } else {
        slide_move(stepped, normals, 4)
    };
    let with_gravity = crate::step::apply_gravity(slid, preset, frame_seconds);
    let next_origin = Vec3 {
        x: origin.x + with_gravity.x * frame_seconds,
        y: origin.y + with_gravity.y * frame_seconds,
        z: origin.z + with_gravity.z * frame_seconds,
    };
    let _ = slide_clip;
    (next_origin, with_gravity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec3;

    #[test]
    fn integrates_origin() {
        let preset = PhysicsPreset::q1();
        let (origin, velocity) = swept_step(
            vec3(0.0, 0.0, 0.0),
            vec3(100.0, 0.0, 0.0),
            vec3(0.0, 0.0, 0.0),
            0.0,
            &preset,
            0.1,
            true,
            false,
            &[],
        );
        assert!(velocity.z < 0.0);
        assert!(origin.x > 0.0 || velocity.x == 0.0);
    }
}
