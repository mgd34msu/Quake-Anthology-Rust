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
