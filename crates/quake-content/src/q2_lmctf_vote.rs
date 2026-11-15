// SPDX-License-Identifier: GPL-2.0-or-later
//! LMCTF vote state.
//! Port of the vote model in
//! `src/content/q2/multiplayer/lmctf/vote.ts` (`LmctfVote`):
//! ballots, start gating, and 30-second sessions.

/// `LmctfVote` ballot state.
#[derive(Clone, Debug, Default)]
pub struct LmctfVote {
    pub started_at: Option<f64>,
}

impl LmctfVote {
    pub fn new() -> Self {
        Self::default()
    }

    /// `start`: needs four connected players and no active vote.
    pub fn start(&mut self, player_count: usize, now: f64, actor_ballot: &mut i32) -> Result<bool, String> {
        if player_count < 4 {
            return Err("You need at least four players on the server to initiate a vote".to_string());
        }
        if self.started_at.is_some() {
            return Err("Vote has already been started".to_string());
        }
        self.started_at = Some(now);
        *actor_ballot |= 64;
        Ok(true)
    }

    /// `ballot`: record YES/NO.
    pub fn ballot(&self, actor_ballot: &mut i32, yes: bool) -> Result<(), String> {
        if self.started_at.is_none() {
            return Err("A vote has not been initiated.".to_string());
        }
        *actor_ballot = (*actor_ballot & !192) | if yes { 64 } else { 128 };
        Ok(())
    }

    /// `frame`: sessions last 30 seconds.
    pub fn expired(&self, now: f64) -> bool {
        self.started_at.map_or(false, |started| now > started + 30.0)
    }

    pub fn end(&mut self) {
        self.started_at = None;
    }

    pub fn active(&self) -> bool {
        self.started_at.is_some()
    }

    /// Tally ballots.
    pub fn tally(ballots: &[i32]) -> (usize, usize) {
        let yes = ballots.iter().filter(|ballot| (**ballot & 64) != 0).count();
        let no = ballots.iter().filter(|ballot| (**ballot & 128) != 0).count();
        (yes, no)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vote_model() {
        let mut vote = LmctfVote::new();
        let mut ballot = 0i32;
        assert!(vote.start(3, 0.0, &mut ballot).is_err());
        vote.start(4, 100.0, &mut ballot).unwrap();
        assert!(vote.active());
        assert_eq!(ballot, 64);
        vote.ballot(&mut ballot, false).unwrap();
        assert_eq!(ballot, 128);
        assert!(!vote.expired(129.0));
        assert!(vote.expired(131.0));
        assert_eq!(LmctfVote::tally(&[64, 64, 128, 0]), (2, 1));
        assert!(vote.start(5, 200.0, &mut ballot).is_err());
        vote.end();
        assert!(!vote.active());
    }
}
