// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 mover kernels. Pure core of
//! `src/content/q1/foundation/movers.ts`.

/// Door sound pairs: (moving, idle) by `sounds` value.
pub const DOOR_SOUNDS: [(&str, &str); 5] = [
    ("misc/null.wav", "misc/null.wav"),
    ("doors/drclos4.wav", "doors/doormv1.wav"),
    ("doors/hydro1.wav", "doors/hydro2.wav"),
    ("doors/stndr1.wav", "doors/stndr2.wav"),
    ("doors/ddoor1.wav", "doors/ddoor2.wav"),
];
/// Door defaults.
pub const DOOR_SPEED: i32 = 100;
pub const DOOR_WAIT: f64 = 3.0;
pub const DOOR_DAMAGE: i32 = 2;
pub const DOOR_LIP: f64 = 8.0;
/// Spawnflag 24 -> wait -1.
pub const DOOR_ONESHOT_FLAG: i32 = 24;
/// Trigger bounds expansion.
pub const TRIGGER_EXPAND_XY: f64 = 60.0;
pub const TRIGGER_EXPAND_Z: f64 = 8.0;

/// Key sounds by world type.
pub fn key_sounds(world_type: i32) -> [Option<&'static str>; 2] {
    match world_type {
        0 => [Some("doors/medtry.wav"), Some("doors/meduse.wav")],
        1 => [Some("doors/runetry.wav"), Some("doors/runeuse.wav")],
        2 => [Some("doors/basetry.wav"), Some("doors/baseuse.wav")],
        _ => [None, None],
    }
}
/// Door sounds by index.
pub fn door_sounds(index: usize) -> Option<(&'static str, &'static str)> {
    DOOR_SOUNDS.get(index).copied()
}
/// Door wait: oneshot flag -> -1 else given.
pub fn door_wait(spawnflags: i32, wait: f64) -> f64 {
    if (spawnflags & DOOR_ONESHOT_FLAG) != 0 {
        -1.0
    } else {
        wait
    }
}
/// Reversed doors.
pub fn door_reversed(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}

#[cfg(test)]
mod q1_movers_tests {
    use super::*;

    #[test]
    fn sounds() {
        assert_eq!(door_sounds(0), Some(("misc/null.wav", "misc/null.wav")));
        assert_eq!(
            door_sounds(4),
            Some(("doors/ddoor1.wav", "doors/ddoor2.wav"))
        );
        assert_eq!(door_sounds(5), None);
        assert_eq!(
            key_sounds(0),
            [Some("doors/medtry.wav"), Some("doors/meduse.wav")]
        );
        assert_eq!(
            key_sounds(1),
            [Some("doors/runetry.wav"), Some("doors/runeuse.wav")]
        );
        assert_eq!(
            key_sounds(2),
            [Some("doors/basetry.wav"), Some("doors/baseuse.wav")]
        );
        assert_eq!(key_sounds(3), [None, None]);
    }

    #[test]
    fn defaults() {
        assert_eq!(DOOR_SPEED, 100);
        assert_eq!(DOOR_WAIT, 3.0);
        assert_eq!(DOOR_DAMAGE, 2);
        assert_eq!(DOOR_LIP, 8.0);
        assert_eq!(door_wait(24, 3.0), -1.0);
        assert_eq!(door_wait(0, 3.0), 3.0);
        assert!(door_reversed(1));
        assert!(!door_reversed(2));
        assert_eq!(TRIGGER_EXPAND_XY, 60.0);
        assert_eq!(TRIGGER_EXPAND_Z, 8.0);
    }
}
