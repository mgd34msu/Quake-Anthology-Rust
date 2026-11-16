// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease bot knowledge bindings.
//! Pure core of `src/bots/behavior/rerelease/data/knowledge-q2.ts`:
//! the inventory-bit adapter (bits are not Q2 item ids), ammo
//! classnames, and CTF objective bindings.

/// Weapon binding: (label, bit, classname, ammo classname).
pub const BOT_WEAPON_BINDINGS: &[(&str, i32, &str, &str)] = &[
    ("blaster", 1 << 0, "weapon_blaster", ""),
    ("chainfist", 1 << 1, "weapon_chainfist", ""),
    ("shotgun", 1 << 2, "weapon_shotgun", "ammo_shells"),
    ("super_shotgun", 1 << 3, "weapon_supershotgun", "ammo_shells"),
    ("machinegun", 1 << 4, "weapon_machinegun", "ammo_bullets"),
    ("chaingun", 1 << 5, "weapon_chaingun", "ammo_bullets"),
    ("etf_rifle", 1 << 6, "weapon_etf_rifle", "ammo_flechettes"),
    ("grenades", 1 << 7, "ammo_grenades", "ammo_grenades"),
    ("grenade_launcher", 1 << 8, "weapon_grenadelauncher", "ammo_grenades"),
    ("prox_launcher", 1 << 9, "weapon_proxlauncher", "ammo_prox"),
    ("rocket_launcher", 1 << 10, "weapon_rocketlauncher", "ammo_rockets"),
    ("hyperblaster", 1 << 11, "weapon_hyperblaster", "ammo_cells"),
    ("boomer", 1 << 12, "weapon_boomer", "ammo_cells"),
    ("plasmabeam", 1 << 13, "weapon_plasmabeam", "ammo_cells"),
    ("railgun", 1 << 14, "weapon_railgun", "ammo_slugs"),
    ("phalanx", 1 << 15, "weapon_phalanx", "ammo_magslug"),
    ("bfg", 1 << 16, "weapon_bfg", "ammo_cells"),
    ("disintegrator", 1 << 17, "weapon_disintegrator", "ammo_disruptor"),
    ("tesla", 1 << 18, "ammo_tesla", "ammo_tesla"),
    ("trap", 1 << 19, "ammo_trap", "ammo_trap"),
    ("grapple", 1 << 20, "weapon_grapple", ""),
];

/// Every ammo classname the tables name.
pub const BOT_AMMO_CLASSNAMES: &[&str] = &[
    "ammo_shells",
    "ammo_bullets",
    "ammo_cells",
    "ammo_rockets",
    "ammo_grenades",
    "ammo_slugs",
    "ammo_flechettes",
    "ammo_prox",
    "ammo_tesla",
    "ammo_trap",
    "ammo_magslug",
    "ammo_disruptor",
    "ammo_nuke",
];

/// Objective bindings: (classname, team).
pub const BOT_OBJECTIVE_BINDINGS: &[(&str, i32)] = &[
    ("item_flag_team1", 1),
    ("item_flag_team2", 2),
];

/// Weapon inventory bit for a classname.
pub fn bot_weapon_number(classname: &str) -> Option<i32> {
    BOT_WEAPON_BINDINGS.iter().find(|binding| binding.2 == classname).map(|binding| binding.1)
}

/// Ammo classname for a weapon bit.
pub fn bot_weapon_ammo(bit: i32) -> Option<&'static str> {
    BOT_WEAPON_BINDINGS.iter().find(|binding| binding.1 == bit).map(|binding| binding.3)
}

/// Team for an objective classname.
pub fn bot_objective_team(classname: &str) -> Option<i32> {
    BOT_OBJECTIVE_BINDINGS.iter().find(|binding| binding.0 == classname).map(|binding| binding.1)
}

/// `Bot_LoadKnowledge` in `src/bots/behavior/rerelease/data/knowledge-q2.ts`:
/// weapons and the platform settings file are required; the rest may be
/// missing. Returns the compiled knowledge with the Q2 binding adapter.
pub fn bot_load_knowledge(
    read: &impl Fn(&str) -> Option<Vec<u8>>,
    platform: &str,
) -> Result<super::knowledge::BotKnowledge, String> {
    use super::knowledge::{BotDataFiles, BotKnowledge};
    use super::read_bot_source_text;
    let read_file = |name: &str| read_bot_source_text(read, &format!("bots/{name}.txt"));
    let weapons = read_file("weapons");
    let settings = read_file(&format!("settings_{platform}"));
    let (weapons, settings) = match (weapons, settings) {
        (Some(weapons), Some(settings)) => (weapons, settings),
        _ => {
            return Err(format!(
                "Q2 rerelease bot source data unavailable: weapons.txt and settings_{platform}.txt are required"
            ))
        }
    };
    let files = BotDataFiles {
        weapons,
        settings,
        characters: read_file("characters").unwrap_or_default(),
        items: read_file("items").unwrap_or_default(),
        monsters: read_file("monsters").unwrap_or_default(),
        interactables: read_file("interactables").unwrap_or_default(),
        game_rules: read_file("game_rules").unwrap_or_default(),
        teams: read_file("teams").unwrap_or_default(),
        chats: read_file("chats").unwrap_or_default(),
        dangers: read_file("dangers").unwrap_or_default(),
    };
    Ok(BotKnowledge::new(&files, "q2", &|classname: &str| bot_weapon_number(classname).map(|bit| bit as f64)))
}

/// `Bot_BuildKnowledge` (`data/knowledge-q2.ts`): Q2 knowledge
/// with the inventory-bit adapter.
pub fn bot_build_knowledge(files: &super::knowledge::BotDataFiles) -> super::knowledge::BotKnowledge {
    super::knowledge::BotKnowledge::new(files, "q2", &|classname: &str| {
        bot_weapon_number(classname).map(|bit| bit as f64)
    })
}

/// `Bot_GameMode` (`data/knowledge-q2.ts`): mode + weapon stay
/// from the supplied game rules.
pub fn bot_game_mode(
    knowledge: &super::knowledge::BotKnowledge,
    cvar_value: &impl Fn(&str) -> f64,
) -> crate::behavior::rerelease::brain::BotGameMode {
    let (game_type, weapon_stay, has_teams, team_damage) = knowledge.game_mode(cvar_value);
    crate::behavior::rerelease::brain::BotGameMode {
        game_type,
        weapon_stay,
        has_teams,
        team_damage,
    }
}

#[cfg(test)]
mod knowledge_q2_tests {
    use super::*;

    #[test]
    fn bindings() {
        assert_eq!(BOT_WEAPON_BINDINGS.len(), 21);
        assert_eq!(BOT_AMMO_CLASSNAMES.len(), 13);
        assert_eq!(BOT_OBJECTIVE_BINDINGS.len(), 2);
        assert_eq!(bot_weapon_number("weapon_railgun"), Some(1 << 14));
        assert_eq!(bot_weapon_number("weapon_grapple"), Some(1 << 20));
        assert_eq!(bot_weapon_number("weapon_nope"), None);
        assert_eq!(bot_weapon_ammo(1 << 10), Some("ammo_rockets"));
        assert_eq!(bot_weapon_ammo(1 << 0), Some(""));
        assert_eq!(bot_objective_team("item_flag_team2"), Some(2));
    }

    #[test]
    fn load_missing() {
        let miss = |_: &str| None::<Vec<u8>>;
        assert!(bot_load_knowledge(&miss, "PC").is_err());
        let only_weapons = |path: &str| if path == "bots/weapons.txt" { Some(b"x".to_vec()) } else { None };
        assert!(bot_load_knowledge(&only_weapons, "PC").is_err());
    }
}
