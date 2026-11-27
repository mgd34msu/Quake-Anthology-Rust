// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 linear motion kernels. Pure core of
//! `src/content/q2/foundation/motion.ts` (Move_Calc / Think_AccelMove).

fn f(value: f64) -> f64 {
    f32::from_le_bytes((value as f32).to_le_bytes()) as f64
}
fn fmin(a: f64, b: f64) -> f64 {
    if a < b {
        a
    } else if b < a {
        b
    } else {
        a
    }
}

/// Acceleration distance: (target * (target/rate + 1)) / 2.
pub fn acceleration_distance(target: f64, rate: f64) -> f64 {
    f((target * (target / rate + 1.0)) / 2.0)
}

/// Decel distance for a cruise speed.
pub fn decel_distance(speed: f64, decel: f64) -> f64 {
    acceleration_distance(speed, decel)
}

/// Capped cruise speed when accel+decel distances exceed remaining.
pub fn capped_cruise(remaining: f64, accel: f64, decel: f64) -> f64 {
    let factor = (accel + decel) / (accel * decel);
    f((-2.0 + (4.0 + 8.0 * factor * remaining).sqrt()) / (2.0 * factor))
}

/// Begin frames: floor(remaining / speed / frame).
pub fn begin_frames(remaining: f64, speed: f64, frame: f64) -> f64 {
    (remaining / speed / frame).floor()
}

/// Begin consumes speed*frame per frame.
pub fn begin_remaining(remaining: f64, speed: f64, frame: f64) -> f64 {
    let frames = begin_frames(remaining, speed, frame);
    remaining - frames * speed * frame
}
/// Linear move initial state: distance zero -> zero direction.
pub fn move_direction(distance: f64) -> Option<[f64; 3]> {
    if distance == 0.0 {
        None
    } else {
        Some([0.0, 0.0, 0.0])
    }
}
/// Accelerated velocity: currentSpeed / frame.
pub fn accel_velocity(current_speed: f64, frame: f64) -> f64 {
    current_speed / frame
}
/// Curve sample interpolation between from/to.
pub fn curve_sample(from: f64, to: f64, subframe: f64, subframes: f64) -> f64 {
    from + ((to - from) * (subframe + 1.0)) / (subframes + 1.0)
}
/// Subframes for rerelease 100ms frame vs wall frame.
pub fn rerelease_subframes(frame: f64) -> f64 {
    0.1 / frame - 1.0
}
/// Final velocity: delta / frame.
pub fn final_velocity(delta: f64, frame: f64) -> f64 {
    delta / frame
}
/// Initial current speed clamp: min(current+accel, speed).
pub fn accel_clamp(current: f64, accel: f64, speed: f64) -> f64 {
    fmin(current + accel, speed)
}
