// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 misc kernels. Pure core of
//! `src/content/q1/missionpacks/world/hipnotic-misc.ts`.

/// Explosion sound threshold: damage < 120 short else long.
pub const EXPLOSION_SOUND_THRESHOLD: i32 = 120;
/// Explosion frame delay: 0.1.
pub const EXPLOSION_FRAME_DELAY: f64 = 0.1;
/// Ambient volume default: 1.
pub const AMBIENT_VOLUME: i32 = 1;
/// Ambient impulse default: 7.
pub const AMBIENT_IMPULSE: i32 = 7;
/// Ambient periodic wait: 20.
pub const AMBIENT_WAIT: f64 = 20.0;
/// Ambient periodic delay: 2.
pub const AMBIENT_DELAY: f64 = 2.0;

/// Explosion sound.
pub fn explosion_sound(damage: i32) -> &'static str {
    if damage < EXPLOSION_SOUND_THRESHOLD {
        "misc/shortexp.wav"
    } else {
        "misc/longexpl.wav"
    }
}
/// Ambient speed: 0 -> 1, -1 -> 0, else kept.
pub fn ambient_speed(speed: i32) -> i32 {
    if speed == 0 {
        1
    } else if speed == -1 {
        0
    } else {
        speed
    }
}
/// Ambient impulse default when flag set.
pub fn ambient_impulse(spawnflags: i32, impulse: i32) -> i32 {
    if (spawnflags & 1) != 0 && impulse == 0 {
        AMBIENT_IMPULSE
    } else {
        impulse
    }
}
/// Periodic reschedule: max(delay, wait*rand).
pub fn reschedule(delay: f64, wait: f64, rand: f64) -> f64 {
    delay.max(wait * rand)
}
