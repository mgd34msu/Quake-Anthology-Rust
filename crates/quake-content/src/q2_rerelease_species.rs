// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease monster species stats. Generated from the monster
//! definitions in `src/content/q2/rerelease/monsters/*.ts` and
//! `base-variants/*.ts`, except for the proboscis projectile rows at the
//! end of `SPECIES`, which are hand-maintained from
//! `base-variants/proboscis.ts` (`createProboscis` fires
//! `parasite_proboscis` and `parasite_proboscis_segment`; both are
//! created with health 0 there, so they are exempt from the usual
//! non-zero health invariant).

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

/// Rerelease species (health/gib/mass/scale/model/initial move).
pub const SPECIES: &[Species] = &[
    Species {
        classname: "misc_actor",
        kind: "actor",
        model: "players/male/tris.md2",
        health: 100.0,
        gib: -80.0,
        mass: 200.0,
        scale: 1.0,
        initial_move: "actor_move_stand",
    },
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
        classname: "monster_boss2",
        kind: "boss2",
        model: "models/monsters/boss2/tris.md2",
        health: 2000.0,
        gib: -200.0,
        mass: 1000.0,
        scale: 1.0,
        initial_move: "boss2_move_stand",
    },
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
    Species {
        classname: "monster_chick",
        kind: "chick",
        model: "models/monsters/bitch/tris.md2",
        health: 175.0,
        gib: -70.0,
        mass: 200.0,
        scale: 1.0,
        initial_move: "chick_move_stand",
    },
    Species {
        classname: "monster_flipper",
        kind: "flipper",
        model: "models/monsters/flipper/tris.md2",
        health: 50.0,
        gib: -30.0,
        mass: 100.0,
        scale: 1.0,
        initial_move: "flipper_move_stand",
    },
    Species {
        classname: "monster_floater",
        kind: "floater",
        model: "models/monsters/float/tris.md2",
        health: 200.0,
        gib: -80.0,
        mass: 300.0,
        scale: 1.0,
        initial_move: "floater_move_stand1",
    },
    Species {
        classname: "monster_flyer",
        kind: "flyer",
        model: "models/monsters/flyer/tris.md2",
        health: 50.0,
        gib: 0.0,
        mass: 50.0,
        scale: 1.0,
        initial_move: "flyer_move_stand",
    },
    Species {
        classname: "monster_gladiator",
        kind: "gladiator",
        model: "models/monsters/gladiatr/tris.md2",
        health: 400.0,
        gib: -175.0,
        mass: 400.0,
        scale: 1.0,
        initial_move: "gladiator_move_stand",
    },
    Species {
        classname: "monster_gunner",
        kind: "gunner",
        model: "models/monsters/gunner/tris.md2",
        health: 175.0,
        gib: -70.0,
        mass: 200.0,
        scale: 1.0,
        initial_move: "gunner_move_stand",
    },
    Species {
        classname: "monster_hover",
        kind: "hover",
        model: "models/monsters/hover/tris.md2",
        health: 240.0,
        gib: -100.0,
        mass: 150.0,
        scale: 1.0,
        initial_move: "hover_move_stand",
    },
    Species {
        classname: "misc_insane",
        kind: "insane",
        model: "models/monsters/insane/tris.md2",
        health: 100.0,
        gib: -50.0,
        mass: 300.0,
        scale: 1.0,
        initial_move: "insane_move_stand_normal",
    },
    Species {
        classname: "monster_jorg",
        kind: "jorg",
        model: "models/monsters/boss3/rider/tris.md2",
        health: 8000.0,
        gib: -2000.0,
        mass: 1000.0,
        scale: 1.0,
        initial_move: "jorg_move_stand",
    },
    Species {
        classname: "monster_makron",
        kind: "makron",
        model: "models/monsters/boss3/rider/tris.md2",
        health: 3000.0,
        gib: -2000.0,
        mass: 500.0,
        scale: 1.0,
        initial_move: "makron_move_sight",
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
    Species {
        classname: "monster_supertank",
        kind: "supertank",
        model: "models/monsters/boss1/tris.md2",
        health: 1500.0,
        gib: -500.0,
        mass: 800.0,
        scale: 1.0,
        initial_move: "supertank_move_stand",
    },
    Species {
        classname: "monster_tank",
        kind: "tank",
        model: "models/monsters/tank/tris.md2",
        health: 750.0,
        gib: -200.0,
        mass: 500.0,
        scale: 1.0,
        initial_move: "tank_move_stand",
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
        classname: "monster_arachnid",
        kind: "arachnid",
        model: "models/monsters/arachnid/tris.md2",
        health: 1000.0,
        gib: -200.0,
        mass: 450.0,
        scale: 1.0,
        initial_move: "arachnid_move_stand",
    },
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
        classname: "monster_gladb",
        kind: "gladb",
        model: "",
        health: 250.0,
        gib: -175.0,
        mass: 350.0,
        scale: 1.0,
        initial_move: "",
    },
    Species {
        classname: "monster_guardian",
        kind: "guardian",
        model: "models/monsters/guardian/tris.md2",
        health: 2500.0,
        gib: -200.0,
        mass: 850.0,
        scale: 1.0,
        initial_move: "guardian_move_stand",
    },
    Species {
        classname: "monster_guncmdr",
        kind: "guncmdr",
        model: "models/monsters/gunner/tris.md2",
        health: 325.0,
        gib: -175.0,
        mass: 255.0,
        scale: 1.15,
        initial_move: "guncmdr_move_stand",
    },
    Species {
        classname: "monster_gunner",
        kind: "gunner",
        model: "models/monsters/gunner/tris.md2",
        health: 175.0,
        gib: -70.0,
        mass: 200.0,
        scale: 1.15,
        initial_move: "gunner_move_stand",
    },
    Species {
        classname: "monster_shambler",
        kind: "shambler",
        model: "models/monsters/shambler/tris.md2",
        health: 600.0,
        gib: -60.0,
        mass: 500.0,
        scale: 1.0,
        initial_move: "shambler_move_stand",
    },
    Species {
        classname: "monster_tank_commander",
        kind: "effect",
        model: "",
        health: 1000.0,
        gib: -225.0,
        mass: 0.0,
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
    // `base-variants/proboscis.ts`: `fire` creates the tip with
    // `health: 0, mass: 0` (and no gib threshold), then `speed = 1250`.
    // Not a `monster_` species; `entity_kind` classifies it as `Other`.
    Species {
        classname: "parasite_proboscis",
        kind: "proboscis",
        model: "models/monsters/parasite/tip/tris.md2",
        health: 0.0,
        gib: 0.0,
        mass: 0.0,
        scale: 1.0,
        initial_move: "",
    },
    // `base-variants/proboscis.ts`: `fire` creates the segment with
    // `renderFlags = 128`; no combat record is created for it.
    Species {
        classname: "parasite_proboscis_segment",
        kind: "proboscis_segment",
        model: "models/monsters/parasite/segment/tris.md2",
        health: 0.0,
        gib: 0.0,
        mass: 0.0,
        scale: 1.0,
        initial_move: "",
    },
];

/// Looks up a species by classname.
pub fn species(classname: &str) -> Option<&'static Species> {
    SPECIES.iter().find(|s| s.classname == classname)
}

#[cfg(test)]
mod species_tests {
    use super::*;

    #[test]
    fn all_present() {
        assert!(SPECIES.len() >= 20);
        // Proboscis projectile rows are created with health 0 in TS.
        assert!(SPECIES
            .iter()
            .all(|s| { s.health != 0.0 || matches!(s.kind, "proboscis" | "proboscis_segment") }));
        for wanted in [
            "monster_berserk",
            "monster_tank",
            "monster_tank_commander",
            "monster_guncmdr",
            "monster_gunner",
            "monster_shambler",
            "monster_guardian",
            "monster_arachnid",
            "monster_supertank",
            "monster_gladiator",
            "monster_gladb",
            "monster_medic",
            "monster_medic_commander",
            "monster_brain",
            "monster_chick",
            "monster_jorg",
        ] {
            assert!(species(wanted).is_some(), "{wanted}");
        }
        assert_eq!(species("monster_berserk").unwrap().health, 240.0);
        assert_eq!(species("monster_medic_commander").unwrap().health, 600.0);
        assert_eq!(species("monster_tank_commander").unwrap().health, 1000.0);
        // Proboscis projectile rows (`base-variants/proboscis.ts`).
        let tip = species("parasite_proboscis").unwrap();
        assert_eq!(tip.kind, "proboscis");
        assert_eq!(tip.model, "models/monsters/parasite/tip/tris.md2");
        assert_eq!(tip.health, 0.0);
        assert_eq!(tip.mass, 0.0);
        assert_eq!(tip.initial_move, "");
        let segment = species("parasite_proboscis_segment").unwrap();
        assert_eq!(segment.kind, "proboscis_segment");
        assert_eq!(segment.model, "models/monsters/parasite/segment/tris.md2");
        assert_eq!(segment.health, 0.0);
        assert!(species("monster_nope").is_none());
    }

    #[test]
    fn health_order() {
        // Proboscis projectile rows are the only zero-health entries.
        let healths: Vec<f64> = SPECIES
            .iter()
            .filter(|s| !matches!(s.kind, "proboscis" | "proboscis_segment"))
            .map(|s| s.health)
            .collect();
        assert!(healths.iter().all(|h| *h > 0.0 && *h <= 20000.0));
        let jorg = species("monster_jorg").unwrap();
        assert!(jorg.health >= 8000.0);
    }
}
