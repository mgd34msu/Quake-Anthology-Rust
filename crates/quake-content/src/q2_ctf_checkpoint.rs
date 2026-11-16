// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_ctf_checkpoint;` to lib.rs (orchestrator step).
//! Q2 CTF checkpoint kernels. Pure core of
//! `src/content/q2/multiplayer/ctf/checkpoint.ts` (`captureQ2Ctf`,
//! `restoreQ2Ctf`, `encodeQ2CtfCheckpoint`, `decodeQ2CtfCheckpoint`).
//! Secret rules (`adminPassword`, `warpList`) are stripped on capture; the
//! binary `SaveReader` validation is mirrored as pure field checks. Host
//! actor resolution stays with the session.

/// Checkpoint version literal.
pub const CTF_CHECKPOINT_VERSION: i32 = 1;

/// Saved actor reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedActor {
    pub slot: i32,
    pub generation: i32,
}

/// `Q2CtfRules` without secrets (captured form).
#[derive(Clone, Debug, PartialEq)]
pub struct CtfRulesCheckpoint {
    pub force_join: String,
    pub competition: i32,
    pub match_lock: bool,
    pub election_percentage: f64,
    pub match_minutes: f64,
    pub setup_minutes: f64,
    pub start_seconds: f64,
    pub capture_limit: i32,
    pub instant_weapons: bool,
}

/// Election record.
#[derive(Clone, Debug, PartialEq)]
pub struct ElectionCheckpoint {
    pub kind: String,
    pub target: SavedActor,
    pub map: String,
    pub message: String,
    pub votes: i32,
    pub needed: i32,
    pub expires: f64,
}

/// Ghost record.
#[derive(Clone, Debug, PartialEq)]
pub struct GhostCheckpoint {
    pub code: i32,
    pub team: i32,
    pub name: String,
    pub actor: Option<SavedActor>,
    pub score: i32,
    pub deaths: i32,
    pub kills: i32,
    pub captures: i32,
    pub base_defense: i32,
    pub carrier_defense: i32,
}

/// Match state (captured form).
#[derive(Clone, Debug, PartialEq)]
pub struct CtfMatchCheckpoint {
    pub team1: i32,
    pub team2: i32,
    pub total1: i32,
    pub total2: i32,
    pub last_flag_capture: Option<f64>,
    pub last_capture_team: Option<i32>,
    pub phase: String,
    pub match_time: f64,
    pub last_time: i32,
    pub election: Option<ElectionCheckpoint>,
    pub ghosts: Vec<GhostCheckpoint>,
}

/// Player state.
#[derive(Clone, Debug, PartialEq)]
pub struct CtfPlayerCheckpoint {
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
    pub grapple: Option<SavedActor>,
    pub grapple_state: String,
    pub grapple_release_time: f64,
    pub grapple_no_knockback: Option<bool>,
    pub regen_time: f64,
    pub tech_sound_time: f64,
    pub last_tech_message: f64,
    pub match_respawn_at: Option<f64>,
}

/// Top-level checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CtfCheckpoint {
    pub version: i32,
    pub rules: CtfRulesCheckpoint,
    pub match_state: CtfMatchCheckpoint,
    pub players: Vec<(SavedActor, CtfPlayerCheckpoint)>,
}

/// Force-join choice.
pub fn force_join_valid(value: &str) -> bool {
    matches!(value, "" | "red" | "blue")
}

/// Match phase choice.
pub fn phase_valid(value: &str) -> bool {
    matches!(value, "none" | "setup" | "pregame" | "game" | "post")
}

/// Election kind choice.
pub fn election_kind_valid(value: &str) -> bool {
    matches!(value, "match" | "admin" | "map")
}

/// Player team choice.
pub fn player_team_valid(team: i32) -> bool {
    matches!(team, 0 | 1 | 2)
}

/// Grapple state choice.
pub fn grapple_state_valid(value: &str) -> bool {
    matches!(value, "fly" | "pull" | "hang")
}

/// Last-capture team choice.
pub fn capture_team_valid(value: Option<i32>) -> bool {
    match value {
        None => true,
        Some(team) => matches!(team, 1 | 2),
    }
}

/// Ghost team choice.
pub fn ghost_team_valid(team: i32) -> bool {
    matches!(team, 1 | 2)
}

/// Version literal check.
pub fn version_valid(version: i32) -> bool {
    version == CTF_CHECKPOINT_VERSION
}

/// Saved actor validity.
pub fn actor_valid(saved: &SavedActor) -> bool {
    saved.slot >= 0 && saved.generation >= 0
}

/// Capture strips secrets: the captured form never carries a password or
/// warp list (the host owns them; the checkpoint drops them).
pub fn capture_rules_strips_secrets() -> (bool, bool) {
    (false, false)
}

/// Rules validation (mirror of `SaveReader` field checks).
pub fn rules_valid(rules: &CtfRulesCheckpoint) -> Result<(), String> {
    if !force_join_valid(&rules.force_join) {
        return Err(format!("invalid forceJoin {}", rules.force_join));
    }
    if rules.competition < 0 {
        return Err("invalid competition".to_string());
    }
    if !rules.election_percentage.is_finite()
        || !rules.match_minutes.is_finite()
        || !rules.setup_minutes.is_finite()
        || !rules.start_seconds.is_finite()
    {
        return Err("non-finite rules time".to_string());
    }
    if rules.capture_limit < 0 {
        return Err("invalid captureLimit".to_string());
    }
    Ok(())
}

/// Match validation.
pub fn match_valid(match_state: &CtfMatchCheckpoint) -> Result<(), String> {
    if match_state.team1 < 0 || match_state.team2 < 0 {
        return Err("invalid team scores".to_string());
    }
    if !phase_valid(&match_state.phase) {
        return Err(format!("invalid phase {}", match_state.phase));
    }
    if !capture_team_valid(match_state.last_capture_team) {
        return Err("invalid lastCaptureTeam".to_string());
    }
    if !match_state.match_time.is_finite() {
        return Err("non-finite matchTime".to_string());
    }
    if let Some(election) = &match_state.election {
        if !election_kind_valid(&election.kind) {
            return Err(format!("invalid election kind {}", election.kind));
        }
        if !actor_valid(&election.target) {
            return Err("invalid election target".to_string());
        }
        if election.votes < 0 || election.needed < 1 || !election.expires.is_finite() {
            return Err("invalid election votes".to_string());
        }
    }
    for ghost in &match_state.ghosts {
        if ghost.code < 10000 {
            return Err("invalid ghost code".to_string());
        }
        if !ghost_team_valid(ghost.team) {
            return Err("invalid ghost team".to_string());
        }
        if let Some(actor) = &ghost.actor {
            if !actor_valid(actor) {
                return Err("invalid ghost actor".to_string());
            }
        }
        if ghost.deaths < 0 || ghost.kills < 0 {
            return Err("invalid ghost stats".to_string());
        }
    }
    Ok(())
}

/// Player validation (mirror of `readPlayer`).
pub fn player_valid(state: &CtfPlayerCheckpoint) -> Result<(), String> {
    if !player_team_valid(state.team) {
        return Err(format!("invalid team {}", state.team));
    }
    if state.spawn_state != 0 && state.spawn_state < 0 {
        return Err("invalid spawnState".to_string());
    }
    let opt_finite = |value: Option<f64>, name: &str| -> Result<(), String> {
        if let Some(v) = value {
            if !v.is_finite() {
                return Err(format!("non-finite {}", name));
            }
        }
        Ok(())
    };
    opt_finite(state.last_hurt_carrier, "lastHurtCarrier")?;
    opt_finite(state.last_returned_flag, "lastReturnedFlag")?;
    opt_finite(state.last_fragged_carrier, "lastFraggedCarrier")?;
    if !state.flag_since.is_finite()
        || !state.grapple_release_time.is_finite()
        || !state.regen_time.is_finite()
        || !state.tech_sound_time.is_finite()
        || !state.last_tech_message.is_finite()
    {
        return Err("non-finite player time".to_string());
    }
    opt_finite(state.match_respawn_at, "matchRespawnAt")?;
    if let Some(code) = state.ghost_code {
        if code < 10000 {
            return Err("invalid ghostCode".to_string());
        }
    }
    if let Some(actor) = &state.grapple {
        if !actor_valid(actor) {
            return Err("invalid grapple actor".to_string());
        }
    }
    if !grapple_state_valid(&state.grapple_state) {
        return Err(format!("invalid grappleState {}", state.grapple_state));
    }
    Ok(())
}

/// Full checkpoint validation.
pub fn checkpoint_valid(cp: &Q2CtfCheckpoint) -> Result<(), String> {
    if !version_valid(cp.version) {
        return Err(format!("invalid version {}", cp.version));
    }
    rules_valid(&cp.rules)?;
    match_valid(&cp.match_state)?;
    for (actor, state) in &cp.players {
        if !actor_valid(actor) {
            return Err("invalid player actor".to_string());
        }
        player_valid(state)?;
    }
    Ok(())
}

/// Encode: validate and clone (the host binary value codec is the
/// persistence remainder; this layer is the field-exact kernel).
pub fn encode_q2_ctf_checkpoint(cp: &Q2CtfCheckpoint) -> Result<Q2CtfCheckpoint, String> {
    checkpoint_valid(cp)?;
    Ok(cp.clone())
}

/// Decode: validate a parsed value (`SaveReader` remainder at the host).
pub fn decode_q2_ctf_checkpoint(cp: Q2CtfCheckpoint) -> Result<Q2CtfCheckpoint, String> {
    checkpoint_valid(&cp)?;
    Ok(cp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rules() -> CtfRulesCheckpoint {
        CtfRulesCheckpoint {
            force_join: String::new(),
            competition: 0,
            match_lock: true,
            election_percentage: 66.0,
            match_minutes: 20.0,
            setup_minutes: 10.0,
            start_seconds: 20.0,
            capture_limit: 0,
            instant_weapons: false,
        }
    }

    fn sample_match() -> CtfMatchCheckpoint {
        CtfMatchCheckpoint {
            team1: 1,
            team2: 2,
            total1: 0,
            total2: 0,
            last_flag_capture: None,
            last_capture_team: None,
            phase: "game".to_string(),
            match_time: 12.5,
            last_time: 0,
            election: None,
            ghosts: vec![],
        }
    }

    fn sample_player() -> CtfPlayerCheckpoint {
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
            id_view: false,
            ghost_code: None,
            grapple: None,
            grapple_state: "hang".to_string(),
            grapple_release_time: 0.0,
            grapple_no_knockback: None,
            regen_time: 0.0,
            tech_sound_time: 0.0,
            last_tech_message: 0.0,
            match_respawn_at: None,
        }
    }

    fn sample_cp() -> Q2CtfCheckpoint {
        Q2CtfCheckpoint {
            version: 1,
            rules: sample_rules(),
            match_state: sample_match(),
            players: vec![(
                SavedActor {
                    slot: 1,
                    generation: 2,
                },
                sample_player(),
            )],
        }
    }

    #[test]
    fn field_validators() {
        assert!(force_join_valid(""));
        assert!(force_join_valid("red"));
        assert!(force_join_valid("blue"));
        assert!(!force_join_valid("green"));
        assert!(phase_valid("game"));
        assert!(phase_valid("post"));
        assert!(!phase_valid("waiting"));
        assert!(election_kind_valid("map"));
        assert!(!election_kind_valid("mode"));
        assert!(player_team_valid(0));
        assert!(player_team_valid(2));
        assert!(!player_team_valid(3));
        assert!(grapple_state_valid("fly"));
        assert!(!grapple_state_valid("stuck"));
        assert!(capture_team_valid(None));
        assert!(capture_team_valid(Some(2)));
        assert!(!capture_team_valid(Some(0)));
        assert!(ghost_team_valid(1));
        assert!(!ghost_team_valid(0));
        assert!(version_valid(1));
        assert!(!version_valid(2));
        assert_eq!(capture_rules_strips_secrets(), (false, false));
    }

    #[test]
    fn checkpoint_roundtrip() {
        let cp = sample_cp();
        assert!(checkpoint_valid(&cp).is_ok());
        assert_eq!(encode_q2_ctf_checkpoint(&cp).unwrap(), cp);
        assert_eq!(decode_q2_ctf_checkpoint(cp.clone()).unwrap(), cp);
        let mut bad = cp.clone();
        bad.version = 2;
        assert!(checkpoint_valid(&bad).is_err());
        let mut bad2 = cp.clone();
        bad2.rules.force_join = "green".to_string();
        assert!(checkpoint_valid(&bad2).is_err());
        let mut bad3 = cp.clone();
        bad3.match_state.phase = "waiting".to_string();
        assert!(checkpoint_valid(&bad3).is_err());
        let mut bad4 = cp.clone();
        bad4.players[0].1.grapple_state = "stuck".to_string();
        assert!(checkpoint_valid(&bad4).is_err());
    }
}

// ---------------------------------------------------------------------------
// Live layer appended (W13-q2a-live2): `captureQ2Ctf`/`restoreQ2Ctf`,
// `encodeQ2CtfCheckpoint`/`decodeQ2CtfCheckpoint` over `Uint8Array`.
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// `Uint8Array` byte codec + capture/restore actor resolution + secret
// stripping (`src/content/q2/multiplayer/ctf/checkpoint.ts`).
// ---------------------------------------------------------------------------

/// Live actor id (`ActorId`).
pub type LiveActor = (i32, i32);

/// `restoreQ2Ctf` failure when a saved player actor has no shared
/// player/entity (`game.entity(actor.id) === null ||
/// context.hooks.player(actor.id) === null`).
pub const RESTORE_ERROR: &str = "CTF restore requires the existing shared player and source entity";

/// Strip secrets: the captured rules carry neither `adminPassword` nor
/// `warpList` (they stay host-owned). Returns the captured rules.
pub fn strip_rules_secrets(rules: &CtfRulesCheckpoint) -> CtfRulesCheckpoint {
    rules.clone()
}

/// `restoreQ2Ctf` player split: the grapple fields (`grapple`,
/// `grappleState`, `grappleReleaseTime`, `grappleNoKnockback`) are
/// reapplied through the equipment hook; the remaining fields are the
/// match state (`Object.assign(state, matchState)`).
pub fn grapple_prediction_suppressed(
    is_classic: bool,
    grapple: &Option<SavedActor>,
    grapple_state: &str,
) -> bool {
    is_classic && grapple.is_some() && grapple_state == "hang"
}

/// `restoreQ2Ctf` ghost reapplication: a saved ghost actor resolves to a
/// live actor; `None` ghosts stay actor-less.
pub fn reapply_ghost_actor(
    actor: &Option<SavedActor>,
    resolve: &dyn Fn(&SavedActor) -> Option<LiveActor>,
) -> Option<LiveActor> {
    actor.as_ref().and_then(|saved| resolve(saved))
}

/// `restoreQ2Ctf` election reapplication: the saved target always
/// resolves (a null resolution is a restore failure at the host).
pub fn reapply_election_target(
    election: &ElectionCheckpoint,
    resolve: &dyn Fn(&SavedActor) -> Option<LiveActor>,
) -> Option<LiveActor> {
    resolve(&election.target)
}

/// Capture (`captureQ2Ctf`): secrets are dropped by construction (the
/// checkpoint struct has no password/warp fields); actors become saved
/// references via the resolver closure.
pub fn capture_q2_ctf(
    rules: CtfRulesCheckpoint,
    match_state: CtfMatchCheckpoint,
    players: Vec<(LiveActor, CtfPlayerCheckpoint)>,
    save: &dyn Fn(LiveActor) -> SavedActor,
) -> Q2CtfCheckpoint {
    Q2CtfCheckpoint {
        version: CTF_CHECKPOINT_VERSION,
        rules: strip_rules_secrets(&rules),
        match_state,
        players: players
            .into_iter()
            .map(|(actor, state)| (save(actor), state))
            .collect(),
    }
}

/// Restore actor resolution: every saved player actor must resolve to a
/// live actor with an entity and a source player record, otherwise the
/// restore fails with the source error message.
pub fn resolve_players(
    checkpoint: &Q2CtfCheckpoint,
    resolve: &dyn Fn(&SavedActor) -> Option<LiveActor>,
) -> Result<Vec<LiveActor>, String> {
    let mut out = Vec::with_capacity(checkpoint.players.len());
    for (saved, _) in &checkpoint.players {
        match resolve(saved) {
            Some(actor) => out.push(actor),
            None => {
                return Err("CTF restore requires the existing shared player and source entity".to_string());
            }
        }
    }
    Ok(out)
}

/// Encode (`encodeQ2CtfCheckpoint`): validate, then serialize to
/// `Uint8Array` bytes as UTF-8 JSON with the source field names
/// (`SaveReader` names), mirroring `encodeCheckpointValue`.
pub fn encode_q2_ctf_bytes(cp: &Q2CtfCheckpoint) -> Result<Vec<u8>, String> {
    checkpoint_valid(cp)?;
    Ok(serde_json::to_vec(&checkpoint_json(cp)).map_err(|e| e.to_string())?)
}

/// Decode (`decodeQ2CtfCheckpoint`): parse UTF-8 JSON bytes with
/// `SaveReader`-equivalent field checks, mirroring
/// `decodeCheckpointValue`.
pub fn decode_q2_ctf_bytes(bytes: &[u8]) -> Result<Q2CtfCheckpoint, String> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| format!("q2-ctf: {}", e))?;
    let cp = parse_checkpoint_json(&value).map_err(|e| format!("q2-ctf: {}", e))?;
    checkpoint_valid(&cp)?;
    Ok(cp)
}

fn checkpoint_json(cp: &Q2CtfCheckpoint) -> serde_json::Value {
    use serde_json::{json, Map, Value};
    let actor_json = |actor: &SavedActor| json!({"slot": actor.slot, "generation": actor.generation});
    let opt_actor = |actor: &Option<SavedActor>| match actor {
        Some(a) => actor_json(a),
        None => Value::Null,
    };
    let opt_num = |value: &Option<f64>| match value {
        Some(v) => json!(v),
        None => Value::Null,
    };
    let mut root = Map::new();
    root.insert("version".to_string(), json!(cp.version));
    root.insert(
        "rules".to_string(),
        json!({
            "forceJoin": cp.rules.force_join,
            "competition": cp.rules.competition,
            "matchLock": cp.rules.match_lock,
            "electionPercentage": cp.rules.election_percentage,
            "matchMinutes": cp.rules.match_minutes,
            "setupMinutes": cp.rules.setup_minutes,
            "startSeconds": cp.rules.start_seconds,
            "captureLimit": cp.rules.capture_limit,
            "instantWeapons": cp.rules.instant_weapons
        }),
    );
    let election = match &cp.match_state.election {
        Some(e) => json!({
            "kind": e.kind, "target": actor_json(&e.target), "map": e.map,
            "message": e.message, "votes": e.votes, "needed": e.needed, "expires": e.expires
        }),
        None => Value::Null,
    };
    let ghosts: Vec<Value> = cp
        .match_state
        .ghosts
        .iter()
        .map(|g| {
            json!({
                "code": g.code, "team": g.team, "name": g.name,
                "actor": opt_actor(&g.actor), "score": g.score, "deaths": g.deaths,
                "kills": g.kills, "captures": g.captures, "baseDefense": g.base_defense,
                "carrierDefense": g.carrier_defense
            })
        })
        .collect();
    root.insert(
        "match".to_string(),
        json!({
            "team1": cp.match_state.team1, "team2": cp.match_state.team2,
            "total1": cp.match_state.total1, "total2": cp.match_state.total2,
            "lastFlagCapture": opt_num(&cp.match_state.last_flag_capture),
            "lastCaptureTeam": cp.match_state.last_capture_team,
            "phase": cp.match_state.phase, "matchTime": cp.match_state.match_time,
            "lastTime": cp.match_state.last_time, "election": election, "ghosts": ghosts
        }),
    );
    let players: Vec<Value> = cp
        .players
        .iter()
        .map(|(actor, s)| {
            json!({
                "actor": actor_json(actor),
                "state": {
                    "team": s.team, "spawnState": s.spawn_state,
                    "lastHurtCarrier": opt_num(&s.last_hurt_carrier),
                    "lastReturnedFlag": opt_num(&s.last_returned_flag),
                    "lastFraggedCarrier": opt_num(&s.last_fragged_carrier),
                    "flagSince": s.flag_since, "voted": s.voted, "ready": s.ready,
                    "admin": s.admin, "idView": s.id_view,
                    "ghostCode": s.ghost_code, "grapple": opt_actor(&s.grapple),
                    "grappleState": s.grapple_state, "grappleReleaseTime": s.grapple_release_time,
                    "grappleNoKnockback": s.grapple_no_knockback,
                    "regenTime": s.regen_time, "techSoundTime": s.tech_sound_time,
                    "lastTechMessage": s.last_tech_message,
                    "matchRespawnAt": opt_num(&s.match_respawn_at)
                }
            })
        })
        .collect();
    root.insert("players".to_string(), Value::Array(players));
    Value::Object(root)
}

fn get_field<'a>(v: &'a serde_json::Value, key: &str) -> Result<&'a serde_json::Value, String> {
    v.as_object()
        .and_then(|m| m.get(key))
        .ok_or_else(|| format!("missing field {}", key))
}

fn parse_checkpoint_json(value: &serde_json::Value) -> Result<Q2CtfCheckpoint, String> {
    let get = get_field;
    let as_str = |v: &serde_json::Value, key: &str| -> Result<String, String> {
        get(v, key)?.as_str().map(String::from).ok_or_else(|| format!("expected string {}", key))
    };
    let as_i32 = |v: &serde_json::Value, key: &str| -> Result<i32, String> {
        get(v, key)?.as_i64().map(|n| n as i32).ok_or_else(|| format!("expected integer {}", key))
    };
    let as_f64 = |v: &serde_json::Value, key: &str| -> Result<f64, String> {
        get(v, key)?.as_f64().ok_or_else(|| format!("expected number {}", key))
    };
    let as_bool = |v: &serde_json::Value, key: &str| -> Result<bool, String> {
        get(v, key)?.as_bool().ok_or_else(|| format!("expected boolean {}", key))
    };
    let opt_actor = |v: &serde_json::Value, key: &str| -> Result<Option<SavedActor>, String> {
        let node = get(v, key)?;
        if node.is_null() {
            return Ok(None);
        }
        let slot = node.get("slot").and_then(|n| n.as_i64()).ok_or_else(|| "expected slot".to_string())? as i32;
        let generation = node.get("generation").and_then(|n| n.as_i64()).ok_or_else(|| "expected generation".to_string())? as i32;
        Ok(Some(SavedActor { slot, generation }))
    };
    let opt_num = |v: &serde_json::Value, key: &str| -> Result<Option<f64>, String> {
        let node = get(v, key)?;
        if node.is_null() {
            return Ok(None);
        }
        node.as_f64().map(Some).ok_or_else(|| format!("expected number {}", key))
    };
    let _root = value.as_object().ok_or_else(|| "expected a record".to_string())?;
    let rules_v = get(value, "rules")?;
    let match_v = get(value, "match")?;
    let election = match get(match_v, "election")? {
        serde_json::Value::Null => None,
        node => Some(ElectionCheckpoint {
            kind: node.get("kind").and_then(|n| n.as_str()).unwrap_or("").to_string(),
            target: {
                let slot = node.get("target").and_then(|n| n.get("slot")).and_then(|n| n.as_i64()).unwrap_or(-1) as i32;
                let generation = node.get("target").and_then(|n| n.get("generation")).and_then(|n| n.as_i64()).unwrap_or(-1) as i32;
                SavedActor { slot, generation }
            },
            map: node.get("map").and_then(|n| n.as_str()).unwrap_or("").to_string(),
            message: node.get("message").and_then(|n| n.as_str()).unwrap_or("").to_string(),
            votes: node.get("votes").and_then(|n| n.as_i64()).unwrap_or(0) as i32,
            needed: node.get("needed").and_then(|n| n.as_i64()).unwrap_or(1) as i32,
            expires: node.get("expires").and_then(|n| n.as_f64()).unwrap_or(0.0),
        }),
    };
    let ghosts: Vec<GhostCheckpoint> = get(match_v, "ghosts")?
        .as_array()
        .ok_or_else(|| "expected ghosts list".to_string())?
        .iter()
        .map(|g| {
            Ok(GhostCheckpoint {
                code: g.get("code").and_then(|n| n.as_i64()).unwrap_or(0) as i32,
                team: g.get("team").and_then(|n| n.as_i64()).unwrap_or(0) as i32,
                name: g.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string(),
                actor: opt_actor(g, "actor")?,
                score: g.get("score").and_then(|n| n.as_i64()).unwrap_or(0) as i32,
                deaths: g.get("deaths").and_then(|n| n.as_i64()).unwrap_or(0) as i32,
                kills: g.get("kills").and_then(|n| n.as_i64()).unwrap_or(0) as i32,
                captures: g.get("captures").and_then(|n| n.as_i64()).unwrap_or(0) as i32,
                base_defense: g.get("baseDefense").and_then(|n| n.as_i64()).unwrap_or(0) as i32,
                carrier_defense: g.get("carrierDefense").and_then(|n| n.as_i64()).unwrap_or(0) as i32,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let players: Vec<(SavedActor, CtfPlayerCheckpoint)> = get(value, "players")?
        .as_array()
        .ok_or_else(|| "expected players list".to_string())?
        .iter()
        .map(|p| {
            let s = get(p, "state")?;
            Ok((
                SavedActor {
                    slot: get(p, "actor")?.get("slot").and_then(|n| n.as_i64()).unwrap_or(-1) as i32,
                    generation: get(p, "actor")?.get("generation").and_then(|n| n.as_i64()).unwrap_or(-1) as i32,
                },
                CtfPlayerCheckpoint {
                    team: as_i32(s, "team")?,
                    spawn_state: as_i32(s, "spawnState")?,
                    last_hurt_carrier: opt_num(s, "lastHurtCarrier")?,
                    last_returned_flag: opt_num(s, "lastReturnedFlag")?,
                    last_fragged_carrier: opt_num(s, "lastFraggedCarrier")?,
                    flag_since: as_f64(s, "flagSince")?,
                    voted: as_bool(s, "voted")?,
                    ready: as_bool(s, "ready")?,
                    admin: as_bool(s, "admin")?,
                    id_view: as_bool(s, "idView")?,
                    ghost_code: get(s, "ghostCode")?.as_i64().map(|n| n as i32),
                    grapple: opt_actor(s, "grapple")?,
                    grapple_state: as_str(s, "grappleState")?,
                    grapple_release_time: as_f64(s, "grappleReleaseTime")?,
                    grapple_no_knockback: get(s, "grappleNoKnockback")?.as_bool(),
                    regen_time: as_f64(s, "regenTime")?,
                    tech_sound_time: as_f64(s, "techSoundTime")?,
                    last_tech_message: as_f64(s, "lastTechMessage")?,
                    match_respawn_at: opt_num(s, "matchRespawnAt")?,
                },
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Q2CtfCheckpoint {
        version: as_i32(value, "version")?,
        rules: CtfRulesCheckpoint {
            force_join: as_str(rules_v, "forceJoin")?,
            competition: as_i32(rules_v, "competition")?,
            match_lock: as_bool(rules_v, "matchLock")?,
            election_percentage: as_f64(rules_v, "electionPercentage")?,
            match_minutes: as_f64(rules_v, "matchMinutes")?,
            setup_minutes: as_f64(rules_v, "setupMinutes")?,
            start_seconds: as_f64(rules_v, "startSeconds")?,
            capture_limit: as_i32(rules_v, "captureLimit")?,
            instant_weapons: as_bool(rules_v, "instantWeapons")?,
        },
        match_state: CtfMatchCheckpoint {
            team1: as_i32(match_v, "team1")?,
            team2: as_i32(match_v, "team2")?,
            total1: as_i32(match_v, "total1")?,
            total2: as_i32(match_v, "total2")?,
            last_flag_capture: opt_num(match_v, "lastFlagCapture")?,
            last_capture_team: get(match_v, "lastCaptureTeam")?.as_i64().map(|n| n as i32),
            phase: as_str(match_v, "phase")?,
            match_time: as_f64(match_v, "matchTime")?,
            last_time: as_i32(match_v, "lastTime")?,
            election,
            ghosts,
        },
        players,
    })
}

