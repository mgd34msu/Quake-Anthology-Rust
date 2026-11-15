// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 addon boss kernels. Pure core of
//! `src/content/q1/addons/monsters/bosses/szombie.ts`, `orb.ts`.

/// Szombie health.
pub const SZOMBIE_HEALTH: usize = 60;
/// Szombie spawn selection index: floor(rand*(count-1)+0.5).
pub fn szombie_spawn_index(rand: f64, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    (rand * (count - 1) as f64 + 0.5).floor() as usize
}
/// Szombie melee damage.
pub const SZOMBIE_DAMAGE: usize = 10;
/// Orb health.
pub const ORB_HEALTH: usize = 300;
/// Orb pain scale: rand*200 > damage skips.
pub const ORB_PAIN_SCALE: f64 = 200.0;
/// Orb ranged chance ladder.
pub fn orb_ranged_chance(range: usize) -> f64 {
    match range {
        0 => 0.9,
        1 => 0.6,
        2 => 0.2,
        _ => 0.0,
    }
}
/// Orb ammo nails: 1 + floor(rand*3+0.5).
pub fn orb_nails(rand: f64) -> i32 {
    1 + (rand * 3.0 + 0.5).floor() as i32
}
/// Orb spike speed ladder.
pub fn orb_spike_speed(skill: i32) -> f64 {
    if skill > 2 {
        500.0
    } else if skill > 0 {
        450.0
    } else {
        400.0
    }
}
/// Orb spike count: 4 + floor(rand*2+0.5).
pub fn orb_spike_count(rand: f64) -> i32 {
    4 + (rand * 2.0 + 0.5).floor() as i32
}
/// Orb missile damage.
pub const ORB_DAMAGE: usize = 18;
/// Orb waitmin: now + 15 + rand*10.
pub fn orb_waitmin(now: f64, rand: f64) -> f64 {
    now + 15.0 + rand * 10.0
}
/// Orb drift z velocity: 150 + 150*rand.
pub fn orb_drift_z(rand: f64) -> f64 {
    150.0 + 150.0 * rand
}

#[cfg(test)]
mod q1_addon_bosses_tests {
    use super::*;

    #[test]
    fn szombie() {
        assert_eq!(SZOMBIE_HEALTH, 60);
        assert_eq!(szombie_spawn_index(0.0, 5), 0);
        assert_eq!(szombie_spawn_index(0.99, 5), 4);
        assert_eq!(szombie_spawn_index(0.5, 0), 0);
        assert_eq!(SZOMBIE_DAMAGE, 10);
    }

    #[test]
    fn orb() {
        assert_eq!(ORB_HEALTH, 300);
        assert_eq!(ORB_PAIN_SCALE, 200.0);
        assert_eq!(orb_ranged_chance(0), 0.9);
        assert_eq!(orb_ranged_chance(1), 0.6);
        assert_eq!(orb_ranged_chance(2), 0.2);
        assert_eq!(orb_ranged_chance(3), 0.0);
        assert_eq!(orb_nails(0.0), 1);
        assert_eq!(orb_nails(0.99), 4);
        assert_eq!(orb_spike_speed(3), 500.0);
        assert_eq!(orb_spike_speed(1), 450.0);
        assert_eq!(orb_spike_speed(0), 400.0);
        assert_eq!(orb_spike_count(0.0), 4);
        assert_eq!(orb_spike_count(0.6), 5);
        assert_eq!(ORB_DAMAGE, 18);
        assert_eq!(orb_waitmin(100.0, 0.5), 120.0);
        assert_eq!(orb_drift_z(0.5), 225.0);
    }
}
