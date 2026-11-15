// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 Rogue teamplay kernels. Pure core of
//! `src/content/q1/missionpacks/world/rogue-teams.ts`. Entity wiring, messaging,
//! and color hooks stay host-bound.

/// Team display name: 5 Red, 14 Blue, 1 Grey, else UNKNOWN.
pub fn team_name(team: i32) -> &'static str {
    match team {
        5 => "Red",
        14 => "Blue",
        1 => "Grey",
        _ => "UNKNOWN",
    }
}

/// CTF modes: 4, 5, 6.
pub fn is_ctf(mode: i32) -> bool {
    (4..=6).contains(&mode)
}

/// Team legality: below 4 any positive; CTF 5/14 (and Grey in mode 6); above 6 anything.
pub fn team_legal(mode: i32, team: i32) -> bool {
    if mode < 4 {
        team > 0
    } else if is_ctf(mode) {
        team == 5 || team == 14 || (mode == 6 && team == 1)
    } else {
        true
    }
}

/// Initial assignment pick (before Grey demotion).
pub fn assign_team(red: i32, blue: i32, random: f64) -> (i32, i32) {
    let mut team = 5;
    let mut count = red;
    if blue < count || (blue == count && random < 0.5) {
        team = 14;
        count = blue;
    }
    (team, count)
}

/// Grey demotion in mode 6: `grey * 2 < count` -> Grey.
pub fn grey_demote(mode: i32, grey: i32, count: i32, team: i32) -> i32 {
    if mode == 6 && grey * 2 < count {
        1
    } else {
        team
    }
}

/// Suicide gate: more than 3 previous suicides refuses.
pub fn suicide_allowed(count: i32) -> bool {
    count <= 3
}

/// Flag spawn table: (classname, team, skin).
pub const FLAG_SPAWNS: &[(&str, i32, i32)] = &[
    ("item_flag_team1", 5, 0),
    ("item_flag_team2", 14, 1),
    ("item_flag", 0, 2),
];

/// Flag base classname per team.
pub fn flag_base(team: i32) -> &'static str {
    match team {
        0 => "item_flagbase",
        5 => "item_flagbase_team1",
        _ => "item_flagbase_team2",
    }
}

/// Flag trigger bounds (min/max).
pub const FLAG_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, 0.0], [16.0, 16.0, 74.0]);
/// Flag think delay (0.1) and place delay (0.2).
pub const FLAG_THINK_DELAY: f64 = 0.1;
pub const FLAG_PLACE_DELAY: f64 = 0.2;
/// Spawn timer init (-10).
pub const SPAWN_TIMER_INIT: f64 = -10.0;
/// Flag-capture flag bit granted on assignment.
pub const ASSIGN_FLAG_BITS: i32 = 4;

/// Signed-byte travel decode: `(byte << 24) >> 24`.
pub fn team_byte(byte: u8) -> i32 {
    ((byte as u32) << 24) as i32 >> 24
}

/// Initial team: CTF without gamecfg bit 8 starts unassigned (-1).
pub fn initial_team(mode: i32, gamecfg: i32, color: i32) -> i32 {
    if is_ctf(mode) && gamecfg & 8 == 0 {
        -1
    } else {
        color
    }
}

/// Armor/health enforcement gamecfg bits.
pub const GAMECFG_ARMOR_BIT: i32 = 2;
pub const GAMECFG_HEALTH_BIT: i32 = 4;
pub const GAMECFG_TEAM_BIT: i32 = 8;
pub const GAMECFG_CHANGES_BIT: i32 = 16;

#[cfg(test)]
mod rogue_teams_tests {
    use super::*;

    #[test]
    fn names_and_modes() {
        assert_eq!(team_name(5), "Red");
        assert_eq!(team_name(14), "Blue");
        assert_eq!(team_name(1), "Grey");
        assert_eq!(team_name(0), "UNKNOWN");
        assert!(is_ctf(4));
        assert!(is_ctf(6));
        assert!(!is_ctf(7));
        assert!(!is_ctf(3));
        assert!(team_legal(3, 9));
        assert!(!team_legal(3, 0));
        assert!(team_legal(4, 5));
        assert!(!team_legal(4, 1));
        assert!(team_legal(6, 1));
        assert!(team_legal(8, 0));
    }

    #[test]
    fn assign_and_flag() {
        assert_eq!(assign_team(3, 1, 0.9), (14, 1));
        assert_eq!(assign_team(1, 3, 0.9), (5, 1));
        assert_eq!(assign_team(2, 2, 0.3), (14, 2));
        assert_eq!(assign_team(2, 2, 0.9), (5, 2));
        assert_eq!(grey_demote(6, 0, 3, 5), 1);
        assert_eq!(grey_demote(6, 2, 3, 5), 5);
        assert_eq!(grey_demote(4, 0, 3, 5), 5);
        assert!(suicide_allowed(3));
        assert!(!suicide_allowed(4));
        assert_eq!(FLAG_SPAWNS.len(), 3);
        assert_eq!(flag_base(0), "item_flagbase");
        assert_eq!(flag_base(5), "item_flagbase_team1");
        assert_eq!(flag_base(14), "item_flagbase_team2");
        assert_eq!(FLAG_BOUNDS.1[2], 74.0);
        assert_eq!(FLAG_THINK_DELAY, 0.1);
        assert_eq!(FLAG_PLACE_DELAY, 0.2);
        assert_eq!(SPAWN_TIMER_INIT, -10.0);
        assert_eq!(ASSIGN_FLAG_BITS, 4);
        assert_eq!(team_byte(0x05), 5);
        assert_eq!(team_byte(0xFF), -1);
        assert_eq!(initial_team(4, 0, 5), -1);
        assert_eq!(initial_team(4, 8, 5), 5);
        assert_eq!(initial_team(3, 0, 5), 5);
    }
}
