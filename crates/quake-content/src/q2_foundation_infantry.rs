// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation infantry/soldier kernels. Pure core of
//! `src/content/q2/foundation/monsters/infantry.ts` and `soldier.ts`.
//! AI wiring, trace, and weapons stay host-bound.

/// Infantry death-aim yaw offsets (12 entries, used as `flash - 27`).
pub const DEATH_AIM: &[(f64, f64)] = &[
    (0.0, 5.0),
    (10.0, 15.0),
    (20.0, 25.0),
    (25.0, 35.0),
    (30.0, 40.0),
    (30.0, 45.0),
    (25.0, 50.0),
    (20.0, 40.0),
    (15.0, 35.0),
    (40.0, 35.0),
    (70.0, 35.0),
    (90.0, 35.0),
];
/// Infantry death flash base (27).
pub const DEATH_FLASH_BASE: i32 = 27;
/// Infantry machinegun fireBullet args (3/4/300/500/0).
pub const MG_DAMAGE: f64 = 3.0;
pub const MG_SPREAD: f64 = 4.0;
pub const MG_SPEED: f64 = 300.0;
pub const MG_RANGE: f64 = 500.0;
/// Infantry blind trace mask (0x46004003).
pub const BLIND_MASK: i32 = 0x46004003;
/// Infantry lead time (0.2s); classic reverse lead (-0.2s).
pub const LEAD_TIME: f64 = 0.2;
/// Infantry trace floor gate (0.9).
pub const TRACE_FLOOR: f64 = 0.9;
/// Infantry pain: dodge 0.33, window 3s, MOD 41 chainfist exception.
pub const PAIN_DODGE: f64 = 0.33;
pub const PAIN_WINDOW: f64 = 3.0;
pub const CHAINFIST_MOD: i32 = 41;

/// Soldier blind chance tiers: <1 sure, <7.5 0.4, else 0.1.
pub fn soldier_blind(delay: f64) -> f64 {
    if delay < 1.0 {
        1.0
    } else if delay < 7.5 {
        0.4
    } else {
        0.1
    }
}
/// Soldier blind delay step: 4.1 + 3r.
pub fn soldier_blind_step(random: f64) -> f64 {
    4.1 + 3.0 * random
}
/// Soldier blind cooldown: 1.5 + random.
pub fn soldier_blind_cooldown(random: f64) -> f64 {
    1.5 + random
}
/// Soldier long-range attack6: 0.25 chance beyond 220 units.
pub const SOLDIER_LONG_RANGE: f64 = 220.0;
pub const SOLDIER_LONG_CHANCE: f64 = 0.25;
/// Soldier sight attack6: beyond 440 at 0.75 chance.
pub const SOLDIER_SIGHT_RANGE: f64 = 440.0;
pub const SOLDIER_SIGHT_CHANCE: f64 = 0.75;
/// Soldier shotgun close range (286, forces attack2 path).
pub const SOLDIER_SHOTGUN_RANGE: f64 = 286.0;

#[cfg(test)]
mod infantry_tests {
    use super::*;

    #[test]
    fn infantry() {
        assert_eq!(DEATH_AIM.len(), 12);
        assert_eq!(DEATH_AIM[0], (0.0, 5.0));
        assert_eq!(DEATH_AIM[11], (90.0, 35.0));
        assert_eq!(DEATH_FLASH_BASE, 27);
        assert_eq!(MG_DAMAGE, 3.0);
        assert_eq!(MG_SPREAD, 4.0);
        assert_eq!(MG_SPEED, 300.0);
        assert_eq!(MG_RANGE, 500.0);
        assert_eq!(BLIND_MASK, 0x46004003);
        assert_eq!(LEAD_TIME, 0.2);
        assert_eq!(TRACE_FLOOR, 0.9);
        assert_eq!(PAIN_DODGE, 0.33);
        assert_eq!(PAIN_WINDOW, 3.0);
        assert_eq!(CHAINFIST_MOD, 41);
    }

    #[test]
    fn soldier() {
        assert_eq!(soldier_blind(0.5), 1.0);
        assert_eq!(soldier_blind(5.0), 0.4);
        assert_eq!(soldier_blind(10.0), 0.1);
        assert_eq!(soldier_blind_step(0.5), 5.6);
        assert_eq!(soldier_blind_cooldown(0.5), 2.0);
        assert_eq!(SOLDIER_LONG_RANGE, 220.0);
        assert_eq!(SOLDIER_LONG_CHANCE, 0.25);
        assert_eq!(SOLDIER_SIGHT_RANGE, 440.0);
        assert_eq!(SOLDIER_SIGHT_CHANCE, 0.75);
        assert_eq!(SOLDIER_SHOTGUN_RANGE, 286.0);
    }
}
