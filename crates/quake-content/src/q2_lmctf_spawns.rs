// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 LMCTF spawn + presentation kernels. Pure core of
//! `src/content/q2/multiplayer/lmctf/spawns.ts` and `presentation.ts`.

/// Scoreboard rows per team.
pub const SCOREBOARD_ROWS: usize = 21;
/// Scoreboard layout cap.
pub const LAYOUT_CAP: usize = 1024;
/// Scoreboard ping cap.
pub const PING_CAP: i32 = 999;
/// Scoreboard row height.
pub const ROW_HEIGHT: i32 = 8;
/// Scoreboard first row y.
pub const ROW_Y_BASE: i32 = 48;
/// Spawn z offset.
pub const SPAWN_Z: f64 = 9.0;
/// Voting menu suppression flag.
pub const NO_VOTE_MENU: i32 = 32768;

/// Team spawn farthest-range scan: first maximum wins.
pub fn farthest_index(ranges: &[f64]) -> Option<usize> {
    let mut best: Option<usize> = None;
    let mut distance = 0.0;
    for (index, current) in ranges.iter().enumerate() {
        if *current > distance {
            best = Some(index);
            distance = *current;
        }
    }
    best
}

/// Team spawn fallback: first spot.
pub fn team_spawn_index(best: Option<usize>, count: usize) -> Option<usize> {
    if best.is_some() {
        best
    } else if count > 0 {
        Some(0)
    } else {
        None
    }
}

/// Deathmatch-vs-team pick: the larger player range wins.
pub fn better_spot(deathmatch_range: f64, team_range: f64) -> bool {
    deathmatch_range > team_range
}

/// `selectLmctfSpawn` outcome route (host resolves the entity at each step).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LmctfSpawnRoute {
    TeamSpawn,
    DeathmatchSpawn,
    FlagRed,
    FlagBlue,
    FallbackSpawn,
}

/// `lmctfTeamSpawn`: farthest-range team spot, else first spot.
pub fn lmctf_team_spawn(ranges: &[f64], count: usize) -> Option<usize> {
    team_spawn_index(farthest_index(ranges), count)
}

/// `selectLmctfSpawn` full fallback chain (pure routing): spawnState 0
/// tries the team spawn first, then deathmatch-vs-team, then flag spots,
/// then the generic spawn fallback.
pub fn select_lmctf_spawn(
    spawn_state: i32,
    team_spawn: Option<usize>,
    has_deathmatch: bool,
    deathmatch_range: f64,
    team_range: f64,
    has_flag_red: bool,
    has_flag_blue: bool,
) -> LmctfSpawnRoute {
    if spawn_state == 0 && team_spawn.is_some() {
        return LmctfSpawnRoute::TeamSpawn;
    }
    if has_deathmatch {
        return match team_spawn {
            None => LmctfSpawnRoute::DeathmatchSpawn,
            Some(_) => {
                if better_spot(deathmatch_range, team_range) {
                    LmctfSpawnRoute::DeathmatchSpawn
                } else {
                    LmctfSpawnRoute::TeamSpawn
                }
            }
        };
    }
    if has_flag_red {
        return LmctfSpawnRoute::FlagRed;
    }
    if has_flag_blue {
        return LmctfSpawnRoute::FlagBlue;
    }
    LmctfSpawnRoute::FallbackSpawn
}

/// Scoreboard sort: score descending.
pub fn score_cmp(a: i32, b: i32) -> std::cmp::Ordering {
    b.cmp(&a)
}

/// Ping cap.
pub fn capped_ping(ping: i32) -> i32 {
    ping.min(PING_CAP)
}

/// Layout append guard.
pub fn layout_fits(current: usize, entry_len: usize) -> bool {
    current + entry_len <= LAYOUT_CAP
}

/// Voting menu entry visibility.
pub fn vote_menu(ctf_flags: i32) -> bool {
    (ctf_flags & NO_VOTE_MENU) == 0
}

/// Spawn z offset applied.
pub fn spawn_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + SPAWN_Z]
}
