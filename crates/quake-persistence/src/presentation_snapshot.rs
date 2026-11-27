// SPDX-License-Identifier: GPL-2.0-or-later
//! Presentation snapshot readers.
//! Port of `readPresentationGameState`, `capturePresentationGameState`,
//! `capturePresentationSnapshot`, `readPresentationSnapshot`,
//! `captureSceneContext`, `readSceneContext`,
//! `captureModScenePublication`, and `readModScenePublication` in
//! `compat/qvm/mod-presentation-checkpoint.ts`. The source QVM
//! player/entity/snapshot byte codecs are the minimal source legs
//! (`writeSourceQvmPlayerState` / `writeSourceQvmEntityState` /
//! `writeSourceQvmSnapshot` and their readers) implemented here
//! because `quake-guest` is not a dependency of this crate.

use quake_contracts::execution::QvmAbiProfile;
use quake_contracts::identity::ActorId;
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::protocol::Q3PlayerState;
use serde_json::{json, Value};

use crate::q1_foundation::read_saved_actor;
use crate::save_image::SavedActorId;
use crate::save_profiles::read_bounds;
use crate::save_value::{bytes_json, SaveFormatError, SaveReader};

type Result<T> = std::result::Result<T, SaveFormatError>;

/// `SourceGameStateRecord` (string offsets + data).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameStateRecord {
    pub string_offsets: Vec<i64>,
    pub string_data: Vec<u8>,
    pub data_count: i64,
}

/// `readPresentationGameState` in
/// `compat/qvm/mod-presentation-checkpoint.ts`.
pub fn read_presentation_game_state(reader: &SaveReader<'_>) -> Result<GameStateRecord> {
    let offsets = reader
        .field("stringOffsets")?
        .list(|item| item.integer(0))?;
    let data = reader.field("stringData")?.bytes()?;
    let count = reader.field("dataCount")?.integer(0)?;
    if offsets.len() != 1024
        || data.len() != 16000
        || count > 16000
        || offsets.iter().any(|offset| *offset >= count.max(1))
    {
        return reader.fail("invalid source gameState extent");
    }
    Ok(GameStateRecord {
        string_offsets: offsets,
        string_data: data,
        data_count: count,
    })
}

/// `capturePresentationGameState` in
/// `compat/qvm/mod-presentation-checkpoint.ts`.
pub fn capture_presentation_game_state(state: &GameStateRecord) -> GameStateRecord {
    GameStateRecord {
        string_offsets: state.string_offsets.clone(),
        string_data: state.string_data.clone(),
        data_count: state.data_count,
    }
}

/// Snapshot header fields validatable from bytes alone
/// (`readPresentationSnapshot` in
/// `compat/qvm/mod-presentation-checkpoint.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotHeader {
    pub number: i64,
    pub flags: i32,
    pub server_time: i32,
    pub area_mask: [u8; 32],
    pub entity_count: i64,
    pub server_command_sequence: i32,
}

/// Snapshot extent + header half of `readPresentationSnapshot`.
pub fn read_presentation_snapshot_header(
    reader: &SaveReader<'_>,
    snapshot_bytes: usize,
    player_size: usize,
) -> Result<SnapshotHeader> {
    let number = reader.field("number")?.integer(0)?;
    let bytes = reader.field("bytes")?.bytes()?;
    if bytes.len() != snapshot_bytes {
        return reader.fail("invalid source snapshot extent");
    }
    let view = |offset: usize| -> i32 {
        i32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    };
    let count = view(44 + player_size) as i64;
    if !(0..=256).contains(&count) {
        return reader.fail("invalid source snapshot entity count");
    }
    let mut area_mask = [0u8; 32];
    area_mask.copy_from_slice(&bytes[12..44]);
    Ok(SnapshotHeader {
        number,
        flags: view(0),
        server_time: view(8),
        area_mask,
        entity_count: count,
        server_command_sequence: view(bytes.len() - 4),
    })
}

/// `readPresentationSnapshot` extent rule alone: byte length must
/// match the ABI snapshot size.
pub fn check_snapshot_extent(reader: &SaveReader<'_>, snapshot_bytes: usize) -> Result<()> {
    let bytes = reader.field("bytes")?.bytes()?;
    if bytes.len() != snapshot_bytes {
        return reader.fail("invalid source snapshot extent");
    }
    Ok(())
}

/// `QVM_SNAPSHOT_BYTES` in
/// `compat/qvm/client-state-record.ts` (modern ABI).
pub const QVM_SNAPSHOT_BYTES: usize = 53772;
/// Legacy `snapshot_t` extent (52724).
pub const QVM_SNAPSHOT_BYTES_LEGACY: usize = 52724;

/// `QVM_PLAYER_STATE_BYTES` in
/// `compat/qvm/player-record.ts` (modern ABI).
pub const QVM_PLAYER_STATE_BYTES: usize = 468;
/// Legacy `playerState_t` extent.
pub const QVM_PLAYER_STATE_BYTES_LEGACY: usize = 444;

/// `QVM_ENTITY_STATE_BYTES` in
/// `compat/qvm/entity-record.ts` (modern ABI).
pub const QVM_ENTITY_STATE_BYTES: usize = 208;
/// Legacy `entityState_t` extent.
pub const QVM_ENTITY_STATE_BYTES_LEGACY: usize = 204;

/// `qvmSnapshotBytes` in
/// `compat/qvm/client-state-record.ts`.
pub fn qvm_snapshot_bytes(profile: QvmAbiProfile) -> usize {
    match profile {
        QvmAbiProfile::Modern => QVM_SNAPSHOT_BYTES,
        QvmAbiProfile::Base116n => QVM_SNAPSHOT_BYTES_LEGACY,
    }
}

/// `qvmPlayerStateBytes` in
/// `compat/qvm/player-record.ts`.
pub fn qvm_player_state_bytes(profile: QvmAbiProfile) -> usize {
    match profile {
        QvmAbiProfile::Modern => QVM_PLAYER_STATE_BYTES,
        QvmAbiProfile::Base116n => QVM_PLAYER_STATE_BYTES_LEGACY,
    }
}

/// `qvmEntityStateBytes` in
/// `compat/qvm/entity-record.ts`.
pub fn qvm_entity_state_bytes(profile: QvmAbiProfile) -> usize {
    match profile {
        QvmAbiProfile::Modern => QVM_ENTITY_STATE_BYTES,
        QvmAbiProfile::Base116n => QVM_ENTITY_STATE_BYTES_LEGACY,
    }
}

/// `QvmTrajectory` in `compat/qvm/entity-record.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmTrajectory {
    pub type_code: i32,
    pub time: i32,
    pub duration: i32,
    pub base: Vec3,
    pub delta: Vec3,
}

/// `QvmEntityStateFields` in `compat/qvm/entity-record.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmEntityStateFields {
    pub number: i32,
    pub e_type: i32,
    pub e_flags: i32,
    pub pos: QvmTrajectory,
    pub apos: QvmTrajectory,
    pub time: i32,
    pub time2: i32,
    pub origin: Vec3,
    pub origin2: Vec3,
    pub angles: Vec3,
    pub angles2: Vec3,
    pub other_entity_num: i32,
    pub other_entity_num2: i32,
    pub ground_entity_number: i32,
    pub constant_light: i32,
    pub loop_sound: i32,
    pub modelindex: i32,
    pub modelindex2: i32,
    pub client_num: i32,
    pub frame: i32,
    pub solid: i32,
    pub event: i32,
    pub event_parm: i32,
    pub powerups: i32,
    pub weapon: i32,
    pub legs_anim: i32,
    pub torso_anim: i32,
    pub generic1: i32,
}

/// `QvmSourceSnapshot` in
/// `compat/qvm/client-state-record.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmSourceSnapshot {
    pub number: i64,
    pub server_time: i32,
    pub flags: i32,
    pub area_mask: [u8; 32],
    pub player_state: Q3PlayerState,
    pub entities: Vec<QvmEntityStateFields>,
    pub server_command_sequence: i32,
}

/// One row of `QvmSceneContext["actors"]` in
/// `compat/qvm/mod-presentation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmSceneActor {
    pub actor: ActorId,
    pub slot: i64,
    pub owned: bool,
}

/// One row of `QvmSceneContext["commands"]` in
/// `compat/qvm/mod-presentation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmSceneCommand {
    pub sequence: i64,
    pub arguments: Vec<String>,
}

/// `QvmSceneContext` in `compat/qvm/mod-presentation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmSceneContext {
    pub revision: i64,
    pub game_state: GameStateRecord,
    pub game_state_revision: i64,
    pub snapshot: QvmSourceSnapshot,
    pub actors: Vec<QvmSceneActor>,
    pub commands: Vec<QvmSceneCommand>,
    pub baseline: Option<Box<QvmSceneContext>>,
}

/// One row of `QvmModScenePublication["clients"]` in
/// `world/session/mod-presentations.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModSceneClient {
    pub actor: ActorId,
    pub slot: i64,
    pub state: Q3PlayerState,
}

/// One row of `QvmModScenePublication["entities"]` in
/// `world/session/mod-presentations.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModSceneEntity {
    pub actor: ActorId,
    pub state: QvmEntityStateFields,
    pub owned: bool,
    pub linked: bool,
    pub server_flags: i64,
    pub single_client: i64,
    pub bounds: Bounds,
}

/// One row of `QvmModScenePublication["commands"]` in
/// `world/session/mod-presentations.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModSceneCommand {
    pub sequence: i64,
    pub recipient: Option<ActorId>,
    pub text: String,
}

/// `QvmModScenePublication` in
/// `world/session/mod-presentations.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModScenePublication {
    pub revision: i64,
    pub server_time: i64,
    pub game_state: GameStateRecord,
    pub game_state_revision: i64,
    pub clients: Vec<QvmModSceneClient>,
    pub entities: Vec<QvmModSceneEntity>,
    pub commands: Vec<QvmModSceneCommand>,
}

fn read_i32(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn write_i32(bytes: &mut [u8], offset: usize, value: i32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn write_f32(bytes: &mut [u8], offset: usize, value: f32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn read_vector(bytes: &[u8], offset: usize) -> Vec3 {
    Vec3 {
        x: read_f32(bytes, offset),
        y: read_f32(bytes, offset + 4),
        z: read_f32(bytes, offset + 8),
    }
}

fn write_vector(bytes: &mut [u8], offset: usize, value: Vec3) {
    write_f32(bytes, offset, value.x);
    write_f32(bytes, offset + 4, value.y);
    write_f32(bytes, offset + 8, value.z);
}

fn write_slots(bytes: &mut [u8], offset: usize, slots: &[i32]) {
    for (index, value) in slots.iter().enumerate() {
        write_i32(bytes, offset + index * 4, *value);
    }
}

fn read_slots(bytes: &[u8], offset: usize) -> Vec<i32> {
    (0..16)
        .map(|index| read_i32(bytes, offset + index * 4))
        .collect()
}

/// `writeSourceQvmPlayerState` in
/// `compat/qvm/player-record.ts` (source leg, no presentation
/// translation).
fn encode_player_state(state: &Q3PlayerState, profile: QvmAbiProfile) -> Result<Vec<u8>> {
    if state.stats.len() != 16
        || state.persistent.len() != 16
        || state.powerups.len() != 16
        || state.ammo.len() != 16
    {
        return Err(SaveFormatError {
            path: "playerState".to_string(),
            message: "QVM player-state arrays require 16 slots".to_string(),
        });
    }
    let mut bytes = vec![0u8; qvm_player_state_bytes(profile)];
    write_i32(&mut bytes, 0, state.command_time_milliseconds);
    write_i32(&mut bytes, 4, state.movement_type);
    write_i32(&mut bytes, 8, state.bob_cycle);
    write_i32(&mut bytes, 12, state.movement_flags);
    write_i32(&mut bytes, 16, state.movement_time_milliseconds);
    write_vector(&mut bytes, 20, state.origin);
    write_vector(&mut bytes, 32, state.velocity);
    write_i32(&mut bytes, 44, state.weapon_time_milliseconds);
    write_i32(&mut bytes, 48, state.gravity as i32);
    write_i32(&mut bytes, 52, state.speed);
    write_i32(&mut bytes, 56, state.delta_angle_words[0]);
    write_i32(&mut bytes, 60, state.delta_angle_words[1]);
    write_i32(&mut bytes, 64, state.delta_angle_words[2]);
    write_i32(&mut bytes, 68, state.ground_entity_number);
    write_i32(&mut bytes, 72, state.legs_timer_milliseconds);
    write_i32(&mut bytes, 76, state.legs_animation);
    write_i32(&mut bytes, 80, state.torso_timer_milliseconds);
    write_i32(&mut bytes, 84, state.torso_animation);
    write_i32(&mut bytes, 88, state.movement_direction);
    write_vector(&mut bytes, 92, state.grapple_point);
    write_i32(&mut bytes, 104, state.flags);
    write_i32(&mut bytes, 108, state.event_sequence);
    write_i32(&mut bytes, 112, state.events[0]);
    write_i32(&mut bytes, 116, state.events[1]);
    write_i32(&mut bytes, 120, state.event_parameters[0]);
    write_i32(&mut bytes, 124, state.event_parameters[1]);
    write_i32(&mut bytes, 128, state.external_event);
    write_i32(&mut bytes, 132, state.external_event_parameter);
    write_i32(&mut bytes, 136, state.external_event_time_milliseconds);
    write_i32(&mut bytes, 140, state.client_number);
    write_i32(&mut bytes, 144, state.weapon);
    write_i32(&mut bytes, 148, state.weapon_state);
    write_vector(&mut bytes, 152, state.view_angles);
    write_i32(&mut bytes, 164, state.view_height as i32);
    write_i32(&mut bytes, 168, state.damage_event);
    write_i32(&mut bytes, 172, state.damage_yaw as i32);
    write_i32(&mut bytes, 176, state.damage_pitch as i32);
    write_i32(&mut bytes, 180, state.damage_count);
    write_slots(&mut bytes, 184, &state.stats);
    write_slots(&mut bytes, 248, &state.persistent);
    write_slots(&mut bytes, 312, &state.powerups);
    write_slots(&mut bytes, 376, &state.ammo);
    if profile != QvmAbiProfile::Modern {
        write_i32(&mut bytes, 440, state.ping_milliseconds);
    } else {
        write_i32(&mut bytes, 440, state.generic1);
        write_i32(&mut bytes, 444, state.loop_sound);
        write_i32(&mut bytes, 448, state.jump_pad_entity);
        write_i32(&mut bytes, 452, state.ping_milliseconds);
        write_i32(&mut bytes, 456, state.movement_frame_count);
        write_i32(&mut bytes, 460, state.jump_pad_frame);
        write_i32(&mut bytes, 464, state.entity_event_sequence);
    }
    Ok(bytes)
}

/// `readSourceQvmPlayerState` in
/// `compat/qvm/player-record.ts` (source leg). The caller owns
/// the extent check.
fn decode_player_state(bytes: &[u8], profile: QvmAbiProfile) -> Q3PlayerState {
    let modern = profile == QvmAbiProfile::Modern;
    Q3PlayerState {
        command_time_milliseconds: read_i32(bytes, 0),
        movement_type: read_i32(bytes, 4),
        bob_cycle: read_i32(bytes, 8),
        movement_flags: read_i32(bytes, 12),
        movement_time_milliseconds: read_i32(bytes, 16),
        origin: read_vector(bytes, 20),
        velocity: read_vector(bytes, 32),
        weapon_time_milliseconds: read_i32(bytes, 44),
        gravity: read_i32(bytes, 48) as f32,
        speed: read_i32(bytes, 52),
        delta_angle_words: [
            read_i32(bytes, 56),
            read_i32(bytes, 60),
            read_i32(bytes, 64),
        ],
        ground_entity_number: read_i32(bytes, 68),
        legs_timer_milliseconds: read_i32(bytes, 72),
        legs_animation: read_i32(bytes, 76),
        torso_timer_milliseconds: read_i32(bytes, 80),
        torso_animation: read_i32(bytes, 84),
        movement_direction: read_i32(bytes, 88),
        grapple_point: read_vector(bytes, 92),
        flags: read_i32(bytes, 104),
        event_sequence: read_i32(bytes, 108),
        events: [read_i32(bytes, 112), read_i32(bytes, 116)],
        event_parameters: [read_i32(bytes, 120), read_i32(bytes, 124)],
        external_event: read_i32(bytes, 128),
        external_event_parameter: read_i32(bytes, 132),
        external_event_time_milliseconds: read_i32(bytes, 136),
        client_number: read_i32(bytes, 140),
        weapon: read_i32(bytes, 144),
        weapon_state: read_i32(bytes, 148),
        view_angles: read_vector(bytes, 152),
        view_height: read_i32(bytes, 164) as f32,
        damage_event: read_i32(bytes, 168),
        damage_yaw: read_i32(bytes, 172) as f32,
        damage_pitch: read_i32(bytes, 176) as f32,
        damage_count: read_i32(bytes, 180),
        stats: read_slots(bytes, 184),
        persistent: read_slots(bytes, 248),
        powerups: read_slots(bytes, 312),
        ammo: read_slots(bytes, 376),
        generic1: if modern { read_i32(bytes, 440) } else { 0 },
        loop_sound: if modern { read_i32(bytes, 444) } else { 0 },
        jump_pad_entity: if modern { read_i32(bytes, 448) } else { 0 },
        ping_milliseconds: read_i32(bytes, if modern { 452 } else { 440 }),
        movement_frame_count: if modern { read_i32(bytes, 456) } else { 0 },
        jump_pad_frame: if modern { read_i32(bytes, 460) } else { 0 },
        entity_event_sequence: if modern { read_i32(bytes, 464) } else { 0 },
    }
}

fn read_trajectory(bytes: &[u8], offset: usize) -> QvmTrajectory {
    QvmTrajectory {
        type_code: read_i32(bytes, offset),
        time: read_i32(bytes, offset + 4),
        duration: read_i32(bytes, offset + 8),
        base: read_vector(bytes, offset + 12),
        delta: read_vector(bytes, offset + 24),
    }
}

fn write_trajectory(bytes: &mut [u8], offset: usize, value: &QvmTrajectory) {
    write_i32(bytes, offset, value.type_code);
    write_i32(bytes, offset + 4, value.time);
    write_i32(bytes, offset + 8, value.duration);
    write_vector(bytes, offset + 12, value.base);
    write_vector(bytes, offset + 24, value.delta);
}

/// `writeSourceQvmEntityState` in
/// `compat/qvm/entity-record.ts` (source leg).
fn encode_entity_state(state: &QvmEntityStateFields, profile: QvmAbiProfile) -> Result<Vec<u8>> {
    if profile != QvmAbiProfile::Modern && state.generic1 != 0 {
        return Err(SaveFormatError {
            path: "entityState".to_string(),
            message: "Legacy QVM entity has no generic1 field".to_string(),
        });
    }
    let mut bytes = vec![0u8; qvm_entity_state_bytes(profile)];
    write_i32(&mut bytes, 0, state.number);
    write_i32(&mut bytes, 4, state.e_type);
    write_i32(&mut bytes, 8, state.e_flags);
    write_trajectory(&mut bytes, 12, &state.pos);
    write_trajectory(&mut bytes, 48, &state.apos);
    write_i32(&mut bytes, 84, state.time);
    write_i32(&mut bytes, 88, state.time2);
    write_vector(&mut bytes, 92, state.origin);
    write_vector(&mut bytes, 104, state.origin2);
    write_vector(&mut bytes, 116, state.angles);
    write_vector(&mut bytes, 128, state.angles2);
    write_i32(&mut bytes, 140, state.other_entity_num);
    write_i32(&mut bytes, 144, state.other_entity_num2);
    write_i32(&mut bytes, 148, state.ground_entity_number);
    write_i32(&mut bytes, 152, state.constant_light);
    write_i32(&mut bytes, 156, state.loop_sound);
    write_i32(&mut bytes, 160, state.modelindex);
    write_i32(&mut bytes, 164, state.modelindex2);
    write_i32(&mut bytes, 168, state.client_num);
    write_i32(&mut bytes, 172, state.frame);
    write_i32(&mut bytes, 176, state.solid);
    write_i32(&mut bytes, 180, state.event);
    write_i32(&mut bytes, 184, state.event_parm);
    write_i32(&mut bytes, 188, state.powerups);
    write_i32(&mut bytes, 192, state.weapon);
    write_i32(&mut bytes, 196, state.legs_anim);
    write_i32(&mut bytes, 200, state.torso_anim);
    if profile == QvmAbiProfile::Modern {
        write_i32(&mut bytes, 204, state.generic1);
    }
    Ok(bytes)
}

/// `readSourceQvmEntityState` in
/// `compat/qvm/entity-record.ts` (source leg).
fn decode_entity_state(bytes: &[u8], profile: QvmAbiProfile) -> QvmEntityStateFields {
    let generic1 = if profile == QvmAbiProfile::Modern {
        read_i32(bytes, 204)
    } else {
        0
    };
    QvmEntityStateFields {
        number: read_i32(bytes, 0),
        e_type: read_i32(bytes, 4),
        e_flags: read_i32(bytes, 8),
        pos: read_trajectory(bytes, 12),
        apos: read_trajectory(bytes, 48),
        time: read_i32(bytes, 84),
        time2: read_i32(bytes, 88),
        origin: read_vector(bytes, 92),
        origin2: read_vector(bytes, 104),
        angles: read_vector(bytes, 116),
        angles2: read_vector(bytes, 128),
        other_entity_num: read_i32(bytes, 140),
        other_entity_num2: read_i32(bytes, 144),
        ground_entity_number: read_i32(bytes, 148),
        constant_light: read_i32(bytes, 152),
        loop_sound: read_i32(bytes, 156),
        modelindex: read_i32(bytes, 160),
        modelindex2: read_i32(bytes, 164),
        client_num: read_i32(bytes, 168),
        frame: read_i32(bytes, 172),
        solid: read_i32(bytes, 176),
        event: read_i32(bytes, 180),
        event_parm: read_i32(bytes, 184),
        powerups: read_i32(bytes, 188),
        weapon: read_i32(bytes, 192),
        legs_anim: read_i32(bytes, 196),
        torso_anim: read_i32(bytes, 200),
        generic1,
    }
}

/// `writeSourceQvmSnapshot` in
/// `compat/qvm/client-state-record.ts` (source leg, number is
/// not stored in the bytes).
fn encode_snapshot_bytes(snapshot: &QvmSourceSnapshot, profile: QvmAbiProfile) -> Result<Vec<u8>> {
    if snapshot.entities.len() > 256 {
        return Err(SaveFormatError {
            path: "snapshot".to_string(),
            message: "Invalid source snapshot_t extent".to_string(),
        });
    }
    let player_size = qvm_player_state_bytes(profile);
    let entity_size = qvm_entity_state_bytes(profile);
    let mut bytes = vec![0u8; qvm_snapshot_bytes(profile)];
    write_i32(&mut bytes, 0, snapshot.flags);
    write_i32(&mut bytes, 4, snapshot.player_state.ping_milliseconds);
    write_i32(&mut bytes, 8, snapshot.server_time);
    bytes[12..44].copy_from_slice(&snapshot.area_mask);
    let player_bytes = encode_player_state(&snapshot.player_state, profile)?;
    bytes[44..44 + player_bytes.len()].copy_from_slice(&player_bytes);
    write_i32(&mut bytes, 44 + player_size, snapshot.entities.len() as i32);
    for (index, entity) in snapshot.entities.iter().enumerate() {
        let entity_bytes = encode_entity_state(entity, profile)?;
        let offset = 48 + player_size + index * entity_size;
        bytes[offset..offset + entity_bytes.len()].copy_from_slice(&entity_bytes);
    }
    let sequence_offset = bytes.len() - 4;
    write_i32(
        &mut bytes,
        sequence_offset,
        snapshot.server_command_sequence,
    );
    Ok(bytes)
}

/// `capturePresentationSnapshot` in
/// `compat/qvm/mod-presentation-checkpoint.ts` (the powers-of-two
/// scratch allocation in TS is a byte-content no-op).
pub fn capture_presentation_snapshot(
    snapshot: &QvmSourceSnapshot,
    profile: QvmAbiProfile,
) -> Result<Value> {
    let bytes = encode_snapshot_bytes(snapshot, profile)?;
    Ok(json!({"number": snapshot.number, "bytes": bytes_json(&bytes)}))
}

/// `readPresentationSnapshot` in
/// `compat/qvm/mod-presentation-checkpoint.ts`.
pub fn read_presentation_snapshot(
    reader: &SaveReader<'_>,
    profile: QvmAbiProfile,
) -> Result<QvmSourceSnapshot> {
    let number = reader.field("number")?.integer(0)?;
    let bytes = reader.field("bytes")?.bytes()?;
    if bytes.len() != qvm_snapshot_bytes(profile) {
        return reader.fail("invalid source snapshot extent");
    }
    let player_size = qvm_player_state_bytes(profile);
    let entity_size = qvm_entity_state_bytes(profile);
    let count = read_i32(&bytes, 44 + player_size);
    if !(0..=256).contains(&count) {
        return reader.fail("invalid source snapshot entity count");
    }
    let mut area_mask = [0u8; 32];
    area_mask.copy_from_slice(&bytes[12..44]);
    let player_state = decode_player_state(&bytes[44..44 + player_size], profile);
    let entities = (0..count)
        .map(|index| {
            let start = 48 + player_size + (index as usize) * entity_size;
            decode_entity_state(&bytes[start..start + entity_size], profile)
        })
        .collect();
    Ok(QvmSourceSnapshot {
        number,
        server_time: read_i32(&bytes, 8),
        flags: read_i32(&bytes, 0),
        area_mask,
        player_state,
        entities,
        server_command_sequence: read_i32(&bytes, bytes.len() - 4),
    })
}

fn saved_actor_value(actor: &ActorId) -> Value {
    json!({"slot": actor.slot() as i64, "generation": actor.generation() as i64})
}

fn game_state_value(state: &GameStateRecord) -> Value {
    json!({
        "stringOffsets": state.string_offsets,
        "stringData": bytes_json(&state.string_data),
        "dataCount": state.data_count,
    })
}

fn bounds_value(bounds: &Bounds) -> Value {
    json!({
        "min": {"x": bounds.min.x as f64, "y": bounds.min.y as f64, "z": bounds.min.z as f64},
        "max": {"x": bounds.max.x as f64, "y": bounds.max.y as f64, "z": bounds.max.z as f64},
    })
}

/// `captureSceneContext` in
/// `compat/qvm/mod-presentation-checkpoint.ts` (the snapshot
/// number is forced to 0, as in TS).
pub fn capture_scene_context(scene: &QvmSceneContext, profile: QvmAbiProfile) -> Result<Value> {
    let mut snapshot = scene.snapshot.clone();
    snapshot.number = 0;
    let snapshot_value = capture_presentation_snapshot(&snapshot, profile)?;
    let actors: Vec<Value> = scene
        .actors
        .iter()
        .map(|row| {
            json!({
                "slot": row.slot,
                "owned": row.owned,
                "actor": saved_actor_value(&row.actor),
            })
        })
        .collect();
    let commands: Vec<Value> = scene
        .commands
        .iter()
        .map(|command| json!({"sequence": command.sequence, "arguments": command.arguments}))
        .collect();
    let baseline = match &scene.baseline {
        None => Value::Null,
        Some(inner) => capture_scene_context(inner, profile)?,
    };
    Ok(json!({
        "revision": scene.revision,
        "gameState": game_state_value(&scene.game_state),
        "gameStateRevision": scene.game_state_revision,
        "snapshot": snapshot_value,
        "actors": actors,
        "commands": commands,
        "baseline": baseline,
    }))
}

fn read_scene_context_at(
    reader: &SaveReader<'_>,
    profile: QvmAbiProfile,
    resolve: &dyn Fn(SavedActorId) -> ActorId,
    depth: u32,
) -> Result<QvmSceneContext> {
    if depth > 1 {
        return reader.fail("nested scene baseline");
    }
    let baseline = reader.field("baseline")?.nullable(|inner| {
        read_scene_context_at(&inner, profile, resolve, depth + 1).map(Box::new)
    })?;
    Ok(QvmSceneContext {
        revision: reader.field("revision")?.integer(0)?,
        game_state: read_presentation_game_state(&reader.field("gameState")?)?,
        game_state_revision: reader.field("gameStateRevision")?.integer(0)?,
        snapshot: read_presentation_snapshot(&reader.field("snapshot")?, profile)?,
        actors: reader.field("actors")?.list(|row| {
            Ok(QvmSceneActor {
                slot: row.field("slot")?.integer(0)?,
                owned: row.field("owned")?.boolean()?,
                actor: (resolve)(read_saved_actor(&row.field("actor")?)?),
            })
        })?,
        commands: reader.field("commands")?.list(|row| {
            Ok(QvmSceneCommand {
                sequence: row.field("sequence")?.integer(0)?,
                arguments: row.field("arguments")?.list(|item| item.string())?,
            })
        })?,
        baseline,
    })
}

/// `readSceneContext` in
/// `compat/qvm/mod-presentation-checkpoint.ts`.
pub fn read_scene_context(
    reader: &SaveReader<'_>,
    profile: QvmAbiProfile,
    resolve: impl Fn(SavedActorId) -> ActorId,
) -> Result<QvmSceneContext> {
    read_scene_context_at(reader, profile, &resolve, 0)
}

/// `captureModScenePublication` in
/// `compat/qvm/mod-presentation-checkpoint.ts`.
pub fn capture_mod_scene_publication(
    scene: &QvmModScenePublication,
    profile: QvmAbiProfile,
) -> Result<Value> {
    let mut clients = Vec::with_capacity(scene.clients.len());
    for row in &scene.clients {
        let state = encode_player_state(&row.state, profile)?;
        clients.push(json!({
            "actor": saved_actor_value(&row.actor),
            "slot": row.slot,
            "state": bytes_json(&state),
        }));
    }
    let mut entities = Vec::with_capacity(scene.entities.len());
    for row in &scene.entities {
        let state = encode_entity_state(&row.state, profile)?;
        entities.push(json!({
            "actor": saved_actor_value(&row.actor),
            "owned": row.owned,
            "linked": row.linked,
            "serverFlags": row.server_flags,
            "singleClient": row.single_client,
            "bounds": bounds_value(&row.bounds),
            "state": bytes_json(&state),
        }));
    }
    let mut commands = Vec::with_capacity(scene.commands.len());
    for command in &scene.commands {
        let recipient = match &command.recipient {
            None => Value::Null,
            Some(recipient) => saved_actor_value(recipient),
        };
        commands.push(json!({
            "sequence": command.sequence,
            "text": command.text,
            "recipient": recipient,
        }));
    }
    Ok(json!({
        "revision": scene.revision,
        "serverTime": scene.server_time,
        "gameStateRevision": scene.game_state_revision,
        "gameState": game_state_value(&scene.game_state),
        "clients": clients,
        "entities": entities,
        "commands": commands,
    }))
}

/// `readModScenePublication` in
/// `compat/qvm/mod-presentation-checkpoint.ts`.
pub fn read_mod_scene_publication(
    reader: &SaveReader<'_>,
    profile: QvmAbiProfile,
    resolve: impl Fn(SavedActorId) -> ActorId,
) -> Result<QvmModScenePublication> {
    let resolve: &dyn Fn(SavedActorId) -> ActorId = &resolve;
    let clients = reader.field("clients")?.list(|row| {
        let state = row.field("state")?.bytes()?;
        if state.len() != qvm_player_state_bytes(profile) {
            return row.fail("invalid source player bytes");
        }
        Ok(QvmModSceneClient {
            actor: (resolve)(read_saved_actor(&row.field("actor")?)?),
            slot: row.field("slot")?.integer(0)?,
            state: decode_player_state(&state, profile),
        })
    })?;
    let entities = reader.field("entities")?.list(|row| {
        let state = row.field("state")?.bytes()?;
        if state.len() != qvm_entity_state_bytes(profile) {
            return row.fail("invalid source entity bytes");
        }
        let [min, max] = read_bounds(&row.field("bounds")?)?;
        Ok(QvmModSceneEntity {
            actor: (resolve)(read_saved_actor(&row.field("actor")?)?),
            owned: row.field("owned")?.boolean()?,
            linked: row.field("linked")?.boolean()?,
            server_flags: row.field("serverFlags")?.integer(i64::MIN)?,
            single_client: row.field("singleClient")?.integer(i64::MIN)?,
            bounds: Bounds {
                min: Vec3 {
                    x: min.0 as f32,
                    y: min.1 as f32,
                    z: min.2 as f32,
                },
                max: Vec3 {
                    x: max.0 as f32,
                    y: max.1 as f32,
                    z: max.2 as f32,
                },
            },
            state: decode_entity_state(&state, profile),
        })
    })?;
    let commands = reader.field("commands")?.list(|row| {
        Ok(QvmModSceneCommand {
            sequence: row.field("sequence")?.integer(0)?,
            text: row.field("text")?.string()?,
            recipient: row
                .field("recipient")?
                .nullable(|inner| Ok((resolve)(read_saved_actor(&inner)?)))?,
        })
    })?;
    Ok(QvmModScenePublication {
        revision: reader.field("revision")?.integer(0)?,
        server_time: reader.field("serverTime")?.integer(0)?,
        game_state: read_presentation_game_state(&reader.field("gameState")?)?,
        game_state_revision: reader.field("gameStateRevision")?.integer(0)?,
        clients,
        entities,
        commands,
    })
}
