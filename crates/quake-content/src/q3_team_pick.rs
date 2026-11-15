// SPDX-License-Identifier: GPL-2.0-or-later
//! Team Arena team counting and picking.
//! Pure core of `src/content/q3/team-arena/session.ts` (`teamCount`,
//! `pickTeam`).

pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
pub const TEAM_NUM_TEAMS: usize = 4;

/// Counts connected clients on `team`, skipping `ignore_client`.
pub fn team_count(
    session_teams: &[i32],
    disconnected: &[bool],
    max_clients: usize,
    ignore_client: usize,
    team: i32,
) -> usize {
    let mut count = 0;
    for index in 0..max_clients {
        if index == ignore_client {
            continue;
        }
        if disconnected.get(index).copied().unwrap_or(true) {
            continue;
        }
        if session_teams.get(index).copied().unwrap_or(i32::MIN) == team {
            count += 1;
        }
    }
    count
}

/// `pickTeam` core: fewer players wins, ties go to the lower score,
/// full ties go blue. Delegates to `q3_session::pick_team` to keep a
/// single decision surface (red first, like that module).
pub fn pick_team(
    red_count: usize,
    blue_count: usize,
    red_score: i32,
    blue_score: i32,
) -> i32 {
    crate::q3_session::pick_team(
        red_count as i32,
        blue_count as i32,
        red_score,
        blue_score,
    )
}

/// `pickTeam` over a client table plus team scores.
pub fn pick_team_from_world(
    session_teams: &[i32],
    disconnected: &[bool],
    max_clients: usize,
    ignore_client: usize,
    team_scores: &[i32],
) -> i32 {
    let blue_count = team_count(
        session_teams,
        disconnected,
        max_clients,
        ignore_client,
        TEAM_BLUE,
    );
    let red_count = team_count(
        session_teams,
        disconnected,
        max_clients,
        ignore_client,
        TEAM_RED,
    );
    let blue_score = team_scores.get(TEAM_BLUE as usize).copied().unwrap_or(0);
    let red_score = team_scores.get(TEAM_RED as usize).copied().unwrap_or(0);
    pick_team(red_count, blue_count, red_score, blue_score)
}

#[cfg(test)]
mod q3_team_pick_tests {
    use super::*;

    #[test]
    fn counting_skips_ignored_and_disconnected() {
        let teams = [TEAM_RED, TEAM_BLUE, TEAM_RED, 0];
        let disconnected = [false, false, true, false];
        assert_eq!(team_count(&teams, &disconnected, 4, 99, TEAM_RED), 1);
        assert_eq!(team_count(&teams, &disconnected, 4, 0, TEAM_RED), 0);
        assert_eq!(team_count(&teams, &disconnected, 4, 99, TEAM_BLUE), 1);
        assert_eq!(team_count(&teams, &disconnected, 2, 99, TEAM_RED), 1);
    }

    #[test]
    fn pick_prefers_smaller_team() {
        // (red, blue): red heavy picks blue, blue heavy picks red.
        assert_eq!(pick_team(3, 1, 0, 0), TEAM_BLUE);
        assert_eq!(pick_team(1, 3, 0, 0), TEAM_RED);
        // Score tiebreak mirrors q3_session::pick_team.
        assert_eq!(pick_team(2, 2, 9, 5), TEAM_BLUE);
        assert_eq!(pick_team(2, 2, 5, 9), TEAM_RED);
        assert_eq!(pick_team(2, 2, 5, 5), TEAM_BLUE);
    }

    #[test]
    fn from_world_uses_scores() {
        let teams = [TEAM_BLUE, TEAM_BLUE, TEAM_RED];
        let disconnected = [false, false, false];
        let scores = [0, 10, 5];
        // Blue has 2, red has 1: pick red regardless of scores.
        assert_eq!(
            pick_team_from_world(&teams, &disconnected, 3, 99, &scores),
            TEAM_RED
        );
        assert_eq!(TEAM_NUM_TEAMS, 4);
    }
}
