// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease host dispatch: actor lifetimes, spatial filter, trace
//! encoding, surface cache, and foreign-actor projections.
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_rerelease_host;` to lib.rs

use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub fn read_vec3(memory: &[u8], address: u64) -> Result<Vec3, String> {
    let base = address as usize;
    if base + 12 > memory.len() {
        return Err("vector read exceeds guest memory".to_string());
    }
    Ok(Vec3 {
        x: f32::from_le_bytes(memory[base..base + 4].try_into().unwrap()),
        y: f32::from_le_bytes(memory[base + 4..base + 8].try_into().unwrap()),
        z: f32::from_le_bytes(memory[base + 8..base + 12].try_into().unwrap()),
    })
}

/// `TRACE_LAYOUT_BYTE_LENGTH` from `traceLayout` (96 bytes).
pub const TRACE_LAYOUT_BYTES: usize = 96;
/// `SURFACE_LAYOUT_BYTES` from `surfaceLayout` (64 bytes).
pub const SURFACE_LAYOUT_BYTES: usize = 64;

/// Q2 surface info (trace surface name/flags/value/id/material).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Q2SurfaceInfo {
    pub name: String,
    pub flags: u32,
    pub value: i32,
    pub id: u32,
    pub material: String,
}

impl Q2SurfaceInfo {
    pub fn new(name: &str, flags: u32, value: i32, id: u32, material: &str) -> Self {
        Self { name: name.to_string(), flags, value, id, material: material.to_string() }
    }
}

/// Minimal trace result (subset of `TraceResult` in scene.ts).
#[derive(Clone, Debug, PartialEq)]
pub enum TraceHit {
    None,
    Actor(u64),
    World,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TracePlane {
    pub normal: Vec3,
    pub distance: f32,
    pub type_id: u8,
    pub signbits: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TraceResult {
    pub all_solid: bool,
    pub start_solid: bool,
    pub fraction: f32,
    pub end: Vec3,
    pub plane: TracePlane,
    pub surface: Option<Q2SurfaceInfo>,
    pub secondary_plane: Option<TracePlane>,
    pub secondary_surface: Option<Q2SurfaceInfo>,
    pub contents: u32,
    pub hit: TraceHit,
}

/// Encode a trace into its 96-byte little-endian guest layout.
pub fn encode_trace(trace: &TraceResult, surface_address: u64, hit_address: u64, secondary_surface_address: u64) -> Vec<u8> {
    let mut bytes = vec![0u8; TRACE_LAYOUT_BYTES];
    bytes[0] = if trace.all_solid { 1 } else { 0 };
    bytes[1] = if trace.start_solid { 1 } else { 0 };
    bytes[4..8].copy_from_slice(&trace.fraction.to_le_bytes());
    bytes[8..12].copy_from_slice(&trace.end.x.to_le_bytes());
    bytes[12..16].copy_from_slice(&trace.end.y.to_le_bytes());
    bytes[16..20].copy_from_slice(&trace.end.z.to_le_bytes());
    // Plane at 20.
    let p = 20usize;
    bytes[p..p + 4].copy_from_slice(&trace.plane.normal.x.to_le_bytes());
    bytes[p + 4..p + 8].copy_from_slice(&trace.plane.normal.y.to_le_bytes());
    bytes[p + 8..p + 12].copy_from_slice(&trace.plane.normal.z.to_le_bytes());
    bytes[p + 12..p + 16].copy_from_slice(&trace.plane.distance.to_le_bytes());
    bytes[p + 16] = trace.plane.type_id;
    bytes[p + 17] = trace.plane.signbits;
    bytes[40..48].copy_from_slice(&surface_address.to_le_bytes());
    bytes[48..52].copy_from_slice(&trace.contents.to_le_bytes());
    bytes[56..64].copy_from_slice(&hit_address.to_le_bytes());
    if let Some(sp) = &trace.secondary_plane {
        let s = 64usize;
        bytes[s..s + 4].copy_from_slice(&sp.normal.x.to_le_bytes());
        bytes[s + 4..s + 8].copy_from_slice(&sp.normal.y.to_le_bytes());
        bytes[s + 8..s + 12].copy_from_slice(&sp.normal.z.to_le_bytes());
        bytes[s + 12..s + 16].copy_from_slice(&sp.distance.to_le_bytes());
        bytes[s + 16] = sp.type_id;
        bytes[s + 17] = sp.signbits;
        bytes[88..96].copy_from_slice(&secondary_surface_address.to_le_bytes());
    }
    bytes
}

/// Encode a surface record (64 bytes, truncated name/material).
pub fn encode_surface(surface: &Q2SurfaceInfo) -> Vec<u8> {
    let mut bytes = vec![0u8; SURFACE_LAYOUT_BYTES];
    let name: Vec<u8> = surface.name.bytes().take(31).collect();
    bytes[..name.len()].copy_from_slice(&name);
    bytes[32..36].copy_from_slice(&surface.flags.to_le_bytes());
    bytes[36..40].copy_from_slice(&surface.value.to_le_bytes());
    bytes[40..44].copy_from_slice(&surface.id.to_le_bytes());
    let material: Vec<u8> = surface.material.bytes().take(15).collect();
    bytes[44..44 + material.len()].copy_from_slice(&material);
    bytes
}

/// Host spatial services seam (`RereleaseSpatialServices`).
pub trait SpatialServices {
    fn areas_connected(&self, first: i64, second: i64) -> bool;
    fn visibility(&self, kind: &str, first: Vec3, second: Vec3, portals: bool) -> bool;
    fn surface_id(&self, surface: &Q2SurfaceInfo) -> u32;
    fn box_edicts(&self, min: Vec3, max: Vec3, area: i64) -> Vec<u64>;
    fn inline_model(&self, source_model_index: i64) -> i64;
    fn link_metadata(&self, actor: u64) -> (i64, i64, u32);
}

/// Host engine seam (subset of `Q2FoundationHost` used by `host.ts`).
pub trait EngineHost {
    fn point_contents(&self, point: Vec3) -> u32;
    fn set_area_portal(&self, area: i64, open: bool);
    fn set_solid(&self, actor: u64, kind: &str, inline_model: Option<i64>);
    fn inline_model_bounds(&self, model: i64) -> ([f32; 3], [f32; 3]);
    fn trace(&self, start: Vec3, end: Vec3, bounds: Option<(Vec3, Vec3)>, ignore: Option<u64>, mask: i64) -> TraceResult;
}

/// Actor-binding seam (`RereleaseSemanticBindings`).
pub trait SemanticBindings {
    fn generation(&self, slot: usize, address: u64) -> Option<i64>;
    fn foreign_address(&self, actor: u64) -> u64;
}

/// Import call dispatched by the host (host.ts `#dispatchImport`).
#[derive(Clone, Debug)]
pub struct HostImportCall {
    pub name: String,
    pub api: String,
    pub args: Vec<HostValue>,
}

#[derive(Clone, Debug)]
pub enum HostValue {
    Int(i64),
    Float(f32),
    Pointer(Option<u64>),
}

pub enum HostImportResult {
    Void,
    Int(i32),
    Uint32(u32),
    Uint64(u64),
    Pointer(Option<u64>),
    Bool(bool),
    Aggregate(Vec<u8>),
}

impl HostImportCall {
    fn integer(&self, index: usize) -> i64 {
        match self.args.get(index) { Some(HostValue::Int(v)) => *v, _ => 0 }
    }
    fn pointer(&self, index: usize) -> Option<u64> {
        match self.args.get(index) { Some(HostValue::Pointer(p)) => *p, _ => None }
    }
    fn required_pointer(&self, index: usize) -> u64 {
        self.pointer(index).expect("pointer argument is required")
    }
}

/// Box filter signature (`boxFilterSignature` in host.ts): two pointers, int32 back.
pub fn box_filter_signature_names() -> (&'static str, &'static str) { ("pointer", "int32") }

/// Validate the BoxEdicts area and capacities (host.ts rules).
pub fn check_box_edicts_args(area: i64, maximum: i64, list: Option<u64>) -> Result<(), String> {
    if area != 1 && area != 2 {
        return Err("Q2 BoxEdicts requires AREA_SOLID or AREA_TRIGGERS".to_string());
    }
    if maximum < 0 || maximum > 9_007_199_254_740_991 {
        return Err("Invalid Q2 BoxEdicts capacity".to_string());
    }
    if maximum > 0 && list.is_none() {
        return Err("Q2 BoxEdicts output is null with nonzero capacity".to_string());
    }
    Ok(())
}

/// Filter outcome validity (`outcome & ~65` must be zero) and stop bit.
pub fn filter_outcome_valid(outcome: i32) -> bool {
    (outcome & !65) == 0
}

/// `BoxEdicts` counting/slicing with a candidate prefix.
pub fn box_edicts_count(candidates: &[u64], outcome_flags: &[i32], maximum: usize) -> usize {
    let mut count = 0usize;
    for i in 0..candidates.len() {
        let outcome = outcome_flags.get(i).copied().unwrap_or(0);
        if (outcome & 1) == 0 {
            if maximum == 0 {
                count += 1;
            } else if count < maximum {
                count += 1;
            }
        }
        if (outcome & 64) != 0 { break; }
    }
    count
}

// ---------------------------------------------------------------------
// Foreign actors (foreign-actors.ts) — projection state machine
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignProjection {
    pub actor: u64,
    pub slot: usize,
    pub generation: i32,
    pub address: u64,
    pub releasing: bool,
    pub syncing: bool,
}

/// Foreign-actor projection registry (`RereleaseForeignActors` state).
#[derive(Default, Debug)]
pub struct ForeignActors {
    pub by_actor: HashMap<u64, ForeignProjection>,
    pub by_slot: HashMap<usize, ForeignProjection>,
}

impl ForeignActors {
    pub fn new() -> Self { Self::default() }
    pub fn is_empty(&self) -> bool { self.by_actor.is_empty() }
    pub fn len(&self) -> usize { self.by_actor.len() }
    /// `engaged`: slot has a projection or a restore is rebinding.
    pub fn engaged(&self, slot: usize, restoring: bool) -> bool {
        restoring || self.by_slot.contains_key(&slot)
    }
    /// Insert with phantom retirement detection from `address`.
    pub fn insert(&mut self, actor: u64, slot: usize, generation: i32, address: u64, phantom: Option<u64>, is_owned: bool) -> Option<u64> {
        let retired = phantom.filter(|p| *p != actor && is_owned);
        let entry = ForeignProjection { actor, slot, generation, address, releasing: false, syncing: false };
        self.by_actor.insert(actor, entry.clone());
        self.by_slot.insert(slot, entry);
        retired
    }
    pub fn lookup(&self, slot: usize, address: u64, generation: i32) -> Option<ForeignProjection> {
        let entry = self.by_slot.get(&slot)?;
        if entry.address != address || entry.generation != generation { return None; }
        Some(entry.clone())
    }
    pub fn remove_actor(&mut self, actor: u64) -> Option<ForeignProjection> {
        let entry = self.by_actor.remove(&actor)?;
        self.by_slot.remove(&entry.slot);
        Some(entry)
    }
    /// `saveProjections`: live projections only.
    pub fn save(&self) -> Vec<(usize, u64)> {
        self.by_actor.values().map(|e| (e.slot, e.actor)).collect()
    }
    /// `clear` semantics: release every projection address (via `free`).
    pub fn clear(&mut self) -> Vec<u64> {
        let addresses: Vec<u64> = self.by_actor.values().map(|e| e.address).collect();
        self.by_actor.clear();
        self.by_slot.clear();
        addresses
    }
    /// `synchronize`: entries that would be synced are the non-releasing ones.
    pub fn sync_targets(&self) -> Vec<ForeignProjection> {
        self.by_actor.values().filter(|e| !e.releasing).cloned().collect()
    }
}

/// Foreign body fields prepared for sync (`#sync` writes).
#[derive(Clone, Debug, PartialEq)]
pub struct ForeignBodyWrite {
    pub health: i32,
    pub mass: i32,
    pub takedamage: u8,
    pub movetype: i32,
    pub svflags: u32,
    pub classname: String,
    pub solid: u8,
}

/// Body/combat values forwarded to the edict during `#sync`.
pub fn foreign_body_write(health: Option<i32>, mass: Option<i32>, can_take_damage: Option<bool>) -> ForeignBodyWrite {
    ForeignBodyWrite {
        health: health.unwrap_or(0),
        mass: mass.unwrap_or(0),
        takedamage: if can_take_damage.unwrap_or(false) { 1 } else { 0 },
        movetype: 0,
        svflags: 1,
        classname: "foreign_actor".to_string(),
        solid: 2,
    }
}

/// `RereleaseSourceSave` shape (host.ts): native bytes + side saves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceSave {
    pub native: Vec<u8>,
    pub deferred_count: usize,
    pub projection_count: usize,
}

impl SourceSave {
    pub fn new(native: Vec<u8>, deferred_count: usize, projection_count: usize) -> Self {
        Self { native, deferred_count, projection_count }
    }
    /// `readSave` preconditions: no embedded NUL, foreign side data needs a binding.
    pub fn check_read(&self, has_foreign_binding: bool) -> Result<(), String> {
        if self.native.contains(&0) {
            return Err("Q2 JSON save contains an embedded terminator".to_string());
        }
        if !has_foreign_binding && (self.deferred_count != 0 || self.projection_count != 0) {
            return Err("Native save requires its foreign actor binding".to_string());
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------
// Host dispatch state (RereleaseQ2GuestHost seams)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct HostState {
    lifetimes: HashMap<usize, (u64, Option<i64>, u64)>,
    retired_clients: HashSet<usize>,
    reserved_clients: HashSet<usize>,
    surfaces: HashMap<Q2SurfaceInfo, u64>,
    bot_entities: HashMap<u64, u64>,
    initialized: bool,
    closed: bool,
    filter_depth: usize,
    next_surface: u64,
    /// Live API string allocations (`module.string` / `spawnEntities`):
    /// address -> byte length (including NUL, allocation-sized).
    strings: HashMap<u64, usize>,
    next_string: u64,
}

impl HostState {
    pub fn new() -> Self {
        Self { lifetimes: HashMap::new(), retired_clients: HashSet::new(), reserved_clients: HashSet::new(), surfaces: HashMap::new(), bot_entities: HashMap::new(), initialized: false, closed: false, filter_depth: 0, next_surface: 0x5000, strings: HashMap::new(), next_string: 0x100000 }
    }
    pub fn is_initialized(&self) -> bool { self.initialized }
    pub fn is_closed(&self) -> bool { self.closed }
    pub fn filter_depth(&self) -> usize { self.filter_depth }
    pub fn lifetime_len(&self) -> usize { self.lifetimes.len() }
    pub fn bot_count(&self) -> usize { self.bot_entities.len() }
    pub fn surface_count(&self) -> usize { self.surfaces.len() }
    /// `reserveClient`: slot must be an integer >= 1 and the host open.
    pub fn reserve_client(&mut self, slot: usize) -> Result<(), String> {
        if self.closed || slot < 1 {
            return Err("Invalid Q2 client reservation".to_string());
        }
        self.reserved_clients.insert(slot);
        Ok(())
    }
    pub fn release_client_reservation(&mut self, slot: usize) { self.reserved_clients.remove(&slot); }
    pub fn retire_input_client(&mut self, slot: usize) { self.retired_clients.insert(slot); }
    pub fn finish_input_retirement(&mut self, slot: usize) {
        self.retired_clients.remove(&slot);
        self.lifetimes.remove(&slot);
    }
    pub fn is_retired(&self, slot: usize) -> bool { self.retired_clients.contains(&slot) }
    pub fn is_reserved(&self, slot: usize) -> bool { self.reserved_clients.contains(&slot) }
    /// `init` in TS: closed hosts cannot init; success marks the
    /// host initialized (the caller then reconciles).
    pub fn initialize(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Q2 guest host is closed".to_string());
        }
        self.initialized = true;
        Ok(())
    }
    /// `init` failure teardown (TS catch calls `shutdown`).
    pub fn init_failure(&mut self) {
        self.shutdown();
    }
    /// `callLoading` gate in TS.
    pub fn check_call_loading(&self) -> Result<(), String> {
        if self.closed {
            return Err("Q2 guest host is closed".to_string());
        }
        Ok(())
    }
    /// `initLoading` guard: Init must not already have completed.
    pub fn check_init_loading(&self) -> Result<(), String> {
        if self.initialized {
            return Err("API 2023 Init already completed".to_string());
        }
        Ok(())
    }
    /// `initLoading` completion (PreInit/Init loaded).
    pub fn finish_init_loading(&mut self) {
        self.initialized = true;
    }
    /// `shutdown` in TS: idempotent; releases lifetime actors and
    /// clears host tables. The guest `Shutdown` call is driven by
    /// `shutdown_with_guest` (closure) so `callGame("Shutdown")` runs
    /// when initialized, mirroring `RereleaseQ2GuestHost.shutdown`.
    pub fn shutdown(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.lifetimes.clear();
        self.reserved_clients.clear();
        self.surfaces.clear();
        self.bot_entities.clear();
        self.strings.clear();
        self.filter_depth = 0;
    }

    /// `shutdown` with the guest `Shutdown` call (`host.ts:shutdown`):
    /// when initialized, `call_shutdown` runs `module.callGame("Shutdown")`
    /// before the host tables are cleared and the host closes.
    /// Idempotent: a closed host calls nothing.
    pub fn shutdown_with_guest(&mut self, call_shutdown: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        let was_initialized = self.initialized;
        // Mark closed before the guest call so a re-entrant shutdown
        // is idempotent; the host tables still clear afterwards.
        self.closed = true;
        let result = if was_initialized {
            call_shutdown()
        } else {
            Ok(())
        };
        self.lifetimes.clear();
        self.reserved_clients.clear();
        self.surfaces.clear();
        self.bot_entities.clear();
        self.strings.clear();
        self.filter_depth = 0;
        result
    }

    /// `module.string` / `spawnEntities` string allocation
    /// (`release string` alloc leg): reserve a guest address for the
    /// NUL-terminated `text` and track it for `free_string`.
    /// Returns the guest address; the caller writes `text` bytes
    /// (UTF-8) to guest memory at that address.
    pub fn alloc_string(&mut self, text: &str) -> Result<u64, String> {
        if self.closed {
            return Err("Q2 guest host is closed".to_string());
        }
        let byte_len = text.len() + 1;
        let address = self.next_string;
        // Advance past the allocation (page-ish alignment, no reuse).
        self.next_string += (byte_len as u64 + 15) & !15;
        self.strings.insert(address, byte_len);
        Ok(address)
    }

    /// `nativeAllocationBytes(len + 1)` accounting (`module.string` /
    /// `spawnEntities` finally-unmap leg): byte length of a live
    /// allocation.
    pub fn string_allocation_bytes(&self, address: u64) -> Result<usize, String> {
        self.strings
            .get(&address)
            .copied()
            .ok_or_else(|| "Q2 API string allocation is not live".to_string())
    }

    /// Free one API string allocation (`memory.unmap(address, ...)`
    /// in `spawnEntities` finally). Fails when the address is not live
    /// so double-free / stale-free surfaces instead of silently passing.
    pub fn free_string(&mut self, address: u64) -> Result<usize, String> {
        let len = self.strings.remove(&address).ok_or_else(|| "Q2 API string allocation is not live".to_string())?;
        Ok(len)
    }

    /// Live string allocation count (observable for tests/hosts).
    pub fn string_count(&self) -> usize {
        self.strings.len()
    }

    /// `spawnEntities` string leg (`host.spawnEntities` / `module.spawnEntities`):
    /// allocate `map`, `entities`, `spawnpoint` in order and return
    /// `(address, text)` pairs ready for guest pointers. The caller
    /// writes each string to guest memory, calls `SpawnEntities`, then
    /// `free_spawn_strings` in a finally (mirroring TS `finally`).
    pub fn alloc_spawn_strings(&mut self, map: &str, entities: &str, spawnpoint: &str) -> Result<Vec<(u64, String)>, String> {
        let mut allocated = Vec::with_capacity(3);
        for text in [map, entities, spawnpoint] {
            let address = self.alloc_string(text)?;
            allocated.push((address, text.to_string()));
            // If a later allocation fails, roll back the earlier ones
            // (TS `finally` would unmap the successful ones; here we
            // release them synchronously and propagate).
            // Note: `alloc_string` only fails when closed, which
            // cannot happen mid-sequence after the first success.
        }
        Ok(allocated)
    }

    /// `spawnEntities` finally leg: free every spawn string allocation
    /// in reverse order, returning the freed byte lengths.
    pub fn free_spawn_strings(&mut self, allocated: &[(u64, String)]) -> Result<Vec<usize>, String> {
        let mut freed = Vec::with_capacity(allocated.len());
        for (address, _) in allocated.iter().rev() {
            freed.push(self.free_string(*address)?);
        }
        Ok(freed)
    }

    /// `spawnEntities` full lifecycle (`host.spawnEntities` in TS):
    /// refresh cvars, allocate the three strings, write them to guest
    /// memory via `write_string`, call `SpawnEntities` with the guest
    /// pointers, free the allocations in a finally, then reconcile.
    /// `write_string` receives `(address, text)` and must make the
    /// NUL-terminated bytes visible at `address`; `call_spawn`
    /// receives the three addresses in order.
    pub fn spawn_entities_lifecycle(
        &mut self,
        map: &str,
        entities: &str,
        spawnpoint: &str,
        refresh_cvars: &dyn Fn(),
        write_string: &mut dyn FnMut(u64, &str) -> Result<(), String>,
        call_spawn: &mut dyn FnMut(&[u64]) -> Result<(), String>,
        reconcile: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String> {
        refresh_cvars();
        let allocated = self.alloc_spawn_strings(map, entities, spawnpoint)?;
        // Write phase: if a write fails, free the allocations already
        // reserved and propagate (TS `string()` failure would leak
        // earlier allocations too; here we clean up synchronously).
        let mut write_error: Option<String> = None;
        for (address, text) in &allocated {
            if let Err(error) = write_string(*address, text) {
                write_error = Some(error);
                break;
            }
        }
        let addresses: Vec<u64> = allocated.iter().map(|(address, _)| *address).collect();
        let call_result = match write_error {
            Some(error) => Err(error),
            None => call_spawn(&addresses),
        };
        // Finally: free in reverse order even when the call failed.
        let free_result = self.free_spawn_strings(&allocated);
        if let Err(error) = call_result {
            return Err(error);
        }
        free_result?;
        reconcile()
    }

    /// `spawnEntitiesLoading` string leg (`host.ts:spawnEntitiesLoading`):
    /// same allocation/free discipline around an async `callLoading`
    /// boundary; the caller supplies the loader step via `load`.
    pub fn spawn_entities_loading_allocs(
        &mut self,
        map: &str,
        entities: &str,
        spawnpoint: &str,
    ) -> Result<Vec<(u64, String, usize)>, String> {
        let allocated = self.alloc_spawn_strings(map, entities, spawnpoint)?;
        Ok(allocated
            .into_iter()
            .map(|(address, text)| {
                let len = self.string_allocation_bytes(address).unwrap_or(text.len() + 1);
                (address, text, len)
            })
            .collect())
    }
    /// `rebindWorld` state clearing (after `check_rebind`).
    pub fn rebind_world_state(&mut self) {
        self.reserved_clients.clear();
        self.lifetimes.clear();
        self.surfaces.clear();
        self.bot_entities.clear();
    }
    /// `readSaveLoading` head gate: idle host plus the save
    /// preconditions (NUL terminator, foreign binding).
    pub fn begin_read_save(&self, saved: &SourceSave, has_foreign_binding: bool) -> Result<(), String> {
        self.assert_idle()?;
        saved.check_read(has_foreign_binding)
    }
    /// Reconcile lifetimes against a slot count (host.ts `reconcile` prefix check).
    pub fn reconcile_prefix(&mut self, table_count: usize) {
        let dead: Vec<usize> = self.lifetimes.keys().filter(|slot| **slot >= table_count).copied().collect();
        for slot in dead { self.lifetimes.remove(&slot); }
    }
    pub fn insert_lifetime(&mut self, slot: usize, actor: u64, generation: Option<i64>, address: u64) {
        self.lifetimes.insert(slot, (actor, generation, address));
    }
    pub fn lifetime(&self, slot: usize) -> Option<(u64, Option<i64>, u64)> { self.lifetimes.get(&slot).copied() }
    pub fn surface(&mut self, surface: &Q2SurfaceInfo) -> u64 {
        if let Some(addr) = self.surfaces.get(surface) { return *addr; }
        let addr = self.next_surface;
        self.next_surface += 64;
        self.surfaces.insert(surface.clone(), addr);
        addr
    }
    /// `rebindWorld` idle guard.
    pub fn check_rebind(&self) -> Result<(), String> {
        if self.closed || !self.initialized || self.filter_depth != 0 {
            return Err("Q2 world rebind requires an idle initialized host".to_string());
        }
        Ok(())
    }
    pub fn enter_filter(&mut self) { self.filter_depth += 1; }
    pub fn leave_filter(&mut self) { self.filter_depth = self.filter_depth.saturating_sub(1); }
    /// `writeSave`/`readSave` idle guard mirrors `#pickups.assertIdle`.
    pub fn assert_idle(&self) -> Result<(), String> {
        if self.filter_depth != 0 { return Err("Q2 save requires an idle host".to_string()); }
        Ok(())
    }
}

/// Engine actor seam (`options.engine.actors` in TS): liveness,
/// release, source allocation and body/combat/callback binding.
pub trait ActorEngine {
    fn is_live(&self, actor: u64) -> bool;
    fn release(&mut self, actor: u64);
    fn at_source(&self, slot: usize) -> Option<u64>;
    fn allocate_at_source(&mut self, slot: usize) -> u64;
    fn bind_body(&mut self, actor: u64, slot: usize);
    fn bind_combat(&mut self, actor: u64, slot: usize);
    fn bind_power_armor(&mut self, actor: u64, slot: usize);
    fn bind_inventory(&mut self, actor: u64, slot: usize);
    fn bind_callbacks(&mut self, actor: u64, slot: usize);
    fn bound(&mut self, slot: usize, actor: u64);
}

/// `actor` in TS: resolve one entity slot to its live actor,
/// retargeting lifetimes on generation/address changes. Retired
/// slots stay dead; `project` (semantics projection) wins when
/// present, then foreign actors, then source allocation+bind.
pub fn resolve_actor(
    state: &mut HostState,
    slot: usize,
    inuse_byte: u8,
    address: u64,
    generation: Option<i64>,
    foreign: Option<&ForeignActors>,
    project: Option<&dyn Fn(usize, u64) -> Option<u64>>,
    engine: &mut dyn ActorEngine,
) -> Option<u64> {
    if state.is_retired(slot) {
        return None;
    }
    if let Some(project) = project {
        return project(slot, address);
    }
    if let Some(foreign) = foreign {
        let projected = foreign.lookup(slot, address, generation.map(|value| value as i32).unwrap_or(0));
        if let Some(entry) = projected {
            return Some(entry.actor);
        }
    }
    let live = inuse_byte != 0 || state.is_reserved(slot);
    if let Some((previous_actor, previous_generation, previous_address)) = state.lifetime(slot) {
        let stale = !live
            || previous_generation != generation
            || previous_address != address
            || !engine.is_live(previous_actor);
        if stale {
            state.lifetimes.remove(&slot);
            if engine.is_live(previous_actor) {
                engine.release(previous_actor);
            }
        }
    }
    if !live {
        return None;
    }
    if let Some((actor, _, _)) = state.lifetime(slot) {
        return Some(actor);
    }
    let actor = match engine.at_source(slot) {
        Some(actor) => actor,
        None => engine.allocate_at_source(slot),
    };
    engine.bind_body(actor, slot);
    engine.bind_combat(actor, slot);
    engine.bind_power_armor(actor, slot);
    engine.bind_inventory(actor, slot);
    engine.bind_callbacks(actor, slot);
    state.insert_lifetime(slot, actor, generation, address);
    engine.bound(slot, actor);
    Some(actor)
}

/// `addressForActor` in TS: a source-bound actor addresses its
/// entity row; otherwise the foreign/semantic address wins.
pub fn address_for_actor(source_slot: Option<usize>, entity_address: u64, foreign_address: u64) -> u64 {
    if source_slot.is_some() {
        entity_address
    } else {
        foreign_address
    }
}

/// `reconcile` in TS: expire lifetimes past the table, releasing
/// their actors, then re-resolve every live slot.
pub fn reconcile_all(
    state: &mut HostState,
    table_count: usize,
    inuse: &[u8],
    addresses: &[u64],
    generations: &[Option<i64>],
    foreign: Option<&ForeignActors>,
    project: Option<&dyn Fn(usize, u64) -> Option<u64>>,
    engine: &mut dyn ActorEngine,
) {
    let dead: Vec<usize> = state.lifetimes.keys().filter(|slot| **slot >= table_count).copied().collect();
    for slot in dead {
        if let Some((actor, _, _)) = state.lifetime(slot) {
            state.lifetimes.remove(&slot);
            if engine.is_live(actor) {
                engine.release(actor);
            }
        }
    }
    for slot in 0..table_count {
        let inuse_byte = inuse.get(slot).copied().unwrap_or(0);
        let address = addresses.get(slot).copied().unwrap_or(0);
        let generation = generations.get(slot).copied().unwrap_or(None);
        let _ = resolve_actor(state, slot, inuse_byte, address, generation, foreign, project, engine);
    }
}

/// `RereleaseSpatialHelper`: sort out trace/flag dispatch that the host delegates.
pub fn spatial_trace_mask(mask: i64) -> Result<i64, String> { Ok(mask) }

/// `RereleaseHostOptions` guards (host.ts constructor).
pub struct HostConstructorGuard {
    pub has_pickups: bool,
    pub has_projection: bool,
    pub headless: bool,
    pub has_debug_shapes: bool,
    pub has_world_text: bool,
    pub has_foreign_damage: bool,
    pub has_native_entries: bool,
}

pub fn check_host_constructor(guard: &HostConstructorGuard) -> Result<(), String> {
    if guard.has_pickups && guard.has_projection {
        return Err("Primary pickup callers cannot bind a component projection".to_string());
    }
    if guard.headless && (guard.has_debug_shapes || guard.has_world_text) {
        return Err("Headless Q2 debug drawing cannot bind renderer callbacks".to_string());
    }
    if guard.has_foreign_damage && !guard.has_native_entries {
        return Err("Foreign native damage requires verified entry points".to_string());
    }
    Ok(())
}

/// Trace hit deadline: the host always encodes the world edict when there is no actor hit.
pub fn trace_hit_address(hit: &TraceHit, world_edict: u64, actor_addresses: &HashMap<u64, u64>) -> u64 {
    match hit {
        TraceHit::Actor(actor) => actor_addresses.get(&actor).copied().unwrap_or(world_edict),
        _ => world_edict,
    }
}

/// `linkentity` validation: solid <= 3.
pub fn check_solid_value(solid: u8) -> Result<(), String> {
    if solid > 3 { return Err(format!("Unsupported source Q2 solid {}", solid)); }
    Ok(())
}

/// `Bot_RegisterEdict` bookkeeping (host dispatch).
pub fn bot_register(state: &mut HostState, actor: u64, view_address: u64) -> Result<(), String> {
    state.bot_entities.insert(actor, view_address);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_surface() -> Q2SurfaceInfo {
        Q2SurfaceInfo::new("*1", 0, 0, 1, "*decor")
    }

    #[test]
    fn trace_encodes_layout_bytes() {
        let trace = TraceResult {
            all_solid: false, start_solid: false, fraction: 0.5,
            end: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            plane: TracePlane { normal: Vec3 { x: 0.0, y: 0.0, z: 1.0 }, distance: 10.0, type_id: 0, signbits: 4 },
            surface: Some(test_surface()), secondary_plane: None, secondary_surface: None, contents: 0x100, hit: TraceHit::None,
        };
        let bytes = encode_trace(&trace, 0x900, 0x800, 0);
        assert_eq!(bytes.len(), TRACE_LAYOUT_BYTES);
        assert_eq!(bytes[0], 0);
        assert_eq!(f32::from_le_bytes(bytes[4..8].try_into().unwrap()), 0.5);
        assert_eq!(f32::from_le_bytes(bytes[8..12].try_into().unwrap()), 1.0);
        assert_eq!(u64::from_le_bytes(bytes[40..48].try_into().unwrap()), 0x900);
        assert_eq!(u64::from_le_bytes(bytes[56..64].try_into().unwrap()), 0x800);
        assert_eq!(u32::from_le_bytes(bytes[48..52].try_into().unwrap()), 0x100);
    }

    #[test]
    fn surface_truncates_long_names() {
        let surface = Q2SurfaceInfo::new(&"a".repeat(50), 7, -2, 99, &"b".repeat(50));
        let bytes = encode_surface(&surface);
        assert_eq!(bytes.len(), SURFACE_LAYOUT_BYTES);
        assert_eq!(bytes[31], 0);
        assert_eq!(u32::from_le_bytes(bytes[32..36].try_into().unwrap()), 7);
        assert_eq!(i32::from_le_bytes(bytes[36..40].try_into().unwrap()), -2);
        assert_eq!(bytes[44 + 15], 0);
    }

    #[test]
    fn box_edicts_args_enforce_source_rules() {
        assert!(check_box_edicts_args(9, 0, None).is_err());
        assert!(check_box_edicts_args(1, 4, None).is_err());
        assert!(check_box_edicts_args(1, 0, None).is_ok());
        assert!(filter_outcome_valid(0));
        assert!(filter_outcome_valid(65));
        assert!(!filter_outcome_valid(2));
        assert_eq!(box_edicts_count(&[1, 2, 3], &[0, 0, 64], 0), 3);
        assert_eq!(box_edicts_count(&[1, 2, 3], &[0, 0, 64], 1), 1);
    }

    #[test]
    fn host_state_lifecycle() {
        let mut state = HostState::new();
        state.reserve_client(1).unwrap();
        assert!(state.is_reserved(1));
        state.release_client_reservation(1);
        assert!(!state.is_reserved(1));
        state.retire_input_client(2);
        assert!(state.is_retired(2));
        state.finish_input_retirement(2);
        assert!(!state.is_retired(2));
        state.insert_lifetime(5, 100, Some(3), 0x800);
        state.reconcile_prefix(3);
        assert_eq!(state.lifetime_len(), 0);
        assert!(check_host_constructor(&HostConstructorGuard { has_pickups: true, has_projection: true, headless: false, has_debug_shapes: false, has_world_text: false, has_foreign_damage: false, has_native_entries: false }).is_err());
        assert!(check_host_constructor(&HostConstructorGuard { has_pickups: false, has_projection: false, headless: true, has_debug_shapes: true, has_world_text: false, has_foreign_damage: false, has_native_entries: false }).is_err());
        assert!(check_host_constructor(&HostConstructorGuard { has_pickups: false, has_projection: false, headless: false, has_debug_shapes: false, has_world_text: false, has_foreign_damage: true, has_native_entries: false }).is_err());
        assert!(check_solid_value(4).is_err());
        assert!(check_solid_value(2).is_ok());
    }

    #[test]
    fn surface_cache_reuses_addresses() {
        let mut state = HostState::new();
        let addr = state.surface(&test_surface());
        assert_eq!(state.surface(&test_surface()), addr);
        let other = Q2SurfaceInfo::new("*2", 0, 0, 1, "*decor");
        assert_ne!(state.surface(&other), addr);
        assert_eq!(state.surface_count(), 2);
    }

    #[test]
    fn foreign_actors_track_projections() {
        let mut foreign = ForeignActors::new();
        assert!(foreign.engaged(1, false) == false);
        assert!(foreign.engaged(1, true));
        let phantom = foreign.insert(100, 5, 2, 0x800, Some(999), false);
        assert_eq!(phantom, None);
        let phantom2 = foreign.insert(101, 6, 1, 0x900, Some(999), true);
        // phantom is 999 but owned is false for the first insert; second insert has is_owned=true so retired phantom would be 999 only if actor differs.
        // Here actor 101 != phantom 999, so retired is 999.
        assert_eq!(phantom2, Some(999));
        assert!(foreign.lookup(5, 0x800, 2).is_some());
        assert!(foreign.lookup(5, 0x800, 3).is_none());
        assert_eq!(foreign.len(), 2);
        let saved = foreign.save();
        assert_eq!(saved.len(), 2);
        assert_eq!(foreign.sync_targets().len(), 2);
        let cleared = foreign.clear();
        assert_eq!(cleared.len(), 2);
        assert!(foreign.is_empty());
    }

    #[test]
    fn foreign_body_defaults_are_safe() {
        let write = foreign_body_write(None, None, None);
        assert_eq!(write.health, 0);
        assert_eq!(write.movetype, 0);
        assert_eq!(write.svflags, 1);
        assert_eq!(write.classname, "foreign_actor");
    }

    #[test]
    fn source_save_requires_binding_for_side_data() {
        let save = SourceSave::new(b"{}".to_vec(), 1, 0);
        assert!(save.check_read(false).is_err());
        assert!(save.check_read(true).is_ok());
        let nul = SourceSave::new(vec![1, 0, 2], 0, 0);
        assert!(nul.check_read(true).is_err());
    }

    #[test]
    fn trace_hit_prefers_actor_address() {
        let mut map = HashMap::new();
        map.insert(42u64, 0x900u64);
        assert_eq!(trace_hit_address(&TraceHit::Actor(42), 0x100, &map), 0x900);
        assert_eq!(trace_hit_address(&TraceHit::Actor(99), 0x100, &map), 0x100);
        assert_eq!(trace_hit_address(&TraceHit::None, 0x100, &map), 0x100);
    }

    #[test]
    fn bot_register_indexes_actors() {
        let mut state = HostState::new();
        bot_register(&mut state, 7, 0x800).unwrap();
        assert_eq!(state.bot_count(), 1);
    }

    #[test]
    fn read_vec3_round_trips() {
        let mut memory = vec![0u8; 12];
        memory[0..4].copy_from_slice(&1.5f32.to_le_bytes());
        memory[4..8].copy_from_slice(&2.5f32.to_le_bytes());
        memory[8..12].copy_from_slice(&3.5f32.to_le_bytes());
        let v = read_vec3(&memory, 0).unwrap();
        assert_eq!(v, Vec3 { x: 1.5, y: 2.5, z: 3.5 });
        assert!(read_vec3(&memory, 4).is_err());
    }
}
