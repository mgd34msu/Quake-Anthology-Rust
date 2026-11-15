// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 player presentation kernels. Pure core of
//! `src/content/q3/presentation/players.ts` (cg_players.c): custom sound
//! names, qpath, color bits, sphere angles, and powerup visibility.

pub const MASK_PLAYERSOLID: i32 = 1 | 0x10000 | 0x200_0000;
pub const MASK_WATER: i32 = 8 | 16 | 32;
pub const EF_DEAD: i32 = 1;
pub const EF_KAMIKAZE: i32 = 0x200;
pub const QPATH_MAX: usize = 63;
pub const SPHERE_BYTES: i32 = 255;

/// Ordered custom sound names.
pub const CUSTOM_SOUND_NAMES: &[&str] = &[
    "*death1.wav",
    "*death2.wav",
    "*death3.wav",
    "*jump1.wav",
    "*pain25_1.wav",
    "*pain50_1.wav",
    "*pain75_1.wav",
    "*pain100_1.wav",
    "*falling1.wav",
    "*gasp.wav",
    "*drown.wav",
    "*fall1.wav",
    "*taunt.wav",
];

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// qpath: first 63 chars.
pub fn qpath(value: &str) -> String {
    value.chars().take(QPATH_MAX).collect()
}

/// Player color from a 1..=7 bit value, else white.
pub fn player_color(bits: i32) -> [f64; 3] {
    if bits < 1 || bits > 7 {
        [1.0, 1.0, 1.0]
    } else {
        [
            if (bits & 4) != 0 { 1.0 } else { 0.0 },
            if (bits & 2) != 0 { 1.0 } else { 0.0 },
            if (bits & 1) != 0 { 1.0 } else { 0.0 },
        ]
    }
}

/// Sphere effect angle: byte-cycled time over the divisor.
pub fn sphere_angle(time: i32, divisor: i32) -> f64 {
    f(f(f(
        ((time / divisor) & SPHERE_BYTES) as f64 * f(std::f64::consts::PI * 2.0)
    )) / 255.0)
}

/// Regen shader visible on the second 100ms tick of each second.
pub fn regen_visible(time: i32) -> bool {
    (time / 100) % 10 == 1
}

/// New-animation speed scale by haste.
pub fn animation_speed(haste: bool) -> f64 {
    if haste {
        1.5
    } else {
        1.0
    }
}

#[cfg(test)]
mod q3_players_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MASK_PLAYERSOLID, 1 | 0x10000 | 0x2000000);
        assert_eq!(MASK_WATER, 56);
        assert_eq!(EF_KAMIKAZE, 0x200);
        assert_eq!(CUSTOM_SOUND_NAMES.len(), 13);
        assert_eq!(CUSTOM_SOUND_NAMES[0], "*death1.wav");
        assert_eq!(CUSTOM_SOUND_NAMES[12], "*taunt.wav");
        assert_eq!(QPATH_MAX, 63);
    }

    #[test]
    fn helpers() {
        assert_eq!(qpath("abc"), "abc");
        assert_eq!(qpath(&"x".repeat(100)).len(), 63);
        assert_eq!(player_color(0), [1.0, 1.0, 1.0]);
        assert_eq!(player_color(8), [1.0, 1.0, 1.0]);
        assert_eq!(player_color(4), [1.0, 0.0, 0.0]);
        assert_eq!(player_color(3), [0.0, 1.0, 1.0]);
        assert_eq!(sphere_angle(0, 10), 0.0);
        assert!(sphere_angle(2550, 10) > 0.0);
        assert!(regen_visible(100));
        assert!(regen_visible(1100));
        assert!(!regen_visible(200));
        assert_eq!(animation_speed(true), 1.5);
        assert_eq!(animation_speed(false), 1.0);
    }
}
