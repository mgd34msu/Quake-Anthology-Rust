// SPDX-License-Identifier: GPL-2.0-or-later
//! LMCTF match phases.
//! Port of the phase machine in
//! `src/content/q2/multiplayer/lmctf/match.ts` (`LmctfMatch`).

/// Match phase.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MatchPhase {
    #[default]
    None,
    Countdown,
    InPlay,
    Over,
}

/// Pending map change (`LmctfMapChange` in `types.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingMap {
    pub map: String,
    pub countdown: bool,
}

/// Outcome of one `frame` tick (`match.ts`). The host applies the
/// messages/damage/score resets; this struct is the exact decision.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameOutcome {
    /// Player-visible print lines for this tick.
    pub messages: Vec<String>,
    /// Countdown → inplay: every non-spectator is damaged and reset.
    pub reset_players: bool,
    /// Inplay → over winner line (also in `messages`).
    pub winner: Option<String>,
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
        }
    }

    /// `restore` choice parse.
    pub fn parse(value: &str) -> Option<MatchPhase> {
        match value {
            "none" => Some(MatchPhase::None),
            "countdown" => Some(MatchPhase::Countdown),
            "inplay" => Some(MatchPhase::InPlay),
            "over" => Some(MatchPhase::Over),
            _ => None,
        }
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
        !matches!(self.phase, MatchPhase::Countdown | MatchPhase::Over)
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
                if self.remaining <= 0 {
                    outcome.reset_players = true;
                    self.phase = MatchPhase::InPlay;
                    self.remaining = time_limit_minutes.trunc() as i64 * 60;
                    let minutes = self.remaining as f64 / 60.0;
                    let text = format!("{} minutes until match ends.\n", minutes_text(minutes));
                    outcome.messages.push(text);
                }
            }
            MatchPhase::InPlay => {
                if self.remaining > 10 && frag_limit != 0 && max_player_score >= frag_limit {
                    self.remaining = 10;
                }
                if self.remaining <= 0 {
                    let text = Self::winner_text(red, blue);
                    outcome.winner = Some(text.clone());
                    outcome.messages.push(text);
                    self.phase = MatchPhase::Over;
                    self.remaining = 300;
                    self.teams_locked = false;
                    // The win path returns before the clock decrement.
                    outcome.stepped = false;
                    return outcome;
                }
            }
            MatchPhase::Over => {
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
    fn match_phases() {
        let mut match_ = LmctfMatch::new();
        match_.start(10.0, 0.0, true);
        assert_eq!(match_.phase, MatchPhase::Countdown);
        assert_eq!(match_.remaining, 10);
        assert!(match_.teams_locked);
        assert!(!match_.can_score());
        match_.phase = MatchPhase::Countdown;
        match_.remaining = 30;
        assert_eq!(
            match_.countdown_announcement(),
            Some("30 seconds until match begins.\n".to_string())
        );
        match_.phase = MatchPhase::InPlay;
        match_.remaining = 100;
        assert_eq!(match_.frag_limit_shorten(10, 10), 10);
        assert_eq!(match_.frag_limit_shorten(0, 10), 100);
        assert_eq!(LmctfMatch::winner_text(3, 2), "Red: 3 beats blue: 2!\n");
        assert_eq!(LmctfMatch::winner_text(2, 2), "Tie game at 2!\n");
        match_.end();
        assert_eq!(match_.phase, MatchPhase::Over);
        assert_eq!(match_.remaining, 300);
        match_.stop(true);
        assert_eq!(match_.phase, MatchPhase::None);
        assert!(!match_.teams_locked);
        let text = match_.toggle_pause(true);
        assert_eq!(text, "Game Paused\n");
        assert!(match_.paused);
        assert!(!match_.teams_locked);
    }

    #[test]
    fn change_map_and_capture() {
        let mut match_ = LmctfMatch::new();
        match_.start(15.0, 0.0, true);
        match_.change_map("q2dm1".to_string(), true, false);
        assert_eq!(
            match_.pending_map,
            Some(PendingMap {
                map: "q2dm1".to_string(),
                countdown: true,
            })
        );
        assert_eq!(match_.phase, MatchPhase::Countdown);
        let saved = match_.capture();
        let mut restored = LmctfMatch::new();
        assert!(restored.restore(&saved).is_ok());
        assert_eq!(restored.capture(), saved);
        match_.change_map("q2dm2".to_string(), false, false);
        assert_eq!(match_.phase, MatchPhase::None);
        assert_eq!(
            match_.pending_map,
            Some(PendingMap {
                map: "q2dm2".to_string(),
                countdown: false,
            })
        );
        assert_eq!(MatchPhase::parse("inplay"), Some(MatchPhase::InPlay));
        assert_eq!(MatchPhase::parse("bogus"), None);
        assert_eq!(MatchPhase::InPlay.as_str(), "inplay");
        let mut bad = saved.clone();
        bad.next_think = f64::NAN;
        assert!(LmctfMatch::new().restore(&bad).is_err());
    }

    #[test]
    fn frame_state_machine() {
        // Pending map or none phase: no step.
        let mut match_ = LmctfMatch::new();
        let out = match_.frame(10.0, 0, 0, 0, 0, 20.0);
        assert!(!out.stepped);
        match_.pending_map = Some(PendingMap {
            map: "q2dm1".to_string(),
            countdown: true,
        });
        let out = match_.frame(10.0, 0, 0, 0, 0, 20.0);
        assert!(!out.stepped);
        match_.pending_map = None;
        // Countdown announces at 30 and decrements.
        match_.start(30.0, 0.0, false);
        match_.next_think = 0.0;
        let out = match_.frame(1.0, 0, 0, 0, 0, 20.0);
        assert!(out.stepped);
        assert_eq!(
            out.messages,
            vec!["30 seconds until match begins.\n".to_string()]
        );
        assert_eq!(match_.remaining, 29);
        assert_eq!(match_.next_think, 2.0);
        // Countdown end resets players and starts inplay.
        match_.remaining = 0;
        let out = match_.frame(2.0, 0, 0, 0, 0, 20.0);
        assert!(out.reset_players);
        assert_eq!(match_.phase, MatchPhase::InPlay);
        assert_eq!(match_.remaining, 1200 - 1);
        assert_eq!(
            out.messages,
            vec!["20 minutes until match ends.\n".to_string()]
        );
        // Paused: think time bumps but clock holds.
        match_.paused = true;
        match_.next_think = 0.0;
        let out = match_.frame(5.0, 0, 0, 0, 0, 20.0);
        assert!(out.stepped && out.messages.is_empty());
        assert_eq!(match_.remaining, 1199);
        match_.paused = false;
        // Frag limit shortens to 10, then the win ends without decrement.
        match_.remaining = 100;
        match_.next_think = 0.0;
        match_.frame(6.0, 0, 0, 10, 10, 20.0);
        assert_eq!(match_.remaining, 9);
        match_.remaining = 0;
        match_.next_think = 0.0;
        let out = match_.frame(7.0, 3, 2, 0, 0, 20.0);
        assert_eq!(out.winner.as_deref(), Some("Red: 3 beats blue: 2!\n"));
        assert_eq!(match_.phase, MatchPhase::Over);
        assert_eq!(match_.remaining, 300);
        // Over counts down to none.
        match_.remaining = 0;
        match_.next_think = 0.0;
        match_.frame(8.0, 0, 0, 0, 0, 20.0);
        assert_eq!(match_.phase, MatchPhase::None);
    }
}
