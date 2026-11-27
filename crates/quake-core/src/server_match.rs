// SPDX-License-Identifier: GPL-2.0-or-later
//! Server match definition tables.
//! Pure core of `src/settings/server/common.ts` (`serverLimit`
//! bounds), `src/settings/server/q1.ts` (teamplay choices), and
//! `src/settings/server/q3.ts` (game-type modes).
//!
//! Source defaults from the games' own cvar tables stay host-side;
//! only the table shapes port here.

/// `serverLimit` bounds: 0 ..= 2^31-1, step 1 (integer) or 0.25.
pub fn limit_bounds(integer: bool) -> (i64, i64, f64) {
    (0, 2147483647, if integer { 1.0 } else { 0.25 })
}

/// Q1 teamplay choice labels, by program.
pub fn q1_teamplay_labels(program: &str) -> Vec<String> {
    if program == "ctf" {
        return Vec::new();
    }
    let mut labels = vec![
        "Off".to_string(),
        "No friendly fire".to_string(),
        "Friendly fire".to_string(),
    ];
    if program == "rogue" {
        labels.extend([
            "Tag".to_string(),
            "Capture the flag".to_string(),
            "One flag CTF".to_string(),
            "Three team CTF".to_string(),
        ]);
    }
    labels
}

/// Q1 teamplay choice ids (stringified indices).
pub fn q1_teamplay_choices(program: &str) -> Vec<(String, String)> {
    q1_teamplay_labels(program)
        .into_iter()
        .enumerate()
        .map(|(index, label)| (index.to_string(), label))
        .collect()
}

/// Q3 game-type modes: (value, label). Missionpack adds 3 modes.
pub fn q3_game_modes(missionpack: bool) -> Vec<(i32, String)> {
    let mut modes = vec![
        (0, "Free for all".to_string()),
        (1, "Tournament".to_string()),
        (2, "Single player".to_string()),
        (3, "Team deathmatch".to_string()),
        (4, "Capture the flag".to_string()),
    ];
    if missionpack {
        modes.extend([
            (5, "One flag CTF".to_string()),
            (6, "Overload".to_string()),
            (7, "Harvester".to_string()),
        ]);
    }
    modes
}
