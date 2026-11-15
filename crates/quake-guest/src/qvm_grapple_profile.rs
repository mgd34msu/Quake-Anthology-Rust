// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM grapple profile admission.
//! Port of `src/compat/qvm/grapple-profile.ts` (`readQvmGrappleProfile`,
//! `qvmGrappleProfileDeclaration`): private offsets, globals, and callback
//! entries admitted against exact executable bytes.

use crate::qvm_image::{QvmImage, QvmOpcode};
use crate::qvm_player_record::qvm_player_state_bytes;
use crate::qvm_shared_entity::qvm_shared_entity_bytes;
use crate::qvm_user_command::QvmAbiProfile;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Artifact context (module identity + parsed image).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrappleArtifact {
    pub digest: String,
    pub artifact_path: String,
    pub abi_profile: QvmAbiProfile,
    pub role: String,
    pub image: QvmImage,
}

/// Grapple record field offsets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrappleFields {
    pub inuse: i32,
    pub client: i32,
    pub parent: i32,
    pub target: i32,
    pub mover: Option<i32>,
    pub health: i32,
    pub takedamage: i32,
    pub event_time: i32,
    pub free_after_event: i32,
    pub hook: i32,
}

/// Global word addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrappleGlobals {
    pub time: i32,
    pub frame: i32,
    pub movement: i32,
    pub forward: i32,
    pub ground_plane: i32,
}

/// Callback entries (OP_ENTER validated).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrappleCallbacks {
    pub allocate: i32,
    pub free: i32,
    pub fire: i32,
    pub release: i32,
    pub force_release: i32,
    pub missile: i32,
    pub follow: Option<i32>,
    pub think: i32,
    pub pull: i32,
    pub move_mover_hooks: Option<i32>,
    pub damage: i32,
    pub same_team: i32,
    pub player_move: i32,
}

/// Movement word patch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrappleMovementWord {
    pub offset: i32,
    pub value: i32,
}

/// Presentation cable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GrappleCable {
    Shader { path: String, width: i32 },
    Model { flight: String, pull: String, hold: String, segment_length: i32 },
}

/// View anchor.
#[derive(Clone, Debug, PartialEq)]
pub struct GrappleViewAnchor {
    pub path: String,
    pub tag: String,
    pub offset: (f64, f64, f64),
    pub fov_above: i32,
    pub fov_scale: f64,
}

/// View attachment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrappleAttachment {
    pub path: String,
    pub tag: String,
}

/// Grapple presentation.
#[derive(Clone, Debug, PartialEq)]
pub struct GrapplePresentation {
    pub projectile_model: String,
    pub view_model: String,
    pub weapon_index: i32,
    pub view_anchor: GrappleViewAnchor,
    pub view_attachments: Vec<GrappleAttachment>,
    pub cable: GrappleCable,
    pub fire_sound: Option<String>,
    pub attach_sound: Option<String>,
    pub release_sound: Option<String>,
    pub pull_sound: Option<String>,
    pub hang_sound: Option<String>,
}

/// Admitted grapple profile.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmGrappleProfile {
    pub id: String,
    pub title: String,
    pub entity_stride: i32,
    pub client_stride: i32,
    pub fields: GrappleFields,
    pub globals: GrappleGlobals,
    pub callbacks: GrappleCallbacks,
    pub pulling_flag: i32,
    pub fire_arguments: Vec<i32>,
    pub movement_byte_length: i32,
    pub movement_words: Vec<GrappleMovementWord>,
    pub initial_cvars: BTreeMap<String, String>,
    pub event_lifetime_milliseconds: i32,
    pub grapple_damage_method: i32,
    pub presentation: GrapplePresentation,
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, String> {
    value.get(name).ok_or_else(|| format!("missing field {name}"))
}

fn integer(value: &Value, minimum: i64) -> Result<i64, String> {
    let number = match value {
        Value::Number(number) => number.as_i64().ok_or_else(|| "integer out of range".to_string())?,
        _ => return Err("expected integer".to_string()),
    };
    if number < minimum {
        return Err(format!("integer {number} below minimum {minimum}"));
    }
    Ok(number)
}

fn literal_int(value: &Value, expected: i64) -> Result<(), String> {
    let number = match value {
        Value::Number(number) => number.as_i64().ok_or_else(|| "integer out of range".to_string())?,
        _ => return Err("expected integer".to_string()),
    };
    if number != expected {
        return Err(format!("literal mismatch: expected {expected}, got {number}"));
    }
    Ok(())
}

fn literal_string(value: &Value, expected: &str) -> Result<(), String> {
    match value {
        Value::String(text) if text == expected => Ok(()),
        _ => Err(format!("literal mismatch: expected {expected}")),
    }
}

fn string(value: &Value) -> Result<String, String> {
    match value {
        Value::String(text) => Ok(text.clone()),
        _ => Err("expected string".to_string()),
    }
}

fn finite_number(value: &Value) -> Result<f64, String> {
    match value {
        Value::Number(number) => number
            .as_f64()
            .filter(|number| number.is_finite())
            .ok_or_else(|| "expected finite number".to_string()),
        _ => Err("expected number".to_string()),
    }
}

fn object(value: &Value) -> Result<&serde_json::Map<String, Value>, String> {
    match value {
        Value::Object(map) => Ok(map),
        _ => Err("expected object".to_string()),
    }
}

fn array(value: &Value) -> Result<&Vec<Value>, String> {
    match value {
        Value::Array(items) => Ok(items),
        _ => Err("expected array".to_string()),
    }
}

fn abi_profile_name(profile: QvmAbiProfile) -> &'static str {
    match profile {
        QvmAbiProfile::Modern => "q3-modern",
        QvmAbiProfile::LegacyBase => "q3-1.16n-base",
    }
}

fn abi_profile_of(name: &str) -> Option<QvmAbiProfile> {
    match name {
        "q3-modern" => Some(QvmAbiProfile::Modern),
        "q3-1.16n-base" => Some(QvmAbiProfile::LegacyBase),
        _ => None,
    }
}

/// `readQvmGrappleProfile`.
pub fn read_qvm_grapple_profile(config: &Value, artifact: &GrappleArtifact) -> Result<QvmGrappleProfile, String> {
    literal_int(field(config, "version")?, 1)?;
    literal_string(field(config, "artifactDigest")?, &artifact.digest)?;
    literal_string(field(config, "artifactPath")?, &artifact.artifact_path)?;
    let abi_value = field(config, "abiProfile")?;
    let abi_text = string(abi_value)?;
    if abi_text != abi_profile_name(artifact.abi_profile) {
        return Err("literal mismatch: abiProfile".to_string());
    }
    if artifact.role != "qagame" {
        return Err("grapple callbacks require a qagame module".to_string());
    }
    let profile = artifact.abi_profile;
    let shared_bytes = qvm_shared_entity_bytes(profile) as i32;
    let player_bytes = qvm_player_state_bytes(profile) as i32;
    let entity_stride = integer(field(config, "entityStride")?, shared_bytes as i64)? as i32;
    let client_stride = integer(field(config, "clientStride")?, player_bytes as i64)? as i32;
    if entity_stride % 4 != 0
        || client_stride % 4 != 0
        || entity_stride.max(client_stride) > artifact.image.allocated_data_length as i32
    {
        return Err("unaligned or oversized source records".to_string());
    }
    let fields_object = field(config, "fields")?;
    let offset = |name: &str, minimum: i32, maximum: i32| -> Result<i32, String> {
        let result = integer(field(fields_object, name)?, minimum as i64)? as i32;
        if result % 4 != 0 || result > maximum - 4 {
            return Err("field is outside its source record".to_string());
        }
        Ok(result)
    };
    let entity_field = |name: &str| offset(name, shared_bytes, entity_stride);
    let globals_object = field(config, "globals")?;
    let data_limit = artifact.image.data_length + artifact.image.literal_length + artifact.image.bss_length;
    let global = |name: &str, size: i32| -> Result<i32, String> {
        let result = integer(field(globals_object, name)?, 4)? as i32;
        if result % 4 != 0 || result + size > data_limit {
            return Err("global is outside declared source memory".to_string());
        }
        Ok(result)
    };
    let callbacks_object = field(config, "callbacks")?;
    let callback = |name: &str| -> Result<i32, String> {
        let entry = integer(field(callbacks_object, name)?, 1)? as usize;
        let is_enter = artifact
            .image
            .instructions
            .get(entry)
            .map(|instruction| instruction.opcode == QvmOpcode::Enter as u8)
            .unwrap_or(false);
        if !is_enter {
            return Err("callback is not a source function entry".to_string());
        }
        Ok(entry as i32)
    };
    let nullable_callback = |name: &str| -> Result<Option<i32>, String> {
        match field(callbacks_object, name)? {
            Value::Null => Ok(None),
            _ => callback(name).map(Some),
        }
    };
    let pulling_flag = integer(field(config, "pullingFlag")?, 1)? as i32;
    if pulling_flag > 0x4000_0000 || (pulling_flag & (pulling_flag - 1)) != 0 {
        return Err("expected one player movement flag".to_string());
    }
    let cvars = object(field(config, "initialCvars")?)?;
    let mut initial_cvars = BTreeMap::new();
    for (name, value) in cvars {
        initial_cvars.insert(name.clone(), string(value)?);
    }
    let presentation = field(config, "presentation")?;
    let cable = field(presentation, "cable")?;
    let cable = match string(field(cable, "kind")?)?.as_str() {
        "shader" => GrappleCable::Shader {
            path: string(field(cable, "path")?)?,
            width: integer(field(cable, "width")?, 1)? as i32,
        },
        "model" => GrappleCable::Model {
            flight: string(field(cable, "flight")?)?,
            pull: string(field(cable, "pull")?)?,
            hold: string(field(cable, "hold")?)?,
            segment_length: integer(field(cable, "segmentLength")?, 1)? as i32,
        },
        _ => return Err("unknown cable kind".to_string()),
    };
    let anchor = field(presentation, "viewAnchor")?;
    let anchor_offset = {
        let x = finite_number(field(anchor.get("offset").ok_or("missing field offset")?, "x")?)?;
        let y = finite_number(field(anchor.get("offset").ok_or("missing field offset")?, "y")?)?;
        let z = finite_number(field(anchor.get("offset").ok_or("missing field offset")?, "z")?)?;
        (x, y, z)
    };
    let fov = field(anchor, "fovOffset")?;
    let nullable_sound = |name: &str| -> Result<Option<String>, String> {
        match field(presentation, name)? {
            Value::Null => Ok(None),
            value => string(value).map(Some),
        }
    };
    let movement = field(config, "movement")?;
    let movement_byte_length = integer(field(movement, "byteLength")?, 4)? as i32;
    let mut movement_words = Vec::new();
    for entry in array(field(movement, "words")?)? {
        let word_offset = integer(field(entry, "offset")?, 4)? as i32;
        if word_offset % 4 != 0 || word_offset + 4 > movement_byte_length {
            return Err("Movement field is outside the declared source record".to_string());
        }
        movement_words.push(GrappleMovementWord {
            offset: word_offset,
            value: integer(field(entry, "value")?, i64::MIN)? as i32,
        });
    }
    let mut fire_arguments = Vec::new();
    for entry in array(field(config, "fireArguments")?)? {
        fire_arguments.push(integer(entry, i64::MIN)? as i32);
    }
    let mut view_attachments = Vec::new();
    for entry in array(field(presentation, "viewAttachments")?)? {
        view_attachments.push(GrappleAttachment {
            path: string(field(entry, "path")?)?,
            tag: string(field(entry, "tag")?)?,
        });
    }
    Ok(QvmGrappleProfile {
        id: string(field(config, "id")?)?,
        title: string(field(config, "title")?)?,
        entity_stride,
        client_stride,
        fields: GrappleFields {
            inuse: entity_field("inuse")?,
            client: entity_field("client")?,
            parent: entity_field("parent")?,
            target: entity_field("target")?,
            mover: match field(fields_object, "mover")? {
                Value::Null => None,
                _ => Some(entity_field("mover")?),
            },
            health: entity_field("health")?,
            takedamage: entity_field("takedamage")?,
            event_time: entity_field("eventTime")?,
            free_after_event: entity_field("freeAfterEvent")?,
            hook: offset("hook", player_bytes, client_stride)?,
        },
        globals: GrappleGlobals {
            time: global("time", 4)?,
            frame: global("frame", 4)?,
            movement: global("movement", 4)?,
            forward: global("forward", 12)?,
            ground_plane: global("groundPlane", 4)?,
        },
        callbacks: GrappleCallbacks {
            allocate: callback("allocate")?,
            free: callback("free")?,
            fire: callback("fire")?,
            release: callback("release")?,
            force_release: callback("forceRelease")?,
            missile: callback("missile")?,
            follow: nullable_callback("follow")?,
            think: callback("think")?,
            pull: callback("pull")?,
            move_mover_hooks: nullable_callback("moveMoverHooks")?,
            damage: callback("damage")?,
            same_team: callback("sameTeam")?,
            player_move: callback("playerMove")?,
        },
        pulling_flag,
        fire_arguments,
        movement_byte_length,
        movement_words,
        initial_cvars,
        event_lifetime_milliseconds: integer(field(config, "eventLifetimeMilliseconds")?, 1)? as i32,
        grapple_damage_method: integer(field(config, "grappleDamageMethod")?, 0)? as i32,
        presentation: GrapplePresentation {
            projectile_model: string(field(presentation, "projectileModel")?)?,
            view_model: string(field(presentation, "viewModel")?)?,
            weapon_index: integer(field(presentation, "weaponIndex")?, 1)? as i32,
            view_anchor: GrappleViewAnchor {
                path: string(field(anchor, "path")?)?,
                tag: string(field(anchor, "tag")?)?,
                offset: anchor_offset,
                fov_above: integer(field(fov, "above")?, 1)? as i32,
                fov_scale: finite_number(field(fov, "scale")?)?,
            },
            view_attachments,
            cable,
            fire_sound: nullable_sound("fireSound")?,
            attach_sound: nullable_sound("attachSound")?,
            release_sound: nullable_sound("releaseSound")?,
            pull_sound: nullable_sound("pullSound")?,
            hang_sound: nullable_sound("hangSound")?,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_image::QvmInstruction;
    use serde_json::json;

    fn artifact() -> GrappleArtifact {
        let mut instructions = vec![QvmInstruction {
            byte_offset: 0,
            opcode: QvmOpcode::Enter as u8,
            operand_width: 4,
            operand: 0,
        }; 16];
        for instruction in &mut instructions {
            instruction.opcode = QvmOpcode::Enter as u8;
        }
        GrappleArtifact {
            digest: "digest0001".to_string(),
            artifact_path: "qagame.qvm".to_string(),
            abi_profile: QvmAbiProfile::Modern,
            role: "qagame".to_string(),
            image: QvmImage {
                instructions,
                code_offset: 0,
                code_length: 0,
                initialized_data: vec![0u8; 1024],
                data_length: 1024,
                literal_length: 0,
                bss_length: 0,
                allocated_data_length: 2048,
                data_mask: 2047,
            },
        }
    }

    fn config() -> Value {
        json!({
            "version": 1,
            "artifactDigest": "digest0001",
            "artifactPath": "qagame.qvm",
            "abiProfile": "q3-modern",
            "id": "grapple",
            "title": "Grapple",
            "entityStride": 1024,
            "clientStride": 1024,
            "fields": {"inuse": 516, "client": 520, "parent": 524, "target": 528, "mover": null,
                       "health": 536, "takedamage": 540, "eventTime": 544, "freeAfterEvent": 548, "hook": 468},
            "globals": {"time": 4, "frame": 8, "movement": 12, "forward": 16, "groundPlane": 32},
            "callbacks": {"allocate": 1, "free": 2, "fire": 3, "release": 4, "forceRelease": 5,
                          "missile": 6, "follow": null, "think": 7, "pull": 8, "moveMoverHooks": 9,
                          "damage": 10, "sameTeam": 11, "playerMove": 12},
            "pullingFlag": 2,
            "fireArguments": [0, 1],
            "movement": {"byteLength": 8, "words": [{"offset": 4, "value": 3}]},
            "initialCvars": {"g_allowWeb": "0"},
            "eventLifetimeMilliseconds": 100,
            "grappleDamageMethod": 0,
            "presentation": {
                "projectileModel": "m1", "viewModel": "m2", "weaponIndex": 1,
                "viewAnchor": {"path": "p", "tag": "t", "offset": {"x": 0.0, "y": 0.0, "z": 0.0},
                               "fovOffset": {"above": 1, "scale": 1.0}},
                "viewAttachments": [{"path": "p", "tag": "t"}],
                "cable": {"kind": "shader", "path": "c", "width": 1},
                "fireSound": null, "attachSound": null, "releaseSound": null,
                "pullSound": null, "hangSound": null,
            },
        })
    }

    #[test]
    fn admits_well_formed_profile() {
        let profile = read_qvm_grapple_profile(&config(), &artifact()).unwrap();
        assert_eq!(profile.id, "grapple");
        assert_eq!(profile.pulling_flag, 2);
        assert_eq!(profile.callbacks.follow, None);
        assert_eq!(profile.callbacks.allocate, 1);
        assert_eq!(profile.presentation.cable, GrappleCable::Shader { path: "c".to_string(), width: 1 });
        assert_eq!(profile.movement_words[0].value, 3);
        assert_eq!(abi_profile_of("q3-1.16n-base"), Some(QvmAbiProfile::LegacyBase));
    }

    #[test]
    fn rejects_mismatched_artifact_and_entries() {
        let mut bad = config();
        bad["artifactDigest"] = json!("other");
        assert!(read_qvm_grapple_profile(&bad, &artifact()).is_err());
        let mut bad = config();
        bad["callbacks"]["allocate"] = json!(99);
        assert!(read_qvm_grapple_profile(&bad, &artifact()).is_err());
        let mut bad = config();
        bad["pullingFlag"] = json!(3);
        assert!(read_qvm_grapple_profile(&bad, &artifact()).is_err());
        let mut bad = config();
        bad["entityStride"] = json!(512);
        assert!(read_qvm_grapple_profile(&bad, &artifact()).is_err());
        let mut bad = config();
        bad["globals"]["forward"] = json!(1020);
        assert!(read_qvm_grapple_profile(&bad, &artifact()).is_err());
    }
}

/// LRCTF 1.2 pak02 vm/qagame.qvm.
pub const LRCTF_GRAPPLE_DIGEST: &str = "sha256:b9e396cf5ed2b913548cd92e2b0886ad5992653c8903fa3f9ed0b1f4167ca43e";

/// Threewave 1.7 qagame.
pub const THREEWAVE_GRAPPLE_DIGEST: &str = "sha256:9751bad99a2d138f96a9b0436d2ea2d965b86214175dc33e4cea95e059419337";

fn lrctf_config(artifact: &GrappleArtifact) -> Value {
    json!({
        "version": 1,
        "id": "lrctf-1.2",
        "title": "LRCTF (Quake 3)",
        "artifactDigest": artifact.digest,
        "artifactPath": artifact.artifact_path,
        "abiProfile": "q3-modern",
        "entityStride": 856,
        "clientStride": 872,
        "fields": {"inuse": 520, "client": 516, "parent": 600, "target": 784, "mover": 836, "health": 748, "takedamage": 752, "eventTime": 552, "freeAfterEvent": 556, "hook": 840},
        "globals": {"time": 998864, "frame": 998860, "movement": 1008980, "forward": 1008836, "groundPlane": 1008884},
        "callbacks": {
            "allocate": 178797, "free": 179014, "fire": 183076, "release": 183171,
            "forceRelease": 183171, "missile": 151164, "follow": 183577, "think": 5362,
            "pull": 15874, "moveMoverHooks": 184569, "damage": 140358, "sameTeam": 169306,
            "playerMove": 22369,
        },
        "pullingFlag": 2048,
        "fireArguments": [],
        "movement": {"byteLength": 16, "words": []},
        "initialCvars": {},
        "eventLifetimeMilliseconds": 300,
        "grappleDamageMethod": 23,
        "presentation": {
            "projectileModel": "models/weapons3/hook/hook1.md3",
            "viewModel": "models/weapons3/hook/bit1.md3",
            "weaponIndex": 10,
            "viewAnchor": {
                "path": "models/weapons2/shotgun/shotgun_hand.md3",
                "tag": "tag_weapon",
                "offset": {"x": 0, "y": 0, "z": 0},
                "fovOffset": {"above": 90, "scale": -0.2},
            },
            "viewAttachments": [],
            "cable": {"kind": "shader", "path": "grapplerope", "width": 16},
            "fireSound": "sound/grapple/midevil/grfire.wav",
            "attachSound": "sound/grapple/midevil/grhit.wav",
            "releaseSound": null, "pullSound": null, "hangSound": null,
        },
    })
}

/// `lrctfGrappleProfile`: null unless the pinned LRCTF digest.
pub fn lrctf_grapple_profile(artifact: &GrappleArtifact) -> Result<Option<QvmGrappleProfile>, String> {
    if artifact.digest != LRCTF_GRAPPLE_DIGEST {
        return Ok(None);
    }
    read_qvm_grapple_profile(&lrctf_config(artifact), artifact).map(Some)
}

fn threewave_config(artifact: &GrappleArtifact) -> Value {
    json!({
        "version": 1,
        "id": "threewave-1.7",
        "title": "Threewave CTF (Quake 3)",
        "artifactDigest": artifact.digest,
        "artifactPath": artifact.artifact_path,
        "abiProfile": "q3-modern",
        "entityStride": 876,
        "clientStride": 944,
        "fields": {"inuse": 520, "client": 516, "parent": 600, "target": 768, "mover": null, "health": 732, "takedamage": 736, "hook": 816, "eventTime": 552, "freeAfterEvent": 556},
        "globals": {"time": 1077712, "frame": 1077708, "movement": 1091860, "forward": 1091720, "groundPlane": 1091768},
        "callbacks": {
            "allocate": 210993, "free": 211210, "fire": 217563, "release": 215035,
            "forceRelease": 215169, "missile": 177663, "follow": null, "think": 16897,
            "pull": 29990, "moveMoverHooks": null, "damage": 162405, "sameTeam": 197341,
            "playerMove": 35535,
        },
        "fireArguments": [0],
        "movement": {"byteLength": 240, "words": [{"offset": 232, "value": 10}, {"offset": 236, "value": 0}]},
        "initialCvars": {"g_gametype": "10", "g_lithium": "0", "p_enablePortal": "0"},
        "pullingFlag": 2048,
        "eventLifetimeMilliseconds": 100,
        "grappleDamageMethod": 29,
        "presentation": {
            "projectileModel": "models/weapons2/grapple/grapple_hook.md3",
            "viewModel": "models/weapons2/grapple/grap.md3",
            "weaponIndex": 11,
            "viewAnchor": {
                "path": "models/weapons2/shotgun/shotgun_hand.md3",
                "tag": "tag_weapon",
                "offset": {"x": 5, "y": 0, "z": -1},
                "fovOffset": {"above": 90, "scale": -0.2},
            },
            "viewAttachments": [{"path": "models/weapons2/grapple/grapple_hand.md3", "tag": "tag_hook"}],
            "cable": {
                "kind": "model",
                "flight": "models/weapons2/grapple/grapple1_cord_s.md3",
                "pull": "models/weapons2/grapple/grapple1_cord_p.md3",
                "hold": "models/weapons2/grapple/grapple1_cord_f.md3",
                "segmentLength": 14,
            },
            "fireSound": "sound/cctf/grapple/grapple_fire.wav",
            "attachSound": "sound/cctf/grapple/grapple_hit.wav",
            "releaseSound": null,
            "pullSound": "sound/cctf/grapple/grapple_pull.wav",
            "hangSound": "sound/cctf/grapple/grapple_hang.wav",
        },
    })
}

/// `threewaveGrappleProfile`: null unless the pinned Threewave digest.
pub fn threewave_grapple_profile(artifact: &GrappleArtifact) -> Result<Option<QvmGrappleProfile>, String> {
    if artifact.digest != THREEWAVE_GRAPPLE_DIGEST {
        return Ok(None);
    }
    read_qvm_grapple_profile(&threewave_config(artifact), artifact).map(Some)
}

/// `q3GrappleProfile`: LRCTF first, then Threewave.
pub fn q3_grapple_profile(artifact: &GrappleArtifact) -> Result<Option<QvmGrappleProfile>, String> {
    match (lrctf_grapple_profile(artifact)?, threewave_grapple_profile(artifact)?) {
        (Some(profile), _) => Ok(Some(profile)),
        (None, other) => Ok(other),
    }
}

#[cfg(test)]
mod dispatch_tests {
    use super::*;

    fn artifact(digest: &str) -> GrappleArtifact {
        let entry = crate::qvm_image::QvmInstruction { byte_offset: 0, opcode: crate::qvm_image::QvmOpcode::Enter as u8, operand_width: 4, operand: 0 };
        GrappleArtifact {
            digest: digest.to_string(),
            artifact_path: "qagame.qvm".to_string(),
            abi_profile: crate::qvm_user_command::QvmAbiProfile::Modern,
            role: "qagame".to_string(),
            image: crate::qvm_image::QvmImage {
                instructions: vec![entry; 300_000],
                code_offset: 0,
                code_length: 0,
                initialized_data: Vec::new(),
                data_length: 1_200_000,
                literal_length: 0,
                bss_length: 0,
                allocated_data_length: 2_000_000,
                data_mask: 0,
            },
        }
    }

    #[test]
    fn dispatches_by_digest() {
        assert!(q3_grapple_profile(&artifact(LRCTF_GRAPPLE_DIGEST)).unwrap().is_some());
        assert!(q3_grapple_profile(&artifact(THREEWAVE_GRAPPLE_DIGEST)).unwrap().is_some());
        assert!(q3_grapple_profile(&artifact("sha256:unknown")).unwrap().is_none());
    }
}
