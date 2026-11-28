// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 spawn kernels. Pure core of
//! `src/content/q1/foundation/spawns.ts` (pure tables/constants).

/// Barrel health.
pub const BARREL_HEALTH: i32 = 20;
/// Barrel bounds z: explobox2 32 else 64.
pub fn barrel_z(explobox2: bool) -> f64 {
    if explobox2 {
        32.0
    } else {
        64.0
    }
}
/// Barrel model.
pub fn barrel_model(explobox2: bool) -> &'static str {
    if explobox2 {
        "maps/b_exbox2.bsp"
    } else {
        "maps/b_explob.bsp"
    }
}
/// Trigger sound by `sounds` value.
pub fn trigger_sound(sounds: i32) -> Option<&'static str> {
    match sounds {
        1 => Some("misc/secret.wav"),
        2 => Some("misc/talk.wav"),
        3 => Some("misc/trigger1.wav"),
        _ => None,
    }
}
/// Trigger wait: once -1 else default 0.2.
pub fn trigger_wait(once: bool, wait: f64) -> f64 {
    if once {
        -1.0
    } else if wait == 0.0 {
        0.2
    } else {
        wait
    }
}
/// Secret default message.
pub const SECRET_MESSAGE: &str = "$qc_found_secret";
/// Teleport flag bit for quiet teleports.
pub const TELEPORT_QUIET_FLAG: i32 = 2;
/// Light pattern: flag 1 -> "a" else "m".
pub fn light_pattern(spawnflags: i32) -> &'static str {
    if (spawnflags & 1) != 0 {
        "a"
    } else {
        "m"
    }
}
/// Light style threshold.
pub const LIGHT_STYLE_THRESHOLD: i32 = 32;
/// Counter default count.
pub const COUNTER_DEFAULT: i32 = 2;
