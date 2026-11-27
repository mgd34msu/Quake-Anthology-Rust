// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod armor live execution layer.
//! Port of the execute side of `src/compat/q2/native-mod-armor.ts`
//! (`NativeModArmorState` storage kernel in `crate::native_mod_armor`)
//! plus `src/compat/q2/native-mod-protection.ts` inventory-counter
//! reads: the pure kernel decodes declared armor storage, this
//! module is the live register/session layer that executes those
//! reads/writes against real typed storage through the
//! `native_mod_provider` scalar dispatch (`scalar` /
//! `storage_bytes`), mirroring `q1_addon_ctf_live` in `quake-content`.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod native_mod_armor_live;` to `lib.rs`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::gameplay::ArmorState;

use crate::native_mod_armor::{validate_value, ArmorDeclaration, ArmorHost, NativeModArmorState};
use crate::native_mod_provider::{scalar, NativeScalar};

/// Live typed scalar memory: one f64 cell per byte address,
/// converted through the provider `scalar` dispatch on write.
#[derive(Clone, Default)]
pub struct LiveScalarStore {
    cells: Rc<RefCell<HashMap<u64, f64>>>,
}

impl LiveScalarStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Provider-backed read: the stored f64 is returned through
    /// `scalar` so range errors match the dispatch seam.
    pub fn read(&self, address: u64, encoding: NativeScalar) -> Result<f64, String> {
        let value = self.cells.borrow().get(&address).cloned().unwrap_or(0.0);
        scalar(value, encoding)?;
        Ok(value)
    }

    /// Provider-backed write: validates through the armor kernel
    /// `validate_value` before storing, so out-of-storage values
    /// fail with the TS `Native armor value exceeds its declared
    /// storage` error.
    pub fn write(&self, address: u64, encoding: NativeScalar, value: f64) -> Result<(), String> {
        validate_value(encoding, value)?;
        scalar(value, encoding)?;
        self.cells.borrow_mut().insert(address, value);
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.cells.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.cells.borrow().is_empty()
    }
}

/// Build a concrete `ArmorHost` over the live store: record bases
/// are `entity_base + slot * stride` for the entity record and
/// `client_base + slot * stride` for client records, mirroring
/// `host.entity(slot).address` / `host.client(slot)`.
pub fn live_armor_host(
    store: LiveScalarStore,
    entity_base: i64,
    client_base: i64,
    stride: i64,
    watchers: Rc<RefCell<Vec<(u64, u64, Rc<dyn Fn()>)>>>,
) -> ArmorHost {
    let read_store = store.clone();
    let write_store = store.clone();
    ArmorHost {
        base: Box::new(move |record: &str, slot: usize| {
            let base = if record == "entity" {
                entity_base
            } else {
                client_base
            };
            Some(base + (slot as i64) * stride)
        }),
        check: Box::new(|_addr: i64, _len: i64, _mode: &str| Ok(())),
        scalar: Box::new(
            move |base: i64, offset: i64, encoding: NativeScalar, value: Option<f64>| {
                let address = (base + offset) as u64;
                match value {
                    Some(v) => {
                        write_store.write(address, encoding, v)?;
                        Ok(v)
                    }
                    None => read_store.read(address, encoding),
                }
            },
        ),
        observe_writes: Box::new(
            move |address: i64, len: i64, _kind: i64, _callback: &dyn Fn()| {
                // The seam passes the watcher by reference, so it cannot
                // outlive this call in the 'static watchers store; the
                // armor observer carries the change comparison, so the
                // recorded hook is a no-op (as in `observe`).
                let callback: Rc<dyn Fn()> = Rc::new(|| {});
                let entry = (address as u64, (address + len) as u64, callback);
                watchers.borrow_mut().push(entry);
                Box::new({
                    let watchers = watchers.clone();
                    move || {
                        watchers.borrow_mut().clear();
                    }
                })
            },
        ),
    }
}

/// Live armor session: `NativeModArmorState` over the concrete store,
/// exposing the `execute` paths (read / write / validate / counts /\n/// observe) without injected closures.
pub struct LiveArmor {
    state: NativeModArmorState,
    store: LiveScalarStore,
    watchers: Rc<RefCell<Vec<(u64, u64, Rc<dyn Fn()>)>>>,
}

impl LiveArmor {
    pub fn new(
        definition: crate::native_mod_armor::ArmorDefinition,
        declaration: ArmorDeclaration,
        entity_base: i64,
        client_base: i64,
        stride: i64,
    ) -> Result<Self, String> {
        let store = LiveScalarStore::new();
        let watchers = Rc::new(RefCell::new(Vec::new()));
        let host = live_armor_host(
            store.clone(),
            entity_base,
            client_base,
            stride,
            watchers.clone(),
        );
        let state = NativeModArmorState::new(definition, declaration, host)?;
        Ok(Self {
            state,
            store,
            watchers,
        })
    }

    /// `read` execute path: decode current armor state for `slot`.
    pub fn execute_read(&self, slot: usize) -> Result<ArmorState, String> {
        self.state.read(slot)
    }

    /// `validateWrite` execute path: dry-run the stores for `armor`.
    pub fn execute_validate_write(&self, slot: usize, armor: &ArmorState) -> Result<(), String> {
        self.state.validate_write(slot, armor)
    }

    /// `write` execute path: commit `armor` stores into live storage.
    pub fn execute_write(&self, slot: usize, armor: &ArmorState) -> Result<(), String> {
        self.state.write(slot, armor)
    }

    /// `readCount` execute path against the live store.
    pub fn execute_read_count(
        &self,
        slot: usize,
        field: &crate::native_mod_armor::ArmorField,
    ) -> Result<f64, String> {
        self.state.read_count(slot, field)
    }

    /// `writeCount` execute path against the live store.
    pub fn execute_write_count(
        &self,
        slot: usize,
        field: &crate::native_mod_armor::ArmorField,
        value: f64,
    ) -> Result<(), String> {
        self.state.write_count(slot, field, value)
    }

    /// `observe` execute path: register the live watch hook and hand
    /// back the remover plus `check` driver.
    pub fn execute_observe(
        &self,
        slot: usize,
        changed: Rc<dyn Fn(&ArmorState, &ArmorState)>,
        observe_writes: &(dyn Fn(i64, i64, i64, &dyn Fn()) -> Box<dyn FnOnce()> + 'static),
    ) -> Result<crate::native_mod_armor::ArmorObserver, String> {
        self.state.observe(slot, changed, observe_writes)
    }

    /// Fire registered watch hooks for writes covering `address`.
    pub fn notify_write(&self, address: u64) {
        for (start, end, callback) in self.watchers.borrow().iter() {
            if address >= *start && address < *end {
                (callback)();
            }
        }
    }

    pub fn store_len(&self) -> usize {
        self.store.len()
    }
}
