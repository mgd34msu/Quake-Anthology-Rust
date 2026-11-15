// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 CTF match kernels. Pure core of
//! `src/content/q2/multiplayer/ctf/match.ts`: ghost codes, elections,
//! ready gating, capture limits, and admin settings.
//!
//! The live layer below (`Q2CtfMatch`) mirrors the `Q2CtfMatch` class;
//! player iteration, printing, inventory and end-level wiring stay with
//! the session, while ghost/election/ready/phase decisions are exact
//! pure functions over explicit inputs.

/// Ghost code base and range.
pub const GHOST_BASE: i32 = 10000;
pub const GHOST_SPAN: i32 = 90000;
/// Election duration.
pub const ELECTION_DURATION: f64 = 20.0;
/// Match respawn stagger.
pub const RESPAWN_STAGGER: i32 = 30;
pub const RESPAWN_DIVISOR: f64 = 10.0;
/// Match respawn base.
pub const RESPAWN_BASE: f64 = 1.0;
/// DM flags: weaponsStay 4, instantItems 16, quadDrop 16384.
pub const DM_WEAPONS_STAY: i32 = 4;
pub const DM_INSTANT_ITEMS: i32 = 16;
pub const DM_QUAD_DROP: i32 = 16384;

/// Ghost code from a random roll.
pub fn ghost_code(random: f64) -> i32 {
    GHOST_BASE + ((random * GHOST_SPAN as f64).floor() as i32)
}

/// Ghost code probe past collisions.
pub fn ghost_probe(code: i32) -> i32 {
    GHOST_BASE + ((code - 9999) % GHOST_SPAN)
}

/// Vote threshold: max(1, trunc(count * percentage / 100)).
pub fn election_needed(count: usize, percentage: i32) -> i32 {
    ((count as i64 * percentage as i64) / 100).max(1) as i32
}

/// Election deadline.
pub fn election_deadline(now: f64) -> f64 {
    now + ELECTION_DURATION
}

/// Election eligibility: no live election, percentage > 0, at least 2.
pub fn election_eligible(live: bool, percentage: i32, count: usize) -> bool {
    !live && percentage > 0 && count >= 2
}

/// All-ready gate: every participant ready and both teams present.
pub fn all_ready_gate(all_ready: bool, has_red: bool, has_blue: bool) -> bool {
    all_ready && has_red && has_blue
}

/// Readiness transition: ready locks during play; unready only pregame.
pub fn ready_transition(ready: bool, phase: &str, current: bool) -> Option<bool> {
    if ready && phase != "setup" {
        return None;
    }
    if !ready && phase != "setup" && phase != "pregame" {
        return None;
    }
    if current == ready {
        return None;
    }
    Some(ready)
}

/// Match respawn deadline.
pub fn match_respawn(now: f64, random: f64) -> f64 {
    now + RESPAWN_BASE + (random * RESPAWN_STAGGER as f64).floor() as i32 as f64 / RESPAWN_DIVISOR
}

/// Setup time: now + setup minutes in seconds.
pub fn setup_time(now: f64, setup_minutes: f64) -> f64 {
    now + setup_minutes * 60.0
}

/// Pregame time: now + start seconds.
pub fn pregame_time(now: f64, start_seconds: f64) -> f64 {
    now + start_seconds
}

/// Capture-limit check on the none phase.
pub fn capture_limit_hit(team1: i32, team2: i32, limit: i32) -> bool {
    limit > 0 && team1.max(team2) >= limit
}

/// Winner difference: captures first, then points.
pub fn win_difference(captures: i32, points: i32) -> i32 {
    if captures != 0 {
        captures
    } else {
        points
    }
}

/// Configure durations must be finite and positive.
pub fn valid_duration(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

/// Admin dmflags composition.
pub fn admin_flags(current: i32, weapons_stay: bool, instant_items: bool, quad_drop: bool) -> i32 {
    (current & !(DM_WEAPONS_STAY | DM_INSTANT_ITEMS | DM_QUAD_DROP))
        | (if weapons_stay { DM_WEAPONS_STAY } else { 0 })
        | (if instant_items { DM_INSTANT_ITEMS } else { 0 })
        | (if quad_drop { DM_QUAD_DROP } else { 0 })
}

/// Clock text mm:ss.
pub fn clock_text(remaining: i64) -> String {
    let minutes = remaining / 60;
    let seconds = remaining % 60;
    format!("{minutes:>02}:{seconds:>02}")
}

/// Setup status text.
pub fn setup_status(clock: &str, competition: i32, waiting: usize) -> String {
    if competition < 3 {
        format!("{clock} SETUP: {waiting} not ready")
    } else {
        format!("SETUP: {waiting} not ready")
    }
}

/// Boot target slot from a user string.
pub fn boot_slot(number: &str) -> Option<i32> {
    if number.chars().all(|c| c.is_ascii_digit()) && !number.is_empty() {
        number.parse::<i32>().ok().map(|value| value - 1)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Live layer (`Q2CtfMatch` class).
// ---------------------------------------------------------------------------

use crate::q2_ctf::{MatchPhase, Q2CtfElection, Q2CtfGhost, Q2CtfMatchState, Q2CtfRules};

/// `match` menu/status signals produced by the check-rules tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CheckRulesOutcome {
    /// Capture limit hit on the none phase (host re-ends the level).
    pub capture_limit: bool,
    /// Setup expired below competition 3: reset players.
    pub reset_players: bool,
    /// Pregame expired: start the match.
    pub started: bool,
    /// Game expired: end the match.
    pub ended: bool,
    /// Match-status text when `lastTime` changed.
    pub status: Option<String>,
}

/// Vote resolution signal (`vote` in `match.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoteAction {
    /// Vote recorded, election continues.
    Continue,
    /// Passed: start match setup.
    RunSetup,
    /// Passed: warp to the voted map.
    Warp,
    /// Passed: grant admin to the target.
    GrantAdmin,
}

/// `Q2CtfMatch` live struct. Player states live in the session `states`
/// map; this struct owns rules + match state and the phase decisions.
#[derive(Clone, Debug)]
pub struct Q2CtfMatch {
    pub rules: Q2CtfRules,
    pub state: Q2CtfMatchState,
}

impl Q2CtfMatch {
    pub fn new(rules: Q2CtfRules) -> Self {
        Q2CtfMatch {
            rules,
            state: Q2CtfMatchState::default(),
        }
    }

    /// `afterSpawn`: competition rules above 1 open the setup phase.
    pub fn after_spawn(&mut self, now: f64) {
        if self.rules.competition > 1 {
            self.state.phase = MatchPhase::Setup;
            self.state.match_time = setup_time(now, self.rules.setup_minutes as f64);
        }
    }

    /// `setup`: open setup, floor competition at 2, reset players.
    pub fn setup(&mut self, now: f64) -> bool {
        self.state.phase = MatchPhase::Setup;
        self.state.match_time = setup_time(now, self.rules.setup_minutes as f64);
        if self.rules.competition < 3 {
            self.rules.competition = 2;
        }
        true
    }

    /// `assignGhost`: allocate a unique ghost code for a teamed player.
    /// Returns the private score-rejoin message on success.
    pub fn assign_ghost(
        &mut self,
        team: i32,
        name: &str,
        actor: (i32, i32),
        random: f64,
        max_clients: usize,
        existing: Option<i32>,
    ) -> Option<String> {
        if team == 0 {
            return None;
        }
        if existing.is_some() {
            let code = existing.unwrap();
            self.state.ghosts.retain(|ghost| ghost.code != code);
        }
        if self.state.ghosts.len() >= max_clients {
            return None;
        }
        let mut code = ghost_code(random);
        while self.state.ghosts.iter().any(|ghost| ghost.code == code) {
            code = ghost_probe(code);
        }
        self.state.ghosts.push(Q2CtfGhost {
            code,
            team,
            name: name.to_string(),
            actor: Some(actor),
            score: 0,
            deaths: 0,
            kills: 0,
            captures: 0,
            base_defense: 0,
            carrier_defense: 0,
        });
        Some(format!(
            "Your ghost code is **** {code} ****\nIf you lose connection, rejoin with your score intact by typing \"ghost {code}\".\n"
        ))
    }

    /// `syncGhost`: copy shared score/name into the ghost record.
    pub fn sync_ghost(&mut self, ghost_code: Option<i32>, score: i32, name: &str) {
        if let Some(code) = ghost_code {
            if let Some(ghost) = self
                .state
                .ghosts
                .iter_mut()
                .find(|ghost| ghost.code == code)
            {
                ghost.score = score;
                ghost.name = name.to_string();
            }
        }
    }

    /// `restoreGhost` gate: rejoining needs team-less state, game phase,
    /// and an existing ghost record (the host checks the shared player).
    pub fn restore_ghost_gate(&self, team: i32, ghost_exists: bool, shared_player: bool) -> bool {
        team == 0 && self.state.phase == MatchPhase::Game && ghost_exists && shared_player
    }

    /// `ready`: record readiness, halt a pregame, or open pregame when
    /// every participant is ready with both teams present.
    /// Returns `(accepted, halted, started_pregame)`.
    pub fn ready(
        &mut self,
        ready: bool,
        current: bool,
        participants: &[(i32, bool)],
        now: f64,
    ) -> (bool, bool, bool) {
        let phase = self.state.phase.as_str();
        if ready_transition(ready, phase, current).is_none() {
            return (false, false, false);
        }
        let halted = !ready && self.state.phase == MatchPhase::Pregame;
        if halted {
            self.state.phase = MatchPhase::Setup;
            self.state.match_time = setup_time(now, self.rules.setup_minutes as f64);
        }
        let all_ready = participants.iter().all(|(_, member_ready)| *member_ready);
        let has_red = participants.iter().any(|(team, _)| *team == 1);
        let has_blue = participants.iter().any(|(team, _)| *team == 2);
        let started = if ready && all_ready_gate(all_ready, has_red, has_blue) {
            self.state.phase = MatchPhase::Pregame;
            self.state.match_time = pregame_time(now, self.rules.start_seconds as f64);
            true
        } else {
            false
        };
        (true, halted, started)
    }

    /// `start`: open the game phase, clear team scores and ghosts, and
    /// schedule staggered respawns. Returns per-player respawn times.
    pub fn start(&mut self, players: &[(i32, bool)], randoms: &[f64], now: f64) -> Vec<f64> {
        self.state.phase = MatchPhase::Game;
        self.state.match_time = setup_time(now, self.rules.match_minutes as f64);
        self.state.team1 = 0;
        self.state.team2 = 0;
        self.state.ghosts.clear();
        players
            .iter()
            .enumerate()
            .map(|(index, (_, needs_ghost))| {
                let _ = needs_ghost;
                let random = randoms.get(index).copied().unwrap_or(0.0);
                match_respawn(now, random)
            })
            .collect()
    }

    /// `totals`: per-team score sums over `(team, score)` pairs.
    pub fn totals(players: &[(i32, i32)]) -> (i32, i32) {
        let mut one = 0;
        let mut two = 0;
        for (team, score) in players {
            if *team == 1 {
                one += *score;
            } else if *team == 2 {
                two += *score;
            }
        }
        (one, two)
    }

    /// `end`: post phase, snapshot totals, winner line, end-level signal.
    /// Returns `(captures_difference, points_difference, winner_text)`.
    pub fn end(&mut self, totals: (i32, i32)) -> (i32, i32, String) {
        self.state.phase = MatchPhase::Post;
        self.state.total1 = totals.0;
        self.state.total2 = totals.1;
        let captures = self.state.team1 - self.state.team2;
        let points = self.state.total1 - self.state.total2;
        let difference = win_difference(captures, points);
        let text = if difference == 0 {
            "TIE GAME!\n".to_string()
        } else {
            format!(
                "{} team won by {} {}!\n",
                if difference > 0 { "RED" } else { "BLUE" },
                difference.abs(),
                if captures != 0 { "CAPTURES" } else { "POINTS" }
            )
        };
        (captures, points, text)
    }

    /// `beginElection`: open a match/admin/map election when eligible.
    /// Returns the announcement message.
    pub fn begin_election(
        &mut self,
        kind: &str,
        target: (i32, i32),
        requester_name: &str,
        map: &str,
        admitted_count: usize,
        now: f64,
    ) -> Option<String> {
        if !election_eligible(
            self.state.election.is_some(),
            self.rules.election_percentage,
            admitted_count,
        ) {
            return None;
        }
        let needed = election_needed(admitted_count, self.rules.election_percentage);
        let message = format!(
            "{requester_name} requested {}.",
            match kind {
                "map" => format!("warping to {map}"),
                "admin" => "admin rights".to_string(),
                _ => "match mode".to_string(),
            }
        );
        self.state.election = Some(Q2CtfElection {
            kind: kind.to_string(),
            target,
            map: map.to_string(),
            message: message.clone(),
            votes: 0,
            needed,
            expires: election_deadline(now),
        });
        Some(format!(
            "{message}\nType YES or NO to vote on this request.\n"
        ))
    }

    /// `vote`: record one ballot; on pass resolve via the returned action.
    /// `self_vote` / `already_voted` / expiry all reject.
    pub fn vote(
        &mut self,
        yes: bool,
        self_vote: bool,
        already_voted: bool,
        now: f64,
    ) -> Option<(bool, VoteAction)> {
        let election = self.state.election.as_ref()?;
        if self_vote || already_voted || now >= election.expires {
            return None;
        }
        let needed = election.needed;
        let kind = election.kind.clone();
        let election = self.state.election.as_mut().unwrap();
        if yes {
            election.votes += 1;
        }
        if election.votes >= needed {
            self.state.election = None;
            let action = match kind.as_str() {
                "match" => VoteAction::RunSetup,
                "map" => VoteAction::Warp,
                _ => VoteAction::GrantAdmin,
            };
            Some((true, action))
        } else {
            Some((false, VoteAction::Continue))
        }
    }

    /// `checkRules`: election expiry, capture limit, phase clocks,
    /// and status emission. Returns the host signals.
    pub fn check_rules(&mut self, now: f64, waiting: usize) -> CheckRulesOutcome {
        let mut outcome = CheckRulesOutcome::default();
        if let Some(election) = &self.state.election {
            if election.expires <= now {
                self.state.election = None;
            }
        }
        if self.state.phase == MatchPhase::None {
            if capture_limit_hit(self.state.team1, self.state.team2, self.rules.capture_limit) {
                outcome.capture_limit = true;
            }
            return outcome;
        }
        if self.state.match_time <= now {
            match self.state.phase {
                MatchPhase::Setup => {
                    if self.rules.competition < 3 {
                        self.state.phase = MatchPhase::None;
                        self.rules.competition = 1;
                        outcome.reset_players = true;
                    } else {
                        self.state.match_time = setup_time(now, self.rules.setup_minutes as f64);
                    }
                }
                MatchPhase::Pregame => {
                    outcome.started = true;
                }
                MatchPhase::Game => {
                    outcome.ended = true;
                }
                _ => {}
            }
        }
        let remaining = (self.state.match_time - now).max(0.0) as i64;
        if remaining != self.state.last_time as i64 {
            self.state.last_time = remaining as i32;
            outcome.status = Some(self.status(now, waiting));
        }
        outcome
    }

    /// `status`: clock line by phase.
    pub fn status(&self, now: f64, waiting: usize) -> String {
        let time = (self.state.match_time - now).max(0.0) as i64;
        let clock = clock_text(time);
        match self.state.phase {
            MatchPhase::Setup => setup_status(&clock, self.rules.competition, waiting),
            MatchPhase::Pregame => format!("{clock} UNTIL START"),
            MatchPhase::Game => format!("{clock} MATCH"),
            _ => String::new(),
        }
    }

    /// `admin`: password grant, else an admin election; admins get the
    /// administration menu. Returns `(accepted, menu)`.
    pub fn admin(
        &mut self,
        is_admin: bool,
        password: &str,
        menu_start_label: &str,
    ) -> (bool, Option<Vec<String>>) {
        if !is_admin
            && !password.is_empty()
            && !self.rules.admin_password.is_empty()
            && password == self.rules.admin_password
        {
            return (true, None);
        }
        if is_admin {
            let entries = vec![
                "Settings".to_string(),
                menu_start_label.to_string(),
                "Cancel".to_string(),
            ];
            (true, Some(entries))
        } else {
            (false, None)
        }
    }

    /// `configure`: validate durations, shift the match clock by phase,
    /// update rules, and compose admin dmflags.
    /// Returns `(new_match_time, dmflags)`.
    pub fn configure(
        &mut self,
        match_minutes: f64,
        setup_minutes: f64,
        start_seconds: f64,
        current_dmflags: i32,
        weapons_stay: bool,
        instant_items: bool,
        quad_drop: bool,
        instant_weapons: bool,
        match_lock: bool,
    ) -> Result<(f64, i32), String> {
        for duration in [match_minutes, setup_minutes, start_seconds] {
            if !valid_duration(duration) {
                return Err("CTF match durations must be positive".to_string());
            }
        }
        let mut match_time = self.state.match_time;
        match self.state.phase {
            MatchPhase::Game => {
                match_time += (match_minutes - self.rules.match_minutes as f64) * 60.0;
            }
            MatchPhase::Setup => {
                match_time += (setup_minutes - self.rules.setup_minutes as f64) * 60.0;
            }
            MatchPhase::Pregame => {
                match_time += start_seconds - self.rules.start_seconds as f64;
            }
            _ => {}
        }
        self.state.match_time = match_time;
        self.rules.match_minutes = match_minutes as i32;
        self.rules.setup_minutes = setup_minutes as i32;
        self.rules.start_seconds = start_seconds as i32;
        self.rules.instant_weapons = instant_weapons;
        self.rules.match_lock = match_lock;
        let flags = admin_flags(current_dmflags, weapons_stay, instant_items, quad_drop);
        Ok((match_time, flags))
    }

    /// `settingsMenu` read-back: `(matchMinutes, setupMinutes,
    /// startSeconds, weaponsStay, instantItems, quadDrop, instantWeapons,
    /// matchLock)`.
    pub fn settings_menu(&self, dmflags: i32) -> (i32, i32, i32, bool, bool, bool, bool, bool) {
        (
            self.rules.match_minutes,
            self.rules.setup_minutes,
            self.rules.start_seconds,
            (dmflags & DM_WEAPONS_STAY) != 0,
            (dmflags & DM_INSTANT_ITEMS) != 0,
            (dmflags & DM_QUAD_DROP) != 0,
            self.rules.instant_weapons,
            self.rules.match_lock,
        )
    }

    /// `warp`: case-insensitive warp-list match; admins warp directly,
    /// others open a map election. Returns `(accepted, map)`.
    pub fn warp(&self, requested: &str, is_admin: bool) -> Option<(bool, String)> {
        let map = self
            .rules
            .warp_list
            .iter()
            .find(|value| value.to_lowercase() == requested.to_lowercase())
            .cloned();
        map.map(|map| (is_admin, map))
    }

    /// `boot`: admin-only slot lookup. Returns the target slot.
    pub fn boot(&self, is_admin: bool, number: &str) -> Option<i32> {
        if !is_admin {
            return None;
        }
        boot_slot(number)
    }
}

#[cfg(test)]
mod q2_ctf_match_tests {
    use super::*;

    #[test]
    fn ghosts_and_elections() {
        assert_eq!(ghost_code(0.0), 10000);
        assert_eq!(ghost_code(0.999), 10000 + 89910);
        assert_eq!(GHOST_SPAN, 90000);
        assert_eq!(election_needed(4, 50), 2);
        assert_eq!(election_needed(3, 30), 1);
        assert_eq!(election_needed(2, 99), 1);
        assert!(election_eligible(false, 50, 4));
        assert!(!election_eligible(true, 50, 4));
        assert!(!election_eligible(false, 0, 4));
        assert!(!election_eligible(false, 50, 1));
        assert_eq!(election_deadline(100.0), 120.0);
    }

    #[test]
    fn phases_and_limits() {
        assert!(all_ready_gate(true, true, true));
        assert!(!all_ready_gate(true, true, false));
        assert_eq!(ready_transition(true, "setup", false), Some(true));
        assert_eq!(ready_transition(true, "game", false), None);
        assert_eq!(ready_transition(false, "game", true), None);
        assert_eq!(ready_transition(false, "pregame", true), Some(false));
        assert!(capture_limit_hit(5, 3, 5));
        assert!(!capture_limit_hit(5, 3, 0));
        assert!(!capture_limit_hit(4, 3, 5));
        assert_eq!(win_difference(2, -5), 2);
        assert_eq!(win_difference(0, -5), -5);
        assert!(valid_duration(5.0));
        assert!(!valid_duration(0.0));
        assert!(!valid_duration(-1.0));
        assert!(!valid_duration(f64::INFINITY));
        assert_eq!(admin_flags(0, true, false, true), 4 | 16384);
        assert_eq!(
            admin_flags(0xffff, false, true, false),
            0xffffu32 as i32 & !(4 | 16 | 16384) | 16
        );
        assert_eq!(clock_text(125), "02:05");
        assert_eq!(setup_status("05:00", 2, 3), "05:00 SETUP: 3 not ready");
        assert_eq!(setup_status("05:00", 3, 3), "SETUP: 3 not ready");
        assert_eq!(boot_slot("3"), Some(2));
        assert_eq!(boot_slot("x"), None);
        assert_eq!(match_respawn(10.0, 0.5), 12.5);
        assert_eq!(setup_time(0.0, 5.0), 300.0);
        assert_eq!(pregame_time(0.0, 30.0), 30.0);
    }
}

#[cfg(test)]
mod live_match_tests {
    use super::*;
    use crate::q2_ctf::create_q2_ctf_rules;

    #[test]
    fn phases_and_ghosts() {
        let mut match_ = Q2CtfMatch::new(create_q2_ctf_rules());
        match_.after_spawn(0.0);
        assert_eq!(match_.state.phase, MatchPhase::None);
        match_.rules.competition = 2;
        match_.after_spawn(100.0);
        assert_eq!(match_.state.phase, MatchPhase::Setup);
        assert_eq!(match_.state.match_time, 100.0 + 600.0);
        // Ghost allocation + probe for collisions.
        let message = match_.assign_ghost(1, "bob", (2, 1), 0.0, 16, None);
        assert!(message.unwrap().contains("10000"));
        assert_eq!(match_.state.ghosts.len(), 1);
        assert!(match_
            .assign_ghost(0, "spec", (3, 1), 0.0, 16, None)
            .is_none());
        let mut capped = Q2CtfMatch::new(create_q2_ctf_rules());
        capped.rules.competition = 0;
        assert!(capped.assign_ghost(1, "a", (1, 1), 0.0, 0, None).is_none());
        // Sync + restore gate.
        match_.sync_ghost(Some(10000), 7, "bob");
        assert_eq!(match_.state.ghosts[0].score, 7);
        match_.state.phase = MatchPhase::Game;
        assert!(match_.restore_ghost_gate(0, true, true));
        assert!(!match_.restore_ghost_gate(1, true, true));
        // Ready opens pregame only with both teams ready.
        let mut match_ = Q2CtfMatch::new(create_q2_ctf_rules());
        match_.state.phase = MatchPhase::Setup;
        let accepted = match_.ready(true, false, &[(1, true), (2, true)], 0.0);
        assert_eq!(accepted, (true, false, true));
        assert_eq!(match_.state.phase, MatchPhase::Pregame);
        // Unready in pregame halts back to setup.
        let halted = match_.ready(false, true, &[(1, false), (2, false)], 5.0);
        assert_eq!(halted, (true, true, false));
        assert_eq!(match_.state.phase, MatchPhase::Setup);
    }

    #[test]
    fn start_end_elections() {
        let mut match_ = Q2CtfMatch::new(create_q2_ctf_rules());
        let respawns = match_.start(&[(1, true), (2, true)], &[0.0, 0.5], 10.0);
        assert_eq!(respawns.len(), 2);
        assert_eq!(match_.state.phase, MatchPhase::Game);
        assert_eq!(
            Q2CtfMatch::totals(&[(1, 10), (2, 5), (2, 5), (0, 99)]),
            (10, 10)
        );
        match_.state.team1 = 3;
        let (captures, points, winner) = match_.end((10, 10));
        assert_eq!((captures, points), (3, 0));
        assert!(winner.contains("RED"));
        // Election lifecycle: open, vote to pass, resolve.
        let mut match_ = Q2CtfMatch::new(create_q2_ctf_rules());
        let message = match_
            .begin_election("admin", (5, 1), "chief", "", 4, 0.0)
            .unwrap();
        assert!(message.contains("admin rights"));
        assert_eq!(match_.state.election.as_ref().unwrap().needed, 2);
        assert!(match_.vote(true, true, false, 1.0).is_none());
        let passed = match_.vote(true, false, false, 1.0).unwrap();
        assert_eq!(passed, (false, VoteAction::Continue));
        let passed = match_.vote(true, false, false, 2.0).unwrap();
        assert_eq!(passed, (true, VoteAction::GrantAdmin));
        assert!(match_.state.election.is_none());
        // Admin/configure/warp/boot.
        let (accepted, menu) = match_.admin(true, "", "Switch to match setup");
        assert!(accepted && menu.is_some());
        match_.rules.admin_password = "pw".to_string();
        let (accepted, _) = match_.admin(false, "pw", "x");
        assert!(accepted);
        let (time, flags) = match_
            .configure(20.0, 10.0, 20.0, 0, true, false, false, false, true)
            .unwrap();
        assert_eq!(flags, DM_WEAPONS_STAY);
        assert!(match_
            .configure(0.0, 10.0, 20.0, 0, false, false, false, false, true)
            .is_err());
        let settings = match_.settings_menu(flags);
        assert_eq!(settings.3, true);
        let warp = match_.warp("Q2CTF1", true).unwrap();
        assert_eq!(warp, (true, "q2ctf1".to_string()));
        assert!(match_.warp("unknown", true).is_none());
        assert_eq!(match_.boot(true, "3"), Some(2));
        assert_eq!(match_.boot(false, "3"), None);
        // Check rules: status emitted on clock change; capture limit.
        let mut match_ = Q2CtfMatch::new(create_q2_ctf_rules());
        match_.rules.capture_limit = 2;
        match_.state.team1 = 2;
        let out = match_.check_rules(0.0, 1);
        assert!(out.capture_limit);
        match_.state.phase = MatchPhase::Game;
        match_.state.match_time = 100.0;
        let out = match_.check_rules(10.0, 1);
        assert!(out.status.is_some());
        assert!(out.status.unwrap().contains("MATCH"));
    }
}
