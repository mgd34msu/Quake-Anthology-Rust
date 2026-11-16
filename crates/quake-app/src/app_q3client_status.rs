// NEEDS-LIB-REGISTRATION: pub mod app_q3client_status; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 cgame status cvar view.
//! Port of `src/app/bootstrap/q3-client/status.ts`
//! (`effectiveStatusCvar`, `cgameStatusCvars`, `CgameStatusView`):
//! `cg_drawstatus` is masked to zero while the status view is hidden,
//! with a revision counter that invalidates the guest cache on any
//! source change. Value masking and revision exhaustion reuse the
//! [`crate::scores`] kernels; the trap-3/4 record tracking for the
//! frame-scoped refresh is owned here.

use std::collections::HashMap;

use quake_guest::qvm_cvar_syscalls::QvmCvarValue;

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

/// Install-frame revision state (`cgameStatusCvars` in TS).
#[derive(Clone, Debug)]
pub struct CgameStatusState {
    previous: Option<(QvmCvarValue, bool)>,
    revision: i64,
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
    pub fn read(&mut self, name: &str, value: Option<QvmCvarValue>, visible: bool) -> Result<Option<QvmCvarValue>, String> {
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
    /// `cg_drawstatus`; otherwise drop a stale record.
    pub fn observe(&mut self, pointer: i32, handle: Option<i32>, name: Option<&str>) {
        match name {
            Some(candidate) if candidate.to_lowercase() == STATUS_CVAR => {
                if let Some(handle) = handle {
                    self.records.insert(pointer, handle);
                }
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
