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
