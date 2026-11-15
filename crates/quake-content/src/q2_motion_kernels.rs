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

#[cfg(test)]
mod q2_motion_tests {
    use super::*;

    #[test]
    fn distances() {
        assert_eq!(acceleration_distance(100.0, 50.0), 150.0);
        assert_eq!(decel_distance(100.0, 50.0), 150.0);
        assert!((capped_cruise(1000.0, 50.0, 50.0) - 200.0).abs() < 1e-9);
        assert!((capped_cruise(300.0, 50.0, 50.0) - 100.0).abs() < 1e-9);
        assert_eq!(begin_frames(1000.0, 100.0, 0.1), 100.0);
        assert_eq!(begin_remaining(1000.0, 100.0, 0.1), 0.0);
        assert_eq!(accel_velocity(5.0, 0.1), 50.0);
        assert_eq!(curve_sample(0.0, 10.0, 0.0, 3.0), 2.5);
        assert_eq!(rerelease_subframes(0.1), 0.0);
        assert_eq!(final_velocity(10.0, 0.1), 100.0);
        assert_eq!(accel_clamp(90.0, 20.0, 100.0), 100.0);
    }

    #[test]
    fn accelerate_states() {
        assert_eq!(move_direction(0.0), None);
        assert!(move_direction(10.0).is_some());
        let cruise = capped_cruise(200.0, 50.0, 25.0);
        assert!((cruise - 66.6666667).abs() < 1e-5);
        let full = capped_cruise(20000.0, 50.0, 25.0);
        assert!(full > 500.0);
    }
}
