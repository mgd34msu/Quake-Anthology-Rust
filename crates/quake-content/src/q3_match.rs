// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 match kernels. Pure core of
//! `src/content/q3/team-arena/match.ts`: vote state, rank sorting (bg_lib
//! qsort), exit-rule gates, warmup/tournament checks, intermission delays.

pub const GT_FFA: i32 = 0;
pub const GT_TOURNAMENT: i32 = 1;
pub const GT_SINGLE_PLAYER: i32 = 2;
pub const GT_TEAM: i32 = 3;
pub const GT_CTF: i32 = 4;

pub const TEAM_FREE: i32 = 0;
pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
pub const TEAM_SPECTATOR: i32 = 3;

/// Rank tie bit set on shared ranks.
pub const RANK_TIE: i32 = 0x4000;
/// Intermission exit grace / ready window (ms).
pub const INTERMISSION_GRACE: i32 = 5000;
pub const READY_WINDOW: i32 = 10000;
/// Intermission queue delays (ms).
pub const QUEUE_DELAY_SP: i32 = 5000;
pub const QUEUE_DELAY: i32 = 1000;
/// Vote timeout / execute delay (ms).
pub const VOTE_TIMEOUT: i32 = 30000;
pub const VOTE_EXECUTE_DELAY: i32 = 3000;
/// Warmup restart bumps the timer by this much (ms).
pub const WARMUP_RESTART_BUMP: i32 = 10000;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Vote timing result.
pub fn vote_outcome(elapsed_ms: i32, yes: i32, no: i32, num_voting: i32) -> u8 {
    // 0 = pending, 1 = passed, 2 = failed
    if elapsed_ms >= VOTE_TIMEOUT {
        2
    } else if yes > num_voting / 2 {
        1
    } else if no >= num_voting / 2 {
        2
    } else {
        0
    }
}

/// Whether the intermission queue should fire (single-player uses 5s).
pub fn intermission_due(elapsed_ms: i32, single_player: bool) -> bool {
    elapsed_ms
        >= if single_player {
            QUEUE_DELAY_SP
        } else {
            QUEUE_DELAY
        }
}

/// Score tie check at its gates: needs 2 playing clients, then team scores
/// at team gametypes or top-2 ranks otherwise.
pub fn score_is_tied(
    num_playing: i32,
    game_type: i32,
    red_score: i32,
    blue_score: i32,
    first: i32,
    second: i32,
) -> bool {
    if num_playing < 2 {
        return false;
    }
    if game_type >= GT_TEAM {
        red_score == blue_score
    } else {
        first == second
    }
}

pub struct ExitGates {
    pub time_limit: i32,
    pub frag_limit: i32,
    pub capture_limit: i32,
    pub game_type: i32,
}

/// Which exit rule fired: 0 none, 1 timelimit, 2 fraglimit team, 3
/// fraglimit solo, 4 capturelimit.
pub fn exit_rule(
    gates: &ExitGates,
    elapsed_ms: i32,
    warmup_active: bool,
    red_score: i32,
    blue_score: i32,
    verifying_score: i32,
    num_playing: i32,
) -> u8 {
    if gates.time_limit != 0 && !warmup_active && elapsed_ms >= gates.time_limit.wrapping_mul(60000)
    {
        return 1;
    }
    if num_playing < 2 {
        return 0;
    }
    if gates.game_type < GT_CTF && gates.frag_limit != 0 {
        if red_score >= gates.frag_limit || blue_score >= gates.frag_limit {
            return 2;
        }
        if verifying_score >= gates.frag_limit {
            return 3;
        }
    }
    if gates.game_type >= GT_CTF
        && gates.capture_limit != 0
        && (red_score >= gates.capture_limit || blue_score >= gates.capture_limit)
    {
        return 4;
    }
    0
}

/// Rank assignment for the sorted client list: rank + tie bits (returned
/// per prefix index, matching the source loop order).
pub fn ffa_ranks(sorted_scores: &[i32], num_playing: i32, single_player_solo: bool) -> Vec<i32> {
    let mut ranks = vec![0i32; sorted_scores.len()];
    let mut rank = -1i32;
    let mut score = 0i32;
    for index in 0..num_playing.max(0).min(sorted_scores.len() as i32) {
        let new_score = sorted_scores[index as usize];
        if index == 0 || new_score != score {
            rank = index;
            ranks[index as usize] = rank;
        } else {
            ranks[(index - 1) as usize] = rank | RANK_TIE;
            ranks[index as usize] = rank | RANK_TIE;
        }
        score = new_score;
        if single_player_solo && num_playing == 1 {
            ranks[index as usize] = rank | RANK_TIE;
        }
    }
    ranks
}

/// bg_lib.c qsort port: sorts `values[..count]` with `cmp(a, b)`.
pub fn sort_rank_prefix(values: &mut [i32], count: usize, cmp: &dyn Fn(i32, i32) -> i32) {
    fn median(
        cmp: &dyn Fn(i32, i32) -> i32,
        values: &[i32],
        a: usize,
        b: usize,
        c: usize,
    ) -> usize {
        let at = |i: usize| values[i];
        let lt = |x: usize, y: usize| cmp(at(x), at(y)) < 0;
        let gt = |x: usize, y: usize| cmp(at(x), at(y)) > 0;
        if lt(a, b) {
            if lt(b, c) {
                b
            } else if lt(a, c) {
                c
            } else {
                a
            }
        } else if gt(b, c) {
            b
        } else if lt(a, c) {
            a
        } else {
            c
        }
    }
    fn insertion(cmp: &dyn Fn(i32, i32) -> i32, values: &mut [i32], start: usize, length: usize) {
        for mid in start + 1..start + length {
            let mut left = mid;
            while left > start && cmp(values[left - 1], values[left]) > 0 {
                values.swap(left, left - 1);
                left -= 1;
            }
        }
    }
    fn sort(
        cmp: &dyn Fn(i32, i32) -> i32,
        values: &mut [i32],
        mut start: usize,
        mut length: usize,
    ) {
        loop {
            if length < 7 {
                insertion(cmp, values, start, length);
                return;
            }
            let mut mid = start + length / 2;
            if length > 7 {
                let mut left = start;
                let mut end = start + length - 1;
                if length > 40 {
                    let distance = length / 8;
                    left = median(cmp, values, left, left + distance, left + 2 * distance);
                    mid = median(cmp, values, mid - distance, mid, mid + distance);
                    end = median(cmp, values, end - 2 * distance, end - distance, end);
                }
                mid = median(cmp, values, left, mid, end);
            }
            values.swap(start, mid);
            let mut a = start + 1;
            let mut b = a;
            let mut c = start + length - 1;
            let mut d = c;
            let mut swapped = false;
            loop {
                while b <= c {
                    let result = cmp(values[b], values[start]);
                    if result > 0 {
                        break;
                    }
                    if result == 0 {
                        swapped = true;
                        values.swap(a, b);
                        a += 1;
                    }
                    b += 1;
                }
                while b <= c {
                    let result = cmp(values[c], values[start]);
                    if result < 0 {
                        break;
                    }
                    if result == 0 {
                        swapped = true;
                        values.swap(c, d);
                        d = d.wrapping_sub(1);
                    }
                    c = c.wrapping_sub(1);
                }
                if b > c {
                    break;
                }
                values.swap(b, c);
                swapped = true;
                b += 1;
                c = c.wrapping_sub(1);
            }
            if !swapped {
                insertion(cmp, values, start, length);
                return;
            }
            let end = start + length;
            let mut range = (a - start).min(b - a);
            for index in 0..range {
                values.swap(start + index, b - range + index);
            }
            range = (d.wrapping_sub(c)).min(end.wrapping_sub(d).wrapping_sub(1));
            for index in 0..range {
                values.swap(b + index, end - range + index);
            }
            if b - a > 1 {
                sort(cmp, values, start, b - a);
            }
            range = d.wrapping_sub(c);
            if range <= 1 {
                return;
            }
            start = end - range;
            length = range;
        }
    }
    if count > 0 {
        sort(cmp, values, 0, count);
    }
}

#[cfg(test)]
mod q3_match_tests {
    use super::*;

    #[test]
    fn votes_and_intermission() {
        assert_eq!(VOTE_TIMEOUT, 30000);
        assert_eq!(vote_outcome(30000, 0, 0, 4), 2);
        assert_eq!(vote_outcome(0, 3, 1, 4), 1);
        assert_eq!(vote_outcome(0, 1, 2, 4), 2);
        assert_eq!(vote_outcome(0, 1, 1, 4), 0);
        assert!(intermission_due(5000, true));
        assert!(!intermission_due(4999, true));
        assert!(intermission_due(1000, false));
        assert!(!intermission_due(999, false));
        assert_eq!(INTERMISSION_GRACE, 5000);
        assert_eq!(READY_WINDOW, 10000);
        assert_eq!(WARMUP_RESTART_BUMP, 10000);
    }

    #[test]
    fn exit_rules() {
        let gates = ExitGates {
            time_limit: 10,
            frag_limit: 5,
            capture_limit: 8,
            game_type: GT_TEAM,
        };
        assert_eq!(exit_rule(&gates, 600_000, false, 0, 0, 0, 4), 1);
        assert_eq!(exit_rule(&gates, 600_000, true, 0, 0, 0, 4), 0);
        assert_eq!(exit_rule(&gates, 0, false, 5, 0, 0, 4), 2);
        assert_eq!(exit_rule(&gates, 0, false, 0, 0, 5, 4), 3);
        assert!(!score_is_tied(1, GT_TEAM, 0, 0, 0, 0));
        assert!(score_is_tied(2, GT_TEAM, 3, 3, 0, 0));
        assert!(score_is_tied(2, GT_FFA, 0, 0, 9, 9));
        assert!(!score_is_tied(2, GT_FFA, 0, 0, 9, 8));
        let ctf = ExitGates {
            time_limit: 0,
            frag_limit: 5,
            capture_limit: 8,
            game_type: GT_CTF,
        };
        assert_eq!(exit_rule(&ctf, 0, false, 8, 0, 0, 4), 4);
        assert_eq!(exit_rule(&ctf, 0, false, 0, 0, 9, 4), 0);
    }

    #[test]
    fn ranks_and_sort() {
        assert_eq!(ffa_ranks(&[10, 10, 5], 3, false), vec![0x4000, 0x4000, 2]);
        assert_eq!(ffa_ranks(&[7], 1, true), vec![0x4000]);
        let mut values = vec![5, 3, 8, 1, 9, 2, 7, 4, 6, 0];
        sort_rank_prefix(&mut values, 10, &|a, b| a - b);
        assert_eq!(values, vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        let mut values = vec![2, 1, 2, 1, 2, 1, 2, 1, 3, 3, 3];
        sort_rank_prefix(&mut values, 11, &|a, b| a - b);
        assert_eq!(values, vec![1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3]);
        assert_eq!(GT_TOURNAMENT, 1);
        assert_eq!(GT_SINGLE_PLAYER, 2);
        assert_eq!(GT_CTF, 4);
        assert_eq!(TEAM_SPECTATOR, 3);
        assert_eq!(RANK_TIE, 0x4000);
    }
}
