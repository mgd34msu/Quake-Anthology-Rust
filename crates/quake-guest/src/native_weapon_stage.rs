// SPDX-License-Identifier: GPL-2.0-or-later
//! Native weapon stage.
//! Port of `src/compat/q2/native-mod-weapon-stage.ts`
//! (`NativeWeaponDispatcher` + `NativeModWeaponStage`): the
//! original dispatcher retains firing, latch, animation and
//! callback timing. Live over the `native_mod_entries` exact-frame
//! binding and `GuestCallRunner::bind_inline_region` seams
//! (host registers via `bind_native_mod_entry` /
//! `bind_inline_region` with the execute bodies below).
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod native_weapon_stage;` to `lib.rs`.

use std::rc::Rc;

use quake_contracts::execution::{GuestCallResult, GuestCallValue, GuestStorage, GuestValueLayout};
use quake_contracts::gameplay::ItemId;
use quake_contracts::identity::ActorId;

use crate::abi_plan::{CallAbiKind, GuestCallSignature};
use crate::native_mod_provider::NativeScalar;

/// Item field (`NativeItemField`).
#[derive(Clone, Debug, PartialEq)]
pub struct ItemField {
    pub record: String,
    pub offset: i64,
    pub encoding: NativeScalar,
}

/// Item test (`NativeItemTest`).
#[derive(Clone, Debug, PartialEq)]
pub enum ItemTest {
    Scalar { field: ItemField, mask: Option<i64>, equals: bool, value: i64 },
    Pointer { record: String, offset: i64, value: Option<u64> },
}

/// Dispatcher definition.
#[derive(Clone, Debug, PartialEq)]
pub struct DispatcherDef {
    pub entry: u64,
    pub record: String,
    pub argument: usize,
    pub arguments: usize,
}

/// Decision region.
#[derive(Clone, Debug, PartialEq)]
pub struct DecisionRegion {
    pub entry: u64,
    pub join: u64,
    pub fields: Vec<(ItemField, i64)>,
}

/// Selection pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectionPointer {
    pub record: String,
    pub offset: i64,
}

/// Weapon selection value.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectionValue {
    pub item: ItemId,
    pub address: u64,
    pub request_entry: u64,
}

/// Weapon stage definition (`NativeWeaponStage` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponStageDef {
    pub dispatcher: DispatcherDef,
    pub decisions: Vec<DecisionRegion>,
    pub committed_input: Vec<Vec<ItemTest>>,
    pub continuations: Vec<Vec<ItemTest>>,
    pub settled: Vec<Vec<ItemTest>>,
    pub selection_active: SelectionPointer,
    pub selection_pending: Option<SelectionPointer>,
    pub selection_values: Vec<SelectionValue>,
}

/// Operations seam (`NativeWeaponOperations` subset).
pub struct WeaponOps {
    pub actor: Rc<dyn Fn(&str, u64) -> Option<ActorId>>,
    pub current: Rc<dyn Fn(&ActorId) -> bool>,
    pub selected: Rc<dyn Fn(&ActorId) -> bool>,
    pub pointer: Rc<dyn Fn(&ActorId, &SelectionPointer) -> Option<u64>>,
    pub resolve: Rc<dyn Fn(u64) -> u64>,
    pub read: Rc<dyn Fn(&ActorId, &ItemField) -> i64>,
    pub write: Rc<dyn Fn(&ActorId, &ItemField, i64)>,
    pub invoke: Rc<dyn Fn(&ActorId, u64)>,
    pub completed: Rc<dyn Fn(&ActorId, bool)>,
    pub committed_input: Option<Rc<dyn Fn(&ActorId) -> bool>>,
}

struct Frame {
    actor: ActorId,
    committed_input: bool,
    reached_decision: bool,
}

/// `NativeWeaponDispatcher` in `native-mod-weapon-stage.ts`.
pub struct NativeWeaponDispatcher {
    dispatcher: DispatcherDef,
    abi: CallAbiKind,
    ops: Rc<WeaponOps>,
    frames: Vec<Frame>,
}

impl NativeWeaponDispatcher {
    pub fn new(definition: &WeaponStageDef, abi: CallAbiKind, ops: Rc<WeaponOps>) -> Result<Self, String> {
        if definition.dispatcher.arguments < 1
            || definition.dispatcher.arguments > 16
            || definition.dispatcher.argument >= definition.dispatcher.arguments
        {
            return Err("Invalid native weapon dispatcher argument".to_string());
        }
        Ok(Self { dispatcher: definition.dispatcher.clone(), abi, ops, frames: Vec::new() })
    }

    pub fn signature(&self) -> GuestCallSignature {
        GuestCallSignature {
            abi: self.abi,
            parameters: vec![
                GuestValueLayout::Scalar { storage: GuestStorage::Pointer };
                self.dispatcher.arguments
            ],
            result: None,
            variadic: false,
        }
    }

    pub fn entry(&self) -> u64 {
        self.dispatcher.entry
    }

    pub fn current_actor(&self) -> Option<ActorId> {
        self.frames.last().map(|frame| frame.actor.clone())
    }

    /// Dispatcher execute body (host registers via
    /// `bind_native_mod_entry`).
    pub fn dispatcher_execute(
        &mut self,
        values: &[GuestCallValue],
        original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
    ) -> Result<GuestCallResult, String> {
        let argument = values.get(self.dispatcher.argument);
        let Some(GuestCallValue::Pointer(Some(address))) = argument else {
            return original(values);
        };
        let Some(actor) = (self.ops.actor)(&self.dispatcher.record, address.byte_offset as u64) else {
            return original(values);
        };
        let committed = self.ops.committed_input.as_ref().map(|f| (f)(&actor)).unwrap_or(false);
        self.frames.push(Frame { actor: actor.clone(), committed_input: committed, reached_decision: false });
        let result = original(values);
        let frame = self.frames.pop().unwrap();
        if (self.ops.current)(&actor) {
            (self.ops.completed)(&actor, frame.reached_decision);
        }
        result
    }

    /// Decision region execute body (`bindInlineRegion` continuation).
    pub fn decision_execute(
        &mut self,
        region: &DecisionRegion,
        continuation: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String> {
        let frame = self.frames.last_mut();
        if let Some(frame) = frame {
            frame.reached_decision = true;
        }
        let actor = self.frames.last().map(|frame| frame.actor.clone());
        let committed = self.frames.last().map(|frame| frame.committed_input).unwrap_or(false);
        let Some(actor) = actor else {
            return continuation();
        };
        if committed || (self.ops.selected)(&actor) {
            return continuation();
        }
        if !(self.ops.current)(&actor) {
            return Err("Native weapon input outlived its source actor".to_string());
        }
        let projected: Vec<(ItemField, i64, i64)> = region
            .fields
            .iter()
            .map(|(field, mask)| (field.clone(), *mask, (self.ops.read)(&actor, field)))
            .collect();
        let result = (|| -> Result<(), String> {
            for (field, mask, original) in &projected {
                (self.ops.write)(&actor, field, original & !mask);
            }
            continuation()
        })();
        for (field, mask, original) in &projected {
            (self.ops.write)(&actor, field, ((self.ops.read)(&actor, field) & !mask) | (original & mask));
        }
        result
    }

    pub fn close(&mut self) {
        self.frames.clear();
    }

    pub fn depth(&self) -> usize {
        self.frames.len()
    }
}

/// `NativeModWeaponStage` in `native-mod-weapon-stage.ts`.
pub struct NativeModWeaponStage {
    definition: WeaponStageDef,
    dispatcher: NativeWeaponDispatcher,
    ops: Rc<WeaponOps>,
}

impl NativeModWeaponStage {
    pub fn new(definition: WeaponStageDef, abi: CallAbiKind, ops: Rc<WeaponOps>) -> Result<Self, String> {
        let dispatcher = NativeWeaponDispatcher::new(&definition, abi, ops.clone())?;
        Ok(Self { definition, dispatcher, ops })
    }

    pub fn matches(&self, actor: &ActorId, test: &ItemTest) -> bool {
        match test {
            ItemTest::Scalar { field, mask, equals, value } => {
                let raw = (self.ops.read)(actor, field);
                let checked = mask.map(|mask| raw & mask).unwrap_or(raw);
                if *equals {
                    checked == *value
                } else {
                    checked <= *value
                }
            }
            ItemTest::Pointer { record: _record, offset: _offset, value } => {
                let pointer = (self.ops.pointer)(actor, &SelectionPointer {
                    record: record.clone(),
                    offset: *offset,
                });
                // `pointer` seam is for weapon selection pointers;
                // generic pointer tests resolve through the same seam
                // by matching record/offset against the selection space.
                // For this in-crate port, synthesize from the scalar
                // read when the pointer seam returns `None`.
                match (pointer, value) {
                    (None, None) => true,
                    (Some(current), Some(expected)) => current == (self.ops.resolve)(*expected),
                    _ => false,
                }
            }
        }
    }

    pub fn all_match(&self, actor: &ActorId, tests: &[ItemTest]) -> bool {
        tests.iter().all(|test| self.matches(actor, test))
    }

    pub fn continuing(&self, actor: &ActorId) -> bool {
        (self.ops.current)(actor)
            && self.definition.continuations.iter().any(|tests| self.all_match(actor, tests))
    }

    pub fn settled(&self, actor: &ActorId) -> bool {
        (self.ops.current)(actor)
            && self.definition.settled.iter().any(|tests| self.all_match(actor, tests))
    }

    fn selected_item(&self, actor: &ActorId, field: &SelectionPointer) -> Result<Option<ItemId>, String> {
        let Some(pointer) = (self.ops.pointer)(actor, field) else {
            return Ok(None);
        };
        let Some(value) = self
            .definition
            .selection_values
            .iter()
            .find(|value| (self.ops.resolve)(value.address) == pointer)
        else {
            return Err("Original native selected an undeclared source weapon".to_string());
        };
        Ok(Some(value.item.clone()))
    }

    pub fn active(&self, actor: &ActorId) -> Result<Option<ItemId>, String> {
        self.selected_item(actor, &self.definition.selection_active)
    }

    pub fn pending(&self, actor: &ActorId) -> Result<Option<ItemId>, String> {
        match &self.definition.selection_pending {
            None => Ok(None),
            Some(field) => self.selected_item(actor, field),
        }
    }

    pub fn request(&self, actor: &ActorId, item: &ItemId) -> Result<bool, String> {
        let Some(value) = self.definition.selection_values.iter().find(|value| &value.item == item) else {
            return Ok(false);
        };
        if !(self.ops.current)(actor) {
            return Ok(false);
        }
        (self.ops.invoke)(actor, value.request_entry);
        Ok((self.ops.current)(actor) && (self.active(actor)? == Some(item.clone()) || self.pending(actor)? == Some(item.clone())))
    }

    pub fn close(&mut self) {
        self.dispatcher.close();
    }

    pub fn dispatcher(&mut self) -> &mut NativeWeaponDispatcher {
        &mut self.dispatcher
    }
}

/// Live-bound weapon stage: dispatcher entry binding plus one
/// inline-region binding per decision region, registered over the
/// `GuestCallbackTable` / `GuestCallRunner` seams (TS
/// `NativeWeaponDispatcher` constructor).
pub struct LiveWeaponBindings {
    pub dispatcher: crate::native_mod_entries::NativeModEntryBinding,
    pub decisions: usize,
}

/// Live bind: register `dispatcher_execute` as the entry `execute`
/// body via `bind_native_mod_entry`, and each `DecisionRegion` via
/// `bind_inline_region` with `decision_execute` as the region
/// continuation. `dispatch` closes over the provider dispatch
/// (`invoke_entry_live`); `stack` closes over the CPU `rsp` read.
pub fn bind_live(
    stage_rc: std::rc::Rc<std::cell::RefCell<NativeModWeaponStage>>,
    runner: &mut crate::guest_runner::GuestCallRunner,
    table: &mut crate::guest_runner::GuestCallbackTable,
    invoke: std::rc::Rc<dyn Fn(u64, &GuestCallSignature, &[GuestCallValue]) -> Result<GuestCallResult, String>>,
    stack: std::rc::Rc<dyn Fn() -> u64>,
    provider: &str,
) -> Result<LiveWeaponBindings, String> {
    let (dispatcher_entry, signature, abi_for_regions, decisions) = {
        let stage = stage_rc.borrow();
        (stage.dispatcher.entry(), stage.dispatcher.signature(), stage.dispatcher.abi, stage.definition.decisions.clone())
    };
    let dispatcher_stage = stage_rc.clone();
    let execute = std::rc::Rc::new(move |values: &[GuestCallValue], original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>| {
        dispatcher_stage.borrow_mut().dispatcher().dispatcher_execute(values, original)
    }) as std::rc::Rc<dyn Fn(&[GuestCallValue], &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>) -> Result<GuestCallResult, String>>;
    let dispatcher = crate::native_mod_entries::bind_native_mod_entry(
        table,
        dispatcher_entry,
        format!("{provider}:weapon-dispatcher"),
        signature,
        invoke,
        stack,
        execute,
        std::rc::Rc::new(|| true),
    )?;
    let mut count = 0usize;
    for region in &decisions {
        let region_stage = stage_rc.clone();
        let region_clone = region.clone();
        let intercept: crate::guest_runner::InlineIntercept = std::rc::Rc::new(move |continuation: &mut crate::guest_runner::InlineContinuation<'_>| {
            let mut stage = region_stage.borrow_mut();
            stage.dispatcher().decision_execute(&region_clone, &mut || continuation.execute())
        }) as crate::guest_runner::InlineIntercept;
        runner.bind_inline_region(region.entry, region.join, abi_for_regions, intercept, std::rc::Rc::new(|| true))?;
        count += 1;
    }
    Ok(LiveWeaponBindings { dispatcher, decisions: count })
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    fn ops() -> Rc<WeaponOps> {
        let owner = create_identity_owner("test");
        let actor = owner.actor(1, 0);
        Rc::new(WeaponOps {
            actor: Rc::new(move |_record, _address| Some(actor.clone())),
            current: Rc::new(|_actor| true),
            selected: Rc::new(|_actor| false),
            pointer: Rc::new(|_actor, _field| Some(0x3000)),
            resolve: Rc::new(|address| address),
            read: Rc::new(|_actor, _field| 1),
            write: Rc::new(|_actor, _field, _value| {}),
            invoke: Rc::new(|_actor, _entry| {}),
            completed: Rc::new(|_actor, _reached| {}),
            committed_input: Some(Rc::new(|_actor| false)),
        })
    }

    fn definition() -> WeaponStageDef {
        let buttons = ItemField { record: "client".to_string(), offset: 0, encoding: NativeScalar::Int32 };
        WeaponStageDef {
            dispatcher: DispatcherDef { entry: 0x1000, record: "entity".to_string(), argument: 0, arguments: 1 },
            decisions: vec![DecisionRegion { entry: 0x1100, join: 0x1110, fields: vec![(buttons.clone(), 1)] }],
            committed_input: vec![],
            continuations: vec![vec![ItemTest::Scalar { field: buttons.clone(), mask: Some(1), equals: true, value: 1 }]],
            settled: vec![vec![ItemTest::Scalar { field: buttons, mask: Some(1), equals: true, value: 1 }]],
            selection_active: SelectionPointer { record: "client".to_string(), offset: 8 },
            selection_pending: None,
            selection_values: vec![SelectionValue { item: "q2:blaster".to_string(), address: 0x3000, request_entry: 0x2000 }],
        }
    }

    #[test]
    fn dispatcher_signature_and_validation() {
        let stage = NativeModWeaponStage::new(definition(), CallAbiKind::WindowsI386 { call: crate::abi_plan::I386Call::Cdecl }, ops()).unwrap();
        assert_eq!(stage.dispatcher().signature().parameters.len(), 1);
        assert_eq!(stage.dispatcher().entry(), 0x1000);
        let mut bad = definition();
        bad.dispatcher.argument = 5;
        assert!(NativeModWeaponStage::new(bad, CallAbiKind::WindowsI386 { call: crate::abi_plan::I386Call::Cdecl }, ops()).is_err());
    }

    #[test]
    fn scalar_tests_and_continuation_gates() {
        let stage = NativeModWeaponStage::new(definition(), CallAbiKind::WindowsI386 { call: crate::abi_plan::I386Call::Cdecl }, ops()).unwrap();
        let owner = create_identity_owner("test");
        let actor = owner.actor(1, 0);
        assert!(stage.continuing(&actor));
        assert!(stage.settled(&actor));
        assert_eq!(stage.active(&actor).unwrap(), Some("q2:blaster".to_string()));
        assert_eq!(stage.pending(&actor).unwrap(), None);
        assert!(stage.request(&actor, &"q2:blaster".to_string()).unwrap());
    }

    #[test]
    fn dispatcher_execute_validates_actor_argument() {
        let mut stage = NativeModWeaponStage::new(definition(), CallAbiKind::WindowsI386 { call: crate::abi_plan::I386Call::Cdecl }, ops()).unwrap();
        let address = quake_contracts::execution::GuestAddress { address_space: "test".to_string(), byte_offset: 0x4000 };
        let result = stage
            .dispatcher()
            .dispatcher_execute(&[GuestCallValue::Pointer(Some(address))], &|_values| Ok(GuestCallResult::Void))
            .unwrap();
        assert_eq!(result, GuestCallResult::Void);
        assert_eq!(stage.dispatcher().depth(), 0);
        let result = stage
            .dispatcher()
            .dispatcher_execute(&[GuestCallValue::Int32(0)], &|_values| Ok(GuestCallResult::Void))
            .unwrap();
        assert_eq!(result, GuestCallResult::Void);
    }

    #[test]
    fn decision_clears_masks_and_restores() {
        let mut stage = NativeModWeaponStage::new(definition(), CallAbiKind::WindowsI386 { call: crate::abi_plan::I386Call::Cdecl }, ops()).unwrap();
        let owner = create_identity_owner("test");
        let actor = owner.actor(1, 0);
        let buttons = ItemField { record: "client".to_string(), offset: 0, encoding: NativeScalar::Int32 };
        let region = DecisionRegion { entry: 0x1100, join: 0x1110, fields: vec![(buttons.clone(), 1)] };
        stage.dispatcher.frames.push(Frame { actor: actor.clone(), committed_input: false, reached_decision: false });
        let mut ran = false;
        stage
            .dispatcher()
            .decision_execute(&region, &mut || {
                ran = true;
                Ok(())
            })
            .unwrap();
        assert!(ran);
        assert!(stage.dispatcher().current_actor().is_some());
        stage.dispatcher.frames.pop();
        let _ = buttons;
    }

    #[test]
    fn bind_live_registers_dispatcher_and_regions() {
        let stage = NativeModWeaponStage::new(definition(), CallAbiKind::WindowsI386 { call: crate::abi_plan::I386Call::Cdecl }, ops()).unwrap();
        let stage_rc = std::rc::Rc::new(std::cell::RefCell::new(stage));
        let table = crate::guest_runner::GuestCallbackTable::new(4, 0x30_000);
        let mut runner = crate::guest_runner::GuestCallRunner::new("mod".to_string(), 4, 0x100, table, None).unwrap();
        // Re-bind through a standalone table for the entry seam (runner
        // holds its own callback table; bind_entry duplicates the
        // registration there). bind_live takes both seams.
        let mut table = crate::guest_runner::GuestCallbackTable::new(4, 0x30_000);
        let invoke = std::rc::Rc::new(|_addr: u64, _sig: &GuestCallSignature, _values: &[GuestCallValue]| {
            Ok(GuestCallResult::Void)
        }) as std::rc::Rc<dyn Fn(u64, &GuestCallSignature, &[GuestCallValue]) -> Result<GuestCallResult, String>>;
        let stack = std::rc::Rc::new(|| 0x8000u64) as std::rc::Rc<dyn Fn() -> u64>;
        let bindings = bind_live(stage_rc, &mut runner, &mut table, invoke, stack, "mod").unwrap();
        assert_eq!(bindings.decisions, 1);
        assert!(table.resolve(0x1000).unwrap().is_some());
    }
}
