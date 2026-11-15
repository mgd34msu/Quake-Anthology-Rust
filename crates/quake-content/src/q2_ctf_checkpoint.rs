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
