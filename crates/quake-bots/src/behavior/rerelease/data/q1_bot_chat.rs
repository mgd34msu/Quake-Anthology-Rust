// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 bot chat expansion. Composes the knowledge-aware selection of
//! `BotBrain.emitChat` (`src/bots/behavior/rerelease/brain.ts`:
//! one `chats.txt` line of a type, picked with `randomIndex`, gated on
//! its `chance` with `randomChance`) with the localization resolution
//! of `q1BotChatText` (`src/bots/behavior/rerelease/chat-text.ts`)
//! as wired by the app-side chat callback (`bot-rerelease.ts`):
//! a `$locstring` family selects a numbered variant, else the key.

use crate::behavior::rerelease::chat_text::q1_bot_chat_text;
use crate::behavior::rerelease::rng::Xorshift32;

use super::BotKnowledge;

/// One resolved chat line: display text plus the `onChat` timing fields.
pub struct Q1ChatLine {
    pub text: String,
    pub delay_ms: f64,
    pub team_only: bool,
}

/// Select one parsed `chats.txt` line of `ty` and resolve it through the
/// localization `lookup`. Returns `None` when the type has no lines or
/// the chosen entry's `chance` roll fails.
pub fn q1_bot_chat_line(
    knowledge: &BotKnowledge,
    ty: &str,
    lookup: &mut impl FnMut(&str) -> Option<String>,
    random: &mut Xorshift32,
) -> Option<Q1ChatLine> {
    let candidates = knowledge.chats_of_type(ty);
    if candidates.is_empty() {
        return None;
    }
    let pick = random.random_index(candidates.len() as i64) as usize;
    let entry = &knowledge.chats[*candidates.get(pick)?];
    if !random.random_chance(entry.chance) {
        return None;
    }
    let text = q1_bot_chat_text(&entry.locstring, lookup, random);
    Some(Q1ChatLine {
        text,
        delay_ms: entry.time,
        team_only: entry.team,
    })
}

#[cfg(test)]
mod q1_bot_chat_tests {
    use super::*;
    use crate::behavior::rerelease::data::knowledge::BotDataFiles;
    use crate::behavior::rerelease::rng::Xorshift32;

    fn knowledge_with_chats(chats: &str) -> BotKnowledge {
        let files = BotDataFiles {
            weapons: "{\n name nailgun\n number 7\n priority 10\n}\n".to_string(),
            settings: "skill practice\n{\n aiming.max_acceleration 360\n}\n".to_string(),
            characters: String::new(),
            items: String::new(),
            monsters: String::new(),
            interactables: String::new(),
            game_rules: String::new(),
            teams: String::new(),
            chats: chats.to_string(),
            dangers: String::new(),
        };
        BotKnowledge::new(&files, "q1", &|_: &str| None::<f64>)
    }

    #[test]
    fn chat_line_resolves_family_variants() {
        let knowledge = knowledge_with_chats(
            "{\n locstring $greeting\n type connected\n time 45\n chance 100\n team false\n}\n",
        );
        let mut lookup = |key: &str| -> Option<String> {
            match key {
                "greeting_0" => Some("Hi!".to_string()),
                "greeting_1" => Some("Yo!".to_string()),
                _ => None,
            }
        };
        let mut rng = Xorshift32::new(7);
        let line =
            q1_bot_chat_line(&knowledge, "connected", &mut lookup, &mut rng).expect("chat line");
        assert!(
            line.text == "Hi!" || line.text == "Yo!",
            "text: {}",
            line.text
        );
        assert_eq!(line.delay_ms, 45.0);
        assert!(!line.team_only);
    }

    #[test]
    fn chat_line_falls_back_to_key_and_gates() {
        let knowledge = knowledge_with_chats(
            "{\n locstring $missing\n type connected\n time 0\n chance 100\n team true\n}\n",
        );
        let mut lookup = |_: &str| -> Option<String> { None };
        let mut rng = Xorshift32::new(7);
        let line =
            q1_bot_chat_line(&knowledge, "connected", &mut lookup, &mut rng).expect("chat line");
        assert_eq!(line.text, "missing");
        assert!(line.team_only);
        // Unknown type and zero chance never speak.
        let mut rng = Xorshift32::new(7);
        assert!(q1_bot_chat_line(&knowledge, "unknown", &mut lookup, &mut rng).is_none());
        let silent = knowledge_with_chats(
            "{\n locstring $greeting\n type connected\n time 0\n chance 0\n team false\n}\n",
        );
        let mut rng = Xorshift32::new(7);
        assert!(q1_bot_chat_line(&silent, "connected", &mut lookup, &mut rng).is_none());
    }
}
