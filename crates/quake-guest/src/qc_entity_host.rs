// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC actor bindings + source slot storage (`entity-host.ts`).
//!
//! `createQcSourceSlotStorage` backs `SourceActorSlots` with QC edict
//! rows: free/free-time words live in the row's source prefix, and the
//! variables region carries the field words. `createQcActorBindings`
//! supplies the `spawn`/`remove` host builtins over actor authority and
//! shares the registry's actor ownership with the QC slot offsets.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::time::SourceTime;
use quake_world::source_slots::{SourceActorSlots, SourceSlotState, SourceSlotStorage};

use crate::qc_entities::QcEntityMemory;
use crate::qc_machine::{QcFault, QcMachine};

type HostResult<T> = std::result::Result<T, String>;

/// A host-supplied builtin handler (`QcBuiltin` in TS: `(vm) => undefined`).
/// Edict metadata offsets (`QcEdictMetadataLayout`): the `free` word and
/// the free-time stamp live in the row's source prefix.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QcEdictMetadataLayout {
    pub free_offset_bytes: u64,
    pub free_time_offset_bytes: u64,
}

/// Zeroed int fields on `clearFreed` (`cleared` in TS): model,
/// takedamage, modelindex, colormap, skin, frame, solid.
const CLEARED_INT_FIELDS: [&str; 7] = [
    "model",
    "takedamage",
    "modelindex",
    "colormap",
    "skin",
    "frame",
    "solid",
];

/// Source-slot storage over QC edict rows (`createQcSourceSlotStorage`).
pub struct QcSourceSlotStorage {
    entities: Rc<RefCell<QcEntityMemory>>,
    free_offset_bytes: usize,
    free_time_offset_bytes: usize,
    cleared_ints: Vec<usize>,
    origin: usize,
    angles: usize,
    nextthink: usize,
}

impl QcSourceSlotStorage {
    /// `createQcSourceSlotStorage(machine, metadata)`: validates the
    /// metadata prefix and resolves the cleared/origin/angles/nextthink
    /// field offsets.
    pub fn new(machine: &QcMachine, metadata: QcEdictMetadataLayout) -> HostResult<Self> {
        let entities = machine
            .entities_handle()
            .ok_or_else(|| "missing entity store".to_string())?;
        let variables_offset_bytes = entities.borrow().layout().variables_offset_bytes as u64;
        for offset in [metadata.free_offset_bytes, metadata.free_time_offset_bytes] {
            if offset % 4 != 0 || offset + 4 > variables_offset_bytes {
                return Err("QC edict metadata must reside in the source prefix".to_string());
            }
        }
        fn field(machine: &QcMachine, name: &str) -> HostResult<usize> {
            machine.field_offset(name).map_err(|fault| fault.message)
        }
        let mut cleared_ints = Vec::with_capacity(CLEARED_INT_FIELDS.len());
        for name in CLEARED_INT_FIELDS {
            cleared_ints.push(field(machine, name)?);
        }
        Ok(Self {
            entities,
            free_offset_bytes: metadata.free_offset_bytes as usize,
            free_time_offset_bytes: metadata.free_time_offset_bytes as usize,
            cleared_ints,
            origin: field(machine, "origin")?,
            angles: field(machine, "angles")?,
            nextthink: field(machine, "nextthink")?,
        })
    }

    /// Byte position of a metadata word in a row (`DataView` in TS).
    fn metadata(&self, slot: usize, offset_bytes: usize) -> usize {
        slot * self.entities.borrow().layout().stride_bytes as usize + offset_bytes
    }

    fn read_word(&self, slot: usize, offset_bytes: usize) -> u32 {
        let entities = self.entities.borrow();
        let at = slot * entities.layout().stride_bytes as usize + offset_bytes;
        let bytes = entities.bytes();
        u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
    }

    fn write_word(&mut self, slot: usize, offset_bytes: usize, bits: u32) {
        let at = self.metadata(slot, offset_bytes);
        let mut entities = self.entities.borrow_mut();
        entities.bytes_mut()[at..at + 4].copy_from_slice(&bits.to_le_bytes());
    }
}

impl SourceSlotStorage for QcSourceSlotStorage {
    fn count(&self) -> usize {
        self.entities.borrow().count()
    }

    fn set_count(&mut self, count: usize) -> HostResult<()> {
        self.entities.borrow_mut().set_count(count)
    }

    fn read(&self, slot: usize) -> SourceSlotState {
        let free = self.read_word(slot, self.free_offset_bytes) != 0;
        let freed = f32::from_bits(self.read_word(slot, self.free_time_offset_bytes));
        SourceSlotState {
            free,
            freed_at: SourceTime::Seconds(freed as f64),
        }
    }

    fn initialize(&mut self, slot: usize, _actor: &quake_contracts::OwnedActor) {
        let mut entities = self.entities.borrow_mut();
        entities
            .at(slot)
            .expect("allocate validates the slot high-water mark")
            .bytes_mut()
            .fill(0);
        let at = slot * entities.layout().stride_bytes as usize + self.free_offset_bytes;
        entities.bytes_mut()[at..at + 4].copy_from_slice(&0i32.to_le_bytes());
    }

    fn clear_freed(&mut self, slot: usize, now: SourceTime) -> HostResult<()> {
        let now_seconds = match now {
            SourceTime::Seconds(value) => value,
            SourceTime::Milliseconds(_) => {
                return Err("QC source free time must use seconds".to_string())
            }
        };
        self.write_word(slot, self.free_offset_bytes, 1);
        {
            let mut entities = self.entities.borrow_mut();
            let mut fields = entities
                .at(slot)
                .expect("free validates the slot high-water mark");
            for field in &self.cleared_ints {
                fields.set_int(*field, 0)?;
            }
            fields.set_vector(self.origin, [0.0, 0.0, 0.0])?;
            fields.set_vector(self.angles, [0.0, 0.0, 0.0])?;
            fields.set_float(self.nextthink, -1.0)?;
        }
        self.write_word(
            slot,
            self.free_time_offset_bytes,
            (now_seconds as f32).to_bits(),
        );
        Ok(())
    }

    fn can_free(&self, _slot: usize) -> bool {
        true
    }
}

/// Actor bindings (`createQcActorBindings`): `spawn`/`remove` host
/// builtins and the `isFreeEntity` hook over shared slot authority.
pub struct QcActorBindings {
    slots: Rc<RefCell<SourceActorSlots<QcSourceSlotStorage>>>,
    entities: Rc<RefCell<QcEntityMemory>>,
}

impl QcActorBindings {
    /// `createQcActorBindings`: slot capacity must agree with QC storage.
    pub fn new(
        entities: Rc<RefCell<QcEntityMemory>>,
        slots: Rc<RefCell<SourceActorSlots<QcSourceSlotStorage>>>,
    ) -> HostResult<Self> {
        if slots.borrow().options().capacity as usize != entities.borrow().capacity() {
            return Err("actor slot capacity disagrees with QC storage".to_string());
        }
        Ok(Self { slots, entities })
    }

    fn check_machine(&self, machine: &QcMachine) -> Result<(), QcFault> {
        let same = machine
            .entities_handle()
            .is_some_and(|handle| Rc::ptr_eq(&handle, &self.entities));
        if same {
            Ok(())
        } else {
            Err(machine.fail("actor builtin belongs to another machine"))
        }
    }

    /// `spawn`: allocate a QC dynamic slot, return its entity reference.
    pub fn spawn(&self, machine: &mut QcMachine) -> Result<(), QcFault> {
        self.check_machine(machine)?;
        let actor = self
            .slots
            .borrow_mut()
            .allocate("quakec:dynamic")
            .map_err(|error| machine.fail(&error))?;
        let source = {
            let slots = self.slots.borrow();
            slots
                .actors()
                .source_of(actor.id())
                .filter(|(provider, _)| *provider == slots.options().provider)
        };
        let Some((_, slot)) = source else {
            return Err(machine.fail("allocated actor has no QC source slot"));
        };
        let reference = self
            .entities
            .borrow()
            .reference(slot as usize)
            .map_err(|error| machine.fail(&error))?;
        machine.return_int(reference as i32);
        Ok(())
    }

    /// `remove`: free the slot's actor, or mark an unowned row freed.
    pub fn remove(&self, machine: &mut QcMachine) -> Result<(), QcFault> {
        self.check_machine(machine)?;
        let slot = machine.entity_slot(machine.arg_int(0)? as i64)?;
        let actor = self.slots.borrow().at(slot as u32);
        if let Some(actor) = actor {
            self.slots
                .borrow_mut()
                .free(&actor)
                .map_err(|error| machine.fail(&error))?;
        } else {
            let now = {
                let mut slots = self.slots.borrow_mut();
                (slots.options_mut().now)()
            };
            self.slots
                .borrow_mut()
                .options_mut()
                .storage
                .clear_freed(slot, now)
                .map_err(|error| machine.fail(&error))?;
        }
        Ok(())
    }

    /// `isFreeEntity`: the storage free word.
    pub fn is_free_entity(&self, slot: usize) -> bool {
        self.slots.borrow().options().storage.read(slot).free
    }

    /// Host handler map (`services.host`), keyed by builtin name.
    pub fn handlers(
        self: &Rc<Self>,
    ) -> HashMap<String, Rc<dyn Fn(&mut QcMachine) -> Result<(), QcFault>>> {
        let spawn = Rc::clone(&self);
        let remove = Rc::clone(&self);
        let spawn_handler: Rc<dyn Fn(&mut QcMachine) -> Result<(), QcFault>> =
            Rc::new(move |machine: &mut QcMachine| spawn.spawn(machine));
        let remove_handler: Rc<dyn Fn(&mut QcMachine) -> Result<(), QcFault>> =
            Rc::new(move |machine: &mut QcMachine| remove.remove(machine));
        HashMap::from([
            ("spawn".to_string(), spawn_handler),
            ("remove".to_string(), remove_handler),
        ])
    }

    /// `isFreeEntity` hook (`EntityHooks.free_entity` shape).
    pub fn free_entity(self: &Rc<Self>) -> Box<dyn Fn(usize) -> bool> {
        let bindings = Rc::clone(self);
        Box::new(move |slot: usize| bindings.is_free_entity(slot))
    }
}

#[cfg(test)]
mod host_tests {
    use super::*;
    use crate::qc_builtins::{create_builtins, EntityHooks, QcHostKind};
    use crate::qc_machine::{QcBuiltinFn, QcField, QcFunction};
    use quake_contracts::time::SourceTime;
    use quake_world::source_slots::{
        quake_edict_lifetime, LifetimeExhaustion, SourceActorSlotsOptions,
    };
    use quake_world::SessionActorRegistry;

    include!("qc_entity_host_goldens.rs");

    const STRIDE: usize = 1024;
    const VAROFF: u64 = 96;
    const FIELDWORDS: u64 = 32;
    const LAST: usize = (FIELDWORDS - 1) as usize;

    fn fields() -> Vec<QcField> {
        [
            ("model", 0, "float"),
            ("takedamage", 1, "float"),
            ("modelindex", 2, "float"),
            ("origin", 3, "vector"),
            ("angles", 6, "vector"),
            ("nextthink", 9, "float"),
            ("colormap", 10, "float"),
            ("skin", 11, "float"),
            ("frame", 12, "float"),
            ("solid", 13, "float"),
        ]
        .iter()
        .map(|(name, offset, type_word)| QcField {
            name: name.to_string(),
            offset: *offset,
            type_word: type_word.to_string(),
        })
        .collect()
    }

    fn dummy() -> QcFunction {
        QcFunction {
            index: 0,
            name: "builtins0".to_string(),
            first_statement: 0,
            local_words: 0,
            parameter_start: 0,
            parameter_sizes: vec![],
            builtin: None,
        }
    }

    fn spawn_fn() -> QcFunction {
        QcFunction {
            index: 1,
            name: "spawn".to_string(),
            first_statement: 0,
            local_words: 0,
            parameter_start: 0,
            parameter_sizes: vec![],
            builtin: Some(QcBuiltinFn::Numbered(14)),
        }
    }

    fn remove_fn() -> QcFunction {
        QcFunction {
            index: 2,
            name: "remove".to_string(),
            first_statement: 0,
            local_words: 0,
            parameter_start: 0,
            parameter_sizes: vec![],
            builtin: Some(QcBuiltinFn::Numbered(15)),
        }
    }

    fn render_f32(value: f32) -> String {
        if value == value.trunc() && value.abs() < 9.0e15 {
            format!("{}", value as i64)
        } else {
            format!("{value}")
        }
    }

    fn render_f64(value: f64) -> String {
        if value == value.trunc() && value.abs() < 9.0e15 {
            format!("{}", value as i64)
        } else {
            format!("{value}")
        }
    }

    #[derive(Default, Clone, Copy)]
    struct Clock {
        ms: bool,
        value: f64,
    }

    struct Setup {
        machine: QcMachine,
        entities: Rc<RefCell<QcEntityMemory>>,
        slots: Rc<RefCell<SourceActorSlots<QcSourceSlotStorage>>>,
        clock: Rc<RefCell<Clock>>,
        exhausted: Rc<RefCell<Vec<u32>>>,
        unlinked: Rc<RefCell<Vec<String>>>,
        bindings: Rc<QcActorBindings>,
    }

    struct SetupOptions {
        capacity: usize,
        first: u32,
        exhaustion: LifetimeExhaustion,
        free_offset: u64,
        free_time_offset: u64,
        fields: Vec<QcField>,
    }

    impl Default for SetupOptions {
        fn default() -> Self {
            Self {
                capacity: 8,
                first: 1,
                exhaustion: LifetimeExhaustion::Fatal,
                free_offset: 0,
                free_time_offset: 92,
                fields: fields(),
            }
        }
    }

    fn setup(options: SetupOptions) -> HostResult<Setup> {
        let entities_value = QcEntityMemory::new(
            crate::qc_entities::QcEntityLayout {
                stride_bytes: STRIDE as u64,
                variables_offset_bytes: VAROFF,
                field_words: FIELDWORDS,
            },
            options.capacity,
            1,
        )
        .expect("layout valid");
        let mut machine = QcMachine::new(
            vec![0u32; 128],
            vec![dummy(), spawn_fn(), remove_fn()],
            vec![],
        );
        machine.set_fields(options.fields.clone());
        machine.set_entities(entities_value);
        let entities = machine.entities_handle().expect("entities installed");
        let storage = QcSourceSlotStorage::new(
            &machine,
            QcEdictMetadataLayout {
                free_offset_bytes: options.free_offset,
                free_time_offset_bytes: options.free_time_offset,
            },
        )?;
        let clock = Rc::new(RefCell::new(Clock {
            ms: false,
            value: 3.0,
        }));
        let exhausted = Rc::new(RefCell::new(Vec::new()));
        let unlinked = Rc::new(RefCell::new(Vec::new()));
        let clock_cell = clock.clone();
        let exhausted_cell = exhausted.clone();
        let unlinked_cell = unlinked.clone();
        let slots = SourceActorSlots::new(
            SessionActorRegistry::new(options.capacity),
            SourceActorSlotsOptions {
                provider: "test:qc".to_string(),
                capacity: options.capacity as u32,
                lifetime: quake_edict_lifetime(options.first, options.exhaustion),
                storage,
                now: Box::new(move || {
                    let clock = clock_cell.borrow();
                    if clock.ms {
                        SourceTime::Milliseconds(clock.value)
                    } else {
                        SourceTime::Seconds(clock.value)
                    }
                }),
                unlink: Box::new(move |actor| {
                    unlinked_cell.borrow_mut().push(format!(
                        "{}:{}",
                        actor.id().slot(),
                        actor.id().generation()
                    ));
                }),
                exhausted: Box::new(move |slot| {
                    exhausted_cell.borrow_mut().push(slot);
                }),
            },
        )?;
        let slots = Rc::new(RefCell::new(slots));
        slots
            .borrow_mut()
            .bind_existing(0, "quakec:worldspawn")
            .expect("worldspawn binds");
        let bindings = Rc::new(QcActorBindings::new(
            Rc::clone(&entities),
            Rc::clone(&slots),
        )?);
        machine.set_builtins(create_builtins(
            None,
            std::collections::HashSet::new(),
            QcHostKind::Rerelease,
            Some(EntityHooks {
                free_entity: bindings.free_entity(),
                prepare_entities: None,
            }),
            &std::collections::HashSet::new(),
            bindings.handlers(),
        ));
        Ok(Setup {
            machine,
            entities,
            slots,
            clock,
            exhausted,
            unlinked,
            bindings,
        })
    }

    fn free_word(setup: &Setup, slot: usize) -> i32 {
        let entities = setup.entities.borrow();
        let at = slot * STRIDE;
        i32::from_le_bytes([
            entities.bytes()[at],
            entities.bytes()[at + 1],
            entities.bytes()[at + 2],
            entities.bytes()[at + 3],
        ])
    }

    fn last_word(setup: &Setup, slot: usize) -> i32 {
        setup
            .entities
            .borrow_mut()
            .at(slot)
            .expect("slot valid")
            .int(LAST)
            .expect("word valid")
    }

    fn run<R>(result: Result<R, String>) -> Option<String> {
        match result {
            Ok(_) => None,
            Err(message) => Some(message),
        }
    }

    fn run_fault(result: Result<(), QcFault>) -> Option<String> {
        match result {
            Ok(()) => None,
            Err(fault) => Some(fault.message),
        }
    }

    fn run_case(name: &str) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        let mut rec = |key: &str, value: String| obs.push((key.to_string(), value));
        match name {
            "key-lifecycle" => {
                let mut s = setup(SetupOptions::default()).expect("setup");
                s.machine.execute(1, 0).expect("spawn");
                let reference = s.machine.get_int(1) as i64;
                let original = s.slots.borrow().at(1).expect("spawned");
                rec("ref1", reference.to_string());
                rec("slot1", (reference / STRIDE as i64).to_string());
                rec("origSlot", original.id().slot().to_string());
                rec("origGen", original.id().generation().to_string());
                s.entities
                    .borrow_mut()
                    .at(1)
                    .expect("slot")
                    .set_int(LAST, 123456)
                    .expect("word");
                s.machine.set_int(4u32 as usize, reference as i32);
                s.machine.execute(2, 1).expect("remove");
                rec(
                    "liveAfterRemove",
                    s.slots.borrow().actors().is_live(original.id()).to_string(),
                );
                rec("lastRetained", last_word(&s, 1).to_string());
                s.clock.borrow_mut().value = 3.1;
                s.machine.execute(1, 0).expect("spawn");
                rec(
                    "slot2",
                    (s.machine.get_int(1) as i64 / STRIDE as i64).to_string(),
                );
                s.clock.borrow_mut().value = 3.6;
                s.machine.execute(1, 0).expect("spawn");
                rec("refAgain", (s.machine.get_int(1) as i64).to_string());
                rec("lastZeroed", last_word(&s, 1).to_string());
                let again = s.slots.borrow().at(1).expect("respawned");
                rec(
                    "origLive",
                    s.slots.borrow().actors().is_live(original.id()).to_string(),
                );
                rec("againSlot", again.id().slot().to_string());
                rec("idChanged", (again.id() != original.id()).to_string());
                rec("count", s.entities.borrow().count().to_string());
            }
            "cooldown-boundary-0.5" => {
                let mut s = setup(SetupOptions::default()).expect("setup");
                s.machine.execute(1, 0).expect("spawn");
                s.machine.set_int(4u32 as usize, s.machine.get_int(1));
                s.machine.execute(2, 1).expect("remove");
                s.clock.borrow_mut().value = 3.5;
                s.machine.execute(1, 0).expect("spawn");
                rec(
                    "slot",
                    (s.machine.get_int(1) as i64 / STRIDE as i64).to_string(),
                );
                rec("count", s.entities.borrow().count().to_string());
            }
            "cooldown-reuse" => {
                let mut s = setup(SetupOptions::default()).expect("setup");
                s.machine.execute(1, 0).expect("spawn");
                let reference = s.machine.get_int(1);
                s.machine.set_int(4u32 as usize, reference);
                s.machine.execute(2, 1).expect("remove");
                s.clock.borrow_mut().value = 3.6;
                s.machine.execute(1, 0).expect("spawn");
                rec(
                    "slot",
                    (s.machine.get_int(1) as i64 / STRIDE as i64).to_string(),
                );
                rec("sameRef", (s.machine.get_int(1) == reference).to_string());
                rec("count", s.entities.borrow().count().to_string());
            }
            "freed-before-2" => {
                let mut s = setup(SetupOptions::default()).expect("setup");
                s.clock.borrow_mut().value = 1.0;
                s.machine.execute(1, 0).expect("spawn");
                s.machine.set_int(4u32 as usize, s.machine.get_int(1));
                s.machine.execute(2, 1).expect("remove");
                s.clock.borrow_mut().value = 99.0;
                s.machine.execute(1, 0).expect("spawn");
                rec(
                    "slot",
                    (s.machine.get_int(1) as i64 / STRIDE as i64).to_string(),
                );
            }
            "fatal-exhaustion" => {
                let mut s = setup(SetupOptions {
                    capacity: 2,
                    ..Default::default()
                })
                .expect("setup");
                s.machine.execute(1, 0).expect("spawn");
                rec(
                    "slot1",
                    (s.machine.get_int(1) as i64 / STRIDE as i64).to_string(),
                );
                rec(
                    "error",
                    run_fault(s.machine.execute(1, 0))
                        .map(|m| m)
                        .unwrap_or_else(|| "null".to_string()),
                );
                rec(
                    "exhausted",
                    format!(
                        "[{}]",
                        s.exhausted
                            .borrow()
                            .iter()
                            .map(|v| v.to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                );
            }
            "qw-last-slot" => {
                let mut s = setup(SetupOptions {
                    capacity: 3,
                    exhaustion: LifetimeExhaustion::QwLastSlot,
                    ..Default::default()
                })
                .expect("setup");
                s.machine.execute(1, 0).expect("spawn");
                s.machine.execute(1, 0).expect("spawn");
                let occupant = s.slots.borrow().at(2).expect("occupant");
                let outcome = s.machine.execute(1, 0);
                rec("ok", outcome.is_ok().to_string());
                rec(
                    "error",
                    match outcome {
                        Ok(()) => "null".to_string(),
                        Err(f) => f.message,
                    },
                );
                rec(
                    "exhausted",
                    format!(
                        "[{}]",
                        s.exhausted
                            .borrow()
                            .iter()
                            .map(|v| v.to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                );
                rec("unlinked", format!("[{}]", s.unlinked.borrow().join(", ")));
                rec(
                    "occupantLive",
                    s.slots.borrow().actors().is_live(occupant.id()).to_string(),
                );
                let again = s.slots.borrow().at(2).expect("replacement");
                rec("againSlot", again.id().slot().to_string());
                rec("idChanged", (again.id() != occupant.id()).to_string());
                rec("count", s.entities.borrow().count().to_string());
            }
            "initialize-zeroes" => {
                let mut s = setup(SetupOptions::default()).expect("setup");
                s.entities.borrow_mut().set_count(2).expect("count");
                s.entities.borrow_mut().bytes_mut()[1024..2048].fill(0xAB);
                rec("freeBefore", (free_word(&s, 1) != 0).to_string());
                let actor = s
                    .slots
                    .borrow_mut()
                    .allocate("quakec:dynamic")
                    .expect("allocate");
                let source_slot = s
                    .slots
                    .borrow()
                    .actors()
                    .source_of(actor.id())
                    .expect("source")
                    .1;
                rec("sourceSlot", source_slot.to_string());
                rec("freeAfter", free_word(&s, 1).to_string());
                rec("lastAfter", last_word(&s, 1).to_string());
                rec("count", s.entities.borrow().count().to_string());
            }
            "clearfreed-fields" => {
                let mut s = setup(SetupOptions::default()).expect("setup");
                s.entities.borrow_mut().set_count(2).expect("count");
                {
                    let mut store = s.entities.borrow_mut();
                    let mut fields = store.at(1).expect("slot");
                    for word in [0, 1, 2, 10, 11, 12, 13] {
                        fields.set_int(word, 7).expect("word");
                    }
                    fields.set_vector(3, [1.0, 2.0, 3.0]).expect("origin");
                    fields.set_vector(6, [4.0, 5.0, 6.0]).expect("angles");
                    fields.set_float(9, 12.0).expect("nextthink");
                    fields.set_int(LAST, 999).expect("last");
                }
                s.machine.set_int(4u32 as usize, STRIDE as i32);
                s.machine.execute(2, 1).expect("remove");
                let mut store = s.entities.borrow_mut();
                let fields = store.at(1).expect("slot");
                rec(
                    "cleared",
                    [0, 1, 2, 10, 11, 12, 13]
                        .iter()
                        .all(|w| fields.int(*w).expect("word") == 0)
                        .to_string(),
                );
                let origin = fields.vector(3).expect("origin");
                let angles = fields.vector(6).expect("angles");
                rec(
                    "origin",
                    format!(
                        "{{\"x\":{}, \"y\":{}, \"z\":{}}}",
                        render_f32(origin[0]),
                        render_f32(origin[1]),
                        render_f32(origin[2])
                    ),
                );
                rec(
                    "angles",
                    format!(
                        "{{\"x\":{}, \"y\":{}, \"z\":{}}}",
                        render_f32(angles[0]),
                        render_f32(angles[1]),
                        render_f32(angles[2])
                    ),
                );
                rec("nextthink", render_f32(fields.float(9).expect("nextthink")));
                drop(fields);
                drop(store);
                rec("freeWord", free_word(&s, 1).to_string());
                rec("lastRetained", last_word(&s, 1).to_string());
                rec("count", s.entities.borrow().count().to_string());
            }
            "remove-with-actor" => {
                let mut s = setup(SetupOptions::default()).expect("setup");
                s.machine.execute(1, 0).expect("spawn");
                let reference = s.machine.get_int(1);
                let actor = s.slots.borrow().at(1).expect("spawned");
                {
                    let mut store = s.entities.borrow_mut();
                    let mut fields = store.at(1).expect("slot");
                    fields.set_int(0, 17).expect("model");
                    fields.set_float(9, 12.0).expect("nextthink");
                    fields.set_int(LAST, 55).expect("last");
                }
                s.machine.set_int(4u32 as usize, reference);
                s.machine.execute(2, 1).expect("remove");
                rec(
                    "live",
                    s.slots.borrow().actors().is_live(actor.id()).to_string(),
                );
                let mut store = s.entities.borrow_mut();
                let fields = store.at(1).expect("slot");
                rec("model", fields.int(0).expect("model").to_string());
                rec("nextthink", render_f32(fields.float(9).expect("nextthink")));
                drop(fields);
                drop(store);
                rec("freeWord", free_word(&s, 1).to_string());
                rec("lastRetained", last_word(&s, 1).to_string());
            }
            "error-metadata-odd" => {
                let outcome = setup(SetupOptions {
                    free_offset: 2,
                    ..Default::default()
                });
                rec(
                    "error",
                    match outcome {
                        Ok(_) => "null".to_string(),
                        Err(e) => e,
                    },
                );
            }
            "error-metadata-overrun" => {
                let outcome = setup(SetupOptions {
                    free_time_offset: 94,
                    ..Default::default()
                });
                rec(
                    "error",
                    match outcome {
                        Ok(_) => "null".to_string(),
                        Err(e) => e,
                    },
                );
            }
            "error-invalid-range" => {
                let outcome = setup(SetupOptions {
                    capacity: 1,
                    first: 1,
                    ..Default::default()
                });
                rec(
                    "error",
                    match outcome {
                        Ok(_) => "null".to_string(),
                        Err(e) => e,
                    },
                );
            }
            "error-outside-opened" => {
                let s = setup(SetupOptions::default()).expect("setup");
                let outcome = s.slots.borrow_mut().bind_existing(9, "quakec:worldspawn");
                rec("error", run(outcome).unwrap_or_else(|| "null".to_string()));
            }
            "error-high-water" => {
                struct HighWater;
                impl SourceSlotStorage for HighWater {
                    fn count(&self) -> usize {
                        99
                    }
                    fn set_count(&mut self, _count: usize) -> HostResult<()> {
                        Ok(())
                    }
                    fn read(&self, _slot: usize) -> SourceSlotState {
                        SourceSlotState {
                            free: true,
                            freed_at: SourceTime::Seconds(0.0),
                        }
                    }
                    fn initialize(&mut self, _slot: usize, _actor: &quake_contracts::OwnedActor) {}
                    fn clear_freed(&mut self, _slot: usize, _now: SourceTime) -> HostResult<()> {
                        Ok(())
                    }
                    fn can_free(&self, _slot: usize) -> bool {
                        true
                    }
                }
                let outcome = SourceActorSlots::new(
                    SessionActorRegistry::new(8),
                    SourceActorSlotsOptions {
                        provider: "test:qc".to_string(),
                        capacity: 8,
                        lifetime: quake_edict_lifetime(1, LifetimeExhaustion::Fatal),
                        storage: HighWater,
                        now: Box::new(|| SourceTime::Seconds(0.0)),
                        unlink: Box::new(|_| {}),
                        exhausted: Box::new(|_| {}),
                    },
                );
                rec(
                    "error",
                    run(outcome.map(|_| ())).unwrap_or_else(|| "null".to_string()),
                );
            }
            "error-uses-seconds" => {
                let mut s = setup(SetupOptions::default()).expect("setup");
                s.machine.execute(1, 0).expect("spawn");
                s.machine.set_int(4u32 as usize, s.machine.get_int(1));
                s.machine.execute(2, 1).expect("remove");
                s.clock.borrow_mut().ms = true;
                s.clock.borrow_mut().value = 9999.0;
                let outcome = s.machine.execute(1, 0);
                rec(
                    "error",
                    run_fault(outcome).unwrap_or_else(|| "null".to_string()),
                );
            }
            "error-freetime-seconds" => {
                let mut s = setup(SetupOptions::default()).expect("setup");
                s.clock.borrow_mut().ms = true;
                s.clock.borrow_mut().value = 3000.0;
                s.machine.execute(1, 0).expect("spawn");
                s.machine.set_int(4u32 as usize, s.machine.get_int(1));
                let outcome = s.machine.execute(2, 1);
                rec(
                    "error",
                    run_fault(outcome).unwrap_or_else(|| "null".to_string()),
                );
            }
            "error-capacity-disagrees" => {
                let entities_value = QcEntityMemory::new(
                    crate::qc_entities::QcEntityLayout {
                        stride_bytes: STRIDE as u64,
                        variables_offset_bytes: VAROFF,
                        field_words: FIELDWORDS,
                    },
                    8,
                    1,
                )
                .expect("layout");
                let mut machine = QcMachine::new(
                    vec![0u32; 128],
                    vec![dummy(), spawn_fn(), remove_fn()],
                    vec![],
                );
                machine.set_fields(fields());
                machine.set_entities(entities_value);
                let entities = machine.entities_handle().expect("installed");
                let storage = match QcSourceSlotStorage::new(
                    &machine,
                    QcEdictMetadataLayout {
                        free_offset_bytes: 0,
                        free_time_offset_bytes: 92,
                    },
                ) {
                    Ok(storage) => storage,
                    Err(e) => {
                        rec("error", e);
                        obs.sort();
                        return obs;
                    }
                };
                let slots = SourceActorSlots::new(
                    SessionActorRegistry::new(8),
                    SourceActorSlotsOptions {
                        provider: "test:qc".to_string(),
                        capacity: 4,
                        lifetime: quake_edict_lifetime(1, LifetimeExhaustion::Fatal),
                        storage,
                        now: Box::new(|| SourceTime::Seconds(3.0)),
                        unlink: Box::new(|_| {}),
                        exhausted: Box::new(|_| {}),
                    },
                )
                .expect("slots");
                let slots = Rc::new(RefCell::new(slots));
                let outcome = QcActorBindings::new(entities, slots);
                rec(
                    "error",
                    run(outcome.map(|_| ())).unwrap_or_else(|| "null".to_string()),
                );
            }
            "error-another-machine" => {
                let mut s = setup(SetupOptions::default()).expect("setup");
                let mut other = QcMachine::new(
                    vec![0u32; 128],
                    vec![dummy(), spawn_fn(), remove_fn()],
                    vec![],
                );
                other.set_fields(fields());
                let other_entities = QcEntityMemory::new(
                    crate::qc_entities::QcEntityLayout {
                        stride_bytes: STRIDE as u64,
                        variables_offset_bytes: VAROFF,
                        field_words: FIELDWORDS,
                    },
                    8,
                    1,
                )
                .expect("layout");
                other.set_entities(other_entities);
                other.set_builtins(create_builtins(
                    None,
                    std::collections::HashSet::new(),
                    QcHostKind::Rerelease,
                    None,
                    &std::collections::HashSet::new(),
                    s.bindings.handlers(),
                ));
                let outcome = other.execute(1, 0);
                rec(
                    "error",
                    run_fault(outcome).unwrap_or_else(|| "null".to_string()),
                );
            }
            "error-bad-remove-ref" => {
                let mut s = setup(SetupOptions::default()).expect("setup");
                s.machine.set_int(4u32 as usize, (9 * STRIDE) as i32);
                let outcome = s.machine.execute(2, 1);
                rec(
                    "error",
                    run_fault(outcome).unwrap_or_else(|| "null".to_string()),
                );
            }
            "error-free-unbound" => {
                let s = setup(SetupOptions::default()).expect("setup");
                let actor = s
                    .slots
                    .borrow_mut()
                    .actors_mut()
                    .allocate("test:qc", "quakec:unbound");
                let outcome = s.slots.borrow_mut().free(&actor);
                rec(
                    "error",
                    run(outcome.map(|_| ())).unwrap_or_else(|| "null".to_string()),
                );
            }
            "error-free-stale" => {
                let mut s = setup(SetupOptions::default()).expect("setup");
                s.machine.execute(1, 0).expect("spawn");
                let actor = s.slots.borrow().at(1).expect("spawned");
                s.machine.set_int(4u32 as usize, s.machine.get_int(1));
                s.machine.execute(2, 1).expect("remove");
                let outcome = s.slots.borrow_mut().free(&actor);
                rec(
                    "error",
                    run(outcome.map(|_| ())).unwrap_or_else(|| "null".to_string()),
                );
            }
            "missing-field" => {
                let options = SetupOptions {
                    fields: fields().into_iter().filter(|f| f.name != "model").collect(),
                    ..Default::default()
                };
                let outcome = setup(options);
                rec(
                    "error",
                    match outcome {
                        Ok(_) => "null".to_string(),
                        Err(e) => e,
                    },
                );
            }
            other => panic!("unknown host case {other}"),
        }
        obs.sort();
        obs
    }

    #[test]
    fn actor_bindings_match_oracle() {
        for case in HOST_CASES {
            let actual = run_case(case.name);
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(actual, expected, "host case {}", case.name);
        }
    }
}
