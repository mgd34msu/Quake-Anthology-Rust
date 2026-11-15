// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 HUD kernels. Pure core of
//! `src/content/q3/presentation/hud.ts` (cg_draw.c): status-bar colors,
//! damage head sizing, head fractions, crosshair pulses, reward fades.

pub const NORMAL_COLOR: [f64; 4] = [1.0, 0.69f32 as f64, 0.0, 1.0];
pub const LOW_COLOR: [f64; 4] = [1.0, 0.2f32 as f64, 0.2f32 as f64, 1.0];
pub const FIRING_COLOR: [f64; 4] = [0.5, 0.5, 0.5, 1.0];
pub const WHITE_COLOR: [f64; 4] = [1.0, 1.0, 1.0, 1.0];
pub const RED_COLOR: [f64; 4] = [1.0, 0.0, 0.0, 1.0];
pub const ICON: i32 = 48;
pub const DAMAGE_TIME: i32 = 500;
pub const REWARD_FADE: i32 = 3000;
pub const HEAD_BASE: f64 = 60.0;
pub const CROSSHAIR_PULSE: i32 = 200;
pub const HEALTH_NORMAL_THRESHOLD: i32 = 25;
pub const HEALTH_WHITE_THRESHOLD: i32 = 100;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Head size under damage: 60 * (1.5 - frac * 0.5).
pub fn damage_head_size(elapsed: i32) -> f64 {
    let frac = f(f(elapsed as f64) / DAMAGE_TIME as f64);
    f(HEAD_BASE * f(1.5 - f(frac * 0.5)))
}

/// Head animation fraction: smoothstep over the start/end window.
pub fn head_fraction(time: i32, start: i32, end: i32) -> f64 {
    let frac = f(f((time - start) as f64) / f((end - start) as f64));
    f(f(frac * frac) * f(3.0 - f(2.0 * frac)))
}

/// Crosshair pulse scale: 1 + elapsed/200 inside the window.
pub fn crosshair_scale(elapsed: i32) -> Option<f64> {
    if elapsed > 0 && elapsed < CROSSHAIR_PULSE {
        Some(f(1.0 + f(elapsed as f64 / CROSSHAIR_PULSE as f64)))
    } else {
        None
    }
}

/// Health status color gate: white > 100, normal > 25, blink or low.
pub fn health_color_index(health: i32) -> u8 {
    if health > HEALTH_WHITE_THRESHOLD {
        0
    } else if health > HEALTH_NORMAL_THRESHOLD {
        1
    } else if health > 0 {
        2
    } else {
        3
    }
}

/// Health blink on even 256ms phases.
pub fn health_blinks(time: i32) -> bool {
    ((time >> 8) & 1) != 0
}

/// Reward medal size: single 44px pic for counts >= 10.
pub fn reward_single(count: i32) -> bool {
    count >= 10
}

/// Reward icons row start X.
pub fn reward_row_x(count: i32) -> i32 {
    320 - count * 24
}

#[cfg(test)]
mod q3_hud_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(NORMAL_COLOR, [1.0, 0.69f32 as f64, 0.0, 1.0]);
        assert_eq!(LOW_COLOR, [1.0, 0.2f32 as f64, 0.2f32 as f64, 1.0]);
        assert_eq!(FIRING_COLOR, [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(ICON, 48);
        assert_eq!(DAMAGE_TIME, 500);
        assert_eq!(REWARD_FADE, 3000);
    }

    #[test]
    fn heads() {
        assert_eq!(damage_head_size(0), 90.0);
        assert_eq!(damage_head_size(500), 60.0);
        assert_eq!(head_fraction(0, 0, 100), 0.0);
        assert_eq!(head_fraction(100, 0, 100), 1.0);
        assert_eq!(head_fraction(50, 0, 100), 0.5);
        assert_eq!(crosshair_scale(0), None);
        assert_eq!(crosshair_scale(100), Some(1.5));
        assert_eq!(crosshair_scale(200), None);
        assert_eq!(health_color_index(150), 0);
        assert_eq!(health_color_index(50), 1);
        assert_eq!(health_color_index(10), 2);
        assert_eq!(health_color_index(0), 3);
        assert!(health_blinks(256));
        assert!(!health_blinks(0));
        assert!(reward_single(10));
        assert!(!reward_single(9));
        assert_eq!(reward_row_x(3), 248);
    }
}
