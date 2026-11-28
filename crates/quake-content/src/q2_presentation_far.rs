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
