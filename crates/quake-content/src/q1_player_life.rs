// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 player life kernels. Pure core of
//! `src/content/q1/base/player.ts`.

/// Gib clamp health.
pub const GIB_CLAMP_HEALTH: i32 = -99;
/// Gib threshold.
pub const GIB_THRESHOLD: i32 = -40;
/// Death view z.
pub const DEATH_VIEW: [f64; 3] = [0.0, 0.0, -8.0];
pub const GIB_VIEW: [f64; 3] = [0.0, 0.0, 8.0];
/// Fall damage gate.
pub const FALL_GATE: f64 = -300.0;
/// Fall damage amount.
pub const FALL_DAMAGE: usize = 5;
/// Pain window.
pub const PAIN_WINDOW: f64 = 0.5;
/// Pain frames: count 6.
pub const PAIN_COUNT: i32 = 6;
/// Death frame axe.
pub const DEATH_AXE_FRAME: i32 = 41;
pub const DEATH_AXE_COUNT: i32 = 9;
/// Death frame variants: 6.
pub const DEATH_VARIANTS: usize = 6;
/// Slide speed reduction.
pub const SLIDE_REDUCE: f64 = 20.0;

/// Gib clamp.
pub fn clamp_health(health: i32) -> i32 {
    health.max(GIB_CLAMP_HEALTH)
}
/// Is gib.
pub fn is_gib(health: i32) -> bool {
    health < GIB_THRESHOLD
}
/// Fall damage applies.
pub fn fall_damage(last_fall_speed: f64, grounded: bool, alive: bool) -> bool {
    last_fall_speed < FALL_GATE && grounded && alive
}
/// Pain window active: now + 0.5.
pub fn pain_until(now: f64) -> f64 {
    now + PAIN_WINDOW
}
/// Pain sound index: floor(rand*5+1.5).
pub fn pain_index(rand: f64) -> i32 {
    (rand * 5.0 + 1.5).floor() as i32
}
/// Death sound index: floor(rand*4+1.5).
pub fn death_index(rand: f64) -> i32 {
    (rand * 4.0 + 1.5).floor() as i32
}
/// Death variant index: floor(rand*6).
pub fn death_variant(rand: f64) -> usize {
    (rand * 6.0).floor() as usize
}

#[cfg(test)]
mod q1_player_life_tests {
    use super::*;

    #[test]
    fn gibs() {
        assert_eq!(GIB_CLAMP_HEALTH, -99);
        assert_eq!(GIB_THRESHOLD, -40);
        assert_eq!(clamp_health(-200), -99);
        assert_eq!(clamp_health(-50), -50);
        assert!(is_gib(-41));
        assert!(!is_gib(-40));
        assert_eq!(DEATH_VIEW, [0.0, 0.0, -8.0]);
        assert_eq!(GIB_VIEW, [0.0, 0.0, 8.0]);
    }

    #[test]
    fn falls() {
        assert_eq!(FALL_GATE, -300.0);
        assert_eq!(FALL_DAMAGE, 5);
        assert!(fall_damage(-301.0, true, true));
        assert!(!fall_damage(-300.0, true, true));
        assert!(!fall_damage(-301.0, false, true));
        assert!(!fall_damage(-301.0, true, false));
        assert_eq!(PAIN_WINDOW, 0.5);
        assert_eq!(pain_until(10.0), 10.5);
        assert_eq!(PAIN_COUNT, 6);
        assert_eq!(DEATH_AXE_FRAME, 41);
        assert_eq!(DEATH_AXE_COUNT, 9);
        assert_eq!(DEATH_VARIANTS, 6);
        assert_eq!(SLIDE_REDUCE, 20.0);
    }

    #[test]
    fn rolls() {
        assert_eq!(pain_index(0.0), 1);
        assert_eq!(pain_index(0.99), 6);
        assert_eq!(death_index(0.0), 1);
        assert_eq!(death_index(0.99), 5);
        assert_eq!(death_variant(0.99), 5);
    }
}
