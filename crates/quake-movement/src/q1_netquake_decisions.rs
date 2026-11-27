// SPDX-License-Identifier: GPL-2.0-or-later
//! NetQuake frame-prep pure decisions.
//! Pure core of `src/movement/q1/netquake.ts` (`NetQuakeMove.prepare`
//! sanitize/clamp, flight promotion, gravity impulse) and the
//! `seconds()` helper in `src/movement/q1/common.ts`.
//!
//! Physics branches (walk/fly/step water transitions) stay host-side.

use crate::constants::{Q1_MOVE_FLY, Q1_MOVE_WALK};

/// Default velocity cap (`options.maxVelocity ?? 2000`).
pub const DEFAULT_MAX_VELOCITY: f64 = 2000.0;

/// Milliseconds to seconds.
pub fn milliseconds_to_seconds(milliseconds: f64) -> f64 {
    milliseconds / 1000.0
}

/// Sanitized coordinate: non-finite becomes 0.
pub fn sanitize_coordinate(value: f64) -> f64 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

/// Sanitized + clamped velocity component.
pub fn clamp_velocity(value: f64, max_velocity: f64) -> f64 {
    let coordinate = sanitize_coordinate(value);
    (-max_velocity).max(max_velocity.min(coordinate))
}

/// Flight promotion: walking players with flight and health fly.
pub fn flight_move_type(move_type: i32, flight: bool, health: i32) -> i32 {
    if flight && health > 0 && move_type == Q1_MOVE_WALK as i32 {
        Q1_MOVE_FLY as i32
    } else {
        move_type
    }
}

/// Entity gravity factor: 0 means 1.
pub fn entity_gravity_factor(entity_gravity: f64) -> f64 {
    if entity_gravity == 0.0 {
        1.0
    } else {
        entity_gravity
    }
}

/// Per-frame gravity velocity loss.
pub fn gravity_impulse(
    entity_gravity: f64,
    gravity_multiplier: f64,
    base_gravity: f64,
    frame_seconds: f64,
) -> f64 {
    entity_gravity_factor(entity_gravity) * gravity_multiplier * base_gravity * frame_seconds
}

/// `accelerate` in `src/movement/q1/netquake.ts` (`NetQuakeMove`):
/// ground accelerates toward `speed` along `direction`; air is capped
/// at 30 units/s along the normalized direction. Both branches use the
/// same `accelerate` parameter, as in the source. The edge-friction
/// trace inside `friction` stays host-side; this takes the effective
/// friction the caller selected.
pub fn accelerate(
    velocity: [f64; 3],
    direction: [f64; 3],
    speed: f64,
    accelerate_coeff: f64,
    frame_seconds: f64,
    air: bool,
) -> [f64; 3] {
    let (unit, wish) = if air {
        let length = (direction[0] * direction[0]
            + direction[1] * direction[1]
            + direction[2] * direction[2])
            .sqrt();
        if length == 0.0 {
            return velocity;
        }
        (
            [
                direction[0] / length,
                direction[1] / length,
                direction[2] / length,
            ],
            length.min(30.0),
        )
    } else {
        (direction, speed)
    };
    let along = velocity[0] * unit[0] + velocity[1] * unit[1] + velocity[2] * unit[2];
    let add = wish - along;
    if add <= 0.0 {
        return velocity;
    }
    let accel = add.min(accelerate_coeff * speed * frame_seconds);
    [
        velocity[0] + accel * unit[0],
        velocity[1] + accel * unit[1],
        velocity[2] + accel * unit[2],
    ]
}

/// Wish-cap shared by the fly, air, and alternate-noclip paths:
/// longer wishes are scaled to `max_speed`; shorter ones pass through.
/// Returns the (possibly scaled) wish and its speed.
pub fn cap_wish(wish: [f64; 3], max_speed: f64) -> ([f64; 3], f64) {
    let length = (wish[0] * wish[0] + wish[1] * wish[1] + wish[2] * wish[2]).sqrt();
    if length > max_speed {
        let scale = max_speed / length;
        (
            [wish[0] * scale, wish[1] * scale, wish[2] * scale],
            max_speed,
        )
    } else {
        (wish, length)
    }
}

/// Fly shaping shared by `waterMove` (the fly branch) and Ladder
/// (`ladderMove`): full-length friction decay, then acceleration
/// toward the wish direction at `wish_speed`.
pub fn fly_shaping(
    velocity: [f64; 3],
    wish: [f64; 3],
    wish_speed: f64,
    friction: f64,
    accelerate_coeff: f64,
    frame_seconds: f64,
) -> [f64; 3] {
    let speed =
        (velocity[0] * velocity[0] + velocity[1] * velocity[1] + velocity[2] * velocity[2]).sqrt();
    let mut velocity = velocity;
    let mut new_speed = 0.0;
    if speed != 0.0 {
        new_speed = (speed - frame_seconds * speed * friction).max(0.0);
        let scale = new_speed / speed;
        velocity = [
            velocity[0] * scale,
            velocity[1] * scale,
            velocity[2] * scale,
        ];
    }
    if wish_speed == 0.0 {
        return velocity;
    }
    let add = wish_speed - new_speed;
    if add <= 0.0 {
        return velocity;
    }
    let length = (wish[0] * wish[0] + wish[1] * wish[1] + wish[2] * wish[2]).sqrt();
    if length == 0.0 {
        return velocity;
    }
    let accel = add.min(accelerate_coeff * wish_speed * frame_seconds);
    velocity = [
        velocity[0] + accel * wish[0] / length,
        velocity[1] + accel * wish[1] / length,
        velocity[2] + accel * wish[2] / length,
    ];
    velocity
}

/// View roll in `clientThink`: proportional inside `roll_speed`,
/// clamped outside, doubled in magnitude by the source factor of 4.
pub fn client_roll(side: f64, roll_speed: f64, roll_angle: f64) -> f64 {
    let sign = if side < 0.0 { -1.0 } else { 1.0 };
    let magnitude = if side.abs() < roll_speed {
        side.abs() * roll_angle / roll_speed
    } else {
        roll_angle
    };
    magnitude * sign * 4.0
}

/// `friction` in `src/movement/q1/netquake.ts`, math only: horizontal
/// speed decays and the velocity is rescaled. No-op at zero speed.
pub fn friction_step(
    velocity: [f64; 3],
    friction: f64,
    stop_speed: f64,
    frame_seconds: f64,
) -> [f64; 3] {
    let speed = (velocity[0] * velocity[0] + velocity[1] * velocity[1]).sqrt();
    if speed == 0.0 {
        return velocity;
    }
    let new_speed = (speed - frame_seconds * speed.max(stop_speed) * friction).max(0.0);
    let scale = new_speed / speed;
    [
        velocity[0] * scale,
        velocity[1] * scale,
        velocity[2] * scale,
    ]
}

/// Horizontal speed magnitude (f32 source trace).
pub fn horizontal_speed(velocity: quake_contracts::math::Vec3) -> f32 {
    let x = velocity.x as f64;
    let y = velocity.y as f64;
    (x * x + y * y).sqrt() as f32
}

/// Non-finite coordinates become 0 (f32 trace values).
pub fn sanitize(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

/// Component clamped to the velocity cap (f32 trace values).
pub fn clamp_component(value: f32, maximum: f32) -> f32 {
    let coordinate = sanitize(value);
    (-maximum).max(maximum.min(coordinate))
}
