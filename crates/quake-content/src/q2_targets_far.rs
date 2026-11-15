// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 target kernels. Pure core of
//! `src/content/q2/foundation/targets.ts`.

/// Worldspawn model.
pub const WORLDSPAWN_MODEL: &str = "*0";
/// Bodyque count.
pub const BODYQUE_COUNT: usize = 8;
/// Bodyque server flags.
pub const BODYQUE_FLAGS: i32 = 1;
/// Animated light-style seed patterns (12).
pub const LIGHT_STYLES: [&str; 12] = [
    "m",
    "mmnmmommommnonmmonqnmmo",
    "abcdefghijklmnopqrstuvwxyzyxwvutsrqponmlkjihgfedcba",
    "mmmmmaaaaammmmmaaaaaabcdefgabcdefg",
    "mamamamamama",
    "jklmnopqrstuvwxyzyxwvutsrqponmlkj",
    "nmonqnmomnmomomno",
    "mmmaaaabcdefgmmmmaaaammmaamm",
    "mmmaaammmaaammmabcdefaaaammmmabcdefmmmaaaa",
    "aaaaaaaazzzzzzzz",
    "mmamammmmammamamaaamammma",
    "abcdefghijklmnopqrrqponmlkjihgfedcba",
];

/// Unrotate a landmark vector (negated angles).
pub fn unrotate_landmark(vector: [f64; 3], angles: [f64; 3]) -> [f64; 3] {
    let pitch = -angles[0] * std::f64::consts::PI / 180.0;
    let roll = -angles[2] * std::f64::consts::PI / 180.0;
    let yaw = -angles[1] * std::f64::consts::PI / 180.0;
    let x = [
        vector[0],
        vector[1] * pitch.cos() - vector[2] * pitch.sin(),
        vector[1] * pitch.sin() + vector[2] * pitch.cos(),
    ];
    let y = [
        x[0] * roll.cos() + x[2] * roll.sin(),
        x[1],
        -x[0] * roll.sin() + x[2] * roll.cos(),
    ];
    [
        y[0] * yaw.cos() - y[1] * yaw.sin(),
        y[0] * yaw.sin() + y[1] * yaw.cos(),
        y[2],
    ]
}
/// Light pattern by index.
pub fn light_pattern(index: usize) -> Option<&'static str> {
    LIGHT_STYLES.get(index).copied()
}

#[cfg(test)]
mod q2_targets_tests {
    use super::*;

    #[test]
    fn styles() {
        assert_eq!(LIGHT_STYLES.len(), 12);
        assert_eq!(light_pattern(0), Some("m"));
        assert_eq!(
            light_pattern(2),
            Some("abcdefghijklmnopqrstuvwxyzyxwvutsrqponmlkjihgfedcba")
        );
        assert_eq!(
            light_pattern(11),
            Some("abcdefghijklmnopqrrqponmlkjihgfedcba")
        );
        assert_eq!(light_pattern(12), None);
        assert_eq!(WORLDSPAWN_MODEL, "*0");
        assert_eq!(BODYQUE_COUNT, 8);
        assert_eq!(BODYQUE_FLAGS, 1);
    }

    #[test]
    fn unrotate() {
        let origin = unrotate_landmark([1.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
        assert_eq!(origin, [1.0, 0.0, 0.0]);
        let yaw90 = unrotate_landmark([1.0, 0.0, 0.0], [0.0, 90.0, 0.0]);
        assert!(yaw90[0].abs() < 1e-12);
        assert!((yaw90[1] + 1.0).abs() < 1e-12);
    }
}
