// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 draw icon kernels. Pure core of
//! `src/content/q3/presentation/draw-icons.ts` (cg_draw.c): 3D icon
//! origins, head/flag fractions, and sway angles.

pub const ICON_FOV: i32 = 30;
pub const HEAD_FRACTION: f64 = 0.7;
pub const FLAG_FRACTION: f64 = 0.5;
pub const ORIGIN_DIVISOR: f64 = 0.268;
pub const FLAG_SWAY_ANGLE: f64 = 60.0;
pub const FLAG_SWAY_PERIOD: f64 = 2000.0;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Icon origin: fraction of the model height over the perspective factor.
pub fn icon_origin_length(fraction: f64, height: f64) -> f64 {
    f(f(fraction) * f(height)) / f(ORIGIN_DIVISOR)
}

/// Icon origin X distance.
pub fn icon_origin_x(fraction: f64, bounds_min_z: f64, bounds_max_z: f64) -> f64 {
    icon_origin_length(fraction, bounds_max_z - bounds_min_z)
}

/// Icon origin Y: centered placement.
pub fn icon_origin_y(bounds_min_y: f64, bounds_max_y: f64) -> f64 {
    f(0.5 * f(bounds_min_y + bounds_max_y))
}

/// Icon origin Z: negated half-height.
pub fn icon_origin_z(bounds_min_z: f64, bounds_max_z: f64) -> f64 {
    f(-0.5 * f(bounds_min_z + bounds_max_z))
}

/// Flag sway angle in degrees: 60 * sin(time / 2000).
pub fn flag_sway(time: i32) -> f64 {
    f(FLAG_SWAY_ANGLE * f(f(time as f64) / f(FLAG_SWAY_PERIOD)).sin())
}

#[cfg(test)]
mod q3_draw_icons_tests {
    use super::*;

    #[test]
    fn origins() {
        assert_eq!(HEAD_FRACTION, 0.7);
        assert_eq!(FLAG_FRACTION, 0.5);
        assert_eq!(ICON_FOV, 30);
        assert_eq!(ORIGIN_DIVISOR, 0.268);
        assert_eq!(icon_origin_y(-10.0, 10.0), 0.0);
        assert_eq!(icon_origin_z(-20.0, 20.0), 0.0);
        let x = icon_origin_x(0.7, -20.0, 20.0);
        assert!((x - icon_origin_length(0.7, 40.0)).abs() < 1e-9);
        assert!(x > 0.0);
        assert_eq!(icon_origin_x(0.5, 0.0, 10.0), icon_origin_length(0.5, 10.0));
    }

    #[test]
    fn sway() {
        assert_eq!(flag_sway(0), 0.0);
        assert!((flag_sway(1000) - f(60.0 * f(f(1000.0) / f(2000.0)).sin())).abs() < 1e-9);
        let sway = flag_sway(3141);
        assert!(sway.abs() <= 60.0);
    }
}
