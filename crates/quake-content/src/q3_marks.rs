// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 marks kernels. Pure core of
//! `src/content/q3/presentation/marks.ts` (cg_marks.c): mark pool limits,
//! texture mapping scale, and fade windows.

pub const MAX_MARK_POLYS: usize = 256;
pub const MAX_MARK_POLY_VERTICES: usize = 10;
pub const MAX_MARK_FRAGMENTS: usize = 128;
pub const MAX_MARK_POINTS: usize = 384;
pub const MARK_TOTAL_TIME: i32 = 10000;
pub const MARK_FADE_TIME: i32 = 1000;
pub const ENERGY_FADE_BASE: i32 = 450;
pub const ENERGY_FADE_TIME: i32 = 3000;
pub const ENERGY_FADE_THRESHOLD: i32 = 255;
pub const PROJECTION_DEPTH: f64 = 20.0;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Texture scale: 0.5 / radius.
pub fn mark_scale(radius: f64) -> f64 {
    f(0.5 / radius)
}

/// Texture coordinate: 0.5 + dot * scale.
pub fn tex_coord(dot: f64, scale: f64) -> f64 {
    f(0.5 + f(dot * scale))
}

/// Byte modulation: trunc(value * 255) & 255.
pub fn modulate_byte(value: f64) -> i32 {
    (f(value * 255.0) as i32) & 255
}

/// Energy fade value over age: trunc(450 - 450 * (age / 3000)).
pub fn energy_fade(age: i32) -> i32 {
    let age_f = f(age.wrapping_sub(0) as f64);
    f(f(450.0) - f(450.0 * f(age_f / 3000.0))) as i32
}

/// Energy fade applies while below the 255 threshold.
pub fn energy_fade_applies(fade: i32) -> bool {
    fade < ENERGY_FADE_THRESHOLD
}

/// Trailing fade value over remaining time: trunc(255 * remaining / 1000).
pub fn trail_fade(remaining: i32) -> i32 {
    (255 * remaining) / MARK_FADE_TIME
}

/// Mark expiry time for a stored mark.
pub fn mark_expiry(stored_time: i32) -> i32 {
    stored_time.wrapping_add(MARK_TOTAL_TIME)
}

/// Whether a stored mark has expired.
pub fn mark_expired(stored_time: i32, now: i32) -> bool {
    now > mark_expiry(stored_time)
}

#[cfg(test)]
mod q3_marks_tests {
    use super::*;

    #[test]
    fn limits() {
        assert_eq!(MAX_MARK_POLYS, 256);
        assert_eq!(MAX_MARK_POLY_VERTICES, 10);
        assert_eq!(MAX_MARK_FRAGMENTS, 128);
        assert_eq!(MAX_MARK_POINTS, 384);
        assert_eq!(MARK_TOTAL_TIME, 10000);
        assert_eq!(MARK_FADE_TIME, 1000);
        assert_eq!(PROJECTION_DEPTH, 20.0);
    }

    #[test]
    fn fades() {
        assert_eq!(mark_scale(5.0), f(0.5 / 5.0));
        assert_eq!(tex_coord(0.0, mark_scale(5.0)), 0.5);
        assert_eq!(modulate_byte(1.0), 255);
        assert_eq!(modulate_byte(0.5), 127);
        assert_eq!(modulate_byte(0.0), 0);
        assert_eq!(energy_fade(0), 450);
        assert_eq!(energy_fade(3000), 0);
        assert_eq!(energy_fade(1500), 225);
        assert!(energy_fade_applies(200));
        assert!(!energy_fade_applies(300));
        assert_eq!(trail_fade(500), 127);
        assert_eq!(trail_fade(1000), 255);
        assert_eq!(trail_fade(0), 0);
        assert_eq!(mark_expiry(1000), 11000);
        assert!(!mark_expired(1000, 11000));
        assert!(mark_expired(1000, 11001));
    }
}
