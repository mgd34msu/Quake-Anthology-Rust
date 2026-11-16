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

// --- Live layer: MatchRuntime vote/rank/intermission state machines ---
// Port of `MatchRuntime`, `VoteState`, `TeamVoteState`, `MatchState` and
// `calculateRanks`/`checkExitRules` in `src/content/q3/team-arena/match.ts`.
// Renderer/world writes (configstrings, console commands) stay behind `MatchHost`.

/// Vote snapshot (global vote).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VoteState {
    pub time: i32,
    pub yes: i32,
    pub no: i32,
    pub text: String,
    pub display_text: String,
    pub execute_time: i32,
}

impl VoteState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn outcome(&self, elapsed_ms: i32, num_voting: i32) -> u8 {
        vote_outcome(elapsed_ms, self.yes, self.no, num_voting)
    }

    pub fn is_active(&self) -> bool {
        self.time != 0 || !self.text.is_empty()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// One team-vote slice.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TeamVoteState {
    pub time: i32,
    pub yes: i32,
    pub no: i32,
    pub text: String,
}

impl TeamVoteState {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn outcome(&self, elapsed_ms: i32, num_voting: i32) -> u8 {
        vote_outcome(elapsed_ms, self.yes, self.no, num_voting)
    }
}

/// Aggregate level state mirrored from `MatchState`.
#[derive(Clone, Debug)]
pub struct MatchState {
    pub time: i32,
    pub start_time: i32,
    pub warmup_time: i32,
    pub warmup_mod_count: i32,
    pub restarted: bool,
    pub num_connected: i32,
    pub num_non_spectators: i32,
    pub num_playing: i32,
    pub num_voting: i32,
    pub num_team_voting: [i32; 2],
    pub sorted_clients: Vec<i32>,
    pub follow1: i32,
    pub follow2: i32,
    pub intermission_time: i32,
    pub intermission_queued: i32,
    pub ready_to_exit: bool,
    pub exit_time: i32,
    pub vote: VoteState,
    pub team_votes: [TeamVoteState; 2],
    pub password_mod_count: i32,
}

impl Default for MatchState {
    fn default() -> Self {
        Self {
            time: 0,
            start_time: 0,
            warmup_time: 0,
            warmup_mod_count: 0,
            restarted: false,
            num_connected: 0,
            num_non_spectators: 0,
            num_playing: 0,
            num_voting: 0,
            num_team_voting: [0, 0],
            sorted_clients: vec![0; 64],
            follow1: -1,
            follow2: -1,
            intermission_time: 0,
            intermission_queued: 0,
            ready_to_exit: false,
            exit_time: 0,
            vote: VoteState::new(),
            team_votes: [TeamVoteState::new(), TeamVoteState::new()],
            password_mod_count: -1,
        }
    }
}

/// Team sizes for rank calculation.
#[derive(Clone, Copy, Debug)]
pub struct RankInput {
    pub client_num: i32,
    pub team: i32,
    pub score: i32,
    pub spectator_time: i32,
    pub spectator_client: i32,
    pub spectator_state: i32,
    pub connected: i32, // 0 disconnected, 1 connecting, 2 connected
}

impl MatchState {
    /// `calculateRanks` pure core: counts, follow slots, sorted order.
    /// `ranks` output per sorted index (tie-bit included).
    pub fn calculate_counts(&mut self, clients: &[RankInput], game_type: i32, red_score: i32, blue_score: i32) -> Vec<i32> {
        self.follow1 = -1;
        self.follow2 = -1;
        self.num_connected = 0;
        self.num_non_spectators = 0;
        self.num_playing = 0;
        self.num_voting = 0;
        self.num_team_voting = [0, 0];
        let mut order: Vec<i32> = Vec::new();
        for (idx, c) in clients.iter().enumerate() {
            if c.connected == 0 {
                continue;
            }
            order.push(c.client_num);
            self.sorted_clients[self.num_connected as usize] = c.client_num;
            self.num_connected += 1;
            if c.team == TEAM_SPECTATOR {
                continue;
            }
            self.num_non_spectators += 1;
            if c.connected != 2 {
                continue;
            }
            self.num_playing += 1;
            // bot flag is external; assume non-bot for count unless caller models it via separate input
            self.num_voting += 1;
            if c.team == TEAM_RED {
                self.num_team_voting[0] += 1;
            } else if c.team == TEAM_BLUE {
                self.num_team_voting[1] += 1;
            }
            if self.follow1 == -1 {
                self.follow1 = c.client_num;
            } else if self.follow2 == -1 {
                self.follow2 = c.client_num;
            }
            let _ = idx;
        }
        // sort by score desc, spectator_time asc, etc. — mirrors `sortRankPrefix` ordering.
        // We provide a stable sort for the pure layer; host provides the exact comparator.
        order.sort_by(|&a, &b| {
            let ca = clients.iter().find(|c| c.client_num == a).unwrap();
            let cb = clients.iter().find(|c| c.client_num == b).unwrap();
            // spectators sink
            let a_spec = ca.team == TEAM_SPECTATOR;
            let b_spec = cb.team == TEAM_SPECTATOR;
            if a_spec && b_spec {
                return ca.spectator_time.cmp(&cb.spectator_time);
            }
            if a_spec {
                return std::cmp::Ordering::Greater;
            }
            if b_spec {
                return std::cmp::Ordering::Less;
            }
            cb.score.cmp(&ca.score)
        });
        for (i, &client) in order.iter().enumerate() {
            if i < self.sorted_clients.len() {
                self.sorted_clients[i] = client;
            }
        }
        // rank assignment (FFA tie bits)
        let mut ranks = vec![0i32; order.len()];
        if game_type >= GT_TEAM {
            let tie = red_score == blue_score;
            for (i, _) in order.iter().enumerate() {
                ranks[i] = if tie { 2 } else if red_score > blue_score { 0 } else { 1 };
            }
        } else {
            let scores: Vec<i32> = order
                .iter()
                .map(|&n| clients.iter().find(|c| c.client_num == n).unwrap().score)
                .collect();
            ranks = ffa_ranks(&scores, self.num_playing, game_type == GT_SINGLE_PLAYER && self.num_playing == 1);
        }
        ranks
    }

    /// Whether intermission queue should fire now.
    pub fn should_queue_intermission(&self, single_player: bool) -> bool {
        intermission_due(self.time.wrapping_sub(self.intermission_time), single_player)
    }

    /// Check exit rules (pure gate).
    pub fn check_exit(&self, gates: &ExitGates, warmup_active: bool, red: i32, blue: i32, verify: i32, num_playing: i32, elapsed: i32) -> u8 {
        exit_rule(gates, elapsed, warmup_active, red, blue, verify, num_playing)
    }
}

/// Host seam for match runtime (configstrings, console, spawn selection).
pub trait MatchHost {
    fn game_type(&self) -> i32;
    fn team_scores(&self) -> [i32; 2];
    fn set_configstring(&mut self, index: i32, value: String);
    fn append_console(&mut self, text: String);
    fn is_single_player(&self) -> bool;
}

/// Tournament player rotation candidate (pure selector).
pub fn select_tournament_candidate(clients: &[RankInput]) -> Option<i32> {
    let mut best: Option<(i32, i32)> = None; // (spectator_time, client_num)
    for c in clients {
        if c.connected != 2 || c.team != TEAM_SPECTATOR || c.spectator_state == 1 /* SCOREBOARD */ || c.spectator_client < 0 {
            continue;
        }
        match best {
            None => best = Some((c.spectator_time, c.client_num)),
            Some((t, _)) if c.spectator_time < t => best = Some((c.spectator_time, c.client_num)),
            _ => {}
        }
    }
    best.map(|(_, n)| n)
}

// ---------------------------------------------------------------------------
// Live layer: MatchRuntime tournament host orchestration.
// Ports `src/content/q3/team-arena/match.ts` (`MatchRuntime`) tournament
// orchestration: `addTournamentPlayer` / `removeTournament*` /
// `adjustTournamentScores` / `checkTournament` / `checkIntermissionExit` /
// `checkExitRules` wiring over `MatchState` + `MatchHost`. Renderer/world
// writes stay host-bound.
// ---------------------------------------------------------------------------

/// Tournament host over `MatchState` (see `MatchHost` for scalars).
/// Keeps the module-state copy (`passwordModificationCount`) that the TS
/// `MatchModuleState` owns.
#[derive(Clone, Debug)]
pub struct MatchRuntime {
    pub state: MatchState,
    pub module_password_count: i32,
}

impl MatchRuntime {
    pub fn new(state: MatchState) -> Self {
        Self { state, module_password_count: -1 }
    }

    /// `addTournamentPlayer`: promote the best spectator when under 2 playing.
    pub fn tournament_candidate(&self, clients: &[RankInput]) -> Option<i32> {
        if self.state.num_playing >= 2 || self.state.intermission_time != 0 {
            return None;
        }
        select_tournament_candidate(clients)
    }

    /// Apply the tournament promotion: clear warmup and report the client.
    pub fn add_tournament_player(&mut self, clients: &[RankInput]) -> Option<i32> {
        if self.state.num_playing >= 2 || self.state.intermission_time != 0 {
            return None;
        }
        let selected = select_tournament_candidate(clients)?;
        self.state.warmup_time = -1;
        Some(selected)
    }

    /// `removeTournamentPlayer(rank)`: spectate the ranked client when playing == 2.
    pub fn remove_tournament_player(&self, rank: usize) -> Option<i32> {
        if self.state.num_playing != 2 {
            return None;
        }
        match self.state.sorted_clients.get(rank) {
            Some(&n) => Some(n),
            None => None,
        }
    }

    pub fn remove_tournament_loser(&self) -> Option<i32> {
        self.remove_tournament_player(1)
    }

    pub fn remove_tournament_winner(&self) -> Option<i32> {
        self.remove_tournament_player(0)
    }

    /// `adjustTournamentScores`: wins/losses for sorted 0/1 when connected.
    pub fn adjust_tournament_scores(&mut self, connected0: bool, connected1: bool) -> (i32, i32) {
        let mut wins = 0;
        let mut losses = 0;
        if connected0 {
            wins = 1;
        }
        if connected1 {
            losses = 1;
        }
        (wins, losses)
    }

    /// `checkTournament` warmup gate (pure decision).
    /// Returns: 0 continue, 1 wait-for-players, 2 restarted, 3 proceed.
    pub fn check_tournament(
        &self,
        game_type: i32,
        warmup_seconds: i32,
        warmup_mod_count: i32,
        team_red_count: i32,
        team_blue_count: i32,
    ) -> u8 {
        if self.state.num_playing == 0 {
            return 0;
        }
        if game_type == GT_TOURNAMENT {
            if self.state.num_playing < 2 {
                return 1;
            }
            if self.state.num_playing != 2 {
                return 1;
            }
            if self.state.warmup_time == 0 {
                return 3;
            }
        } else {
            if game_type == GT_SINGLE_PLAYER || self.state.warmup_time == 0 {
                return 3;
            }
            let not_enough = if game_type > GT_TEAM {
                team_red_count < 1 || team_blue_count < 1
            } else {
                self.state.num_playing < 2
            };
            if not_enough {
                return 1;
            }
        }
        if warmup_mod_count != self.state.warmup_mod_count {
            return 1; // caller resets warmup timer
        }
        if self.state.warmup_time < 0 {
            return 1; // caller sets warmupTime = time + (seconds-1)*1000
        }
        if self.state.time > self.state.warmup_time {
            return 2; // restart +10s
        }
        let _ = warmup_seconds;
        3
    }

    /// `checkIntermissionExit` pure gate: (should_exit, ready_flag, exit_time).
    pub fn check_intermission_exit(&self, ready: i32, not_ready: i32, game_type: i32) -> (bool, bool) {
        if game_type == GT_SINGLE_PLAYER {
            return (false, false);
        }
        if self.state.time < self.state.intermission_time.wrapping_add(INTERMISSION_GRACE) {
            return (false, false);
        }
        if ready == 0 {
            return (false, false);
        }
        if not_ready == 0 {
            return (true, true);
        }
        let ready_to_exit = self.state.ready_to_exit
            || self.state.time >= self.state.exit_time.wrapping_add(READY_WINDOW);
        (ready_to_exit, true)
    }

    /// `beginIntermission` descriptor: adjustment + timing + victory pads.
    pub fn begin_intermission_decision(&self, game_type: i32, missionpack_single: bool) -> (bool, bool) {
        let adjust = game_type == GT_TOURNAMENT;
        let pads = !missionpack_single && game_type == GT_SINGLE_PLAYER;
        (adjust, pads)
    }

    /// `exitLevel` descriptor: tournament restart vs normal nextmap.
    pub fn exit_level_decision(&self, game_type: i32, restarted: bool) -> &'static str {
        if game_type == GT_TOURNAMENT && !restarted {
            "restart"
        } else {
            "nextmap"
        }
    }

    /// Vote execution helper (`checkVote`): returns (print, execute_delay).
    pub fn vote_execution(&self, vote: &VoteState, elapsed: i32, num_voting: i32) -> (Option<&'static str>, Option<i32>) {
        if vote.execute_time != 0 && vote.execute_time < self.state.time {
            return (None, Some(0));
        }
        if vote.time == 0 {
            return (None, None);
        }
        if elapsed >= VOTE_TIMEOUT {
            return (Some("fail"), None);
        }
        if vote.yes > num_voting / 2 {
            return (Some("pass"), Some(VOTE_EXECUTE_DELAY));
        }
        if vote.no >= num_voting / 2 {
            return (Some("fail"), None);
        }
        (None, None)
    }

    /// Save codec (`captureSaveState`).
    pub fn capture_save_state(&self) -> i32 {
        self.module_password_count
    }

    /// Restore codec (`restoreSaveState`): any int32 round-trips.
    pub fn restore_save_state(&mut self, value: i32) {
        self.module_password_count = value;
    }
}

#[cfg(test)]
mod live_match_tests {
    use super::*;

    #[test]
    fn vote_state_machine() {
        let mut vote = VoteState::new();
        vote.yes = 3;
        vote.no = 1;
        assert_eq!(vote.outcome(0, 4), 1);
        vote.yes = 1;
        vote.no = 2;
        assert_eq!(vote.outcome(0, 4), 2);
        assert_eq!(vote.outcome(30000, 4), 2);
        vote.reset();
        assert!(!vote.is_active());
        let mut team = TeamVoteState::new();
        team.yes = 2;
        assert_eq!(team.outcome(0, 3), 1);
    }

    #[test]
    fn ranks_and_counts() {
        let mut state = MatchState::default();
        let clients = vec![
            RankInput { client_num: 0, team: 1, score: 10, spectator_time: 0, spectator_client: -1, spectator_state: 0, connected: 2 },
            RankInput { client_num: 1, team: 2, score: 10, spectator_time: 0, spectator_client: -1, spectator_state: 0, connected: 2 },
            RankInput { client_num: 2, team: 3, score: 0, spectator_time: 0, spectator_client: -1, spectator_state: 0, connected: 2 },
        ];
        let ranks = state.calculate_counts(&clients, GT_FFA, 0, 0);
        assert_eq!(state.num_connected, 3);
        assert_eq!(state.num_non_spectators, 2);
        assert_eq!(state.num_playing, 2);
        assert_eq!(ranks[0] & !RANK_TIE, 0);
        assert_eq!(ranks[1] & !RANK_TIE, 0);
        // team path: tied -> rank 2
        let mut state2 = MatchState::default();
        let ranks2 = state2.calculate_counts(&clients, GT_TEAM, 5, 5);
        assert_eq!(ranks2[0], 2);
        let ranks3 = state2.calculate_counts(&clients, GT_TEAM, 6, 5);
        assert_eq!(ranks3[0], 0);
    }

    #[test]
    fn tournament_and_exit() {
        let clients = vec![
            RankInput { client_num: 5, team: 3, score: 0, spectator_time: 100, spectator_client: 1, spectator_state: 0, connected: 2 },
            RankInput { client_num: 6, team: 3, score: 0, spectator_time: 50, spectator_client: 1, spectator_state: 0, connected: 2 },
        ];
        assert_eq!(select_tournament_candidate(&clients), Some(6));
        let state = MatchState::default();
        assert!(!state.should_queue_intermission(false));
        let gates = ExitGates { time_limit: 10, frag_limit: 5, capture_limit: 0, game_type: GT_FFA };
        assert_eq!(state.check_exit(&gates, false, 0, 0, 0, 4, 600_000), 1);
        assert_eq!(state.check_exit(&gates, true, 0, 0, 0, 4, 600_000), 0);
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
