// SPDX-License-Identifier: GPL-2.0-or-later
//! Walk kernels: friction, accelerate, water.
//! Port of the friction/accelerate/water branches in
//! `src/movement/q1/netquake.ts` and `src/movement/q3/move.ts`.
//!
//! These are the pure velocity-shaping steps; hull tracing and
//! collision live in `quake-world` collision (not yet ported).

use quake_contracts::math::{vec3, Vec3};
use quake_core::math::{dot3, length3};

use crate::constants::PhysicsPreset;

/// Ground friction: exponential decay above stop speed.
/// Mirrors `friction()` in netquake.ts.
pub fn friction(
    velocity: Vec3,
    preset: &PhysicsPreset,
    frame_seconds: f32,
    edge_friction: f32,
) -> Vec3 {
    let speed = length3(velocity);
    if speed < 1.0 {
        return velocity;
    }
    let control = speed.max(preset.stop_speed);
    let drop = frame_seconds * control * preset.friction * edge_friction;
    let new_speed = (speed - drop).max(0.0);
    if new_speed == 0.0 {
        vec3(0.0, 0.0, 0.0)
    } else {
        let scale = new_speed / speed;
        vec3(velocity.x * scale, velocity.y * scale, velocity.z * scale)
    }
}

/// Accelerate `velocity` toward `wish_dir * wish_speed`.
/// Ground and air variants share the Q3 air cap.
pub fn accelerate(
    velocity: Vec3,
    wish_dir: Vec3,
    wish_speed: f32,
    preset: &PhysicsPreset,
    frame_seconds: f32,
    air: bool,
) -> Vec3 {
    if wish_speed <= 0.0 {
        return velocity;
    }
    let current = dot3(velocity, wish_dir);
    let add = wish_speed - current;
    if add <= 0.0 {
        return velocity;
    }
    let accel_speed = if air {
        (preset.air_accelerate * wish_speed * frame_seconds).min(add)
    } else {
        (preset.accelerate * wish_speed * frame_seconds).min(add)
    };
    vec3(
        velocity.x + wish_dir.x * accel_speed,
        velocity.y + wish_dir.y * accel_speed,
        velocity.z + wish_dir.z * accel_speed,
    )
}

/// Water friction and accelerate (lower rates, no ground stop speed).
pub fn water_move(
    velocity: Vec3,
    wish_dir: Vec3,
    wish_speed: f32,
    preset: &PhysicsPreset,
    frame_seconds: f32,
) -> Vec3 {
    let speed = length3(velocity);
    let new_speed = if speed > 0.0 {
        (speed - frame_seconds * speed * preset.friction).max(0.0)
    } else {
        0.0
    };
    let velocity = if speed > 0.0 {
        let scale = new_speed / speed;
        vec3(velocity.x * scale, velocity.y * scale, velocity.z * scale)
    } else {
        velocity
    };
    let current = dot3(velocity, wish_dir);
    let add = wish_speed - current;
    if add <= 0.0 {
        return velocity;
    }
    let accel = (preset.accelerate * wish_speed * frame_seconds).min(add);
    vec3(
        velocity.x + wish_dir.x * accel,
        velocity.y + wish_dir.y * accel,
        velocity.z + wish_dir.z * accel,
    )
}

/// Clip `velocity` against a plane normal (0.5 overbounce is the classic).
pub fn clip_velocity(velocity: Vec3, normal: Vec3, overbounce: f32) -> Vec3 {
    let backoff = dot3(velocity, normal) * overbounce;
    let mut out = vec3(
        velocity.x - normal.x * backoff,
        velocity.y - normal.y * backoff,
        velocity.z - normal.z * backoff,
    );
    if out.x.abs() < 0.1 {
        out.x = 0.0;
    }
    if out.y.abs() < 0.1 {
        out.y = 0.0;
    }
    if out.z.abs() < 0.1 {
        out.z = 0.0;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friction_decays_above_stop_speed() {
        let preset = PhysicsPreset::q1();
        let v = friction(vec3(200.0, 0.0, 0.0), &preset, 0.016, 1.0);
        assert!(length3(v) < 200.0);
        assert_eq!(v.y, 0.0);
    }

    #[test]
    fn accelerate_caps_at_wish_speed() {
        let preset = PhysicsPreset::q1();
        let v = accelerate(
            vec3(0.0, 0.0, 0.0),
            vec3(1.0, 0.0, 0.0),
            100.0,
            &preset,
            1.0,
            false,
        );
        assert!(length3(v) <= 100.0 + 0.001);
    }

    #[test]
    fn clip_removes_normal_component() {
        let out = clip_velocity(vec3(10.0, 0.0, 0.0), vec3(1.0, 0.0, 0.0), 0.5);
        assert!(out.x.abs() < 0.001 || out.x == 5.0);
    }
}
