// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 view kernels. Pure core of
//! `src/content/q3/presentation/view.ts` (cg_view.c): viewport sizing,
//! bob cycle, error decay, damage ratio, and FOV selection.

pub const VIEW_SIZE_MIN: i32 = 30;
pub const VIEW_SIZE_MAX: i32 = 100;
pub const INTERMISSION_SIZE: i32 = 100;
pub const FOV_MIN: i32 = 1;
pub const FOV_MAX: i32 = 160;
pub const ZOOM_TIME: i32 = 150;
pub const DAMAGE_RATIO_WINDOW: i32 = 100;
pub const DAMAGE_RATIO_SPAN: i32 = 400;
pub const ERROR_DECAY: i32 = 0;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// View size clamp into [30, 100] (intermission forces 100).
pub fn clamp_view_size(size: i32, intermission: bool) -> i32 {
    if intermission {
        return INTERMISSION_SIZE;
    }
    size.clamp(VIEW_SIZE_MIN, VIEW_SIZE_MAX)
}

/// Viewport extent: trunc(video * size / 100), forced even.
pub fn viewport_extent(video: i32, size: i32) -> i32 {
    (video.wrapping_mul(size) / 100) & !1
}

/// Viewport origin: centered.
pub fn viewport_origin(video: i32, extent: i32) -> i32 {
    (video - extent) / 2
}

/// Bob cycle bit: bit 7 of the cycle.
pub fn bob_cycle(bob_cycle: i32) -> i32 {
    (bob_cycle & 128) >> 7
}

/// Bob fraction sine: |sin(frac * PI)| over 127 steps.
pub fn bob_sine(bob_cycle: i32) -> f64 {
    let pi = f(std::f64::consts::PI);
    f(f(f((bob_cycle & 127) as f64 / 127.0) * pi).sin()).abs()
}

/// Error decay factor: (decay - elapsed) / decay, valid inside (0, 1).
pub fn error_factor(decay: i32, elapsed: i32) -> Option<f64> {
    if decay <= 0 {
        return None;
    }
    let factor = f(f(decay as f64) - f(elapsed as f64)) / f(decay as f64);
    if factor > 0.0 && factor < 1.0 {
        Some(factor)
    } else {
        None
    }
}

/// Damage view ratio: ramps up over 100 ms, decays over 400 ms.
pub fn damage_ratio(elapsed: i32) -> f64 {
    let ratio = elapsed as f64;
    if (ratio as i32) < DAMAGE_RATIO_WINDOW {
        f(ratio / 100.0)
    } else {
        f(1.0 - f(f(ratio - 100.0) / 400.0))
    }
}

/// Damage overlay active while ratio is positive or inside 100 ms.
pub fn damage_active(elapsed: f64) -> bool {
    elapsed < DAMAGE_RATIO_WINDOW as f64 || elapsed > 0.0
}

/// Clamped FOV for a cvar value.
pub fn clamp_fov(value: f64) -> f64 {
    f(value).clamp(FOV_MIN as f64, FOV_MAX as f64)
}

/// Zoom blend fraction: elapsed / 150.
pub fn zoom_fraction(elapsed: i32) -> f64 {
    f(elapsed as f64 / ZOOM_TIME as f64)
}

#[cfg(test)]
mod q3_view_tests {
    use super::*;

    #[test]
    fn sizing() {
        assert_eq!(clamp_view_size(10, false), 30);
        assert_eq!(clamp_view_size(200, false), 100);
        assert_eq!(clamp_view_size(10, true), 100);
        assert_eq!(clamp_view_size(75, false), 75);
        assert_eq!(viewport_extent(640, 100), 640);
        assert_eq!(viewport_extent(640, 50), 320);
        assert_eq!(viewport_extent(641, 50), 320);
        assert_eq!(viewport_origin(640, 320), 160);
        assert_eq!(bob_cycle(200), 1);
        assert_eq!(bob_cycle(100), 0);
        assert!(bob_sine(0).abs() < 1e-9);
    }

    #[test]
    fn ratios() {
        assert_eq!(error_factor(1000, 500), Some(0.5));
        assert_eq!(error_factor(1000, 0), None);
        assert_eq!(error_factor(1000, 1000), None);
        assert_eq!(damage_ratio(50), 0.5);
        assert_eq!(damage_ratio(100), 1.0);
        assert_eq!(damage_ratio(300), 0.5);
        assert!(damage_active(50.0));
        assert_eq!(clamp_fov(200.0), 160.0);
        assert_eq!(clamp_fov(0.5), 1.0);
        assert_eq!(zoom_fraction(75), 0.5);
        assert_eq!(VIEW_SIZE_MIN, 30);
        assert_eq!(VIEW_SIZE_MAX, 100);
    }
}
