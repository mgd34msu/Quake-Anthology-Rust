// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 jump-pad kernels. Pure core of
//! `src/content/q3/base/shared/jump-pad.ts` (BG_TouchJumpPad).

pub const PM_NORMAL: i32 = 0;
pub const PW_FLIGHT: i32 = 6;
pub const EV_JUMP_PAD: i32 = 13;
pub const JUMP_PAD_PITCH: f64 = 45.0;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Jump-pad event volume parameter: steep pads (pitch >= 45) get 1.
pub fn jump_pad_volume(pitch_degrees: f64) -> i32 {
    if f(pitch_degrees.abs()) < JUMP_PAD_PITCH {
        0
    } else {
        1
    }
}

/// Whether the player state accepts a jump pad (normal movement, no flight).
pub fn accepts_jump_pad(pm_type: i32, has_flight: bool) -> bool {
    pm_type == PM_NORMAL && !has_flight
}

#[cfg(test)]
mod q3_jump_pad_tests {
    use super::*;

    #[test]
    fn pads() {
        assert_eq!(PM_NORMAL, 0);
        assert_eq!(PW_FLIGHT, 6);
        assert_eq!(EV_JUMP_PAD, 13);
        assert_eq!(JUMP_PAD_PITCH, 45.0);
        assert_eq!(jump_pad_volume(44.9), 0);
        assert_eq!(jump_pad_volume(45.0), 1);
        assert_eq!(jump_pad_volume(-60.0), 1);
        assert_eq!(jump_pad_volume(0.0), 0);
        assert!(accepts_jump_pad(0, false));
        assert!(!accepts_jump_pad(0, true));
        assert!(!accepts_jump_pad(1, false));
    }
}
