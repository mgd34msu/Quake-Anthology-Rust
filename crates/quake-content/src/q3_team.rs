// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 team arena kernels. Pure core of
//! `src/content/q3/team-arena/team.ts` (flag status, team sounds, team
//! helpers). Entity wiring stays host-bound.

/// Flag status.
pub const AT_BASE: i32 = 0;
pub const TAKEN: i32 = 1;
pub const TAKEN_RED: i32 = 2;
pub const TAKEN_BLUE: i32 = 3;
pub const DROPPED: i32 = 4;
/// Global team sounds.
pub const RED_CAPTURE: i32 = 0;
pub const BLUE_CAPTURE: i32 = 1;
pub const RED_RETURN: i32 = 2;
pub const BLUE_RETURN: i32 = 3;
pub const RED_TAKEN: i32 = 4;
pub const BLUE_TAKEN: i32 = 5;
pub const RED_OBELISK_ATTACKED: i32 = 6;
pub const BLUE_OBELISK_ATTACKED: i32 = 7;
pub const RED_SCORED: i32 = 8;
pub const BLUE_SCORED: i32 = 9;
pub const RED_TOOK_LEAD: i32 = 10;
pub const BLUE_TOOK_LEAD: i32 = 11;
pub const TIED: i32 = 12;
pub const KAMIKAZE: i32 = 13;
/// Team identifiers (from q3_definitions).
pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
pub const TEAM_SPECTATOR: i32 = 3;

/// Other team: red <-> blue, anything else unchanged.
pub fn other_team(team: i32) -> i32 {
    if team == TEAM_RED {
        TEAM_BLUE
    } else if team == TEAM_BLUE {
        TEAM_RED
    } else {
        team
    }
}

/// Team display name.
pub fn team_name(team: i32) -> &'static str {
    if team == TEAM_RED {
        "RED"
    } else if team == TEAM_BLUE {
        "BLUE"
    } else if team == TEAM_SPECTATOR {
        "SPECTATOR"
    } else {
        "FREE"
    }
}

/// Other team name.
pub fn other_team_name(team: i32) -> &'static str {
    team_name(other_team(team))
}

/// Same-team check at team gametypes (GT_TEAM and up).
pub const GT_TEAM: i32 = 3;
pub fn on_same_team(game_type: i32, connected: bool, first_team: i32, second_team: i32) -> bool {
    connected && game_type >= GT_TEAM && first_team == second_team
}

#[cfg(test)]
mod q3_team_tests {
    use super::*;

    #[test]
    fn flags_and_sounds() {
        assert_eq!(AT_BASE, 0);
        assert_eq!(TAKEN, 1);
        assert_eq!(TAKEN_RED, 2);
        assert_eq!(TAKEN_BLUE, 3);
        assert_eq!(DROPPED, 4);
        assert_eq!(RED_CAPTURE, 0);
        assert_eq!(BLUE_CAPTURE, 1);
        assert_eq!(TIED, 12);
        assert_eq!(KAMIKAZE, 13);
    }

    #[test]
    fn teams() {
        assert_eq!(other_team(1), 2);
        assert_eq!(other_team(2), 1);
        assert_eq!(other_team(0), 0);
        assert_eq!(other_team(3), 3);
        assert_eq!(team_name(1), "RED");
        assert_eq!(team_name(2), "BLUE");
        assert_eq!(team_name(3), "SPECTATOR");
        assert_eq!(team_name(0), "FREE");
        assert_eq!(other_team_name(1), "BLUE");
        assert_eq!(other_team_name(0), "FREE");
        assert!(on_same_team(3, true, 1, 1));
        assert!(!on_same_team(3, true, 1, 2));
        assert!(!on_same_team(0, true, 1, 1));
        assert!(!on_same_team(3, false, 1, 1));
        assert_eq!(GT_TEAM, 3);
    }
}
