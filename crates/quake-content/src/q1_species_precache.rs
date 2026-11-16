// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 id1 monster precache. Pure core of
//! `src/content/q1/base/species.ts` (precacheId1Monster, army rows).

/// Army models.
pub const ARMY_MODELS: [&str; 5] = ["soldier", "h_guard", "gib1", "gib2", "gib3"];
/// Army sounds.
pub const ARMY_SOUNDS: [&str; 7] = [
    "soldier/death1.wav",
    "soldier/idle.wav",
    "soldier/pain1.wav",
    "soldier/pain2.wav",
    "soldier/sattck1.wav",
    "soldier/sight1.wav",
    "player/udeath.wav",
];

/// Army model path.
pub fn army_model(model: &str) -> String {
    format!("progs/{model}.mdl")
}
/// Army sound valid.
pub fn army_sound(name: &str) -> bool {
    ARMY_SOUNDS.contains(&name)
}
/// Army model valid.
pub fn army_model_valid(name: &str) -> bool {
    ARMY_MODELS.contains(&name)
}
/// Dog models and sounds.
pub const DOG_MODELS: [&str; 2] = ["h_dog", "dog"];
pub const DOG_SOUNDS: [&str; 5] = [
    "dog/dattack1.wav",
    "dog/ddeath.wav",
    "dog/dpain1.wav",
    "dog/dsight.wav",
    "dog/idle.wav",
];
/// Dog model valid.
pub fn dog_model_valid(name: &str) -> bool {
    DOG_MODELS.contains(&name)
}
/// Knight models and sounds.
pub const KNIGHT_MODELS: [&str; 2] = ["knight", "h_knight"];
pub const KNIGHT_SOUNDS: [&str; 6] = [
    "knight/kdeath.wav",
    "knight/khurt.wav",
    "knight/ksight.wav",
    "knight/sword1.wav",
    "knight/sword2.wav",
    "knight/idle.wav",
];
/// Knight sound valid.
pub fn knight_sound_valid(name: &str) -> bool {
    KNIGHT_SOUNDS.contains(&name)
}
/// Enforcer models and sounds.
pub const ENFORCER_MODELS: [&str; 3] = ["enforcer", "h_mega", "laser"];
pub const ENFORCER_SOUNDS: [&str; 10] = [
    "enforcer/death1.wav",
    "enforcer/enfire.wav",
    "enforcer/enfstop.wav",
    "enforcer/idle1.wav",
    "enforcer/pain1.wav",
    "enforcer/pain2.wav",
    "enforcer/sight1.wav",
    "enforcer/sight2.wav",
    "enforcer/sight3.wav",
    "enforcer/sight4.wav",
];
/// Enforcer model valid.
pub fn enforcer_model_valid(name: &str) -> bool {
    ENFORCER_MODELS.contains(&name)
}
/// Demon models and sounds.
pub const DEMON_MODELS: [&str; 2] = ["demon", "h_demon"];
pub const DEMON_SOUNDS: [&str; 6] = [
    "demon/ddeath.wav",
    "demon/dhit2.wav",
    "demon/djump.wav",
    "demon/dpain1.wav",
    "demon/idle1.wav",
    "demon/sight2.wav",
];
/// Demon model valid.
pub fn demon_model_valid(name: &str) -> bool {
    DEMON_MODELS.contains(&name)
}
/// Ogre models and sounds.
pub const OGRE_MODELS: [&str; 3] = ["ogre", "h_ogre", "grenade"];
pub const OGRE_SOUNDS: [&str; 7] = [
    "ogre/ogdrag.wav",
    "ogre/ogdth.wav",
    "ogre/ogidle.wav",
    "ogre/ogidle2.wav",
    "ogre/ogpain1.wav",
    "ogre/ogsawatk.wav",
    "ogre/ogwake.wav",
];
/// Ogre model valid.
pub fn ogre_model_valid(name: &str) -> bool {
    OGRE_MODELS.contains(&name)
}
/// Hellknight models and sounds.
pub const HELLKNIGHT_MODELS: [&str; 3] = ["hknight", "k_spike", "h_hellkn"];
pub const HELLKNIGHT_SOUNDS: [&str; 10] = [
    "hknight/attack1.wav",
    "hknight/death1.wav",
    "hknight/pain1.wav",
    "hknight/sight1.wav",
    "hknight/hit.wav",
    "hknight/slash1.wav",
    "hknight/idle.wav",
    "hknight/grunt.wav",
    "knight/sword1.wav",
    "knight/sword2.wav",
];
/// Hellknight model valid.
pub fn hellknight_model_valid(name: &str) -> bool {
    HELLKNIGHT_MODELS.contains(&name)
}
/// Shambler models and sounds.
pub const SHAMBLER_MODELS: [&str; 4] = ["shambler", "s_light", "h_shams", "bolt"];
pub const SHAMBLER_SOUNDS: [&str; 9] = [
    "shambler/sattck1.wav",
    "shambler/sboom.wav",
    "shambler/sdeath.wav",
    "shambler/shurt2.wav",
    "shambler/sidle.wav",
    "shambler/ssight.wav",
    "shambler/melee1.wav",
    "shambler/melee2.wav",
    "shambler/smack.wav",
];
/// Shambler model valid.
pub fn shambler_model_valid(name: &str) -> bool {
    SHAMBLER_MODELS.contains(&name)
}
/// Wizard models and sounds.
pub const WIZARD_MODELS: [&str; 4] = ["wizard", "h_wizard", "w_spike2", "w_spike"];
pub const WIZARD_SOUNDS: [&str; 7] = [
    "wizard/hit.wav",
    "wizard/wattack.wav",
    "wizard/wdeath.wav",
    "wizard/widle1.wav",
    "wizard/widle2.wav",
    "wizard/wpain.wav",
    "wizard/wsight.wav",
];
/// Wizard model valid.
pub fn wizard_model_valid(name: &str) -> bool {
    WIZARD_MODELS.contains(&name)
}
/// Shalrath models and sounds.
pub const SHALRATH_MODELS: [&str; 3] = ["shalrath", "h_shal", "v_spike"];
pub const SHALRATH_SOUNDS: [&str; 6] = [
    "shalrath/attack.wav",
    "shalrath/attack2.wav",
    "shalrath/death.wav",
    "shalrath/idle.wav",
    "shalrath/pain.wav",
    "shalrath/sight.wav",
];
/// Shalrath model valid.
pub fn shalrath_model_valid(name: &str) -> bool {
    SHALRATH_MODELS.contains(&name)
}
/// Tarbaby model and sounds.
pub const TARBABY_MODEL: &str = "tarbaby";
pub const TARBABY_SOUNDS: [&str; 4] = [
    "blob/death1.wav",
    "blob/hit1.wav",
    "blob/land1.wav",
    "blob/sight1.wav",
];
/// Tarbaby sound valid.
pub fn tarbaby_sound_valid(name: &str) -> bool {
    TARBABY_SOUNDS.contains(&name)
}
/// Fish model and sounds.
pub const FISH_MODEL: &str = "fish";
pub const FISH_SOUNDS: [&str; 3] = ["fish/death.wav", "fish/bite.wav", "fish/idle.wav"];
/// Fish sound valid.
pub fn fish_sound_valid(name: &str) -> bool {
    FISH_SOUNDS.contains(&name)
}
/// Zombie models and sounds.
pub const ZOMBIE_MODELS: [&str; 3] = ["zombie", "h_zombie", "zom_gib"];
pub const ZOMBIE_SOUNDS: [&str; 10] = [
    "zombie/z_idle.wav",
    "zombie/z_idle1.wav",
    "zombie/z_shot1.wav",
    "zombie/z_gib.wav",
    "zombie/z_pain.wav",
    "zombie/z_pain1.wav",
    "zombie/z_fall.wav",
    "zombie/z_miss.wav",
    "zombie/z_hit.wav",
    "zombie/idle_w2.wav",
];
/// Zombie model valid.
pub fn zombie_model_valid(name: &str) -> bool {
    ZOMBIE_MODELS.contains(&name)
}
/// Boss models and sounds.
pub const BOSS_MODELS: [&str; 2] = ["boss", "lavaball"];
pub const BOSS_SOUNDS: [&str; 7] = [
    "weapons/rocket1i.wav",
    "boss1/out1.wav",
    "boss1/sight1.wav",
    "misc/power.wav",
    "boss1/throw.wav",
    "boss1/pain.wav",
    "boss1/death.wav",
];
/// Boss sound valid.
pub fn boss_sound_valid(name: &str) -> bool {
    BOSS_SOUNDS.contains(&name)
}
/// Oldone model and sounds.
pub const OLDONE_MODEL: &str = "oldone";
pub const OLDONE_SOUNDS: [&str; 4] = [
    "boss2/death.wav",
    "boss2/idle.wav",
    "boss2/sight.wav",
    "boss2/pop2.wav",
];
/// Oldone sound valid.
pub fn oldone_sound_valid(name: &str) -> bool {
    OLDONE_SOUNDS.contains(&name)
}
/// Precached model count: 5 models + 7 sounds.
pub fn army_precache_count() -> usize {
    ARMY_MODELS.len() + ARMY_SOUNDS.len()
}

// --- Live layer (base/species.ts `precacheId1Monster`) ---
// Drives the live `PrecacheRegistry`; unknown species fails closed.

use crate::q1_entity_services::Q1EntityServices;

pub fn precache_id1_monster_live(game: &mut Q1EntityServices, species: &str) -> Result<(), String> {
    match species {
        "army" => {
            for m in ARMY_MODELS {
                game.precaches.model_checked(&army_model(m))?;
            }
            for s in ARMY_SOUNDS {
                game.precaches.sound_checked(s)?;
            }
        }
        "dog" => {
            for m in DOG_MODELS {
                game.precaches.model_checked(&army_model(m))?;
            }
            for s in DOG_SOUNDS {
                game.precaches.sound_checked(s)?;
            }
        }
        "knight" => {
            for m in KNIGHT_MODELS {
                game.precaches.model_checked(&army_model(m))?;
            }
            for s in KNIGHT_SOUNDS {
                game.precaches.sound_checked(s)?;
            }
        }
        "enforcer" => {
            for m in ENFORCER_MODELS {
                game.precaches.model_checked(&army_model(m))?;
            }
            for s in ENFORCER_SOUNDS {
                game.precaches.sound_checked(s)?;
            }
        }
        "demon" => {
            for m in DEMON_MODELS {
                game.precaches.model_checked(&army_model(m))?;
            }
            for s in DEMON_SOUNDS {
                game.precaches.sound_checked(s)?;
            }
        }
        "ogre" => {
            for m in OGRE_MODELS {
                game.precaches.model_checked(&army_model(m))?;
            }
            for s in OGRE_SOUNDS {
                game.precaches.sound_checked(s)?;
            }
        }
        "hellknight" => {
            for m in HELLKNIGHT_MODELS {
                game.precaches.model_checked(&army_model(m))?;
            }
            for s in HELLKNIGHT_SOUNDS {
                game.precaches.sound_checked(s)?;
            }
        }
        "shambler" => {
            for m in SHAMBLER_MODELS {
                game.precaches.model_checked(&army_model(m))?;
            }
            for s in SHAMBLER_SOUNDS {
                game.precaches.sound_checked(s)?;
            }
        }
        "wizard" => {
            for m in WIZARD_MODELS {
                game.precaches.model_checked(&army_model(m))?;
            }
            for s in WIZARD_SOUNDS {
                game.precaches.sound_checked(s)?;
            }
        }
        "shalrath" => {
            for m in SHALRATH_MODELS {
                game.precaches.model_checked(&army_model(m))?;
            }
            for s in SHALRATH_SOUNDS {
                game.precaches.sound_checked(s)?;
            }
        }
        "tarbaby" => {
            game.precaches.model_checked(&army_model(TARBABY_MODEL))?;
            for s in TARBABY_SOUNDS {
                game.precaches.sound_checked(s)?;
            }
        }
        "fish" => {
            game.precaches.model_checked(&army_model(FISH_MODEL))?;
            for s in FISH_SOUNDS {
                game.precaches.sound_checked(s)?;
            }
        }
        "zombie" => {
            for m in ZOMBIE_MODELS {
                game.precaches.model_checked(&army_model(m))?;
            }
            for s in ZOMBIE_SOUNDS {
                game.precaches.sound_checked(s)?;
            }
        }
        "boss" => {
            for m in BOSS_MODELS {
                game.precaches.model_checked(&army_model(m))?;
            }
            for s in BOSS_SOUNDS {
                game.precaches.sound_checked(s)?;
            }
        }
        "oldone" => {
            game.precaches.model_checked(&army_model(OLDONE_MODEL))?;
            for s in OLDONE_SOUNDS {
                game.precaches.sound_checked(s)?;
            }
        }
        other => return Err(format!("No id1 base monster precaches for {other}")),
    }
    Ok(())
}

#[cfg(test)]
mod q1_species_precache_tests {
    use super::*;

    #[test]
    fn army() {
        assert_eq!(ARMY_MODELS.len(), 5);
        assert_eq!(ARMY_SOUNDS.len(), 7);
        assert_eq!(army_model("soldier"), "progs/soldier.mdl");
        assert!(army_sound("soldier/sattck1.wav"));
        assert!(!army_sound("soldier/attack1.wav"));
        assert!(army_model_valid("gib3"));
        assert!(!army_model_valid("gib4"));
        assert_eq!(army_precache_count(), 12);
    }
}

#[cfg(test)]
mod q1_species_precache_live_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::Arc;

    struct Host;
    impl Q1FoundationHost for Host {}

    #[test]
    fn precache_all_species() {
        let mut game = Q1EntityServices::default();
        game.host = Arc::new(Host);
        for species in [
            "army", "dog", "knight", "enforcer", "demon", "ogre", "hellknight", "shambler", "wizard",
            "shalrath", "tarbaby", "fish", "zombie", "boss", "oldone",
        ] {
            precache_id1_monster_live(&mut game, species).expect(species);
        }
        let snap = game.precaches.snapshot();
        assert!(snap.models.contains(&"progs/soldier.mdl".to_string()));
        assert!(snap.models.contains(&"progs/oldone.mdl".to_string()));
        assert!(snap.sounds.contains(&"soldier/sight1.wav".to_string()));
        assert!(precache_id1_monster_live(&mut game, "nope").is_err());
    }
}
