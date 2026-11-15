// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM grapple component declaration.
//! Port of `readQvmGrappleDefinition` in
//! `src/persistence/qvm-grapple.ts`. The loader subsequently validates
//! these declarations against the mounted executable.

use serde_json::Value;

use crate::execution::{read_module, ModuleIdentity};
use crate::save_profiles::read_vector;
use crate::save_value::{SaveFormatError, SaveReader};

/// Hook component declaration tied to the exact authored server executable.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmGrappleDefinition {
    pub id: String,
    pub title: String,
    pub module: ModuleIdentity,
    pub abi_profile: String,
    pub entity_stride: i64,
    pub client_stride: i64,
    pub inuse: i64,
    pub client: i64,
    pub parent: i64,
    pub target: i64,
    pub mover: Option<i64>,
    pub hook: i64,
    pub health: i64,
    pub takedamage: i64,
    pub event_time: i64,
    pub free_after_event: i64,
    pub globals_time: i64,
    pub globals_frame: i64,
    pub globals_movement: i64,
    pub globals_forward: i64,
    pub globals_ground_plane: i64,
    pub allocate: i64,
    pub free: i64,
    pub fire: i64,
    pub release: i64,
    pub force_release: i64,
    pub missile: i64,
    pub follow: Option<i64>,
    pub think: i64,
    pub pull: i64,
    pub move_mover_hooks: Option<i64>,
    pub damage: i64,
    pub same_team: i64,
    pub player_move: i64,
    pub fire_arguments: Vec<i64>,
    pub movement_byte_length: i64,
    pub movement_words: Vec<(i64, i64)>,
    pub initial_cvars: Vec<(String, String)>,
    pub event_lifetime_milliseconds: i64,
    pub grapple_damage_method: i64,
    pub projectile_model: String,
    pub view_model: String,
    pub weapon_index: i64,
    pub view_anchor_path: String,
    pub view_anchor_tag: String,
    pub view_anchor_offset: (f64, f64, f64),
    pub fov_above: i64,
    pub fov_scale: f64,
    pub view_attachments: Vec<(String, String)>,
    pub cable: GraphCable,
    pub fire_sound: Option<String>,
    pub attach_sound: Option<String>,
    pub release_sound: Option<String>,
    pub pull_sound: Option<String>,
    pub hang_sound: Option<String>,
}

/// The cable presentation: a shader or a model flight set.
#[derive(Clone, Debug, PartialEq)]
pub enum GraphCable {
    Shader { path: String, width: i64 },
    Model {
        flight: String,
        pull: String,
        hold: String,
        segment_length: i64,
    },
}

/// Read a QVM grapple definition.
pub fn read_qvm_grapple_definition(
    reader: &SaveReader<'_>,
) -> Result<QvmGrappleDefinition, SaveFormatError> {
    let fields = reader.field("fields")?;
    let globals = reader.field("globals")?;
    let callbacks = reader.field("callbacks")?;
    let movement = reader.field("movement")?;
    let cvars = reader.field("initialCvars")?;
    let cvar_value = match cvars.raw() {
        Some(Value::Object(map)) => map.clone(),
        _ => return cvars.fail("Expected source settings"),
    };
    let presentation = reader.field("presentation")?;
    let cable = presentation.field("cable")?;
    let cable_kind = cable.field("kind")?.choice(&["shader", "model"])?;
    let anchor = presentation.field("viewAnchor")?;
    let mut initial_cvars: Vec<(String, String)> = Vec::new();
    for name in cvar_value.keys() {
        initial_cvars.push((name.clone(), cvars.field(name)?.string()?));
    }
    Ok(QvmGrappleDefinition {
        id: reader.field("id")?.string()?,
        title: reader.field("title")?.string()?,
        module: read_module(&reader.field("module")?)?,
        abi_profile: reader
            .field("abiProfile")?
            .choice(&["q3-modern", "q3-1.16n-base"])?,
        entity_stride: reader.field("entityStride")?.integer(1)?,
        client_stride: reader.field("clientStride")?.integer(1)?,
        inuse: fields.field("inuse")?.integer(0)?,
        client: fields.field("client")?.integer(0)?,
        parent: fields.field("parent")?.integer(0)?,
        target: fields.field("target")?.integer(0)?,
        mover: fields
            .field("mover")?
            .nullable(|v| v.integer(0))?,
        hook: fields.field("hook")?.integer(0)?,
        health: fields.field("health")?.integer(0)?,
        takedamage: fields.field("takedamage")?.integer(0)?,
        event_time: fields.field("eventTime")?.integer(0)?,
        free_after_event: fields.field("freeAfterEvent")?.integer(0)?,
        globals_time: globals.field("time")?.integer(0)?,
        globals_frame: globals.field("frame")?.integer(0)?,
        globals_movement: globals.field("movement")?.integer(0)?,
        globals_forward: globals.field("forward")?.integer(0)?,
        globals_ground_plane: globals.field("groundPlane")?.integer(0)?,
        allocate: callbacks.field("allocate")?.integer(1)?,
        free: callbacks.field("free")?.integer(1)?,
        fire: callbacks.field("fire")?.integer(1)?,
        release: callbacks.field("release")?.integer(1)?,
        force_release: callbacks.field("forceRelease")?.integer(1)?,
        missile: callbacks.field("missile")?.integer(1)?,
        follow: callbacks
            .field("follow")?
            .nullable(|v| v.integer(1))?,
        think: callbacks.field("think")?.integer(1)?,
        pull: callbacks.field("pull")?.integer(1)?,
        move_mover_hooks: callbacks
            .field("moveMoverHooks")?
            .nullable(|v| v.integer(1))?,
        damage: callbacks.field("damage")?.integer(1)?,
        same_team: callbacks.field("sameTeam")?.integer(1)?,
        player_move: callbacks.field("playerMove")?.integer(1)?,
        fire_arguments: reader
            .field("fireArguments")?
            .list(|value| value.integer(i64::MIN))?,
        movement_byte_length: movement.field("byteLength")?.integer(4)?,
        movement_words: movement.field("words")?.list(|entry| {
            Ok((
                entry.field("offset")?.integer(4)?,
                entry.field("value")?.integer(i64::MIN)?,
            ))
        })?,
        initial_cvars,
        event_lifetime_milliseconds: reader
            .field("eventLifetimeMilliseconds")?
            .integer(1)?,
        grapple_damage_method: reader.field("grappleDamageMethod")?.integer(0)?,
        projectile_model: presentation.field("projectileModel")?.string()?,
        view_model: presentation.field("viewModel")?.string()?,
        weapon_index: presentation.field("weaponIndex")?.integer(1)?,
        view_anchor_path: anchor.field("path")?.string()?,
        view_anchor_tag: anchor.field("tag")?.string()?,
        view_anchor_offset: read_vector(&anchor.field("offset")?)?,
        fov_above: anchor.field("fovOffset")?.field("above")?.integer(1)?,
        fov_scale: anchor
            .field("fovOffset")?
            .field("scale")?
            .finite()?,
        view_attachments: presentation
            .field("viewAttachments")?
            .list(|entry| {
                Ok((
                    entry.field("path")?.string()?,
                    entry.field("tag")?.string()?,
                ))
            })?,
        cable: if cable_kind == "shader" {
            GraphCable::Shader {
                path: cable.field("path")?.string()?,
                width: cable.field("width")?.integer(1)?,
            }
        } else {
            GraphCable::Model {
                flight: cable.field("flight")?.string()?,
                pull: cable.field("pull")?.string()?,
                hold: cable.field("hold")?.string()?,
                segment_length: cable.field("segmentLength")?.integer(1)?,
            }
        },
        fire_sound: presentation
            .field("fireSound")?
            .nullable(|v| v.string())?,
        attach_sound: presentation
            .field("attachSound")?
            .nullable(|v| v.string())?,
        release_sound: presentation
            .field("releaseSound")?
            .nullable(|v| v.string())?,
        pull_sound: presentation
            .field("pullSound")?
            .nullable(|v| v.string())?,
        hang_sound: presentation
            .field("hangSound")?
            .nullable(|v| v.string())?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn definition(cable_kind: &str) -> Value {
        let mut cable = json!({"kind": cable_kind});
        if cable_kind == "shader" {
            cable["path"] = json!("armpit/grapple.shader");
            cable["width"] = json!(2);
        } else {
            cable["flight"] = json!("models/hook_flight.md3");
            cable["pull"] = json!("models/hook_pull.md3");
            cable["hold"] = json!("models/hook_hold.md3");
            cable["segmentLength"] = json!(8);
        }
        json!({
            "id": "armpit:grapple",
            "title": "Armpit's Grapple",
            "module": {
                "id": "q3:server",
                "artifactPath": "quests3/armpit.qvm",
                "digest": format!("sha256:{}", "b".repeat(64)),
                "revision": "2",
            },
            "abiProfile": "q3-modern",
            "entityStride": 1,
            "clientStride": 1,
            "fields": {
                "inuse": 0, "client": 1, "parent": 2, "target": 3, "mover": null,
                "hook": 4, "health": 5, "takedamage": 6, "eventTime": 7, "freeAfterEvent": 8,
            },
            "globals": {"time": 0, "frame": 1, "movement": 2, "forward": 3, "groundPlane": 4},
            "callbacks": {
                "allocate": 1, "free": 2, "fire": 3, "release": 4, "forceRelease": 5,
                "missile": 6, "follow": null, "think": 7, "pull": 8, "moveMoverHooks": null,
                "damage": 9, "sameTeam": 10, "playerMove": 11,
            },
            "fireArguments": [],
            "movement": {"byteLength": 4, "words": [{"offset": 4, "value": 5}]},
            "initialCvars": {"g_allow_teamgrapple": "1"},
            "eventLifetimeMilliseconds": 2000,
            "grappleDamageMethod": 0,
            "presentation": {
                "projectileModel": "models/hook.md3",
                "viewModel": "models/view.md3",
                "weaponIndex": 1,
                "viewAnchor": {
                    "path": "models/view.md3",
                    "tag": "weapon",
                    "offset": {"x": 0.0, "y": 0.0, "z": 0.0},
                    "fovOffset": {"above": 1, "scale": 1.5},
                },
                "viewAttachments": [],
                "cable": cable,
                "fireSound": null,
                "attachSound": null,
                "releaseSound": null,
                "pullSound": null,
                "hangSound": null,
            },
        })
    }

    #[test]
    fn reads_shader_and_model() {
        let shader = read_qvm_grapple_definition(&SaveReader::with_path(
            &definition("shader"),
            "grapple",
        ))
        .unwrap();
        assert_eq!(shader.abi_profile, "q3-modern");
        assert_eq!(
            shader.cable,
            GraphCable::Shader {
                path: "armpit/grapple.shader".to_string(),
                width: 2
            }
        );
        assert_eq!(shader.initial_cvars, vec![("g_allow_teamgrapple".to_string(), "1".to_string())]);
        assert_eq!(shader.movement_words, vec![(4, 5)]);
        assert_eq!(shader.mover, None);
        let model = read_qvm_grapple_definition(&SaveReader::with_path(
            &definition("model"),
            "grapple",
        ))
        .unwrap();
        match model.cable {
            GraphCable::Model {
                flight,
                segment_length,
                ..
            } => {
                assert_eq!(flight, "models/hook_flight.md3");
                assert_eq!(segment_length, 8);
            }
            _ => panic!("expected model cable"),
        }
    }

    #[test]
    fn rejects_bad_input() {
        let mut bad = definition("shader");
        bad["initialCvars"] = json!("not-a-map");
        assert!(read_qvm_grapple_definition(&SaveReader::with_path(&bad, "grapple")).is_err());
        let mut bad_stride = definition("shader");
        bad_stride["entityStride"] = json!(0);
        assert!(read_qvm_grapple_definition(&SaveReader::with_path(&bad_stride, "grapple")).is_err());
    }
}
