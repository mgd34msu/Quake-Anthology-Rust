// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 entity kernels. Pure core of
//! `src/content/q1/foundation/entity.ts`.

/// Monster species (28).
pub const MONSTER_SPECIES: [&str; 28] = [
    "army", "dog", "knight", "enforcer", "demon", "ogre", "hellknight", "shambler", "wizard",
    "shalrath", "tarbaby", "fish", "zombie", "boss", "oldone", "gremlin", "scourge", "armagon",
    "spikemine", "decoy", "eel", "sword", "wrath", "super-wrath", "mummy", "lava-man", "morph", "dragon",
];
/// Monster movement modes.
pub const MONSTER_MODES: [&str; 3] = ["stand", "walk", "run"];
/// Default frame.
pub const DEFAULT_FRAME: i32 = 0;
/// Default skin.
pub const DEFAULT_SKIN: i32 = 0;

/// Species valid.
pub fn species_valid(species: &str) -> bool {
    MONSTER_SPECIES.contains(&species)
}
/// Mode valid.
pub fn mode_valid(mode: &str) -> bool {
    MONSTER_MODES.contains(&mode)
}
/// Species count.
pub fn species_count() -> usize {
    MONSTER_SPECIES.len()
}

#[cfg(test)]
mod q1_entity_tests {
    use super::*;

    #[test]
    fn species() {
        assert_eq!(MONSTER_SPECIES.len(), 28);
        assert_eq!(species_count(), 28);
        assert!(species_valid("shambler"));
        assert!(species_valid("lava-man"));
        assert!(species_valid("super-wrath"));
        assert!(!species_valid("zombie1"));
        assert!(species_valid("dragon"));
        assert_eq!(MONSTER_SPECIES[7], "shambler");
        assert_eq!(MONSTER_SPECIES[25], "lava-man");
    }

    #[test]
    fn modes() {
        assert_eq!(MONSTER_MODES, ["stand", "walk", "run"]);
        assert!(mode_valid("run"));
        assert!(!mode_valid("leap"));
        assert_eq!(DEFAULT_FRAME, 0);
        assert_eq!(DEFAULT_SKIN, 0);
    }
}
