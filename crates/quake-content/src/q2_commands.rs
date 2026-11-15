// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 player command kernels. Pure core of
//! `src/content/q2/base/player/commands.ts`: inventory order, chat
//! flood protection, say formatting, team scope, cheat gating, and
//! the client command table.

pub const CHAT_MAX_CHARS: usize = 150;
pub const FLOOD_WINDOW: usize = 10;
pub const DMFLAG_TEAM_CHAT: i32 = 64;
pub const DMFLAG_FORCE_TEAM: i32 = 128;
pub const DEATHMATCH_FLAG: i32 = 512;
pub const FL_CHEAT_GOD: i32 = 16;
pub const FL_CHEAT_NOTARGET: i32 = 32;

/// `inventoryOrder` from g_items.c restricted to holdable items.
pub const INVENTORY_ORDER: [&str; 36] = [
    "item_power_screen",
    "item_power_shield",
    "weapon_blaster",
    "weapon_shotgun",
    "weapon_supershotgun",
    "weapon_machinegun",
    "weapon_chaingun",
    "ammo_grenades",
    "weapon_grenadelauncher",
    "weapon_rocketlauncher",
    "weapon_hyperblaster",
    "weapon_railgun",
    "weapon_bfg",
    "ammo_shells",
    "ammo_bullets",
    "ammo_cells",
    "ammo_rockets",
    "ammo_slugs",
    "item_quad",
    "item_invulnerability",
    "item_silencer",
    "item_breather",
    "item_enviro",
    "item_ancient_head",
    "item_adrenaline",
    "item_bandolier",
    "item_pack",
    "key_data_cd",
    "key_power_cube",
    "key_pyramid",
    "key_data_spinner",
    "key_pass",
    "key_blue_key",
    "key_red_key",
    "key_commander_head",
    "key_airstrike_target",
];

/// Gesture animations: name, first frame, last frame.
pub const GESTURES: [(&str, i32, i32); 5] = [
    ("flipoff", 72, 83),
    ("salute", 84, 94),
    ("taunt", 95, 111),
    ("wave", 112, 122),
    ("point", 123, 134),
];

/// Gesture lookup; out-of-range waves fall back to the last entry.
pub fn gesture(wave: i32) -> Option<(&'static str, i32, i32)> {
    let indexed = wave as usize;
    if indexed < GESTURES.len() {
        Some(GESTURES[indexed])
    } else {
        GESTURES.last().copied()
    }
}

/// Team from skin: prefix before `/` when the force-team flag is set,
/// else the suffix.
pub fn team_from_skin(deathmatch_flags: i32, skin: &str) -> String {
    match skin.find('/') {
        None => skin.to_string(),
        Some(slash) => {
            if (deathmatch_flags & DMFLAG_FORCE_TEAM) != 0 {
                skin[..slash].to_string()
            } else {
                skin[slash + 1..].to_string()
            }
        }
    }
}

/// Rank in inventory order; unknown items sort after all known items.
pub fn item_rank(classname: &str) -> usize {
    INVENTORY_ORDER
        .iter()
        .position(|name| *name == classname)
        .unwrap_or(INVENTORY_ORDER.len())
}

/// Client command definitions: name -> intermission flag.
pub const CLIENT_COMMANDS: [(&str, bool); 28] = [
    ("say", true),
    ("say_team", true),
    ("players", true),
    ("playerlist", true),
    ("score", true),
    ("help", true),
    ("use", false),
    ("drop", false),
    ("inven", false),
    ("invnext", false),
    ("invprev", false),
    ("invnextw", false),
    ("invprevw", false),
    ("invnextp", false),
    ("invprevp", false),
    ("invuse", false),
    ("invdrop", false),
    ("weapprev", false),
    ("weapnext", false),
    ("weaplast", false),
    ("kill", false),
    ("putaway", false),
    ("wave", false),
    ("god", false),
    ("notarget", false),
    ("noclip", false),
    ("give", false),
    ("target", false),
];

/// players line: score padded to 3, name.
pub fn players_line(score: i32, name: &str) -> String {
    format!("{:>3} {name}\n", score)
}

/// playerlist line: mm:ss ping padded 4, score padded 3, name (+ spectator).
pub fn playerlist_line(seconds: i64, ping: i32, score: i32, name: &str, spectator: bool) -> String {
    let minutes = seconds / 60;
    let secs = seconds % 60;
    let suffix = if spectator { " (spectator)" } else { "" };
    format!("{minutes:>02}:{secs:>02} {ping:>4} {score:>3} {name}{suffix}\n")
}

/// Total message cap for player lists.
pub const PLAYER_LIST_CAP: usize = 1280;

/// Item filter for inventory cycling.
#[derive(Clone, Copy, PartialEq)]
pub enum ItemFilter {
    All,
    Weapon,
    Power,
}

/// Cycling select: next usable, owned, filter-matching item after `first`
/// in rank-sorted order, wrapping around. Per-item flags are
/// (usable, owned, is_weapon, is_power).
pub fn select_next(
    sorted_ids: &[String],
    first: usize,
    direction: i32,
    flags: &[(bool, bool, bool, bool)],
    filter: ItemFilter,
) -> Option<usize> {
    let len = sorted_ids.len();
    if len == 0 {
        return None;
    }
    for step in 1..=len {
        let index = (first as i64 + direction as i64 * step as i64 + 2 * len as i64)
            .rem_euclid(len as i64) as usize;
        let (usable, owned, is_weapon, is_power) = flags[index];
        let filter_ok = match filter {
            ItemFilter::All => true,
            ItemFilter::Weapon => is_weapon,
            ItemFilter::Power => is_power,
        };
        if usable && owned && filter_ok {
            return Some(index);
        }
    }
    None
}

/// Chat allowed when the flood window is clear.
pub fn chat_allowed(
    flood_messages: i32,
    flood_seconds: f64,
    flood_times: &[f64],
    now: f64,
    lock_until: f64,
) -> bool {
    if flood_messages == 0 {
        return true;
    }
    if now < lock_until {
        return false;
    }
    if (flood_times.len() as i32) >= flood_messages {
        let window = flood_messages.min(FLOOD_WINDOW as i32) as usize;
        let previous = flood_times.get(flood_times.len().saturating_sub(window));
        if let Some(previous) = previous {
            if now - previous < flood_seconds {
                return false;
            }
        }
    }
    true
}

/// Say words: strip one pair of surrounding quotes.
pub fn say_words(args: &[String]) -> String {
    let mut words = args.join(" ");
    if words.starts_with('"') {
        words = words[1..].to_string();
        if words.ends_with('"') {
            words.pop();
        }
    }
    words
}

/// Say message: team-scoped name in parens, truncated to 150 chars + newline.
pub fn say_message(name: &str, words: &str, team: bool) -> String {
    let text = if team {
        format!("({name})")
    } else {
        name.to_string()
    };
    let full = format!("{text}: {words}");
    let mut truncated: String = full.chars().take(CHAT_MAX_CHARS).collect();
    truncated.push('\n');
    truncated
}

/// Team chat applies when either team flag is set.
pub fn team_chat(deathmatch_flags: i32) -> bool {
    (deathmatch_flags & (DMFLAG_TEAM_CHAT | DMFLAG_FORCE_TEAM)) != 0
}

/// Cheats require the cheats cvar in deathmatch-ish modes.
pub fn cheats_allowed(
    edition_rerelease: bool,
    max_clients: i32,
    deathmatch: bool,
    cheats: bool,
) -> bool {
    if (edition_rerelease && max_clients > 1) || deathmatch {
        return cheats;
    }
    true
}

#[cfg(test)]
mod q2_commands_tests {
    use super::*;

    #[test]
    fn inventory_order() {
        assert_eq!(INVENTORY_ORDER.len(), 36);
        assert_eq!(item_rank("weapon_blaster"), 2);
        assert_eq!(item_rank("key_airstrike_target"), 35);
        assert_eq!(item_rank("unknown_item"), 36);
    }

    #[test]
    fn command_table() {
        assert_eq!(CLIENT_COMMANDS.len(), 28);
        assert!(CLIENT_COMMANDS
            .iter()
            .any(|(name, intermission)| *name == "say" && *intermission));
        assert!(CLIENT_COMMANDS
            .iter()
            .any(|(name, intermission)| *name == "invnext" && !*intermission));
    }

    #[test]
    fn chat_flood() {
        assert!(chat_allowed(0, 4.0, &[], 100.0, 0.0));
        assert!(chat_allowed(4, 4.0, &[10.0, 11.0, 12.0, 13.0], 20.0, 0.0));
        assert!(!chat_allowed(4, 4.0, &[10.0, 11.0, 12.0, 13.0], 13.0, 0.0));
        assert!(!chat_allowed(4, 4.0, &[], 10.0, 20.0));
    }

    #[test]
    fn say_format() {
        assert_eq!(say_words(&["\"hi there\"".to_string()]), "hi there");
        assert_eq!(
            say_words(&["hi".to_string(), "there".to_string()]),
            "hi there"
        );
        assert_eq!(say_message("bob", "hi", false), "bob: hi\n");
        assert_eq!(say_message("bob", "hi", true), "(bob): hi\n");
        let long = "x".repeat(200);
        assert_eq!(say_message("n", &long, false).len(), 150 + 1);
        assert!(team_chat(DMFLAG_TEAM_CHAT));
        assert!(team_chat(DMFLAG_FORCE_TEAM));
        assert!(!team_chat(0));
        assert_eq!(team_from_skin(0, "red/bob"), "bob");
        assert_eq!(team_from_skin(128, "red/bob"), "red");
        assert_eq!(team_from_skin(0, "bob"), "bob");
    }

    #[test]
    fn cheats_gate() {
        assert!(cheats_allowed(true, 2, false, true));
        assert!(!cheats_allowed(true, 2, false, false));
        assert!(cheats_allowed(false, 1, false, false));
        assert!(!cheats_allowed(false, 1, true, false));
    }

    #[test]
    fn gestures_and_lines() {
        assert_eq!(gesture(0), Some(("flipoff", 72, 83)));
        assert_eq!(gesture(4), Some(("point", 123, 134)));
        assert_eq!(gesture(9), Some(("point", 123, 134)));
        assert_eq!(gesture(-1), Some(("point", 123, 134)));
        assert_eq!(players_line(12, "bob"), " 12 bob\n");
        assert_eq!(
            playerlist_line(125, 42, 7, "bob", false),
            "02:05   42   7 bob\n"
        );
        assert_eq!(
            playerlist_line(5, 9, 1, "bob", true),
            "00:05    9   1 bob (spectator)\n"
        );
    }

    #[test]
    fn item_cycling() {
        let ids: Vec<String> = vec!["a".into(), "b".into(), "c".into()];
        let flags = [
            (true, true, false, false),
            (true, true, true, false),
            (true, true, false, true),
        ];
        assert_eq!(select_next(&ids, 0, 1, &flags, ItemFilter::All), Some(1));
        assert_eq!(select_next(&ids, 0, 1, &flags, ItemFilter::Power), Some(2));
        assert_eq!(select_next(&ids, 0, 1, &flags, ItemFilter::Weapon), Some(1));
        assert_eq!(select_next(&ids, 2, 1, &flags, ItemFilter::All), Some(0));
        assert_eq!(select_next(&ids, 0, -1, &flags, ItemFilter::All), Some(2));
        let unusable = [(false, true, true, false); 3];
        assert_eq!(select_next(&ids, 0, 1, &unusable, ItemFilter::All), None);
    }
}
