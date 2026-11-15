// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client policy kernels. Pure core of
//! `src/content/q3/team-arena/client-policy.ts` (g_active.c): spectator
//! follow slots, inactivity timers, and intermission ready edges.

pub const MASK_SPECTATOR: i32 = 1 | 0x10000;
pub const VOTE_FLAGS: i32 = 0x4000 | 0x80000;
pub const EF_TALK: i32 = 0x1000;
pub const EF_FIRING: i32 = 0x100;
pub const SPECTATOR_SPEED: i32 = 400;
pub const INACTIVITY_IDLE: i32 = 60000;
pub const INACTIVITY_WARNING: i32 = 10000;
pub const FOLLOW_PREVIOUS: i32 = -1;
pub const FOLLOW_NEXT: i32 = -2;
pub const BUTTON_ATTACK: i32 = 1;
pub const BUTTON_USE_HOLDABLE: i32 = 4;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Resolve a follow slot: -1 takes follow1, -2 takes follow2.
pub fn follow_slot(spectator_client: i32, follow1: i32, follow2: i32) -> i32 {
    if spectator_client == FOLLOW_PREVIOUS {
        follow1
    } else if spectator_client == FOLLOW_NEXT {
        follow2
    } else {
        spectator_client
    }
}

/// Inactivity reset time for a disabled timer (seconds == 0).
pub fn inactivity_disabled(time: i32) -> i32 {
    time.wrapping_add(INACTIVITY_IDLE)
}

/// Inactivity reset time after activity.
pub fn inactivity_active(time: i32, seconds: i32) -> i32 {
    time.wrapping_add(seconds.wrapping_mul(1000))
}

/// Inactivity drop due (strictly past the deadline).
pub fn inactivity_drop_due(time: i32, deadline: i32) -> bool {
    time > deadline
}

/// Inactivity warning window: inside the last 10 seconds.
pub fn inactivity_warning_due(time: i32, deadline: i32) -> bool {
    time > deadline.wrapping_sub(INACTIVITY_WARNING)
}

/// Intermission ready edge: attack or use-holdable newly pressed.
pub fn ready_edge(buttons: i32, old_buttons: i32) -> bool {
    (buttons & (BUTTON_ATTACK | BUTTON_USE_HOLDABLE) & (old_buttons ^ buttons)) != 0
}

/// Whether a command counts as activity for the inactivity timer.
pub fn is_activity(forward: i32, right: i32, up: i32, buttons: i32) -> bool {
    forward != 0 || right != 0 || up != 0 || (buttons & 1) != 0
}

#[cfg(test)]
mod q3_client_policy_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MASK_SPECTATOR, 1 | 0x10000);
        assert_eq!(VOTE_FLAGS, 0x4000 | 0x80000);
        assert_eq!(EF_TALK, 0x1000);
        assert_eq!(EF_FIRING, 0x100);
        assert_eq!(SPECTATOR_SPEED, 400);
        assert_eq!(FOLLOW_PREVIOUS, -1);
        assert_eq!(FOLLOW_NEXT, -2);
    }

    #[test]
    fn slots_and_timers() {
        assert_eq!(follow_slot(-1, 7, 9), 7);
        assert_eq!(follow_slot(-2, 7, 9), 9);
        assert_eq!(follow_slot(3, 7, 9), 3);
        assert_eq!(inactivity_disabled(5000), 65000);
        assert_eq!(inactivity_active(1000, 45), 46000);
        assert!(!inactivity_drop_due(1000, 1000));
        assert!(inactivity_drop_due(1001, 1000));
        assert!(inactivity_warning_due(1000, 10000));
        assert!(!inactivity_warning_due(1000, 20000));
        assert!(inactivity_warning_due(10001, 20000));
        assert!(is_activity(1, 0, 0, 0));
        assert!(is_activity(0, 0, 0, 1));
        assert!(!is_activity(0, 0, 0, 0));
    }
}
