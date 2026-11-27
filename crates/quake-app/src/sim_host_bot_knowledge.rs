// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot knowledge simulation hosts.
//! NEEDS-LIB-REGISTRATION: pub mod sim_host_bot_knowledge; in crates/quake-app/src/lib.rs
//!
//! Ports the live registration/host/dispatch layer for the bot
//! simulation hosts that had no Rust counterpart under
//! `src/app/bootstrap/simulation/`:
//! - `bot-arsenal.ts` (`createBotArsenalBinding` source dispatch)
//! - `bot-mover-connections.ts` (`applicationTrainConnections`)
//! - `bot-q1-knowledge.ts` (`createQ1BotKnowledge` factory)
//! - `bot-q2-knowledge.ts` (`createQ2BotKnowledge` factory)
//! - `bot-q3-knowledge.ts` (`createQ3BotKnowledge` item/phase rules
//!   plus the `createQ3BotKnowledge` factory)
//! - `bot-selected-knowledge.ts` (`nativeQ3WeaponKnowledge` entry derivation)
//!
//! The live `SharedSimulation` scene/inventory reads stay behind the
//! per-family host seam traits here (`Q1KnowledgeHost`,
//! `Q2KnowledgeHost`, `Q3KnowledgeHost`), matching the TS host-shaped
//! boundaries. Pure kernels reused: Q1/Q2 shot and ballistics tables
//! in `crate::bot_objectives`, checkpoint handle checks in
//! `crate::bot_knowledge`, train-route math in `quake_bots`, Q3 item
//! rows in `quake_content::q3_weapon_items`, and the botdata
//! `WeaponInfo` → weapon-entry derivation in `quake_bots`'s knowledge
//! module.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::bot_knowledge_checkpoint::{
    bot_knowledge_persistence, BotKnowledgeCheckpoint, BotKnowledgeSource,
};
use crate::bot_objectives::{
    bullet_muzzle_height, default_muzzle_height, q1_bot_shot, q1_uncovered, q2_bot_ballistics,
    q2_uncovered, q2_usable, q3_bot_max_range, q3_bot_melee, spread_degrees, Q2BotBallistics,
};
use quake_bots::behavior::library::weapons::{DAMAGE_TYPE_IMPACT, DAMAGE_TYPE_RADIAL};
use quake_bots::behavior::q3::ai_combat::update_q3_bot_weapon_inventory;
use quake_bots::behavior::q3::ai_definitions::BotInventory;
use quake_bots::behavior::q3::ai_state::BotState;
use quake_bots::behavior::q3::arsenal_knowledge::{
    create_bot_arsenal_knowledge, BotArsenalKnowledge, BotWeaponKnowledge, WeaponAmmoCost,
    WeaponInfoStub, WeaponSupply,
};
use quake_content::q1_entity_services::ammo_item;
use quake_content::q1_types::{is_base_weapon, weapon_item, WEAPONS};
use quake_content::q2_weapon_definitions::Q2WeaponDefinition;
use quake_content::q3_weapon_items::{q3_weapon_item, Q3WeaponItem, Q3_WEAPON_ITEMS};
use quake_contracts::gameplay::{CombatState, RegularArmorState};
use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3 as ContractVec3;
use quake_persistence::save_image::SavedActorId;
use quake_persistence::save_value::SaveFormatError;
use quake_world::gameplay::{PickupSupplyPreview, SharedInventoryTable};
use serde_json::Value;

// ---------------------------------------------------------------------------
// bot-arsenal.ts: createBotArsenalBinding (source dispatch)
// ---------------------------------------------------------------------------

/// Which family supplies the active bot arsenal knowledge.
/// Mirrors `createBotArsenalBinding` precedence: Q2 first, then Q1,
/// then the selected Q3 arsenal; `None` when no source is live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotArsenalSource {
    Q2,
    Q1,
    Q3,
}

/// Live weapon-source availability snapshot for
/// `createBotArsenalBinding`. Each flag is the TS null check:
/// `simulation.q2WeaponSource() !== null` and friends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WeaponSourceAvailability {
    pub q2: bool,
    pub q1: bool,
    pub q3_selected: bool,
}

/// `createBotArsenalBinding` source selection.
pub fn select_bot_arsenal_source(available: &WeaponSourceAvailability) -> Option<BotArsenalSource> {
    if available.q2 {
        return Some(BotArsenalSource::Q2);
    }
    if available.q1 {
        return Some(BotArsenalSource::Q1);
    }
    if available.q3_selected {
        return Some(BotArsenalSource::Q3);
    }
    None
}

/// Seam for the per-family knowledge constructors
/// (`createQ1BotKnowledge`, `createQ2BotKnowledge`,
/// `createQ3BotKnowledge`). The live `SharedSimulation` binding is
/// constructed by `SimulationRuntime` through this trait.
pub trait BotKnowledgeHost {
    /// Build the knowledge binding for the family above
    /// `select_bot_arsenal_source` selected.
    fn bot_knowledge_source(&self) -> Option<BotArsenalSource>;
}

/// Registered bot arsenal binding descriptor
/// (`BotArsenalBinding` host half): which family supplies the
/// knowledge, and which weapons its item table does not cover
/// (`uncoveredWeapons`). Construction of the live knowledge object
/// itself stays with `SimulationRuntime`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotArsenalBinding {
    pub source: BotArsenalSource,
    pub uncovered_weapons: Vec<String>,
}

/// Build the binding descriptor for the selected source.
pub fn bot_arsenal_binding(
    available: &WeaponSourceAvailability,
    uncovered_weapons: Vec<String>,
) -> Option<BotArsenalBinding> {
    select_bot_arsenal_source(available).map(|source| BotArsenalBinding {
        source,
        uncovered_weapons,
    })
}

// ---------------------------------------------------------------------------
// bot-mover-connections.ts: applicationTrainConnections
// ---------------------------------------------------------------------------
//
// NOTE: The `quake-bots` navigation crates expose train-route record
// types (NavMapIdentity, NavigationGraph, TraceOutcome,
// NavigationRoutePrediction) but no `TrainRoute`/`NavigationConnection`
// aggregate mirroring `simulation.scene.queryActors` + `q2.movers.
// trainRoute`. The connection assembly below therefore operates on
// the application's own mover rows — the smallest type surface that
// still reproduces every TS rule (stop ordering, teleport/wait
// skips, rerelease speed override, riding/atStop geometry) — while
// all arithmetic reuses the `quake_bots` train kernels.

/// One train-mover row harvested from the live scene query
/// (`simulation.scene.queryActors(simulation.scene.modelBounds(0))`),
/// filtered to `collision.shape.kind === "model"`.
#[derive(Clone, Debug, PartialEq)]
pub struct MoverRow {
    pub actor_slot: i64,
    pub actor_id: String,
    pub model: i64,
    /// `body.state.bounds` (local hull).
    pub local_min: ContractVec3,
    pub local_max: ContractVec3,
}

/// One stop of a mover train route (`q2.movers.trainRoute`).
#[derive(Clone, Debug, PartialEq)]
pub struct TrainStop {
    pub actor_slot: i64,
    pub actor_id: String,
    pub origin: ContractVec3,
    pub wait: f64,
    pub teleport: bool,
    pub next: Option<String>,
}

/// A train route for one mover entity.
#[derive(Clone, Debug, PartialEq)]
pub struct TrainRoute {
    pub stops: Vec<TrainStop>,
}

/// `body.state.bounds.center`-style riding offset math uses the
/// local hull plus the profile standing bounds minimum (`profile.shape.bounds.min.z`).
#[derive(Clone, Debug, PartialEq)]
pub struct TrainProfileBounds {
    pub shape_min_z: f64,
}

/// Navigation connection emitted for one train leg (`NavigationConnection`).
#[derive(Clone, Debug, PartialEq)]
pub struct TrainConnection {
    pub id: i64,
    pub travel_seconds: f64,
    pub from: ContractVec3,
    pub to: ContractVec3,
    pub model: i64,
    pub bounds_min: ContractVec3,
    pub bounds_max: ContractVec3,
    pub raw: [String; 3],
}

/// Seam over the live Q2 scene/movers queries. `SimulationRuntime`
/// adopts this to drive the real scene; production returns `None`
/// (no connections) when the Q2 source is absent, mirroring
/// `if (q2 === null) return []`.
pub trait MoverRouteHost {
    /// Whether the Q2 source is live.
    fn q2_source_live(&self) -> bool;
    /// Mover rows from the scene query (sorted by actor slot).
    fn mover_rows(&self) -> Vec<MoverRow>;
    /// Train route for a mover row, or `None` when the entity is gone.
    fn train_route(&self, row: &MoverRow) -> Option<TrainRoute>;
    /// Entity speed (`q2.game.entity(slot).speed`).
    fn entity_speed(&self, row: &MoverRow) -> f64;
    /// Rerelease edition flag for the destination speed override.
    fn is_rerelease(&self) -> bool;
}

fn riding(
    origin: ContractVec3,
    local_min: ContractVec3,
    local_max: ContractVec3,
    profile_min_z: f64,
) -> ContractVec3 {
    ContractVec3 {
        x: origin.x + (local_min.x + local_max.x) / 2.0,
        y: origin.y + (local_min.y + local_max.y) / 2.0,
        z: origin.z + local_max.z - profile_min_z as f32 + 0.125,
    }
}

fn at_stop(
    local_min: ContractVec3,
    local_max: ContractVec3,
    stop_origin: ContractVec3,
) -> (ContractVec3, ContractVec3) {
    (
        ContractVec3 {
            x: local_min.x + stop_origin.x,
            y: local_min.y + stop_origin.y,
            z: local_min.z + stop_origin.z,
        },
        ContractVec3 {
            x: local_max.x + stop_origin.x,
            y: local_max.y + stop_origin.y,
            z: local_max.z + stop_origin.z,
        },
    )
}

/// `applicationTrainConnections`: train-route connection assembly.
///
/// Returns an empty vector when the Q2 source is absent. Stop
/// effects mirror TS: skip stops with negative wait, teleporting
/// stops, missing next stops, or teleporting next stops; the
/// rerelease destination speed override applies when nonzero.
pub fn application_train_connections<H: MoverRouteHost>(
    host: &H,
    profile: &TrainProfileBounds,
) -> Result<Vec<TrainConnection>, String> {
    if !host.q2_source_live() {
        return Ok(Vec::new());
    }
    let mut rows = host.mover_rows();
    rows.sort_by_key(|row| row.actor_slot);
    let mut connections = Vec::new();
    for row in &rows {
        let Some(route) = host.train_route(row) else {
            continue;
        };
        for stop in &route.stops {
            let Some(next_id) = &stop.next else {
                continue;
            };
            let Some(next) = route
                .stops
                .iter()
                .find(|candidate| candidate.actor_id == *next_id)
            else {
                continue;
            };
            if stop.wait < 0.0 || stop.teleport || next.teleport {
                continue;
            }
            let destination_speed = host.entity_speed(&MoverRow {
                actor_slot: next.actor_slot,
                actor_id: next.actor_id.clone(),
                model: row.model,
                local_min: row.local_min,
                local_max: row.local_max,
            });
            let speed = quake_bots::train_speed(
                host.is_rerelease(),
                destination_speed,
                host.entity_speed(row),
            );
            if speed <= 0.0 {
                continue;
            }
            let travel_seconds = quake_bots::train_travel_seconds(
                stop.wait,
                quake_bots::dist3(
                    next.origin.x as f64 - stop.origin.x as f64,
                    next.origin.y as f64 - stop.origin.y as f64,
                    next.origin.z as f64 - stop.origin.z as f64,
                ),
                speed,
            );
            let (bounds_min, bounds_max) = at_stop(row.local_min, row.local_max, stop.origin);
            if !quake_bots::train_stop_valid(stop.wait, stop.teleport, true)
                || !quake_bots::train_stop_valid(next.wait, next.teleport, true)
            {
                continue;
            }
            connections.push(TrainConnection {
                id: stop.actor_slot,
                travel_seconds,
                from: riding(
                    stop.origin,
                    row.local_min,
                    row.local_max,
                    profile.shape_min_z,
                ),
                to: riding(
                    next.origin,
                    row.local_min,
                    row.local_max,
                    profile.shape_min_z,
                ),
                model: row.model,
                bounds_min,
                bounds_max,
                raw: [
                    row.actor_id.clone(),
                    stop.actor_id.clone(),
                    next.actor_id.clone(),
                ],
            });
        }
    }
    Ok(connections)
}

// ---------------------------------------------------------------------------
// bot-q3-knowledge.ts: createQ3BotKnowledge item/phase rules
// ---------------------------------------------------------------------------

/// TS `Weapon.WP_GRAPPLING_HOOK`: Q3 knowledge covers weapons up to
/// the grapple inclusive.
pub const Q3_KNOWLEDGE_MAX_WEAPON: i32 = 10;

/// TS `Weapon.WP_NONE`.
pub const Q3_WEAPON_NONE: i32 = 0;

/// TS `WeaponState` phases (from `movement/q3/constants.ts`).
pub const Q3_WEAPON_READY: i32 = 0;
pub const Q3_WEAPON_RAISING: i32 = 1;
pub const Q3_WEAPON_DROPPING: i32 = 2;
pub const Q3_WEAPON_FIRING: i32 = 3;

/// Q3 knowledge item rows: Q3 weapon items up to the grapple.
pub fn q3_knowledge_items() -> Vec<Q3WeaponItem> {
    Q3_WEAPON_ITEMS
        .iter()
        .filter(|entry| entry.weapon <= Q3_KNOWLEDGE_MAX_WEAPON)
        .copied()
        .collect()
}

/// Seam over the selected Q3 arsenal source and the shared inventory.
/// `SimulationRuntime` adopts this for the live `SharedSimulation`;
/// a Q3 source whose state is not the `q3` kind fails closed,
/// mirroring "Selected Q3 source returned a foreign arsenal".
pub trait Q3KnowledgeHost {
    /// Whether the selected Q3 weapon source is live.
    fn q3_source_live(&self) -> bool;
    /// Inventory count for an item owned by `actor`.
    fn inventory_count(&self, actor: &ActorId, item: &str) -> i64;
    /// Source weapon for the client's actor, or `None` when the
    /// client has no actor in the source.
    fn source_weapon(&self, actor: &ActorId) -> Option<i32>;
    /// Source weapon phase for the client's actor.
    fn source_weapon_phase(&self, actor: &ActorId) -> Option<i32>;
    /// Combat state for `updateInventory` health/armor, or `None`
    /// when `combat.read(actor)` is null. Test doubles use the
    /// default; `SimulationRuntime` returns the live read.
    fn combat(&self, _actor: &ActorId) -> Option<CombatState> {
        None
    }
    /// Whether the selected state for `actor` is a foreign (non-`q3`)
    /// arsenal. Defaults to false; `SimulationRuntime` reports the
    /// live kind so the factory fails closed with "Selected Q3
    /// source returned a foreign arsenal".
    fn q3_state_is_foreign(&self, _actor: &ActorId) -> bool {
        false
    }
}

fn find_knowledge_item(decision_slot: i64) -> Option<Q3WeaponItem> {
    let slot = i32::try_from(decision_slot).ok()?;
    q3_weapon_item(slot).filter(|entry| entry.weapon <= Q3_KNOWLEDGE_MAX_WEAPON)
}

/// `resolveWeapon` in `bot-q3-knowledge.ts`: the item for a decision
/// slot when the actor owns it and (if it needs ammo) holds ammo.
pub fn q3_resolve_weapon<H: Q3KnowledgeHost>(
    host: &H,
    actor: Option<&ActorId>,
    decision_slot: i64,
) -> Option<String> {
    let actor = actor?;
    let entry = find_knowledge_item(decision_slot)?;
    if host.inventory_count(actor, entry.item) <= 0 {
        return None;
    }
    if let Some(ammo) = entry.ammo {
        if host.inventory_count(actor, ammo) == 0 {
            return None;
        }
    }
    Some(entry.item.to_string())
}

/// `sourceWeapon` in `bot-q3-knowledge.ts`.
pub fn q3_source_weapon<H: Q3KnowledgeHost>(host: &H, actor: Option<&ActorId>) -> i32 {
    actor
        .and_then(|actor| host.source_weapon(actor))
        .unwrap_or(Q3_WEAPON_NONE)
}

/// `sourceWeaponState` in `bot-q3-knowledge.ts`: maps the source
/// phase through the four known `WeaponState` values; any other
/// phase fails closed ("Selected Q3 source has an invalid weapon phase").
pub fn q3_source_weapon_state<H: Q3KnowledgeHost>(
    host: &H,
    actor: Option<&ActorId>,
) -> Result<i32, String> {
    let phase = actor
        .and_then(|actor| host.source_weapon_phase(actor))
        .unwrap_or(Q3_WEAPON_READY);
    match phase {
        Q3_WEAPON_READY | Q3_WEAPON_RAISING | Q3_WEAPON_DROPPING | Q3_WEAPON_FIRING => Ok(phase),
        _ => Err("Selected Q3 source has an invalid weapon phase".to_string()),
    }
}

// ---------------------------------------------------------------------------
// bot-selected-knowledge.ts: nativeQ3WeaponKnowledge
// ---------------------------------------------------------------------------
//
// `quake_bots` already ports the full derivation
// (`BotKnowledge::native_q3_weapon_knowledge` over `WeaponInfo`
// rows from `behavior/library/weapons.rs`). The TS entry builds
// the `WeaponInfo` rows by running `WeaponAi::setup` over the
// selected Q3 botdata script sources (`BotScriptSources` +
// `WeightConfigStore`); that script-source parse needs mounted
// botdata files and `Rc`-shared state, so the host seam takes the
// parsed rows and fails closed with `Err` when they are absent,
// instead of returning canned success.

/// Seam over the parsed selected-Q3 botdata weapon rows.
/// `SimulationRuntime` parses the script sources through
/// `quake_bots::behavior::library::weapons::WeaponAi::setup` and
/// hands the rows to [`selected_q3_weapon_knowledge_host`].
pub trait SelectedWeaponInfoHost {
    /// Parsed `WeaponInfo` rows indexed by weapon number, or `None`
    /// when the botdata metadata is unavailable (the TS path throws
    /// "Selected Q3 bot weapon metadata is unavailable").
    fn weapon_infos(&self) -> Option<Vec<quake_bots::behavior::library::weapons::WeaponInfo>>;
}

/// `nativeQ3WeaponKnowledge` host projection over parsed botdata
/// rows. Fails closed when the metadata is unavailable.
pub fn selected_q3_weapon_knowledge_host<H: SelectedWeaponInfoHost>(
    host: &H,
) -> Result<Vec<quake_bots::behavior::rerelease::data::knowledge::CompiledWeapon>, String> {
    let Some(infos) = host.weapon_infos() else {
        return Err("Selected Q3 bot weapon metadata is unavailable".to_string());
    };
    // Validate the parsed rows the way the TS entry does (`nativeQ3WeaponKnowledge`):
    // each consumed `WeaponInfo` must be valid and have positive damage; the
    // per-weapon loop in `BotKnowledge::native_q3_weapon_knowledge` skips
    // invalid/damaged rows, but we surface a clean empty result when no row
    // survives instead of returning a canned empty success that hides a
    // missing botdata file. An empty but structurally present `infos` is
    // still an error so the caller can distinguish "no metadata" from
    // "metadata present but all rows invalid".
    if infos.is_empty() {
        return Err("Selected Q3 bot weapon metadata is unavailable".to_string());
    }
    let has_valid = infos.iter().any(|info| {
        info.valid && (info.projectile_info.damage as f64 * info.projectile_count as f64) > 0.0
    });
    if !has_valid {
        // No valid weapon rows: fail closed with the TS message rather
        // than returning a canned empty vec that would be indistinguishable
        // from a legitimately weaponless Q3 config.
        return Err("Selected Q3 bot weapon metadata is unavailable".to_string());
    }
    Ok(
        quake_bots::behavior::rerelease::data::knowledge::BotKnowledge::native_q3_weapon_knowledge(
            &infos,
        ),
    )
}

/// `nativeQ3WeaponKnowledge` from raw botdata script sources
/// (`src/app/bootstrap/simulation/bot-selected-knowledge.ts`):
/// derives the compiled table from already-parsed `WeaponInfo` rows
/// via [`selected_q3_weapon_knowledge_host`]. This helper mirrors the
/// TS `nativeQ3WeaponKnowledge(files)` entry's validation: the caller
/// owns `WeaponAi::setup` (which owns the `BotScriptSources` lifecycle
/// and the `try/finally` shutdown/dispose) and hands the parsed rows
/// here. An empty or all-invalid row set fails closed with the TS
/// message instead of returning a canned empty vec.
pub fn native_q3_weapon_knowledge_from_infos(
    infos: &[quake_bots::behavior::library::weapons::WeaponInfo],
) -> Result<Vec<quake_bots::behavior::rerelease::data::knowledge::CompiledWeapon>, String> {
    if infos.is_empty() {
        return Err("Selected Q3 bot weapon metadata is unavailable".to_string());
    }
    let compiled =
        quake_bots::behavior::rerelease::data::knowledge::BotKnowledge::native_q3_weapon_knowledge(
            infos,
        );
    if compiled.is_empty() {
        return Err("Selected Q3 bot weapon metadata is unavailable".to_string());
    }
    Ok(compiled)
}

// ---------------------------------------------------------------------------
// bot-q1-knowledge.ts / bot-q2-knowledge.ts / bot-q3-knowledge.ts:
// createQ1BotKnowledge / createQ2BotKnowledge / createQ3BotKnowledge
// ---------------------------------------------------------------------------
//
// Each factory mirrors its TS counterpart exactly: an entry table
// (covered weapons get 1-based decision slots, the rest are pushed to
// `uncoveredWeapons`), an `actorsForHandle` map keyed by
// `BotState.ws`, `updateInventory` writing the 0..200 inventory window
// (health/armor/quad plus per-slot weapon/ammo flags), `candidates`
// building `BotWeaponKnowledge` rows through the `crate::bot_objectives`
// shot/ballistics kernels and `quake_bots::create_bot_arsenal_knowledge`,
// and the binding `resolveWeapon`/`sourceWeapon`/`sourceWeaponState`
// methods. The live `SharedSimulation` reads stay behind the
// per-family host traits below.
//
// The knowledge module's `WeaponSupply`/`WeaponAmmoCost` carry `i64`
// item identities while the TS supplies use `ItemId` strings; no
// canonical string-to-`i64` mapping exists crate-wide, so
// [`knowledge_item_id`] is the single deterministic (FNV-1a) mapping
// used by all three factories.

/// Deterministic supply identity for a TS `ItemId` string.
/// FNV-1a 64-bit; the pickup-preview pipeline must converge on this
/// mapping when it lands (see module unresolved notes).
pub fn knowledge_item_id(item: &str) -> i64 {
    let mut hash: u64 = 14695981039346656037;
    for byte in item.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(1099511628211);
    }
    hash as i64
}

/// Single convergence site for the `WeaponSupply` identities the
/// `quake-bots` knowledge module carries as `i64`. Every family
/// (`q1_candidates`, `q2_candidates`, `q3_candidates`) builds its
/// supply through this helper so the three legs cannot drift: the
/// pickup-preview pipeline (`preview_pickup_grants` in `quake-world`)
/// keys grants by the string `ItemId`, and the `i64` supply identity
/// is derived from that string here, at the bot-knowledge boundary,
/// via [`knowledge_item_id`].
pub fn knowledge_weapon_supply(
    owned: bool,
    weapon_item: &str,
    ammo_item: Option<&str>,
    per_shot: f64,
) -> WeaponSupply {
    WeaponSupply {
        owned,
        weapon: knowledge_item_id(weapon_item),
        ammo: ammo_item.map(|item| WeaponAmmoCost {
            item: knowledge_item_id(item),
            per_shot,
        }),
    }
}

/// Pickup-pipeline convergence: `preview_pickup_grants`
/// (`quake-world`) keys receipts by string `ItemId` while
/// `BotArsenalKnowledge::pickup_utility` (`quake-bots`) matches
/// `i64` supply identities; this bridge maps every receipt item
/// through [`knowledge_item_id`], the same mapping
/// [`knowledge_weapon_supply`] uses at the bot-knowledge boundary,
/// so pickup previews and knowledge supplies cannot drift. The
/// `accepted` flag and per-receipt counts pass through unchanged
/// (float counts truncate to the `i32` utility rows, matching the
/// `as i32` inventory conversions in this module).
pub fn knowledge_pickup_utility(
    knowledge: &mut BotArsenalKnowledge,
    library: &mut quake_bots::behavior::q3::library::BotLibrary,
    handle: usize,
    preview: &PickupSupplyPreview,
) -> f64 {
    let weapons: Vec<(i64, i32, i32)> = preview
        .weapons
        .iter()
        .map(|receipt| {
            (
                knowledge_item_id(&receipt.item),
                receipt.before as i32,
                receipt.given as i32,
            )
        })
        .collect();
    let ammo: Vec<(i64, i32)> = preview
        .ammo
        .iter()
        .map(|receipt| (knowledge_item_id(&receipt.item), receipt.given as i32))
        .collect();
    knowledge.pickup_utility(library, handle, preview.accepted, &weapons, &ammo)
}

/// Regular-armor points for `updateInventory`, mirroring
/// `combat.armor.regular.kind === "none" ? 0 : points`.
fn armor_regular_points(regular: &RegularArmorState) -> f64 {
    match regular {
        RegularArmorState::None => 0.0,
        RegularArmorState::Q1 { points, .. } => *points,
        RegularArmorState::Q2 { points, .. } => *points,
        RegularArmorState::Q3 { points, .. } => *points,
        RegularArmorState::Source { points, .. } => *points,
    }
}

/// Snapshot of the `actorsForHandle` map for `botKnowledgePersistence`
/// checkpoints. Restore through `restore_actors` on each binding.
fn actors_snapshot(actors: &HashMap<usize, ActorId>) -> Vec<(i64, ActorId)> {
    actors
        .iter()
        .map(|(handle, actor)| (*handle as i64, actor.clone()))
        .collect()
}

/// Restore `actorsForHandle` from a checkpoint snapshot, mirroring
/// `restoreCheckpoint`: the map is cleared and repopulated with the
/// (caller-remapped) handles.
fn actors_restore(actors: &mut HashMap<usize, ActorId>, entries: Vec<(i64, ActorId)>) {
    actors.clear();
    for (handle, actor) in entries {
        actors.insert(handle as usize, actor);
    }
}

/// Snapshot of live `inventory.count` values for one actor over a
/// `SharedInventoryTable`: every stored entry contributes its
/// `count()` reading (quantity rounding included) as an `i64`.
fn snapshot_counts(table: &SharedInventoryTable, actor: &ActorId) -> HashMap<String, i64> {
    table
        .entries(actor)
        .into_iter()
        .map(|entry| {
            let count = table.count(actor, &entry.item) as i64;
            (entry.item, count)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// bot-q1-knowledge.ts: createQ1BotKnowledge
// ---------------------------------------------------------------------------

/// Seam over the live Q1 weapon source, inventory, combat, and
/// player facts. `SimulationRuntime` adopts this for the live
/// `SharedSimulation`; `weapon_available` mirrors the TS
/// `weaponAvailable(player, weapon)` default (`purpose: "best"`).
pub trait Q1KnowledgeHost {
    /// Whether `simulation.q1WeaponSource()` is non-null.
    fn q1_source_live(&self) -> bool;
    /// `game.registeredWeapons` keys.
    fn q1_registered_weapons(&self) -> Vec<String>;
    /// `game.weaponItem(weapon)`.
    fn q1_weapon_item(&self, weapon: &str) -> String;
    /// `game.weaponAmmo(weapon)`.
    fn q1_weapon_ammo(&self, weapon: &str) -> Option<String>;
    /// `inventory.count(actor, item)`; covers the
    /// `"q1:ammo/nails"` / `"q1:ammo/shells"` shot probes.
    fn inventory_count(&self, actor: &ActorId, item: &str) -> i64;
    /// `combat.read(actor)`.
    fn combat(&self, actor: &ActorId) -> Option<CombatState>;
    /// `game.powerupExpires(actor, powerup)`.
    fn powerup_expires(&self, actor: &ActorId, powerup: &str) -> f64;
    /// `game.time`.
    fn game_time(&self) -> f64;
    /// `game.player(actor) !== null`.
    fn player_present(&self, actor: &ActorId) -> bool;
    /// `game.weaponAvailable(player, weapon)` (player present).
    fn weapon_available(&self, actor: &ActorId, weapon: &str) -> bool;
    /// `game.nailSpeed(player, 1000)`; 1000 when absent.
    fn nail_speed(&self, actor: &ActorId) -> f64;
    /// `player.nailSide ?? 1`.
    fn nail_side(&self, actor: &ActorId) -> f64;
    /// `game.player(actor)?.weapon`, if any.
    fn player_weapon(&self, actor: &ActorId) -> Option<String>;
    /// `game.player(actor)?.attackFinished ?? 0`.
    fn player_attack_finished(&self, actor: &ActorId) -> f64;
    /// `game.weaponModel(weapon)`: the view model for a covered
    /// entry. Defaults to the base `q1_weapons::q1_weapon_model`
    /// table (every knowledge entry is a base weapon; registered
    /// weapons are `uncoveredWeapons`); `SimulationRuntime`
    /// overrides with the registered-definition model when it
    /// serves the live source.
    fn q1_weapon_model(&self, weapon: &str) -> Option<String> {
        quake_content::q1_weapons::q1_weapon_model(weapon).map(str::to_string)
    }
    /// `simulation.bodies.read(actor)` bounds (`min.z`, `max.z`) for
    /// the body-derived bullet muzzle height, or `None` when the
    /// actor has no body read. Defaults to `None`; the live host
    /// serves the real bounds.
    fn body_bounds_z(&self, _actor: &ActorId) -> Option<(f64, f64)> {
        None
    }
}

/// One covered Q1 knowledge entry (`Entry` in `bot-q1-knowledge.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1KnowledgeEntry {
    pub weapon: String,
    pub slot: i32,
    pub item: String,
    pub ammo: Option<String>,
}

/// Build the covered Q1 entry table plus `uncoveredWeapons`, mirroring
/// `[...new Set([...WEAPONS, ...registeredWeapons])]` with the
/// `!isQ1BaseWeapon || registered || grenadelauncher` uncovered rule.
pub fn q1_knowledge_table<H: Q1KnowledgeHost>(host: &H) -> (Vec<Q1KnowledgeEntry>, Vec<String>) {
    let registered = host.q1_registered_weapons();
    let mut weapons: Vec<String> = WEAPONS.iter().map(|weapon| weapon.to_string()).collect();
    for weapon in &registered {
        if !weapons.contains(weapon) {
            weapons.push(weapon.clone());
        }
    }
    let mut entries = Vec::new();
    let mut uncovered = Vec::new();
    for (index, weapon) in weapons.iter().enumerate() {
        let is_registered = registered.contains(weapon);
        if q1_uncovered(is_base_weapon(weapon), is_registered) || weapon == "grenadelauncher" {
            uncovered.push(weapon.clone());
            continue;
        }
        let slot = index as i32 + 1;
        entries.push(Q1KnowledgeEntry {
            weapon: weapon.clone(),
            slot,
            item: host.q1_weapon_item(weapon),
            ammo: host.q1_weapon_ammo(weapon),
        });
    }
    (entries, uncovered)
}

/// `usable(actor, entry)`: the player exists and the weapon is
/// available for it.
fn q1_usable<H: Q1KnowledgeHost>(host: &H, actor: &ActorId, entry: &Q1KnowledgeEntry) -> bool {
    host.player_present(actor) && host.weapon_available(actor, &entry.weapon)
}

/// `updateInventory` for Q1: handle map, 0..200 zero window,
/// health/armor/quad, then per-entry weapon/ammo flags.
pub fn q1_update_inventory<H: Q1KnowledgeHost>(
    host: &H,
    entries: &[Q1KnowledgeEntry],
    actors: &mut HashMap<usize, ActorId>,
    state: &mut BotState,
    actor: Option<&ActorId>,
) {
    let handle = state.ws as usize;
    match actor {
        Some(actor) => {
            actors.insert(handle, actor.clone());
        }
        None => {
            actors.remove(&handle);
        }
    }
    for index in 0..200 {
        state.set_inventory(index, 0);
    }
    let combat = actor.and_then(|actor| host.combat(actor));
    state.set_inventory(
        BotInventory::HEALTH as usize,
        combat.as_ref().map(|c| c.health as i32).unwrap_or(0),
    );
    state.set_inventory(
        BotInventory::ARMOR as usize,
        combat
            .as_ref()
            .map(|c| armor_regular_points(&c.armor.regular) as i32)
            .unwrap_or(0),
    );
    let quad = actor.is_some_and(|actor| host.powerup_expires(actor, "quad") > host.game_time());
    state.set_inventory(BotInventory::QUAD as usize, i32::from(quad));
    for entry in entries {
        state.set_inventory(
            64 + entry.slot as usize,
            actor
                .map(|actor| i32::from(q1_usable(host, actor, entry)))
                .unwrap_or(0),
        );
        let ammo = match (actor, &entry.ammo) {
            (Some(actor), Some(item)) => host.inventory_count(actor, item) as i32,
            _ => 0,
        };
        state.set_inventory(96 + entry.slot as usize, ammo);
    }
}

/// `candidates` for Q1: shot rows through `q1_bot_shot`, spread
/// conversion, radial damage typing, and supply. Every
/// decision-driving field is exact; the `WeaponInfo` fields with no
/// `WeaponInfoStub` home (name/model/offset/activate/spin) ride
/// alongside in [`KnowledgeWeaponDetails`] via
/// [`q1_candidates_detailed`].
pub fn q1_candidates<H: Q1KnowledgeHost>(
    host: &H,
    entries: &[Q1KnowledgeEntry],
    actors: &HashMap<usize, ActorId>,
    handle: usize,
) -> Vec<BotWeaponKnowledge> {
    q1_candidate_rows(host, entries, actors, handle)
        .into_iter()
        .map(|row| row.0)
        .collect()
}

/// `candidates` for Q1 with the full `WeaponInfo` fidelity fields
/// (name/model/offset/activate/spin) that `WeaponInfoStub` cannot
/// carry. The offset port is `bot-q1-knowledge.ts`: forward/side from
/// the shot row, `z = muzzleHeight - 22` with the body-derived
/// bullet muzzle height, `activate`/`spinUp`/`spinDown` zero.
pub fn q1_candidates_detailed<H: Q1KnowledgeHost>(
    host: &H,
    entries: &[Q1KnowledgeEntry],
    actors: &HashMap<usize, ActorId>,
    handle: usize,
) -> Vec<DetailedBotWeaponKnowledge> {
    q1_candidate_rows(host, entries, actors, handle)
        .into_iter()
        .map(|(knowledge, details)| DetailedBotWeaponKnowledge { knowledge, details })
        .collect()
}

fn q1_candidate_rows<H: Q1KnowledgeHost>(
    host: &H,
    entries: &[Q1KnowledgeEntry],
    actors: &HashMap<usize, ActorId>,
    handle: usize,
) -> Vec<(BotWeaponKnowledge, KnowledgeWeaponDetails)> {
    let actor = actors.get(&handle);
    let player_present = actor.is_some_and(|actor| host.player_present(actor));
    let (nails, shells, nail_speed, nail_side) = match (actor, player_present) {
        (Some(actor), true) => (
            host.inventory_count(actor, "q1:ammo/nails") as i32,
            host.inventory_count(actor, "q1:ammo/shells") as i32,
            host.nail_speed(actor),
            host.nail_side(actor),
        ),
        _ => (2, 2, 1000.0, 1.0),
    };
    entries
        .iter()
        .map(|entry| {
            let values = match q1_bot_shot(&entry.weapon, nails, shells, nail_speed, nail_side) {
                Ok(values) => values,
                Err(message) => panic!("{message}"),
            };
            let bullets = entry.weapon == "shotgun" || entry.weapon == "supershotgun";
            let muzzle_height = if bullets {
                match actor.and_then(|actor| host.body_bounds_z(actor)) {
                    Some((min_z, max_z)) => bullet_muzzle_height(min_z, max_z, true),
                    None => bullet_muzzle_height(0.0, 0.0, false),
                }
            } else {
                default_muzzle_height(false)
            };
            let details = KnowledgeWeaponDetails {
                name: entry.weapon.clone(),
                model: host.q1_weapon_model(&entry.weapon).unwrap_or_default(),
                offset_x: values.forward,
                offset_y: values.side,
                offset_z: muzzle_height - 22.0,
                activate: 0.0,
                spin_up: 0.0,
                spin_down: 0.0,
                extra_z_velocity: 0.0,
            };
            let knowledge = BotWeaponKnowledge {
                info: WeaponInfoStub {
                    damage: values.damage,
                    gravity: 0.0,
                    damage_type: DAMAGE_TYPE_IMPACT
                        | if values.radius > 0.0 {
                            DAMAGE_TYPE_RADIAL
                        } else {
                            0
                        },
                    speed: values.speed,
                    projectile_count: values.count,
                    horizontal_spread: spread_degrees(values.spread_x),
                    vertical_spread: spread_degrees(values.spread_y),
                    reload: values.cycle,
                    weapon_inventory_index: 64 + entry.slot as usize,
                    ammo_inventory_index: 96 + entry.slot as usize,
                    ammo_amount: values.ammo,
                    valid: true,
                    number: entry.slot,
                },
                maximum_range: Some(values.range),
                melee: entry.weapon == "axe",
                personality_role: None,
                supply: Some(knowledge_weapon_supply(
                    actor.is_some_and(|actor| host.inventory_count(actor, &entry.item) > 0),
                    &entry.item,
                    entry.ammo.as_deref(),
                    values.ammo as f64,
                )),
            };
            (knowledge, details)
        })
        .collect()
}

/// `resolveWeapon` for Q1.
pub fn q1_resolve_weapon<H: Q1KnowledgeHost>(
    host: &H,
    entries: &[Q1KnowledgeEntry],
    actor: Option<&ActorId>,
    decision_slot: i64,
) -> Option<String> {
    let actor = actor?;
    let entry = entries
        .iter()
        .find(|entry| entry.slot as i64 == decision_slot)?;
    if q1_usable(host, actor, entry) {
        Some(entry.item.clone())
    } else {
        None
    }
}

/// `sourceWeapon` for Q1: the slot of the player's current weapon.
pub fn q1_source_weapon<H: Q1KnowledgeHost>(
    host: &H,
    entries: &[Q1KnowledgeEntry],
    actor: Option<&ActorId>,
) -> i64 {
    let current = actor.and_then(|actor| host.player_weapon(actor));
    entries
        .iter()
        .find(|entry| current.as_deref() == Some(entry.weapon.as_str()))
        .map(|entry| entry.slot as i64)
        .unwrap_or(0)
}

/// `sourceWeaponState` for Q1: firing when `attackFinished` is past
/// `game.time`, else ready.
pub fn q1_source_weapon_state<H: Q1KnowledgeHost>(host: &H, actor: Option<&ActorId>) -> i32 {
    let firing = actor.is_some_and(|actor| host.player_attack_finished(actor) > host.game_time());
    if firing {
        Q3_WEAPON_FIRING
    } else {
        Q3_WEAPON_READY
    }
}

/// `createQ1BotKnowledge` result: knowledge, uncovered weapons, and
/// the binding `resolveWeapon`/`sourceWeapon`/`sourceWeaponState`
/// methods plus `actorsForHandle` checkpoint snapshot access.
pub struct Q1BotKnowledge<H> {
    pub entries: Vec<Q1KnowledgeEntry>,
    pub uncovered_weapons: Vec<String>,
    pub knowledge: BotArsenalKnowledge,
    host: Rc<H>,
    actor_for_client: Box<dyn Fn(i32) -> Option<ActorId>>,
    actors_for_handle: Rc<RefCell<HashMap<usize, ActorId>>>,
}

impl<H: Q1KnowledgeHost> Q1BotKnowledge<H> {
    /// `knowledge.updateInventory(state)`, including the
    /// `actorsForHandle` bookkeeping.
    pub fn update_inventory(&self, state: &mut BotState) {
        let actor = (self.actor_for_client)(state.client);
        let mut actors = self.actors_for_handle.borrow_mut();
        q1_update_inventory(
            &*self.host,
            &self.entries,
            &mut actors,
            state,
            actor.as_ref(),
        );
    }

    /// `resolveWeapon(client, decisionSlot)`.
    pub fn resolve_weapon(&self, client: i32, decision_slot: i64) -> Option<String> {
        let actor = (self.actor_for_client)(client);
        q1_resolve_weapon(&*self.host, &self.entries, actor.as_ref(), decision_slot)
    }

    /// `sourceWeapon(client)`.
    pub fn source_weapon(&self, client: i32) -> i64 {
        let actor = (self.actor_for_client)(client);
        q1_source_weapon(&*self.host, &self.entries, actor.as_ref())
    }

    /// `sourceWeaponState(client)`.
    pub fn source_weapon_state(&self, client: i32) -> i32 {
        let actor = (self.actor_for_client)(client);
        q1_source_weapon_state(&*self.host, actor.as_ref())
    }

    /// `actorsForHandle` contents for `botKnowledgePersistence`
    /// checkpoints.
    pub fn persistence_snapshot(&self) -> Vec<(i64, ActorId)> {
        actors_snapshot(&self.actors_for_handle.borrow())
    }

    /// Restore `actorsForHandle` (see [`actors_restore`]).
    pub fn restore_actors(&self, entries: Vec<(i64, ActorId)>) {
        let mut actors = self.actors_for_handle.borrow_mut();
        actors_restore(&mut actors, entries);
    }

    /// `bot_arsenal_binding` descriptor for this binding.
    pub fn binding(&self) -> BotArsenalBinding {
        BotArsenalBinding {
            source: BotArsenalSource::Q1,
            uncovered_weapons: self.uncovered_weapons.clone(),
        }
    }

    /// `botKnowledgePersistence("q1", actorsForHandle).checkpoint()`:
    /// the `actorsForHandle` map as a `BotKnowledgeCheckpoint`.
    pub fn checkpoint(&self) -> BotKnowledgeCheckpoint {
        bot_knowledge_persistence(BotKnowledgeSource::Q1, self.persistence_snapshot()).checkpoint()
    }

    /// `botKnowledgePersistence("q1", actorsForHandle).restoreCheckpoint`:
    /// validates the save value through the checkpoint module
    /// (version/source literals, duplicate-handle checks,
    /// caller-remapped handles) and restores the result into
    /// `actorsForHandle`.
    pub fn restore_checkpoint(
        &self,
        value: &Value,
        actor: &dyn Fn(&SavedActorId) -> ActorId,
        weapon_handle: &dyn Fn(i64) -> i64,
    ) -> Result<(), SaveFormatError> {
        let mut persistence = bot_knowledge_persistence(BotKnowledgeSource::Q1, Vec::new());
        persistence.restore_checkpoint(value, actor, weapon_handle)?;
        let checkpoint = persistence.checkpoint();
        self.restore_actors(
            checkpoint
                .actors
                .into_iter()
                .map(|entry| (entry.handle, actor(&entry.actor)))
                .collect(),
        );
        Ok(())
    }
}

/// `createQ1BotKnowledge({ simulation, actorForClient })`.
/// Fails closed with "Q1 bot weapon knowledge requires a selected Q1
/// arsenal" when the Q1 source is absent.
pub fn create_q1_bot_knowledge<H: Q1KnowledgeHost + 'static>(
    host: Rc<H>,
    actor_for_client: impl Fn(i32) -> Option<ActorId> + 'static,
) -> Result<Q1BotKnowledge<H>, String> {
    if !host.q1_source_live() {
        return Err("Q1 bot weapon knowledge requires a selected Q1 arsenal".to_string());
    }
    let (entries, uncovered) = q1_knowledge_table(&*host);
    let actors = Rc::new(RefCell::new(HashMap::new()));
    let provider_host = host.clone();
    let provider_actors = actors.clone();
    let provider_entries = entries.clone();
    let knowledge = create_bot_arsenal_knowledge(
        move |_library: &mut quake_bots::behavior::q3::library::BotLibrary, handle: usize| {
            q1_candidates(
                &*provider_host,
                &provider_entries,
                &provider_actors.borrow(),
                handle,
            )
        },
    );
    Ok(Q1BotKnowledge {
        entries,
        uncovered_weapons: uncovered,
        knowledge,
        host,
        actor_for_client: Box::new(actor_for_client),
        actors_for_handle: actors,
    })
}

/// Per-player Q1 facts behind `Q1KnowledgeHost`
/// (`game.player(actor)`): the current weapon, nail speed/side,
/// attack finish, and water level. `Default` carries the TS
/// fallbacks (`nailSpeed` 1000, `nailSide` 1, `attackFinished` 0,
/// dry water level 0).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1KnowledgePlayer {
    pub weapon: Option<String>,
    pub nail_speed: f64,
    pub nail_side: f64,
    pub attack_finished: f64,
    pub water_level: i32,
}

impl Default for Q1KnowledgePlayer {
    fn default() -> Self {
        Self {
            weapon: None,
            nail_speed: 1000.0,
            nail_side: 1.0,
            attack_finished: 0.0,
            water_level: 0,
        }
    }
}

/// Concrete Q1 knowledge host: the live `SharedSimulation` reads
/// (`q1WeaponSource()` presence, `game.registeredWeapons`,
/// `inventory.count`, `combat.read`, `game.powerupExpires` /
/// `game.time`, `game.player`) held as an owned snapshot. The
/// composition layer refreshes the maps from the selected Q1
/// arsenal and the shared inventory (see `snapshot_inventory`);
/// `weapon_item` / `weapon_ammo` use the base `q1:weapon/<weapon>`
/// / id1-ammo tables, which cover every knowledge entry (registered
/// weapons are `uncoveredWeapons`), with registered weapon
/// item/ammo overrides and extension availability hooks as
/// remainders (no shell registry owner).
pub struct Q1KnowledgeHostLive {
    inventory: HashMap<ActorId, HashMap<String, i64>>,
    live: bool,
    registered: Vec<String>,
    combat: HashMap<ActorId, CombatState>,
    time: f64,
    powerups: HashMap<ActorId, Vec<(String, f64)>>,
    players: HashMap<ActorId, Q1KnowledgePlayer>,
    bodies: HashMap<ActorId, (f64, f64)>,
    item_overrides: HashMap<String, String>,
    ammo_overrides: HashMap<String, Option<String>>,
    model_overrides: HashMap<String, String>,
}

impl Q1KnowledgeHostLive {
    /// Empty host: no source, no players, zero game time.
    pub fn new() -> Self {
        Self {
            inventory: HashMap::new(),
            live: false,
            registered: Vec::new(),
            combat: HashMap::new(),
            time: 0.0,
            powerups: HashMap::new(),
            players: HashMap::new(),
            bodies: HashMap::new(),
            item_overrides: HashMap::new(),
            ammo_overrides: HashMap::new(),
            model_overrides: HashMap::new(),
        }
    }

    /// `simulation.q1WeaponSource()` presence.
    pub fn set_live(&mut self, live: bool) {
        self.live = live;
    }

    /// `game.registeredWeapons` keys.
    pub fn set_registered(&mut self, registered: Vec<String>) {
        self.registered = registered;
    }

    /// `game.time` (seconds).
    pub fn set_time(&mut self, time: f64) {
        self.time = time;
    }

    /// Insert or replace the facts for one live player.
    pub fn upsert_player(&mut self, actor: ActorId, player: Q1KnowledgePlayer) {
        self.players.insert(actor, player);
    }

    /// Drop the player facts for one actor.
    pub fn remove_player(&mut self, actor: &ActorId) {
        self.players.remove(actor);
    }

    /// `combat.read(actor)` snapshot.
    pub fn set_combat(&mut self, actor: ActorId, combat: CombatState) {
        self.combat.insert(actor, combat);
    }

    /// Drop the combat snapshot for one actor.
    pub fn remove_combat(&mut self, actor: &ActorId) {
        self.combat.remove(actor);
    }

    /// Player powerup timers (`player.powerups`), name plus expiry.
    pub fn set_powerups(&mut self, actor: ActorId, powerups: Vec<(String, f64)>) {
        self.powerups.insert(actor, powerups);
    }

    /// One `inventory.count` snapshot cell.
    pub fn set_inventory_count(&mut self, actor: ActorId, item: &str, count: i64) {
        self.inventory
            .entry(actor)
            .or_default()
            .insert(item.to_string(), count);
    }

    /// Refresh one actor's inventory snapshot from the live table.
    pub fn snapshot_inventory(&mut self, actor: ActorId, table: &SharedInventoryTable) {
        let counts = snapshot_counts(table, &actor);
        self.inventory.insert(actor, counts);
    }

    /// `simulation.bodies.read(actor)` bounds (`min.z`, `max.z`).
    pub fn set_body_bounds(&mut self, actor: ActorId, bounds_min_z: f64, bounds_max_z: f64) {
        self.bodies.insert(actor, (bounds_min_z, bounds_max_z));
    }

    /// Drop the body bounds for one actor.
    pub fn remove_body(&mut self, actor: &ActorId) {
        self.bodies.remove(actor);
    }

    /// Registered `game.weaponItem(weapon)` override (the live
    /// `Q1EntityServices::weapon_item` registered lookup); without
    /// an override the base `q1:weapon/<weapon>` table applies.
    pub fn set_weapon_item_override(&mut self, weapon: &str, item: String) {
        self.item_overrides.insert(weapon.to_string(), item);
    }

    /// Registered `game.weaponAmmo(weapon)` override (the live
    /// `Q1EntityServices::weapon_ammo` registered lookup, including
    /// an explicit `None` for an ammo-free registered weapon).
    pub fn set_weapon_ammo_override(&mut self, weapon: &str, ammo: Option<String>) {
        self.ammo_overrides.insert(weapon.to_string(), ammo);
    }

    /// Registered `game.weaponModel(weapon)` override (the live
    /// `Q1EntityServices::weapon_model` registered lookup).
    pub fn set_weapon_model_override(&mut self, weapon: &str, model: String) {
        self.model_overrides.insert(weapon.to_string(), model);
    }
}

impl Q1KnowledgeHost for Q1KnowledgeHostLive {
    fn q1_source_live(&self) -> bool {
        self.live
    }

    fn q1_registered_weapons(&self) -> Vec<String> {
        self.registered.clone()
    }

    fn q1_weapon_item(&self, weapon: &str) -> String {
        if let Some(item) = self.item_overrides.get(weapon) {
            return item.clone();
        }
        weapon_item(weapon)
    }

    fn q1_weapon_ammo(&self, weapon: &str) -> Option<String> {
        if let Some(ammo) = self.ammo_overrides.get(weapon) {
            return ammo.clone();
        }
        ammo_item(weapon).map(str::to_string)
    }

    fn q1_weapon_model(&self, weapon: &str) -> Option<String> {
        if let Some(model) = self.model_overrides.get(weapon) {
            return Some(model.clone());
        }
        quake_content::q1_weapons::q1_weapon_model(weapon).map(str::to_string)
    }

    fn body_bounds_z(&self, actor: &ActorId) -> Option<(f64, f64)> {
        self.bodies.get(actor).copied()
    }

    fn inventory_count(&self, actor: &ActorId, item: &str) -> i64 {
        self.inventory
            .get(actor)
            .and_then(|counts| counts.get(item).copied())
            .unwrap_or(0)
    }

    fn combat(&self, actor: &ActorId) -> Option<CombatState> {
        self.combat.get(actor).cloned()
    }

    fn powerup_expires(&self, actor: &ActorId, powerup: &str) -> f64 {
        self.powerups
            .get(actor)
            .and_then(|timers| {
                timers
                    .iter()
                    .find(|(name, _)| name == powerup)
                    .map(|(_, until)| *until)
            })
            .unwrap_or(0.0)
    }

    fn game_time(&self) -> f64 {
        self.time
    }

    fn player_present(&self, actor: &ActorId) -> bool {
        self.players.contains_key(actor)
    }

    fn weapon_available(&self, actor: &ActorId, weapon: &str) -> bool {
        if self.inventory_count(actor, &weapon_item(weapon)) == 0 {
            return false;
        }
        if !is_base_weapon(weapon) && !self.registered.iter().any(|id| id == weapon) {
            return false;
        }
        let water_level = self
            .players
            .get(actor)
            .map(|player| player.water_level)
            .unwrap_or(0);
        if weapon == "lightning" && water_level > 1 {
            return false;
        }
        let needed = if weapon == "supernailgun" || weapon == "supershotgun" {
            2
        } else {
            1
        };
        match ammo_item(weapon) {
            None => true,
            Some(ammo) => self.inventory_count(actor, ammo) >= needed,
        }
    }

    fn nail_speed(&self, actor: &ActorId) -> f64 {
        self.players
            .get(actor)
            .map(|player| player.nail_speed)
            .unwrap_or(1000.0)
    }

    fn nail_side(&self, actor: &ActorId) -> f64 {
        self.players
            .get(actor)
            .map(|player| player.nail_side)
            .unwrap_or(1.0)
    }

    fn player_weapon(&self, actor: &ActorId) -> Option<String> {
        self.players
            .get(actor)
            .and_then(|player| player.weapon.clone())
    }

    fn player_attack_finished(&self, actor: &ActorId) -> f64 {
        self.players
            .get(actor)
            .map(|player| player.attack_finished)
            .unwrap_or(0.0)
    }
}

// ---------------------------------------------------------------------------
// bot-q2-knowledge.ts: createQ2BotKnowledge
// ---------------------------------------------------------------------------

/// Seam over the live Q2 weapon source, inventory, and combat facts.
/// `SimulationRuntime` adopts this for the live `SharedSimulation`.
pub trait Q2KnowledgeHost {
    /// Whether `simulation.q2WeaponSource()` is non-null.
    fn q2_source_live(&self) -> bool;
    /// `source.weapons.registeredDefinitions()`.
    fn q2_definitions(&self) -> Vec<Q2WeaponDefinition>;
    /// `source.game.options.edition === "rerelease"`.
    fn q2_is_rerelease(&self) -> bool;
    /// `source.game.options.mode === "deathmatch"`.
    fn q2_is_deathmatch(&self) -> bool;
    /// `inventory.count(actor, item)`.
    fn inventory_count(&self, actor: &ActorId, item: &str) -> i64;
    /// `combat.read(actor)`.
    fn combat(&self, actor: &ActorId) -> Option<CombatState>;
    /// `source.weapons.states.get(actor)?.phase`
    /// (`activating|ready|firing|dropping`).
    fn q2_weapon_phase(&self, actor: &ActorId) -> Option<String>;
    /// `source.weapons.states.get(actor)?.weapon`, if any.
    fn q2_player_weapon(&self, actor: &ActorId) -> Option<String>;
}

/// One covered Q2 knowledge entry (`Entry` in `bot-q2-knowledge.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2KnowledgeEntry {
    pub slot: i32,
    pub definition: Q2WeaponDefinition,
    pub ballistics: Q2BotBallistics,
}

/// Build the covered Q2 entry table plus `uncoveredWeapons`, mirroring
/// the `shot === null || shot.gravity > 0` uncovered rule over
/// `registeredDefinitions()`.
pub fn q2_knowledge_table<H: Q2KnowledgeHost>(host: &H) -> (Vec<Q2KnowledgeEntry>, Vec<String>) {
    let definitions = host.q2_definitions();
    let rerelease = host.q2_is_rerelease();
    let deathmatch = host.q2_is_deathmatch();
    let mut entries = Vec::new();
    let mut uncovered = Vec::new();
    for (index, definition) in definitions.iter().enumerate() {
        let shot = q2_bot_ballistics(definition.name, rerelease, deathmatch);
        if q2_uncovered(shot.as_ref()) {
            uncovered.push(definition.name.to_string());
            continue;
        }
        let ballistics = match shot {
            Some(ballistics) => ballistics,
            None => {
                unreachable!("q2_uncovered(None) is true, so the arm above must have continued")
            }
        };
        entries.push(Q2KnowledgeEntry {
            slot: index as i32 + 1,
            definition: *definition,
            ballistics,
        });
    }
    (entries, uncovered)
}

/// `updateInventory` for Q2: handle map, 0..200 zero window,
/// health/armor, then per-entry weapon/ammo flags (weapon flag is
/// ownership only, unlike Q1's usable gate).
pub fn q2_update_inventory<H: Q2KnowledgeHost>(
    host: &H,
    entries: &[Q2KnowledgeEntry],
    actors: &mut HashMap<usize, ActorId>,
    state: &mut BotState,
    actor: Option<&ActorId>,
) {
    let handle = state.ws as usize;
    match actor {
        Some(actor) => {
            actors.insert(handle, actor.clone());
        }
        None => {
            actors.remove(&handle);
        }
    }
    for index in 0..200 {
        state.set_inventory(index, 0);
    }
    let combat = actor.and_then(|actor| host.combat(actor));
    state.set_inventory(
        BotInventory::HEALTH as usize,
        combat.as_ref().map(|c| c.health as i32).unwrap_or(0),
    );
    state.set_inventory(
        BotInventory::ARMOR as usize,
        combat
            .as_ref()
            .map(|c| armor_regular_points(&c.armor.regular) as i32)
            .unwrap_or(0),
    );
    for entry in entries {
        state.set_inventory(
            64 + entry.slot as usize,
            actor
                .map(|actor| i32::from(host.inventory_count(actor, entry.definition.item) > 0))
                .unwrap_or(0),
        );
        let ammo = match (actor, entry.definition.ammo) {
            (Some(actor), Some(item)) => host.inventory_count(actor, item) as i32,
            _ => 0,
        };
        state.set_inventory(96 + entry.slot as usize, ammo);
    }
}

/// `canUse(actor, entry)` for Q2: owned plus enough ammo (ammo-free
/// weapons are auto-usable), via the `q2_usable` kernel.
fn q2_can_use<H: Q2KnowledgeHost>(host: &H, actor: &ActorId, entry: &Q2KnowledgeEntry) -> bool {
    let owned = host.inventory_count(actor, entry.definition.item);
    match entry.definition.ammo {
        None => owned > 0,
        Some(ammo) => q2_usable(
            owned,
            Some(host.inventory_count(actor, ammo)),
            entry.definition.quantity as i64,
        ),
    }
}

/// `candidates` for Q2: precomputed ballistics rows with spread
/// conversion off the 8192 reference. Every decision-driving field
/// is exact; the `WeaponInfo` fields with no `WeaponInfoStub` home
/// (name/model/offset/activate/spin, including the per-weapon
/// `weaponInfo` offsets) ride alongside in
/// [`KnowledgeWeaponDetails`] via [`q2_candidates_detailed`].
pub fn q2_candidates<H: Q2KnowledgeHost>(
    host: &H,
    entries: &[Q2KnowledgeEntry],
    actors: &HashMap<usize, ActorId>,
    handle: usize,
) -> Vec<BotWeaponKnowledge> {
    q2_candidate_rows(host, entries, actors, handle)
        .into_iter()
        .map(|row| row.0)
        .collect()
}

/// `candidates` for Q2 with the full `WeaponInfo` fidelity fields
/// (name/model/offset/activate/spin) that `WeaponInfoStub` cannot
/// carry. The offset/activate/spin port is the `weaponInfo`
/// function in `bot-q2-knowledge.ts`.
pub fn q2_candidates_detailed<H: Q2KnowledgeHost>(
    host: &H,
    entries: &[Q2KnowledgeEntry],
    actors: &HashMap<usize, ActorId>,
    handle: usize,
) -> Vec<DetailedBotWeaponKnowledge> {
    q2_candidate_rows(host, entries, actors, handle)
        .into_iter()
        .map(|(knowledge, details)| DetailedBotWeaponKnowledge { knowledge, details })
        .collect()
}

/// One `WeaponInfo` offset row in `bot-q2-knowledge.ts`'s
/// `weaponInfo` function.
pub fn q2_weapon_offset(name: &str, rerelease: bool) -> (f64, f64, f64) {
    match name {
        "blaster" | "hyperblaster" => (24.0, 8.0, -8.0),
        "ionripper" => (16.0, 7.0, -8.0),
        "etf_rifle" => (15.0, 8.0, -8.0),
        "heatbeam" => (7.0, 2.0, -3.0),
        "railgun" => (0.0, 7.0, -8.0),
        "rocketlauncher" => (8.0, 8.0, -8.0),
        "grenadelauncher" => (8.0, if rerelease { 0.0 } else { 8.0 }, -8.0),
        _ => (
            0.0,
            if name == "phalanx" {
                8.0
            } else if rerelease {
                0.0
            } else {
                8.0
            },
            -8.0,
        ),
    }
}

/// `activate`/`spinUp` for one Q2 entry (`weaponInfo`):
/// `activateLast * 0.1`, chaingun spin-up, no spin-down.
pub fn q2_weapon_activate_spin(definition: &Q2WeaponDefinition) -> (f64, f64, f64) {
    (
        definition.activate_last as f64 * 0.1,
        if definition.name == "chaingun" {
            1.0
        } else {
            0.0
        },
        0.0,
    )
}

fn q2_candidate_rows<H: Q2KnowledgeHost>(
    host: &H,
    entries: &[Q2KnowledgeEntry],
    actors: &HashMap<usize, ActorId>,
    handle: usize,
) -> Vec<(BotWeaponKnowledge, KnowledgeWeaponDetails)> {
    let actor = actors.get(&handle);
    let rerelease = host.q2_is_rerelease();
    entries
        .iter()
        .map(|entry| {
            let ball = &entry.ballistics;
            let (offset_x, offset_y, offset_z) = q2_weapon_offset(entry.definition.name, rerelease);
            let (activate, spin_up, spin_down) = q2_weapon_activate_spin(&entry.definition);
            let details = KnowledgeWeaponDetails {
                name: entry.definition.name.to_string(),
                model: entry.definition.view_model.to_string(),
                offset_x,
                offset_y,
                offset_z,
                activate,
                spin_up,
                spin_down,
                extra_z_velocity: ball.lift,
            };
            let knowledge = BotWeaponKnowledge {
                info: WeaponInfoStub {
                    damage: ball.damage,
                    gravity: ball.gravity,
                    damage_type: DAMAGE_TYPE_IMPACT
                        | if ball.radius > 0.0 {
                            DAMAGE_TYPE_RADIAL
                        } else {
                            0
                        },
                    speed: ball.speed,
                    projectile_count: ball.count,
                    horizontal_spread: spread_degrees(ball.horizontal / 8192.0),
                    vertical_spread: spread_degrees(ball.vertical / 8192.0),
                    reload: ball.cycle,
                    weapon_inventory_index: 64 + entry.slot as usize,
                    ammo_inventory_index: 96 + entry.slot as usize,
                    ammo_amount: entry.definition.quantity,
                    valid: true,
                    number: entry.slot,
                },
                maximum_range: Some(ball.range),
                melee: false,
                personality_role: None,
                supply: Some(knowledge_weapon_supply(
                    actor.is_some_and(|actor| {
                        host.inventory_count(actor, entry.definition.item) > 0
                    }),
                    entry.definition.item,
                    entry.definition.ammo,
                    entry.definition.quantity as f64,
                )),
            };
            (knowledge, details)
        })
        .collect()
}

/// `resolveWeapon` for Q2.
pub fn q2_resolve_weapon<H: Q2KnowledgeHost>(
    host: &H,
    entries: &[Q2KnowledgeEntry],
    actor: Option<&ActorId>,
    decision_slot: i64,
) -> Option<String> {
    let actor = actor?;
    let entry = entries
        .iter()
        .find(|entry| entry.slot as i64 == decision_slot)?;
    if q2_can_use(host, actor, entry) {
        Some(entry.definition.item.to_string())
    } else {
        None
    }
}

/// `sourceWeapon` for Q2: the slot of the actor's current weapon
/// name.
pub fn q2_source_weapon<H: Q2KnowledgeHost>(
    host: &H,
    entries: &[Q2KnowledgeEntry],
    actor: Option<&ActorId>,
) -> i64 {
    let current = actor.and_then(|actor| host.q2_player_weapon(actor));
    entries
        .iter()
        .find(|entry| current.as_deref() == Some(entry.definition.name))
        .map(|entry| entry.slot as i64)
        .unwrap_or(0)
}

/// `sourceWeaponState` for Q2: activating/dropping/firing map to
/// raising/dropping/firing, else ready.
pub fn q2_source_weapon_state<H: Q2KnowledgeHost>(host: &H, actor: Option<&ActorId>) -> i32 {
    let phase = actor.and_then(|actor| host.q2_weapon_phase(actor));
    quake_bots::q2_weapon_state(phase.as_deref()) as i32
}

/// `createQ2BotKnowledge` result: knowledge, uncovered weapons, and
/// the binding `resolveWeapon`/`sourceWeapon`/`sourceWeaponState`
/// methods plus `actorsForHandle` checkpoint snapshot access.
pub struct Q2BotKnowledge<H> {
    pub entries: Vec<Q2KnowledgeEntry>,
    pub uncovered_weapons: Vec<String>,
    pub knowledge: BotArsenalKnowledge,
    host: Rc<H>,
    actor_for_client: Box<dyn Fn(i32) -> Option<ActorId>>,
    actors_for_handle: Rc<RefCell<HashMap<usize, ActorId>>>,
}

impl<H: Q2KnowledgeHost> Q2BotKnowledge<H> {
    /// `knowledge.updateInventory(state)`, including the
    /// `actorsForHandle` bookkeeping.
    pub fn update_inventory(&self, state: &mut BotState) {
        let actor = (self.actor_for_client)(state.client);
        let mut actors = self.actors_for_handle.borrow_mut();
        q2_update_inventory(
            &*self.host,
            &self.entries,
            &mut actors,
            state,
            actor.as_ref(),
        );
    }

    /// `resolveWeapon(client, decisionSlot)`.
    pub fn resolve_weapon(&self, client: i32, decision_slot: i64) -> Option<String> {
        let actor = (self.actor_for_client)(client);
        q2_resolve_weapon(&*self.host, &self.entries, actor.as_ref(), decision_slot)
    }

    /// `sourceWeapon(client)`.
    pub fn source_weapon(&self, client: i32) -> i64 {
        let actor = (self.actor_for_client)(client);
        q2_source_weapon(&*self.host, &self.entries, actor.as_ref())
    }

    /// `sourceWeaponState(client)`.
    pub fn source_weapon_state(&self, client: i32) -> i32 {
        let actor = (self.actor_for_client)(client);
        q2_source_weapon_state(&*self.host, actor.as_ref())
    }

    /// `actorsForHandle` contents for `botKnowledgePersistence`
    /// checkpoints.
    pub fn persistence_snapshot(&self) -> Vec<(i64, ActorId)> {
        actors_snapshot(&self.actors_for_handle.borrow())
    }

    /// Restore `actorsForHandle` (see [`actors_restore`]).
    pub fn restore_actors(&self, entries: Vec<(i64, ActorId)>) {
        let mut actors = self.actors_for_handle.borrow_mut();
        actors_restore(&mut actors, entries);
    }

    /// `bot_arsenal_binding` descriptor for this binding.
    pub fn binding(&self) -> BotArsenalBinding {
        BotArsenalBinding {
            source: BotArsenalSource::Q2,
            uncovered_weapons: self.uncovered_weapons.clone(),
        }
    }

    /// `botKnowledgePersistence("q2", actorsForHandle).checkpoint()`:
    /// the `actorsForHandle` map as a `BotKnowledgeCheckpoint`.
    pub fn checkpoint(&self) -> BotKnowledgeCheckpoint {
        bot_knowledge_persistence(BotKnowledgeSource::Q2, self.persistence_snapshot()).checkpoint()
    }

    /// `botKnowledgePersistence("q2", actorsForHandle).restoreCheckpoint`:
    /// validates the save value through the checkpoint module
    /// (version/source literals, duplicate-handle checks,
    /// caller-remapped handles) and restores the result into
    /// `actorsForHandle`.
    pub fn restore_checkpoint(
        &self,
        value: &Value,
        actor: &dyn Fn(&SavedActorId) -> ActorId,
        weapon_handle: &dyn Fn(i64) -> i64,
    ) -> Result<(), SaveFormatError> {
        let mut persistence = bot_knowledge_persistence(BotKnowledgeSource::Q2, Vec::new());
        persistence.restore_checkpoint(value, actor, weapon_handle)?;
        let checkpoint = persistence.checkpoint();
        self.restore_actors(
            checkpoint
                .actors
                .into_iter()
                .map(|entry| (entry.handle, actor(&entry.actor)))
                .collect(),
        );
        Ok(())
    }
}

/// `createQ2BotKnowledge({ simulation, actorForClient })`.
/// Fails closed with "Q2 bot weapon knowledge requires a selected Q2
/// arsenal" when the Q2 source is absent.
pub fn create_q2_bot_knowledge<H: Q2KnowledgeHost + 'static>(
    host: Rc<H>,
    actor_for_client: impl Fn(i32) -> Option<ActorId> + 'static,
) -> Result<Q2BotKnowledge<H>, String> {
    if !host.q2_source_live() {
        return Err("Q2 bot weapon knowledge requires a selected Q2 arsenal".to_string());
    }
    let (entries, uncovered) = q2_knowledge_table(&*host);
    let actors = Rc::new(RefCell::new(HashMap::new()));
    let provider_host = host.clone();
    let provider_actors = actors.clone();
    let provider_entries = entries.clone();
    let knowledge = create_bot_arsenal_knowledge(
        move |_library: &mut quake_bots::behavior::q3::library::BotLibrary, handle: usize| {
            q2_candidates(
                &*provider_host,
                &provider_entries,
                &provider_actors.borrow(),
                handle,
            )
        },
    );
    Ok(Q2BotKnowledge {
        entries,
        uncovered_weapons: uncovered,
        knowledge,
        host,
        actor_for_client: Box::new(actor_for_client),
        actors_for_handle: actors,
    })
}

/// Per-actor Q2 weapon state behind `Q2KnowledgeHost`
/// (`source.weapons.states.get(actor)`): the current weapon name
/// and phase string (`activating|ready|firing|dropping`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Q2KnowledgeState {
    pub weapon: Option<String>,
    pub phase: Option<String>,
}

/// Concrete Q2 knowledge host: the live `SharedSimulation` reads
/// (`q2WeaponSource()` presence, `weapons.registeredDefinitions()`,
/// `game.options.edition` / `mode`, `inventory.count`,
/// `combat.read`, `weapons.states`) held as an owned snapshot. The
/// composition layer refreshes the maps from the selected Q2
/// arsenal and the shared inventory (see `snapshot_inventory`).
pub struct Q2KnowledgeHostLive {
    inventory: HashMap<ActorId, HashMap<String, i64>>,
    live: bool,
    definitions: Vec<Q2WeaponDefinition>,
    rerelease: bool,
    deathmatch: bool,
    combat: HashMap<ActorId, CombatState>,
    states: HashMap<ActorId, Q2KnowledgeState>,
}

impl Q2KnowledgeHostLive {
    /// Empty host: no source, no definitions, no states.
    pub fn new() -> Self {
        Self {
            inventory: HashMap::new(),
            live: false,
            definitions: Vec::new(),
            rerelease: false,
            deathmatch: false,
            combat: HashMap::new(),
            states: HashMap::new(),
        }
    }

    /// `simulation.q2WeaponSource()` presence.
    pub fn set_live(&mut self, live: bool) {
        self.live = live;
    }

    /// `source.weapons.registeredDefinitions()`.
    pub fn set_definitions(&mut self, definitions: Vec<Q2WeaponDefinition>) {
        self.definitions = definitions;
    }

    /// `source.game.options.edition === "rerelease"`.
    pub fn set_rerelease(&mut self, rerelease: bool) {
        self.rerelease = rerelease;
    }

    /// `source.game.options.mode === "deathmatch"`.
    pub fn set_deathmatch(&mut self, deathmatch: bool) {
        self.deathmatch = deathmatch;
    }

    /// `combat.read(actor)` snapshot.
    pub fn set_combat(&mut self, actor: ActorId, combat: CombatState) {
        self.combat.insert(actor, combat);
    }

    /// Drop the combat snapshot for one actor.
    pub fn remove_combat(&mut self, actor: &ActorId) {
        self.combat.remove(actor);
    }

    /// Insert or replace the weapon state for one actor.
    pub fn upsert_state(&mut self, actor: ActorId, state: Q2KnowledgeState) {
        self.states.insert(actor, state);
    }

    /// Drop the weapon state for one actor.
    pub fn remove_state(&mut self, actor: &ActorId) {
        self.states.remove(actor);
    }

    /// One `inventory.count` snapshot cell.
    pub fn set_inventory_count(&mut self, actor: ActorId, item: &str, count: i64) {
        self.inventory
            .entry(actor)
            .or_default()
            .insert(item.to_string(), count);
    }

    /// Refresh one actor's inventory snapshot from the live table.
    pub fn snapshot_inventory(&mut self, actor: ActorId, table: &SharedInventoryTable) {
        let counts = snapshot_counts(table, &actor);
        self.inventory.insert(actor, counts);
    }
}

impl Q2KnowledgeHost for Q2KnowledgeHostLive {
    fn q2_source_live(&self) -> bool {
        self.live
    }

    fn q2_definitions(&self) -> Vec<Q2WeaponDefinition> {
        self.definitions.clone()
    }

    fn q2_is_rerelease(&self) -> bool {
        self.rerelease
    }

    fn q2_is_deathmatch(&self) -> bool {
        self.deathmatch
    }

    fn inventory_count(&self, actor: &ActorId, item: &str) -> i64 {
        self.inventory
            .get(actor)
            .and_then(|counts| counts.get(item).copied())
            .unwrap_or(0)
    }

    fn combat(&self, actor: &ActorId) -> Option<CombatState> {
        self.combat.get(actor).cloned()
    }

    fn q2_weapon_phase(&self, actor: &ActorId) -> Option<String> {
        self.states.get(actor).and_then(|state| state.phase.clone())
    }

    fn q2_player_weapon(&self, actor: &ActorId) -> Option<String> {
        self.states
            .get(actor)
            .and_then(|state| state.weapon.clone())
    }
}

// ---------------------------------------------------------------------------
// WeaponInfo fidelity details (name/model/offset/activate/spin)
// ---------------------------------------------------------------------------
//
// The `WeaponInfo` rows the TS factories build carry name, model,
// offset, activate, and spin fields that `quake-bots`
// `WeaponInfoStub` cannot represent. These details ride alongside
// each `BotWeaponKnowledge` row in [`DetailedBotWeaponKnowledge`],
// so the decision-driving stub projection and the full fidelity row
// stay one struct apart instead of diverging.

/// `WeaponInfo` fidelity fields with no `WeaponInfoStub` home.
/// Ported per-family from the TS `WeaponInfo` literals:
/// - Q1 (`bot-q1-knowledge.ts`): name = weapon, model =
///   `game.weaponModel(weapon)`, offset = (forward, side,
///   `muzzleHeight - 22`), activate/spin zero.
/// - Q2 (`bot-q2-knowledge.ts` `weaponInfo`): name/model from the
///   definition, per-weapon offset table, `activateLast * 0.1`,
///   chaingun spin-up, `extraZVelocity = lift`.
/// - Q3 (`bot-q3-knowledge.ts`): projected from the library's full
///   `WeaponInfo` row.
#[derive(Clone, Debug, PartialEq)]
pub struct KnowledgeWeaponDetails {
    pub name: String,
    pub model: String,
    pub offset_x: f64,
    pub offset_y: f64,
    pub offset_z: f64,
    pub activate: f64,
    pub spin_up: f64,
    pub spin_down: f64,
    pub extra_z_velocity: f64,
}

/// One knowledge row with the full `WeaponInfo` fidelity details.
/// `knowledge` is the `WeaponInfoStub` projection the `quake-bots`
/// knowledge module consumes; `details` carries the remaining
/// `name`/`model`/`offset`/`activate`/`spin` fields.
pub struct DetailedBotWeaponKnowledge {
    pub knowledge: BotWeaponKnowledge,
    pub details: KnowledgeWeaponDetails,
}

/// Project the fidelity details from a library `WeaponInfo` row
/// (Q3 candidates carry the full row; the stub projection drops
/// exactly these fields).
pub fn q3_weapon_details(
    info: &quake_bots::behavior::library::weapons::WeaponInfo,
) -> KnowledgeWeaponDetails {
    KnowledgeWeaponDetails {
        name: info.name.clone(),
        model: info.model.clone(),
        offset_x: info.offset.x as f64,
        offset_y: info.offset.y as f64,
        offset_z: info.offset.z as f64,
        activate: info.activate,
        spin_up: info.spin_up,
        spin_down: info.spin_down,
        extra_z_velocity: info.extra_z_velocity,
    }
}

// ---------------------------------------------------------------------------
// bot-q3-knowledge.ts: createQ3BotKnowledge factory
// ---------------------------------------------------------------------------

/// `updateInventory` for Q3: handle map, 0..200 zero window,
/// health/armor, then the shared `updateQ3BotWeaponInventory` rows.
/// `actor` is the caller-guarded actor (`source.has(actor)`).
pub fn q3_update_inventory<H: Q3KnowledgeHost>(
    host: &H,
    actors: &mut HashMap<usize, ActorId>,
    state: &mut BotState,
    actor: Option<&ActorId>,
) {
    let handle = state.ws as usize;
    match actor {
        Some(actor) => {
            actors.insert(handle, actor.clone());
        }
        None => {
            actors.remove(&handle);
        }
    }
    for index in 0..200 {
        state.set_inventory(index, 0);
    }
    let combat = actor.and_then(|actor| host.combat(actor));
    state.set_inventory(
        BotInventory::HEALTH as usize,
        combat.as_ref().map(|c| c.health as i32).unwrap_or(0),
    );
    state.set_inventory(
        BotInventory::ARMOR as usize,
        combat
            .as_ref()
            .map(|c| armor_regular_points(&c.armor.regular) as i32)
            .unwrap_or(0),
    );
    let owned = |weapon: i32| {
        actor.is_some_and(|actor| {
            q3_weapon_item(weapon).is_some_and(|entry| host.inventory_count(actor, entry.item) > 0)
        })
    };
    let ammo = |weapon: i32| match (actor, q3_weapon_item(weapon)) {
        (Some(actor), Some(entry)) => match entry.ammo {
            Some(item) => host.inventory_count(actor, item) as i32,
            None => 0,
        },
        _ => 0,
    };
    update_q3_bot_weapon_inventory(state, owned, ammo);
}

/// `candidates` for Q3: library weapon infos through
/// `get_weapon_info`, skipping undefined/invalid rows. Every
/// decision-driving field maps field-for-field onto the stub; the
/// remaining `WeaponInfo` fields ride in the detailed variant.
pub fn q3_candidates<H: Q3KnowledgeHost>(
    host: &H,
    entries: &[Q3WeaponItem],
    actors: &HashMap<usize, ActorId>,
    library: &mut quake_bots::behavior::q3::library::BotLibrary,
    handle: usize,
) -> Vec<BotWeaponKnowledge> {
    q3_candidate_rows(host, entries, actors, library, handle)
        .into_iter()
        .map(|row| row.0)
        .collect()
}

/// `candidates` for Q3 with the full `WeaponInfo` fidelity fields
/// (name/model/offset/activate/spin) projected from each library
/// row via [`q3_weapon_details`].
pub fn q3_candidates_detailed<H: Q3KnowledgeHost>(
    host: &H,
    entries: &[Q3WeaponItem],
    actors: &HashMap<usize, ActorId>,
    library: &mut quake_bots::behavior::q3::library::BotLibrary,
    handle: usize,
) -> Vec<DetailedBotWeaponKnowledge> {
    q3_candidate_rows(host, entries, actors, library, handle)
        .into_iter()
        .map(|(knowledge, details)| DetailedBotWeaponKnowledge { knowledge, details })
        .collect()
}

fn q3_candidate_rows<H: Q3KnowledgeHost>(
    host: &H,
    entries: &[Q3WeaponItem],
    actors: &HashMap<usize, ActorId>,
    library: &mut quake_bots::behavior::q3::library::BotLibrary,
    handle: usize,
) -> Vec<(BotWeaponKnowledge, KnowledgeWeaponDetails)> {
    let actor = actors.get(&handle);
    let mut out = Vec::new();
    for entry in entries {
        let Some(info) = library.weapons.get_weapon_info(handle, entry.weapon) else {
            continue;
        };
        if !info.valid {
            continue;
        }
        let details = q3_weapon_details(&info);
        let knowledge = BotWeaponKnowledge {
            info: WeaponInfoStub {
                damage: info.projectile_info.damage as f64,
                gravity: info.projectile_info.gravity,
                damage_type: info.projectile_info.damage_type,
                speed: info.speed,
                projectile_count: info.projectile_count,
                horizontal_spread: info.horizontal_spread,
                vertical_spread: info.vertical_spread,
                reload: info.reload,
                weapon_inventory_index: info.weapon_inventory_index as usize,
                ammo_inventory_index: info.ammo_inventory_index as usize,
                ammo_amount: info.ammo_amount,
                valid: info.valid,
                number: info.number,
            },
            maximum_range: q3_bot_max_range(entry.weapon).map(|range| range as f64),
            melee: q3_bot_melee(entry.weapon),
            personality_role: Some(entry.weapon),
            supply: Some(knowledge_weapon_supply(
                actor.is_some_and(|actor| host.inventory_count(actor, entry.item) > 0),
                entry.item,
                entry.ammo,
                1.0,
            )),
        };
        out.push((knowledge, details));
    }
    out
}

/// `createQ3BotKnowledge` result: knowledge (no uncovered weapons),
/// and the binding `resolveWeapon`/`sourceWeapon`/`sourceWeaponState`
/// methods plus `actorsForHandle` checkpoint snapshot access. The
/// guard filters actors through `source.has(actor)` (see
/// [`q3_bot_actor_for_client`]).
pub struct Q3BotKnowledge<H> {
    pub entries: Vec<Q3WeaponItem>,
    pub uncovered_weapons: Vec<String>,
    pub knowledge: BotArsenalKnowledge,
    host: Rc<H>,
    actor_for_client: Box<dyn Fn(i32) -> Option<ActorId>>,
    actors_for_handle: Rc<RefCell<HashMap<usize, ActorId>>>,
}

/// Guarded `actorForClient` for Q3: the raw lookup filtered through
/// `source.has(actor)` (here: the actor has a source weapon).
fn q3_bot_actor_for_client<H: Q3KnowledgeHost>(
    host: &H,
    actor_for_client: &dyn Fn(i32) -> Option<ActorId>,
    client: i32,
) -> Option<ActorId> {
    let actor = actor_for_client(client)?;
    if host.source_weapon(&actor).is_some() {
        Some(actor)
    } else {
        None
    }
}

impl<H: Q3KnowledgeHost> Q3BotKnowledge<H> {
    /// `knowledge.updateInventory(state)`, including the
    /// `actorsForHandle` bookkeeping.
    pub fn update_inventory(&self, state: &mut BotState) {
        let actor = q3_bot_actor_for_client(&*self.host, &*self.actor_for_client, state.client);
        let mut actors = self.actors_for_handle.borrow_mut();
        q3_update_inventory(&*self.host, &mut actors, state, actor.as_ref());
    }

    /// `resolveWeapon(client, decisionSlot)`: the item when the
    /// guarded actor owns the weapon and (if needed) holds ammo.
    pub fn resolve_weapon(&self, client: i32, decision_slot: i64) -> Option<String> {
        let actor = q3_bot_actor_for_client(&*self.host, &*self.actor_for_client, client);
        q3_resolve_weapon(&*self.host, actor.as_ref(), decision_slot)
    }

    /// `sourceWeapon(client)`. Fails closed (panics) with "Selected Q3
    /// source returned a foreign arsenal" when the selected state is
    /// not the `q3` kind, mirroring the TS throw.
    pub fn source_weapon(&self, client: i32) -> i32 {
        let actor = q3_bot_actor_for_client(&*self.host, &*self.actor_for_client, client);
        if let Some(actor) = &actor {
            if self.host.q3_state_is_foreign(actor) {
                panic!("Selected Q3 source returned a foreign arsenal");
            }
        }
        q3_source_weapon(&*self.host, actor.as_ref())
    }

    /// `sourceWeaponState(client)`: the source phase mapped through
    /// the four `WeaponState` values, crashing closed on a foreign
    /// arsenal or an invalid phase.
    pub fn source_weapon_state(&self, client: i32) -> Result<i32, String> {
        let actor = q3_bot_actor_for_client(&*self.host, &*self.actor_for_client, client);
        if let Some(actor) = &actor {
            if self.host.q3_state_is_foreign(actor) {
                return Err("Selected Q3 source returned a foreign arsenal".to_string());
            }
        }
        q3_source_weapon_state(&*self.host, actor.as_ref())
    }

    /// `actorsForHandle` contents for `botKnowledgePersistence`
    /// checkpoints.
    pub fn persistence_snapshot(&self) -> Vec<(i64, ActorId)> {
        actors_snapshot(&self.actors_for_handle.borrow())
    }

    /// Restore `actorsForHandle` (see [`actors_restore`]).
    pub fn restore_actors(&self, entries: Vec<(i64, ActorId)>) {
        let mut actors = self.actors_for_handle.borrow_mut();
        actors_restore(&mut actors, entries);
    }

    /// `bot_arsenal_binding` descriptor for this binding.
    pub fn binding(&self) -> BotArsenalBinding {
        BotArsenalBinding {
            source: BotArsenalSource::Q3,
            uncovered_weapons: self.uncovered_weapons.clone(),
        }
    }

    /// `botKnowledgePersistence("q3", actorsForHandle).checkpoint()`:
    /// the `actorsForHandle` map as a `BotKnowledgeCheckpoint`.
    pub fn checkpoint(&self) -> BotKnowledgeCheckpoint {
        bot_knowledge_persistence(BotKnowledgeSource::Q3, self.persistence_snapshot()).checkpoint()
    }

    /// `botKnowledgePersistence("q3", actorsForHandle).restoreCheckpoint`:
    /// validates the save value through the checkpoint module
    /// (version/source literals, duplicate-handle checks,
    /// caller-remapped handles) and restores the result into
    /// `actorsForHandle`.
    pub fn restore_checkpoint(
        &self,
        value: &Value,
        actor: &dyn Fn(&SavedActorId) -> ActorId,
        weapon_handle: &dyn Fn(i64) -> i64,
    ) -> Result<(), SaveFormatError> {
        let mut persistence = bot_knowledge_persistence(BotKnowledgeSource::Q3, Vec::new());
        persistence.restore_checkpoint(value, actor, weapon_handle)?;
        let checkpoint = persistence.checkpoint();
        self.restore_actors(
            checkpoint
                .actors
                .into_iter()
                .map(|entry| (entry.handle, actor(&entry.actor)))
                .collect(),
        );
        Ok(())
    }
}

/// `createQ3BotKnowledge({ simulation, actorForClient })`.
/// Fails closed with "Q3 bot weapon knowledge requires an actual
/// selected Q3 arsenal" when the selected Q3 source is absent.
pub fn create_q3_bot_knowledge<H: Q3KnowledgeHost + 'static>(
    host: Rc<H>,
    actor_for_client: impl Fn(i32) -> Option<ActorId> + 'static,
) -> Result<Q3BotKnowledge<H>, String> {
    if !host.q3_source_live() {
        return Err("Q3 bot weapon knowledge requires an actual selected Q3 arsenal".to_string());
    }
    let entries = q3_knowledge_items();
    let actors = Rc::new(RefCell::new(HashMap::new()));
    let provider_host = host.clone();
    let provider_actors = actors.clone();
    let provider_entries = entries.clone();
    let knowledge = create_bot_arsenal_knowledge(move |library, handle| {
        q3_candidates(
            &*provider_host,
            &provider_entries,
            &provider_actors.borrow(),
            library,
            handle,
        )
    });
    Ok(Q3BotKnowledge {
        entries,
        uncovered_weapons: Vec::new(),
        knowledge,
        host,
        actor_for_client: Box::new(actor_for_client),
        actors_for_handle: actors,
    })
}

/// Per-actor selected-Q3 state behind `Q3KnowledgeHost`
/// (`source.read(actor)`): the source weapon number and
/// `WeaponState` phase. Presence in the host map is
/// `source.has(actor)`; a present row with `WP_NONE` still counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Q3KnowledgeState {
    pub weapon: i32,
    pub phase: i32,
}

/// Concrete Q3 knowledge host: the live `SharedSimulation` reads
/// (`selectedQ3WeaponSource()` presence, `inventory.count`,
/// `combat.read`, `source.read(actor)` weapon/phase and foreign
/// kind) held as an owned snapshot. The composition layer refreshes
/// the maps from the selected Q3 arsenal and the shared inventory
/// (see `snapshot_inventory`).
pub struct Q3KnowledgeHostLive {
    inventory: HashMap<ActorId, HashMap<String, i64>>,
    live: bool,
    combat: HashMap<ActorId, CombatState>,
    states: HashMap<ActorId, Q3KnowledgeState>,
    foreign: HashSet<ActorId>,
}

impl Q3KnowledgeHostLive {
    /// Empty host: no source, no states.
    pub fn new() -> Self {
        Self {
            inventory: HashMap::new(),
            live: false,
            combat: HashMap::new(),
            states: HashMap::new(),
            foreign: HashSet::new(),
        }
    }

    /// `simulation.selectedQ3WeaponSource()` presence.
    pub fn set_live(&mut self, live: bool) {
        self.live = live;
    }

    /// `combat.read(actor)` snapshot.
    pub fn set_combat(&mut self, actor: ActorId, combat: CombatState) {
        self.combat.insert(actor, combat);
    }

    /// Drop the combat snapshot for one actor.
    pub fn remove_combat(&mut self, actor: &ActorId) {
        self.combat.remove(actor);
    }

    /// Insert or replace the source state for one actor
    /// (`source.has(actor)` becomes true).
    pub fn upsert_state(&mut self, actor: ActorId, state: Q3KnowledgeState) {
        self.states.insert(actor, state);
    }

    /// Drop the source state for one actor.
    pub fn remove_state(&mut self, actor: &ActorId) {
        self.states.remove(actor);
    }

    /// Mark one actor's selected state as a foreign (non-`q3`)
    /// arsenal, or clear the mark.
    pub fn set_foreign(&mut self, actor: ActorId, foreign: bool) {
        if foreign {
            self.foreign.insert(actor);
        } else {
            self.foreign.remove(&actor);
        }
    }

    /// One `inventory.count` snapshot cell.
    pub fn set_inventory_count(&mut self, actor: ActorId, item: &str, count: i64) {
        self.inventory
            .entry(actor)
            .or_default()
            .insert(item.to_string(), count);
    }

    /// Refresh one actor's inventory snapshot from the live table.
    pub fn snapshot_inventory(&mut self, actor: ActorId, table: &SharedInventoryTable) {
        let counts = snapshot_counts(table, &actor);
        self.inventory.insert(actor, counts);
    }
}

impl Q3KnowledgeHost for Q3KnowledgeHostLive {
    fn q3_source_live(&self) -> bool {
        self.live
    }

    fn inventory_count(&self, actor: &ActorId, item: &str) -> i64 {
        self.inventory
            .get(actor)
            .and_then(|counts| counts.get(item).copied())
            .unwrap_or(0)
    }

    fn source_weapon(&self, actor: &ActorId) -> Option<i32> {
        self.states.get(actor).map(|state| state.weapon)
    }

    fn source_weapon_phase(&self, actor: &ActorId) -> Option<i32> {
        self.states.get(actor).map(|state| state.phase)
    }

    fn combat(&self, actor: &ActorId) -> Option<CombatState> {
        self.combat.get(actor).cloned()
    }

    fn q3_state_is_foreign(&self, actor: &ActorId) -> bool {
        self.foreign.contains(actor)
    }
}
