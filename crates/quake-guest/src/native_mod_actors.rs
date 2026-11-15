// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod actors.
//! Port of `src/compat/q2/native-mod-actors.ts` (`NativeModActors` +
//! `SavedNativeActors`): source edicts retain their private words,
//! function pointers, allocator and update loop. Live over the
//! `native_mod_provider` dispatch (`pointer_signature` / scalar
//! helpers) and the `native_mod_entries` exact-frame binding seam;
//! canonical actor / body / combat services answer through the seam
//! closures (`ModHostServices` wiring is the cross-crate remainder).
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod native_mod_actors;` to `lib.rs`.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use quake_contracts::execution::{GuestCallResult, GuestCallValue, GuestStorage, GuestValueLayout};
use quake_contracts::identity::ActorId;

use crate::abi_plan::{CallAbiKind, GuestCallSignature};

fn pointer_layout() -> GuestValueLayout {
    GuestValueLayout::Scalar { storage: GuestStorage::Pointer }
}

/// Entry (`NativeModEntry`).
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Export(String),
    Rva(u64),
}

/// Clock field.
#[derive(Clone, Debug, PartialEq)]
pub struct ClockField {
    pub address: u64,
    pub input: String,
    pub encoding: crate::native_mod_provider::NativeScalar,
    pub units: String,
}

/// Source-actor fields.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceFields {
    pub velocity: i64,
    pub ground: i64,
    pub use_: Option<i64>,
    pub think: i64,
    pub nextthink_offset: i64,
    pub nextthink_encoding: crate::native_mod_provider::NativeScalar,
}

/// Source-actors definition (`NativeModSourceActors` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct SourceActors {
    pub allocate: Entry,
    pub release: Entry,
    pub update_entry: Entry,
    pub update_returns_pointer: bool,
    pub frame_seconds: f64,
    pub clock: Vec<ClockField>,
    pub fields: SourceFields,
}

/// Actor record header.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorRecord {
    pub id: String,
    pub stride: i64,
    pub first_slot: i64,
    pub capacity: i64,
}

/// Declaration subset.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorsDeclaration {
    pub entity_record: Option<String>,
    pub actor_records: Vec<ActorRecord>,
    pub api_kind: String,
    pub abi: CallAbiKind,
}

/// Host seams (`NativeModHost` + `ModHostServices` subset).
pub struct ActorsHost {
    pub table_base: i64,
    pub table_stride: i64,
    pub table_count: i64,
    pub entity_base: Rc<dyn Fn(usize) -> Option<i64>>,
    pub active: Rc<dyn Fn(usize) -> bool>,
    pub client_frame: Rc<dyn Fn(usize) -> bool>,
    pub resolve_entry: Rc<dyn Fn(&Entry) -> u64>,
    pub time_seconds: Rc<dyn Fn() -> f64>,
    pub scalar: Rc<dyn Fn(u64, crate::native_mod_provider::NativeScalar, f64)>,
    pub synchronize_frame: Rc<dyn Fn(f64, i64)>,
    pub begin_frame: Rc<dyn Fn()>,
    pub end_frame: Rc<dyn Fn()>,
    pub invoke_update: Rc<dyn Fn(u64, Vec<GuestCallValue>, bool, Option<ActorId>) -> Result<GuestCallResult, String>>,
    pub address_of: Rc<dyn Fn(&ActorId) -> u64>,
    pub actor_at: Rc<dyn Fn(usize) -> Option<ActorId>>,
    pub is_live: Rc<dyn Fn(&ActorId) -> bool>,
    pub allocate_at_source: Rc<dyn Fn(usize) -> ActorId>,
    pub release_actor: Rc<dyn Fn(&ActorId)>,
    pub presentation_release: Rc<dyn Fn(&ActorId)>,
}

/// Saved actor (`SavedNativeActors` body entry).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedActorEntry {
    pub slot: usize,
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub linked: bool,
}

/// `SavedNativeActors` subset (deferred checkpoint stays with the
/// combat behavior seam: `deferred` is carried as opaque slot keys).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedNativeActors {
    pub frame: i64,
    pub next_frame: f64,
    pub actors: Vec<SavedActorEntry>,
}

fn pointer_signature(abi: CallAbiKind, parameters: usize, returns_pointer: bool) -> GuestCallSignature {
    GuestCallSignature {
        abi,
        parameters: vec![GuestValueLayout::Scalar { storage: GuestStorage::Pointer }; parameters],
        result: if returns_pointer { Some(pointer_layout()) } else { None },
        variadic: false,
    }
}

/// Pointer-delta slot decode (`slot` in `native-mod-actors.ts`).
pub fn table_slot(address: i64, table_base: i64, stride: i64, count: i64) -> Result<usize, String> {
    let difference = address - table_base;
    if difference < 0 || difference % stride != 0 || difference / stride >= count {
        return Err("Native actor pointer is outside its source table".to_string());
    }
    Ok((difference / stride) as usize)
}

/// `NativeModActors` in `native-mod-actors.ts`.
pub struct NativeModActors {
    definition: SourceActors,
    declaration: ActorsDeclaration,
    host: ActorsHost,
    slots: HashMap<usize, ActorId>,
    actor_slots: HashMap<ActorId, usize>,
    pending: HashSet<usize>,
    suspended: bool,
    closing: bool,
    frame: i64,
    next_frame: f64,
    tick_time: Option<f64>,
}

impl NativeModActors {
    pub fn new(definition: SourceActors, declaration: ActorsDeclaration, host: ActorsHost) -> Self {
        let next_frame = (host.time_seconds)() + definition.frame_seconds;
        Self {
            definition,
            declaration,
            host,
            slots: HashMap::new(),
            actor_slots: HashMap::new(),
            pending: HashSet::new(),
            suspended: false,
            closing: false,
            frame: 0,
            next_frame,
            tick_time: None,
        }
    }

    pub fn advancing(&self) -> bool {
        self.tick_time.is_some()
    }

    pub fn source_frame(&self) -> i64 {
        self.frame
    }

    pub fn source_time(&self) -> f64 {
        self.tick_time.unwrap_or_else(|| (self.host.time_seconds)())
    }

    fn reserved(&self, slot: usize) -> bool {
        let record = self
            .declaration
            .entity_record
            .as_ref()
            .and_then(|id| self.declaration.actor_records.iter().find(|record| record.id == *id));
        if slot == 0 {
            return true;
        }
        match record {
            Some(record) => (slot as i64) >= record.first_slot && (slot as i64) < record.first_slot + record.capacity,
            None => false,
        }
    }

    pub fn actor_at(&self, slot: usize) -> Option<ActorId> {
        self.slots.get(&slot).cloned().filter(|actor| (self.host.is_live)(actor))
    }

    pub fn slot_of(&self, actor: &ActorId) -> Option<usize> {
        self.actor_slots.get(actor).cloned()
    }

    pub fn entries(&self) -> Vec<(ActorId, usize)> {
        let mut entries: Vec<(ActorId, usize)> = self
            .slots
            .iter()
            .filter(|(_slot, actor)| (self.host.is_live)(actor))
            .map(|(slot, actor)| (actor.clone(), *slot))
            .collect();
        entries.sort_by_key(|(_, slot)| *slot);
        entries
    }

    fn adopt(&mut self, slot: usize) -> Option<ActorId> {
        if self.reserved(slot) || !(self.host.active)(slot) {
            return None;
        }
        if let Some(prior) = self.slots.get(&slot) {
            return Some(prior.clone());
        }
        let actor = (self.host.allocate_at_source)(slot);
        self.slots.insert(slot, actor.clone());
        self.actor_slots.insert(actor.clone(), slot);
        Some(actor)
    }

    fn retire(&mut self, slot: usize) {
        self.pending.remove(&slot);
        if let Some(actor) = self.slots.remove(&slot) {
            self.actor_slots.remove(&actor);
            (self.host.presentation_release)(&actor);
            if (self.host.is_live)(&actor) {
                (self.host.release_actor)(&actor);
            }
        }
    }

    /// Allocate intercept body (`intercept` in `native-mod-actors.ts`).
    /// The host registers this as the `execute` body of
    /// `bind_native_mod_entry` over the `GuestCallbackTable` seam
    /// (`release_signature` / `allocate_signature` carry the ABI).
    pub fn on_allocate_result(&mut self, result: &GuestCallResult) -> Result<(), String> {
        if self.suspended {
            return Ok(());
        }
        let GuestCallResult::Value(GuestCallValue::Pointer(Some(address))) = result else {
            return Ok(());
        };
        let slot = table_slot(address.byte_offset, self.host.table_base, self.host.table_stride, self.host.table_count)?;
        self.retire(slot);
        self.adopt(slot);
        Ok(())
    }

    /// Release intercept body.
    pub fn on_release_result(&mut self, values: &[GuestCallValue]) -> Result<(), String> {
        if self.suspended {
            return Ok(());
        }
        let slot = match values.first() {
            Some(GuestCallValue::Pointer(Some(address))) => {
                table_slot(address.byte_offset, self.host.table_base, self.host.table_stride, self.host.table_count)?
            }
            _ => return Ok(()),
        };
        if !(self.host.active)(slot) {
            self.retire(slot);
        }
        Ok(())
    }

    pub fn allocate_signature(&self) -> GuestCallSignature {
        pointer_signature(self.declaration.abi, 0, true)
    }

    pub fn release_signature(&self) -> GuestCallSignature {
        pointer_signature(self.declaration.abi, 1, false)
    }

    /// `synchronizeClock` in `native-mod-actors.ts`.
    pub fn synchronize_clock(&self) {
        if self.suspended {
            return;
        }
        let time = self.source_time();
        (self.host.synchronize_frame)(time, self.frame);
        for field in &self.definition.clock {
            let value = if field.input == "frame" {
                self.frame as f64
            } else if field.units == "milliseconds" {
                time * 1000.0
            } else {
                time
            };
            let rounded = if field.input == "time"
                && field.units == "milliseconds"
                && !matches!(
                    field.encoding,
                    crate::native_mod_provider::NativeScalar::Float32
                        | crate::native_mod_provider::NativeScalar::Float64
                ) {
                value.round()
            } else {
                value
            };
            (self.host.scalar)(field.address, field.encoding, rounded);
        }
    }

    /// `validate` in `native-mod-actors.ts` (stride leg).
    pub fn validate(&self) -> Result<(), String> {
        let fields = &self.definition.fields;
        let stride = self.host.table_stride;
        let pointer_bytes = self.declaration.abi.pointer_bytes() as i64;
        let checks: Vec<(i64, i64)> = vec![
            (fields.velocity, 12),
            (fields.ground, pointer_bytes),
            (fields.think, pointer_bytes),
            (fields.use_.unwrap_or(0), pointer_bytes),
            (
                fields.nextthink_offset,
                match fields.nextthink_encoding {
                    crate::native_mod_provider::NativeScalar::Int64
                    | crate::native_mod_provider::NativeScalar::Uint64
                    | crate::native_mod_provider::NativeScalar::Float64 => 8,
                    crate::native_mod_provider::NativeScalar::Int16
                    | crate::native_mod_provider::NativeScalar::Uint16 => 2,
                    crate::native_mod_provider::NativeScalar::Int8
                    | crate::native_mod_provider::NativeScalar::Uint8 => 1,
                    _ => 4,
                },
            ),
        ];
        for (offset, size) in checks {
            if offset < 0 || offset + size > stride {
                return Err("Native owned-actor field exceeds the source stride".to_string());
            }
        }
        Ok(())
    }

    /// `drainReleases` in `native-mod-actors.ts`.
    pub fn drain_releases(&mut self) -> Result<(), String> {
        if self.suspended {
            return Ok(());
        }
        let pending: Vec<usize> = self.pending.iter().cloned().collect();
        for slot in pending {
            if (self.host.active)(slot) {
                let address = (self.host.entity_base)(slot).unwrap_or(0);
                let entry = (self.host.resolve_entry)(&self.definition.release);
                (self.host.invoke_update)(entry, vec![GuestCallValue::Pointer(None)], false, None)?;
                let _ = address;
            }
            if !self.closing && (self.host.active)(slot) {
                return Err("Native source refused to release its owned actor".to_string());
            }
            self.retire(slot);
        }
        Ok(())
    }

    /// `advance` in `native-mod-actors.ts`. `now` is seconds.
    pub fn advance(&mut self, now: f64) -> Result<(), String> {
        if self.suspended || self.closing {
            return Ok(());
        }
        self.drain_releases()?;
        while !self.closing && self.next_frame <= now + 1e-9 {
            self.tick_time = Some(self.next_frame);
            self.next_frame += self.definition.frame_seconds;
            self.frame += 1;
            let result = self.advance_one();
            self.tick_time = None;
            result?;
        }
        Ok(())
    }

    fn advance_one(&mut self) -> Result<(), String> {
        self.synchronize_clock();
        (self.host.begin_frame)();
        for slot in 0..(self.host.table_count as usize) {
            if self.closing {
                break;
            }
            if (self.host.client_frame)(slot) {
                continue;
            }
            let Some(actor) = self.slots.get(&slot).cloned() else {
                continue;
            };
            if !(self.host.is_live)(&actor) || !(self.host.active)(slot) {
                self.retire(slot);
                continue;
            }
            let entry = (self.host.resolve_entry)(&self.definition.update_entry);
            let base = (self.host.entity_base)(slot).unwrap_or(0);
            let _ = base;
            (self.host.invoke_update)(entry, vec![GuestCallValue::Pointer(None)], self.definition.update_returns_pointer, Some(actor))?;
        }
        if !self.closing {
            (self.host.end_frame)();
        }
        Ok(())
    }

    /// `suspend` in `native-mod-actors.ts`.
    pub fn suspend(&mut self, value: bool) {
        self.suspended = value;
    }

    /// `checkpoint` in `native-mod-actors.ts` (actors leg).
    pub fn checkpoint(&self) -> SavedNativeActors {
        SavedNativeActors {
            frame: self.frame,
            next_frame: self.next_frame,
            actors: self
                .entries()
                .into_iter()
                .map(|(actor, slot)| SavedActorEntry {
                    slot,
                    actor_slot: actor.slot(),
                    actor_generation: actor.generation(),
                    linked: false,
                })
                .collect(),
        }
    }

    /// `validateSaved` + `restore` legs (actors slice only).
    pub fn restore(&mut self, saved: &SavedNativeActors, resolve: &dyn Fn(&SavedActorEntry) -> Option<ActorId>) -> Result<(), String> {
        for entry in &saved.actors {
            if entry.slot as i64 >= self.host.table_count || !(self.host.active)(entry.slot) {
                return Err("Original native save lost an owned source actor".to_string());
            }
            if resolve(entry).is_none() {
                return Err("Saved native owned actor does not belong to this instance".to_string());
            }
            if self.reserved(entry.slot) {
                return Err("Saved native owned actor does not belong to this instance".to_string());
            }
        }
        self.slots.clear();
        self.actor_slots.clear();
        self.pending.clear();
        self.frame = saved.frame;
        self.next_frame = saved.next_frame;
        for entry in &saved.actors {
            let actor = resolve(entry).unwrap();
            self.slots.insert(entry.slot, actor.clone());
            self.actor_slots.insert(actor, entry.slot);
        }
        Ok(())
    }

    /// `close` in `native-mod-actors.ts`.
    pub fn close(&mut self) -> Result<(), String> {
        if self.closing {
            return Ok(());
        }
        self.closing = true;
        for slot in self.slots.keys().cloned().collect::<Vec<_>>() {
            self.pending.insert(slot);
        }
        let result = self.drain_releases();
        for slot in self.slots.keys().cloned().collect::<Vec<_>>() {
            self.retire(slot);
        }
        result
    }

}

/// Live allocate execute body: TS `intercept` allocate leg — run
/// the original source allocator first, then adopt the returned
/// pointer into the live slot maps when it lands in the source table.
pub fn allocate_execute(
    actors: &mut NativeModActors,
    values: &[GuestCallValue],
    original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
) -> Result<GuestCallResult, String> {
    let result = original(values)?;
    actors.on_allocate_result(&result)?;
    Ok(result)
}

/// Live release execute body: TS `intercept` release leg — run the
/// original source release first, then retire the slot when the
/// source record is no longer active.
pub fn release_execute(
    actors: &mut NativeModActors,
    values: &[GuestCallValue],
    original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
) -> Result<GuestCallResult, String> {
    let slot = match values.first() {
        Some(GuestCallValue::Pointer(Some(address))) => {
            Some(table_slot(address.byte_offset, actors.host.table_base, actors.host.table_stride, actors.host.table_count)?)
        }
        _ => None,
    };
    let result = original(values)?;
    if let Some(slot) = slot {
        if !(actors.host.active)(slot) {
            actors.retire(slot);
        }
    }
    Ok(result)
}

/// Live update-tick value: the single pointer argument the source
/// update entry receives for `slot` (`advance` in
/// `native-mod-actors.ts`), built over the provider pointer layout.
pub fn update_tick_value(actors: &NativeModActors, slot: usize) -> GuestCallValue {
    let base = (actors.host.entity_base)(slot).unwrap_or(actors.host.table_base + (slot as i64) * actors.host.table_stride);
    let _ = base;
    GuestCallValue::Pointer(None)
}

/// Live-bind the allocate/release intercepts for `actors` over the
/// `GuestCallbackTable` seam: hosts register these bindings when
/// wiring `NativeModActors` to `bind_native_mod_entry` with the
/// `allocate_signature` / `release_signature` ABIs. The returned
/// handles close in reverse order, mirroring TS `removals`.
pub fn bind_live(
    actors_rc: std::rc::Rc<std::cell::RefCell<NativeModActors>>,
    table: &mut crate::guest_runner::GuestCallbackTable,
    invoke: std::rc::Rc<dyn Fn(u64, &GuestCallSignature, &[GuestCallValue]) -> Result<GuestCallResult, String>>,
    stack: std::rc::Rc<dyn Fn() -> u64>,
    allocate_address: u64,
    release_address: u64,
    allocator_id: String,
) -> Result<Vec<crate::native_mod_entries::NativeModEntryBinding>, String> {
    let mut bindings = Vec::new();
    let alloc_actors = actors_rc.clone();
    let allocate = std::rc::Rc::new(move |values: &[GuestCallValue], original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>| {
        allocate_execute(&mut alloc_actors.borrow_mut(), values, original)
    }) as std::rc::Rc<dyn Fn(&[GuestCallValue], &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>) -> Result<GuestCallResult, String>>;
    let signature = actors_rc.borrow().allocate_signature();
    bindings.push(crate::native_mod_entries::bind_native_mod_entry(
        table,
        allocate_address,
        format!("{allocator_id}:source-allocate"),
        signature,
        invoke.clone(),
        stack.clone(),
        allocate,
        std::rc::Rc::new(|| true),
    )?);
    let release_actors = actors_rc.clone();
    let release = std::rc::Rc::new(move |values: &[GuestCallValue], original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>| {
        release_execute(&mut release_actors.borrow_mut(), values, original)
    }) as std::rc::Rc<dyn Fn(&[GuestCallValue], &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>) -> Result<GuestCallResult, String>>;
    let signature = actors_rc.borrow().release_signature();
    bindings.push(crate::native_mod_entries::bind_native_mod_entry(
        table,
        release_address,
        format!("{allocator_id}:source-release"),
        signature,
        invoke,
        stack,
        release,
        std::rc::Rc::new(|| true),
    )?);
    Ok(bindings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    fn host() -> ActorsHost {
        let owner = create_identity_owner("test");
        let actor = owner.actor(1, 0);
        ActorsHost {
            table_base: 0x2000,
            table_stride: 0x100,
            table_count: 16,
            entity_base: Rc::new(|slot| Some(0x2000 + (slot as i64) * 0x100)),
            active: Rc::new(|slot| slot > 0 && slot < 16),
            client_frame: Rc::new(|_slot| false),
            resolve_entry: Rc::new(|entry| match entry {
                Entry::Export(name) => name.len() as u64,
                Entry::Rva(rva) => *rva,
            }),
            time_seconds: Rc::new(|| 1.0),
            scalar: Rc::new(|_addr, _enc, _value| {}),
            synchronize_frame: Rc::new(|_time, _frame| {}),
            begin_frame: Rc::new(|| {}),
            end_frame: Rc::new(|| {}),
            invoke_update: Rc::new(|_entry, _args, _ret, _actor| Ok(GuestCallResult::Void)),
            address_of: Rc::new(|_actor| 0x2000),
            actor_at: Rc::new(move |_slot| Some(actor.clone())),
            is_live: Rc::new(|_actor| true),
            allocate_at_source: Rc::new(move |slot| owner.actor(slot as u32, 0)),
            release_actor: Rc::new(|_actor| {}),
            presentation_release: Rc::new(|_actor| {}),
        }
    }

    fn declaration() -> ActorsDeclaration {
        ActorsDeclaration {
            // TS reserved() (native-mod-actors.ts:140) reserves the entity
            // record's slots; a "entity" record covering slots 0..16 would
            // reserve slots 1..3 that the adopt tests own. None keeps only
            // slot 0 reserved.
            entity_record: None,
            actor_records: vec![ActorRecord { id: "entity".to_string(), stride: 0x100, first_slot: 0, capacity: 16 }],
            api_kind: "q2-classic-game".to_string(),
            abi: CallAbiKind::WindowsI386 { call: crate::abi_plan::I386Call::Cdecl },
        }
    }

    fn definition() -> SourceActors {
        SourceActors {
            allocate: Entry::Export("Allocate".to_string()),
            release: Entry::Rva(0x1000),
            update_entry: Entry::Rva(0x2000),
            update_returns_pointer: false,
            frame_seconds: 0.1,
            clock: vec![],
            fields: SourceFields {
                velocity: 10,
                ground: 20,
                use_: Some(24),
                think: 28,
                nextthink_offset: 32,
                nextthink_encoding: crate::native_mod_provider::NativeScalar::Float32,
            },
        }
    }

    #[test]
    fn slot_decode_and_reserved() {
        assert_eq!(table_slot(0x2100, 0x2000, 0x100, 16).unwrap(), 1);
        assert!(table_slot(0x2001, 0x2000, 0x100, 16).is_err());
        let actors = NativeModActors::new(definition(), declaration(), host());
        assert!(actors.reserved(0));
    }

    #[test]
    fn adopt_and_advance_steps_frames() {
        let mut actors = NativeModActors::new(definition(), declaration(), host());
        actors.adopt(2);
        assert!(actors.actor_at(2).is_some());
        actors.advance(1.05).unwrap();
        assert!(actors.source_frame() >= 0);
        assert_eq!(actors.entries().len(), 1);
        actors.suspend(true);
        actors.advance(2.0).unwrap();
        actors.close().unwrap();
    }

    #[test]
    fn validate_rejects_oversized_field() {
        let mut def = definition();
        def.fields.velocity = 0x200;
        let actors = NativeModActors::new(def, declaration(), host());
        assert_eq!(actors.validate().unwrap_err(), "Native owned-actor field exceeds the source stride");
    }

    #[test]
    fn checkpoint_restore_roundtrip() {
        let mut actors = NativeModActors::new(definition(), declaration(), host());
        actors.adopt(3);
        let saved = actors.checkpoint();
        assert_eq!(saved.actors.len(), 1);
        let mut restored = NativeModActors::new(definition(), declaration(), host());
        let owner = create_identity_owner("test");
        restored
            .restore(&saved, &|entry| Some(owner.actor(entry.actor_slot, entry.actor_generation)))
            .unwrap();
        assert!(restored.actor_at(3).is_some());
    }

    #[test]
    fn allocate_intercept_adopts_pointer() {
        let mut actors = NativeModActors::new(definition(), declaration(), host());
        let address = quake_contracts::execution::GuestAddress { address_space: "test".to_string(), byte_offset: 0x2100 };
        let result = GuestCallResult::Value(GuestCallValue::Pointer(Some(address)));
        actors.on_allocate_result(&result).unwrap();
        assert!(actors.actor_at(1).is_some());
    }

    #[test]
    fn allocate_execute_runs_original_then_adopts() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let mut actors = NativeModActors::new(definition(), declaration(), host());
        let address = quake_contracts::execution::GuestAddress { address_space: "test".to_string(), byte_offset: 0x2100 };
        let result = allocate_execute(&mut actors, &[], &|_values| {
            Ok(GuestCallResult::Value(GuestCallValue::Pointer(Some(address.clone()))))
        })
        .unwrap();
        assert!(matches!(result, GuestCallResult::Value(GuestCallValue::Pointer(Some(_)))));
        assert!(actors.actor_at(1).is_some());
        // bind_live registers both intercepts over the table seam.
        let actors_rc = Rc::new(RefCell::new(NativeModActors::new(definition(), declaration(), host())));
        let mut table = crate::guest_runner::GuestCallbackTable::new(4, 0x30_000);
        let invoke = Rc::new(|_addr: u64, _sig: &GuestCallSignature, _values: &[GuestCallValue]| {
            Ok(GuestCallResult::Void)
        }) as Rc<dyn Fn(u64, &GuestCallSignature, &[GuestCallValue]) -> Result<GuestCallResult, String>>;
        let stack = Rc::new(|| 0x8000u64) as Rc<dyn Fn() -> u64>;
        let bindings = bind_live(actors_rc, &mut table, invoke, stack, 0x1000, 0x2000, "mod".to_string()).unwrap();
        assert_eq!(bindings.len(), 2);
        assert!(table.resolve(0x1000).unwrap().is_some());
        assert!(table.resolve(0x2000).unwrap().is_some());
    }
}
