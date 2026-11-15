// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 player step: air move, friction, gravity, jump.
//! Port of `airMove`/`friction`/`accelerate` in
//! `src/movement/q1/netquake.ts`.

use quake_contracts::math::{vec3, Vec3};

use crate::constants::PhysicsPreset;
use crate::walk::{accelerate, friction};

pub const Q1_MOVE_WALK: u32 = 3;
pub const Q1_MOVE_NOCLIP: u32 = 8;
pub const Q1_FLAG_ONGROUND: u32 = 512;

/// One Q1 air step on the ground (friction + ground accelerate)
/// or in the air (air accelerate).
pub fn air_step(
    velocity: Vec3,
    wish: Vec3,
    wish_speed: f32,
    preset: &PhysicsPreset,
    frame_seconds: f32,
    on_ground: bool,
    move_type: u32,
) -> Vec3 {
    if move_type == Q1_MOVE_NOCLIP {
        return wish;
    }
    let length = wish.x * wish.x + wish.y * wish.y + wish.z * wish.z;
    if length == 0.0 {
        if on_ground {
            return friction(velocity, preset, frame_seconds, preset.edge_friction);
        }
        return velocity;
    }
    let mut wish_speed = wish_speed;
    if wish_speed > preset.max_speed {
        wish_speed = preset.max_speed;
    }
    if on_ground {
        let after_friction = friction(velocity, preset, frame_seconds, preset.edge_friction);
        // Ground accelerate uses the normalized wish direction.
        let wish_len = (wish.x * wish.x + wish.y * wish.y + wish.z * wish.z).sqrt();
        let dir = vec3(wish.x / wish_len, wish.y / wish_len, wish.z / wish_len);
        accelerate(
            after_friction,
            dir,
            wish_speed,
            preset,
            frame_seconds,
            false,
        )
    } else {
        let wish_len = (wish.x * wish.x + wish.y * wish.y + wish.z * wish.z).sqrt();
        let dir = if wish_len > 0.0 {
            vec3(wish.x / wish_len, wish.y / wish_len, wish.z / wish_len)
        } else {
            vec3(0.0, 0.0, 0.0)
        };
        // Air accelerate caps by the wish vector itself (Q1 airMove).
        let capped_wish = if wish_len > wish_speed {
            vec3(
                wish.x * (wish_speed / wish_len),
                wish.y * (wish_speed / wish_len),
                wish.z * (wish_speed / wish_len),
            )
        } else {
            wish
        };
        let capped_len = (capped_wish.x * capped_wish.x
            + capped_wish.y * capped_wish.y
            + capped_wish.z * capped_wish.z)
            .sqrt();
        let capped_dir = if capped_len > 0.0 {
            vec3(
                capped_wish.x / capped_len,
                capped_wish.y / capped_len,
                capped_wish.z / capped_len,
            )
        } else {
            vec3(0.0, 0.0, 0.0)
        };
        accelerate(
            velocity,
            capped_dir,
            capped_len,
            preset,
            frame_seconds,
            true,
        )
    }
}

/// Gravity step.
pub fn apply_gravity(velocity: Vec3, preset: &PhysicsPreset, frame_seconds: f32) -> Vec3 {
    vec3(
        velocity.x,
        velocity.y,
        velocity.z - preset.gravity * frame_seconds,
    )
}

/// Jump: only on ground, sets vertical velocity.
pub fn apply_jump(velocity: Vec3, preset: &PhysicsPreset, on_ground: bool) -> Vec3 {
    if !on_ground {
        return velocity;
    }
    vec3(velocity.x, velocity.y, preset.jump_velocity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::friction;

    #[test]
    fn ground_step_decays() {
        let preset = PhysicsPreset::q1();
        let velocity = vec3(200.0, 0.0, 0.0);
        let wish = vec3(0.0, 0.0, 0.0);
        let stepped = air_step(velocity, wish, 0.0, &preset, 0.016, true, Q1_MOVE_WALK);
        let expected = friction(velocity, &preset, 0.016, preset.edge_friction);
        assert_eq!(stepped, expected);
    }

    #[test]
    fn jump_requires_ground() {
        let preset = PhysicsPreset::q1();
        let velocity = vec3(0.0, 0.0, 10.0);
        assert_eq!(apply_jump(velocity, &preset, false), velocity);
        assert_eq!(apply_jump(velocity, &preset, true).z, preset.jump_velocity);
    }

    #[test]
    fn gravity_pulls_down() {
        let preset = PhysicsPreset::q1();
        let velocity = apply_gravity(vec3(0.0, 0.0, 0.0), &preset, 0.1);
        assert!(velocity.z < 0.0);
    }
}
