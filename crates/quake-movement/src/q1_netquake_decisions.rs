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
        let length = (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2]).sqrt();
        if length == 0.0 {
            return velocity;
        }
        ([direction[0] / length, direction[1] / length, direction[2] / length], length.min(30.0))
    } else {
        (direction, speed)
    };
    let along = velocity[0] * unit[0] + velocity[1] * unit[1] + velocity[2] * unit[2];
    let add = wish - along;
    if add <= 0.0 {
        return velocity;
    }
    let accel = add.min(accelerate_coeff * speed * frame_seconds);
    [velocity[0] + accel * unit[0], velocity[1] + accel * unit[1], velocity[2] + accel * unit[2]]
}

/// Wish-cap shared by the fly, air, and alternate-noclip paths:
/// longer wishes are scaled to `max_speed`; shorter ones pass through.
/// Returns the (possibly scaled) wish and its speed.
pub fn cap_wish(wish: [f64; 3], max_speed: f64) -> ([f64; 3], f64) {
    let length = (wish[0] * wish[0] + wish[1] * wish[1] + wish[2] * wish[2]).sqrt();
    if length > max_speed {
        let scale = max_speed / length;
        ([wish[0] * scale, wish[1] * scale, wish[2] * scale], max_speed)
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
    let speed = (velocity[0] * velocity[0] + velocity[1] * velocity[1] + velocity[2] * velocity[2]).sqrt();
    let mut velocity = velocity;
    let mut new_speed = 0.0;
    if speed != 0.0 {
        new_speed = (speed - frame_seconds * speed * friction).max(0.0);
        let scale = new_speed / speed;
        velocity = [velocity[0] * scale, velocity[1] * scale, velocity[2] * scale];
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
    let magnitude = if side.abs() < roll_speed { side.abs() * roll_angle / roll_speed } else { roll_angle };
    magnitude * sign * 4.0
}

/// `friction` in `src/movement/q1/netquake.ts`, math only: horizontal
/// speed decays and the velocity is rescaled. No-op at zero speed.
pub fn friction_step(velocity: [f64; 3], friction: f64, stop_speed: f64, frame_seconds: f64) -> [f64; 3] {
    let speed = (velocity[0] * velocity[0] + velocity[1] * velocity[1]).sqrt();
    if speed == 0.0 {
        return velocity;
    }
    let new_speed = (speed - frame_seconds * speed.max(stop_speed) * friction).max(0.0);
    let scale = new_speed / speed;
    [velocity[0] * scale, velocity[1] * scale, velocity[2] * scale]
}

/// Horizontal speed magnitude (f32 source trace).
pub fn horizontal_speed(velocity: quake_contracts::math::Vec3) -> f32 {
    let x = velocity.x as f64;
    let y = velocity.y as f64;
    (x * x + y * y).sqrt() as f32
}

/// Non-finite coordinates become 0 (f32 trace values).
pub fn sanitize(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

/// Component clamped to the velocity cap (f32 trace values).
pub fn clamp_component(value: f32, maximum: f32) -> f32 {
    let coordinate = sanitize(value);
    (-maximum).max(maximum.min(coordinate))
}

#[cfg(test)]
mod q1_netquake_decisions_tests {
    use super::*;
    use crate::constants::{Q1_MOVE_NONE, Q1_MOVE_STEP};

    #[test]
    fn seconds_and_sanitize() {
        assert_eq!(milliseconds_to_seconds(1000.0), 1.0);
        assert_eq!(milliseconds_to_seconds(16.0), 0.016);
        assert_eq!(sanitize_coordinate(12.5), 12.5);
        assert_eq!(sanitize_coordinate(f64::NAN), 0.0);
        assert_eq!(sanitize_coordinate(f64::INFINITY), 0.0);
        assert_eq!(clamp_velocity(3000.0, DEFAULT_MAX_VELOCITY), 2000.0);
        assert_eq!(clamp_velocity(-3000.0, DEFAULT_MAX_VELOCITY), -2000.0);
        assert_eq!(clamp_velocity(f64::NAN, 100.0), 0.0);
        assert_eq!(clamp_velocity(50.0, 100.0), 50.0);
    }

    #[test]
    fn flight_and_gravity() {
        assert_eq!(
            flight_move_type(Q1_MOVE_WALK as i32, true, 100),
            Q1_MOVE_FLY as i32
        );
        assert_eq!(
            flight_move_type(Q1_MOVE_WALK as i32, true, 0),
            Q1_MOVE_WALK as i32
        );
        assert_eq!(
            flight_move_type(Q1_MOVE_STEP as i32, true, 100),
            Q1_MOVE_STEP as i32
        );
        assert_eq!(
            flight_move_type(Q1_MOVE_NONE as i32, false, 100),
            Q1_MOVE_NONE as i32
        );
        assert_eq!(entity_gravity_factor(0.0), 1.0);
        assert_eq!(entity_gravity_factor(0.5), 0.5);
        assert_eq!(gravity_impulse(0.0, 1.0, 800.0, 0.016), 12.8);
        assert_eq!(gravity_impulse(0.5, 1.0, 800.0, 0.02), 8.0);
        assert_eq!(DEFAULT_MAX_VELOCITY, 2000.0);
    }

    #[test]
    fn accelerate_and_friction() {
        let grounded = accelerate([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 100.0, 10.0, 0.1, false);
        assert_eq!(grounded, [100.0, 0.0, 0.0]);
        let capped = accelerate([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 1000.0, 10.0, 1.0, false);
        assert_eq!(capped, [1000.0, 0.0, 0.0]);
        let at_speed = accelerate([100.0, 0.0, 0.0], [1.0, 0.0, 0.0], 100.0, 10.0, 0.1, false);
        assert_eq!(at_speed, [100.0, 0.0, 0.0]);
        let air = accelerate([0.0, 0.0, 0.0], [3.0, 4.0, 0.0], 320.0, 10.0, 0.1, true);
        assert_eq!(air, [3.0, 4.0, 0.0]);
        let stopped = friction_step([100.0, 0.0, 50.0], 4.0, 100.0, 0.25);
        assert_eq!(stopped, [0.0, 0.0, 0.0]);
        let partial = friction_step([100.0, 0.0, 0.0], 4.0, 100.0, 0.1);
        assert_eq!(partial, [60.0, 0.0, 0.0]);
        let still = friction_step([0.0, 0.0, 10.0], 4.0, 100.0, 0.1);
        assert_eq!(still, [0.0, 0.0, 10.0]);
    }

    #[test]
    fn wish_fly_and_roll() {
        let (wish, speed) = cap_wish([6.0, 8.0, 0.0], 5.0);
        assert_eq!(wish, [3.0, 4.0, 0.0]);
        assert_eq!(speed, 5.0);
        let (wish, speed) = cap_wish([1.0, 1.0, 0.0], 5.0);
        assert_eq!(wish, [1.0, 1.0, 0.0]);
        assert!((speed - 2.0f64.sqrt()).abs() < 1e-12);
        let shaped = fly_shaping([100.0, 0.0, 0.0], [1.0, 0.0, 0.0], 50.0, 4.0, 10.0, 0.1);
        assert_eq!(shaped, [60.0, 0.0, 0.0]);
        let boosted = fly_shaping([0.0, 0.0, 0.0], [3.0, 4.0, 0.0], 5.0, 4.0, 10.0, 0.01);
        assert_eq!(boosted, [0.3, 0.4, 0.0]);
        assert_eq!(client_roll(100.0, 200.0, 2.0), 4.0);
        assert_eq!(client_roll(-300.0, 200.0, 2.0), -8.0);
        assert_eq!(client_roll(100.0, 200.0, 2.0), 4.0);
    }
}
