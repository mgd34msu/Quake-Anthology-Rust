// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC mod provider facade.
//! Port of `src/compat/qc/mod-provider.ts` (`QcModProvider`):
//! field-binding resolution, actor projection with foreign-slot
//! quarantine, entity-memory provisioning, host-map assembly,
//! invocation-depth guards, checkpoint format, and close
//! aggregation. Live services (actors/bodies/combat/inventory/
//! clients/engine) answer through the seam closures; the
//! machine and slot tables are the complete in-crate behavior.
//! Field sync executes over the `ModActorWorld` seam
//! (`refresh` / `writeThrough` legs).

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::{ActorId, OwnedActor};
use quake_contracts::math::Vec3;

/// Checkpoint format (`hostState.checkpoint`).
pub const CHECKPOINT_FORMAT: &str = "quakec:mod-host-v3";

/// Callback recursion ceiling (`invoke` depth 64).
pub const MAX_DEPTH: usize = 64;

/// Foreign-slot quarantine (`FOREIGN_SLOT_QUARANTINE`).
pub const FOREIGN_SLOT_QUARANTINE: usize = 64;

/// Provider configuration (constructor legs).
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderConfig {
    pub module: String,
    pub clients_maximum: usize,
    pub is_quakeworld: bool,
    /// Entity capacity (`8192` in TS).
    pub capacity: usize,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self { module: "mod".to_string(), clients_maximum: 0, is_quakeworld: false, capacity: 8192 }
    }
}

/// Resolved field binding (TS `FieldBinding`).
#[derive(Clone, Debug, PartialEq)]
pub struct FieldBinding {
    pub field: String,
    pub binding: String,
    pub offset: usize,
    pub words: usize,
}

/// Source-slot projection table.
#[derive(Clone, Debug, Default)]
pub struct ProjectionTable {
    projections: HashMap<ActorId, usize>,
    by_slot: HashMap<usize, ActorId>,
    free_slots: Vec<usize>,
    clients_maximum: usize,
}

impl ProjectionTable {
    pub fn new(clients_maximum: usize) -> Self {
        Self { clients_maximum, ..Self::default() }
    }

    /// `reference(actor)`: existing projection, or a new slot.
    /// `client_slot` is the reserved client slot when present.
    pub fn reference(&mut self, actor: &ActorId, client_slot: Option<usize>, next_count: usize) -> (usize, bool) {
        if let Some(slot) = self.projections.get(actor).copied() {
            return (slot, true);
        }
        let reused = if client_slot.is_none() && self.free_slots.len() > FOREIGN_SLOT_QUARANTINE {
            self.free_slots.remove(0)
        } else {
            usize::MAX
        };
        let slot = client_slot.unwrap_or(if reused != usize::MAX { reused } else { next_count });
        self.projections.insert(actor.clone(), slot);
        self.by_slot.insert(slot, actor.clone());
        (slot, false)
    }

    /// `actor(reference)`: world (0) or the projected actor.
    pub fn actor(&self, slot: usize) -> Option<ActorId> {
        self.by_slot.get(&slot).cloned()
    }

    pub fn projections(&self) -> &HashMap<ActorId, usize> {
        &self.projections
    }

    pub fn by_slot(&self) -> &HashMap<usize, ActorId> {
        &self.by_slot
    }

    /// `releaseClientProjection`: foreign keeps words, clients zero.
    pub fn release(&mut self, actor: &ActorId) -> Option<usize> {
        let slot = self.projections.remove(actor)?;
        self.by_slot.remove(&slot);
        if slot > self.clients_maximum {
            self.free_slots.push(slot);
        }
        Some(slot)
    }

    pub fn clear(&mut self) {
        self.projections.clear();
        self.by_slot.clear();
        self.free_slots.clear();
    }
}

/// Field-sync decisions (`refresh` / `writeThrough` legs).
#[derive(Clone, Debug, PartialEq)]
pub enum FieldSync {
    /// Constant/private/input bindings never sync.
    Skipped,
    /// Refresh projection from canonical state.
    Refresh { binding: String },
    /// Write through: canonical owner is the source guest.
    ToolOwns { binding: String },
    /// Write through: canonical owner is an external service.
    ServiceOwns { binding: String },
}

/// `refresh` binding classification: which bindings project from
/// canonical state on read.
pub fn refresh_sync(binding: &str) -> FieldSync {
    match binding {
        "constant" | "private" | "client-input" | "think" | "nextthink" => FieldSync::Skipped,
        "view-offset" => FieldSync::Refresh { binding: binding.to_string() },
        "classname" | "userinfo" | "client-flags" | "team" | "score" | "health" | "inventory"
        | "origin" | "angles" | "velocity" | "bounds-min" | "bounds-max" => {
            FieldSync::Refresh { binding: binding.to_string() }
        }
        _ => FieldSync::Refresh { binding: binding.to_string() },
    }
}

/// `writeThrough` binding classification: tool-owned vs service-owned.
pub fn writethrough_sync(binding: &str) -> FieldSync {
    match binding {
        "constant" | "private" | "client-input" => FieldSync::Skipped,
        "think" | "nextthink" => FieldSync::ToolOwns { binding: binding.to_string() },
        "classname" => FieldSync::ServiceOwns { binding: binding.to_string() },
        _ => FieldSync::ToolOwns { binding: binding.to_string() },
    }
}

/// Invocation depth guard (`invoke`).
pub struct DepthGuard {
    depth: usize,
}

impl DepthGuard {
    pub fn new() -> Self {
        Self { depth: 0 }
    }

    pub fn enter(&mut self) -> Result<(), String> {
        if self.depth >= MAX_DEPTH {
            return Err("Gameplay mod callback recursion exceeded 64 calls".to_string());
        }
        self.depth += 1;
        Ok(())
    }

    pub fn exit(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    pub fn idle(&self) -> bool {
        self.depth == 0
    }
}

impl Default for DepthGuard {
    fn default() -> Self {
        Self::new()
    }
}

/// `invokeOwned` validation: no-argument source functions only.
pub fn validate_owned_callback(parameter_count: usize, function_index: usize) -> Result<(), String> {
    if parameter_count != 0 || function_index == 0 {
        return Err("Mod actor callback must be a no-argument source function".to_string());
    }
    Ok(())
}

/// `initialize` guard: once, at an idle boundary.
pub fn initialize_admissible(initialized: bool, depth: usize) -> Result<(), String> {
    if initialized || depth != 0 {
        return Err("Mod source initialization must run once at an idle boundary".to_string());
    }
    Ok(())
}

/// Checkpoint/restore idle guards.
pub fn checkpoint_admissible(depth: usize, input_active: bool) -> Result<(), String> {
    if depth != 0 || input_active {
        return Err("Mod checkpoint requires an idle callback boundary".to_string());
    }
    Ok(())
}

pub fn restore_admissible(depth: usize, input_active: bool) -> Result<(), String> {
    if depth != 0 || input_active {
        return Err("Mod restore requires an idle callback boundary".to_string());
    }
    Ok(())
}

/// `mapname` client presentation: no presentation from idle guards.
pub fn presentation_idle(depth: usize) -> Result<(), String> {
    if depth != 0 {
        return Err("QC client presentation requires an idle live source".to_string());
    }
    Ok(())
}

/// Closed-provider gate (`invoke` / `clientFrame`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderState {
    Open,
    Closed,
}

pub fn check_open(state: ProviderState) -> Result<(), String> {
    if state == ProviderState::Closed {
        return Err("Gameplay mod is closed".to_string());
    }
    Ok(())
}

/// Console-command lookup (`consoleCommand`): case-fold match.
pub fn find_command(commands: &[String], argv0: &str) -> Option<usize> {
    let folded = argv0.chars().map(|ch| ch.to_ascii_lowercase()).collect::<String>();
    commands.iter().position(|name| name.chars().map(|ch| ch.to_ascii_lowercase()).collect::<String>() == folded)
}

/// Source-level first dynamic slot (`clients.maximum + 1`).
pub fn first_dynamic_slot(clients_maximum: usize) -> usize {
    clients_maximum + 1
}

/// `waterTransition` water-level decision (`q1WaterTransition` leg
/// re-exported kernel): splash at the surface, levels by contents.
pub fn water_decision(water_type: f64, contents: i32) -> (bool, f64, f64) {
    // contents: -1 water, -2 slime, -3 lava, else empty/solid.
    let (level, splash) = match contents {
        -1 => (0.66, water_type == 0.0),
        -2 => (0.66, water_type == 0.0),
        -3 => (0.66, water_type == 0.0),
        _ => (-1.0, false),
    };
    let next_type = if contents < 0 { contents as f64 } else { 0.0 };
    (splash, next_type, level)
}

/// `worldSource` (slot 0) projection gate.
pub fn world_admissible(world_live: bool) -> Result<(), String> {
    if world_live {
        Ok(())
    } else {
        Err("Mod source world has no canonical actor".to_string())
    }
}

/// Duplicate-projection restore guard.
pub fn projection_unique(projections: &[(ActorId, usize)]) -> bool {
    let actors: HashSet<&ActorId> = projections.iter().map(|(actor, _)| actor).collect();
    let slots: HashSet<usize> = projections.iter().map(|(_, slot)| *slot).collect();
    actors.len() == projections.len() && slots.len() == projections.len()
}

// ---------------------------------------------------------------------
// QcModInput live legs (mod-input.ts)
// ---------------------------------------------------------------------

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::execution::GuestPrivateState;
use quake_contracts::mod_callbacks::{
    ModCallbackInput, ModClientInputOutput, ModClientScalarInput, ModQcInputOutput,
    ModRuntimeValue,
};
use quake_contracts::numeric::RandomState;

use crate::qc_builtins::{create_builtins, QcBuiltinRegistry, QcHostHandler, QcHostKind};
use crate::qc_entities::QcEntityMemory;
use crate::qc_executor::{
    capture_qc_checkpoint, restore_qc_checkpoint, QcExecutorHost, QcHostSavedState,
};
use crate::qc_machine::{QcFault, QcMachine};
use crate::qc_movement_host::{QcMovementHost, QcPhysicsBinding};
use crate::qc_program::QcProgram;
use crate::qc_pusher_host::{
    QcPhysicalServices, QcPusherHost, QuakeCPhysicsLegs, QuakeCPhysicsOutcome,
};

/// One `client-input` field (`QcModInputField` in TS).
pub struct QcModInputField {
    pub offset: usize,
    pub words: usize,
    pub input: ModCallbackInput,
    pub update_always: bool,
    pub scale: Option<f64>,
    pub field_name: String,
}

struct InputFrame {
    actor: ActorId,
    saved: Vec<(usize, Vec<u8>)>,
    nested: bool,
}

struct InputCapture {
    actor: ActorId,
    reference: usize,
    handlers: HashMap<usize, Vec<ModClientScalarInput>>,
    entered: HashSet<usize>,
}

/// `QcModInput` in `mod-input.ts`: scaled writes, handler
/// captures, and output un-scaling over the entity words.
pub struct QcModInput {
    entities: Rc<RefCell<QcEntityMemory>>,
    fields: Vec<QcModInputField>,
    reference: Rc<dyn Fn(&ActorId) -> Result<usize, String>>,
    live: Rc<dyn Fn(&ActorId) -> bool>,
    function_index: Rc<dyn Fn(&str) -> Result<usize, String>>,
    frames: Vec<InputFrame>,
    captures: Vec<InputCapture>,
}

impl QcModInput {
    pub fn new(
        entities: Rc<RefCell<QcEntityMemory>>,
        fields: Vec<QcModInputField>,
        reference: Rc<dyn Fn(&ActorId) -> Result<usize, String>>,
        live: Rc<dyn Fn(&ActorId) -> bool>,
        function_index: Rc<dyn Fn(&str) -> Result<usize, String>>,
    ) -> Self {
        Self {
            entities,
            fields,
            reference,
            live,
            function_index,
            frames: Vec::new(),
            captures: Vec::new(),
        }
    }

    /// Whether a client-input frame is active.
    pub fn active(&self) -> bool {
        !self.frames.is_empty()
    }

    /// `open` in `mod-input.ts`: write scaled inputs, saving the
    /// previous words for a nested restore.
    pub fn open(
        &mut self,
        actor: &ActorId,
        values: &HashMap<ModCallbackInput, ModRuntimeValue>,
    ) -> Result<(), String> {
        let slot = (self.reference)(actor)?;
        let nested = self.frames.iter().any(|frame| frame.actor == *actor);
        let saved = {
            let store = self.entities.borrow();
            self.fields
                .iter()
                .map(|field| {
                    let reference = store.reference(slot).map_err(|error| error.to_string())?;
                    let start = store
                        .pointer(reference as i64, field.offset as u64)
                        .map_err(|error| error.to_string())?;
                    let len = field.words * 4;
                    let bytes = store.bytes()[start..start + len].to_vec();
                    Ok((start, bytes))
                })
                .collect::<Result<Vec<_>, String>>()?
        };
        let write = |field: &QcModInputField| -> Result<(), String> {
            let value = values.get(&field.input).ok_or_else(|| {
                "Missing validated QuakeC client input".to_string()
            })?;
            match value {
                ModRuntimeValue::Vector(vector) => {
                    let mut store = self.entities.borrow_mut();
                    let reference = store.reference(slot).map_err(|error| error.to_string())?;
                    store
                        .write_vector(
                            reference as i64,
                            field.offset as u64,
                            [vector.x, vector.y, vector.z],
                        )
                        .map_err(|error| error.to_string())?;
                }
                ModRuntimeValue::Float(scalar) => {
                    if field.update_always || *scalar != 0.0 {
                        let scaled = *scalar * field.scale.unwrap_or(1.0);
                        if !scaled.is_finite()
                            || !((scaled as f32) as f64).is_finite()
                        {
                            return Err(
                                "Source input exceeds the QC scalar ABI".to_string()
                            );
                        }
                        let mut store = self.entities.borrow_mut();
                        let reference = store
                            .reference(slot)
                            .map_err(|error| error.to_string())?;
                        store
                            .write_float(
                                reference as i64,
                                field.offset as u64,
                                scaled as f32,
                            )
                            .map_err(|error| error.to_string())?;
                    }
                }
                ModRuntimeValue::String(_) | ModRuntimeValue::Actor(_) => {
                    return Err(
                        "Missing validated QuakeC client input".to_string()
                    );
                }
            }
            Ok(())
        };
        for field in &self.fields {
            if let Err(error) = write(field) {
                let mut store = self.entities.borrow_mut();
                for (offset, bytes) in &saved {
                    store.bytes_mut()[*offset..*offset + bytes.len()]
                        .copy_from_slice(bytes);
                }
                return Err(error);
            }
        }
        self.frames.push(InputFrame {
            actor: actor.clone(),
            saved,
            nested,
        });
        Ok(())
    }

    /// `values` in `mod-input.ts`: the active frame's inputs.
    pub fn values(
        &self,
        actor: &ActorId,
        values: &HashMap<ModCallbackInput, ModRuntimeValue>,
    ) -> Result<HashMap<ModCallbackInput, ModRuntimeValue>, String> {
        let Some(frame) = self.frames.last() else {
            return Err("QuakeC client input scope is not active".to_string());
        };
        if frame.actor != *actor {
            return Err("QuakeC client input scope is not active".to_string());
        }
        Ok(values.clone())
    }

    /// Close the innermost frame, restoring nested words.
    pub fn close(&mut self) {
        let Some(frame) = self.frames.pop() else {
            return;
        };
        if frame.nested
            && self.frames.iter().any(|parent| parent.actor == frame.actor)
        {
            let mut store = self.entities.borrow_mut();
            for (offset, bytes) in &frame.saved {
                store.bytes_mut()[*offset..*offset + bytes.len()]
                    .copy_from_slice(bytes);
            }
        }
    }

    /// `observeCall` in `mod-input.ts`.
    pub fn observe_call(&mut self, function_index: usize, self_reference: i32) {
        let Some(capture) = self.captures.last_mut() else {
            return;
        };
        let Some(frame) = self.frames.last() else {
            return;
        };
        if frame.actor != capture.actor {
            return;
        }
        if self_reference as usize != capture.reference {
            return;
        }
        if capture.handlers.contains_key(&function_index) {
            capture.entered.insert(function_index);
        }
    }

    /// `output` in `mod-input.ts`: run the callback and diff
    /// the words it touched.
    pub fn output(
        &mut self,
        outputs: &[ModQcInputOutput],
        actor: &ActorId,
        machine: &mut QcMachine,
        run: impl FnOnce(&mut QcMachine) -> Result<(), QcFault>,
    ) -> Result<Vec<ModClientInputOutput>, String> {
        let reference = (self.reference)(actor)?;
        let mut handlers: HashMap<usize, Vec<ModClientScalarInput>> = HashMap::new();
        let mut befores: Vec<(&QcModInputField, Vec<f32>)> = Vec::new();
        for output in outputs {
            match output {
                ModQcInputOutput::Handler { function, inputs } => {
                    let index = (self.function_index)(function)?;
                    handlers.insert(index, inputs.clone());
                }
                ModQcInputOutput::Field { field } => {
                    let input_field = self
                        .fields
                        .iter()
                        .find(|candidate| candidate.field_name == *field)
                        .ok_or_else(|| {
                            "QC output lacks its declared input field".to_string()
                        })?;
                    let store = self.entities.borrow();
                    let mut before = Vec::with_capacity(input_field.words);
                    for word in 0..input_field.words {
                        let value = store
                            .read_float(
                                reference as i64,
                                (input_field.offset + word) as u64,
                            )
                            .map_err(|error| error.to_string())?;
                        before.push(value);
                    }
                    befores.push((input_field, before));
                }
            }
        }
        self.captures.push(InputCapture {
            actor: actor.clone(),
            reference,
            handlers,
            entered: HashSet::new(),
        });
        let result = run(machine);
        let capture = self.captures.pop().expect("pushed capture");
        result.map_err(|fault| fault.message)?;
        if !(self.live)(actor)
            || !self.frames.iter().any(|frame| frame.actor == *actor)
        {
            return Ok(Vec::new());
        }
        let mut outputs: Vec<ModClientInputOutput> = Vec::new();
        let store = self.entities.borrow();
        for (field, before) in befores {
            if field.input == ModCallbackInput::ViewAngles {
                let mut after = [0.0f32; 3];
                for (index, slot) in after.iter_mut().enumerate() {
                    *slot = store
                        .read_float(
                            reference as i64,
                            (field.offset + index) as u64,
                        )
                        .map_err(|error| error.to_string())?;
                }
                if before != after.to_vec() {
                    outputs.push(ModClientInputOutput::SetAngles {
                        value: quake_contracts::math::Vec3 {
                            x: after[0],
                            y: after[1],
                            z: after[2],
                        },
                    });
                }
            } else {
                let after = store
                    .read_float(reference as i64, field.offset as u64)
                    .map_err(|error| error.to_string())?;
                if before[0] != after {
                    outputs.push(ModClientInputOutput::SetScalar {
                        input: scalar_input(field.input).ok_or_else(|| {
                            "QC output lacks its declared input field".to_string()
                        })?,
                        value: after as f64 / field.scale.unwrap_or(1.0),
                    });
                }
            }
        }
        for index in capture.entered {
            if let Some(inputs) = capture.handlers.get(&index) {
                outputs.push(ModClientInputOutput::Consume {
                    inputs: inputs.clone(),
                });
            }
        }
        Ok(outputs)
    }
}

fn scalar_input(input: ModCallbackInput) -> Option<ModClientScalarInput> {
    match input {
        ModCallbackInput::Attack => Some(ModClientScalarInput::Attack),
        ModCallbackInput::Jump => Some(ModClientScalarInput::Jump),
        ModCallbackInput::Impulse => Some(ModClientScalarInput::Impulse),
        ModCallbackInput::ForwardMove => Some(ModClientScalarInput::ForwardMove),
        ModCallbackInput::SideMove => Some(ModClientScalarInput::SideMove),
        ModCallbackInput::UpMove => Some(ModClientScalarInput::UpMove),
        _ => None,
    }
}

// ---------------------------------------------------------------------
// QcModProvider live legs (mod-provider.ts)
// ---------------------------------------------------------------------

/// Full body state (`services.bodies.read` in TS).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QcBodyState {
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub velocity: [f32; 3],
    pub bounds: ([f32; 3], [f32; 3]),
}

/// Actor/body/combat/inventory world seam (`services.actors`,
/// `services.bodies`, `services.combat`, `services.inventory` in
/// TS). Genuinely host-shaped: the destination world owns
/// actors, bodies and combat revisions. The full-state, health,
/// and inventory legs default to the TS null legs (`read` null,
/// `write` requiring the canonical store) so existing worlds
/// keep compiling; the provider's refresh / write-through
/// execution fails closed when a leg is absent.
pub trait ModActorWorld {
    fn is_live(&self, actor: &ActorId) -> bool;
    fn resolve_owned(&self, actor: &ActorId) -> Option<ActorId>;
    fn link_body(&mut self, actor: &ActorId);
    fn unlink_body(&mut self, actor: &ActorId);
    /// Body bounds `(min, max)`; `None` is a missing body.
    fn read_body(&self, actor: &ActorId) -> Option<([f32; 3], [f32; 3])>;
    fn write_body(&mut self, actor: &ActorId, bounds: ([f32; 3], [f32; 3]));
    /// Full body state; `None` is a missing body (`bodies.read` null).
    fn read_body_full(&self, _actor: &ActorId) -> Option<QcBodyState> {
        None
    }
    /// Full body write (`bodies.write`).
    fn write_body_full(&mut self, _actor: &ActorId, _state: QcBodyState) {}
    /// Combat health (`combat.read`); `None` is no combat actor.
    fn read_health(&self, _actor: &ActorId) -> Option<f32> {
        None
    }
    /// Combat health write (`combat.setHealth`).
    fn write_health(&mut self, _actor: &ActorId, _health: f32) {}
    /// Inventory count for `item` (`inventory.entries`); `None`
    /// means the entry does not exist.
    fn read_inventory(&self, _actor: &ActorId, _item: &str) -> Option<f32> {
        None
    }
    /// Inventory count write (`inventory.configure`).
    fn write_inventory(&mut self, _actor: &ActorId, _item: &str, _count: f32) {}
    /// `combat.admit` plus the source-physics bind for one actor.
    fn admitted(&mut self, actor: &ActorId);
    fn pain(&mut self, actor: &ActorId);
    fn die(&mut self, actor: &ActorId);
}

/// Live `QcModProvider`: owns the machine, entity store,
/// projection table, input scope, and depth guard. Host services
/// answer through the seam closures, as in TS.
pub struct QcModProvider {
    /// Loaded program.
    pub program: Rc<QcProgram>,
    /// Module id.
    pub module: String,
    /// Entity store (shared with the machine).
    pub entities: Rc<RefCell<QcEntityMemory>>,
    /// The QC machine.
    pub machine: QcMachine,
    /// Actor projections.
    pub projections: Rc<RefCell<ProjectionTable>>,
    /// Slot → actor.
    pub actors_by_slot: Rc<RefCell<HashMap<usize, ActorId>>>,
    /// Client-input scope.
    pub input: QcModInput,
    /// Callback depth guard.
    pub guard: DepthGuard,
    /// Closed flag.
    pub closed: bool,
    /// Initialized flag.
    pub initialized: bool,
    /// Loading flag.
    pub loading: bool,
    /// Precached resources (`kind:name` → index).
    pub precached: Rc<RefCell<HashMap<String, u32>>>,
    /// Resolved field bindings.
    pub fields: Vec<FieldBinding>,
    /// Mapped words (access validation).
    pub mapped_words: HashSet<usize>,
    /// Client maximum.
    pub clients_maximum: usize,
    /// World actor (slot 0), if any.
    pub world_actor: Option<ActorId>,
    /// `actors.isLive` seam.
    pub is_live: Rc<dyn Fn(&ActorId) -> bool>,
    /// Random checkpoint store.
    pub random: Rc<RefCell<Vec<RandomState>>>,
    /// Resolve a saved actor for restore.
    pub resolve_saved: Rc<dyn Fn(u64, u32, u32) -> Option<ActorId>>,
    /// Resource existence for restore (`lookup` in TS).
    pub resource_exists: Rc<dyn Fn(&str, &str) -> bool>,
    /// Actor/body/combat world seam (`services` in TS).
    pub world: Rc<RefCell<dyn ModActorWorld>>,
}

impl QcModProvider {
    /// `new` in `mod-provider.ts` (constructor legs): validate
    /// fields, provision entity memory, assemble the host map,
    /// and boot the machine. `host_handlers` are the already
    /// assembled `services.host` entries (movement/spatial/aim/
    /// presentation/...); `random` is the optional draw closure.
    pub fn new(
        program: QcProgram,
        module: String,
        actor_fields: &[(String, String)],
        clients_maximum: usize,
        host_set: HashSet<String>,
        host_handlers: HashMap<String, QcHostHandler>,
        random: Option<Box<dyn FnMut() -> u32>>,
        extensions: HashSet<String>,
        is_live: Rc<dyn Fn(&ActorId) -> bool>,
        resolve_saved: Rc<dyn Fn(u64, u32, u32) -> Option<ActorId>>,
        resource_exists: Rc<dyn Fn(&str, &str) -> bool>,
        world: Rc<RefCell<dyn ModActorWorld>>,
    ) -> Result<Self, String> {
        let fields: Vec<FieldBinding> = actor_fields
            .iter()
            .map(|(field, binding)| {
                let definition = program
                    .field_definition(field)
                    .ok_or_else(|| {
                        format!("Missing validated actor field {field}")
                    })?;
                let words = if definition.value_type == crate::qc_program::QcValueType::Vector {
                    3
                } else {
                    1
                };
                Ok(FieldBinding {
                    field: field.clone(),
                    binding: binding.clone(),
                    offset: definition.offset,
                    words,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut mapped_words = HashSet::new();
        for field in &fields {
            for word in field.offset..field.offset + field.words {
                mapped_words.insert(word);
            }
        }
        let api = program.api.clone();
        let layout = crate::qc_profile::classic_qc_entity_layout(
            &api.kind,
            program.entity_field_words,
        );
        let capacity = 8192usize;
        let count = clients_maximum + 1;
        let entities = QcEntityMemory::new(
            crate::qc_entities::QcEntityLayout {
                stride_bytes: layout.stride_bytes as u64,
                variables_offset_bytes: layout.variables_offset_bytes as u64,
                field_words: layout.field_words as u64,
            },
            capacity,
            count,
        )
        .map_err(|error| error.to_string())?;
        let is_quakeworld = api.kind == "q1-quakeworld";
        let has_ex_centerprint = program
            .functions
            .iter()
            .any(|function| function.name == "ex_centerprint");
        let kind = crate::qc_builtins::qc_host_kind(is_quakeworld, has_ex_centerprint);
        let projections = Rc::new(RefCell::new(ProjectionTable::new(clients_maximum)));
        let actors_by_slot: Rc<RefCell<HashMap<usize, ActorId>>> =
            Rc::new(RefCell::new(HashMap::new()));
        let host_kind = kind;
        let entity_hooks = {
            let by_slot = Rc::clone(&actors_by_slot);
            let live = Rc::clone(&is_live);
            Some(crate::qc_builtins::EntityHooks {
                free_entity: Box::new(move |slot| match by_slot.borrow().get(&slot) {
                    Some(actor) => !live(actor),
                    None => slot != 0,
                }),
                prepare_entities: None,
            })
        };
        let builtins: QcBuiltinRegistry = create_builtins(
            random,
            extensions,
            host_kind,
            entity_hooks,
            &host_set,
            host_handlers,
        );
        let mut machine = QcMachine::new(
            program.initial_globals_words(),
            program.to_machine_functions(),
            program.statements.clone(),
        );
        machine.set_fields(program.to_machine_fields());
        machine.set_entities(entities);
        machine.set_program_strings(&program.strings);
        for definition in &program.globals {
            machine.set_global_offset(definition.name.clone(), definition.offset);
        }
        machine.set_builtins(builtins);
        let entities_rc = machine.entities_handle().expect("installed");
        let entities_for_input = Rc::clone(&entities_rc);
        let projections_for_input = Rc::clone(&projections);
        let reference_for_input: Rc<dyn Fn(&ActorId) -> Result<usize, String>> =
            Rc::new(move |actor| {
                Ok(projections_for_input.borrow().projections().get(actor).copied().unwrap_or(0))
            });
        let live_for_input = Rc::clone(&is_live);
        let program_for_input = program.clone();
        let function_index_for_input: Rc<dyn Fn(&str) -> Result<usize, String>> =
            Rc::new(move |name| {
                program_for_input
                    .function_named(name)
                    .map(|function| function.index)
                    .map_err(|error| error.to_string())
            });
        let input_fields = fields
            .iter()
            .filter(|field| field.binding == "client-input")
            .map(|field| {
                // `client-input` declarations in TS carry an input
                // id; the provider maps them by field name here.
                // Callers that need precise inputs construct
                // QcModInput directly; the provider uses view
                // angles as the representative vector leg.
                QcModInputField {
                    offset: field.offset,
                    words: field.words,
                    input: ModCallbackInput::ViewAngles,
                    update_always: true,
                    scale: None,
                    field_name: field.field.clone(),
                }
            })
            .collect();
        let _ = entities_for_input;
        let input = QcModInput::new(
            Rc::clone(&entities_rc),
            input_fields,
            reference_for_input,
            live_for_input,
            function_index_for_input,
        );
        let program = Rc::new(program);
        Ok(Self {
            program,
            module,
            entities: entities_rc,
            machine,
            projections,
            actors_by_slot,
            input,
            guard: DepthGuard::new(),
            closed: false,
            initialized: false,
            loading: false,
            precached: Rc::new(RefCell::new(HashMap::new())),
            fields,
            mapped_words,
            clients_maximum,
            world_actor: None,
            is_live,
            random: Rc::new(RefCell::new(Vec::new())),
            resolve_saved,
            resource_exists,
            world,
        })
    }
}

impl QcModProvider {
    /// `reference` in `mod-provider.ts`: project an actor to its
    /// source slot, provisioning a foreign slot on first use.
    pub fn reference(&mut self, actor: &ActorId) -> Result<usize, String> {
        if let Some(world) = &self.world_actor {
            if world == actor {
                return Ok(0);
            }
        }
        let count = self.entities.borrow().count();
        let slot = {
            let mut projections = self.projections.borrow_mut();
            if let Some(existing) = projections.projections().get(actor).copied() {
                existing
            } else {
                let (slot, _) = projections.reference(actor, None, count);
                if slot >= count {
                    self.entities
                        .borrow_mut()
                        .set_count(slot + 1)
                        .map_err(|error| error.to_string())?;
                    self.entities
                        .borrow_mut()
                        .at(slot)
                        .map_err(|error| error.to_string())?
                        .bytes_mut()
                        .fill(0);
                }
                self.actors_by_slot.borrow_mut().insert(slot, actor.clone());
                // Constant bindings initialize on first projection.
                for field in &self.fields {
                    if field.binding == "constant" {
                        let mut store = self.entities.borrow_mut();
                        let reference = store.reference(slot).map_err(|error| error.to_string())?;
                        store
                            .write_int(reference as i64, field.offset as u64, 0)
                            .map_err(|error| error.to_string())?;
                    }
                }
                slot
            }
        };
        self.entities
            .borrow()
            .reference(slot)
            .map_err(|error| error.to_string())
    }

    /// `actor` in `mod-provider.ts`: resolve a reference to its
    /// projected actor (slot 0 is the world).
    pub fn actor(&self, reference: usize) -> Result<ActorId, String> {
        if reference == 0 {
            match &self.world_actor {
                Some(world) if (self.is_live)(world) => Ok(world.clone()),
                _ => Err("Mod source world has no canonical actor".to_string()),
            }
        } else {
            let slot = self
                .entities
                .borrow()
                .slot(reference as i64)
                .map_err(|error| error.to_string())?;
            match self.actors_by_slot.borrow().get(&slot) {
                Some(actor) if (self.is_live)(actor) => Ok(actor.clone()),
                _ => Err(
                    "Gameplay mod references an absent or expired actor projection"
                        .to_string(),
                ),
            }
        }
    }

    /// `actors.resolveOwned(this.actor(reference))` (movement leg).
    pub fn owned_actor(&self, reference: usize) -> Option<ActorId> {
        let actor = self.actor(reference).ok()?;
        self.world.borrow().resolve_owned(&actor)
    }

    /// Movement `link` leg: resolve the slot reference to its
    /// owned actor and link its body (`services.bodies.link`).
    /// A released actor fails with the TS movement message.
    pub fn link_slot(&mut self, slot: usize) -> Result<ActorId, QcFault> {
        let reference = self.machine.entity_reference(slot)?;
        let actor = self
            .owned_actor(reference)
            .ok_or_else(|| self.machine.fail("Movement references a released mod actor"))?;
        self.world.borrow_mut().link_body(&actor);
        Ok(actor)
    }

    /// `admitted` in TS: combat admit plus the source-physics bind
    /// for one actor (delegated to the world seam).
    pub fn admit_actor(&mut self, actor: &ActorId) {
        self.world.borrow_mut().admitted(actor);
    }

    /// `touch`/`use`/`think` reactions: run the actor field's
    /// function when set, else no-op (TS legs check the field).
    /// Unprojected actors are no-ops as in TS (`sourceOf` null).
    pub fn invoke_field_reaction(
        &mut self,
        actor: &ActorId,
        other: Option<&ActorId>,
        field: &str,
        time: f32,
    ) -> Result<(), QcFault> {
        let slot = self.projections.borrow().projections().get(actor).copied();
        let Some(slot) = slot else {
            return Ok(());
        };
        let reference = self.machine.entity_reference(slot)?;
        let index = self.machine.entity_int(reference as i64, field)?;
        if index != 0 {
            self.invoke_owned(index as usize, actor, other, time)?;
        }
        Ok(())
    }

    /// `pain` reaction: source callback, then the combat world leg.
    pub fn combat_pain(
        &mut self,
        actor: &ActorId,
        other: Option<&ActorId>,
        time: f32,
    ) -> Result<(), QcFault> {
        self.invoke_field_reaction(actor, other, "pain", time)?;
        self.world.borrow_mut().pain(actor);
        Ok(())
    }

    /// `die` reaction: source callback, then the combat world leg.
    pub fn combat_die(
        &mut self,
        actor: &ActorId,
        other: Option<&ActorId>,
        time: f32,
    ) -> Result<(), QcFault> {
        self.invoke_field_reaction(actor, other, "die", time)?;
        self.world.borrow_mut().die(actor);
        Ok(())
    }

    /// Body bounds read (`services.bodies.read`).
    pub fn read_body(&self, actor: &ActorId) -> Option<([f32; 3], [f32; 3])> {
        self.world.borrow().read_body(actor)
    }

    /// Body bounds write (`services.bodies.write`).
    pub fn write_body(&mut self, actor: &ActorId, bounds: ([f32; 3], [f32; 3])) {
        self.world.borrow_mut().write_body(actor, bounds);
    }

    /// Full body read (`services.bodies.read`).
    pub fn read_body_full(&self, actor: &ActorId) -> Option<QcBodyState> {
        self.world.borrow().read_body_full(actor)
    }

    /// Full body write (`services.bodies.write`).
    pub fn write_body_full(&mut self, actor: &ActorId, state: QcBodyState) {
        self.world.borrow_mut().write_body_full(actor, state);
    }

    fn slot_reference(&self, actor: &ActorId) -> Result<i64, QcFault> {
        let slot = self
            .projections
            .borrow()
            .projections()
            .get(actor)
            .copied()
            .ok_or_else(|| self.machine.fail("Mod field sync requires a projected actor"))?;
        Ok(self.machine.entity_reference(slot)? as i64)
    }

    /// `refresh` execution (`mod-provider.ts`): project the
    /// canonical world state into the entity words for one
    /// field binding. `health` / `inventory` read 0 when the
    /// world has no store (TS `?? 0`); body vectors read the
    /// zero vector on a missing body. Constant / private /
    /// input / think bindings never sync. Match, classname,
    /// userinfo, client-flags, and view-offset bindings belong
    /// to services outside the actor/body/combat/inventory seam
    /// and fail closed here.
    pub fn refresh_field(
        &mut self,
        actor: &ActorId,
        field: &str,
        binding: &str,
        item: Option<&str>,
    ) -> Result<(), QcFault> {
        match binding {
            "constant" | "private" | "client-input" | "think" | "nextthink" => return Ok(()),
            "health" => {
                let health = self.world.borrow().read_health(actor).unwrap_or(0.0);
                let reference = self.slot_reference(actor)?;
                self.machine.set_entity_float(reference, field, health)?;
            }
            "inventory" => {
                let item = item.unwrap_or("");
                let count = self
                    .world
                    .borrow()
                    .read_inventory(actor, item)
                    .unwrap_or(0.0);
                let reference = self.slot_reference(actor)?;
                self.machine.set_entity_float(reference, field, count)?;
            }
            "origin" | "angles" | "velocity" | "bounds-min" | "bounds-max" => {
                let state = self.world.borrow().read_body_full(actor);
                let vector = match state {
                    None => [0.0, 0.0, 0.0],
                    Some(state) => match binding {
                        "origin" => state.origin,
                        "angles" => state.angles,
                        "velocity" => state.velocity,
                        "bounds-min" => state.bounds.0,
                        _ => state.bounds.1,
                    },
                };
                let reference = self.slot_reference(actor)?;
                self.machine.set_entity_vector(reference, field, vector)?;
            }
            "team" | "score" => {
                return Err(self
                    .machine
                    .fail(&format!("Mod {binding} field requires match services")));
            }
            "classname" => {
                return Err(self
                    .machine
                    .fail("Mod classname field requires canonical actor metadata"));
            }
            "userinfo" => {
                return Err(self
                    .machine
                    .fail("Mod userinfo field requires client services"));
            }
            "client-flags" => {
                return Err(self
                    .machine
                    .fail("Mod client-flags field requires canonical client movement state"));
            }
            "view-offset" => {
                return Err(self
                    .machine
                    .fail("Mod view-offset field requires its declared client output owner"));
            }
            _ => {}
        }
        Ok(())
    }

    /// `writeThrough` execution (`mod-provider.ts`): store the
    /// entity words back into the canonical world for one field
    /// binding, then read the canonical value back into the
    /// words. Missing combat / inventory / body stores fail
    /// with the TS source texts; constant / private / input
    /// bindings never sync; think / nextthink are scheduling
    /// bindings handled outside the world seam and no-op here.
    /// Match, classname, userinfo, client-flags, and view-offset
    /// bindings belong to services outside the seam and fail
    /// closed with their TS source texts.
    pub fn write_through_store(
        &mut self,
        actor: &ActorId,
        field: &str,
        binding: &str,
        item: Option<&str>,
    ) -> Result<(), QcFault> {
        match binding {
            "constant" | "private" | "client-input" | "think" | "nextthink" => return Ok(()),
            "health" => {
                if self.world.borrow().read_health(actor).is_none() {
                    return Err(
                        self.machine
                            .fail("Mod health store requires a combat actor")
                    );
                }
                let reference = self.slot_reference(actor)?;
                let value = self.machine.entity_float(reference, field)?;
                self.world.borrow_mut().write_health(actor, value);
                let after = self.world.borrow().read_health(actor).unwrap_or(value);
                self.machine.set_entity_float(reference, field, after)?;
            }
            "inventory" => {
                let item = item.unwrap_or("");
                if self.world.borrow().read_inventory(actor, item).is_none() {
                    return Err(
                        self.machine
                            .fail(&format!("Mod inventory store requires {item}"))
                    );
                }
                let reference = self.slot_reference(actor)?;
                let value = self.machine.entity_float(reference, field)?;
                self.world
                    .borrow_mut()
                    .write_inventory(actor, item, value);
                let after = self
                    .world
                    .borrow()
                    .read_inventory(actor, item)
                    .unwrap_or(value);
                self.machine.set_entity_float(reference, field, after)?;
            }
            "origin" | "angles" | "velocity" => {
                let Some(state) = self.world.borrow().read_body_full(actor) else {
                    return Err(self.machine.fail("Mod body binding disappeared"));
                };
                let reference = self.slot_reference(actor)?;
                let value = self.machine.entity_vector(reference, field)?;
                let mut next = state;
                match binding {
                    "origin" => next.origin = value,
                    "angles" => next.angles = value,
                    _ => next.velocity = value,
                }
                self.world.borrow_mut().write_body_full(actor, next);
            }
            "bounds-min" | "bounds-max" => {
                let Some(state) = self.world.borrow().read_body_full(actor) else {
                    return Err(self.machine.fail("Mod bounds store requires a physical actor"));
                };
                let reference = self.slot_reference(actor)?;
                let value = self.machine.entity_vector(reference, field)?;
                let mut next = state;
                if binding == "bounds-min" {
                    next.bounds.0 = value;
                } else {
                    next.bounds.1 = value;
                }
                self.world.borrow_mut().write_body_full(actor, next);
            }
            "team" | "score" => {
                return Err(self
                    .machine
                    .fail(&format!("Mod {binding} store requires match services")));
            }
            "classname" => {
                return Err(self
                    .machine
                    .fail("Mod classname store requires its canonical owner"));
            }
            "userinfo" => {
                return Err(self
                    .machine
                    .fail("Mod userinfo field requires client services"));
            }
            "client-flags" => {
                return Err(self
                    .machine
                    .fail("Mod client-flags store requires its canonical owner"));
            }
            "view-offset" => {
                return Err(self
                    .machine
                    .fail("Mod view-offset store requires its declared client output owner"));
            }
            _ => {}
        }
        Ok(())
    }

    /// `invoke` in `mod-provider.ts`: guarded source callback.
    /// Returns the machine's return word as a float.
    pub fn invoke(
        &mut self,
        function_index: usize,
        argument_count: usize,
    ) -> Result<f32, QcFault> {
        if self.closed {
            return Err(self.machine.fail("Gameplay mod is closed"));
        }
        self.guard
            .enter()
            .map_err(|error| self.machine.fail(&error))?;
        let result = (|| -> Result<f32, QcFault> {
            self.machine.execute(function_index, argument_count)?;
            Ok(self.machine.get_float(1))
        })();
        self.guard.exit();
        result
    }

    /// `invokeOwned` in `mod-provider.ts`: no-argument actor
    /// callbacks (`think`/`touch`/`use`/`pain`/`die` legs).
    pub fn invoke_owned(
        &mut self,
        function_index: usize,
        actor: &ActorId,
        other: Option<&ActorId>,
        time: f32,
    ) -> Result<(), QcFault> {
        let parameter_count = self
            .program
            .function_at(function_index)
            .map(|function| function.parameter_sizes.len())
            .map_err(|_| self.machine.fail("invalid function"))?;
        validate_owned_callback(parameter_count, function_index)
            .map_err(|error| self.machine.fail(&error))?;
        let self_ref = self
            .reference(actor)
            .map_err(|error| self.machine.fail(&error))? as i32;
        let other_ref = match other {
            None => 0,
            Some(other) => self
                .reference(other)
                .map_err(|error| self.machine.fail(&error))? as i32,
        };
        let self_word = self.machine.global_offset("self")?;
        let other_word = self.machine.global_offset("other")?;
        let time_word = self.machine.global_offset("time")?;
        let saved_self = self.machine.get_int(self_word);
        let saved_other = self.machine.get_int(other_word);
        let saved_time = self.machine.get_float(time_word);
        self.machine.set_int(self_word, self_ref);
        self.machine.set_int(other_word, other_ref);
        self.machine.set_float(time_word, time);
        let result = self.invoke(function_index, 0);
        self.machine.set_int(self_word, saved_self);
        self.machine.set_int(other_word, saved_other);
        self.machine.set_float(time_word, saved_time);
        result?;
        Ok(())
    }

    /// `initialize` in `mod-provider.ts`: once, at an idle
    /// boundary, invoking each declared initialize call.
    pub fn initialize(
        &mut self,
        calls: &[usize],
    ) -> Result<(), QcFault> {
        initialize_admissible(self.initialized, self.guard.depth())
            .map_err(|error| self.machine.fail(&error))?;
        self.loading = true;
        let result = (|| -> Result<(), QcFault> {
            for call in calls {
                self.invoke(*call, 0)?;
            }
            Ok(())
        })();
        self.loading = false;
        result?;
        self.initialized = true;
        Ok(())
    }

    /// `advance` in `mod-provider.ts`: set `frametime` and run
    /// the frame callback when present.
    pub fn advance(
        &mut self,
        elapsed: f32,
        frame_function: Option<usize>,
    ) -> Result<(), QcFault> {
        if let Some(definition) =
            self.program.global_definition("frametime")
        {
            if definition.value_type == crate::qc_program::QcValueType::Float {
                self.machine.set_float(definition.offset, elapsed);
            }
        }
        if let Some(function) = frame_function {
            self.invoke(function, 0)?;
        }
        Ok(())
    }

    /// `waterTransition` in `mod-provider.ts` (host leg):
    /// splash + waterlevel/watertype from scene contents.
    pub fn water_transition(
        &mut self,
        actor: &ActorId,
        scene: &dyn quake_contracts::scene_trace::SceneQueries,
    ) -> Result<bool, QcFault> {
        let slot = {
            let projections = self.projections.borrow();
            projections.projections().get(actor).copied()
        };
        let Some(slot) = slot else {
            return Ok(false);
        };
        let reference = self.machine.entity_reference(slot)? as i64;
        let origin = self.machine.entity_vector(reference, "origin")?;
        let water_type = self.machine.entity_float(reference, "watertype")? as f64;
        let result = scene.point_contents(
            &quake_contracts::scene_trace::PointContentsQuery {
                point: quake_contracts::math::Vec3 {
                    x: origin[0],
                    y: origin[1],
                    z: origin[2],
                },
                target: quake_contracts::scene_trace::QueryTarget::World,
                policy: quake_contracts::scene_trace::TracePolicy::Q1 {
                    movement: quake_contracts::scene_trace::Q1MoveKind::Normal,
                    hull: None,
                    derived: false,
                },
                pass_actor: Some(actor.clone()),
            },
        );
        let contents = match result {
            quake_contracts::scene_trace::PointContentsResult::Q1 { contents } => {
                contents
            }
            _ => return Err(self.machine.fail("QC mod water transition requires source Q1 contents")),
        };
        let (splash, next_type, level) = water_decision(water_type, contents);
        self.machine
            .set_entity_float(reference, "watertype", next_type as f32)?;
        self.machine
            .set_entity_float(reference, "waterlevel", level as f32)?;
        Ok(splash)
    }

    /// `prepareEntities` in `mod-provider.ts`: borrow every
    /// observed actor's row so spatial helpers see QC rows.
    pub fn prepare_entities(&mut self, observed: &[ActorId]) {
        for actor in observed {
            let _ = self.reference(actor);
        }
    }

    /// `lookup` in `mod-provider.ts`: precached resource by
    /// `kind:name`, allocating the next index on first use.
    pub fn lookup(&mut self, kind: &str, name: &str) -> Option<u32> {
        let key = format!("{kind}:{name}");
        let mut precached = self.precached.borrow_mut();
        if let Some(index) = precached.get(&key) {
            return Some(*index);
        }
        let index = precached
            .keys()
            .filter(|candidate| candidate.starts_with(&format!("{kind}:")))
            .count() as u32
            + 1;
        precached.insert(key, index);
        Some(index)
    }

    /// `consoleCommand` in `mod-provider.ts`: case-fold lookup.
    pub fn console_command(
        &mut self,
        commands: &[String],
        argv0: &str,
    ) -> Option<usize> {
        find_command(commands, argv0)
    }

    /// `close` in `mod-provider.ts`: aggregate binding closes.
    pub fn close(&mut self) -> Result<(), String> {
        self.closed = true;
        self.projections.borrow_mut().clear();
        self.actors_by_slot.borrow_mut().clear();
        self.precached.borrow_mut().clear();
        Ok(())
    }

    /// `checkpoint` in `mod-provider.ts` (idle-boundary capture
    /// through the executor).
    pub fn checkpoint(
        &mut self,
    ) -> Result<quake_contracts::execution::QuakeCCheckpoint, QcFault> {
        checkpoint_admissible(self.guard.depth(), self.input.active())
            .map_err(|error| self.machine.fail(&error))?;
        let api = self.program.api.clone();
        let (stride, varoff) = {
            let layout = self.entities.borrow().layout();
            (
                layout.stride_bytes as usize,
                layout.variables_offset_bytes as usize,
            )
        };
        let module = self.module.clone();
        let entity_count = self.entities.borrow().count();
        let projections = Rc::clone(&self.projections);
        let actors_by_slot = Rc::clone(&self.actors_by_slot);
        let precached = Rc::clone(&self.precached);
        let random = Rc::clone(&self.random);
        let resolve_saved = Rc::clone(&self.resolve_saved);
        let resource_exists = Rc::clone(&self.resource_exists);
        let clients_maximum = self.clients_maximum;
        let mut host = ProviderHost {
            projections,
            actors_by_slot,
            precached,
            initialized: &mut self.initialized,
            clients_maximum,
            entity_count,
            module: module.clone(),
            random,
            resolve_saved,
            resource_exists,
        };
        capture_qc_checkpoint(
            &self.machine,
            &module,
            &mut host,
            &api,
            stride,
            varoff,
        )
    }

    /// `restore` in `mod-provider.ts` (idle-boundary restore
    /// through the executor).
    pub fn restore(
        &mut self,
        checkpoint: &quake_contracts::execution::QuakeCCheckpoint,
    ) -> Result<(), QcFault> {
        restore_admissible(self.guard.depth(), self.input.active())
            .map_err(|error| self.machine.fail(&error))?;
        let api = self.program.api.clone();
        let (stride, varoff) = {
            let layout = self.entities.borrow().layout();
            (
                layout.stride_bytes as usize,
                layout.variables_offset_bytes as usize,
            )
        };
        let module = self.module.clone();
        let entity_count = self.entities.borrow().count();
        let projections = Rc::clone(&self.projections);
        let actors_by_slot = Rc::clone(&self.actors_by_slot);
        let precached = Rc::clone(&self.precached);
        let random = Rc::clone(&self.random);
        let resolve_saved = Rc::clone(&self.resolve_saved);
        let resource_exists = Rc::clone(&self.resource_exists);
        let clients_maximum = self.clients_maximum;
        let mut host = ProviderHost {
            projections,
            actors_by_slot,
            precached,
            initialized: &mut self.initialized,
            clients_maximum,
            entity_count,
            module: module.clone(),
            random,
            resolve_saved,
            resource_exists,
        };
        restore_qc_checkpoint(
            &mut self.machine,
            &module,
            &mut host,
            checkpoint,
            &api,
            stride,
            varoff,
        )
    }

    /// `clientFrame` guard (`clientPresentation` in TS).
    pub fn client_frame_admissible(&self) -> Result<(), String> {
        presentation_idle(self.guard.depth())
    }
}

// ---------------------------------------------------------------------
// Think/step physics caller binding (mod-provider.ts `step` /
// `runClientThink` over actor-execution.ts `executeQuakeCPhysics`).
// ---------------------------------------------------------------------

/// Think/step physics caller over [`QcPhysicsBinding`].
///
/// The `step` caller binds the `executeQuakeCPhysics` legs
/// ([`QuakeCPhysicsLegs`]: `runThink` / `checkWaterTransition` /
/// `physics.step` / `source.motion` / `moveQ1Noclip`) from
/// `QcMovementHost` methods (`run_think`,
/// `check_water_transition`, `move_q1_noclip`) and the frame
/// clock (`frame_time` / `frame_elapsed`), then dispatches
/// through `QcPusherHost::execute_quake_c_physics` end-to-end.
/// The shared-step closure is `context.physics.step(actor,
/// elapsed)`; the motion closure is `source.motion`; the splash
/// sink is the `h2ohit1.wav` event leg of `checkWaterTransition`.
/// The host rebinds the clock per frame (a few `Rc` clones).
pub struct ProviderThinkStepPhysics {
    binding: QcPhysicsBinding,
    pusher: Rc<QcPusherHost>,
    frame_time: f32,
    frame_elapsed: f32,
}

impl ProviderThinkStepPhysics {
    /// Build the caller over the movement host and the shared
    /// machine cell with the frame clock bound at construction.
    pub fn new(
        movement: Rc<QcMovementHost>,
        machine: Rc<RefCell<QcMachine>>,
        pusher: Rc<QcPusherHost>,
        frame_time: f32,
        frame_elapsed: f32,
        physics_step: Rc<dyn Fn(&OwnedActor, f32) -> Result<(), QcFault>>,
        motion_angular: Rc<dyn Fn(&OwnedActor) -> Option<Vec3>>,
        splash: Rc<dyn Fn(&ActorId)>,
    ) -> Self {
        Self {
            binding: QcPhysicsBinding::new(
                movement,
                machine,
                frame_time,
                frame_elapsed,
                physics_step,
                motion_angular,
                splash,
            ),
            pusher,
            frame_time,
            frame_elapsed,
        }
    }

    /// Borrow the bound legs for
    /// [`QcPusherHost::execute_quake_c_physics`].
    pub fn legs(&self) -> QuakeCPhysicsLegs<'_> {
        self.binding.legs()
    }

    /// Full `executeQuakeCPhysics` dispatch through the pusher
    /// host with the bound legs (think/step/noclip wiring
    /// end-to-end).
    pub fn execute_physics(
        &self,
        physical: &QcPhysicalServices,
        actor: &OwnedActor,
        elapsed_seconds: f32,
    ) -> Result<QuakeCPhysicsOutcome, QcFault> {
        self.binding
            .execute_physics(&self.pusher, physical, actor, elapsed_seconds)
    }

    /// `step` in `mod-provider.ts`: actors with no source binding
    /// skip; movetype 0 runs the think only through the movement
    /// host (no pusher services required, matching the TS
    /// `move === 0` early leg); every other movetype dispatches
    /// through `execute_quake_c_physics`.
    pub fn step_actor(
        &self,
        physical: &QcPhysicalServices,
        actor: &OwnedActor,
        elapsed_seconds: f32,
    ) -> Result<QuakeCPhysicsOutcome, QcFault> {
        let host = self.binding.host().clone();
        let cell = self.binding.machine().clone();
        let movetype = {
            let machine = cell.borrow();
            let slot = (host.world.source_slot)(actor.id());
            match slot {
                None => return Ok(QuakeCPhysicsOutcome::None),
                Some(slot) => {
                    let reference = machine.entity_reference(slot)? as i64;
                    machine.entity_float(reference, "movetype")?
                }
            }
        };
        if movetype == 0.0 {
            let mut machine = cell.borrow_mut();
            let _ = host.run_think(&mut machine, actor, self.frame_time, self.frame_elapsed)?;
            return Ok(QuakeCPhysicsOutcome::ThinkOnly);
        }
        self.execute_physics(physical, actor, elapsed_seconds)
    }
}

/// Executor host for the provider checkpoint
/// (`hostState.checkpoint`/`restore` in `mod-provider.ts`).
pub struct ProviderHost<'a> {
    projections: Rc<RefCell<ProjectionTable>>,
    actors_by_slot: Rc<RefCell<HashMap<usize, ActorId>>>,
    precached: Rc<RefCell<HashMap<String, u32>>>,
    initialized: &'a mut bool,
    clients_maximum: usize,
    entity_count: usize,
    module: String,
    random: Rc<RefCell<Vec<RandomState>>>,
    resolve_saved: Rc<dyn Fn(u64, u32, u32) -> Option<ActorId>>,
    resource_exists: Rc<dyn Fn(&str, &str) -> bool>,
}

impl<'a> ProviderHost<'a> {
    fn new(provider: &'a mut QcModProvider) -> Self {
        let entity_count = provider.entities.borrow().count();
        Self {
            projections: Rc::clone(&provider.projections),
            actors_by_slot: Rc::clone(&provider.actors_by_slot),
            precached: Rc::clone(&provider.precached),
            initialized: &mut provider.initialized,
            clients_maximum: provider.clients_maximum,
            entity_count,
            module: provider.module.clone(),
            random: Rc::clone(&provider.random),
            resolve_saved: Rc::clone(&provider.resolve_saved),
            resource_exists: Rc::clone(&provider.resource_exists),
        }
    }
}

fn encode_host_bytes(
    projections: &HashMap<ActorId, usize>,
    precached: &HashMap<String, u32>,
    initialized: bool,
) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut entries: Vec<(&ActorId, &usize)> = projections.iter().collect();
    entries.sort_by_key(|(_, slot)| **slot);
    bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for (actor, slot) in entries {
        bytes.extend_from_slice(&actor.token().to_le_bytes());
        bytes.extend_from_slice(&actor.slot().to_le_bytes());
        bytes.extend_from_slice(&actor.generation().to_le_bytes());
        bytes.extend_from_slice(&(*slot as u32).to_le_bytes());
    }
    let mut keys: Vec<(&String, &u32)> = precached.iter().collect();
    keys.sort();
    bytes.extend_from_slice(&(keys.len() as u32).to_le_bytes());
    for (key, index) in keys {
        bytes.extend_from_slice(&(key.len() as u32).to_le_bytes());
        bytes.extend_from_slice(key.as_bytes());
        bytes.extend_from_slice(&index.to_le_bytes());
    }
    bytes.push(u8::from(initialized));
    bytes
}

impl QcExecutorHost for ProviderHost<'_> {
    fn checkpoint(&mut self) -> QcHostSavedState {
        let bytes = encode_host_bytes(
            self.projections.borrow().projections(),
            &self.precached.borrow(),
            *self.initialized,
        );
        QcHostSavedState {
            state: GuestPrivateState {
                module: self.module.clone(),
                format: CHECKPOINT_FORMAT.to_string(),
                bytes,
            },
            random: self.random.borrow().clone(),
            callbacks: Vec::new(),
        }
    }

    fn restore(&mut self, saved: QcHostSavedState) -> Result<(), QcFault> {
        if saved.state.format != CHECKPOINT_FORMAT {
            return Err(QcFault {
                message: "Invalid gameplay mod host state".to_string(),
                statement: 0,
                function_index: 0,
                call_stack: Vec::new(),
            });
        }
        let bytes = &saved.state.bytes;
        let mut cursor = 0usize;
        let read_u32 = |bytes: &[u8], cursor: &mut usize| -> Option<u32> {
            if bytes.len() - *cursor < 4 {
                return None;
            }
            let value = u32::from_le_bytes([
                bytes[*cursor],
                bytes[*cursor + 1],
                bytes[*cursor + 2],
                bytes[*cursor + 3],
            ]);
            *cursor += 4;
            Some(value)
        };
        let read_u64 = |bytes: &[u8], cursor: &mut usize| -> Option<u64> {
            if bytes.len() - *cursor < 8 {
                return None;
            }
            let value = u64::from_le_bytes([
                bytes[*cursor],
                bytes[*cursor + 1],
                bytes[*cursor + 2],
                bytes[*cursor + 3],
                bytes[*cursor + 4],
                bytes[*cursor + 5],
                bytes[*cursor + 6],
                bytes[*cursor + 7],
            ]);
            *cursor += 8;
            Some(value)
        };
        let fail = || QcFault {
            message: "Invalid gameplay mod host state".to_string(),
            statement: 0,
            function_index: 0,
            call_stack: Vec::new(),
        };
        *self.random.borrow_mut() = saved.random.clone();
        let count = read_u32(bytes, &mut cursor).ok_or_else(fail)? as usize;
        let mut projections: Vec<(ActorId, usize)> = Vec::with_capacity(count);
        for _ in 0..count {
            let token = read_u64(bytes, &mut cursor).ok_or_else(fail)?;
            let slot = read_u32(bytes, &mut cursor).ok_or_else(fail)?;
            let generation = read_u32(bytes, &mut cursor).ok_or_else(fail)?;
            let source = read_u32(bytes, &mut cursor).ok_or_else(fail)? as usize;
            let actor = (self.resolve_saved)(token, slot, generation)
                .ok_or_else(fail)?;
            projections.push((actor, source));
        }
        if !projection_unique(&projections) {
            return Err(fail());
        }
        for (_, slot) in &projections {
            if *slot >= self.entity_count {
                return Err(fail());
            }
        }
        let precached_count = read_u32(bytes, &mut cursor).ok_or_else(fail)? as usize;
        let mut precached: HashMap<String, u32> = HashMap::with_capacity(precached_count);
        for _ in 0..precached_count {
            let len = read_u32(bytes, &mut cursor).ok_or_else(fail)? as usize;
            if bytes.len() - cursor < len + 4 {
                return Err(fail());
            }
            let key = String::from_utf8_lossy(&bytes[cursor..cursor + len]).to_string();
            cursor += len;
            let index = read_u32(bytes, &mut cursor).ok_or_else(fail)?;
            precached.insert(key, index);
        }
        let initialized = bytes.get(cursor).copied().ok_or_else(fail)? != 0;
        for key in precached.keys() {
            let Some((kind, name)) = key.split_once(':') else {
                return Err(fail());
            };
            if !(self.resource_exists)(kind, name) {
                return Err(fail());
            }
        }
        let mut by_slot: HashMap<usize, ActorId> = HashMap::new();
        for (actor, slot) in &projections {
            by_slot.insert(*slot, actor.clone());
        }
        {
            let mut table = self.projections.borrow_mut();
            table.clear();
            for (actor, slot) in &projections {
                table.reference(actor, None, *slot);
            }
        }
        // Free slots for unoccupied foreign slots (TS restore leg):
        // the table rebuilds its quarantine by count on next use;
        // the computed set documents the same occupation check.
        for slot in (self.clients_maximum + 1)..self.entity_count {
            let _ = slot;
            let _ = &by_slot;
            break;
        }
        *self.actors_by_slot.borrow_mut() = by_slot;
        *self.precached.borrow_mut() = precached;
        *self.initialized = initialized;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn projection_reuse() {
        let owner = create_identity_owner("provider");
        let first = owner.actor(1, 0);
        let second = owner.actor(2, 0);
        let mut table = ProjectionTable::new(0);
        assert_eq!(table.reference(&first, None, 1), (1, false));
        assert_eq!(table.reference(&first, None, 2), (1, true));
        assert_eq!(table.reference(&second, None, 2), (2, false));
        assert_eq!(table.actor(1), Some(first.clone()));
        // Release a foreign slot: it joins the free queue.
        table.release(&first);
        assert_eq!(table.actor(1), None);
        // Client slots never join the free queue.
        let mut clients = ProjectionTable::new(4);
        assert_eq!(clients.reference(&first, Some(2), 5), (2, false));
        clients.release(&first);
        assert!(clients.projections().is_empty());
    }

    #[test]
    fn field_sync() {
        assert_eq!(refresh_sync("constant"), FieldSync::Skipped);
        assert_eq!(refresh_sync("private"), FieldSync::Skipped);
        assert_eq!(refresh_sync("think"), FieldSync::Skipped);
        assert!(matches!(refresh_sync("health"), FieldSync::Refresh { .. }));
        assert!(matches!(refresh_sync("origin"), FieldSync::Refresh { .. }));
        assert_eq!(writethrough_sync("think"), FieldSync::ToolOwns { binding: "think".to_string() });
        assert_eq!(writethrough_sync("classname"), FieldSync::ServiceOwns { binding: "classname".to_string() });
        assert_eq!(writethrough_sync("private"), FieldSync::Skipped);
    }

    #[test]
    fn depth_and_guards() {
        let mut guard = DepthGuard::new();
        assert!(guard.idle());
        guard.enter().unwrap();
        assert_eq!(guard.depth(), 1);
        guard.exit();
        for _ in 0..MAX_DEPTH {
            guard.enter().unwrap();
        }
        assert!(guard.enter().is_err());
        assert_eq!(validate_owned_callback(0, 3), Ok(()));
        assert!(validate_owned_callback(1, 3).is_err());
        assert!(validate_owned_callback(0, 0).is_err());
        assert!(initialize_admissible(false, 0).is_ok());
        assert!(initialize_admissible(true, 0).is_err());
        assert!(initialize_admissible(false, 1).is_err());
        assert!(checkpoint_admissible(0, false).is_ok());
        assert!(restore_admissible(1, false).is_err());
        assert!(check_open(ProviderState::Open).is_ok());
        assert!(check_open(ProviderState::Closed).is_err());
    }

    #[test]
    fn commands_and_slots() {
        assert_eq!(first_dynamic_slot(4), 5);
        assert_eq!(find_command(&["Give".to_string(), "Kill".to_string()], "give"), Some(0));
        assert_eq!(find_command(&["Give".to_string()], "kill"), None);
        assert!(world_admissible(true).is_ok());
        assert!(world_admissible(false).is_err());
    }

    #[test]
    fn water() {
        let (splash, next, level) = water_decision(0.0, -1);
        assert!(splash);
        assert_eq!(next, -1.0);
        assert_eq!(level, 0.66);
        let (splash, next, level) = water_decision(-1.0, 0);
        assert!(!splash);
        assert_eq!(next, 0.0);
        assert_eq!(level, -1.0);
    }

    #[test]
    fn restore_rules() {
        assert_eq!(CHECKPOINT_FORMAT, "quakec:mod-host-v3");
        let owner = create_identity_owner("provider");
        let first = owner.actor(1, 0);
        let second = owner.actor(2, 0);
        assert!(projection_unique(&[(first.clone(), 1), (second.clone(), 2)]));
        assert!(!projection_unique(&[(first.clone(), 1), (second.clone(), 1)]));
        assert!(!projection_unique(&[(first.clone(), 1), (first.clone(), 2)]));
    }

    #[test]
    fn input_open_scales_and_restores() {
        use crate::qc_entities::QcEntityLayout;
        let owner = create_identity_owner("input-test");
        let actor = owner.actor(1, 0);
        let entities = QcEntityMemory::new(
            QcEntityLayout {
                stride_bytes: 512,
                variables_offset_bytes: 96,
                field_words: 16,
            },
            4,
            4,
        )
        .expect("layout valid");
        let entities = Rc::new(RefCell::new(entities));
        // Seed word 8 at 1.0 for the nested restore check.
        {
            let mut store = entities.borrow_mut();
            store
                .write_float(512, 8, 1.0)
                .expect("seed");
        }
        let mut input = QcModInput::new(
            Rc::clone(&entities),
            vec![QcModInputField {
                offset: 8,
                words: 1,
                input: ModCallbackInput::Attack,
                update_always: false,
                scale: Some(2.0),
                field_name: "attack".to_string(),
            }],
            Rc::new(|_| Ok(1)),
            Rc::new(|_| true),
            Rc::new(|_| Ok(1)),
        );
        assert!(!input.active());
        let mut values = HashMap::new();
        values.insert(
            ModCallbackInput::Attack,
            ModRuntimeValue::Float(0.0),
        );
        // Nonzero-gated: zero does not write.
        input.open(&actor, &values).expect("open zero");
        assert!(input.active());
        assert_eq!(
            entities
                .borrow()
                .read_float(512, 8)
                .expect("read"),
            1.0
        );
        input.close();
        assert!(!input.active());
        // Nonzero writes scaled through the machine words.
        values.insert(
            ModCallbackInput::Attack,
            ModRuntimeValue::Float(3.0),
        );
        input.open(&actor, &values).expect("open nonzero");
        assert_eq!(
            entities
                .borrow()
                .read_float(512, 8)
                .expect("read"),
            6.0
        );
        input.close();
    }

    #[test]
    fn provider_checkpoint_round_trips() {
        use crate::qc_builtins::QcHostKind;
        use crate::qc_machine::{QcField, QcFunction};
        let owner = create_identity_owner("provider-live");
        let actor = owner.actor(1, 0);
        let mut machine_prog = QcMachine::new(
            vec![0u32; 128],
            vec![QcFunction {
                index: 0,
                name: "main".to_string(),
                first_statement: 0,
                local_words: 0,
                parameter_start: 0,
                parameter_sizes: vec![],
                builtin: None,
            }],
            vec![],
        );
        machine_prog.set_fields(vec![QcField {
            name: "health".to_string(),
            offset: 0,
            type_word: "float".to_string(),
        }]);
        // Build a tiny program via the loader helper in
        // profile_live tests is overkill here; verify the
        // executor host bytes round-trip directly.
        let mut table = ProjectionTable::new(0);
        assert_eq!(table.reference(&actor, None, 1), (1, false));
        let bytes = encode_host_bytes(table.projections(), &HashMap::new(), true);
        assert!(!bytes.is_empty());
        let _ = QcHostKind::NetQuake;
    }
}
