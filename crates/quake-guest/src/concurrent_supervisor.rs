// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified, game-agnostic concurrent multi-language guest mod supervisor.
//!
//! [`ConcurrentGuestSupervisor`] runs an unbounded list of guest mods written in
//! any mix of Quake VM/native languages — QuakeC `.dat` ([`QcMachine`]), x86/x64
//! PE `.dll` ([`EmulatedQ2DllHost`]), LP64 ELF `.so` ([`NativeQ2Library`] or
//! in-process C-ABI export tables), Quake III `.qvm` ([`QvmModule`]), and native
//! Quake III `.so`/`.dll` ([`NativeQ3Library`] / `vmMain`) — concurrently in the
//! exact same simulation tick against one shared entity table, one shared world
//! trace host, and one shared event sink.
//!
//! Composition executes deterministically in three phases per tick:
//! `Observe` -> `Transform` -> `Replace`.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::rc::Rc;

use crate::native_so::{
    classic_game_import_table, rerelease_game_import_table, ClassicGameExportC, ClassicGameImportC,
    NativeQ2Library, NativeQ3Library, RereleaseGameExportC, RereleaseGameImportC,
};
use crate::q2_emulated_dll::EmulatedQ2DllHost;
use crate::qc_builtins::{create_builtins, QcHostHandler, QcHostKind};
use crate::qc_machine::QcMachine;
use crate::qvm_import::{AbiProfile, QvmRole};
use crate::qvm_memory::QvmMemory;
use crate::qvm_module::{QvmModule, QvmSemantics};
use crate::qvm_syscall_host::QvmSyscallHost;

/// Guest runtime language/binary family hosted by [`ConcurrentGuestSupervisor`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GuestLanguage {
    /// Quake 1 / QuakeWorld / Quake Rerelease `progs.dat` bytecode VM.
    QuakeC,
    /// Quake II x86 or x86-64 Windows PE `.dll` (Classic API v3 or Rerelease API v2023).
    Q2PeDll,
    /// Quake II native LP64 ELF `.so` or in-process C-ABI game library.
    Q2NativeSo,
    /// Quake III Arena `.qvm` bytecode VM (`qagame` / `cgame` / `ui`).
    Q3Qvm,
    /// Quake III Arena native `.so` / `.dll` (`dllEntry` + `vmMain`).
    Q3NativeSo,
}

/// Deterministic composition phase for a supervised guest mod.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModCompositionMode {
    /// Read-only observer: executes first against a snapshot of the shared
    /// entity table. May issue trace queries and emit events, but cannot mutate
    /// authoritative entity state.
    Observe,
    /// Incremental mutator: executes after all `Observe` guests in registration
    /// order, reading the latest shared entity state and committing mutations
    /// back into the shared entity table for subsequent guests in the same tick.
    Transform,
    /// Authoritative replacer: executes last in registration order against the
    /// shared entity table and marks the tick as having replaced base simulation
    /// logic.
    Replace,
}

/// Unified, game-agnostic entity record shared across all concurrent guest VMs.
#[derive(Clone, Debug, PartialEq)]
pub struct SharedEntity {
    pub id: u32,
    pub in_use: bool,
    pub classname: String,
    pub origin: [f32; 3],
    pub velocity: [f32; 3],
    pub angles: [f32; 3],
    pub mins: [f32; 3],
    pub maxs: [f32; 3],
    pub health: f32,
    pub max_health: f32,
    pub armor: f32,
    pub solid: u32,
    pub flags: u32,
    pub effects: u32,
    pub model_index: i32,
    pub frame: i32,
    pub skin: i32,
    pub owner_id: Option<u32>,
    pub custom_fields: BTreeMap<String, f32>,
    pub custom_strings: BTreeMap<String, String>,
    pub last_modified_by: Option<String>,
    pub revision: u64,
}

impl SharedEntity {
    /// Construct a default in-use entity with the given slot ID and classname.
    pub fn new(id: u32, classname: impl Into<String>) -> Self {
        Self {
            id,
            in_use: true,
            classname: classname.into(),
            origin: [0.0; 3],
            velocity: [0.0; 3],
            angles: [0.0; 3],
            mins: [-16.0, -16.0, -24.0],
            maxs: [16.0, 16.0, 32.0],
            health: 100.0,
            max_health: 100.0,
            armor: 0.0,
            solid: 0,
            flags: 0,
            effects: 0,
            model_index: 0,
            frame: 0,
            skin: 0,
            owner_id: None,
            custom_fields: BTreeMap::new(),
            custom_strings: BTreeMap::new(),
            last_modified_by: None,
            revision: 0,
        }
    }

    fn bump_revision(&mut self, mod_id: &str) {
        self.revision = self.revision.saturating_add(1);
        self.last_modified_by = Some(mod_id.to_string());
    }
}

/// Shared entity table projected into and harvested back from every guest runtime.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SharedEntityTable {
    entities: BTreeMap<u32, SharedEntity>,
    next_id: u32,
}

impl SharedEntityTable {
    /// Create an empty entity table (slot `0` reserved for `worldspawn`).
    pub fn new() -> Self {
        let mut table = Self {
            entities: BTreeMap::new(),
            next_id: 1,
        };
        let mut world = SharedEntity::new(0, "worldspawn");
        world.health = 0.0;
        world.max_health = 0.0;
        table.entities.insert(0, world);
        table
    }

    /// Spawn a new entity at the next available slot ID and return its mutable reference.
    pub fn spawn(&mut self, classname: impl Into<String>) -> &mut SharedEntity {
        while self.entities.contains_key(&self.next_id) {
            self.next_id = self.next_id.saturating_add(1);
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.entities.insert(id, SharedEntity::new(id, classname));
        self.entities.get_mut(&id).expect("just inserted")
    }

    /// Insert or overwrite a specific entity slot.
    pub fn insert(&mut self, entity: SharedEntity) {
        if entity.id >= self.next_id {
            self.next_id = entity.id.saturating_add(1);
        }
        self.entities.insert(entity.id, entity);
    }

    /// Borrow an entity by slot ID.
    pub fn get(&self, id: u32) -> Option<&SharedEntity> {
        self.entities.get(&id)
    }

    /// Mutably borrow an entity by slot ID.
    pub fn get_mut(&mut self, id: u32) -> Option<&mut SharedEntity> {
        self.entities.get_mut(&id)
    }

    /// Mark an entity slot as removed/unused.
    pub fn remove(&mut self, id: u32) -> bool {
        if id == 0 {
            return false;
        }
        if let Some(ent) = self.entities.get_mut(&id) {
            ent.in_use = false;
            true
        } else {
            false
        }
    }

    /// Number of tracked slots (including worldspawn).
    pub fn len(&self) -> usize {
        self.entities.len()
    }

    /// True if no entities exist in the table.
    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// Highest allocated slot ID.
    pub fn max_id(&self) -> u32 {
        self.entities.keys().next_back().copied().unwrap_or(0)
    }

    /// Iterate over all slots in ascending ID order.
    pub fn iter(&self) -> impl Iterator<Item = (&u32, &SharedEntity)> {
        self.entities.iter()
    }

    /// Iterate mutably over all slots in ascending ID order.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&u32, &mut SharedEntity)> {
        self.entities.iter_mut()
    }
}

/// Game-agnostic trace query submitted by any guest VM (QC `traceline`, Q2
/// `gi.trace`, Q3 `G_TRACE`).
#[derive(Clone, Debug, PartialEq)]
pub struct SharedTraceRequest {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub mins: [f32; 3],
    pub maxs: [f32; 3],
    pub pass_entity: Option<u32>,
    pub content_mask: u32,
}

/// Game-agnostic trace result returned to any guest VM.
#[derive(Clone, Debug, PartialEq)]
pub struct SharedTraceResult {
    pub all_solid: bool,
    pub start_solid: bool,
    pub fraction: f32,
    pub end_pos: [f32; 3],
    pub plane_normal: [f32; 3],
    pub plane_dist: f32,
    pub contents: i32,
    pub hit_entity: Option<u32>,
}

impl SharedTraceResult {
    /// Unobstructed trace reaching `end`.
    pub fn open(end: [f32; 3]) -> Self {
        Self {
            all_solid: false,
            start_solid: false,
            fraction: 1.0,
            end_pos: end,
            plane_normal: [0.0, 0.0, 1.0],
            plane_dist: 0.0,
            contents: 0,
            hit_entity: None,
        }
    }
}

/// Shared world-collision/query interface implemented by the host engine.
pub trait SharedTraceHost {
    fn trace_box(&self, request: &SharedTraceRequest) -> SharedTraceResult;
    fn point_contents(&self, _point: [f32; 3]) -> i32 {
        0
    }
}

/// Default unobstructed trace host (empty space).
#[derive(Clone, Copy, Debug, Default)]
pub struct OpenSpaceTraceHost;

impl SharedTraceHost for OpenSpaceTraceHost {
    fn trace_box(&self, request: &SharedTraceRequest) -> SharedTraceResult {
        SharedTraceResult::open(request.end)
    }
}

/// Simple analytic horizontal floor plane (`z = floor_z`) trace host, useful for
/// headless integration tests and floor-snap verification across VMs.
#[derive(Clone, Copy, Debug)]
pub struct FloorPlaneTraceHost {
    pub floor_z: f32,
    pub contents: i32,
}

impl SharedTraceHost for FloorPlaneTraceHost {
    fn trace_box(&self, request: &SharedTraceRequest) -> SharedTraceResult {
        let min_z = request.mins[2];
        let start_z = request.start[2] + min_z;
        let end_z = request.end[2] + min_z;
        if start_z < self.floor_z && end_z < self.floor_z {
            return SharedTraceResult {
                all_solid: true,
                start_solid: true,
                fraction: 0.0,
                end_pos: request.start,
                plane_normal: [0.0, 0.0, 1.0],
                plane_dist: self.floor_z,
                contents: self.contents,
                hit_entity: Some(0),
            };
        }
        if start_z >= self.floor_z && end_z < self.floor_z {
            let dz = start_z - end_z;
            let frac = if dz > 0.0 {
                ((start_z - self.floor_z) / dz).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let end_pos = [
                request.start[0] + (request.end[0] - request.start[0]) * frac,
                request.start[1] + (request.end[1] - request.start[1]) * frac,
                request.start[2] + (request.end[2] - request.start[2]) * frac,
            ];
            return SharedTraceResult {
                all_solid: false,
                start_solid: false,
                fraction: frac,
                end_pos,
                plane_normal: [0.0, 0.0, 1.0],
                plane_dist: self.floor_z,
                contents: self.contents,
                hit_entity: Some(0),
            };
        }
        SharedTraceResult::open(request.end)
    }

    fn point_contents(&self, point: [f32; 3]) -> i32 {
        if point[2] < self.floor_z {
            self.contents
        } else {
            0
        }
    }
}

/// Host-visible event emitted by any supervised guest mod during a tick.
#[derive(Clone, Debug, PartialEq)]
pub enum GuestHostEvent {
    Print {
        source_mod: String,
        level: u8,
        text: String,
    },
    Sound {
        source_mod: String,
        entity_id: u32,
        channel: u8,
        sample: String,
        volume: f32,
        attenuation: f32,
    },
    EntityModified {
        source_mod: String,
        entity_id: u32,
    },
    TracePerformed {
        source_mod: String,
        start: [f32; 3],
        end: [f32; 3],
        fraction: f32,
        hit_entity: Option<u32>,
    },
    Custom {
        source_mod: String,
        tag: String,
        payload: Vec<i32>,
    },
}

/// Per-mod execution telemetry for a single supervisor tick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModExecutionSummary {
    pub mod_id: String,
    pub language: GuestLanguage,
    pub composition: ModCompositionMode,
    pub mutated_entities: Vec<u32>,
    pub emitted_events: usize,
}

/// Combined outcome of one [`ConcurrentGuestSupervisor::step_tick`] call.
#[derive(Clone, Debug, PartialEq)]
pub struct SupervisorTickReport {
    pub tick: u64,
    pub time_secs: f64,
    pub executed_mods: Vec<ModExecutionSummary>,
    pub events: Vec<GuestHostEvent>,
    pub replaced_base_simulation: bool,
}

/// Runtime context passed into a guest mod for one tick.
pub struct SupervisorTickContext<'a> {
    pub mod_id: &'a str,
    pub composition: ModCompositionMode,
    pub tick: u64,
    pub time_secs: f64,
    pub dt_secs: f32,
    pub entities: &'a mut SharedEntityTable,
    pub trace_host: &'a dyn SharedTraceHost,
    pub events: &'a mut Vec<GuestHostEvent>,
}

/// Common interface implemented by every guest runtime (QuakeC, Q2 PE DLL,
/// Q2 ELF `.so` / C-ABI, Q3 QVM, Q3 native `.so`/`.dll`).
pub trait ConcurrentGuestRuntime {
    fn language(&self) -> GuestLanguage;
    fn step_tick(&mut self, ctx: &mut SupervisorTickContext<'_>) -> Result<(), String>;
}

struct RegisteredGuest {
    mod_id: String,
    composition: ModCompositionMode,
    enabled: bool,
    runtime: Box<dyn ConcurrentGuestRuntime>,
}

/// Unified, game-agnostic supervisor hosting an unbounded stack of concurrent
/// guest mods across any combination of QuakeC, Q2 PE/ELF, and Q3 QVM/native
/// runtimes against one shared entity/trace/event interface.
pub struct ConcurrentGuestSupervisor {
    entities: SharedEntityTable,
    trace_host: Box<dyn SharedTraceHost>,
    guests: Vec<RegisteredGuest>,
    tick: u64,
    time_secs: f64,
}

impl Default for ConcurrentGuestSupervisor {
    fn default() -> Self {
        Self::new(Box::new(OpenSpaceTraceHost))
    }
}

impl ConcurrentGuestSupervisor {
    /// Create a new supervisor backed by `trace_host`.
    pub fn new(trace_host: Box<dyn SharedTraceHost>) -> Self {
        Self {
            entities: SharedEntityTable::new(),
            trace_host,
            guests: Vec::new(),
            tick: 0,
            time_secs: 0.0,
        }
    }

    /// Replace the shared world trace host.
    pub fn set_trace_host(&mut self, trace_host: Box<dyn SharedTraceHost>) {
        self.trace_host = trace_host;
    }

    /// Borrow the shared entity table.
    pub fn entities(&self) -> &SharedEntityTable {
        &self.entities
    }

    /// Mutably borrow the shared entity table.
    pub fn entities_mut(&mut self) -> &mut SharedEntityTable {
        &mut self.entities
    }

    /// Register a guest runtime in any language with an explicit composition phase.
    /// There is no upper bound on the number of concurrently registered mods.
    pub fn register_guest(
        &mut self,
        mod_id: impl Into<String>,
        composition: ModCompositionMode,
        runtime: Box<dyn ConcurrentGuestRuntime>,
    ) -> Result<(), String> {
        let mod_id = mod_id.into();
        if mod_id.is_empty() {
            return Err("guest mod_id must not be empty".to_string());
        }
        if self.guests.iter().any(|g| g.mod_id == mod_id) {
            return Err(format!("duplicate guest mod_id '{mod_id}'"));
        }
        self.guests.push(RegisteredGuest {
            mod_id,
            composition,
            enabled: true,
            runtime,
        });
        Ok(())
    }

    /// Enable or disable a registered guest mod without removing it.
    pub fn set_guest_enabled(&mut self, mod_id: &str, enabled: bool) -> bool {
        if let Some(guest) = self.guests.iter_mut().find(|g| g.mod_id == mod_id) {
            guest.enabled = enabled;
            true
        } else {
            false
        }
    }

    /// Remove a registered guest mod by ID.
    pub fn unregister_guest(&mut self, mod_id: &str) -> bool {
        let before = self.guests.len();
        self.guests.retain(|g| g.mod_id != mod_id);
        self.guests.len() != before
    }

    /// Number of currently registered guest mods.
    pub fn guest_count(&self) -> usize {
        self.guests.len()
    }

    /// Registered guest metadata `(mod_id, language, composition, enabled)`.
    pub fn registered_guests(&self) -> Vec<(String, GuestLanguage, ModCompositionMode, bool)> {
        self.guests
            .iter()
            .map(|g| {
                (
                    g.mod_id.clone(),
                    g.runtime.language(),
                    g.composition,
                    g.enabled,
                )
            })
            .collect()
    }

    /// Current simulation tick index.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Current simulation clock in seconds.
    pub fn time_secs(&self) -> f64 {
        self.time_secs
    }

    /// Advance all enabled guest mods by one simulation tick (`dt_secs`) in
    /// strict `Observe -> Transform -> Replace` composition order.
    pub fn step_tick(&mut self, dt_secs: f32) -> Result<SupervisorTickReport, String> {
        self.tick = self.tick.saturating_add(1);
        self.time_secs += dt_secs as f64;
        let current_tick = self.tick;
        let current_time = self.time_secs;

        let mut events = Vec::new();
        let mut executed_mods = Vec::new();
        let mut replaced_base_simulation = false;

        let phases = [
            ModCompositionMode::Observe,
            ModCompositionMode::Transform,
            ModCompositionMode::Replace,
        ];

        for phase in phases {
            for idx in 0..self.guests.len() {
                if !self.guests[idx].enabled || self.guests[idx].composition != phase {
                    continue;
                }
                let mod_id = self.guests[idx].mod_id.clone();
                let language = self.guests[idx].runtime.language();
                let event_start = events.len();

                let mut mutated_entities = Vec::new();
                if phase == ModCompositionMode::Observe {
                    // Observers run against a cloned snapshot so any incidental
                    // write inside a guest VM cannot mutate authoritative state.
                    let mut shadow = self.entities.clone();
                    let mut ctx = SupervisorTickContext {
                        mod_id: &mod_id,
                        composition: phase,
                        tick: current_tick,
                        time_secs: current_time,
                        dt_secs,
                        entities: &mut shadow,
                        trace_host: self.trace_host.as_ref(),
                        events: &mut events,
                    };
                    self.guests[idx].runtime.step_tick(&mut ctx)?;
                } else {
                    let before_snapshot: BTreeMap<u32, SharedEntity> = self
                        .entities
                        .iter()
                        .map(|(&id, ent)| (id, ent.clone()))
                        .collect();
                    let mut ctx = SupervisorTickContext {
                        mod_id: &mod_id,
                        composition: phase,
                        tick: current_tick,
                        time_secs: current_time,
                        dt_secs,
                        entities: &mut self.entities,
                        trace_host: self.trace_host.as_ref(),
                        events: &mut events,
                    };
                    self.guests[idx].runtime.step_tick(&mut ctx)?;

                    for (&id, ent) in self.entities.iter_mut() {
                        let changed = match before_snapshot.get(&id) {
                            Some(prev) => prev != ent,
                            None => true,
                        };
                        if changed {
                            ent.bump_revision(&mod_id);
                            mutated_entities.push(id);
                            events.push(GuestHostEvent::EntityModified {
                                source_mod: mod_id.clone(),
                                entity_id: id,
                            });
                        }
                    }
                    if phase == ModCompositionMode::Replace {
                        replaced_base_simulation = true;
                    }
                }

                executed_mods.push(ModExecutionSummary {
                    mod_id,
                    language,
                    composition: phase,
                    mutated_entities,
                    emitted_events: events.len().saturating_sub(event_start),
                });
            }
        }

        Ok(SupervisorTickReport {
            tick: current_tick,
            time_secs: current_time,
            executed_mods,
            events,
            replaced_base_simulation,
        })
    }
}

// ============================================================================
// 1. QuakeC (.dat) Concurrent Guest Adapter
// ============================================================================

/// Bridges a real [`QcMachine`] (Classic NetQuake, QuakeWorld, or Quake Rerelease)
/// onto [`ConcurrentGuestSupervisor`]'s shared entity table, trace host, and event sink.
pub struct QuakeCGuestRuntime {
    machine: QcMachine,
    entry_function: usize,
    host_kind: QcHostKind,
}

impl QuakeCGuestRuntime {
    /// Wrap a prepared [`QcMachine`] (with fields, globals, and entity memory)
    /// that will execute `entry_function` on each supervisor tick.
    pub fn new(machine: QcMachine, entry_function: usize, host_kind: QcHostKind) -> Self {
        Self {
            machine,
            entry_function,
            host_kind,
        }
    }

    pub fn machine(&self) -> &QcMachine {
        &self.machine
    }

    pub fn machine_mut(&mut self) -> &mut QcMachine {
        &mut self.machine
    }

    fn sync_from_shared(&mut self, entities: &SharedEntityTable, time_secs: f64, dt_secs: f32) {
        if let Ok(ofs) = self.machine.global_offset("time") {
            self.machine.set_float(ofs, time_secs as f32);
        }
        if let Ok(ofs) = self.machine.global_offset("frametime") {
            self.machine.set_float(ofs, dt_secs);
        }
        let max_slots = self.machine.entity_count();
        for (&id, ent) in entities.iter() {
            let slot = id as usize;
            if slot >= max_slots {
                continue;
            }
            let Ok(reference) = self.machine.entity_reference(slot) else {
                continue;
            };
            let r = reference as i64;
            let _ = self.machine.set_entity_vector(r, "origin", ent.origin);
            let _ = self.machine.set_entity_vector(r, "velocity", ent.velocity);
            let _ = self.machine.set_entity_vector(r, "angles", ent.angles);
            let _ = self.machine.set_entity_float(r, "health", ent.health);
            let _ = self
                .machine
                .set_entity_float(r, "max_health", ent.max_health);
            let _ = self.machine.set_entity_float(r, "armorvalue", ent.armor);
            let _ = self.machine.set_entity_float(r, "solid", ent.solid as f32);
            let _ = self.machine.set_entity_float(r, "flags", ent.flags as f32);
            let _ = self
                .machine
                .set_entity_float(r, "effects", ent.effects as f32);
            let _ = self.machine.set_entity_float(r, "frame", ent.frame as f32);
            let _ = self.machine.set_entity_float(r, "skin", ent.skin as f32);
            let _ = self
                .machine
                .set_entity_float(r, "modelindex", ent.model_index as f32);
        }
    }

    fn sync_to_shared(&self, entities: &mut SharedEntityTable) {
        let max_slots = self.machine.entity_count();
        for (&id, ent) in entities.iter_mut() {
            let slot = id as usize;
            if slot >= max_slots {
                continue;
            }
            let Ok(reference) = self.machine.entity_reference(slot) else {
                continue;
            };
            let r = reference as i64;
            if let Ok(v) = self.machine.entity_vector(r, "origin") {
                ent.origin = v;
            }
            if let Ok(v) = self.machine.entity_vector(r, "velocity") {
                ent.velocity = v;
            }
            if let Ok(v) = self.machine.entity_vector(r, "angles") {
                ent.angles = v;
            }
            if let Ok(v) = self.machine.entity_float(r, "health") {
                ent.health = v;
            }
            if let Ok(v) = self.machine.entity_float(r, "max_health") {
                ent.max_health = v;
            }
            if let Ok(v) = self.machine.entity_float(r, "armorvalue") {
                ent.armor = v;
            }
            if let Ok(v) = self.machine.entity_float(r, "solid") {
                ent.solid = v.max(0.0) as u32;
            }
            if let Ok(v) = self.machine.entity_float(r, "flags") {
                ent.flags = v.max(0.0) as u32;
            }
            if let Ok(v) = self.machine.entity_float(r, "effects") {
                ent.effects = v.max(0.0) as u32;
            }
            if let Ok(v) = self.machine.entity_float(r, "frame") {
                ent.frame = v as i32;
            }
            if let Ok(v) = self.machine.entity_float(r, "skin") {
                ent.skin = v as i32;
            }
            if let Ok(v) = self.machine.entity_float(r, "modelindex") {
                ent.model_index = v as i32;
            }
        }
    }
}

impl ConcurrentGuestRuntime for QuakeCGuestRuntime {
    fn language(&self) -> GuestLanguage {
        GuestLanguage::QuakeC
    }

    fn step_tick(&mut self, ctx: &mut SupervisorTickContext<'_>) -> Result<(), String> {
        self.sync_from_shared(ctx.entities, ctx.time_secs, ctx.dt_secs);

        // Wire live trace/print/sound host builtins onto this tick's shared host.
        // The handlers only live for the duration of `execute()` below.
        let tick_events: Rc<RefCell<Vec<GuestHostEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let trace_queries: Rc<RefCell<Vec<SharedTraceRequest>>> = Rc::new(RefCell::new(Vec::new()));
        // Snapshot the trace host pointer synchronously; handlers are replaced
        // immediately after `execute` returns, before `ctx.trace_host` leaves scope.
        let trace_host_ptr: *const (dyn SharedTraceHost + 'static) = unsafe {
            std::mem::transmute::<*const dyn SharedTraceHost, *const (dyn SharedTraceHost + 'static)>(
                ctx.trace_host,
            )
        };
        let mod_name = ctx.mod_id.to_string();

        let mut handlers: HashMap<String, QcHostHandler> = HashMap::new();
        let mut host_names: HashSet<String> = HashSet::new();

        // #16 traceline(v1, v2, nomonsters, forent)
        {
            let events_rc = Rc::clone(&tick_events);
            let queries_rc = Rc::clone(&trace_queries);
            let mod_name = mod_name.clone();
            host_names.insert("traceline".to_string());
            handlers.insert(
                "traceline".to_string(),
                Rc::new(move |m: &mut QcMachine| {
                    let start = m.arg_vector(0)?;
                    let end = m.arg_vector(1)?;
                    let pass_ref = m.arg_int(3).unwrap_or(0);
                    let pass_entity = if pass_ref > 0 {
                        m.entity_slot(pass_ref as i64).ok().map(|s| s as u32)
                    } else {
                        None
                    };
                    let req = SharedTraceRequest {
                        start,
                        end,
                        mins: [0.0; 3],
                        maxs: [0.0; 3],
                        pass_entity,
                        content_mask: 0xffff_ffff,
                    };
                    // SAFETY: `trace_host_ptr` is valid for the duration of `step_tick`
                    // and the builtin registry is cleared before `step_tick` returns.
                    let res = unsafe { (&*trace_host_ptr).trace_box(&req) };
                    queries_rc.borrow_mut().push(req);
                    if let Ok(ofs) = m.global_offset("trace_allsolid") {
                        m.set_float(ofs, if res.all_solid { 1.0 } else { 0.0 });
                    }
                    if let Ok(ofs) = m.global_offset("trace_startsolid") {
                        m.set_float(ofs, if res.start_solid { 1.0 } else { 0.0 });
                    }
                    if let Ok(ofs) = m.global_offset("trace_fraction") {
                        m.set_float(ofs, res.fraction);
                    }
                    if let Ok(ofs) = m.global_offset("trace_endpos") {
                        m.set_float(ofs, res.end_pos[0]);
                        m.set_float(ofs + 1, res.end_pos[1]);
                        m.set_float(ofs + 2, res.end_pos[2]);
                    }
                    if let Ok(ofs) = m.global_offset("trace_plane_normal") {
                        m.set_float(ofs, res.plane_normal[0]);
                        m.set_float(ofs + 1, res.plane_normal[1]);
                        m.set_float(ofs + 2, res.plane_normal[2]);
                    }
                    if let Ok(ofs) = m.global_offset("trace_plane_dist") {
                        m.set_float(ofs, res.plane_dist);
                    }
                    if let Ok(ofs) = m.global_offset("trace_ent") {
                        let ent_ref = res
                            .hit_entity
                            .and_then(|slot| m.entity_reference(slot as usize).ok())
                            .unwrap_or(0) as i32;
                        m.set_int(ofs, ent_ref);
                    }
                    events_rc.borrow_mut().push(GuestHostEvent::TracePerformed {
                        source_mod: mod_name.clone(),
                        start,
                        end,
                        fraction: res.fraction,
                        hit_entity: res.hit_entity,
                    });
                    Ok(())
                }),
            );
        }

        // #23 bprint / #25 dprint
        for (builtin_name, level) in [("bprint", 2u8), ("dprint", 0u8)] {
            let events_rc = Rc::clone(&tick_events);
            let mod_name = mod_name.clone();
            host_names.insert(builtin_name.to_string());
            handlers.insert(
                builtin_name.to_string(),
                Rc::new(move |m: &mut QcMachine| {
                    let text = m.var_string(0)?;
                    events_rc.borrow_mut().push(GuestHostEvent::Print {
                        source_mod: mod_name.clone(),
                        level,
                        text,
                    });
                    Ok(())
                }),
            );
        }

        // #8 sound(ent, chan, sample, vol, atten)
        {
            let events_rc = Rc::clone(&tick_events);
            let mod_name = mod_name.clone();
            host_names.insert("sound".to_string());
            handlers.insert(
                "sound".to_string(),
                Rc::new(move |m: &mut QcMachine| {
                    let ent_ref = m.arg_int(0).unwrap_or(0);
                    let entity_id = m.entity_slot(ent_ref as i64).unwrap_or(0) as u32;
                    let channel = m.arg_float(1).unwrap_or(0.0).clamp(0.0, 255.0) as u8;
                    let sample = m.arg_string(2).unwrap_or_default();
                    let volume = m.arg_float(3).unwrap_or(1.0);
                    let attenuation = m.arg_float(4).unwrap_or(1.0);
                    events_rc.borrow_mut().push(GuestHostEvent::Sound {
                        source_mod: mod_name.clone(),
                        entity_id,
                        channel,
                        sample,
                        volume,
                        attenuation,
                    });
                    Ok(())
                }),
            );
        }

        let rng_state = std::cell::Cell::new(0x1234_5678u32 ^ (ctx.tick as u32));
        self.machine.set_builtins(create_builtins(
            Some(Box::new(move || {
                let next = rng_state
                    .get()
                    .wrapping_mul(1_664_525)
                    .wrapping_add(1_013_904_223);
                rng_state.set(next);
                next >> 16
            })),
            HashSet::new(),
            self.host_kind,
            None,
            &host_names,
            handlers,
        ));

        let exec_res = self
            .machine
            .execute(self.entry_function, 0)
            .map_err(|fault| format!("QuakeC '{}' fault: {}", ctx.mod_id, fault.message));

        // Drop scoped handlers referencing `trace_host_ptr` before returning.
        self.machine.set_builtins(create_builtins(
            None,
            HashSet::new(),
            self.host_kind,
            None,
            &HashSet::new(),
            HashMap::new(),
        ));

        exec_res?;

        if ctx.composition != ModCompositionMode::Observe {
            self.sync_to_shared(ctx.entities);
        }
        ctx.events.extend(tick_events.borrow_mut().drain(..));
        Ok(())
    }
}

// ============================================================================
// 2. Quake II C-ABI (.so / .dll) Concurrent Guest Adapters
// ============================================================================

/// Compact, `#[repr(C)]` Quake II edict projection compatible with C-ABI game
/// modules running inside [`ConcurrentGuestSupervisor`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Q2SharedEdictC {
    pub number: c_int,
    pub inuse: c_int,
    pub origin: [f32; 3],
    pub velocity: [f32; 3],
    pub angles: [f32; 3],
    pub mins: [f32; 3],
    pub maxs: [f32; 3],
    pub health: c_int,
    pub max_health: c_int,
    pub armor: c_int,
    pub solid: c_int,
    pub flags: c_int,
    pub effects: u32,
    pub modelindex: c_int,
    pub frame: c_int,
    pub skinnum: c_int,
}

/// C-ABI host import table passed into an in-process Q2 C-ABI guest callback.
#[repr(C)]
pub struct Q2SharedHostImportC {
    pub context: *mut c_void,
    pub trace: unsafe extern "C" fn(
        context: *mut c_void,
        start: *const [f32; 3],
        mins: *const [f32; 3],
        maxs: *const [f32; 3],
        end: *const [f32; 3],
        passent: c_int,
        contentmask: u32,
        out_endpos: *mut [f32; 3],
        out_hit_entity: *mut c_int,
    ) -> f32,
    pub dprintf: unsafe extern "C" fn(context: *mut c_void, text: *const c_char),
    pub sound: unsafe extern "C" fn(
        context: *mut c_void,
        entity_id: c_int,
        channel: u8,
        sample: *const c_char,
        volume: f32,
        attenuation: f32,
    ),
}

/// C-ABI `run_frame` entry signature for a Q2 C-ABI guest operating directly on
/// the supervisor's `#[repr(C)]` [`Q2SharedEdictC`] array.
pub type Q2CAbiTickFn = unsafe extern "C" fn(
    imports: *const Q2SharedHostImportC,
    edicts: *mut Q2SharedEdictC,
    num_edicts: c_int,
    dt_secs: f32,
);

struct Q2BridgeContext<'a> {
    mod_id: &'a str,
    trace_host: &'a dyn SharedTraceHost,
    events: &'a mut Vec<GuestHostEvent>,
}

unsafe extern "C" fn q2_bridge_trace(
    context: *mut c_void,
    start: *const [f32; 3],
    mins: *const [f32; 3],
    maxs: *const [f32; 3],
    end: *const [f32; 3],
    passent: c_int,
    contentmask: u32,
    out_endpos: *mut [f32; 3],
    out_hit_entity: *mut c_int,
) -> f32 {
    if context.is_null() || start.is_null() || end.is_null() {
        return 1.0;
    }
    let bridge = &mut *(context as *mut Q2BridgeContext<'_>);
    let s = *start;
    let e = *end;
    let mn = if mins.is_null() { [0.0; 3] } else { *mins };
    let mx = if maxs.is_null() { [0.0; 3] } else { *maxs };
    let req = SharedTraceRequest {
        start: s,
        end: e,
        mins: mn,
        maxs: mx,
        pass_entity: if passent >= 0 {
            Some(passent as u32)
        } else {
            None
        },
        content_mask: contentmask,
    };
    let res = bridge.trace_host.trace_box(&req);
    if !out_endpos.is_null() {
        *out_endpos = res.end_pos;
    }
    if !out_hit_entity.is_null() {
        *out_hit_entity = res.hit_entity.map(|id| id as c_int).unwrap_or(-1);
    }
    bridge.events.push(GuestHostEvent::TracePerformed {
        source_mod: bridge.mod_id.to_string(),
        start: s,
        end: e,
        fraction: res.fraction,
        hit_entity: res.hit_entity,
    });
    res.fraction
}

unsafe extern "C" fn q2_bridge_dprintf(context: *mut c_void, text: *const c_char) {
    if context.is_null() || text.is_null() {
        return;
    }
    let bridge = &mut *(context as *mut Q2BridgeContext<'_>);
    let msg = CStr::from_ptr(text).to_string_lossy().into_owned();
    bridge.events.push(GuestHostEvent::Print {
        source_mod: bridge.mod_id.to_string(),
        level: 0,
        text: msg,
    });
}

unsafe extern "C" fn q2_bridge_sound(
    context: *mut c_void,
    entity_id: c_int,
    channel: u8,
    sample: *const c_char,
    volume: f32,
    attenuation: f32,
) {
    if context.is_null() || sample.is_null() {
        return;
    }
    let bridge = &mut *(context as *mut Q2BridgeContext<'_>);
    let sample = CStr::from_ptr(sample).to_string_lossy().into_owned();
    bridge.events.push(GuestHostEvent::Sound {
        source_mod: bridge.mod_id.to_string(),
        entity_id: entity_id.max(0) as u32,
        channel,
        sample,
        volume,
        attenuation,
    });
}

/// Concurrent Quake II C-ABI guest runtime supporting:
/// - In-process `extern "C"` Q2 C-ABI tick functions ([`Q2CAbiTickFn`]),
/// - Native LP64 ELF `.so` modules ([`NativeQ2Library`]),
/// - Native C export tables ([`ClassicGameExportC`] / [`RereleaseGameExportC`]),
/// - Emulated x86/x64 Windows PE `.dll` modules ([`EmulatedQ2DllHost`]).
pub enum Q2GuestBackend {
    /// In-process C-ABI guest receiving [`Q2SharedHostImportC`] + [`Q2SharedEdictC`] array.
    CAbiCallback(Q2CAbiTickFn),
    /// Native Linux/Unix LP64 ELF `.so` opened via `dlopen`.
    NativeSo {
        library: NativeQ2Library,
        api_version: i32,
        classic_import: Box<ClassicGameImportC>,
        rerelease_import: Box<RereleaseGameImportC>,
        export_ptr: *mut c_void,
    },
    /// Emulated x86 / x64 Windows PE `.dll` hosted on the built-in CPU emulator.
    EmulatedPe(Box<EmulatedQ2DllHost>),
    /// Direct Classic API v3 export table pointer (for dynamically linked/in-process modules).
    ClassicExportTable(*mut ClassicGameExportC),
    /// Direct Rerelease API v2023 export table pointer.
    RereleaseExportTable(*mut RereleaseGameExportC),
}

pub struct Q2CAbiGuestRuntime {
    language: GuestLanguage,
    backend: Q2GuestBackend,
    initialized: bool,
}

impl Q2CAbiGuestRuntime {
    /// Construct a Q2 C-ABI guest backed by an `extern "C"` function operating
    /// directly on the shared `#[repr(C)]` edict buffer.
    pub fn from_c_abi(run_frame: Q2CAbiTickFn) -> Self {
        Self {
            language: GuestLanguage::Q2NativeSo,
            backend: Q2GuestBackend::CAbiCallback(run_frame),
            initialized: true,
        }
    }

    /// Wrap an already-opened native ELF `.so` [`NativeQ2Library`].
    pub fn from_native_so(library: NativeQ2Library, api_version: i32) -> Self {
        Self {
            language: GuestLanguage::Q2NativeSo,
            backend: Q2GuestBackend::NativeSo {
                library,
                api_version,
                classic_import: Box::new(classic_game_import_table()),
                rerelease_import: Box::new(rerelease_game_import_table()),
                export_ptr: std::ptr::null_mut(),
            },
            initialized: false,
        }
    }

    /// Wrap an emulated x86/x64 Windows PE `.dll` [`EmulatedQ2DllHost`].
    pub fn from_emulated_pe(host: EmulatedQ2DllHost) -> Self {
        Self {
            language: GuestLanguage::Q2PeDll,
            backend: Q2GuestBackend::EmulatedPe(Box::new(host)),
            initialized: true,
        }
    }

    /// Wrap a raw Classic Q2 API v3 `game_export_t` pointer.
    ///
    /// # Safety
    /// `export` must point to a valid [`ClassicGameExportC`] for the lifetime of this runtime.
    pub unsafe fn from_classic_export(export: *mut ClassicGameExportC) -> Self {
        Self {
            language: GuestLanguage::Q2NativeSo,
            backend: Q2GuestBackend::ClassicExportTable(export),
            initialized: true,
        }
    }

    /// Wrap a raw Rerelease Q2 API v2023 `game_export_t` pointer.
    ///
    /// # Safety
    /// `export` must point to a valid [`RereleaseGameExportC`] for the lifetime of this runtime.
    pub unsafe fn from_rerelease_export(export: *mut RereleaseGameExportC) -> Self {
        Self {
            language: GuestLanguage::Q2NativeSo,
            backend: Q2GuestBackend::RereleaseExportTable(export),
            initialized: true,
        }
    }
}

impl ConcurrentGuestRuntime for Q2CAbiGuestRuntime {
    fn language(&self) -> GuestLanguage {
        self.language
    }

    fn step_tick(&mut self, ctx: &mut SupervisorTickContext<'_>) -> Result<(), String> {
        match &mut self.backend {
            Q2GuestBackend::CAbiCallback(func) => {
                let slot_count = (ctx.entities.max_id() as usize).saturating_add(1);
                let mut edicts = vec![Q2SharedEdictC::default(); slot_count];
                for (&id, ent) in ctx.entities.iter() {
                    let idx = id as usize;
                    edicts[idx] = Q2SharedEdictC {
                        number: id as c_int,
                        inuse: i32::from(ent.in_use),
                        origin: ent.origin,
                        velocity: ent.velocity,
                        angles: ent.angles,
                        mins: ent.mins,
                        maxs: ent.maxs,
                        health: ent.health.round() as c_int,
                        max_health: ent.max_health.round() as c_int,
                        armor: ent.armor.round() as c_int,
                        solid: ent.solid as c_int,
                        flags: ent.flags as c_int,
                        effects: ent.effects,
                        modelindex: ent.model_index,
                        frame: ent.frame,
                        skinnum: ent.skin,
                    };
                }

                let mut bridge = Q2BridgeContext {
                    mod_id: ctx.mod_id,
                    trace_host: ctx.trace_host,
                    events: ctx.events,
                };
                let imports = Q2SharedHostImportC {
                    context: (&mut bridge as *mut Q2BridgeContext<'_>).cast::<c_void>(),
                    trace: q2_bridge_trace,
                    dprintf: q2_bridge_dprintf,
                    sound: q2_bridge_sound,
                };

                // SAFETY: `imports` and `edicts` are valid for the duration of the C call.
                unsafe {
                    func(
                        &imports as *const Q2SharedHostImportC,
                        edicts.as_mut_ptr(),
                        edicts.len() as c_int,
                        ctx.dt_secs,
                    );
                }

                if ctx.composition != ModCompositionMode::Observe {
                    for edict in &edicts {
                        let id = edict.number.max(0) as u32;
                        if let Some(ent) = ctx.entities.get_mut(id) {
                            ent.in_use = edict.inuse != 0;
                            ent.origin = edict.origin;
                            ent.velocity = edict.velocity;
                            ent.angles = edict.angles;
                            ent.mins = edict.mins;
                            ent.maxs = edict.maxs;
                            ent.health = edict.health as f32;
                            ent.max_health = edict.max_health as f32;
                            ent.armor = edict.armor as f32;
                            ent.solid = edict.solid.max(0) as u32;
                            ent.flags = edict.flags.max(0) as u32;
                            ent.effects = edict.effects;
                            ent.model_index = edict.modelindex;
                            ent.frame = edict.frame;
                            ent.skin = edict.skinnum;
                        }
                    }
                }
                Ok(())
            }
            Q2GuestBackend::NativeSo {
                library,
                api_version,
                classic_import,
                rerelease_import,
                export_ptr,
            } => {
                let is_rerelease = *api_version == crate::native_so::Q2_RERELEASE_API_VERSION;
                if !self.initialized {
                    let import_ptr = if is_rerelease {
                        (rerelease_import.as_mut() as *mut RereleaseGameImportC).cast::<c_void>()
                    } else {
                        (classic_import.as_mut() as *mut ClassicGameImportC).cast::<c_void>()
                    };
                    // SAFETY: `library` was validated against host ELF ABI and `import_ptr`
                    // points to the matching `game_import_t` table boxed inside `self`.
                    let raw_export = unsafe { library.call_get_game_api(import_ptr) };
                    if raw_export.is_null() {
                        return Err("native Q2 GetGameAPI returned NULL".to_string());
                    }
                    *export_ptr = raw_export;
                    unsafe {
                        if is_rerelease {
                            let exp = &*(raw_export as *const RereleaseGameExportC);
                            if exp.apiversion != crate::native_so::Q2_RERELEASE_API_VERSION {
                                return Err(format!(
                                    "native Q2 rerelease API mismatch: got {}, expected {}",
                                    exp.apiversion,
                                    crate::native_so::Q2_RERELEASE_API_VERSION
                                ));
                            }
                            if let Some(pre_init) = exp.pre_init {
                                pre_init();
                            }
                            if let Some(init) = exp.init {
                                init();
                            }
                        } else {
                            let exp = &*(raw_export as *const ClassicGameExportC);
                            if exp.apiversion != crate::native_so::Q2_CLASSIC_API_VERSION {
                                return Err(format!(
                                    "native Q2 classic API mismatch: got {}, expected {}",
                                    exp.apiversion,
                                    crate::native_so::Q2_CLASSIC_API_VERSION
                                ));
                            }
                            if let Some(init) = exp.init {
                                init();
                            }
                        }
                    }
                    self.initialized = true;
                }
                if export_ptr.is_null() {
                    return Err("native Q2 export table not bound".to_string());
                }
                // SAFETY: `export_ptr` was validated against `api_version` during initialization.
                unsafe {
                    if is_rerelease {
                        let exp = &*(*export_ptr as *const RereleaseGameExportC);
                        if let Some(run_frame) = exp.run_frame {
                            run_frame(true);
                        }
                    } else {
                        let exp = &*(*export_ptr as *const ClassicGameExportC);
                        if let Some(run_frame) = exp.run_frame {
                            run_frame();
                        }
                    }
                }
                Ok(())
            }
            Q2GuestBackend::EmulatedPe(host) => host.run_frame(),
            Q2GuestBackend::ClassicExportTable(export) => {
                if export.is_null() {
                    return Err("ClassicGameExportC pointer is null".to_string());
                }
                // SAFETY: caller guaranteed `export` is valid.
                unsafe {
                    if let Some(run_frame) = (*(*export)).run_frame {
                        run_frame();
                    }
                }
                Ok(())
            }
            Q2GuestBackend::RereleaseExportTable(export) => {
                if export.is_null() {
                    return Err("RereleaseGameExportC pointer is null".to_string());
                }
                // SAFETY: caller guaranteed `export` is valid.
                unsafe {
                    if let Some(run_frame) = (*(*export)).run_frame {
                        run_frame(true);
                    }
                }
                Ok(())
            }
        }
    }
}

// ============================================================================
// 3. Quake III (.qvm) & Native Q3 (.so / .dll) Concurrent Guest Adapters
// ============================================================================

/// Q3 `gameExport_t::GAME_RUN_FRAME` (`code/game/g_public.h`).
pub const Q3_GAME_RUN_FRAME: i32 = 8;

/// Standard Q3 `gameImport_t` trap numbers handled by [`Q3SupervisorSyscallHost`].
pub const Q3_TRAP_PRINT: i32 = 0;
pub const Q3_TRAP_ERROR: i32 = 1;
pub const Q3_TRAP_MILLISECONDS: i32 = 2;
pub const Q3_TRAP_LOCATE_GAME_DATA: i32 = 17;
pub const Q3_TRAP_LINKENTITY: i32 = 22;
pub const Q3_TRAP_TRACE: i32 = 24;
pub const Q3_TRAP_POINT_CONTENTS: i32 = 25;

/// Fixed 64-byte shared entity record layout mapped into QVM data memory when a
/// Q3 QVM registers a shared entity region via `G_LOCATE_GAME_DATA` (trap `17`)
/// or via [`Q3QvmGuestRuntime::with_shared_entity_region`]:
/// - `+0`: `id` (`i32`)
/// - `+4`: `in_use` (`i32`)
/// - `+8..+20`: `origin: [f32; 3]`
/// - `+20..+32`: `velocity: [f32; 3]`
/// - `+32..+44`: `angles: [f32; 3]`
/// - `+44`: `health` (`i32`)
/// - `+48`: `armor` (`i32`)
/// - `+52`: `solid` (`i32`)
/// - `+56`: `effects` (`i32`)
/// - `+60`: `frame` (`i32`)
pub const Q3_SHARED_ENTITY_STRIDE: usize = 64;

/// Syscall host attached to a [`QvmModule`] running inside
/// [`ConcurrentGuestSupervisor`].
pub struct Q3SupervisorSyscallHost {
    mod_id: String,
    time_ms: i32,
    located_base: Option<usize>,
    located_count: usize,
    located_stride: usize,
    trace_host: Option<*const dyn SharedTraceHost>,
    events: Vec<GuestHostEvent>,
}

impl Q3SupervisorSyscallHost {
    pub fn new(mod_id: impl Into<String>) -> Self {
        Self {
            mod_id: mod_id.into(),
            time_ms: 0,
            located_base: None,
            located_count: 0,
            located_stride: Q3_SHARED_ENTITY_STRIDE,
            trace_host: None,
            events: Vec::new(),
        }
    }

    pub fn set_shared_region(&mut self, base: usize, count: usize, stride: usize) {
        self.located_base = Some(base);
        self.located_count = count;
        self.located_stride = stride.max(Q3_SHARED_ENTITY_STRIDE);
    }

    fn read_arg_i32(words: &[u8], index: usize) -> i32 {
        let ofs = (index + 1) * 4;
        if ofs + 4 <= words.len() {
            i32::from_le_bytes([words[ofs], words[ofs + 1], words[ofs + 2], words[ofs + 3]])
        } else {
            0
        }
    }

    fn read_vec3(memory: &QvmMemory, ptr: i32) -> [f32; 3] {
        if ptr <= 0 {
            return [0.0; 3];
        }
        let base = ptr as usize;
        let bytes = memory.bytes();
        if base + 12 > bytes.len() {
            return [0.0; 3];
        }
        [
            f32::from_le_bytes(bytes[base..base + 4].try_into().unwrap()),
            f32::from_le_bytes(bytes[base + 4..base + 8].try_into().unwrap()),
            f32::from_le_bytes(bytes[base + 8..base + 12].try_into().unwrap()),
        ]
    }
}

impl QvmSyscallHost for Q3SupervisorSyscallHost {
    fn handle_syscall(
        &mut self,
        _role: QvmRole,
        _abi: AbiProfile,
        _classified: Option<i32>,
        raw_trap: i32,
        words: &[u8],
        memory: &mut QvmMemory,
        _args: &[String],
    ) -> Result<Option<i32>, String> {
        match raw_trap {
            Q3_TRAP_PRINT => {
                let text_ptr = Self::read_arg_i32(words, 0);
                let text = memory.read_string(text_ptr).unwrap_or_default();
                self.events.push(GuestHostEvent::Print {
                    source_mod: self.mod_id.clone(),
                    level: 1,
                    text,
                });
                Ok(Some(0))
            }
            Q3_TRAP_ERROR => {
                let text_ptr = Self::read_arg_i32(words, 0);
                let text = memory.read_string(text_ptr).unwrap_or_default();
                Err(format!("Q3 QVM '{}' G_ERROR: {text}", self.mod_id))
            }
            Q3_TRAP_MILLISECONDS => Ok(Some(self.time_ms)),
            Q3_TRAP_LOCATE_GAME_DATA => {
                let base = Self::read_arg_i32(words, 0);
                let count = Self::read_arg_i32(words, 1);
                let stride = Self::read_arg_i32(words, 2);
                if base >= 0 && count > 0 && stride >= Q3_SHARED_ENTITY_STRIDE as i32 {
                    self.located_base = Some(base as usize);
                    self.located_count = count as usize;
                    self.located_stride = stride as usize;
                }
                Ok(Some(0))
            }
            Q3_TRAP_LINKENTITY => Ok(Some(0)),
            Q3_TRAP_TRACE => {
                // G_TRACE(trace_t *results, vec3_t start, vec3_t mins, vec3_t maxs,
                //         vec3_t end, int passEntityNum, int contentmask)
                let results_ptr = Self::read_arg_i32(words, 0);
                let start = Self::read_vec3(memory, Self::read_arg_i32(words, 1));
                let mins = Self::read_vec3(memory, Self::read_arg_i32(words, 2));
                let maxs = Self::read_vec3(memory, Self::read_arg_i32(words, 3));
                let end = Self::read_vec3(memory, Self::read_arg_i32(words, 4));
                let pass = Self::read_arg_i32(words, 5);
                let mask = Self::read_arg_i32(words, 6) as u32;
                let req = SharedTraceRequest {
                    start,
                    end,
                    mins,
                    maxs,
                    pass_entity: if pass >= 0 { Some(pass as u32) } else { None },
                    content_mask: mask,
                };
                let res = if let Some(ptr) = self.trace_host {
                    // SAFETY: `trace_host` pointer is installed only during `step_tick`.
                    unsafe { (&*ptr).trace_box(&req) }
                } else {
                    SharedTraceResult::open(end)
                };
                // Write Q3 `trace_t` (56 bytes: allsolid +0, startsolid +4, fraction +8,
                // endpos +12..+24, plane.normal +24..+36, plane.dist +36, plane.type/signbits +40,
                // surfaceFlags +44, contents +48, entityNum +52).
                if results_ptr >= 0 {
                    let base = results_ptr as usize;
                    if base + 56 <= memory.bytes().len() {
                        let mut buf = [0u8; 56];
                        buf[0..4].copy_from_slice(&i32::from(res.all_solid).to_le_bytes());
                        buf[4..8].copy_from_slice(&i32::from(res.start_solid).to_le_bytes());
                        buf[8..12].copy_from_slice(&res.fraction.to_le_bytes());
                        buf[12..16].copy_from_slice(&res.end_pos[0].to_le_bytes());
                        buf[16..20].copy_from_slice(&res.end_pos[1].to_le_bytes());
                        buf[20..24].copy_from_slice(&res.end_pos[2].to_le_bytes());
                        buf[24..28].copy_from_slice(&res.plane_normal[0].to_le_bytes());
                        buf[28..32].copy_from_slice(&res.plane_normal[1].to_le_bytes());
                        buf[32..36].copy_from_slice(&res.plane_normal[2].to_le_bytes());
                        buf[36..40].copy_from_slice(&res.plane_dist.to_le_bytes());
                        buf[48..52].copy_from_slice(&res.contents.to_le_bytes());
                        let ent_num = res.hit_entity.map(|id| id as i32).unwrap_or(1023);
                        buf[52..56].copy_from_slice(&ent_num.to_le_bytes());
                        memory.write_bytes(base, &buf)?;
                    }
                }
                self.events.push(GuestHostEvent::TracePerformed {
                    source_mod: self.mod_id.clone(),
                    start,
                    end,
                    fraction: res.fraction,
                    hit_entity: res.hit_entity,
                });
                Ok(Some(0))
            }
            Q3_TRAP_POINT_CONTENTS => {
                let point = Self::read_vec3(memory, Self::read_arg_i32(words, 0));
                let contents = if let Some(ptr) = self.trace_host {
                    // SAFETY: `trace_host` pointer is installed only during `step_tick`.
                    unsafe { (&*ptr).point_contents(point) }
                } else {
                    0
                };
                Ok(Some(contents))
            }
            _ => Ok(Some(0)),
        }
    }
}

/// Concurrent Quake III `.qvm` guest runtime executing a real [`QvmModule`]
/// (`QvmSemantics::Compiled` or `QvmSemantics::Interpreted`) against the shared
/// supervisor entity table and trace host.
pub struct Q3QvmGuestRuntime {
    module: QvmModule<Q3SupervisorSyscallHost>,
}

impl Q3QvmGuestRuntime {
    /// Load a Q3 `.qvm` image with the chosen execution semantics (`Compiled` or `Interpreted`).
    pub fn load(
        mod_id: impl Into<String>,
        qvm_bytes: &[u8],
        semantics: QvmSemantics,
    ) -> Result<Self, String> {
        let mod_id = mod_id.into();
        let host = Q3SupervisorSyscallHost::new(mod_id.clone());
        let module = QvmModule::load_with_semantics(
            mod_id,
            QvmRole::Qagame,
            AbiProfile::Q3Modern,
            qvm_bytes,
            host,
            semantics,
        )?;
        Ok(Self { module })
    }

    /// Pre-configure the QVM memory region mapped to [`SharedEntityTable`] slots
    /// (optional when the QVM invokes `G_LOCATE_GAME_DATA` itself).
    pub fn with_shared_entity_region(mut self, base: usize, count: usize, stride: usize) -> Self {
        self.module
            .host_mut()
            .set_shared_region(base, count, stride);
        self
    }

    pub fn module(&self) -> &QvmModule<Q3SupervisorSyscallHost> {
        &self.module
    }

    fn sync_from_shared(&mut self, entities: &SharedEntityTable) -> Result<(), String> {
        let Some(base) = self.module.host().located_base else {
            return Ok(());
        };
        let count = self.module.host().located_count;
        let stride = self.module.host().located_stride;
        let mem_len = self.module.memory_bytes().len();
        for (&id, ent) in entities.iter() {
            let slot = id as usize;
            if slot >= count {
                continue;
            }
            let off = base + slot * stride;
            if off + Q3_SHARED_ENTITY_STRIDE > mem_len {
                continue;
            }
            let mut rec = [0u8; Q3_SHARED_ENTITY_STRIDE];
            rec[0..4].copy_from_slice(&(id as i32).to_le_bytes());
            rec[4..8].copy_from_slice(&i32::from(ent.in_use).to_le_bytes());
            rec[8..12].copy_from_slice(&ent.origin[0].to_le_bytes());
            rec[12..16].copy_from_slice(&ent.origin[1].to_le_bytes());
            rec[16..20].copy_from_slice(&ent.origin[2].to_le_bytes());
            rec[20..24].copy_from_slice(&ent.velocity[0].to_le_bytes());
            rec[24..28].copy_from_slice(&ent.velocity[1].to_le_bytes());
            rec[28..32].copy_from_slice(&ent.velocity[2].to_le_bytes());
            rec[32..36].copy_from_slice(&ent.angles[0].to_le_bytes());
            rec[36..40].copy_from_slice(&ent.angles[1].to_le_bytes());
            rec[40..44].copy_from_slice(&ent.angles[2].to_le_bytes());
            rec[44..48].copy_from_slice(&(ent.health.round() as i32).to_le_bytes());
            rec[48..52].copy_from_slice(&(ent.armor.round() as i32).to_le_bytes());
            rec[52..56].copy_from_slice(&(ent.solid as i32).to_le_bytes());
            rec[56..60].copy_from_slice(&(ent.effects as i32).to_le_bytes());
            rec[60..64].copy_from_slice(&ent.frame.to_le_bytes());
            self.module.memory_mut().write_bytes(off, &rec)?;
        }
        Ok(())
    }

    fn sync_to_shared(&self, entities: &mut SharedEntityTable) {
        let Some(base) = self.module.host().located_base else {
            return;
        };
        let count = self.module.host().located_count;
        let stride = self.module.host().located_stride;
        let mem = self.module.memory_bytes();
        for (&id, ent) in entities.iter_mut() {
            let slot = id as usize;
            if slot >= count {
                continue;
            }
            let off = base + slot * stride;
            if off + Q3_SHARED_ENTITY_STRIDE > mem.len() {
                continue;
            }
            let read_i32 = |o: usize| i32::from_le_bytes(mem[o..o + 4].try_into().unwrap());
            let read_f32 = |o: usize| f32::from_le_bytes(mem[o..o + 4].try_into().unwrap());
            ent.in_use = read_i32(off + 4) != 0;
            ent.origin = [read_f32(off + 8), read_f32(off + 12), read_f32(off + 16)];
            ent.velocity = [read_f32(off + 20), read_f32(off + 24), read_f32(off + 28)];
            ent.angles = [read_f32(off + 32), read_f32(off + 36), read_f32(off + 40)];
            ent.health = read_i32(off + 44) as f32;
            ent.armor = read_i32(off + 48) as f32;
            ent.solid = read_i32(off + 52).max(0) as u32;
            ent.effects = read_i32(off + 56) as u32;
            ent.frame = read_i32(off + 60);
        }
    }
}

impl ConcurrentGuestRuntime for Q3QvmGuestRuntime {
    fn language(&self) -> GuestLanguage {
        GuestLanguage::Q3Qvm
    }

    fn step_tick(&mut self, ctx: &mut SupervisorTickContext<'_>) -> Result<(), String> {
        self.sync_from_shared(ctx.entities)?;
        let time_ms = (ctx.time_secs * 1000.0).round() as i32;
        self.module.host_mut().time_ms = time_ms;
        // SAFETY: `trace_host` is cleared unconditionally right after `call()` returns.
        let erased_trace_host: *const (dyn SharedTraceHost + 'static) = unsafe {
            std::mem::transmute::<*const dyn SharedTraceHost, *const (dyn SharedTraceHost + 'static)>(
                ctx.trace_host,
            )
        };
        self.module.host_mut().trace_host = Some(erased_trace_host);

        let call_res = self.module.call(&[Q3_GAME_RUN_FRAME, time_ms], 0);

        // Clear scoped trace host pointer before leaving `step_tick`.
        self.module.host_mut().trace_host = None;
        ctx.events.extend(self.module.host_mut().events.drain(..));
        call_res?;

        if ctx.composition != ModCompositionMode::Observe {
            self.sync_to_shared(ctx.entities);
        }
        Ok(())
    }
}

/// Concurrent native Quake III `.so`/`.dll` guest runtime (`--vm-game 0`),
/// wrapping either an opened [`NativeQ3Library`] or an in-process native `vmMain`
/// callback.
pub enum Q3NativeGuestRuntime {
    Library(NativeQ3Library),
    Callback(Box<dyn FnMut(&mut SupervisorTickContext<'_>) -> Result<(), String>>),
}

impl Q3NativeGuestRuntime {
    pub fn from_library(library: NativeQ3Library) -> Self {
        Self::Library(library)
    }

    pub fn from_callback(
        callback: impl FnMut(&mut SupervisorTickContext<'_>) -> Result<(), String> + 'static,
    ) -> Self {
        Self::Callback(Box::new(callback))
    }
}

impl ConcurrentGuestRuntime for Q3NativeGuestRuntime {
    fn language(&self) -> GuestLanguage {
        GuestLanguage::Q3NativeSo
    }

    fn step_tick(&mut self, ctx: &mut SupervisorTickContext<'_>) -> Result<(), String> {
        match self {
            Q3NativeGuestRuntime::Library(lib) => {
                let time_ms = (ctx.time_secs * 1000.0).round() as i32;
                let mut args = [0i32; 12];
                args[0] = time_ms;
                // SAFETY: `lib` was opened and initialized via `call_dll_entry` by caller.
                let _ = unsafe { lib.call_vm_main(Q3_GAME_RUN_FRAME, &args) };
                Ok(())
            }
            Q3NativeGuestRuntime::Callback(cb) => cb(ctx),
        }
    }
}
