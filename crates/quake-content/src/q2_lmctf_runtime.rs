// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 LMCTF runtime kernels. Pure core of
//! `src/content/q2/multiplayer/lmctf/runtime.ts`: team balancing and
//! switch gating.

/// Team-switch block flag.
pub const NO_TEAM_SWITCH: i32 = 8;
/// Anonymous-team flag.
pub const ANON_TEAMS: i32 = 128;
/// Team-change damage.
pub const TEAM_CHANGE_DAMAGE: i32 = 100000;
/// Team-change means.
pub const TEAM_CHANGE_MEANS: i32 = 23;
/// Team-change flags.
pub const TEAM_CHANGE_FLAGS: i32 = 32;
/// Team-change score.
pub const TEAM_CHANGE_SCORE: i32 = 1;

/// Balanced team choice: fewer players wins, ties go to the lower
/// score; a dead tie goes to red.
pub fn balanced_team(red: i32, blue: i32, red_score: i32, blue_score: i32) -> i32 {
    if red < blue {
        1
    } else if blue < red || red_score > blue_score {
        2
    } else {
        1
    }
}

/// Team-switch lock: locked or the no-switch flag.
pub fn switch_locked(locked: bool, ctf_flags: i32) -> bool {
    locked || (ctf_flags & NO_TEAM_SWITCH) != 0
}

/// Combat team visibility: anonymous hides the team.
pub fn team_visible(ctf_flags: i32) -> bool {
    (ctf_flags & ANON_TEAMS) == 0
}

/// Combat team name for a team.
pub fn team_combat_name(team: i32) -> &'static str {
    if team == 1 {
        "RED"
    } else {
        "BLUE"
    }
}

/// Team-change stat: deaths -1.
pub const TEAM_CHANGE_DEATHS: i32 = -1;

#[cfg(test)]
mod q2_lmctf_runtime_tests {
    use super::*;

    #[test]
    fn balancing() {
        assert_eq!(balanced_team(1, 3, 100, 0), 1);
        assert_eq!(balanced_team(3, 1, 0, 100), 2);
        assert_eq!(balanced_team(2, 2, 50, 30), 2);
        assert_eq!(balanced_team(2, 2, 30, 50), 1);
        assert_eq!(balanced_team(2, 2, 40, 40), 1);
        assert_eq!(balanced_team(0, 0, 0, 0), 1);
    }

    #[test]
    fn gating() {
        assert!(switch_locked(true, 0));
        assert!(switch_locked(false, NO_TEAM_SWITCH));
        assert!(!switch_locked(false, 0));
        assert!(team_visible(0));
        assert!(!team_visible(ANON_TEAMS));
        assert_eq!(team_combat_name(1), "RED");
        assert_eq!(team_combat_name(2), "BLUE");
        assert_eq!(TEAM_CHANGE_DAMAGE, 100000);
        assert_eq!(TEAM_CHANGE_MEANS, 23);
        assert_eq!(TEAM_CHANGE_FLAGS, 32);
        assert_eq!(TEAM_CHANGE_SCORE, 1);
        assert_eq!(TEAM_CHANGE_DEATHS, -1);
    }
}
