// NEEDS-LIB-REGISTRATION: pub mod app_q3client_status; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 cgame status cvar view.
//! Port of `src/app/bootstrap/q3-client/status.ts`
//! (`effectiveStatusCvar`, `cgameStatusCvars`, `CgameStatusView`):
//! `cg_drawstatus` is masked to zero while the status view is hidden,
//! with a revision counter that invalidates the guest cache on any
//! source change. Value masking and revision exhaustion reuse the
//! [`crate::scores`] kernels; [`CgameStatusCvars`] is the live
//! masking wrapper over a `QvmCvarServices` source and
//! [`CgameStatusView`] owns the trap-3/4 record tracking for the
//! frame-scoped refresh over `QvmMemory`.

use std::cell::RefCell;
use std::collections::HashMap;

use quake_core::cvars::CvarRead;
use quake_guest::qvm_cvar_syscalls::{qvm_cvar_syscall, QvmCvarServices, QvmCvarValue};
use quake_guest::qvm_memory::QvmMemory;

use crate::scores;

/// `cg_drawstatus` in TS (`STATUS_CVAR`).
pub const STATUS_CVAR: &str = scores::STATUS_CVAR;

/// `effectiveStatusCvar` in TS: hidden `cg_drawstatus` reads as 0.
/// Scores kernel encodes the triple; this keeps the text leg.
pub fn effective_status_cvar(
    name: &str,
    visible: bool,
    value: &str,
    numeric: f32,
    integer: i32,
) -> (String, f32, i32) {
    let masked = name.to_lowercase() == STATUS_CVAR && !visible;
    if masked {
        ("0".to_string(), 0.0, 0)
    } else {
        (value.to_string(), numeric, integer)
    }
}

/// `effectiveStatusCvar` in TS over the named snapshot (`CvarRead`
/// is `CvarSnapshot`): hidden `cg_drawstatus` reads as 0; every
/// other field spreads through untouched.
pub fn effective_status_snapshot(value: CvarRead, visible: bool) -> CvarRead {
    if value.name.to_lowercase() != STATUS_CVAR || visible {
        value
    } else {
        CvarRead {
            value: "0".to_string(),
            numeric_value: 0.0,
            integer_value: 0,
            ..value
        }
    }
}

/// Install-frame revision state (`cgameStatusCvars` in TS).
#[derive(Clone, Debug)]
pub struct CgameStatusState {
    previous: Option<(QvmCvarValue, bool)>,
    revision: i64,
}

impl Default for CgameStatusState {
    fn default() -> Self {
        Self::new()
    }
}

impl CgameStatusState {
    pub fn new() -> Self {
        Self {
            previous: None,
            revision: 0,
        }
    }

    /// Masked read with revision bump on any source change; `None`
    /// increments nothing and passes through. Only `cg_drawstatus`
    /// is masked; other names pass through untouched. Errors when
    /// the revision is exhausted (mirrors the TS throw).
    pub fn read(
        &mut self,
        name: &str,
        value: Option<QvmCvarValue>,
        visible: bool,
    ) -> Result<Option<QvmCvarValue>, String> {
        let Some(source) = value else {
            return Ok(None);
        };
        if name.to_lowercase() != STATUS_CVAR {
            return Ok(Some(source));
        }
        Ok(Some(self.mask(source, visible)?))
    }

    fn mask(&mut self, source: QvmCvarValue, visible: bool) -> Result<QvmCvarValue, String> {
        let changed = match &self.previous {
            None => true,
            Some((prev, prev_visible)) => {
                prev_visible != &visible
                    || prev.modification_count != source.modification_count
                    || prev.value != source.value
                    || prev.numeric_value != source.numeric_value
                    || prev.integer_value != source.integer_value
            }
        };
        if changed {
            match scores::revision_next(self.revision) {
                Some(next) => self.revision = next,
                None => return Err("Cgame status cvar version exhausted".to_string()),
            }
            self.previous = Some((source.clone(), visible));
        }
        Ok(masked_value(source, visible, self.revision))
    }
}

fn masked_value(source: QvmCvarValue, visible: bool, revision: i64) -> QvmCvarValue {
    if visible {
        QvmCvarValue {
            value: source.value.clone(),
            modification_count: revision,
            numeric_value: source.numeric_value,
            integer_value: source.integer_value,
        }
    } else {
        QvmCvarValue {
            value: "0".to_string(),
            modification_count: revision,
            numeric_value: 0.0,
            integer_value: 0,
        }
    }
}

/// Frame-scoped `vmCvar_t` records (`CgameStatusView.records` in TS):
/// original registrations only, keyed by guest pointer.
#[derive(Clone, Debug, Default)]
pub struct CgameStatusRecords {
    records: HashMap<i32, i32>,
}

impl CgameStatusRecords {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a trap 3/4 registration when the handle names
    /// `cg_drawstatus`; otherwise drop a stale record. A `None`
    /// handle (unresolvable `readVm` in TS) drops the stale record,
    /// as the `?.name` miss deletes.
    pub fn observe(&mut self, pointer: i32, handle: Option<i32>, name: Option<&str>) {
        match (name, handle) {
            (Some(candidate), Some(handle)) if candidate.to_lowercase() == STATUS_CVAR => {
                self.records.insert(pointer, handle);
            }
            _ => {
                self.records.remove(&pointer);
            }
        }
    }

    /// Pointers whose handle still matches (guest cache entries to
    /// refresh); pruned in place.
    pub fn live_pointers(&mut self, current: &HashMap<i32, i32>) -> Vec<i32> {
        let stale: Vec<i32> = self
            .records
            .iter()
            .filter(|(pointer, handle)| current.get(*pointer) != Some(*handle))
            .map(|(pointer, _)| *pointer)
            .collect();
        for pointer in stale {
            self.records.remove(&pointer);
        }
        self.records.keys().copied().collect()
    }

    /// Snapshot of `(pointer, handle)` records.
    pub fn entries(&self) -> Vec<(i32, i32)> {
        self.records
            .iter()
            .map(|(pointer, handle)| (*pointer, *handle))
            .collect()
    }

    /// Drop one record.
    pub fn remove(&mut self, pointer: i32) {
        self.records.remove(&pointer);
    }

    pub fn is_tracked(&self, pointer: i32) -> bool {
        self.records.contains_key(&pointer)
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

/// Trap numbers that carry a `vmCvar_t` registration/update (`3|4`).
pub fn is_status_trap(trap: i32) -> bool {
    trap == 3 || trap == 4
}

/// Live masking wrapper (`cgameStatusCvars` in TS): `read_vm`/`get`
/// pass through the shared [`CgameStatusState`]; every other service
/// delegates to the source untouched. The guest snapshot
/// ([`QvmCvarValue`]) carries no name, so `read_vm` masking is keyed
/// by the names this wrapper itself bound in `bind_vm` — in the TS
/// wiring all cgame binds route through `status.cvars`, so the bound
/// set is complete there; a handle bound elsewhere passes through.
/// `get` masks on the queried name where TS checks the snapshot's
/// canonical name (identical unless an alias names the status cvar).
pub struct CgameStatusCvars {
    source: Box<dyn QvmCvarServices>,
    visible: Box<dyn Fn() -> bool>,
    state: RefCell<CgameStatusState>,
    bound_names: HashMap<i32, String>,
}

/// `cgameStatusCvars` in TS.
pub fn cgame_status_cvars(
    source: Box<dyn QvmCvarServices>,
    visible: Box<dyn Fn() -> bool>,
) -> CgameStatusCvars {
    CgameStatusCvars::new(source, visible)
}

impl CgameStatusCvars {
    pub fn new(source: Box<dyn QvmCvarServices>, visible: Box<dyn Fn() -> bool>) -> Self {
        Self {
            source,
            visible,
            state: RefCell::new(CgameStatusState::new()),
            bound_names: HashMap::new(),
        }
    }

    /// Name this wrapper bound to `handle`; stands in for the
    /// `readVm(handle)?.name` lookup in TS, whose snapshot is named.
    fn bound_name(&self, handle: i32) -> Option<&str> {
        self.bound_names.get(&handle).map(String::as_str)
    }

    /// The shared `read` closure in TS. `visible` is consulted only
    /// for a present `cg_drawstatus` value, as in TS. The QVM traps
    /// have no error channel for cvar services, so the TS revision
    /// exhaustion throw panics with its message here.
    fn read(&self, name: Option<&str>, value: Option<QvmCvarValue>) -> Option<QvmCvarValue> {
        let Some(name) = name.filter(|candidate| candidate.to_lowercase() == STATUS_CVAR) else {
            return value;
        };
        let value = value?;
        let permission = (self.visible)();
        self.state
            .borrow_mut()
            .read(name, Some(value), permission)
            .unwrap_or_else(|error| panic!("{error}"))
    }
}

impl QvmCvarServices for CgameStatusCvars {
    fn bind_vm(&mut self, name: &str, default_value: &str, flags: i32) -> i32 {
        let handle = self.source.bind_vm(name, default_value, flags);
        self.bound_names.insert(handle, name.to_string());
        handle
    }

    fn read_vm(&self, handle: i32) -> Option<QvmCvarValue> {
        let value = self.source.read_vm(handle);
        self.read(self.bound_name(handle), value)
    }

    fn get(&self, name: &str) -> Option<QvmCvarValue> {
        let value = self.source.get(name);
        self.read(Some(name), value)
    }

    fn set(&mut self, name: &str, value: &str) {
        self.source.set(name, value);
    }

    fn set_value(&mut self, name: &str, value: f32) {
        self.source.set_value(name, value);
    }

    fn reset(&mut self, name: &str) {
        self.source.reset(name);
    }

    fn register(&mut self, name: &str, default_value: &str, flags: i32) {
        self.source.register(name, default_value, flags);
    }

    fn info_string(&self, flags: i32) -> String {
        self.source.info_string(flags)
    }
}

/// `vmCvar_t` record size the traps publish into (272 in TS).
pub const VM_CVAR_BYTES: usize = 272;

fn word(words: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(words[offset..offset + 4].try_into().unwrap())
}

/// `CgameStatusView` in TS: owns the masking cvars and tracks only
/// original `vmCvar_t` registrations so a frame-scoped mask can
/// release its guest cache in `refresh`. TS records retain each
/// record's memory; the Rust host owns the single guest allocation,
/// so `refresh` takes the same allocation `syscall` was called
/// with — stale records are still pruned by the handle check
/// against that memory.
pub struct CgameStatusView {
    /// `cvars` in TS (`readonly`).
    pub cvars: CgameStatusCvars,
    records: CgameStatusRecords,
    refresh_words: [u8; 8],
}

impl CgameStatusView {
    pub fn new(source: Box<dyn QvmCvarServices>, visible: Box<dyn Fn() -> bool>) -> Self {
        Self {
            cvars: cgame_status_cvars(source, visible),
            records: CgameStatusRecords::new(),
            refresh_words: [0u8; 8],
        }
    }

    /// `syscall` in TS: run the cgame cvar trap first, then track
    /// trap 3/4 records whose handle names `cg_drawstatus` (any
    /// other name drops a stale record). `None` means another
    /// service owns the trap.
    pub fn syscall(&mut self, words: &[u8], memory: &mut QvmMemory) -> Result<Option<i32>, String> {
        let result = qvm_cvar_syscall("cgame", words, memory, &mut self.cvars)?;
        let trap = word(words, 0);
        if result.is_some() && is_status_trap(trap) {
            let pointer = word(words, 4);
            if memory.pointer(pointer)?.is_some() {
                let (offset, _) = memory.span(pointer, VM_CVAR_BYTES, 0)?;
                let handle =
                    i32::from_le_bytes(memory.bytes()[offset..offset + 4].try_into().unwrap());
                let name = match self.cvars.read_vm(handle) {
                    Some(_) => self.cvars.bound_name(handle).map(str::to_owned),
                    None => None,
                };
                self.records.observe(pointer, Some(handle), name.as_deref());
            }
        }
        Ok(result)
    }

    /// `refresh` in TS: re-issue trap 4 for every record whose
    /// guest handle still matches; stale records are dropped.
    pub fn refresh(&mut self, memory: &mut QvmMemory) -> Result<(), String> {
        self.refresh_words[0..4].copy_from_slice(&4i32.to_le_bytes());
        for (pointer, handle) in self.records.entries() {
            let (offset, _) = memory.span(pointer, VM_CVAR_BYTES, 0)?;
            let current =
                i32::from_le_bytes(memory.bytes()[offset..offset + 4].try_into().unwrap());
            if current != handle {
                self.records.remove(pointer);
                continue;
            }
            self.refresh_words[4..8].copy_from_slice(&pointer.to_le_bytes());
            let words = self.refresh_words;
            qvm_cvar_syscall("cgame", &words, memory, &mut self.cvars)?;
        }
        Ok(())
    }

    /// Number of tracked `vmCvar_t` records.
    pub fn tracked(&self) -> usize {
        self.records.len()
    }
}
