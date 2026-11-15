// SPDX-License-Identifier: GPL-2.0-or-later
//! Selected monsters shell.
//! Port of `src/app/bootstrap/simulation/monster-runtime.ts`
//! (`q1OrdinaryMonsters`, `q2OrdinaryMonsters`, `SelectedMonsters`).

use std::collections::HashMap;

/// `q1OrdinaryMonsters`.
pub const Q1_ORDINARY: &[&str] = &[
    "monster_army_infected",
    "monster_knight_infected",
    "monster_enforcer_infected",
    "monster_hell_knight_infected",
    "monster_demodog",
    "monster_ranged_knight",
    "monster_ogre_rocket",
    "monster_army",
    "monster_dog",
    "monster_knight",
    "monster_enforcer",
    "monster_demon1",
    "monster_ogre",
    "monster_ogre_marksman",
    "monster_hell_knight",
    "monster_shambler",
    "monster_wizard",
    "monster_shalrath",
    "monster_tarbaby",
    "monster_fish",
    "monster_zombie",
    "monster_scourge",
    "monster_gremlin",
    "monster_eel",
    "monster_sword",
    "monster_wrath",
    "monster_mummy",
    "monster_lava_man",
];

/// `q2OrdinaryMonsters`.
pub const Q2_ORDINARY: &[&str] = &[
    "monster_soldier",
    "monster_soldier_light",
    "monster_soldier_ss",
    "monster_infantry",
    "monster_berserk",
    "monster_gladiator",
    "monster_gunner",
    "monster_parasite",
    "monster_flyer",
    "monster_floater",
    "monster_hover",
    "monster_mutant",
    "monster_chick",
    "monster_tank",
    "monster_tank_commander",
    "monster_flipper",
    "monster_brain",
    "monster_gekk",
    "monster_chick_heat",
    "monster_soldier_ripper",
    "monster_soldier_hypergun",
    "monster_soldier_lasergun",
    "monster_stalker",
    "monster_daedalus",
];

/// `SelectedMonsters` shell: authored link maps.
#[derive(Clone, Debug, Default)]
pub struct SelectedMonsters {
    authored: HashMap<u32, String>,
    definitions: HashMap<u32, String>,
}

impl SelectedMonsters {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn attach(&mut self, slot: u32, classname: &str, definition: String) -> Result<(), String> {
        if self.authored.contains_key(&slot) {
            return Err("Selected monsters already attached".to_string());
        }
        self.authored.insert(slot, classname.to_string());
        self.definitions.insert(slot, definition);
        Ok(())
    }

    pub fn release(&mut self, slot: u32) {
        self.authored.remove(&slot);
        self.definitions.remove(&slot);
    }

    pub fn attached(&self, slot: u32) -> bool {
        self.authored.contains_key(&slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_sets_and_attach() {
        assert_eq!(Q1_ORDINARY.len(), 28);
        assert_eq!(Q2_ORDINARY.len(), 24);
        let mut monsters = SelectedMonsters::new();
        assert!(monsters.attach(1, "monster_army", "def".to_string()).is_ok());
        assert!(monsters.attach(1, "monster_army", "def".to_string()).is_err());
        assert!(monsters.attached(1));
        monsters.release(1);
        assert!(!monsters.attached(1));
    }
}
