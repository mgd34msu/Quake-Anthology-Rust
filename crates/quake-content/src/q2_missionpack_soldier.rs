// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack soldier kernels. Pure core of
//! `src/content/q2/missionpacks/monsters/soldierh.ts` and `rogue-soldier.ts`.
//! AI wiring, trace, and weapons stay host-bound.

/// SoldierH (ripper) species stats.
pub const SOLDIERH_HEALTH: f64 = 50.0;
pub const SOLDIERH_GIB: f64 = -30.0;
pub const SOLDIERH_MASS: f64 = 100.0;
pub const SOLDIERH_SCALE: f64 = 1.0;
pub const SOLDIERH_MODEL: &str = "models/monsters/soldierh/tris.md2";
pub const SOLDIERH_CLASSNAME: &str = "monster_soldier_ripper";
pub const SOLDIERH_KIND: &str = "soldierh";
pub const SOLDIERH_INITIAL_MOVE: &str = "soldierh_move_stand3";
/// SoldierH variants.
pub const HYPERGUN_HEALTH: f64 = 60.0;
pub const HYPERGUN_CLASSNAME: &str = "monster_soldier_hypergun";
pub const LASERGUN_HEALTH: f64 = 70.0;
pub const LASERGUN_CLASSNAME: &str = "monster_soldier_lasergun";
/// SoldierH melee: nightmare coin-flip or within 80.
pub const SOLDIERH_MELEE: f64 = 80.0;
/// SoldierH skin>=4 selects attack4.
pub const SOLDIERH_ATTACK4_SKIN: i32 = 4;

/// Rogue soldier species stats (light 20 / normal 30 / heavy 40).
pub const SOLDIER_LIGHT_HEALTH: f64 = 20.0;
pub const SOLDIER_HEALTH: f64 = 30.0;
pub const SOLDIER_HEAVY_HEALTH: f64 = 40.0;
pub const SOLDIER_GIB: f64 = -30.0;
pub const SOLDIER_MASS: f64 = 100.0;
pub const SOLDIER_SCALE: f64 = 1.0;
pub const SOLDIER_MODEL: &str = "models/monsters/soldier/tris.md2";
pub const SOLDIER_CLASSNAME: &str = "monster_soldier";
pub const SOLDIER_KIND: &str = "soldier";
pub const SOLDIER_INITIAL_MOVE: &str = "soldier_move_stand1";
/// Soldier health by classname.
pub fn soldier_health(classname: &str) -> f64 {
    match classname {
        "monster_soldier_light" => SOLDIER_LIGHT_HEALTH,
        "monster_soldier_heavy" => SOLDIER_HEAVY_HEALTH,
        _ => SOLDIER_HEALTH,
    }
}
/// Soldier cross-range chance: nightmare sure, else 0.25*skill. Nightmare
/// melee within 80.
pub fn soldier_cross(skill: i32, random: f64) -> bool {
    skill == 3 || random < 0.25 * skill as f64
}
/// Soldier burst skin gate (skin < 4 fires burst attacks, else attack4).
pub const SOLDIER_BURST_SKIN: i32 = 4;

#[cfg(test)]
mod soldier_tests {
    use super::*;

    #[test]
    fn soldierh() {
        assert_eq!(SOLDIERH_HEALTH, 50.0);
        assert_eq!(SOLDIERH_GIB, -30.0);
        assert_eq!(SOLDIERH_MASS, 100.0);
        assert_eq!(SOLDIERH_MODEL, "models/monsters/soldierh/tris.md2");
        assert_eq!(SOLDIERH_CLASSNAME, "monster_soldier_ripper");
        assert_eq!(SOLDIERH_INITIAL_MOVE, "soldierh_move_stand3");
        assert_eq!(HYPERGUN_HEALTH, 60.0);
        assert_eq!(HYPERGUN_CLASSNAME, "monster_soldier_hypergun");
        assert_eq!(LASERGUN_HEALTH, 70.0);
        assert_eq!(LASERGUN_CLASSNAME, "monster_soldier_lasergun");
        assert_eq!(SOLDIERH_MELEE, 80.0);
        assert_eq!(SOLDIERH_ATTACK4_SKIN, 4);
    }

    #[test]
    fn soldier() {
        assert_eq!(soldier_health("monster_soldier_light"), 20.0);
        assert_eq!(soldier_health("monster_soldier"), 30.0);
        assert_eq!(soldier_health("monster_soldier_heavy"), 40.0);
        assert_eq!(soldier_health("other"), 30.0);
        assert_eq!(SOLDIER_GIB, -30.0);
        assert_eq!(SOLDIER_MASS, 100.0);
        assert_eq!(SOLDIER_MODEL, "models/monsters/soldier/tris.md2");
        assert_eq!(SOLDIER_CLASSNAME, "monster_soldier");
        assert_eq!(SOLDIER_INITIAL_MOVE, "soldier_move_stand1");
        assert!(soldier_cross(3, 0.99));
        assert!(soldier_cross(2, 0.4));
        assert!(!soldier_cross(1, 0.3));
        assert_eq!(SOLDIER_BURST_SKIN, 4);
    }
}
