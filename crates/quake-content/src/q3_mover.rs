// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 mover kernels. Pure core of
//! `src/content/q3/base/game/mover.ts`: push constants, angle shorts,
//! binary-mover state arithmetic, crush and proximity parameters.

pub const EF_MOVER_STOP: i32 = 0x400;
pub const MOD_CRUSH: i32 = 17;
pub const CRUSH_DAMAGE: i32 = 99999;
pub const DEFAULT_SPEED: f64 = 100.0;
pub const PROXIMITY_START: f64 = 0.125;
pub const PROXIMITY_END: f64 = 2.0;
pub const DRY_RUN_MASK: i32 = 1;
pub const BINARY_USE_DELAY: i32 = 50;
pub const SPAWNFLAG_NOFIRE: i32 = 4;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Angle short conversion for pushed delta angles.
pub fn angle_short(angle: f64) -> i32 {
    (f(f(angle * 65536.0) / 360.0) as i32) & 65535
}

/// Track delta scale for binary movers: 1000 / duration.
pub fn mover_delta_scale(duration: f64) -> f64 {
    if duration == 0.0 {
        f(1000.0 / 0.0)
    } else {
        f(1000.0 / f(duration))
    }
}

/// Default speed when unset.
pub fn mover_speed(speed: f64) -> f64 {
    if speed == 0.0 {
        DEFAULT_SPEED
    } else {
        speed
    }
}

/// Binary mover duration in ms: distance * 1000 / speed, clamped to >= 1.
pub fn mover_duration(distance: f64, speed: f64) -> i32 {
    (f(f(distance * 1000.0) / mover_speed(speed)) as i32).max(1)
}

/// Reversal start time when a moving binary is used mid-travel:
/// time - (total - partial).
pub fn reversal_start(time: i32, total: i32, partial: i32) -> i32 {
    time.wrapping_sub(total.wrapping_sub(partial))
}

/// Packed constant light: color components scaled by 255, intensity
/// light/4, each clamped to 255.
pub fn constant_light(color: [f64; 3], light: f64) -> i32 {
    let component = |value: f64| -> i32 { (f(value * 255.0) as i32).min(255) };
    let intensity = (f(light / 4.0) as i32).min(255);
    component(color[0])
        | (component(color[1]) << 8)
        | (component(color[2]) << 16)
        | (intensity << 24)
}
