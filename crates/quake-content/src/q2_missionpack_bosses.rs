// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack boss/arsenal kernels. Pure core of
//! `src/content/q2/missionpacks/monsters/boss5.ts` and `rogue-arsenal.ts`.
//! AI wiring, trace, and weapons stay host-bound.

/// Boss5 species stats.
pub const BOSS5_HEALTH: f64 = 1500.0;
pub const BOSS5_GIB: f64 = -500.0;
pub const BOSS5_MASS: f64 = 800.0;
pub const BOSS5_SCALE: f64 = 1.0;
pub const BOSS5_MODEL: &str = "models/monsters/boss5/tris.md2";
pub const BOSS5_CLASSNAME: &str = "monster_boss5";
pub const BOSS5_KIND: &str = "boss5";
pub const BOSS5_INITIAL_MOVE: &str = "boss5_move_stand";
/// Boss5 attack: within 160 or 30% chance -> attack1, else attack2.
pub const BOSS5_CLOSE: f64 = 160.0;
pub const BOSS5_CHANCE: f64 = 0.3;
/// Boss5 pain: <=10 pain1, <=25 pain2, else pain3.
pub fn boss5_pain(damage: f64) -> i32 {
    if damage <= 10.0 {
        1
    } else if damage <= 25.0 {
        2
    } else {
        3
    }
}
/// Boss5 small-pain gate: <=25 needs random >= 0.2 to react.
pub const BOSS5_SMALL: f64 = 25.0;
pub const BOSS5_SMALL_CHANCE: f64 = 0.2;
/// Boss5 follow-up attack: visible and 90% chance.
pub const BOSS5_FOLLOW: f64 = 0.9;

/// Rogue arsenal lead chance: 0.2 + (3 - skill) * 0.15.
pub fn arsenal_chance(skill: i32) -> f64 {
    0.2 + (3 - skill) as f64 * 0.15
}
/// Rogue arsenal pain mirrors tank (<=30 pain1, <=60 pain2, else pain3).
pub fn arsenal_pain(damage: f64) -> i32 {
    if damage <= 30.0 {
        1
    } else if damage <= 60.0 {
        2
    } else {
        3
    }
}
/// Rogue arsenal chick variant model.
pub const ARSENAL_CHICK_MODEL: &str = "models/monsters/bitch2/tris.md2";
/// Rogue arsenal tank commander (skill>=2, 0.4 chance gate).
pub const ARSENAL_SKILL: i32 = 2;
pub const ARSENAL_CHANCE: f64 = 0.4;
/// Rogue arsenal chick long-range fire: beyond 80, 0.6 + 0.05*skill.
pub const ARSENAL_RANGE: f64 = 80.0;
/// Xatrix infantry species stats.
pub const INFANTRY_HEALTH: f64 = 100.0;
pub const INFANTRY_GIB: f64 = -40.0;
pub const INFANTRY_MASS: f64 = 200.0;
pub const INFANTRY_SCALE: f64 = 1.0;
pub const INFANTRY_MODEL: &str = "models/monsters/infantry/tris.md2";
pub const INFANTRY_CLASSNAME: &str = "monster_infantry";
pub const INFANTRY_KIND: &str = "infantry";
pub const INFANTRY_INITIAL_MOVE: &str = "infantry_move_stand";

#[cfg(test)]
mod boss_tests {
    use super::*;

    #[test]
    fn boss5() {
        assert_eq!(BOSS5_HEALTH, 1500.0);
        assert_eq!(BOSS5_GIB, -500.0);
        assert_eq!(BOSS5_MASS, 800.0);
        assert_eq!(BOSS5_MODEL, "models/monsters/boss5/tris.md2");
        assert_eq!(BOSS5_CLASSNAME, "monster_boss5");
        assert_eq!(BOSS5_INITIAL_MOVE, "boss5_move_stand");
        assert_eq!(BOSS5_CLOSE, 160.0);
        assert_eq!(BOSS5_CHANCE, 0.3);
        assert_eq!(boss5_pain(5.0), 1);
        assert_eq!(boss5_pain(20.0), 2);
        assert_eq!(boss5_pain(100.0), 3);
        assert_eq!(BOSS5_SMALL, 25.0);
        assert_eq!(BOSS5_SMALL_CHANCE, 0.2);
        assert_eq!(BOSS5_FOLLOW, 0.9);
    }

    #[test]
    fn arsenal() {
        assert!((arsenal_chance(0) - 0.65).abs() < 1e-9);
        assert!((arsenal_chance(3) - 0.2).abs() < 1e-9);
        assert_eq!(arsenal_pain(20.0), 1);
        assert_eq!(arsenal_pain(50.0), 2);
        assert_eq!(arsenal_pain(100.0), 3);
        assert_eq!(ARSENAL_CHICK_MODEL, "models/monsters/bitch2/tris.md2");
        assert_eq!(ARSENAL_SKILL, 2);
        assert_eq!(ARSENAL_CHANCE, 0.4);
        assert_eq!(ARSENAL_RANGE, 80.0);
        assert_eq!(INFANTRY_HEALTH, 100.0);
        assert_eq!(INFANTRY_GIB, -40.0);
        assert_eq!(INFANTRY_MASS, 200.0);
        assert_eq!(INFANTRY_MODEL, "models/monsters/infantry/tris.md2");
        assert_eq!(INFANTRY_CLASSNAME, "monster_infantry");
        assert_eq!(INFANTRY_INITIAL_MOVE, "infantry_move_stand");
    }
}
