// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 CTF kernels. Pure core of
//! `src/content/q2/multiplayer/ctf/flags.ts`, `types.ts`, and `techs.ts`:
//! flag effects, spawnflags, scoring, and tech formulas.
//!
//! The live layer below (`Q2CtfPlayerState`, `Q2CtfMatchState`,
//! `Q2CtfFlags`) mirrors `types.ts` / `flags.ts`; host entity wiring
//! (inventory/trace/schema) stays with the session, while pickup,
//! frag, drop and effects decisions are exact pure functions over
//! explicit inputs. Capture/restore is a codec over
//! [`crate::q2_ctf_checkpoint`].

use crate::q2_ctf_checkpoint::{
    CtfMatchCheckpoint, CtfPlayerCheckpoint, CtfRulesCheckpoint, ElectionCheckpoint,
    GhostCheckpoint, SavedActor, CTF_CHECKPOINT_VERSION,
};
use crate::q2_mp_ctf::{vadd, vlen, vscale, vsub, Q2MpHost};
use quake_contracts::identity::ActorId;
use std::collections::HashMap;

/// `Q2CtfRules` defaults in `src/content/q2/multiplayer/ctf/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CtfRules {
    pub force_join: String,
    pub competition: i32,
    pub match_lock: bool,
    pub election_percentage: i32,
    pub match_minutes: i32,
    pub setup_minutes: i32,
    pub start_seconds: i32,
    pub admin_password: String,
    pub warp_list: Vec<String>,
    pub capture_limit: i32,
    pub instant_weapons: bool,
}

/// `createQ2CtfRules` defaults.
pub fn create_q2_ctf_rules() -> Q2CtfRules {
    Q2CtfRules {
        force_join: String::new(),
        competition: 0,
        match_lock: true,
        election_percentage: 66,
        match_minutes: 20,
        setup_minutes: 10,
        start_seconds: 20,
        admin_password: String::new(),
        warp_list: ["q2ctf1", "q2ctf2", "q2ctf3", "q2ctf4", "q2ctf5"]
            .iter()
            .map(|name| name.to_string())
            .collect(),
        capture_limit: 0,
        instant_weapons: false,
    }
}

/// `otherCtfTeam`: 1 <-> 2.
pub fn other_ctf_team(team: i32) -> i32 {
    if team == 1 {
        2
    } else {
        1
    }
}

/// `ctfTeamName`: 1 RED, 2 BLUE, else UNKNOWN.
pub fn ctf_team_name(team: i32) -> &'static str {
    if team == 1 {
        "RED"
    } else if team == 2 {
        "BLUE"
    } else {
        "UNKNOWN"
    }
}

/// Flag effects: red 0x40000, blue 0x80000.
pub const FLAG_EFFECT_RED: i32 = 0x40000;
pub const FLAG_EFFECT_BLUE: i32 = 0x80000;
/// Dropped flag spawnflags mask.
pub const DROPPED_MASK: i32 = 0x30000;
/// Used-targets spawnflag.
pub const TARGETS_FLAG: i32 = 0x40000;
/// Dropped flag spawnflags.
pub const DROPPED_SPAWNFLAGS: i32 = 0x10000;
/// Base flag spawnflags.
pub const BASE_SPAWNFLAGS: i32 = 0;
/// Flag animation frame base.
pub const FLAG_FRAME_BASE: i32 = 173;
/// Flag animation frames.
pub const FLAG_FRAME_COUNT: i32 = 16;
/// Flag return delay.
pub const RETURN_DELAY: f64 = 30.0;
/// Drop fuse grace (owner pickup block).
pub const DROP_GRACE: f64 = 2.0;
/// Drop throw distance and z.
pub const DROP_FORWARD: f64 = 24.0;
pub const DROP_DOWN: f64 = 16.0;
/// Drop throw speed and up.
pub const DROP_SPEED: f64 = 100.0;
pub const DROP_UP: f64 = 300.0;
/// Flag setup drop distance.
pub const SETUP_DROP: f64 = 128.0;
/// Score values: return 1, capture 15, assists 1/2, defenses 1/2.
pub const SCORE_RETURN: i32 = 1;
pub const SCORE_CAPTURE: i32 = 15;
pub const SCORE_ASSIST_RETURN: i32 = 1;
pub const SCORE_ASSIST_FRAG: i32 = 2;
pub const SCORE_CARRIER_FRAG: i32 = 2;
pub const SCORE_DEFENSE: i32 = 1;
/// Assist window.
pub const ASSIST_WINDOW: f64 = 10.0;
/// Defense near distance.
pub const DEFENSE_DISTANCE: f64 = 400.0;
/// Defense hurt window.
pub const DEFENSE_HURT_WINDOW: f64 = 8.0;
/// Flag effect bits cleared on effects refresh.
pub const EFFECT_CLEAR: i32 = 0xc0000;
/// Foodcube drop effect.
pub const FOODCUBE_EFFECT: i32 = 0x200;
/// Flag team from classname.
pub fn flag_team(classname: &str) -> Option<i32> {
    match classname {
        "item_flag_team1" => Some(1),
        "item_flag_team2" => Some(2),
        _ => None,
    }
}

/// Other team.
pub fn other_team(team: i32) -> i32 {
    if team == 1 {
        2
    } else {
        1
    }
}

/// Team name.
pub fn team_name(team: i32) -> &'static str {
    match team {
        1 => "RED",
        2 => "BLUE",
        _ => "UNKNOWN",
    }
}

/// Flag effect by team.
pub fn flag_effect(team: i32) -> i32 {
    if team == 1 {
        FLAG_EFFECT_RED
    } else {
        FLAG_EFFECT_BLUE
    }
}

/// Dropped: spawnflags have the 0x30000 bits.
pub fn is_dropped(spawnflags: i32) -> bool {
    (spawnflags & DROPPED_MASK) != 0
}

/// Flag animation frame advance (16-frame cycle from 173).
pub fn flag_frame(frame: i32) -> i32 {
    FLAG_FRAME_BASE
        + ((((frame - FLAG_FRAME_BASE + 1) % FLAG_FRAME_COUNT) + FLAG_FRAME_COUNT)
            % FLAG_FRAME_COUNT)
}

/// Drop grace: owner pickup blocked until timestamp + 2.
pub fn drop_grace(timestamp: f64, now: f64) -> bool {
    now < timestamp + DROP_GRACE
}

/// Dropped flag origin: forward 24 then down 16.
pub fn drop_origin(origin: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + forward[0] * DROP_FORWARD,
        origin[1] + forward[1] * DROP_FORWARD,
        origin[2] + forward[2] * DROP_FORWARD - DROP_DOWN,
    ]
}

/// Dropped flag velocity: forward*100, z 300.
pub fn drop_velocity(forward: [f64; 3]) -> [f64; 3] {
    [
        forward[0] * DROP_SPEED,
        forward[1] * DROP_SPEED,
        forward[2] * DROP_SPEED + DROP_UP,
    ]
}

/// Effects refresh: clear 0xC0000, re-add the carried team effect when alive.
pub fn effects(effects: i32, carried: Option<i32>, health: i32) -> i32 {
    let cleared = effects & !EFFECT_CLEAR;
    match carried {
        Some(team) if health > 0 => cleared | flag_effect(team),
        _ => cleared,
    }
}

/// Assist due: event within 10s of now.
pub fn assist_due(event: Option<f64>, now: f64) -> bool {
    match event {
        Some(at) => at + ASSIST_WINDOW > now,
        None => false,
    }
}

/// Defense near check.
pub fn defense_near(distance: f64) -> bool {
    distance < DEFENSE_DISTANCE
}

/// Carrier-defense hurt window.
pub fn carrier_defense_due(hurt_at: Option<f64>, now: f64) -> bool {
    match hurt_at {
        Some(at) => now - at < DEFENSE_HURT_WINDOW,
        None => false,
    }
}

// ---------------------------------------------------------------------------
// Live layer (`types.ts` / `flags.ts`).
// ---------------------------------------------------------------------------

/// Match phase (`Q2CtfMatchPhase`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MatchPhase {
    #[default]
    None,
    Setup,
    Pregame,
    Game,
    Post,
}

impl MatchPhase {
    /// Source string form.
    pub fn as_str(&self) -> &'static str {
        match self {
            MatchPhase::None => "none",
            MatchPhase::Setup => "setup",
            MatchPhase::Pregame => "pregame",
            MatchPhase::Game => "game",
            MatchPhase::Post => "post",
        }
    }

    /// Parse a checkpoint phase string.
    pub fn parse(value: &str) -> Option<MatchPhase> {
        match value {
            "none" => Some(MatchPhase::None),
            "setup" => Some(MatchPhase::Setup),
            "pregame" => Some(MatchPhase::Pregame),
            "game" => Some(MatchPhase::Game),
            "post" => Some(MatchPhase::Post),
            _ => None,
        }
    }
}

/// Match-private player state (`Q2CtfPlayerState`; grapple state lives
/// in the grapple equipment and merges at checkpoint capture).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CtfPlayerState {
    pub team: i32,
    pub spawn_state: i32,
    pub last_hurt_carrier: Option<f64>,
    pub last_returned_flag: Option<f64>,
    pub last_fragged_carrier: Option<f64>,
    pub flag_since: f64,
    pub voted: bool,
    pub ready: bool,
    pub admin: bool,
    pub id_view: bool,
    pub ghost_code: Option<i32>,
    pub regen_time: f64,
    pub tech_sound_time: f64,
    pub last_tech_message: f64,
    pub match_respawn_at: Option<f64>,
}

impl Default for Q2CtfPlayerState {
    fn default() -> Self {
        Q2CtfPlayerState {
            team: 0,
            spawn_state: 0,
            last_hurt_carrier: None,
            last_returned_flag: None,
            last_fragged_carrier: None,
            flag_since: 0.0,
            voted: false,
            ready: false,
            admin: false,
            id_view: true,
            ghost_code: None,
            regen_time: 0.0,
            tech_sound_time: 0.0,
            last_tech_message: 0.0,
            match_respawn_at: None,
        }
    }
}

/// Ghost record (`Q2CtfGhost`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CtfGhost {
    pub code: i32,
    pub team: i32,
    pub name: String,
    pub actor: Option<(i32, i32)>,
    pub score: i32,
    pub deaths: i32,
    pub kills: i32,
    pub captures: i32,
    pub base_defense: i32,
    pub carrier_defense: i32,
}

/// Live election (`Q2CtfElection`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CtfElection {
    pub kind: String,
    pub target: (i32, i32),
    pub map: String,
    pub message: String,
    pub votes: i32,
    pub needed: i32,
    pub expires: f64,
}

/// Live match state (`Q2CtfMatchState`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CtfMatchState {
    pub team1: i32,
    pub team2: i32,
    pub total1: i32,
    pub total2: i32,
    pub last_flag_capture: Option<f64>,
    pub last_capture_team: Option<i32>,
    pub phase: MatchPhase,
    pub match_time: f64,
    pub last_time: i32,
    pub election: Option<Q2CtfElection>,
    pub ghosts: Vec<Q2CtfGhost>,
}

impl Default for Q2CtfMatchState {
    fn default() -> Self {
        Q2CtfMatchState {
            team1: 0,
            team2: 0,
            total1: 0,
            total2: 0,
            last_flag_capture: None,
            last_capture_team: None,
            phase: MatchPhase::None,
            match_time: 0.0,
            last_time: -1,
            election: None,
            ghosts: Vec::new(),
        }
    }
}

/// Flag pickup outcome (`Q2CtfFlags::pickup` in `flags.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagPickup {
    /// Phase gate or spectator/dead/solid gate: nothing happens.
    Ignored,
    /// Own dropped flag: return it (+1).
    Returned,
    /// Own base flag while carrying the enemy flag: capture (+15).
    Captured,
    /// Own base flag without the enemy flag: trigger targets only.
    Defended,
    /// Enemy flag taken.
    Taken,
}

/// Flag pickup decision over explicit inputs.
///
/// `has_enemy_flag` is the inventory count of the enemy `CTF_FLAGS` item;
/// `teammate_assists` are (returned, fragged) timestamps per teammate for
/// the capture leg. Scores/messages/sounds are derived by the caller.
#[allow(clippy::too_many_arguments)]
pub fn flag_pickup(
    phase: MatchPhase,
    flag_team: Option<i32>,
    picker_team: i32,
    dropped: bool,
    has_enemy_flag: bool,
    teammate_assists: &[(Option<f64>, Option<f64>)],
    now: f64,
) -> (FlagPickup, Vec<i32>) {
    if phase == MatchPhase::Setup || phase == MatchPhase::Pregame {
        return (FlagPickup::Ignored, Vec::new());
    }
    let team = match flag_team {
        Some(team) => team,
        None => return (FlagPickup::Ignored, Vec::new()),
    };
    if picker_team == 0 {
        return (FlagPickup::Ignored, Vec::new());
    }
    if picker_team == team {
        if dropped {
            return (FlagPickup::Returned, vec![SCORE_RETURN]);
        }
        if !has_enemy_flag {
            return (FlagPickup::Defended, Vec::new());
        }
        let mut scores = vec![SCORE_CAPTURE];
        for (returned, fragged) in teammate_assists {
            let mut total = 10;
            if returned.map_or(false, |at| at + ASSIST_WINDOW > now) {
                total += SCORE_ASSIST_RETURN;
            }
            if fragged.map_or(false, |at| at + ASSIST_WINDOW > now) {
                total += SCORE_ASSIST_FRAG;
            }
            scores.push(total);
        }
        (FlagPickup::Captured, scores)
    } else {
        (FlagPickup::Taken, Vec::new())
    }
}

/// Frag outcome (`Q2CtfFlags::frag` in `flags.ts`).
///
/// `drop_carried` means the victim carried the attacker's team flag.
/// Distances/visibility decide the defense awards.
#[derive(Clone, Debug, PartialEq)]
pub struct FragOutcome {
    pub scorer_points: i32,
    pub ghost_kills: bool,
    pub ghost_base_defense: bool,
    pub ghost_carrier_defense: bool,
    pub set_last_fragged_carrier: bool,
    pub clear_hurt_carrier_team: bool,
    pub message: Option<String>,
    pub victim_deaths: bool,
}

/// Frag decision over explicit inputs.
#[allow(clippy::too_many_arguments)]
pub fn flag_frag(
    victim_team: i32,
    attacker_team: i32,
    same_actor: bool,
    victim_carried_attacker_flag: bool,
    hurt_carrier_at: Option<f64>,
    attacker_carries: bool,
    base_flag_exists: bool,
    base_near: bool,
    carrier_near: bool,
    now: f64,
) -> FragOutcome {
    let mut outcome = FragOutcome {
        scorer_points: 0,
        ghost_kills: false,
        ghost_base_defense: false,
        ghost_carrier_defense: false,
        set_last_fragged_carrier: false,
        clear_hurt_carrier_team: false,
        message: None,
        victim_deaths: true,
    };
    if same_actor || victim_team == 0 || attacker_team == 0 || victim_team == attacker_team {
        return outcome;
    }
    outcome.ghost_kills = true;
    if victim_carried_attacker_flag {
        outcome.scorer_points = SCORE_CARRIER_FRAG;
        outcome.set_last_fragged_carrier = true;
        outcome.clear_hurt_carrier_team = true;
        outcome.message = Some("BONUS: 2 points for fragging enemy flag carrier.\n".to_string());
        return outcome;
    }
    if hurt_carrier_at.map_or(false, |at| now - at < DEFENSE_HURT_WINDOW) && !attacker_carries {
        outcome.scorer_points = SCORE_CARRIER_FRAG;
        outcome.ghost_carrier_defense = true;
        outcome.message = Some("defends carrier against aggressive enemy".to_string());
        return outcome;
    }
    if base_flag_exists && base_near {
        outcome.scorer_points = SCORE_DEFENSE;
        outcome.ghost_base_defense = true;
        outcome.message = Some("defends flag".to_string());
        return outcome;
    }
    if carrier_near {
        outcome.scorer_points = SCORE_DEFENSE;
        outcome.ghost_carrier_defense = true;
        outcome.message = Some("defends carrier".to_string());
    }
    outcome
}

/// Dropped-flag spawn outcome (`Q2CtfFlags::drop` in `flags.ts`):
/// spawnflags, owner-grace timestamp, and the 30s return schedule.
#[derive(Clone, Debug, PartialEq)]
pub struct FlagDrop {
    pub team: i32,
    pub spawnflags: i32,
    pub timestamp: f64,
    pub return_in: f64,
}

/// Drop decision: the carried team or nothing.
pub fn flag_drop(carried: Option<i32>, now: f64) -> Option<FlagDrop> {
    carried.map(|team| FlagDrop {
        team,
        spawnflags: DROPPED_SPAWNFLAGS,
        timestamp: now,
        return_in: RETURN_DELAY,
    })
}

/// Effects outcome: new effects + model (`effects` in `flags.ts`).
pub fn flag_effects(current: i32, carried: Option<i32>, health: i32) -> (i32, Option<i32>) {
    (effects(current, carried, health), carried)
}

/// Convert the grapple-equipment saved actor (`q2_checkpoint`) into the
/// CTF-checkpoint saved actor (`q2_ctf_checkpoint`).
fn ctf_saved_actor(actor: Option<crate::q2_checkpoint::SavedActor>) -> Option<SavedActor> {
    actor.map(|saved| SavedActor {
        slot: saved.slot,
        generation: saved.generation,
    })
}

/// Inverse of [`ctf_saved_actor`].
fn grapple_saved_actor(actor: Option<SavedActor>) -> Option<crate::q2_checkpoint::SavedActor> {
    actor.map(|saved| crate::q2_checkpoint::SavedActor {
        slot: saved.slot,
        generation: saved.generation,
    })
}

/// `lastTime` initial value (`Q2CtfMatchState`).
pub const INITIAL_LAST_TIME: i32 = -1;

/// Capture-side conversion: live state → checkpoint (`captureQ2Ctf`).
///
/// Grapple state comes from the equipment map keyed the same way as
/// `players`; missing entries fill the `CtfGrappleState::default`
/// checkpoint shape (fly / 0.0 / null).
pub fn capture_ctf_state(
    rules: &Q2CtfRules,
    match_state: &Q2CtfMatchState,
    players: &[(SavedActor, Q2CtfPlayerState)],
    grapple: &[(SavedActor, crate::q2_grapple_hooks::SavedCtfGrapple)],
) -> crate::q2_ctf_checkpoint::Q2CtfCheckpoint {
    let rules_cp = CtfRulesCheckpoint {
        force_join: rules.force_join.clone(),
        competition: rules.competition,
        match_lock: rules.match_lock,
        election_percentage: rules.election_percentage as f64,
        match_minutes: rules.match_minutes as f64,
        setup_minutes: rules.setup_minutes as f64,
        start_seconds: rules.start_seconds as f64,
        capture_limit: rules.capture_limit,
        instant_weapons: rules.instant_weapons,
    };
    let election = match_state
        .election
        .as_ref()
        .map(|live| ElectionCheckpoint {
            kind: live.kind.clone(),
            target: SavedActor {
                slot: live.target.0,
                generation: live.target.1,
            },
            map: live.map.clone(),
            message: live.message.clone(),
            votes: live.votes,
            needed: live.needed,
            expires: live.expires,
        });
    let ghosts = match_state
        .ghosts
        .iter()
        .map(|ghost| GhostCheckpoint {
            code: ghost.code,
            team: ghost.team,
            name: ghost.name.clone(),
            actor: ghost.actor.map(|id| SavedActor {
                slot: id.0,
                generation: id.1,
            }),
            score: ghost.score,
            deaths: ghost.deaths,
            kills: ghost.kills,
            captures: ghost.captures,
            base_defense: ghost.base_defense,
            carrier_defense: ghost.carrier_defense,
        })
        .collect();
    let match_cp = CtfMatchCheckpoint {
        team1: match_state.team1,
        team2: match_state.team2,
        total1: match_state.total1,
        total2: match_state.total2,
        last_flag_capture: match_state.last_flag_capture,
        last_capture_team: match_state.last_capture_team,
        phase: match_state.phase.as_str().to_string(),
        match_time: match_state.match_time,
        last_time: match_state.last_time,
        election,
        ghosts,
    };
    let players_cp = players
        .iter()
        .map(|(actor, state)| {
            let saved = grapple
                .iter()
                .find(|(entry, _)| entry == actor)
                .map(|(_, saved)| saved.clone())
                .unwrap_or(crate::q2_grapple_hooks::SavedCtfGrapple {
                    grapple: None,
                    grapple_state: crate::q2_grapple_hooks::GrapplePhase::Fly,
                    grapple_release_time: 0.0,
                    grapple_no_knockback: None,
                });
            let player = CtfPlayerCheckpoint {
                team: state.team,
                spawn_state: state.spawn_state,
                last_hurt_carrier: state.last_hurt_carrier,
                last_returned_flag: state.last_returned_flag,
                last_fragged_carrier: state.last_fragged_carrier,
                flag_since: state.flag_since,
                voted: state.voted,
                ready: state.ready,
                admin: state.admin,
                id_view: state.id_view,
                ghost_code: state.ghost_code,
                grapple: ctf_saved_actor(saved.grapple),
                grapple_state: saved.grapple_state.as_str().to_string(),
                grapple_release_time: saved.grapple_release_time,
                grapple_no_knockback: saved.grapple_no_knockback,
                regen_time: state.regen_time,
                tech_sound_time: state.tech_sound_time,
                last_tech_message: state.last_tech_message,
                match_respawn_at: state.match_respawn_at,
            };
            (*actor, player)
        })
        .collect();
    crate::q2_ctf_checkpoint::Q2CtfCheckpoint {
        version: CTF_CHECKPOINT_VERSION,
        rules: rules_cp,
        match_state: match_cp,
        players: players_cp,
    }
}

/// Restore-side conversion: checkpoint → live state (`restoreQ2Ctf`).
///
/// Returns `(match_state, players, grapple)`. Secret rules
/// (`adminPassword`/`warpList`) stay with the host `Q2CtfRules`.
pub fn restore_ctf_state(
    cp: &crate::q2_ctf_checkpoint::Q2CtfCheckpoint,
) -> Result<
    (
        Q2CtfMatchState,
        Vec<(SavedActor, Q2CtfPlayerState)>,
        Vec<(SavedActor, crate::q2_grapple_hooks::SavedCtfGrapple)>,
    ),
    String,
> {
    crate::q2_ctf_checkpoint::checkpoint_valid(cp)?;
    let match_cp = &cp.match_state;
    let election = match_cp.election.as_ref().map(|saved| Q2CtfElection {
        kind: saved.kind.clone(),
        target: (saved.target.slot, saved.target.generation),
        map: saved.map.clone(),
        message: saved.message.clone(),
        votes: saved.votes,
        needed: saved.needed,
        expires: saved.expires,
    });
    let ghosts = match_cp
        .ghosts
        .iter()
        .map(|ghost| Q2CtfGhost {
            code: ghost.code,
            team: ghost.team,
            name: ghost.name.clone(),
            actor: ghost.actor.map(|actor| (actor.slot, actor.generation)),
            score: ghost.score,
            deaths: ghost.deaths,
            kills: ghost.kills,
            captures: ghost.captures,
            base_defense: ghost.base_defense,
            carrier_defense: ghost.carrier_defense,
        })
        .collect();
    let match_state = Q2CtfMatchState {
        team1: match_cp.team1,
        team2: match_cp.team2,
        total1: match_cp.total1,
        total2: match_cp.total2,
        last_flag_capture: match_cp.last_flag_capture,
        last_capture_team: match_cp.last_capture_team,
        phase: MatchPhase::parse(&match_cp.phase)
            .ok_or_else(|| format!("invalid phase {}", match_cp.phase))?,
        match_time: match_cp.match_time,
        last_time: match_cp.last_time,
        election,
        ghosts,
    };
    let mut players = Vec::new();
    let mut grapple = Vec::new();
    for (actor, state) in &cp.players {
        players.push((
            *actor,
            Q2CtfPlayerState {
                team: state.team,
                spawn_state: state.spawn_state,
                last_hurt_carrier: state.last_hurt_carrier,
                last_returned_flag: state.last_returned_flag,
                last_fragged_carrier: state.last_fragged_carrier,
                flag_since: state.flag_since,
                voted: state.voted,
                ready: state.ready,
                admin: state.admin,
                id_view: state.id_view,
                ghost_code: state.ghost_code,
                regen_time: state.regen_time,
                tech_sound_time: state.tech_sound_time,
                last_tech_message: state.last_tech_message,
                match_respawn_at: state.match_respawn_at,
            },
        ));
        let phase = match state.grapple_state.as_str() {
            "fly" => crate::q2_grapple_hooks::GrapplePhase::Fly,
            "pull" => crate::q2_grapple_hooks::GrapplePhase::Pull,
            "hang" => crate::q2_grapple_hooks::GrapplePhase::Hang,
            other => return Err(format!("invalid grappleState {other}")),
        };
        grapple.push((
            *actor,
            crate::q2_grapple_hooks::SavedCtfGrapple {
                grapple: grapple_saved_actor(state.grapple),
                grapple_state: phase,
                grapple_release_time: state.grapple_release_time,
                grapple_no_knockback: state.grapple_no_knockback,
            },
        ));
    }
    Ok((match_state, players, grapple))
}

// ---------------------------------------------------------------------------
// Live layer (`Q2CtfFlags` in `flags.ts`): entity + inventory + print
// orchestration over the pickup/frag/drop kernels above, driven through
// the shared [`Q2MpHost`] seam.
// ---------------------------------------------------------------------------

/// Flag item id (`CTF_FLAGS[team].item`).
pub fn ctf_flag_item(team: i32) -> &'static str {
    if team == 1 {
        "q2:item_flag_team1"
    } else {
        "q2:item_flag_team2"
    }
}

/// Flag model (`CTF_FLAGS[team].model`).
pub fn ctf_flag_model(team: i32) -> &'static str {
    if team == 1 {
        "players/male/flag1.md2"
    } else {
        "players/male/flag2.md2"
    }
}

/// Flag icon (`CTF_FLAGS[team].icon`).
pub fn ctf_flag_icon(team: i32) -> &'static str {
    if team == 1 { "i_ctf1" } else { "i_ctf2" }
}

/// Carried flag for an actor (`ctfCarriedFlag`: team1 item wins).
pub fn carried_ctf_flag(host: &impl Q2MpHost, actor: &ActorId) -> Option<i32> {
    if host.inventory_count(actor, "q2:item_flag_team1") > 0 {
        Some(1)
    } else if host.inventory_count(actor, "q2:item_flag_team2") > 0 {
        Some(2)
    } else {
        None
    }
}

/// Visibility check (`ctfCanSee`): push surfaces never see; any of the 8
/// body corners tracing with fraction 1 from the viewer eye succeeds.
pub fn ctf_can_see(host: &impl Q2MpHost, target: &ActorId, viewer: &ActorId) -> bool {
    let Some(target_body) = host.entity(target) else {
        return false;
    };
    if target_body.motion == "push" {
        return false;
    }
    let Some(viewer_body) = host.entity(viewer) else {
        return false;
    };
    let eye = vadd(viewer_body.origin, [0.0, 0.0, viewer_body.view_height]);
    for x in [target_body.bounds_min[0], target_body.bounds_max[0]] {
        for y in [target_body.bounds_min[1], target_body.bounds_max[1]] {
            for z in [target_body.bounds_min[2], target_body.bounds_max[2]] {
                let end = vadd(target_body.origin, [x, y, z]);
                if host.trace(eye, end, Some(viewer), 3).fraction == 1.0 {
                    return true;
                }
            }
        }
    }
    false
}

/// `Q2CtfFlags` live class (`flags.ts`). Stateless; session state travels in
/// `states` / `match_state` passed by the `Q2Ctf` orchestrator.
pub struct Q2CtfFlags;

impl Q2CtfFlags {
    /// Item registration rows (`register`: flag pickup + sound).
    pub fn registered_classnames() -> [&'static str; 2] {
        ["item_flag_team1", "item_flag_team2"]
    }

    /// Callback names (`callbacks`: flag think/touch families).
    pub fn think_callbacks() -> [&'static str; 3] {
        ["CTFFlagThink", "CTFFlagSetup", "CTFDropFlagThink"]
    }
    pub fn touch_callbacks() -> [&'static str; 2] {
        ["CTFDropFlagTouch", "CTF_FlagTouch"]
    }

    /// `spawn`: team model/effect/render/frame, then the setup trace.
    pub fn spawn(host: &mut impl Q2MpHost, actor: &ActorId) -> bool {
        let Some(snapshot) = host.entity(actor) else {
            return false;
        };
        let Some(team) = flag_team(&snapshot.classname) else {
            return false;
        };
        if snapshot.model.is_empty() {
            host.set_model(actor, ctf_flag_model(team));
        }
        host.set_effects(actor, snapshot.effects | flag_effect(team));
        host.set_render_flags(actor, snapshot.render_flags | 512);
        host.set_frame(actor, FLAG_FRAME_BASE);
        host.schedule(actor, host.frame_seconds() * 2.0, "CTFFlagSetup");
        true
    }

    /// `CTFFlagSetup`: settle the base flag onto the ground.
    pub fn setup_think(host: &mut impl Q2MpHost, actor: &ActorId) {
        let Some(snapshot) = host.entity(actor) else {
            return;
        };
        let origin = snapshot.origin;
        let bounds_min = [-15.0, -15.0, -15.0];
        let bounds_max = [15.0, 15.0, 15.0];
        let trace = host.trace(origin, vadd(origin, [0.0, 0.0, -SETUP_DROP]), Some(actor), 3);
        let _ = bounds_min;
        let _ = bounds_max;
        if trace.start_solid {
            host.diagnostic(format!("CTFFlagSetup: {} starts solid", snapshot.classname));
            host.remove(actor);
            return;
        }
        host.set_origin(actor, trace.end);
        host.set_touch(actor, Some("CTF_FlagTouch"));
        host.set_solid(actor, "trigger");
        host.set_motion(actor, "toss");
        host.show(actor);
        host.schedule(actor, 0.1, "CTFFlagThink");
    }

    /// `CTFFlagThink`: 16-frame wave while the flag is solid.
    pub fn animate_think(host: &mut impl Q2MpHost, actor: &ActorId) {
        if let Some(snapshot) = host.entity(actor) {
            if snapshot.solid != "none" {
                host.set_frame(actor, flag_frame(snapshot.frame));
            }
        }
        host.show(actor);
        host.schedule(actor, 0.1, "CTFFlagThink");
    }

    /// `CTF_FlagTouch` / `CTFDropFlagTouch` dispatch.
    pub fn touch(
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, Q2CtfPlayerState>,
        match_state: &mut Q2CtfMatchState,
        flag: &ActorId,
        picker: &ActorId,
        dropped_touch: bool,
    ) {
        if dropped_touch {
            if let Some(snapshot) = host.entity(flag) {
                if snapshot.owner.as_ref() == Some(picker) && host.now() < snapshot.timestamp + DROP_GRACE
                {
                    return;
                }
            }
        }
        Self::pickup(host, states, match_state, flag, picker);
    }

    /// `CTFDropFlagThink`: the dropped flag returns after 30s.
    pub fn dropped_think(host: &mut impl Q2MpHost, actor: &ActorId) {
        if let Some(snapshot) = host.entity(actor) {
            if let Some(team) = flag_team(&snapshot.classname) {
                Self::reset_flag(host, team);
                host.print(
                    &format!("The {} flag has returned!\n", ctf_team_name(team)),
                    None,
                    "high",
                );
            }
        }
    }

    /// Base flag entity (spawnflags without the 0x30000 drop bits).
    pub fn base(host: &impl Q2MpHost, team: i32) -> Option<ActorId> {
        let classname = if team == 1 {
            "item_flag_team1"
        } else {
            "item_flag_team2"
        };
        host.find_classname(classname).into_iter().find(|id| {
            host.entity(&id)
                .map(|snapshot| (snapshot.spawnflags & DROPPED_MASK) == 0)
                .unwrap_or(false)
        })
    }

    /// Flag location state (`state`): dropped bodies win over the base check.
    pub fn flag_state(host: &impl Q2MpHost, team: i32) -> &'static str {
        let classname = if team == 1 {
            "item_flag_team1"
        } else {
            "item_flag_team2"
        };
        let dropped = host.find_classname(classname).into_iter().any(|id| {
            host.entity(&id)
                .map(|snapshot| (snapshot.spawnflags & DROPPED_MASK) != 0)
                .unwrap_or(false)
        });
        if dropped {
            return "dropped";
        }
        let base = Self::base(host, team);
        match base.and_then(|id| host.entity(&id)) {
            Some(snapshot) if snapshot.solid == "trigger" => "base",
            _ => "taken",
        }
    }

    /// `reset`: return one team's flag to its stand.
    pub fn reset_flag(host: &mut impl Q2MpHost, team: i32) {
        let classname = if team == 1 {
            "item_flag_team1"
        } else {
            "item_flag_team2"
        };
        for id in host.find_classname(classname) {
            let Some(snapshot) = host.entity(&id) else {
                continue;
            };
            if (snapshot.spawnflags & DROPPED_MASK) != 0 {
                host.remove(&id);
            } else {
                host.set_visible(&id, true);
                host.set_server_flags(&id, snapshot.server_flags & !1);
                host.set_solid(&id, "trigger");
                host.show(&id);
                host.entity_event(&id, 1);
            }
        }
    }

    /// `resetAll`: return both flags.
    pub fn reset_all(host: &mut impl Q2MpHost) {
        Self::reset_flag(host, 1);
        Self::reset_flag(host, 2);
    }

    /// `targets`: fire the map use-targets once per flag.
    fn targets(host: &mut impl Q2MpHost, flag: &ActorId, actor: &ActorId) {
        if let Some(snapshot) = host.entity(flag) {
            if (snapshot.spawnflags & TARGETS_FLAG) == 0 {
                host.set_spawnflags(flag, snapshot.spawnflags | TARGETS_FLAG);
                host.use_targets(flag, actor);
            }
        }
    }

    fn flag_sound(host: &mut impl Q2MpHost, flag: &ActorId, path: &str) {
        let origin = host.entity(flag).map(|s| s.origin).unwrap_or([0.0, 0.0, 0.0]);
        host.sound_at(flag, origin, path, 2, 1.0, 0, true);
    }

    /// `pickup`: return / capture / take a flag against the shared states.
    pub fn pickup(
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, Q2CtfPlayerState>,
        match_state: &mut Q2CtfMatchState,
        flag: &ActorId,
        picker: &ActorId,
    ) {
        if match_state.phase == MatchPhase::Setup || match_state.phase == MatchPhase::Pregame {
            return;
        }
        let Some(snapshot) = host.entity(flag) else {
            return;
        };
        let Some(team) = flag_team(&snapshot.classname) else {
            return;
        };
        let Some(state) = states.get(picker) else {
            return;
        };
        let picker_team = state.team;
        if picker_team == 0 || host.entity(picker).is_none() || host.player_spectator(picker) || host.health(picker) <= 0
        {
            return;
        }
        if snapshot.solid != "trigger" {
            return;
        }
        let now = host.now();
        let enemy = other_ctf_team(team);
        let dropped = (snapshot.spawnflags & DROPPED_MASK) != 0;
        let picker_name = host.player_name(picker);
        if picker_team == team {
            if dropped {
                host.add_score(picker, SCORE_RETURN);
                if let Some(state) = states.get_mut(picker) {
                    state.last_returned_flag = Some(now);
                }
                host.print(
                    &format!("{} returned the {} flag!\n", picker_name, ctf_team_name(team)),
                    None,
                    "high",
                );
                Self::flag_sound(host, flag, "ctf/flagret.wav");
                Self::reset_flag(host, team);
                return;
            }
            if host.inventory_count(picker, ctf_flag_item(enemy)) == 0 {
                Self::targets(host, flag, picker);
                return;
            }
            host.inventory_consume(picker, ctf_flag_item(enemy), 1);
            if team == 1 { match_state.team1 += 1; } else { match_state.team2 += 1; }
            match_state.last_flag_capture = Some(now);
            match_state.last_capture_team = Some(team);
            host.add_score(picker, SCORE_CAPTURE);
            let ghost_code = states.get(picker).and_then(|s| s.ghost_code);
            if let Some(code) = ghost_code {
                if let Some(ghost) = match_state.ghosts.iter_mut().find(|g| g.code == code) {
                    ghost.captures += 1;
                }
            }
            host.print(
                &format!("{} captured the {} flag!\n", picker_name, ctf_team_name(enemy)),
                None,
                "high",
            );
            Self::flag_sound(host, flag, "ctf/flagcap.wav");
            let teammates: Vec<ActorId> = host.players();
            for mate in teammates {
                let Some(member) = states.get(&mate) else { continue; };
                if member.team != team {
                    if let Some(member) = states.get_mut(&mate) {
                        member.last_hurt_carrier = None;
                    }
                    continue;
                }
                if mate != *picker {
                    host.add_score(&mate, 10);
                }
                let (returned, fragged) = {
                    let member = states.get(&mate).unwrap();
                    (member.last_returned_flag, member.last_fragged_carrier)
                };
                let mate_name = host.player_name(&mate);
                if returned.map_or(false, |at| at + ASSIST_WINDOW > now) {
                    host.add_score(&mate, SCORE_ASSIST_RETURN);
                    host.print(
                        &format!("{} gets an assist for returning the flag!\n", mate_name),
                        None,
                        "high",
                    );
                }
                if fragged.map_or(false, |at| at + ASSIST_WINDOW > now) {
                    host.add_score(&mate, SCORE_ASSIST_FRAG);
                    host.print(
                        &format!("{} gets an assist for fragging the flag carrier!\n", mate_name),
                        None,
                        "high",
                    );
                }
            }
            Self::reset_all(host);
            Self::targets(host, flag, picker);
            return;
        }
        if host.inventory_count(picker, ctf_flag_item(team)) != 0 {
            return;
        }
        host.inventory_configure(picker, ctf_flag_item(team), 0, 1);
        host.inventory_give(picker, ctf_flag_item(team), 1);
        if let Some(state) = states.get_mut(picker) {
            state.flag_since = now;
        }
        host.print(
            &format!("{} got the {} flag!\n", picker_name, ctf_team_name(team)),
            None,
            "high",
        );
        host.pickup_emit(picker, ctf_flag_item(team), &format!("{} Flag", if team == 1 { "Red" } else { "Blue" }), ctf_flag_icon(team));
        host.entity_sound(picker, "ctf/flagtk.wav", 3, 1.0, 1);
        Self::targets(host, flag, picker);
        if !host.is_live(flag) {
            return;
        }
        if dropped {
            host.remove(flag);
        } else {
            host.set_visible(flag, false);
            let flags = host.entity(flag).map(|s| s.server_flags).unwrap_or(0);
            host.set_server_flags(flag, flags | 1);
            host.set_solid(flag, "none");
            host.show(flag);
        }
    }

    /// `drop`: toss the carried flag ahead of the player.
    pub fn drop(host: &mut impl Q2MpHost, player: &ActorId) -> Option<ActorId> {
        let team = carried_ctf_flag(host, player)?;
        let classname = if team == 1 { "item_flag_team1" } else { "item_flag_team2" };
        let dropped = host.create(classname);
        host.set_model(&dropped, ctf_flag_model(team));
        host.set_effects(&dropped, flag_effect(team));
        host.set_render_flags(&dropped, 512);
        host.set_spawnflags(&dropped, DROPPED_SPAWNFLAGS);
        host.set_owner(&dropped, Some(player));
        host.set_timestamp(&dropped, host.now());
        host.set_touch(&dropped, Some("CTFDropFlagTouch"));
        let body = host.entity(player)?;
        let forward = crate::q2_entities::movedir(host.player_view_angles(player));
        let start = body.origin;
        let end = vsub(vadd(start, vscale(forward, DROP_FORWARD)), [0.0, 0.0, DROP_DOWN]);
        let origin = host.trace(start, end, Some(player), 3).end;
        let velocity = drop_velocity(forward);
        host.move_entity(&dropped, origin, velocity, [-15.0, -15.0, -15.0], [15.0, 15.0, 15.0]);
        host.set_solid(&dropped, "trigger");
        host.set_motion(&dropped, "toss");
        host.show(&dropped);
        host.schedule(&dropped, RETURN_DELAY, "CTFDropFlagThink");
        host.inventory_consume(player, ctf_flag_item(team), 1);
        let name = host.player_name(player);
        host.print(&format!("{} lost the {} flag!\n", name, ctf_team_name(team)), None, "high");
        Some(dropped)
    }

    /// `hurtCarrier`: remember the last enemy who hurt the carrier.
    pub fn hurt_carrier(
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, Q2CtfPlayerState>,
        target: &ActorId,
        attacker: Option<&ActorId>,
    ) {
        let (Some(attacker), Some(victim_team)) = (attacker, states.get(target).map(|s| s.team)) else {
            return;
        };
        let aggressor_team = match states.get(attacker) {
            Some(state) => state.team,
            None => return,
        };
        if victim_team == 0 || aggressor_team == 0 || victim_team == aggressor_team {
            return;
        }
        if carried_ctf_flag(host, target) != Some(other_ctf_team(victim_team)) {
            return;
        }
        let now = host.now();
        if let Some(state) = states.get_mut(attacker) {
            state.last_hurt_carrier = Some(now);
        }
    }

    /// `frag`: carrier/defense bonus scoring over the shared states.
    pub fn frag(
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, Q2CtfPlayerState>,
        match_state: &mut Q2CtfMatchState,
        victim: &ActorId,
        attacker: Option<&ActorId>,
    ) {
        let now = host.now();
        let victim_ghost = states.get(victim).and_then(|s| s.ghost_code);
        if let Some(code) = victim_ghost {
            if let Some(ghost) = match_state.ghosts.iter_mut().find(|g| g.code == code) {
                ghost.deaths += 1;
            }
        }
        let Some(attacker_id) = attacker else { return; };
        if attacker_id == victim {
            return;
        }
        let (target_team, source_team, source_ghost, target_hurt) = {
            let target = match states.get(victim) {
                Some(state) => state,
                None => return,
            };
            let source = match states.get(attacker_id) {
                Some(state) => state,
                None => return,
            };
            (target.team, source.team, source.ghost_code, target.last_hurt_carrier)
        };
        if source_team != 0 {
            if let Some(code) = source_ghost {
                if let Some(ghost) = match_state.ghosts.iter_mut().find(|g| g.code == code) {
                    ghost.kills += 1;
                }
            }
        }
        if target_team == 0 || source_team == 0 || target_team == source_team {
            return;
        }
        let attacker_name = host.player_name(attacker_id);
        if carried_ctf_flag(host, victim) == Some(source_team) {
            if let Some(state) = states.get_mut(attacker_id) {
                state.last_fragged_carrier = Some(now);
            }
            host.add_score(attacker_id, SCORE_CARRIER_FRAG);
            for member in states.values_mut() {
                if member.team == source_team {
                    member.last_hurt_carrier = None;
                }
            }
            host.print(
                "BONUS: 2 points for fragging enemy flag carrier.\n",
                Some(attacker_id),
                "medium",
            );
            return;
        }
        if target_hurt.map_or(false, |at| now - at < DEFENSE_HURT_WINDOW)
            && carried_ctf_flag(host, attacker_id).is_none()
        {
            host.add_score(attacker_id, SCORE_CARRIER_FRAG);
            if let Some(code) = source_ghost {
                if let Some(ghost) = match_state.ghosts.iter_mut().find(|g| g.code == code) {
                    ghost.carrier_defense += 1;
                }
            }
            host.print(
                &format!(
                    "{} defends {}'s flag carrier against an aggressive enemy\n",
                    attacker_name,
                    ctf_team_name(source_team)
                ),
                None,
                "medium",
            );
            return;
        }
        let Some(flag) = Self::base(host, source_team) else { return; };
        let near = |object: &ActorId| -> bool {
            let Some(victim_body) = host.entity(victim) else { return false; };
            let Some(attacker_body) = host.entity(attacker_id) else { return false; };
            let Some(object_body) = host.entity(object) else { return false; };
            vlen(vsub(victim_body.origin, object_body.origin)) < DEFENSE_DISTANCE
                || vlen(vsub(attacker_body.origin, object_body.origin)) < DEFENSE_DISTANCE
                || ctf_can_see(host, object, victim)
                || ctf_can_see(host, object, attacker_id)
        };
        if near(&flag) {
            host.add_score(attacker_id, SCORE_DEFENSE);
            if let Some(code) = source_ghost {
                if let Some(ghost) = match_state.ghosts.iter_mut().find(|g| g.code == code) {
                    ghost.base_defense += 1;
                }
            }
            let kind = host.entity(&flag).filter(|s| s.solid == "none").map(|_| "base").unwrap_or("flag");
            host.print(
                &format!("{} defends the {} {}.\n", attacker_name, ctf_team_name(source_team), kind),
                None,
                "medium",
            );
            return;
        }
        let carrier = host
            .players()
            .into_iter()
            .find(|id| states.get(id).map(|s| s.team) == Some(source_team) && carried_ctf_flag(host, id) == Some(target_team));
        if let Some(carrier) = carrier {
            if carrier != *attacker_id && near(&carrier) {
                host.add_score(attacker_id, SCORE_DEFENSE);
                if let Some(code) = source_ghost {
                    if let Some(ghost) = match_state.ghosts.iter_mut().find(|g| g.code == code) {
                        ghost.carrier_defense += 1;
                    }
                }
                host.print(
                    &format!("{} defends {}'s flag carrier.\n", attacker_name, ctf_team_name(source_team)),
                    None,
                    "medium",
                );
            }
        }
    }

    /// `effects`: carried-flag glow on the player entity.
    pub fn effects(host: &mut impl Q2MpHost, player: &ActorId) {
        let team = carried_ctf_flag(host, player);
        let Some(snapshot) = host.entity(player) else { return; };
        let (effects, model) = flag_effects(snapshot.effects, team, host.health(player));
        host.set_effects(player, effects);
        match model {
            Some(carried) => host.set_model3(player, ctf_flag_model(carried)),
            None => host.set_model3(player, ""),
        }
        host.show(player);
    }
}

#[cfg(test)]
mod q2_ctf_tests {
    use super::*;

    #[test]
    fn teams_and_flags() {
        assert_eq!(flag_team("item_flag_team1"), Some(1));
        assert_eq!(flag_team("item_flag_team2"), Some(2));
        assert_eq!(flag_team("unknown"), None);
        assert_eq!(other_team(1), 2);
        assert_eq!(other_team(2), 1);
        assert_eq!(team_name(1), "RED");
        assert_eq!(team_name(2), "BLUE");
        assert_eq!(team_name(0), "UNKNOWN");
        assert_eq!(flag_effect(1), 0x40000);
        assert_eq!(flag_effect(2), 0x80000);
        assert!(is_dropped(0x10000));
        assert!(is_dropped(0x20000));
        assert!(!is_dropped(0));
        assert!(!is_dropped(TARGETS_FLAG));
    }

    #[test]
    fn frames_and_drops() {
        assert_eq!(flag_frame(173), 174);
        assert_eq!(flag_frame(188), 173);
        assert!(drop_grace(10.0, 11.5));
        assert!(!drop_grace(10.0, 12.5));
        assert_eq!(
            drop_origin([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            [24.0, 0.0, -16.0]
        );
        assert_eq!(drop_velocity([1.0, 0.0, 0.0]), [100.0, 0.0, 300.0]);
        assert_eq!(effects(0xc0000, Some(1), 100), 0x40000);
        assert_eq!(effects(0xc0000, None, 100), 0);
        assert_eq!(effects(0xc0000, Some(2), 0), 0);
        assert!(assist_due(Some(5.0), 14.0));
        assert!(!assist_due(Some(5.0), 16.0));
        assert!(defense_near(399.0));
        assert!(!defense_near(400.0));
        assert!(carrier_defense_due(Some(5.0), 12.0));
        assert!(!carrier_defense_due(Some(5.0), 13.5));
        assert_eq!(SCORE_RETURN, 1);
        assert_eq!(SCORE_CAPTURE, 15);
        assert_eq!(FOODCUBE_EFFECT, 0x200);
    }

    #[test]
    fn rules_and_teams() {
        let rules = create_q2_ctf_rules();
        assert_eq!(rules.election_percentage, 66);
        assert!(rules.match_lock);
        assert_eq!(rules.warp_list.len(), 5);
        assert_eq!(rules.capture_limit, 0);
        assert_eq!(other_ctf_team(1), 2);
        assert_eq!(other_ctf_team(2), 1);
        assert_eq!(ctf_team_name(1), "RED");
        assert_eq!(ctf_team_name(2), "BLUE");
        assert_eq!(ctf_team_name(0), "UNKNOWN");
    }

    #[test]
    fn live_pickup_and_frag() {
        // Setup/pregame gates.
        assert_eq!(
            flag_pickup(MatchPhase::Setup, Some(1), 2, false, true, &[], 0.0).0,
            FlagPickup::Ignored
        );
        assert_eq!(
            flag_pickup(MatchPhase::Game, Some(1), 0, false, true, &[], 0.0).0,
            FlagPickup::Ignored
        );
        assert_eq!(
            flag_pickup(MatchPhase::Game, Some(1), 1, true, false, &[], 0.0),
            (FlagPickup::Returned, vec![1])
        );
        assert_eq!(
            flag_pickup(MatchPhase::Game, Some(1), 1, false, false, &[], 0.0).0,
            FlagPickup::Defended
        );
        // Capture with one returned-flag assist: 15 + (10 + 1).
        let (kind, scores) = flag_pickup(
            MatchPhase::Game,
            Some(1),
            1,
            false,
            true,
            &[(Some(5.0), None)],
            10.0,
        );
        assert_eq!(kind, FlagPickup::Captured);
        assert_eq!(scores, vec![15, 11]);
        let (kind, _) = flag_pickup(MatchPhase::Game, Some(1), 2, false, false, &[], 0.0);
        assert_eq!(kind, FlagPickup::Taken);
        // Frag: carrier kill +2.
        let out = flag_frag(2, 1, false, true, None, false, false, false, false, 0.0);
        assert_eq!(out.scorer_points, 2);
        assert!(out.set_last_fragged_carrier && out.clear_hurt_carrier_team && out.ghost_kills);
        // Teammate frag: victim_deaths only.
        let out = flag_frag(1, 1, false, true, None, false, false, false, false, 0.0);
        assert!(out.victim_deaths && !out.ghost_kills && out.scorer_points == 0);
        // Drop + effects.
        assert_eq!(
            flag_drop(Some(2), 100.0),
            Some(FlagDrop {
                team: 2,
                spawnflags: DROPPED_SPAWNFLAGS,
                timestamp: 100.0,
                return_in: 30.0,
            })
        );
        assert_eq!(flag_drop(None, 0.0), None);
        assert_eq!(flag_effects(0xc0000, Some(1), 100), (0x40000, Some(1)));
        assert_eq!(MatchPhase::parse("pregame"), Some(MatchPhase::Pregame));
        assert_eq!(INITIAL_LAST_TIME, -1);
    }

    #[test]
    fn live_checkpoint_roundtrip() {
        let rules = create_q2_ctf_rules();
        let mut match_state = Q2CtfMatchState::default();
        match_state.team1 = 1;
        match_state.phase = MatchPhase::Game;
        match_state.ghosts = vec![Q2CtfGhost {
            code: 12345,
            team: 1,
            name: "zoid".to_string(),
            actor: Some((2, 1)),
            score: 3,
            deaths: 1,
            kills: 2,
            captures: 1,
            base_defense: 0,
            carrier_defense: 0,
        }];
        let actor = SavedActor {
            slot: 2,
            generation: 1,
        };
        let mut player = Q2CtfPlayerState::default();
        player.team = 1;
        player.ready = true;
        let players = vec![(actor, player)];
        let cp = capture_ctf_state(&rules, &match_state, &players, &[]);
        assert!(crate::q2_ctf_checkpoint::checkpoint_valid(&cp).is_ok());
        let (restored_match, restored_players, restored_grapple) = restore_ctf_state(&cp).unwrap();
        assert_eq!(restored_match, match_state);
        assert_eq!(restored_players, players);
        assert_eq!(restored_grapple.len(), 1);
        // Invalid phase fails restore.
        let mut bad = cp.clone();
        bad.match_state.phase = "waiting".to_string();
        assert!(restore_ctf_state(&bad).is_err());
    }
}
