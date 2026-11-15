// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified frame value readers.
//! Port of `src/app/bootstrap/network/unified-frame-values.ts`
//! (`wireActor`, `readPlayerView`, `readPlayerUi`, `readModel`).
//! Actor decoding keeps the wire shape as `SavedActorId`; the session
//! `UnifiedIdentityDecoder` registry stays host-bound.

use serde_json::Value;

use crate::armor::{read_armor, read_inventory_entry, ArmorState, InventoryEntry};
use crate::held_weapon_decl::{read_held_weapon_declaration, HeldWeapon};
use crate::item_icon::{read_source_item_icon, WeaponHudIcon};
use crate::q1_foundation::read_saved_actor;
use crate::recipe::{read_content_id, read_provider, ProviderReference};
use crate::save_image::SavedActorId;
use crate::save_value::{color, namespaced, SaveFormatError, SaveReader};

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
pub fn read_cinematic_frame(reader: &SaveReader<'_>) -> Result<Option<CinematicFrame>, SaveFormatError> {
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
        TraceHit::Actor { actor } => serde_json::json!({"kind": "actor", "actor": {"slot": actor.slot, "generation": actor.generation}}),
    }
}

/// `readHit` in `src/app/bootstrap/simulation/player-checkpoint.ts`.
/// `reference` resolves the saved actor; the default keeps the wire shape.
pub fn read_hit(reader: &SaveReader<'_>) -> Result<TraceHit, SaveFormatError> {
    match reader.field("kind")?.choice(&["none", "world", "actor"])?.as_str() {
        "none" => Ok(TraceHit::None),
        "world" => Ok(TraceHit::World { model: reader.field("model")?.integer(0)? }),
        _ => Ok(TraceHit::Actor { actor: read_actor(&reader.field("actor")?)? }),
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
    let client_view_offset_delta =
        optional_field(reader, "clientViewOffsetDelta", |f| crate::save_value::vector(&f))?;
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
    Weapon { source: ProviderReference, weapon: String },
    Ammunition { source: ProviderReference, weapon: String },
    Item { source: ProviderReference, icon: Option<WeaponHudIcon> },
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
    let native_inventory = optional_field(reader, "nativeInventory", |f| read_native_inventory(&f))?;
    let weapon_status = reader
        .field("weaponStatus")?
        .nullable(|f| read_weapon_status(&f))?;
    Ok(PlayerUi {
        selected_arsenal: selected_arsenal.is_some(),
        native_inventory,
        health: reader.field("health")?.finite()?,
        armor: read_armor(&reader.field("armor")?)?,
        active_weapon: reader.field("activeWeapon")?.nullable(|f| namespaced(&f))?,
        ammo: reader
            .field("ammo")?
            .nullable(|f| Ok(AmmoEntry { item: namespaced(&f.field("item")?)?, count: f.field("count")?.finite()? }))?,
        inventory: reader.field("inventory")?.list(|f| read_inventory_entry(&f))?,
        arsenal_warning: reader.field("arsenalWarning")?.choice(&["none", "low", "empty"])?,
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

fn read_native_inventory(reader: &SaveReader<'_>) -> Result<NativeInventoryReadout, SaveFormatError> {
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
    let kind = ammo_reader.field("kind")?.choice(&["unmetered", "finite"])?;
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
            rim_color: f.field("rimColor")?.nullable(|v| crate::save_value::vector(&v))?,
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
        Ok(IndexedModelSkin { name: f.field("name")?.string()?, width, height, pixels })
    })?;
    let player_colors = optional_field(reader, "playerColors", |f| {
        Ok(PlayerColors { top: f.field("top")?.integer(i64::MIN)?, bottom: f.field("bottom")?.integer(i64::MIN)? })
    })?;
    let previous_origin = optional_field(reader, "previousOrigin", |f| crate::save_value::vector(&f))?;
    let model_beam = optional_field(reader, "modelBeam", |f| {
        Ok(ModelBeam { segment_length: crate::save_value::non_negative(&f.field("segmentLength")?)? })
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
            Ok(ModelAttachment { path: entry.field("path")?.string()?, tag: entry.field("tag")?.string()? })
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
    let render_owner = optional_field(reader, "renderOwner", |f| f.literal_string("source-client"))?;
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

#[cfg(test)]
mod unified_frame_values_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cinematic_frame_reads() {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        let value = json!({
            "width": 2, "height": 1,
            "rgba": format!("bytes:{}", STANDARD.encode([1u8, 2, 3, 4, 5, 6, 7, 8])),
            "index": 3, "loop": 1, "sourceTime": 0.5, "time": 1.5
        });
        let frame = read_cinematic_frame(&SaveReader::new(&value)).unwrap().unwrap();
        assert_eq!(frame.width, 2);
        assert_eq!(frame.rgba, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let null = json!(null);
        assert_eq!(read_cinematic_frame(&SaveReader::new(&null)).unwrap(), None);
    }

    #[test]
    fn trace_hit_reads() {
        let none = json!({"kind": "none"});
        assert_eq!(read_hit(&SaveReader::new(&none)).unwrap(), TraceHit::None);
        let world = json!({"kind": "world", "model": 7});
        assert_eq!(read_hit(&SaveReader::new(&world)).unwrap(), TraceHit::World { model: 7 });
        let actor = json!({"kind": "actor", "actor": {"slot": 2, "generation": 1}});
        match read_hit(&SaveReader::new(&actor)).unwrap() {
            TraceHit::Actor { actor } => assert_eq!(actor.slot, 2),
            other => panic!("unexpected hit {other:?}"),
        }
    }

    #[test]
    fn component_owner_reads() {
        let value = json!({"provider": "q3:game", "generation": 2});
        let owner = read_component_owner(&SaveReader::new(&value)).unwrap();
        assert_eq!(owner.provider, "q3:game");
        assert_eq!(owner.generation, 2);
        let bad = json!({"provider": "q3:game", "generation": 0});
        assert!(read_component_owner(&SaveReader::new(&bad)).is_err());
    }

    #[test]
    fn wire_and_read_actor_roundtrip() {
        let actor = SavedActorId { slot: 3, generation: 1 };
        let wired = wire_actor(&actor);
        assert_eq!(wired, json!({"slot": 3, "generation": 1}));
        let read = read_actor(&SaveReader::new(&wired)).unwrap();
        assert_eq!(read.slot, 3);
        assert_eq!(read.generation, 1);
    }

    #[test]
    fn read_view_minimal_and_extended() {
        let value = json!({
            "origin": {"x": 1.0, "y": 2.0, "z": 3.0},
            "angles": {"x": 0.0, "y": 90.0, "z": 0.0},
            "viewHeight": 22.0,
            "blend": {"x": 0.1, "y": 0.2, "z": 0.3, "w": 1.0},
            "pitchDrift": {"grounded": true, "idealPitch": 0.0, "disabled": false}
        });
        let view = read_player_view(&SaveReader::new(&value)).unwrap();
        assert_eq!(view.view_height, 22.0);
        assert_eq!(view.blend, Some((0.1, 0.2, 0.3, 1.0)));
        assert_eq!(view.pitch_drift.as_ref().unwrap().grounded, true);
        assert_eq!(view.field_of_view, None);
    }

    #[test]
    fn read_ui_items_and_status() {
        let value = json!({
            "health": 100.0,
            "armor": {"kind": "none"},
            "activeWeapon": null,
            "ammo": null,
            "inventory": [],
            "arsenalWarning": "none",
            "powerups": [],
            "items": [{
                "id": "q1:axe", "label": "Axe", "kind": "weapon",
                "sourceOrdinal": 0, "owned": true, "hasAmmo": false,
                "count": null, "warningCount": 0.0
            }],
            "weaponStatus": null
        });
        let ui = read_player_ui(&SaveReader::new(&value)).unwrap();
        assert_eq!(ui.health, 100.0);
        assert_eq!(ui.items.len(), 1);
        assert_eq!(ui.items[0].id, "q1:axe");
        assert_eq!(ui.arsenal_warning, "none");
    }

    #[test]
    fn read_model_minimal() {
        let value = json!({
            "actor": {"slot": 1, "generation": 0},
            "content": "q3:baseq3:1:baseq3",
            "family": "q3",
            "path": "models/players/male/basic.md3",
            "frame": 5, "oldFrame": 4, "skin": 0,
            "effects": 0, "renderFlags": 0,
            "origin": {"x": 0.0, "y": 0.0, "z": 0.0},
            "angles": {"x": 0.0, "y": 90.0, "z": 0.0},
            "scale": 1.0, "visible": true, "viewWeapon": false
        });
        let model = read_model(&SaveReader::new(&value)).unwrap();
        assert_eq!(model.actor.slot, 1);
        assert_eq!(model.family, "q3");
        assert_eq!(model.path, "models/players/male/basic.md3");
        assert_eq!(model.frame, 5);
        assert!(model.held_weapon.is_none());
    }
}
