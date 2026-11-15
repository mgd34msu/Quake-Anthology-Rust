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

#[cfg(test)]
mod q1_spawns_tests {
    use super::*;

    #[test]
    fn barrels() {
        assert_eq!(BARREL_HEALTH, 20);
        assert_eq!(barrel_z(true), 32.0);
        assert_eq!(barrel_z(false), 64.0);
        assert_eq!(barrel_model(true), "maps/b_exbox2.bsp");
        assert_eq!(barrel_model(false), "maps/b_explob.bsp");
    }

    #[test]
    fn triggers() {
        assert_eq!(trigger_sound(1), Some("misc/secret.wav"));
        assert_eq!(trigger_sound(2), Some("misc/talk.wav"));
        assert_eq!(trigger_sound(3), Some("misc/trigger1.wav"));
        assert_eq!(trigger_sound(0), None);
        assert_eq!(trigger_wait(true, 5.0), -1.0);
        assert_eq!(trigger_wait(false, 0.0), 0.2);
        assert_eq!(trigger_wait(false, 0.5), 0.5);
        assert_eq!(SECRET_MESSAGE, "$qc_found_secret");
        assert_eq!(TELEPORT_QUIET_FLAG, 2);
        assert_eq!(light_pattern(1), "a");
        assert_eq!(light_pattern(0), "m");
        assert_eq!(LIGHT_STYLE_THRESHOLD, 32);
        assert_eq!(COUNTER_DEFAULT, 2);
    }
}
