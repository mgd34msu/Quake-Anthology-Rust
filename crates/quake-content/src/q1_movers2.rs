// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 button/secret-door kernels. Pure core of
//! `src/content/q1/foundation/movers.ts` (spawn tables).

/// Button sounds by `sounds` value.
pub const BUTTON_SOUNDS: [&str; 4] = [
    "buttons/airbut1.wav",
    "buttons/switch21.wav",
    "buttons/switch02.wav",
    "buttons/switch04.wav",
];
/// Button defaults.
pub const BUTTON_SPEED: i32 = 40;
pub const BUTTON_WAIT: f64 = 1.0;
/// Button lip.
pub const BUTTON_LIP: f64 = 4.0;
/// Secret door sound sets.
pub const SECRET_SOUNDS_1: [&str; 3] =
    ["doors/latch2.wav", "doors/winch2.wav", "doors/drclos4.wav"];
pub const SECRET_SOUNDS_2: [&str; 2] = ["doors/airdoor1.wav", "doors/airdoor2.wav"];
pub const SECRET_SOUNDS_03: [&str; 2] = ["doors/basesec1.wav", "doors/basesec2.wav"];

/// Button sound.
pub fn button_sound(sounds: usize) -> Option<&'static str> {
    BUTTON_SOUNDS.get(sounds).copied()
}
/// Secret door sounds.
pub fn secret_sounds(sounds: i32) -> [Option<&'static str>; 3] {
    match sounds {
        1 => [
            Some("doors/latch2.wav"),
            Some("doors/winch2.wav"),
            Some("doors/drclos4.wav"),
        ],
        2 => [Some("doors/airdoor1.wav"), Some("doors/airdoor2.wav"), None],
        0 | 3 => [Some("doors/basesec1.wav"), Some("doors/basesec2.wav"), None],
        _ => [None, None, None],
    }
}

#[cfg(test)]
mod q1_movers2_tests {
    use super::*;

    #[test]
    fn buttons() {
        assert_eq!(BUTTON_SOUNDS.len(), 4);
        assert_eq!(button_sound(0), Some("buttons/airbut1.wav"));
        assert_eq!(button_sound(3), Some("buttons/switch04.wav"));
        assert_eq!(button_sound(4), None);
        assert_eq!(BUTTON_SPEED, 40);
        assert_eq!(BUTTON_WAIT, 1.0);
        assert_eq!(BUTTON_LIP, 4.0);
    }

    #[test]
    fn secrets() {
        assert_eq!(SECRET_SOUNDS_1.len(), 3);
        assert_eq!(SECRET_SOUNDS_2.len(), 2);
        assert_eq!(
            SECRET_SOUNDS_03,
            ["doors/basesec1.wav", "doors/basesec2.wav"]
        );
        let set = secret_sounds(1);
        assert_eq!(set[0], Some("doors/latch2.wav"));
        assert_eq!(secret_sounds(2)[0], Some("doors/airdoor1.wav"));
        assert_eq!(secret_sounds(0)[0], Some("doors/basesec1.wav"));
        assert_eq!(secret_sounds(9), [None, None, None]);
    }
}
