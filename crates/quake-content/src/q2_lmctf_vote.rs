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

/// LMCTF vote types (`lmctf60/g_vote.c:14, 49, 72, 95`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LmctfVoteKind {
    #[default]
    Skip,
    JumpLevel,
    RefPlayer,
}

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
    pub kind: LmctfVoteKind,
}

impl LmctfVote {
    pub fn new() -> Self {
        Self::default()
    }

    /// `start` (`Vote_Skip_Level`): needs four connected players and no active vote.
    pub fn start(
        &mut self,
        player_count: usize,
        now: f64,
        actor_ballot: &mut i32,
    ) -> Result<bool, String> {
        self.start_kind(LmctfVoteKind::Skip, player_count, now, actor_ballot)
    }

    /// `Vote_Jump_Level` (`g_vote.c:59-80`).
    pub fn start_jump_level(
        &mut self,
        player_count: usize,
        now: f64,
        actor_ballot: &mut i32,
    ) -> Result<bool, String> {
        self.start_kind(LmctfVoteKind::JumpLevel, player_count, now, actor_ballot)
    }

    /// `Vote_Ref_Player` (`g_vote.c:82-103`).
    pub fn start_ref_player(
        &mut self,
        player_count: usize,
        now: f64,
        actor_ballot: &mut i32,
    ) -> Result<bool, String> {
        self.start_kind(LmctfVoteKind::RefPlayer, player_count, now, actor_ballot)
    }

    /// Start a vote of `kind` (`Skip`, `JumpLevel`, or `RefPlayer`).
    pub fn start_kind(
        &mut self,
        kind: LmctfVoteKind,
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
        self.kind = kind;
        *actor_ballot = (*actor_ballot & !BALLOT_NO) | BALLOT_YES;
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
        self.started_at.is_some_and(|started| now > started + 30.0)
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

    /// `menu(actor)`: idle ballot (`Vote_Menu`, `g_vote.c:214-219`) vs live YES/NO/start status lines.
    pub fn menu(&self, ballot: i32) -> Vec<VoteEntry> {
        if self.started_at.is_none() {
            return vec![
                VoteEntry {
                    label: "Skip to next map".to_string(),
                    command: Some("lmctf-vote skip".to_string()),
                },
                VoteEntry {
                    label: "Jump to specific map".to_string(),
                    command: Some("lmctf-vote jump".to_string()),
                },
                VoteEntry {
                    label: "Referee a player".to_string(),
                    command: Some("lmctf-vote ref".to_string()),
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
            match self.kind {
                LmctfVoteKind::Skip => {
                    lines.push(format!(
                        "Vote to skip level Passes with {percentage} percent majority\n"
                    ));
                }
                LmctfVoteKind::JumpLevel => {
                    lines.push(format!(
                        "Vote to goto level Passes with {percentage} percent majority\n"
                    ));
                    lines.push("Too bad this feature is not done yet :P\n".to_string());
                }
                LmctfVoteKind::RefPlayer => {
                    lines.push(format!(
                        "Vote to ref player Passes with {percentage} percent majority\n"
                    ));
                    lines.push("Too bad this feature is not done yet :P\n".to_string());
                }
            }
        }
        self.kind = LmctfVoteKind::Skip;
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
        states: &std::collections::HashMap<
            quake_contracts::identity::ActorId,
            crate::q2_lmctf_types::LmctfPlayerState,
        >,
    ) -> Vec<quake_contracts::identity::ActorId> {
        states
            .keys()
            .filter(|actor| {
                host.player_connected(actor)
                    && host
                        .entity(actor)
                        .map(|s| s.classname == "player")
                        .unwrap_or(false)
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
        states: &std::collections::HashMap<
            quake_contracts::identity::ActorId,
            crate::q2_lmctf_types::LmctfPlayerState,
        >,
        actor: &quake_contracts::identity::ActorId,
    ) {
        let ballot = states.get(actor).map(|s| s.extra_flags).unwrap_or(0);
        host.emit_menu_lmctf(actor, "LMCTF Vote Menu", &self.menu_entries(ballot));
    }

    /// `start` (`Vote_Skip_Level`) with prints + sound + menu.
    pub fn start_host(
        &mut self,
        host: &mut impl crate::q2_mp_ctf::Q2MpHost,
        states: &mut std::collections::HashMap<
            quake_contracts::identity::ActorId,
            crate::q2_lmctf_types::LmctfPlayerState,
        >,
        actor: &quake_contracts::identity::ActorId,
    ) {
        self.start_kind_host(LmctfVoteKind::Skip, host, states, actor);
    }

    /// `Vote_Jump_Level` (`g_vote.c:59-80`) with prints + sound + menu.
    pub fn start_jump_level_host(
        &mut self,
        host: &mut impl crate::q2_mp_ctf::Q2MpHost,
        states: &mut std::collections::HashMap<
            quake_contracts::identity::ActorId,
            crate::q2_lmctf_types::LmctfPlayerState,
        >,
        actor: &quake_contracts::identity::ActorId,
    ) {
        self.start_kind_host(LmctfVoteKind::JumpLevel, host, states, actor);
    }

    /// `Vote_Ref_Player` (`g_vote.c:82-103`) with prints + sound + menu.
    pub fn start_ref_player_host(
        &mut self,
        host: &mut impl crate::q2_mp_ctf::Q2MpHost,
        states: &mut std::collections::HashMap<
            quake_contracts::identity::ActorId,
            crate::q2_lmctf_types::LmctfPlayerState,
        >,
        actor: &quake_contracts::identity::ActorId,
    ) {
        self.start_kind_host(LmctfVoteKind::RefPlayer, host, states, actor);
    }

    /// Start any LMCTF vote type with prints + sound + menu (`g_vote.c:36-103`).
    pub fn start_kind_host(
        &mut self,
        kind: LmctfVoteKind,
        host: &mut impl crate::q2_mp_ctf::Q2MpHost,
        states: &mut std::collections::HashMap<
            quake_contracts::identity::ActorId,
            crate::q2_lmctf_types::LmctfPlayerState,
        >,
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
            host.print(
                "You need at least four players on the server to initiate a vote\n",
                Some(actor),
                "high",
            );
        } else if self.started_at.is_some() {
            host.print("Vote has already been started\n", Some(actor), "high");
        } else {
            self.started_at = Some(host.now());
            self.kind = kind;
            if let Some(state) = states.get_mut(actor) {
                state.extra_flags = (state.extra_flags & !BALLOT_NO) | BALLOT_YES;
            }
            let name = host.player_name(actor);
            let msg = match kind {
                LmctfVoteKind::Skip => format!("{name} started vote to skip level.\n"),
                LmctfVoteKind::JumpLevel => {
                    format!("{name} started vote to jump to specific level.\n")
                }
                LmctfVoteKind::RefPlayer => {
                    format!("{name} started vote to referee a player.\n")
                }
            };
            host.print(&msg, None, "high");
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
        states: &mut std::collections::HashMap<
            quake_contracts::identity::ActorId,
            crate::q2_lmctf_types::LmctfPlayerState,
        >,
        actor: &quake_contracts::identity::ActorId,
        yes: bool,
    ) {
        if self.started_at.is_none() {
            host.print("A vote has not been initiated.\n", Some(actor), "high");
            self.menu_host(host, states, actor);
            return;
        }
        if let Some(state) = states.get_mut(actor) {
            state.extra_flags =
                (state.extra_flags & !BALLOT_MASK) | if yes { BALLOT_YES } else { BALLOT_NO };
        }
        host.print(
            &format!("You have voted {}\n", if yes { "YES" } else { "NO" }),
            Some(actor),
            "high",
        );
        self.menu_host(host, states, actor);
    }

    /// `frame` with prints; a passed vote ends the level.
    pub fn frame_host(
        &mut self,
        host: &mut impl crate::q2_mp_ctf::Q2MpHost,
        states: &std::collections::HashMap<
            quake_contracts::identity::ActorId,
            crate::q2_lmctf_types::LmctfPlayerState,
        >,
    ) {
        let Some(started) = self.started_at else {
            return;
        };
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
        host.print(
            &format!(
                "VOTE RESULT: YES:{}  NO:{}  Abstained:{}\n",
                yes, no, abstained
            ),
            None,
            "high",
        );
        let total = yes + no;
        if total < 2 {
            host.print(
                "Vote Fails: you need at least 2 ballots cast!\n",
                None,
                "high",
            );
            return;
        }
        let mut percentage = (yes * 100) / total;
        if (yes * 100) % total > total >> 1 {
            percentage += 1;
        }
        if percentage < 75 {
            host.print(
                &format!("Vote Fails with {} percent majority\n", 100 - percentage),
                None,
                "high",
            );
        } else {
            match self.kind {
                LmctfVoteKind::Skip => {
                    host.print(
                        &format!(
                            "Vote to skip level Passes with {} percent majority\n",
                            percentage
                        ),
                        None,
                        "high",
                    );
                    host.end_level(None);
                }
                LmctfVoteKind::JumpLevel => {
                    host.print(
                        &format!(
                            "Vote to goto level Passes with {} percent majority\n",
                            percentage
                        ),
                        None,
                        "high",
                    );
                    host.print("Too bad this feature is not done yet :P\n", None, "high");
                }
                LmctfVoteKind::RefPlayer => {
                    host.print(
                        &format!(
                            "Vote to ref player Passes with {} percent majority\n",
                            percentage
                        ),
                        None,
                        "high",
                    );
                    host.print("Too bad this feature is not done yet :P\n", None, "high");
                }
            }
        }
        self.kind = LmctfVoteKind::Skip;
    }
}
