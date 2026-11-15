// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod presentation declarations.
//! Port of `src/content/mods/qvm-presentation.ts`
//! (`readQvmModPresentationDeclaration`) and the shapes in
//! `src/contracts/qvm-mod-presentation.ts`.

use crate::qvm_callbacks::QVM_MAX_PRIVATE_ARGUMENT_WORDS;
use crate::save_profiles::read_digest;
use crate::save_value::{SaveFormatError, SaveReader};

/// `QvmPresentationProgram`
#[derive(Clone, Debug, PartialEq)]
pub struct QvmPresentationProgram {
    pub path: String,
    pub digest: String,
    pub abi_profile: String,
}

/// `QvmPresentationArgument`
#[derive(Clone, Debug, PartialEq)]
pub enum QvmPresentationArgument {
    Int32 { value: i64 },
    Float32 { value: f64 },
    Address { value: i64 },
    Source { value: String },
}

/// `QvmPresentationCall`
#[derive(Clone, Debug, PartialEq)]
pub struct QvmPresentationCall {
    pub entry: i64,
    pub arguments: Vec<QvmPresentationArgument>,
    pub when: Option<String>,
}

fn qvm_int32(reader: &SaveReader<'_>) -> Result<i64, SaveFormatError> {
    let value = reader.integer(i64::MIN)?;
    if value > 0x7fff_ffff {
        reader.fail("Source scalar exceeds int32")
    } else {
        Ok(value)
    }
}

fn qvm_presentation_argument(reader: &SaveReader<'_>) -> Result<QvmPresentationArgument, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["int32", "float32", "address", "source"])?;
    let value = reader.field("value")?;
    match kind.as_str() {
        "source" => Ok(QvmPresentationArgument::Source {
            value: value.choice(&[
                "player-state",
                "entity-state",
                "centity",
                "origin",
                "snapshot",
                "client-number",
                "time",
                "event",
                "parameter",
                "snapshot-number",
                "server-command-sequence",
            ])?,
        }),
        "int32" => Ok(QvmPresentationArgument::Int32 { value: qvm_int32(&value)? }),
        "address" => Ok(QvmPresentationArgument::Address { value: value.integer(0)? }),
        _ => {
            let scalar = value.finite()?;
            if (scalar as f32).is_finite() {
                Ok(QvmPresentationArgument::Float32 { value: scalar })
            } else {
                value.fail("Source scalar exceeds float32")
            }
        }
    }
}

fn qvm_presentation_call(reader: &SaveReader<'_>) -> Result<QvmPresentationCall, SaveFormatError> {
    let parameters = reader.field("arguments")?.list(|entry| qvm_presentation_argument(&entry))?;
    if parameters.len() as i64 > QVM_MAX_PRIVATE_ARGUMENT_WORDS {
        return reader.fail("Source presentation call exceeds QVM argument ABI");
    }
    let when_field = reader.field("when")?;
    let when = if when_field.raw().is_none() {
        None
    } else {
        Some(when_field.choice(&["weapon-presented"])?)
    };
    Ok(QvmPresentationCall { entry: reader.field("entry")?.integer(0)?, arguments: parameters, when })
}

fn qvm_presentation_program(reader: &SaveReader<'_>) -> Result<QvmPresentationProgram, SaveFormatError> {
    let raw = reader.field("path")?.string()?;
    let digest = reader.field("digest")?;
    Ok(QvmPresentationProgram {
        path: quake_content::paths::normalize_resource_path(&raw).map_err(|message| SaveFormatError {
            path: "presentation.program.path".to_string(),
            message,
        })?,
        digest: read_digest(digest.raw().ok_or(SaveFormatError {
            path: "digest".to_string(),
            message: "expected a SHA-256 content digest".to_string(),
        })?)?,
        abi_profile: reader.field("abiProfile")?.choice(&["q3-modern", "q3-1.16n-base"])?,
    })
}

/// Common storage words.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmCommonStorage {
    pub game_state: i64,
    pub time: Vec<i64>,
    pub frame_time: Vec<i64>,
    pub view_origin: Vec<i64>,
    pub view_angles: Option<Vec<i64>>,
    pub view_axis: Option<Vec<i64>>,
}

fn qvm_common_storage(storage: &SaveReader<'_>) -> Result<QvmCommonStorage, SaveFormatError> {
    let view_angles = storage.field("viewAngles")?;
    let view_axis = storage.field("viewAxis")?;
    Ok(QvmCommonStorage {
        game_state: storage.field("gameState")?.integer(0)?,
        time: storage.field("time")?.list(|value| value.integer(0))?,
        frame_time: storage.field("frameTime")?.list(|value| value.integer(0))?,
        view_origin: storage.field("viewOrigin")?.list(|value| value.integer(0))?,
        view_angles: if view_angles.raw().is_none() {
            None
        } else {
            Some(view_angles.list(|value| value.integer(0))?)
        },
        view_axis: if view_axis.raw().is_none() {
            None
        } else {
            Some(view_axis.list(|value| value.integer(0))?)
        },
    })
}

/// Common centities words.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmCommonCentities {
    pub address: i64,
    pub stride: i64,
    pub capacity: i64,
    pub state: i64,
}

/// `QvmModPresentationDeclaration`
#[derive(Clone, Debug, PartialEq)]
pub enum QvmModPresentation {
    PlayerEvents {
        version: i64,
        gameplay: QvmPresentationProgram,
        cgame: QvmPresentationProgram,
        hud: Option<(String, Vec<QvmPresentationCall>)>,
        initialize: Vec<QvmPresentationCall>,
        refresh: Vec<QvmPresentationCall>,
        frame: Vec<QvmPresentationCall>,
        game_state: i64,
        player_state: i64,
        snapshot_address: i64,
        snapshot_pointers: Vec<i64>,
        centities: (i64, i64, i64, i64, i64),
        time: Vec<i64>,
        frame_time: Vec<i64>,
        view_origin: Vec<i64>,
        view_angles: Option<Vec<i64>>,
        view_axis: Option<Vec<i64>>,
        project: Vec<QvmPresentationCall>,
        event: QvmPresentationCall,
    },
    Scene {
        version: i64,
        gameplay: QvmPresentationProgram,
        cgame: QvmPresentationProgram,
        hud: Option<(String, Vec<QvmPresentationCall>)>,
        initialize: Vec<QvmPresentationCall>,
        refresh: Vec<QvmPresentationCall>,
        frame: Vec<QvmPresentationCall>,
        cvars: Vec<(String, String)>,
        game_state: i64,
        server_command_sequence: i64,
        time: Vec<i64>,
        frame_time: Vec<i64>,
        view_origin: Vec<i64>,
        view_angles: Option<Vec<i64>>,
        view_axis: Option<Vec<i64>>,
        centities: (i64, i64, i64, i64, i64, i64),
        snapshots: Vec<QvmPresentationCall>,
        event_entity_type: i64,
        event_check_entry: i64,
        event_check_centity_argument: i64,
        body_player_entry: i64,
        body_player_centity_argument: i64,
        mesh_entry: i64,
        mesh_entity_argument: i64,
        mesh_state_argument: i64,
        mesh_shader_offset: i64,
        mesh_parts: Option<Vec<(i64, String)>>,
    },
}

/// `readQvmModPresentationDeclaration`
/// `readQvmModPresentation`: UTF-8 JSON bytes through the declaration reader.
pub fn read_qvm_mod_presentation_bytes(bytes: &[u8]) -> Result<QvmModPresentation, SaveFormatError> {
    let text = std::str::from_utf8(bytes).map_err(|_| SaveFormatError {
        path: "qvm-presentation".to_string(),
        message: "expected UTF-8 JSON".to_string(),
    })?;
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| SaveFormatError {
        path: "qvm-presentation".to_string(),
        message: "expected JSON".to_string(),
    })?;
    let reader = SaveReader::with_path(&value, "qvm-presentation");
    read_qvm_mod_presentation(&reader)
}

pub fn read_qvm_mod_presentation(reader: &SaveReader<'_>) -> Result<QvmModPresentation, SaveFormatError> {
    let storage = reader.field("storage")?;
    let centities = storage.field("centities")?;
    let snapshot = storage.field("snapshot")?;
    let runtime = reader.field("runtime")?.choice(&["qvm-player-events", "qvm-scene"])?;
    let hud_field = reader.field("hud")?;
    let hud = if hud_field.raw().is_none() {
        None
    } else {
        Some((
            hud_field.field("mode")?.choice(&["overlay", "replace-status"])?,
            hud_field.field("frame")?.list(|entry| qvm_presentation_call(&entry))?,
        ))
    };
    let version = reader.field("version")?.literal_i64(1)?;
    let initialize = reader.field("initialize")?.list(|entry| qvm_presentation_call(&entry))?;
    let refresh = reader.field("refresh")?.list(|entry| qvm_presentation_call(&entry))?;
    let frame = reader.field("frame")?.list(|entry| qvm_presentation_call(&entry))?;
    if runtime == "qvm-scene" {
        let common = qvm_common_storage(&storage)?;
        let body = reader.field("body")?;
        let player = body.field("player")?;
        let mesh = body.field("mesh")?;
        let event_check = reader.field("eventCheck")?;
        let parts_field = mesh.field("parts")?;
        let mesh_parts = if parts_field.raw().is_none() {
            None
        } else {
            Some(parts_field.list(|row| {
                Ok((row.field("call")?.integer(0)?, row.field("part")?.choice(&["body", "lower", "upper", "head"])?))
            })?)
        };
        return Ok(QvmModPresentation::Scene {
            version,
            gameplay: qvm_presentation_program(&reader.field("gameplay")?)?,
            cgame: qvm_presentation_program(&reader.field("cgame")?)?,
            hud,
            initialize,
            refresh,
            frame,
            cvars: reader.field("cvars")?.list(|entry| {
                Ok((entry.field("name")?.string()?, entry.field("value")?.string()?))
            })?,
            game_state: common.game_state,
            server_command_sequence: storage.field("serverCommandSequence")?.integer(0)?,
            time: common.time,
            frame_time: common.frame_time,
            view_origin: common.view_origin,
            view_angles: common.view_angles,
            view_axis: common.view_axis,
            centities: (
                centities.field("address")?.integer(0)?,
                centities.field("stride")?.integer(1)?,
                centities.field("capacity")?.integer(1)?,
                centities.field("state")?.integer(0)?,
                centities.field("previousEvent")?.integer(0)?,
                centities.field("snapshotTime")?.integer(0)?,
            ),
            snapshots: reader.field("snapshots")?.list(|entry| qvm_presentation_call(&entry))?,
            event_entity_type: reader.field("eventEntityType")?.integer(0)?,
            event_check_entry: event_check.field("entry")?.integer(0)?,
            event_check_centity_argument: event_check.field("centityArgument")?.integer(0)?,
            body_player_entry: player.field("entry")?.integer(0)?,
            body_player_centity_argument: player.field("centityArgument")?.integer(0)?,
            mesh_entry: mesh.field("entry")?.integer(0)?,
            mesh_entity_argument: mesh.field("entityArgument")?.integer(0)?,
            mesh_state_argument: mesh.field("stateArgument")?.integer(0)?,
            mesh_shader_offset: mesh.field("shaderOffset")?.integer(0)?,
            mesh_parts,
        });
    }
    let common = qvm_common_storage(&storage)?;
    Ok(QvmModPresentation::PlayerEvents {
        version,
        gameplay: qvm_presentation_program(&reader.field("gameplay")?)?,
        cgame: qvm_presentation_program(&reader.field("cgame")?)?,
        hud,
        initialize,
        refresh,
        frame,
        game_state: common.game_state,
        player_state: storage.field("playerState")?.integer(0)?,
        snapshot_address: snapshot.field("address")?.integer(0)?,
        snapshot_pointers: snapshot.field("pointers")?.list(|value| value.integer(0))?,
        centities: (
            centities.field("address")?.integer(0)?,
            centities.field("stride")?.integer(1)?,
            centities.field("capacity")?.integer(1)?,
            centities.field("state")?.integer(0)?,
            centities.field("origin")?.integer(0)?,
        ),
        time: common.time,
        frame_time: common.frame_time,
        view_origin: common.view_origin,
        view_angles: common.view_angles,
        view_axis: common.view_axis,
        project: reader.field("project")?.list(|entry| qvm_presentation_call(&entry))?,
        event: qvm_presentation_call(&reader.field("event")?)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn digest() -> String {
        format!("sha256:{}", "0123456789abcdef".repeat(4))
    }

    fn program() -> Value {
        json!({"path": "vm/cgame.qvm", "digest": digest(), "abiProfile": "q3-modern"})
    }

    fn call(entry: i64) -> Value {
        json!({"entry": entry, "arguments": [{"kind": "source", "value": "entity-state"}]})
    }

    fn player_events() -> Value {
        json!({
            "version": 1, "runtime": "qvm-player-events",
            "gameplay": program(), "cgame": program(),
            "initialize": [call(1)], "refresh": [], "frame": [],
            "storage": {
                "gameState": 1, "playerState": 2,
                "snapshot": {"kind": "synthetic-player-event", "address": 3, "pointers": [4]},
                "centities": {"address": 5, "stride": 6, "capacity": 7, "state": 8, "origin": 9},
                "time": [1], "frameTime": [2], "viewOrigin": [0, 0, 0]
            },
            "project": [call(2)], "event": call(3)
        })
    }

    #[test]
    fn reads_player_events_presentation() {
        let value = player_events();
        let decoded = read_qvm_mod_presentation(&SaveReader::with_path(&value, "pres")).unwrap();
        let QvmModPresentation::PlayerEvents { initialize, project, event, .. } = decoded else {
            unreachable!()
        };
        assert_eq!(initialize.len(), 1);
        assert_eq!(project.len(), 1);
        assert_eq!(event.entry, 3);
        assert!(matches!(event.arguments[0], QvmPresentationArgument::Source { .. }));
    }

    #[test]
    fn reads_scene_presentation() {
        let value = json!({
            "version": 1, "runtime": "qvm-scene",
            "gameplay": program(), "cgame": program(),
            "initialize": [], "refresh": [], "frame": [],
            "cvars": [{"name": "r_ext_texture_filter_anisotropic", "value": "2"}],
            "storage": {
                "gameState": 1, "serverCommandSequence": 2,
                "time": [1], "frameTime": [2], "viewOrigin": [0, 0, 0],
                "centities": {"address": 5, "stride": 6, "capacity": 7, "state": 8, "previousEvent": 9, "snapshotTime": 10}
            },
            "snapshots": [call(1)],
            "eventEntityType": 3,
            "eventCheck": {"entry": 4, "centityArgument": 5},
            "body": {
                "player": {"entry": 6, "centityArgument": 7},
                "mesh": {"entry": 8, "entityArgument": 9, "stateArgument": 10, "shaderOffset": 11, "parts": [{"call": 12, "part": "head"}]}
            }
        });
        let decoded = read_qvm_mod_presentation(&SaveReader::with_path(&value, "pres")).unwrap();
        assert!(matches!(decoded, QvmModPresentation::Scene { .. }));
    }

    #[test]
    fn rejects_int32_overflow() {
        let mut value = player_events();
        value["event"]["arguments"] = json!([{"kind": "int32", "value": 3000000000u32}]);
        assert!(read_qvm_mod_presentation(&SaveReader::with_path(&value, "pres")).is_err());
        value["event"]["arguments"] = json!([{"kind": "float32", "value": 1e40}]);
        assert!(read_qvm_mod_presentation(&SaveReader::with_path(&value, "pres")).is_err());
    }
}
