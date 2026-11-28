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
