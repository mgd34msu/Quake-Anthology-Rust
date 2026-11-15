// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missionpack runes + particles + triggers. Pure core of `rogue-runes.ts`,
//! `hipnotic-particles.ts`, and `hipnotic-triggers.ts`.

/// Particle field plane from shrunk size (max - min - 16 per axis).
pub fn particle_plane(size: [f64; 3]) -> i32 {
    if size[0] > size[2] && size[1] > size[2] {
        2
    } else if size[0] <= size[2] && size[1] > size[0] {
        1
    } else {
        0
    }
}
/// Particle grid step (16).
pub const PARTICLE_STEP: f64 = 16.0;
/// Particle count/color defaults.
pub const PARTICLE_COUNT: i32 = 2;
pub const PARTICLE_COLOR: i32 = 192;
/// Particle field touch cooldown (0.5s) and unlock delay (+0.25s).
pub const PARTICLE_TOUCH_COOLDOWN: f64 = 0.5;
pub const PARTICLE_UNLOCK: f64 = 0.25;
/// Toggle wall displacement (+/-8000 per axis).
pub const TOGGLE_DISPLACE: f64 = 8000.0;
/// Wallsprite offset (0.2 along forward).
pub const WALLSPRITE_OFFSET: f64 = 0.2;
/// Wall sprite angle remap: y -1 -> x -90, y -2 -> x 90.
pub fn wallsprite_angles(angles: [f64; 3]) -> [f64; 3] {
    if angles[0] == 0.0 && angles[1] == -1.0 && angles[2] == 0.0 {
        [-90.0, 0.0, 0.0]
    } else if angles[0] == 0.0 && angles[1] == -2.0 && angles[2] == 0.0 {
        [90.0, 0.0, 0.0]
    } else {
        angles
    }
}

/// Waterfall defaults: count 100, speed 50, jitter count * (random - 0.5).
pub const WATERFALL_COUNT: f64 = 100.0;
pub const WATERFALL_SPEED: f64 = 50.0;
/// Damage threshold default health (60).
pub const THRESHOLD_HEALTH: f64 = 60.0;

/// Rune bits in spawn order.
pub const RUNE_BITS: [i32; 4] = [1, 2, 4, 8];
/// Rune respawn think (120s).
pub const RUNE_RESPAWN: f64 = 120.0;
/// Rune notice throttle (5s).
pub const RUNE_NOTICE: f64 = 5.0;
/// Regeneration gate: rune 8 held, health below 100.
pub const RUNE_REGEN_HEALTH: f64 = 100.0;
/// Regeneration tick.
pub fn regen_allowed(rune: i32, now: f64, next_regen: f64, health: f64) -> bool {
    rune & 8 != 0 && now >= next_regen && health < RUNE_REGEN_HEALTH
}

#[cfg(test)]
mod runes_tests {
    use super::*;

    #[test]
    fn planes_and_defaults() {
        assert_eq!(particle_plane([100.0, 100.0, 10.0]), 2);
        assert_eq!(particle_plane([10.0, 100.0, 100.0]), 1);
        assert_eq!(particle_plane([10.0, 10.0, 100.0]), 0);
        assert_eq!(PARTICLE_STEP, 16.0);
        assert_eq!(PARTICLE_COUNT, 2);
        assert_eq!(PARTICLE_COLOR, 192);
        assert_eq!(PARTICLE_TOUCH_COOLDOWN, 0.5);
        assert_eq!(PARTICLE_UNLOCK, 0.25);
        assert_eq!(TOGGLE_DISPLACE, 8000.0);
        assert_eq!(WALLSPRITE_OFFSET, 0.2);
        assert_eq!(wallsprite_angles([0.0, -1.0, 0.0]), [-90.0, 0.0, 0.0]);
        assert_eq!(wallsprite_angles([0.0, -2.0, 0.0]), [90.0, 0.0, 0.0]);
        assert_eq!(wallsprite_angles([10.0, 20.0, 30.0]), [10.0, 20.0, 30.0]);
        assert_eq!(WATERFALL_COUNT, 100.0);
        assert_eq!(WATERFALL_SPEED, 50.0);
        assert_eq!(THRESHOLD_HEALTH, 60.0);
    }

    #[test]
    fn rune_rules() {
        assert_eq!(RUNE_BITS, [1, 2, 4, 8]);
        assert_eq!(RUNE_RESPAWN, 120.0);
        assert_eq!(RUNE_NOTICE, 5.0);
        assert!(regen_allowed(8, 10.0, 5.0, 50.0));
        assert!(!regen_allowed(8, 3.0, 5.0, 50.0));
        assert!(!regen_allowed(8, 10.0, 5.0, 100.0));
        assert!(!regen_allowed(1, 10.0, 5.0, 50.0));
    }
}
