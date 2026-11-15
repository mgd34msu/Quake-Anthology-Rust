// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease monster species stats. Generated from the monster
//! definitions in `src/content/q2/rerelease/monsters/*.ts` and
//! `base-variants/*.ts`, except for the power-armor mapping below, which
//! records the `initialize` hooks of
//! `src/content/q2/missionpacks/monsters/power-armor.ts` for the species
//! that grant a monster power armor (`monsterPowerArmor(context,
//! "shield", 400)` in `boss5.ts` and `gladb.ts`).

/// One rerelease monster species.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Species {
    pub classname: &'static str,
    pub kind: &'static str,
    pub model: &'static str,
    pub health: f64,
    pub gib: f64,
    pub mass: f64,
    pub scale: f64,
    pub initial_move: &'static str,
}

/// Missionpack species (health/gib/mass/scale/model/initial move).
pub const SPECIES: &[Species] = &[
    Species {
        classname: "monster_boss5",
        kind: "boss5",
        model: "models/monsters/boss5/tris.md2",
        health: 1500.0,
        gib: -500.0,
        mass: 800.0,
        scale: 1.0,
        initial_move: "boss5_move_stand",
    },
    Species {
        classname: "monster_carrier",
        kind: "carrier",
        model: "models/monsters/carrier/tris.md2",
        health: 2000.0,
        gib: -200.0,
        mass: 1000.0,
        scale: 1.0,
        initial_move: "carrier_move_stand",
    },
    Species {
        classname: "monster_chick_heat",
        kind: "chick_heat",
        model: "models/monsters/chick/tris.md2",
        health: 175.0,
        gib: -70.0,
        mass: 200.0,
        scale: 1.0,
        initial_move: "chick_move_stand",
    },
    Species {
        classname: "monster_fixbot",
        kind: "fixbot",
        model: "models/monsters/fixbot/tris.md2",
        health: 150.0,
        gib: 0.0,
        mass: 150.0,
        scale: 1.0,
        initial_move: "fixbot_move_stand",
    },
    Species {
        classname: "monster_kamikaze",
        kind: "kamikaze",
        model: "models/monsters/flyer/tris.md2",
        health: 50.0,
        gib: 0.0,
        mass: 100.0,
        scale: 1.0,
        initial_move: "flyer_move_stand",
    },
    Species {
        classname: "monster_gekk",
        kind: "gekk",
        model: "models/monsters/gekk/tris.md2",
        health: 125.0,
        gib: -30.0,
        mass: 300.0,
        scale: 1.0,
        initial_move: "gekk_move_stand",
    },
    Species {
        classname: "monster_gladb",
        kind: "gladb",
        model: "models/monsters/gladb/tris.md2",
        health: 800.0,
        gib: -175.0,
        mass: 350.0,
        scale: 1.0,
        initial_move: "gladb_move_stand",
    },
    Species {
        classname: "monster_daedalus",
        kind: "daedalus",
        model: "",
        health: 450.0,
        gib: 0.0,
        mass: 225.0,
        scale: 1.0,
        initial_move: "",
    },
    Species {
        classname: "monster_medic",
        kind: "medic",
        model: "models/monsters/medic/tris.md2",
        health: 300.0,
        gib: -130.0,
        mass: 400.0,
        scale: 1.0,
        initial_move: "medic_move_stand",
    },
    Species {
        classname: "monster_medic_commander",
        kind: "medic_commander",
        model: "",
        health: 600.0,
        gib: -130.0,
        mass: 600.0,
        scale: 1.0,
        initial_move: "",
    },
    Species {
        classname: "monster_tank_commander",
        kind: "tank_commander",
        model: "",
        health: 1000.0,
        gib: -225.0,
        mass: 0.0,
        scale: 1.0,
        initial_move: "",
    },
    Species {
        classname: "monster_infantry",
        kind: "infantry",
        model: "models/monsters/infantry/tris.md2",
        health: 100.0,
        gib: -40.0,
        mass: 200.0,
        scale: 1.0,
        initial_move: "infantry_move_stand",
    },
    Species {
        classname: "monster_soldier_ripper",
        kind: "soldierh",
        model: "models/monsters/soldierh/tris.md2",
        health: 50.0,
        gib: -30.0,
        mass: 100.0,
        scale: 1.0,
        initial_move: "soldierh_move_stand3",
    },
    Species {
        classname: "monster_soldier_hypergun",
        kind: "soldier_hypergun",
        model: "",
        health: 60.0,
        gib: 0.0,
        mass: 0.0,
        scale: 1.0,
        initial_move: "",
    },
    Species {
        classname: "monster_soldier_lasergun",
        kind: "soldier_lasergun",
        model: "",
        health: 70.0,
        gib: 0.0,
        mass: 0.0,
        scale: 1.0,
        initial_move: "",
    },
    Species {
        classname: "monster_stalker",
        kind: "stalker",
        model: "models/monsters/stalker/tris.md2",
        health: 250.0,
        gib: -50.0,
        mass: 250.0,
        scale: 1.0,
        initial_move: "stalker_move_stand",
    },
    Species {
        classname: "monster_turret",
        kind: "turret",
        model: "models/monsters/turret/tris.md2",
        health: 240.0,
        gib: -100.0,
        mass: 250.0,
        scale: 1.0,
        initial_move: "turret_move_stand",
    },
    Species {
        classname: "monster_widow",
        kind: "widow",
        model: "models/monsters/blackwidow/tris.md2",
        health: 2000.0,
        gib: -5000.0,
        mass: 1500.0,
        scale: 1.0,
        initial_move: "widow_move_stand",
    },
    Species {
        classname: "monster_widow2",
        kind: "widow2",
        model: "models/monsters/blackwidow2/tris.md2",
        health: 2800.0,
        gib: -900.0,
        mass: 2500.0,
        scale: 1.0,
        initial_move: "widow2_move_stand",
    },
    Species {
        classname: "monster_infantry",
        kind: "infantry",
        model: "models/monsters/infantry/tris.md2",
        health: 100.0,
        gib: -40.0,
        mass: 200.0,
        scale: 1.0,
        initial_move: "infantry_move_stand",
    },
    // Rogue jumpers (`missionpacks/monsters/rogue-jumpers.ts`): the
    // berserk, mutant, and parasite definitions spread the base
    // definitions, so the species rows keep the base stats.
    Species {
        classname: "monster_berserk",
        kind: "berserk",
        model: "models/monsters/berserk/tris.md2",
        health: 240.0,
        gib: -60.0,
        mass: 250.0,
        scale: 1.0,
        initial_move: "berserk_move_stand",
    },
    Species {
        classname: "monster_mutant",
        kind: "mutant",
        model: "models/monsters/mutant/tris.md2",
        health: 300.0,
        gib: -120.0,
        mass: 300.0,
        scale: 1.0,
        initial_move: "mutant_move_stand",
    },
    Species {
        classname: "monster_parasite",
        kind: "parasite",
        model: "models/monsters/parasite/tris.md2",
        health: 175.0,
        gib: -50.0,
        mass: 250.0,
        scale: 1.0,
        initial_move: "parasite_move_stand",
    },
    // Xatrix brain (`missionpacks/monsters/xatrix-variants.ts`
    // `xatrixBrainDefinition`): spreads the base brain definition.
    Species {
        classname: "monster_brain",
        kind: "brain",
        model: "models/monsters/brain/tris.md2",
        health: 300.0,
        gib: -150.0,
        mass: 400.0,
        scale: 1.0,
        initial_move: "brain_move_stand",
    },
    // Rogue soldiers (`missionpacks/monsters/rogue-soldier.ts`
    // `createRogueSoldierDefinitions`): health 20/30/40, gib -30, mass
    // 100, shared soldier model and stand move. Mirrors the constants
    // in `q2_missionpack_soldier` (SOLDIER_LIGHT_HEALTH etc.).
    Species {
        classname: "monster_soldier_light",
        kind: "soldier",
        model: "models/monsters/soldier/tris.md2",
        health: 20.0,
        gib: -30.0,
        mass: 100.0,
        scale: 1.0,
        initial_move: "soldier_move_stand1",
    },
    Species {
        classname: "monster_soldier",
        kind: "soldier",
        model: "models/monsters/soldier/tris.md2",
        health: 30.0,
        gib: -30.0,
        mass: 100.0,
        scale: 1.0,
        initial_move: "soldier_move_stand1",
    },
    Species {
        classname: "monster_soldier_ss",
        kind: "soldier",
        model: "models/monsters/soldier/tris.md2",
        health: 40.0,
        gib: -30.0,
        mass: 100.0,
        scale: 1.0,
        initial_move: "soldier_move_stand1",
    },
];

/// Shared monster-power inventory item (`power-armor.ts`).
pub const MONSTER_POWER_ITEM: &str = "q2:monster-power";
/// Power-armor protection kind granted by boss5 and gladb.
pub const POWER_ARMOR_KIND: &str = "shield";
/// Power-armor cells granted by boss5 and gladb (`cells: 400`).
pub const POWER_ARMOR_CELLS: i32 = 400;

/// Power armor granted by a missionpack species' `initialize` hook, if
/// any. `boss5.ts` and `gladb.ts` each call
/// `monsterPowerArmor(context, "shield", 400)`; no other species does.
pub fn power_armor(classname: &str) -> Option<(&'static str, i32)> {
    match classname {
        "monster_boss5" | "monster_gladb" => Some((POWER_ARMOR_KIND, POWER_ARMOR_CELLS)),
        _ => None,
    }
}

/// Whether a species grants a monster power armor at spawn.
pub fn has_power_armor(classname: &str) -> bool {
    power_armor(classname).is_some()
}

/// Looks up a missionpack species by classname.
pub fn species(classname: &str) -> Option<&'static Species> {
    SPECIES.iter().find(|s| s.classname == classname)
}

#[cfg(test)]
mod missionpack_species_tests {
    use super::*;

    #[test]
    fn all_present() {
        assert!(SPECIES.len() >= 18);
        assert!(SPECIES.iter().all(|s| s.health != 0.0));
        for wanted in [
            "monster_boss5",
            "monster_carrier",
            "monster_fixbot",
            "monster_gekk",
            "monster_gladb",
            "monster_daedalus",
            "monster_medic",
            "monster_medic_commander",
            "monster_infantry",
            "monster_soldier_ripper",
            "monster_stalker",
            "monster_turret",
            "monster_widow",
            "monster_widow2",
            "monster_chick_heat",
            "monster_kamikaze",
            "monster_berserk",
            "monster_mutant",
            "monster_parasite",
            "monster_brain",
        ] {
            assert!(species(wanted).is_some(), "{wanted}");
        }
        assert_eq!(species("monster_gekk").unwrap().health, 125.0);
        assert_eq!(species("monster_widow2").unwrap().health, 2800.0);
        assert_eq!(species("monster_medic_commander").unwrap().health, 600.0);
        assert_eq!(species("monster_kamikaze").unwrap().mass, 100.0);
        // Rogue jumpers + xatrix brain keep the base stats.
        assert_eq!(species("monster_berserk").unwrap().health, 240.0);
        assert_eq!(species("monster_mutant").unwrap().health, 300.0);
        assert_eq!(species("monster_parasite").unwrap().health, 175.0);
        assert_eq!(species("monster_brain").unwrap().health, 300.0);
        // Power armor (`power-armor.ts` initialize hooks).
        assert_eq!(power_armor("monster_boss5"), Some(("shield", 400)));
        assert_eq!(power_armor("monster_gladb"), Some(("shield", 400)));
        assert!(has_power_armor("monster_boss5"));
        assert!(has_power_armor("monster_gladb"));
        assert!(!has_power_armor("monster_gekk"));
        assert!(!has_power_armor("monster_stalker"));
        assert!(power_armor("monster_nope").is_none());
        assert_eq!(MONSTER_POWER_ITEM, "q2:monster-power");
        assert!(species("monster_nope").is_none());
    }

    #[test]
    fn health_order() {
        let healths: Vec<f64> = SPECIES.iter().map(|s| s.health).collect();
        assert!(healths.iter().all(|h| *h > 0.0 && *h <= 20000.0));
        let widow2 = species("monster_widow2").unwrap();
        assert!(widow2.health >= 2800.0);
    }
}
