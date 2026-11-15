// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 infantry kernels. Pure core of
//! `src/content/q2/foundation/monsters/infantry.ts`.

fn f(value: f64) -> f64 {
    f32::from_le_bytes((value as f32).to_le_bytes()) as f64
}

/// Jump: high 150/400 else 100/300.
pub fn jump_forward(high: bool) -> f64 {
    if high {
        150.0
    } else {
        100.0
    }
}
/// Jump up.
pub fn jump_up(high: bool) -> f64 {
    if high {
        400.0
    } else {
        300.0
    }
}
/// Sidestep fire wait: 0.3 + rand*0.3.
pub fn sidestep_wait(rand: f64) -> f64 {
    f(0.3 + rand * 0.3)
}
/// Hold window for attack frame ranges.
pub fn in_attack_window(frame: i32) -> bool {
    (101..=115).contains(&frame) || (301..=315).contains(&frame) || (401..=424).contains(&frame)
}
/// Attack straddle frame.
pub const ATTAK416: i32 = 416;
pub const ATTAK420: i32 = 420;
/// Duck frames: attak103, attak315.
pub const DUCK_FRAMES: [i32; 2] = [103, 315];

#[cfg(test)]
mod q2_infantry_tests {
    use super::*;

    #[test]
    fn jumps() {
        assert_eq!(jump_forward(true), 150.0);
        assert_eq!(jump_forward(false), 100.0);
        assert_eq!(jump_up(true), 400.0);
        assert_eq!(jump_up(false), 300.0);
        assert_eq!(sidestep_wait(0.0), f(0.3));
        assert!((sidestep_wait(1.0) - 0.6).abs() < 1e-6);
    }

    #[test]
    fn windows() {
        assert!(in_attack_window(101));
        assert!(in_attack_window(115));
        assert!(!in_attack_window(116));
        assert!(in_attack_window(315));
        assert!(in_attack_window(424));
        assert!(!in_attack_window(100));
        assert_eq!(ATTAK416, 416);
        assert_eq!(ATTAK420, 420);
        assert_eq!(DUCK_FRAMES, [103, 315]);
    }
}
