// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 source runtime: guest records, engine admission and the frame
//! loop.
//! Ports `src/app/bootstrap/simulation/q3/guest-records.ts`
//! (`Q3GuestRecords`) and the engine-admission / frame-loop core of
//! `src/app/bootstrap/simulation/q3/runtime.ts` (`Q3SourceRuntime`):
//! admission (connect/begin/disconnect), load/close lifecycle,
//! session carry, restart compatibility and bot+run-frame delegation
//! over the [`crate::q3_engine::Q3QvmEngine`].
//!
//! The native content systems of runtime.ts (combat bridge, missiles,
//! teams, match, arenas, spawns, save graph) live in the quake-content
//! kernels and are not composed here: that composition is cross-crate
//! remainder, recorded as such in the worker handoff.
//!
//! Rust adaptations vs TS:
//! - Guest entity/player memory views have no Rust seam: `QvmGameData`
//!   carries counts and strides only, so `body`/`player`/
//!   `set_player_view_roll` and the `writePlayerVelocity` writer are not
//!   ported. [`Q3GuestRecords`] gates slots on the located counts and
//!   reads entity state from caller-refreshed [`Q3GuestSpatialEntity`]
//!   snapshots (see [`Q3GuestRecords::set_entity_snapshot`]).
//! - Shared body binding has no Rust seam (there is no `SharedBodyTable`
//!   in quake-world): `bind`/body `link`/`unlink` and the
//!   `host.collision` sink arrive as the `link_slot` collision callback,
//!   never as a body write. BSP box-leaf enumeration has no
//!   `Q3GuestScene` seam, so `link_slot` takes its leaf list from the
//!   caller and [`derive_q3_visibility`] holds the exact areanum/cluster
//!   derivation.
//! - `SharedSceneQueries` has no `SessionActorRegistry::onRelease`
//!   observer in Rust, so release is explicit (`release_client`,
//!   `close`) instead of callback-driven.
//! - All TS `*Async` entry points collapse to synchronous methods.
//! - `derive_q3_visibility` takes leaf area/cluster closures adapted
//!   from `Q3GuestScene` by `link_slot`; the empty-leaf case (which TS
//!   records before its early return) never invokes them.

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::{ActorId, OwnedActor, ProviderId, SessionId};
use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_core::cvars::CvarFlag;
use quake_core::numeric::native_atoi;
use quake_world::collision2::CollisionFamily;
use quake_world::registry::SessionActorRegistry;
use quake_world::spatial::{ActorCollision, ActorCollisionShape, CollisionRole, Q3Owner};
use serde_json::{json, Value};

use crate::q3_engine::{Q3GameEngine, Q3GuestCheckpoint, Q3QvmEngine};
use crate::q3_guest_spatial::{Q3GuestScene, Q3GuestSpatialEntity, Q3GuestSpatialEntityModel, Q3GuestVisibility};
use crate::q3_source_events::{PlayerEventSequence, Q3SourceEntityEvent, Q3SourcePlayerEvent};
use quake_guest::qvm_entity_record::QvmEntityState;
use quake_guest::qvm_import::AbiProfile;
use quake_guest::qvm_player_events::{prune_predictable, reset_cursor, PlayerEventCursor};
use quake_guest::qvm_player_record::{qvm_player_state_bytes, QvmPlayerState};
use quake_guest::qvm_user_command::QvmAbiProfile;
use crate::q3_guest_spatial::Q3GuestRecords as GuestRecordsTrait;
use crate::q3_server_game::{q3_session_carry_kind, q3_session_carry_slot, q3_source_options_valid, Q3SourceOptions};
use crate::q3_server_state::Q3ServerState;

/// `MAX_GENTITIES` world slot in guest-records.ts: world and none slots
/// cannot own shared actors.
pub const Q3_WORLD_SLOT: i32 = 1022;
/// None slot in guest-records.ts (no actor).
pub const Q3_NONE_SLOT: i32 = 1023;

/// `Q3VisibilityBindings["link"]` in guest-records.ts: the visibility
/// record `link()` derives and checkpoints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3VisibilityLink {
    pub areanum: i32,
    pub areanum2: i32,
    pub clusters: Vec<i32>,
    pub last_cluster: i32,
}

/// What `link_slot` derives that TS writes into shared entity state
/// (`absmin`/`absmax`/`solid`/`linkcount` in guest memory). Callers with
/// a memory view apply it; the visibility record is kept in-crate.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3LinkResult {
    pub visibility: Q3VisibilityLink,
    pub absmin: Vec3,
    pub absmax: Vec3,
    pub solid: i32,
    pub link_count: i32,
}

/// `radiusFromBounds` in TS core/math.ts (exact port).
pub fn radius_from_bounds(bounds: &Bounds) -> f32 {
    let corner_x = bounds.min.x.abs().max(bounds.max.x.abs());
    let corner_y = bounds.min.y.abs().max(bounds.max.y.abs());
    let corner_z = bounds.min.z.abs().max(bounds.max.z.abs());
    (corner_x * corner_x + corner_y * corner_y + corner_z * corner_z).sqrt()
}

/// `sharedEntity.s.solid` derivation in guest-records.ts `link()` (exact
/// port): inline models are always solid; otherwise the contents mask
/// and the clamped size bytes decide.
pub fn shared_solid(entity: &Q3GuestSpatialEntity) -> i32 {
    let byte = |value: f32| -> i32 { (value.trunc() as i32).clamp(1, 255) };
    match &entity.model {
        Q3GuestSpatialEntityModel::Inline { .. } => 0x00ff_ffff,
        _ if (entity.contents & (1 | 0x0200_0000)) == 0 => 0,
        _ => (byte(entity.maxs.z + 32.0) << 16) | (byte(-entity.mins.z) << 8) | byte(entity.maxs.x),
    }
}

/// The areanum/cluster derivation in guest-records.ts `link()` (exact
/// port of the leaf loops): pairs the first two distinct areas and
/// collects clusters up to the 16-entry cap, leaving `last_cluster`
/// from the last leaf only when the cap is hit.
pub fn derive_q3_visibility(
    leaves: &[i32],
    last_leaf: i32,
    leaf_area: &dyn Fn(i32) -> i32,
    leaf_cluster: &dyn Fn(i32) -> i32,
) -> Q3VisibilityLink {
    let mut areanum = -1;
    let mut areanum2 = -1;
    for &leaf in leaves {
        let area = leaf_area(leaf);
        if area == -1 {
            continue;
        }
        if areanum != -1 && areanum != area {
            areanum2 = area;
        } else {
            areanum = area;
        }
    }
    let mut clusters: Vec<i32> = Vec::new();
    let mut last_cluster = 0;
    for &leaf in leaves {
        let cluster = leaf_cluster(leaf);
        if cluster == -1 {
            continue;
        }
        clusters.push(cluster);
        if clusters.len() == 16 {
            last_cluster = leaf_cluster(last_leaf);
            break;
        }
    }
    Q3VisibilityLink { areanum, areanum2, clusters, last_cluster }
}

/// VM slots are the shared-actor identities (guest-records.ts).
pub struct Q3GuestRecords {
    provider: ProviderId,
    client_count: i32,
    entity_count: i32,
    actors: HashMap<i32, OwnedActor>,
    foreign: HashSet<i32>,
    links: HashMap<i32, Q3VisibilityLink>,
    link_counts: HashMap<i32, i32>,
    entities: HashMap<i32, Q3GuestSpatialEntity>,
    retired_inputs: HashSet<i32>,
    input_motion: HashSet<i32>,
    closed: bool,
}

/// `invalid source actor or visibility binding` (guest-records.ts
/// restore failure).
fn invalid_binding() -> String {
    "invalid source actor or visibility binding".to_string()
}

impl Q3GuestRecords {
    /// `new Q3GuestRecords(data, host)`: the located `QvmGameData`
    /// counts gate every slot, the provider names the source binding.
    pub fn new(provider: ProviderId, client_count: i32, entity_count: i32) -> Self {
        Self {
            provider,
            client_count,
            entity_count,
            actors: HashMap::new(),
            foreign: HashSet::new(),
            links: HashMap::new(),
            link_counts: HashMap::new(),
            entities: HashMap::new(),
            retired_inputs: HashSet::new(),
            input_motion: HashSet::new(),
            closed: false,
        }
    }

    /// `entity(slot)` retired gate.
    fn entity_gate(&self, slot: i32) -> Result<(), String> {
        if self.closed {
            return Err("Q3 guest records are retired".to_string());
        }
        if slot < 0 || slot >= self.entity_count {
            return Err("Entity slot is outside located game data".to_string());
        }
        Ok(())
    }

    /// `player(slot)` retired gate.
    fn player_gate(&self, slot: i32) -> Result<(), String> {
        if self.closed {
            return Err("Q3 guest records are retired".to_string());
        }
        if slot < 0 || slot >= self.client_count {
            return Err("Client slot is outside configured game data".to_string());
        }
        Ok(())
    }

    /// Number of bound guest slots (foreign proxies included).
    pub fn actor_count(&self) -> usize {
        self.actors.len()
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// `actor(slot)`: allocate and bind the shared actor for a VM slot.
    pub fn actor(&mut self, registry: &mut SessionActorRegistry, slot: i32) -> Result<OwnedActor, String> {
        self.entity_gate(slot)?;
        if self.retired_inputs.contains(&slot) {
            return Err("Q3 input client is retiring".to_string());
        }
        if slot >= Q3_WORLD_SLOT {
            return Err("Q3 world and none slots cannot own shared actors".to_string());
        }
        if let Some(current) = self.actors.get(&slot) {
            registry.assert_owned(current).map_err(|e| e.to_string())?;
            return Ok(current.clone());
        }
        let actor = registry.allocate_at_source(&self.provider, slot as u32, "q3:guest-slot");
        self.actors.insert(slot, actor.clone());
        Ok(actor)
    }

    /// `registerForeign(slot, actor)`: project a shared actor into a
    /// guest slot as a proxy entity. The actor's body stays owned by
    /// its source binding; the slot only lets guest traces address it.
    pub fn register_foreign(&mut self, registry: &SessionActorRegistry, slot: i32, actor: &OwnedActor) -> Result<(), String> {
        self.entity_gate(slot)?;
        if slot >= Q3_WORLD_SLOT || self.retired_inputs.contains(&slot) {
            return Err("Q3 foreign proxy slot cannot own a shared actor".to_string());
        }
        if self.actors.contains_key(&slot) {
            return Err("Q3 foreign proxy slot is occupied".to_string());
        }
        let matches = registry
            .source_of(actor.id())
            .is_some_and(|(provider, bound)| provider == self.provider && bound == slot as u32);
        if !matches {
            return Err("Q3 foreign proxy actor has no matching source binding".to_string());
        }
        self.actors.insert(slot, actor.clone());
        self.foreign.insert(slot);
        Ok(())
    }

    /// Refresh the entity snapshot `link_slot`/`collision` read, the
    /// in-crate stand-in for a guest memory view.
    pub fn set_entity_snapshot(&mut self, slot: i32, entity: Q3GuestSpatialEntity) {
        self.entities.insert(slot, entity);
    }

    /// `collision(slot)` (exact port): the shared scene collision for
    /// a guest entity. `owner_number` is `sharedEntity.r.ownerNum`,
    /// which has no Rust memory view and is passed by the caller.
    pub fn collision(&self, slot: i32, entity: &Q3GuestSpatialEntity, owner_number: i32) -> ActorCollision {
        let shape = match &entity.model {
            Q3GuestSpatialEntityModel::Inline { index } => ActorCollisionShape::Model(*index as u32),
            Q3GuestSpatialEntityModel::Capsule => ActorCollisionShape::Capsule,
            Q3GuestSpatialEntityModel::Box => ActorCollisionShape::Box,
        };
        ActorCollision {
            family: CollisionFamily::Q3,
            shape,
            contents: entity.contents,
            owner: self.actors.get(&owner_number).map(|actor| actor.id().clone()),
            q3_owner: Some(Q3Owner { entity_number: slot, owner_number }),
            role: CollisionRole::Solid,
            monster: false,
            dead_monster: false,
            q1_corpse: false,
        }
    }

    /// `slot(actor)` (exact port): the VM slot of a shared actor, or
    /// `None` when it has no binding here.
    pub fn slot(&self, registry: &SessionActorRegistry, actor: &ActorId) -> Option<i32> {
        if self.closed {
            return None;
        }
        let (provider, slot) = registry.source_of(actor)?;
        if provider != self.provider {
            return None;
        }
        let bound = self.actors.get(&(slot as i32))?;
        if bound.id().equals(actor) {
            Some(slot as i32)
        } else {
            None
        }
    }

    /// `requireSlot(actor)`: `slot` or an error.
    pub fn require_slot(&self, registry: &SessionActorRegistry, actor: &ActorId) -> Result<i32, String> {
        self.slot(registry, actor).ok_or_else(|| "Shared actor has no Q3 guest slot".to_string())
    }

    /// `reference(slot)`: the actor id for a VM slot, allocating the
    /// binding like TS `actor(slot)` does. `Ok(None)` for out-of-range
    /// and retiring slots; other allocation failures propagate.
    pub fn reference(&mut self, registry: &mut SessionActorRegistry, slot: i32) -> Result<Option<ActorId>, String> {
        if slot < 0 || slot >= Q3_WORLD_SLOT || self.retired_inputs.contains(&slot) {
            return Ok(None);
        }
        let actor = self.actor(registry, slot)?;
        Ok(Some(actor.id().clone()))
    }

    /// `link(slot)` (exact port of the derivation): solid, absolute
    /// bounds, visibility and the collision sink. `leaves`/`last_leaf`
    /// are the caller's BSP box leaves (no `Q3GuestScene` box seam
    /// exists); `owner_number` is `sharedEntity.r.ownerNum`. Returns
    /// `Ok(None)` for a retiring input client (unlinked, like TS).
    pub fn link_slot(
        &mut self,
        registry: &mut SessionActorRegistry,
        slot: i32,
        entity: &Q3GuestSpatialEntity,
        leaves: &[i32],
        last_leaf: i32,
        scene: &dyn Q3GuestScene,
        owner_number: i32,
        collision: &mut dyn FnMut(ActorCollision),
    ) -> Result<Option<Q3LinkResult>, String> {
        if self.retired_inputs.contains(&slot) {
            self.links.remove(&slot);
            return Ok(None);
        }
        self.actor(registry, slot)?;
        let solid = shared_solid(entity);
        let angles = entity.current_angles;
        let origin = entity.current_origin;
        let rotated = matches!(&entity.model, Q3GuestSpatialEntityModel::Inline { .. })
            && (angles.x != 0.0 || angles.y != 0.0 || angles.z != 0.0);
        let radius = if rotated {
            radius_from_bounds(&Bounds { min: entity.mins, max: entity.maxs })
        } else {
            0.0
        };
        let extent = vec3(radius, radius, radius);
        let epsilon = vec3(1.0, 1.0, 1.0);
        let (absmin, absmax) = if rotated {
            (
                vec3(origin.x - extent.x - epsilon.x, origin.y - extent.y - epsilon.y, origin.z - extent.z - epsilon.z),
                vec3(origin.x + extent.x + epsilon.x, origin.y + extent.y + epsilon.y, origin.z + extent.z + epsilon.z),
            )
        } else {
            (
                vec3(origin.x + entity.mins.x - epsilon.x, origin.y + entity.mins.y - epsilon.y, origin.z + entity.mins.z - epsilon.z),
                vec3(origin.x + entity.maxs.x + epsilon.x, origin.y + entity.maxs.y + epsilon.y, origin.z + entity.maxs.z + epsilon.z),
            )
        };
        let visibility = derive_q3_visibility(leaves, last_leaf, &|leaf| scene.leaf_area(leaf), &|leaf| scene.leaf_cluster(leaf));
        self.links.insert(slot, visibility.clone());
        let link_count = self.link_counts.get(&slot).copied().unwrap_or(0);
        // TS records the visibility link, then returns before the
        // collision dispatch when the box found no leaves.
        if leaves.is_empty() {
            return Ok(Some(Q3LinkResult { visibility, absmin, absmax, solid, link_count }));
        }
        collision(self.collision(slot, entity, owner_number));
        let next = link_count.wrapping_add(1);
        self.link_counts.insert(slot, next);
        Ok(Some(Q3LinkResult { visibility, absmin, absmax, solid, link_count: next }))
    }

    /// `unlink(slot)`: drop the visibility record. The `linked` flag
    /// itself lives in guest memory and stays with the caller.
    pub fn unlink(&mut self, slot: i32) {
        self.links.remove(&slot);
    }

    /// `visibility(slot)`: the stored link record, if any.
    pub fn visibility(&self, slot: i32) -> Option<Q3VisibilityLink> {
        self.links.get(&slot).cloned()
    }

    /// `SV_SetBrushModel` name gate + snapshot write (exact port of the
    /// validation; the world link after it is a separate `link_slot`).
    pub fn set_brush_model_named(&mut self, slot: i32, name: &str, bounds: Bounds) -> Result<(), String> {
        if !name.starts_with('*') {
            return Err(format!("SV_SetBrushModel: {name} is not a brush model"));
        }
        let index = native_atoi(&name[1..]);
        self.set_brush_model(slot, index, bounds);
        Ok(())
    }

    /// `setBrushModel(slot, index, bounds)`: snapshot write shared with
    /// the `Q3GuestRecords` spatial trait.
    pub fn set_brush_model(&mut self, slot: i32, index: i32, bounds: Bounds) {
        let entry = self.entities.entry(slot).or_insert_with(|| Q3GuestSpatialEntity {
            model: Q3GuestSpatialEntityModel::Box,
            mins: vec3(0.0, 0.0, 0.0),
            maxs: vec3(0.0, 0.0, 0.0),
            contents: 0,
            current_origin: vec3(0.0, 0.0, 0.0),
            current_angles: vec3(0.0, 0.0, 0.0),
            origin: vec3(0.0, 0.0, 0.0),
            angles: vec3(0.0, 0.0, 0.0),
        });
        entry.model = Q3GuestSpatialEntityModel::Inline { index };
        entry.mins = bounds.min;
        entry.maxs = bounds.max;
        entry.contents = -1;
    }

    /// `captureCheckpoint` (exact port of the shape): foreign proxies
    /// are projections and are rebuilt on restore, so they are skipped.
    pub fn capture_checkpoint(&self) -> Result<Value, String> {
        if self.closed {
            return Err("Q3 guest records are retired".to_string());
        }
        if !self.retired_inputs.is_empty() || !self.input_motion.is_empty() {
            return Err("Q3 input must finish before checkpoint".to_string());
        }
        let mut slots: Vec<i32> = self.actors.keys().copied().collect();
        slots.sort_unstable();
        let mut entries = Vec::new();
        for slot in slots {
            if self.foreign.contains(&slot) {
                continue;
            }
            let actor = &self.actors[&slot];
            let id = actor.id();
            let visibility = match self.links.get(&slot) {
                None => Value::Null,
                Some(link) => json!({
                    "areanum": link.areanum,
                    "areanum2": link.areanum2,
                    "clusters": link.clusters,
                    "lastCluster": link.last_cluster,
                }),
            };
            entries.push(json!({
                "slot": slot,
                "actor": { "slot": id.slot() as i64, "generation": id.generation() as i64 },
                "visibility": visibility,
            }));
        }
        Ok(Value::Array(entries))
    }

    /// `restoreCheckpoint` (exact port of the validation): requires a
    /// fresh candidate; every entry must resolve to its live source
    /// binding. The TS owned-count completeness check needs registry
    /// enumeration, which quake-world does not expose; the per-entry
    /// source checks below stand in for it.
    pub fn restore_checkpoint(&mut self, registry: &mut SessionActorRegistry, value: &Value) -> Result<(), String> {
        if self.closed || !self.actors.is_empty() {
            return Err("Q3 guest records restore requires a fresh candidate".to_string());
        }
        let invalid = invalid_binding;
        let entries = value.as_array().ok_or_else(invalid)?;
        let mut seen_slots: HashSet<i64> = HashSet::new();
        let mut seen_actors: HashSet<(u32, u32)> = HashSet::new();
        let mut bindings: Vec<(i32, OwnedActor, Option<Q3VisibilityLink>)> = Vec::new();
        for entry in entries {
            let slot = entry.get("slot").and_then(Value::as_i64).ok_or_else(invalid)?;
            let actor_value = entry.get("actor").ok_or_else(invalid)?;
            let saved_slot = actor_value.get("slot").and_then(Value::as_i64).ok_or_else(invalid)?;
            let saved_generation = actor_value.get("generation").and_then(Value::as_i64).ok_or_else(invalid)?;
            if saved_slot < 0 || saved_generation < 0 {
                return Err(invalid());
            }
            let visibility = match entry.get("visibility") {
                None | Some(Value::Null) => None,
                Some(v) => {
                    let areanum = v.get("areanum").and_then(Value::as_i64).ok_or_else(invalid)?;
                    let areanum2 = v.get("areanum2").and_then(Value::as_i64).ok_or_else(invalid)?;
                    let clusters = v
                        .get("clusters")
                        .and_then(Value::as_array)
                        .ok_or_else(invalid)?
                        .iter()
                        .map(|c| c.as_i64().ok_or_else(invalid).map(|n| n as i32))
                        .collect::<Result<Vec<i32>, String>>()?;
                    let last_cluster = v.get("lastCluster").and_then(Value::as_i64).ok_or_else(invalid)?;
                    Some(Q3VisibilityLink { areanum: areanum as i32, areanum2: areanum2 as i32, clusters, last_cluster: last_cluster as i32 })
                }
            };
            if let Some(link) = &visibility {
                if link.clusters.len() > 16 {
                    return Err(invalid());
                }
            }
            self.entity_gate(slot as i32).map_err(|_| invalid())?;
            let owned = registry.resolve_saved(saved_slot as u32, saved_generation as u32).ok_or_else(invalid)?;
            let at_source = registry.at_source(&self.provider, slot as u32);
            let source_ok = matches!(at_source, Some(ref id) if id.equals(owned.id()));
            if slot >= i64::from(Q3_WORLD_SLOT)
                || !seen_slots.insert(slot)
                || !seen_actors.insert((saved_slot as u32, saved_generation as u32))
                || owned.owner() != self.provider.as_str()
                || !source_ok
            {
                return Err(invalid());
            }
            bindings.push((slot as i32, owned, visibility));
        }
        for (slot, owned, visibility) in bindings {
            self.actors.insert(slot, owned);
            if let Some(link) = visibility {
                self.links.insert(slot, link);
            }
        }
        Ok(())
    }

    /// `releaseClient(slot)`: unlink and release the slot's actor.
    pub fn release_client(&mut self, registry: &mut SessionActorRegistry, slot: i32) -> Result<(), String> {
        self.player_gate(slot)?;
        if slot < self.entity_count {
            self.unlink(slot);
        }
        if let Some(actor) = self.actors.remove(&slot) {
            self.foreign.remove(&slot);
            self.links.remove(&slot);
            registry.release(&actor);
        }
        Ok(())
    }

    /// `retireInputClient(slot)`: mark retiring and unlink.
    pub fn retire_input_client(&mut self, slot: i32) {
        self.retired_inputs.insert(slot);
        self.unlink(slot);
    }

    /// `finishInputRetirement(slot)`.
    pub fn finish_input_retirement(&mut self, slot: i32) {
        self.retired_inputs.remove(&slot);
    }

    /// `isInputRetired(slot)`.
    pub fn is_input_retired(&self, slot: i32) -> bool {
        self.retired_inputs.contains(&slot)
    }

    /// `withInputMotion(slot, run)` (synchronous port): mark the slot
    /// as input-driven for the duration of the closure.
    pub fn with_input_motion<T>(&mut self, slot: i32, run: impl FnOnce(&mut Self) -> T) -> T {
        self.input_motion.insert(slot);
        let result = run(self);
        self.input_motion.remove(&slot);
        result
    }

    /// `close()`: release every bound actor.
    pub fn close(&mut self, registry: &mut SessionActorRegistry) {
        if self.closed {
            return;
        }
        let actors: Vec<(i32, OwnedActor)> = self.actors.drain().collect();
        for (_, actor) in actors {
            registry.release(&actor);
        }
        self.foreign.clear();
        self.links.clear();
        self.link_counts.clear();
        self.closed = true;
    }
}

/// `Q3GuestRecords` trait seam (guest-spatial.ts): lookup-only
/// adaptations of the guest-records behavior. `reference` cannot
/// allocate through `&self` (use [`Q3GuestRecords::reference`] with the
/// registry for the allocating TS behavior) and `link` records the
/// empty-BSP visibility, exactly as TS does before its no-leaves early
/// return (use [`Q3GuestRecords::link_slot`] with real leaves).
impl GuestRecordsTrait for Q3GuestRecords {
    fn reference(&self, entity_num: i32) -> Option<ActorId> {
        self.actors.get(&entity_num).map(|actor| actor.id().clone())
    }

    fn require_slot(&self, actor: &ActorId) -> i32 {
        for (slot, owned) in &self.actors {
            if owned.id().equals(actor) {
                return *slot;
            }
        }
        panic!("Shared actor has no Q3 guest slot");
    }

    fn entity(&self, slot: i32) -> Q3GuestSpatialEntity {
        if self.closed {
            panic!("Q3 guest records are retired");
        }
        if slot < 0 || slot >= self.entity_count {
            panic!("Entity slot is outside located game data");
        }
        self.entities
            .get(&slot)
            .cloned()
            .expect("Q3 guest entity snapshot is not installed; refresh from game data")
    }

    fn set_brush_model(&mut self, slot: i32, index: i32, bounds: Bounds) {
        Q3GuestRecords::set_brush_model(self, slot, index, bounds);
    }

    fn link(&mut self, slot: i32) {
        // Enforce the same gates as the inherent path; the visibility
        // record is stored before the empty-leaf early return, exactly
        // as TS stores it (no collision dispatch, no linkcount bump).
        let _ = self.entity(slot);
        let visibility = derive_q3_visibility(&[], 0, &|_| -1, &|_| -1);
        self.links.insert(slot, visibility);
    }

    fn unlink(&mut self, slot: i32) {
        Q3GuestRecords::unlink(self, slot);
    }

    fn visibility(&self, slot: i32) -> Option<Q3GuestVisibility> {
        self.links.get(&slot).map(|link| Q3GuestVisibility { areanum: link.areanum, areanum2: link.areanum2 })
    }
}

/// `Q3ClientAdmissionDenied` in runtime.ts: the module refused the
/// client and the runtime surfaces the denial text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3ClientAdmissionDenied(pub String);

impl std::fmt::Display for Q3ClientAdmissionDenied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for Q3ClientAdmissionDenied {}

/// `restartCompatibility()` in runtime.ts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3RestartCompatibility {
    Compatible,
    GameTypeChanged,
    ClientCapacityChanged,
}

impl Q3RestartCompatibility {
    pub fn as_str(&self) -> &'static str {
        match self {
            Q3RestartCompatibility::Compatible => "compatible",
            Q3RestartCompatibility::GameTypeChanged => "game-type-changed",
            Q3RestartCompatibility::ClientCapacityChanged => "client-capacity-changed",
        }
    }
}

/// One carried client in `Q3SourceSessionCarry` (types.ts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3SourceSessionClient {
    pub slot: i32,
    pub session: String,
    pub userinfo: String,
}

/// `Q3SourceSessionCarry` in types.ts: g_session.c's seven source
/// fields survive maps; scores, health and weapons are new-level state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3SourceSessionCarry {
    pub kind: String,
    pub world: String,
    pub clients: Vec<Q3SourceSessionClient>,
}

/// `ET_EVENTS` in `content/q3/base/shared/definitions.ts`: entity
/// types at or above this base carry the event in `eType` itself.
pub const Q3_ET_EVENTS: i32 = 13;

/// `publishEvents()` event split in `q3/runtime.ts`: an entity type at
/// or above `ET_EVENTS` carries the event as `eType - ET_EVENTS`,
/// otherwise the explicit `event` word is the event.
pub fn entity_event_number(e_type: i32, event: i32) -> i32 {
    if e_type >= Q3_ET_EVENTS {
        e_type - Q3_ET_EVENTS
    } else {
        event
    }
}

/// The `sound` leg of `Q3SourceEvent` (`q3/host.ts`): a guest sound
/// publication with the originating actor, position, velocity, the
/// registered sound path, channel, volume and loop flag.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3GuestSoundEvent {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub path: String,
    pub channel: i32,
    pub volume: f64,
    pub loop_sound: bool,
}

impl Q3GuestSoundEvent {
    pub fn kind() -> &'static str {
        "sound"
    }
}

/// One guest publication for the Q3 source event stream: the
/// `sound` / `entity-event` / `player-event` legs of `Q3SourceEvent`
/// (`q3/host.ts`, populated by `publishEvents()` in `q3/runtime.ts`
/// and `publish()` in `compat/qvm/mod-player-events.ts`). Each maps
/// onto the matching `Q3SourceEvent` leg once the host enum carries
/// those variants (Wire-step wiring).
#[derive(Clone, Debug, PartialEq)]
pub enum Q3GuestEvent {
    Sound(Q3GuestSoundEvent),
    Entity(Q3SourceEntityEvent),
    Player(Q3SourcePlayerEvent),
}

impl Q3GuestEvent {
    pub fn kind(&self) -> &'static str {
        match self {
            Q3GuestEvent::Sound(_) => Q3GuestSoundEvent::kind(),
            Q3GuestEvent::Entity(_) => Q3SourceEntityEvent::kind(),
            Q3GuestEvent::Player(_) => Q3SourcePlayerEvent::kind(),
        }
    }
}

/// The guest publication queue: the sound / entity / player event
/// legs of `Q3SourceEvent`, produced from bound guest states.
/// `Q3SourceRuntime` delegates to this publisher; the sound-index
/// registry is the runtime's (engine `S_REGISTER_SOUND` writes) and is
/// passed in, as are the guest records actor bindings gate on.
#[derive(Clone, Debug, Default)]
pub struct Q3GuestPublisher {
    guest_events: Vec<Q3GuestEvent>,
    published_events: HashMap<i32, (i32, i32)>,
    player_cursors: HashMap<i32, PlayerEventCursor>,
    player_event_order: i64,
}

impl Q3GuestPublisher {
    pub fn new() -> Self {
        Self::default()
    }

    /// The `sound` leg: queue one guest sound publication for a bound
    /// entity slot. The sound index resolves through the sound-path
    /// registry; an unregistered index publishes nothing. The actor
    /// binds through the guest records (unbound slots publish
    /// nothing).
    pub fn note_sound_index(
        &mut self,
        records: &Q3GuestRecords,
        sound_paths: &HashMap<i32, String>,
        slot: i32,
        index: i32,
        origin: [f64; 3],
        velocity: [f64; 3],
        channel: i32,
        volume: f64,
        loop_sound: bool,
    ) -> bool {
        let path = match sound_paths.get(&index) {
            Some(path) => path.clone(),
            None => return false,
        };
        let actor = match GuestRecordsTrait::reference(records, slot) {
            Some(actor) => actor,
            None => return false,
        };
        self.guest_events.push(Q3GuestEvent::Sound(Q3GuestSoundEvent {
            actor_slot: actor.slot(),
            actor_generation: actor.generation(),
            origin,
            velocity,
            path,
            channel,
            volume,
            loop_sound,
        }));
        true
    }

    /// `publishEvents()` entity leg (`q3/runtime.ts`): queue the
    /// `entity-event` for one guest entity state when its event split
    /// is new. The split is `eType >= ET_EVENTS ? eType - ET_EVENTS :
    /// event`; event 0 publishes nothing; an unchanged
    /// `(event, time)` pair for the slot publishes nothing. The state
    /// `time` word stands in for the TS `eventTime` dedup key (the
    /// guest entity record carries `time` where the TS `GameEntity`
    /// carries `eventTime`).
    pub fn note_entity_state(
        &mut self,
        records: &Q3GuestRecords,
        slot: i32,
        state: &QvmEntityState,
        time_ms: f64,
    ) -> Option<Q3GuestEvent> {
        let event = entity_event_number(state.e_type, state.event);
        if event == 0 {
            return None;
        }
        if self.published_events.get(&slot) == Some(&(event, state.time)) {
            return None;
        }
        let actor = GuestRecordsTrait::reference(records, slot)?;
        self.published_events.insert(slot, (event, state.time));
        let published = Q3GuestEvent::Entity(Q3SourceEntityEvent {
            actor_slot: actor.slot(),
            actor_generation: actor.generation(),
            entity_number: slot,
            origin: [state.origin.x as f64, state.origin.y as f64, state.origin.z as f64],
            time: time_ms,
        });
        self.guest_events.push(published.clone());
        Some(published)
    }

    /// `publish()` player leg (`compat/qvm/mod-player-events.ts`):
    /// queue one `player-event` per changed external event plus up to
    /// two predictable events per player state, ordered by the
    /// publication ordinals. A slot with no bound actor is not live
    /// and publishes nothing. The `sequence` word moving backwards
    /// resets the cursor (wraparound / restore), dropping its
    /// predictable window; otherwise the window is pruned to 2 behind.
    pub fn note_player_states(
        &mut self,
        records: &Q3GuestRecords,
        states: &[(i32, QvmPlayerState)],
        time_ms: f64,
        abi_profile: &str,
        player_state_bytes: usize,
    ) -> Vec<Q3GuestEvent> {
        let mut published: Vec<Q3GuestEvent> = Vec::new();
        for (slot, ps) in states {
            let actor = match GuestRecordsTrait::reference(records, *slot) {
                Some(actor) => actor,
                None => continue,
            };
            let cursor = self.player_cursors.entry(*slot).or_insert_with(|| PlayerEventCursor {
                actor_slot: *slot as u32,
                actor_generation: actor.generation(),
                external: ps.external_event,
                external_time: ps.external_event_time_milliseconds,
                sequence: ps.event_sequence,
                observed_sequence: ps.event_sequence,
                external_order: None,
                predictable: Vec::new(),
            });
            // The sequence delta drives the predictable window;
            // `prune_predictable` advances the cursor, so it runs after
            // the delta is captured (the `publish()` tail re-assigns
            // the same sequence).
            let delta = ps.event_sequence - cursor.sequence;
            if delta < 0 {
                reset_cursor(cursor, ps.event_sequence);
            }
            let external = ps.external_event != 0
                && (ps.external_event != cursor.external
                    || ps.external_event_time_milliseconds != cursor.external_time);
            let count = 2.min(delta.max(0));
            if delta > 0 {
                prune_predictable(cursor, ps.event_sequence);
            }
            let mut pending: Vec<(i64, Q3GuestEvent)> = Vec::new();
            let origin = [ps.origin.x as f64, ps.origin.y as f64, ps.origin.z as f64];
            let base = |event: i32, parameter: i32, sequence: PlayerEventSequence| Q3GuestEvent::Player(Q3SourcePlayerEvent {
                actor_slot: actor.slot(),
                actor_generation: actor.generation(),
                abi_profile: abi_profile.to_string(),
                player_state_bytes,
                event,
                parameter,
                sequence,
                origin,
                time: time_ms,
            });
            if external {
                let order = self.player_event_order;
                self.player_event_order = self.player_event_order.wrapping_add(1);
                pending.push((order, base(ps.external_event, ps.external_event_parameter, PlayerEventSequence::External {
                    time: ps.external_event_time_milliseconds as f64,
                })));
            }
            for step in (1..=count).rev() {
                let sequence = ps.event_sequence - step;
                let index = (sequence & 1) as usize;
                let event = ps.events[index];
                if event == 0 {
                    continue;
                }
                let order = match cursor
                    .predictable
                    .iter()
                    .find(|entry| entry.sequence == sequence)
                    .map(|entry| entry.order)
                {
                    Some(order) => order,
                    None => {
                        let order = self.player_event_order;
                        self.player_event_order = self.player_event_order.wrapping_add(1);
                        order
                    }
                };
                pending.push((order, base(event, ps.event_parameters[index], PlayerEventSequence::Predictable { sequence: sequence as i64 })));
            }
            // End-of-publish cursor bookkeeping (`publish()` tail).
            cursor.external = ps.external_event;
            cursor.external_time = ps.external_event_time_milliseconds;
            cursor.sequence = ps.event_sequence;
            cursor.observed_sequence = ps.event_sequence;
            cursor.external_order = None;
            cursor.predictable.clear();
            pending.sort_by_key(|(order, _)| *order);
            for (_, event) in pending {
                self.guest_events.push(event.clone());
                published.push(event);
            }
        }
        published
    }

    /// Drain the queued guest publications (sound / entity / player),
    /// oldest first.
    pub fn drain(&mut self) -> Vec<Q3GuestEvent> {
        std::mem::take(&mut self.guest_events)
    }
}

/// Q3 source runtime: the guest engine ([`crate::q3_engine`]), the
/// [`Q3GuestRecords`] bindings and the [`Q3ServerState`] server state,
/// composed with admission and the frame loop. The native content
/// systems of runtime.ts are not composed here (cross-crate remainder).
pub struct Q3SourceRuntime<H: quake_guest::qvm_syscall_host::QvmSyscallHost> {
    product: String,
    max_clients: i64,
    seed: i64,
    provider: ProviderId,
    server_state: Q3ServerState,
    registry: SessionActorRegistry,
    engine: Option<Q3QvmEngine<H>>,
    records: Option<Q3GuestRecords>,
    loaded: bool,
    retired: bool,
    time_ms: i32,
    previous_time_ms: i32,
    frame_num: u64,
    tick_count: u64,
    frame_time: i32,
    loaded_game_type: Option<i32>,
    admitted: HashSet<i32>,
    carried_slots: HashSet<i32>,
    session_keys: HashMap<i32, String>,
    session_world: String,
    log_lines: Vec<String>,
    // Guest publication state for the sound/entity/player event legs
    // of `Q3SourceEvent`: the delegated publisher (queue, entity-event
    // dedup cursor, player-event cursors, publication ordinals) and
    // the engine sound-index → path registry.
    publisher: Q3GuestPublisher,
    sound_paths: HashMap<i32, String>,
}

impl<H: quake_guest::qvm_syscall_host::QvmSyscallHost> Q3SourceRuntime<H> {
    /// New-map construction (runtime.ts `mode: { kind: "new" }`).
    pub fn new(
        session: &SessionId,
        options: &Q3SourceOptions,
        map_name: &str,
        provider: ProviderId,
        registry: SessionActorRegistry,
    ) -> Result<Self, String> {
        Self::new_with_session_carry(session, options, map_name, provider, registry, None)
    }

    /// Construction with an optional session carry applied (runtime.ts
    /// `options.sessionCarry`): userinfo and carried slots land on the
    /// server state; only each slot's first admission is a reconnect.
    pub fn new_with_session_carry(
        session: &SessionId,
        options: &Q3SourceOptions,
        map_name: &str,
        provider: ProviderId,
        registry: SessionActorRegistry,
        carry: Option<Q3SourceSessionCarry>,
    ) -> Result<Self, String> {
        q3_source_options_valid(options)?;
        let mut server_state = Q3ServerState::new(session, options.max_clients, map_name);
        let _ = server_state.cvars.register("g_gametype", "0", CvarFlag::None.as_u32());
        let mut runtime = Self {
            product: options.product.clone(),
            max_clients: options.max_clients,
            seed: options.seed,
            provider,
            server_state,
            registry,
            engine: None,
            records: None,
            loaded: false,
            retired: false,
            time_ms: 0,
            previous_time_ms: 0,
            frame_num: 0,
            tick_count: 0,
            frame_time: 0,
            loaded_game_type: None,
            admitted: HashSet::new(),
            carried_slots: HashSet::new(),
            session_keys: HashMap::new(),
            session_world: String::new(),
            log_lines: Vec::new(),
            publisher: Q3GuestPublisher::new(),
            sound_paths: HashMap::new(),
        };
        if let Some(carry) = carry {
            if !q3_session_carry_kind(&carry.kind) {
                return Err("Q3 session carry kind is invalid".to_string());
            }
            runtime.session_world = carry.world;
            for client in &carry.clients {
                if !q3_session_carry_slot(i64::from(client.slot), options.max_clients) {
                    continue;
                }
                runtime.session_keys.insert(client.slot, client.session.clone());
                runtime.carried_slots.insert(client.slot);
                runtime.server_state.set_userinfo(client.slot, &client.userinfo);
            }
        }
        Ok(runtime)
    }

    pub fn product(&self) -> &str {
        &self.product
    }

    pub fn max_clients(&self) -> i64 {
        self.max_clients
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    pub fn is_retired(&self) -> bool {
        self.retired
    }

    pub fn tick_count(&self) -> u64 {
        self.tick_count
    }

    pub fn frame_time(&self) -> i32 {
        self.frame_time
    }

    pub fn has_engine(&self) -> bool {
        self.engine.is_some()
    }

    pub fn engine_active(&self) -> bool {
        self.engine.as_ref().is_some_and(|engine| engine.is_active())
    }

    pub fn records(&self) -> Option<&Q3GuestRecords> {
        self.records.as_ref()
    }

    pub fn server_state(&self) -> &Q3ServerState {
        &self.server_state
    }

    pub fn server_state_mut(&mut self) -> &mut Q3ServerState {
        &mut self.server_state
    }

    pub fn registry(&self) -> &SessionActorRegistry {
        &self.registry
    }

    /// Admitted (connected) client slots, ascending.
    pub fn admitted_clients(&self) -> Vec<i32> {
        let mut admitted: Vec<i32> = self.admitted.iter().copied().collect();
        admitted.sort_unstable();
        admitted
    }

    /// Log lines the runtime published (`InitGame` banner, etc.).
    pub fn log_lines(&self) -> &[String] {
        &self.log_lines
    }

    /// Current `g_gametype` cvar (settings snapshot, runtime.ts).
    pub fn game_type(&self) -> i32 {
        self.server_state.cvars.get("g_gametype").map(|read| read.integer_value).unwrap_or(0)
    }

    /// Install the qagame artifact, mirroring
    /// `SharedSimulation::install_qvm_artifact`: load as the qagame role
    /// with the modern ABI, then `GAME_INIT` at (0, 42, false).
    pub fn install_qvm_artifact(&mut self, host: H, qvm_bytes: &[u8]) -> Result<(), String> {
        if qvm_bytes.is_empty() {
            return Err("QVM artifact is empty".to_string());
        }
        let mut engine = Q3QvmEngine::load("qagame".to_string(), qvm_bytes, host)?;
        engine.initialize(0, 42, false).map_err(|e| format!("QVM GAME_INIT failed: {e}"))?;
        let client_count = engine.data_num_clients() as i32;
        let entity_count = engine.data_num_entities() as i32;
        self.engine = Some(engine);
        self.records = Some(Q3GuestRecords::new(self.provider.clone(), client_count, entity_count));
        Ok(())
    }

    /// Explicit `GAME_INIT(levelTime, randomSeed, restart)` over an
    /// installed engine (engine.ts `initializeAsync`).
    pub fn initialize(&mut self, level_time: i32, random_seed: i32, restart: bool) -> Result<(), String> {
        self.engine.as_mut().ok_or_else(|| "Q3 guest engine is not installed".to_string())?.initialize(level_time, random_seed, restart)
    }

    /// `load()`: the map is up. Spawning (content spawn entities) and
    /// `spawnReport` are cross-crate remainder; the engine admission
    /// surface and the `InitGame` banner are real here.
    pub fn load(&mut self) -> Result<(), String> {
        if self.retired || self.loaded {
            return Err("Q3 source map cannot spawn in its current construction mode".to_string());
        }
        if self.engine.is_none() {
            return Err("Q3 guest VM artifact is not loaded".to_string());
        }
        self.loaded = true;
        self.loaded_game_type = Some(self.game_type());
        self.log_lines.push(format!("{}\n", "-".repeat(60)));
        self.log_lines.push(format!("InitGame: {}\n", self.server_state.server_info()));
        self.server_state.refresh_server_info();
        Ok(())
    }

    fn check_client(&self, client: i32) -> Result<(), String> {
        if client < 0 || i64::from(client) >= self.max_clients {
            return Err("Q3 client is out of range".to_string());
        }
        Ok(())
    }

    /// `prepareClient(actor, client)`: the load gate before admission.
    /// Actor attachment to the content entity pool is content-bound;
    /// the load gate and the capacity check are real here.
    pub fn prepare_client(&self, client: i32) -> Result<(), String> {
        if !self.loaded {
            return Err("Q3 source map must be loaded before admitting players".to_string());
        }
        self.check_client(client)
    }

    /// Bind one guest entity slot to its shared actor
    /// (`Q3GuestRecords::actor`, the `prepareClient` attachment leg the
    /// event pipeline liveness-gates on). Returns the bound actor.
    pub fn bind_entity(&mut self, slot: i32) -> Result<OwnedActor, String> {
        let records = self
            .records
            .as_mut()
            .ok_or_else(|| "Q3 guest engine is not installed".to_string())?;
        let registry = &mut self.registry;
        records.actor(registry, slot)
    }

    /// Release one guest entity slot binding
    /// (`Q3GuestRecords::release_client`).
    pub fn release_entity(&mut self, slot: i32) -> Result<(), String> {
        let records = self
            .records
            .as_mut()
            .ok_or_else(|| "Q3 guest engine is not installed".to_string())?;
        let registry = &mut self.registry;
        records.release_client(registry, slot)
    }

    /// `admitPlayer(client)`: engine admission (connect + begin).
    /// Session-carry reconnect bookkeeping follows runtime.ts: only the
    /// first admission of a carried slot is a reconnect.
    pub fn admit_player(&mut self, client: i32) -> Result<(), Q3ClientAdmissionDenied> {
        self.prepare_client(client).map_err(|e| Q3ClientAdmissionDenied(e))?;
        let restored = self.carried_slots.remove(&client);
        let engine = self.engine.as_mut().ok_or_else(|| Q3ClientAdmissionDenied("Q3 guest engine is not installed".to_string()))?;
        match engine.client_connect(client, !restored, false) {
            Ok(None) => {}
            Ok(Some(reason)) => return Err(Q3ClientAdmissionDenied(reason)),
            Err(e) => return Err(Q3ClientAdmissionDenied(e)),
        }
        engine.client_begin(client).map_err(Q3ClientAdmissionDenied)?;
        self.admitted.insert(client);
        Ok(())
    }

    /// `disconnectPlayer(client)`: engine disconnect + admission drop.
    pub fn disconnect_player(&mut self, client: i32) -> Result<(), String> {
        self.check_client(client)?;
        self.engine.as_mut().ok_or_else(|| "Q3 guest engine is not installed".to_string())?.client_disconnect(client)?;
        self.admitted.remove(&client);
        Ok(())
    }

    /// `GAME_CLIENT_USERINFO_CHANGED` over an admitted client.
    pub fn client_userinfo_changed(&mut self, client: i32) -> Result<(), String> {
        self.check_client(client)?;
        self.engine.as_mut().ok_or_else(|| "Q3 guest engine is not installed".to_string())?.client_userinfo_changed(client)
    }

    /// `beginFrame(frame)`: publish the new frame time (runtime.ts).
    /// Cvar `settings.update()` polls latched cvars in the content
    /// settings layer and has no in-crate counterpart here.
    pub fn begin_frame(&mut self, frame: u64, time_ms: i32) {
        self.frame_num = frame;
        self.previous_time_ms = self.time_ms;
        self.time_ms = time_ms;
    }

    /// Frame loop: the `BOTAI_START_FRAME` + `GAME_RUN_FRAME` pairing
    /// `Q3ServerGame::tick_with_time` performs, through the engine.
    pub fn run_frame(&mut self, time_ms: i32) -> Result<(), String> {
        let engine = self.engine.as_mut().ok_or_else(|| "Q3 guest VM artifact is not loaded".to_string())?;
        engine.bot_frame(time_ms).map_err(|e| format!("BOTAI_START_FRAME failed: {e}"))?;
        engine.run_frame(time_ms).map_err(|e| format!("QVM GAME_RUN_FRAME failed: {e}"))?;
        self.frame_time = time_ms;
        self.tick_count = self.tick_count.wrapping_add(1);
        self.server_state.refresh_server_info();
        Ok(())
    }

    /// One 16 ms step from the current frame time.
    pub fn tick(&mut self) -> Result<(), String> {
        let next = self.frame_time.wrapping_add(16);
        self.run_frame(next)
    }

    /// `endFrame()` (reduced): refresh the server-info configstring.
    /// Client/match/team end-frames and entity-event publishing are
    /// content-runtime remainder.
    pub fn end_frame(&mut self) {
        self.server_state.refresh_server_info();
    }

    /// `engine.checkpoint()` through the installed engine.
    pub fn checkpoint(&mut self) -> Result<Q3GuestCheckpoint, String> {
        let engine = self.engine.as_mut().ok_or_else(|| "Q3 guest game not loaded".to_string())?;
        engine.checkpoint()
    }

    /// `engine.restore(checkpoint)` through the installed engine.
    pub fn restore(&mut self, checkpoint: &Q3GuestCheckpoint) -> Result<(), String> {
        let engine = self.engine.as_mut().ok_or_else(|| "Q3 guest game not loaded".to_string())?;
        engine.restore(checkpoint)
    }

    /// `captureSession()`: the carried world plus every admitted slot's
    /// session key and userinfo (runtime.ts). `session.writeWorld()` /
    /// `writeClient` (g_session.c) are content-bound and not modeled.
    pub fn capture_session(&self) -> Q3SourceSessionCarry {
        let clients = self
            .admitted_clients()
            .into_iter()
            .map(|slot| Q3SourceSessionClient {
                slot,
                session: self.session_keys.get(&slot).cloned().unwrap_or_default(),
                userinfo: self.server_state.get_userinfo(slot).map(str::to_string).unwrap_or_default(),
            })
            .collect();
        Q3SourceSessionCarry { kind: "q3".to_string(), world: self.session_world.clone(), clients }
    }

    /// `restartCompatibility()` (exact port): the round is restartable
    /// while capacity and game type match the loaded round.
    pub fn restart_compatibility(&self) -> Result<Q3RestartCompatibility, String> {
        if !self.loaded || self.retired {
            return Err("Q3 round is not active".to_string());
        }
        let capacity = self.server_state.cvars.get("sv_maxclients");
        let capacity_modified = capacity.as_ref().is_some_and(|read| read.modified);
        let capacity_value = capacity.map(|read| i64::from(read.integer_value)).unwrap_or(0);
        if capacity_modified || capacity_value != self.max_clients {
            return Ok(Q3RestartCompatibility::ClientCapacityChanged);
        }
        let gametype = self.server_state.cvars.get("g_gametype");
        let gametype_modified = gametype.as_ref().is_some_and(|read| read.modified);
        let gametype_value = gametype.map(|read| read.integer_value).unwrap_or(0);
        if gametype_modified || gametype_value != self.loaded_game_type.unwrap_or(0) {
            return Ok(Q3RestartCompatibility::GameTypeChanged);
        }
        Ok(Q3RestartCompatibility::Compatible)
    }

    /// `close()`: retire the round and release the guest records. The
    /// engine itself is retired by its owner (`retire`), like TS.
    pub fn close(&mut self) {
        if self.retired {
            return;
        }
        self.retired = true;
        self.loaded = false;
        self.loaded_game_type = None;
        if let Some(records) = self.records.as_mut() {
            records.close(&mut self.registry);
        }
        self.admitted.clear();
        self.carried_slots.clear();
    }

    /// Register one engine sound index → path mapping (the
    /// `S_REGISTER_SOUND` leg the `sound` event resolves through).
    pub fn register_sound_path(&mut self, index: i32, path: &str) {
        self.sound_paths.insert(index, path.to_string());
    }

    /// The registered path for one sound index, if any.
    pub fn sound_path(&self, index: i32) -> Option<&str> {
        self.sound_paths.get(&index).map(String::as_str)
    }

    /// The player-state ABI profile of the installed engine
    /// (`qvmAbiProfile`), defaulting to modern without an engine.
    fn guest_abi_profile(&self) -> QvmAbiProfile {
        match self.engine.as_ref().map(|engine| engine.game().module.abi_profile()) {
            Some(AbiProfile::Q3Modern) => QvmAbiProfile::Modern,
            Some(AbiProfile::Legacy) => QvmAbiProfile::LegacyBase,
            None => QvmAbiProfile::Modern,
        }
    }

    /// The `sound` leg of `Q3SourceEvent`: queue one guest sound
    /// publication for a bound entity slot. The sound index resolves
    /// through the registered paths; an unregistered index publishes
    /// nothing. The actor binds through the guest records (unbound
    /// slots publish nothing).
    pub fn note_sound_index(
        &mut self,
        slot: i32,
        index: i32,
        origin: [f64; 3],
        velocity: [f64; 3],
        channel: i32,
        volume: f64,
        loop_sound: bool,
    ) -> bool {
        match self.records.as_ref() {
            Some(records) => self.publisher.note_sound_index(
                records,
                &self.sound_paths,
                slot,
                index,
                origin,
                velocity,
                channel,
                volume,
                loop_sound,
            ),
            None => false,
        }
    }

    /// `publishEvents()` entity leg (`q3/runtime.ts`): queue the
    /// `entity-event` for one guest entity state when its event split
    /// is new. The split is `eType >= ET_EVENTS ? eType - ET_EVENTS :
    /// event`; event 0 publishes nothing; an unchanged
    /// `(event, time)` pair for the slot publishes nothing. The state
    /// `time` word stands in for the TS `eventTime` dedup key (the
    /// guest entity record carries `time` where the TS `GameEntity`
    /// carries `eventTime`).
    pub fn note_entity_state(
        &mut self,
        slot: i32,
        state: &QvmEntityState,
        time_ms: f64,
    ) -> Option<Q3GuestEvent> {
        match self.records.as_ref() {
            Some(records) => self.publisher.note_entity_state(records, slot, state, time_ms),
            None => None,
        }
    }

    /// `publish()` player leg (`compat/qvm/mod-player-events.ts`):
    /// queue one `player-event` per changed external event plus up to
    /// two predictable events per player state, ordered by the
    /// publication ordinals. A slot with no bound actor is not live and
    /// publishes nothing. The `sequence` word moving backwards resets
    /// the cursor (wraparound / restore), dropping its predictable
    /// window; otherwise the window is pruned to 2 behind.
    pub fn note_player_states(
        &mut self,
        states: &[(i32, QvmPlayerState)],
        time_ms: f64,
    ) -> Vec<Q3GuestEvent> {
        let profile = self.guest_abi_profile();
        let player_state_bytes = qvm_player_state_bytes(profile);
        let abi_profile = match profile {
            QvmAbiProfile::Modern => "q3-modern",
            QvmAbiProfile::LegacyBase => "q3-1.16n-base",
        };
        match self.records.as_ref() {
            Some(records) => self.publisher.note_player_states(
                records,
                states,
                time_ms,
                abi_profile,
                player_state_bytes,
            ),
            None => Vec::new(),
        }
    }

    /// Drain the queued guest publications (sound / entity / player),
    /// oldest first.
    pub fn drain_guest_events(&mut self) -> Vec<Q3GuestEvent> {
        self.publisher.drain()
    }

    /// Seed from the construction options (content `GameRandom` input).
    pub fn seed(&self) -> i64 {
        self.seed
    }

    /// Current level time in milliseconds (content `level.time`).
    pub fn time_ms(&self) -> i32 {
        self.time_ms
    }

    /// Previous level time in milliseconds (content
    /// `level.previousTime`).
    pub fn previous_time_ms(&self) -> i32 {
        self.previous_time_ms
    }

    /// Current frame number (content `level.frameNum`).
    pub fn frame_num(&self) -> u64 {
        self.frame_num
    }
}

// ---------------------------------------------------------------------------
// Q3SelectedSource live legs over the QVM runner seams (arsenal/q3-source.ts)
// ---------------------------------------------------------------------------

/// Cost-free core of `Q3SelectedSource` (arsenal/q3-source.ts): the
/// projection, publication, scheduling and capture/restore state that the
/// host drives over the QVM runner (`Q3GuestRecords` + `Q3QvmEngine`).
/// The content systems of q3-source.ts (entity pool, combat bridge,
/// missiles, weapons, personal portal) stay in `quake-content` kernels;
/// this core owns the host-facing legs: slot binding, client-effects diff,
/// presented configstrings, event publication and the
/// `run`/`step`/`synchronize` frame legs, plus the capture/restore gates.
pub struct Q3SelectedSourceCore {
    provider: ProviderId,
    product: String,
    max_clients: usize,
    projected: HashMap<i32, OwnedActor>,
    executing: HashSet<OwnedActor>,
    published: HashMap<i32, (i32, i64)>,
    depth: usize,
    clock: Option<i64>,
    previous: i64,
    closed: bool,
    revision: u64,
}

impl Q3SelectedSourceCore {
    /// Construction validates the product and the client capacity,
    /// mirroring `new Q3SelectedSource` product gating. `missionpack`
    /// builds the portal leg; `baseq3` skips it.
    pub fn new(provider: ProviderId, product: String, max_clients: usize) -> Result<Self, String> {
        match product.as_str() {
            "baseq3" | "missionpack" => {}
            _ => return Err(format!("Selected Q3 arsenal has an unsupported product: {product}")),
        }
        if max_clients == 0 {
            return Err("Selected Q3 source max clients is invalid".to_string());
        }
        let mut core = Self {
            provider,
            product,
            max_clients,
            projected: HashMap::new(),
            executing: HashSet::new(),
            published: HashMap::new(),
            depth: 0,
            clock: None,
            previous: 0,
            closed: false,
            revision: 0,
        };
        let _ = &mut core;
        Ok(core)
    }

    pub fn provider(&self) -> &str {
        &self.provider
    }

    pub fn product(&self) -> &str {
        &self.product
    }

    pub fn max_clients(&self) -> usize {
        self.max_clients
    }

    pub fn active(&self) -> bool {
        !self.closed
    }

    pub fn generation(&self) -> u64 {
        self.revision
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    pub fn clock(&self) -> Option<i64> {
        self.clock
    }

    /// `assertOpen`.
    pub fn assert_open(&self) -> Result<(), String> {
        if self.closed {
            Err("Selected Q3 source is closed".to_string())
        } else {
            Ok(())
        }
    }

    /// `owns`: provider match and a native record (projected slot present).
    pub fn owns(&self, actor: &OwnedActor) -> bool {
        actor.owner() == self.provider.as_str()
            && self.projected.values().any(|bound| bound.id().equals(actor.id()))
    }

    /// `live`: not closed and projected.
    pub fn live(&self, actor: &ActorId) -> bool {
        !self.closed && self.projected.values().any(|bound| bound.id().equals(actor))
    }

    /// `actor(slot)`: the live actor bound to a slot, if any.
    pub fn actor(&self, slot: i32) -> Option<ActorId> {
        self.projected.get(&slot).map(|owned| owned.id().clone())
    }

    /// `bindWorld` gate (q3-source.ts): the world actor owns slot 1022.
    pub fn bind_world_ok(current_slot: Option<i32>) -> Result<(), String> {
        match current_slot {
            None => Ok(()),
            Some(slot) if slot == Q3_WORLD_SLOT as i32 => Ok(()),
            _ => Err("Selected Q3 world actor changed its source slot".to_string()),
        }
    }

    /// `project` admission gate: the slot must be free, the actor live and
    /// the capacity unbounded (players use `< max_clients`, others `1022`).
    /// Returns the chosen slot or the TS error string.
    pub fn project_slot(
        &self,
        is_player: bool,
        existing: &HashSet<i32>,
        registry_live: bool,
    ) -> Result<i32, String> {
        self.assert_open()?;
        if !registry_live {
            return Err("Q3 source projection requires the existing actor body".to_string());
        }
        let start = if is_player { 0 } else { self.max_clients as i32 };
        let end = if is_player { self.max_clients as i32 } else { Q3_WORLD_SLOT as i32 };
        let mut slot = start;
        while slot < end {
            if !existing.contains(&slot) && !self.projected.contains_key(&slot) {
                return Ok(slot);
            }
            slot += 1;
        }
        Err("Selected Q3 source projection capacity exceeded".to_string())
    }

    /// `admit` (q3-source.ts): the player gate; returns the slot.
    pub fn admit_gate(&self, is_player: bool, has_body: bool) -> Result<i32, String> {
        self.assert_open()?;
        if !is_player {
            return Err("Selected Q3 arsenal requires an admitted player".to_string());
        }
        if !has_body {
            return Err("Q3 source projection requires the existing actor body".to_string());
        }
        let existing: HashSet<i32> = self.projected.keys().copied().collect();
        self.project_slot(true, &existing, true)
    }

    /// `respawn` gate (q3-source.ts): only projected players respawn.
    pub fn respawn_needed(&self, actor: &OwnedActor) -> bool {
        self.owns(actor)
    }

    /// `command` gate (q3-source.ts): fire-held only sets when attacking,
    /// selected and alive; the hook frees when any leg is false.
    pub fn command_hook_freed(attack: bool, selected: bool, alive: bool) -> bool {
        !attack || !selected || !alive
    }

    /// `fire` gate (q3-source.ts): a Q3 source weapon event fires only for
    /// an admitted player.
    pub fn fire_gate(is_player: bool) -> bool {
        is_player
    }

    /// `step` gate (q3-source.ts): closed, retried or unowned actors skip.
    pub fn step_gate(&self, closed: bool, is_live: bool, owns: bool) -> bool {
        !closed && is_live && owns
    }

    /// `track` gate (q3-source.ts): owned actors not already executing are
    /// registered for execution.
    pub fn track_gate(&self, actor: &OwnedActor) -> bool {
        self.owns(actor) && !self.executing.contains(actor)
    }

    /// `capture` gate (q3-source.ts): depth must be zero (not inside a
    /// source call).
    pub fn capture_gate(&self) -> Result<(), String> {
        self.assert_open()?;
        if self.depth != 0 {
            return Err("Cannot save selected Q3 during a source call".to_string());
        }
        Ok(())
    }

    /// `restore` gate (q3-source.ts): requires an unused source owner
    /// (depth zero, no projections, no executing).
    pub fn restore_gate(&self) -> Result<(), String> {
        self.assert_open()?;
        if self.depth != 0 || !self.projected.is_empty() || !self.executing.is_empty() {
            return Err("Selected Q3 restore requires an unused source owner".to_string());
        }
        Ok(())
    }

    /// `close` gate (q3-source.ts): outside a source call.
    pub fn close_gate(&self) -> Result<(), String> {
        if self.depth != 0 {
            return Err("Cannot close selected Q3 during a source call".to_string());
        }
        Ok(())
    }

    /// `run` nesting (q3-source.ts): increments depth, runs the closure,
    /// publishes, and decrements, aggregating errors as `AggregateError`
    /// when both the closure and publication fail.
    pub fn run<T>(&mut self, operation: impl FnOnce() -> T, publish: impl FnOnce() -> Result<(), String>) -> Result<T, String> {
        self.assert_open()?;
        self.depth = self.depth.saturating_add(1);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(operation));
        let published = std::panic::catch_unwind(std::panic::AssertUnwindSafe(publish));
        self.depth = self.depth.saturating_sub(1);
        match (result, published) {
            (Ok(value), Ok(Ok(()))) => Ok(value),
            (Ok(_), Ok(Err(publish_err))) => Err(publish_err),
            (Ok(_), Err(_)) => Err("Selected Q3 publication panicked".to_string()),
            (Err(_), Ok(Ok(()))) => Err("Selected Q3 call panicked".to_string()),
            (Err(_), Ok(Err(publish_err))) => Err(format!("Selected Q3 call and publication failed: {publish_err}")),
            (Err(_), Err(_)) => Err("Selected Q3 call and publication failed".to_string()),
        }
    }

    /// `synchronize` (q3-source.ts): publishes before the next client
    /// command. In this core the publication queue drains through
    /// [`Q3GuestPublisher`]; the gate is the open check.
    pub fn synchronize_gate(&self) -> Result<(), String> {
        self.assert_open()
    }

    /// `publish` dedup (q3-source.ts `publish`): event 0 or an unchanged
    /// `(event, time)` skips; otherwise the slot is marked published and
    /// the host event fires.
    pub fn publish_new(previous: Option<(i32, i64)>, event: i32, time: i64) -> bool {
        crate::sim_qvm_mod::q3_selected_publish_new(previous.map(|(e, t)| (e as i64, t)), event as i64, time)
    }

    pub fn mark_published(&mut self, slot: i32, event: i32, time: i64) {
        self.published.insert(slot, (event, time));
    }

    pub fn published_for(&self, slot: i32) -> Option<(i32, i64)> {
        self.published.get(&slot).copied()
    }

    pub fn projected_slot(&self, actor: &OwnedActor) -> Option<i32> {
        self.projected.iter().find(|(_, bound)| bound.id().equals(actor.id())).map(|(slot, _)| *slot)
    }

    /// Insert a projected binding (`project` leg). Caller validates the slot
    /// via [`Self::project_slot`] first.
    pub fn insert_projection(&mut self, slot: i32, actor: OwnedActor) {
        self.projected.insert(slot, actor);
    }

    pub fn remove_projection(&mut self, slot: i32) {
        self.projected.remove(&slot);
        self.published.remove(&slot);
    }

    pub fn mark_executing(&mut self, actor: OwnedActor) {
        self.executing.insert(actor);
    }

    pub fn clear_executing(&mut self, actor: &OwnedActor) {
        self.executing.remove(actor);
    }

    pub fn set_clock(&mut self, previous: i64, time: i64) {
        self.previous = previous;
        self.clock = Some(time);
    }

    pub fn restore_clock(&mut self, prior: Option<i64>, prior_previous: i64) {
        self.clock = prior;
        self.previous = prior_previous;
    }

    pub fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn close(&mut self) {
        self.closed = true;
        self.projected.clear();
        self.executing.clear();
        self.published.clear();
    }
}

/// Exact `Q3SelectedSource` name (arsenal/q3-source.ts `Q3SelectedSource`):
/// the host-facing core over the QVM runner seams. Alias of
/// [`Q3SelectedSourceCore`] so the TS class name resolves verbatim.
pub struct Q3SelectedSource {
    inner: Q3SelectedSourceCore,
}

impl Q3SelectedSource {
    pub fn new(provider: ProviderId, product: String, max_clients: usize) -> Result<Self, String> {
        Ok(Self { inner: Q3SelectedSourceCore::new(provider, product, max_clients)? })
    }

    pub fn assert_open(&self) -> Result<(), String> {
        self.inner.assert_open()
    }

    pub fn owns(&self, actor: &OwnedActor) -> bool {
        self.inner.owns(actor)
    }

    pub fn live(&self, actor: &ActorId) -> bool {
        self.inner.live(actor)
    }

    pub fn capture_gate(&self) -> Result<(), String> {
        self.inner.capture_gate()
    }

    pub fn restore_gate(&self) -> Result<(), String> {
        self.inner.restore_gate()
    }

    pub fn close_gate(&self) -> Result<(), String> {
        self.inner.close_gate()
    }

    pub fn synchronize_gate(&self) -> Result<(), String> {
        self.inner.synchronize_gate()
    }

    pub fn admit_gate(&self, is_player: bool, has_body: bool) -> Result<i32, String> {
        self.inner.admit_gate(is_player, has_body)
    }

    pub fn step_gate(&self, closed: bool, is_live: bool, owns: bool) -> bool {
        Q3SelectedSourceCore::step_gate(&self.inner, closed, is_live, owns)
    }
}

/// `Q3SelectedSource` product flag helper (q3-source.ts constructor):
/// missionpack owns the personal portal, baseq3 does not.
pub fn q3_selected_has_portal(product: &str) -> bool {
    product == "missionpack"
}

/// `Q3SelectedSource` equipment ownership (q3-source.ts `ownsEquipment`):
/// source equipment iff `equipment.kind === "source"`.
pub fn q3_selected_owns_equipment_kind(kind: &str) -> bool {
    kind == "source"
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::Plane;
    use quake_contracts::scene::BspPlane;
    use quake_contracts::scene_trace::{PointContentsQuery, TraceFields, TraceHit, TraceQuery, TraceResult};
    use quake_guest::qvm_import::{AbiProfile, QvmRole};
    use quake_guest::qvm_image::QVM_MAGIC;
    use quake_guest::qvm_memory::QvmMemory;

    /// Trap host for synthetic fixtures: every trap is acknowledged.
    #[derive(Clone, Debug, Default)]
    struct TestHost {
        traps: Vec<i32>,
        milliseconds: i32,
    }

    impl quake_guest::qvm_syscall_host::QvmSyscallHost for TestHost {
        fn handle_syscall(
            &mut self,
            _role: QvmRole,
            _abi_profile: AbiProfile,
            _classified: Option<i32>,
            raw_trap: i32,
            _words: &[u8],
            _memory: &mut QvmMemory,
            _command_arguments: &[String],
        ) -> Result<Option<i32>, String> {
            self.traps.push(raw_trap);
            let result = if raw_trap == 2 { self.milliseconds } else { 0 };
            Ok(Some(result))
        }
    }

    fn const_op(value: i32) -> Vec<u8> {
        let mut out = vec![8u8];
        out.extend_from_slice(&value.to_le_bytes());
        out
    }
    fn enter_op(size: i32) -> Vec<u8> {
        let mut out = vec![3u8];
        out.extend_from_slice(&size.to_le_bytes());
        out
    }
    fn leave_op(size: i32) -> Vec<u8> {
        let mut out = vec![4u8];
        out.extend_from_slice(&size.to_le_bytes());
        out
    }
    fn image(code: &[u8], instruction_count: i32) -> Vec<u8> {
        let mut bytes = vec![0u8; 32];
        bytes[0..4].copy_from_slice(&QVM_MAGIC.to_le_bytes());
        bytes[4..8].copy_from_slice(&instruction_count.to_le_bytes());
        bytes[8..12].copy_from_slice(&32i32.to_le_bytes());
        bytes[12..16].copy_from_slice(&(code.len() as i32).to_le_bytes());
        let data_offset = (32 + code.len()) as i32;
        bytes[16..20].copy_from_slice(&data_offset.to_le_bytes());
        bytes[20..24].copy_from_slice(&64i32.to_le_bytes());
        bytes[24..28].copy_from_slice(&0i32.to_le_bytes());
        bytes[28..32].copy_from_slice(&0i32.to_le_bytes());
        bytes.extend_from_slice(code);
        bytes.extend(vec![0u8; 64]);
        bytes
    }
    /// Synthetic qagame whose entry point answers every export with
    /// `answer` (0 admits clients, 42 denies them).
    fn fixture_qvm(answer: i32) -> Vec<u8> {
        let mut code = enter_op(0);
        code.extend(const_op(answer));
        code.extend(leave_op(0));
        image(&code, 3)
    }

    /// Leaf scene with per-leaf area/cluster tables.
    struct LeafScene {
        areas: Vec<i32>,
        clusters: Vec<i32>,
    }

    impl LeafScene {
        fn new(areas: Vec<i32>, clusters: Vec<i32>) -> Self {
            Self { areas, clusters }
        }
    }

    impl Q3GuestScene for LeafScene {
        fn trace(&self, _query: &TraceQuery) -> TraceResult {
            TraceResult::Q3 {
                fields: TraceFields {
                    fraction: 1.0,
                    end: vec3(0.0, 0.0, 0.0),
                    start_solid: false,
                    all_solid: false,
                    contact: quake_contracts::scene_trace::TraceContact::Plane {
                        plane: Plane { normal: vec3(0.0, 0.0, 1.0), distance: 0.0 },
                    },
                    hit: TraceHit::World { model: 0 },
                },
                contents: 0,
                surface_flags: 0,
                source_plane: BspPlane {
                    plane: Plane { normal: vec3(0.0, 0.0, 1.0), distance: 0.0 },
                    plane_type: 0,
                    signbits: 0,
                },
            }
        }

        fn point_contents(&self, _query: &PointContentsQuery) -> i32 {
            0
        }

        fn query_actors(&self, _bounds: &Bounds) -> Vec<ActorId> {
            Vec::new()
        }

        fn model_bounds(&self, _index: i32) -> Bounds {
            Bounds { min: vec3(-8.0, -8.0, -24.0), max: vec3(8.0, 8.0, 24.0) }
        }

        fn native_q3_clip_counters(&self) -> Option<std::rc::Rc<quake_world::q3_world::CollisionCounters>> {
            None
        }

        fn areas_connected(&self, _first: i32, _second: i32) -> bool {
            true
        }

        fn point_leaf(&self, _point: Vec3) -> i32 {
            0
        }

        fn leaf_area(&self, leaf: i32) -> i32 {
            self.areas.get(leaf as usize).copied().unwrap_or(-1)
        }

        fn leaf_cluster(&self, leaf: i32) -> i32 {
            self.clusters.get(leaf as usize).copied().unwrap_or(-1)
        }

        fn cluster_visible(&self, _from: i32, _to: i32, _phs: bool) -> bool {
            true
        }
    }

    fn options() -> Q3SourceOptions {
        Q3SourceOptions {
            product: "baseq3".to_string(),
            entities: "worldspawn".to_string(),
            foreign_world: false,
            seed: 1,
            max_clients: 8,
            build_date: "2026-11-15".to_string(),
        }
    }

    fn runtime(answer: i32) -> Q3SourceRuntime<TestHost> {
        let owner = create_identity_owner("q3-runtime");
        let session = owner.session().clone();
        let mut runtime = Q3SourceRuntime::new(
            &session,
            &options(),
            "q3dm1",
            "q3:base".to_string(),
            SessionActorRegistry::new(64),
        )
        .unwrap();
        runtime.install_qvm_artifact(TestHost::default(), &fixture_qvm(answer)).unwrap();
        runtime
    }

    fn box_entity() -> Q3GuestSpatialEntity {
        Q3GuestSpatialEntity {
            model: Q3GuestSpatialEntityModel::Box,
            mins: vec3(-8.0, -8.0, -24.0),
            maxs: vec3(8.0, 8.0, 24.0),
            contents: 1,
            current_origin: vec3(10.0, 20.0, 30.0),
            current_angles: vec3(0.0, 0.0, 0.0),
            origin: vec3(10.0, 20.0, 30.0),
            angles: vec3(0.0, 0.0, 0.0),
        }
    }

    #[test]
    fn runtime_ticks_synthetic_qvm_via_install_path() {
        let mut runtime = runtime(0);
        assert!(runtime.has_engine());
        assert!(runtime.records().is_some());
        assert_eq!(runtime.tick_count(), 0);
        // Frames fail closed before the map is loaded.
        assert!(runtime.admit_player(0).is_err());
        runtime.load().unwrap();
        assert!(runtime.is_loaded());
        assert!(runtime.log_lines().iter().any(|line| line.contains("InitGame:")));
        runtime.admit_player(0).unwrap();
        runtime.admit_player(1).unwrap();
        assert_eq!(runtime.admitted_clients(), vec![0, 1]);
        runtime.begin_frame(1, 16);
        runtime.run_frame(16).unwrap();
        assert_eq!(runtime.tick_count(), 1);
        assert_eq!(runtime.frame_time(), 16);
        runtime.tick().unwrap();
        assert_eq!(runtime.tick_count(), 2);
        assert_eq!(runtime.frame_time(), 32);
        runtime.end_frame();
        // Checkpoint/restore continues through the engine.
        let checkpoint = runtime.checkpoint().unwrap();
        runtime.tick().unwrap();
        assert_eq!(runtime.tick_count(), 3);
        runtime.restore(&checkpoint).unwrap();
        runtime.tick().unwrap();
        assert_eq!(runtime.tick_count(), 4);
        // Disconnect drops the admission.
        runtime.disconnect_player(0).unwrap();
        assert_eq!(runtime.admitted_clients(), vec![1]);
        runtime.client_userinfo_changed(1).unwrap();
        assert_eq!(runtime.restart_compatibility().unwrap(), Q3RestartCompatibility::Compatible);
    }

    #[test]
    fn admission_denial_and_capacity() {
        let mut denied = runtime(42);
        denied.load().unwrap();
        let error = denied.admit_player(0).unwrap_err();
        assert_eq!(error.0, "42");
        // Out-of-range clients fail before the module sees them.
        assert!(denied.admit_player(99).unwrap_err().0.contains("out of range"));
        assert!(denied.admit_player(-1).unwrap_err().0.contains("out of range"));
        // Empty artifacts fail closed at install.
        let owner = create_identity_owner("q3-runtime-empty");
        let session = owner.session().clone();
        let mut bare = Q3SourceRuntime::new(&session, &options(), "q3dm1", "q3:base".to_string(), SessionActorRegistry::new(64)).unwrap();
        assert!(bare.install_qvm_artifact(TestHost::default(), &[]).is_err());
        assert!(bare.run_frame(16).is_err());
        assert!(bare.tick().is_err());
        assert!(bare.load().is_err());
    }

    #[test]
    fn guest_records_bind_and_reference() {
        let mut registry = SessionActorRegistry::new(64);
        let mut records = Q3GuestRecords::new("q3:base".to_string(), 64, 1024);
        let actor = records.actor(&mut registry, 0).unwrap();
        // Re-binding the same slot returns the same actor.
        let same = records.actor(&mut registry, 0).unwrap();
        assert!(same.id().equals(actor.id()));
        assert_eq!(records.slot(&registry, actor.id()), Some(0));
        assert_eq!(records.require_slot(&registry, actor.id()).unwrap(), 0);
        // World/none slots and unlocated slots fail.
        assert!(records.actor(&mut registry, 1022).is_err());
        assert!(records.actor(&mut registry, 2000).is_err());
        // Allocating reference binds on demand; ranges read as None.
        let referenced = Q3GuestRecords::reference(&mut records, &mut registry, 3).unwrap().unwrap();
        assert_eq!(records.slot(&registry, &referenced), Some(3));
        assert!(Q3GuestRecords::reference(&mut records, &mut registry, 1022).unwrap().is_none());
        assert!(Q3GuestRecords::reference(&mut records, &mut registry, -1).unwrap().is_none());
        assert_eq!(records.actor_count(), 2);
        // Foreign proxies need a matching source binding.
        let foreign = registry.allocate_at_source("q3:base", 5, "test");
        records.register_foreign(&registry, 5, &foreign).unwrap();
        assert!(records.register_foreign(&registry, 5, &foreign).is_err());
        let unbound = registry.allocate("q3:base", "test");
        assert!(records.register_foreign(&registry, 6, &unbound).is_err());
        assert_eq!(records.actor_count(), 3);
        // Release drops the binding.
        records.release_client(&mut registry, 0).unwrap();
        assert_eq!(records.slot(&registry, actor.id()), None);
        assert!(records.release_client(&mut registry, 64).is_err());
    }

    #[test]
    fn link_derives_visibility() {
        // Pure derivation: first two distinct areas pair, clusters cap.
        let link = derive_q3_visibility(&[0, 1, 2], 2, &|leaf| [5, 5, 7][leaf as usize], &|leaf| leaf);
        assert_eq!(link, Q3VisibilityLink { areanum: 5, areanum2: 7, clusters: vec![0, 1, 2], last_cluster: 0 });
        let leaves: Vec<i32> = (0..20).collect();
        let capped = derive_q3_visibility(&leaves, 19, &|_| 0, &|leaf| leaf);
        assert_eq!(capped.clusters.len(), 16);
        assert_eq!(capped.last_cluster, 19);
        // Exact pure helpers.
        assert_eq!(shared_solid(&box_entity()), (56 << 16) | (24 << 8) | 8);
        let mut inline = box_entity();
        inline.model = Q3GuestSpatialEntityModel::Inline { index: 3 };
        assert_eq!(shared_solid(&inline), 0x00ff_ffff);
        let mut waterless = box_entity();
        waterless.contents = 0;
        assert_eq!(shared_solid(&waterless), 0);
        assert_eq!(radius_from_bounds(&Bounds { min: vec3(-3.0, -4.0, 0.0), max: vec3(3.0, 4.0, 0.0) }), 5.0);
        // link_slot dispatches collision and records visibility.
        let mut registry = SessionActorRegistry::new(64);
        let mut records = Q3GuestRecords::new("q3:base".to_string(), 64, 1024);
        let scene = LeafScene::new(vec![5, 5, 7], vec![0, 1, 2]);
        let mut dispatched: Vec<ActorCollision> = Vec::new();
        let result = records
            .link_slot(&mut registry, 4, &box_entity(), &[0, 1, 2], 2, &scene, 0, &mut |collision| dispatched.push(collision))
            .unwrap()
            .unwrap();
        assert_eq!(result.visibility, Q3VisibilityLink { areanum: 5, areanum2: 7, clusters: vec![0, 1, 2], last_cluster: 0 });
        assert_eq!(result.absmin, vec3(1.0, 11.0, 5.0));
        assert_eq!(result.absmax, vec3(19.0, 29.0, 55.0));
        assert_eq!(result.link_count, 1);
        assert_eq!(dispatched.len(), 1);
        assert_eq!(dispatched[0].family, CollisionFamily::Q3);
        assert_eq!(dispatched[0].shape, ActorCollisionShape::Box);
        assert_eq!(dispatched[0].q3_owner, Some(Q3Owner { entity_number: 4, owner_number: 0 }));
        assert_eq!(records.visibility(4).unwrap(), result.visibility);
        // Empty leaves record the link without dispatch (TS order).
        let mut none = Vec::new();
        let empty = records
            .link_slot(&mut registry, 6, &box_entity(), &[], 0, &scene, 0, &mut |collision| none.push(collision))
            .unwrap()
            .unwrap();
        assert_eq!(empty.visibility.areanum, -1);
        assert!(none.is_empty());
        // Retiring slots unlink instead of linking.
        records.retire_input_client(7);
        assert!(records.is_input_retired(7));
        assert!(records.link_slot(&mut registry, 7, &box_entity(), &[0], 0, &scene, 0, &mut |_| {}).unwrap().is_none());
        assert!(records.actor(&mut registry, 7).is_err());
        records.finish_input_retirement(7);
        assert!(records.actor(&mut registry, 7).is_ok());
        // Brush model gate.
        assert!(records.set_brush_model_named(8, "doors", Bounds { min: vec3(0.0, 0.0, 0.0), max: vec3(1.0, 1.0, 1.0) }).is_err());
        records.set_brush_model_named(8, "*5", Bounds { min: vec3(0.0, 0.0, 0.0), max: vec3(1.0, 1.0, 1.0) }).unwrap();
    }

    #[test]
    fn guest_records_checkpoint_roundtrip() {
        let mut registry = SessionActorRegistry::new(64);
        let mut records = Q3GuestRecords::new("q3:base".to_string(), 64, 1024);
        records.actor(&mut registry, 1).unwrap();
        records.actor(&mut registry, 2).unwrap();
        let scene = LeafScene::new(vec![5], vec![9]);
        records.link_slot(&mut registry, 2, &box_entity(), &[0], 0, &scene, 0, &mut |_| {}).unwrap();
        // Input must finish before capture.
        let blocked = records.with_input_motion(1, |records| records.capture_checkpoint().is_err());
        assert!(blocked);
        let saved = records.capture_checkpoint().unwrap();
        assert_eq!(saved.as_array().unwrap().len(), 2);
        // Foreign proxies are excluded from capture.
        let foreign = registry.allocate_at_source("q3:base", 5, "test");
        records.register_foreign(&registry, 5, &foreign).unwrap();
        assert_eq!(records.capture_checkpoint().unwrap().as_array().unwrap().len(), 2);
        // Restore requires a fresh candidate.
        assert!(records.restore_checkpoint(&mut registry, &saved).is_err());
        let mut restored = Q3GuestRecords::new("q3:base".to_string(), 64, 1024);
        restored.restore_checkpoint(&mut registry, &saved).unwrap();
        assert_eq!(restored.actor_count(), 2);
        assert_eq!(restored.visibility(2).unwrap().areanum, 5);
        // Corrupt checkpoints fail closed.
        let mut broken = Q3GuestRecords::new("q3:base".to_string(), 64, 1024);
        assert!(broken.restore_checkpoint(&mut registry, &json!([{"slot": 1}])).is_err());
        assert!(broken.restore_checkpoint(&mut registry, &json!({"slot": 1})).is_err());
        // Closing releases every binding.
        records.close(&mut registry);
        assert!(records.is_closed());
        assert!(records.actor(&mut registry, 3).is_err());
    }

    #[test]
    fn session_carry_roundtrip() {
        let owner = create_identity_owner("q3-runtime-carry");
        let session = owner.session().clone();
        let carry = Q3SourceSessionCarry {
            kind: "q3".to_string(),
            world: "carried-world".to_string(),
            clients: vec![Q3SourceSessionClient { slot: 2, session: "s2".to_string(), userinfo: "player2".to_string() }],
        };
        let mut runtime = Q3SourceRuntime::new_with_session_carry(&session, &options(), "q3dm1", "q3:base".to_string(), SessionActorRegistry::new(64), Some(carry)).unwrap();
        assert_eq!(runtime.server_state().get_userinfo(2).unwrap(), "player2");
        runtime.install_qvm_artifact(TestHost::default(), &fixture_qvm(0)).unwrap();
        runtime.load().unwrap();
        runtime.admit_player(2).unwrap();
        let captured = runtime.capture_session();
        assert_eq!(captured.kind, "q3");
        assert_eq!(captured.world, "carried-world");
        assert_eq!(captured.clients, vec![Q3SourceSessionClient { slot: 2, session: "s2".to_string(), userinfo: "player2".to_string() }]);
        // Restart compatibility tracks capacity and game type
        // (modified cvar flags latch, so check game type first).
        assert_eq!(runtime.restart_compatibility().unwrap().as_str(), "compatible");
        runtime.server_state_mut().cvars.set("g_gametype", "1");
        assert_eq!(runtime.restart_compatibility().unwrap(), Q3RestartCompatibility::GameTypeChanged);
        runtime.server_state_mut().cvars.set("sv_maxclients", "4");
        assert_eq!(runtime.restart_compatibility().unwrap(), Q3RestartCompatibility::ClientCapacityChanged);
        // A bad carry kind fails at construction.
        let bad = Q3SourceSessionCarry { kind: "q1".to_string(), world: String::new(), clients: Vec::new() };
        assert!(Q3SourceRuntime::<TestHost>::new_with_session_carry(&session, &options(), "q3dm1", "q3:base".to_string(), SessionActorRegistry::new(64), Some(bad)).is_err());
        // Close retires the round.
        runtime.close();
        assert!(runtime.is_retired());
        assert!(runtime.load().is_err());
    }
}
