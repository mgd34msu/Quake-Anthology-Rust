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
        Q1AddonEvent::PunchAngle { player, .. } | Q1AddonEvent::ViewRoll { player, .. } => {
            Some(Some(player))
        }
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
            Q1CompositionEvent::SourceLog { .. } | Q1CompositionEvent::DeveloperMessage { .. } => {
                false
            }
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
            | Q2PresentationEvent::DamageIndicator { actor: target, .. } => {
                own(actor, Some(target))
            }
            Q2PresentationEvent::Print { actor: target, .. } => own(actor, target.as_ref()),
            _ => true,
        },
        SimulationPresentationEvent::Q2Player { event } => match event {
            Q2PlayerEvent::Stufftext { .. }
            | Q2PlayerEvent::LoadMenu { .. }
            | Q2PlayerEvent::Trail { .. } => false,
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
            Q2CompositionEvent::MissionpackPlayer { event } => own(
                actor,
                Some(match event {
                    quake_contracts::session::Q2MissionPackPlayerEffect::TrackerPain {
                        actor,
                        ..
                    }
                    | quake_contracts::session::Q2MissionPackPlayerEffect::NukeBlind {
                        actor,
                        ..
                    }
                    | quake_contracts::session::Q2MissionPackPlayerEffect::Ir { actor, .. } => {
                        actor
                    }
                    quake_contracts::session::Q2MissionPackPlayerEffect::SphereCamera {
                        actor,
                        ..
                    } => actor,
                }),
            ),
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
            Q3SourceEvent::ConsoleCommand { .. }
            | Q3SourceEvent::DropClient { .. }
            | Q3SourceEvent::Log { .. } => false,
            Q3SourceEvent::ServerCommand { client: target, .. } => {
                *target < 0.0 || *target as u32 == client.slot()
            }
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
use quake_contracts::session::{
    EventAudience, NetworkEvent, SimulationEvent, SimulationEventPayload,
};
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
        SimulationEventPayload::Message { event, .. } => !matches!(
            event,
            NetworkEvent::CommandText { .. } | NetworkEvent::Disconnect { .. }
        ),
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

/// `resourceKey` (`unified-content.ts`): the wire key of a resolved
/// resource reference (content from the mount provenance, path from
/// the requested path).
pub fn resource_key_from_resolved(
    reference: &quake_content::mount_gate::ResolvedResource,
) -> UnifiedResourceKey {
    let content = match &reference.provenance {
        quake_contracts::content::ResourceProvenance::Archive { mount, .. } => {
            mount.content.clone()
        }
        quake_contracts::content::ResourceProvenance::Loose { mount, .. } => mount.content.clone(),
    };
    UnifiedResourceKey {
        content,
        path: reference.requested_path.clone(),
        digest: reference.digest.clone(),
        byte_length: reference.byte_length,
    }
}

/// `unifiedResourceId` resolved-reference leg (`unified-content.ts`):
/// the resource id of a resolved reference, via its resource key.
pub fn resource_id_from_resolved(
    reference: &quake_content::mount_gate::ResolvedResource,
) -> Result<String, String> {
    resource_id(&resource_key_from_resolved(reference))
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
pub fn decode_frame_bytes(bytes: &[u8]) -> Result<(u32, f64, u64, Vec<EncodeEntity>), String> {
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
            let raw = r
                .field("origin")
                .ok()
                .and_then(|x| x.raw().cloned())
                .unwrap_or(serde_json::Value::Null);
            let raw_a = r
                .field("angles")
                .ok()
                .and_then(|x| x.raw().cloned())
                .unwrap_or(serde_json::Value::Null);
            let fv = |v: &serde_json::Value, i: usize| -> f64 {
                v.as_array()
                    .and_then(|a| a.get(i))
                    .and_then(|x| x.as_f64())
                    .unwrap_or(0.0)
            };
            // Frame is optional; missing reads as 0 via raw check.
            let frame_val = r.field("frame").and_then(|x| x.integer(0)).unwrap_or(0);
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
    LoadedUnifiedContent, UnifiedCompositionIdentity, UnifiedMapSidecar, UnifiedMountCatalog,
    UNIFIED_COMPOSITION_SNAPSHOT_SCHEMA,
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

/// `observedSidecars` (`unified-content.ts`): observe the map sidecars
/// through opened mounts (the loaded-content leg of
/// `buildUnifiedComposition`).
pub fn observed_map_sidecars(
    reader: &mut MountedFileReader,
    recipe: &serde_json::Value,
) -> Result<Vec<UnifiedMapSidecar>, String> {
    crate::sim_host_unified::observed_map_sidecars(reader, recipe)
}

/// `buildUnifiedComposition` (`unified-content.ts`) over loaded
/// content: observe the map sidecars through opened mounts, then
/// create the composition identity.
pub fn build_unified_composition_from_mounts(
    recipe: &serde_json::Value,
    reader: &mut MountedFileReader,
) -> Result<UnifiedCompositionIdentity, String> {
    crate::sim_host_unified::build_unified_composition_from_mounts(recipe, reader)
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
) -> Result<
    (
        u32,
        quake_persistence::unified_components::UnifiedComponentUpdate,
    ),
    String,
> {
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
        UnifiedWireControl::Components { epoch, update } => {
            encode_components_control(*epoch, update)
        }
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

// ---------------------------------------------------------------------------
// Unified control application legs (contracts types).
// Port of the `UnifiedControl` / `UnifiedInputBatch` / `UnifiedHandshake`
// application dispatch of `unified-control.ts`, consuming
// `quake_contracts::protocol` types as-is. Byte kernels are reused:
// control legs delegate to `network_hosts` (`encode_control` /
// `decode_control`) and input/handshake legs delegate to
// `quake-persistence` (`encode_unified_inputs` / `decode_unified_inputs` /
// `encode_unified_handshake` / `decode_unified_handshake`). The
// component-command leg keeps the TS owner-object wire form. The offer leg
// carries the full composition (`CompositionIdentity`) and is encoded /
// decoded through the typed recipe codec (`write_executable_recipe` /
// `read_executable_recipe`), exactly as TS `unified-control.ts` carries
// the whole `CompositionIdentity` on the wire.
// ---------------------------------------------------------------------------

use quake_contracts::content::{CharacterSelection, ProviderReference};
use quake_contracts::presentation::PresentationOwner;
use quake_contracts::protocol::{
    CompositionIdentity, SessionActorConfiguration, SessionComposition, UnifiedActorReference,
    UnifiedControl, UnifiedHandshake, UnifiedInput, UnifiedInputBatch,
    UnifiedResourceKey as ContractsResourceKey,
};
use quake_persistence::recipe::{
    read_content_id as read_persisted_content_id, read_executable_recipe, write_executable_recipe,
};
use quake_persistence::unified_control::{
    decode_unified_handshake as decode_persisted_handshake,
    decode_unified_inputs as decode_persisted_inputs,
    encode_unified_handshake as encode_persisted_handshake,
    encode_unified_inputs as encode_persisted_inputs, UnifiedHandshake as PersistedHandshake,
    UnifiedInput as PersistedInput, UnifiedInputBatch as PersistedInputBatch,
};

/// `actor` (`unified-control.ts`): actor-reference validation. `slot` is
/// bounded to `0..=1048575` on read; `generation` is a `u32` in the
/// contracts type, so it inherently satisfies the non-negative
/// `integer(0)` read.
pub fn actor_reference_valid(reference: &UnifiedActorReference) -> bool {
    reference.slot <= 1_048_575
}

fn contract_resource_key(key: &ContractsResourceKey) -> UnifiedResourceKey {
    UnifiedResourceKey {
        content: key.content.clone(),
        path: key.path.clone(),
        digest: key.digest.clone(),
        byte_length: key.byte_length,
    }
}

fn host_resource_key_to_contracts(key: &UnifiedResourceKey) -> ContractsResourceKey {
    ContractsResourceKey {
        content: key.content.clone(),
        path: key.path.clone(),
        digest: key.digest.clone(),
        byte_length: key.byte_length,
    }
}

/// Contracts control → host control (`network_hosts` codec) for the legs
/// with identical wire forms (Ready/Admitted/Resources/Command/Userinfo/
/// Disconnect). The offer leg projects onto the host model the same way
/// `network_hosts::decode_control` reads a TS full `CompositionIdentity`
/// object (its `digest` member). Events and ComponentCommand are handled
/// by the direct legs and never reach this conversion.
fn contract_control_to_host(
    control: &UnifiedControl,
) -> Result<crate::network_hosts::UnifiedControl, String> {
    Ok(match control {
        UnifiedControl::Offer {
            epoch,
            composition,
            mode,
            max_clients,
        } => crate::network_hosts::UnifiedControl::Offer {
            epoch: *epoch,
            digest: composition.digest.clone(),
            mode: mode.clone(),
            max_clients: *max_clients,
        },
        UnifiedControl::Ready {
            epoch,
            composition,
            userinfo,
        } => crate::network_hosts::UnifiedControl::Ready {
            epoch: *epoch,
            composition: composition.clone(),
            userinfo: userinfo.clone(),
        },
        UnifiedControl::Admitted {
            epoch,
            client,
            actor,
            source_entity,
        } => crate::network_hosts::UnifiedControl::Admitted {
            epoch: *epoch,
            client_slot: client.slot,
            client_generation: client.generation as u64,
            actor_slot: actor.slot,
            actor_generation: actor.generation as u64,
            source_entity: *source_entity as u64,
        },
        UnifiedControl::Resources { epoch, resources } => {
            crate::network_hosts::UnifiedControl::Resources {
                epoch: *epoch,
                resources: resources.iter().map(contract_resource_key).collect(),
            }
        }
        UnifiedControl::Events { .. } | UnifiedControl::ComponentCommand { .. } => {
            return Err("unknown unified control".to_string())
        }
        UnifiedControl::Command { epoch, name, args } => {
            crate::network_hosts::UnifiedControl::Command {
                epoch: *epoch,
                name: name.clone(),
                args: args.clone(),
            }
        }
        UnifiedControl::Userinfo { epoch, value } => {
            crate::network_hosts::UnifiedControl::Userinfo {
                epoch: *epoch,
                value: value.clone(),
            }
        }
        UnifiedControl::Disconnect { reason } => crate::network_hosts::UnifiedControl::Disconnect {
            reason: reason.clone(),
        },
    })
}

/// Host control → contracts control (inverse of
/// [`contract_control_to_host`]). The host offer carries only the
/// composition digest, so the full `CompositionIdentity` the contracts
/// offer requires cannot be reconstructed and the leg is refused;
/// ComponentCommand has no faithful conversion either (owner-object wire
/// form) and is refused.
fn host_control_to_contracts(
    control: crate::network_hosts::UnifiedControl,
) -> Result<UnifiedControl, String> {
    Ok(match control {
        crate::network_hosts::UnifiedControl::Offer { .. } => {
            return Err("unified offer composition is not carried by the host control".to_string())
        }
        crate::network_hosts::UnifiedControl::Ready {
            epoch,
            composition,
            userinfo,
        } => UnifiedControl::Ready {
            epoch,
            composition,
            userinfo,
        },
        crate::network_hosts::UnifiedControl::Admitted {
            epoch,
            client_slot,
            client_generation,
            actor_slot,
            actor_generation,
            source_entity,
        } => UnifiedControl::Admitted {
            epoch,
            client: UnifiedActorReference {
                slot: client_slot,
                generation: u32::try_from(client_generation)
                    .map_err(|_| "unified generation exceeds identity range".to_string())?,
            },
            actor: UnifiedActorReference {
                slot: actor_slot,
                generation: u32::try_from(actor_generation)
                    .map_err(|_| "unified generation exceeds identity range".to_string())?,
            },
            source_entity: u32::try_from(source_entity)
                .map_err(|_| "unified source entity exceeds identity range".to_string())?,
        },
        crate::network_hosts::UnifiedControl::Resources { epoch, resources } => {
            UnifiedControl::Resources {
                epoch,
                resources: resources
                    .iter()
                    .map(host_resource_key_to_contracts)
                    .collect(),
            }
        }
        crate::network_hosts::UnifiedControl::ComponentCommand { .. } => {
            return Err("unknown unified control".to_string())
        }
        crate::network_hosts::UnifiedControl::Command { epoch, name, args } => {
            UnifiedControl::Command { epoch, name, args }
        }
        crate::network_hosts::UnifiedControl::Userinfo { epoch, value } => {
            UnifiedControl::Userinfo { epoch, value }
        }
        crate::network_hosts::UnifiedControl::Disconnect { reason } => {
            UnifiedControl::Disconnect { reason }
        }
    })
}

/// Unified offer value writers (inverse of the offer decode legs below):
/// provider / character / actor-configuration / sidecar rows of the
/// `SessionComposition` wire, mirroring the TS `composition` object.
fn write_offer_provider(reference: &ProviderReference) -> serde_json::Value {
    serde_json::json!({ "provider": reference.provider, "content": reference.content })
}

fn write_offer_character(character: &CharacterSelection) -> serde_json::Value {
    serde_json::json!({
        "definition": write_offer_provider(&character.definition),
        "appearance": write_offer_provider(&character.appearance),
    })
}

fn write_offer_actor_configuration(configuration: &SessionActorConfiguration) -> serde_json::Value {
    serde_json::json!({
        "slot": configuration.slot,
        "generation": configuration.generation,
        "configuration": {
            "movement": write_offer_provider(&configuration.movement),
            "character": write_offer_character(&configuration.character),
            "weapons": configuration.weapons.iter().map(write_offer_provider).collect::<Vec<_>>(),
            "inventory": write_offer_provider(&configuration.inventory),
        },
    })
}

fn write_offer_sidecar(
    sidecar: &quake_contracts::protocol::UnifiedMapSidecar,
) -> serde_json::Value {
    serde_json::json!({
        "content": sidecar.content,
        "path": sidecar.path,
        "resource": sidecar.resource.as_ref().map(|key| serde_json::json!({
            "content": key.content, "path": key.path,
            "digest": key.digest, "byteLength": key.byte_length,
        })),
    })
}

/// `encodeUnifiedControl` offer leg (`unified-control.ts`): the full
/// `CompositionIdentity` travels on the wire, with the recipe written by
/// `write_executable_recipe`.
fn encode_offer_control(
    epoch: u32,
    composition: &CompositionIdentity,
    mode: &str,
    max_clients: u32,
) -> Result<Vec<u8>, String> {
    if epoch == 0 {
        return Err("number exceeds protocol limit".to_string());
    }
    let session = &composition.composition;
    let value = serde_json::json!({
        "schema": UNIFIED_CONTROL_SCHEMA,
        "version": UNIFIED_CONTROL_VERSION,
        "value": {
            "kind": "offer",
            "epoch": epoch,
            "composition": {
                "digest": composition.digest,
                "composition": {
                    "schemaVersion": session.schema_version,
                    "recipe": write_executable_recipe(&session.recipe),
                    "snapshotSchema": session.snapshot_schema,
                    "actorConfigurations": session.actor_configurations.iter().map(write_offer_actor_configuration).collect::<Vec<_>>(),
                    "sidecars": session.sidecars.iter().map(write_offer_sidecar).collect::<Vec<_>>(),
                },
            },
            "mode": mode,
            "maxClients": max_clients,
        },
    });
    encode_control_envelope(value)
}

/// Unified offer path check (`path` in `unified-content.ts`): the
/// normalized form must equal the input.
fn offer_path(value: &str) -> Result<String, String> {
    if quake_content::paths::normalize_resource_path(value).map_err(|e| e.to_string())? != value {
        return Err("Unified paths must use forward slashes".to_string());
    }
    Ok(value.to_string())
}

fn read_offer_resource_key(
    reader: &quake_persistence::save_value::SaveReader<'_>,
) -> Result<ContractsResourceKey, quake_persistence::save_value::SaveFormatError> {
    let path = reader.field("path")?.string()?;
    offer_path(&path).map_err(|message| quake_persistence::save_value::SaveFormatError {
        path: "path".to_string(),
        message: message.clone(),
    })?;
    Ok(ContractsResourceKey {
        content: read_persisted_content_id(&reader.field("content")?)?,
        path,
        digest: quake_persistence::save_profiles::read_digest(
            reader.field("digest")?.raw().ok_or_else(|| {
                quake_persistence::save_value::SaveFormatError {
                    path: "digest".to_string(),
                    message: "expected a SHA-256 content digest".to_string(),
                }
            })?,
        )?,
        byte_length: reader.field("byteLength")?.integer(0)?,
    })
}

/// `readSidecars` (`unified-content.ts`): content identity, unified path,
/// nullable resource key; duplicate content/path keys are refused by the
/// caller-visible `createUnifiedComposition` check.
fn read_offer_sidecars(
    reader: &quake_persistence::save_value::SaveReader<'_>,
) -> Result<
    Vec<quake_contracts::protocol::UnifiedMapSidecar>,
    quake_persistence::save_value::SaveFormatError,
> {
    reader.list(|entry| {
        let path = entry.field("path")?.string()?;
        offer_path(&path).map_err(|message| quake_persistence::save_value::SaveFormatError {
            path: "path".to_string(),
            message: message.clone(),
        })?;
        Ok(quake_contracts::protocol::UnifiedMapSidecar {
            content: read_persisted_content_id(&entry.field("content")?)?,
            path,
            resource: entry
                .field("resource")?
                .nullable(|key| read_offer_resource_key(&key))?,
        })
    })
}

/// JSON value → `quake-network` canonical value (mirrors the `canonical`
/// walk `compositionIdentity` covers in `session.ts`).
fn offer_value_to_canonical(
    value: &serde_json::Value,
) -> Result<quake_network::session::CanonicalValue, String> {
    use quake_network::session::CanonicalValue as Canon;
    Ok(match value {
        serde_json::Value::Null => Canon::Null,
        serde_json::Value::Bool(flag) => Canon::Bool(*flag),
        serde_json::Value::Number(number) => {
            let rounded = number
                .as_f64()
                .ok_or_else(|| "non-finite number".to_string())?;
            if !rounded.is_finite() {
                return Err("Composition identity contains a non-finite number".to_string());
            }
            Canon::Number(rounded)
        }
        serde_json::Value::String(text) => Canon::Text(text.clone()),
        serde_json::Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(offer_value_to_canonical(item)?);
            }
            Canon::Array(out)
        }
        serde_json::Value::Object(fields) => {
            let mut out = std::collections::BTreeMap::new();
            for (key, entry) in fields {
                out.insert(key.clone(), offer_value_to_canonical(entry)?);
            }
            Canon::Record(out)
        }
    })
}

/// `readUnifiedComposition` (`unified-content.ts`) projected onto the
/// typed recipe codec: `schemaVersion` / snapshot-schema literals, empty
/// actor configurations (negotiated by frame), the recipe decoded by
/// `read_executable_recipe`, sidecars, duplicate sidecar refusal, and the
/// stored digest required to equal the `compositionIdentity` digest over
/// the composition as carried (the TS equivalent of the canonical
/// `readUnifiedComposition` agreement).
fn decode_offer_control(bytes: &[u8]) -> Result<UnifiedControl, String> {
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
    if kind != "offer" {
        return Err("unknown unified control".to_string());
    }
    let epoch = control_epoch(&inner)?;
    let identity_reader = inner.field("composition").map_err(|e| e.message.clone())?;
    let digest_raw = identity_reader
        .field("digest")
        .map_err(|e| e.message.clone())?
        .raw()
        .ok_or_else(|| "expected a SHA-256 content digest".to_string())?
        .clone();
    let digest = quake_persistence::save_profiles::read_digest(&digest_raw)
        .map_err(|e| e.message.clone())?;
    let composition_reader = identity_reader
        .field("composition")
        .map_err(|e| e.message.clone())?;
    composition_reader
        .field("schemaVersion")
        .map_err(|e| e.message.clone())?
        .literal_i64(1)
        .map_err(|e| e.message.clone())?;
    let snapshot_schema = composition_reader
        .field("snapshotSchema")
        .map_err(|e| e.message.clone())?
        .literal_string(UNIFIED_COMPOSITION_SNAPSHOT_SCHEMA)
        .map_err(|e| e.message.clone())?;
    let actor_configs = composition_reader
        .field("actorConfigurations")
        .map_err(|e| e.message.clone())?
        .list(|entry| Ok(entry.raw().cloned().unwrap_or(serde_json::Value::Null)))
        .map_err(|e| e.message.clone())?;
    if !actor_configs.is_empty() {
        return Err("actor configurations are negotiated by frame".to_string());
    }
    let recipe_reader = composition_reader
        .field("recipe")
        .map_err(|e| e.message.clone())?;
    let recipe = read_executable_recipe(&recipe_reader).map_err(|e| e.message.clone())?;
    let sidecars = read_offer_sidecars(
        &composition_reader
            .field("sidecars")
            .map_err(|e| e.message.clone())?,
    )
    .map_err(|e| e.message.clone())?;
    let mut seen_sidecars = std::collections::HashSet::new();
    for sidecar in &sidecars {
        let key = format!("{}/{}", sidecar.content, sidecar.path);
        if !seen_sidecars.insert(key) {
            return Err("Repeated unified map sidecar".to_string());
        }
    }
    let composition_value = composition_reader
        .raw()
        .ok_or_else(|| "expected a unified composition".to_string())?
        .clone();
    let canonical = offer_value_to_canonical(&composition_value)?;
    let computed = quake_network::session::composition_identity(&canonical)
        .map_err(|e| e.to_string())?
        .digest;
    if computed != digest {
        return Err("noncanonical or mismatched unified composition".to_string());
    }
    let mode = inner
        .field("mode")
        .map_err(|e| e.message.clone())?
        .choice(&["singleplayer", "coop", "deathmatch"])
        .map_err(|e| e.message.clone())?;
    let max_clients = inner
        .field("maxClients")
        .map_err(|e| e.message.clone())?
        .integer(1)
        .map_err(|e| e.message.clone())?;
    if max_clients > 256 {
        return Err("number exceeds protocol limit".to_string());
    }
    Ok(UnifiedControl::Offer {
        epoch,
        composition: CompositionIdentity {
            digest,
            composition: SessionComposition {
                schema_version: 1,
                recipe,
                snapshot_schema,
                actor_configurations: Vec::new(),
                sidecars,
            },
        },
        mode,
        max_clients: max_clients as u32,
    })
}

/// `encodeUnifiedControl` application legs over the contracts
/// [`UnifiedControl`]. The offer leg keeps the TS full-composition wire
/// form through the recipe codec; the component-command and events legs
/// keep the TS wire form; the remaining legs delegate to the
/// `network_hosts` codec.
pub fn encode_application_control(control: &UnifiedControl) -> Result<Vec<u8>, String> {
    match control {
        UnifiedControl::Offer {
            epoch,
            composition,
            mode,
            max_clients,
        } => encode_offer_control(*epoch, composition, mode, *max_clients),
        UnifiedControl::ComponentCommand {
            epoch,
            owner,
            generation,
            args,
        } => {
            if *epoch == 0 {
                return Err("number exceeds protocol limit".to_string());
            }
            let value = serde_json::json!({
                "schema": UNIFIED_CONTROL_SCHEMA,
                "version": UNIFIED_CONTROL_VERSION,
                "value": {
                    "kind": "component-command",
                    "epoch": epoch,
                    "owner": {"provider": owner.provider, "generation": owner.generation},
                    "generation": generation,
                    "args": args,
                },
            });
            encode_control_envelope(value)
        }
        UnifiedControl::Events {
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
        other => {
            let host = contract_control_to_host(other)?;
            Ok(crate::network_hosts::encode_control(&host))
        }
    }
}

/// `decodeUnifiedControl` application legs over the contracts
/// [`UnifiedControl`]: kinds come from the `qts-control` envelope; the
/// legacy legs delegate to the `network_hosts` codec, the
/// component-command/events legs keep the TS wire form (owner-object;
/// raw payload bytes), and the `offer` leg decodes the full composition
/// through the recipe codec.
pub fn decode_application_control(bytes: &[u8]) -> Result<UnifiedControl, String> {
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
        "offer" => decode_offer_control(bytes),
        "events" => decode_events_passthrough(bytes),
        "component-command" => decode_component_command_control(bytes),
        "ready" | "admitted" | "resources" | "command" | "userinfo" | "disconnect" => {
            let host = crate::network_hosts::decode_control(bytes)?;
            host_control_to_contracts(host)
        }
        _ => Err("unknown unified control".to_string()),
    }
}

/// `decodeUnifiedControl` events leg as raw envelope pass-through (the
/// TS events form carries opaque payload/simulation bytes; executing
/// their codecs is the [`decode_wire_control`] leg's job).
fn decode_events_passthrough(bytes: &[u8]) -> Result<UnifiedControl, String> {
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
    Ok(UnifiedControl::Events {
        epoch,
        frame,
        payload,
        simulation,
    })
}

/// `decodeUnifiedControl` component-command leg: owner-object wire form
/// (`readComponentOwner`), top-level generation bounded to
/// `Number.MAX_SAFE_INTEGER`, and 1..=128 `bounded` string args.
fn decode_component_command_control(bytes: &[u8]) -> Result<UnifiedControl, String> {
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
    if kind != "component-command" {
        return Err("unknown unified control".to_string());
    }
    let epoch = control_epoch(&inner)?;
    let owner_reader = inner.field("owner").map_err(|e| e.message.clone())?;
    let owner = crate::sim_host_unified::read_component_owner_host(&owner_reader)
        .map_err(|e| e.message.clone())?;
    let generation = inner
        .field("generation")
        .map_err(|e| e.message.clone())?
        .integer(0)
        .map_err(|e| e.message.clone())?;
    if generation > 9_007_199_254_740_991 {
        return Err("number exceeds protocol limit".to_string());
    }
    let args = inner
        .field("args")
        .map_err(|e| e.message.clone())?
        .list(|item| {
            let text = item.string()?;
            if text.len() <= 8192 && !text.contains('\0') {
                Ok(text)
            } else {
                item.fail("invalid protocol string")
            }
        })
        .map_err(|e| e.message.clone())?;
    if args.is_empty() || args.len() > 128 {
        return Err("invalid component command".to_string());
    }
    Ok(UnifiedControl::ComponentCommand {
        epoch,
        owner: PresentationOwner {
            provider: owner.provider,
            generation: owner.generation,
        },
        generation: generation as u64,
        args,
    })
}

/// `encodeUnifiedInputs` over the contracts [`UnifiedInputBatch`],
/// delegating to the `quake-persistence` codec (sequences/epoch are
/// `i64` there, so `u64` sequences above `i64::MAX` are refused).
pub fn encode_application_inputs(batch: &UnifiedInputBatch) -> Result<Vec<u8>, String> {
    let mut commands = Vec::with_capacity(batch.commands.len());
    for input in &batch.commands {
        let sequence = i64::try_from(input.sequence)
            .map_err(|_| "number exceeds protocol limit".to_string())?;
        commands.push(PersistedInput {
            sequence,
            command: input.command.clone(),
            arsenal: input.arsenal.clone(),
        });
    }
    encode_persisted_inputs(&PersistedInputBatch {
        epoch: i64::from(batch.epoch),
        commands,
    })
    .map_err(|e| e.message.clone())
}

/// `decodeUnifiedInputs` over the contracts [`UnifiedInputBatch`]:
/// sequence/epoch bounds and the command/arsenal readers are the
/// `quake-persistence` codec's.
pub fn decode_application_inputs(bytes: &[u8]) -> Result<UnifiedInputBatch, String> {
    let persisted = decode_persisted_inputs(bytes).map_err(|e| e.message.clone())?;
    let epoch =
        u32::try_from(persisted.epoch).map_err(|_| "number exceeds protocol limit".to_string())?;
    let mut commands = Vec::with_capacity(persisted.commands.len());
    for input in persisted.commands {
        let sequence = u64::try_from(input.sequence)
            .map_err(|_| "number exceeds protocol limit".to_string())?;
        commands.push(UnifiedInput {
            sequence,
            command: input.command,
            arsenal: input.arsenal,
        });
    }
    Ok(UnifiedInputBatch { epoch, commands })
}

/// `encodeUnifiedHandshake` over the contracts [`UnifiedHandshake`],
/// delegating to the `quake-persistence` codec.
pub fn encode_application_handshake(handshake: &UnifiedHandshake) -> Result<Vec<u8>, String> {
    let persisted = match handshake {
        UnifiedHandshake::Hello { nonce } => PersistedHandshake::Hello {
            nonce: nonce.clone(),
        },
        UnifiedHandshake::Challenge { nonce, token } => PersistedHandshake::Challenge {
            nonce: nonce.clone(),
            token: token.clone(),
        },
        UnifiedHandshake::Connect { nonce, token } => PersistedHandshake::Connect {
            nonce: nonce.clone(),
            token: token.clone(),
        },
    };
    encode_persisted_handshake(&persisted).map_err(|e| e.message.clone())
}

/// `decodeUnifiedHandshake` over the contracts [`UnifiedHandshake`]:
/// malformed or foreign datagrams return `None` and never acquire
/// storage, like the TS `null`.
pub fn decode_application_handshake(bytes: &[u8]) -> Option<UnifiedHandshake> {
    match decode_persisted_handshake(bytes)? {
        PersistedHandshake::Hello { nonce } => Some(UnifiedHandshake::Hello { nonce }),
        PersistedHandshake::Challenge { nonce, token } => {
            Some(UnifiedHandshake::Challenge { nonce, token })
        }
        PersistedHandshake::Connect { nonce, token } => {
            Some(UnifiedHandshake::Connect { nonce, token })
        }
    }
}
