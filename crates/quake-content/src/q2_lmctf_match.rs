// SPDX-License-Identifier: GPL-2.0-or-later
//! LMCTF match phases.
//! Port of the phase machine in
//! `src/content/q2/multiplayer/lmctf/match.ts` (`LmctfMatch`).

/// Match phase (`lmctf60/g_tourney.c`: tourney match + Railgun Shootout overtime).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MatchPhase {
    #[default]
    None,
    Countdown,
    InPlay,
    Over,
    RailgunCountdown,
    RailgunInPlay,
    RailgunOver,
}

/// Pending map change (`LmctfMapChange` in `types.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingMap {
    pub map: String,
    pub countdown: bool,
}

/// Per-player stats used to compute LMCTF Defense & Offense MVPs (`g_tourney.c:323-422`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LmctfMvpCandidate {
    pub name: String,
    pub team: i32,
    pub captures: i32,
    pub assists: i32,
    pub returns: i32,
    pub offense_carrier: i32,
    pub defense_flag: i32,
    pub defense_carrier: i32,
    pub defense_base: i32,
}

/// Computed Defense MVP and Offense MVP (excluding Defense MVP) (`g_tourney.c:323-422`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LmctfMvpAwards {
    pub defense_mvp: Option<(String, i32)>,
    pub offense_mvp: Option<(String, i32)>,
    pub defense_mvp_team: Option<i32>,
    pub offense_mvp_team: Option<i32>,
}

/// Team string matching `lmctf60/g_ctffunc.c:ctf_teamstring` for `Victory()` MVP output.
pub fn lmctf_team_string(team: i32) -> &'static str {
    match team {
        1 => "red",
        2 => "blue",
        _ => "unassigned",
    }
}

/// `g_tourney.c:127-179`:
/// - Defense MVP score = `4*OFFENSE_CARRIER + 3*DEFENSE_FLAG + 2*RETURNS + DEFENSE_CARRIER + DEFENSE_BASE`
/// - Offense MVP (excluding dmvp) = `8*CAPTURES + 4*DEFENSE_CARRIER + ASSISTS`
pub fn compute_lmctf_mvps(candidates: &[LmctfMvpCandidate]) -> LmctfMvpAwards {
    let mut best_def: Option<(usize, i32)> = None;
    for (idx, c) in candidates.iter().enumerate() {
        let score = 4 * c.offense_carrier
            + 3 * c.defense_flag
            + 2 * c.returns
            + c.defense_carrier
            + c.defense_base;
        if score > 0 && best_def.is_none_or(|(_, s)| score > s) {
            best_def = Some((idx, score));
        }
    }
    let dmvp_idx = best_def.map(|(idx, _)| idx);
    let mut best_off: Option<(usize, i32)> = None;
    for (idx, c) in candidates.iter().enumerate() {
        if dmvp_idx == Some(idx) {
            continue;
        }
        let score = 8 * c.captures + 4 * c.defense_carrier + c.assists;
        if score > 0 && best_off.is_none_or(|(_, s)| score > s) {
            best_off = Some((idx, score));
        }
    }
    LmctfMvpAwards {
        defense_mvp: best_def.map(|(i, s)| (candidates[i].name.clone(), s)),
        offense_mvp: best_off.map(|(i, s)| (candidates[i].name.clone(), s)),
        defense_mvp_team: best_def.map(|(i, _)| candidates[i].team),
        offense_mvp_team: best_off.map(|(i, _)| candidates[i].team),
    }
}

/// Countdown digit sound path (`ctf/1.wav`..`ctf/10.wav`) for `1..=10`.
pub fn countdown_sound(remaining: i64) -> Option<&'static str> {
    match remaining {
        1 => Some("ctf/1.wav"),
        2 => Some("ctf/2.wav"),
        3 => Some("ctf/3.wav"),
        4 => Some("ctf/4.wav"),
        5 => Some("ctf/5.wav"),
        6 => Some("ctf/6.wav"),
        7 => Some("ctf/7.wav"),
        8 => Some("ctf/8.wav"),
        9 => Some("ctf/9.wav"),
        10 => Some("ctf/10.wav"),
        _ => None,
    }
}

/// Victory sound path (`ctf/end_red.wav` / `ctf/end_blue.wav` / `ctf/end_tie.wav`).
pub fn match_end_sound(red: i64, blue: i64) -> &'static str {
    if red > blue {
        "ctf/end_red.wav"
    } else if blue > red {
        "ctf/end_blue.wav"
    } else {
        "ctf/end_tie.wav"
    }
}

/// Outcome of one `frame` tick (`match.ts` + `g_tourney.c`). The host applies the
/// messages/sounds/damage/score resets; this struct is the exact decision.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameOutcome {
    /// Player-visible print lines for this tick.
    pub messages: Vec<String>,
    /// Global sounds to play (`CHAN_CTF`, vol 1.0, `ATTN_NONE`).
    pub sounds: Vec<&'static str>,
    /// Countdown → inplay: every non-spectator is damaged and reset.
    pub reset_players: bool,
    /// Inplay → over winner line (also in `messages`).
    pub winner: Option<String>,
    /// Inplay → over: host should compute and announce Defense & Offense MVPs.
    pub announce_mvp: bool,
    /// Railgun Shootout start: equip all active players with railgun + 1000 slugs + 100 HP.
    pub railgun_equip_players: bool,
    /// Railgun Shootout play duration in seconds (emitted when countdown hits 0).
    pub railgun_play_seconds: Option<i64>,
    /// Railgun Shootout 6s position reveal pulse (host runs `ForceCommand(cl_ent, "say I am %p")`).
    pub railgun_reveal_positions: bool,
    /// Railgun Shootout finished (0s left or `One_Man_Left()`).
    pub railgun_finished: bool,
    /// Whether the tick consumed time (`nextThink` + `remaining -= 1`).
    pub stepped: bool,
}

/// Saved match state (`capture` / `restore` in `match.ts`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MatchCheckpoint {
    pub pending_map: Option<PendingMap>,
    pub phase: MatchPhase,
    pub remaining: i64,
    pub next_think: f64,
    pub paused: bool,
    pub teams_locked: bool,
}

impl MatchPhase {
    /// Source string form for `restore` validation.
    pub fn as_str(&self) -> &'static str {
        match self {
            MatchPhase::None => "none",
            MatchPhase::Countdown => "countdown",
            MatchPhase::InPlay => "inplay",
            MatchPhase::Over => "over",
            MatchPhase::RailgunCountdown => "railgun-countdown",
            MatchPhase::RailgunInPlay => "railgun-inplay",
            MatchPhase::RailgunOver => "railgun-over",
        }
    }

    /// `restore` choice parse.
    pub fn parse(value: &str) -> Option<MatchPhase> {
        match value {
            "none" => Some(MatchPhase::None),
            "countdown" => Some(MatchPhase::Countdown),
            "inplay" => Some(MatchPhase::InPlay),
            "over" => Some(MatchPhase::Over),
            "railgun-countdown" => Some(MatchPhase::RailgunCountdown),
            "railgun-inplay" => Some(MatchPhase::RailgunInPlay),
            "railgun-over" => Some(MatchPhase::RailgunOver),
            _ => None,
        }
    }

    /// Whether Railgun Shootout active rules apply (`MATCH_RAILGUN_INPLAY`).
    pub fn is_railgun_inplay(self) -> bool {
        self == MatchPhase::RailgunInPlay
    }
}

/// `LmctfMatch` phase state.
#[derive(Clone, Debug, Default)]
pub struct LmctfMatch {
    pub phase: MatchPhase,
    pub remaining: i64,
    pub next_think: f64,
    pub paused: bool,
    pub teams_locked: bool,
    pub pending_map: Option<PendingMap>,
    /// `railtime->value` duration used for `MATCH_RAILGUN_INPLAY` (`g_tourney.c:86`).
    pub railtime: i64,
    /// `Position_Count` 6-second counter during `MATCH_RAILGUN_INPLAY` (`g_tourney.c:291,357`).
    pub position_count: i64,
    /// `Last_Guy` round-robin client cursor during `MATCH_RAILGUN_INPLAY` (`g_tourney.c:290,358`).
    pub last_guy: usize,
}

impl LmctfMatch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn toggle_pause(&mut self, auto_lock: bool) -> String {
        self.paused = !self.paused;
        if auto_lock {
            self.teams_locked = !self.paused;
        }
        if self.paused {
            "Game Paused\n"
        } else {
            "Game Unpaused\n"
        }
        .to_string()
    }

    pub fn can_score(&self) -> bool {
        !matches!(
            self.phase,
            MatchPhase::Countdown
                | MatchPhase::Over
                | MatchPhase::RailgunCountdown
                | MatchPhase::RailgunOver
        )
    }

    /// Start Railgun Shootout overtime (`MATCH_RAILGUN_COUNTDOWN`, `g_tourney.c:469-470`):
    /// fixed 16-second countdown transitioning to `railtime_seconds` play phase.
    pub fn start_railgun_shootout(&mut self, railtime_seconds: f64, now: f64) {
        self.phase = MatchPhase::RailgunCountdown;
        self.remaining = 16;
        self.railtime = railtime_seconds.trunc().max(1.0) as i64;
        self.position_count = 0;
        self.last_guy = 0;
        self.next_think = now + 1.0;
        self.teams_locked = true;
    }

    /// `One_Man_Left()` (`g_tourney.c:380`): true when at most one non-spectator player is alive.
    pub fn one_man_left(living_players: usize) -> bool {
        living_players <= 1
    }

    /// End Railgun Shootout (`MATCH_RAILGUN_OVER`, last-man-standing winner).
    pub fn finish_railgun_shootout(&mut self, victor_name: &str) -> String {
        self.phase = MatchPhase::RailgunOver;
        self.remaining = 15;
        self.teams_locked = false;
        format!("Railgun Shootout Winner: {victor_name}!\n")
    }

    pub fn start(&mut self, countdown_seconds: f64, now: f64, auto_lock: bool) {
        self.phase = MatchPhase::Countdown;
        self.remaining = countdown_seconds.trunc() as i64;
        self.next_think = now + 1.0;
        if auto_lock {
            self.teams_locked = true;
        }
    }

    pub fn stop(&mut self, auto_lock: bool) {
        self.phase = MatchPhase::None;
        if auto_lock {
            self.teams_locked = false;
        }
    }

    /// `frame` countdown leg: announce at 60/30/15/10 seconds.
    pub fn countdown_announcement(&self) -> Option<String> {
        if self.phase == MatchPhase::Countdown && [60, 30, 15, 10].contains(&self.remaining) {
            Some(format!("{} seconds until match begins.\n", self.remaining))
        } else {
            None
        }
    }

    /// `frame` in-play leg: frag limit shortens the clock to 10.
    pub fn frag_limit_shorten(&self, frag_limit: i64, max_score: i64) -> i64 {
        if self.remaining > 10 && frag_limit != 0 && max_score >= frag_limit {
            10
        } else {
            self.remaining
        }
    }

    /// Winner announcement text.
    pub fn winner_text(red: i64, blue: i64) -> String {
        if red > blue {
            format!("Red: {red} beats blue: {blue}!\n")
        } else if blue > red {
            format!("Blue: {blue} beats red: {red}!\n")
        } else {
            format!("Tie game at {red}!\n")
        }
    }

    pub fn end(&mut self) {
        self.phase = MatchPhase::Over;
        self.remaining = 300;
        self.teams_locked = false;
    }

    /// `changeMap`: stop the current phase and queue a pending map.
    /// With countdown the phase restarts as `countdown`; the host clears
    /// per-player statistics and scores.
    pub fn change_map(&mut self, map: String, countdown: bool, auto_lock: bool) {
        self.stop(auto_lock);
        self.pending_map = Some(PendingMap { map, countdown });
        if countdown {
            self.phase = MatchPhase::Countdown;
        }
    }

    /// `capture()` (`match.ts`).
    pub fn capture(&self) -> MatchCheckpoint {
        MatchCheckpoint {
            pending_map: self.pending_map.clone(),
            phase: self.phase,
            remaining: self.remaining,
            next_think: self.next_think,
            paused: self.paused,
            teams_locked: self.teams_locked,
        }
    }

    /// `restore()` (`match.ts`). Validates the finite `nextThink`.
    pub fn restore(&mut self, saved: &MatchCheckpoint) -> Result<(), String> {
        if !saved.next_think.is_finite() {
            return Err("non-finite nextThink".to_string());
        }
        self.pending_map = saved.pending_map.clone();
        self.phase = saved.phase;
        self.remaining = saved.remaining;
        self.next_think = saved.next_think;
        self.paused = saved.paused;
        self.teams_locked = saved.teams_locked;
        Ok(())
    }

    /// One `frame` tick (`match.ts`).
    ///
    /// `red`/`blue` are the per-team statistic-score sums used on the
    /// inplay→over transition; `max_player_score` is the highest single
    /// player's statistic score for the frag-limit check
    /// (`[...states.values()].some(...)` in `match.ts`). Returns the
    /// exact host effects. The inplay win path returns early (no
    /// `remaining` decrement); every other stepped tick decrements.
    pub fn frame(
        &mut self,
        now: f64,
        red: i64,
        blue: i64,
        max_player_score: i64,
        frag_limit: i64,
        time_limit_minutes: f64,
    ) -> FrameOutcome {
        let mut outcome = FrameOutcome::default();
        if self.pending_map.is_some() || self.phase == MatchPhase::None || now < self.next_think {
            return outcome;
        }
        self.next_think = now + 1.0;
        outcome.stepped = true;
        if self.paused {
            return outcome;
        }
        match self.phase {
            MatchPhase::Countdown => {
                if let Some(text) = self.countdown_announcement() {
                    outcome.messages.push(text);
                }
                if let Some(snd) = countdown_sound(self.remaining) {
                    outcome.sounds.push(snd);
                }
                if self.remaining <= 0 {
                    outcome.reset_players = true;
                    outcome.sounds.push("ctf/go.wav");
                    self.phase = MatchPhase::InPlay;
                    self.remaining = time_limit_minutes.trunc() as i64 * 60;
                    let minutes = self.remaining as f64 / 60.0;
                    if self.remaining > 0 {
                        let text = format!("{} minutes until match ends.\n", minutes_text(minutes));
                        outcome.messages.push(text);
                    } else if frag_limit > 0 {
                        outcome
                            .messages
                            .push(format!("{frag_limit} frags until match ends.\n"));
                    }
                }
            }
            MatchPhase::InPlay => {
                if self.remaining > 10
                    && frag_limit != 0
                    && max_score_reached(max_player_score, frag_limit)
                {
                    self.remaining = 10;
                }
                if self.remaining <= 0 {
                    let text = Self::winner_text(red, blue);
                    outcome.winner = Some(text.clone());
                    outcome.messages.push(text);
                    outcome.sounds.push(match_end_sound(red, blue));
                    outcome.announce_mvp = true;
                    self.phase = MatchPhase::Over;
                    self.remaining = 300;
                    self.teams_locked = false;
                    // The win path returns before the clock decrement.
                    outcome.stepped = false;
                    return outcome;
                } else if self.remaining % 60 == 0 {
                    // `lmctf60/g_tourney.c:411-419`: minute ticks emit ONLY the minute
                    // countdown line when `minutes >= 1`; `else` (`minutes == 0`) emits
                    // the frag-limit line.
                    let mins = self.remaining / 60;
                    if mins > 1 {
                        outcome
                            .messages
                            .push(format!("{mins} minutes until match ends.\n"));
                    } else if mins == 1 {
                        outcome
                            .messages
                            .push("1 minute until match ends.\n".to_string());
                    } else if frag_limit > 0 {
                        outcome
                            .messages
                            .push(format!("{frag_limit} frags until match ends.\n"));
                    }
                } else if let Some(snd) = countdown_sound(self.remaining) {
                    outcome.sounds.push(snd);
                }
            }
            MatchPhase::Over => {
                if self.remaining <= 0 {
                    self.phase = MatchPhase::None;
                }
            }
            MatchPhase::RailgunCountdown => {
                if self.remaining == 15 {
                    outcome
                        .messages
                        .push("Prepare to annihilate your enemy...\n".to_string());
                    outcome.sounds.push("weapons/bfg__l1a.wav");
                } else if self.remaining == 10 {
                    outcome
                        .messages
                        .push("10 seconds until match begins.\n".to_string());
                }
                if let Some(snd) = countdown_sound(self.remaining) {
                    outcome.sounds.push(snd);
                }
                if self.remaining <= 0 {
                    outcome.reset_players = true;
                    outcome.railgun_equip_players = true;
                    outcome.sounds.push("ctf/go.wav");
                    let play_secs = if self.railtime > 0 {
                        self.railtime
                    } else {
                        300
                    };
                    outcome.railgun_play_seconds = Some(play_secs);
                    self.position_count = 0;
                    self.last_guy = 0;
                    self.phase = MatchPhase::RailgunInPlay;
                    self.remaining = play_secs;
                }
            }
            MatchPhase::RailgunInPlay => {
                self.position_count += 1;
                if self.position_count == 6 {
                    outcome.railgun_reveal_positions = true;
                    self.position_count = 0;
                }
                if self.remaining <= 0 {
                    self.phase = MatchPhase::RailgunOver;
                    self.remaining = 15;
                    self.teams_locked = false;
                    outcome.railgun_finished = true;
                    outcome.stepped = false;
                    return outcome;
                } else if self.remaining <= 15 {
                    outcome.messages.push(format!("{}\n", self.remaining));
                    if let Some(snd) = countdown_sound(self.remaining) {
                        outcome.sounds.push(snd);
                    }
                }
            }
            MatchPhase::RailgunOver => {
                if self.remaining <= 0 {
                    self.phase = MatchPhase::None;
                }
            }
            MatchPhase::None => {}
        }
        self.remaining -= 1;
        outcome
    }
}

fn max_score_reached(max_player_score: i64, frag_limit: i64) -> bool {
    frag_limit != 0 && max_player_score >= frag_limit
}

/// Format a minute count the way `remaining / 60` prints in TS
/// (`"20"` for 20, not `"20.0"`).
fn minutes_text(minutes: f64) -> String {
    if minutes.fract() == 0.0 {
        format!("{}", minutes as i64)
    } else {
        format!("{minutes}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tourney_countdown_sounds_mvp_and_railgun_shootout() {
        let mut m = LmctfMatch::new();
        m.start(10.0, 0.0, true);
        let out10 = m.frame(1.0, 0, 0, 0, 0, 10.0);
        assert_eq!(out10.sounds, vec!["ctf/10.wav"]);
        m.remaining = 0;
        let out_go = m.frame(2.0, 0, 0, 0, 0, 10.0);
        assert!(out_go.reset_players);
        assert!(out_go.sounds.contains(&"ctf/go.wav"));

        m.remaining = 120;
        let out_min = m.frame(3.0, 1, 0, 5, 10, 10.0);
        assert!(out_min
            .messages
            .contains(&"2 minutes until match ends.\n".to_string()));
        assert!(
            !out_min
                .messages
                .iter()
                .any(|msg| msg.contains("frags until match ends")),
            "minutes >= 1 ticks must not emit the frag-limit line"
        );

        // Fraglimit-only match (`minutes == 0`) emits the frag-limit line on start.
        let mut frag_only = LmctfMatch::new();
        frag_only.start(1.0, 0.0, false);
        frag_only.remaining = 0;
        let out_frag = frag_only.frame(2.0, 0, 0, 0, 10, 0.0);
        assert!(out_frag
            .messages
            .contains(&"10 frags until match ends.\n".to_string()));
        assert!(!out_frag
            .messages
            .iter()
            .any(|msg| msg.contains("minutes until match ends")));

        m.remaining = 0;
        let out_end = m.frame(4.0, 3, 1, 10, 10, 10.0);
        assert!(out_end.announce_mvp);
        assert_eq!(out_end.sounds, vec!["ctf/end_red.wav"]);

        let awards = compute_lmctf_mvps(&[
            LmctfMvpCandidate {
                name: "Def".to_string(),
                team: 1,
                offense_carrier: 2,
                defense_flag: 3,
                returns: 1,
                defense_carrier: 1,
                defense_base: 1,
                captures: 10,
                assists: 5,
            },
            LmctfMvpCandidate {
                name: "Off".to_string(),
                team: 1,
                captures: 2,
                defense_carrier: 1,
                assists: 3,
                ..Default::default()
            },
        ]);
        assert_eq!(awards.defense_mvp, Some(("Def".to_string(), 21)));
        assert_eq!(awards.offense_mvp, Some(("Off".to_string(), 23)));

        m.start_railgun_shootout(60.0, 10.0);
        assert_eq!(m.phase, MatchPhase::RailgunCountdown);
        assert_eq!(m.remaining, 16);
        let _rg16 = m.frame(11.0, 0, 0, 0, 0, 10.0);
        assert_eq!(m.remaining, 15);
        let rg15 = m.frame(12.0, 0, 0, 0, 0, 10.0);
        assert_eq!(rg15.sounds, vec!["weapons/bfg__l1a.wav"]);
        assert!(rg15
            .messages
            .contains(&"Prepare to annihilate your enemy...\n".to_string()));
        m.remaining = 0;
        let rg0 = m.frame(13.0, 0, 0, 0, 0, 10.0);
        assert!(rg0.railgun_equip_players);
        assert_eq!(rg0.sounds, vec!["ctf/go.wav"]);
        assert_eq!(m.phase, MatchPhase::RailgunInPlay);
        assert_eq!(rg0.railgun_play_seconds, Some(60));
    }
}
