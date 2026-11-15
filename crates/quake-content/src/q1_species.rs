// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 base species table. Generated from
//! `src/content/q1/base/species.ts`; do not edit by hand.

/// Shared hull bounds for the base species.
pub const BOUNDS_HUMAN: [[f64; 3]; 2] = [[-16.0, -16.0, -24.0], [16.0, 16.0, 40.0]];
pub const BOUNDS_LARGE: [[f64; 3]; 2] = [[-32.0, -32.0, -24.0], [32.0, 32.0, 64.0]];
pub const BOUNDS_LARGE25: [[f64; 3]; 2] = [[-32.0, -32.0, -24.0], [32.0, 32.0, 40.0]];

#[derive(Clone, Debug, PartialEq)]
pub struct Species {
    pub species: &'static str,
    pub kill_string: &'static str,
    pub classnames: &'static [&'static str],
    pub model: &'static str,
    pub head: Option<&'static str>,
    pub health: i32,
    pub gib_health: f64,
    pub gibs: &'static [&'static str],
    pub bounds: [[f64; 3]; 2],
    pub stand: &'static str,
    pub walk: &'static str,
    pub run: &'static str,
    pub sight: &'static str,
    pub missile: Option<&'static str>,
    pub melee: bool,
    pub movement: &'static str,
}

pub const BASE_SPECIES: &[Species] = &[
    Species {
        species: "army",
        kill_string: "$qc_ks_grunt",
        classnames: &["monster_army"],
        model: "soldier",
        head: Some("h_guard"),
        health: 30,
        gib_health: -35.0,
        gibs: &["gib1", "gib2", "gib3"],
        bounds: BOUNDS_HUMAN,
        stand: "army_stand1",
        walk: "army_walk1",
        run: "army_run1",
        sight: "soldier/sight1.wav",
        missile: Some("army_atk1"),
        melee: false,
        movement: "walk",
    },
    Species {
        species: "dog",
        kill_string: "$qc_ks_rottweiler",
        classnames: &["monster_dog"],
        model: "dog",
        head: Some("h_dog"),
        health: 25,
        gib_health: -35.0,
        gibs: &["gib3", "gib3", "gib3"],
        bounds: BOUNDS_LARGE25,
        stand: "dog_stand1",
        walk: "dog_walk1",
        run: "dog_run1",
        sight: "dog/dsight.wav",
        missile: Some("dog_leap1"),
        melee: true,
        movement: "walk",
    },
    Species {
        species: "knight",
        kill_string: "$qc_ks_knight",
        classnames: &["monster_knight"],
        model: "knight",
        head: Some("h_knight"),
        health: 75,
        gib_health: -40.0,
        gibs: &["gib1", "gib2", "gib3"],
        bounds: BOUNDS_HUMAN,
        stand: "knight_stand1",
        walk: "knight_walk1",
        run: "knight_run1",
        sight: "knight/ksight.wav",
        missile: None,
        melee: true,
        movement: "walk",
    },
    Species {
        species: "enforcer",
        kill_string: "$qc_ks_enforcer",
        classnames: &["monster_enforcer"],
        model: "enforcer",
        head: Some("h_mega"),
        health: 80,
        gib_health: -35.0,
        gibs: &["gib1", "gib2", "gib3"],
        bounds: BOUNDS_HUMAN,
        stand: "enf_stand1",
        walk: "enf_walk1",
        run: "enf_run1",
        sight: "enforcer/sight1.wav",
        missile: Some("enf_atk1"),
        melee: false,
        movement: "walk",
    },
    Species {
        species: "demon",
        kill_string: "$qc_ks_fiend",
        classnames: &["monster_demon1"],
        model: "demon",
        head: Some("h_demon"),
        health: 300,
        gib_health: -80.0,
        gibs: &["gib1", "gib1", "gib1"],
        bounds: BOUNDS_LARGE,
        stand: "demon1_stand1",
        walk: "demon1_walk1",
        run: "demon1_run1",
        sight: "demon/sight2.wav",
        missile: Some("demon1_jump1"),
        melee: true,
        movement: "walk",
    },
    Species {
        species: "ogre",
        kill_string: "$qc_ks_ogre",
        classnames: &["monster_ogre", "monster_ogre_marksman"],
        model: "ogre",
        head: Some("h_ogre"),
        health: 200,
        gib_health: -80.0,
        gibs: &["gib3", "gib3", "gib3"],
        bounds: BOUNDS_LARGE,
        stand: "ogre_stand1",
        walk: "ogre_walk1",
        run: "ogre_run1",
        sight: "ogre/ogwake.wav",
        missile: Some("ogre_nail1"),
        melee: true,
        movement: "walk",
    },
    Species {
        species: "hellknight",
        kill_string: "$qc_ks_deathknight",
        classnames: &["monster_hell_knight"],
        model: "hknight",
        head: Some("h_hellkn"),
        health: 250,
        gib_health: -40.0,
        gibs: &["gib1", "gib2", "gib3"],
        bounds: BOUNDS_HUMAN,
        stand: "hknight_stand1",
        walk: "hknight_walk1",
        run: "hknight_run1",
        sight: "hknight/sight1.wav",
        missile: Some("hknight_magicc1"),
        melee: true,
        movement: "walk",
    },
    Species {
        species: "shambler",
        kill_string: "$qc_ks_shambler",
        classnames: &["monster_shambler"],
        model: "shambler",
        head: Some("h_shams"),
        health: 600,
        gib_health: -60.0,
        gibs: &["gib1", "gib2", "gib3"],
        bounds: BOUNDS_LARGE,
        stand: "sham_stand1",
        walk: "sham_walk1",
        run: "sham_run1",
        sight: "shambler/ssight.wav",
        missile: Some("sham_magic1"),
        melee: true,
        movement: "walk",
    },
    Species {
        species: "wizard",
        kill_string: "$qc_ks_scrag",
        classnames: &["monster_wizard"],
        model: "wizard",
        head: Some("h_wizard"),
        health: 80,
        gib_health: -40.0,
        gibs: &["gib2", "gib2", "gib2"],
        bounds: BOUNDS_HUMAN,
        stand: "wiz_stand1",
        walk: "wiz_walk1",
        run: "wiz_run1",
        sight: "wizard/wsight.wav",
        missile: Some("wiz_fast1"),
        melee: false,
        movement: "fly",
    },
    Species {
        species: "shalrath",
        kill_string: "$qc_ks_vore",
        classnames: &["monster_shalrath"],
        model: "shalrath",
        head: Some("h_shal"),
        health: 400,
        gib_health: -90.0,
        gibs: &["gib1", "gib2", "gib3"],
        bounds: BOUNDS_LARGE,
        stand: "shal_stand",
        walk: "shal_walk1",
        run: "shal_run1",
        sight: "shalrath/sight.wav",
        missile: Some("shal_attack1"),
        melee: false,
        movement: "walk",
    },
    Species {
        species: "tarbaby",
        kill_string: "$qc_ks_spawn",
        classnames: &["monster_tarbaby"],
        model: "tarbaby",
        head: None,
        health: 80,
        gib_health: f64::NEG_INFINITY,
        gibs: &[],
        bounds: BOUNDS_HUMAN,
        stand: "tbaby_stand1",
        walk: "tbaby_walk1",
        run: "tbaby_run1",
        sight: "blob/sight1.wav",
        missile: Some("tbaby_jump1"),
        melee: true,
        movement: "walk",
    },
    Species {
        species: "fish",
        kill_string: "$qc_ks_rotfish",
        classnames: &["monster_fish"],
        model: "fish",
        head: None,
        health: 25,
        gib_health: f64::NEG_INFINITY,
        gibs: &[],
        bounds: [[-16.0, -16.0, -24.0], [16.0, 16.0, 24.0]],
        stand: "f_stand1",
        walk: "f_walk1",
        run: "f_run1",
        sight: "fish/idle.wav",
        missile: None,
        melee: true,
        movement: "swim",
    },
    Species {
        species: "zombie",
        kill_string: "$qc_ks_zombie",
        classnames: &["monster_zombie"],
        model: "zombie",
        head: Some("h_zombie"),
        health: 60,
        gib_health: 0.0,
        gibs: &["gib1", "gib2", "gib3"],
        bounds: BOUNDS_HUMAN,
        stand: "zombie_stand1",
        walk: "zombie_walk1",
        run: "zombie_run1",
        sight: "zombie/z_idle.wav",
        missile: Some("zombie_atta1"),
        melee: false,
        movement: "walk",
    },
    Species {
        species: "boss",
        kill_string: "$qc_ks_chthon",
        classnames: &["monster_boss"],
        model: "boss",
        head: None,
        health: 3,
        gib_health: f64::NEG_INFINITY,
        gibs: &[],
        bounds: [[-128.0, -128.0, -24.0], [128.0, 128.0, 256.0]],
        stand: "boss_idle1",
        walk: "boss_idle1",
        run: "boss_missile1",
        sight: "boss1/sight1.wav",
        missile: Some("boss_missile1"),
        melee: false,
        movement: "boss",
    },
    Species {
        species: "oldone",
        kill_string: "$qc_ks_shub",
        classnames: &["monster_oldone"],
        model: "oldone",
        head: None,
        health: 40000,
        gib_health: f64::NEG_INFINITY,
        gibs: &[],
        bounds: [[-160.0, -128.0, -24.0], [160.0, 128.0, 256.0]],
        stand: "old_idle1",
        walk: "old_idle1",
        run: "old_idle1",
        sight: "boss2/sight.wav",
        missile: None,
        melee: false,
        movement: "boss",
    },
];

/// Species lookup by name or classname.
pub fn species_by_name(name: &str) -> Option<&'static Species> {
    BASE_SPECIES.iter().find(|entry| entry.species == name)
}

pub fn species_by_classname(classname: &str) -> Option<&'static Species> {
    BASE_SPECIES
        .iter()
        .find(|entry| entry.classnames.contains(&classname))
}

#[cfg(test)]
mod species_tests {
    use super::*;

    #[test]
    fn species_cases() {
        assert_eq!(BASE_SPECIES.len(), 15);
        let ogre = species_by_classname("monster_ogre_marksman").unwrap();
        assert_eq!(ogre.species, "ogre");
        assert_eq!(ogre.health, 200);
        assert_eq!(ogre.bounds, BOUNDS_LARGE);
        assert!(ogre.melee);
        let army = species_by_name("army").unwrap();
        assert_eq!(army.gibs, ["gib1", "gib2", "gib3"]);
        assert_eq!(army.head, Some("h_guard"));
        let tar = species_by_name("tarbaby").unwrap();
        assert!(tar.gib_health.is_infinite() && tar.gib_health < 0.0);
        assert!(tar.gibs.is_empty() && tar.head.is_none());
        let z = species_by_name("zombie").unwrap();
        assert_eq!(z.gib_health, 0.0);
        let old = species_by_name("oldone").unwrap();
        assert_eq!(old.health, 40000);
        assert_eq!(old.bounds[1], [160.0, 128.0, 256.0]);
        assert_eq!(species_by_name("nope"), None);
        assert_eq!(species_by_classname("nope"), None);
    }
}
