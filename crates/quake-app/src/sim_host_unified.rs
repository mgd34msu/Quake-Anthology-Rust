// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified simulation host layer.
//! NEEDS-LIB-REGISTRATION: pub mod sim_host_unified; in crates/quake-app/src/lib.rs
//!
//! Ports the live registration/host/dispatch layer for the unified
//! network simulation hosts that had no Rust counterpart under
//! `src/app/bootstrap/network/`:
//! - `unified-frame-values.ts` (wire actors, views, UI, models)
//! - `unified-native-components.ts` (`projectNativeComponents`)
//! - `unified-components.ts` (component updates/frames codec)
//! - `unified-prediction.ts` (movement prediction projection codec)
//! - `unified-event-codec.ts` (simulation + presentation events)
//! - `unified-content.ts` (composition create/read/encode/decode,
//!   mount-plan resolve/open over `quake-content` mounts)
//!
//! `quake-persistence` already owns the field-level readers
//! (`unified_frame_values`, `unified_components`), `quake-world`
//! owns the unified event payload codecs (`unified_events`), and
//! `quake-guest` owns the QVM player/entity state records. This
//! module owns the app-level layer: actor identity wiring, the
//! native component projection diff, component frame/update
//! writers and validation, the prediction projection codec, and
//! the event envelope with its non-finite drop accounting.
//! It also owns the `unified-frame-codec.ts` wire layer: the full
//! `encodeUnifiedFrame` / `readUnifiedFrame` envelope (schema
//! `qts-unified-frame`, version 10, DEFLATE over checkpoint value)
//! with scene/entity/light/particle/style, model, character,
//! world-text and player legs, and the `unified-content.ts` layer:
//! the unified composition create/read/encode/decode plus the
//! mount-plan resolve/open over `quake-content` mounts.

use serde_json::{json, Value};

use quake_contracts::identity::{ActorId, IdentityOwner};
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::mods::{same_mod_identity, ModIdentity};
use quake_contracts::movement::{
    ActorAnimationState, AnimationState, ArsenalState, MovementProfile, MovementProfileFields,
    MovementState, Q1MovementEdition, Q1MovementParameters, Q1MovementProfile, Q2MovementProfile,
    Q2RereleaseMovementProfile, Q3MovementProfile, Q3Product, QwMovementProfile, WeaponState,
};
use quake_contracts::numeric::{ArithmeticProfile, FloatToIntProfile, NumericProfile};
use quake_contracts::presentation::PresentationOwner;
use quake_contracts::scene_trace::TraceHit;
use quake_contracts::time::{ClockProfile, SourceTime};

use quake_persistence::save_image::SavedActorId;
use quake_persistence::save_value::{
    decode_checkpoint_value, encode_checkpoint_value, SaveFormatError, SaveReader,
};
use quake_persistence::unified_components::{
    read_component_update, read_native_camera_view, read_native_frames, read_native_states,
    UnifiedComponentUpdate, UnifiedNativeFrame, UnifiedNativeState,
};

// ---------------------------------------------------------------------------
// unified-frame-values.ts
// ---------------------------------------------------------------------------

/// `wireActor`: live actor → `{slot, generation}` wire form.
pub fn wire_actor(actor: &ActorId) -> Value {
    json!({ "slot": actor.slot(), "generation": actor.generation() })
}

/// `actor`: `{slot, generation}` wire form → live actor via the
/// unified identity decoder (`UnifiedIdentityDecoder`).
pub fn read_actor(
    reader: &SaveReader<'_>,
    owner: &IdentityOwner,
) -> Result<ActorId, SaveFormatError> {
    Ok(owner.actor(
        reader.field("slot")?.integer(0)? as u32,
        reader.field("generation")?.integer(0)? as u32,
    ))
}

/// `savedActorId` ↔ live actor adapters for the persistence
/// kernels, which return saved ids.
pub fn live_actor_to_saved(actor: &ActorId) -> SavedActorId {
    SavedActorId {
        slot: actor.slot() as i64,
        generation: actor.generation() as i64,
    }
}

/// Saved id → live actor under the unified identity owner.
pub fn saved_actor_to_live(saved: &SavedActorId, owner: &IdentityOwner) -> ActorId {
    owner.actor(saved.slot as u32, saved.generation as u32)
}

/// `nonNegative`: finite and `>= 0`.
pub fn check_non_negative(value: f64) -> Result<f64, String> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err("expected a non-negative number".to_string())
    }
}

/// `positive`: finite and `> 0`.
pub fn check_positive(value: f64) -> Result<f64, String> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err("expected a positive number".to_string())
    }
}

/// `finiteVectors`: every component finite.
pub fn check_finite_vectors(vectors: &[Vec3]) -> Result<(), String> {
    for vector in vectors {
        if !vector.x.is_finite() || !vector.y.is_finite() || !vector.z.is_finite() {
            return Err("nonfinite source player vector".to_string());
        }
    }
    Ok(())
}

/// `vector` from a `{x, y, z}` value.
pub fn read_vector_value(value: &Value) -> Result<Vec3, String> {
    let reader = SaveReader::new(value);
    Ok(Vec3 {
        x: reader
            .field("x")
            .map_err(|e| e.to_string())?
            .finite()
            .map_err(|e| e.to_string())? as f32,
        y: reader
            .field("y")
            .map_err(|e| e.to_string())?
            .finite()
            .map_err(|e| e.to_string())? as f32,
        z: reader
            .field("z")
            .map_err(|e| e.to_string())?
            .finite()
            .map_err(|e| e.to_string())? as f32,
    })
}

fn save_vector_value(vector: &Vec3) -> Value {
    json!({ "x": vector.x, "y": vector.y, "z": vector.z })
}

/// `readNativeCameraView` gate: classic-eddition cameras cannot
/// publish rerelease damage blend (persistence owns the field
/// readers; this host asserts the gate).
pub fn check_native_camera_view(
    view: &quake_persistence::unified_components::NativeCameraView,
) -> Result<(), String> {
    if view.edition == "classic" && view.view.damage_blend.is_some() {
        return Err("Classic camera cannot publish rerelease damage blend".to_string());
    }
    Ok(())
}

/// `readPlayerView` delegation.
pub fn read_player_view_host(
    reader: &SaveReader<'_>,
) -> Result<quake_persistence::unified_frame_values::PlayerView, SaveFormatError> {
    quake_persistence::unified_frame_values::read_player_view(reader)
}

/// `readPlayerUi` delegation.
pub fn read_player_ui_host(
    reader: &SaveReader<'_>,
) -> Result<quake_persistence::unified_frame_values::PlayerUi, SaveFormatError> {
    quake_persistence::unified_frame_values::read_player_ui(reader)
}

/// `readModel` delegation.
pub fn read_model_host(
    reader: &SaveReader<'_>,
) -> Result<quake_persistence::unified_frame_values::SimulationPresentation, SaveFormatError> {
    quake_persistence::unified_frame_values::read_model(reader)
}

/// `readNativeCameraView` delegation (view + edition + movement
/// origin + render flags; full native camera fields live with
/// the persistence reader).
pub fn read_native_camera_view_host(
    reader: &SaveReader<'_>,
) -> Result<quake_persistence::unified_components::NativeCameraView, SaveFormatError> {
    let view = read_native_camera_view(reader)?;
    check_native_camera_view(&view).map_err(|message| SaveFormatError {
        path: "native-camera-view".to_string(),
        message,
    })?;
    Ok(view)
}

/// `readComponentOwner` delegation.
pub fn read_component_owner_host(
    reader: &SaveReader<'_>,
) -> Result<quake_persistence::unified_frame_values::PresentationOwner, SaveFormatError> {
    quake_persistence::unified_frame_values::read_component_owner(reader)
}

// ---------------------------------------------------------------------------
// unified-native-components.ts: projectNativeComponents
// ---------------------------------------------------------------------------

/// Same presentation owner (`samePresentationOwner`).
pub fn same_presentation_owner(left: &PresentationOwner, right: &PresentationOwner) -> bool {
    left.provider == right.provider && left.generation == right.generation
}

/// Native HUD publication (TS `frame.hud`): config/layout state
/// plus the per-frame stats window.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeHudPublication {
    pub mode: String,
    pub protocol_kind: String,
    pub protocol_version: i64,
    pub configstrings: Vec<(i64, String)>,
    pub layout: String,
    pub inventory: Vec<i64>,
    pub player_number: i64,
    pub stats: Vec<i64>,
    pub server_frame: i64,
    pub time_milliseconds: f64,
    pub frame_time_milliseconds: Option<f64>,
}

/// One native component publication (`UnifiedNativePublication`).
/// The presentation `view` is transport state owned by the
/// rendering host; it passes through untouched.
#[derive(Clone, Debug, PartialEq)]
pub struct NativePublication {
    pub owner: PresentationOwner,
    pub identity: ModIdentity,
    pub generation: i64,
    pub viewer: ActorId,
    pub hud: Option<NativeHudPublication>,
    pub view: Value,
}

/// Projected native state (`UnifiedNativeState` writer half:
/// configstrings collapse to null when unchanged).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeStateProjection {
    pub owner: PresentationOwner,
    pub identity: ModIdentity,
    pub generation: i64,
    pub hud: Option<Value>,
}

/// Projected native frame (`UnifiedNativeFrame` writer half).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeFrameProjection {
    pub owner: PresentationOwner,
    pub generation: i64,
    pub viewer: ActorId,
    pub hud: Option<Value>,
    pub view: Value,
}

/// `projectNativeComponents` output.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeProjection {
    pub changed: bool,
    pub states: Vec<NativeStateProjection>,
    pub frames: Vec<NativeFrameProjection>,
}

fn same_numbers(left: &[i64], right: &[i64]) -> bool {
    left == right
}

fn same_config_entries(left: &[(i64, String)], right: &[(i64, String)]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    for (key, value) in left {
        let found = right.iter().find(|(other_key, _)| other_key == key);
        match found {
            Some((_, other_value)) if other_value == value => {}
            _ => return false,
        }
    }
    true
}

/// `projectNativeComponents` in `unified-native-components.ts`.
pub fn project_native_components(
    previous: &[NativePublication],
    sources: &[NativePublication],
) -> Result<NativeProjection, String> {
    let mut changed = sources.len() != previous.len();
    let mut states = Vec::new();
    let mut frames = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        let old = previous
            .iter()
            .find(|candidate| candidate.owner.provider == source.owner.provider);
        let same = old.is_some_and(|old| {
            same_presentation_owner(&source.owner, &old.owner)
                && source.generation == old.generation
        });
        let old = old.filter(|_| same);
        if let Some(old) = old {
            if !same_mod_identity(&source.identity, &old.identity)
                || !source.viewer.equals(&old.viewer)
            {
                return Err("Native component activation changed identity or recipient".to_string());
            }
        }
        let hud = &source.hud;
        let old_hud = old.and_then(|old| old.hud.as_ref());
        let same_config = hud.as_ref().is_some_and(|hud| {
            old_hud.is_some_and(|old_hud| {
                same_config_entries(&hud.configstrings, &old_hud.configstrings)
            })
        });
        let same_hud = match (hud, old_hud) {
            (None, None) => true,
            (Some(hud), Some(old_hud)) => {
                same_config
                    && hud.mode == old_hud.mode
                    && hud.protocol_kind == old_hud.protocol_kind
                    && hud.layout == old_hud.layout
                    && hud.player_number == old_hud.player_number
                    && same_numbers(&hud.inventory, &old_hud.inventory)
            }
            _ => false,
        };
        let owner_changed = previous
            .get(index)
            .map(|slot| !same_presentation_owner(&slot.owner, &source.owner))
            .unwrap_or(true);
        changed |= !same || !same_hud || owner_changed;
        states.push(NativeStateProjection {
            owner: source.owner.clone(),
            identity: source.identity.clone(),
            generation: source.generation,
            hud: hud.as_ref().map(|hud| {
                let configstrings = if same_config {
                    Value::Null
                } else {
                    Value::Array(
                        hud.configstrings
                            .iter()
                            .map(|(index, value)| json!({ "index": index, "value": value }))
                            .collect(),
                    )
                };
                json!({
                    "mode": hud.mode,
                    "frame": {
                        "protocol": { "kind": hud.protocol_kind, "version": hud.protocol_version },
                        "configstrings": configstrings,
                        "layout": hud.layout,
                        "inventory": hud.inventory,
                        "playerNumber": hud.player_number,
                    },
                })
            }),
        });
        frames.push(NativeFrameProjection {
            owner: source.owner.clone(),
            generation: source.generation,
            viewer: source.viewer.clone(),
            hud: hud.as_ref().map(|hud| {
                let mut frame = json!({
                    "stats": hud.stats,
                    "serverFrame": hud.server_frame,
                    "timeMilliseconds": hud.time_milliseconds,
                });
                if let Some(frame_time) = hud.frame_time_milliseconds {
                    frame["frameTimeMilliseconds"] = json!(frame_time);
                }
                frame
            }),
            view: source.view.clone(),
        });
    }
    Ok(NativeProjection {
        changed,
        states,
        frames,
    })
}

/// `writeNativeStates` delegation shape: configstrings as
/// `{index, value}` rows (persistence owns the reader).
pub fn write_native_states_value(states: &[UnifiedNativeState]) -> Value {
    let rows: Vec<Value> = states
        .iter()
        .map(|state| {
            let hud = match &state.hud {
                None => Value::Null,
                Some(hud) => {
                    let configstrings = match &hud.configstrings {
                        None => Value::Null,
                        Some(entries) => Value::Array(
                            entries
                                .iter()
                                .map(|(index, value)| json!({ "index": index, "value": value }))
                                .collect(),
                        ),
                    };
                    json!({
                        "mode": hud.mode,
                        "frame": {
                            "protocol": hud.protocol,
                            "configstrings": configstrings,
                            "layout": hud.layout,
                            "inventory": hud.inventory,
                            "playerNumber": hud.player_number,
                        },
                    })
                }
            };
            json!({
                "owner": { "provider": state.owner.provider, "generation": state.owner.generation },
                "identity": write_mod_identity_value(&state.identity),
                "generation": state.generation,
                "hud": hud,
            })
        })
        .collect();
    Value::Array(rows)
}

/// `writeNativeFrames` shape: viewer wire ids.
pub fn write_native_frames_value(frames: &[UnifiedNativeFrame]) -> Value {
    let rows: Vec<Value> = frames
        .iter()
        .map(|frame| {
            json!({
                "owner": { "provider": frame.owner.provider, "generation": frame.owner.generation },
                "generation": frame.generation,
                "viewer": { "slot": frame.viewer.slot, "generation": frame.viewer.generation },
                "view": Value::Null,
                "hud": frame.hud.as_ref().map(|hud| {
                    let mut row = json!({
                        "stats": hud.stats,
                        "serverFrame": hud.server_frame,
                        "timeMilliseconds": hud.time_milliseconds,
                    });
                    if let Some(frame_time) = hud.frame_time_milliseconds {
                        row["frameTimeMilliseconds"] = json!(frame_time);
                    }
                    row
                }),
            })
        })
        .collect();
    Value::Array(rows)
}

/// `readNativeStates` read delegation.
pub fn read_native_states_host(
    reader: &SaveReader<'_>,
) -> Result<Vec<UnifiedNativeState>, SaveFormatError> {
    read_native_states(reader)
}

/// `readNativeFrames` read delegation.
pub fn read_native_frames_host(
    reader: &SaveReader<'_>,
) -> Result<Vec<UnifiedNativeFrame>, SaveFormatError> {
    read_native_frames(reader)
}

// ---------------------------------------------------------------------------
// unified-components.ts: validation + update writer
// ---------------------------------------------------------------------------

/// Component owner-set validation (owners ≤ 256, unique provider).
pub fn validate_owner_set(providers: &[String]) -> Result<(), String> {
    if providers.len() > 256 {
        return Err("invalid component owner set".to_string());
    }
    let mut seen: Vec<&String> = Vec::new();
    for provider in providers {
        if seen.contains(&provider) {
            return Err("invalid component owner set".to_string());
        }
        seen.push(provider);
    }
    Ok(())
}

/// Original `gameState_t` validation: 1024 offsets, non-empty
/// string data starting at zero, every non-zero offset
/// NUL-terminated within `data_count`.
pub fn validate_component_state(
    string_offsets: &[i64],
    string_data: &[u8],
    data_count: i64,
) -> Result<(), String> {
    if string_offsets.len() != 1024
        || string_data.is_empty()
        || string_data[0] != 0
        || data_count < 0
        || (data_count as usize) > 16_000
        || string_data.len() > 16_000
    {
        return Err("invalid original gameState_t".to_string());
    }
    let count = data_count as usize;
    // One backward pass finds each position's next NUL.
    let mut next_nul = vec![-1i64; string_data.len() + 1];
    for index in (0..string_data.len()).rev() {
        next_nul[index] = if string_data[index] == 0 {
            index as i64
        } else {
            next_nul[index + 1]
        };
    }
    for offset in string_offsets {
        if *offset == 0 {
            continue;
        }
        if *offset < 0 || (*offset as usize) >= string_data.len() {
            return Err("unterminated original configstring".to_string());
        }
        let next = next_nul[*offset as usize];
        if next < 0 || (next as usize) >= count {
            return Err("unterminated original configstring".to_string());
        }
    }
    Ok(())
}

/// Reliable command-window validation: ≤ 64 commands, ≤ 128 args
/// each, ≤ 8192 chars without NULs, sequences contiguous.
pub fn validate_component_commands(commands: &[(i64, Vec<String>)]) -> Result<(), String> {
    if commands.len() > 64 {
        return Err("invalid original reliable command window".to_string());
    }
    for (index, (sequence, arguments)) in commands.iter().enumerate() {
        if arguments.len() > 128 {
            return Err("invalid original reliable command window".to_string());
        }
        for argument in arguments {
            if argument.len() > 8192 || argument.contains('\0') {
                return Err("invalid component command argument".to_string());
            }
        }
        if index > 0 && *sequence != commands[index - 1].0 + 1 {
            return Err("invalid original reliable command window".to_string());
        }
    }
    Ok(())
}

fn write_owner_value(owner: &PresentationOwner) -> Value {
    json!({ "provider": owner.provider, "generation": owner.generation })
}

fn write_mod_identity_value(identity: &ModIdentity) -> Value {
    json!({
        "selection": { "product": identity.selection.product, "id": identity.selection.id },
        "source": { "provider": identity.source_provider, "content": identity.source_content },
        "declarationDigest": identity.declaration_digest,
        "modules": identity.modules.iter().map(|module| json!({
            "id": module.id,
            "artifactPath": module.artifact_path,
            "digest": module.digest,
            "revision": module.revision,
        })).collect::<Vec<_>>(),
        "providers": identity.providers.iter().map(|row| json!({
            "provider": row.provider,
            "schema": row.schema,
            "version": row.version,
        })).collect::<Vec<_>>(),
    })
}

/// `writeComponentUpdate` in `unified-components.ts`.
pub fn write_component_update_value(update: &UnifiedComponentUpdate) -> Value {
    let sources: Vec<Value> = update
        .sources
        .iter()
        .map(|source| {
            let game_state = match &source.game_state {
                None => Value::Null,
                Some(state) => json!({
                    "stringOffsets": state.string_offsets.to_vec(),
                    "stringData": state.string_data,
                    "dataCount": state.data_count,
                }),
            };
            json!({
                "owner": json!({ "provider": source.owner.provider, "generation": source.owner.generation }),
                "identity": write_mod_identity_value(&source.identity),
                "generation": source.generation,
                "abi": source.abi,
                "runtime": source.runtime,
                "gameStateRevision": source.game_state_revision,
                "gameState": game_state,
                "commandBase": source.command_base,
                "commands": source.commands.iter().map(|command| json!({
                    "sequence": command.sequence,
                    "arguments": command.arguments,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({
        "revision": update.revision,
        "sources": sources,
        "native": write_native_states_value(&update.native),
    })
}

/// `readComponentUpdate` read delegation (persistence owns the
/// field readers and owner checks).
pub fn read_component_update_host(
    reader: &SaveReader<'_>,
) -> Result<UnifiedComponentUpdate, SaveFormatError> {
    read_component_update(reader)
}

#[cfg(test)]
mod wire_tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::mods::{ModSelection, ProviderCheckpointRow};

    fn test_identity() -> ModIdentity {
        ModIdentity {
            selection: ModSelection {
                product: "q2".to_string(),
                id: "base".to_string(),
            },
            source_provider: "q2:base".to_string(),
            source_content: "q2:base".to_string(),
            declaration_digest: "digest".to_string(),
            modules: Vec::new(),
            providers: vec![ProviderCheckpointRow {
                provider: "q2:base".to_string(),
                schema: "q2:game".to_string(),
                version: 1,
            }],
        }
    }

    #[test]
    fn actor_and_vector_gates() {
        let owner = create_identity_owner("wire");
        let actor = owner.actor(3, 1);
        let wire = wire_actor(&actor);
        let read = read_actor(&SaveReader::new(&wire), &owner).unwrap();
        assert!(actor.equals(&read));
        assert_eq!(check_non_negative(0.0).unwrap(), 0.0);
        assert!(check_non_negative(-0.5).is_err());
        assert!(check_positive(0.0).is_err());
        let mut bad = Vec3 {
            x: f32::INFINITY,
            y: 0.0,
            z: 0.0,
        };
        bad.y = 1.0;
        assert!(check_finite_vectors(&[bad]).is_err());
    }

    #[test]
    fn owner_set_and_state_validation() {
        assert!(validate_owner_set(&["q1:a".to_string(), "q2:b".to_string()]).is_ok());
        assert!(validate_owner_set(&["q1:a".to_string(), "q1:a".to_string()]).is_err());
        let mut offsets = vec![0i64; 1024];
        offsets[1] = 1;
        let mut data = vec![0u8; 16];
        data[1] = b'a';
        data[2] = 0;
        assert!(validate_component_state(&offsets, &data, 16).is_ok());
        assert!(validate_component_state(&offsets[..100], &data, 16).is_err());
        // Offset escaping data_count fails; within count but with large count it is valid (a\0 at 4 <16)
        let mut offsets = vec![0i64; 1024];
        offsets[1] = 3;
        let mut data = vec![0u8; 16];
        data[3] = b'a';
        assert!(validate_component_state(&offsets, &data, 4).is_err());
        assert!(validate_component_state(&offsets, &data, 16).is_ok());
        // Commands: contiguous sequences required.
        let commands = vec![(5i64, vec!["a".to_string()]), (6i64, vec!["b".to_string()])];
        assert!(validate_component_commands(&commands).is_ok());
        let gap = vec![(5i64, Vec::new()), (7i64, Vec::new())];
        assert!(validate_component_commands(&gap).is_err());
    }

    #[test]
    fn native_projection_diff() {
        let owner = create_identity_owner("native");
        let identity = test_identity();
        let base = NativePublication {
            owner: PresentationOwner {
                provider: "q2:native".to_string(),
                generation: 1,
            },
            identity: identity.clone(),
            generation: 7,
            viewer: owner.actor(2, 1),
            hud: Some(NativeHudPublication {
                mode: "replace-status".to_string(),
                protocol_kind: "q2-classic".to_string(),
                protocol_version: 34,
                configstrings: vec![(1, "one".to_string())],
                layout: "layout".to_string(),
                inventory: vec![0],
                player_number: 0,
                stats: vec![0; 32],
                server_frame: 1,
                time_milliseconds: 0.0,
                frame_time_milliseconds: None,
            }),
            view: Value::Null,
        };
        let first = project_native_components(&[], &[base.clone()]).unwrap();
        assert!(first.changed);
        let second = project_native_components(&[base.clone()], &[base.clone()]).unwrap();
        assert!(!second.changed);
        let mut drifted = base.clone();
        drifted.hud.as_mut().unwrap().configstrings = vec![(1, "two".to_string())];
        let third = project_native_components(&[base], &[drifted]).unwrap();
        assert!(third.changed);
    }
}

// ---------------------------------------------------------------------------
// unified-components.ts: frames (QVM record encode + validation)
// ---------------------------------------------------------------------------

/// Component frame binding (`{actor, slot, owned}`).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentBinding {
    pub actor: ActorId,
    pub slot: i64,
    pub owned: bool,
}

/// Component frame snapshot host half
/// (`UnifiedComponentFrame.snapshot` + optional scene snapshot).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentFrameSnapshot {
    pub server_time: i64,
    pub player_state: quake_guest::qvm_player_record::QvmPlayerState,
    /// Scene entities (`scene.snapshot.entities`), or `None` when
    /// the frame carries no scene.
    pub entities: Option<Vec<quake_guest::qvm_entity_record::QvmEntityState>>,
    pub scene_revision: Option<i64>,
    pub scene_flags: Option<i64>,
    pub scene_area_mask: Option<[u8; 32]>,
    pub scene_server_command_sequence: Option<i64>,
}

/// Component frame host half (`UnifiedComponentFrame`).
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentFrame {
    pub owner: PresentationOwner,
    pub generation: i64,
    pub abi: quake_contracts::execution::QvmAbiProfile,
    pub viewer: ActorId,
    pub client_number: i64,
    pub game_state_revision: i64,
    pub snapshot: ComponentFrameSnapshot,
    pub weapon_presented: bool,
    pub bindings: Vec<ComponentBinding>,
}

fn guest_abi(
    abi: quake_contracts::execution::QvmAbiProfile,
) -> quake_guest::qvm_user_command::QvmAbiProfile {
    match abi {
        quake_contracts::execution::QvmAbiProfile::Modern => {
            quake_guest::qvm_user_command::QvmAbiProfile::Modern
        }
        quake_contracts::execution::QvmAbiProfile::Base116n => {
            quake_guest::qvm_user_command::QvmAbiProfile::LegacyBase
        }
    }
}

/// Encode a QVM player state record (`qvmPlayerStateBytes` +
/// `writeSourceQvmPlayerState` over the `quake-guest` kernel).
pub fn encode_qvm_player_record(
    abi: quake_contracts::execution::QvmAbiProfile,
    state: &quake_guest::qvm_player_record::QvmPlayerState,
) -> Result<Vec<u8>, String> {
    let guest = guest_abi(abi);
    let size = quake_guest::qvm_player_record::qvm_player_state_bytes(guest);
    let mut bytes = vec![0u8; size];
    quake_guest::qvm_player_record::write_source_qvm_player_state(&mut bytes, state, guest)?;
    Ok(bytes)
}

/// Encode one QVM entity state record.
pub fn encode_qvm_entity_record(
    abi: quake_contracts::execution::QvmAbiProfile,
    state: &quake_guest::qvm_entity_record::QvmEntityState,
) -> Result<Vec<u8>, String> {
    let guest = guest_abi(abi);
    let size = quake_guest::qvm_entity_record::qvm_entity_state_bytes(guest);
    let mut bytes = vec![0u8; size];
    quake_guest::qvm_entity_record::write_source_qvm_entity_state(&mut bytes, state, guest)?;
    Ok(bytes)
}

/// Binding-table validation: ≤ 1024 bindings, unique slots in
/// `0..=1023`.
pub fn validate_component_bindings(bindings: &[ComponentBinding]) -> Result<(), String> {
    if bindings.len() > 1024 {
        return Err("duplicate source actor slots".to_string());
    }
    let mut seen: Vec<i64> = Vec::new();
    for binding in bindings {
        if !(0..=1023).contains(&binding.slot) || seen.contains(&binding.slot) {
            return Err("duplicate source actor slots".to_string());
        }
        seen.push(binding.slot);
    }
    Ok(())
}

/// Scene entity-set validation: ≤ 256 entities, unique numbers.
pub fn validate_scene_entity_set(
    entities: &[quake_guest::qvm_entity_record::QvmEntityState],
) -> Result<(), String> {
    if entities.len() > 256 {
        return Err("invalid visible source entity set".to_string());
    }
    let mut seen: Vec<i32> = Vec::new();
    for entity in entities {
        if seen.contains(&entity.number) {
            return Err("invalid visible source entity set".to_string());
        }
        seen.push(entity.number);
    }
    Ok(())
}

/// `writeComponentFrames` in `unified-components.ts`: player-state
/// records are QVM-encoded, viewer/binding actors are wired, and
/// the owner set is validated.
pub fn write_component_frames_value(frames: &[ComponentFrame]) -> Result<Value, String> {
    let providers: Vec<String> = frames
        .iter()
        .map(|frame| frame.owner.provider.clone())
        .collect();
    validate_owner_set(&providers)?;
    let mut sources = Vec::new();
    for frame in frames {
        validate_component_bindings(&frame.bindings)?;
        if let Some(entities) = &frame.snapshot.entities {
            validate_scene_entity_set(entities)?;
        }
        let player_record = encode_qvm_player_record(frame.abi, &frame.snapshot.player_state)?;
        let abi_name = match frame.abi {
            quake_contracts::execution::QvmAbiProfile::Modern => "q3-modern",
            quake_contracts::execution::QvmAbiProfile::Base116n => "q3-1.16n-base",
        };
        let scene = match (&frame.snapshot.entities, frame.snapshot.scene_revision) {
            (Some(entities), Some(revision)) => {
                let mut encoded = Vec::new();
                for entity in entities {
                    match encode_qvm_entity_record(frame.abi, entity) {
                        Ok(bytes) => encoded
                            .push(Value::Array(bytes.iter().map(|byte| json!(byte)).collect())),
                        Err(message) => return Err(message),
                    }
                }
                json!({
                    "revision": revision,
                    "snapshot": {
                        "serverTime": frame.snapshot.server_time,
                        "flags": frame.snapshot.scene_flags.unwrap_or(0),
                        "areaMask": frame.snapshot.scene_area_mask.unwrap_or([0u8; 32]),
                        "playerState": player_record,
                        "entities": encoded,
                        "serverCommandSequence": frame.snapshot.scene_server_command_sequence.unwrap_or(0),
                    },
                })
            }
            _ => Value::Null,
        };
        sources.push(json!({
            "owner": write_owner_value(&frame.owner),
            "generation": frame.generation,
            "abi": abi_name,
            "viewer": wire_actor(&frame.viewer),
            "clientNumber": frame.client_number,
            "gameStateRevision": frame.game_state_revision,
            "snapshot": { "serverTime": frame.snapshot.server_time, "playerState": player_record },
            "weaponPresented": frame.weapon_presented,
            "bindings": frame.bindings.iter().map(|binding| json!({
                "actor": wire_actor(&binding.actor),
                "slot": binding.slot,
                "owned": binding.owned,
            })).collect::<Vec<_>>(),
            "scene": scene,
        }));
    }
    Ok(json!({ "revision": frames.len() as i64, "sources": sources }))
}

// ---------------------------------------------------------------------------
// unified-prediction.ts
// ---------------------------------------------------------------------------

/// Unified prediction codec byte limit (`32 * 1024 * 1024`).
pub const UNIFIED_PREDICTION_MAX_BYTES: usize = 32 * 1024 * 1024;

/// Unified prediction codec schema (`encodeCheckpointValue`).
pub const UNIFIED_PREDICTION_SCHEMA: &str = "qts-unified-prediction";

/// Movement clock/kind compatibility check from `decodeUnifiedPrediction`:
/// the movement state kind must match the profile kind.
pub fn check_prediction_kinds(
    state: &MovementState,
    profile: &MovementProfile,
) -> Result<(), String> {
    if state.kind() != profile.kind() {
        return Err("movement state differs from profile".to_string());
    }
    Ok(())
}

fn save_hit_value(hit: &TraceHit) -> Value {
    match hit {
        TraceHit::None => json!({ "kind": "none" }),
        TraceHit::World { model } => json!({ "kind": "world", "model": model }),
        TraceHit::Actor { actor } => json!({ "kind": "actor", "actor": wire_actor(actor) }),
    }
}

fn save_movement_value(state: &MovementState) -> Value {
    use quake_contracts::movement::{Q1MovementState, Q3MovementState, QwMovementState};
    use quake_contracts::protocol::{Q2MovementState, Q2RereleaseMovementState};
    match state {
        MovementState::Q1Netquake(Q1MovementState {
            origin,
            velocity,
            angles,
            old_origin,
            angular_velocity,
            view_angles,
            punch_angles,
            move_type,
            flags,
            ground,
            water_level,
            water_type,
            teleport_time_seconds,
            water_jump_direction,
            ideal_pitch,
            fix_angle,
            health,
        }) => json!({
            "kind": "q1-netquake", "origin": save_vector_value(origin),
            "velocity": save_vector_value(velocity), "angles": save_vector_value(angles),
            "oldOrigin": save_vector_value(old_origin),
            "angularVelocity": save_vector_value(angular_velocity),
            "viewAngles": save_vector_value(view_angles),
            "punchAngles": save_vector_value(punch_angles),
            "moveType": move_type, "flags": flags, "ground": save_hit_value(ground),
            "waterLevel": water_level, "waterType": water_type,
            "teleportTimeSeconds": teleport_time_seconds,
            "waterJumpDirection": save_vector_value(water_jump_direction),
            "idealPitch": ideal_pitch, "fixAngle": fix_angle, "health": health,
        }),
        MovementState::Q1Quakeworld(QwMovementState {
            origin,
            velocity,
            angles,
            old_buttons,
            water_jump_time_seconds,
            dead,
            spectator,
            ground,
        }) => json!({
            "kind": "q1-quakeworld", "origin": save_vector_value(origin),
            "velocity": save_vector_value(velocity), "angles": save_vector_value(angles),
            "oldButtons": old_buttons, "waterJumpTimeSeconds": water_jump_time_seconds,
            "dead": dead, "spectator": spectator, "ground": save_hit_value(ground),
        }),
        MovementState::Q2Classic(Q2MovementState {
            state_type,
            origin_eighths,
            velocity_eighths,
            flags,
            time_eight_milliseconds,
            gravity,
            delta_angle_shorts,
        }) => json!({
            "kind": "q2-classic", "type": state_type,
            "originEighths": origin_eighths, "velocityEighths": velocity_eighths,
            "flags": flags, "timeEightMilliseconds": time_eight_milliseconds,
            "gravity": gravity, "deltaAngleShorts": delta_angle_shorts,
        }),
        MovementState::Q2Rerelease(Q2RereleaseMovementState {
            state_type,
            origin,
            velocity,
            flags,
            time_milliseconds,
            gravity,
            delta_angles,
            view_height,
        }) => json!({
            "kind": "q2-rerelease", "type": state_type,
            "origin": save_vector_value(origin), "velocity": save_vector_value(velocity),
            "flags": flags, "timeMilliseconds": time_milliseconds, "gravity": gravity,
            "deltaAngles": save_vector_value(delta_angles), "viewHeight": view_height,
        }),
        MovementState::Q3(Q3MovementState {
            command_time_milliseconds,
            movement_type,
            bob_cycle,
            movement_flags,
            movement_time_milliseconds,
            origin,
            velocity,
            gravity,
            speed,
            delta_angle_words,
            movement_direction,
            grapple_point,
            flags,
            view_angles,
            view_height,
            ground,
            predictable_event_sequence,
            jump_pad,
            movement_frame,
            jump_pad_frame,
        }) => json!({
            "kind": "q3", "commandTimeMilliseconds": command_time_milliseconds,
            "movementType": movement_type, "bobCycle": bob_cycle,
            "movementFlags": movement_flags,
            "movementTimeMilliseconds": movement_time_milliseconds,
            "origin": save_vector_value(origin), "velocity": save_vector_value(velocity),
            "gravity": gravity, "speed": speed, "deltaAngleWords": delta_angle_words,
            "movementDirection": movement_direction,
            "grapplePoint": save_vector_value(grapple_point), "flags": flags,
            "viewAngles": save_vector_value(view_angles), "viewHeight": view_height,
            "ground": save_hit_value(ground),
            "predictableEventSequence": predictable_event_sequence,
            "jumpPad": jump_pad.as_ref().map(wire_actor),
            "movementFrame": movement_frame, "jumpPadFrame": jump_pad_frame,
        }),
    }
}

fn save_clock_value(clock: &ClockProfile) -> Value {
    match clock {
        ClockProfile::Q1Netquake {
            minimum_frame_seconds,
            maximum_frame_seconds,
            fixed_frame_seconds,
        } => json!({
            "kind": "q1-netquake",
            "minimumFrameSeconds": minimum_frame_seconds,
            "maximumFrameSeconds": maximum_frame_seconds,
            "fixedFrameSeconds": fixed_frame_seconds,
        }),
        ClockProfile::Q1Quakeworld {
            maximum_command_milliseconds,
        } => json!({
            "kind": "q1-quakeworld",
            "maximumCommandMilliseconds": maximum_command_milliseconds,
        }),
        ClockProfile::Q2Classic { frame_milliseconds } => json!({
            "kind": "q2-classic",
            "frameMilliseconds": frame_milliseconds,
        }),
        ClockProfile::Q2Rerelease { frame_milliseconds } => json!({
            "kind": "q2-rerelease",
            "preparation": "before-frame",
            "frameMilliseconds": frame_milliseconds,
        }),
        ClockProfile::Q3 {
            server_frame_milliseconds,
            fixed_movement_milliseconds,
            maximum_command_milliseconds,
        } => json!({
            "kind": "q3",
            "serverFrameMilliseconds": server_frame_milliseconds,
            "fixedMovementMilliseconds": fixed_movement_milliseconds,
            "maximumCommandMilliseconds": maximum_command_milliseconds,
        }),
    }
}

fn save_numeric_value(numeric: &NumericProfile) -> Value {
    let arithmetic = match &numeric.arithmetic {
        ArithmeticProfile::Binary32 => json!({ "kind": "binary32", "round": "each-operation" }),
        ArithmeticProfile::DonorBinary64 { source } => {
            json!({ "kind": "donor-binary64", "source": source })
        }
        ArithmeticProfile::X87 { precision_bits } => json!({
            "kind": "x87", "precisionBits": precision_bits, "rounding": "nearest-even",
        }),
        ArithmeticProfile::Sse {
            flush_to_zero,
            denormals_are_zero,
        } => json!({
            "kind": "sse", "flushToZero": flush_to_zero,
            "denormalsAreZero": denormals_are_zero, "rounding": "nearest-even",
        }),
    };
    json!({
        "id": numeric.id,
        "scalarStorage": "binary32",
        "integerOverflow": "wrap32",
        "floatToInt": match numeric.float_to_int {
            FloatToIntProfile::QvmIndefinite => "qvm-indefinite",
            FloatToIntProfile::X86Indefinite => "x86-indefinite",
            FloatToIntProfile::CheckedCTruncation => "checked-c-truncation",
        },
        "arithmetic": arithmetic,
    })
}

fn save_parameters_value(parameters: &Q1MovementParameters) -> Value {
    json!({
        "gravity": parameters.gravity, "stopSpeed": parameters.stop_speed,
        "maxSpeed": parameters.max_speed,
        "spectatorMaxSpeed": parameters.spectator_max_speed,
        "accelerate": parameters.accelerate,
        "airAccelerate": parameters.air_accelerate,
        "waterAccelerate": parameters.water_accelerate,
        "friction": parameters.friction,
        "waterFriction": parameters.water_friction,
        "entityGravity": parameters.entity_gravity,
    })
}

fn save_profile_value(profile: &MovementProfile) -> Value {
    fn base(fields: &MovementProfileFields) -> Value {
        json!({
            "id": fields.id,
            "clock": save_clock_value(&fields.clock),
            "numeric": save_numeric_value(&fields.numeric),
        })
    }
    match profile {
        MovementProfile::Q1Netquake(inner) => json!({
            "id": inner.fields.id, "clock": save_clock_value(&inner.fields.clock),
            "numeric": save_numeric_value(&inner.fields.numeric),
            "kind": "q1-netquake",
            "edition": match inner.edition {
                Q1MovementEdition::Classic => "classic",
                Q1MovementEdition::Rerelease => "rerelease",
                Q1MovementEdition::Quake64 => "quake64",
            },
            "parameters": save_parameters_value(&inner.parameters),
            "edgeFriction": inner.edge_friction,
            "noClipAngleHack": inner.no_clip_angle_hack,
        }),
        MovementProfile::Q1Quakeworld(inner) => {
            let mut value = base(&inner.fields);
            value["kind"] = json!("q1-quakeworld");
            value["parameters"] = save_parameters_value(&inner.parameters);
            value
        }
        MovementProfile::Q2Classic(inner) => {
            let mut value = base(&inner.fields);
            value["kind"] = json!("q2-classic");
            value["airAccelerate"] = json!(inner.air_accelerate);
            value["snapInitial"] = json!(inner.snap_initial);
            value["strafejumpHack"] = match inner.strafejump_hack {
                Some(value) => json!(value),
                None => Value::Null,
            };
            value
        }
        MovementProfile::Q2Rerelease(inner) => {
            let mut value = base(&inner.fields);
            value["kind"] = json!("q2-rerelease");
            value["airAccelerate"] = json!(inner.air_accelerate);
            value["n64Physics"] = json!(inner.n64_physics);
            value
        }
        MovementProfile::Q3(inner) => {
            let mut value = base(&inner.fields);
            value["kind"] = json!("q3");
            value["product"] = json!(match inner.product {
                Q3Product::Baseq3 => "baseq3",
                Q3Product::Missionpack => "missionpack",
            });
            value["fixedMilliseconds"] = match inner.fixed_milliseconds {
                Some(milliseconds) => json!(milliseconds),
                None => Value::Null,
            };
            value["noFootsteps"] = json!(inner.no_footsteps);
            value["ladders"] = match inner.ladders {
                Some(ladders) => json!(ladders),
                None => Value::Null,
            };
            value
        }
    }
}

fn save_weapon_value(state: &WeaponState) -> Value {
    match state {
        WeaponState::Q1 {
            frame,
            attack_finished_seconds,
            source_weapon,
        } => json!({
            "kind": "q1", "frame": frame,
            "attackFinishedSeconds": attack_finished_seconds,
            "sourceWeapon": source_weapon,
        }),
        WeaponState::Q2 {
            gun_frame,
            state,
            pending_weapon,
            machinegun_shots,
            grenade_time,
            grenade_blew_up,
        } => json!({
            "kind": "q2", "gunFrame": gun_frame, "state": state,
            "pendingWeapon": pending_weapon, "machinegunShots": machinegun_shots,
            "grenadeTime": match grenade_time {
                SourceTime::Seconds(value) => json!({ "kind": "seconds", "value": value }),
                SourceTime::Milliseconds(value) => json!({ "kind": "milliseconds", "value": value }),
            },
            "grenadeBlewUp": grenade_blew_up,
        }),
        WeaponState::Q3 {
            source_weapon,
            state,
            time_milliseconds,
        } => json!({
            "kind": "q3", "sourceWeapon": source_weapon, "state": state,
            "timeMilliseconds": time_milliseconds,
        }),
    }
}

fn save_animation_value(animation: &ActorAnimationState) -> Value {
    let state = match &animation.state {
        AnimationState::Q1 {
            frame,
            next_frame_seconds,
        } => json!({ "kind": "q1", "frame": frame, "nextFrameSeconds": next_frame_seconds }),
        AnimationState::Q2 {
            frame,
            end_frame,
            priority,
            duck,
            run,
        } => json!({
            "kind": "q2", "frame": frame, "endFrame": end_frame,
            "priority": priority, "duck": duck, "run": run,
        }),
        AnimationState::Q3 {
            legs,
            torso,
            legs_timer_milliseconds,
            torso_timer_milliseconds,
        } => json!({
            "kind": "q3", "legs": legs, "torso": torso,
            "legsTimerMilliseconds": legs_timer_milliseconds,
            "torsoTimerMilliseconds": torso_timer_milliseconds,
        }),
    };
    json!({ "provider": animation.provider, "state": state })
}

/// Prediction environment host half
/// (`UnifiedPredictionProjection.environment`).
#[derive(Clone, Debug, PartialEq)]
pub struct PredictionEnvironment {
    pub health: f64,
    pub flight: bool,
    pub haste: bool,
    pub invulnerable: bool,
    pub gravity_multiplier: f64,
    pub client_outputs: Option<Value>,
}

fn save_environment_value(environment: &PredictionEnvironment) -> Value {
    let mut value = json!({
        "health": environment.health, "flight": environment.flight,
        "haste": environment.haste, "invulnerable": environment.invulnerable,
        "gravityMultiplier": environment.gravity_multiplier,
    });
    if let Some(outputs) = &environment.client_outputs {
        value["clientOutputs"] = outputs.clone();
    }
    value
}

/// Prediction contact host half (`contact`).
#[derive(Clone, Debug, PartialEq)]
pub struct PredictionContact {
    pub ground: TraceHit,
    pub water_level: i64,
    pub water_type: i64,
}

/// Spatial collision row host half
/// (`UnifiedPredictionProjection.collisions`).
#[derive(Clone, Debug, PartialEq)]
pub struct PredictionCollision {
    pub actor: ActorId,
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub bounds: Bounds,
    pub ground: Option<ActorId>,
    pub link_count: i64,
    pub absolute_bounds: Bounds,
    pub family: String,
    pub shape_kind: String,
    pub shape_model: Option<i64>,
    pub contents: i64,
    pub owner: Option<ActorId>,
    pub role: String,
    pub monster: bool,
    pub dead_monster: bool,
    pub q1_corpse: Option<bool>,
    pub q3_owner: Option<(i64, i64)>,
}

fn save_collision_value(collision: &PredictionCollision) -> Value {
    let shape = match collision.shape_model {
        Some(model) => json!({ "kind": collision.shape_kind, "model": model }),
        None => json!({ "kind": collision.shape_kind }),
    };
    let mut value = json!({
        "body": {
            "actor": wire_actor(&collision.actor),
            "state": {
                "origin": save_vector_value(&collision.origin),
                "angles": save_vector_value(&collision.angles),
                "velocity": save_vector_value(&collision.velocity),
                "bounds": { "min": save_vector_value(&collision.bounds.min), "max": save_vector_value(&collision.bounds.max) },
                "ground": collision.ground.as_ref().map(wire_actor),
            },
            "linkCount": collision.link_count,
            "absoluteBounds": { "min": save_vector_value(&collision.absolute_bounds.min), "max": save_vector_value(&collision.absolute_bounds.max) },
        },
        "collision": {
            "family": collision.family, "shape": shape,
            "contents": collision.contents,
            "owner": collision.owner.as_ref().map(wire_actor),
            "role": collision.role, "monster": collision.monster,
            "deadMonster": collision.dead_monster,
        },
    });
    if let Some(corpse) = collision.q1_corpse {
        value["collision"]["q1Corpse"] = json!(corpse);
    }
    if let Some((entity_number, owner_number)) = collision.q3_owner {
        value["collision"]["q3Owner"] = json!({
            "entityNumber": entity_number, "ownerNumber": owner_number,
        });
    }
    value
}

/// `UnifiedPredictionProjection` host half
/// (`MovementPredictionSnapshot` minus `q3Arsenal`, plus the
/// admitted-player profile/bounds/collisions).
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedPredictionProjection {
    pub actor: ActorId,
    pub sequence: i64,
    pub command_time_milliseconds: f64,
    pub state: MovementState,
    pub profile: MovementProfile,
    pub arsenal: ArsenalState,
    pub animation: ActorAnimationState,
    pub standing_bounds: Bounds,
    pub standing_view_height: f64,
    pub bounds: Bounds,
    pub view_angles: Vec3,
    pub view_height: f64,
    pub view_offset: Vec3,
    pub environment: PredictionEnvironment,
    pub contact: Option<PredictionContact>,
    pub collisions: Vec<PredictionCollision>,
}

/// `encodeUnifiedPrediction` in `unified-prediction.ts`.
pub fn encode_unified_prediction_value(
    projection: &UnifiedPredictionProjection,
) -> Result<Value, String> {
    check_prediction_kinds(&projection.state, &projection.profile)?;
    Ok(json!({
        "schema": UNIFIED_PREDICTION_SCHEMA,
        "version": 1,
        "actor": wire_actor(&projection.actor),
        "sequence": projection.sequence,
        "commandTimeMilliseconds": projection.command_time_milliseconds,
        "profile": save_profile_value(&projection.profile),
        "state": save_movement_value(&projection.state),
        "arsenal": {
            "provider": projection.arsenal.provider,
            "activeWeapon": projection.arsenal.active_weapon,
            "state": save_weapon_value(&projection.arsenal.state),
            "ammo": projection.arsenal.ammo.iter().map(|entry| json!({
                "item": entry.item, "count": entry.count, "capacity": entry.capacity,
                "countPolicy": entry.count_policy.as_ref().map(|_| Value::Null),
            })).collect::<Vec<_>>(),
        },
        "animation": save_animation_value(&projection.animation),
        "standingBounds": { "min": save_vector_value(&projection.standing_bounds.min), "max": save_vector_value(&projection.standing_bounds.max) },
        "standingViewHeight": projection.standing_view_height,
        "bounds": { "min": save_vector_value(&projection.bounds.min), "max": save_vector_value(&projection.bounds.max) },
        "viewAngles": save_vector_value(&projection.view_angles),
        "viewHeight": projection.view_height,
        "viewOffset": save_vector_value(&projection.view_offset),
        "environment": save_environment_value(&projection.environment),
        "contact": projection.contact.as_ref().map(|contact| json!({
            "ground": save_hit_value(&contact.ground),
            "waterLevel": contact.water_level, "waterType": contact.water_type,
        })),
        "collisions": projection.collisions.iter().map(save_collision_value).collect::<Vec<_>>(),
    }))
}

/// `encodeUnifiedPrediction` bytes form: checks the byte limit.
pub fn encode_unified_prediction(
    projection: &UnifiedPredictionProjection,
) -> Result<Vec<u8>, String> {
    let value = encode_unified_prediction_value(projection)?;
    let bytes = serde_json::to_vec(&value).map_err(|error| error.to_string())?;
    if bytes.len() > UNIFIED_PREDICTION_MAX_BYTES {
        return Err("Unified prediction exceeds byte limit".to_string());
    }
    Ok(bytes)
}

/// `decodeUnifiedPrediction` envelope gates: byte limit, schema,
/// version, and the movement/profile kind agreement. Field-level
/// decoding stays with the persistence readers (`player_checkpoint`
/// movement/weapon/arsenal/animation codecs); this host routes the
/// envelope and rejects unknown kinds with `Err`.
pub fn decode_unified_prediction_envelope(
    bytes: &[u8],
    owner: &IdentityOwner,
) -> Result<Value, String> {
    if bytes.len() > UNIFIED_PREDICTION_MAX_BYTES {
        return Err("Unified prediction exceeds byte limit".to_string());
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("invalid unified prediction json: {error}"))?;
    let reader = SaveReader::new(&value);
    if reader
        .field("schema")
        .map_err(|error| error.to_string())?
        .string()
        .map_err(|error| error.to_string())?
        != UNIFIED_PREDICTION_SCHEMA
    {
        return Err("Unified prediction schema differs".to_string());
    }
    reader
        .field("version")
        .map_err(|error| error.to_string())?
        .integer(1)
        .map_err(|error| error.to_string())
        .and_then(|version| {
            if version == 1 {
                Ok(version)
            } else {
                Err("Unified prediction version differs".to_string())
            }
        })?;
    let actor_reader = reader.field("actor").map_err(|error| error.to_string())?;
    let _actor = read_actor(&actor_reader, owner).map_err(|error| error.to_string())?;
    Ok(value)
}

/// Decode the admitted-player profile/seat gate: the movement
/// state kind must agree with the profile kind. `SimulationRuntime`
/// reads the field decoders for the remaining rows.
pub fn decode_unified_prediction_profile_gate(
    value: &Value,
    owner: &IdentityOwner,
) -> Result<(), String> {
    let envelope = decode_unified_prediction_envelope(
        &serde_json::to_vec(value).map_err(|error| error.to_string())?,
        owner,
    )?;
    let reader = SaveReader::new(&envelope);
    let state_kind = reader
        .field("state")
        .map_err(|error| error.to_string())?
        .field("kind")
        .map_err(|error| error.to_string())?
        .string()
        .map_err(|error| error.to_string())?;
    let profile_kind = reader
        .field("profile")
        .map_err(|error| error.to_string())?
        .field("kind")
        .map_err(|error| error.to_string())?
        .string()
        .map_err(|error| error.to_string())?;
    if state_kind != profile_kind {
        return Err("movement state differs from profile".to_string());
    }
    Ok(())
}

/// `projectUnifiedPrediction` host seam: builds the projection
/// from the admitted movement player's snapshot. The live
/// `SharedSimulation` read (`movementPlayer`, `copyPredictionSnapshot`,
/// `actors.observations`) stays with `SimulationRuntime` through
/// this snapshot struct.
#[derive(Clone, Debug, PartialEq)]
pub struct PredictionPlayerSnapshot {
    pub sequence: i64,
    pub command_time_milliseconds: f64,
    pub state: MovementState,
    pub profile: MovementProfile,
    pub arsenal: ArsenalState,
    pub animation: ActorAnimationState,
    pub environment: PredictionEnvironment,
    pub bounds: Bounds,
    pub view_angles: Vec3,
    pub view_height: f64,
    pub contact: Option<PredictionContact>,
    pub collisions: Vec<PredictionCollision>,
}

/// `projectUnifiedPrediction` in `unified-prediction.ts`.
pub fn project_unified_prediction(
    actor: ActorId,
    acknowledged_input: i64,
    snapshot: &PredictionPlayerSnapshot,
    character_is_q3: bool,
) -> Result<UnifiedPredictionProjection, String> {
    Ok(UnifiedPredictionProjection {
        actor,
        sequence: acknowledged_input,
        command_time_milliseconds: snapshot.command_time_milliseconds,
        state: snapshot.state.clone(),
        profile: snapshot.profile.clone(),
        arsenal: snapshot.arsenal.clone(),
        animation: snapshot.animation.clone(),
        standing_bounds: snapshot.bounds.clone(),
        standing_view_height: if character_is_q3 { 26.0 } else { 22.0 },
        bounds: snapshot.bounds.clone(),
        view_angles: snapshot.view_angles,
        view_height: snapshot.view_height,
        view_offset: Vec3 {
            x: 0.0,
            y: 0.0,
            z: snapshot.view_height as f32,
        },
        environment: snapshot.environment.clone(),
        contact: snapshot.contact.clone(),
        collisions: snapshot.collisions.clone(),
    })
}

// ---------------------------------------------------------------------------
// unified-event-codec.ts
// ---------------------------------------------------------------------------
//
// `quake-world::unified_events` already owns the payload codecs
// (`read/write_simulation_presentation_event`,
// `read/write_unified_simulation_event`). This host adds the
// TS envelope semantics: the 16 MiB byte cap, the 65536 count
// cap, UTF-8 decoding, and the non-finite drop accounting the
// kernel does not perform (the decoder accepts only finite
// numbers, so non-finite events are dropped and reported through
// the `dropped` callback).

use quake_contracts::session::{
    SimulationEvent, SimulationPresentation, SimulationPresentationEvent,
};

/// Unified event byte limit (`MAX_EVENT_BYTES`).
pub const UNIFIED_EVENT_MAX_BYTES: usize = 16 * 1024 * 1024;

/// Unified event count limit (`boundedList` 65536).
pub const UNIFIED_EVENT_MAX_COUNT: usize = 65_536;

/// Presentation event kind names in TS wire order (for dispatch
/// tables and diagnostics).
pub const PRESENTATION_EVENT_KINDS: [&str; 18] = [
    "q1",
    "q1-fog",
    "q1-sky",
    "q1-client",
    "q1-session",
    "music",
    "q1-level",
    "view-reset",
    "presentation-owner",
    "debug-graph",
    "q1-composition",
    "q2",
    "q2-weapon",
    "q2-composition",
    "q2-rerelease",
    "q2-player",
    "q3-character",
    "q3-source",
];

/// Wire kind name for a presentation event.
pub fn presentation_event_kind(event: &SimulationPresentationEvent) -> &'static str {
    match event {
        SimulationPresentationEvent::Q1 { .. } => "q1",
        SimulationPresentationEvent::Q1Fog { .. } => "q1-fog",
        SimulationPresentationEvent::Q1Sky { .. } => "q1-sky",
        SimulationPresentationEvent::Q1Client { .. } => "q1-client",
        SimulationPresentationEvent::Q1Session { .. } => "q1-session",
        SimulationPresentationEvent::Music { .. } => "music",
        SimulationPresentationEvent::Q1Level { .. } => "q1-level",
        SimulationPresentationEvent::ViewReset { .. } => "view-reset",
        SimulationPresentationEvent::PresentationOwner { .. } => "presentation-owner",
        SimulationPresentationEvent::DebugGraph { .. } => "debug-graph",
        SimulationPresentationEvent::Q1Composition { .. } => "q1-composition",
        SimulationPresentationEvent::Q2 { .. } => "q2",
        SimulationPresentationEvent::Q2Weapon { .. } => "q2-weapon",
        SimulationPresentationEvent::Q2Composition { .. } => "q2-composition",
        SimulationPresentationEvent::Q2Rerelease { .. } => "q2-rerelease",
        SimulationPresentationEvent::Q2Player { .. } => "q2-player",
        SimulationPresentationEvent::Q3Character { .. } => "q3-character",
        SimulationPresentationEvent::Q3Source { .. } => "q3-source",
    }
}

/// Whether the kind name names a ported presentation event.
pub fn is_presentation_event_kind(name: &str) -> bool {
    PRESENTATION_EVENT_KINDS.contains(&name)
}

/// `writeUnifiedSimulationEvent` in `unified-event-codec.ts`:
/// the single-event SimulationEvent writer (payload codecs in
/// `quake-world`).
pub fn write_unified_simulation_event_host(event: &SimulationEvent) -> Value {
    quake_world::unified_events::write_unified_simulation_event(event)
}

/// `readUnifiedSimulationEvent` in `unified-event-codec.ts`.
pub fn read_unified_simulation_event_host(
    value: &Value,
    owner: &IdentityOwner,
) -> Result<SimulationEvent, SaveFormatError> {
    quake_world::unified_events::read_unified_simulation_event(&SaveReader::new(value), owner)
}

/// `encodeUnifiedPresentationEvents` in `unified-event-codec.ts`:
/// enforces the count cap, drops non-finite values (reporting the
/// count through `dropped`), then encodes through the kernel.
pub fn encode_unified_presentation_events_host(
    events: &[SimulationPresentation],
    dropped: &mut Option<usize>,
) -> Result<Vec<u8>, String> {
    if events.len() > UNIFIED_EVENT_MAX_COUNT {
        return Err("Too many unified presentation events".to_string());
    }
    let mut kept: Vec<SimulationPresentation> = Vec::new();
    let mut dropped_count = 0usize;
    for event in events {
        let written = quake_world::unified_events::write_simulation_presentation_event(event);
        if crate::unified_finite::has_non_finite(&written) {
            dropped_count += 1;
            continue;
        }
        kept.push(event.clone());
    }
    if dropped_count > 0 {
        *dropped = Some(dropped_count);
    }
    let bytes = serde_json::to_vec(
        &kept
            .iter()
            .map(quake_world::unified_events::write_simulation_presentation_event)
            .collect::<Vec<_>>(),
    )
    .map_err(|error| error.to_string())?;
    if bytes.len() > UNIFIED_EVENT_MAX_BYTES {
        return Err("Unified presentation events exceed byte limit".to_string());
    }
    Ok(bytes)
}

/// `decodeUnifiedPresentationEvents` in `unified-event-codec.ts`.
pub fn decode_unified_presentation_events_host(
    bytes: &[u8],
    owner: &IdentityOwner,
) -> Result<Vec<SimulationPresentation>, String> {
    if bytes.len() > UNIFIED_EVENT_MAX_BYTES {
        return Err("Unified presentation events exceed byte limit".to_string());
    }
    std::str::from_utf8(bytes).map_err(|error| format!("invalid unified events utf8: {error}"))?;
    quake_world::unified_events::decode_unified_presentation_events(bytes, owner)
        .map_err(|error| error.to_string())
}

// ---------------------------------------------------------------------------
// unified-frame-codec.ts: full frame envelope (scene/entities/events/models/characters)
// ---------------------------------------------------------------------------

/// `UNIFIED_FRAME_SCHEMA` / version and byte limits from
/// `unified-frame-codec.ts`.
pub const UNIFIED_FRAME_SCHEMA: &str = "qts-unified-frame";
pub const UNIFIED_FRAME_VERSION: i64 = 10;
pub const UNIFIED_FRAME_MAX_VALUE: usize = 32 * 1024 * 1024;
pub const UNIFIED_FRAME_MAX_CHANNEL: usize = 4 * 1024 * 1024;
/// Scene attachment recursion limit (`readEntity` depth > 32).
pub const UNIFIED_FRAME_MAX_DEPTH: usize = 32;

/// Resource key for a resolved resource (`UnifiedResourceKey`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnifiedResourceKey {
    pub content: String,
    pub path: String,
    pub digest: String,
    pub byte_length: i64,
}

/// Path gate from `readKey` in `unified-frame-codec.ts`.
pub fn valid_unified_resource_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') || path.contains('\0') {
        return false;
    }
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return false;
    }
    path.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Resource key construction with path validation.
pub fn unified_resource_key(
    content: impl Into<String>,
    path: impl Into<String>,
    digest: impl Into<String>,
    byte_length: i64,
) -> Result<UnifiedResourceKey, String> {
    let key = UnifiedResourceKey {
        content: content.into(),
        path: path.into(),
        digest: digest.into(),
        byte_length,
    };
    if valid_unified_resource_path(&key.path) {
        Ok(key)
    } else {
        Err("invalid relative resource path".to_string())
    }
}

/// `matchResource`: wire key vs locally resolved resource.
pub fn match_unified_resource(key: &UnifiedResourceKey, other: &UnifiedResourceKey) -> Result<(), String> {
    if key.content != other.content
        || key.path != other.path
        || key.digest != other.digest
        || key.byte_length != other.byte_length
    {
        Err("Unified resource differs from locally resolved content".to_string())
    } else {
        Ok(())
    }
}

fn write_resource_key_value(key: &UnifiedResourceKey) -> Value {
    json!({
        "content": key.content,
        "path": key.path,
        "digest": key.digest,
        "byteLength": key.byte_length,
    })
}

fn read_resource_key(reader: &SaveReader<'_>) -> Result<UnifiedResourceKey, SaveFormatError> {
    let path = reader.field("path")?.string()?;
    if !valid_unified_resource_path(&path) {
        return reader.fail("invalid relative resource path");
    }
    Ok(UnifiedResourceKey {
        content: reader.field("content")?.string()?,
        path,
        digest: reader.field("digest")?.string()?,
        byte_length: reader.field("byteLength")?.integer(0)?,
    })
}

/// Brush-model gate from `readEntity`: a non-null brush model must
/// resolve to a brush model with the same index.
pub fn check_brush_model(
    brush_model: Option<i64>,
    is_brush: bool,
    resolved: Option<i64>,
) -> Result<(), String> {
    match brush_model {
        Some(expected) => {
            if !is_brush || resolved != Some(expected) {
                return Err("brush model differs from local world".to_string());
            }
            Ok(())
        }
        None => {
            if is_brush {
                Err("unexpected brush model".to_string())
            } else {
                Ok(())
            }
        }
    }
}

/// Encode one scene entity (`encodeEntity` in `unified-frame-codec.ts`)
/// as a checkpoint `Value`. `actor` is the wire `{slot, generation}`.
pub fn encode_scene_entity_value(
    actor: Option<&ActorId>,
    resource: &UnifiedResourceKey,
    brush_model: Option<i64>,
    transform: &Value,
    previous_origin: &Value,
    pose: &Value,
    skin: i64,
    color: &Value,
    shader_time_ms: f64,
    flags_kind: &str,
    flags_bits: i64,
    lighting_origin: &Value,
    shadow_plane: f64,
    opacity: Option<f64>,
    attachments: &[(String, Value)],
) -> Value {
    let mut value = json!({
        "actor": actor.map(|a| json!({"slot": a.slot(), "generation": a.generation()})),
        "resource": write_resource_key_value(resource),
        "brushModel": brush_model,
        "transform": transform,
        "previousOrigin": previous_origin,
        "pose": pose,
        "skin": skin,
        "color": color,
        "shaderTime": shader_time_ms,
        "flags": {"kind": flags_kind, "bits": flags_bits},
        "lightingOrigin": lighting_origin,
        "shadowPlane": shadow_plane,
        "attachments": attachments.iter().map(|(tag, entity)| json!({"tag": tag, "entity": entity})).collect::<Vec<_>>(),
    });
    if let Some(opacity) = opacity {
        value["opacity"] = json!(opacity);
    }
    value
}

/// Validate one scene entity `Value` (`readEntity` gates without
/// resolving the resource bytes: the resolver is the host seam).
/// Returns the brush model when present.
pub fn validate_scene_entity_value(
    value: &Value,
    owner: &IdentityOwner,
    depth: usize,
) -> Result<Option<i64>, String> {
    if depth > UNIFIED_FRAME_MAX_DEPTH {
        return Err("scene attachment nesting exceeds limit".to_string());
    }
    let reader = SaveReader::new(value);
    let resource_reader = reader.field("resource").map_err(|e| e.message.clone())?;
    let _key = read_resource_key(&resource_reader).map_err(|e| e.message.clone())?;
    let brush_model = match value.get("brushModel") {
        Some(Value::Null) | None => None,
        Some(v) => Some(
            v.as_i64()
                .ok_or_else(|| "expected brush model integer".to_string())?,
        ),
    };
    let _transform = value
        .get("transform")
        .cloned()
        .unwrap_or(Value::Null);
    let flags = value.get("flags");
    if let Some(flags) = flags {
        let kind = flags
            .get("kind")
            .and_then(|k| k.as_str())
            .unwrap_or_default();
        if !["q1", "q2", "q3"].contains(&kind) {
            return Err("invalid scene flags kind".to_string());
        }
    }
    if let Some(actor) = value.get("actor") {
        if !actor.is_null() {
            let a_reader = SaveReader::new(actor);
            let _ = read_actor(&a_reader, owner).map_err(|e| e.message.clone())?;
        }
    }
    if let Some(attachments) = value.get("attachments").and_then(|a| a.as_array()) {
        for attachment in attachments {
            if let Some(entity) = attachment.get("entity") {
                validate_scene_entity_value(entity, owner, depth + 1)?;
            }
        }
    }
    Ok(brush_model)
}

/// Encode one scene light (`readLight` inverse shape).
pub fn encode_scene_light_value(
    origin: &Value,
    color: &Value,
    radius: f64,
    additive: bool,
    profile_kind: &str,
) -> Value {
    json!({
        "origin": origin,
        "color": color,
        "radius": radius,
        "additive": additive,
        "profile": {"kind": profile_kind},
    })
}

/// Validate a scene light `Value` (`readLight`).
pub fn validate_scene_light_value(value: &Value) -> Result<(), String> {
    let kind = value
        .get("profile")
        .and_then(|p| p.get("kind"))
        .and_then(|k| k.as_str())
        .unwrap_or_default();
    if !["q1", "q2", "q3"].contains(&kind) {
        return Err("invalid scene light profile".to_string());
    }
    Ok(())
}

/// Encode one scene particle (`readParticle` inverse shape).
pub fn encode_scene_particle_value(
    origin: &Value,
    size: f64,
    kind: &str,
    palette_index: Option<i64>,
    alpha: Option<f64>,
    color: Option<&Value>,
    rotation: Option<f64>,
) -> Value {
    let mut value = json!({"origin": origin, "size": size, "kind": kind});
    if let Some(palette_index) = palette_index {
        value["paletteIndex"] = json!(palette_index);
    }
    if let Some(alpha) = alpha {
        value["alpha"] = json!(alpha);
    }
    if let Some(color) = color {
        value["color"] = json!(color);
    }
    if let Some(rotation) = rotation {
        value["rotation"] = json!(rotation);
    }
    value
}

/// Validate a scene particle `Value` (`readParticle`).
pub fn validate_scene_particle_value(value: &Value) -> Result<(), String> {
    let kind = value
        .get("kind")
        .and_then(|k| k.as_str())
        .unwrap_or_default();
    if !["indexed", "rgba"].contains(&kind) {
        return Err("invalid scene particle kind".to_string());
    }
    Ok(())
}

/// Validate a scene light style `Value` (`readStyle`).
pub fn validate_scene_light_style_value(value: &Value) -> Result<(), String> {
    let kind = value
        .get("kind")
        .and_then(|k| k.as_str())
        .unwrap_or_default();
    if !["q1", "q2"].contains(&kind) {
        return Err("invalid scene light style kind".to_string());
    }
    Ok(())
}

fn deflate_raw_stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 5 + (data.len() / 65535 + 1) * 5);
    let mut offset = 0usize;
    loop {
        let remaining = data.len() - offset;
        let chunk = remaining.min(65535) as u16;
        let last = offset + chunk as usize >= data.len();
        out.push(if last { 1 } else { 0 });
        out.extend_from_slice(&chunk.to_le_bytes());
        out.extend_from_slice(&(!chunk).to_le_bytes());
        out.extend_from_slice(&data[offset..offset + chunk as usize]);
        offset += chunk as usize;
        if last || data.is_empty() {
            break;
        }
    }
    if data.is_empty() {
        out.clear();
        out.push(1);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(!0u16).to_le_bytes());
    }
    out
}

fn inflate_raw_stored(bytes: &[u8], max_output: usize) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    let mut pos = 0usize;
    loop {
        if pos >= bytes.len() {
            return Err("truncated deflate stream".to_string());
        }
        let header = bytes[pos];
        let bfinal = header & 1;
        let btype = (header >> 1) & 0b11;
        pos += 1;
        if btype != 0 {
            return Err("unsupported deflate block type".to_string());
        }
        if pos + 4 > bytes.len() {
            return Err("truncated deflate stream".to_string());
        }
        let len = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        let nlen = u16::from_le_bytes([bytes[pos + 2], bytes[pos + 3]]) as usize;
        pos += 4;
        if len != (!nlen & 0xffff) {
            return Err("invalid deflate block length".to_string());
        }
        if pos + len > bytes.len() {
            return Err("truncated deflate stream".to_string());
        }
        if output.len() + len > max_output {
            return Err("Unified frame exceeds byte limit".to_string());
        }
        output.extend_from_slice(&bytes[pos..pos + len]);
        pos += len;
        if bfinal == 1 {
            break;
        }
    }
    Ok(output)
}

/// Full frame payload for the wire: scene, events, models, characters,
/// world text and player legs. Models/characters/world text travel as
/// already-encoded `Value` rows (persistence owns their readers);
/// events travel as `SimulationEvent` rows.
#[derive(Clone, Debug)]
pub struct UnifiedFramePayloadFull {
    pub epoch: i64,
    pub acknowledged_input: i64,
    pub scene_time_ms: f64,
    pub world_resource: Option<UnifiedResourceKey>,
    pub entities: Vec<Value>,
    pub lights: Vec<Value>,
    pub particles: Vec<Value>,
    pub light_styles: Vec<Value>,
    pub area_bits: Option<Vec<u8>>,
    pub events: Vec<quake_contracts::session::SimulationEvent>,
    pub models: Vec<Value>,
    pub characters: Vec<Value>,
    pub world_text: Vec<Value>,
    pub player_actor: ActorId,
    pub player_view: Value,
    pub player_ui: Value,
    pub components: Value,
    pub prediction_bytes: Vec<u8>,
}

/// `encodeUnifiedFrame` (`unified-frame-codec.ts`): checkpoint value
/// (`qts-unified-frame`, version 10) over stored-block DEFLATE.
pub fn encode_unified_frame_full(payload: &UnifiedFramePayloadFull) -> Result<Vec<u8>, String> {
    use quake_persistence::save_value::encode_checkpoint_value;
    let event_values: Vec<Value> = payload
        .events
        .iter()
        .map(write_unified_simulation_event_host)
        .collect();
    let value = json!({
        "schema": UNIFIED_FRAME_SCHEMA,
        "version": UNIFIED_FRAME_VERSION,
        "epoch": payload.epoch,
        "acknowledgedInput": payload.acknowledged_input,
        "prediction": payload.prediction_bytes.clone(),
        "components": payload.components,
        "output": {
            "snapshot": {
                "scene": {
                    "time": payload.scene_time_ms,
                    "world": payload.world_resource.as_ref().map(write_resource_key_value),
                    "entities": payload.entities,
                    "lights": payload.lights,
                    "particles": payload.particles,
                    "lightStyles": payload.light_styles,
                    "areaBits": payload.area_bits.clone(),
                },
            },
            "events": event_values,
        },
        "models": payload.models,
        "characters": payload.characters,
        "worldText": payload.world_text,
        "player": {
            "actor": wire_actor(&payload.player_actor),
            "view": payload.player_view,
            "ui": payload.player_ui,
        },
    });
    let bytes = encode_checkpoint_value(&value).map_err(|e| e.message.clone())?;
    if bytes.len() > UNIFIED_FRAME_MAX_VALUE {
        return Err("Unified frame exceeds byte limit".to_string());
    }
    Ok(deflate_raw_stored(&bytes))
}

/// `readUnifiedFrame` epoch gate: returns the epoch before any
/// resource resolution so stale epochs discard cheaply.
pub fn read_unified_frame_epoch(bytes: &[u8]) -> Result<i64, String> {
    use quake_persistence::save_value::decode_checkpoint_value;
    if bytes.len() > UNIFIED_FRAME_MAX_CHANNEL {
        return Err("Unified frame exceeds channel byte limit".to_string());
    }
    let inflated = inflate_raw_stored(bytes, UNIFIED_FRAME_MAX_VALUE)?;
    let value = decode_checkpoint_value(&inflated).map_err(|e| e.message.clone())?;
    let reader = SaveReader::with_path(&value, "unified-frame");
    let schema_reader = reader.field("schema").map_err(|e| e.message.clone())?;
    schema_reader.literal_string(UNIFIED_FRAME_SCHEMA).map_err(|e| e.message.clone())?;
    let version_reader = reader.field("version").map_err(|e| e.message.clone())?;
    let version = version_reader.integer(0).map_err(|e| e.message.clone())?;
    if !(2..=10).contains(&version) {
        return Err("unsupported unified frame version".to_string());
    }
    reader
        .field("epoch")
        .map_err(|e| e.message.clone())?
        .integer(1)
        .map_err(|e| e.to_string())
}

/// `decodeUnifiedFrame` (`unified-frame-codec.ts`): channel/inflate
/// limits, schema/version/epoch, world gate, entity validation,
/// event/model/character/world-text/player legs.
pub fn decode_unified_frame_full(
    bytes: &[u8],
    owner: &IdentityOwner,
    world_resource: Option<&UnifiedResourceKey>,
) -> Result<UnifiedFramePayloadFull, String> {
    use quake_persistence::save_value::decode_checkpoint_value;
    if bytes.len() > UNIFIED_FRAME_MAX_CHANNEL {
        return Err("Unified frame exceeds channel byte limit".to_string());
    }
    let inflated = inflate_raw_stored(bytes, UNIFIED_FRAME_MAX_VALUE)?;
    let value = decode_checkpoint_value(&inflated).map_err(|e| e.message.clone())?;
    let reader = SaveReader::with_path(&value, "unified-frame");
    let schema_reader = reader.field("schema").map_err(|e| e.message.clone())?;
    schema_reader.literal_string(UNIFIED_FRAME_SCHEMA).map_err(|e| e.message.clone())?;
    let version_reader = reader.field("version").map_err(|e| e.message.clone())?;
    let version = version_reader.integer(0).map_err(|e| e.message.clone())?;
    if !(2..=10).contains(&version) {
        return Err("unsupported unified frame version".to_string());
    }
    let epoch = reader.field("epoch").map_err(|e| e.message.clone())?.integer(0).map_err(|e| e.message.clone())?;
    let acknowledged_input = reader.field("acknowledgedInput").map_err(|e| e.message.clone())?.integer(-1).map_err(|e| e.message.clone())?;
    let prediction_bytes = reader
        .field("prediction")
        .map_err(|e| e.message.clone())?
        .bytes()
        .map_err(|e| e.to_string())?;
    let components = value
        .get("components")
        .cloned()
        .unwrap_or(Value::Null);
    let output = value.get("output").ok_or_else(|| "missing unified frame output".to_string())?;
    let snapshot = output
        .get("snapshot")
        .ok_or_else(|| "missing unified frame snapshot".to_string())?;
    let scene = snapshot
        .get("scene")
        .ok_or_else(|| "missing unified frame scene".to_string())?;
    let scene_time_ms = scene
        .get("time")
        .and_then(|t| t.as_f64())
        .unwrap_or(0.0);
    let wire_world = scene.get("world");
    match (wire_world, world_resource) {
        (Some(Value::Null) | None, None) => {}
        (Some(Value::Null) | None, Some(_)) => {
            return Err("missing negotiated world".to_string());
        }
        (Some(w), Some(expected)) => {
            let key = read_resource_key(&SaveReader::new(w)).map_err(|e| e.message.clone())?;
            match_unified_resource(&key, expected)?;
        }
        (Some(_), None) => {
            return Err("world is not locally loaded".to_string());
        }
        (None, None) => {}
        (None, Some(_)) => {
            return Err("missing negotiated world".to_string());
        }
    }
    let mut entities = Vec::new();
    if let Some(list) = scene.get("entities").and_then(|e| e.as_array()) {
        for entity in list {
            validate_scene_entity_value(entity, owner, 0)?;
            entities.push(entity.clone());
        }
    }
    let lights = scene
        .get("lights")
        .and_then(|l| l.as_array())
        .cloned()
        .unwrap_or_default();
    for light in &lights {
        validate_scene_light_value(light)?;
    }
    let particles = scene
        .get("particles")
        .and_then(|p| p.as_array())
        .cloned()
        .unwrap_or_default();
    for particle in &particles {
        validate_scene_particle_value(particle)?;
    }
    let light_styles = scene
        .get("lightStyles")
        .and_then(|s| s.as_array())
        .cloned()
        .unwrap_or_default();
    for style in &light_styles {
        validate_scene_light_style_value(style)?;
    }
    let area_bits = scene
        .get("areaBits")
        .and_then(|a| match a {
            Value::Null | Value::Array(_) => None,
            _ => None,
        })
        .or_else(|| {
            scene
                .get("areaBits")
                .and_then(|a| a.as_array())
                .map(|bytes| bytes.iter().map(|b| b.as_u64().unwrap_or(0) as u8).collect())
        });
    let mut events = Vec::new();
    if let Some(list) = output.get("events").and_then(|e| e.as_array()) {
        for event_value in list {
            events.push(read_unified_simulation_event_host(event_value, owner).map_err(|e| e.message.clone())?);
        }
    }
    let models = value
        .get("models")
        .and_then(|m| m.as_array())
        .cloned()
        .unwrap_or_default();
    for model in &models {
        let _ = read_model_host(&SaveReader::new(model)).map_err(|e| e.message.clone())?;
    }
    let characters = value
        .get("characters")
        .and_then(|c| c.as_array())
        .cloned()
        .unwrap_or_default();
    let world_text = value
        .get("worldText")
        .and_then(|w| w.as_array())
        .cloned()
        .unwrap_or_default();
    let player = value
        .get("player")
        .ok_or_else(|| "missing unified frame player".to_string())?;
    let player_actor = read_actor(&SaveReader::new(player.get("actor").unwrap_or(&Value::Null)), owner)
        .map_err(|e| e.message.clone())?;
    let player_view = player.get("view").cloned().unwrap_or(Value::Null);
    let _ = read_player_view_host(&SaveReader::new(&player_view)).map_err(|e| e.message.clone())?;
    let player_ui = player.get("ui").cloned().unwrap_or(Value::Null);
    let _ = read_player_ui_host(&SaveReader::new(&player_ui)).map_err(|e| e.message.clone())?;
    Ok(UnifiedFramePayloadFull {
        epoch,
        acknowledged_input,
        scene_time_ms,
        world_resource: world_resource.cloned(),
        entities,
        lights,
        particles,
        light_styles,
        area_bits,
        events,
        models,
        characters,
        world_text,
        player_actor,
        player_view,
        player_ui,
        components,
        prediction_bytes,
    })
}

// ---------------------------------------------------------------------------
// unified-content.ts
// ---------------------------------------------------------------------------

/// Snapshot schema baked into every unified composition
/// (`snapshotSchema: "qts:snapshot-v10"` in `unified-content.ts`).
pub const UNIFIED_COMPOSITION_SNAPSHOT_SCHEMA: &str = "qts:snapshot-v10";

/// One map sidecar (`UnifiedMapSidecar` in `unified-content.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnifiedMapSidecar {
    pub content: String,
    pub path: String,
    pub resource: Option<UnifiedResourceKey>,
}

/// Unified composition identity (`UnifiedCompositionIdentity` in
/// `unified-content.ts`): the content digest plus the normalized
/// recipe and sidecars. `recipe` is the machine-path-free recipe
/// value (unified mounts); `canonical` is the canonical text the
/// digest covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnifiedCompositionIdentity {
    pub digest: String,
    pub canonical: String,
    pub recipe: Value,
    pub sidecars: Vec<UnifiedMapSidecar>,
}

/// `unifiedResourceId` (`unified-content.ts`) over the
/// `quake-network` kernel: `resource:unified:` SHA-256 of the JSON
/// `[content, path, digest, byteLength]` key.
pub fn unified_resource_id_host(key: &UnifiedResourceKey) -> Result<String, String> {
    quake_network::unified_resource::unified_resource_id(
        &key.content,
        &key.path,
        &key.digest,
        key.byte_length,
    )
}

/// Unified paths must use forward slashes (`path` in
/// `unified-content.ts`): the normalized form must equal the input.
fn unified_path(value: &str) -> Result<String, String> {
    if quake_content::paths::normalize_resource_path(value).map_err(|e| e.to_string())? != value
    {
        return Err("Unified paths must use forward slashes".to_string());
    }
    Ok(value.to_string())
}

/// JSON value → `quake-network` canonical value (mirrors the TS
/// `canonical` walk in `session.ts`).
fn value_to_canonical(value: &Value) -> Result<quake_network::session::CanonicalValue, String> {
    use quake_network::session::CanonicalValue as Canon;
    Ok(match value {
        Value::Null => Canon::Null,
        Value::Bool(flag) => Canon::Bool(*flag),
        Value::Number(number) => {
            let rounded = number.as_f64().ok_or_else(|| "non-finite number".to_string())?;
            if !rounded.is_finite() {
                return Err("Composition identity contains a non-finite number".to_string());
            }
            Canon::Number(rounded)
        }
        Value::String(text) => Canon::Text(text.clone()),
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(value_to_canonical(item)?);
            }
            Canon::Array(out)
        }
        Value::Object(fields) => {
            let mut out = std::collections::BTreeMap::new();
            for (key, entry) in fields {
                out.insert(key.clone(), value_to_canonical(entry)?);
            }
            Canon::Record(out)
        }
    })
}

/// Canonical digest over a composition value (`compositionIdentity`
/// in `session.ts`).
fn composition_digest(composition: &Value) -> Result<(String, String), String> {
    let canonical_value = value_to_canonical(composition)?;
    let identity = quake_network::session::composition_identity(&canonical_value)
        .map_err(|e| e.to_string())?;
    Ok((identity.digest, identity.canonical))
}

/// Sidecar rows (`readSidecars` in `unified-content.ts`).
fn read_sidecars_value(value: &Value) -> Result<Vec<UnifiedMapSidecar>, String> {
    let reader = SaveReader::with_path(value, "unified.sidecars");
    reader
        .list(|entry| {
            let content = quake_persistence::recipe::read_content_id(&entry.field("content")?)?;
            let path = entry.field("path")?.string()?;
            unified_path(&path).map_err(|message| SaveFormatError {
                path: "path".to_string(),
                message: message.clone(),
            })?;
            let resource = entry.field("resource")?.nullable(|key| read_resource_key(&key))?;
            Ok(UnifiedMapSidecar {
                content,
                path,
                resource,
            })
        })
        .map_err(|e: SaveFormatError| e.message.clone())
}

/// Sidecar writer (inverse of `read_sidecars_value`).
fn write_sidecars_value(sidecars: &[UnifiedMapSidecar]) -> Value {
    Value::Array(
        sidecars
            .iter()
            .map(|sidecar| {
                json!({
                    "content": sidecar.content,
                    "path": sidecar.path,
                    "resource": sidecar.resource.as_ref().map(write_resource_key_value),
                })
            })
            .collect(),
    )
}

/// Unified mount view over a recipe mounts row, so rebinding works in
/// the value domain without materializing the full typed recipe.
struct UnifiedMountRow {
    id: String,
    content: String,
    kind: String,
    format: Option<String>,
    archive_digest: Option<String>,
}

fn read_mount_row(value: &Value) -> Result<UnifiedMountRow, String> {
    let reader = SaveReader::with_path(value, "unified.mount");
    let identity = reader.field("identity").map_err(|e: SaveFormatError| e.message.clone())?;
    let id = quake_persistence::recipe::read_mount_id(&identity.field("id").map_err(|e: SaveFormatError| e.message.clone())?)
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let content = quake_persistence::recipe::read_content_id(
        &identity
            .field("content")
            .map_err(|e: SaveFormatError| e.message.clone())?,
    )
    .map_err(|e: SaveFormatError| e.message.clone())?;
    let kind = reader
        .field("kind")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .choice(&["archive", "loose"])
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let (format, archive_digest) = if kind == "archive" {
        let format = reader
            .field("format")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .choice(&["pak", "pk3", "kpf", "zip"])
            .map_err(|e: SaveFormatError| e.message.clone())?;
        let digest = reader
            .field("archiveDigest")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .string()
            .map_err(|e: SaveFormatError| e.message.clone())?;
        (Some(format), Some(digest))
    } else {
        (None, None)
    };
    Ok(UnifiedMountRow {
        id,
        content,
        kind,
        format,
        archive_digest,
    })
}

/// Parse a recipe mount identity row into a `MountIdentity`.
fn mount_identity_of(mount: &Value) -> Result<quake_contracts::content::MountIdentity, String> {
    let reader = SaveReader::with_path(mount, "unified.mount");
    let identity = reader
        .field("identity")
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let id = quake_persistence::recipe::read_mount_id(
        &identity
            .field("id")
            .map_err(|e: SaveFormatError| e.message.clone())?,
    )
    .map_err(|e: SaveFormatError| e.message.clone())?;
    let content = quake_persistence::recipe::read_content_id(
        &identity
            .field("content")
            .map_err(|e: SaveFormatError| e.message.clone())?,
    )
    .map_err(|e: SaveFormatError| e.message.clone())?;
    let generation = identity
        .field("generation")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .integer(0)
        .map_err(|e: SaveFormatError| e.message.clone())?;
    Ok(quake_contracts::content::MountIdentity {
        id,
        content,
        generation,
    })
}

/// `resourceWithMount` (`unified-content.ts`): rebind one resource to
/// its unified mount while keeping byte identity (member, digest,
/// precedence) and recomputing the resource id.
fn rebind_resource(
    resource: &Value,
    new_mount: &Value,
    new_plan: &str,
) -> Result<Value, String> {
    use quake_contracts::content::{create_resource_id, ResourceProvenance, ResourceResolution};
    let mut out = resource.clone();
    let reader = SaveReader::with_path(resource, "unified.resource");
    let requested_path = reader
        .field("requestedPath")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .string()
        .map_err(|e: SaveFormatError| e.message.clone())?;
    quake_content::paths::normalize_resource_path(&requested_path)?;
    let provenance = reader
        .field("provenance")
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let member_path = provenance
        .field("memberPath")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .string()
        .map_err(|e: SaveFormatError| e.message.clone())?;
    quake_content::paths::normalize_resource_path(&member_path)?;
    let provenance_kind = provenance
        .field("kind")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .choice(&["archive", "loose"])
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let mount_kind = SaveReader::with_path(new_mount, "unified.mount")
        .field("kind")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .choice(&["archive", "loose"])
        .map_err(|e: SaveFormatError| e.message.clone())?;
    if provenance_kind != mount_kind {
        return Err("Unified resource mount kind differs".to_string());
    }
    let resolution = reader
        .field("resolution")
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let resolution_kind = resolution
        .field("kind")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .choice(&["default-order", "prefix-order", "link"])
        .map_err(|e: SaveFormatError| e.message.clone())?;
    if resolution_kind == "link" {
        let source_prefix = resolution
            .field("sourcePrefix")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .string()
            .map_err(|e: SaveFormatError| e.message.clone())?;
        let trimmed = source_prefix.trim_end_matches('/');
        if !trimmed.is_empty() {
            quake_content::paths::normalize_resource_path(trimmed)?;
        }
        let target_path = resolution
            .field("targetPath")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .string()
            .map_err(|e: SaveFormatError| e.message.clone())?;
        quake_content::paths::normalize_resource_path(&target_path)?;
    }
    let digest = reader
        .field("digest")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .string()
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let byte_length = reader
        .field("byteLength")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .integer(0)
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let identity = mount_identity_of(new_mount)?;
    let new_mount_reader = SaveReader::with_path(new_mount, "unified.mount");
    let provenance_built = if provenance_kind == "archive" {
        let archive_path = new_mount_reader
            .field("archivePath")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .string()
            .map_err(|e: SaveFormatError| e.message.clone())?;
        let archive_digest = new_mount_reader
            .field("archiveDigest")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .string()
            .map_err(|e: SaveFormatError| e.message.clone())?;
        let member_index = provenance
            .field("memberIndex")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .integer(0)
            .map_err(|e: SaveFormatError| e.message.clone())?;
        ResourceProvenance::Archive {
            mount: identity,
            archive_path,
            archive_digest,
            member_index,
            member_path: member_path.clone(),
        }
    } else {
        let root_path = new_mount_reader
            .field("rootPath")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .string()
            .map_err(|e: SaveFormatError| e.message.clone())?;
        ResourceProvenance::Loose {
            mount: identity,
            root_path,
            member_path: member_path.clone(),
        }
    };
    let resolution_built = match resolution_kind.as_str() {
        "default-order" => ResourceResolution::DefaultOrder {
            plan: new_plan.to_string(),
            rank: resolution
                .field("rank")
                .map_err(|e: SaveFormatError| e.message.clone())?
                .integer(0)
                .map_err(|e: SaveFormatError| e.message.clone())?,
        },
        "prefix-order" => ResourceResolution::PrefixOrder {
            plan: new_plan.to_string(),
            rank: resolution
                .field("rank")
                .map_err(|e: SaveFormatError| e.message.clone())?
                .integer(0)
                .map_err(|e: SaveFormatError| e.message.clone())?,
            prefix: resolution
                .field("prefix")
                .map_err(|e: SaveFormatError| e.message.clone())?
                .string()
                .map_err(|e: SaveFormatError| e.message.clone())?,
        },
        _ => ResourceResolution::Link {
            plan: new_plan.to_string(),
            source_prefix: resolution
                .field("sourcePrefix")
                .map_err(|e: SaveFormatError| e.message.clone())?
                .string()
                .map_err(|e: SaveFormatError| e.message.clone())?,
            target_path: resolution
                .field("targetPath")
                .map_err(|e: SaveFormatError| e.message.clone())?
                .string()
                .map_err(|e: SaveFormatError| e.message.clone())?,
        },
    };
    let id = create_resource_id(&requested_path, &provenance_built, &digest, byte_length, &resolution_built);
    if let Some(object) = out.as_object_mut() {
        if let Some(prov) = object.get_mut("provenance").and_then(|value| value.as_object_mut()) {
            prov.insert("mount".to_string(), new_mount.clone());
        }
        if let Some(res) = object.get_mut("resolution").and_then(|value| value.as_object_mut()) {
            res.insert("plan".to_string(), json!(new_plan));
        }
        object.insert("id".to_string(), json!(id));
    }
    Ok(out)
}

/// `createUnifiedComposition` (`unified-content.ts`): strip machine
/// paths, mount generations and resource ids out of peer authority.
/// Mount ids become `mount:unified:{index}`, plan ids
/// `mount-plan:unified:{n}`, archive/root paths `unified/{index}*`;
/// every resource is rebound and re-identified.
pub fn create_unified_composition(
    recipe: &Value,
    sidecars: &[UnifiedMapSidecar],
) -> Result<UnifiedCompositionIdentity, String> {
    // Validate the source recipe shape (`readRecipe`).
    quake_persistence::recipe::read_recipe(&SaveReader::with_path(recipe, "unified.recipe"))
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let recipe_reader = SaveReader::with_path(recipe, "unified.recipe");
    let mounts_reader = recipe_reader
        .field("mounts")
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let mounts_value = mounts_reader
        .raw()
        .ok_or_else(|| "expected a unified recipe mounts record".to_string())?
        .clone();
    // Validate sidecars through `readSidecars` (duplicate content/path).
    let sidecar_array = write_sidecars_value(sidecars);
    let checked = read_sidecars_value(&sidecar_array)?;
    let mut seen_sidecars = std::collections::HashSet::new();
    for sidecar in &checked {
        let key = format!("{}/{}", sidecar.content, sidecar.path);
        if !seen_sidecars.insert(key) {
            return Err("Repeated unified map sidecar".to_string());
        }
    }
    let original_plan_id = quake_persistence::recipe::read_mount_plan_id(
        &mounts_reader
            .field("id")
            .map_err(|e: SaveFormatError| e.message.clone())?,
    )
    .map_err(|e: SaveFormatError| e.message.clone())?;
    let original_mounts = mounts_value
        .get("mounts")
        .and_then(|mounts| mounts.as_array())
        .ok_or_else(|| "expected a unified recipe mounts list".to_string())?;
    let mut new_mounts: Vec<Value> = Vec::with_capacity(original_mounts.len());
    let mut old_to_new: std::collections::HashMap<String, Value> =
        std::collections::HashMap::new();
    let mut plan_ids: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let plan_for = |plan: &str, plans: &mut std::collections::HashMap<String, String>| {
        if let Some(existing) = plans.get(plan) {
            return existing.clone();
        }
        let logical = quake_contracts::content::create_mount_plan_id(
            "unified",
            &plans.len().to_string(),
        );
        plans.insert(plan.to_string(), logical.clone());
        logical
    };
    let unified_plan_id = plan_for(&original_plan_id, &mut plan_ids);
    for (index, mount) in original_mounts.iter().enumerate() {
        let row = read_mount_row(mount)?;
        if old_to_new.contains_key(&row.id) {
            return Err("Repeated unified mount identity".to_string());
        }
        let new_id = quake_contracts::content::create_mount_id("unified", &index.to_string());
        let new_identity = json!({
            "id": new_id,
            "content": row.content,
            "generation": 0,
        });
        let new_mount = if row.kind == "archive" {
            let format = row.format.clone().unwrap_or_default();
            json!({
                "identity": new_identity,
                "kind": "archive",
                "format": format,
                "archivePath": format!("unified/{}.{}", index, format),
                "archiveDigest": row.archive_digest.clone().unwrap_or_default(),
            })
        } else {
            json!({
                "identity": new_identity,
                "kind": "loose",
                "rootPath": format!("unified/{}", index),
            })
        };
        old_to_new.insert(row.id, new_mount.clone());
        new_mounts.push(new_mount);
    }
    let mount_for = |id: &str| -> Result<Value, String> {
        old_to_new
            .get(id)
            .cloned()
            .ok_or_else(|| "Unified reference uses an undeclared mount".to_string())
    };
    let order = |values: &[Value]| -> Result<Vec<Value>, String> {
        let mut ids = Vec::with_capacity(values.len());
        for value in values {
            let id = quake_persistence::recipe::read_mount_id(
                &SaveReader::with_path(value, "unified.mount-id"),
            )
            .map_err(|e: SaveFormatError| e.message.clone())?;
            ids.push(id);
        }
        let unique: std::collections::HashSet<&String> = ids.iter().collect();
        if unique.len() != ids.len() || ids.len() != old_to_new.len() {
            return Err("Unified mount order must include every mount once".to_string());
        }
        let mut out = Vec::with_capacity(ids.len());
        for id in &ids {
            out.push(mount_for(id)?["identity"]["id"].clone());
        }
        Ok(out)
    };
    let mounts_obj = mounts_value
        .as_object()
        .ok_or_else(|| "expected a unified recipe mounts record".to_string())?;
    let default_order = mounts_obj
        .get("defaultOrder")
        .and_then(|order| order.as_array())
        .ok_or_else(|| "expected a unified default mount order".to_string())?;
    let prefix_orders = mounts_obj
        .get("prefixOrders")
        .and_then(|orders| orders.as_array())
        .ok_or_else(|| "expected a unified prefix mount order".to_string())?;
    let mut new_prefix_orders: Vec<Value> = Vec::with_capacity(prefix_orders.len());
    for entry in prefix_orders {
        let prefix = entry
            .get("prefix")
            .and_then(|prefix| prefix.as_str())
            .ok_or_else(|| "expected a unified prefix order prefix".to_string())?
            .to_string();
        let trimmed = prefix.trim_end_matches('/');
        if !trimmed.is_empty() {
            quake_content::paths::normalize_resource_path(trimmed)?;
        }
        let mounts = entry
            .get("mounts")
            .and_then(|mounts| mounts.as_array())
            .ok_or_else(|| "expected a unified prefix order mounts list".to_string())?;
        new_prefix_orders.push(json!({
            "prefix": prefix,
            "mounts": order(mounts)?,
        }));
    }
    let mut rebind = |resource: &Value| -> Result<Value, String> {
        let provenance_mount_id = SaveReader::with_path(resource, "unified.resource")
            .field("provenance")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .field("mount")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .field("identity")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .field("id")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .string()
            .map_err(|e: SaveFormatError| e.message.clone())?;
        let resolution_plan = SaveReader::with_path(resource, "unified.resource")
            .field("resolution")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .field("plan")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .string()
            .map_err(|e: SaveFormatError| e.message.clone())?;
        let new_plan = plan_for(&resolution_plan, &mut plan_ids);
        rebind_resource(resource, &mount_for(&provenance_mount_id)?, &new_plan)
    };
    let mut normalized = recipe.clone();
    if let Some(object) = normalized.as_object_mut() {
        if let Some(map) = object.get_mut("map").and_then(|map| map.as_object_mut()) {
            if let Some(geometry) = map.get("geometry").cloned() {
                map.insert("geometry".to_string(), rebind(&geometry)?);
            }
        }
        if object.contains_key("resources") {
            let resources = object.get("resources").cloned().unwrap_or(Value::Null);
            let mut rebound = Vec::new();
            if let Some(items) = resources.as_array() {
                for resource in items {
                    rebound.push(rebind(resource)?);
                }
            }
            object.insert("resources".to_string(), Value::Array(rebound));
        }
        if let Some(execution) = object.get_mut("execution").and_then(|execution| execution.as_array_mut()) {
            for module in execution.iter_mut() {
                if module.get("kind").and_then(|kind| kind.as_str()) == Some("typescript") {
                    continue;
                }
                if let Some(artifact) = module.get("artifact").cloned() {
                    // Execution artifacts are resources when present;
                    // `rebindRecipe` leaves typescript modules alone.
                    if artifact.is_object() {
                        let rebound = rebind(&artifact)?;
                        if let Some(object) = module.as_object_mut() {
                            object.insert("artifact".to_string(), rebound);
                        }
                    }
                }
            }
        }
        if let Some(mounts) = object.get_mut("mounts").and_then(|mounts| mounts.as_object_mut()) {
            mounts.insert("id".to_string(), json!(unified_plan_id));
            mounts.insert("mounts".to_string(), Value::Array(new_mounts));
            mounts.insert("defaultOrder".to_string(), Value::Array(order(default_order)?));
            mounts.insert("prefixOrders".to_string(), Value::Array(new_prefix_orders));
        }
    }
    let composition = json!({
        "schemaVersion": 1,
        "recipe": normalized,
        "snapshotSchema": UNIFIED_COMPOSITION_SNAPSHOT_SCHEMA,
        "actorConfigurations": [],
        "sidecars": write_sidecars_value(&checked),
    });
    let (digest, canonical) = composition_digest(&composition)?;
    Ok(UnifiedCompositionIdentity {
        digest,
        canonical,
        recipe: composition["recipe"].clone(),
        sidecars: checked,
    })
}

/// `buildUnifiedComposition` (`unified-content.ts`): the creation
/// leg over observed map sidecars.
pub fn build_unified_composition(
    recipe: &Value,
    sidecars: &[UnifiedMapSidecar],
) -> Result<UnifiedCompositionIdentity, String> {
    create_unified_composition(recipe, sidecars)
}

/// `readUnifiedComposition` (`unified-content.ts`): validate the
/// envelope (`schemaVersion`, snapshot schema, empty actor
/// configurations), re-create from the embedded recipe + sidecars,
/// and require the stored digest to match the re-created identity.
pub fn read_unified_composition(value: &Value) -> Result<UnifiedCompositionIdentity, String> {
    let reader = SaveReader::with_path(value, "unified.composition");
    let composition = reader
        .field("composition")
        .map_err(|e: SaveFormatError| e.message.clone())?;
    composition
        .field("schemaVersion")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .literal_i64(1)
        .map_err(|e: SaveFormatError| e.message.clone())?;
    composition
        .field("snapshotSchema")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .literal_string(UNIFIED_COMPOSITION_SNAPSHOT_SCHEMA)
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let actor_configs = composition
        .field("actorConfigurations")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .raw()
        .ok_or_else(|| "expected a unified actor configurations list".to_string())?
        .clone();
    if actor_configs.as_array().map(|entries| entries.len()).unwrap_or(usize::MAX) != 0 {
        return Err("actor configurations are negotiated by frame".to_string());
    }
    let recipe_value = composition
        .field("recipe")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .raw()
        .ok_or_else(|| "expected a unified recipe".to_string())?
        .clone();
    quake_persistence::recipe::read_recipe(&SaveReader::with_path(&recipe_value, "unified.recipe"))
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let sidecars = read_sidecars_value(
        composition
            .field("sidecars")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .raw()
            .ok_or_else(|| "expected a unified sidecars list".to_string())?,
    )?;
    let identity = create_unified_composition(&recipe_value, &sidecars)?;
    // The parsed recipe must be canonical: re-creating from it must
    // reproduce the offered identity byte-for-byte, and the stored
    // digest must equal the re-created digest.
    let composition_value = composition
        .raw()
        .ok_or_else(|| "expected a unified composition".to_string())?
        .clone();
    let (parsed_digest, _) = composition_digest(&composition_value)?;
    if parsed_digest != identity.digest {
        return Err("noncanonical or mismatched unified composition".to_string());
    }
    let stored = reader
        .field("digest")
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let stored_digest = match stored.raw() {
        Some(Value::String(text)) => text.clone(),
        _ => {
            // Digest stored as a content digest string; read raw text.
            stored
                .string()
                .map_err(|e: SaveFormatError| e.message.clone())?
        }
    };
    if stored_digest != identity.digest {
        return Err("noncanonical or mismatched unified composition".to_string());
    }
    Ok(identity)
}

/// Identity value writer (`{digest, composition}` over checkpoint value).
fn write_identity_value(identity: &UnifiedCompositionIdentity) -> Value {
    json!({
        "digest": identity.digest,
        "composition": {
            "schemaVersion": 1,
            "recipe": identity.recipe,
            "snapshotSchema": UNIFIED_COMPOSITION_SNAPSHOT_SCHEMA,
            "actorConfigurations": [],
            "sidecars": write_sidecars_value(&identity.sidecars),
        }
    })
}

/// `encodeUnifiedComposition` (`unified-content.ts`): checkpoint-value
/// encoding of the canonical identity.
pub fn encode_unified_composition(
    identity: &UnifiedCompositionIdentity,
) -> Result<Vec<u8>, String> {
    // Round-trip through the reader so a malformed struct fails here
    // rather than at the peer.
    let value = write_identity_value(identity);
    read_unified_composition(&value)?;
    encode_checkpoint_value(&value).map_err(|e: SaveFormatError| e.message.clone())
}

/// `decodeUnifiedComposition` (`unified-content.ts`).
pub fn decode_unified_composition(bytes: &[u8]) -> Result<UnifiedCompositionIdentity, String> {
    let value = decode_checkpoint_value(bytes).map_err(|e: SaveFormatError| e.message.clone())?;
    read_unified_composition(&value)
}

/// Installed catalog over `quake-content` mounts (`InstalledCatalog`
/// in `unified-content.ts`): the only seam resolution needs is the
/// mounts installed for one content id.
pub trait UnifiedMountCatalog {
    fn mounts_for(&self, content: &str) -> Result<Vec<quake_content::mount_gate::Mount>, String>;
}

impl UnifiedMountCatalog for quake_content::catalog_index::SyncInstalledCatalog {
    fn mounts_for(&self, content: &str) -> Result<Vec<quake_content::mount_gate::Mount>, String> {
        self.mounts_for(content)
    }
}

/// Mounted unified content (`loadUnifiedContent` in
/// `unified-content.ts`): the locally rebound recipe plus the opened
/// file-backed reader over the local mount plan.
pub struct LoadedUnifiedContent {
    pub recipe: Value,
    pub reader: quake_content::mount_gate::MountedFileReader,
    pub sidecars: Vec<UnifiedMapSidecar>,
}

/// Recipe mount value for a local `mount_gate` mount (inverse of
/// the offered-mount row read).
fn mount_gate_to_recipe_value(
    mount: &quake_content::mount_gate::Mount,
) -> Result<Value, String> {
    match &mount.kind {
        quake_content::mount_gate::MountKind::Archive {
            archive_path,
            archive_digest,
            format,
        } => Ok(json!({
            "identity": {
                "id": mount.identity.id,
                "content": mount.identity.content,
                "generation": mount.identity.generation,
            },
            "kind": "archive",
            "format": format,
            "archivePath": archive_path,
            "archiveDigest": archive_digest,
        })),
        quake_content::mount_gate::MountKind::Loose { root_path } => Ok(json!({
            "identity": {
                "id": mount.identity.id,
                "content": mount.identity.content,
                "generation": mount.identity.generation,
            },
            "kind": "loose",
            "rootPath": root_path,
        })),
    }
}

/// `resolveUnifiedComposition` plan leg (`unified-content.ts`):
/// reconstruct a local mount plan exclusively from installed catalog
/// mounts, preserving the offered precedence (default + prefix
/// orders). Returns the local recipe value (rebound to local mounts)
/// and the gate plan.
pub fn resolve_unified_plan(
    offered: &Value,
    catalog: &dyn UnifiedMountCatalog,
) -> Result<(Value, quake_content::mount_gate::MountPlan), String> {
    let identity = read_unified_composition(offered)?;
    let recipe = &identity.recipe;
    let mounts_reader = SaveReader::with_path(recipe, "unified.recipe")
        .field("mounts")
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let mounts_value = mounts_reader
        .raw()
        .ok_or_else(|| "expected a unified recipe mounts record".to_string())?
        .clone();
    let original_mounts = mounts_value
        .get("mounts")
        .and_then(|mounts| mounts.as_array())
        .ok_or_else(|| "expected a unified recipe mounts list".to_string())?;
    let mut available: std::collections::HashMap<String, Vec<quake_content::mount_gate::Mount>> =
        std::collections::HashMap::new();
    for mount in original_mounts {
        let row = read_mount_row(mount)?;
        if !available.contains_key(&row.content) {
            available.insert(row.content.clone(), catalog.mounts_for(&row.content)?);
        }
    }
    let mut local_mounts: Vec<quake_content::mount_gate::Mount> = Vec::new();
    let mut used: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut by_old_id: std::collections::HashMap<String, quake_content::mount_gate::Mount> =
        std::collections::HashMap::new();
    for mount in original_mounts {
        let row = read_mount_row(mount)?;
        let candidates = available.get(&row.content).cloned().unwrap_or_default();
        let local = candidates
            .iter()
            .find(|candidate| {
                !used.contains(&candidate.identity.id)
                    && candidate.identity.content == row.content
                    && match (&candidate.kind, row.kind.as_str()) {
                        (
                            quake_content::mount_gate::MountKind::Archive { format, archive_digest, .. },
                            "archive",
                        ) => {
                            format == &row.format.clone().unwrap_or_default()
                                && archive_digest
                                    == &row.archive_digest.clone().unwrap_or_default()
                        }
                        (quake_content::mount_gate::MountKind::Loose { .. }, "loose") => true,
                        _ => false,
                    }
            })
            .cloned();
        let Some(local) = local else {
            return Err(format!(
                "Installed content lacks unified mount {}/{}",
                row.content, row.id
            ));
        };
        used.insert(local.identity.id.clone());
        by_old_id.insert(row.id.clone(), local.clone());
        local_mounts.push(local);
    }
    let mount_for = |id: &str| -> Result<quake_content::mount_gate::Mount, String> {
        by_old_id
            .get(id)
            .cloned()
            .ok_or_else(|| "Unknown unified mount".to_string())
    };
    let plan_id = SaveReader::with_path(recipe, "unified.recipe")
        .field("mounts")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .field("id")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .string()
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let mounts_obj = mounts_value
        .as_object()
        .ok_or_else(|| "expected a unified recipe mounts record".to_string())?;
    let map_orders = |values: &[Value]| -> Result<Vec<String>, String> {
        let mut out = Vec::with_capacity(values.len());
        for value in values {
            let id = quake_persistence::recipe::read_mount_id(
                &SaveReader::with_path(value, "unified.mount-id"),
            )
            .map_err(|e: SaveFormatError| e.message.clone())?;
            out.push(mount_for(&id)?.identity.id);
        }
        Ok(out)
    };
    let default_order = mounts_obj
        .get("defaultOrder")
        .and_then(|order| order.as_array())
        .ok_or_else(|| "expected a unified default mount order".to_string())?;
    let prefix_orders = mounts_obj
        .get("prefixOrders")
        .and_then(|orders| orders.as_array())
        .ok_or_else(|| "expected a unified prefix mount order".to_string())?;
    let mut gate_prefix_orders: Vec<quake_content::mount_gate::PrefixOrder> = Vec::new();
    for entry in prefix_orders {
        let prefix = entry
            .get("prefix")
            .and_then(|prefix| prefix.as_str())
            .ok_or_else(|| "expected a unified prefix order prefix".to_string())?
            .to_string();
        let mounts = entry
            .get("mounts")
            .and_then(|mounts| mounts.as_array())
            .ok_or_else(|| "expected a unified prefix order mounts list".to_string())?;
        gate_prefix_orders.push(quake_content::mount_gate::PrefixOrder {
            prefix,
            mounts: map_orders(mounts)?,
        });
    }
    let gate_plan = quake_content::mount_gate::MountPlan {
        id: plan_id.clone(),
        mounts: local_mounts.clone(),
        default_order: map_orders(default_order)?,
        prefix_orders: gate_prefix_orders,
    };
    quake_content::mount_gate::resolve_mount_plan(
        &gate_plan,
        &quake_content::mount_gate::MountOptions::default(),
    )?;
    // Local recipe: same precedence, local mounts in place of the
    // offered (unified) mounts.
    let mut local_recipe = recipe.clone();
    if let Some(object) = local_recipe.as_object_mut() {
        if let Some(mounts) = object.get_mut("mounts").and_then(|mounts| mounts.as_object_mut()) {
            let mut local_values: Vec<Value> = Vec::with_capacity(local_mounts.len());
            for mount in &local_mounts {
                local_values.push(mount_gate_to_recipe_value(mount)?);
            }
            mounts.insert("id".to_string(), json!(plan_id));
            mounts.insert("mounts".to_string(), Value::Array(local_values));
            mounts.insert("defaultOrder".to_string(), json!(map_orders(default_order)?));
            let mut recipe_prefix: Vec<Value> = Vec::with_capacity(prefix_orders.len());
            for entry in prefix_orders {
                let prefix = entry
                    .get("prefix")
                    .and_then(|prefix| prefix.as_str())
                    .unwrap_or("")
                    .to_string();
                let mounts = entry
                    .get("mounts")
                    .and_then(|mounts| mounts.as_array())
                    .ok_or_else(|| "expected a unified prefix order mounts list".to_string())?;
                recipe_prefix.push(json!({
                    "prefix": prefix,
                    "mounts": map_orders(mounts)?,
                }));
            }
            mounts.insert("prefixOrders".to_string(), Value::Array(recipe_prefix));
        }
    }
    // Rebind every resource to its local mount (plan stays offered).
    let rebind_local = |resource: &Value| -> Result<Value, String> {
        let mount_id = SaveReader::with_path(resource, "unified.resource")
            .field("provenance")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .field("mount")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .field("identity")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .field("id")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .string()
            .map_err(|e: SaveFormatError| e.message.clone())?;
        let local = mount_for(&mount_id)?;
        rebind_resource(resource, &mount_gate_to_recipe_value(&local)?, &plan_id)
    };
    if let Some(object) = local_recipe.as_object_mut() {
        if let Some(map) = object.get_mut("map").and_then(|map| map.as_object_mut()) {
            if let Some(geometry) = map.get("geometry").cloned() {
                map.insert("geometry".to_string(), rebind_local(&geometry)?);
            }
        }
        if object.contains_key("resources") {
            let resources = object.get("resources").cloned().unwrap_or(Value::Null);
            let mut rebound = Vec::new();
            if let Some(items) = resources.as_array() {
                for resource in items {
                    rebound.push(rebind_local(resource)?);
                }
            }
            object.insert("resources".to_string(), Value::Array(rebound));
        }
        if let Some(execution) = object
            .get_mut("execution")
            .and_then(|execution| execution.as_array_mut())
        {
            for module in execution.iter_mut() {
                if module.get("kind").and_then(|kind| kind.as_str()) == Some("typescript") {
                    continue;
                }
                if let Some(artifact) = module.get("artifact").cloned() {
                    if artifact.is_object() {
                        let rebound = rebind_local(&artifact)?;
                        if let Some(object) = module.as_object_mut() {
                            object.insert("artifact".to_string(), rebound);
                        }
                    }
                }
            }
        }
    }
    Ok((local_recipe, gate_plan))
}

/// `resolveUnifiedComposition` (`unified-content.ts`): resolve the
/// offered identity against locally installed mounts, verify every
/// referenced resource through the opened mount plan (precedence
/// preserved), and require the local recipe to re-create the offered
/// digest.
pub fn resolve_unified_composition(
    offered: &Value,
    catalog: &dyn UnifiedMountCatalog,
    cache: &mut quake_content::mount_gate::DigestCache,
) -> Result<Value, String> {
    let (local_recipe, plan) = resolve_unified_plan(offered, catalog)?;
    let mut reader = quake_content::mount_gate::MountedFileReader::open_plan(
        plan.clone(),
        quake_content::mount_gate::MountOptions::default(),
        cache,
    )?;
    let offered_identity = read_unified_composition(offered)?;
    let references: Vec<Value> = {
        let mut out = Vec::new();
        if let Some(geometry) = local_recipe.get("map").and_then(|map| map.get("geometry")) {
            out.push(geometry.clone());
        }
        if let Some(resources) = local_recipe.get("resources").and_then(|resources| resources.as_array()) {
            out.extend(resources.iter().cloned());
        }
        if let Some(execution) = local_recipe.get("execution").and_then(|execution| execution.as_array()) {
            for module in execution {
                if module.get("kind").and_then(|kind| kind.as_str()) == Some("typescript") {
                    continue;
                }
                if let Some(artifact) = module.get("artifact") {
                    out.push(artifact.clone());
                }
            }
        }
        out
    };
    let mut seen: std::collections::HashMap<String, ()> = std::collections::HashMap::new();
    for resource in &references {
        let requested_path = SaveReader::with_path(resource, "unified.resource")
            .field("requestedPath")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .string()
            .map_err(|e: SaveFormatError| e.message.clone())?;
        let id = SaveReader::with_path(resource, "unified.resource")
            .field("id")
            .map_err(|e: SaveFormatError| e.message.clone())?
            .string()
            .map_err(|e: SaveFormatError| e.message.clone())?;
        if seen.contains_key(&id) {
            continue;
        }
        seen.insert(id.clone(), ());
        // Verify the bytes resolve through the local plane (`openMountPlan.read`).
        let opened = reader.open(&requested_path)?;
        let Some(opened) = opened else {
            return Err(format!(
                "Unified resource is absent or differs: {}",
                requested_path
            ));
        };
        let resolution = &opened.reference.resolution;
        match resolution {
            quake_contracts::content::ResourceResolution::DefaultOrder { plan: rplan, rank }
            | quake_contracts::content::ResourceResolution::PrefixOrder { plan: rplan, rank, .. } => {
                if *rplan == plan.id.as_str() {
                    let resolved = reader.resolve(&requested_path)?;
                    if resolved.as_ref().map(|value| value.id.as_str()) != Some(opened.reference.id.as_str()) {
                        return Err(format!(
                            "Unified resource precedence differs: {}",
                            requested_path
                        ));
                    }
                } else if (*rank as usize) >= plan.mounts.len() {
                    return Err("Unified resource precedence is outside its mount plan".to_string());
                }
            }
            quake_contracts::content::ResourceResolution::Link { .. } => {}
        }
        let _ = opened;
    }
    let _ = reader;
    if create_unified_composition(&local_recipe, &offered_identity.sidecars)?.digest
        != offered_identity.digest
    {
        return Err("Local unified recipe differs from admitted composition".to_string());
    }
    Ok(local_recipe)
}



/// Unified resource key from a resolved mount reference
/// (`resourceKey` in `unified-content.ts`).
fn resource_key_from_resolved(
    reference: &quake_content::mount_gate::ResolvedResource,
) -> UnifiedResourceKey {
    let content = match &reference.provenance {
        quake_contracts::content::ResourceProvenance::Archive { mount, .. } => mount.content.clone(),
        quake_contracts::content::ResourceProvenance::Loose { mount, .. } => mount.content.clone(),
    };
    UnifiedResourceKey {
        content,
        path: reference.requested_path.clone(),
        digest: reference.digest.clone(),
        byte_length: reference.byte_length,
    }
}

/// One map sidecar observed through opened mounts
/// (`ApplicationMapSidecar` in `content.ts`): the resource is
/// `None` when the sidecar file is absent from the mounts.
fn observed_sidecar(
    reader: &mut quake_content::mount_gate::MountedFileReader,
    content: &str,
    path: &str,
) -> Result<UnifiedMapSidecar, String> {
    let opened = reader.open(path)?;
    let resource = opened.as_ref().map(|opened| resource_key_from_resolved(&opened.reference));
    Ok(UnifiedMapSidecar {
        content: content.to_string(),
        path: path.to_string(),
        resource,
    })
}

/// `.bsp` suffix replace (`map.replace(/\.bsp$/, ...)` in `content.ts`):
/// a non-suffix path is left unchanged.
fn bsp_with_suffix(map: &str, suffix: &str) -> String {
    match map.strip_suffix(".bsp") {
        Some(stripped) => format!("{stripped}{suffix}"),
        None => map.to_string(),
    }
}

/// `observedSidecars` (`unified-content.ts`) over real mounts: read the
/// map geometry bytes through the reader (whose mounts came from the
/// installed catalog via `resolve_unified_plan`), classify the BSP,
/// and open every map sidecar through the same mounts. Q1 maps carry
/// `.ent`/`.lit` sidecars, Q2 maps carry one `textures/*.mat` per
/// distinct texture name, Q3 maps carry none. Sidecars are sorted by
/// path (`loadApplicationContent` in `content.ts`).
pub fn observed_map_sidecars(
    reader: &mut quake_content::mount_gate::MountedFileReader,
    recipe: &Value,
) -> Result<Vec<UnifiedMapSidecar>, String> {
    let recipe_reader = SaveReader::with_path(recipe, "unified.recipe");
    let map_reader = recipe_reader
        .field("map")
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let geometry_content = quake_persistence::recipe::read_content_id(
        &map_reader
            .field("geometryContent")
            .map_err(|e: SaveFormatError| e.message.clone())?,
    )
    .map_err(|e: SaveFormatError| e.message.clone())?;
    let map = map_reader
        .field("geometry")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .field("requestedPath")
        .map_err(|e: SaveFormatError| e.message.clone())?
        .string()
        .map_err(|e: SaveFormatError| e.message.clone())?;
    let bytes = reader.read_path(&map)?;
    let kind = quake_formats::classify_bsp(&bytes)?;
    let mut sidecars: Vec<UnifiedMapSidecar> = Vec::new();
    match kind {
        quake_formats::BspKind::Q1 => {
            for suffix in [".ent", ".lit"] {
                sidecars.push(observed_sidecar(reader, &geometry_content, &bsp_with_suffix(&map, suffix))?);
            }
        }
        quake_formats::BspKind::Q2 => {
            let decoded = quake_formats::q2_map::read_q2_bsp(&bytes, &map)?;
            let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
            let mut paths: Vec<String> = Vec::new();
            for texture in &decoded.texture_info {
                let path = format!("textures/{}.mat", texture.name);
                if seen.insert(path.clone()) {
                    paths.push(path);
                }
            }
            for path in &paths {
                sidecars.push(observed_sidecar(reader, &geometry_content, path)?);
            }
        }
        quake_formats::BspKind::Q3 => {}
    }
    sidecars.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(sidecars)
}

/// `buildUnifiedComposition` (`unified-content.ts`) executing over
/// opened mounts: observe the map sidecars with real catalog reads,
/// then create the identity from the local recipe.
pub fn build_unified_composition_from_mounts(
    recipe: &Value,
    reader: &mut quake_content::mount_gate::MountedFileReader,
) -> Result<UnifiedCompositionIdentity, String> {
    let sidecars = observed_map_sidecars(reader, recipe)?;
    create_unified_composition(recipe, &sidecars)
}

/// `loadUnifiedContent` (`unified-content.ts`): resolve and open the
/// unified content, then require the observed sidecars to reproduce
/// the offered digest (the authoritative-world check). The observed
/// sidecars come from real catalog reads over the locally resolved
/// mounts (`observed_map_sidecars`), not from the offered identity.
pub fn load_unified_content(
    offered: &Value,
    catalog: &dyn UnifiedMountCatalog,
    cache: &mut quake_content::mount_gate::DigestCache,
) -> Result<LoadedUnifiedContent, String> {
    let local_recipe = resolve_unified_composition(offered, catalog, cache)?;
    let offered_identity = read_unified_composition(offered)?;
    let (_, plan) = resolve_unified_plan(offered, catalog)?;
    let mut reader = quake_content::mount_gate::MountedFileReader::open_plan(
        plan,
        quake_content::mount_gate::MountOptions::default(),
        cache,
    )?;
    let sidecars = observed_map_sidecars(&mut reader, &local_recipe)?;
    if create_unified_composition(&local_recipe, &sidecars)?.digest != offered_identity.digest {
        return Err("Unified map sidecars differ from the authoritative world".to_string());
    }
    Ok(LoadedUnifiedContent {
        recipe: local_recipe,
        reader,
        sidecars,
    })
}

/// `resolveUnifiedResource` (`unified-content.ts`): resolve one wire
/// resource key through locally opened content, verifying content,
/// digest and byte length.
pub fn resolve_unified_resource(
    reader: &mut quake_content::mount_gate::MountedFileReader,
    key: &UnifiedResourceKey,
) -> Result<quake_content::mount_gate::OpenedResource, String> {
    unified_path(&key.path)?;
    let opened = reader.open(&key.path)?;
    let Some(opened) = opened else {
        return Err(format!(
            "Unified resource is absent or differs: {}/{}",
            key.content, key.path
        ));
    };
    let provenance_content = match &opened.reference.provenance {
        quake_contracts::content::ResourceProvenance::Archive { mount, .. } => mount.content.clone(),
        quake_contracts::content::ResourceProvenance::Loose { mount, .. } => mount.content.clone(),
    };
    if provenance_content != key.content
        || opened.reference.digest != key.digest
        || opened.reference.byte_length != key.byte_length
    {
        return Err(format!(
            "Unified resource is absent or differs: {}/{}",
            key.content, key.path
        ));
    }
    Ok(opened)
}

#[cfg(test)]
mod event_tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::session::{
        EventAudience, MusicEvent, SimulationEvent, SimulationPresentation,
        SimulationPresentationEvent,
    };
    use quake_contracts::time::SourceTime;

    fn test_event(sequence: i64) -> SimulationPresentation {
        SimulationPresentation {
            sequence,
            content: quake_contracts::content::create_content_id(
                quake_contracts::content::GameFamily::Q1,
                "classic",
                "id1",
                "test",
            ),
            seconds: 1.5,
            owner: None,
            recipient: None,
            source_entity: None,
            event: SimulationPresentationEvent::Music {
                event: MusicEvent::CdTrack { track: 3.0 },
            },
        }
    }

    #[test]
    fn event_envelope_round_trip() {
        let owner = create_identity_owner("events");
        let events = vec![test_event(1), test_event(2)];
        let mut dropped: Option<usize> = None;
        let bytes = encode_unified_presentation_events_host(&events, &mut dropped).unwrap();
        assert_eq!(dropped, None);
        let decoded = decode_unified_presentation_events_host(&bytes, &owner).unwrap();
        assert_eq!(decoded.len(), 2);
        assert_eq!(presentation_event_kind(&decoded[0].event), "music");
        assert!(is_presentation_event_kind("q1"));
        assert!(!is_presentation_event_kind("bogus"));
    }

    #[test]
    fn event_envelope_caps() {
        let owner = create_identity_owner("events");
        let too_many = vec![test_event(1); UNIFIED_EVENT_MAX_COUNT + 1];
        let mut dropped: Option<usize> = None;
        assert!(encode_unified_presentation_events_host(&too_many, &mut dropped).is_err());
        let oversize = vec![0u8; UNIFIED_EVENT_MAX_BYTES + 1];
        assert!(decode_unified_presentation_events_host(&oversize, &owner).is_err());
    }

    #[test]
    fn simulation_event_writer_round_trip() {
        let owner = create_identity_owner("events");
        let event = SimulationEvent {
            sequence: 7,
            time: SourceTime::seconds(2.0),
            audience: EventAudience::World,
            payload: quake_contracts::session::SimulationEventPayload::Sound {
                resource: format!("resource:unified:{}", "a".repeat(64)),
                actor: None,
                origin: Vec3 {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                },
                channel: 0.0,
                volume: 1.0,
                attenuation: 1.0,
            },
        };
        let written = write_unified_simulation_event_host(&event);
        let read = read_unified_simulation_event_host(&written, &owner).unwrap();
        assert_eq!(read.sequence, 7);
        assert_eq!(read.payload, event.payload);
    }

    #[test]
    fn prediction_envelope_gates() {
        let owner = create_identity_owner("prediction");
        let (state, profile) = prediction_fixtures();
        assert!(check_prediction_kinds(&state, &profile).is_ok());
        let projection = UnifiedPredictionProjection {
            actor: owner.actor(1, 1),
            sequence: 3,
            command_time_milliseconds: 100.0,
            state: state.clone(),
            profile: profile.clone(),
            arsenal: ArsenalState {
                provider: "q3:base".to_string(),
                active_weapon: None,
                state: WeaponState::Q3 {
                    source_weapon: 2,
                    state: 0,
                    time_milliseconds: 0,
                },
                ammo: Vec::new(),
            },
            animation: ActorAnimationState {
                provider: "q3:base".to_string(),
                state: AnimationState::Q3 {
                    legs: 1,
                    torso: 2,
                    legs_timer_milliseconds: 0,
                    torso_timer_milliseconds: 0,
                },
            },
            standing_bounds: Bounds {
                min: Vec3 {
                    x: -16.0,
                    y: -16.0,
                    z: -24.0,
                },
                max: Vec3 {
                    x: 16.0,
                    y: 16.0,
                    z: 32.0,
                },
            },
            standing_view_height: 26.0,
            bounds: Bounds {
                min: Vec3 {
                    x: -16.0,
                    y: -16.0,
                    z: -24.0,
                },
                max: Vec3 {
                    x: 16.0,
                    y: 16.0,
                    z: 32.0,
                },
            },
            view_angles: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            view_height: 26.0,
            view_offset: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 26.0,
            },
            environment: PredictionEnvironment {
                health: 100.0,
                flight: false,
                haste: false,
                invulnerable: false,
                gravity_multiplier: 1.0,
                client_outputs: None,
            },
            contact: None,
            collisions: Vec::new(),
        };
        let bytes = encode_unified_prediction(&projection).unwrap();
        let value = decode_unified_prediction_envelope(&bytes, &owner).unwrap();
        assert_eq!(value["schema"], UNIFIED_PREDICTION_SCHEMA);
        assert!(decode_unified_prediction_profile_gate(&value, &owner).is_ok());
        // Kind mismatch fails the envelope gate.
        let mut bad = value.clone();
        bad["state"]["kind"] = json!("q2-classic");
        assert!(decode_unified_prediction_profile_gate(&bad, &owner).is_err());
    }

    fn prediction_fixtures() -> (MovementState, MovementProfile) {
        use quake_contracts::movement::{Q3MovementProfile, Q3MovementState, Q3Product};
        let state = MovementState::Q3(Q3MovementState {
            command_time_milliseconds: 0,
            movement_type: 0,
            bob_cycle: 0,
            movement_flags: 0,
            movement_time_milliseconds: 0,
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            velocity: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            gravity: 800.0,
            speed: 0,
            delta_angle_words: [0, 0, 0],
            movement_direction: 0,
            grapple_point: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            flags: 0,
            view_angles: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            view_height: 26.0,
            ground: TraceHit::None,
            predictable_event_sequence: 0,
            jump_pad: None,
            movement_frame: 0,
            jump_pad_frame: 0,
        });
        let profile = MovementProfile::Q3(Q3MovementProfile {
            fields: MovementProfileFields {
                id: "q3:base".to_string(),
                clock: ClockProfile::Q3 {
                    server_frame_milliseconds: 50,
                    fixed_movement_milliseconds: None,
                    maximum_command_milliseconds: 200,
                },
                numeric: NumericProfile::q3_binary32(),
            },
            product: Q3Product::Baseq3,
            fixed_milliseconds: None,
            no_footsteps: false,
            ladders: None,
        });
        (state, profile)
    }
}
