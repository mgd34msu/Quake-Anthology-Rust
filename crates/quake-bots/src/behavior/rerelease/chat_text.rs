// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 chat text. Port of `bots/behavior/rerelease/chat-text.ts`.

use super::rng::Xorshift32;

pub fn q1_bot_chat_text(
    locstring: &str,
    lookup: &mut impl FnMut(&str) -> Option<String>,
    random: &mut Xorshift32,
) -> String {
    let key: &str = locstring.strip_prefix('$').unwrap_or(locstring);
    let mut variants: Vec<String> = Vec::new();
    for index in 0..64 {
        let candidate = format!("{}_{}", key, index);
        let Some(text) = lookup(&candidate) else {
            break;
        };
        variants.push(text);
    }
    if !variants.is_empty() {
        let pick = random.random_index(variants.len() as i64) as usize;
        return variants
            .get(pick)
            .expect("Bot chat random selection exceeded its source family")
            .clone();
    }
    lookup(key).unwrap_or_else(|| key.to_string())
}

#[cfg(test)]
mod tests;
