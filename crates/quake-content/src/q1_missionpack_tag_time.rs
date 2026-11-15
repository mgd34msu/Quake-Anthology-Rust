// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 Rogue tag + time machine kernels. Pure core of `rogue-tag.ts` and
//! `rogue-time.ts`. Entity wiring and effects stay host-bound.

/// Tag token requires teamplay mode 3.
pub fn tag_enabled(teamplay: i32) -> bool {
    teamplay == 3
}

/// Tag score: 3 for holder kills, 5 for killing the holder, 1 otherwise.
pub fn tag_score(attacker_is_holder: bool, victim_is_holder: bool) -> i32 {
    if attacker_is_holder {
        3
    } else if victim_is_holder {
        5
    } else {
        1
    }
}
/// Frags to award quad / respawn.
pub const TAG_QUAD_FRAGS: i32 = 5;
pub const TAG_RESPAWN_FRAGS: i32 = 10;
/// Tag delays: respawn 30, think/touch 0.1, place 0.2, announce throttle 30.
pub const TAG_RESPAWN: f64 = 30.0;
pub const TAG_THINK: f64 = 0.1;
pub const TAG_PLACE: f64 = 0.2;
pub const TAG_ANNOUNCE: f64 = 30.0;
/// Tag pickup hop (6) and holder hover height (48).
pub const TAG_PLACE_Z: f64 = 6.0;
pub const TAG_HOVER_Z: f64 = 48.0;
/// Tag token bounds extent (16).
pub const TAG_BOUNDS: f64 = 16.0;
/// Tag steal announcement delay (0.5).
pub const TAG_STEAL_DELAY: f64 = 0.5;

/// Time machine pain explosion chance (0.4).
pub const TIME_PAIN_CHANCE: f64 = 0.4;
/// Pain explosion offset variant by random third.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PainOffset {
    Forward,
    Right,
    Diagonal,
}
pub fn pain_offset(random: f64) -> PainOffset {
    if random < 0.33 {
        PainOffset::Forward
    } else if random < 0.66 {
        PainOffset::Right
    } else {
        PainOffset::Diagonal
    }
}
/// Pain explosion delay: 0.2 + random * 0.3.
pub fn pain_delay(random: f64) -> f64 {
    0.2 + random * 0.3
}
/// Time machine gib offset: forward 84, up -136; spin 300.
pub const GIB_FORWARD: f64 = 84.0;
pub const GIB_UP: f64 = -136.0;
pub const GIB_SPIN: f64 = 300.0;
/// Time machine crash: angular velocity (15, 0, 5), fall speed -50.
pub const CRASH_ANGULAR: [f64; 3] = [15.0, 0.0, 5.0];
pub const CRASH_FALL: f64 = -50.0;
/// Time machine health thresholds: skin 2 below 1250, gib below 1500,
/// cutscene below 1000, pain guard above 1100.
pub const TIME_SKIN_HEALTH: f64 = 1250.0;
pub const TIME_GIB_HEALTH: f64 = 1500.0;
pub const TIME_CUTSCENE_HEALTH: f64 = 1000.0;
pub const TIME_PAIN_GUARD: f64 = 1100.0;

#[cfg(test)]
mod tag_time_tests {
    use super::*;

    #[test]
    fn tag_rules() {
        assert!(tag_enabled(3));
        assert!(!tag_enabled(4));
        assert_eq!(tag_score(true, false), 3);
        assert_eq!(tag_score(false, true), 5);
        assert_eq!(tag_score(false, false), 1);
        assert_eq!(TAG_QUAD_FRAGS, 5);
        assert_eq!(TAG_RESPAWN_FRAGS, 10);
        assert_eq!(TAG_RESPAWN, 30.0);
        assert_eq!(TAG_THINK, 0.1);
        assert_eq!(TAG_PLACE, 0.2);
        assert_eq!(TAG_ANNOUNCE, 30.0);
        assert_eq!(TAG_PLACE_Z, 6.0);
        assert_eq!(TAG_HOVER_Z, 48.0);
        assert_eq!(TAG_BOUNDS, 16.0);
        assert_eq!(TAG_STEAL_DELAY, 0.5);
    }

    #[test]
    fn time_rules() {
        assert_eq!(TIME_PAIN_CHANCE, 0.4);
        assert_eq!(pain_offset(0.1), PainOffset::Forward);
        assert_eq!(pain_offset(0.5), PainOffset::Right);
        assert_eq!(pain_offset(0.9), PainOffset::Diagonal);
        assert!((pain_delay(0.5) - 0.35).abs() < 1e-9);
        assert_eq!(GIB_FORWARD, 84.0);
        assert_eq!(GIB_UP, -136.0);
        assert_eq!(GIB_SPIN, 300.0);
        assert_eq!(CRASH_ANGULAR, [15.0, 0.0, 5.0]);
        assert_eq!(CRASH_FALL, -50.0);
        assert_eq!(TIME_SKIN_HEALTH, 1250.0);
        assert_eq!(TIME_GIB_HEALTH, 1500.0);
        assert_eq!(TIME_CUTSCENE_HEALTH, 1000.0);
        assert_eq!(TIME_PAIN_GUARD, 1100.0);
    }
}
