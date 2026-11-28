// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 mover spawn kernels. Pure core of
//! `src/content/q3/base/game/mover-spawn.ts` (g_mover.c): door/plat/button
//! defaults, trigger axes, and swap gates.

pub const FRAMETIME: i32 = 100;
pub const CONTENTS_TRIGGER: i32 = 0x4000_0000;
pub const DOOR_SPEED: f64 = 400.0;
pub const DOOR_WAIT: f64 = 2.0;
pub const DOOR_LIP: f64 = 8.0;
pub const DOOR_DAMAGE: i32 = 2;
pub const DOOR_TRIGGER_EXPAND: f64 = 120.0;
pub const PLAT_SPEED: f64 = 200.0;
pub const PLAT_WAIT: i32 = 1000;
pub const PLAT_INSET: f64 = 33.0;
pub const PLAT_TOP: f64 = 8.0;
pub const BUTTON_SPEED: f64 = 40.0;
pub const BUTTON_WAIT: i32 = 1;
pub const RESET_NEXTTHINK: i32 = 100;
pub const RESET_POINT: i32 = 400;
pub const TOGGLE_TIME: i32 = 1000;
pub const SPAWNFLAG_SUPPRESS: i32 = 1;
pub const SPAWNFLAG_NOTRIGGER: i32 = 2;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Door trigger axis: smallest size axis, lowest index wins ties.
pub fn door_trigger_axis(size: [f64; 3]) -> u8 {
    if size[1] < size[0] {
        if size[2] < size[1] {
            2
        } else {
            1
        }
    } else if size[2] < size[0] {
        2
    } else {
        0
    }
}

/// Door speed default.
pub fn door_speed(speed: f64) -> f64 {
    if speed == 0.0 {
        DOOR_SPEED
    } else {
        speed
    }
}

/// Door wait in ms: seconds * 1000.
pub fn door_wait_ms(wait: f64) -> f64 {
    f32(wait * 1000.0)
}

pub fn f32(x: f64) -> f64 {
    f(x)
}

/// Door distance: absolute movedir dotted with size, minus lip.
pub fn door_distance(movedir: [f64; 3], size: [f64; 3], lip: f64) -> f64 {
    let absolute = [movedir[0].abs(), movedir[1].abs(), movedir[2].abs()];
    f(absolute[0] * size[0] + absolute[1] * size[1] + absolute[2] * size[2] - lip)
}

/// Swap gate on spawnflags bit 0.
pub fn swap_door(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}

/// Platform inset trigger bounds.
pub fn plat_trigger(min: [f64; 3], max: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (
        [min[0] + 33.0, min[1] + 33.0, min[2]],
        [max[0] - 33.0, max[1] - 33.0, max[2] + 8.0],
    )
}

/// Platform distance by height override.
pub fn plat_distance(total_height: f64, lip: f64) -> f64 {
    f(total_height - lip)
}
