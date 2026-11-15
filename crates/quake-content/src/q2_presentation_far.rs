// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapon presentation kernels. Pure core of
//! `src/content/q2/foundation/weapons/presentation.ts`,
//! `generic-frame.ts`.

/// Attack frame range: (46-offset .. 53) or ducked (160-offset .. 168).
pub fn attack_frames(ducked: bool, offset: i32) -> (i32, i32) {
    if ducked {
        (160 - offset, 168)
    } else {
        (46 - offset, 53)
    }
}
/// Reverse frame range.
pub fn reverse_frames(ducked: bool) -> (i32, i32) {
    if ducked {
        (173, 169)
    } else {
        (66, 62)
    }
}
/// Millisecond-rounded sum.
pub fn millisecond_sum(time: f64, seconds: f64) -> f64 {
    ((time * 1000.0).round() as i64 + (seconds * 1000.0).round() as i64) as f64 / 1000.0
}
/// Animation base rate: quick-switch fast frame 20 else 10.
pub fn animation_rate(
    quick_switch: bool,
    frame_seconds: f64,
    activating_or_dropping: bool,
    frame: i32,
    quad: bool,
    haste: bool,
) -> i32 {
    let mut rate = if quick_switch && frame_seconds <= 0.05 && activating_or_dropping {
        20
    } else {
        10
    };
    if frame != 0 {
        if quad {
            rate *= 2;
        }
        if haste {
            rate *= 2;
        }
    }
    rate
}
/// Recoil factor: duration 0 -> impulse (now == kickTime); else clamped fraction.
pub fn recoil_factor(now: f64, kick_time: f64, kick_until: f64, kick_duration: f64) -> f64 {
    if kick_duration == 0.0 {
        if now == kick_time {
            1.0
        } else {
            0.0
        }
    } else {
        ((kick_until - now) / kick_duration).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod q2_presentation_far_tests {
    use super::*;

    #[test]
    fn frames() {
        assert_eq!(attack_frames(false, 1), (45, 53));
        assert_eq!(attack_frames(true, 1), (159, 168));
        assert_eq!(attack_frames(false, 0), (46, 53));
        assert_eq!(attack_frames(true, 0), (160, 168));
        assert_eq!(reverse_frames(false), (66, 62));
        assert_eq!(reverse_frames(true), (173, 169));
        assert_eq!(millisecond_sum(1.2344, 0.1), 1.334);
        assert_eq!(animation_rate(true, 0.05, true, 5, false, false), 20);
        assert_eq!(animation_rate(true, 0.06, true, 5, false, false), 10);
        assert_eq!(animation_rate(false, 0.05, true, 5, true, true), 40);
        assert_eq!(animation_rate(false, 0.05, true, 0, true, true), 10);
    }

    #[test]
    fn recoil() {
        assert_eq!(recoil_factor(1.0, 1.0, 2.0, 0.0), 1.0);
        assert_eq!(recoil_factor(2.0, 1.0, 2.0, 0.0), 0.0);
        assert_eq!(recoil_factor(1.5, 1.0, 2.0, 1.0), 0.5);
        assert_eq!(recoil_factor(3.0, 1.0, 2.0, 1.0), 0.0);
        assert_eq!(recoil_factor(0.0, 1.0, 2.0, 1.0), 1.0);
    }
}
