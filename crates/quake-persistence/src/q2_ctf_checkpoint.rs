// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 CTF checkpoint codec.
//! Port of `decodeQ2CtfCheckpoint` / `encodeQ2CtfCheckpoint` and the
//! pure `restoreQ2Ctf` state reapplication from
//! `src/content/q2/multiplayer/ctf/checkpoint.ts`.
//! `captureQ2Ctf` dispatches over live host services and stays
//! host-bound; restore takes actor resolution from the host.

use serde_json::{json, Value};

use crate::grapple_checkpoint::CtfGrappleState;
use crate::q1_foundation::read_saved_actor;
use crate::save_image::SavedActorId;
use crate::save_value::{
    decode_checkpoint_value, encode_checkpoint_value, SaveFormatError, SaveReader,
};

/// Q2 CTF rules subset written to the checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct CtfRulesCheckpoint {
    pub force_join: String,
    pub competition: i64,
    pub match_lock: bool,
    pub election_percentage: f64,
    pub match_minutes: f64,
    pub setup_minutes: f64,
    pub start_seconds: f64,
    pub capture_limit: i64,
    pub instant_weapons: bool,
}

/// Q2 CTF player checkpoint record.
#[derive(Clone, Debug, PartialEq)]
pub struct CtfPlayerCheckpoint {
    pub team: i64,
    pub spawn_state: i64,
    pub last_hurt_carrier: Option<f64>,
    pub last_returned_flag: Option<f64>,
    pub last_fragged_carrier: Option<f64>,
    pub flag_since: f64,
    pub voted: bool,
    pub ready: bool,
    pub admin: bool,
    pub id_view: bool,
    pub ghost_code: Option<i64>,
    pub grapple: Option<SavedActorId>,
    pub grapple_state: String,
    pub grapple_release_time: f64,
    pub grapple_no_knockback: Option<bool>,
    pub regen_time: f64,
    pub tech_sound_time: f64,
    pub last_tech_message: f64,
    pub match_respawn_at: Option<f64>,
}

/// Q2 CTF ghost checkpoint record.
#[derive(Clone, Debug, PartialEq)]
pub struct CtfGhostCheckpoint {
    pub code: i64,
    pub team: i64,
    pub name: String,
    pub actor: Option<SavedActorId>,
    pub score: i64,
    pub deaths: i64,
    pub kills: i64,
    pub captures: i64,
    pub base_defense: i64,
    pub carrier_defense: i64,
}

/// Q2 CTF election checkpoint record.
#[derive(Clone, Debug, PartialEq)]
pub struct CtfElectionCheckpoint {
    pub kind: String,
    pub target: SavedActorId,
    pub map: String,
    pub message: String,
    pub votes: i64,
    pub needed: i64,
    pub expires: f64,
}

/// Q2 CTF match checkpoint record.
#[derive(Clone, Debug, PartialEq)]
pub struct CtfMatchCheckpoint {
    pub team1: i64,
    pub team2: i64,
    pub total1: i64,
    pub total2: i64,
    pub last_flag_capture: Option<f64>,
    pub last_capture_team: Option<i64>,
    pub phase: String,
    pub match_time: f64,
    pub last_time: i64,
    pub election: Option<CtfElectionCheckpoint>,
    pub ghosts: Vec<CtfGhostCheckpoint>,
}

/// `Q2CtfCheckpoint` in `src/content/q2/multiplayer/ctf/checkpoint.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CtfCheckpoint {
    pub version: i64,
    pub rules: CtfRulesCheckpoint,
    pub match_: CtfMatchCheckpoint,
    pub players: Vec<(SavedActorId, CtfPlayerCheckpoint)>,
}

/// `encodeQ2CtfCheckpoint` in `src/content/q2/multiplayer/ctf/checkpoint.ts`.
pub fn encode_q2_ctf_checkpoint(checkpoint: &Q2CtfCheckpoint) -> Result<Vec<u8>, String> {
    encode_checkpoint_value(&checkpoint.to_value()).map_err(|err| err.message)
}

impl Q2CtfCheckpoint {
    /// Checkpoint value for `encode_checkpoint_value`.
    pub fn to_value(&self) -> Value {
        let nullable_actor = |actor: &Option<SavedActorId>| -> Value {
            match actor {
                Some(id) => json!({"slot": id.slot, "generation": id.generation}),
                None => Value::Null,
            }
        };
        json!({
            "version": self.version,
            "rules": {
                "forceJoin": self.rules.force_join,
                "competition": self.rules.competition,
                "matchLock": self.rules.match_lock,
                "electionPercentage": self.rules.election_percentage,
                "matchMinutes": self.rules.match_minutes,
                "setupMinutes": self.rules.setup_minutes,
                "startSeconds": self.rules.start_seconds,
                "captureLimit": self.rules.capture_limit,
                "instantWeapons": self.rules.instant_weapons,
            },
            "match": {
                "team1": self.match_.team1,
                "team2": self.match_.team2,
                "total1": self.match_.total1,
                "total2": self.match_.total2,
                "lastFlagCapture": self.match_.last_flag_capture,
                "lastCaptureTeam": self.match_.last_capture_team,
                "phase": self.match_.phase,
                "matchTime": self.match_.match_time,
                "lastTime": self.match_.last_time,
                "election": self.match_.election.as_ref().map(|election| json!({
                    "kind": election.kind,
                    "target": nullable_actor(&Some(election.target.clone())),
                    "map": election.map,
                    "message": election.message,
                    "votes": election.votes,
                    "needed": election.needed,
                    "expires": election.expires,
                })),
                "ghosts": self.match_.ghosts.iter().map(|ghost| json!({
                    "code": ghost.code,
                    "team": ghost.team,
                    "name": ghost.name,
                    "actor": nullable_actor(&ghost.actor),
                    "score": ghost.score,
                    "deaths": ghost.deaths,
                    "kills": ghost.kills,
                    "captures": ghost.captures,
                    "baseDefense": ghost.base_defense,
                    "carrierDefense": ghost.carrier_defense,
                })).collect::<Vec<_>>(),
            },
            "players": self.players.iter().map(|(actor, state)| json!({
                "actor": nullable_actor(&Some(actor.clone())),
                "state": {
                    "team": state.team,
                    "spawnState": state.spawn_state,
                    "lastHurtCarrier": state.last_hurt_carrier,
                    "lastReturnedFlag": state.last_returned_flag,
                    "lastFraggedCarrier": state.last_fragged_carrier,
                    "flagSince": state.flag_since,
                    "voted": state.voted,
                    "ready": state.ready,
                    "admin": state.admin,
                    "idView": state.id_view,
                    "ghostCode": state.ghost_code,
                    "grapple": nullable_actor(&state.grapple),
                    "grappleState": state.grapple_state,
                    "grappleReleaseTime": state.grapple_release_time,
                    "grappleNoKnockback": state.grapple_no_knockback,
                    "regenTime": state.regen_time,
                    "techSoundTime": state.tech_sound_time,
                    "lastTechMessage": state.last_tech_message,
                    "matchRespawnAt": state.match_respawn_at,
                },
            })).collect::<Vec<_>>(),
        })
    }
}

/// `decodeQ2CtfCheckpoint` in `src/content/q2/multiplayer/ctf/checkpoint.ts`.
pub fn decode_q2_ctf_checkpoint(bytes: &[u8]) -> Result<Q2CtfCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    let reader = SaveReader::with_path(&value, "q2-ctf");
    let rules = reader.field("rules")?;
    let match_ = reader.field("match")?;
    Ok(Q2CtfCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        rules: CtfRulesCheckpoint {
            force_join: rules.field("forceJoin")?.choice(&["", "red", "blue"])?,
            competition: rules.field("competition")?.integer(0)?,
            match_lock: rules.field("matchLock")?.boolean()?,
            election_percentage: rules.field("electionPercentage")?.finite()?,
            match_minutes: rules.field("matchMinutes")?.finite()?,
            setup_minutes: rules.field("setupMinutes")?.finite()?,
            start_seconds: rules.field("startSeconds")?.finite()?,
            capture_limit: rules.field("captureLimit")?.integer(0)?,
            instant_weapons: rules.field("instantWeapons")?.boolean()?,
        },
        match_: CtfMatchCheckpoint {
            team1: match_.field("team1")?.integer(0)?,
            team2: match_.field("team2")?.integer(0)?,
            total1: match_.field("total1")?.integer(i64::MIN)?,
            total2: match_.field("total2")?.integer(i64::MIN)?,
            last_flag_capture: match_.field("lastFlagCapture")?.nullable(|f| f.finite())?,
            last_capture_team: match_.field("lastCaptureTeam")?.nullable(|f| f.choice_i64(&[1, 2]))?,
            phase: match_.field("phase")?.choice(&["none", "setup", "pregame", "game", "post"])?,
            match_time: match_.field("matchTime")?.finite()?,
            last_time: match_.field("lastTime")?.integer(i64::MIN)?,
            election: match_.field("election")?.nullable(|election| {
                Ok(CtfElectionCheckpoint {
                    kind: election.field("kind")?.choice(&["match", "admin", "map"])?,
                    target: read_saved_actor(&election.field("target")?)?,
                    map: election.field("map")?.string()?,
                    message: election.field("message")?.string()?,
                    votes: election.field("votes")?.integer(0)?,
                    needed: election.field("needed")?.integer(1)?,
                    expires: election.field("expires")?.finite()?,
                })
            })?,
            ghosts: match_.field("ghosts")?.list(|ghost| {
                Ok(CtfGhostCheckpoint {
                    code: ghost.field("code")?.integer(10000)?,
                    team: ghost.field("team")?.choice_i64(&[1, 2])?,
                    name: ghost.field("name")?.string()?,
                    actor: ghost.field("actor")?.nullable(|f| read_saved_actor(&f))?,
                    score: ghost.field("score")?.integer(i64::MIN)?,
                    deaths: ghost.field("deaths")?.integer(0)?,
                    kills: ghost.field("kills")?.integer(0)?,
                    captures: ghost.field("captures")?.integer(0)?,
                    base_defense: ghost.field("baseDefense")?.integer(0)?,
                    carrier_defense: ghost.field("carrierDefense")?.integer(0)?,
                })
            })?,
        },
        players: reader
            .field("players")?
            .list(|entry| {
                Ok((
                    read_saved_actor(&entry.field("actor")?)?,
                    read_player_checkpoint(&entry.field("state")?)?,
                ))
            })?,
    })
}

fn read_player_checkpoint(reader: &SaveReader<'_>) -> Result<CtfPlayerCheckpoint, SaveFormatError> {
    Ok(CtfPlayerCheckpoint {
        team: reader.field("team")?.choice_i64(&[0, 1, 2])?,
        spawn_state: reader.field("spawnState")?.integer(0)?,
        last_hurt_carrier: reader.field("lastHurtCarrier")?.nullable(|f| f.finite())?,
        last_returned_flag: reader.field("lastReturnedFlag")?.nullable(|f| f.finite())?,
        last_fragged_carrier: reader.field("lastFraggedCarrier")?.nullable(|f| f.finite())?,
        flag_since: reader.field("flagSince")?.finite()?,
        voted: reader.field("voted")?.boolean()?,
        ready: reader.field("ready")?.boolean()?,
        admin: reader.field("admin")?.boolean()?,
        id_view: reader.field("idView")?.boolean()?,
        ghost_code: reader.field("ghostCode")?.nullable(|f| f.integer(10000))?,
        grapple: reader.field("grapple")?.nullable(|f| read_saved_actor(&f))?,
        grapple_state: reader.field("grappleState")?.choice(&["fly", "pull", "hang"])?,
        grapple_release_time: reader.field("grappleReleaseTime")?.finite()?,
        grapple_no_knockback: match reader.field("grappleNoKnockback")?.raw() {
            None => None,
            Some(_) => reader.field("grappleNoKnockback")?.nullable(|f| f.boolean())?,
        },
        regen_time: reader.field("regenTime")?.finite()?,
        tech_sound_time: reader.field("techSoundTime")?.finite()?,
        last_tech_message: reader.field("lastTechMessage")?.finite()?,
        match_respawn_at: reader.field("matchRespawnAt")?.nullable(|f| f.finite())?,
    })
}

/// `restoreQ2Ctf` failure when a saved player actor has no shared
/// player/entity (`game.entity(actor.id) === null ||
/// context.hooks.player(actor.id) === null`).
pub const RESTORE_ERROR: &str =
    "CTF restore requires the existing shared player and source entity";

fn restore_error(message: &str) -> SaveFormatError {
    SaveFormatError {
        path: "q2-ctf".to_string(),
        message: message.to_string(),
    }
}

fn missing_actor_error(saved: &SavedActorId) -> SaveFormatError {
    restore_error(&format!(
        "Q2 checkpoint references missing actor {}:{}",
        saved.slot, saved.generation
    ))
}

/// Match-private player state reapplied by `restoreQ2Ctf`
/// (`Object.assign(state, matchState)`); the grapple fields split off
/// into [`CtfGrappleState`] through the equipment hook.
#[derive(Clone, Debug, PartialEq)]
pub struct RestoredCtfPlayerState {
    pub team: i64,
    pub spawn_state: i64,
    pub last_hurt_carrier: Option<f64>,
    pub last_returned_flag: Option<f64>,
    pub last_fragged_carrier: Option<f64>,
    pub flag_since: f64,
    pub voted: bool,
    pub ready: bool,
    pub admin: bool,
    pub id_view: bool,
    pub ghost_code: Option<i64>,
    pub regen_time: f64,
    pub tech_sound_time: f64,
    pub last_tech_message: f64,
    pub match_respawn_at: Option<f64>,
}

/// Ghost record reapplied by `restoreQ2Ctf`, actor resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct RestoredCtfGhost {
    pub code: i64,
    pub team: i64,
    pub name: String,
    pub actor: Option<SavedActorId>,
    pub score: i64,
    pub deaths: i64,
    pub kills: i64,
    pub captures: i64,
    pub base_defense: i64,
    pub carrier_defense: i64,
}

/// Election reapplied by `restoreQ2Ctf`, target resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct RestoredCtfElection {
    pub kind: String,
    pub target: SavedActorId,
    pub map: String,
    pub message: String,
    pub votes: i64,
    pub needed: i64,
    pub expires: f64,
}

/// Match state reapplied by `restoreQ2Ctf`.
#[derive(Clone, Debug, PartialEq)]
pub struct RestoredCtfMatch {
    pub team1: i64,
    pub team2: i64,
    pub total1: i64,
    pub total2: i64,
    pub last_flag_capture: Option<f64>,
    pub last_capture_team: Option<i64>,
    pub phase: String,
    pub match_time: f64,
    pub last_time: i64,
    pub election: Option<RestoredCtfElection>,
    pub ghosts: Vec<RestoredCtfGhost>,
}

/// Live CTF state reapplied by [`restore_q2_ctf`]. Secret rules
/// (`adminPassword`/`warpList`) stay with the host rules; the
/// checkpoint never carries them.
#[derive(Clone, Debug, PartialEq)]
pub struct RestoredQ2Ctf {
    pub rules: CtfRulesCheckpoint,
    pub match_: RestoredCtfMatch,
    pub players: Vec<(SavedActorId, RestoredCtfPlayerState)>,
    pub grapple: Vec<(SavedActorId, CtfGrappleState)>,
}

/// `restoreQ2Ctf` grapple split: prediction stays suppressed only for a
/// classic-edition player still hanging on a live grapple.
pub fn grapple_prediction_suppressed(
    is_classic: bool,
    grapple: &Option<SavedActorId>,
    grapple_state: &str,
) -> bool {
    is_classic && grapple.is_some() && grapple_state == "hang"
}

/// `restoreQ2Ctf` ghost reapplication: a saved ghost actor resolves to
/// a live actor; `None` ghosts stay actor-less.
pub fn reapply_ghost_actor(
    actor: &Option<SavedActorId>,
    resolve: &dyn Fn(&SavedActorId) -> Option<SavedActorId>,
) -> Option<SavedActorId> {
    actor.as_ref().and_then(|saved| resolve(saved))
}

/// `restoreQ2Ctf` election reapplication: the saved target always
/// resolves (a null resolution is a restore failure at the host).
pub fn reapply_election_target(
    election: &CtfElectionCheckpoint,
    resolve: &dyn Fn(&SavedActorId) -> Option<SavedActorId>,
) -> Option<SavedActorId> {
    resolve(&election.target)
}

/// `restoreQ2Ctf` state reapplication: the match-private player fields
/// (`Object.assign(state, matchState)`), grapple fields removed.
pub fn reapply_player_state(state: &CtfPlayerCheckpoint) -> RestoredCtfPlayerState {
    RestoredCtfPlayerState {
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
    }
}

/// `restoreQ2Ctf` grapple reapplication: the grapple fields reapplied
/// through the equipment hook; a saved grapple actor that does not
/// resolve is a restore failure.
pub fn reapply_player_grapple(
    state: &CtfPlayerCheckpoint,
    resolve: &dyn Fn(&SavedActorId) -> Option<SavedActorId>,
) -> Result<CtfGrappleState, SaveFormatError> {
    let grapple = match &state.grapple {
        None => None,
        Some(saved) => Some(resolve(saved).ok_or_else(|| missing_actor_error(saved))?),
    };
    Ok(CtfGrappleState {
        grapple,
        grapple_state: state.grapple_state.clone(),
        grapple_release_time: state.grapple_release_time,
        grapple_no_knockback: state.grapple_no_knockback,
    })
}

/// `restoreQ2Ctf` ghost reapplication over one ghost record.
pub fn reapply_ghost(
    ghost: &CtfGhostCheckpoint,
    resolve: &dyn Fn(&SavedActorId) -> Option<SavedActorId>,
) -> RestoredCtfGhost {
    RestoredCtfGhost {
        code: ghost.code,
        team: ghost.team,
        name: ghost.name.clone(),
        actor: reapply_ghost_actor(&ghost.actor, resolve),
        score: ghost.score,
        deaths: ghost.deaths,
        kills: ghost.kills,
        captures: ghost.captures,
        base_defense: ghost.base_defense,
        carrier_defense: ghost.carrier_defense,
    }
}

/// `restoreQ2Ctf` election reapplication over one election record.
pub fn reapply_election(
    election: &CtfElectionCheckpoint,
    resolve: &dyn Fn(&SavedActorId) -> Option<SavedActorId>,
) -> Result<RestoredCtfElection, SaveFormatError> {
    Ok(RestoredCtfElection {
        kind: election.kind.clone(),
        target: reapply_election_target(election, resolve)
            .ok_or_else(|| missing_actor_error(&election.target))?,
        map: election.map.clone(),
        message: election.message.clone(),
        votes: election.votes,
        needed: election.needed,
        expires: election.expires,
    })
}

/// `restoreQ2Ctf` in `src/content/q2/multiplayer/ctf/checkpoint.ts`:
/// reapply rules, match (election/ghosts) and per-player state from a
/// decoded checkpoint. Every saved player actor must resolve to the
/// existing shared player and source entity, otherwise the restore
/// fails with [`RESTORE_ERROR`].
pub fn restore_q2_ctf(
    checkpoint: &Q2CtfCheckpoint,
    resolve: &dyn Fn(&SavedActorId) -> Option<SavedActorId>,
) -> Result<RestoredQ2Ctf, SaveFormatError> {
    let mut players = Vec::with_capacity(checkpoint.players.len());
    let mut grapple = Vec::with_capacity(checkpoint.players.len());
    for (saved, state) in &checkpoint.players {
        let actor = resolve(saved).ok_or_else(|| restore_error(RESTORE_ERROR))?;
        grapple.push((actor.clone(), reapply_player_grapple(state, resolve)?));
        players.push((actor, reapply_player_state(state)));
    }
    let match_ = &checkpoint.match_;
    Ok(RestoredQ2Ctf {
        rules: checkpoint.rules.clone(),
        match_: RestoredCtfMatch {
            team1: match_.team1,
            team2: match_.team2,
            total1: match_.total1,
            total2: match_.total2,
            last_flag_capture: match_.last_flag_capture,
            last_capture_team: match_.last_capture_team,
            phase: match_.phase.clone(),
            match_time: match_.match_time,
            last_time: match_.last_time,
            election: match_
                .election
                .as_ref()
                .map(|election| reapply_election(election, resolve))
                .transpose()?,
            ghosts: match_
                .ghosts
                .iter()
                .map(|ghost| reapply_ghost(ghost, resolve))
                .collect(),
        },
        players,
        grapple,
    })
}

#[cfg(test)]
mod q2_ctf_checkpoint_tests {
    use super::*;

    fn checkpoint() -> Q2CtfCheckpoint {
        Q2CtfCheckpoint {
            version: 1,
            rules: CtfRulesCheckpoint {
                force_join: String::new(),
                competition: 0,
                match_lock: false,
                election_percentage: 50.0,
                match_minutes: 20.0,
                setup_minutes: 1.0,
                start_seconds: 3.0,
                capture_limit: 10,
                instant_weapons: false,
            },
            match_: CtfMatchCheckpoint {
                team1: 2,
                team2: 1,
                total1: 0,
                total2: 0,
                last_flag_capture: None,
                last_capture_team: None,
                phase: "game".to_string(),
                match_time: 120.0,
                last_time: 0,
                election: None,
                ghosts: vec![],
            },
            players: vec![(
                SavedActorId { slot: 1, generation: 0 },
                CtfPlayerCheckpoint {
                    team: 1,
                    spawn_state: 0,
                    last_hurt_carrier: None,
                    last_returned_flag: None,
                    last_fragged_carrier: None,
                    flag_since: 0.0,
                    voted: false,
                    ready: true,
                    admin: false,
                    id_view: true,
                    ghost_code: None,
                    grapple: None,
                    grapple_state: "fly".to_string(),
                    grapple_release_time: 0.0,
                    grapple_no_knockback: None,
                    regen_time: 0.0,
                    tech_sound_time: 0.0,
                    last_tech_message: 0.0,
                    match_respawn_at: None,
                },
            )],
        }
    }

    #[test]
    fn roundtrip() {
        let checkpoint = checkpoint();
        let bytes = encode_q2_ctf_checkpoint(&checkpoint).unwrap();
        let decoded = decode_q2_ctf_checkpoint(&bytes).unwrap();
        assert_eq!(decoded, checkpoint);
    }

    #[test]
    fn rejects_wrong_version() {
        let value = checkpoint().to_value();
        let mut object = serde_json::to_value(value).unwrap();
        object["version"] = json!(2);
        let bytes = encode_checkpoint_value(&object).unwrap();
        assert!(decode_q2_ctf_checkpoint(&bytes).is_err());
    }
}
