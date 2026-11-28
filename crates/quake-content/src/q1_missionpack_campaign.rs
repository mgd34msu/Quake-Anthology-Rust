// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missionpack campaign + train kernels. Pure core of `campaign.ts`,
//! `hipnotic-train.ts`, and `rogue-ending.ts`. Routing and cutscene control
//! stay host-bound.

/// Train next think: corner wait, else chain to next corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrainNext {
    Wait,
    Next,
}
pub fn train_next(wait: f64) -> TrainNext {
    if wait != 0.0 {
        TrainNext::Wait
    } else {
        TrainNext::Next
    }
}
/// Train find without target delay (0.1).
pub const TRAIN_FIND_DELAY: f64 = 0.1;
/// Train hardcoded no-target delay (0.1) in wait state.
pub const TRAIN_WAIT_SNAP: f64 = 0.1;
/// func_train2 defaults: speed 100, damage 2.
pub const TRAIN_SPEED: f64 = 100.0;
pub const TRAIN_DAMAGE: f64 = 2.0;
/// Train blocked cooldown (0.5s).
pub const TRAIN_BLOCKED: f64 = 0.5;
/// Bobbing water rotation rate: 360 / (speed or 4); count wraps at 360.
pub fn bobbing_speed(speed: f64) -> f64 {
    360.0 / if speed == 0.0 { 4.0 } else { speed }
}
pub const BOBBING_WRAP: f64 = 360.0;
/// Bobbing water amplitude: half the bounds height.
pub fn bobbing_amplitude(bounds_height: f64) -> f64 {
    bounds_height / 2.0
}
/// Bobbing think (0.02s).
pub const BOBBING_THINK: f64 = 0.02;
/// Pushable yaw from velocity: dominant axis pick.
pub fn pushable_yaw(velocity: [f64; 3]) -> f64 {
    if velocity[0].abs() > velocity[1].abs() {
        if velocity[0] > 0.0 {
            0.0
        } else {
            180.0
        }
    } else if velocity[1] > 0.0 {
        90.0
    } else {
        270.0
    }
}

/// Finale timer: rerelease only, 1s cadence.
pub const FINALE_TIMER: f64 = 1.0;
/// Finale check cadence: done 5s, else 0.1s.
pub fn finale_check_delay(finished: bool) -> f64 {
    if finished {
        5.0
    } else {
        0.1
    }
}
/// Campaign music tracks for finale keys.
pub fn finale_track(key: &str) -> i32 {
    match key {
        "$qc_finale_r1" => 3,
        "$qc_finale_hip1" | "$qc_finale_hip2" | "$qc_finale_hip1m4" | "$qc_finale_hip2m5" => 6,
        _ => 2,
    }
}
/// Coop rerelease finale deferral (10,000,000s).
pub const FINALE_DEFER: f64 = 10000000.0;
/// Ending core explosion palette: start 230, length 5; removal 0.1s.
pub const ENDING_COLOR: i32 = 230;
pub const ENDING_COLOR_LEN: i32 = 5;
pub const ENDING_CORE_REMOVE: f64 = 0.1;
/// Ending actor control ping (0.1s); tracker park (999999s).
pub const ENDING_CONTROL: f64 = 0.1;
pub const ENDING_PARK: f64 = 999999.0;
