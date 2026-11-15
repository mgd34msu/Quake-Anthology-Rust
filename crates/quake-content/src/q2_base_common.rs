// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 base monster shared callbacks. Pure core of
//! `src/content/q2/base/monsters/common.ts`. Entity wiring, sounds, and gib
//! throwing stay host-bound.

/// Humanoid bounds (min/max).
pub const HUMANOID_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);
/// Corpse bounds (min/max): flattened humanoid.
pub const CORPSE_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, -8.0]);
/// Standard gib counts.
pub const STANDARD_BONES: i32 = 2;
pub const STANDARD_MEATS: i32 = 4;
pub const STANDARD_HEAD: &str = "models/objects/gibs/head2/tris.md2";
pub const STANDARD_BONE_MODEL: &str = "models/objects/gibs/bone/tris.md2";
pub const STANDARD_MEAT_MODEL: &str = "models/objects/gibs/sm_meat/tris.md2";
pub const STANDARD_SOUND: &str = "misc/udeath.wav";
/// Damaged skin: health below half max sets skin 1.
pub fn damaged_skin(health: f64, max_health: f64) -> bool {
    health < max_health / 2.0
}
/// Gib check: health at or below gib health.
pub fn standard_gib(health: f64, gib_health: f64) -> bool {
    health <= gib_health
}
/// Shot lead default (0) and damage skin threshold (max / 2).
pub const SHOT_LEAD: f64 = 0.0;
/// `sound(path, channel = 2, attenuation = 1)`: default sound channel.
pub const SOUND_CHANNEL: i32 = 2;
/// `sound(path, channel = 2, attenuation = 1)`: default attenuation.
pub const SOUND_ATTEN: f64 = 1.0;
/// `loopSound`: loop-start channel, volume, and attenuation.
pub const LOOP_SOUND_CHANNEL: i32 = 0;
/// `loopSound`: loop-start volume.
pub const LOOP_SOUND_VOLUME: f64 = 1.0;
/// `loopSound`: loop-start attenuation.
pub const LOOP_SOUND_ATTEN: f64 = 1.0;
/// `standardGib(..., attenuation = 1)`: default gib sound attenuation.
pub const STANDARD_GIB_ATTEN: f64 = 1.0;
/// `finishCorpse`: corpse server-flag bit.
pub const CORPSE_FLAG: i32 = 2;
/// `aliveEnemy`: an enemy body exists and its health is above 0.
pub fn alive_enemy(has_enemy: bool, health: f64) -> bool {
    has_enemy && health > 0.0
}
/// `finishCorpse`: `serverFlags |= 2`.
pub fn corpse_flags(flags: i32) -> i32 {
    flags | CORPSE_FLAG
}

#[cfg(test)]
mod base_common_tests {
    use super::*;

    #[test]
    fn bounds_and_gibs() {
        assert_eq!(HUMANOID_BOUNDS, ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]));
        assert_eq!(CORPSE_BOUNDS, ([-16.0, -16.0, -24.0], [16.0, 16.0, -8.0]));
        assert_eq!(STANDARD_BONES, 2);
        assert_eq!(STANDARD_MEATS, 4);
        assert_eq!(STANDARD_HEAD, "models/objects/gibs/head2/tris.md2");
        assert_eq!(STANDARD_SOUND, "misc/udeath.wav");
        assert!(damaged_skin(100.0, 240.0));
        assert!(!damaged_skin(200.0, 240.0));
        assert!(standard_gib(-60.0, -60.0));
        assert!(!standard_gib(0.0, -60.0));
        assert_eq!(SHOT_LEAD, 0.0);
        assert_eq!(SOUND_CHANNEL, 2);
        assert_eq!(SOUND_ATTEN, 1.0);
        assert_eq!(LOOP_SOUND_CHANNEL, 0);
        assert_eq!(LOOP_SOUND_VOLUME, 1.0);
        assert_eq!(LOOP_SOUND_ATTEN, 1.0);
        assert_eq!(STANDARD_GIB_ATTEN, 1.0);
        assert_eq!(CORPSE_FLAG, 2);
        assert!(alive_enemy(true, 1.0));
        assert!(!alive_enemy(true, 0.0));
        assert!(!alive_enemy(false, 10.0));
        assert_eq!(corpse_flags(0), 2);
        assert_eq!(corpse_flags(1), 3);
    }
}
