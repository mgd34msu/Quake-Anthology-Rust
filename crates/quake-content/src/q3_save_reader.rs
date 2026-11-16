// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 save-reader kernels. Pure core of
//! `src/content/q3/base/game/save-reader.ts`: graph slot limits and
//! pool minimums.

pub const ENTITY_SLOTS: usize = 1024;
pub const CLIENT_SLOTS: usize = 64;
pub const MIN_NUM_ENTITIES: i32 = 64;
pub const MIN_MAX_CLIENTS: i32 = 1;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Entity slot validity: below 1024 and nonnegative.
pub fn valid_entity_slot(value: i32) -> bool {
    (0..1024).contains(&value)
}

/// Client slot validity: below 64 and nonnegative.
pub fn valid_client_slot(value: i32) -> bool {
    (0..64).contains(&value)
}

/// Pool minimums: numEntities >= 64, maxClients >= 1.
pub fn valid_pool_minimums(num_entities: i32, max_clients: i32) -> bool {
    num_entities >= MIN_NUM_ENTITIES && max_clients >= MIN_MAX_CLIENTS
}

// ---------------------------------------------------------------------------
// Save-reader bodies. Port of `readQ3Actor`/`readQ3Graph` in
// `src/content/q3/base/game/save-reader.ts`. The SaveReader halves that
// need the persistence reader live in `quake-persistence::q3_save_reader`;
// these bodies decode the same JSON envelope via `serde_json::Value`
// (content cannot depend on persistence) reusing `game_state` value
// decoders where available and the slot limits above.
use quake_contracts::math::{Bounds, Vec3};
use serde_json::Value;

/// `SavedActorId` in `src/contracts/session.ts` (slot+generation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedActorId {
    pub slot: i32,
    pub generation: i32,
}

/// Trajectory (`pos`/`apos`): `type/time/duration/base/delta`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SavedTrajectory {
    pub type_: i32,
    pub time: i32,
    pub duration: i32,
    pub base: Vec3,
    pub delta: Vec3,
}

/// Shared collision model (`shared.model`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedSharedModel {
    Inline { index: i32 },
    Box,
    Capsule,
}

/// Shared public fields (`shared` in `Q3EntityState`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedShared {
    pub sv_flags: i32,
    pub single_client: i32,
    pub contents: i32,
    pub owner_num: i32,
    pub model: SavedSharedModel,
}

/// Previous link (`sharedPrivate.previousLink`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedPreviousLink {
    pub actor: SavedActorId,
    pub link_count: i32,
    pub absolute_bounds: Bounds,
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub bounds: Bounds,
    pub ground: Option<SavedActorId>,
}

/// Shared private overrides (`sharedPrivate`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedSharedPrivate {
    pub abs_min_override: Option<Vec3>,
    pub abs_max_override: Option<Vec3>,
    pub previous_link: Option<SavedPreviousLink>,
}

/// Classname union (`classname` in `Q3EntityState`).
#[derive(Clone, Debug, PartialEq)]
pub enum SavedClassname {
    Value { value: Option<String> },
    ClientName { client: i32 },
}

/// Activation union (`activation` in `Q3EntityState`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SavedActivation {
    Entity { slot: i32 },
    Actor { actor: SavedActorId },
}

/// Entity record (`Q3EntityState` in `save-state.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3EntityState {
    pub values: crate::game_state::EntityValues,
    pub network: crate::game_state::NetworkValues,
    pub pos: SavedTrajectory,
    pub apos: SavedTrajectory,
    pub shared: SavedShared,
    pub shared_private: SavedSharedPrivate,
    pub client: Option<i32>,
    pub classname: SavedClassname,
    pub parent: Option<i32>,
    pub next_train: Option<i32>,
    pub prev_train: Option<i32>,
    pub target_ent: Option<i32>,
    pub chain: Option<i32>,
    pub enemy: Option<i32>,
    pub activator: Option<i32>,
    pub teamchain: Option<i32>,
    pub teammaster: Option<i32>,
    pub activation: Option<SavedActivation>,
    pub item: Option<i32>,
    pub nextthink: i32,
    pub think: Option<String>,
    pub reached: Option<String>,
    pub blocked: Option<String>,
    pub touch: Option<String>,
    pub use_: Option<String>,
    pub pain: Option<String>,
    pub die: Option<String>,
}

/// User command (`command` in `Q3ClientState`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Q3CommandState {
    pub server_time: i32,
    pub angles: Vec3,
    pub buttons: i32,
    pub weapon: i32,
    pub forwardmove: i32,
    pub rightmove: i32,
    pub upmove: i32,
}

/// Client record (`Q3ClientState` in `save-state.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ClientState {
    pub values: crate::game_state::ClientValues,
    pub player: crate::game_state::PlayerValues,
    pub persistant: crate::game_state::PersistantValues,
    pub command: Q3CommandState,
    pub team: crate::game_state::TeamValues,
    pub session: crate::game_state::SessionValues,
    pub events: Vec<i32>,
    pub event_parms: Vec<i32>,
    pub persistant_slots: Vec<i32>,
    pub powerups: Vec<i32>,
    pub ammo_times: Vec<i32>,
    pub backing_source_stats: Vec<i32>,
    pub backing_special_ammo: Vec<i32>,
    pub hook: Option<i32>,
    pub persistant_powerup: Option<i32>,
    pub areabits: Option<Vec<u8>>,
}

/// Ownership entry (`ownership` in `Q3GraphState`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3OwnershipEntry {
    pub actor: Option<SavedActorId>,
    pub active: bool,
    pub borrowed: bool,
}

/// Graph record (`Q3GraphState` in `save-state.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3Graph {
    pub ownership: Vec<Q3OwnershipEntry>,
    pub entities: Vec<Q3EntityState>,
    pub clients: Vec<Q3ClientState>,
    pub num_entities: i32,
    pub max_clients: i32,
}

fn q3_field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, String> {
    value
        .get(name)
        .ok_or_else(|| format!("q3.graph.{name}: missing field"))
}

fn q3_number(value: &Value) -> Result<i64, String> {
    value.as_i64().ok_or("expected an integer".to_string())
}

fn q3_int(value: &Value, name: &str) -> Result<i32, String> {
    let v = q3_field(value, name)?;
    Ok(q3_number(v)? as i32)
}

fn q3_bool(value: &Value, name: &str) -> Result<bool, String> {
    q3_field(value, name)?
        .as_bool()
        .ok_or(format!("q3.graph.{name}: expected a boolean"))
}

fn q3_string(value: &Value, name: &str) -> Result<String, String> {
    q3_field(value, name)?
        .as_str()
        .map(str::to_string)
        .ok_or(format!("q3.graph.{name}: expected a string"))
}

fn q3_nullable_string(value: &Value, name: &str) -> Result<Option<String>, String> {
    match q3_field(value, name)? {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s.clone())),
        _ => Err(format!("q3.graph.{name}: expected a string or null")),
    }
}

/// `readVector` in `save-values.ts`.
pub fn read_vector(value: &Value) -> Result<Vec3, String> {
    q3_vector(value)
}

fn q3_vector(value: &Value) -> Result<Vec3, String> {
    Ok(Vec3 {
        x: value.get("x").and_then(|v| v.as_f64()).ok_or("expected a number")? as f32,
        y: value.get("y").and_then(|v| v.as_f64()).ok_or("expected a number")? as f32,
        z: value.get("z").and_then(|v| v.as_f64()).ok_or("expected a number")? as f32,
    })
}

fn q3_vector_field(value: &Value, name: &str) -> Result<Vec3, String> {
    q3_vector(q3_field(value, name)?)
}

fn q3_nullable_vector(value: &Value, name: &str) -> Result<Option<Vec3>, String> {
    match q3_field(value, name)? {
        Value::Null => Ok(None),
        v => Ok(Some(q3_vector(v)?)),
    }
}

fn q3_nullable_entity_slot(value: &Value, name: &str) -> Result<Option<i32>, String> {
    match q3_field(value, name)? {
        Value::Null => Ok(None),
        v => {
            let n = q3_number(v)? as i32;
            if !valid_entity_slot(n) {
                return Err("Q3 source reference outside retained table".to_string());
            }
            Ok(Some(n))
        }
    }
}

fn q3_nullable_client_slot(value: &Value, name: &str) -> Result<Option<i32>, String> {
    match q3_field(value, name)? {
        Value::Null => Ok(None),
        v => {
            let n = q3_number(v)? as i32;
            if !valid_client_slot(n) {
                return Err("Q3 source reference outside retained table".to_string());
            }
            Ok(Some(n))
        }
    }
}

fn q3_nullable_int(value: &Value, name: &str) -> Result<Option<i32>, String> {
    match q3_field(value, name)? {
        Value::Null => Ok(None),
        v => Ok(Some(q3_number(v)? as i32)),
    }
}

/// `readQ3Actor` in `save-reader.ts`.
pub fn read_q3_actor(value: &Value) -> Result<SavedActorId, String> {
    Ok(SavedActorId { slot: q3_int(value, "slot")?, generation: q3_int(value, "generation")? })
}

fn read_trajectory(value: &Value) -> Result<SavedTrajectory, String> {
    Ok(SavedTrajectory {
        type_: q3_int(value, "type")?,
        time: q3_int(value, "time")?,
        duration: q3_int(value, "duration")?,
        base: q3_vector_field(value, "base")?,
        delta: q3_vector_field(value, "delta")?,
    })
}

fn read_vector_numbers(value: &Value, name: &str) -> Result<Vec<i32>, String> {
    let arr = q3_field(value, name)?.as_array().ok_or(format!("q3.graph.{name}: expected an array"))?;
    arr.iter().map(|v| Ok(q3_number(v)? as i32)).collect()
}

fn decode_base64_standard(encoded: &str) -> Result<Vec<u8>, String> {
    // Minimal standard-alphabet base64 decoder (content crate has no base64 dep).
    fn digit(c: u8) -> Result<u32, String> {
        match c {
            b'A'..=b'Z' => Ok((c - b'A') as u32),
            b'a'..=b'z' => Ok((c - b'a' + 26) as u32),
            b'0'..=b'9' => Ok((c - b'0' + 52) as u32),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("expected raw checkpoint bytes".to_string()),
        }
    }
    if encoded.len() % 4 != 0 {
        return Err("expected raw checkpoint bytes".to_string());
    }
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity(encoded.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let padding = chunk.iter().filter(|c| **c == b'=').count();
        let s0 = digit(chunk[0])?;
        let s1 = digit(chunk[1])?;
        let s2 = if padding >= 2 { 0 } else { digit(chunk[2])? };
        let s3 = if padding >= 1 { 0 } else { digit(chunk[3])? };
        let n = (s0 << 18) | (s1 << 12) | (s2 << 6) | s3;
        out.push(((n >> 16) & 0xff) as u8);
        if padding < 2 {
            out.push(((n >> 8) & 0xff) as u8);
        }
        if padding < 1 {
            out.push((n & 0xff) as u8);
        }
    }
    Ok(out)
}

fn read_bytes_field(value: &Value, name: &str) -> Result<Option<Vec<u8>>, String> {
    match q3_field(value, name)? {
        Value::Null => Ok(None),
        Value::String(s) => {
            let encoded = s.strip_prefix("bytes:").ok_or("expected raw checkpoint bytes")?;
            decode_base64_standard(encoded).map(Some)
        }
        _ => Err("expected raw checkpoint bytes".to_string()),
    }
}

/// `readEntityValues` in `save-values.ts` (mirrors
/// `quake-persistence::q3_save_values::read_entity_values` over the
/// same value type).
pub fn read_entity_values(value: &Value) -> Result<crate::game_state::EntityValues, String> {
    // Mirrors `readEntityValues` in `save-values.ts` via the JSON envelope.
    Ok(crate::game_state::EntityValues {
        spawnflags: q3_int(value, "spawnflags")?,
        never_free: q3_bool(value, "neverFree")?,
        flags: q3_int(value, "flags")?,
        model: q3_nullable_string(value, "model")?,
        model2: q3_nullable_string(value, "model2")?,
        freetime: q3_int(value, "freetime")?,
        event_time: q3_int(value, "eventTime")?,
        free_after_event: q3_bool(value, "freeAfterEvent")?,
        unlink_after_event: q3_bool(value, "unlinkAfterEvent")?,
        physics_object: q3_bool(value, "physicsObject")?,
        physics_bounce: q3_int(value, "physicsBounce")?,
        clipmask: q3_int(value, "clipmask")?,
        mover_state: q3_int(value, "moverState")?,
        sound_pos1: q3_int(value, "soundPos1")?,
        sound1to2: q3_int(value, "sound1to2")?,
        sound2to1: q3_int(value, "sound2to1")?,
        sound_pos2: q3_int(value, "soundPos2")?,
        sound_loop: q3_int(value, "soundLoop")?,
        pos1: q3_vector_field(value, "pos1")?,
        pos2: q3_vector_field(value, "pos2")?,
        message: q3_nullable_string(value, "message")?,
        timestamp: q3_int(value, "timestamp")?,
        angle: q3_int(value, "angle")?,
        target: q3_nullable_string(value, "target")?,
        targetname: q3_nullable_string(value, "targetname")?,
        team: q3_nullable_string(value, "team")?,
        target_shader_name: q3_nullable_string(value, "targetShaderName")?,
        target_shader_new_name: q3_nullable_string(value, "targetShaderNewName")?,
        speed: q3_int(value, "speed")?,
        movedir: q3_vector_field(value, "movedir")?,
        pain_debounce_time: q3_int(value, "painDebounceTime")?,
        fly_sound_debounce_time: q3_int(value, "flySoundDebounceTime")?,
        last_move_time: q3_int(value, "lastMoveTime")?,
        damage: q3_int(value, "damage")?,
        splash_damage: q3_int(value, "splashDamage")?,
        splash_radius: q3_int(value, "splashRadius")?,
        method_of_death: q3_int(value, "methodOfDeath")?,
        splash_method_of_death: q3_int(value, "splashMethodOfDeath")?,
        count: q3_int(value, "count")?,
        kamikaze_time: q3_int(value, "kamikazeTime")?,
        kamikaze_shock_time: q3_int(value, "kamikazeShockTime")?,
        watertype: q3_int(value, "watertype")?,
        waterlevel: q3_int(value, "waterlevel")?,
        noise_index: q3_int(value, "noiseIndex")?,
        wait: q3_int(value, "wait")?,
        random: q3_int(value, "random")?,
    })
}

/// `readNetworkValues` in `save-values.ts` (mirrors persistence).
pub fn read_network_values(value: &Value) -> Result<crate::game_state::NetworkValues, String> {
    Ok(crate::game_state::NetworkValues {
        number: q3_int(value, "number")?,
        e_type: q3_int(value, "eType")?,
        e_flags: q3_int(value, "eFlags")?,
        time: q3_int(value, "time")?,
        time2: q3_int(value, "time2")?,
        origin: q3_vector_field(value, "origin")?,
        origin2: q3_vector_field(value, "origin2")?,
        angles: q3_vector_field(value, "angles")?,
        angles2: q3_vector_field(value, "angles2")?,
        other_entity_num: q3_int(value, "otherEntityNum")?,
        other_entity_num2: q3_int(value, "otherEntityNum2")?,
        ground_entity_num: q3_int(value, "groundEntityNum")?,
        constant_light: q3_int(value, "constantLight")?,
        loop_sound: q3_int(value, "loopSound")?,
        modelindex: q3_int(value, "modelindex")?,
        modelindex2: q3_int(value, "modelindex2")?,
        client_num: q3_int(value, "clientNum")?,
        frame: q3_int(value, "frame")?,
        solid: q3_int(value, "solid")?,
        event: q3_int(value, "event")?,
        event_parm: q3_int(value, "eventParm")?,
        powerups: q3_int(value, "powerups")?,
        weapon: q3_int(value, "weapon")?,
        legs_anim: q3_int(value, "legsAnim")?,
        torso_anim: q3_int(value, "torsoAnim")?,
        generic1: q3_int(value, "generic1")?,
    })
}

/// `readClientValues` in `save-values.ts` (mirrors persistence).
pub fn read_client_values(value: &Value) -> Result<crate::game_state::ClientValues, String> {
    Ok(crate::game_state::ClientValues {
        ready_to_exit: q3_bool(value, "readyToExit")?,
        noclip: q3_bool(value, "noclip")?,
        last_cmd_time: q3_int(value, "lastCmdTime")?,
        buttons: q3_int(value, "buttons")?,
        old_buttons: q3_int(value, "oldButtons")?,
        latched_buttons: q3_int(value, "latchedButtons")?,
        old_origin: q3_vector_field(value, "oldOrigin")?,
        damage_armor: q3_int(value, "damageArmor")?,
        damage_blood: q3_int(value, "damageBlood")?,
        damage_knockback: q3_int(value, "damageKnockback")?,
        damage_from: q3_vector_field(value, "damageFrom")?,
        damage_from_world: q3_bool(value, "damageFromWorld")?,
        accurate_count: q3_int(value, "accurateCount")?,
        accuracy_shots: q3_int(value, "accuracyShots")?,
        accuracy_hits: q3_int(value, "accuracyHits")?,
        last_killed_client: q3_int(value, "lastKilledClient")?,
        last_hurt_client: q3_int(value, "lastHurtClient")?,
        last_hurt_mod: q3_int(value, "lastHurtMod")?,
        respawn_time: q3_int(value, "respawnTime")?,
        inactivity_time: q3_int(value, "inactivityTime")?,
        inactivity_warning: q3_bool(value, "inactivityWarning")?,
        reward_time: q3_int(value, "rewardTime")?,
        air_out_time: q3_int(value, "airOutTime")?,
        last_kill_time: q3_int(value, "lastKillTime")?,
        fire_held: q3_bool(value, "fireHeld")?,
        switch_team_time: q3_int(value, "switchTeamTime")?,
        time_residual: q3_int(value, "timeResidual")?,
        portal_id: q3_int(value, "portalID")?,
        invulnerability_time: q3_int(value, "invulnerabilityTime")?,
    })
}

/// `readPlayerValues` in `save-values.ts` (mirrors persistence).
pub fn read_player_values(value: &Value) -> Result<crate::game_state::PlayerValues, String> {
    Ok(crate::game_state::PlayerValues {
        command_time: q3_int(value, "commandTime")?,
        pm_type: q3_int(value, "pmType")?,
        bob_cycle: q3_int(value, "bobCycle")?,
        pm_flags: q3_int(value, "pmFlags")?,
        pm_time: q3_int(value, "pmTime")?,
        weapon_time: q3_int(value, "weaponTime")?,
        gravity: q3_int(value, "gravity")?,
        speed: q3_int(value, "speed")?,
        delta_angles: q3_vector_field(value, "deltaAngles")?,
        ground_entity_num: q3_int(value, "groundEntityNum")?,
        legs_timer: q3_int(value, "legsTimer")?,
        legs_anim: q3_int(value, "legsAnim")?,
        torso_timer: q3_int(value, "torsoTimer")?,
        torso_anim: q3_int(value, "torsoAnim")?,
        movement_dir: q3_int(value, "movementDir")?,
        grapple_point: q3_vector_field(value, "grapplePoint")?,
        e_flags: q3_int(value, "eFlags")?,
        event_sequence: q3_int(value, "eventSequence")?,
        external_event: q3_int(value, "externalEvent")?,
        external_event_parm: q3_int(value, "externalEventParm")?,
        external_event_time: q3_int(value, "externalEventTime")?,
        client_num: q3_int(value, "clientNum")?,
        weapon: q3_int(value, "weapon")?,
        weapon_state: q3_int(value, "weaponState")?,
        viewangles: q3_vector_field(value, "viewangles")?,
        viewheight: q3_int(value, "viewheight")?,
        damage_event: q3_int(value, "damageEvent")?,
        damage_yaw: q3_int(value, "damageYaw")?,
        damage_pitch: q3_int(value, "damagePitch")?,
        damage_count: q3_int(value, "damageCount")?,
        generic1: q3_int(value, "generic1")?,
        loop_sound: q3_int(value, "loopSound")?,
        jumppad_ent: q3_int(value, "jumppadEnt")?,
        ping: q3_int(value, "ping")?,
        pmove_framecount: q3_int(value, "pmoveFramecount")?,
        jumppad_frame: q3_int(value, "jumppadFrame")?,
        entity_event_sequence: q3_int(value, "entityEventSequence")?,
    })
}

/// `readPersistantValues` in `save-values.ts` (mirrors persistence).
pub fn read_persistant_values(value: &Value) -> Result<crate::game_state::PersistantValues, String> {
    Ok(crate::game_state::PersistantValues {
        connected: q3_int(value, "connected")?,
        local_client: q3_bool(value, "localClient")?,
        initial_spawn: q3_bool(value, "initialSpawn")?,
        predict_item_pickup: q3_bool(value, "predictItemPickup")?,
        pmove_fixed: q3_bool(value, "pmoveFixed")?,
        netname: q3_string(value, "netname")?,
        max_health: q3_int(value, "maxHealth")?,
        enter_time: q3_int(value, "enterTime")?,
        vote_count: q3_int(value, "voteCount")?,
        team_vote_count: q3_int(value, "teamVoteCount")?,
        team_info: q3_bool(value, "teamInfo")?,
    })
}

/// `readTeamValues` in `save-values.ts` (mirrors persistence).
pub fn read_team_values(value: &Value) -> Result<crate::game_state::TeamValues, String> {
    Ok(crate::game_state::TeamValues {
        state: q3_int(value, "state")?,
        location: q3_int(value, "location")?,
        captures: q3_int(value, "captures")?,
        base_defense: q3_int(value, "baseDefense")?,
        carrier_defense: q3_int(value, "carrierDefense")?,
        flag_recovery: q3_int(value, "flagRecovery")?,
        frag_carrier: q3_int(value, "fragCarrier")?,
        assists: q3_int(value, "assists")?,
        last_hurt_carrier: q3_int(value, "lastHurtCarrier")?,
        last_returned_flag: q3_int(value, "lastReturnedFlag")?,
        flag_since: q3_int(value, "flagSince")?,
        last_fragged_carrier: q3_int(value, "lastFraggedCarrier")?,
    })
}

/// `readSessionValues` in `save-values.ts` (mirrors persistence).
pub fn read_session_values(value: &Value) -> Result<crate::game_state::SessionValues, String> {
    Ok(crate::game_state::SessionValues {
        session_team: q3_int(value, "sessionTeam")?,
        spectator_time: q3_int(value, "spectatorTime")?,
        spectator_state: q3_int(value, "spectatorState")?,
        spectator_client: q3_int(value, "spectatorClient")?,
        wins: q3_int(value, "wins")?,
        losses: q3_int(value, "losses")?,
        team_leader: q3_int(value, "teamLeader")?,
    })
}

/// `readLevelValues` in `save-values.ts` (mirrors
/// `quake-persistence::q3_save_values::read_level_values`; level
/// tables stay in `save-level.ts`/`game_state::restore_q3_level`).
pub fn read_level_values(value: &Value) -> Result<crate::game_state::LevelValues, String> {
    Ok(crate::game_state::LevelValues {
        time: q3_int(value, "time")?,
        start_time: q3_int(value, "startTime")?,
        warmup_time: q3_int(value, "warmupTime")?,
        warmup_modification_count: q3_int(value, "warmupModificationCount")?,
        restarted: q3_bool(value, "restarted")?,
        num_connected_clients: q3_int(value, "numConnectedClients")?,
        num_non_spectator_clients: q3_int(value, "numNonSpectatorClients")?,
        num_playing_clients: q3_int(value, "numPlayingClients")?,
        num_voting_clients: q3_int(value, "numVotingClients")?,
        follow1: q3_int(value, "follow1")?,
        follow2: q3_int(value, "follow2")?,
        intermission_time: q3_int(value, "intermissionTime")?,
        intermission_queued: q3_int(value, "intermissionQueued")?,
        intermission_origin: q3_vector_field(value, "intermissionOrigin")?,
        intermission_angle: q3_vector_field(value, "intermissionAngle")?,
        changemap: q3_nullable_string(value, "changemap")?,
        ready_to_exit: q3_bool(value, "readyToExit")?,
        exit_time: q3_int(value, "exitTime")?,
        frame_num: q3_int(value, "frameNum")?,
        previous_time: q3_int(value, "previousTime")?,
        new_session: q3_bool(value, "newSession")?,
        fry_sound: q3_int(value, "frySound")?,
    })
}

fn read_q3_entity(value: &Value) -> Result<Q3EntityState, String> {
    let shared = q3_field(value, "shared")?;
    let model = q3_field(shared, "model")?;
    let kind = q3_field(model, "kind")?.as_str().ok_or("expected a choice")?;
    let saved_model = match kind {
        "inline" => SavedSharedModel::Inline { index: q3_int(model, "index")? },
        "box" => SavedSharedModel::Box,
        "capsule" => SavedSharedModel::Capsule,
        _ => return Err("expected inline or box or capsule".to_string()),
    };
    let classname = q3_field(value, "classname")?;
    let name_kind = q3_field(classname, "kind")?.as_str().ok_or("expected a choice")?;
    let saved_classname = match name_kind {
        "value" => SavedClassname::Value { value: q3_nullable_string(classname, "value")? },
        "client-name" => {
            let client = q3_field(classname, "client").and_then(|v| q3_number(v).map(|n| n as i32)).map_err(|e| e)?;
            if !valid_client_slot(client) {
                return Err("Q3 source reference outside retained table".to_string());
            }
            SavedClassname::ClientName { client }
        }
        _ => return Err("expected value or client-name".to_string()),
    };
    let sp = q3_field(value, "sharedPrivate")?;
    let previous_link = match q3_field(sp, "previousLink")? {
        Value::Null => None,
        link => {
            let state = q3_field(link, "state")?;
            let abs = q3_field(link, "absoluteBounds")?;
            let ground = match q3_field(state, "ground")? {
                Value::Null => None,
                g => Some(read_q3_actor(g)?),
            };
            Some(SavedPreviousLink {
                actor: read_q3_actor(q3_field(link, "actor")?)?,
                link_count: q3_int(link, "linkCount")?,
                absolute_bounds: Bounds { min: q3_vector_field(abs, "min")?, max: q3_vector_field(abs, "max")? },
                origin: q3_vector_field(state, "origin")?,
                angles: q3_vector_field(state, "angles")?,
                velocity: q3_vector_field(state, "velocity")?,
                bounds: Bounds {
                    min: q3_vector_field(q3_field(state, "bounds")?, "min")?,
                    max: q3_vector_field(q3_field(state, "bounds")?, "max")?,
                },
                ground,
            })
        }
    };
    let activation = match q3_field(value, "activation")? {
        Value::Null => None,
        act => {
            let kind = q3_field(act, "kind")?.as_str().ok_or("expected a choice")?;
            match kind {
                "entity" => {
                    let slot = q3_int(act, "slot")?;
                    if !valid_entity_slot(slot) {
                        return Err("Q3 source reference outside retained table".to_string());
                    }
                    Some(SavedActivation::Entity { slot })
                }
                "actor" => Some(SavedActivation::Actor { actor: read_q3_actor(q3_field(act, "actor")?)? }),
                _ => return Err("expected entity or actor".to_string()),
            }
        }
    };
    Ok(Q3EntityState {
        values: read_entity_values(q3_field(value, "values")?)?,
        network: read_network_values(q3_field(value, "network")?)?,
        pos: read_trajectory(q3_field(value, "pos")?)?,
        apos: read_trajectory(q3_field(value, "apos")?)?,
        shared: SavedShared {
            sv_flags: q3_int(shared, "svFlags")?,
            single_client: q3_int(shared, "singleClient")?,
            contents: q3_int(shared, "contents")?,
            owner_num: q3_int(shared, "ownerNum")?,
            model: saved_model,
        },
        shared_private: SavedSharedPrivate {
            abs_min_override: q3_nullable_vector(sp, "absMinOverride")?,
            abs_max_override: q3_nullable_vector(sp, "absMaxOverride")?,
            previous_link,
        },
        client: q3_nullable_client_slot(value, "client")?,
        classname: saved_classname,
        parent: q3_nullable_entity_slot(value, "parent")?,
        next_train: q3_nullable_entity_slot(value, "nextTrain")?,
        prev_train: q3_nullable_entity_slot(value, "prevTrain")?,
        target_ent: q3_nullable_entity_slot(value, "targetEnt")?,
        chain: q3_nullable_entity_slot(value, "chain")?,
        enemy: q3_nullable_entity_slot(value, "enemy")?,
        activator: q3_nullable_entity_slot(value, "activator")?,
        teamchain: q3_nullable_entity_slot(value, "teamchain")?,
        teammaster: q3_nullable_entity_slot(value, "teammaster")?,
        activation,
        item: q3_nullable_int(value, "item")?,
        nextthink: q3_int(value, "nextthink")?,
        think: q3_nullable_string(value, "think")?,
        reached: q3_nullable_string(value, "reached")?,
        blocked: q3_nullable_string(value, "blocked")?,
        touch: q3_nullable_string(value, "touch")?,
        use_: q3_nullable_string(value, "use")?,
        pain: q3_nullable_string(value, "pain")?,
        die: q3_nullable_string(value, "die")?,
    })
}

fn read_q3_client(value: &Value) -> Result<Q3ClientState, String> {
    let command = q3_field(value, "command")?;
    let team = q3_field(value, "team")?;
    let backing = q3_field(value, "backing")?;
    Ok(Q3ClientState {
        values: read_client_values(q3_field(value, "values")?)?,
        player: read_player_values(q3_field(value, "player")?)?,
        persistant: read_persistant_values(q3_field(value, "persistant")?)?,
        command: Q3CommandState {
            server_time: q3_int(command, "serverTime")?,
            angles: q3_vector_field(command, "angles")?,
            buttons: q3_int(command, "buttons")?,
            weapon: q3_int(command, "weapon")?,
            forwardmove: q3_int(command, "forwardmove")?,
            rightmove: q3_int(command, "rightmove")?,
            upmove: q3_int(command, "upmove")?,
        },
        team: read_team_values(team)?,
        session: read_session_values(q3_field(value, "session")?)?,
        events: read_vector_numbers(value, "events")?,
        event_parms: read_vector_numbers(value, "eventParms")?,
        persistant_slots: read_vector_numbers(value, "persistantSlots")?,
        powerups: read_vector_numbers(value, "powerups")?,
        ammo_times: read_vector_numbers(value, "ammoTimes")?,
        backing_source_stats: read_vector_numbers(backing, "sourceStats")?,
        backing_special_ammo: read_vector_numbers(backing, "specialAmmo")?,
        hook: q3_nullable_entity_slot(value, "hook")?,
        persistant_powerup: q3_nullable_entity_slot(value, "persistantPowerup")?,
        areabits: read_bytes_field(value, "areabits")?,
    })
}

/// `readQ3Graph` in `save-reader.ts`.
pub fn read_q3_graph(value: &Value) -> Result<Q3Graph, String> {
    let ownership_arr = q3_field(value, "ownership")?.as_array().ok_or("q3.graph.ownership: expected an array")?;
    let mut ownership = Vec::with_capacity(ownership_arr.len());
    for entry in ownership_arr {
        let actor = match q3_field(entry, "actor")? {
            Value::Null => None,
            v => Some(read_q3_actor(v)?),
        };
        ownership.push(Q3OwnershipEntry { actor, active: q3_bool(entry, "active")?, borrowed: q3_bool(entry, "borrowed")? });
    }
    let entities_arr = q3_field(value, "entities")?.as_array().ok_or("q3.graph.entities: expected an array")?;
    let mut entities = Vec::with_capacity(entities_arr.len());
    for entry in entities_arr {
        entities.push(read_q3_entity(entry)?);
    }
    let clients_arr = q3_field(value, "clients")?.as_array().ok_or("q3.graph.clients: expected an array")?;
    let mut clients = Vec::with_capacity(clients_arr.len());
    for entry in clients_arr {
        clients.push(read_q3_client(entry)?);
    }
    Ok(Q3Graph { ownership, entities, clients, num_entities: q3_int(value, "numEntities")?, max_clients: q3_int(value, "maxClients")? })
}

#[cfg(test)]
mod q3_save_reader_tests {
    use super::*;

    #[test]
    fn limits() {
        assert_eq!(ENTITY_SLOTS, 1024);
        assert_eq!(CLIENT_SLOTS, 64);
        assert_eq!(MIN_NUM_ENTITIES, 64);
        assert_eq!(MIN_MAX_CLIENTS, 1);
        assert!(valid_entity_slot(0));
        assert!(valid_entity_slot(1023));
        assert!(!valid_entity_slot(1024));
        assert!(!valid_entity_slot(-1));
        assert!(valid_client_slot(63));
        assert!(!valid_client_slot(64));
        assert!(valid_pool_minimums(64, 1));
        assert!(!valid_pool_minimums(63, 1));
        assert!(!valid_pool_minimums(64, 0));
    }
}
