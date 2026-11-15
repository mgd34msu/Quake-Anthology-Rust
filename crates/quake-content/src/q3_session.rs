// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 session kernels. Pure core of
//! `src/content/q3/team-arena/session.ts` (g_session.c + TeamCount/PickTeam):
//! team picking, session cvar buffer layout, and client init rules.

pub const MAX_STRING_CHARS: usize = 1024;
pub const TEAM_FREE: i32 = 0;
pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
pub const TEAM_SPECTATOR: i32 = 3;
pub const GT_FFA: i32 = 0;
pub const GT_TOURNAMENT: i32 = 1;
pub const GT_SINGLE_PLAYER: i32 = 2;
pub const GT_TEAM: i32 = 3;

/// Pick the smaller team; ties break towards the team trailing in score,
/// defaulting to blue.
pub fn pick_team(red_count: i32, blue_count: i32, red_score: i32, blue_score: i32) -> i32 {
    if blue_count > red_count {
        TEAM_RED
    } else if red_count > blue_count {
        TEAM_BLUE
    } else if blue_score > red_score {
        TEAM_RED
    } else {
        TEAM_BLUE
    }
}

/// Session cvar buffer: cut at the first NUL and cap at 1023 chars.
pub fn cvar_buffer(value: &str) -> String {
    let nul = value.find('\0').unwrap_or(value.len());
    value[..nul].chars().take(MAX_STRING_CHARS - 1).collect()
}

/// Whether a session buffer holds only byte characters (<= 255).
pub fn cvar_is_bytes(value: &str) -> bool {
    value.chars().all(|c| (c as u32) <= 255)
}

/// Signed byte at an offset (bytes >= 128 wrap negative).
pub fn signed_byte(buffer: &[u8], offset: usize) -> i32 {
    let byte = buffer[offset] as i32;
    if byte < 128 {
        byte
    } else {
        byte - 256
    }
}

/// Session write value: seven space-separated ints.
pub fn session_value(
    team: i32,
    spectator_time: i32,
    spectator_state: i32,
    spectator_client: i32,
    wins: i32,
    losses: i32,
    team_leader: i32,
) -> String {
    format!(
        "{} {} {} {} {} {} {}",
        team, spectator_time, spectator_state, spectator_client, wins, losses, team_leader
    )
}

/// Tournament init team: spectator once two non-spectators exist.
pub fn tournament_team(num_non_spectators: i32) -> i32 {
    if num_non_spectators >= 2 {
        TEAM_SPECTATOR
    } else {
        TEAM_FREE
    }
}

/// Deathmatch init team: spectator once the client cap is reached.
pub fn ffa_team(num_non_spectators: i32, max_game_clients: i32) -> i32 {
    if max_game_clients > 0 && num_non_spectators >= max_game_clients {
        TEAM_SPECTATOR
    } else {
        TEAM_FREE
    }
}

/// Userinfo team value starting with 's' means spectator.
pub fn userinfo_is_spectator(team_value: &str) -> bool {
    team_value.starts_with('s')
}

/// Initial session team without a pick (server paths needing a decision).
/// Returns `None` when the caller must run `pick_team` (team auto-join).
pub fn init_team_decision(
    game_type: i32,
    team_auto_join: bool,
    userinfo_team: &str,
    num_non_spectators: i32,
    max_game_clients: i32,
) -> Option<i32> {
    if game_type >= GT_TEAM {
        if team_auto_join {
            return None;
        }
        return Some(TEAM_SPECTATOR);
    }
    if userinfo_is_spectator(userinfo_team) {
        return Some(TEAM_SPECTATOR);
    }
    if game_type == GT_TOURNAMENT {
        return Some(tournament_team(num_non_spectators));
    }
    Some(ffa_team(num_non_spectators, max_game_clients))
}

/// Whether the session cvar gametype changed (clears session data).
pub fn gametype_changed(previous: i32, current: i32) -> bool {
    previous != current
}

#[cfg(test)]
mod q3_session_tests {
    use super::*;

    #[test]
    fn picking() {
        assert_eq!(pick_team(3, 1, 0, 0), TEAM_BLUE);
        assert_eq!(pick_team(1, 3, 0, 0), TEAM_RED);
        assert_eq!(pick_team(2, 2, 5, 9), TEAM_RED);
        assert_eq!(pick_team(2, 2, 9, 5), TEAM_BLUE);
        assert_eq!(pick_team(2, 2, 5, 5), TEAM_BLUE);
    }

    #[test]
    fn buffers() {
        assert_eq!(cvar_buffer("abc\0def"), "abc");
        assert_eq!(cvar_buffer("abc"), "abc");
        assert_eq!(cvar_buffer(&"x".repeat(2000)).len(), 1023);
        assert!(cvar_is_bytes("plain ascii"));
        assert!(!cvar_is_bytes("Ā"));
        assert_eq!(signed_byte(&[127], 0), 127);
        assert_eq!(signed_byte(&[128], 0), -128);
        assert_eq!(signed_byte(&[255], 0), -1);
        assert_eq!(session_value(1, 100, 2, -1, 3, 4, 0), "1 100 2 -1 3 4 0");
    }

    #[test]
    fn init_teams() {
        assert_eq!(tournament_team(0), TEAM_FREE);
        assert_eq!(tournament_team(2), TEAM_SPECTATOR);
        assert_eq!(ffa_team(5, 0), TEAM_FREE);
        assert_eq!(ffa_team(5, 5), TEAM_SPECTATOR);
        assert_eq!(ffa_team(4, 5), TEAM_FREE);
        assert!(userinfo_is_spectator("s"));
        assert!(userinfo_is_spectator("spectator"));
        assert!(!userinfo_is_spectator("b"));
        assert_eq!(GT_TEAM, 3);
        assert_eq!(GT_TOURNAMENT, 1);
        assert_eq!(init_team_decision(GT_TEAM, true, "r", 0, 0), None);
        assert_eq!(init_team_decision(GT_TEAM, false, "r", 0, 0), Some(TEAM_SPECTATOR));
        assert_eq!(init_team_decision(GT_FFA, false, "spectator", 0, 0), Some(TEAM_SPECTATOR));
        assert_eq!(init_team_decision(GT_TOURNAMENT, false, "b", 0, 0), Some(TEAM_FREE));
        assert_eq!(init_team_decision(GT_TOURNAMENT, false, "b", 2, 0), Some(TEAM_SPECTATOR));
        assert_eq!(init_team_decision(GT_SINGLE_PLAYER, false, "b", 5, 5), Some(TEAM_SPECTATOR));
        assert!(!gametype_changed(3, 3));
        assert!(gametype_changed(0, 3));
    }
}
