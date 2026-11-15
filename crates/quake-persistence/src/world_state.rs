// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared world-state restore preflight — full body/combat/inventory replay.
//! Port of `src/persistence/world-state.ts` (full):
//! `captureSharedBodies`, `restoreSharedBodyLinks`,
//! `restoreSharedWorldState` (immediate + deferred with completion),
//! including body ground/attachment/linked handling, hidden primary
//! protection, legacy armor normalization, and inventory hydration from
//! source-item primaries.
//!
//! The live body/combat/inventory tables live in `quake-world`; this
//! module takes their bound-actor keys and current snapshots as inputs,
//! so it stays free of that crate. `BodyLinkPlan` (and the richer
//! `BodyLinkRestorePlan`) are value plans the host applies after
//! provider restore binds collision metadata, before scheduling resumes.
//! `RestoreCompletion` mirrors the TS `finish()`/`assertComplete()`
//! deferred path: `finish` validates the fully attached component
//! state before the host may resume gameplay.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use crate::armor::{
    armor_value, inventory_entry_value, read_armor, read_inventory_entry, ArmorState,
    InventoryEntry, PoweredProtection, RegularArmor,
};
use crate::primary_protection::HiddenArmor;
use crate::save_image::{
    ActorLifetime, BodyCheckpoint, SaveImage, SavedActorId, SavedBodyAttachment, SavedBodyFollow,
    SavedBodyState,
};
use crate::save_value::{SaveFormatError, SaveReader};

/// How one restored actor's shared state was recorded
/// (`SharedWorldRestoreHost.storage`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StorageKind {
    Copied,
    Prebound,
    SourceReconstructed,
}

impl StorageKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Copied => "copied",
            Self::Prebound => "prebound",
            Self::SourceReconstructed => "source-reconstructed",
        }
    }
}

/// One line of the link-state plan `restoreSharedBodyLinks` applies
/// (subset: identity + link count).
#[derive(Clone, Debug, PartialEq)]
pub struct BodyLinkPlan {
    pub actor: SavedActorId,
    pub link_count: i64,
}

/// Richer link plan carrying the full linked body state the host needs
/// to re-link after provider restore. Ground/anchor are saved ids;
/// the host resolves them with `referenceSaved`/`resolveSaved`.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyLinkRestorePlan {
    pub actor: SavedActorId,
    pub link_count: i64,
    pub linked: Option<LinkedBodySaved>,
}

/// `slot/generation` identity key for registry lookups.
pub fn actor_key(actor: &SavedActorId) -> String {
    format!("{}/{}", actor.slot, actor.generation)
}

fn error(path: &str, message: String) -> SaveFormatError {
    SaveFormatError {
        path: path.to_string(),
        message,
    }
}

fn missing_actor_error(path: &str, actor: &SavedActorId) -> SaveFormatError {
    error(
        path,
        format!("missing saved actor {}/{}", actor.slot, actor.generation),
    )
}

/// Human-readable restore phase used by the deferred completion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreState {
    Pending,
    Complete,
    Failed,
}

impl RestoreState {
    pub fn name(self) -> &'static str {
        match self {
            RestoreState::Pending => "pending",
            RestoreState::Complete => "complete",
            RestoreState::Failed => "failed",
        }
    }
}

// ---------------------------------------------------------------------------
// Full saved shapes (persistence values, f64). These mirror TS
// `SavedBodyState`/`SavedBodyAttachment`/`BodyCheckpoint`,
// `CombatState`, and `InventoryEntry` without depending on
// `quake-world`'s f32 tables.
// ---------------------------------------------------------------------------

/// `SavedBodyState` in `src/persistence/save-image.ts` —
/// re-exported alias for the shared type when available.
pub type SavedBodyStateAlias = SavedBodyState;

/// Linked body snapshot (`BodyCheckpoint.linked` in session.ts).
#[derive(Clone, Debug, PartialEq)]
pub struct LinkedBodySaved {
    pub state: SavedBodyState,
    pub absolute_bounds: [(f64, f64, f64); 2],
}

/// Full body checkpoint (`BodyCheckpoint` in session.ts).
#[derive(Clone, Debug, PartialEq)]
pub struct FullBodyCheckpoint {
    pub actor: SavedActorId,
    pub body: SavedBodyState,
    pub attachment: Option<SavedBodyAttachment>,
    pub link_count: i64,
    pub linked: Option<LinkedBodySaved>,
}

/// Saved combat state (`CombatState` in gameplay.ts) with
/// persistence armor (f64).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedCombatState {
    pub health: f64,
    pub armor: ArmorState,
    pub mass: f64,
    pub can_take_damage: bool,
    pub invulnerable: bool,
    pub team: Option<String>,
    pub no_knockback: Option<bool>,
}

/// Full combat checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct FullCombatCheckpoint {
    pub actor: SavedActorId,
    pub state: SavedCombatState,
}

/// Full inventory checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct FullInventoryCheckpoint {
    pub actor: SavedActorId,
    pub entries: Vec<InventoryEntry>,
}

/// Bundle of the three shared-state tables decoded from a `SaveImage.raw`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FullWorldState {
    pub bodies: Vec<FullBodyCheckpoint>,
    pub combat: Vec<FullCombatCheckpoint>,
    pub inventories: Vec<FullInventoryCheckpoint>,
}

// ---------------------------------------------------------------------------
// Capture helpers (`captureSharedBodies` + combat/inventory capture).
// The persistence layer stores saved ids; live values are supplied by
// the host as persistence value types.
// ---------------------------------------------------------------------------

/// One live observation for `captureSharedBodies`. Entries without a
/// live body or link state are skipped (TS: `if (body!==null && links!==null)`).
#[derive(Clone, Debug)]
pub struct CapturedBodyObservation {
    pub actor: SavedActorId,
    pub body: Option<SavedBodyState>,
    pub attachment: Option<SavedBodyAttachment>,
    pub link_count: Option<i64>,
    pub linked: Option<LinkedBodySaved>,
}

/// `captureSharedBodies` in `world-state.ts`.
pub fn capture_full_bodies(observations: &[CapturedBodyObservation]) -> Vec<FullBodyCheckpoint> {
    let mut out = Vec::new();
    for obs in observations {
        let (Some(body), Some(link_count)) = (obs.body.clone(), obs.link_count) else {
            continue;
        };
        if link_count < 0 {
            continue;
        }
        out.push(FullBodyCheckpoint {
            actor: obs.actor.clone(),
            body,
            attachment: obs.attachment.clone(),
            link_count,
            linked: obs.linked.clone(),
        });
    }
    out
}

/// `captureSharedBodies` subset kept for the preflight: identity + link
/// count only. The full saved body state rides in `SaveImage.raw` or
/// in the `FullBodyCheckpoint` list above; this subset is what the
/// source-binding coverage check needs.
pub fn capture_bodies(
    records: &[(SavedActorId, i64)],
) -> Result<Vec<BodyCheckpoint>, SaveFormatError> {
    let mut out = Vec::with_capacity(records.len());
    for (actor, link_count) in records {
        if *link_count < 0 {
            return Err(error("world.bodies", "negative link count".to_string()));
        }
        out.push(BodyCheckpoint {
            actor: actor.clone(),
            link_count: *link_count,
        });
    }
    Ok(out)
}

/// Capture combat checkpoints.
pub fn capture_full_combat(
    records: &[(SavedActorId, SavedCombatState)],
) -> Vec<FullCombatCheckpoint> {
    records
        .iter()
        .map(|(actor, state)| FullCombatCheckpoint {
            actor: actor.clone(),
            state: state.clone(),
        })
        .collect()
}

/// Capture inventory checkpoints.
pub fn capture_full_inventories(
    records: &[(SavedActorId, Vec<InventoryEntry>)],
) -> Vec<FullInventoryCheckpoint> {
    records
        .iter()
        .map(|(actor, entries)| FullInventoryCheckpoint {
            actor: actor.clone(),
            entries: entries.clone(),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// JSON encoders / decoders matching `src/persistence/save-image.ts`
// (`readSavedBody`, `readSavedBodyAttachment`, `readCombat`,
// `readInventoryEntry`) and `src/contracts/session.ts`
// (`BodyCheckpoint`/`CombatCheckpoint`/`InventoryCheckpoint`).
// ---------------------------------------------------------------------------

pub fn encode_saved_actor(actor: &SavedActorId) -> Value {
    json!({"slot": actor.slot, "generation": actor.generation})
}

pub fn encode_saved_body_value(state: &SavedBodyState) -> Value {
    fn vec(v: (f64, f64, f64)) -> Value {
        json!({"x": v.0, "y": v.1, "z": v.2})
    }
    json!({
        "origin": vec(state.origin),
        "angles": vec(state.angles),
        "velocity": vec(state.velocity),
        "bounds": {"min": vec(state.bounds[0]), "max": vec(state.bounds[1])},
        "ground": state.ground.as_ref().map(encode_saved_actor).unwrap_or(Value::Null),
    })
}

pub fn encode_attachment_value(attachment: &SavedBodyAttachment) -> Value {
    let follow = match &attachment.follow {
        SavedBodyFollow::Center => json!({"kind": "center"}),
        SavedBodyFollow::Translation((x, y, z)) => {
            json!({"kind": "translation", "offset": {"x": x, "y": y, "z": z}})
        }
        SavedBodyFollow::BoundsMin((x, y, z)) => {
            json!({"kind": "bounds-min", "offset": {"x": x, "y": y, "z": z}})
        }
    };
    json!({"anchor": encode_saved_actor(&attachment.anchor), "follow": follow})
}

pub fn encode_linked_value(linked: &LinkedBodySaved) -> Value {
    fn vec(v: (f64, f64, f64)) -> Value {
        json!({"x": v.0, "y": v.1, "z": v.2})
    }
    json!({
        "state": encode_saved_body_value(&linked.state),
        "absoluteBounds": {"min": vec(linked.absolute_bounds[0]), "max": vec(linked.absolute_bounds[1])},
    })
}

pub fn full_body_value(checkpoint: &FullBodyCheckpoint) -> Value {
    json!({
        "actor": encode_saved_actor(&checkpoint.actor),
        "body": encode_saved_body_value(&checkpoint.body),
        "attachment": checkpoint.attachment.as_ref().map(encode_attachment_value).unwrap_or(Value::Null),
        "linkCount": checkpoint.link_count,
        "linked": checkpoint.linked.as_ref().map(encode_linked_value).unwrap_or(Value::Null),
    })
}

pub fn encode_combat_state_value(state: &SavedCombatState) -> Value {
    let mut value = json!({
        "health": state.health,
        "armor": armor_value(&state.armor),
        "mass": state.mass,
        "canTakeDamage": state.can_take_damage,
        "invulnerable": state.invulnerable,
        "team": state.team.clone().map(Value::from).unwrap_or(Value::Null),
    });
    if let Some(v) = state.no_knockback {
        value["noKnockback"] = json!(v);
    }
    value
}

pub fn full_combat_value(checkpoint: &FullCombatCheckpoint) -> Value {
    json!({
        "actor": encode_saved_actor(&checkpoint.actor),
        "state": encode_combat_state_value(&checkpoint.state),
    })
}

pub fn full_inventory_value(checkpoint: &FullInventoryCheckpoint) -> Value {
    json!({
        "actor": encode_saved_actor(&checkpoint.actor),
        "entries": checkpoint.entries.iter().map(inventory_entry_value).collect::<Vec<_>>(),
    })
}

// Decoding ---------------------------------------------------------------

pub fn read_saved_actor_value(reader: &SaveReader<'_>) -> Result<SavedActorId, SaveFormatError> {
    Ok(SavedActorId {
        slot: reader.field("slot")?.integer(0)?,
        generation: reader.field("generation")?.integer(0)?,
    })
}

fn read_vector_parts(reader: &SaveReader<'_>) -> Result<(f64, f64, f64), SaveFormatError> {
    Ok((
        reader.field("x")?.number()?,
        reader.field("y")?.number()?,
        reader.field("z")?.number()?,
    ))
}

fn read_bounds_parts(reader: &SaveReader<'_>) -> Result<[(f64, f64, f64); 2], SaveFormatError> {
    Ok([
        read_vector_parts(&reader.field("min")?)?,
        read_vector_parts(&reader.field("max")?)?,
    ])
}

pub fn read_saved_body_value(reader: &SaveReader<'_>) -> Result<SavedBodyState, SaveFormatError> {
    let ground_reader = reader.field("ground")?;
    let ground = if ground_reader.raw().is_none() || ground_reader.raw() == Some(&Value::Null) {
        None
    } else {
        Some(crate::q1_foundation::read_saved_actor(&ground_reader)?)
    };
    Ok(SavedBodyState {
        origin: read_vector_parts(&reader.field("origin")?)?,
        angles: read_vector_parts(&reader.field("angles")?)?,
        velocity: read_vector_parts(&reader.field("velocity")?)?,
        bounds: read_bounds_parts(&reader.field("bounds")?)?,
        ground,
    })
}

pub fn read_attachment_value(
    reader: &SaveReader<'_>,
) -> Result<SavedBodyAttachment, SaveFormatError> {
    let follow_reader = reader.field("follow")?;
    let kind = follow_reader
        .field("kind")?
        .choice(&["translation", "center", "bounds-min"])?;
    let follow = match kind.as_str() {
        "center" => SavedBodyFollow::Center,
        "translation" => {
            let offset = read_vector_parts(&follow_reader.field("offset")?)?;
            SavedBodyFollow::Translation(offset)
        }
        _ => {
            let offset = read_vector_parts(&follow_reader.field("offset")?)?;
            SavedBodyFollow::BoundsMin(offset)
        }
    };
    Ok(SavedBodyAttachment {
        anchor: crate::q1_foundation::read_saved_actor(&reader.field("anchor")?)?,
        follow,
    })
}

pub fn read_linked_value(reader: &SaveReader<'_>) -> Result<LinkedBodySaved, SaveFormatError> {
    Ok(LinkedBodySaved {
        state: read_saved_body_value(&reader.field("state")?)?,
        absolute_bounds: read_bounds_parts(&reader.field("absoluteBounds")?)?,
    })
}

pub fn read_full_body_value(
    reader: &SaveReader<'_>,
) -> Result<FullBodyCheckpoint, SaveFormatError> {
    let attachment_reader = reader.field("attachment")?;
    let attachment =
        if attachment_reader.raw().is_none() || attachment_reader.raw() == Some(&Value::Null) {
            None
        } else {
            Some(read_attachment_value(&attachment_reader)?)
        };
    let linked_reader = reader.field("linked")?;
    let linked = if linked_reader.raw().is_none() || linked_reader.raw() == Some(&Value::Null) {
        None
    } else {
        Some(read_linked_value(&linked_reader)?)
    };
    Ok(FullBodyCheckpoint {
        actor: crate::q1_foundation::read_saved_actor(&reader.field("actor")?)?,
        body: read_saved_body_value(&reader.field("body")?)?,
        attachment,
        link_count: reader.field("linkCount")?.integer(0)?,
        linked,
    })
}

pub fn read_combat_state_value(
    reader: &SaveReader<'_>,
) -> Result<SavedCombatState, SaveFormatError> {
    let team_reader = reader.field("team")?;
    let team = if team_reader.raw().is_none() || team_reader.raw() == Some(&Value::Null) {
        None
    } else {
        Some(team_reader.string()?)
    };
    let no_knockback_reader = reader.field("noKnockback")?;
    let no_knockback = if no_knockback_reader.raw().is_none() {
        None
    } else {
        Some(no_knockback_reader.boolean()?)
    };
    Ok(SavedCombatState {
        health: reader.field("health")?.number()?,
        armor: read_armor(&reader.field("armor")?)?,
        mass: reader.field("mass")?.number()?,
        can_take_damage: reader.field("canTakeDamage")?.boolean()?,
        invulnerable: reader.field("invulnerable")?.boolean()?,
        team,
        no_knockback,
    })
}

pub fn read_full_combat_value(
    reader: &SaveReader<'_>,
) -> Result<FullCombatCheckpoint, SaveFormatError> {
    Ok(FullCombatCheckpoint {
        actor: crate::q1_foundation::read_saved_actor(&reader.field("actor")?)?,
        state: read_combat_state_value(&reader.field("state")?)?,
    })
}

pub fn read_full_inventory_value(
    reader: &SaveReader<'_>,
) -> Result<FullInventoryCheckpoint, SaveFormatError> {
    let entries = reader
        .field("entries")?
        .list(|entry| read_inventory_entry(&entry))?;
    Ok(FullInventoryCheckpoint {
        actor: crate::q1_foundation::read_saved_actor(&reader.field("actor")?)?,
        entries,
    })
}

/// Decode the full shared-state tables from a `SaveImage.raw` envelope.
/// Falls back to empty when the raw payload carries the subset shape.
pub fn full_world_state_from_raw(image: &SaveImage) -> FullWorldState {
    let root = SaveReader::with_path(&image.raw, "save");
    let mut out = FullWorldState::default();
    if let Ok(reader) = root.field("bodies") {
        if let Ok(list) = reader.list(|entry| read_full_body_value(&entry)) {
            out.bodies = list;
        }
    }
    if let Ok(reader) = root.field("combat") {
        if let Ok(mut list) = reader.list(|entry| read_full_combat_value(&entry)) {
            // `parse_save_image` keeps only the actor for combat; only
            // keep the full decode when the state was present in raw.
            if !list.is_empty() {
                let has_state = image
                    .raw
                    .get("combat")
                    .and_then(|v| v.as_array())
                    .is_some_and(|arr| arr.iter().any(|entry| entry.get("state").is_some()));
                if has_state {
                    out.combat = list;
                } else {
                    // Synthetic minimal states from the subset parse.
                    out.combat = Vec::new();
                    for entry in &image.combat {
                        out.combat.push(FullCombatCheckpoint {
                            actor: entry.actor.clone(),
                            state: SavedCombatState {
                                health: 0.0,
                                armor: ArmorState {
                                    regular: RegularArmor::None,
                                    powered: PoweredProtection::None,
                                },
                                mass: 0.0,
                                can_take_damage: true,
                                invulnerable: false,
                                team: None,
                                no_knockback: None,
                            },
                        });
                    }
                    list.clear();
                }
            }
        }
    }
    if let Ok(reader) = root.field("inventories") {
        if let Ok(list) = reader.list(|entry| read_full_inventory_value(&entry)) {
            out.inventories = list;
        }
    }
    out
}

/// Convenience: decode full bodies from a save image's raw JSON array
/// without going through the subset `BodyCheckpoint` table.
pub fn decode_full_bodies(value: &Value) -> Result<Vec<FullBodyCheckpoint>, SaveFormatError> {
    SaveReader::with_path(value, "bodies").list(|entry| read_full_body_value(&entry))
}

pub fn decode_full_combat(value: &Value) -> Result<Vec<FullCombatCheckpoint>, SaveFormatError> {
    SaveReader::with_path(value, "combat").list(|entry| read_full_combat_value(&entry))
}

pub fn decode_full_inventories(
    value: &Value,
) -> Result<Vec<FullInventoryCheckpoint>, SaveFormatError> {
    SaveReader::with_path(value, "inventories").list(|entry| read_full_inventory_value(&entry))
}

// ---------------------------------------------------------------------------
// Equality helpers (`isDeepStrictEqual` subsets).
// ---------------------------------------------------------------------------

/// Deep equality ignoring `ground` — the exact comparison
/// `restoreSharedWorldState` uses for prebound body validation.
pub fn saved_bodies_equal_without_ground(a: &SavedBodyState, b: &SavedBodyState) -> bool {
    a.origin == b.origin && a.angles == b.angles && a.velocity == b.velocity && a.bounds == b.bounds
}

pub fn regular_armor_equal(a: &RegularArmor, b: &RegularArmor) -> bool {
    match (a, b) {
        (RegularArmor::None, RegularArmor::None) => true,
        (
            RegularArmor::Source {
                points: p1,
                item: i1,
            },
            RegularArmor::Source {
                points: p2,
                item: i2,
            },
        ) => p1 == p2 && i1 == i2,
        (
            RegularArmor::Q1 {
                points: p1,
                absorption: a1,
                item: i1,
            },
            RegularArmor::Q1 {
                points: p2,
                absorption: a2,
                item: i2,
            },
        ) => p1 == p2 && a1 == a2 && i1 == i2,
        (
            RegularArmor::Q3 {
                points: p1,
                protection: pr1,
            },
            RegularArmor::Q3 {
                points: p2,
                protection: pr2,
            },
        ) => p1 == p2 && pr1 == pr2,
        (
            RegularArmor::Q2 {
                points: p1,
                normal_protection: n1,
                energy_protection: e1,
                item: i1,
            },
            RegularArmor::Q2 {
                points: p2,
                normal_protection: n2,
                energy_protection: e2,
                item: i2,
            },
        ) => p1 == p2 && n1 == n2 && e1 == e2 && i1 == i2,
        _ => false,
    }
}

pub fn powered_equal(a: &PoweredProtection, b: &PoweredProtection) -> bool {
    match (a, b) {
        (PoweredProtection::None, PoweredProtection::None) => true,
        (PoweredProtection::Screen { cells: c1 }, PoweredProtection::Screen { cells: c2 })
        | (PoweredProtection::Shield { cells: c1 }, PoweredProtection::Shield { cells: c2 }) => {
            c1 == c2
        }
        _ => false,
    }
}

pub fn armor_equal(a: &ArmorState, b: &ArmorState) -> bool {
    regular_armor_equal(&a.regular, &b.regular) && powered_equal(&a.powered, &b.powered)
}

pub fn combat_equal(a: &SavedCombatState, b: &SavedCombatState) -> bool {
    a.health == b.health
        && armor_equal(&a.armor, &b.armor)
        && a.mass == b.mass
        && a.can_take_damage == b.can_take_damage
        && a.invulnerable == b.invulnerable
        && a.team == b.team
        && a.no_knockback == b.no_knockback
}

pub fn entry_equal(a: &InventoryEntry, b: &InventoryEntry) -> bool {
    a.item == b.item
        && a.count == b.count
        && a.capacity == b.capacity
        && a.count_policy == b.count_policy
}

pub fn entries_equal(a: &[InventoryEntry], b: &[InventoryEntry]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    // Order-insensitive: TS `isDeepStrictEqual` is order-sensitive for
    // arrays, but inventory tables compare by item identity; we keep
    // order-sensitive to match the TS contract.
    a.iter().zip(b.iter()).all(|(x, y)| entry_equal(x, y))
}

/// `normalizeLegacyPowerOnlyArmor` (persistence f64 form).
/// Old power-only views fabricated regular armor; the normalizer strips
/// it back to `none` only when every fingerprint matches.
pub fn normalize_legacy_power_only_armor_persistence(
    legacy: &ArmorState,
    current: &ArmorState,
    placeholder: &str,
) -> ArmorState {
    let strip = current.regular == RegularArmor::None
        && matches!(&legacy.regular,
            RegularArmor::Q2 { points, normal_protection, energy_protection, item }
            if *points == 0.0 && *normal_protection == 0.0 && *energy_protection == 0.0 && item == placeholder)
        && !matches!(legacy.powered, PoweredProtection::None)
        && powered_equal(&legacy.powered, &current.powered)
        && !matches!(current.powered, PoweredProtection::None);
    if strip {
        ArmorState {
            regular: RegularArmor::None,
            powered: legacy.powered.clone(),
        }
    } else {
        legacy.clone()
    }
}

// ---------------------------------------------------------------------------
// Registry / coverage preflight.
// ---------------------------------------------------------------------------

/// Every bodies, combat and inventories actor resolves against the
/// restoring registry (`actor()` in `world-state.ts`).
pub fn check_resolvable(image: &SaveImage, known: &HashSet<String>) -> Result<(), SaveFormatError> {
    for entry in &image.bodies {
        if !known.contains(&actor_key(&entry.actor)) {
            return Err(missing_actor_error("world", &entry.actor));
        }
    }
    for entry in &image.combat {
        if !known.contains(&actor_key(&entry.actor)) {
            return Err(missing_actor_error("world", &entry.actor));
        }
    }
    for entry in &image.inventories {
        if !known.contains(&actor_key(&entry.actor)) {
            return Err(missing_actor_error("world", &entry.actor));
        }
    }
    Ok(())
}

/// Same check over the full checkpoints.
pub fn check_resolvable_full(
    bodies: &[FullBodyCheckpoint],
    combat: &[FullCombatCheckpoint],
    inventories: &[FullInventoryCheckpoint],
    known: &HashSet<String>,
) -> Result<(), SaveFormatError> {
    for entry in bodies {
        if !known.contains(&actor_key(&entry.actor)) {
            return Err(missing_actor_error("world", &entry.actor));
        }
    }
    for entry in combat {
        if !known.contains(&actor_key(&entry.actor)) {
            return Err(missing_actor_error("world", &entry.actor));
        }
    }
    for entry in inventories {
        if !known.contains(&actor_key(&entry.actor)) {
            return Err(missing_actor_error("world", &entry.actor));
        }
    }
    Ok(())
}

/// The body-link lines to apply after provider restore
/// (`restoreSharedBodyLinks`), subset form: identity + link count only.
/// Fails on the first actor the registry cannot resolve.
pub fn restore_link_plan(
    image: &SaveImage,
    known: &HashSet<String>,
) -> Result<Vec<BodyLinkPlan>, SaveFormatError> {
    let mut plan = Vec::with_capacity(image.bodies.len());
    for entry in &image.bodies {
        if !known.contains(&actor_key(&entry.actor)) {
            return Err(missing_actor_error("world.body-links", &entry.actor));
        }
        plan.push(BodyLinkPlan {
            actor: entry.actor.clone(),
            link_count: entry.link_count,
        });
    }
    Ok(plan)
}

/// Full-body link restore plan (`restoreSharedBodyLinks` in TS).
/// Validates the reconstructed-source check (body must already be
/// bound) and carries the linked state with its saved ground id for
/// the host to resolve via `referenceSaved`.
pub fn plan_body_link_restores_full(
    bodies: &[FullBodyCheckpoint],
    known: &HashSet<String>,
    live_body_keys: &HashSet<String>,
    storage: &dyn Fn(&SavedActorId) -> StorageKind,
) -> Result<Vec<BodyLinkRestorePlan>, SaveFormatError> {
    let mut plan = Vec::with_capacity(bodies.len());
    for entry in bodies {
        if !known.contains(&actor_key(&entry.actor)) {
            return Err(missing_actor_error("world.body-links", &entry.actor));
        }
        if storage(&entry.actor) == StorageKind::SourceReconstructed {
            if !live_body_keys.contains(&actor_key(&entry.actor)) {
                return Err(error(
                    "world.body-links",
                    "reconstructed source body has not been bound".to_string(),
                ));
            }
            // Still emit the link line so the host counts the link;
            // the TS path `continue`s without calling restoreLinkState
            // for reconstructed sources, but scheduling needs the count.
            // We keep the plan value (host decides to skip the write).
            plan.push(BodyLinkRestorePlan {
                actor: entry.actor.clone(),
                link_count: entry.link_count,
                linked: entry.linked.clone(),
            });
            continue;
        }
        plan.push(BodyLinkRestorePlan {
            actor: entry.actor.clone(),
            link_count: entry.link_count,
            linked: entry.linked.clone(),
        });
    }
    Ok(plan)
}

/// Source bindings agree with saved shared state coverage for every
/// active actor (`restoreSharedWorldState` preflight). `live_*` are
/// the registry keys the source views are already bound for;
/// `storage` classifies each actor. Copied actors carry their own
/// state, so they are skipped.
pub fn validate_source_bindings(
    image: &SaveImage,
    known: &HashSet<String>,
    live_bodies: &HashSet<String>,
    live_combat: &HashSet<String>,
    live_inventories: &HashSet<String>,
    storage: &dyn Fn(&SavedActorId) -> StorageKind,
) -> Result<(), SaveFormatError> {
    check_resolvable(image, known)?;
    let bodies: HashSet<String> = image
        .bodies
        .iter()
        .map(|entry| actor_key(&entry.actor))
        .collect();
    let combat: HashSet<String> = image
        .combat
        .iter()
        .map(|entry| actor_key(&entry.actor))
        .collect();
    let inventories: HashSet<String> = image
        .inventories
        .iter()
        .map(|entry| actor_key(&entry.actor))
        .collect();
    for entry in &image.actors {
        if !matches!(&entry.lifetime, ActorLifetime::Active { .. }) {
            continue;
        }
        let actor = &entry.actor;
        if storage(actor) == StorageKind::Copied {
            continue;
        }
        let key = actor_key(actor);
        if live_bodies.contains(&key) != bodies.contains(&key)
            || live_combat.contains(&key) != combat.contains(&key)
            || live_inventories.contains(&key) != inventories.contains(&key)
        {
            return Err(error(
                "world",
                "source bindings disagree with saved shared state coverage".to_string(),
            ));
        }
    }
    Ok(())
}

/// Full-checkpoint variant of the coverage preflight.
pub fn validate_source_bindings_full(
    active_actors: &[SavedActorId],
    bodies: &[FullBodyCheckpoint],
    combat: &[FullCombatCheckpoint],
    inventories: &[FullInventoryCheckpoint],
    known: &HashSet<String>,
    live_bodies: &HashSet<String>,
    live_combat: &HashSet<String>,
    live_inventories: &HashSet<String>,
    storage: &dyn Fn(&SavedActorId) -> StorageKind,
) -> Result<(), SaveFormatError> {
    check_resolvable_full(bodies, combat, inventories, known)?;
    let bodies_set: HashSet<String> = bodies.iter().map(|e| actor_key(&e.actor)).collect();
    let combat_set: HashSet<String> = combat.iter().map(|e| actor_key(&e.actor)).collect();
    let inv_set: HashSet<String> = inventories.iter().map(|e| actor_key(&e.actor)).collect();
    for actor in active_actors {
        if storage(actor) == StorageKind::Copied {
            continue;
        }
        let key = actor_key(actor);
        if live_bodies.contains(&key) != bodies_set.contains(&key)
            || live_combat.contains(&key) != combat_set.contains(&key)
            || live_inventories.contains(&key) != inv_set.contains(&key)
        {
            return Err(error(
                "world",
                "source bindings disagree with saved shared state coverage".to_string(),
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Hidden armor + inventory hydration helpers.
// ---------------------------------------------------------------------------

/// Hidden armor requires a copied combat owner
/// (`restoreSharedWorldState` preflight).
pub fn check_hidden_armor_coverage(
    combat: &[FullCombatCheckpoint],
    hidden: &HashMap<String, HiddenArmor>,
    storage: &dyn Fn(&SavedActorId) -> StorageKind,
) -> Result<(), SaveFormatError> {
    let combat_keys: HashSet<String> = combat.iter().map(|e| actor_key(&e.actor)).collect();
    for (key, entry) in hidden {
        if !combat_keys.contains(key) {
            return Err(error(
                "world.combat",
                "hidden armor checkpoint requires a copied combat owner".to_string(),
            ));
        }
        // `entry.actor` carries the saved id; resolve via its key.
        if storage(&entry.actor) != StorageKind::Copied {
            return Err(error(
                "world.combat",
                "hidden armor checkpoint requires a copied combat owner".to_string(),
            ));
        }
    }
    Ok(())
}

/// Merged copied combat state for the deferred path: hidden primary
/// armor (when recorded) wins over the saved armor; otherwise a
/// `source` regular is collapsed to `none` and powered is `none`.
pub fn merged_copied_combat_state(
    saved: &SavedCombatState,
    hidden: Option<&HiddenArmor>,
) -> SavedCombatState {
    let regular = match hidden.and_then(|h| h.regular.clone()) {
        Some(r) => r,
        None => match &saved.armor.regular {
            RegularArmor::Source { .. } => RegularArmor::None,
            r => r.clone(),
        },
    };
    let powered = hidden
        .and_then(|h| h.powered.clone())
        .unwrap_or(PoweredProtection::None);
    let mut out = saved.clone();
    out.armor = ArmorState { regular, powered };
    out
}

/// Hydrated inventory entries for one actor: source-item primary
/// wins over the saved effective entries (TS: `sourceItems.get(...)?.primary ?? entry.entries`).
pub fn hydrated_entries_for(
    saved_entries: &[InventoryEntry],
    source_primary: Option<&[InventoryEntry]>,
) -> Vec<InventoryEntry> {
    source_primary
        .map(|v| v.to_vec())
        .unwrap_or_else(|| saved_entries.to_vec())
}

// ---------------------------------------------------------------------------
// Body / combat / inventory restore planning.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum BodyRestoreKind {
    Create,
    ValidatePrebound,
    SkipReconstructed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BodyRestoreAction {
    pub actor: SavedActorId,
    pub kind: BodyRestoreKind,
    /// For `Create`: the body to write (ground already resolved by the
    /// host via `referenceSaved`); `None` for validates.
    pub body_to_create: Option<SavedBodyState>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CombatRestoreKind {
    Create,
    ValidatePrebound,
    SkipReconstructed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CombatRestoreAction {
    pub actor: SavedActorId,
    pub kind: CombatRestoreKind,
    pub state_to_create: Option<SavedCombatState>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InventoryRestoreKind {
    Create,
    ValidatePrebound,
    SkipReconstructed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InventoryRestoreAction {
    pub actor: SavedActorId,
    pub kind: InventoryRestoreKind,
    pub entries_to_create: Option<Vec<InventoryEntry>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AttachmentRestoreAction {
    pub actor: SavedActorId,
    pub anchor: SavedActorId,
    pub follow: SavedBodyFollow,
}

/// Bodies: immediate restore planning.
///
/// * `Copied` → `Create` (host writes with resolved ground).
/// * `Prebound` → validates geometry (origin/angles/velocity/bounds)
///   equals the saved geometry; ground is compared separately by
///   actor equality (live ground must be `Some` iff saved ground is
///   `Some` and they resolve to the same live actor). Here we compare
///   saved ground ids for equality — the host supplies live ground
///   already translated to saved-id space for this comparison.
/// * `SourceReconstructed` → requires a bound live body and skips
///   the geometry check (original-file callbacks own the value).
pub fn plan_body_restores(
    bodies: &[FullBodyCheckpoint],
    live: &HashMap<String, SavedBodyState>,
    storage: &dyn Fn(&SavedActorId) -> StorageKind,
) -> Result<Vec<BodyRestoreAction>, SaveFormatError> {
    let mut out = Vec::with_capacity(bodies.len());
    for entry in bodies {
        let key = actor_key(&entry.actor);
        match storage(&entry.actor) {
            StorageKind::Copied => {
                out.push(BodyRestoreAction {
                    actor: entry.actor.clone(),
                    kind: BodyRestoreKind::Create,
                    body_to_create: Some(entry.body.clone()),
                });
            }
            StorageKind::SourceReconstructed => {
                if !live.contains_key(&key) {
                    return Err(error(
                        "world.bodies",
                        "source body view has not been bound".to_string(),
                    ));
                }
                out.push(BodyRestoreAction {
                    actor: entry.actor.clone(),
                    kind: BodyRestoreKind::SkipReconstructed,
                    body_to_create: None,
                });
            }
            StorageKind::Prebound => {
                let current = live.get(&key).ok_or_else(|| {
                    error(
                        "world.bodies",
                        "source body view has not been bound".to_string(),
                    )
                })?;
                if !saved_bodies_equal_without_ground(current, &entry.body) {
                    return Err(error(
                        "world.bodies",
                        "source body disagrees with saved shared state".to_string(),
                    ));
                }
                // Ground equality in TS is `body.ground === null ?
                // ground===null : ground!==null && body.ground.equals(ground)`
                // where `ground` is `referenceSaved(saved.ground)`.
                // Here both sides are saved ids.
                if current.ground != entry.body.ground {
                    return Err(error(
                        "world.bodies",
                        "source body disagrees with saved shared state".to_string(),
                    ));
                }
                out.push(BodyRestoreAction {
                    actor: entry.actor.clone(),
                    kind: BodyRestoreKind::ValidatePrebound,
                    body_to_create: None,
                });
            }
        }
    }
    Ok(out)
}

/// Attachment restore lines: one per body that carried an attachment.
pub fn plan_attachment_restores(bodies: &[FullBodyCheckpoint]) -> Vec<AttachmentRestoreAction> {
    bodies
        .iter()
        .filter_map(|entry| {
            entry
                .attachment
                .as_ref()
                .map(|att| AttachmentRestoreAction {
                    actor: entry.actor.clone(),
                    anchor: att.anchor.clone(),
                    follow: att.follow.clone(),
                })
        })
        .collect()
}

/// Effective saved combat state for one actor after legacy
/// normalization. Pass `legacy=false` for the modern path.
pub fn effective_combat_state(
    checkpoint: &FullCombatCheckpoint,
    legacy: bool,
    current: Option<&ArmorState>,
    placeholder: &str,
    storage: StorageKind,
) -> SavedCombatState {
    let mut state = checkpoint.state.clone();
    if legacy && storage != StorageKind::Copied {
        if let Some(cur) = current {
            state.armor = normalize_legacy_power_only_armor_persistence(
                &checkpoint.state.armor,
                cur,
                placeholder,
            );
        }
    }
    state
}

/// Combat planning. When `defer_protection` is true the caller will
/// `finish` the deferred completion afterwards; copied creates then
/// use the hidden-armor merge (`merged_copied_combat_state`) and a
/// hidden entry without component restoration is not an error.
/// When false, a hidden entry on a copied owner is an error.
pub fn plan_combat_restores(
    combat: &[FullCombatCheckpoint],
    live: &HashMap<String, SavedCombatState>,
    hidden: &HashMap<String, HiddenArmor>,
    storage: &dyn Fn(&SavedActorId) -> StorageKind,
    legacy: bool,
    placeholder: &str,
    defer_protection: bool,
) -> Result<Vec<CombatRestoreAction>, SaveFormatError> {
    let mut out = Vec::with_capacity(combat.len());
    for entry in combat {
        let key = actor_key(&entry.actor);
        let kind_storage = storage(&entry.actor);
        let current_armor: Option<ArmorState> = live.get(&key).map(|s| s.armor.clone());
        let saved = effective_combat_state(
            entry,
            legacy,
            current_armor.as_ref(),
            placeholder,
            kind_storage,
        );
        match kind_storage {
            StorageKind::Copied => {
                let primary = hidden.get(&key);
                if !defer_protection && primary.is_some() {
                    return Err(error(
                        "world.combat",
                        "hidden primary armor requires component restoration".to_string(),
                    ));
                }
                let to_create = if defer_protection {
                    merged_copied_combat_state(&saved, primary)
                } else {
                    saved.clone()
                };
                out.push(CombatRestoreAction {
                    actor: entry.actor.clone(),
                    kind: CombatRestoreKind::Create,
                    state_to_create: Some(to_create),
                });
            }
            StorageKind::SourceReconstructed => {
                if !live.contains_key(&key) {
                    return Err(error(
                        "world.combat",
                        "source combat view has not been bound".to_string(),
                    ));
                }
                // Immediate reconstructed check is existence only;
                // component protection is validated in `finish`.
                out.push(CombatRestoreAction {
                    actor: entry.actor.clone(),
                    kind: CombatRestoreKind::SkipReconstructed,
                    state_to_create: None,
                });
            }
            StorageKind::Prebound => {
                let current = live.get(&key).ok_or_else(|| {
                    error(
                        "world.combat",
                        "source combat view has not been bound".to_string(),
                    )
                })?;
                // In the deferred path the prebound equality is also
                // checked in `finish`; here we check it immediately
                // when not deferring (TS: `options===undefined && prebound`).
                if !defer_protection {
                    if !combat_equal(current, &saved) {
                        return Err(error(
                            "world.combat",
                            "source combat disagrees with saved shared state".to_string(),
                        ));
                    }
                } else if !combat_equal(current, &saved) {
                    return Err(error(
                        "world.combat",
                        "source combat disagrees with saved shared state".to_string(),
                    ));
                }
                out.push(CombatRestoreAction {
                    actor: entry.actor.clone(),
                    kind: CombatRestoreKind::ValidatePrebound,
                    state_to_create: None,
                });
            }
        }
    }
    Ok(out)
}

/// Inventory planning with source-item hydration.
/// `source_primary` maps `actor_key` → the primary entries from
/// `world:source-items` when present.
pub fn plan_inventory_restores(
    inventories: &[FullInventoryCheckpoint],
    live: &HashMap<String, Vec<InventoryEntry>>,
    source_primary: &HashMap<String, Vec<InventoryEntry>>,
    storage: &dyn Fn(&SavedActorId) -> StorageKind,
) -> Result<Vec<InventoryRestoreAction>, SaveFormatError> {
    let mut out = Vec::with_capacity(inventories.len());
    for entry in inventories {
        let key = actor_key(&entry.actor);
        let hydrated = hydrated_entries_for(
            &entry.entries,
            source_primary.get(&key).map(|v| v.as_slice()),
        );
        match storage(&entry.actor) {
            StorageKind::Copied => {
                out.push(InventoryRestoreAction {
                    actor: entry.actor.clone(),
                    kind: InventoryRestoreKind::Create,
                    entries_to_create: Some(hydrated),
                });
            }
            StorageKind::SourceReconstructed => {
                if !live.contains_key(&key) {
                    return Err(error(
                        "world.inventories",
                        "source inventory view has not been bound".to_string(),
                    ));
                }
                out.push(InventoryRestoreAction {
                    actor: entry.actor.clone(),
                    kind: InventoryRestoreKind::SkipReconstructed,
                    entries_to_create: None,
                });
            }
            StorageKind::Prebound => {
                let current = live.get(&key).ok_or_else(|| {
                    error(
                        "world.inventories",
                        "source inventory view has not been bound".to_string(),
                    )
                })?;
                if !entries_equal(current, &hydrated) {
                    return Err(error(
                        "world.inventories",
                        "source inventory disagrees with saved shared state".to_string(),
                    ));
                }
                out.push(InventoryRestoreAction {
                    actor: entry.actor.clone(),
                    kind: InventoryRestoreKind::ValidatePrebound,
                    entries_to_create: None,
                });
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Deferred completion (`SharedWorldRestoreCompletion`).
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct CopiedPoweredSet {
    pub actor: SavedActorId,
    pub powered: PoweredProtection,
}

/// Inputs the host collects after component source state and its
/// combat layers have been attached, for `finish()`.
#[derive(Clone)]
pub struct DeferredFinishInputs<'a> {
    pub combat: &'a [FullCombatCheckpoint],
    pub inventories: &'a [FullInventoryCheckpoint],
    pub current_combat: &'a HashMap<String, SavedCombatState>,
    pub current_inventories: &'a HashMap<String, Vec<InventoryEntry>>,
    pub hidden: &'a HashMap<String, HiddenArmor>,
    pub recorded: bool,
    /// Actors whose component owns external protection per channel.
    pub external_regular: &'a HashSet<String>,
    pub external_powered: &'a HashSet<String>,
    /// Component protection inventory items per channel.
    pub component_regular_items: &'a HashMap<String, Vec<String>>,
    pub component_powered_items: &'a HashMap<String, Vec<String>>,
    /// Actors that own a copied primary (ownership snapshot before
    /// powered sets; used for the hidden-coverage check).
    pub owns_copied_primary: &'a HashSet<String>,
    pub storage: &'a dyn Fn(&SavedActorId) -> StorageKind,
    pub legacy: bool,
    pub placeholder: &'a str,
}

impl std::fmt::Debug for DeferredFinishInputs<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeferredFinishInputs")
            .field("combat", &self.combat)
            .field("inventories", &self.inventories)
            .field("recorded", &self.recorded)
            .field("legacy", &self.legacy)
            .finish_non_exhaustive()
    }
}

pub struct RestoreCompletion {
    state: RestoreState,
}

impl RestoreCompletion {
    pub fn pending() -> Self {
        Self {
            state: RestoreState::Pending,
        }
    }

    pub fn state(&self) -> RestoreState {
        self.state
    }

    pub fn is_pending(&self) -> bool {
        self.state == RestoreState::Pending
    }

    /// `finish()` in TS. Validates every combat/inventory view
    /// against saved state, then returns the powered-protection
    /// writes the host must apply for copied owners. The host
    /// re-checks equality after each write; that check is the
    /// caller's responsibility (we return the writes).
    pub fn finish(
        &mut self,
        inputs: &DeferredFinishInputs<'_>,
    ) -> Result<Vec<CopiedPoweredSet>, SaveFormatError> {
        if self.state != RestoreState::Pending {
            return Err(error(
                "world.combat",
                format!("shared restoration is {}", self.state.name()),
            ));
        }
        match self.finish_inner(inputs) {
            Ok(writes) => {
                self.state = RestoreState::Complete;
                Ok(writes)
            }
            Err(e) => {
                self.state = RestoreState::Failed;
                Err(e)
            }
        }
    }

    fn finish_inner(
        &self,
        inputs: &DeferredFinishInputs<'_>,
    ) -> Result<Vec<CopiedPoweredSet>, SaveFormatError> {
        let mut copied: Vec<(SavedActorId, SavedCombatState)> = Vec::new();
        let saved_inventories: HashMap<String, &[InventoryEntry]> = inputs
            .inventories
            .iter()
            .map(|e| (actor_key(&e.actor), e.entries.as_slice()))
            .collect();

        for entry in inputs.combat {
            let key = actor_key(&entry.actor);
            let storage = (inputs.storage)(&entry.actor);
            let current = inputs.current_combat.get(&key).ok_or_else(|| {
                error(
                    "world.combat",
                    "restored combat view has not been bound".to_string(),
                )
            })?;
            let current_armor = current.armor.clone();
            let saved = effective_combat_state(
                entry,
                inputs.legacy,
                Some(&current_armor),
                inputs.placeholder,
                storage,
            );

            let primary = inputs.hidden.get(&key);
            let owns_copy = inputs.owns_copied_primary.contains(&key);
            if primary.is_some() && !owns_copy {
                return Err(error(
                    "world.combat",
                    "source binding cannot restore copied primary armor".to_string(),
                ));
            }
            if owns_copy && (inputs.recorded || inputs.external_regular.contains(&key)) {
                let has_regular = primary.map(|p| p.regular.is_some()).unwrap_or(false);
                let has_powered = primary.map(|p| p.powered.is_some()).unwrap_or(false);
                if has_regular != inputs.external_regular.contains(&key)
                    || has_powered != inputs.external_powered.contains(&key)
                {
                    return Err(error(
                        "world.combat",
                        "hidden primary armor coverage differs from restored component ownership"
                            .to_string(),
                    ));
                }
            }

            if storage == StorageKind::SourceReconstructed {
                // Component protection must match saved armor per channel.
                for channel in ["regular", "powered"] {
                    let has_owner = if channel == "regular" {
                        inputs.external_regular.contains(&key)
                    } else {
                        inputs.external_powered.contains(&key)
                    };
                    if has_owner {
                        let current_channel = if channel == "regular" {
                            format!("{:?}", current.armor.regular)
                        } else {
                            format!("{:?}", current.armor.powered)
                        };
                        let saved_channel = if channel == "regular" {
                            format!("{:?}", saved.armor.regular)
                        } else {
                            format!("{:?}", saved.armor.powered)
                        };
                        if current_channel != saved_channel {
                            return Err(error(
                                "world.combat",
                                format!(
                                    "component {} protection disagrees with saved shared state",
                                    channel
                                ),
                            ));
                        }
                    }
                    // Component protection inventory counts must match saved counts.
                    let component_items = if channel == "regular" {
                        inputs.component_regular_items.get(&key)
                    } else {
                        inputs.component_powered_items.get(&key)
                    };
                    if let Some(items) = component_items {
                        for item in items {
                            let saved_item = saved_inventories
                                .get(&key)
                                .and_then(|entries| entries.iter().find(|e| &e.item == item));
                            let current_entries = inputs.current_inventories.get(&key);
                            let current_item = current_entries
                                .and_then(|entries| entries.iter().find(|e| &e.item == item));
                            match (saved_item, current_item) {
                                (Some(s), Some(c)) if s.count == c.count => {}
                                _ => {
                                    return Err(error(
                                        "world.inventories",
                                        "component protection inventory disagrees with saved shared state"
                                            .to_string(),
                                    ));
                                }
                            }
                        }
                    }
                }
            } else if storage == StorageKind::Copied && !inputs.external_powered.contains(&key) {
                // Copied without external powered: all but powered must match.
                let mut without_powered = current.clone();
                without_powered.armor.powered = saved.armor.powered.clone();
                if !combat_equal(&without_powered, &saved) {
                    return Err(error(
                        "world.combat",
                        "copied combat disagrees with saved shared state".to_string(),
                    ));
                }
                copied.push((entry.actor.clone(), saved.clone()));
            } else if !combat_equal(current, &saved) {
                return Err(error(
                    "world.combat",
                    "source combat disagrees with saved shared state".to_string(),
                ));
            }
        }

        for entry in inputs.inventories {
            let key = actor_key(&entry.actor);
            if (inputs.storage)(&entry.actor) != StorageKind::SourceReconstructed {
                let Some(current) = inputs.current_inventories.get(&key) else {
                    return Err(error(
                        "world.inventories",
                        "restored inventory disagrees with saved shared state".to_string(),
                    ));
                };
                if !entries_equal(current, &entry.entries) {
                    return Err(error(
                        "world.inventories",
                        "restored inventory disagrees with saved shared state".to_string(),
                    ));
                }
            }
        }

        Ok(copied
            .into_iter()
            .map(|(actor, state)| CopiedPoweredSet {
                actor,
                powered: state.armor.powered.clone(),
            })
            .collect())
    }

    /// `assertComplete()` in TS.
    pub fn assert_complete(&self) -> Result<(), SaveFormatError> {
        if self.state != RestoreState::Complete {
            return Err(error(
                "world.combat",
                format!("shared restoration is {}", self.state.name()),
            ));
        }
        Ok(())
    }
}

/// One-shot deferred restore: plans the immediate phase and returns
/// the completion that must be `finish`ed once components attach.
/// This mirrors the TS overload with
/// `{ deferProtection: true }`.
pub fn restore_shared_world_state_full(
    bodies: &[FullBodyCheckpoint],
    combat: &[FullCombatCheckpoint],
    inventories: &[FullInventoryCheckpoint],
    known: &HashSet<String>,
    live_bodies: &HashMap<String, SavedBodyState>,
    live_combat: &HashMap<String, SavedCombatState>,
    live_inventories: &HashMap<String, Vec<InventoryEntry>>,
    live_body_keys: &HashSet<String>,
    live_combat_keys: &HashSet<String>,
    live_inventory_keys: &HashSet<String>,
    hidden: &HashMap<String, HiddenArmor>,
    recorded: bool,
    source_primary: &HashMap<String, Vec<InventoryEntry>>,
    active_actors: &[SavedActorId],
    storage: &dyn Fn(&SavedActorId) -> StorageKind,
    is_idle: bool,
    legacy: bool,
    placeholder: &str,
) -> Result<
    (
        RestoreCompletion,
        Vec<BodyRestoreAction>,
        Vec<CombatRestoreAction>,
        Vec<InventoryRestoreAction>,
    ),
    SaveFormatError,
> {
    if !is_idle {
        return Err(error("world.combat", "combat is not idle".to_string()));
    }
    check_resolvable_full(bodies, combat, inventories, known)?;
    check_hidden_armor_coverage(combat, hidden, storage)?;
    validate_source_bindings_full(
        active_actors,
        bodies,
        combat,
        inventories,
        known,
        live_body_keys,
        live_combat_keys,
        live_inventory_keys,
        storage,
    )?;
    let body_actions = plan_body_restores(bodies, live_bodies, storage)?;
    let combat_actions = plan_combat_restores(
        combat,
        live_combat,
        hidden,
        storage,
        legacy,
        placeholder,
        true,
    )?;
    let inv_actions =
        plan_inventory_restores(inventories, live_inventories, source_primary, storage)?;
    // `recorded` is carried by the completion; the immediate phase
    // does not need it beyond the hidden-coverage check above.
    let _ = recorded;
    Ok((
        RestoreCompletion::pending(),
        body_actions,
        combat_actions,
        inv_actions,
    ))
}

/// Immediate restore (no deferral). Returns only the plan; the
/// deferred `finish` step is not needed.
pub fn restore_shared_world_state_immediate(
    bodies: &[FullBodyCheckpoint],
    combat: &[FullCombatCheckpoint],
    inventories: &[FullInventoryCheckpoint],
    known: &HashSet<String>,
    live_bodies: &HashMap<String, SavedBodyState>,
    live_combat: &HashMap<String, SavedCombatState>,
    live_inventories: &HashMap<String, Vec<InventoryEntry>>,
    live_body_keys: &HashSet<String>,
    live_combat_keys: &HashSet<String>,
    live_inventory_keys: &HashSet<String>,
    hidden: &HashMap<String, HiddenArmor>,
    source_primary: &HashMap<String, Vec<InventoryEntry>>,
    active_actors: &[SavedActorId],
    storage: &dyn Fn(&SavedActorId) -> StorageKind,
    is_idle: bool,
    legacy: bool,
    placeholder: &str,
) -> Result<
    (
        Vec<BodyRestoreAction>,
        Vec<CombatRestoreAction>,
        Vec<InventoryRestoreAction>,
    ),
    SaveFormatError,
> {
    if !is_idle {
        return Err(error("world.combat", "combat is not idle".to_string()));
    }
    check_resolvable_full(bodies, combat, inventories, known)?;
    check_hidden_armor_coverage(combat, hidden, storage)?;
    validate_source_bindings_full(
        active_actors,
        bodies,
        combat,
        inventories,
        known,
        live_body_keys,
        live_combat_keys,
        live_inventory_keys,
        storage,
    )?;
    let body_actions = plan_body_restores(bodies, live_bodies, storage)?;
    let combat_actions = plan_combat_restores(
        combat,
        live_combat,
        hidden,
        storage,
        legacy,
        placeholder,
        false,
    )?;
    let inv_actions =
        plan_inventory_restores(inventories, live_inventories, source_primary, storage)?;
    Ok((body_actions, combat_actions, inv_actions))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn actor(slot: i64, generation: i64) -> SavedActorId {
        SavedActorId { slot, generation }
    }

    fn sample_image() -> SaveImage {
        let value = json!({
            "schemaVersion": 4,
            "nextEventSequence": 0,
            "actors": [
                {"slot": 1, "generation": 1, "lifetime": {"kind": "active", "owner": "q1:logic", "definition": "q1:monster_ogre"}},
                {"slot": 2, "generation": 1, "lifetime": {"kind": "active", "owner": "q1:logic", "definition": "q1:monster_ogre"}},
            ],
            "providers": [],
            "bodies": [{"actor": {"slot": 1, "generation": 1}, "linkCount": 3}],
            "combat": [{"actor": {"slot": 1, "generation": 1}, "state": {}}],
            "inventories": [{"actor": {"slot": 1, "generation": 1}, "entries": []}],
        });
        crate::save_image::parse_save_image(&value).unwrap()
    }

    fn body_state(ground: Option<SavedActorId>) -> SavedBodyState {
        SavedBodyState {
            origin: (1.0, 2.0, 3.0),
            angles: (0.0, 90.0, 0.0),
            velocity: (0.0, 0.0, -100.0),
            bounds: [(-8.0, -8.0, -24.0), (8.0, 8.0, 24.0)],
            ground,
        }
    }

    fn combat_state() -> SavedCombatState {
        SavedCombatState {
            health: 80.0,
            armor: ArmorState {
                regular: RegularArmor::Q1 {
                    points: 50.0,
                    absorption: 0.33,
                    item: "q1:item/armor".to_string(),
                },
                powered: PoweredProtection::None,
            },
            mass: 100.0,
            can_take_damage: true,
            invulnerable: false,
            team: Some("red".to_string()),
            no_knockback: Some(true),
        }
    }

    fn inventory_entries() -> Vec<InventoryEntry> {
        vec![InventoryEntry {
            item: "q1:item/shells".to_string(),
            count: 20.0,
            capacity: 100.0,
            count_policy: None,
        }]
    }

    #[test]
    fn keys_and_storage_names() {
        assert_eq!(actor_key(&actor(2, 3)), "2/3");
        assert_eq!(StorageKind::Copied.name(), "copied");
        assert_eq!(StorageKind::Prebound.name(), "prebound");
        assert_eq!(
            StorageKind::SourceReconstructed.name(),
            "source-reconstructed"
        );
        assert_eq!(RestoreState::Pending.name(), "pending");
        assert_eq!(RestoreState::Complete.name(), "complete");
    }

    #[test]
    fn capture_rejects_negative_links() {
        let records = vec![(actor(1, 1), 2)];
        assert_eq!(capture_bodies(&records).unwrap().len(), 1);
        let records = vec![(actor(1, 1), -1)];
        assert_eq!(capture_bodies(&records).unwrap_err().path, "world.bodies");
    }

    #[test]
    fn link_plan_requires_registry() {
        let image = sample_image();
        let known: HashSet<String> = [actor_key(&actor(1, 1))].into();
        let plan = restore_link_plan(&image, &known).unwrap();
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].actor, actor(1, 1));
        assert_eq!(plan[0].link_count, 3);
        let missing: HashSet<String> = HashSet::new();
        let failure = restore_link_plan(&image, &missing).unwrap_err();
        assert_eq!(failure.path, "world.body-links");
        assert_eq!(failure.message, "missing saved actor 1/1");
    }

    #[test]
    fn bindings_must_agree_with_coverage() {
        let image = sample_image();
        let known: HashSet<String> = [actor_key(&actor(1, 1)), actor_key(&actor(2, 1))].into();
        let live: HashSet<String> = [actor_key(&actor(1, 1))].into();
        let empty: HashSet<String> = HashSet::new();
        // Actor 1 is bound for all three categories; actor 2 has no
        // saved shared state and no binding either.
        assert!(
            validate_source_bindings(&image, &known, &live, &live, &live, &|_| {
                StorageKind::Prebound
            })
            .is_ok()
        );
        // A missing body binding for actor 1 disagrees.
        assert!(
            validate_source_bindings(&image, &known, &empty, &live, &live, &|_| {
                StorageKind::Prebound
            })
            .is_err()
        );
        // Copied actors carry their own state: no agreement required.
        assert!(
            validate_source_bindings(&image, &known, &empty, &empty, &empty, &|_| {
                StorageKind::Copied
            })
            .is_ok()
        );
        // Unresolvable saved actors fail first.
        let partial: HashSet<String> = [actor_key(&actor(2, 1))].into();
        assert!(
            validate_source_bindings(&image, &partial, &empty, &empty, &empty, &|_| {
                StorageKind::Copied
            })
            .is_err()
        );
    }

    #[test]
    fn full_body_round_trip() {
        let checkpoint = FullBodyCheckpoint {
            actor: actor(1, 1),
            body: body_state(Some(actor(2, 1))),
            attachment: Some(SavedBodyAttachment {
                anchor: actor(2, 1),
                follow: SavedBodyFollow::Translation((0.0, 0.0, 4.0)),
            }),
            link_count: 3,
            linked: Some(LinkedBodySaved {
                state: body_state(Some(actor(2, 1))),
                absolute_bounds: [(-7.0, -6.0, -21.0), (9.0, 10.0, 27.0)],
            }),
        };
        let value = full_body_value(&checkpoint);
        let decoded = read_full_body_value(&SaveReader::with_path(&value, "body")).unwrap();
        assert_eq!(decoded, checkpoint);
        // Center and bounds-min follows round-trip too.
        let center = FullBodyCheckpoint {
            actor: actor(1, 1),
            body: body_state(None),
            attachment: Some(SavedBodyAttachment {
                anchor: actor(3, 0),
                follow: SavedBodyFollow::Center,
            }),
            link_count: 1,
            linked: None,
        };
        let decoded =
            read_full_body_value(&SaveReader::with_path(&full_body_value(&center), "body"))
                .unwrap();
        assert_eq!(decoded.attachment, center.attachment);
        let bounds_min = FullBodyCheckpoint {
            actor: actor(1, 1),
            body: body_state(None),
            attachment: Some(SavedBodyAttachment {
                anchor: actor(3, 0),
                follow: SavedBodyFollow::BoundsMin((1.0, 2.0, 3.0)),
            }),
            link_count: 1,
            linked: None,
        };
        let decoded = read_full_body_value(&SaveReader::with_path(
            &full_body_value(&bounds_min),
            "body",
        ))
        .unwrap();
        assert_eq!(decoded.attachment, bounds_min.attachment);
    }

    #[test]
    fn full_combat_round_trip() {
        let checkpoint = FullCombatCheckpoint {
            actor: actor(1, 1),
            state: combat_state(),
        };
        let value = full_combat_value(&checkpoint);
        let decoded = read_full_combat_value(&SaveReader::with_path(&value, "combat")).unwrap();
        assert_eq!(decoded, checkpoint);
        // Source regular and no_knockback absent round-trip.
        let source_state = SavedCombatState {
            health: 10.0,
            armor: ArmorState {
                regular: RegularArmor::Source {
                    points: 5.0,
                    item: None,
                },
                powered: PoweredProtection::None,
            },
            mass: 1.0,
            can_take_damage: false,
            invulnerable: true,
            team: None,
            no_knockback: None,
        };
        let checkpoint = FullCombatCheckpoint {
            actor: actor(9, 2),
            state: source_state,
        };
        let decoded = read_full_combat_value(&SaveReader::with_path(
            &full_combat_value(&checkpoint),
            "combat",
        ))
        .unwrap();
        assert_eq!(decoded.state.no_knockback, None);
        assert!(matches!(
            decoded.state.armor.regular,
            RegularArmor::Source { .. }
        ));
    }

    #[test]
    fn full_inventory_round_trip() {
        let entries = vec![
            InventoryEntry {
                item: "q1:item/shells".to_string(),
                count: 20.0,
                capacity: 100.0,
                count_policy: None,
            },
            InventoryEntry {
                item: "q1:item/cells".to_string(),
                count: 5.0,
                capacity: 50.0,
                count_policy: Some(crate::armor::InventoryCountPolicy::Stack),
            },
        ];
        let checkpoint = FullInventoryCheckpoint {
            actor: actor(1, 1),
            entries,
        };
        let value = full_inventory_value(&checkpoint);
        let decoded = read_full_inventory_value(&SaveReader::with_path(&value, "inv")).unwrap();
        assert_eq!(decoded, checkpoint);
    }

    #[test]
    fn capture_full_bodies_skips_unlinked() {
        let observations = vec![
            CapturedBodyObservation {
                actor: actor(1, 1),
                body: Some(body_state(None)),
                attachment: None,
                link_count: Some(2),
                linked: None,
            },
            CapturedBodyObservation {
                actor: actor(2, 1),
                body: None,
                attachment: None,
                link_count: Some(1),
                linked: None,
            },
            CapturedBodyObservation {
                actor: actor(3, 1),
                body: Some(body_state(None)),
                attachment: None,
                link_count: None,
                linked: None,
            },
        ];
        let captured = capture_full_bodies(&observations);
        assert_eq!(captured.len(), 1);
        assert_eq!(captured[0].link_count, 2);
    }

    #[test]
    fn body_equality_ignores_ground() {
        let a = body_state(None);
        let b = body_state(Some(actor(2, 1)));
        assert!(saved_bodies_equal_without_ground(&a, &b));
        let mut c = body_state(None);
        c.origin = (99.0, 0.0, 0.0);
        assert!(!saved_bodies_equal_without_ground(&a, &c));
    }

    #[test]
    fn body_restore_planning_covers_storage_kinds() {
        let bodies = vec![
            FullBodyCheckpoint {
                actor: actor(1, 1),
                body: body_state(Some(actor(1, 1))),
                attachment: None,
                link_count: 1,
                linked: None,
            },
            FullBodyCheckpoint {
                actor: actor(2, 1),
                body: body_state(None),
                attachment: None,
                link_count: 1,
                linked: None,
            },
            FullBodyCheckpoint {
                actor: actor(3, 1),
                body: body_state(None),
                attachment: None,
                link_count: 1,
                linked: None,
            },
        ];
        let mut live = HashMap::new();
        live.insert(actor_key(&actor(2, 1)), bodies[1].body.clone());
        live.insert(actor_key(&actor(3, 1)), bodies[2].body.clone());
        // 1 copied => create, 2 prebound => validate, 3 reconstructed => skip
        let storage = |id: &SavedActorId| match id.slot {
            1 => StorageKind::Copied,
            2 => StorageKind::Prebound,
            _ => StorageKind::SourceReconstructed,
        };
        let plan = plan_body_restores(&bodies, &live, &storage).unwrap();
        assert_eq!(plan[0].kind, BodyRestoreKind::Create);
        assert_eq!(plan[1].kind, BodyRestoreKind::ValidatePrebound);
        assert_eq!(plan[2].kind, BodyRestoreKind::SkipReconstructed);
        // Missing live for prebound fails.
        let empty_live = HashMap::new();
        let err = plan_body_restores(&bodies[1..2], &empty_live, &storage).unwrap_err();
        assert_eq!(err.path, "world.bodies");
        assert_eq!(err.message, "source body view has not been bound");
        // Geometry mismatch fails.
        let mut bad_live = HashMap::new();
        let mut bad = bodies[1].body.clone();
        bad.origin = (42.0, 0.0, 0.0);
        bad_live.insert(actor_key(&actor(2, 1)), bad);
        let err = plan_body_restores(&bodies[1..2], &bad_live, &storage).unwrap_err();
        assert_eq!(err.message, "source body disagrees with saved shared state");
        // Reconstructed requires a bound body.
        let err = plan_body_restores(&bodies[2..3], &empty_live, &storage).unwrap_err();
        assert_eq!(err.message, "source body view has not been bound");
    }

    #[test]
    fn hidden_armor_merge() {
        let saved = combat_state();
        let hidden = HiddenArmor {
            actor: actor(1, 1),
            owner: "q1:base".to_string(),
            regular: Some(RegularArmor::Q1 {
                points: 99.0,
                absorption: 0.4,
                item: "q1:item/armor".to_string(),
            }),
            powered: Some(PoweredProtection::Shield { cells: 10.0 }),
        };
        let merged = merged_copied_combat_state(&saved, Some(&hidden));
        assert_eq!(merged.armor.regular, hidden.regular.clone().unwrap());
        assert_eq!(merged.armor.powered, hidden.powered.clone().unwrap());
        let merged_no_hidden = merged_copied_combat_state(&saved, None);
        assert_eq!(merged_no_hidden.armor.powered, PoweredProtection::None);
    }

    #[test]
    fn combat_restore_immediate_rejects_hidden() {
        let combat = vec![FullCombatCheckpoint {
            actor: actor(1, 1),
            state: combat_state(),
        }];
        let mut hidden = HashMap::new();
        hidden.insert(
            actor_key(&actor(1, 1)),
            HiddenArmor {
                actor: actor(1, 1),
                owner: "q1:base".to_string(),
                regular: Some(RegularArmor::None),
                powered: None,
            },
        );
        let live = HashMap::new();
        let err = plan_combat_restores(
            &combat,
            &live,
            &hidden,
            &|_| StorageKind::Copied,
            false,
            "q1:none",
            false,
        )
        .unwrap_err();
        assert_eq!(
            err.message,
            "hidden primary armor requires component restoration"
        );
        // Deferred path merges hidden instead.
        let plan = plan_combat_restores(
            &combat,
            &live,
            &hidden,
            &|_| StorageKind::Copied,
            false,
            "q1:none",
            true,
        )
        .unwrap();
        assert_eq!(plan[0].kind, CombatRestoreKind::Create);
    }

    #[test]
    fn legacy_normalization_strips_power_only() {
        let legacy = ArmorState {
            regular: RegularArmor::Q2 {
                points: 0.0,
                normal_protection: 0.0,
                energy_protection: 0.0,
                item: "q2:item/power".to_string(),
            },
            powered: PoweredProtection::Shield { cells: 25.0 },
        };
        let current = ArmorState {
            regular: RegularArmor::None,
            powered: PoweredProtection::Shield { cells: 25.0 },
        };
        let normalized =
            normalize_legacy_power_only_armor_persistence(&legacy, &current, "q2:item/power");
        assert_eq!(normalized.regular, RegularArmor::None);
        let kept = normalize_legacy_power_only_armor_persistence(&legacy, &current, "other");
        assert_eq!(kept.regular, legacy.regular);
    }

    #[test]
    fn inventory_hydration_prefers_source_primary() {
        let saved = inventory_entries();
        let primary = vec![InventoryEntry {
            item: "q1:item/nails".to_string(),
            count: 30.0,
            capacity: 100.0,
            count_policy: None,
        }];
        assert_eq!(hydrated_entries_for(&saved, Some(&primary)), primary);
        assert_eq!(hydrated_entries_for(&saved, None), saved);
    }

    #[test]
    fn inventory_restore_planning() {
        let inventories = vec![
            FullInventoryCheckpoint {
                actor: actor(1, 1),
                entries: inventory_entries(),
            },
            FullInventoryCheckpoint {
                actor: actor(2, 1),
                entries: inventory_entries(),
            },
        ];
        let mut live = HashMap::new();
        live.insert(actor_key(&actor(2, 1)), inventory_entries());
        let mut source_primary = HashMap::new();
        source_primary.insert(
            actor_key(&actor(1, 1)),
            vec![InventoryEntry {
                item: "q1:item/nails".to_string(),
                count: 1.0,
                capacity: 10.0,
                count_policy: None,
            }],
        );
        let storage = |id: &SavedActorId| {
            if id.slot == 1 {
                StorageKind::Copied
            } else {
                StorageKind::Prebound
            }
        };
        let plan = plan_inventory_restores(&inventories, &live, &source_primary, &storage).unwrap();
        assert_eq!(plan[0].kind, InventoryRestoreKind::Create);
        assert_eq!(
            plan[0].entries_to_create.clone().unwrap()[0].item,
            "q1:item/nails"
        );
        assert_eq!(plan[1].kind, InventoryRestoreKind::ValidatePrebound);
        // Missing live for prebound fails.
        let empty = HashMap::new();
        let err = plan_inventory_restores(&inventories[1..2], &empty, &source_primary, &storage)
            .unwrap_err();
        assert_eq!(err.message, "source inventory view has not been bound");
    }

    #[test]
    fn full_link_restore_plan_validates_reconstructed() {
        let bodies = vec![
            FullBodyCheckpoint {
                actor: actor(1, 1),
                body: body_state(None),
                attachment: None,
                link_count: 2,
                linked: Some(LinkedBodySaved {
                    state: body_state(None),
                    absolute_bounds: [(0.0, 0.0, 0.0), (1.0, 1.0, 1.0)],
                }),
            },
            FullBodyCheckpoint {
                actor: actor(2, 1),
                body: body_state(None),
                attachment: None,
                link_count: 1,
                linked: None,
            },
        ];
        let known: HashSet<String> = [actor_key(&actor(1, 1)), actor_key(&actor(2, 1))].into();
        let live_keys: HashSet<String> = [actor_key(&actor(1, 1))].into();
        let storage = |id: &SavedActorId| {
            if id.slot == 2 {
                StorageKind::SourceReconstructed
            } else {
                StorageKind::Prebound
            }
        };
        let err = plan_body_link_restores_full(&bodies, &known, &live_keys, &storage).unwrap_err();
        assert_eq!(err.message, "reconstructed source body has not been bound");
        let all_live: HashSet<String> = [actor_key(&actor(1, 1)), actor_key(&actor(2, 1))].into();
        let plan = plan_body_link_restores_full(&bodies, &known, &all_live, &storage).unwrap();
        assert_eq!(plan.len(), 2);
        assert_eq!(
            plan[0].linked.clone().unwrap().state.origin,
            (1.0, 2.0, 3.0)
        );
    }

    #[test]
    fn deferred_completion_finish_round_trip() {
        // Copied actor whose saved armor must agree (except powered)
        // and whose inventory must agree after hydration.
        let bodies: Vec<FullBodyCheckpoint> = Vec::new();
        let combat = vec![FullCombatCheckpoint {
            actor: actor(1, 1),
            state: combat_state(),
        }];
        let inventories = vec![FullInventoryCheckpoint {
            actor: actor(1, 1),
            entries: inventory_entries(),
        }];
        let known: HashSet<String> = [actor_key(&actor(1, 1))].into();
        let storage = |_: &SavedActorId| StorageKind::Copied;
        let mut live_combat = HashMap::new();
        let mut saved_state = combat_state();
        saved_state.armor.powered = PoweredProtection::Shield { cells: 99.0 };
        live_combat.insert(actor_key(&actor(1, 1)), saved_state.clone());
        let mut live_inv = HashMap::new();
        live_inv.insert(actor_key(&actor(1, 1)), inventory_entries());
        let hidden = HashMap::new();
        let source_primary = HashMap::new();
        let active = vec![actor(1, 1)];
        let live_body_keys: HashSet<String> = HashSet::new();
        let live_combat_keys: HashSet<String> = [actor_key(&actor(1, 1))].into();
        let live_inventory_keys: HashSet<String> = [actor_key(&actor(1, 1))].into();
        let (mut completion, body_actions, combat_actions, inv_actions) =
            restore_shared_world_state_full(
                &bodies,
                &combat,
                &inventories,
                &known,
                &HashMap::new(),
                &live_combat,
                &live_inv,
                &live_body_keys,
                &live_combat_keys,
                &live_inventory_keys,
                &hidden,
                false,
                &source_primary,
                &active,
                &storage,
                true,
                false,
                "q1:none",
            )
            .unwrap();
        assert_eq!(body_actions.len(), 0);
        assert_eq!(combat_actions.len(), 1);
        assert_eq!(inv_actions.len(), 1);
        // Finish with the current state that matches except powered.
        let inputs = DeferredFinishInputs {
            combat: &combat,
            inventories: &inventories,
            current_combat: &live_combat,
            current_inventories: &live_inv,
            hidden: &hidden,
            recorded: false,
            external_regular: &HashSet::new(),
            external_powered: &HashSet::new(),
            component_regular_items: &HashMap::new(),
            component_powered_items: &HashMap::new(),
            owns_copied_primary: &HashSet::new(),
            storage: &storage,
            legacy: false,
            placeholder: "q1:none",
        };
        let writes = completion.finish(&inputs).unwrap();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].powered, PoweredProtection::None);
        completion.assert_complete().unwrap();
        // Second finish fails.
        assert!(completion.finish(&inputs).is_err());
    }

    #[test]
    fn immediate_restore_and_attachment_plan() {
        let bodies = vec![FullBodyCheckpoint {
            actor: actor(1, 1),
            body: body_state(Some(actor(2, 1))),
            attachment: Some(SavedBodyAttachment {
                anchor: actor(2, 1),
                follow: SavedBodyFollow::Center,
            }),
            link_count: 1,
            linked: None,
        }];
        let attachments = plan_attachment_restores(&bodies);
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0].anchor, actor(2, 1));
        assert_eq!(attachments[0].follow, SavedBodyFollow::Center);

        let combat = vec![FullCombatCheckpoint {
            actor: actor(1, 1),
            state: combat_state(),
        }];
        let inventories = vec![FullInventoryCheckpoint {
            actor: actor(1, 1),
            entries: inventory_entries(),
        }];
        let known: HashSet<String> = [actor_key(&actor(1, 1)), actor_key(&actor(2, 1))].into();
        let storage = |_: &SavedActorId| StorageKind::Copied;
        let active = vec![actor(1, 1)];
        let (body_actions, combat_actions, inv_actions) = restore_shared_world_state_immediate(
            &bodies,
            &combat,
            &inventories,
            &known,
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashMap::new(),
            &HashMap::new(),
            &active,
            &storage,
            true,
            false,
            "q1:none",
        )
        .unwrap();
        assert_eq!(body_actions[0].kind, BodyRestoreKind::Create);
        assert_eq!(combat_actions[0].kind, CombatRestoreKind::Create);
        assert_eq!(inv_actions[0].kind, InventoryRestoreKind::Create);
    }
}
