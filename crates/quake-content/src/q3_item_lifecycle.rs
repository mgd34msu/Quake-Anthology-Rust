// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 item lifecycle kernels. Pure core of
//! `src/content/q3/base/game/item-lifecycle.ts`: item registry configstring
//! layout, respawn/drop timing, powerup delays.

pub const CS_ITEMS: i32 = 27;
pub const CONTENTS_SOLID: i32 = 0x1;
pub const CONTENTS_TRIGGER: i32 = 0x4000_0000;
pub const EF_NODRAW: i32 = 0x80;
pub const ITEM_RADIUS: f64 = 15.0;
pub const FRAME_TIME: i32 = 100;
pub const POWERUP_RESPAWN_BASE: f64 = 45.0;
pub const POWERUP_RESPAWN_SPREAD: f64 = 15.0;
pub const SPAWN_DELAY: i32 = FRAME_TIME * 2;
pub const PHYSICS_BOUNCE: f64 = 0.5;
pub const GROUND_DROP: f64 = 4096.0;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// crandom mapping: 2 * (random - 0.5), float32 chained.
pub fn crandom(unit: f64) -> f64 {
    f(2.0 * f(unit - 0.5))
}

/// Powerup initial respawn delay: 45 + crandom * 15.
pub fn powerup_delay(unit: f64) -> f64 {
    f(POWERUP_RESPAWN_BASE + f(crandom(unit) * POWERUP_RESPAWN_SPREAD))
}

/// Float32 schedule: time + fround(seconds) * 1000, int-truncated.
pub fn float_schedule(time: i32, seconds: f64) -> i32 {
    let milliseconds = f(f(seconds) * 1000.0);
    (f(time as f64) + milliseconds) as i32
}

/// Respawn random additive: respawn + crandom*random, floor to 1.
pub fn respawn_random(respawn: i32, unit: f64, random: f64) -> i32 {
    let value = f(f(respawn as f64) + f(crandom(unit) * random)) as i32;
    if value < 1 {
        1
    } else {
        value
    }
}

/// Registry configstring value: one '1'/'0' digit per registered item.
pub fn registry_value(registered: &[bool]) -> String {
    registered
        .iter()
        .map(|item| if *item { '1' } else { '0' })
        .collect()
}

/// Registry count of set bits.
pub fn registry_count(registered: &[bool]) -> usize {
    registered.iter().filter(|item| **item).count()
}

/// Observation respawn time in seconds: nextthink / 1000.
pub fn respawn_seconds(nextthink: i32) -> f64 {
    nextthink as f64 / 1000.0
}
