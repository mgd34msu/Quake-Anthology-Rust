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

#[cfg(test)]
mod q2_lmctf_spawns_tests {
    use super::*;

    #[test]
    fn scans() {
        assert_eq!(farthest_index(&[10.0, 30.0, 20.0]), Some(1));
        assert_eq!(farthest_index(&[0.0, 0.0]), None);
        assert_eq!(team_spawn_index(Some(2), 5), Some(2));
        assert_eq!(team_spawn_index(None, 5), Some(0));
        assert_eq!(team_spawn_index(None, 0), None);
        assert!(better_spot(100.0, 50.0));
        assert!(!better_spot(50.0, 100.0));
        assert_eq!(SPAWN_Z, 9.0);
        assert_eq!(spawn_origin([1.0, 2.0, 3.0]), [1.0, 2.0, 12.0]);
    }

    #[test]
    fn scoreboard() {
        assert_eq!(SCOREBOARD_ROWS, 21);
        assert_eq!(score_cmp(10, 5), std::cmp::Ordering::Less);
        assert_eq!(score_cmp(5, 10), std::cmp::Ordering::Greater);
        assert_eq!(capped_ping(5000), 999);
        assert!(layout_fits(500, 400));
        assert!(!layout_fits(900, 200));
        assert!(vote_menu(0));
        assert!(!vote_menu(NO_VOTE_MENU));
        assert_eq!(ROW_Y_BASE, 48);
    }
}
