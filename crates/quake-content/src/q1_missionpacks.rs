// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missionpack kernels. Port of `src/content/q1/missionpacks/obituaries.ts`
//! and `pickup-rules.ts`.

/// Classic missionpack obituary table.
pub fn missionpack_obituary(key: &str) -> Option<&'static str> {
    Some(match key {
        "$qc_death_empathy1" => "{0} shares {1}'s pain\n",
        "$qc_death_empathy2" => "{0} feels {1}'s pain\n",
        "$qc_death_bomb1" => "{0} got too friendly with {1}'s bomb\n",
        "$qc_death_bomb2" => "{0} did the rhumba with {1}'s bomb\n",
        "$qc_death_laser1" => "{0} was toasted by {1}'s laser\n",
        "$qc_death_laser2" => "{0} was radiated by {1}'s laser\n",
        "$qc_death_hammer" => "{0} was slammed by {1}'s hammer\n",
        "$qc_death_grappled" => "{0} was grappled by {1}\n",
        "$qc_death_burned" => "{0} was burned by {1}\n",
        "$qc_death_fused" => "{0} was fused by {1}\n",
        "$qc_death_blasted" => "{0} was blasted to bits by {1}\n",
        "$qc_death_vengeance" => "{0} was purged by the Vengeance Sphere\n",
        "$qc_death_smashed" => "{0} was smashed by {1}\n",
        "$qc_changed_teams" => "{0} changed teams\n",
        "$qc_tried_change_teams" => "{0} tried to change teams\n",
        "$qc_suicide_loaded" => "{0} checks if his weapon is loaded\n",
        "$qc_ks_dragon1" => "{0} was annihilated by the Dragon\n",
        "$qc_ks_dragon2" => "{0} was squashed by the Dragon\n",
        "$qc_ks_eel" => "{0} was electrified by an Eel\n",
        "$qc_ks_wrath" => "{0} was disintegrated by a Wrath\n",
        "$qc_ks_overlord" => "{0} was obliterated by an Overlord\n",
        "$qc_ks_swordsman" => "{0} was slit open by a Phantom Swordsman\n",
        "$qc_ks_hephaestus" => "{0} fries in Hephaestus' fury\n",
        "$qc_ks_guardian" => "{0} was crushed by a Guardian\n",
        "$qc_ks_mummy" => "{0} was Mummified\n",
        "$qc_ks_gremlin" => "{0} was outsmarted by a Gremlin\n",
        "$qc_ks_centroid" => "{0} was stung by a Centroid\n",
        "$qc_ks_armagon" => "{0} was outgunned by Armagon\n",
        "$qc_ks_blew_up" => "{0} blew up\n",
        "$qc_ks_spiked" => "{0} was spiked\n",
        "$qc_ks_lavaball" => "{0} ate a lavaball\n",
        "$qc_ks_tried_leave" => "{0} tried to leave\n",
        "$qc_ks_rode_lightning" => "{0} rode the lightning\n",
        "$qc_ks_cleaved" => "{0} was cleaved in two\n",
        "$qc_ks_sliced" => "{0} was sliced to pieces\n",
        "$qc_ks_plasma" => "{0} was turned to plasma\n",
        _ => return None,
    })
}

/// Suicide key selection (`missionPackObituary`): hipnotic
/// classic splits at 0.4, hipnotic rerelease at roll != 0,
/// other packs at 0.5 on rerelease only.
pub fn suicide_key(pack: &str, classic_edition: bool, roll: f64) -> &'static str {
    if pack == "hipnotic" {
        if classic_edition {
            if roll > 0.4 {
                "$qc_suicide_bored"
            } else {
                "$qc_suicide_loaded"
            }
        } else if roll != 0.0 {
            "$qc_suicide_bored"
        } else {
            "$qc_suicide_loaded"
        }
    } else if !classic_edition && roll < 0.5 {
        "$qc_suicide_bored"
    } else if classic_edition {
        "$qc_suicide_bored"
    } else {
        "$qc_suicide_loaded"
    }
}

/// Weapon death-type key (hipnotic empathy/bomb/laser/hammer).
pub fn weapon_death_key(death_type: Option<&str>, inflictor: Option<&str>, weapon: &str, roll: f64) -> Option<&'static str> {
    if death_type == Some("hipnotic:empathy") {
        Some(if roll < 0.5 {
            "$qc_death_empathy1"
        } else {
            "$qc_death_empathy2"
        })
    } else if inflictor == Some("proximity_grenade") {
        Some(if roll < 0.5 {
            "$qc_death_bomb1"
        } else {
            "$qc_death_bomb2"
        })
    } else if weapon == "hipnotic:laser" {
        Some(if roll < 0.5 {
            "$qc_death_laser1"
        } else {
            "$qc_death_laser2"
        })
    } else if weapon == "hipnotic:mjolnir" {
        Some("$qc_death_hammer")
    } else {
        None
    }
}

/// Rogue weapon death-type key (grapple/lava/plasma/multi).
pub fn rogue_weapon_death_key(weapon: &str) -> Option<&'static str> {
    match weapon {
        "rogue:grapple" => Some("$qc_death_grappled"),
        "rogue:lava-nailgun" | "rogue:lava-supernailgun" => Some("$qc_death_burned"),
        "rogue:plasma" => Some("$qc_death_fused"),
        "rogue:multi-grenade" | "rogue:multi-rocket" => Some("$qc_death_blasted"),
        _ => None,
    }
}

/// Trap/world death-type key (hipnotic fall, rogue hazards).
pub fn trap_death_key(pack: &str, classname: &str) -> Option<&'static str> {
    match classname {
        "trap_shooter" | "trap_spikeshooter" => return Some("$qc_ks_spiked"),
        "fireball" => return Some("$qc_ks_lavaball"),
        "trigger_changelevel" => return Some("$qc_ks_tried_leave"),
        _ => {}
    }
    if pack == "hipnotic" && classname == "falling" {
        return Some("$qc_death_fall");
    }
    if pack == "rogue" {
        return match classname {
            "ltrail_start" | "ltrail_relay" => Some("$qc_ks_rode_lightning"),
            "pendulum" => Some("$qc_ks_cleaved"),
            "buzzsaw" => Some("$qc_ks_sliced"),
            "plasma" => Some("$qc_ks_plasma"),
            "Vengeance" => Some("$qc_death_vengeance"),
            _ => None,
        };
    }
    None
}

/// Missionpack monster classname -> localization key.
pub fn monster_obituary_key(classname: &str) -> Option<&'static str> {
    Some(match classname {
        "monster_army" => "$qc_ks_grunt",
        "monster_demon1" => "$qc_ks_fiend",
        "monster_dog" => "$qc_ks_rottweiler",
        "monster_dragon" => "$qc_ks_dragon",
        "monster_dragon_dead" => "$qc_ks_dragon2",
        "monster_enforcer" => "$qc_ks_enforcer",
        "monster_fish" => "$qc_ks_rotfish",
        "monster_hell_knight" => "$qc_ks_deathknight",
        "monster_knight" => "$qc_ks_knight",
        "monster_ogre" => "$qc_ks_ogre",
        "monster_oldone" => "$qc_ks_shub",
        "monster_shalrath" => "$qc_ks_vore",
        "monster_shambler" => "$qc_ks_shambler",
        "monster_tarbaby" => "$qc_ks_spawn",
        "monster_vomit" => "$qc_ks_vomitus",
        "monster_wizard" => "$qc_ks_scrag",
        "monster_zombie" => "$qc_ks_zombie",
        "monster_gremlin" => "$qc_ks_gremlin",
        "monster_scourge" => "$qc_ks_centroid",
        "monster_armagon" => "$qc_ks_armagon",
        "monster_eel" => "$qc_ks_eel",
        "monster_wrath" => "$qc_ks_wrath",
        "monster_super_wrath" => "$qc_ks_overlord",
        "monster_sword" => "$qc_ks_swordsman",
        "monster_lava_man" => "$qc_ks_hephaestus",
        "monster_morph" => "$qc_ks_guardian",
        "monster_mummy" => "$qc_ks_mummy",
        _ => return None,
    })
}

/// Rogue weapon rank order (unknown sorts 13, after the known base).
pub const ROGUE_RANK: [&str; 11] = [
    "rogue:plasma",
    "lightning",
    "rogue:multi-rocket",
    "rocketlauncher",
    "rogue:lava-supernailgun",
    "supernailgun",
    "rogue:multi-grenade",
    "grenadelauncher",
    "rogue:lava-nailgun",
    "supershotgun",
    "nailgun",
];

/// Rogue rank: known +1, unknown 12.
pub fn rogue_rank(weapon: &str) -> usize {
    match ROGUE_RANK.iter().position(|&w| w == weapon) {
        Some(rank) => rank + 1,
        None => 12,
    }
}

/// Missionpack stays rule: coop, DM 2, or rerelease 3/5.
pub fn missionpack_stays(coop: bool, deathmatch: i32, rerelease: bool) -> bool {
    coop || deathmatch == 2 || (rerelease && [3, 5].contains(&deathmatch))
}

/// Genocide cheat (impulse 205) damage: health + 10.
pub fn genocide_damage(health: f64) -> f64 {
    health + 10.0
}

/// Cheat arsenal (impulse 9) ammo grants: (item, count, capacity).
pub fn cheat_ammo(pack: &str) -> &'static [(&'static str, i32, i32)] {
    if pack == "rogue" {
        &[
            ("q1:ammo/shells", 100, 100),
            ("q1:ammo/nails", 200, 200),
            ("q1:ammo/rockets", 100, 100),
            ("q1:ammo/cells", 200, 100),
            ("rogue:ammo/lava-nails", 200, 200),
            ("rogue:ammo/multi-rockets", 100, 100),
            ("rogue:ammo/plasma", 100, 100),
        ]
    } else {
        &[
            ("q1:ammo/shells", 100, 100),
            ("q1:ammo/nails", 200, 200),
            ("q1:ammo/rockets", 100, 100),
            ("q1:ammo/cells", 200, 100),
        ]
    }
}

/// Staying weapon grants powered rounds: lightning 5 plasma, rockets/grenades
/// 3 multi-rockets, nailguns 20 lava-nails.
pub fn stay_ammo(kind: &str) -> Option<(&'static str, i64)> {
    Some(match kind {
        "lightning" => ("rogue:ammo/plasma", 5),
        "rocketlauncher" | "grenadelauncher" => ("rogue:ammo/multi-rockets", 3),
        "nailgun" | "supernailgun" => ("rogue:ammo/lava-nails", 20),
        _ => return None,
    })
}

/// Powered-weapon upgrade gate: ammo count thresholds.
pub fn powered_upgrade(weapon: &str, ammo: i64) -> Option<&'static str> {
    Some(match weapon {
        "lightning" if ammo > 0 => "rogue:plasma",
        "rocketlauncher" if ammo > 0 => "rogue:multi-rocket",
        "grenadelauncher" if ammo > 0 => "rogue:multi-grenade",
        "supernailgun" if ammo > 1 => "rogue:lava-supernailgun",
        "nailgun" if ammo > 0 => "rogue:lava-nailgun",
        _ => return None,
    })
}

/// Classic respawn override: armors/weapons/ammo return -1.
pub fn classic_respawn(classname: &str, delay: f64, classic: bool, deathmatch: i32) -> f64 {
    if classic
        && deathmatch != 1
        && (classname.starts_with("item_armor")
            || classname.starts_with("weapon_")
            || [
                "item_shells",
                "item_spikes",
                "item_rockets",
                "item_cells",
                "item_weapon",
            ]
            .contains(&classname))
    {
        -1.0
    } else {
        delay
    }
}

/// Hipnotic suicide bored/loaded split: classic 0.4 roll, rerelease any
/// nonzero roll is bored.
pub fn suicide_bored(classic: bool, roll: f64) -> bool {
    if classic {
        roll > 0.4
    } else {
        roll != 0.0
    }
}

#[cfg(test)]
mod missionpack_tests {
    use super::*;

    #[test]
    fn obituary_cases() {
        assert_eq!(
            missionpack_obituary("$qc_death_empathy1"),
            Some("{0} shares {1}'s pain\n")
        );
        assert_eq!(
            missionpack_obituary("$qc_ks_plasma"),
            Some("{0} was turned to plasma\n")
        );
        assert_eq!(missionpack_obituary("nope"), None);
        assert_eq!(
            monster_obituary_key("monster_dragon"),
            Some("$qc_ks_dragon")
        );
        assert_eq!(monster_obituary_key("monster_mummy"), Some("$qc_ks_mummy"));
        assert_eq!(monster_obituary_key("nope"), None);
    }

    #[test]
    fn obituary_decision_kernels() {
        assert_eq!(suicide_key("hipnotic", true, 0.41), "$qc_suicide_bored");
        assert_eq!(suicide_key("hipnotic", true, 0.4), "$qc_suicide_loaded");
        assert_eq!(suicide_key("hipnotic", false, 0.0), "$qc_suicide_loaded");
        assert_eq!(suicide_key("hipnotic", false, 0.1), "$qc_suicide_bored");
        assert_eq!(suicide_key("rogue", false, 0.49), "$qc_suicide_bored");
        assert_eq!(suicide_key("rogue", false, 0.5), "$qc_suicide_loaded");
        assert_eq!(suicide_key("rogue", true, 0.9), "$qc_suicide_bored");
        assert_eq!(
            weapon_death_key(Some("hipnotic:empathy"), None, "axe", 0.4),
            Some("$qc_death_empathy1")
        );
        assert_eq!(
            weapon_death_key(None, Some("proximity_grenade"), "axe", 0.6),
            Some("$qc_death_bomb2")
        );
        assert_eq!(
            weapon_death_key(None, None, "hipnotic:laser", 0.0),
            Some("$qc_death_laser1")
        );
        assert_eq!(
            weapon_death_key(None, None, "hipnotic:mjolnir", 0.0),
            Some("$qc_death_hammer")
        );
        assert_eq!(weapon_death_key(None, None, "axe", 0.0), None);
        assert_eq!(rogue_weapon_death_key("rogue:grapple"), Some("$qc_death_grappled"));
        assert_eq!(rogue_weapon_death_key("rogue:lava-nailgun"), Some("$qc_death_burned"));
        assert_eq!(rogue_weapon_death_key("rogue:plasma"), Some("$qc_death_fused"));
        assert_eq!(rogue_weapon_death_key("rogue:multi-rocket"), Some("$qc_death_blasted"));
        assert_eq!(rogue_weapon_death_key("nailgun"), None);
        assert_eq!(trap_death_key("rogue", "trap_shooter"), Some("$qc_ks_spiked"));
        assert_eq!(trap_death_key("hipnotic", "fireball"), Some("$qc_ks_lavaball"));
        assert_eq!(trap_death_key("hipnotic", "falling"), Some("$qc_death_fall"));
        assert_eq!(trap_death_key("rogue", "falling"), None);
        assert_eq!(trap_death_key("rogue", "pendulum"), Some("$qc_ks_cleaved"));
        assert_eq!(trap_death_key("rogue", "Vengeance"), Some("$qc_death_vengeance"));
        assert_eq!(trap_death_key("rogue", "worldspawn"), None);
    }

    #[test]
    fn rogue_cases() {
        assert_eq!(rogue_rank("rogue:plasma"), 1);
        assert_eq!(rogue_rank("nailgun"), 11);
        assert_eq!(rogue_rank("shotgun"), 12);
        assert!(missionpack_stays(true, 0, false));
        assert!(missionpack_stays(false, 2, false));
        assert!(missionpack_stays(false, 3, true));
        assert!(!missionpack_stays(false, 3, false));
        assert_eq!(stay_ammo("lightning"), Some(("rogue:ammo/plasma", 5)));
        assert_eq!(stay_ammo("axe"), None);
        assert_eq!(powered_upgrade("supernailgun", 1), None);
        assert_eq!(
            powered_upgrade("supernailgun", 2),
            Some("rogue:lava-supernailgun")
        );
        assert_eq!(powered_upgrade("lightning", 1), Some("rogue:plasma"));
        assert_eq!(classic_respawn("weapon_nailgun", 20.0, true, 0), -1.0);
        assert_eq!(classic_respawn("item_health", 20.0, true, 0), 20.0);
        assert_eq!(classic_respawn("item_shells", 20.0, false, 0), 20.0);
        assert!(suicide_bored(true, 0.5));
        assert!(!suicide_bored(true, 0.3));
        assert!(suicide_bored(false, 0.25));
    }
}
