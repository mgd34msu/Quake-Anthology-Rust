// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 alternate fly kernels. Pure core of
//! `src/content/q2/foundation/monsters/alternate-fly-state.ts`,
//! `alternate-fly.ts`.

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
fn fmax(a: f64, b: f64) -> f64 {
    if a > b {
        a
    } else if b > a {
        b
    } else {
        a
    }
}

/// Fly position deadline window: 3000..=10000 ms.
pub const FLY_TIME_MIN_MS: i64 = 3000;
pub const FLY_TIME_MAX_MS: i64 = 10000;
/// Fit bounds.
pub const FLY_FIT: f64 = 8.0;
/// Solid mask: 1|2|0x20000.
pub const FLY_SOLID_MASK: i32 = 1 | 2 | 0x20000;
/// Water gate flag.
pub const FLY_WATER_FLAG: i32 = 2;
/// Water level gate.
pub const FLY_WATER_LEVEL: i32 = 3;
/// Pi constant (binary32).
pub fn pi_f() -> f64 {
    f(std::f64::consts::PI)
}

/// Yaw of a vector: degrees, 0..360.
pub fn vec_yaw(vector: [f64; 3]) -> f64 {
    if vector[0] == 0.0 {
        return if vector[1] == 0.0 {
            0.0
        } else if vector[1] > 0.0 {
            90.0
        } else {
            270.0
        };
    }
    let pi = pi_f();
    let angle = f(f(vector[1].atan2(vector[0])) * f(180.0 / pi));
    if angle < 0.0 {
        f(angle + 360.0)
    } else {
        angle
    }
}
/// Pitch of a vector: degrees, negated.
pub fn vec_pitch(vector: [f64; 3]) -> f64 {
    if vector[0] == 0.0 && vector[1] == 0.0 {
        return if vector[2] > 0.0 { -90.0 } else { -270.0 };
    }
    let pi = pi_f();
    let forward = f(f(vector[0] * vector[0]) + f(vector[1] * vector[1])).sqrt();
    let angle = f(f(vector[2].atan2(forward)) * f(180.0 / pi));
    -(if angle < 0.0 { f(angle + 360.0) } else { angle })
}
/// Fly deadline: round(now*1000) + page milliseconds.
pub fn fly_deadline(now: f64, offset_ms: i64) -> f64 {
    (((now * 1000.0).round() as i64).wrapping_add(offset_ms) as f64) / 1000.0
}
/// Fly minimum/maximum clamp helpers.
pub fn fly_clamp(value: f64, low: f64, high: f64) -> f64 {
    fmax(fmin(value, high), low)
}

#[cfg(test)]
mod q2_fly_tests {
    use super::*;

    #[test]
    fn angles() {
        assert_eq!(vec_yaw([1.0, 0.0, 0.0]), 0.0);
        assert_eq!(vec_yaw([0.0, 1.0, 0.0]), 90.0);
        assert_eq!(vec_yaw([0.0, -1.0, 0.0]), 270.0);
        assert_eq!(vec_yaw([0.0, 0.0, 0.0]), 0.0);
        assert_eq!(vec_pitch([0.0, 0.0, 1.0]), -90.0);
        assert_eq!(vec_pitch([0.0, 0.0, -1.0]), -270.0);
        let pitch = vec_pitch([1.0, 0.0, 1.0]);
        assert_eq!(pitch, -45.0);
    }

    #[test]
    fn deadlines() {
        assert_eq!(FLY_TIME_MIN_MS, 3000);
        assert_eq!(FLY_TIME_MAX_MS, 10000);
        assert_eq!(FLY_FIT, 8.0);
        assert_eq!(FLY_SOLID_MASK, 1 | 2 | 0x20000);
        assert_eq!(fly_deadline(1.5, 3000), 4.5);
        assert_eq!(fly_clamp(50.0, 0.0, 100.0), 50.0);
        assert_eq!(fly_clamp(150.0, 0.0, 100.0), 100.0);
        assert_eq!(fly_clamp(-5.0, 0.0, 100.0), 0.0);
        assert!((pi_f() - std::f64::consts::PI).abs() < 1e-7);
    }
}
