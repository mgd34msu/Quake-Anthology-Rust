// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 media kernels. Pure core of
//! `src/content/q3/presentation/media.ts` (cg_main.c): media struct sizes
//! and shader array shapes.

pub const SOUND_FIELD_COUNT: usize = 116;
pub const GRAPHICS_FIELD_COUNT: usize = 120;
pub const NUMBER_SHADERS: usize = 11;
pub const BOT_SKILL_SHADERS: usize = 5;
pub const CROSSHAIR_SHADERS: usize = 10;
pub const FLAG_COLOR_SHADERS: usize = 3;
pub const FLAG_SHADERS: usize = 4;
pub const FLAG_STATUS_SHADERS: usize = 3;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

#[cfg(test)]
mod q3_media_tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(SOUND_FIELD_COUNT, 116);
        assert_eq!(GRAPHICS_FIELD_COUNT, 120);
        assert_eq!(NUMBER_SHADERS, 11);
        assert_eq!(BOT_SKILL_SHADERS, 5);
        assert_eq!(CROSSHAIR_SHADERS, 10);
        assert_eq!(FLAG_COLOR_SHADERS, 3);
        assert_eq!(FLAG_SHADERS, 4);
        assert_eq!(FLAG_STATUS_SHADERS, 3);
    }
}
