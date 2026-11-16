// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified presentation audience filter.
//! Port of `unifiedPresentationFor` from
//! `src/app/bootstrap/simulation/network-unified.ts`: audience
//! projection does not execute server actions or expose another seat's
//! private UI.

use quake_contracts::identity::{ActorId, ClientId};
use quake_contracts::session::{
    Q1AddonEvent, Q1CompositionEvent, Q1Event, Q2CompositionEvent, Q2CtfEvent, Q2PlayerEvent,
    Q2PresentationEvent, Q2RereleaseEvent, Q2WeaponEvent, Q3SourceEvent, SimulationPresentation,
    SimulationPresentationEvent,
};

fn own(actor: &ActorId, target: Option<&ActorId>) -> bool {
    target.is_none_or(|target| target.equals(actor))
}

fn q1_composition_actor(event: &Q1CompositionEvent) -> Option<&ActorId> {
    match event {
        Q1CompositionEvent::SourceLog { actor, .. }
        | Q1CompositionEvent::ClientLeft { actor, .. }
        | Q1CompositionEvent::CtfStatus { actor, .. }
        | Q1CompositionEvent::Prompt { actor, .. }
        | Q1CompositionEvent::ClearPrompt { actor } => Some(actor),
        Q1CompositionEvent::Client { client } => Some(&client.actor),
        _ => None,
    }
}

fn q1_addon_player(event: &Q1AddonEvent) -> Option<Option<&ActorId>> {
    match event {
        Q1AddonEvent::RuneCollected { player, .. } => Some(Some(player)),
        Q1AddonEvent::Fog { player, .. } => Some(player.as_ref()),
        Q1AddonEvent::PunchAngle { player, .. } | Q1AddonEvent::ViewRoll { player, .. } => Some(Some(player)),
        _ => None,
    }
}

/// `unifiedPresentationFor`.
pub fn unified_presentation_for(
    actor: &ActorId,
    client: &ClientId,
    value: &SimulationPresentation,
) -> bool {
    if let Some(recipient) = &value.recipient {
        if !recipient.equals(actor) {
            return false;
        }
    }
    match &value.event {
        SimulationPresentationEvent::PresentationOwner { .. }
        | SimulationPresentationEvent::DebugGraph { .. }
        | SimulationPresentationEvent::Q3Character { .. }
        | SimulationPresentationEvent::Music { .. }
        | SimulationPresentationEvent::Q1Level { .. }
        | SimulationPresentationEvent::Q1Session { .. }
        | SimulationPresentationEvent::Q1Sky { .. }
        | SimulationPresentationEvent::Q1Client { .. } => true,
        SimulationPresentationEvent::ViewReset { actor: target, .. } => own(actor, Some(target)),
        SimulationPresentationEvent::Q1Fog { event } => own(actor, event.player.as_ref()),
        SimulationPresentationEvent::Q1 { event } => match event {
            Q1Event::ServerCommand { .. } => false,
            Q1Event::Message { player, .. }
            | Q1Event::Camera { player, .. }
            | Q1Event::Weapon { player, .. }
            | Q1Event::TeleportPlayer { player, .. }
            | Q1Event::Powerup { player, .. } => own(actor, Some(player)),
            Q1Event::Achievement { player, .. } => own(actor, player.as_ref()),
            _ => true,
        },
        SimulationPresentationEvent::Q1Composition { event } => match event {
            Q1CompositionEvent::SourceLog { .. } | Q1CompositionEvent::DeveloperMessage { .. } => false,
            Q1CompositionEvent::Addon { event } => match q1_addon_player(event) {
                Some(target) => own(actor, target),
                None if matches!(event, Q1AddonEvent::DeveloperMessage { .. }) => false,
                None => true,
            },
            Q1CompositionEvent::CtfStatus { actor: target, .. }
            | Q1CompositionEvent::Prompt { actor: target, .. }
            | Q1CompositionEvent::ClearPrompt { actor: target } => own(actor, Some(target)),
            Q1CompositionEvent::Client { .. }
            | Q1CompositionEvent::ClientLeft { .. }
            | Q1CompositionEvent::CtfCapture { .. }
            | Q1CompositionEvent::LevelPresentation { .. } => {
                let _ = q1_composition_actor(event);
                true
            }
        },
        SimulationPresentationEvent::Q2 { event } => match event {
            Q2PresentationEvent::Pickup { player, .. } => own(actor, Some(player)),
            Q2PresentationEvent::Centerprint { actor: target, .. }
            | Q2PresentationEvent::DamageIndicator { actor: target, .. } => own(actor, Some(target)),
            Q2PresentationEvent::Print { actor: target, .. } => own(actor, target.as_ref()),
            _ => true,
        },
        SimulationPresentationEvent::Q2Player { event } => match event {
            Q2PlayerEvent::Stufftext { .. } | Q2PlayerEvent::LoadMenu { .. } | Q2PlayerEvent::Trail { .. } => false,
            Q2PlayerEvent::Userinfo { .. } => true,
            Q2PlayerEvent::Print { target, .. } => own(actor, target.as_ref()),
            Q2PlayerEvent::View { actor: target, .. }
            | Q2PlayerEvent::Scoreboard { actor: target, .. }
            | Q2PlayerEvent::Inventory { actor: target, .. }
            | Q2PlayerEvent::Help { actor: target, .. }
            | Q2PlayerEvent::Chase { actor: target, .. } => own(actor, Some(target)),
        },
        SimulationPresentationEvent::Q2Composition { event } => match event {
            Q2CompositionEvent::Kick { .. } => false,
            Q2CompositionEvent::MissionpackEntity { .. } => true,
            Q2CompositionEvent::MissionpackPlayer { event } => own(actor, Some(match event {
                quake_contracts::session::Q2MissionPackPlayerEffect::TrackerPain { actor, .. }
                | quake_contracts::session::Q2MissionPackPlayerEffect::NukeBlind { actor, .. }
                | quake_contracts::session::Q2MissionPackPlayerEffect::Ir { actor, .. } => actor,
                quake_contracts::session::Q2MissionPackPlayerEffect::SphereCamera { actor, .. } => actor,
            })),
            Q2CompositionEvent::GrapplePrediction { actor: target, .. } => own(actor, Some(target)),
            Q2CompositionEvent::Ctf { event } => match event {
                Q2CtfEvent::GrappleCable { .. } | Q2CtfEvent::MatchStatus { .. } => true,
                Q2CtfEvent::Scoreboard { actor: target, .. }
                | Q2CtfEvent::Hud { actor: target, .. }
                | Q2CtfEvent::Menu { actor: target, .. }
                | Q2CtfEvent::AdminSettings { actor: target, .. } => own(actor, Some(target)),
            },
            Q2CompositionEvent::Lmctf { event } => {
                use quake_contracts::session::LmctfEvent;
                match event {
                    LmctfEvent::ScoreLog { .. } => false,
                    LmctfEvent::GrappleCable { .. } => true,
                    LmctfEvent::Menu { actor: target, .. }
                    | LmctfEvent::Scoreboard { actor: target, .. }
                    | LmctfEvent::Hud { actor: target, .. } => own(actor, Some(target)),
                }
            }
        },
        SimulationPresentationEvent::Q2Rerelease { event } => match event {
            Q2RereleaseEvent::Autosave | Q2RereleaseEvent::RestartLevel { .. } => false,
            Q2RereleaseEvent::Alpha { .. }
            | Q2RereleaseEvent::DynamicLight { .. }
            | Q2RereleaseEvent::PlayerDogtag { .. }
            | Q2RereleaseEvent::Flashlight { .. } => true,
            Q2RereleaseEvent::LocalizedPrint { actor: target, .. } => own(actor, target.as_ref()),
            Q2RereleaseEvent::MissionObjective { actor: target, .. }
            | Q2RereleaseEvent::MissionStatus { actor: target, .. }
            | Q2RereleaseEvent::ScreenBlend { actor: target, .. }
            | Q2RereleaseEvent::HelpComputer { actor: target, .. }
            | Q2RereleaseEvent::Fog { actor: target, .. }
            | Q2RereleaseEvent::Poi { actor: target, .. }
            | Q2RereleaseEvent::RemovePoi { actor: target, .. }
            | Q2RereleaseEvent::KeyedPoi { actor: target, .. }
            | Q2RereleaseEvent::DirectionalDamage { actor: target, .. }
            | Q2RereleaseEvent::HelpPath { actor: target, .. }
            | Q2RereleaseEvent::CoopRespawn { actor: target, .. }
            | Q2RereleaseEvent::Healthbar { actor: target, .. }
            | Q2RereleaseEvent::ItemVisibility { actor: target, .. } => own(actor, Some(target)),
            Q2RereleaseEvent::DebugShapes { .. }
            | Q2RereleaseEvent::WorldText { .. }
            | Q2RereleaseEvent::EndOfUnit { .. }
            | Q2RereleaseEvent::Story { .. }
            | Q2RereleaseEvent::Achievement { .. }
            | Q2RereleaseEvent::Sky { .. } => true,
        },
        SimulationPresentationEvent::Q3Source { event } => match event {
            Q3SourceEvent::ConsoleCommand { .. } | Q3SourceEvent::DropClient { .. } | Q3SourceEvent::Log { .. } => false,
            Q3SourceEvent::ServerCommand { client: target, .. } => *target < 0.0 || *target as u32 == client.slot(),
            _ => true,
        },
        SimulationPresentationEvent::Q2Weapon { event } => match event {
            Q2WeaponEvent::ViewWeapon { actor: target, .. } => own(actor, Some(target)),
            _ => true,
        },
    }
}

// ---------------------------------------------------------------------------
// Unified host projection helpers. Ports of `createUnifiedApplicationServerHost`
// pieces in `src/app/bootstrap/simulation/network-unified.ts` that do not
// depend on the authoritative simulation (input bounds, audience gating,
// resource keys, frame assembly).

use quake_contracts::protocol::{UnifiedUserCommand, UserCommand};
use quake_contracts::session::{EventAudience, NetworkEvent, SimulationEvent, SimulationEventPayload};
use quake_network::unified_resource::unified_resource_id;

/// `UserCommand` → `UnifiedUserCommand` (identical payload structs,
// different host enums).
pub fn to_unified(command: &UserCommand) -> UnifiedUserCommand {
    match command {
        UserCommand::Q1Netquake(value) => UnifiedUserCommand::Q1Netquake(value.clone()),
        UserCommand::Q1Quakeworld(value) => UnifiedUserCommand::Q1Quakeworld(value.clone()),
        UserCommand::Q2Classic(value) => UnifiedUserCommand::Q2Classic(value.clone()),
        UserCommand::Q2Rerelease(value) => UnifiedUserCommand::Q2Rerelease(value.clone()),
        UserCommand::Q3(value) => UnifiedUserCommand::Q3(value.clone()),
    }
}

/// `unifiedCommandInBounds` (`unified-control.ts`).
pub fn command_in_bounds(command: &UserCommand) -> bool {
    quake_contracts::protocol::unified_command_in_bounds(&to_unified(command))
}

/// `input` sequence guard (`createUnifiedApplicationServerHost.input`).
pub fn input_sequence_valid(sequence: f64) -> bool {
    sequence.is_finite()
        && sequence >= 0.0
        && sequence.fract() == 0.0
        && sequence <= 9_007_199_254_740_991.0
}

/// `permitted` (`network-unified.ts`): seat-scoped events never leave the
/// host; client-scoped events only reach their owner; transition/damage
/// simulation payloads and command/disconnect messages are host-only.
pub fn event_permitted(client: &ClientId, event: &SimulationEvent) -> bool {
    match &event.audience {
        EventAudience::Seat { .. } => return false,
        EventAudience::Client { client: target } => {
            if target != client {
                return false;
            }
        }
        EventAudience::World => {}
    }
    match &event.payload {
        SimulationEventPayload::Transition { .. } | SimulationEventPayload::Damage { .. } => false,
        SimulationEventPayload::Sound { .. } => true,
        SimulationEventPayload::Message { event, .. } => match event {
            NetworkEvent::CommandText { .. } | NetworkEvent::Disconnect { .. } => false,
            _ => true,
        },
    }
}

/// `UnifiedResourceKey` (`unified-frame-codec.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnifiedResourceKey {
    pub content: String,
    pub path: String,
    pub digest: String,
    pub byte_length: i64,
}

fn valid_resource_path(path: &str) -> bool {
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

/// Resource key construction (`unified-control.ts` `key` validation).
pub fn resource_key(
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
    if valid_resource_path(&key.path) {
        Ok(key)
    } else {
        Err("invalid resource member".to_string())
    }
}

/// `unifiedResourceId` (`unified-content.ts`).
pub fn resource_id(key: &UnifiedResourceKey) -> Result<String, String> {
    unified_resource_id(&key.content, &key.path, &key.digest, key.byte_length)
}

/// `presentationEvents` (`network-unified.ts`): audience-filter, then
/// redact the Q3 server-command client index and Q1 client userinfo.
pub fn redact_presentation_events(
    actor: &ActorId,
    client: &ClientId,
    events: &[SimulationPresentation],
) -> Vec<SimulationPresentation> {
    events
        .iter()
        .filter(|value| unified_presentation_for(actor, client, value))
        .map(|value| match &value.event {
            SimulationPresentationEvent::Q3Source {
                event: Q3SourceEvent::ServerCommand { text, .. },
            } => {
                let mut copy = value.clone();
                copy.event = SimulationPresentationEvent::Q3Source {
                    event: Q3SourceEvent::ServerCommand {
                        client: -1.0,
                        text: text.clone(),
                    },
                };
                copy
            }
            SimulationPresentationEvent::Q1Composition {
                event: Q1CompositionEvent::Client { client: snapshot },
            } => {
                let mut copy = value.clone();
                let mut snapshot = snapshot.clone();
                snapshot.userinfo = Vec::new();
                copy.event = SimulationPresentationEvent::Q1Composition {
                    event: Q1CompositionEvent::Client { client: snapshot },
                };
                copy
            }
            _ => value.clone(),
        })
        .collect()
}

/// `UnifiedPresentationFrame` (`unified-types.ts`): the per-player
/// projection carried by every unified exchange. Component, prediction,
/// model, character and world-text projections are simulation-owned in
/// TS; here they travel as audience-filtered presentation events.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedPresentationFrame {
    pub epoch: u32,
    pub acknowledged_input: f64,
    pub frame: u64,
    pub events: Vec<SimulationEvent>,
    pub presentations: Vec<SimulationPresentation>,
}

/// `frame` (`network-unified.ts`): filter simulation events by audience,
/// filter and redact presentation events.
pub fn assemble_frame(
    actor: &ActorId,
    client: &ClientId,
    epoch: u32,
    acknowledged_input: f64,
    frame: u64,
    output_events: &[SimulationEvent],
    presentation_events: &[SimulationPresentation],
) -> UnifiedPresentationFrame {
    UnifiedPresentationFrame {
        epoch,
        acknowledged_input,
        frame,
        events: output_events
            .iter()
            .filter(|event| event_permitted(client, event))
            .cloned()
            .collect(),
        presentations: redact_presentation_events(actor, client, presentation_events),
    }
}

// ---------------------------------------------------------------------------
// Unified-frame-codec byte codec (deflate + scene-entity encode).
// Port of `unified-frame-codec.ts` `encodeUnifiedFrame` / `decodeUnifiedFrame`:
// checkpoint value (schema `qts-unified-frame`, version 10) is DEFLATE-raw
// compressed; a 32 MiB checkpoint / 4 MiB channel limit is enforced and
// scene entities are encoded with the resource-key validation from the TS
// `encodeEntity`/`readEntity` legs. The value-only `assemble_frame` above
// stays as the projection; this layer is the wire encoding.
// ---------------------------------------------------------------------------

pub const UNIFIED_FRAME_SCHEMA: &str = "qts-unified-frame";
pub const UNIFIED_FRAME_VERSION: i64 = 10;
pub const UNIFIED_FRAME_MAX_VALUE: usize = 32 * 1024 * 1024;
pub const UNIFIED_FRAME_MAX_CHANNEL: usize = 4 * 1024 * 1024;

/// Encode a scene entity for the wire (`encodeEntity` subset): actor wire
/// form, resource key, brush model, transform and pose. `actor` is
/// `Some` when the entity is bound to a simulation actor.
#[derive(Clone, Debug, PartialEq)]
pub struct EncodeEntity {
    pub actor: Option<(u32, u32)>,
    pub resource: UnifiedResourceKey,
    pub brush_model: Option<i64>,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub frame: i64,
}

fn deflate_raw(data: &[u8]) -> Vec<u8> {
    // Stored-block DEFLATE is valid inflate output; use flate2 when
    // available, falling back to stored blocks via manual framing.
    // In this crate flate2 is not a dependency, so emit stored blocks.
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

fn inflate_raw(bytes: &[u8], max_output: usize) -> Result<Vec<u8>, String> {
    // Stored-block inflate with bounded output (TS maxOutputLength).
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
            return Err("unified frame exceeds byte limit".to_string());
        }
        output.extend_from_slice(&bytes[pos..pos + len]);
        pos += len;
        if bfinal == 1 {
            break;
        }
    }
    Ok(output)
}

/// Encode a `UnifiedPresentationFrame` to DEFLATE-raw checkpoint bytes.
/// Scene entities are encoded via `EncodeEntity`; the checkpoint carries
/// the TS schema/version and the frame envelope (epoch, acknowledged
/// input, frame, event/presentation counts). Mirrors `encodeUnifiedFrame`.
pub fn encode_frame_bytes(
    frame: &UnifiedPresentationFrame,
    scene_entities: &[EncodeEntity],
) -> Result<Vec<u8>, String> {
    use quake_persistence::save_value::encode_checkpoint_value;
    use serde_json::json;
    let value = json!({
        "schema": UNIFIED_FRAME_SCHEMA,
        "version": UNIFIED_FRAME_VERSION,
        "epoch": frame.epoch,
        "acknowledgedInput": frame.acknowledged_input,
        "frame": frame.frame,
        "eventCount": frame.events.len(),
        "presentationCount": frame.presentations.len(),
        "scene": {
            "entities": scene_entities.iter().map(|e| json!({
                "actor": e.actor.map(|(s,g)| json!({"slot": s, "generation": g})),
                "resource": {"content": e.resource.content, "path": e.resource.path, "digest": e.resource.digest, "byteLength": e.resource.byte_length},
                "brushModel": e.brush_model,
                "origin": e.origin,
                "angles": e.angles,
                "frame": e.frame,
            })).collect::<Vec<_>>(),
        },
    });
    let bytes = encode_checkpoint_value(&value).map_err(|e| e.message.clone())?;
    if bytes.len() > UNIFIED_FRAME_MAX_VALUE {
        return Err("Unified frame exceeds byte limit".to_string());
    }
    Ok(deflate_raw(&bytes))
}

/// Decode `encode_frame_bytes` back to a tuple of (epoch, ack, frame,
/// entities). Enforces the 4 MiB channel limit and 32 MiB inflate bound
/// (TS `readUnifiedFrame` channel/inflate limits), then validates the
/// schema/version/epoch and the scene-entity resource keys.
pub fn decode_frame_bytes(
    bytes: &[u8],
) -> Result<(u32, f64, u64, Vec<EncodeEntity>), String> {
    use quake_persistence::save_value::decode_checkpoint_value;
    if bytes.len() > UNIFIED_FRAME_MAX_CHANNEL {
        return Err("Unified frame exceeds channel byte limit".to_string());
    }
    let inflated = inflate_raw(bytes, UNIFIED_FRAME_MAX_VALUE)?;
    let value = decode_checkpoint_value(&inflated).map_err(|e| e.message.clone())?;
    let reader = quake_persistence::save_value::SaveReader::with_path(&value, "unified-frame");
    reader
        .field("schema")
        .and_then(|r| r.literal_string(UNIFIED_FRAME_SCHEMA))
        .map_err(|e| e.to_string())?;
    let version = reader
        .field("version")
        .and_then(|r| r.integer(1))
        .map_err(|e| e.to_string())?;
    if !(2..=10).contains(&version) {
        return Err("unsupported unified frame version".to_string());
    }
    let epoch = reader
        .field("epoch")
        .and_then(|r| r.integer(1))
        .map_err(|e| e.to_string())? as u32;
    let ack = reader
        .field("acknowledgedInput")
        .and_then(|r| r.finite())
        .map_err(|e| e.to_string())?;
    let frame_no = reader
        .field("frame")
        .and_then(|r| r.integer(0))
        .map_err(|e| e.to_string())? as u64;
    // Scene-entity decode validates resource paths like TS readKey.
    let scene = reader.field("scene").map_err(|e| e.to_string())?;
    let entities_reader = scene.field("entities").map_err(|e| e.to_string())?;
    let entities = entities_reader
        .list(|r| {
            let resource = r.field("resource")?;
            let path = resource.field("path")?.string()?;
            if !valid_resource_path(&path) {
                return Err(quake_persistence::save_value::SaveFormatError {
                    path: "entity.resource.path".to_string(),
                    message: "invalid resource member".to_string(),
                });
            }
            let key = resource_key(
                resource.field("content")?.string()?,
                path,
                resource.field("digest")?.string()?,
                resource.field("byteLength")?.integer(0)?,
            )
            .map_err(|e| quake_persistence::save_value::SaveFormatError {
                path: "entity.resource".to_string(),
                message: e,
            })?;
            // brushModel is nullable; 0 means no brush.
            let brush = r
                .field("brushModel")
                .and_then(|x| x.integer(0))
                .unwrap_or(0);
            // Origin/angles are arrays of 3 finite doubles; missing entries default to 0.
            let raw = r.field("origin").ok().and_then(|x| x.raw().cloned()).unwrap_or(serde_json::Value::Null);
            let raw_a = r.field("angles").ok().and_then(|x| x.raw().cloned()).unwrap_or(serde_json::Value::Null);
            let fv = |v: &serde_json::Value, i: usize| -> f64 {
                v.as_array().and_then(|a| a.get(i)).and_then(|x| x.as_f64()).unwrap_or(0.0)
            };
            // Frame is optional; missing reads as 0 via raw check.
            let frame_val = r
                .field("frame")
                .and_then(|x| x.integer(0))
                .unwrap_or(0);
            Ok(EncodeEntity {
                actor: None,
                resource: key,
                brush_model: if brush == 0 { None } else { Some(brush) },
                origin: [fv(&raw, 0), fv(&raw, 1), fv(&raw, 2)],
                angles: [fv(&raw_a, 0), fv(&raw_a, 1), fv(&raw_a, 2)],
                frame: frame_val,
            })
        })
        .map_err(|e| e.message.clone())?;
    Ok((epoch, ack, frame_no, entities))
}

/// Convenience: assemble then encode in one step (TS `frame` +
/// `encodeUnifiedFrame` composition).
pub fn assemble_and_encode_frame(
    actor: &ActorId,
    client: &ClientId,
    epoch: u32,
    acknowledged_input: f64,
    frame: u64,
    output_events: &[SimulationEvent],
    presentation_events: &[SimulationPresentation],
    scene_entities: &[EncodeEntity],
) -> Result<Vec<u8>, String> {
    let projected = assemble_frame(
        actor,
        client,
        epoch,
        acknowledged_input,
        frame,
        output_events,
        presentation_events,
    );
    encode_frame_bytes(&projected, scene_entities)
}

// ---------------------------------------------------------------------------
// Unified content composition (`unified-content.ts`): build, read,
// encode/decode, resolve and load. The authoritative implementation
// lives in `sim_host_unified`; the network layer re-exports it so
// unified composition travels with the presentation/frame surface.
// ---------------------------------------------------------------------------

pub use crate::sim_host_unified::{
    LoadedUnifiedContent, UnifiedCompositionIdentity, UnifiedMapSidecar,
    UnifiedMountCatalog, UNIFIED_COMPOSITION_SNAPSHOT_SCHEMA,
};

/// Re-exported host-side implementation types (`MountPlan`,
/// `MountedFileReader`, `DigestCache` gate).
pub use quake_content::mount_gate::{DigestCache, MountPlan, MountedFileReader, OpenedResource};

/// `createUnifiedComposition` (`unified-content.ts`): canonical
/// rebinding (logical mount ids/generations, offered precedence)
/// plus the canonical digest.
pub fn create_unified_composition(
    recipe: &serde_json::Value,
    sidecars: &[UnifiedMapSidecar],
) -> Result<UnifiedCompositionIdentity, String> {
    crate::sim_host_unified::create_unified_composition(recipe, sidecars)
}

/// `buildUnifiedComposition` (`unified-content.ts`): creation leg
/// over observed map sidecars.
pub fn build_unified_composition(
    recipe: &serde_json::Value,
    sidecars: &[UnifiedMapSidecar],
) -> Result<UnifiedCompositionIdentity, String> {
    crate::sim_host_unified::build_unified_composition(recipe, sidecars)
}

/// `readUnifiedComposition` (`unified-content.ts`): validate the
/// envelope and require the stored digest to match the re-created
/// identity.
pub fn read_unified_composition(
    value: &serde_json::Value,
) -> Result<UnifiedCompositionIdentity, String> {
    crate::sim_host_unified::read_unified_composition(value)
}

/// `encodeUnifiedComposition` (`unified-content.ts`).
pub fn encode_unified_composition(
    identity: &UnifiedCompositionIdentity,
) -> Result<Vec<u8>, String> {
    crate::sim_host_unified::encode_unified_composition(identity)
}

/// `decodeUnifiedComposition` (`unified-content.ts`).
pub fn decode_unified_composition(bytes: &[u8]) -> Result<UnifiedCompositionIdentity, String> {
    crate::sim_host_unified::decode_unified_composition(bytes)
}

/// `resolveUnifiedComposition` plan leg (`unified-content.ts`):
/// reconstruct a local mount plan exclusively from installed
/// catalog mounts, preserving the offered precedence.
pub fn resolve_unified_plan(
    offered: &serde_json::Value,
    catalog: &dyn UnifiedMountCatalog,
) -> Result<(serde_json::Value, MountPlan), String> {
    crate::sim_host_unified::resolve_unified_plan(offered, catalog)
}

/// `resolveUnifiedComposition` (`unified-content.ts`): local recipe
/// verified through the opened mount plan.
pub fn resolve_unified_composition(
    offered: &serde_json::Value,
    catalog: &dyn UnifiedMountCatalog,
    cache: &mut DigestCache,
) -> Result<serde_json::Value, String> {
    crate::sim_host_unified::resolve_unified_composition(offered, catalog, cache)
}

/// `loadUnifiedContent` (`unified-content.ts`): resolve and open the
/// unified content, then require the observed sidecars to reproduce
/// the offered digest.
pub fn load_unified_content(
    offered: &serde_json::Value,
    catalog: &dyn UnifiedMountCatalog,
    cache: &mut DigestCache,
) -> Result<LoadedUnifiedContent, String> {
    crate::sim_host_unified::load_unified_content(offered, catalog, cache)
}

/// `resolveUnifiedResource` (`unified-content.ts`): resolve one wire
/// resource key through locally opened content, verifying content,
/// digest and byte length. The frame-codec `UnifiedResourceKey`
/// converts field-for-field into the composition key.
pub fn resolve_unified_resource(
    reader: &mut MountedFileReader,
    key: &UnifiedResourceKey,
) -> Result<OpenedResource, String> {
    let composition_key = crate::sim_host_unified::UnifiedResourceKey {
        content: key.content.clone(),
        path: key.path.clone(),
        digest: key.digest.clone(),
        byte_length: key.byte_length,
    };
    crate::sim_host_unified::resolve_unified_resource(reader, &composition_key)
}

// ---------------------------------------------------------------------------
// Unified wire controls: `qts-control` Events/Components execution.
// Port of the `events` / `components` legs of `encodeUnifiedControl` /
// `decodeUnifiedControl` in `unified-control.ts`, executing through the
// `sim_host_unified` kernels (`encodeUnifiedPresentationEvents`,
// `writeComponentUpdate`, `readComponentUpdate`, `writeUnifiedSimulationEvent`).
// ---------------------------------------------------------------------------

/// Wire schema for unified controls (`encodeUnifiedControl`).
pub const UNIFIED_CONTROL_SCHEMA: &str = "qts-control";
/// Wire version for unified controls.
pub const UNIFIED_CONTROL_VERSION: i64 = 1;
/// Control byte limit (`reader(..., 4 * 1024 * 1024)`).
pub const UNIFIED_CONTROL_MAX_BYTES: usize = 4 * 1024 * 1024;

/// One unified wire control on the `events` / `components` legs
/// (`UnifiedControl` in `unified-control.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum UnifiedWireControl {
    Events {
        epoch: u32,
        frame: i64,
        payload: Vec<u8>,
        simulation: Vec<u8>,
    },
    Components {
        epoch: u32,
        update: quake_persistence::unified_components::UnifiedComponentUpdate,
    },
}

fn control_epoch(reader: &quake_persistence::save_value::SaveReader<'_>) -> Result<u32, String> {
    let epoch = reader
        .field("epoch")
        .map_err(|e| e.message.clone())?
        .integer(1)
        .map_err(|e| e.message.clone())?;
    if epoch > u32::MAX as i64 {
        return Err("number exceeds protocol limit".to_string());
    }
    Ok(epoch as u32)
}

/// Encode a `qts-control` envelope value (schema/version checked on
/// decode by `decode_wire_control`).
fn encode_control_envelope(value: serde_json::Value) -> Result<Vec<u8>, String> {
    quake_persistence::save_value::encode_checkpoint_value(&value).map_err(|e| e.message.clone())
}

/// `encodeUnifiedControl` events leg (`unified-server.ts` `publish`):
/// presentation bytes through the event codec (non-finite drops are
/// reported through `dropped`) plus simulation bytes as a checkpoint
/// array of `writeUnifiedSimulationEvent` rows.
pub fn encode_events_control(
    epoch: u32,
    frame: i64,
    presentation_events: &[SimulationPresentation],
    simulation_events: &[SimulationEvent],
    dropped: &mut Option<usize>,
) -> Result<Vec<u8>, String> {
    if epoch == 0 {
        return Err("number exceeds protocol limit".to_string());
    }
    let payload = crate::sim_host_unified::encode_unified_presentation_events_host(
        presentation_events,
        dropped,
    )?;
    let simulation_values: Vec<serde_json::Value> = simulation_events
        .iter()
        .map(crate::sim_host_unified::write_unified_simulation_event_host)
        .collect();
    let simulation = encode_control_envelope(serde_json::Value::Array(simulation_values))?;
    let value = serde_json::json!({
        "schema": UNIFIED_CONTROL_SCHEMA,
        "version": UNIFIED_CONTROL_VERSION,
        "value": {
            "kind": "events",
            "epoch": epoch,
            "frame": frame,
            "payload": quake_persistence::save_value::bytes_json(&payload),
            "simulation": quake_persistence::save_value::bytes_json(&simulation),
        },
    });
    encode_control_envelope(value)
}

/// `encodeUnifiedControl` components leg: the component update value
/// is written by `writeComponentUpdate` (`sim_host_unified`).
pub fn encode_components_control(
    epoch: u32,
    update: &quake_persistence::unified_components::UnifiedComponentUpdate,
) -> Result<Vec<u8>, String> {
    if epoch == 0 {
        return Err("number exceeds protocol limit".to_string());
    }
    let value = serde_json::json!({
        "schema": UNIFIED_CONTROL_SCHEMA,
        "version": UNIFIED_CONTROL_VERSION,
        "value": {
            "kind": "components",
            "epoch": epoch,
            "update": crate::sim_host_unified::write_component_update_value(update),
        },
    });
    encode_control_envelope(value)
}

/// Decode one `qts-control` events envelope and execute the embedded
/// codecs: presentation bytes through
/// `decodeUnifiedPresentationEvents`, simulation bytes as a checkpoint
/// array of `readUnifiedSimulationEvent` rows.
pub fn decode_events_control(
    bytes: &[u8],
    owner: &quake_contracts::identity::IdentityOwner,
) -> Result<(u32, i64, Vec<SimulationPresentation>, Vec<SimulationEvent>), String> {
    if bytes.len() > UNIFIED_CONTROL_MAX_BYTES {
        return Err("qts-control exceeds protocol limit".to_string());
    }
    let value = quake_persistence::save_value::decode_checkpoint_value(bytes)
        .map_err(|e| e.message.clone())?;
    let reader = quake_persistence::save_value::SaveReader::with_path(&value, "qts-control");
    reader
        .field("schema")
        .map_err(|e| e.message.clone())?
        .literal_string(UNIFIED_CONTROL_SCHEMA)
        .map_err(|e| e.message.clone())?;
    reader
        .field("version")
        .map_err(|e| e.message.clone())?
        .literal_i64(UNIFIED_CONTROL_VERSION)
        .map_err(|e| e.message.clone())?;
    let inner = reader.field("value").map_err(|e| e.message.clone())?;
    let kind = inner
        .field("kind")
        .map_err(|e| e.message.clone())?
        .string()
        .map_err(|e| e.message.clone())?;
    if kind != "events" {
        return Err("unknown unified control".to_string());
    }
    let epoch = control_epoch(&inner)?;
    let frame = inner
        .field("frame")
        .map_err(|e| e.message.clone())?
        .integer(0)
        .map_err(|e| e.message.clone())?;
    let payload = inner
        .field("payload")
        .map_err(|e| e.message.clone())?
        .bytes()
        .map_err(|e| e.message.clone())?;
    let simulation = inner
        .field("simulation")
        .map_err(|e| e.message.clone())?
        .bytes()
        .map_err(|e| e.message.clone())?;
    let presentations =
        crate::sim_host_unified::decode_unified_presentation_events_host(&payload, owner)?;
    let simulation_value = quake_persistence::save_value::decode_checkpoint_value(&simulation)
        .map_err(|e| e.message.clone())?;
    let rows = simulation_value
        .as_array()
        .ok_or_else(|| "expected unified simulation events list".to_string())?;
    let mut events = Vec::with_capacity(rows.len());
    for row in rows {
        events.push(
            crate::sim_host_unified::read_unified_simulation_event_host(row, owner)
                .map_err(|e| e.message.clone())?,
        );
    }
    Ok((epoch, frame, presentations, events))
}

/// Decode one `qts-control` components envelope and execute
/// `readComponentUpdate` (`sim_host_unified` host leg over
/// `quake-persistence`).
pub fn decode_components_control(
    bytes: &[u8],
) -> Result<(u32, quake_persistence::unified_components::UnifiedComponentUpdate), String> {
    if bytes.len() > UNIFIED_CONTROL_MAX_BYTES {
        return Err("qts-control exceeds protocol limit".to_string());
    }
    let value = quake_persistence::save_value::decode_checkpoint_value(bytes)
        .map_err(|e| e.message.clone())?;
    let reader = quake_persistence::save_value::SaveReader::with_path(&value, "qts-control");
    reader
        .field("schema")
        .map_err(|e| e.message.clone())?
        .literal_string(UNIFIED_CONTROL_SCHEMA)
        .map_err(|e| e.message.clone())?;
    reader
        .field("version")
        .map_err(|e| e.message.clone())?
        .literal_i64(UNIFIED_CONTROL_VERSION)
        .map_err(|e| e.message.clone())?;
    let inner = reader.field("value").map_err(|e| e.message.clone())?;
    let kind = inner
        .field("kind")
        .map_err(|e| e.message.clone())?
        .string()
        .map_err(|e| e.message.clone())?;
    if kind != "components" {
        return Err("unknown unified control".to_string());
    }
    let epoch = control_epoch(&inner)?;
    let update_reader = inner.field("update").map_err(|e| e.message.clone())?;
    let update = crate::sim_host_unified::read_component_update_host(&update_reader)
        .map_err(|e| e.message.clone())?;
    Ok((epoch, update))
}

/// `encodeUnifiedControl` for the Events/Components legs.
pub fn encode_wire_control(control: &UnifiedWireControl) -> Result<Vec<u8>, String> {
    match control {
        UnifiedWireControl::Events {
            epoch,
            frame,
            payload,
            simulation,
        } => {
            if *epoch == 0 {
                return Err("number exceeds protocol limit".to_string());
            }
            let value = serde_json::json!({
                "schema": UNIFIED_CONTROL_SCHEMA,
                "version": UNIFIED_CONTROL_VERSION,
                "value": {
                    "kind": "events",
                    "epoch": epoch,
                    "frame": frame,
                    "payload": quake_persistence::save_value::bytes_json(payload),
                    "simulation": quake_persistence::save_value::bytes_json(simulation),
                },
            });
            encode_control_envelope(value)
        }
        UnifiedWireControl::Components { epoch, update } => encode_components_control(*epoch, update),
    }
}

/// `decodeUnifiedControl` for the Events/Components legs.
pub fn decode_wire_control(
    bytes: &[u8],
    owner: &quake_contracts::identity::IdentityOwner,
) -> Result<UnifiedWireControl, String> {
    if bytes.len() > UNIFIED_CONTROL_MAX_BYTES {
        return Err("qts-control exceeds protocol limit".to_string());
    }
    let value = quake_persistence::save_value::decode_checkpoint_value(bytes)
        .map_err(|e| e.message.clone())?;
    let probe = quake_persistence::save_value::SaveReader::with_path(&value, "qts-control");
    let kind = probe
        .field("value")
        .map_err(|e| e.message.clone())?
        .field("kind")
        .map_err(|e| e.message.clone())?
        .string()
        .map_err(|e| e.message.clone())?;
    match kind.as_str() {
        "events" => {
            let (epoch, frame, presentations, events) = decode_events_control(bytes, owner)?;
            let mut dropped: Option<usize> = None;
            let payload = crate::sim_host_unified::encode_unified_presentation_events_host(
                &presentations,
                &mut dropped,
            )?;
            let simulation_values: Vec<serde_json::Value> = events
                .iter()
                .map(crate::sim_host_unified::write_unified_simulation_event_host)
                .collect();
            let simulation = encode_control_envelope(serde_json::Value::Array(simulation_values))?;
            let _ = dropped;
            Ok(UnifiedWireControl::Events {
                epoch,
                frame,
                payload,
                simulation,
            })
        }
        "components" => {
            let (epoch, update) = decode_components_control(bytes)?;
            Ok(UnifiedWireControl::Components { epoch, update })
        }
        _ => Err("unknown unified control".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::session::{Q1Event, SimulationPresentationEvent};

    fn presentation(event: SimulationPresentationEvent) -> SimulationPresentation {
        SimulationPresentation {
            sequence: 1,
            content: "q1:base".to_string(),
            seconds: 0.0,
            owner: None,
            recipient: None,
            source_entity: None,
            event,
        }
    }

    #[test]
    fn recipient_rejects_other_actor() {
        let owner = create_identity_owner("test");
        let actor = owner.actor(0, 0);
        let mut value = presentation(SimulationPresentationEvent::PresentationOwner {
            event: quake_contracts::session::PresentationOwnerEvent::Retired {
                owner: quake_contracts::presentation::PresentationOwner { provider: "q1:base".to_string(), generation: 1 },
            },
        });
        value.recipient = Some(owner.actor(0, 1));
        assert!(!unified_presentation_for(&actor, &owner.client(0, 0), &value));
    }

    #[test]
    fn server_command_and_log_hide_private_events() {
        let owner = create_identity_owner("test");
        let actor = owner.actor(0, 0);
        let server_command = presentation(SimulationPresentationEvent::Q1 {
            event: Q1Event::ServerCommand { text: "stuff 1".to_string() },
        });
        assert!(!unified_presentation_for(&actor, &owner.client(0, 0), &server_command));

        let log = presentation(SimulationPresentationEvent::Q3Source {
            event: Q3SourceEvent::Log { text: "private".to_string() },
        });
        assert!(!unified_presentation_for(&actor, &owner.client(0, 0), &log));
    }

    #[test]
    fn q1_targeted_events_compare_actor() {
        let owner = create_identity_owner("test");
        let first = owner.actor(0, 0);
        let second = owner.actor(0, 1);
        let message = presentation(SimulationPresentationEvent::Q1 {
            event: Q1Event::Message { player: second.clone(), text: "hi".to_string(), center: false, args: None, parts: None },
        });
        assert!(!unified_presentation_for(&first, &owner.client(0, 0), &message));
        assert!(unified_presentation_for(&second, &owner.client(0, 1), &message));
    }

    #[test]
    fn input_bounds_follow_family() {
        use quake_contracts::protocol::{Q3UserCommand, UserCommand};
        let q3 = |forward: f64| {
            UserCommand::Q3(Q3UserCommand {
                server_time_milliseconds: 100.0,
                angle_words: [0, 0, 0],
                buttons: 0.0,
                weapon: 0.0,
                forward_move: forward,
                right_move: 0.0,
                up_move: 0.0,
            })
        };
        assert!(command_in_bounds(&q3(127.0)));
        assert!(command_in_bounds(&q3(-128.0)));
        assert!(!command_in_bounds(&q3(128.0)));
        assert!(!command_in_bounds(&q3(0.5)));
        assert!(input_sequence_valid(0.0));
        assert!(input_sequence_valid(42.0));
        assert!(!input_sequence_valid(-1.0));
        assert!(!input_sequence_valid(1.5));
        assert!(!input_sequence_valid(f64::NAN));
        assert!(!input_sequence_valid(f64::INFINITY));
    }

    #[test]
    fn permitted_hides_seat_and_host_only_payloads() {
        use quake_contracts::gameplay::TransitionDecision;
        use quake_contracts::identity::create_identity_owner;
        use quake_contracts::math::Vec3;
        use quake_contracts::session::{EventAudience, NetworkEvent, SimulationEvent, SimulationEventPayload};
        use quake_contracts::time::SourceTime;

        let owner = create_identity_owner("test");
        let client = owner.client(0, 0);
        let other = owner.client(0, 1);
        let world_sound = SimulationEvent {
            sequence: 1,
            time: SourceTime::milliseconds(0.0),
            audience: EventAudience::World,
            payload: SimulationEventPayload::Sound {
                resource: "resource:unified:abc".to_string(),
                actor: None,
                origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                channel: 3.0,
                volume: 1.0,
                attenuation: 1.0,
            },
        };
        assert!(event_permitted(&client, &world_sound));

        let mut seat = world_sound.clone();
        seat.audience = EventAudience::Seat { seat: owner.seat(0) };
        assert!(!event_permitted(&client, &seat));

        let mut foreign = world_sound.clone();
        foreign.audience = EventAudience::Client { client: other };
        assert!(!event_permitted(&client, &foreign));

        let own = SimulationEvent {
            sequence: 2,
            time: SourceTime::milliseconds(0.0),
            audience: EventAudience::Client { client: client.clone() },
            payload: SimulationEventPayload::Message {
                event: NetworkEvent::Print { level: 0, text: "hi".to_string() },
                source_presentation_sequence: None,
            },
        };
        assert!(event_permitted(&client, &own));

        let command_text = SimulationEvent {
            sequence: 3,
            time: SourceTime::milliseconds(0.0),
            audience: EventAudience::Client { client: client.clone() },
            payload: SimulationEventPayload::Message {
                event: NetworkEvent::CommandText { text: "quit".to_string() },
                source_presentation_sequence: None,
            },
        };
        assert!(!event_permitted(&client, &command_text));

        let transition = SimulationEvent {
            sequence: 4,
            time: SourceTime::milliseconds(0.0),
            audience: EventAudience::World,
            payload: SimulationEventPayload::Transition {
                decision: TransitionDecision::Round { winner: None },
            },
        };
        assert!(!event_permitted(&client, &transition));
    }

    #[test]
    fn resource_key_and_id_round_trip() {
        let key = resource_key(
            "deadbeef",
            "maps/q2dm1.bsp",
            "sha256:10cecfe08d312ff17c63529e280b976c50018f683f541cb03b2048c7a681ebf9",
            0,
        )
        .unwrap();
        assert!(resource_id(&key).unwrap().starts_with("resource:unified:"));
        assert!(resource_key("c", "../escape", "d", 0).is_err());
        assert!(resource_key("c", "a//b", "d", 0).is_err());
        assert!(resource_key("c", "C:/x", "d", 0).is_err());
    }

    #[test]
    fn server_command_redaction_spreads_to_all_clients() {
        let owner = create_identity_owner("test");
        let actor = owner.actor(0, 0);
        let client = owner.client(0, 0);
        let value = presentation(SimulationPresentationEvent::Q3Source {
            event: Q3SourceEvent::ServerCommand { client: 0.0, text: "cfg x".to_string() },
        });
        let redacted = redact_presentation_events(&actor, &client, &[value]);
        assert_eq!(redacted.len(), 1);
        match &redacted[0].event {
            SimulationPresentationEvent::Q3Source { event: Q3SourceEvent::ServerCommand { client, .. } } => {
                assert_eq!(*client, -1.0);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn unified_frame_codec_round_trip_deflate_scene() {
        let owner = create_identity_owner("test");
        let actor = owner.actor(0, 0);
        let client = owner.client(0, 0);
        let frame = assemble_frame(&actor, &client, 1, 0.0, 42, &[], &[]);
        let key = resource_key(
            "content-1",
            "maps/q2dm1.bsp",
            "sha256:10cecfe08d312ff17c63529e280b976c50018f683f541cb03b2048c7a681ebf9",
            123,
        )
        .unwrap();
        let entities = vec![EncodeEntity {
            actor: Some((1, 2)),
            resource: key,
            brush_model: Some(5),
            origin: [1.0, 2.0, 3.0],
            angles: [0.0, 90.0, 180.0],
            frame: 7,
        }];
        let bytes = encode_frame_bytes(&frame, &entities).unwrap();
        assert!(!bytes.is_empty());
        // Store-block DEFLATE round-trips through inflate; the inflated
        // checkpoint carries the TS schema/version.
        let inflated = inflate_raw(&bytes, UNIFIED_FRAME_MAX_VALUE).unwrap();
        let value = quake_persistence::save_value::decode_checkpoint_value(&inflated).unwrap();
        let reader = quake_persistence::save_value::SaveReader::with_path(&value, "unified-frame");
        reader.field("schema").unwrap().literal_string(UNIFIED_FRAME_SCHEMA).unwrap();
        reader.field("version").unwrap().choice_i64(&[2, 3, 4, 5, 6, 7, 8, 9, 10]).unwrap();
        // Full decode validates resource keys and enforces channel limits.
        let (epoch, ack, frame_no, decoded) = decode_frame_bytes(&bytes).unwrap();
        assert_eq!(epoch, 1);
        assert_eq!(ack, 0.0);
        assert_eq!(frame_no, 42);
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].resource.path, "maps/q2dm1.bsp");
        assert_eq!(decoded[0].frame, 7);
        // Invalid resource path is rejected on decode.
        let bad_key = UnifiedResourceKey {
            content: "c".to_string(),
            path: "../escape".to_string(),
            digest: "sha256:d".to_string(),
            byte_length: 0,
        };
        let bad_entities = vec![EncodeEntity {
            actor: None,
            resource: bad_key,
            brush_model: None,
            origin: [0.0, 0.0, 0.0],
            angles: [0.0, 0.0, 0.0],
            frame: 0,
        }];
        // Encode the bad key via JSON directly (resource_key would fail);
        // decode must reject the invalid path in the wire.
        let bad_frame = UnifiedPresentationFrame {
            epoch: 1,
            acknowledged_input: 0.0,
            frame: 1,
            events: Vec::new(),
            presentations: Vec::new(),
        };
        let bad_bytes = encode_frame_bytes(&bad_frame, &bad_entities).unwrap();
        // encoding succeeds (validation is decode-side like TS readKey),
        // but decoding the bad path must fail.
        assert!(decode_frame_bytes(&bad_bytes).is_err());
        // Oversize channel payload is rejected before inflate.
        let oversize = vec![0u8; UNIFIED_FRAME_MAX_CHANNEL + 1];
        assert!(decode_frame_bytes(&oversize).is_err());
    }
}
