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
        let variables_offset_bytes = entities.borrow().layout().variables_offset_bytes;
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
        let spawn = Rc::clone(self);
        let remove = Rc::clone(self);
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
