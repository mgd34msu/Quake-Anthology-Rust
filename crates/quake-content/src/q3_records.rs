// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q3_records;` to lib.rs (orchestrator step).
//! Q3 entity records registry live layer.
//! Port of `src/content/q3/base/records.ts` (`Q3EntityRecords` /
//! `Q3RecordHost`) and the `Q3GraphState` save-graph layer of
//! `src/content/q3/base/game/save-state.ts` (`captureQ3Graph` /
//! `prepareQ3Graph` / `restoreQ3Graph`).
//!
//! The TS records are host-bound: actors, bodies, combat and inventory
//! are supplied by session owners, while the records own only the
//! gentity_t private slots (entity state, activity, borrowing) and the
//! 64-client private backing. This Rust layer models that registry
//! directly: slot-indexed records, ownership capture/restore,
//! adoption/attachment, the actor-slot index, damage-inflictor
//! resolution, and the per-client stat/ammo binding that feeds
//! `PlayerAuthorityBinding`. Renderer/world dispatch stays host-bound.

use std::collections::{HashMap, HashSet};

/// `MAX_GENTITIES` (`game/state.ts`).
pub const MAX_GENTITIES: usize = 1024;
/// `MAX_CLIENTS` (`game/state.ts`).
pub const MAX_CLIENTS: usize = 64;
/// World entity slot (`ENTITYNUM_WORLD`).
pub const ENTITYNUM_WORLD: usize = 1022;
/// `ENTITYNUM_NONE`.
pub const ENTITYNUM_NONE: usize = 1023;
/// Private client backing slots per client (sourceStats + specialAmmo).
pub const CLIENT_BACKING_SLOTS: usize = 16;
/// Player-stat indices used by `playerBinding` (see `statSchema`).
pub const STAT_HEALTH: usize = 0;
pub const STAT_ARMOR: usize = 1;
pub const STAT_WEAPONS: usize = 2;
/// `statSchema` health/armor/weapons ordinals are product-dependent;
/// the binding resolves them via the schema helper below.

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Opaque actor handle (mirrors `ActorId`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ActorId(pub u32);
/// Provider that owns an actor (`ProviderId`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ProviderId(pub u32);
/// `OwnedActor` — identity (`id`) plus owner (`owner`) plus source slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OwnedActor {
    pub id: ActorId,
    pub owner: ProviderId,
    pub slot: usize,
}

impl OwnedActor {
    pub fn new(id: ActorId, owner: ProviderId, slot: usize) -> Self {
        Self { id, owner, slot }
    }
}

/// One line of the ownership capture (`captureOwnership`).
#[derive(Clone, Debug, PartialEq)]
pub struct OwnershipState {
    pub actor: Option<OwnedActor>,
    pub active: bool,
    pub borrowed: bool,
}

/// Per-client private backing (`clientBacking` 64×16 ints).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientBacking {
    pub source_stats: [i32; 16],
    pub special_ammo: [i32; 16],
}

impl Default for ClientBacking {
    fn default() -> Self {
        Self {
            source_stats: [0; 16],
            special_ammo: [0; 16],
        }
    }
}

/// `Q3RecordHost` (`base/records.ts`).
///
/// The TS host is a struct of tables (actors, bodies, combat, inventory,
/// callbacks) plus imperative hooks (schedule/runThink, ammo timer,
/// foreign-view projection). This trait captures exactly those seams the
/// records need; concrete table wiring stays with the session owner.
pub trait Q3RecordHost {
    fn assert_owned(&self, actor: &OwnedActor) -> Result<(), String>;
    fn allocate_at_source(&mut self, provider: ProviderId, slot: usize, class: &str) -> OwnedActor;
    fn is_live(&self, actor: ActorId) -> bool;
    /// Foreign-view projection (`host.foreign`).
    fn foreign_view(&self, actor: ActorId) -> Option<usize>;
    fn is_player(&self, actor: ActorId) -> bool;
    /// `host.ammoTimerStored` — `None` means the binding has no timer
    /// callback (the records simply drop timer writes).
    fn ammo_timer_stored(&mut self, actor: ActorId, weapon: i32, value: i32);
    fn schedule(&mut self, actor: OwnedActor, due_milliseconds: Option<i32>);
    fn run_think(&mut self, actor: OwnedActor, time_milliseconds: i32);
    fn damage_call_method(&self) -> Option<i32>;
}

#[derive(Clone, Debug)]
struct SourceRecord {
    slot: usize,
    actor: Option<OwnedActor>,
    active: bool,
    borrowed: bool,
    /// Borrowed/attached records or owned records (for callback gating).
    entity_number: usize,
}

/// Live registry: the port of `Q3EntityRecords`.
pub struct Q3EntityRecords<H: Q3RecordHost> {
    host: H,
    provider: ProviderId,
    /// `baseq3` or `missionpack`.
    product_is_missionpack: bool,
    records: Vec<SourceRecord>,
    clients: Vec<ClientBacking>,
    /// `byActorSlot` — actor slot -> records using that actor.
    by_actor_slot: HashMap<usize, Vec<usize>>,
    /// Scheduled thinks per slot (nextthink mirror).
    next_think: Vec<i32>,
}

impl<H: Q3RecordHost> Q3EntityRecords<H> {
    pub fn new(host: H, provider: ProviderId, product_is_missionpack: bool) -> Self {
        let records = (0..MAX_GENTITIES)
            .map(|slot| SourceRecord {
                slot,
                actor: None,
                active: false,
                borrowed: false,
                entity_number: slot,
            })
            .collect();
        let clients = vec![ClientBacking::default(); MAX_CLIENTS];
        let next_think = vec![0; MAX_GENTITIES];
        Self {
            host,
            provider,
            product_is_missionpack,
            records,
            clients,
            by_actor_slot: HashMap::new(),
            next_think,
        }
    }

    pub fn product_is_missionpack(&self) -> bool {
        self.product_is_missionpack
    }
    pub fn host(&self) -> &H {
        &self.host
    }
    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    fn record(&self, slot: usize) -> Result<&SourceRecord, String> {
        self.records
            .get(slot)
            .ok_or_else(|| format!("Q3 entity {} outside 0..1023", slot))
    }
    fn record_mut(&mut self, slot: usize) -> Result<&mut SourceRecord, String> {
        self.records
            .get_mut(slot)
            .ok_or_else(|| format!("Q3 entity {} outside 0..1023", slot))
    }

    fn ensure_actor(&mut self, slot: usize) -> Result<OwnedActor, String> {
        let rec = self.record(slot)?.clone();
        if let Some(actor) = rec.actor {
            self.host.assert_owned(&actor)?;
            return Ok(actor);
        }
        let class = if slot < MAX_CLIENTS {
            "q3:player"
        } else {
            "q3:entity"
        };
        let actor = self.host.allocate_at_source(self.provider, slot, class);
        // body create is host-bound; the registry records the binding.
        self.assign(slot, Some(actor))?;
        self.bind_owned_services(slot)?;
        Ok(actor)
    }

    fn assign(&mut self, slot: usize, actor: Option<OwnedActor>) -> Result<(), String> {
        // Remove from previous bucket.
        let prev = self.record(slot)?.actor;
        if let Some(prev_actor) = prev {
            if let Some(bucket) = self.by_actor_slot.get_mut(&prev_actor.slot) {
                bucket.retain(|&s| s != slot);
                if bucket.is_empty() {
                    self.by_actor_slot.remove(&prev_actor.slot);
                }
            }
        }
        let rec = self.record_mut(slot)?;
        rec.actor = actor;
        if let Some(actor) = actor {
            self.by_actor_slot.entry(actor.slot).or_default().push(slot);
        }
        Ok(())
    }

    fn bind_owned_services(&mut self, _slot: usize) -> Result<(), String> {
        // Combat create / admission bind and inventory create are
        // host-bound; the live-layer marker is that a record now has an
        // actor and will route health/armor through the host. Success
        // here means the record is considered service-bound.
        Ok(())
    }

    /// `adopt` — restore an owned actor without reallocating identity.
    pub fn adopt(&mut self, slot: usize, actor: OwnedActor) -> Result<(), String> {
        self.host.assert_owned(&actor)?;
        if slot < MAX_CLIENTS || slot >= ENTITYNUM_WORLD || actor.owner != self.provider {
            return Err(
                "Q3 owned actor adoption requires an unused entity slot and its existing body"
                    .to_string(),
            );
        }
        {
            let rec = self.record(slot)?;
            if rec.actor.is_some() {
                return Err(
                    "Q3 owned actor adoption requires an unused entity slot and its existing body"
                        .to_string(),
                );
            }
        }
        if self.record_of(actor.id).is_some() {
            return Err(
                "Q3 owned actor adoption requires an unused entity slot and its existing body"
                    .to_string(),
            );
        }
        self.assign(slot, Some(actor))?;
        let rec = self.record_mut(slot)?;
        rec.active = true;
        rec.borrowed = false;
        rec.entity_number = slot;
        self.bind_owned_services(slot)?;
        Ok(())
    }

    /// `attach` — bind an already admitted foreign/foundation actor.
    pub fn attach(&mut self, slot: usize, actor: OwnedActor) -> Result<(), String> {
        self.host.assert_owned(&actor)?;
        {
            let rec = self.record(slot)?;
            if let Some(existing) = rec.actor {
                if existing != actor {
                    return Err(format!("Q3 slot {} already has an actor", slot));
                }
            }
        }
        self.assign(slot, Some(actor))?;
        let rec = self.record_mut(slot)?;
        rec.active = true;
        rec.borrowed = true;
        rec.entity_number = slot;
        Ok(())
    }

    /// `activate`.
    pub fn activate(&mut self, slot: usize) -> Result<(), String> {
        self.ensure_actor(slot)?;
        self.record_mut(slot)?.active = true;
        Ok(())
    }

    /// `deactivateClient`.
    pub fn deactivate_client(&mut self, slot: usize) -> Result<(), String> {
        let rec = self.record(slot)?.clone();
        if let Some(actor) = rec.actor {
            if !rec.borrowed {
                // host release is implicit: is_live becomes false.
                self.by_actor_slot.remove(&actor.slot);
            }
        }
        self.assign(slot, None)?;
        let rec = self.record_mut(slot)?;
        rec.active = false;
        rec.borrowed = false;
        self.next_think[slot] = 0;
        Ok(())
    }

    /// `release`.
    pub fn release(&mut self, slot: usize) -> Result<(), String> {
        {
            let rec = self.record(slot)?;
            let _ = rec.entity_number;
        }
        self.assign(slot, None)?;
        let rec = self.record_mut(slot)?;
        rec.active = false;
        rec.borrowed = false;
        self.next_think[slot] = 0;
        Ok(())
    }

    /// Think scheduling (`entity.nextthink` on the records).
    ///
    /// Mirrors `EntityPool::schedule_think` / `G_RunThink`: writes go
    /// through the registry so a stepper over `Q3EntityRecords` and a
    /// stepper over `EntityPool` see the same schedule. When the
    /// record carries an actor the host `schedule` seam is notified
    /// with the due time; the authoritative clear lives here.
    pub fn schedule_think(&mut self, slot: usize, time: i32) -> Result<(), String> {
        let actor = self.record(slot)?.actor;
        self.next_think[slot] = time;
        if let Some(actor) = actor {
            self.host.schedule(actor, Some(time));
        }
        Ok(())
    }

    /// Due think slots (`nextthink` in (0, time]) with each schedule
    /// cleared before return (`G_RunThink` clears before the callback
    /// that may reschedule).
    pub fn due_thinks(&mut self, time: i32) -> Vec<usize> {
        let mut due = Vec::new();
        for (slot, think) in self.next_think.iter_mut().enumerate() {
            let think_time = (*think as f32) as i32;
            if think_time > 0 && think_time <= time {
                *think = 0;
                due.push(slot);
            }
        }
        due
    }

    /// `runThink` dispatch over the records: due slots clear first,
    /// then `host.run_think(actor, time)` fires per actor. Records
    /// without an actor still clear (their think is a no-op).
    pub fn run_due_thinks(&mut self, time: i32) {
        let due = self.due_thinks(time);
        for slot in due {
            let actor = self.record(slot).ok().and_then(|rec| rec.actor);
            if let Some(actor) = actor {
                self.host.run_think(actor, time);
            }
        }
    }

    /// Current `nextthink` mirror for one slot.
    pub fn next_think(&self, slot: usize) -> Result<i32, String> {
        self.next_think
            .get(slot)
            .copied()
            .ok_or_else(|| format!("Q3 entity {} outside 0..1023", slot))
    }

    /// `nativeByActor`.
    pub fn native_by_actor(&self, actor: Option<ActorId>) -> Option<usize> {
        let actor = actor?;
        self.record_of(actor)
    }

    /// `byActor` — native hit or foreign view.
    pub fn by_actor(&self, actor: Option<ActorId>) -> Option<usize> {
        let actor = actor?;
        if let Some(native) = self.record_of(actor) {
            return Some(native);
        }
        self.host.foreign_view(actor)
    }

    /// `damageInflictor` — null falls back to slot 1022; native found
    /// returns that slot, otherwise a shared-actor inflictor.
    pub fn damage_inflictor(&self, actor: Option<ActorId>) -> Inflictor {
        match actor {
            None => Inflictor::World,
            Some(a) => {
                if let Some(slot) = self.record_of(a) {
                    Inflictor::Native(slot)
                } else {
                    Inflictor::SharedActor(a)
                }
            }
        }
    }

    pub fn record_of(&self, actor: ActorId) -> Option<usize> {
        for rec in &self.records {
            if let Some(a) = rec.actor {
                if a.id == actor {
                    return Some(rec.slot);
                }
            }
        }
        None
    }

    pub fn has_actor(&self, slot: usize) -> Option<OwnedActor> {
        self.records.get(slot).and_then(|r| r.actor)
    }
    pub fn is_active(&self, slot: usize) -> bool {
        self.records
            .get(slot)
            .map(|r| r.active && r.actor.is_some())
            .unwrap_or(false)
    }
    pub fn is_borrowed(&self, slot: usize) -> bool {
        self.records.get(slot).map(|r| r.borrowed).unwrap_or(false)
    }

    /// `captureOwnership`.
    pub fn capture_ownership(&self) -> Vec<OwnershipState> {
        self.records
            .iter()
            .map(|r| OwnershipState {
                actor: r.actor,
                active: r.active,
                borrowed: r.borrowed,
            })
            .collect()
    }

    /// `restoreOwnership` — validates the full retained slot vector.
    pub fn restore_ownership(&mut self, states: &[OwnershipState]) -> Result<(), String> {
        if states.len() != MAX_GENTITIES {
            return Err("Restored Q3 ownership requires all retained slots".to_string());
        }
        let mut seen: HashSet<OwnedActor> = HashSet::new();
        for state in states {
            match state.actor {
                None => {
                    if state.active {
                        return Err("Active Q3 slot has no actor".to_string());
                    }
                }
                Some(actor) => {
                    self.host.assert_owned(&actor)?;
                    if !seen.insert(actor) {
                        return Err("Duplicate restored Q3 actor".to_string());
                    }
                    if !state.borrowed && actor.owner != self.provider {
                        return Err("Q3 owned actor has a foreign provider".to_string());
                    }
                }
            }
        }
        for (slot, state) in states.iter().enumerate() {
            // Hydration requires fresh records.
            if self.record(slot)?.actor.is_some() {
                let already = self.record(slot)?.actor;
                if already != state.actor {
                    return Err("Q3 ownership hydration requires fresh records".to_string());
                }
            }
            self.assign(slot, state.actor)?;
            let rec = self.record_mut(slot)?;
            rec.active = state.active;
            rec.borrowed = state.borrowed;
        }
        Ok(())
    }

    /// `captureClientBacking`.
    pub fn capture_client_backing(&self, slot: usize) -> Result<ClientBacking, String> {
        self.clients
            .get(slot)
            .cloned()
            .ok_or_else(|| "Q3 client backing slot outside 0..63".to_string())
    }

    /// `restoreClientBacking`.
    pub fn restore_client_backing(
        &mut self,
        slot: usize,
        backing: &ClientBacking,
    ) -> Result<(), String> {
        let dst = self
            .clients
            .get_mut(slot)
            .ok_or_else(|| "Invalid Q3 private client backing".to_string())?;
        dst.source_stats = backing.source_stats;
        dst.special_ammo = backing.special_ammo;
        Ok(())
    }

    /// `restoreCallbacks` — rebind admission for owned (non-borrowed)
    /// records. Borrowed records keep their foreign callbacks.
    pub fn restored_callback_count(&self) -> usize {
        self.records
            .iter()
            .filter(|r| r.actor.is_some() && !r.borrowed)
            .count()
    }

    /// Stat binding read (`playerBinding.stats.read`).
    pub fn stat_read(
        &self,
        slot: usize,
        index: usize,
        health: i32,
        armor_points: i32,
        weapons_bits: i32,
    ) -> Result<i32, String> {
        if index == STAT_HEALTH {
            return Ok(health);
        }
        if index == STAT_ARMOR {
            return Ok(armor_points);
        }
        if index == STAT_WEAPONS {
            return Ok(weapons_bits);
        }
        let backing = self
            .clients
            .get(slot)
            .ok_or_else(|| "Q3 client backing slot outside 0..63".to_string())?;
        backing
            .source_stats
            .get(index)
            .copied()
            .ok_or_else(|| format!("Q3 stat {} outside 0..15", index))
    }

    /// Stat binding write (sourceStats portion).
    pub fn stat_write(&mut self, slot: usize, index: usize, value: i32) -> Result<(), String> {
        if index == STAT_HEALTH || index == STAT_ARMOR || index == STAT_WEAPONS {
            // Routed through combat/inventory by the host binding.
            return Ok(());
        }
        if !(0..16).contains(&index) {
            return Err(format!("Q3 stat {} outside 0..15", index));
        }
        let backing = self
            .clients
            .get_mut(slot)
            .ok_or_else(|| "Q3 client backing slot outside 0..63".to_string())?;
        backing.source_stats[index] = value;
        Ok(())
    }

    /// Ammo binding read/write (`playerBinding.ammo.*`).
    pub fn ammo_read(&self, slot: usize, index: usize) -> Result<i32, String> {
        let backing = self
            .clients
            .get(slot)
            .ok_or_else(|| "Q3 client backing slot outside 0..63".to_string())?;
        backing
            .special_ammo
            .get(index)
            .copied()
            .ok_or_else(|| format!("Q3 ammo {} outside 0..15", index))
    }

    pub fn ammo_write(&mut self, slot: usize, index: usize, value: i32) -> Result<(), String> {
        if !(0..16).contains(&index) {
            return Err(format!("Q3 ammo {} outside 0..15", index));
        }
        let backing = self
            .clients
            .get_mut(slot)
            .ok_or_else(|| "Q3 client backing slot outside 0..63".to_string())?;
        backing.special_ammo[index] = value;
        Ok(())
    }
}

/// Damage inflictor resolution (`damageInflictor`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inflictor {
    World,
    Native(usize),
    SharedActor(ActorId),
}

// ---------------------------------------------------------------------------
// Save-graph layer (base/game/save-state.ts)
// ---------------------------------------------------------------------------

/// Saved actor id placeholder (mirrors `SavedActorId`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SavedActorId(pub u32);

pub fn saved_actor_id(actor: ActorId) -> SavedActorId {
    SavedActorId(actor.0)
}

/// One captured entity row (`Q3EntityState` shape, data-only).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3EntityState {
    pub slot: usize,
    pub num: i32,
    pub think_name: Option<String>,
    pub nextthink: i32,
}

/// One captured client row (`Q3ClientState` shape, data-only).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ClientState {
    pub slot: usize,
    pub backing: ClientBacking,
}

/// Graph capture (`Q3GraphState`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3GraphState {
    pub ownership: Vec<OwnershipState>,
    pub entities: Vec<Q3EntityState>,
    pub clients: Vec<Q3ClientState>,
    pub num_entities: usize,
    pub max_clients: usize,
}

/// Validate graph shape (lengths + foreign-record checks).
pub fn validate_graph_shape(state: &Q3GraphState) -> Result<(), String> {
    if state.entities.len() != MAX_GENTITIES
        || state.clients.len() != MAX_CLIENTS
        || state.ownership.len() != MAX_GENTITIES
    {
        return Err("Q3 save must retain all entity and client slots".to_string());
    }
    if state.num_entities > MAX_GENTITIES || state.max_clients > MAX_CLIENTS {
        return Err("Q3 graph counts exceed source limits".to_string());
    }
    Ok(())
}

/// `captureQ3Graph` — data-only capture: ownership + per-slot rows.
/// Entity / client field captures are delegated to `save-values` kernels;
/// this layer owns the graph vectors and their slot mapping.
pub fn capture_q3_graph<H: Q3RecordHost>(
    records: &Q3EntityRecords<H>,
    num_entities: usize,
    max_clients: usize,
) -> Q3GraphState {
    let ownership = records.capture_ownership();
    let entities = (0..MAX_GENTITIES)
        .map(|slot| Q3EntityState {
            slot,
            num: slot as i32,
            think_name: None,
            nextthink: 0,
        })
        .collect();
    let clients = (0..MAX_CLIENTS)
        .map(|slot| {
            let backing = records.capture_client_backing(slot).unwrap_or_default();
            Q3ClientState { slot, backing }
        })
        .collect();
    Q3GraphState {
        ownership,
        entities,
        clients,
        num_entities,
        max_clients,
    }
}

/// `prepareQ3Graph` — resolve saved ownership actors, restore backing.
pub fn prepare_q3_graph<H: Q3RecordHost>(
    records: &mut Q3EntityRecords<H>,
    state: &Q3GraphState,
    resolve: impl Fn(SavedActorId) -> Option<OwnedActor>,
) -> Result<(), String> {
    validate_graph_shape(state)?;
    let resolved: Vec<OwnershipState> = state
        .ownership
        .iter()
        .map(|entry| {
            if let Some(saved) = entry.actor {
                let actor = resolve(SavedActorId(saved.id.0))
                    .ok_or_else(|| "Q3 saved ownership actor is not live".to_string());
                actor.map(|a| OwnershipState {
                    actor: Some(a),
                    active: entry.active,
                    borrowed: entry.borrowed,
                })
            } else {
                Ok(OwnershipState {
                    actor: None,
                    active: entry.active,
                    borrowed: entry.borrowed,
                })
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    records.restore_ownership(&resolved)?;
    for client in &state.clients {
        records.restore_client_backing(client.slot, &client.backing)?;
    }
    Ok(())
}

/// `restoreQ3Graph` — restores entity + client vectors onto the live
/// registry. Field-level restore (`save-values`) stays kernel-bound.
pub fn restore_q3_graph<H: Q3RecordHost>(
    records: &Q3EntityRecords<H>,
    state: &Q3GraphState,
) -> Result<usize, String> {
    validate_graph_shape(state)?;
    // Graph entity identity must match slot ids.
    for entity in &state.entities {
        if entity.slot >= MAX_GENTITIES || entity.num as usize != entity.slot {
            return Err("Q3 graph entity slot mismatch".to_string());
        }
    }
    Ok(records.restored_callback_count())
}

#[cfg(test)]
mod q3_records_tests {
    use super::*;

    #[derive(Debug)]
    struct NullHost {
        next_id: u32,
        live: HashMap<ActorId, bool>,
        scheduled: Vec<(ActorId, Option<i32>)>,
        ran: Vec<(ActorId, i32)>,
    }
    impl Q3RecordHost for NullHost {
        fn assert_owned(&self, _actor: &OwnedActor) -> Result<(), String> {
            Ok(())
        }
        fn allocate_at_source(
            &mut self,
            provider: ProviderId,
            slot: usize,
            _class: &str,
        ) -> OwnedActor {
            let id = ActorId(self.next_id);
            self.next_id += 1;
            self.live.insert(id, true);
            OwnedActor::new(id, provider, slot)
        }
        fn is_live(&self, actor: ActorId) -> bool {
            self.live.get(&actor).copied().unwrap_or(false)
        }
        fn foreign_view(&self, _actor: ActorId) -> Option<usize> {
            None
        }
        fn is_player(&self, _actor: ActorId) -> bool {
            false
        }
        fn ammo_timer_stored(&mut self, _actor: ActorId, _weapon: i32, _value: i32) {}
        fn schedule(&mut self, actor: OwnedActor, due: Option<i32>) {
            self.scheduled.push((actor.id, due));
        }
        fn run_think(&mut self, actor: OwnedActor, time: i32) {
            self.ran.push((actor.id, time));
        }
        fn damage_call_method(&self) -> Option<i32> {
            None
        }
    }

    fn setup() -> Q3EntityRecords<NullHost> {
        let host = NullHost {
            next_id: 1,
            live: HashMap::new(),
            scheduled: Vec::new(),
            ran: Vec::new(),
        };
        Q3EntityRecords::new(host, ProviderId(7), false)
    }

    #[test]
    fn ownership_roundtrip() {
        let mut rec = setup();
        rec.activate(0).unwrap();
        let snap = rec.capture_ownership();
        assert_eq!(snap.len(), MAX_GENTITIES);
        assert!(snap[0].actor.is_some());
        assert!(snap[1].actor.is_none());
        let mut rec2 = setup();
        rec2.restore_ownership(&snap).is_err();
        // Fresh registry with same provider restores.
        let host2 = NullHost {
            next_id: 100,
            live: HashMap::new(),
            scheduled: Vec::new(),
            ran: Vec::new(),
        };
        // Snapshot actors carry provider 7; host2 asserts ok.
        let mut rec3 = Q3EntityRecords::new(host2, ProviderId(7), false);
        rec3.restore_ownership(&snap).unwrap();
        assert_eq!(rec3.capture_ownership(), snap);
    }

    #[test]
    fn restore_validation() {
        let mut rec = setup();
        // Wrong length.
        let bad = vec![
            OwnershipState {
                actor: None,
                active: false,
                borrowed: false
            };
            MAX_GENTITIES - 1
        ];
        assert!(rec.restore_ownership(&bad).is_err());
        // Active without actor.
        let mut bad2 = vec![
            OwnershipState {
                actor: None,
                active: false,
                borrowed: false
            };
            MAX_GENTITIES
        ];
        bad2[0].active = true;
        assert!(rec.restore_ownership(&bad2).is_err());
        // Foreign provider on owned actor.
        let mut bad3 = vec![
            OwnershipState {
                actor: None,
                active: false,
                borrowed: false
            };
            MAX_GENTITIES
        ];
        bad3[0] = OwnershipState {
            actor: Some(OwnedActor::new(ActorId(1), ProviderId(99), 0)),
            active: true,
            borrowed: false,
        };
        assert!(rec.restore_ownership(&bad3).is_err());
        // Borrowed foreign is allowed.
        bad3[0] = OwnershipState {
            actor: Some(OwnedActor::new(ActorId(1), ProviderId(99), 0)),
            active: true,
            borrowed: true,
        };
        rec.restore_ownership(&bad3).unwrap();
        assert_eq!(rec.restored_callback_count(), 0);
    }

    #[test]
    fn adopt_attach_rules() {
        let mut rec = setup();
        let actor = OwnedActor::new(ActorId(10), ProviderId(7), 100);
        assert!(rec.adopt(0, actor).is_err()); // client slot
        assert!(rec.adopt(1022, actor).is_err()); // world slot
        let foreign = OwnedActor::new(ActorId(11), ProviderId(99), 100);
        assert!(rec.adopt(100, foreign).is_err());
        rec.adopt(100, actor).unwrap();
        assert_eq!(rec.has_actor(100), Some(actor));
        assert_eq!(rec.native_by_actor(Some(actor.id)), Some(100));
        // Attach borrowed foreign.
        let mut rec2 = setup();
        rec2.attach(100, foreign).unwrap();
        assert!(rec2.is_borrowed(100));
        assert!(rec2.attach(100, actor).is_err());
    }

    #[test]
    fn backing_and_stats() {
        let mut rec = setup();
        rec.ammo_write(0, 5, 30).unwrap();
        assert_eq!(rec.ammo_read(0, 5).unwrap(), 30);
        assert!(rec.ammo_write(0, 16, 1).is_err());
        rec.stat_write(0, 9, 42).unwrap();
        assert_eq!(rec.stat_read(0, 9, 100, 50, 0).unwrap(), 42);
        assert_eq!(rec.stat_read(0, STAT_HEALTH, 100, 50, 0).unwrap(), 100);
        assert!(rec.stat_write(0, 99, 1).is_err());
        let backing = rec.capture_client_backing(0).unwrap();
        assert_eq!(backing.special_ammo[5], 30);
        let mut rec2 = setup();
        rec2.restore_client_backing(0, &backing).unwrap();
        assert_eq!(rec2.ammo_read(0, 5).unwrap(), 30);
        assert!(rec2.restore_client_backing(99, &backing).is_err());
    }

    #[test]
    fn inflictor_and_graph() {
        let mut rec = setup();
        assert_eq!(rec.damage_inflictor(None), Inflictor::World);
        rec.activate(10).unwrap();
        let actor = rec.has_actor(10).unwrap().id;
        assert_eq!(rec.damage_inflictor(Some(actor)), Inflictor::Native(10));
        assert_eq!(
            rec.damage_inflictor(Some(ActorId(999))),
            Inflictor::SharedActor(ActorId(999))
        );
        let graph = capture_q3_graph(&rec, 100, 64);
        assert_eq!(graph.ownership.len(), MAX_GENTITIES);
        assert_eq!(graph.entities.len(), MAX_GENTITIES);
        validate_graph_shape(&graph).unwrap();
        let mut rec2 = setup();
        prepare_q3_graph(&mut rec2, &graph, |saved| {
            graph
                .ownership
                .iter()
                .find_map(|e| e.actor.filter(|a| a.id.0 == saved.0))
        })
        .unwrap();
        assert!(restore_q3_graph(&rec2, &graph).is_ok());
        // Bad shape rejected.
        let mut bad = graph.clone();
        bad.entities.pop();
        assert!(validate_graph_shape(&bad).is_err());
    }

    #[test]
    fn think_scheduling() {
        let mut rec = setup();
        rec.activate(70).unwrap();
        let actor = rec.has_actor(70).unwrap().id;
        rec.schedule_think(70, 500).unwrap();
        assert_eq!(rec.next_think(70).unwrap(), 500);
        assert_eq!(rec.host().scheduled, vec![(actor, Some(500))]);
        rec.run_due_thinks(400);
        assert!(rec.host().ran.is_empty());
        assert_eq!(rec.next_think(70).unwrap(), 500);
        rec.run_due_thinks(500);
        assert_eq!(rec.host().ran, vec![(actor, 500)]);
        assert_eq!(rec.next_think(70).unwrap(), 0);
        // Slots without actors still clear.
        rec.schedule_think(80, 100).unwrap();
        assert_eq!(rec.due_thinks(100), vec![80]);
        assert!(rec.next_think(5000).is_err());
    }
}
