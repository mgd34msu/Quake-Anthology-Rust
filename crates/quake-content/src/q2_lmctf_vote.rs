// SPDX-License-Identifier: GPL-2.0-or-later
//! LMCTF vote state.
//! Port of the vote model in
//! `src/content/q2/multiplayer/lmctf/vote.ts` (`LmctfVote`):
//! ballots, start gating, and 30-second sessions.

/// Ballot bits in `extraFlags` (`vote.ts`).
pub const BALLOT_YES: i32 = 64;
pub const BALLOT_NO: i32 = 128;
pub const BALLOT_MASK: i32 = 192;
/// Vote session length.
pub const SESSION_SECONDS: f64 = 30.0;

/// Vote menu entry (`{ label, command }` in `vote.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoteEntry {
    pub label: String,
    pub command: Option<String>,
}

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
    pub fn start(
        &mut self,
        player_count: usize,
        now: f64,
        actor_ballot: &mut i32,
    ) -> Result<bool, String> {
        if player_count < 4 {
            return Err(
                "You need at least four players on the server to initiate a vote".to_string(),
            );
        }
        if self.started_at.is_some() {
            return Err("Vote has already been started".to_string());
        }
        self.started_at = Some(now);
        *actor_ballot |= BALLOT_YES;
        Ok(true)
    }

    /// `ballot`: record YES/NO.
    pub fn ballot(&self, actor_ballot: &mut i32, yes: bool) -> Result<(), String> {
        if self.started_at.is_none() {
            return Err("A vote has not been initiated.".to_string());
        }
        *actor_ballot = (*actor_ballot & !BALLOT_MASK) | if yes { BALLOT_YES } else { BALLOT_NO };
        Ok(())
    }

    /// `frame`: sessions last 30 seconds.
    pub fn expired(&self, now: f64) -> bool {
        self.started_at
            .map_or(false, |started| now > started + 30.0)
    }

    pub fn end(&mut self) {
        self.started_at = None;
    }

    pub fn active(&self) -> bool {
        self.started_at.is_some()
    }

    /// Tally ballots.
    pub fn tally(ballots: &[i32]) -> (usize, usize) {
        let yes = ballots
            .iter()
            .filter(|ballot| (**ballot & BALLOT_YES) != 0)
            .count();
        let no = ballots
            .iter()
            .filter(|ballot| (**ballot & BALLOT_NO) != 0)
            .count();
        (yes, no)
    }

    /// `menu(actor)`: idle ballot vs live YES/NO/start status lines.
    pub fn menu(&self, ballot: i32) -> Vec<VoteEntry> {
        if self.started_at.is_none() {
            return vec![
                VoteEntry {
                    label: "Skip to next map".to_string(),
                    command: Some("lmctf-vote skip".to_string()),
                },
                VoteEntry {
                    label: "Vote:     Idle".to_string(),
                    command: None,
                },
            ];
        }
        let status = if (ballot & BALLOT_YES) != 0 {
            "You have voted YES"
        } else if (ballot & BALLOT_NO) != 0 {
            "You have voted NO"
        } else {
            "You have not voted"
        };
        vec![
            VoteEntry {
                label: "Vote YES".to_string(),
                command: Some("voteyes".to_string()),
            },
            VoteEntry {
                label: "Vote NO".to_string(),
                command: Some("voteno".to_string()),
            },
            VoteEntry {
                label: "Vote:     Started".to_string(),
                command: None,
            },
            VoteEntry {
                label: status.to_string(),
                command: None,
            },
        ]
    }

    /// `capture()` / `restore()` (`vote.ts`).
    pub fn capture(&self) -> Option<f64> {
        self.started_at
    }

    /// `restore()` (`vote.ts`): nullable finite `startedAt`.
    pub fn restore(&mut self, saved: Option<f64>) -> Result<(), String> {
        if let Some(at) = saved {
            if !at.is_finite() {
                return Err("non-finite startedAt".to_string());
            }
        }
        self.started_at = saved;
        Ok(())
    }

    /// `frame` tally decision (`vote.ts`).
    ///
    /// Sessions longer than 30s end; the result line and the pass/fail
    /// decision follow `yes`/`no`/`abstained` ballot bits. Returns
    /// `true` when the vote passes (host calls `endLevel`).
    /// `ballots` are the connected `extraFlags` values.
    pub fn frame(&mut self, now: f64, ballots: &[i32]) -> Vec<String> {
        if self.started_at.is_none() || now <= self.started_at.unwrap() + SESSION_SECONDS {
            return Vec::new();
        }
        self.started_at = None;
        let (yes, no) = Self::tally(ballots);
        let abstained = ballots.len().saturating_sub(yes + no);
        let mut lines = vec![
            "Vote session has ended\n".to_string(),
            format!("VOTE RESULT: YES:{yes}  NO:{no}  Abstained:{abstained}\n"),
        ];
        let total = yes + no;
        if total < 2 {
            lines.push("Vote Fails: you need at least 2 ballots cast!\n".to_string());
            return lines;
        }
        let mut percentage = (yes * 100) / total;
        if (yes * 100) % total > total >> 1 {
            percentage += 1;
        }
        if percentage < 75 {
            lines.push(format!(
                "Vote Fails with {} percent majority\n",
                100 - percentage
            ));
        } else {
            lines.push(format!(
                "Vote to skip level Passes with {percentage} percent majority\n"
            ));
        }
        lines
    }

    /// Whether `frame` over `ballots` passes (host calls `endLevel`).
    pub fn passes(&self, ballots: &[i32]) -> bool {
        let (yes, no) = Self::tally(ballots);
        let total = yes + no;
        if total < 2 {
            return false;
        }
        let mut percentage = (yes * 100) / total;
        if (yes * 100) % total > total >> 1 {
            percentage += 1;
        }
        percentage >= 75
    }

    // -----------------------------------------------------------------
    // Live host wiring (`LmctfVote` print + end-level orchestration).
    // Ballots live in `LmctfPlayerState::extraFlags`; the host seam
    // carries prints, sounds, menus and the winning `endLevel`.
    // -----------------------------------------------------------------

    /// Connected `player`-classname actors (`players()` in `vote.ts`).
    pub fn vote_players(
        host: &impl crate::q2_mp_ctf::Q2MpHost,
        states: &std::collections::HashMap<quake_contracts::identity::ActorId, crate::q2_lmctf_types::LmctfPlayerState>,
    ) -> Vec<quake_contracts::identity::ActorId> {
        states
            .keys()
            .filter(|actor| {
                host.player_connected(actor)
                    && host.entity(actor).map(|s| s.classname == "player").unwrap_or(false)
            })
            .cloned()
            .collect()
    }

    fn menu_entries(&self, ballot: i32) -> Vec<(String, Option<String>)> {
        self.menu(ballot)
            .into_iter()
            .map(|entry| (entry.label, entry.command))
            .collect()
    }

    pub fn menu_host(
        &self,
        host: &mut impl crate::q2_mp_ctf::Q2MpHost,
        states: &std::collections::HashMap<quake_contracts::identity::ActorId, crate::q2_lmctf_types::LmctfPlayerState>,
        actor: &quake_contracts::identity::ActorId,
    ) {
        let ballot = states.get(actor).map(|s| s.extra_flags).unwrap_or(0);
        host.emit_menu_lmctf(actor, "LMCTF Vote Menu", &self.menu_entries(ballot));
    }

    /// `start` with prints + sound + menu.
    pub fn start_host(
        &mut self,
        host: &mut impl crate::q2_mp_ctf::Q2MpHost,
        states: &mut std::collections::HashMap<quake_contracts::identity::ActorId, crate::q2_lmctf_types::LmctfPlayerState>,
        actor: &quake_contracts::identity::ActorId,
    ) {
        let players = Self::vote_players(host, states);
        if self.started_at.is_none() {
            for player in &players {
                if let Some(state) = states.get_mut(player) {
                    state.extra_flags &= !BALLOT_MASK;
                }
            }
        }
        if players.len() < 4 {
            host.print("You need at least four players on the server to initiate a vote\n", Some(actor), "high");
        } else if self.started_at.is_some() {
            host.print("Vote has already been started\n", Some(actor), "high");
        } else {
            self.started_at = Some(host.now());
            if let Some(state) = states.get_mut(actor) {
                state.extra_flags |= BALLOT_YES;
            }
            let name = host.player_name(actor);
            host.print(&format!("{} started vote to skip level.\n", name), None, "high");
            if host.entity(actor).is_some() {
                host.entity_sound(actor, "misc/secret.wav", 3, 1.0, 0);
            }
        }
        self.menu_host(host, states, actor);
    }

    /// `ballot` with prints + menu.
    pub fn ballot_host(
        &mut self,
        host: &mut impl crate::q2_mp_ctf::Q2MpHost,
        states: &mut std::collections::HashMap<quake_contracts::identity::ActorId, crate::q2_lmctf_types::LmctfPlayerState>,
        actor: &quake_contracts::identity::ActorId,
        yes: bool,
    ) {
        if self.started_at.is_none() {
            host.print("A vote has not been initiated.\n", Some(actor), "high");
            self.menu_host(host, states, actor);
            return;
        }
        if let Some(state) = states.get_mut(actor) {
            state.extra_flags = (state.extra_flags & !BALLOT_MASK) | if yes { BALLOT_YES } else { BALLOT_NO };
        }
        host.print(&format!("You have voted {}\n", if yes { "YES" } else { "NO" }), Some(actor), "high");
        self.menu_host(host, states, actor);
    }

    /// `frame` with prints; a passed vote ends the level.
    pub fn frame_host(
        &mut self,
        host: &mut impl crate::q2_mp_ctf::Q2MpHost,
        states: &std::collections::HashMap<quake_contracts::identity::ActorId, crate::q2_lmctf_types::LmctfPlayerState>,
    ) {
        let Some(started) = self.started_at else { return; };
        if host.now() <= started + SESSION_SECONDS {
            return;
        }
        self.started_at = None;
        host.print("Vote session has ended\n", None, "high");
        let ballots: Vec<i32> = Self::vote_players(host, states)
            .iter()
            .map(|actor| states.get(actor).map(|s| s.extra_flags).unwrap_or(0))
            .collect();
        let (yes, no) = Self::tally(&ballots);
        let abstained = ballots.len().saturating_sub(yes + no);
        host.print(&format!("VOTE RESULT: YES:{}  NO:{}  Abstained:{}\n", yes, no, abstained), None, "high");
        let total = yes + no;
        if total < 2 {
            host.print("Vote Fails: you need at least 2 ballots cast!\n", None, "high");
            return;
        }
        let mut percentage = (yes * 100) / total;
        if (yes * 100) % total > total >> 1 {
            percentage += 1;
        }
        if percentage < 75 {
            host.print(&format!("Vote Fails with {} percent majority\n", 100 - percentage), None, "high");
        } else {
            host.print(&format!("Vote to skip level Passes with {} percent majority\n", percentage), None, "high");
            host.end_level(None);
        }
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

    #[test]
    fn menu_frame_and_capture() {
        let vote = LmctfVote::new();
        assert_eq!(vote.menu(0).len(), 2);
        assert_eq!(vote.menu(0)[0].command.as_deref(), Some("lmctf-vote skip"));
        let mut vote = LmctfVote::new();
        let mut ballot = 0i32;
        vote.start(4, 0.0, &mut ballot).unwrap();
        let live = vote.menu(0);
        assert_eq!(live.len(), 4);
        assert_eq!(live[3].label, "You have not voted");
        assert_eq!(vote.menu(64)[3].label, "You have voted YES");
        assert_eq!(vote.menu(128)[3].label, "You have voted NO");
        // Not expired.
        assert!(vote.frame(30.0, &[64, 64, 128, 0]).is_empty());
        // Expired: 2 YES + 1 NO of 3 cast → 67% fails.
        let lines = vote.frame(31.0, &[64, 64, 128, 0]);
        assert_eq!(lines[0], "Vote session has ended\n");
        assert_eq!(lines[1], "VOTE RESULT: YES:2  NO:1  Abstained:1\n");
        assert_eq!(lines[2], "Vote Fails with 33 percent majority\n");
        assert!(!vote.active());
        assert!(!LmctfVote::new().passes(&[64, 64, 128, 0]));
        assert!(LmctfVote::new().passes(&[64, 64, 64, 128]));
        assert!(!LmctfVote::new().passes(&[64, 0, 0, 0]));
        let mut vote = LmctfVote::new();
        let mut ballot = 0i32;
        vote.start(4, 1.5, &mut ballot).unwrap();
        let saved = vote.capture();
        let mut restored = LmctfVote::new();
        assert!(restored.restore(saved).is_ok());
        assert_eq!(restored.capture(), saved);
        assert!(restored.restore(Some(f64::INFINITY)).is_err());
    }
}
