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

/// `LmctfMatch` phase state.
#[derive(Clone, Debug, Default)]
pub struct LmctfMatch {
    pub phase: MatchPhase,
    pub remaining: i64,
    pub next_think: f64,
    pub paused: bool,
    pub teams_locked: bool,
    pub pending_map: Option<String>,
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
        if self.paused { "Game Paused\n" } else { "Game Unpaused\n" }.to_string()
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
}
