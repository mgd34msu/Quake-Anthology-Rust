// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 multiplayer CTF tables. Pure core of
//! `src/content/q2/multiplayer/ctf/types.ts`, `lmctf/types.ts`.

/// CTF flag entry: (team, classname, item, model, icon, effect).
pub const CTF_FLAGS: [(i32, &str, &str, &str, &str, i32); 2] = [
    (
        1,
        "item_flag_team1",
        "q2:item_flag_team1",
        "players/male/flag1.md2",
        "i_ctf1",
        0x40000,
    ),
    (
        2,
        "item_flag_team2",
        "q2:item_flag_team2",
        "players/male/flag2.md2",
        "i_ctf2",
        0x80000,
    ),
];
/// LMCTF runes: (kind, bit, classname, item, model, icon, name).
pub const LMCTF_RUNES: [(&str, i32, &str, &str, &str, &str, &str); 5] = [
    (
        "damage",
        1,
        "damage_rune",
        "q2:damage_rune",
        "models/ctf/damage/tris.md2",
        "a_strength",
        "Damage Artifact",
    ),
    (
        "haste",
        4,
        "haste_rune",
        "q2:haste_rune",
        "models/ctf/haste/tris.md2",
        "a_haste",
        "Haste Artifact",
    ),
    (
        "resist",
        2,
        "resist_rune",
        "q2:resist_rune",
        "models/ctf/resist/tris.md2",
        "a_resist",
        "Resist Artifact",
    ),
    (
        "regen",
        8,
        "regen_rune",
        "q2:regen_rune",
        "models/ctf/regen/tris.md2",
        "a_regen",
        "Regen Artifact",
    ),
    (
        "vampire",
        16,
        "vampire_rune",
        "q2:vampire_rune",
        "models/ctf/resist/tris.md2",
        "k_redkey",
        "Vampire Artifact",
    ),
];
/// LMCTF default rune mask.
pub const LMCTF_DEFAULT_RUNES: i32 = 15;
/// Other CTF team.
pub fn other_team(team: i32) -> i32 {
    if team == 1 {
        2
    } else {
        1
    }
}
/// CTF team name.
pub fn team_name(team: i32) -> &'static str {
    match team {
        1 => "RED",
        2 => "BLUE",
        _ => "UNKNOWN",
    }
}
/// Carried flag by inventory counts.
pub fn carried_flag(team1: usize, team2: usize) -> Option<i32> {
    if team1 > 0 {
        Some(1)
    } else if team2 > 0 {
        Some(2)
    } else {
        None
    }
}
/// Rune by kind.
pub fn rune_by_kind(
    kind: &str,
) -> Option<(
    &'static str,
    i32,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
)> {
    LMCTF_RUNES.iter().find(|rune| rune.0 == kind).copied()
}
/// Rune bit mask of a kind set.
pub fn rune_mask(kinds: &[&str]) -> i32 {
    kinds
        .iter()
        .filter_map(|kind| rune_by_kind(kind).map(|rune| rune.1))
        .sum()
}

#[cfg(test)]
mod q2_mp_ctf_tests {
    use super::*;

    #[test]
    fn flags() {
        assert_eq!(CTF_FLAGS.len(), 2);
        assert_eq!(CTF_FLAGS[0].3, "players/male/flag1.md2");
        assert_eq!(CTF_FLAGS[1].5, 0x80000);
        assert_eq!(other_team(1), 2);
        assert_eq!(other_team(2), 1);
        assert_eq!(team_name(1), "RED");
        assert_eq!(team_name(2), "BLUE");
        assert_eq!(team_name(9), "UNKNOWN");
        assert_eq!(carried_flag(1, 0), Some(1));
        assert_eq!(carried_flag(0, 2), Some(2));
        assert_eq!(carried_flag(0, 0), None);
    }

    #[test]
    fn runes() {
        assert_eq!(LMCTF_RUNES.len(), 5);
        assert_eq!(LMCTF_DEFAULT_RUNES, 15);
        assert_eq!(rune_by_kind("damage").map(|rune| rune.1), Some(1));
        assert_eq!(rune_by_kind("vampire").map(|rune| rune.1), Some(16));
        assert_eq!(rune_by_kind("nope"), None);
        assert_eq!(rune_mask(&["damage", "haste", "regen"]), 13);
        assert_eq!(rune_mask(&[]), 0);
    }
}
