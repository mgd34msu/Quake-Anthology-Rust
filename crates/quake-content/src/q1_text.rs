// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic Q1 message text.
//! Port of `src/content/q1/foundation/text.ts`
//! (`classicQ1Messages`, `classicQ1Text`, `q1EntityString`).

use crate::q1_finales::{finale_text, obituary_text};

/// Classic Q1 messages: (key, text), generated entries spelled out.
pub const CLASSIC_Q1_MESSAGES: &[(&str, &str)] = &[
    ("$qc_found_secret", "You found a secret area!"),
    ("$qc_more_go", "There are more to go..."),
    ("$qc_three_more", "Only 3 more to go..."),
    ("$qc_two_more", "Only 2 more to go..."),
    ("$qc_one_more", "Only 1 more to go..."),
    ("$qc_sequence_completed", "Sequence completed!"),
    ("$qc_need_gold_key", "You need the gold key"),
    ("$qc_need_gold_runekey", "You need the gold runekey"),
    ("$qc_need_gold_keycard", "You need the gold keycard"),
    ("$qc_need_silver_key", "You need the silver key"),
    ("$qc_need_silver_runekey", "You need the silver runekey"),
    ("$qc_need_silver_keycard", "You need the silver keycard"),
    ("$qc_already_have_rune", "You already have a rune\n"),
    ("$qc_rune_resistance", "Earth Magic\n\nRESISTANCE"),
    ("$qc_rune_strength", "Black Magic\n\nSTRENGTH"),
    ("$qc_rune_haste", "Hell Magic\n\nHASTE"),
    ("$qc_rune_regeneration", "Edler Magic\n\nRegeneration"),
    (
        "$qc_color_games",
        "You were told you can't change teams.\nGo play color games somewhere else.\n",
    ),
    ("$qc_cannot_change_teams", "You cannot change teams.\n"),
    ("$qc_suicided_too_much", "You have suicided too much already.\n"),
    ("$qc_out_lava_nails", "Out of Lava Nails\n"),
    ("$qc_ctf_disabled", "Capture the Flag is not enabled.\n"),
    ("$qc_flag_missing", "The flag is missing!\n"),
    ("$qc_flag_at_base", "The flag is at base!\n"),
    ("$qc_flag_lying_about", "The flag is lying about!\n"),
    ("$qc_you_have_flag", "You have the flag!\n"),
    ("$qc_flag_screwed_up", "The flag is screwed up!\n"),
    ("$qc_you_have_enemy_flag", "You have the enemy flag.\n"),
    ("$qc_flag_returned", "The flag has been returned!\n"),
    (
        "$qc_your_flag_returned_base",
        "Your flag has been returned to base!\n",
    ),
    (
        "$qc_enemy_flag_returned_base",
        "Enemy flag has been returned to base!\n",
    ),
    ("$qc_your_team_captured", "Your team captured the flag!\n"),
    ("$qc_your_flag_captured", "Your flag was captured!\n"),
    ("$qc_flag_taken", "The flag has been taken!\n"),
    ("$qc_your_flag_taken", "Your flag has been taken!\n"),
    (
        "$qc_enemy_killed_bonus",
        "Enemy flag carrier killed: {0} bonus frags\n",
    ),
    (
        "$qc_enemy_killed_no_bonus",
        "Enemy flag carrier killed, no bonus\n",
    ),
    ("$qc_has_token", "{0} has the tag token!\n"),
    ("$qc_lost_token", "{0} lost the tag token!\n"),
    ("$qc_got_token", "{0} got the tag token!\n"),
    ("$qc_got_quad", "You got the Quad Damage\n"),
    ("$qc_item_health", "You receive {0} health\n"),
    ("$qc_item_armor", "You got armor\n"),
    ("$qc_got_item", "You got {0}\n"),
    ("$qc_double_shotgun", "the Double-barrelled Shotgun"),
    ("$qc_nailgun", "the nailgun"),
    ("$qc_super_nailgun", "the Super Nailgun"),
    ("$qc_grenade_launcher", "the Grenade Launcher"),
    ("$qc_rocket_launcher", "the Rocket Launcher"),
    ("$qc_thunderbolt", "the Thunderbolt"),
    ("$qc_shells", "the shells"),
    ("$qc_nails", "the nails"),
    ("$qc_rockets", "the rockets"),
    ("$qc_cells", "the cells"),
    ("$qc_silver_key", "the silver key"),
    ("$qc_silver_runekey", "the silver runekey"),
    ("$qc_silver_keycard", "the silver keycard"),
    ("$qc_gold_key", "the gold key"),
    ("$qc_gold_runekey", "the gold runekey"),
    ("$qc_gold_keycard", "the gold keycard"),
    ("$qc_ring_fade", "Ring of Shadows magic is fading\n"),
    ("$qc_protection_fade", "Protection is almost burned out\n"),
    ("$qc_quad_fade", "Quad Damage is wearing off\n"),
    ("$qc_biosuit_fade", "Air supply in Biosuit expiring\n"),
    ("$qc_pentagram_of_protection", "the Pentagram of Protection"),
    ("$qc_ring_of_shadows", "the Ring of Shadows"),
    ("$qc_biosuit", "the Biosuit"),
    ("$qc_quad_damage", "the Quad Damage"),
];

/// Classic Q1 message lookup.
pub fn classic_q1_message(key: &str) -> Option<&'static str> {
    CLASSIC_Q1_MESSAGES
        .iter()
        .find(|entry| entry.0 == key)
        .map(|entry| entry.1)
}

/// Render classic Q1 text with `{N}` arguments.
///
/// The format is the message table, falling back through finale text and
/// obituary text. Arguments that name messages resolve through the table.
pub fn classic_q1_text(text: &str, args: &[String]) -> String {
    // Resolve the format: table first, then obituary + finale chain.
    let format_owned: String = if let Some(table) = classic_q1_message(text) {
        table.to_string()
    } else {
        let obituary = obituary_text(text, &args.iter().map(String::as_str).collect::<Vec<_>>());
        finale_text(true, &obituary).to_string()
    };
    let mut result = format_owned;
    for (index, argument) in args.iter().enumerate() {
        let placeholder = format!("{{{index}}}");
        let resolved = classic_q1_message(argument).unwrap_or(argument);
        result = result.replace(&placeholder, resolved);
    }
    result
}

/// ED_NewString is applied once when entity provider strings enter the runtime.
pub fn q1_entity_string(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => result.push('\n'),
                Some(_) => result.push('\\'),
                None => {}
            }
        } else {
            result.push(c);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_covers_generated_keys() {
        assert_eq!(CLASSIC_Q1_MESSAGES.len(), 68);
        assert_eq!(
            classic_q1_message("$qc_need_gold_key"),
            Some("You need the gold key")
        );
        assert_eq!(
            classic_q1_message("$qc_gold_keycard"),
            Some("the gold keycard")
        );
        assert_eq!(classic_q1_message("$unknown"), None);
    }

    #[test]
    fn text_renders_with_arguments() {
        let result = classic_q1_text(
            "$qc_got_item",
            &["$qc_shells".to_string()],
        );
        assert_eq!(result, "You got the shells\n");
        let plain = classic_q1_text("$qc_found_secret", &[]);
        assert_eq!(plain, "You found a secret area!");
        let missing = classic_q1_text("$qc_got_item", &[]);
        assert_eq!(missing, "You got {0}\n");
    }

    #[test]
    fn entity_strings_unescape() {
        assert_eq!(q1_entity_string(r"line1\nline2"), "line1\nline2");
        assert_eq!(q1_entity_string(r"a\\b"), r"a\b");
        assert_eq!(q1_entity_string(r"a\tb"), r"a\b");
        assert_eq!(q1_entity_string("plain"), "plain");
    }
}
