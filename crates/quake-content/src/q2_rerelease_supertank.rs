// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease supertank/gladiator/arachnid kernels. Pure core of
//! `src/content/q2/rerelease/monsters/supertank.ts`, `gladiator.ts`, and
//! `arachnid.ts` over their base definitions. AI wiring, trace, and weapons
//! stay host-bound.

/// Supertank base species stats.
pub const SUPERTANK_HEALTH: f64 = 1500.0;
pub const SUPERTANK_GIB: f64 = -500.0;
pub const SUPERTANK_MASS: f64 = 800.0;
pub const SUPERTANK_SCALE: f64 = 1.0;
pub const SUPERTANK_MODEL: &str = "models/monsters/boss1/tris.md2";
pub const SUPERTANK_CLASSNAME: &str = "monster_supertank";
pub const SUPERTANK_KIND: &str = "supertank";
pub const SUPERTANK_INITIAL_MOVE: &str = "supertank_move_stand";
/// Supertank power armor default (400 cells, capacity floor 400).
pub const SUPERTANK_ARMOR: f64 = 400.0;
/// Supertank attack ranges: chain 540, grenade 350, height 120.
pub const SUPERTANK_CHAIN_RANGE: f64 = 540.0;
pub const SUPERTANK_GRENADE_RANGE: f64 = 350.0;
pub const SUPERTANK_GRENADE_HEIGHT: f64 = 120.0;
/// Supertank pain: <=10 pain1, <=25 pain2, else pain3.
pub fn supertank_pain(damage: f64) -> &'static str {
    if damage <= 10.0 {
        "supertank_move_pain1"
    } else if damage <= 25.0 {
        "supertank_move_pain2"
    } else {
        "supertank_move_pain3"
    }
}

/// Gladiator base species stats.
pub const GLADIATOR_HEALTH: f64 = 400.0;
pub const GLADIATOR_GIB: f64 = -175.0;
pub const GLADIATOR_MASS: f64 = 400.0;
pub const GLADIATOR_SCALE: f64 = 1.0;
pub const GLADIATOR_MODEL: &str = "models/monsters/gladiatr/tris.md2";
pub const GLADIATOR_CLASSNAME: &str = "monster_gladiator";
pub const GLADIATOR_KIND: &str = "gladiator";
pub const GLADIATOR_INITIAL_MOVE: &str = "gladiator_move_stand";
/// Gladiator boss override (gladb) + power armor (250 cells, shield type 2).
pub const GLADB_HEALTH: f64 = 250.0;
pub const GLADB_MASS: f64 = 350.0;
pub const GLADB_CLASSNAME: &str = "monster_gladb";
pub const GLADB_ARMOR_CELLS: f64 = 250.0;
pub const GLADB_ARMOR_TYPE: f64 = 2.0;

/// Arachnid species stats.
pub const ARACHNID_HEALTH: f64 = 1000.0;
pub const ARACHNID_GIB: f64 = -200.0;
pub const ARACHNID_MASS: f64 = 450.0;
pub const ARACHNID_SCALE: f64 = 1.0;
pub const ARACHNID_MODEL: &str = "models/monsters/arachnid/tris.md2";
pub const ARACHNID_CLASSNAME: &str = "monster_arachnid";
pub const ARACHNID_KIND: &str = "arachnid";
pub const ARACHNID_INITIAL_MOVE: &str = "arachnid_move_stand";
/// Arachnid melee within 80; up-attack when enemy 150+ above.
pub const ARACHNID_MELEE: f64 = 80.0;
pub const ARACHNID_UP_ATTACK: f64 = 150.0;
/// Arachnid rail: damage 35, range 100.
pub const ARACHNID_RAIL_DAMAGE: f64 = 35.0;
pub const ARACHNID_RAIL_RANGE: f64 = 100.0;
/// Arachnid melee hit cooldown (1s).
pub const ARACHNID_MELEE_HIT: (f64, f64) = (15.0, 50.0);

#[cfg(test)]
mod supertank_tests {
    use super::*;

    #[test]
    fn supertank() {
        assert_eq!(SUPERTANK_HEALTH, 1500.0);
        assert_eq!(SUPERTANK_GIB, -500.0);
        assert_eq!(SUPERTANK_MASS, 800.0);
        assert_eq!(SUPERTANK_SCALE, 1.0);
        assert_eq!(SUPERTANK_MODEL, "models/monsters/boss1/tris.md2");
        assert_eq!(SUPERTANK_CLASSNAME, "monster_supertank");
        assert_eq!(SUPERTANK_INITIAL_MOVE, "supertank_move_stand");
        assert_eq!(SUPERTANK_ARMOR, 400.0);
        assert_eq!(SUPERTANK_CHAIN_RANGE, 540.0);
        assert_eq!(SUPERTANK_GRENADE_RANGE, 350.0);
        assert_eq!(SUPERTANK_GRENADE_HEIGHT, 120.0);
        assert_eq!(supertank_pain(5.0), "supertank_move_pain1");
        assert_eq!(supertank_pain(20.0), "supertank_move_pain2");
        assert_eq!(supertank_pain(100.0), "supertank_move_pain3");
        assert_eq!(GLADIATOR_HEALTH, 400.0);
        assert_eq!(GLADIATOR_GIB, -175.0);
        assert_eq!(GLADIATOR_MASS, 400.0);
        assert_eq!(GLADIATOR_MODEL, "models/monsters/gladiatr/tris.md2");
        assert_eq!(GLADB_HEALTH, 250.0);
        assert_eq!(GLADB_MASS, 350.0);
        assert_eq!(GLADB_CLASSNAME, "monster_gladb");
        assert_eq!(GLADB_ARMOR_CELLS, 250.0);
        assert_eq!(GLADB_ARMOR_TYPE, 2.0);
    }

    #[test]
    fn arachnid() {
        assert_eq!(ARACHNID_HEALTH, 1000.0);
        assert_eq!(ARACHNID_GIB, -200.0);
        assert_eq!(ARACHNID_MASS, 450.0);
        assert_eq!(ARACHNID_SCALE, 1.0);
        assert_eq!(ARACHNID_MODEL, "models/monsters/arachnid/tris.md2");
        assert_eq!(ARACHNID_CLASSNAME, "monster_arachnid");
        assert_eq!(ARACHNID_INITIAL_MOVE, "arachnid_move_stand");
        assert_eq!(ARACHNID_MELEE, 80.0);
        assert_eq!(ARACHNID_UP_ATTACK, 150.0);
        assert_eq!(ARACHNID_RAIL_DAMAGE, 35.0);
        assert_eq!(ARACHNID_RAIL_RANGE, 100.0);
        assert_eq!(ARACHNID_MELEE_HIT, (15.0, 50.0));
    }
}
