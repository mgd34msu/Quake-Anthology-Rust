// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 doors, buttons, platforms. Port of the pure core of
//! `src/content/q1/foundation/movers.ts` (doors.qc/button.qc/plats.qc).

/// Crusher spawnflag bits.
pub const DOOR_CRUSHER: i32 = 64;
pub const DOOR_NONSOLID: i32 = 4096;

/// Door sound by sounds index and motion.
pub fn door_sound(sounds: i32, moving: bool) -> &'static str {
    match sounds {
        1 => {
            if moving {
                "doors/doormv1.wav"
            } else {
                "doors/drclos4.wav"
            }
        }
        2 => {
            if moving {
                "doors/hydro1.wav"
            } else {
                "doors/hydro2.wav"
            }
        }
        3 => {
            if moving {
                "doors/stndr1.wav"
            } else {
                "doors/stndr2.wav"
            }
        }
        4 => {
            if moving {
                "doors/ddoor1.wav"
            } else {
                "doors/ddoor2.wav"
            }
        }
        _ => "misc/null.wav",
    }
}

/// Door sound pair table.
pub const DOOR_SOUND_PAIRS: [(&str, &str); 5] = [
    ("misc/null.wav", "misc/null.wav"),
    ("doors/drclos4.wav", "doors/doormv1.wav"),
    ("doors/hydro1.wav", "doors/hydro2.wav"),
    ("doors/stndr1.wav", "doors/stndr2.wav"),
    ("doors/ddoor1.wav", "doors/ddoor2.wav"),
];

/// Entity world type: authored field wins (1-3 -> 0-2), else the world type.
pub fn entity_world_type(has_authored: bool, authored: f64, world_type: f64) -> f64 {
    if has_authored && authored > 0.0 && authored <= 3.0 {
        authored - 1.0
    } else {
        world_type
    }
}

/// Key sound pair by world type.
pub fn key_sounds(world_type: i32) -> Option<(&'static str, &'static str)> {
    Some(match world_type {
        0 => ("doors/medtry.wav", "doors/meduse.wav"),
        1 => ("doors/runetry.wav", "doors/runeuse.wav"),
        2 => ("doors/basetry.wav", "doors/baseuse.wav"),
        _ => return None,
    })
}

/// Door spawn defaults: speed 100, wait 3, damage 2; spawnflags 24 forces -1.
pub fn door_defaults(spawnflags: i32, speed: f64, wait: f64, damage: f64) -> (f64, f64, f64) {
    let speed = if speed != 0.0 { speed } else { 100.0 };
    let wait = if spawnflags & 24 != 0 {
        -1.0
    } else if wait != 0.0 {
        wait
    } else {
        3.0
    };
    let damage = if damage != 0.0 { damage } else { 2.0 };
    (speed, wait, damage)
}

/// Door travel distance by edition: rerelease absolute-direction dot,
/// classic signed dot (abs).
pub fn door_distance(movedir: [f64; 3], size: [f64; 3], lip: f64, rerelease: bool) -> f64 {
    let dot = |v: [f64; 3]| v[0] * size[0] + v[1] * size[1] + v[2] * size[2];
    let distance = if rerelease {
        dot([movedir[0].abs(), movedir[1].abs(), movedir[2].abs()])
    } else {
        dot(movedir).abs()
    };
    let lip = if lip != 0.0 { lip } else { 8.0 };
    distance - lip
}

/// Door solids: sourceDoorKeys + flag 4096 -> none, else bsp.
pub fn door_solid(source_door_keys: bool, spawnflags: i32) -> &'static str {
    if source_door_keys && spawnflags & DOOR_NONSOLID != 0 {
        "none"
    } else {
        "bsp"
    }
}

#[cfg(test)]
mod door_tests {
    use super::*;

    #[test]
    fn sound_cases() {
        assert_eq!(door_sound(1, true), "doors/doormv1.wav");
        assert_eq!(door_sound(1, false), "doors/drclos4.wav");
        assert_eq!(door_sound(4, false), "doors/ddoor2.wav");
        assert_eq!(door_sound(0, true), "misc/null.wav");
        assert_eq!(door_sound(9, true), "misc/null.wav");
        assert_eq!(
            DOOR_SOUND_PAIRS[2],
            ("doors/hydro1.wav", "doors/hydro2.wav")
        );
    }

    #[test]
    fn default_cases() {
        assert_eq!(entity_world_type(true, 2.0, 0.0), 1.0);
        assert_eq!(entity_world_type(false, 0.0, 1.0), 1.0);
        assert_eq!(entity_world_type(true, 5.0, 1.0), 1.0);
        assert_eq!(
            key_sounds(1),
            Some(("doors/runetry.wav", "doors/runeuse.wav"))
        );
        assert_eq!(key_sounds(3), None);
        assert_eq!(door_defaults(0, 0.0, 0.0, 0.0), (100.0, 3.0, 2.0));
        assert_eq!(door_defaults(24, 200.0, 1.0, 5.0), (200.0, -1.0, 5.0));
        assert!(
            (door_distance([1.0, 0.0, 0.0], [100.0, 50.0, 20.0], 0.0, true) - 92.0).abs() < 1e-9
        );
        assert!(
            (door_distance([-1.0, 0.0, 0.0], [100.0, 50.0, 20.0], 0.0, false) - 92.0).abs() < 1e-9
        );
        assert_eq!(door_solid(true, DOOR_NONSOLID), "none");
        assert_eq!(door_solid(false, DOOR_NONSOLID), "bsp");
    }
}
