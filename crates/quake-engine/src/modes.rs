// SPDX-License-Identifier: GPL-2.0-or-later
//! Composable game-mode and objective controllers.
//!
//! Zero game-family enums or exclusive mode switches: any combination of
//! `Campaign`, `Coop`, `DeathmatchFfa`, `Tourney1v1`, `TwoFlagCtf`,
//! `OneFlagCtf`, `ThreewaveCtf`, `Lmctf`, `Obelisk`, `Harvester`,
//! `HunterTag`, `Deathball`, and `Horde` controllers can run alone (1:1 parity
//! with `../qsrc`) OR simultaneously inside ONE [`ObjectivePipeline`] in the
//! same world and tick!

use std::collections::{BTreeMap, VecDeque};

use quake_content::horde_squads::horde_squad;
use quake_content::q2_lmctf_match::{
    compute_lmctf_mvps, LmctfMatch, LmctfMvpAwards, LmctfMvpCandidate, MatchPhase,
};
use quake_content::q2_missionpack_modes::{
    tag_damage, tag_respawn, tag_score, DEATHBALL_FLAGS, DEATHBALL_STOP, TAG_QUAD_FRAGS,
};
use quake_content::q3_team::{other_team, TEAM_BLUE, TEAM_RED};

use crate::contracts::EntityId;

/// Exact `SPECTATOR_SCOREBOARD` enum value from `quake-iii-arena/code/game/g_local.h:191`.
pub const SPECTATOR_SCOREBOARD: u8 = 3;

/// Exact Q3 Team Arena Obelisk defaults (`quake-iii-arena/code/game/g_main.c:163-166`).
pub const OBELISK_DEFAULT_HEALTH: i32 = 2500;
pub const OBELISK_REGEN_AMOUNT: i32 = 15;
pub const OBELISK_REGEN_PERIOD_SECS: f32 = 1.0;
pub const OBELISK_RESPAWN_DELAY_SECS: f32 = 10.0;

// ---------------------------------------------------------------------------
// Unified Composable Objective Controller Trait & Events
// ---------------------------------------------------------------------------

/// Team identifier shared across team objective controllers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TeamSide {
    #[default]
    Neutral = 0,
    Red = 1,
    Blue = 2,
}

impl TeamSide {
    pub const fn to_q3_i32(self) -> i32 {
        match self {
            Self::Neutral => 0,
            Self::Red => TEAM_RED,
            Self::Blue => TEAM_BLUE,
        }
    }

    pub fn opponent(self) -> Self {
        match other_team(self.to_q3_i32()) {
            TEAM_RED => Self::Red,
            TEAM_BLUE => Self::Blue,
            _ => Self::Neutral,
        }
    }
}

/// Gameplay events broadcast to every active `ObjectiveController` in the pipeline.
#[derive(Clone, Debug, PartialEq)]
pub enum ModeEvent {
    PlayerJoined {
        player: EntityId,
        team: TeamSide,
    },
    PlayerDisconnected {
        player: EntityId,
    },
    Kill {
        attacker: Option<EntityId>,
        victim: EntityId,
        victim_team: TeamSide,
        attacker_team: TeamSide,
        victim_is_monster: bool,
    },
    FlagTouched {
        player: EntityId,
        player_team: TeamSide,
        flag_team: TeamSide,
    },
    FlagDropped {
        player: EntityId,
        flag_team: TeamSide,
    },
    ObeliskDamaged {
        obelisk_team: TeamSide,
        attacker: EntityId,
        attacker_team: TeamSide,
        damage: i32,
    },
    SkullPickedUp {
        player: EntityId,
        player_team: TeamSide,
        skull_team: TeamSide,
    },
    SkullDeposited {
        player: EntityId,
        player_team: TeamSide,
    },
    TagTokenPickedUp {
        player: EntityId,
    },
    TagTokenDropped {
        in_water: bool,
    },
    BallPickedUp {
        player: EntityId,
        team: TeamSide,
    },
    BallScored {
        scorer: EntityId,
        scoring_team: TeamSide,
    },
    CampaignGoalCompleted,
    CampaignSecretFound,
    MapExitTriggered {
        next_map: String,
    },
    WaveMonsterKilled {
        monster: EntityId,
    },
    VoteCast {
        voter: EntityId,
        yes: bool,
    },
    RadioMessage {
        sender: EntityId,
        team: TeamSide,
        clip: String,
    },
}

/// Directives emitted by objective controllers for the unified engine to execute.
#[derive(Clone, Debug, PartialEq)]
pub enum ModeDirective {
    AwardPlayerScore {
        player: EntityId,
        delta: i32,
        reason: &'static str,
    },
    AwardTeamScore {
        team: TeamSide,
        delta: i32,
        reason: &'static str,
    },
    Announce {
        text: String,
    },
    PlaySound {
        sound: String,
    },
    TriggerIntermission {
        reason: &'static str,
    },
    ChangeMap {
        map: String,
    },
    SetSpectatorState {
        player: EntityId,
        spectator_state: u8,
    },
    SpawnHordeWave {
        wave_number: u32,
        spawns: Vec<&'static str>,
    },
    GrantQuad {
        player: EntityId,
        duration_secs: f32,
    },
    EquipRailgunShootout,
    FlagStateChanged {
        flag_team: TeamSide,
        status: FlagStatus,
    },
    ObeliskDestroyed {
        destroyed_team: TeamSide,
        scoring_team: TeamSide,
    },
    VoteResolved {
        passed: bool,
        proposal: String,
    },
    TeamRadio {
        team: TeamSide,
        sender: EntityId,
        clip: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagStatus {
    AtBase,
    Carried(EntityId),
    Dropped { return_at: i64 },
}

/// Composable objective controller trait.
pub trait ObjectiveController {
    fn id(&self) -> &'static str;
    fn on_event(&mut self, event: &ModeEvent, now: f32, out: &mut Vec<ModeDirective>);
    fn tick(&mut self, dt: f32, now: f32, out: &mut Vec<ModeDirective>);
}

/// Composable pipeline holding ANY number of simultaneous objective controllers!
#[derive(Default)]
pub struct ObjectivePipeline {
    controllers: Vec<Box<dyn ObjectiveController>>,
    pub sim_time: f32,
}

impl ObjectivePipeline {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add<C: ObjectiveController + 'static>(&mut self, controller: C) {
        self.controllers.push(Box::new(controller));
    }

    pub fn controller_ids(&self) -> Vec<&'static str> {
        self.controllers.iter().map(|c| c.id()).collect()
    }

    pub fn dispatch(&mut self, event: &ModeEvent) -> Vec<ModeDirective> {
        let mut out = Vec::new();
        for c in &mut self.controllers {
            c.on_event(event, self.sim_time, &mut out);
        }
        out
    }

    pub fn step(&mut self, dt: f32) -> Vec<ModeDirective> {
        self.sim_time += dt;
        let mut out = Vec::new();
        for c in &mut self.controllers {
            c.tick(dt, self.sim_time, &mut out);
        }
        out
    }
}

// ---------------------------------------------------------------------------
// 1. Campaign Controller
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct CampaignController {
    pub total_monsters: u32,
    pub killed_monsters: u32,
    pub total_secrets: u32,
    pub found_secrets: u32,
    pub total_goals: u32,
    pub found_goals: u32,
    pub exited: bool,
}

impl ObjectiveController for CampaignController {
    fn id(&self) -> &'static str {
        "campaign"
    }

    fn on_event(&mut self, event: &ModeEvent, _now: f32, out: &mut Vec<ModeDirective>) {
        match event {
            ModeEvent::Kill {
                victim_is_monster: true,
                ..
            } => {
                self.killed_monsters += 1;
            }
            ModeEvent::CampaignSecretFound => {
                self.found_secrets += 1;
            }
            ModeEvent::CampaignGoalCompleted => {
                self.found_goals += 1;
            }
            ModeEvent::MapExitTriggered { next_map } => {
                self.exited = true;
                out.push(ModeDirective::TriggerIntermission {
                    reason: "campaign_exit",
                });
                out.push(ModeDirective::ChangeMap {
                    map: next_map.clone(),
                });
            }
            _ => {}
        }
    }

    fn tick(&mut self, _dt: f32, _now: f32, _out: &mut Vec<ModeDirective>) {}
}

// ---------------------------------------------------------------------------
// 2. Coop Controller
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct CoopController {
    pub weapon_stay: bool,
    pub shared_keys: bool,
    pub players: Vec<EntityId>,
    pub monster_kills: u32,
}

impl Default for CoopController {
    fn default() -> Self {
        Self {
            weapon_stay: true,
            shared_keys: true,
            players: Vec::new(),
            monster_kills: 0,
        }
    }
}

impl ObjectiveController for CoopController {
    fn id(&self) -> &'static str {
        "coop"
    }

    fn on_event(&mut self, event: &ModeEvent, _now: f32, out: &mut Vec<ModeDirective>) {
        match event {
            ModeEvent::PlayerJoined { player, .. } => {
                if !self.players.contains(player) {
                    self.players.push(*player);
                }
            }
            ModeEvent::PlayerDisconnected { player } => {
                self.players.retain(|p| p != player);
            }
            ModeEvent::Kill {
                attacker: Some(att),
                victim_is_monster: true,
                ..
            } => {
                self.monster_kills += 1;
                out.push(ModeDirective::AwardPlayerScore {
                    player: *att,
                    delta: 1,
                    reason: "coop_monster_kill",
                });
            }
            _ => {}
        }
    }

    fn tick(&mut self, _dt: f32, _now: f32, _out: &mut Vec<ModeDirective>) {}
}

// ---------------------------------------------------------------------------
// 3. Deathmatch FFA Controller
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct DeathmatchFfaController {
    pub frag_limit: i32,
    pub time_limit_secs: f32,
    pub scores: BTreeMap<EntityId, i32>,
    pub finished: bool,
}

impl DeathmatchFfaController {
    pub fn new(frag_limit: i32, time_limit_secs: f32) -> Self {
        Self {
            frag_limit,
            time_limit_secs,
            scores: BTreeMap::new(),
            finished: false,
        }
    }
}

impl ObjectiveController for DeathmatchFfaController {
    fn id(&self) -> &'static str {
        "deathmatch_ffa"
    }

    fn on_event(&mut self, event: &ModeEvent, _now: f32, out: &mut Vec<ModeDirective>) {
        if self.finished {
            return;
        }
        if let ModeEvent::Kill {
            attacker,
            victim,
            victim_is_monster: false,
            ..
        } = event
        {
            match attacker {
                Some(att) if *att != *victim => {
                    let s = self.scores.entry(*att).or_insert(0);
                    *s += 1;
                    out.push(ModeDirective::AwardPlayerScore {
                        player: *att,
                        delta: 1,
                        reason: "ffa_frag",
                    });
                    if self.frag_limit > 0 && *s >= self.frag_limit {
                        self.finished = true;
                        out.push(ModeDirective::TriggerIntermission {
                            reason: "fraglimit_hit",
                        });
                    }
                }
                _ => {
                    let s = self.scores.entry(*victim).or_insert(0);
                    *s -= 1;
                    out.push(ModeDirective::AwardPlayerScore {
                        player: *victim,
                        delta: -1,
                        reason: "ffa_suicide",
                    });
                }
            }
        }
    }

    fn tick(&mut self, _dt: f32, now: f32, out: &mut Vec<ModeDirective>) {
        if !self.finished && self.time_limit_secs > 0.0 && now >= self.time_limit_secs {
            self.finished = true;
            out.push(ModeDirective::TriggerIntermission {
                reason: "timelimit_hit",
            });
        }
    }
}

// ---------------------------------------------------------------------------
// 4. Tourney 1v1 Controller (`SPECTATOR_SCOREBOARD == 3` + Win/Loss Queue)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Tourney1v1Controller {
    pub frag_limit: i32,
    pub active_duelists: Vec<EntityId>,
    pub spectator_queue: VecDeque<EntityId>,
    pub scores: BTreeMap<EntityId, i32>,
    pub match_finished: bool,
}

impl Tourney1v1Controller {
    pub fn new(frag_limit: i32) -> Self {
        Self {
            frag_limit,
            active_duelists: Vec::new(),
            spectator_queue: VecDeque::new(),
            scores: BTreeMap::new(),
            match_finished: false,
        }
    }

    /// Rotates loser to back of spectator queue and promotes next queued challenger!
    pub fn rotate_after_match(&mut self, winner: EntityId, out: &mut Vec<ModeDirective>) {
        if let Some(loser_pos) = self.active_duelists.iter().position(|&p| p != winner) {
            let loser = self.active_duelists.remove(loser_pos);
            self.spectator_queue.push_back(loser);
            out.push(ModeDirective::SetSpectatorState {
                player: loser,
                spectator_state: SPECTATOR_SCOREBOARD,
            });
        }
        if let Some(challenger) = self.spectator_queue.pop_front() {
            self.active_duelists.push(challenger);
            out.push(ModeDirective::SetSpectatorState {
                player: challenger,
                spectator_state: 0, // SPECTATOR_NOT
            });
        }
        self.scores.clear();
        self.match_finished = false;
    }
}

impl ObjectiveController for Tourney1v1Controller {
    fn id(&self) -> &'static str {
        "tourney_1v1"
    }

    fn on_event(&mut self, event: &ModeEvent, _now: f32, out: &mut Vec<ModeDirective>) {
        match event {
            ModeEvent::PlayerJoined { player, .. } => {
                if self.active_duelists.len() < 2 {
                    self.active_duelists.push(*player);
                    out.push(ModeDirective::SetSpectatorState {
                        player: *player,
                        spectator_state: 0,
                    });
                } else {
                    self.spectator_queue.push_back(*player);
                    out.push(ModeDirective::SetSpectatorState {
                        player: *player,
                        spectator_state: SPECTATOR_SCOREBOARD,
                    });
                }
            }
            ModeEvent::PlayerDisconnected { player } => {
                self.active_duelists.retain(|p| p != player);
                self.spectator_queue.retain(|p| p != player);
                if self.active_duelists.len() < 2 {
                    if let Some(next) = self.spectator_queue.pop_front() {
                        self.active_duelists.push(next);
                        out.push(ModeDirective::SetSpectatorState {
                            player: next,
                            spectator_state: 0,
                        });
                    }
                }
            }
            ModeEvent::Kill {
                attacker: Some(att),
                victim,
                victim_is_monster: false,
                ..
            } if !self.match_finished && *att != *victim => {
                let s = self.scores.entry(*att).or_insert(0);
                *s += 1;
                out.push(ModeDirective::AwardPlayerScore {
                    player: *att,
                    delta: 1,
                    reason: "tourney_frag",
                });
                if self.frag_limit > 0 && *s >= self.frag_limit {
                    self.match_finished = true;
                    out.push(ModeDirective::TriggerIntermission {
                        reason: "tourney_complete",
                    });
                    self.rotate_after_match(*att, out);
                }
            }
            _ => {}
        }
    }

    fn tick(&mut self, _dt: f32, _now: f32, _out: &mut Vec<ModeDirective>) {}
}

// ---------------------------------------------------------------------------
// 5. Two-Flag CTF, 6. One-Flag CTF, & 7. Threewave CTF Controllers
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct TwoFlagCtfController {
    pub capture_limit: i32,
    pub auto_return_secs: f32,
    pub red_flag: FlagStatus,
    pub blue_flag: FlagStatus,
    pub red_score: i32,
    pub blue_score: i32,
}

impl TwoFlagCtfController {
    pub fn new(capture_limit: i32, auto_return_secs: f32) -> Self {
        Self {
            capture_limit,
            auto_return_secs,
            red_flag: FlagStatus::AtBase,
            blue_flag: FlagStatus::AtBase,
            red_score: 0,
            blue_score: 0,
        }
    }
}

impl ObjectiveController for TwoFlagCtfController {
    fn id(&self) -> &'static str {
        "two_flag_ctf"
    }

    fn on_event(&mut self, event: &ModeEvent, now: f32, out: &mut Vec<ModeDirective>) {
        match event {
            ModeEvent::FlagTouched {
                player,
                player_team,
                flag_team,
            } => {
                if *player_team == *flag_team {
                    // Own flag: return if dropped, or capture if carrying enemy flag at base!
                    let (own, enemy) = match *player_team {
                        TeamSide::Red => (&mut self.red_flag, &mut self.blue_flag),
                        TeamSide::Blue => (&mut self.blue_flag, &mut self.red_flag),
                        TeamSide::Neutral => return,
                    };
                    if matches!(*own, FlagStatus::Dropped { .. }) {
                        *own = FlagStatus::AtBase;
                        out.push(ModeDirective::FlagStateChanged {
                            flag_team: *flag_team,
                            status: FlagStatus::AtBase,
                        });
                        out.push(ModeDirective::AwardPlayerScore {
                            player: *player,
                            delta: 1,
                            reason: "ctf_flag_return",
                        });
                        out.push(ModeDirective::PlaySound {
                            sound: "sound/teamplay/flagreturn_yourteam.wav".to_string(),
                        });
                    } else if *own == FlagStatus::AtBase && *enemy == FlagStatus::Carried(*player) {
                        *enemy = FlagStatus::AtBase;
                        let score_ref = if *player_team == TeamSide::Red {
                            &mut self.red_score
                        } else {
                            &mut self.blue_score
                        };
                        *score_ref += 1;
                        out.push(ModeDirective::FlagStateChanged {
                            flag_team: player_team.opponent(),
                            status: FlagStatus::AtBase,
                        });
                        out.push(ModeDirective::AwardTeamScore {
                            team: *player_team,
                            delta: 1,
                            reason: "ctf_capture",
                        });
                        out.push(ModeDirective::AwardPlayerScore {
                            player: *player,
                            delta: 5,
                            reason: "ctf_capture",
                        });
                        out.push(ModeDirective::PlaySound {
                            sound: "sound/teamplay/flagcapture_yourteam.wav".to_string(),
                        });
                        if self.capture_limit > 0 && *score_ref >= self.capture_limit {
                            out.push(ModeDirective::TriggerIntermission {
                                reason: "capturelimit_hit",
                            });
                        }
                    }
                } else {
                    // Enemy flag: pick up if at base or dropped
                    let enemy = match *flag_team {
                        TeamSide::Red => &mut self.red_flag,
                        TeamSide::Blue => &mut self.blue_flag,
                        TeamSide::Neutral => return,
                    };
                    if !matches!(*enemy, FlagStatus::Carried(_)) {
                        *enemy = FlagStatus::Carried(*player);
                        out.push(ModeDirective::FlagStateChanged {
                            flag_team: *flag_team,
                            status: FlagStatus::Carried(*player),
                        });
                        out.push(ModeDirective::PlaySound {
                            sound: "sound/teamplay/flagtaken_yourteam.wav".to_string(),
                        });
                    }
                }
            }
            ModeEvent::FlagDropped { flag_team, .. } => {
                let status = FlagStatus::Dropped {
                    return_at: ((now + self.auto_return_secs) * 1000.0) as i64,
                };
                match *flag_team {
                    TeamSide::Red => self.red_flag = status,
                    TeamSide::Blue => self.blue_flag = status,
                    TeamSide::Neutral => return,
                }
                out.push(ModeDirective::FlagStateChanged {
                    flag_team: *flag_team,
                    status,
                });
            }
            _ => {}
        }
    }

    fn tick(&mut self, _dt: f32, now: f32, out: &mut Vec<ModeDirective>) {
        let now_ms = (now * 1000.0) as i64;
        for (team, slot) in [
            (TeamSide::Red, &mut self.red_flag),
            (TeamSide::Blue, &mut self.blue_flag),
        ] {
            if let FlagStatus::Dropped { return_at } = *slot {
                if now_ms >= return_at {
                    *slot = FlagStatus::AtBase;
                    out.push(ModeDirective::FlagStateChanged {
                        flag_team: team,
                        status: FlagStatus::AtBase,
                    });
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct OneFlagCtfController {
    pub capture_limit: i32,
    pub auto_return_secs: f32,
    pub neutral_flag: FlagStatus,
    pub carrier_team: TeamSide,
    pub red_score: i32,
    pub blue_score: i32,
}

impl OneFlagCtfController {
    pub fn new(capture_limit: i32, auto_return_secs: f32) -> Self {
        Self {
            capture_limit,
            auto_return_secs,
            neutral_flag: FlagStatus::AtBase,
            carrier_team: TeamSide::Neutral,
            red_score: 0,
            blue_score: 0,
        }
    }
}

impl ObjectiveController for OneFlagCtfController {
    fn id(&self) -> &'static str {
        "one_flag_ctf"
    }

    fn on_event(&mut self, event: &ModeEvent, now: f32, out: &mut Vec<ModeDirective>) {
        match event {
            ModeEvent::FlagTouched {
                player,
                player_team,
                flag_team,
            } => {
                if *flag_team == TeamSide::Neutral {
                    if !matches!(self.neutral_flag, FlagStatus::Carried(_)) {
                        self.neutral_flag = FlagStatus::Carried(*player);
                        self.carrier_team = *player_team;
                        out.push(ModeDirective::FlagStateChanged {
                            flag_team: TeamSide::Neutral,
                            status: FlagStatus::Carried(*player),
                        });
                    }
                } else if *flag_team != *player_team
                    && self.neutral_flag == FlagStatus::Carried(*player)
                {
                    // Captured neutral white flag in enemy base!
                    self.neutral_flag = FlagStatus::AtBase;
                    self.carrier_team = TeamSide::Neutral;
                    let score_ref = if *player_team == TeamSide::Red {
                        &mut self.red_score
                    } else {
                        &mut self.blue_score
                    };
                    *score_ref += 1;
                    out.push(ModeDirective::AwardTeamScore {
                        team: *player_team,
                        delta: 1,
                        reason: "1fctf_capture",
                    });
                    out.push(ModeDirective::FlagStateChanged {
                        flag_team: TeamSide::Neutral,
                        status: FlagStatus::AtBase,
                    });
                    if self.capture_limit > 0 && *score_ref >= self.capture_limit {
                        out.push(ModeDirective::TriggerIntermission {
                            reason: "capturelimit_hit",
                        });
                    }
                }
            }
            ModeEvent::FlagDropped {
                flag_team: TeamSide::Neutral,
                ..
            } => {
                let status = FlagStatus::Dropped {
                    return_at: ((now + self.auto_return_secs) * 1000.0) as i64,
                };
                self.neutral_flag = status;
                self.carrier_team = TeamSide::Neutral;
                out.push(ModeDirective::FlagStateChanged {
                    flag_team: TeamSide::Neutral,
                    status,
                });
            }
            _ => {}
        }
    }

    fn tick(&mut self, _dt: f32, now: f32, out: &mut Vec<ModeDirective>) {
        if let FlagStatus::Dropped { return_at } = self.neutral_flag {
            if (now * 1000.0) as i64 >= return_at {
                self.neutral_flag = FlagStatus::AtBase;
                out.push(ModeDirective::FlagStateChanged {
                    flag_team: TeamSide::Neutral,
                    status: FlagStatus::AtBase,
                });
            }
        }
    }
}

/// Threewave CTF (Q1/Q2): `15s` flag auto-return, 4 Runes/Techs, capture & carrier-kill bonuses.
#[derive(Clone, Debug)]
pub struct ThreewaveCtfController {
    pub inner: TwoFlagCtfController,
    pub runes_enabled: bool,
    pub grapple_enabled: bool,
}

impl ThreewaveCtfController {
    pub fn new(capture_limit: i32) -> Self {
        Self {
            inner: TwoFlagCtfController::new(capture_limit, 15.0),
            runes_enabled: true,
            grapple_enabled: true,
        }
    }
}

impl ObjectiveController for ThreewaveCtfController {
    fn id(&self) -> &'static str {
        "threewave_ctf"
    }

    fn on_event(&mut self, event: &ModeEvent, now: f32, out: &mut Vec<ModeDirective>) {
        if let ModeEvent::Kill {
            attacker: Some(att),
            victim,
            ..
        } = event
        {
            if self.inner.red_flag == FlagStatus::Carried(*victim)
                || self.inner.blue_flag == FlagStatus::Carried(*victim)
            {
                out.push(ModeDirective::AwardPlayerScore {
                    player: *att,
                    delta: 2,
                    reason: "threewave_carrier_kill",
                });
            }
        }
        self.inner.on_event(event, now, out);
    }

    fn tick(&mut self, dt: f32, now: f32, out: &mut Vec<ModeDirective>) {
        self.inner.tick(dt, now, out);
    }
}

// ---------------------------------------------------------------------------
// 8. LMCTF 6.0 Controller (Railgun Shootout, Match Timer, Voting, Radio, MVPs)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct LmctfController {
    pub ctf: TwoFlagCtfController,
    pub match_state: LmctfMatch,
    pub active_vote: Option<LmctfVoteState>,
    pub mvp_candidates: Vec<LmctfMvpCandidate>,
}

#[derive(Clone, Debug)]
pub struct LmctfVoteState {
    pub proposal: String,
    pub yes_votes: usize,
    pub no_votes: usize,
    pub required_voters: usize,
    pub expires_at: f32,
}

impl LmctfController {
    pub fn new(capture_limit: i32) -> Self {
        Self {
            ctf: TwoFlagCtfController::new(capture_limit, 30.0),
            match_state: LmctfMatch::new(),
            active_vote: None,
            mvp_candidates: Vec::new(),
        }
    }

    pub fn start_shootout(&mut self, railtime_secs: f64, now: f32, out: &mut Vec<ModeDirective>) {
        self.match_state
            .start_railgun_shootout(railtime_secs, now as f64);
        out.push(ModeDirective::EquipRailgunShootout);
        out.push(ModeDirective::Announce {
            text: "Railgun Shootout Overtime!".to_string(),
        });
    }

    pub fn start_vote(&mut self, proposal: impl Into<String>, required_voters: usize, now: f32) {
        self.active_vote = Some(LmctfVoteState {
            proposal: proposal.into(),
            yes_votes: 0,
            no_votes: 0,
            required_voters: required_voters.max(1),
            expires_at: now + 30.0,
        });
    }

    pub fn compute_mvps(&self) -> LmctfMvpAwards {
        compute_lmctf_mvps(&self.mvp_candidates)
    }

    pub fn phase(&self) -> MatchPhase {
        self.match_state.phase
    }
}

impl ObjectiveController for LmctfController {
    fn id(&self) -> &'static str {
        "lmctf"
    }

    fn on_event(&mut self, event: &ModeEvent, now: f32, out: &mut Vec<ModeDirective>) {
        match event {
            ModeEvent::VoteCast { yes, .. } => {
                if let Some(ref mut vote) = self.active_vote {
                    if *yes {
                        vote.yes_votes += 1;
                    } else {
                        vote.no_votes += 1;
                    }
                    if vote.yes_votes * 2 > vote.required_voters {
                        let proposal = vote.proposal.clone();
                        self.active_vote = None;
                        out.push(ModeDirective::VoteResolved {
                            passed: true,
                            proposal,
                        });
                    } else if vote.no_votes * 2 >= vote.required_voters {
                        let proposal = vote.proposal.clone();
                        self.active_vote = None;
                        out.push(ModeDirective::VoteResolved {
                            passed: false,
                            proposal,
                        });
                    }
                }
            }
            ModeEvent::RadioMessage { sender, team, clip } => {
                out.push(ModeDirective::TeamRadio {
                    team: *team,
                    sender: *sender,
                    clip: clip.clone(),
                });
            }
            _ => {
                if self.match_state.can_score() {
                    self.ctf.on_event(event, now, out);
                }
            }
        }
    }

    fn tick(&mut self, dt: f32, now: f32, out: &mut Vec<ModeDirective>) {
        if let Some(ref vote) = self.active_vote {
            if now >= vote.expires_at {
                let proposal = vote.proposal.clone();
                self.active_vote = None;
                out.push(ModeDirective::VoteResolved {
                    passed: false,
                    proposal,
                });
            }
        }
        self.ctf.tick(dt, now, out);
    }
}

// ---------------------------------------------------------------------------
// 9. Obelisk / Overload Controller (`2500` HP, `+15/s` Regen, `10s` Respawn)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct ObeliskController {
    pub max_health: i32,
    pub regen_amount: i32,
    pub regen_period_secs: f32,
    pub respawn_delay_secs: f32,
    pub red_health: i32,
    pub blue_health: i32,
    pub red_respawn_at: Option<f32>,
    pub blue_respawn_at: Option<f32>,
    pub regen_accum: f32,
    pub red_score: i32,
    pub blue_score: i32,
}

impl Default for ObeliskController {
    fn default() -> Self {
        Self {
            max_health: OBELISK_DEFAULT_HEALTH,
            regen_amount: OBELISK_REGEN_AMOUNT,
            regen_period_secs: OBELISK_REGEN_PERIOD_SECS,
            respawn_delay_secs: OBELISK_RESPAWN_DELAY_SECS,
            red_health: OBELISK_DEFAULT_HEALTH,
            blue_health: OBELISK_DEFAULT_HEALTH,
            red_respawn_at: None,
            blue_respawn_at: None,
            regen_accum: 0.0,
            red_score: 0,
            blue_score: 0,
        }
    }
}

impl ObjectiveController for ObeliskController {
    fn id(&self) -> &'static str {
        "obelisk"
    }

    fn on_event(&mut self, event: &ModeEvent, now: f32, out: &mut Vec<ModeDirective>) {
        if let ModeEvent::ObeliskDamaged {
            obelisk_team,
            attacker,
            attacker_team,
            damage,
        } = event
        {
            if *obelisk_team == *attacker_team {
                return; // Friendly fire cannot harm own obelisk!
            }
            let (hp, respawn_at, enemy_score) = match *obelisk_team {
                TeamSide::Red => (
                    &mut self.red_health,
                    &mut self.red_respawn_at,
                    &mut self.blue_score,
                ),
                TeamSide::Blue => (
                    &mut self.blue_health,
                    &mut self.blue_respawn_at,
                    &mut self.red_score,
                ),
                TeamSide::Neutral => return,
            };
            if respawn_at.is_some() || *hp <= 0 {
                return;
            }
            *hp -= (*damage).max(0);
            if *hp <= 0 {
                *hp = 0;
                *respawn_at = Some(now + self.respawn_delay_secs);
                *enemy_score += 1;
                out.push(ModeDirective::ObeliskDestroyed {
                    destroyed_team: *obelisk_team,
                    scoring_team: *attacker_team,
                });
                out.push(ModeDirective::AwardTeamScore {
                    team: *attacker_team,
                    delta: 1,
                    reason: "obelisk_destroyed",
                });
                out.push(ModeDirective::AwardPlayerScore {
                    player: *attacker,
                    delta: 5,
                    reason: "obelisk_destroyed",
                });
            }
        }
    }

    fn tick(&mut self, dt: f32, now: f32, _out: &mut Vec<ModeDirective>) {
        if let Some(t) = self.red_respawn_at {
            if now >= t {
                self.red_respawn_at = None;
                self.red_health = self.max_health;
            }
        }
        if let Some(t) = self.blue_respawn_at {
            if now >= t {
                self.blue_respawn_at = None;
                self.blue_health = self.max_health;
            }
        }
        self.regen_accum += dt;
        while self.regen_accum >= self.regen_period_secs {
            self.regen_accum -= self.regen_period_secs;
            if self.red_respawn_at.is_none() && self.red_health > 0 {
                self.red_health = (self.red_health + self.regen_amount).min(self.max_health);
            }
            if self.blue_respawn_at.is_none() && self.blue_health > 0 {
                self.blue_health = (self.blue_health + self.regen_amount).min(self.max_health);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 10. Harvester Controller (Neutral Skull Generator + Receptacles)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct HarvesterController {
    pub red_skulls_available: u32,
    pub blue_skulls_available: u32,
    pub carried_skulls: BTreeMap<EntityId, u32>,
    pub red_score: i32,
    pub blue_score: i32,
}

impl ObjectiveController for HarvesterController {
    fn id(&self) -> &'static str {
        "harvester"
    }

    fn on_event(&mut self, event: &ModeEvent, _now: f32, out: &mut Vec<ModeDirective>) {
        match event {
            ModeEvent::Kill {
                victim,
                victim_team,
                victim_is_monster: false,
                ..
            } => {
                // Victim spawns a skull of their own color at the neutral generator and drops carried skulls.
                self.carried_skulls.remove(victim);
                match *victim_team {
                    TeamSide::Red => self.red_skulls_available += 1,
                    TeamSide::Blue => self.blue_skulls_available += 1,
                    TeamSide::Neutral => {}
                }
            }
            ModeEvent::SkullPickedUp {
                player,
                player_team,
                skull_team,
            } => {
                if *player_team == *skull_team {
                    return; // Collect enemy skulls!
                }
                let avail = match *skull_team {
                    TeamSide::Red => &mut self.red_skulls_available,
                    TeamSide::Blue => &mut self.blue_skulls_available,
                    TeamSide::Neutral => return,
                };
                if *avail > 0 {
                    *avail -= 1;
                    *self.carried_skulls.entry(*player).or_insert(0) += 1;
                }
            }
            ModeEvent::SkullDeposited {
                player,
                player_team,
            } => {
                let count = self.carried_skulls.remove(player).unwrap_or(0);
                if count > 0 {
                    let delta = count as i32;
                    match *player_team {
                        TeamSide::Red => self.red_score += delta,
                        TeamSide::Blue => self.blue_score += delta,
                        TeamSide::Neutral => return,
                    }
                    out.push(ModeDirective::AwardTeamScore {
                        team: *player_team,
                        delta,
                        reason: "harvester_deposit",
                    });
                    out.push(ModeDirective::AwardPlayerScore {
                        player: *player,
                        delta: delta * 2,
                        reason: "harvester_deposit",
                    });
                }
            }
            _ => {}
        }
    }

    fn tick(&mut self, _dt: f32, _now: f32, _out: &mut Vec<ModeDirective>) {}
}

// ---------------------------------------------------------------------------
// 11. Hunter / Tag Controller (`q2_missionpack_modes`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct HunterTagController {
    pub holder: Option<EntityId>,
    pub holder_kill_streak: i32,
    pub token_respawn_at: Option<f32>,
}

impl HunterTagController {
    pub fn scale_incoming_damage(
        &self,
        damage: f32,
        target: EntityId,
        attacker: Option<EntityId>,
    ) -> f32 {
        let target_is_owner = self.holder == Some(target);
        let attacker_is_owner = attacker.is_some() && attacker == self.holder;
        tag_damage(damage as f64, target_is_owner, attacker_is_owner) as f32
    }
}

impl ObjectiveController for HunterTagController {
    fn id(&self) -> &'static str {
        "hunter_tag"
    }

    fn on_event(&mut self, event: &ModeEvent, now: f32, out: &mut Vec<ModeDirective>) {
        match event {
            ModeEvent::TagTokenPickedUp { player } => {
                self.holder = Some(*player);
                self.holder_kill_streak = 0;
                self.token_respawn_at = None;
            }
            ModeEvent::TagTokenDropped { in_water } => {
                self.holder = None;
                self.holder_kill_streak = 0;
                self.token_respawn_at = Some(now + tag_respawn(*in_water) as f32);
            }
            ModeEvent::Kill {
                attacker: Some(att),
                victim,
                victim_is_monster: false,
                ..
            } if *att != *victim => {
                let att_holder = self.holder == Some(*att);
                let vic_holder = self.holder == Some(*victim);
                let pts = tag_score(att_holder, vic_holder, 1);
                out.push(ModeDirective::AwardPlayerScore {
                    player: *att,
                    delta: pts,
                    reason: "tag_kill",
                });
                if att_holder {
                    self.holder_kill_streak += 1;
                    if self.holder_kill_streak == TAG_QUAD_FRAGS {
                        out.push(ModeDirective::GrantQuad {
                            player: *att,
                            duration_secs: 30.0,
                        });
                    }
                } else if vic_holder {
                    self.holder = None;
                    self.holder_kill_streak = 0;
                }
            }
            _ => {}
        }
    }

    fn tick(&mut self, _dt: f32, now: f32, out: &mut Vec<ModeDirective>) {
        if let Some(at) = self.token_respawn_at {
            if now >= at {
                self.token_respawn_at = None;
                out.push(ModeDirective::Announce {
                    text: "Tag token respawned!".to_string(),
                });
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 12. Deathball Controller (`q2_missionpack_modes`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct DeathballController {
    pub deathmatch_flags: i32,
    pub stop_speed: f32,
    pub carrier: Option<(EntityId, TeamSide)>,
    pub red_score: i32,
    pub blue_score: i32,
}

impl Default for DeathballController {
    fn default() -> Self {
        Self {
            deathmatch_flags: DEATHBALL_FLAGS,
            stop_speed: DEATHBALL_STOP as f32,
            carrier: None,
            red_score: 0,
            blue_score: 0,
        }
    }
}

impl ObjectiveController for DeathballController {
    fn id(&self) -> &'static str {
        "deathball"
    }

    fn on_event(&mut self, event: &ModeEvent, _now: f32, out: &mut Vec<ModeDirective>) {
        match event {
            ModeEvent::BallPickedUp { player, team } => {
                self.carrier = Some((*player, *team));
            }
            ModeEvent::BallScored {
                scorer,
                scoring_team,
            } => {
                self.carrier = None;
                match *scoring_team {
                    TeamSide::Red => self.red_score += 1,
                    TeamSide::Blue => self.blue_score += 1,
                    TeamSide::Neutral => return,
                }
                out.push(ModeDirective::AwardTeamScore {
                    team: *scoring_team,
                    delta: 1,
                    reason: "deathball_goal",
                });
                out.push(ModeDirective::AwardPlayerScore {
                    player: *scorer,
                    delta: 5,
                    reason: "deathball_goal",
                });
            }
            _ => {}
        }
    }

    fn tick(&mut self, _dt: f32, _now: f32, _out: &mut Vec<ModeDirective>) {}
}

// ---------------------------------------------------------------------------
// 13. Horde Controller (Waves + Boss Pools via `quake_content::horde_squads`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct HordeController {
    pub current_wave: u32,
    pub skill: i64,
    pub remaining_in_wave: u32,
    pub intermission_timer: f32,
    pub wave_interval_secs: f32,
    pub boss_wave_modulo: u32,
    pub boss_pool: Vec<&'static str>,
}

impl HordeController {
    pub fn new(skill: i64) -> Self {
        Self {
            current_wave: 0,
            skill,
            remaining_in_wave: 0,
            intermission_timer: 0.0,
            wave_interval_secs: 5.0,
            boss_wave_modulo: 5,
            boss_pool: vec!["shambler", "monster_super_shambler", "monster_boss"],
        }
    }

    fn build_wave_spawns(&self, wave: u32) -> Vec<&'static str> {
        let is_boss_wave = self.boss_wave_modulo > 0 && wave.is_multiple_of(self.boss_wave_modulo);
        let squad_name = if is_boss_wave {
            "shambler"
        } else {
            match wave % 4 {
                1 => "3 grunts",
                2 => "2 grunts, 1 dog",
                3 => "2 knights, 1 hellknight",
                _ => "double demon",
            }
        };
        let mut fixed_rng = || 0.5_f64;
        let mut spawns: Vec<&'static str> = horde_squad(squad_name, self.skill, &mut fixed_rng)
            .into_iter()
            .map(|s| s.monster)
            .collect();
        if is_boss_wave && !self.boss_pool.is_empty() {
            let boss_idx = ((wave / self.boss_wave_modulo) as usize - 1) % self.boss_pool.len();
            spawns.push(self.boss_pool[boss_idx]);
        }
        spawns
    }
}

impl ObjectiveController for HordeController {
    fn id(&self) -> &'static str {
        "horde"
    }

    fn on_event(&mut self, event: &ModeEvent, _now: f32, out: &mut Vec<ModeDirective>) {
        if let ModeEvent::WaveMonsterKilled { .. } = event {
            if self.remaining_in_wave > 0 {
                self.remaining_in_wave -= 1;
                if self.remaining_in_wave == 0 {
                    self.intermission_timer = self.wave_interval_secs;
                    out.push(ModeDirective::Announce {
                        text: format!("Wave {} cleared!", self.current_wave),
                    });
                }
            }
        }
    }

    fn tick(&mut self, dt: f32, _now: f32, out: &mut Vec<ModeDirective>) {
        if self.remaining_in_wave == 0 {
            if self.intermission_timer > 0.0 {
                self.intermission_timer = (self.intermission_timer - dt).max(0.0);
            }
            if self.intermission_timer <= 0.0 {
                self.current_wave += 1;
                let spawns = self.build_wave_spawns(self.current_wave);
                self.remaining_in_wave = spawns.len() as u32;
                out.push(ModeDirective::SpawnHordeWave {
                    wave_number: self.current_wave,
                    spawns,
                });
            }
        }
    }
}
