// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation perception kernels. Pure core of
//! `src/content/q2/foundation/monsters/perception.ts` (`defaultCheckAttack`
//! ranges and chance profiles). Trace and entity wiring stay host-bound.

/// Normal attack chance profile.
pub const NORMAL_STAND: f64 = 0.7;
pub const NORMAL_MELEE: f64 = 0.4;
pub const NORMAL_NEAR: f64 = 0.25;
pub const NORMAL_MID: f64 = 0.06;
pub const NORMAL_FAR: f64 = 0.0;
pub const NORMAL_STRAFE: f64 = 1.0;
/// Melee reach: rerelease 20, classic 80.
pub fn melee_reach(rerelease: bool) -> f64 {
    if rerelease {
        20.0
    } else {
        80.0
    }
}
/// Rerelease ranged tiers: <=20 melee, <=440 near, <=940 mid, else far.
pub fn rerelease_chance(standing: bool, distance: f64) -> f64 {
    if standing {
        NORMAL_STAND
    } else if distance <= 20.0 {
        NORMAL_MELEE
    } else if distance <= 440.0 {
        NORMAL_NEAR
    } else if distance <= 940.0 {
        NORMAL_MID
    } else {
        NORMAL_FAR
    }
}
/// Classic ranged tiers: standing 0.4, <500 0.1, <1000 0.02, else 0.
pub fn classic_chance(standing: bool, distance: f64) -> f64 {
    if standing {
        0.4
    } else if distance < 500.0 {
        0.1
    } else if distance < 1000.0 {
        0.02
    } else {
        0.0
    }
}
/// Classic skill multiplier: skill 0 -> 0.5x, skill >= 2 -> 2x, else 1x.
pub fn skill_scale(skill: i32) -> f64 {
    if skill == 0 {
        0.5
    } else if skill >= 2 {
        2.0
    } else {
        1.0
    }
}
/// Classic ranged gate: distance >= 1000 refuses.
pub const CLASSIC_RANGE_GATE: f64 = 1000.0;
/// Classic attack cooldown after firing: 2 * random.
pub fn classic_cooldown(random: f64) -> f64 {
    2.0 * random
}
/// Skill-0 melee refusal roll (floor(random*4) != 0 refuses).
pub const SKILL0_DICE: f64 = 4.0;
/// Blind fire delay gate (<= 20).
pub const BLIND_DELAY: f64 = 20.0;

#[cfg(test)]
mod perception_tests {
    use super::*;

    #[test]
    fn profiles() {
        assert_eq!(NORMAL_STAND, 0.7);
        assert_eq!(NORMAL_MELEE, 0.4);
        assert_eq!(NORMAL_NEAR, 0.25);
        assert_eq!(NORMAL_MID, 0.06);
        assert_eq!(NORMAL_FAR, 0.0);
        assert_eq!(rerelease_chance(true, 10.0), 0.7);
        assert_eq!(rerelease_chance(false, 10.0), 0.4);
        assert_eq!(rerelease_chance(false, 400.0), 0.25);
        assert_eq!(rerelease_chance(false, 900.0), 0.06);
        assert_eq!(rerelease_chance(false, 2000.0), 0.0);
        assert_eq!(classic_chance(true, 10.0), 0.4);
        assert_eq!(classic_chance(false, 400.0), 0.1);
        assert_eq!(classic_chance(false, 900.0), 0.02);
        assert_eq!(classic_chance(false, 2000.0), 0.0);
        assert_eq!(skill_scale(0), 0.5);
        assert_eq!(skill_scale(1), 1.0);
        assert_eq!(skill_scale(2), 2.0);
        assert_eq!(skill_scale(3), 2.0);
        assert_eq!(melee_reach(true), 20.0);
        assert_eq!(melee_reach(false), 80.0);
        assert_eq!(classic_cooldown(0.5), 1.0);
        assert_eq!(CLASSIC_RANGE_GATE, 1000.0);
        assert_eq!(SKILL0_DICE, 4.0);
        assert_eq!(BLIND_DELAY, 20.0);
    }
}
