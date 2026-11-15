// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_targets_live;` to lib.rs (orchestrator step).
//! Q2 base-entity targets live kernels. Pure core of
//! `src/content/q2/base/entities/targets.ts` (`Q2BaseTargets` and
//! `q2TargetLaserThink`). Host trace/damage/emit wiring stays out; the
//! spawn setup, skin/frame selection, laser mask, lightramp pattern, and
//! crosslevel/earthquake timers below are exact.

/// Laser beam width: flag 64 selects 16, else 4.
pub fn laser_width(spawnflags: i32) -> i32 {
    if (spawnflags & 64) != 0 {
        16
    } else {
        4
    }
}

/// Laser skin by color flag.
pub fn laser_skin(spawnflags: i32) -> i32 {
    if (spawnflags & 2) != 0 {
        0xf2f2f0f0u32 as i32
    } else if (spawnflags & 4) != 0 {
        0xd0d1d2d3u32 as i32
    } else if (spawnflags & 8) != 0 {
        0xf3f3f1f1u32 as i32
    } else if (spawnflags & 16) != 0 {
        0xdcdddedfu32 as i32
    } else if (spawnflags & 32) != 0 {
        0xe0e1e2e3u32 as i32
    } else {
        0
    }
}

/// Laser pierce mask.
pub const LASER_MASK: i64 = 0x6000001;
/// Laser range.
pub const LASER_RANGE: f64 = 2048.0;
/// Laser spark count: tracking beams use 8, static 4.
pub fn laser_spark_count(tracking: bool) -> i32 {
    if tracking {
        8
    } else {
        4
    }
}

/// Laser tracking flag: a changed direction sets the high bit.
pub const LASER_TRACK_FLAG: i32 = 0x80000000u32 as i32;
/// Laser on flag.
pub const LASER_ON_FLAG: i32 = 1;
/// Laser render flags.
pub const LASER_RENDER_FLAGS: i32 = 0xa0;

/// Whether a laser tick still runs (on flag set).
pub fn laser_on(spawnflags: i32) -> bool {
    (spawnflags & LASER_ON_FLAG) != 0
}

/// Laser end point: origin plus movedir * range.
pub fn laser_end(origin: [f64; 3], movedir: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + movedir[0] * LASER_RANGE,
        origin[1] + movedir[1] * LASER_RANGE,
        origin[2] + movedir[2] * LASER_RANGE,
    ]
}

/// Laser damage default.
pub fn laser_damage_default(damage: i32) -> i32 {
    if damage != 0 {
        damage
    } else {
        1
    }
}

/// Laser bounds for movers.
pub const LASER_BOUNDS: [[f64; 3]; 2] = [[-8.0, -8.0, -8.0], [8.0, 8.0, 8.0]];

/// Lightramp message validity: two distinct lowercase letters, named
/// target, and not deathmatch.
pub fn lightramp_valid(message: &str, target: &str, deathmatch: bool) -> bool {
    if deathmatch || target.is_empty() || message.len() != 2 {
        return false;
    }
    let bytes = message.as_bytes();
    bytes[0].is_ascii_lowercase()
        && bytes[1].is_ascii_lowercase()
        && bytes[0] != bytes[1]
}

/// Lightramp endpoints from the message (a=0 .. z=25).
pub fn lightramp_endpoints(message: &str) -> Option<(i32, i32)> {
    if message.len() != 2 {
        return None;
    }
    let b = message.as_bytes();
    if !b[0].is_ascii_lowercase() || !b[1].is_ascii_lowercase() {
        return None;
    }
    Some(((b[0] - b'a') as i32, (b[1] - b'a') as i32))
}

/// Lightramp level char: 97 + from + elapsed/speed * (to - from).
pub fn lightramp_level(from: i32, to: i32, elapsed: f64, speed: f64) -> char {
    let level = (97.0 + from as f64 + (elapsed / speed) * (to - from) as f64).trunc() as i32;
    char::from_u32((level & 255) as u32).unwrap_or('a')
}

/// Temp-entity effect name: `q2:temp-<style & 255>`.
pub fn temp_effect(style: i32) -> String {
    format!("q2:temp-{}", style & 255)
}

/// Spawner spawn fields originate from the trigger origin/angles.
pub fn spawner_origin(origin: [f64; 3]) -> [f64; 3] {
    origin
}

/// Blaster effects: classic 8, rerelease flag-gated 0 or 64.
pub fn blaster_effects(classic: bool, spawnflags: i32) -> i32 {
    if classic {
        8
    } else if (spawnflags & 2) != 0 {
        0
    } else if (spawnflags & 1) != 0 {
        64
    } else {
        8
    }
}

/// Blaster defaults: damage 15, speed 1000, sound laser2.
pub const BLASTER_DAMAGE: i32 = 15;
pub const BLASTER_SPEED: f64 = 1000.0;
pub const BLASTER_SOUND: &str = "weapons/laser2.wav";
pub const BLASTER_MEANS: i32 = 33;

/// Crosslevel think: fires when the low byte of server flags covers the spawnflags.
pub fn crosslevel_fires(spawnflags: i32, server_flags: i32) -> bool {
    spawnflags == (server_flags & 255 & spawnflags)
}

/// Crosslevel trigger: ORs spawnflags into server flags.
pub fn crosslevel_or(server_flags: i32, spawnflags: i32) -> i32 {
    server_flags | spawnflags
}

/// Crosslevel target delay default.
pub fn crosslevel_delay(delay: f64) -> f64 {
    if delay != 0.0 {
        delay
    } else {
        1.0
    }
}

/// Earthquake defaults.
pub const QUAKE_COUNT_DEFAULT: i32 = 5;
pub const QUAKE_SPEED_DEFAULT: f64 = 200.0;

/// Earthquake activation sets the end timestamp.
pub fn quake_deadline(now: f64, count: i32) -> f64 {
    now + count as f64
}

/// Earthquake tick reschedules while now is before the deadline.
pub fn quake_alive(now: f64, deadline: f64) -> bool {
    now < deadline
}

/// Earthquake launch z: speed * (100 / mass).
pub fn quake_launch_z(speed: f64, mass: f64) -> f64 {
    speed * (100.0 / mass)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laser_cases() {
        assert_eq!(laser_width(64), 16);
        assert_eq!(laser_width(0), 4);
        assert_eq!(laser_skin(2), 0xf2f2f0f0u32 as i32);
        assert_eq!(laser_skin(4), 0xd0d1d2d3u32 as i32);
        assert_eq!(laser_skin(8), 0xf3f3f1f1u32 as i32);
        assert_eq!(laser_skin(16), 0xdcdddedfu32 as i32);
        assert_eq!(laser_skin(32), 0xe0e1e2e3u32 as i32);
        assert_eq!(laser_skin(0), 0);
        assert_eq!(laser_spark_count(true), 8);
        assert_eq!(laser_spark_count(false), 4);
        assert!(laser_on(1));
        assert!(!laser_on(0));
        assert_eq!(laser_end([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]), [2048.0, 0.0, 0.0]);
        assert_eq!(laser_damage_default(0), 1);
        assert_eq!(laser_damage_default(5), 5);
    }

    #[test]
    fn lightramp_cases() {
        assert!(lightramp_valid("ab", "light", false));
        assert!(!lightramp_valid("aa", "light", false));
        assert!(!lightramp_valid("AB", "light", false));
        assert!(!lightramp_valid("ab", "", false));
        assert!(!lightramp_valid("ab", "light", true));
        assert_eq!(lightramp_endpoints("az"), Some((0, 25)));
        assert_eq!(lightramp_endpoints("a"), None);
        assert_eq!(lightramp_level(0, 25, 0.0, 4.0), 'a');
        assert_eq!(lightramp_level(0, 25, 4.0, 4.0), 'z');
    }

    #[test]
    fn misc_targets() {
        assert_eq!(temp_effect(3), "q2:temp-3");
        assert_eq!(temp_effect(300), "q2:temp-44");
        assert_eq!(blaster_effects(true, 0), 8);
        assert_eq!(blaster_effects(false, 2), 0);
        assert_eq!(blaster_effects(false, 1), 64);
        assert_eq!(blaster_effects(false, 0), 8);
        assert_eq!(BLASTER_DAMAGE, 15);
        assert!(crosslevel_fires(5, 5));
        assert!(crosslevel_fires(0, 0));
        assert!(!crosslevel_fires(3, 2));
        assert_eq!(crosslevel_or(2, 4), 6);
        assert_eq!(crosslevel_delay(0.0), 1.0);
        assert_eq!(crosslevel_delay(2.5), 2.5);
        assert_eq!(quake_deadline(10.0, 5), 15.0);
        assert!(quake_alive(14.0, 15.0));
        assert!(!quake_alive(15.0, 15.0));
        assert_eq!(quake_launch_z(200.0, 200.0), 100.0);
        assert_eq!(quake_launch_z(200.0, 100.0), 200.0);
        assert_eq!(QUAKE_COUNT_DEFAULT, 5);
    }
}
