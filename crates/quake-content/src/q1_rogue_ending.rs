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
