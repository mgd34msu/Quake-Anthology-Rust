// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missionpack misc world kernels. Pure core of `rogue-hazards.ts`,
//! `hipnotic-misc.ts`, and `rogue-plats.ts`. Entity wiring stays host-bound.

/// Quake shove on one axis: `random * intensity * 2 - intensity`.
pub fn quake_shove(random: f64, intensity: f64) -> f64 {
    random * intensity * 2.0 - intensity
}

/// Quake rumble period (1s).
pub const QUICK_RUMBLE: f64 = 1.0;
/// Quake stop delay: flag 1 ? random * wait : wait.
pub fn quake_stop_delay(spawnflags: i32, random: f64, wait: f64) -> f64 {
    if spawnflags & 1 != 0 {
        random * wait
    } else {
        wait
    }
}
/// Saw start delay (0.1s).
pub const SAW_START_DELAY: f64 = 0.1;
/// Lightning trail chain delay vs retry (frags vs 0.05).
pub const TRAIL_RETRY: f64 = 0.05;

/// Exploder damage default (120), floored at 0.
pub fn exploder_damage(damage: f64) -> f64 {
    if damage == 0.0 {
        120.0
    } else {
        damage.max(0.0)
    }
}
/// Exploder speed default (1).
pub fn exploder_speed(speed: f64) -> f64 {
    if speed == 0.0 {
        1.0
    } else {
        speed
    }
}
/// Exploder volume default: multi 0.5, single 1.
pub fn exploder_volume(multi: bool) -> f64 {
    if multi {
        0.5
    } else {
        1.0
    }
}
/// Multi-exploder wait/duration defaults.
pub const MULTI_WAIT: f64 = 0.25;
pub const MULTI_DURATION: f64 = 1.0;
/// Rubble touch damage (10) and re-touch pause (0.1).
pub const HIP_RUBBLE_DAMAGE: f64 = 10.0;
pub const HIP_RUBBLE_PAUSE: f64 = 0.1;
/// Rubble fling speeds: xy 70 * (2r - 1), z 140 + 70r, spin <= 600.
pub const RUBBLE_FLING_XY: f64 = 70.0;
pub const RUBBLE_FLING_BASE_Z: f64 = 140.0;
pub const RUBBLE_SPIN: f64 = 600.0;
/// Rubble removal window: 13 + r * 10.
pub fn rubble_lifetime(random: f64) -> f64 {
    13.0 + random * 10.0
}
/// Rubble model variant pick: floor(1 + 3r) -> 1, 3, 2 models.
pub fn rubble_variant(random: f64) -> i32 {
    let which = (1.0 + 3.0 * random).floor() as i32;
    if which == 1 {
        1
    } else if which == 2 {
        3
    } else {
        2
    }
}
/// Earthquake damage default (0.8).
pub const EARTHQUAKE_DAMAGE: f64 = 0.8;

/// New platform speed default (150) and default sound set (2).
pub const PLAT_SPEED: f64 = 150.0;
pub const PLAT_SOUNDS: i32 = 2;
/// New platform call delays: same level 0.5, else 0.1.
pub fn plat_call_delay(same_level: bool) -> f64 {
    if same_level {
        0.5
    } else {
        0.1
    }
}
/// New platform last-move gate (2s).
pub const PLAT_LAST_MOVE: f64 = 2.0;
/// `explode` sound pick: short below 120, long at/above.
pub fn explosion_sound(damage: f64) -> &'static str {
    if damage < 120.0 {
        "misc/shortexp.wav"
    } else {
        "misc/longexpl.wav"
    }
}

/// Scheduled sound wait/delay defaults.
pub const SOUND_WAIT: f64 = 20.0;
pub const SOUND_DELAY: f64 = 2.0;
/// Earthquake ground jitter z.
pub const QUAKE_JITTER_Z: f64 = 150.0;

/// Particle field step.
pub const PARTICLE_STEP: f64 = 16.0;
/// Particle field count default.
pub const PARTICLE_COUNT: i32 = 2;
/// Particle field color default.
pub const PARTICLE_COLOR: i32 = 192;
/// Toggle wall displacement.
pub const TOGGLE_DISPLACEMENT: f64 = 8000.0;
/// Wallsprite offset along forward.
pub const WALLSPRITE_OFFSET: f64 = 0.2;

/// Wallsprite pitch mapping.
pub fn wallsprite_pitch(x: f64, y: f64, z: f64) -> f64 {
    if x == 0.0 && y == -1.0 && z == 0.0 {
        -90.0
    } else if x == 0.0 && y == -2.0 && z == 0.0 {
        90.0
    } else {
        x
    }
}

/// Rubble throw speed.
pub const RUBBLE_THROW_SPEED: f64 = 300.0;
/// Rubble lifetime.
pub const RUBBLE_THROW_LIFETIME: f64 = 30.0;
/// Rubble generator delay default.
pub const RUBBLE_GEN_DELAY: f64 = 5.0;
/// Explosion trigger health default.
pub const EXPLOSION_TRIGGER_HEALTH: i32 = 20;
/// Explosion trigger remove delay.
pub const EXPLOSION_TRIGGER_REMOVE: f64 = 0.1;

/// Earthquake defaults.
pub const QUAKE_DELAY: f64 = 20.0;
pub const QUAKE_WAIT: f64 = 60.0;
pub const QUAKE_WEAPON: f64 = 40.0;
/// Earthquake field intensity: (weapon || 40) * 0.5.
pub fn quake_field_intensity(weapon: f64) -> f64 {
    (if weapon == 0.0 { 40.0 } else { weapon }) * 0.5
}
/// Buzzsaw defaults.
pub const SAW_SPEED: f64 = 10.0;
pub const SAW_AMMO: i32 = 10;
/// Lightning trail defaults.
pub const LTRAIL_AMMO: i32 = 25;
pub const LTRAIL_WEAPON: f64 = 0.3;
pub const LTRAIL_FRAGS: f64 = 0.3;

/// New platform fallback height: bounds height - 8.
pub fn plat_height(height: f64, bounds_height: f64) -> (f64, bool) {
    let mut height = height.abs();
    let mut negative = height < 0.0;
    if height == 0.0 {
        negative = true;
        height = bounds_height - 8.0;
    }
    (height, negative)
}

#[cfg(test)]
mod misc_world_tests {
    use super::*;

    #[test]
    fn quakes_and_exploders() {
        assert_eq!(quake_shove(0.5, 100.0), 0.0);
        assert_eq!(quake_shove(1.0, 100.0), 100.0);
        assert_eq!(quake_shove(0.0, 100.0), -100.0);
        assert_eq!(QUICK_RUMBLE, 1.0);
        assert_eq!(quake_stop_delay(1, 0.5, 10.0), 5.0);
        assert_eq!(quake_stop_delay(0, 0.5, 10.0), 10.0);
        assert_eq!(SAW_START_DELAY, 0.1);
        assert_eq!(TRAIL_RETRY, 0.05);
        assert_eq!(exploder_damage(0.0), 120.0);
        assert_eq!(exploder_damage(50.0), 50.0);
        assert_eq!(exploder_damage(-5.0), 0.0);
        assert_eq!(exploder_speed(0.0), 1.0);
        assert_eq!(exploder_speed(3.0), 3.0);
        assert_eq!(exploder_volume(true), 0.5);
        assert_eq!(exploder_volume(false), 1.0);
        assert_eq!(MULTI_WAIT, 0.25);
        assert_eq!(MULTI_DURATION, 1.0);
        assert_eq!(HIP_RUBBLE_DAMAGE, 10.0);
        assert_eq!(HIP_RUBBLE_PAUSE, 0.1);
        assert_eq!(RUBBLE_FLING_XY, 70.0);
        assert_eq!(rubble_lifetime(0.5), 18.0);
        assert_eq!(rubble_variant(0.0), 1);
        assert_eq!(rubble_variant(0.4), 3);
        assert_eq!(rubble_variant(0.9), 2);
        assert_eq!(EARTHQUAKE_DAMAGE, 0.8);
        assert_eq!(explosion_sound(119.9), "misc/shortexp.wav");
        assert_eq!(explosion_sound(120.0), "misc/longexpl.wav");
        assert_eq!(SOUND_WAIT, 20.0);
        assert_eq!(QUAKE_JITTER_Z, 150.0);
        assert_eq!(PARTICLE_STEP, 16.0);
        assert_eq!(TOGGLE_DISPLACEMENT, 8000.0);
        assert_eq!(wallsprite_pitch(0.0, -1.0, 0.0), -90.0);
        assert_eq!(RUBBLE_THROW_SPEED, 300.0);
        assert_eq!(EXPLOSION_TRIGGER_HEALTH, 20);
        assert_eq!(QUAKE_WAIT, 60.0);
        assert_eq!(quake_field_intensity(0.0), 20.0);
        assert_eq!(LTRAIL_AMMO, 25);
    }

    #[test]
    fn plats() {
        assert_eq!(plat_call_delay(true), 0.5);
        assert_eq!(plat_call_delay(false), 0.1);
        assert_eq!(PLAT_LAST_MOVE, 2.0);
        assert_eq!(PLAT_SPEED, 150.0);
        assert_eq!(PLAT_SOUNDS, 2);
        assert_eq!(plat_height(-10.0, 100.0), (10.0, false));
        assert_eq!(plat_height(0.0, 100.0), (92.0, true));
    }
}
