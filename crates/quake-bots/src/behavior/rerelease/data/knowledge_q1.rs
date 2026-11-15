// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 rerelease bot knowledge loader. Port of
//! `src/bots/behavior/rerelease/data/knowledge-q1.ts`
//! (`loadQuake1Knowledge`): `weapons.txt` is required (else no
//! knowledge), skill settings fall back PC/Consoles/Nintendo, and the
//! remaining `bots/*.txt` are optional. Q1 weapons carry their source
//! numbers directly; there is no inventory-bit adapter (unlike Q2).

use super::super::read_bot_source_text;
use super::{BotDataFiles, BotKnowledge};

/// Skill-settings fallback order from `knowledge-q1.ts`.
pub const Q1_SETTINGS_PATHS: [&str; 3] = [
    "bots/settings_PC.txt",
    "bots/settings_Consoles.txt",
    "bots/settings_Nintendo.txt",
];

/// Build Q1 knowledge over already-read text files.
pub fn build_quake1_knowledge(files: &BotDataFiles) -> BotKnowledge {
    BotKnowledge::new(files, "q1", &|_: &str| None::<f64>)
}

/// `loadQuake1Knowledge`: source mount precedence is already resolved by
/// the caller's `read` closure. Weapons are required (else `Ok(None)`);
/// settings fall back PC/Consoles/Nintendo (else `Err`). The rest of the
/// Q1 text formats (`characters`, `items`, `monsters`, `interactables`,
/// `game_rules`, `teams`, `chats`) may be missing.
pub fn load_quake1_knowledge(
    read: &impl Fn(&str) -> Option<Vec<u8>>,
) -> Result<Option<BotKnowledge>, String> {
    let weapons = read_bot_source_text(read, "bots/weapons.txt");
    let Some(weapons) = weapons else {
        return Ok(None);
    };
    let settings = Q1_SETTINGS_PATHS
        .iter()
        .find_map(|path| read_bot_source_text(read, path));
    let Some(settings) = settings else {
        return Err(
            "Quake rerelease bot weapons were mounted without source skill settings".to_string(),
        );
    };
    let optional = |name: &str| read_bot_source_text(read, name).unwrap_or_default();
    let files = BotDataFiles {
        weapons,
        settings,
        characters: optional("bots/characters.txt"),
        items: optional("bots/items.txt"),
        monsters: optional("bots/monsters.txt"),
        interactables: optional("bots/interactables.txt"),
        game_rules: optional("bots/game_rules.txt"),
        teams: optional("bots/teams.txt"),
        chats: optional("bots/chats.txt"),
        // The Q1 loader does not supply dangers; parsed as empty.
        dangers: String::new(),
    };
    Ok(Some(build_quake1_knowledge(&files)))
}

#[cfg(test)]
mod knowledge_q1_tests {
    use super::*;
    use std::collections::HashMap;

    fn q1_fixture() -> HashMap<String, Vec<u8>> {
        let mut m: HashMap<String, Vec<u8>> = HashMap::new();
        m.insert(
            "bots/weapons.txt".to_string(),
            b"{\n name nailgun\n number 7\n priority 10\n}\n".to_vec(),
        );
        m.insert(
            "bots/settings_PC.txt".to_string(),
            b"skill practice\n{\n aiming.max_acceleration 360\n}\n".to_vec(),
        );
        m.insert("bots/characters.txt".to_string(), b"{\n name Ranger\n}\n".to_vec());
        m.insert(
            "bots/items.txt".to_string(),
            b"{\n name item_health\n flags health\n}\n".to_vec(),
        );
        m.insert(
            "bots/monsters.txt".to_string(),
            b"{\n classname monster_shambler\n}\n".to_vec(),
        );
        m.insert(
            "bots/chats.txt".to_string(),
            b"{\n locstring $greeting\n type connected\n time 45\n chance 100\n team false\n}\n"
                .to_vec(),
        );
        m
    }

    fn reader(m: &HashMap<String, Vec<u8>>) -> impl Fn(&str) -> Option<Vec<u8>> {
        let m = m.clone();
        move |path: &str| m.get(path).cloned()
    }

    #[test]
    fn fixture_parses_all_q1_formats() {
        let files = q1_fixture();
        let knowledge = load_quake1_knowledge(&reader(&files))
            .unwrap()
            .expect("mounted Q1 knowledge");
        assert_eq!(knowledge.format, "q1");
        assert!(
            knowledge.errors.is_empty(),
            "errors: {:?}",
            knowledge.errors
        );
        assert_eq!(knowledge.weapons.len(), 1);
        let weapon = knowledge.weapon_by_name("nailgun").expect("nailgun");
        assert_eq!(weapon.entry.number, 7.0);
        assert!(!weapon.is_melee);
        assert_eq!(knowledge.skill_names(), vec!["practice"]);
        assert_eq!(knowledge.characters_count(), 1);
        assert!(knowledge.item("item_health").is_some());
        assert!(knowledge.monster("monster_shambler").is_some());
        let chats = knowledge.chats_of_type("connected");
        assert_eq!(chats.len(), 1);
        assert_eq!(knowledge.chats[chats[0]].locstring, "$greeting");
        assert!(knowledge.danger("rocket").is_none());
    }

    #[test]
    fn missing_weapons_is_none_missing_settings_is_error() {
        let miss = |_: &str| None::<Vec<u8>>;
        assert!(load_quake1_knowledge(&miss).unwrap().is_none());
        let weapons_only = |path: &str| {
            if path == "bots/weapons.txt" {
                Some(b"{}".to_vec())
            } else {
                None
            }
        };
        assert!(load_quake1_knowledge(&weapons_only).is_err());
    }

    #[test]
    fn settings_fallback_chain_pc_consoles_nintendo() {
        assert_eq!(
            Q1_SETTINGS_PATHS,
            [
                "bots/settings_PC.txt",
                "bots/settings_Consoles.txt",
                "bots/settings_Nintendo.txt"
            ]
        );
        let consoles = |path: &str| match path {
            "bots/weapons.txt" => Some(b"{}".to_vec()),
            "bots/settings_Consoles.txt" => {
                Some(b"skill console\n{\n aiming.max_acceleration 360\n}\n".to_vec())
            }
            _ => None,
        };
        let knowledge = load_quake1_knowledge(&consoles)
            .unwrap()
            .expect("consoles settings");
        assert_eq!(knowledge.skill_names(), vec!["console"]);
        let nintendo = |path: &str| match path {
            "bots/weapons.txt" => Some(b"{}".to_vec()),
            "bots/settings_Nintendo.txt" => {
                Some(b"skill switch\n{\n aiming.max_acceleration 360\n}\n".to_vec())
            }
            _ => None,
        };
        let knowledge = load_quake1_knowledge(&nintendo)
            .unwrap()
            .expect("nintendo settings");
        assert_eq!(knowledge.skill_names(), vec!["switch"]);
    }
}
