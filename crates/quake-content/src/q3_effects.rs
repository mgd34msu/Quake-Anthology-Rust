// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 effect kernels. Pure core of
//! `src/content/q3/presentation/effects.ts` (cg_effects.c): local-entity
//! timing terms, spawn offsets, and explosion jitter.

pub const SMOKE_SEED: u32 = 0x92;
pub const BUBBLE_LIFETIME: i32 = 1000;
pub const BUBBLE_LIFETIME_RAND: f64 = 250.0;
pub const SPAWN_EFFECT_DURATION: i32 = 500;
pub const SPAWN_Z_BASE: f64 = -24.0;
pub const SPAWN_Z_MISSIONPACK: f64 = 16.0;
pub const EXPLOSION_JITTER_MASK: i32 = 63;
pub const EXPLOSION_ORIGIN_SHIFT: f64 = 16.0;
pub const MAX_RAND: i32 = 32767;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Lifetime rate: 1 / (end - start).
pub fn life_rate(start: i32, end: i32) -> f64 {
    f(1.0 / f((end.wrapping_sub(start)) as f64))
}

/// Seconds from ms (float32 chained).
pub fn seconds(time: i32) -> f64 {
    f(f(time as f64) / 1000.0)
}

/// Byte modulation of a unit value.
pub fn byte_modulate(value: f64) -> i32 {
    (f(f(value) * 255.0) as i32) & 255
}

/// Bubble end time: time + 1000 plus random jitter up to 250.
pub fn bubble_end_time(time: i32, unit: f64) -> i32 {
    (f(f((time.wrapping_add(1000)) as f64) + f(unit * BUBBLE_LIFETIME_RAND))) as i32
}

/// Smoke end time: start + duration.
pub fn smoke_end_time(start: i32, duration: f64) -> i32 {
    f(f(start as f64) + f(duration)) as i32
}

/// Spawn-effect end time: time + 500.
pub fn spawn_end_time(time: i32) -> i32 {
    time.wrapping_add(SPAWN_EFFECT_DURATION)
}

/// Spawn-effect Z offset by product.
pub fn spawn_z_offset(missionpack: bool) -> f64 {
    if missionpack {
        SPAWN_Z_MISSIONPACK
    } else {
        SPAWN_Z_BASE
    }
}

/// Explosion start jitter: rand & 63 subtracted from time.
pub fn explosion_start(time: i32, rand: i32) -> i32 {
    time.wrapping_sub(rand & EXPLOSION_JITTER_MASK)
}

/// Random float from a 15-bit VM rand value.
pub fn random_from_rand(rand: i32) -> f64 {
    f((rand & MAX_RAND) as f64 / MAX_RAND as f64)
}

/// Crandom from a unit random: 2 * (r - 0.5).
pub fn crandom_from(unit: f64) -> f64 {
    f(2.0 * f(unit - 0.5))
}

#[cfg(test)]
mod q3_effects_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(SMOKE_SEED, 0x92);
        assert_eq!(BUBBLE_LIFETIME, 1000);
        assert_eq!(SPAWN_EFFECT_DURATION, 500);
        assert_eq!(SPAWN_Z_BASE, -24.0);
        assert_eq!(SPAWN_Z_MISSIONPACK, 16.0);
        assert_eq!(EXPLOSION_JITTER_MASK, 63);
        assert_eq!(MAX_RAND, 32767);
    }

    #[test]
    fn timing() {
        assert_eq!(life_rate(0, 1000), f(1.0 / f(1000.0)));
        assert_eq!(seconds(2000), 2.0);
        assert_eq!(byte_modulate(1.0), 255);
        assert_eq!(byte_modulate(0.5), 127);
        assert_eq!(byte_modulate(0.0), 0);
        assert_eq!(bubble_end_time(1000, 0.0), 2000);
        assert_eq!(bubble_end_time(1000, 1.0), 2250);
        assert_eq!(smoke_end_time(1000, 250.0), 1250);
        assert_eq!(spawn_end_time(1000), 1500);
        assert_eq!(spawn_z_offset(false), -24.0);
        assert_eq!(spawn_z_offset(true), 16.0);
        assert_eq!(explosion_start(1000, 64), 1000);
        assert_eq!(explosion_start(1000, 63), 937);
        assert_eq!(random_from_rand(32767), 1.0);
        assert_eq!(random_from_rand(0), 0.0);
        assert_eq!(crandom_from(0.5), 0.0);
        assert_eq!(crandom_from(1.0), 1.0);
        assert_eq!(crandom_from(0.0), -1.0);
        assert_eq!(EXPLOSION_ORIGIN_SHIFT, 16.0);
    }
}
