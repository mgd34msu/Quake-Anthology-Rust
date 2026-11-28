// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified frame value readers and writers.
//! Port of `src/app/bootstrap/network/unified-frame-values.ts`
//! (`wireActor`, `readPlayerView`, `readPlayerUi`, `readModel` and the
//! `writeComponentUpdate` / `writeComponentFrames` writers in
//! `src/app/bootstrap/network/unified-components.ts`), plus
//! `readComponentFrames` / `readComponentOwner` from that file.
//! The `readComponentUpdate` leg lives in `unified_components.rs`.
//! Actor decoding keeps the wire shape as `SavedActorId`; the session
//! `UnifiedIdentityDecoder` registry and the QVM record byte codecs
//! stay host-bound (frames carry player/entity states as wire bytes).

use std::collections::HashSet;

use quake_contracts::execution::QvmAbiProfile;
use quake_contracts::mods::ModIdentity;
use serde_json::Value;

use crate::armor::{read_armor, read_inventory_entry, ArmorState, InventoryEntry};
use crate::held_weapon_decl::{read_held_weapon_declaration, HeldWeapon};
use crate::item_icon::{read_source_item_icon, WeaponHudIcon};
use crate::presentation_game_state::SourceGameStateRecord;
use crate::presentation_snapshot::{qvm_entity_state_bytes, qvm_player_state_bytes};
use crate::q1_foundation::read_saved_actor;
use crate::recipe::{read_content_id, read_provider, ProviderReference};
use crate::save_image::SavedActorId;
use crate::save_value::{bytes_json, color, namespaced, SaveFormatError, SaveReader};
use crate::unified_components::{
    read_native_frames, write_native_frames, write_native_states, UnifiedComponentUpdate,
    UnifiedNativeFrame,
};

/// `wireActor` in `src/app/bootstrap/network/unified-frame-values.ts`.
pub fn wire_actor(actor: &SavedActorId) -> Value {
    serde_json::json!({ "slot": actor.slot, "generation": actor.generation })
}

/// `actor` in `src/app/bootstrap/network/unified-frame-values.ts`.
pub fn read_actor(reader: &SaveReader<'_>) -> Result<SavedActorId, SaveFormatError> {
    read_saved_actor(reader)
}

/// `PresentationOwner` in `src/app/bootstrap/network/unified-components.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PresentationOwner {
    pub provider: String,
    pub generation: i64,
}

/// `CinematicFrame` in `src/media/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CinematicFrame {
    pub rgba: Vec<u8>,
    pub width: i64,
    pub height: i64,
    pub index: i64,
    pub loop_index: i64,
    pub source_time: f64,
    pub time: f64,
}

/// `readCinematicFrame` in `src/media/types.ts`.
pub fn read_cinematic_frame(
    reader: &SaveReader<'_>,
) -> Result<Option<CinematicFrame>, SaveFormatError> {
    reader.nullable(|value| {
        let width = value.field("width")?.integer(1)?;
        let height = value.field("height")?.integer(1)?;
        let rgba = value.field("rgba")?.bytes()?;
        if width.checked_mul(height).map(|extent| extent * 4) != Some(rgba.len() as i64) {
            return value.fail("frame dimensions differ from pixels");
        }
        Ok(CinematicFrame {
            rgba,
            width,
            height,
            index: value.field("index")?.integer(0)?,
            loop_index: value.field("loop")?.integer(0)?,
            source_time: value.field("sourceTime")?.finite()?,
            time: value.field("time")?.finite()?,
        })
    })
}

/// `TraceHit` in `src/contracts/scene.ts` (wire form: actor kept as
/// `SavedActorId`; the session `ActorId` stays host-bound).
#[derive(Clone, Debug, PartialEq)]
pub enum TraceHit {
    None,
    World { model: i64 },
    Actor { actor: SavedActorId },
}

/// `saveHit` in `src/app/bootstrap/simulation/player-checkpoint.ts`.
pub fn save_hit(hit: &TraceHit) -> serde_json::Value {
    match hit {
        TraceHit::None => serde_json::json!({"kind": "none"}),
        TraceHit::World { model } => serde_json::json!({"kind": "world", "model": model}),
        TraceHit::Actor { actor } => {
            serde_json::json!({"kind": "actor", "actor": {"slot": actor.slot, "generation": actor.generation}})
        }
    }
}

/// `readHit` in `src/app/bootstrap/simulation/player-checkpoint.ts`.
/// `reference` resolves the saved actor; the default keeps the wire shape.
pub fn read_hit(reader: &SaveReader<'_>) -> Result<TraceHit, SaveFormatError> {
    match reader
        .field("kind")?
        .choice(&["none", "world", "actor"])?
        .as_str()
    {
        "none" => Ok(TraceHit::None),
        "world" => Ok(TraceHit::World {
            model: reader.field("model")?.integer(0)?,
        }),
        _ => Ok(TraceHit::Actor {
            actor: read_actor(&reader.field("actor")?)?,
        }),
    }
}

/// `readComponentOwner` in `src/app/bootstrap/network/unified-components.ts`.
pub fn read_component_owner(reader: &SaveReader<'_>) -> Result<PresentationOwner, SaveFormatError> {
    let generation = reader.field("generation")?.integer(1)?;
    Ok(PresentationOwner {
        provider: namespaced(&reader.field("provider")?)?,
        generation,
    })
}

// ---------------------------------------------------------------------------
// Component frames (`readComponentFrames`)
// ---------------------------------------------------------------------------

/// Snapshot half of `UnifiedComponentFrame`
/// (`QvmPresentationContext["snapshot"]` in
/// `compat/qvm/mod-presentation.ts`); the QVM player-state record
/// stays as wire bytes (byte decoding is host-bound).
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedComponentFrameSnapshot {
    pub server_time: i64,
    pub player_state: Vec<u8>,
}

/// Snapshot half of `UnifiedComponentFrame.scene`
/// (`QvmSceneContext["snapshot"]` minus `number` in
/// `compat/qvm/mod-presentation.ts`); the scene shares the frame
/// snapshot's player state in TS, so only entity-state records
/// ride here, kept as wire bytes (byte decoding is host-bound).
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedComponentSceneSnapshot {
    pub server_time: i64,
    pub flags: i64,
    pub area_mask: Vec<u8>,
    pub entities: Vec<Vec<u8>>,
    pub server_command_sequence: i64,
}

/// `UnifiedComponentFrame.scene`
/// (`Omit<QvmSceneContext, ...>` in
/// `compat/qvm/mod-presentation.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedComponentScene {
    pub revision: i64,
    pub snapshot: UnifiedComponentSceneSnapshot,
}

/// One row of `QvmSceneContext["actors"]` (the frame `bindings`).
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedComponentBinding {
    pub actor: SavedActorId,
    pub slot: i64,
    pub owned: bool,
}

/// `UnifiedComponentFrame` in
/// `src/app/bootstrap/network/unified-components.ts` (wire form:
/// actors kept as `SavedActorId`; QVM player/entity states kept as
/// wire bytes; the session `UnifiedIdentityDecoder` registry stays
/// host-bound).
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedComponentFrame {
    pub owner: PresentationOwner,
    pub generation: i64,
    pub abi: String,
    pub viewer: SavedActorId,
    pub client_number: i64,
    pub game_state_revision: i64,
    pub snapshot: UnifiedComponentFrameSnapshot,
    pub weapon_presented: bool,
    pub bindings: Vec<UnifiedComponentBinding>,
    pub scene: Option<UnifiedComponentScene>,
}

/// `UnifiedComponentFrames` in
/// `src/app/bootstrap/network/unified-components.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedComponentFrames {
    pub revision: i64,
    pub sources: Vec<UnifiedComponentFrame>,
    pub native: Vec<UnifiedNativeFrame>,
}

fn component_integer(
    reader: &SaveReader<'_>,
    minimum: i64,
    maximum: i64,
) -> Result<i64, SaveFormatError> {
    let value = reader.integer(minimum)?;
    if value > maximum {
        return reader.fail("component integer exceeds its range");
    }
    Ok(value)
}

fn component_bytes(reader: &SaveReader<'_>, length: usize) -> Result<Vec<u8>, SaveFormatError> {
    let result = reader.bytes()?;
    if result.len() != length {
        return reader.fail("invalid original source record extent");
    }
    Ok(result)
}

fn component_owner_set(
    reader: &SaveReader<'_>,
    owners: &[&PresentationOwner],
    message: &str,
) -> Result<(), SaveFormatError> {
    let mut seen = HashSet::new();
    if owners.len() > 256 || owners.iter().any(|owner| !seen.insert(&owner.provider)) {
        return reader.fail(message);
    }
    Ok(())
}

/// `readComponentFrames` in
/// `src/app/bootstrap/network/unified-components.ts` (native half
/// delegated to `readNativeFrames` in `unified-native-components.ts`).
/// QVM player-state vector finiteness stays with the host decoder.
pub fn read_component_frames(
    reader: &SaveReader<'_>,
) -> Result<UnifiedComponentFrames, SaveFormatError> {
    let sources = reader.field("sources")?.list(|source| {
        let abi = source
            .field("abi")?
            .choice(&["q3-modern", "q3-1.16n-base"])?;
        let profile = match abi.as_str() {
            "q3-1.16n-base" => QvmAbiProfile::Base116n,
            _ => QvmAbiProfile::Modern,
        };
        let snapshot = source.field("snapshot")?;
        let player_state = component_bytes(
            &snapshot.field("playerState")?,
            qvm_player_state_bytes(profile),
        )?;
        let bindings = source.field("bindings")?.list(|binding| {
            Ok(UnifiedComponentBinding {
                actor: read_actor(&binding.field("actor")?)?,
                slot: component_integer(&binding.field("slot")?, 0, 1023)?,
                owned: binding.field("owned")?.boolean()?,
            })
        })?;
        let mut slots = HashSet::new();
        if bindings.len() > 1024 || bindings.iter().any(|binding| !slots.insert(binding.slot)) {
            return source.fail("duplicate source actor slots");
        }
        let scene = source.field("scene")?.nullable(|value| {
            let state = value.field("snapshot")?;
            let entities = state
                .field("entities")?
                .list(|entity| component_bytes(&entity, qvm_entity_state_bytes(profile)))?;
            let mut numbers = HashSet::new();
            if entities.len() > 256
                || entities.iter().any(|entity| {
                    // Entity `number` is the first word (little-endian).
                    let number = i32::from_le_bytes(entity[0..4].try_into().unwrap());
                    !numbers.insert(number)
                })
            {
                return value.fail("invalid visible source entity set");
            }
            Ok(UnifiedComponentScene {
                revision: component_integer(&value.field("revision")?, 0, i64::MAX)?,
                snapshot: UnifiedComponentSceneSnapshot {
                    server_time: component_integer(&state.field("serverTime")?, 0, 2_147_483_647)?,
                    flags: component_integer(&state.field("flags")?, 0, 255)?,
                    area_mask: component_bytes(&state.field("areaMask")?, 32)?,
                    entities,
                    server_command_sequence: component_integer(
                        &state.field("serverCommandSequence")?,
                        0,
                        2_147_483_647,
                    )?,
                },
            })
        })?;
        Ok(UnifiedComponentFrame {
            owner: read_component_owner(&source.field("owner")?)?,
            generation: component_integer(&source.field("generation")?, 0, i64::MAX)?,
            abi,
            viewer: read_actor(&source.field("viewer")?)?,
            client_number: component_integer(&source.field("clientNumber")?, 0, 1023)?,
            game_state_revision: component_integer(
                &source.field("gameStateRevision")?,
                0,
                i64::MAX,
            )?,
            snapshot: UnifiedComponentFrameSnapshot {
                server_time: component_integer(&snapshot.field("serverTime")?, 0, 2_147_483_647)?,
                player_state,
            },
            weapon_presented: source.field("weaponPresented")?.boolean()?,
            bindings,
            scene,
        })
    })?;
    let native = read_native_frames(&reader.field("native")?)?;
    let frame_owners: Vec<&PresentationOwner> =
        sources.iter().map(|source| &source.owner).collect();
    component_owner_set(reader, &frame_owners, "invalid component frame owner set")?;
    let mut all_owners = frame_owners.clone();
    all_owners.extend(native.iter().map(|source| &source.owner));
    component_owner_set(reader, &all_owners, "invalid component owner set")?;
    Ok(UnifiedComponentFrames {
        revision: component_integer(&reader.field("revision")?, 0, i64::MAX)?,
        sources,
        native,
    })
}

// ---------------------------------------------------------------------------
// Component writers (`writeComponentUpdate` / `writeComponentFrames`)
// ---------------------------------------------------------------------------

/// `ModIdentity` wire object, shared with `writeNativeStates` in
/// `unified_components.rs`.
fn component_identity_value(identity: &ModIdentity) -> Value {
    serde_json::json!({
        "selection": { "product": identity.selection.product, "id": identity.selection.id },
        "source": { "provider": identity.source_provider, "content": identity.source_content },
        "declarationDigest": identity.declaration_digest,
        "modules": identity.modules.iter().map(|module| serde_json::json!({
            "id": module.id,
            "artifactPath": module.artifact_path,
            "digest": module.digest,
            "revision": module.revision,
        })).collect::<Vec<_>>(),
        "providers": identity.providers.iter().map(|row| serde_json::json!({
            "provider": row.provider,
            "schema": row.schema,
            "version": row.version,
        })).collect::<Vec<_>>(),
    })
}

/// `writeState` in `src/app/bootstrap/network/unified-components.ts`.
fn component_game_state_value(state: &SourceGameStateRecord) -> Value {
    serde_json::json!({
        "stringOffsets": state.string_offsets.as_slice(),
        "stringData": bytes_json(&state.string_data),
        "dataCount": state.data_count,
    })
}

/// `writeComponentUpdate` in
/// `src/app/bootstrap/network/unified-components.ts` (the native half
/// delegates to `writeNativeStates` in `unified_components.rs`).
pub fn write_component_update(update: &UnifiedComponentUpdate) -> Value {
    let sources: Vec<Value> = update
        .sources
        .iter()
        .map(|source| {
            let game_state = match &source.game_state {
                None => Value::Null,
                Some(state) => component_game_state_value(state),
            };
            serde_json::json!({
                "owner": { "provider": source.owner.provider, "generation": source.owner.generation },
                "identity": component_identity_value(&source.identity),
                "generation": source.generation,
                "abi": source.abi,
                "runtime": source.runtime,
                "gameStateRevision": source.game_state_revision,
                "gameState": game_state,
                "commandBase": source.command_base,
                "commands": source.commands.iter().map(|command| serde_json::json!({
                    "sequence": command.sequence,
                    "arguments": command.arguments,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    serde_json::json!({
        "revision": update.revision,
        "native": write_native_states(&update.native),
        "sources": sources,
    })
}

/// `writeComponentFrames` in
/// `src/app/bootstrap/network/unified-components.ts` (the native half
/// delegates to `writeNativeFrames` in `unified_components.rs`).
/// QVM record re-encoding is identity here because the wire form
/// already carries the encoded player/entity state bytes.
pub fn write_component_frames(frames: &UnifiedComponentFrames) -> Value {
    let sources: Vec<Value> = frames
        .sources
        .iter()
        .map(|source| {
            let player_state = bytes_json(&source.snapshot.player_state);
            let bindings: Vec<Value> = source
                .bindings
                .iter()
                .map(|binding| {
                    serde_json::json!({
                        "actor": wire_actor(&binding.actor),
                        "slot": binding.slot,
                        "owned": binding.owned,
                    })
                })
                .collect();
            let scene = match &source.scene {
                None => Value::Null,
                Some(scene) => {
                    let entities: Vec<Value> =
                        scene.snapshot.entities.iter().map(|entity| bytes_json(entity)).collect();
                    serde_json::json!({
                        "revision": scene.revision,
                        "snapshot": {
                            "serverTime": scene.snapshot.server_time,
                            "flags": scene.snapshot.flags,
                            "areaMask": bytes_json(&scene.snapshot.area_mask),
                            "playerState": player_state,
                            "entities": entities,
                            "serverCommandSequence": scene.snapshot.server_command_sequence,
                        },
                    })
                }
            };
            serde_json::json!({
                "owner": { "provider": source.owner.provider, "generation": source.owner.generation },
                "generation": source.generation,
                "abi": source.abi,
                "viewer": wire_actor(&source.viewer),
                "clientNumber": source.client_number,
                "gameStateRevision": source.game_state_revision,
                "snapshot": {
                    "serverTime": source.snapshot.server_time,
                    "playerState": player_state,
                },
                "weaponPresented": source.weapon_presented,
                "bindings": bindings,
                "scene": scene,
            })
        })
        .collect();
    serde_json::json!({
        "revision": frames.revision,
        "native": write_native_frames(&frames.native),
        "sources": sources,
    })
}

// ---------------------------------------------------------------------------
// PlayerView (`readPlayerView`)
// ---------------------------------------------------------------------------

/// `PlayerView` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerView {
    pub client_view_offset_delta: Option<(f64, f64, f64)>,
    pub blend: Option<(f64, f64, f64, f64)>,
    pub damage_blend: Option<(f64, f64, f64, f64)>,
    pub origin: (f64, f64, f64),
    pub angles: (f64, f64, f64),
    pub view_height: f64,
    pub kick_angles: Option<(f64, f64, f64)>,
    pub field_of_view: Option<f64>,
    pub foreign_character_death: bool,
    pub pitch_drift: Option<PitchDrift>,
}

/// `PlayerView.pitchDrift`.
#[derive(Clone, Debug, PartialEq)]
pub struct PitchDrift {
    pub grounded: bool,
    pub ideal_pitch: f64,
    pub disabled: bool,
}

/// `readPlayerView` in `src/app/bootstrap/network/unified-frame-values.ts`.
pub fn read_player_view(reader: &SaveReader<'_>) -> Result<PlayerView, SaveFormatError> {
    let blend = optional_field(reader, "blend", |f| color(&f))?;
    let damage_blend = optional_field(reader, "damageBlend", |f| color(&f))?;
    let kick_angles = optional_field(reader, "kickAngles", |f| crate::save_value::vector(&f))?;
    let field_of_view = optional_field(reader, "fieldOfView", |f| f.finite())?;
    let death = optional_field(reader, "foreignCharacterDeath", |f| f.literal_bool(true))?;
    let client_view_offset_delta = optional_field(reader, "clientViewOffsetDelta", |f| {
        crate::save_value::vector(&f)
    })?;
    let pitch_drift = optional_field(reader, "pitchDrift", |f| {
        Ok(PitchDrift {
            grounded: f.field("grounded")?.boolean()?,
            ideal_pitch: f.field("idealPitch")?.finite()?,
            disabled: f.field("disabled")?.boolean()?,
        })
    })?;
    Ok(PlayerView {
        client_view_offset_delta,
        blend,
        damage_blend,
        origin: crate::save_value::vector(&reader.field("origin")?)?,
        angles: crate::save_value::vector(&reader.field("angles")?)?,
        view_height: reader.field("viewHeight")?.finite()?,
        kick_angles,
        field_of_view,
        foreign_character_death: death.is_some(),
        pitch_drift,
    })
}

fn optional_field<T, F: Fn(SaveReader<'_>) -> Result<T, SaveFormatError>>(
    reader: &SaveReader<'_>,
    name: &str,
    read: F,
) -> Result<Option<T>, SaveFormatError> {
    let field = reader.field(name)?;
    match field.raw() {
        None => Ok(None),
        Some(_) => read(field).map(Some),
    }
}

// ---------------------------------------------------------------------------
// PlayerUi (`readPlayerUi`)
// ---------------------------------------------------------------------------

/// `PlayerUiItem` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerUiItem {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub source_ordinal: i64,
    pub owned: bool,
    pub has_ammo: bool,
    pub count: Option<f64>,
    pub warning_count: f64,
}

/// `ActivePowerupTimer` in `src/contracts/gameplay.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ActivePowerupTimer {
    pub item: String,
    pub label: String,
    pub remaining_seconds: f64,
}

/// `WeaponHudStatus` in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponHudStatus {
    pub source: ProviderReference,
    pub item: String,
    pub label: String,
    pub ammo: WeaponHudAmmo,
}

/// `WeaponHudStatus.ammo`.
#[derive(Clone, Debug, PartialEq)]
pub enum WeaponHudAmmo {
    Unmetered,
    Finite {
        item: String,
        count: f64,
        has_ammo_to_start: bool,
        low: bool,
    },
}

/// `NativeInventoryPresentation` in `src/compat/q2/native-primary-inventory.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeInventoryPresentation {
    Weapon {
        source: ProviderReference,
        weapon: String,
    },
    Ammunition {
        source: ProviderReference,
        weapon: String,
    },
    Item {
        source: ProviderReference,
        icon: Option<WeaponHudIcon>,
    },
}

/// Native inventory readout row inside `PlayerUi.nativeInventory`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeInventoryReadout {
    pub items: Vec<NativeInventoryRow>,
    pub selected: Option<String>,
    pub presentation: Option<NativeInventoryPresentation>,
}

/// `PlayerUi.nativeInventory.items` row.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeInventoryRow {
    pub item: String,
    pub label: String,
    pub count: f64,
}

/// `PlayerUi` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerUi {
    pub selected_arsenal: bool,
    pub native_inventory: Option<NativeInventoryReadout>,
    pub health: f64,
    pub armor: ArmorState,
    pub active_weapon: Option<String>,
    pub ammo: Option<AmmoEntry>,
    pub inventory: Vec<InventoryEntry>,
    pub arsenal_warning: String,
    pub powerups: Vec<ActivePowerupTimer>,
    pub items: Vec<PlayerUiItem>,
    pub weapon_status: Option<WeaponHudStatus>,
}

/// `PlayerUi.ammo` entry.
#[derive(Clone, Debug, PartialEq)]
pub struct AmmoEntry {
    pub item: String,
    pub count: f64,
}

/// `readPlayerUi` in `src/app/bootstrap/network/unified-frame-values.ts`.
pub fn read_player_ui(reader: &SaveReader<'_>) -> Result<PlayerUi, SaveFormatError> {
    let selected_arsenal = optional_field(reader, "selectedArsenal", |f| f.literal_bool(true))?;
    let native_inventory =
        optional_field(reader, "nativeInventory", |f| read_native_inventory(&f))?;
    let weapon_status = reader
        .field("weaponStatus")?
        .nullable(|f| read_weapon_status(&f))?;
    Ok(PlayerUi {
        selected_arsenal: selected_arsenal.is_some(),
        native_inventory,
        health: reader.field("health")?.finite()?,
        armor: read_armor(&reader.field("armor")?)?,
        active_weapon: reader.field("activeWeapon")?.nullable(|f| namespaced(&f))?,
        ammo: reader.field("ammo")?.nullable(|f| {
            Ok(AmmoEntry {
                item: namespaced(&f.field("item")?)?,
                count: f.field("count")?.finite()?,
            })
        })?,
        inventory: reader
            .field("inventory")?
            .list(|f| read_inventory_entry(&f))?,
        arsenal_warning: reader
            .field("arsenalWarning")?
            .choice(&["none", "low", "empty"])?,
        powerups: reader.field("powerups")?.list(|f| {
            Ok(ActivePowerupTimer {
                item: namespaced(&f.field("item")?)?,
                label: f.field("label")?.string()?,
                remaining_seconds: f.field("remainingSeconds")?.finite()?,
            })
        })?,
        items: reader.field("items")?.list(|f| {
            Ok(PlayerUiItem {
                id: namespaced(&f.field("id")?)?,
                label: f.field("label")?.string()?,
                kind: f.field("kind")?.choice(&["weapon", "powerup"])?,
                source_ordinal: f.field("sourceOrdinal")?.integer(i64::MIN)?,
                owned: f.field("owned")?.boolean()?,
                has_ammo: f.field("hasAmmo")?.boolean()?,
                count: f.field("count")?.nullable(|n| n.finite())?,
                warning_count: f.field("warningCount")?.finite()?,
            })
        })?,
        weapon_status,
    })
}

fn read_native_inventory(
    reader: &SaveReader<'_>,
) -> Result<NativeInventoryReadout, SaveFormatError> {
    let presentation = optional_field(reader, "presentation", |p| {
        let source = read_provider(&p.field("source")?)?;
        let kind = p.field("kind")?.choice(&["weapon", "ammunition", "item"])?;
        match kind.as_str() {
            "item" => p
                .field("icon")?
                .nullable(|f| read_source_item_icon(&f, &source.content))
                .map(|icon| NativeInventoryPresentation::Item { source, icon }),
            other => namespaced(&p.field("weapon")?).map(|weapon| match other {
                "weapon" => NativeInventoryPresentation::Weapon { source, weapon },
                _ => NativeInventoryPresentation::Ammunition { source, weapon },
            }),
        }
    })?;
    Ok(NativeInventoryReadout {
        items: reader.field("items")?.list(|f| {
            Ok(NativeInventoryRow {
                item: namespaced(&f.field("item")?)?,
                label: f.field("label")?.string()?,
                count: f.field("count")?.finite()?,
            })
        })?,
        selected: reader.field("selected")?.nullable(|f| namespaced(&f))?,
        presentation,
    })
}

fn read_weapon_status(reader: &SaveReader<'_>) -> Result<WeaponHudStatus, SaveFormatError> {
    let ammo_reader = reader.field("ammo")?;
    let kind = ammo_reader
        .field("kind")?
        .choice(&["unmetered", "finite"])?;
    let ammo = if kind == "unmetered" {
        WeaponHudAmmo::Unmetered
    } else {
        WeaponHudAmmo::Finite {
            item: namespaced(&ammo_reader.field("item")?)?,
            count: ammo_reader.field("count")?.finite()?,
            has_ammo_to_start: ammo_reader.field("hasAmmoToStart")?.boolean()?,
            low: ammo_reader.field("low")?.boolean()?,
        }
    };
    Ok(WeaponHudStatus {
        source: read_provider(&reader.field("source")?)?,
        item: namespaced(&reader.field("item")?)?,
        label: reader.field("label")?.string()?,
        ammo,
    })
}

// ---------------------------------------------------------------------------
// SimulationPresentation (`readModel`)
// ---------------------------------------------------------------------------

/// `SimulationPresentation` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationPresentation {
    pub actor: SavedActorId,
    pub content: String,
    pub family: String,
    pub path: String,
    pub frame: i64,
    pub old_frame: i64,
    pub skin: i64,
    pub effects: i64,
    pub render_flags: i64,
    pub origin: (f64, f64, f64),
    pub angles: (f64, f64, f64),
    pub scale: f64,
    pub visible: bool,
    pub view_weapon: bool,
    pub replaces_body: bool,
    pub render_owner: bool,
    pub held_weapon: Option<HeldWeapon>,
    pub native_held_weapon: bool,
    pub weapon_item: Option<String>,
    pub flare: Option<SceneFlare>,
    pub back_lerp: Option<f64>,
    pub skin_path: Option<Option<String>>,
    pub indexed_skin: Option<IndexedModelSkin>,
    pub player_colors: Option<PlayerColors>,
    pub previous_origin: Option<(f64, f64, f64)>,
    pub model_beam: Option<ModelBeam>,
    pub shader_beam: Option<ShaderBeam>,
    pub model_attachments: Option<Vec<ModelAttachment>>,
    pub model_anchor: Option<ModelAnchor>,
    pub q3_grapple_cable: Option<Q3GrappleCable>,
    pub alpha: Option<f64>,
    pub q3_weapon: Option<Q3Weapon>,
}

/// `SimulationPresentation.flare` (`SceneFlare`).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneFlare {
    pub image: String,
    pub fade_start: f64,
    pub fade_end: f64,
    pub scale: f64,
    pub color: (f64, f64, f64),
    pub rim_color: Option<(f64, f64, f64)>,
    pub lock_angle: bool,
}

/// `SimulationPresentation.indexedSkin` (`IndexedModelSkin`).
#[derive(Clone, Debug, PartialEq)]
pub struct IndexedModelSkin {
    pub name: String,
    pub width: i64,
    pub height: i64,
    pub pixels: Vec<u8>,
}

/// `SimulationPresentation.playerColors`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerColors {
    pub top: i64,
    pub bottom: i64,
}

/// `SimulationPresentation.modelBeam`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelBeam {
    pub segment_length: f64,
}

/// `SimulationPresentation.shaderBeam`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderBeam {
    pub path: String,
    pub end: (f64, f64, f64),
    pub width: i64,
}

/// `SimulationPresentation.modelAttachments` entry.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelAttachment {
    pub path: String,
    pub tag: String,
}

/// `SimulationPresentation.modelAnchor`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelAnchor {
    pub path: String,
    pub tag: String,
    pub offset: (f64, f64, f64),
    pub fov_above: i64,
    pub fov_scale: f64,
}

/// `SimulationPresentation.q3GrappleCable`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3GrappleCable {
    pub owner: SavedActorId,
    pub owner_origin: (f64, f64, f64),
    pub owner_angles: (f64, f64, f64),
    pub view_height: f64,
    pub offhand: bool,
    pub attached: bool,
    pub flight: String,
    pub pull: String,
    pub hold: String,
    pub segment_length: i64,
}

/// `SimulationPresentation.q3Weapon`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3Weapon {
    pub time_milliseconds: f64,
    pub torso_animation: i64,
    pub last_fire_milliseconds: Option<f64>,
    pub firing: bool,
    pub horizontal_speed: f64,
    pub bob_cycle: f64,
    pub weapon: i64,
}

/// `readModel` in `src/app/bootstrap/network/unified-frame-values.ts`.
pub fn read_model(reader: &SaveReader<'_>) -> Result<SimulationPresentation, SaveFormatError> {
    let held_weapon = {
        let field = reader.field("heldWeapon")?;
        match field.raw() {
            None => None,
            Some(value) => Some(read_held_weapon_declaration(value)?),
        }
    };
    let native_held_weapon = optional_field(reader, "nativeHeldWeapon", |f| f.literal_bool(true))?;
    let weapon_item = optional_field(reader, "weaponItem", |f| namespaced(&f))?;
    let flare = optional_field(reader, "flare", |f| {
        Ok(SceneFlare {
            image: f.field("image")?.string()?,
            fade_start: f.field("fadeStart")?.finite()?,
            fade_end: f.field("fadeEnd")?.finite()?,
            scale: f.field("scale")?.finite()?,
            color: crate::save_value::vector(&f.field("color")?)?,
            rim_color: f
                .field("rimColor")?
                .nullable(|v| crate::save_value::vector(&v))?,
            lock_angle: f.field("lockAngle")?.boolean()?,
        })
    })?;
    let back_lerp = optional_field(reader, "backLerp", |f| f.finite())?;
    let skin_path = optional_field(reader, "skinPath", |f| f.nullable(|s| s.string()))?;
    let indexed_skin = optional_field(reader, "indexedSkin", |f| {
        let width = f.field("width")?.integer(1)?;
        let height = f.field("height")?.integer(1)?;
        let pixels = f.field("pixels")?.bytes()?;
        if pixels.len() as i64 != width * height {
            return f.fail("indexed skin length differs");
        }
        Ok(IndexedModelSkin {
            name: f.field("name")?.string()?,
            width,
            height,
            pixels,
        })
    })?;
    let player_colors = optional_field(reader, "playerColors", |f| {
        Ok(PlayerColors {
            top: f.field("top")?.integer(i64::MIN)?,
            bottom: f.field("bottom")?.integer(i64::MIN)?,
        })
    })?;
    let previous_origin =
        optional_field(reader, "previousOrigin", |f| crate::save_value::vector(&f))?;
    let model_beam = optional_field(reader, "modelBeam", |f| {
        Ok(ModelBeam {
            segment_length: crate::save_value::non_negative(&f.field("segmentLength")?)?,
        })
    })?;
    let alpha = optional_field(reader, "alpha", |f| f.finite())?;
    let shader_beam = optional_field(reader, "shaderBeam", |f| {
        Ok(ShaderBeam {
            path: f.field("path")?.string()?,
            end: crate::save_value::vector(&f.field("end")?)?,
            width: f.field("width")?.integer(1)?,
        })
    })?;
    let model_attachments = optional_field(reader, "modelAttachments", |f| {
        f.list(|entry| {
            Ok(ModelAttachment {
                path: entry.field("path")?.string()?,
                tag: entry.field("tag")?.string()?,
            })
        })
    })?;
    let model_anchor = optional_field(reader, "modelAnchor", |f| {
        Ok(ModelAnchor {
            path: f.field("path")?.string()?,
            tag: f.field("tag")?.string()?,
            offset: crate::save_value::vector(&f.field("offset")?)?,
            fov_above: f.field("fovOffset")?.field("above")?.integer(1)?,
            fov_scale: f.field("fovOffset")?.field("scale")?.finite()?,
        })
    })?;
    let replaces_body = optional_field(reader, "replacesBody", |f| f.literal_bool(true))?;
    let render_owner =
        optional_field(reader, "renderOwner", |f| f.literal_string("source-client"))?;
    let q3_grapple_cable = optional_field(reader, "q3GrappleCable", |f| {
        Ok(Q3GrappleCable {
            owner: read_saved_actor(&f.field("owner")?)?,
            owner_origin: crate::save_value::vector(&f.field("ownerOrigin")?)?,
            owner_angles: crate::save_value::vector(&f.field("ownerAngles")?)?,
            view_height: f.field("viewHeight")?.finite()?,
            offhand: f.field("offhand")?.boolean()?,
            attached: f.field("attached")?.boolean()?,
            flight: f.field("flight")?.string()?,
            pull: f.field("pull")?.string()?,
            hold: f.field("hold")?.string()?,
            segment_length: f.field("segmentLength")?.integer(1)?,
        })
    })?;
    let q3_weapon = optional_field(reader, "q3Weapon", |f| {
        Ok(Q3Weapon {
            time_milliseconds: f.field("timeMilliseconds")?.finite()?,
            torso_animation: f.field("torsoAnimation")?.integer(i64::MIN)?,
            last_fire_milliseconds: f.field("lastFireMilliseconds")?.nullable(|n| n.finite())?,
            firing: f.field("firing")?.boolean()?,
            horizontal_speed: f.field("horizontalSpeed")?.finite()?,
            bob_cycle: f.field("bobCycle")?.finite()?,
            weapon: f.field("weapon")?.integer(i64::MIN)?,
        })
    })?;
    Ok(SimulationPresentation {
        actor: read_actor(&reader.field("actor")?)?,
        content: read_content_id(&reader.field("content")?)?,
        family: reader.field("family")?.choice(&["q1", "q2", "q3"])?,
        path: reader.field("path")?.string()?,
        frame: reader.field("frame")?.integer(i64::MIN)?,
        old_frame: reader.field("oldFrame")?.integer(i64::MIN)?,
        skin: reader.field("skin")?.integer(i64::MIN)?,
        effects: reader.field("effects")?.integer(i64::MIN)?,
        render_flags: reader.field("renderFlags")?.integer(i64::MIN)?,
        origin: crate::save_value::vector(&reader.field("origin")?)?,
        angles: crate::save_value::vector(&reader.field("angles")?)?,
        scale: reader.field("scale")?.finite()?,
        visible: reader.field("visible")?.boolean()?,
        view_weapon: reader.field("viewWeapon")?.boolean()?,
        replaces_body: replaces_body.is_some(),
        render_owner: render_owner.is_some(),
        held_weapon,
        native_held_weapon: native_held_weapon.is_some(),
        weapon_item,
        flare,
        back_lerp,
        skin_path,
        indexed_skin,
        player_colors,
        previous_origin,
        model_beam,
        shader_beam,
        model_attachments,
        model_anchor,
        q3_grapple_cable,
        alpha,
        q3_weapon,
    })
}
