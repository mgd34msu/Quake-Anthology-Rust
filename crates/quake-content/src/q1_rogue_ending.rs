// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 rogue ending kernels. Pure core of
//! `src/content/q1/missionpacks/world/rogue-ending.ts`,
//! `rogue-misc.ts`.

/// Cutscene duration: coop/camera-less 3 else 10000000.
pub fn cutscene_duration(coop: bool, has_camera: bool) -> i32 {
    if coop || !has_camera {
        3
    } else {
        10000000
    }
}
/// Crash frame cycle: 6..11, wrapping past 11 back to 6.
pub fn crash_frame(frame: i32) -> i32 {
    if frame + 1 > 11 {
        6
    } else {
        frame + 1
    }
}
/// Stage frame: <=6 -> 106+stage else 12+(stage-7)%5.
pub fn stage_frame(stage: i32) -> i32 {
    if stage <= 6 {
        106 + stage
    } else {
        12 + ((stage - 7) % 5)
    }
}
/// Shock damage.
pub const SHOCK_DAMAGE: usize = 10;
/// Crash reschedule: 0.1.
pub const CRASH_DELAY: f64 = 0.1;
/// Time pod target.
pub const TIMEPOD_TARGET: &str = "timepod";

#[cfg(test)]
mod q1_rogue_ending_tests {
    use super::*;

    #[test]
    fn ending() {
        assert_eq!(cutscene_duration(true, false), 3);
        assert_eq!(cutscene_duration(true, true), 3);
        assert_eq!(cutscene_duration(false, false), 3);
        assert_eq!(cutscene_duration(false, true), 10000000);
        assert_eq!(crash_frame(11), 6);
        assert_eq!(crash_frame(8), 9);
        assert_eq!(stage_frame(6), 112);
        assert_eq!(stage_frame(7), 12);
        assert_eq!(stage_frame(11), 16);
        assert_eq!(SHOCK_DAMAGE, 10);
        assert_eq!(CRASH_DELAY, 0.1);
        assert_eq!(TIMEPOD_TARGET, "timepod");
    }
}
