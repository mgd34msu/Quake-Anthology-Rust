// SPDX-License-Identifier: GPL-2.0-or-later
//! LMCTF hook. Port of the pure core of
//! `src/content/q2/equipment/lmctf-grapple.ts` (p_weapon.c hook). Attach/emit
//! host wiring stays out.

/// Hook launch constants.
pub const HOOK_DAMAGE: i32 = 2;
pub const HOOK_HEALTH: i32 = 59;
pub const HOOK_SPEED: f64 = 800.0;
pub const HOOK_CLIP_MASK: i64 = 0x6000003;
/// Damage means of death and world flags for hook hits.
pub const HOOK_MEANS: i32 = 60;
pub const HOOK_FLAGS: i32 = 4;
/// Tick repeat cadence: every 7th frame; first hit 8, repeats 1.
pub const HOOK_REPEAT_PERIOD: i64 = 7;
pub const HOOK_FIRST_DAMAGE: i32 = 8;
pub const HOOK_REPEAT_DAMAGE: i32 = 1;
/// Think stops when the hook length reaches 126.
pub const HOOK_THINK_MAX_LENGTH: i32 = 126;
/// Think sound cadence: 0.4s flying, 0.8s attached.
pub const HOOK_THINK_AIR: f64 = 0.4;
pub const HOOK_THINK_ATTACHED: f64 = 0.8;
/// Cable draw only beyond 64 units.
pub const CABLE_MIN_LENGTH: f64 = 64.0;
/// Zero gravity while attached (state 2) under 50 units.
pub const ZERO_GRAVITY_LENGTH: i32 = 50;

/// Whether the hook think continues past this length.
pub fn think_continues(hook_length: i32) -> bool {
    hook_length > HOOK_THINK_MAX_LENGTH
}

/// Pull speed table from cable distance (truncated length).
pub fn pull_speed(distance: i32) -> i32 {
    if distance > 120 {
        800
    } else if distance > 100 {
        distance * 5
    } else if distance > 80 {
        distance * 4
    } else if distance > 40 {
        distance * 3
    } else if distance > 20 {
        distance * 2
    } else if distance > 10 {
        distance
    } else {
        1
    }
}

/// Gravity scale for an actor (0 or 1).
pub fn gravity_scale(hook_state: i32, hook_length: i32) -> i32 {
    if hook_state == 2 && hook_length < ZERO_GRAVITY_LENGTH {
        0
    } else {
        1
    }
}

/// Repeat-hit gate: first hit always, repeats on frame % 7 (new frame).
pub fn repeat_hit(frame: i64, last_frame: i64, repeated: bool) -> bool {
    !repeated || (frame % HOOK_REPEAT_PERIOD == 0 && frame != last_frame)
}

/// Hook launch hand offset: forward 8, right +-8 by hand, height view-8.
pub fn fire_side(hand: &str) -> f64 {
    match hand {
        "left" => -8.0,
        "center" => 0.0,
        _ => 8.0,
    }
}

#[cfg(test)]
mod lmctf_tests {
    use super::*;

    #[test]
    fn hook_cases() {
        assert!(think_continues(127));
        assert!(!think_continues(126));
        assert_eq!(pull_speed(121), 800);
        assert_eq!(pull_speed(120), 600);
        assert_eq!(pull_speed(100), 400);
        assert_eq!(pull_speed(80), 240);
        assert_eq!(pull_speed(40), 80);
        assert_eq!(pull_speed(20), 20);
        assert_eq!(pull_speed(10), 1);
        assert_eq!(pull_speed(5), 1);
        assert_eq!(gravity_scale(2, 49), 0);
        assert_eq!(gravity_scale(2, 50), 1);
        assert_eq!(gravity_scale(1, 10), 1);
        assert!(repeat_hit(7, 0, true));
        assert!(!repeat_hit(8, 0, true));
        assert!(!repeat_hit(7, 7, true));
        assert!(repeat_hit(8, 0, false));
        assert_eq!(fire_side("left"), -8.0);
        assert_eq!(fire_side("center"), 0.0);
        assert_eq!(HOOK_CLIP_MASK, 0x6000003);
        assert_eq!((HOOK_DAMAGE, HOOK_HEALTH), (2, 59));
    }
}
