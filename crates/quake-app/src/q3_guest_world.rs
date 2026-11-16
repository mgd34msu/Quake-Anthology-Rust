// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 guest area portal references.
//! Port of `Q3GuestWorld` in
//! `src/app/bootstrap/simulation/q3/guest-world.ts`: the foreign
//! reference ledger plus the native Q3 clip-model portal matrix
//! (ground truth when `nativeQ3ClipModels()` is present). Native
//! checkpoints carry no `kind` field (`version`/`floodValid`/
//! `noAreas`/`areas`/`portals`); restore rebuilds the ledger from
//! the portal matrix. The native world itself (BSP clip models)
//! stays behind the [`NativeGuestPortalWorld`] seam.

use std::collections::HashMap;

use quake_persistence::save_value::{SaveFormatError, SaveReader};
use serde_json::{json, Value};

/// Portal shown in a foreign world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuestAreaPortal {
    pub portal: i32,
    pub other_area: i32,
}

/// Foreign area-portal topology.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestArea {
    pub first: usize,
    pub count: usize,
    pub portals: Vec<GuestAreaPortal>,
}

/// Foreign area table handed to the guest world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestAreaTable {
    pub kind: &'static str,
    pub areas: Vec<GuestArea>,
}

/// Native Q3 clip-model portal world (`nativeQ3ClipModels().world`):
/// the BSP portal matrix is ground truth; checkpoints carry no
/// `kind` field.
pub trait NativeGuestPortalWorld {
    fn capture_portal_checkpoint(&self) -> Value;
    fn restore_portal_checkpoint(&mut self, value: &Value) -> Result<(), String>;
}

/// Q3 guest world reference ledger.
pub struct Q3GuestWorld<'a> {
    table: &'a GuestAreaTable,
    adjust: &'a dyn Fn(i32, i32, bool),
    contribution: &'a dyn Fn(i32, i32),
    references: HashMap<String, i64>,
}

impl<'a> Q3GuestWorld<'a> {
    pub fn new(
        table: &'a GuestAreaTable,
        adjust: &'a dyn Fn(i32, i32, bool),
        contribution: &'a dyn Fn(i32, i32),
    ) -> Self {
        Q3GuestWorld {
            table,
            adjust,
            contribution,
            references: HashMap::new(),
        }
    }

    fn pair_key(first: i32, second: i32) -> String {
        format!("{}:{}", first.min(second), first.max(second))
    }

    pub fn adjust_area_portal_state(&mut self, first: i32, second: i32, open: bool) {
        if first < 0 || second < 0 || first == second {
            return;
        }
        if self.table.kind == "q1-bsp" {
            return;
        }
        let key = Self::pair_key(first, second);
        let previous = self.references.get(&key).copied().unwrap_or(0);
        let count = previous + if open { 1 } else { -1 };
        if count < 0 {
            panic!("Guest area portal reference underflow");
        }
        if self.table.kind == "q3-bsp" {
            (self.adjust)(first, second, open);
            self.references.insert(key, count);
            return;
        }
        let first_in_range = (first as usize) < self.table.areas.len();
        let second_in_range = (second as usize) < self.table.areas.len();
        if !first_in_range || !second_in_range {
            panic!("Guest area pair is outside the selected map");
        }
        self.references.insert(key, count);
        let area = &self.table.areas[first as usize];
        for portal in &area.portals {
            if portal.other_area == second {
                (self.contribution)(portal.portal, if open { 1 } else { -1 });
            }
        }
    }

    pub fn capture_portal_checkpoint(&self) -> Value {
        json!({
            "kind": self.table.kind,
            "references": self
                .references
                .iter()
                .map(|(pair, count)| json!({"pair": pair, "count": count}))
                .collect::<Vec<_>>(),
        })
    }

    /// `capturePortalCheckpoint` with the native leg: when native
    /// clip models are present they are ground truth; otherwise
    /// the foreign reference ledger is captured.
    pub fn capture_portal_checkpoint_with_native(
        &self,
        native: Option<&dyn NativeGuestPortalWorld>,
    ) -> Value {
        if let Some(native) = native {
            return native.capture_portal_checkpoint();
        }
        self.capture_portal_checkpoint()
    }

    pub fn close(&mut self) {
        let pairs: Vec<String> = self.references.keys().cloned().collect();
        for pair in pairs {
            let Some((left, right)) = pair.split_once(':') else {
                panic!("Invalid retained portal pair");
            };
            let (Ok(first), Ok(second)) = (left.parse::<i32>(), right.parse::<i32>()) else {
                panic!("Invalid retained portal pair");
            };
            let count = self.references.get(&pair).copied().unwrap_or(0);
            for _ in 0..count {
                self.adjust_area_portal_state(first, second, false);
            }
        }
        self.references.clear();
    }

    pub fn restore_portal_checkpoint(&mut self, value: &Value) -> Result<(), SaveFormatError> {
        let reader = SaveReader::with_path(value, "q3.guest.foreign-portals");
        if reader.raw().is_none() {
            return Ok(());
        }
        reader.field("kind")?.literal_string(self.table.kind)?;
        let entries = reader.field("references")?.list(|entry| {
            let pair = entry.field("pair")?.string()?;
            let count = entry.field("count")?.integer(0)?;
            let Some((left, right)) = pair.split_once(':') else {
                return entry.fail("Invalid guest portal reference");
            };
            let (Ok(first), Ok(second)) = (left.parse::<i32>(), right.parse::<i32>()) else {
                return entry.fail("Invalid guest portal pair");
            };
            if first < 0 || second < 0 || first >= second {
                return entry.fail("Invalid guest portal pair");
            }
            if self.table.kind == "q1-bsp"
                || (self.table.kind == "q2-bsp"
                    && ((first as usize) >= self.table.areas.len()
                        || (second as usize) >= self.table.areas.len()))
            {
                return entry.fail("Guest portal checkpoint belongs to another area table");
            }
            Ok((pair, count, first, second))
        })?;
        self.close();
        for (pair, count, first, second) in entries {
            for _ in 0..count {
                self.adjust_area_portal_state(first, second, true);
            }
            if count == 0 {
                self.references.insert(pair, 0);
            }
        }
        Ok(())
    }

    /// `restorePortalCheckpoint` with the native leg: a checkpoint
    /// with no `kind` field and a native world present restores the
    /// native matrix (ground truth) and rebuilds the reference
    /// ledger from the portal matrix (`portals[first * areas +
    /// second]`); anything else takes the foreign ledger path.
    /// Missing matrix entries count as zero, like the TS
    /// `?? 0` fallback.
    pub fn restore_portal_checkpoint_with_native(
        &mut self,
        value: &Value,
        native: Option<&mut dyn NativeGuestPortalWorld>,
    ) -> Result<(), String> {
        let has_kind = value.get("kind").is_some_and(|kind| !kind.is_null());
        if !has_kind {
            if let Some(native) = native {
                self.close();
                native.restore_portal_checkpoint(value)?;
                let areas = value
                    .get("areas")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0);
                let portals: Vec<i64> = value
                    .get("portals")
                    .and_then(Value::as_array)
                    .map(|portals| {
                        portals
                            .iter()
                            .map(|portal| portal.as_i64().unwrap_or(0))
                            .collect()
                    })
                    .unwrap_or_default();
                for first in 0..areas {
                    for second in (first + 1)..areas {
                        let count = portals
                            .get(first * areas + second)
                            .copied()
                            .unwrap_or(0);
                        if count > 0 {
                            self.references
                                .insert(format!("{first}:{second}"), count);
                        }
                    }
                }
                return Ok(());
            }
        }
        self.restore_portal_checkpoint(value)
            .map_err(|error| error.to_string())
    }
}

/// Q3 guest slot lifecycle gates from `q3/guest-records.ts`.
#[derive(Clone, Debug, Default)]
pub struct Q3GuestSlots {
    occupied: std::collections::HashMap<i32, u32>,
    foreign: std::collections::HashSet<i32>,
    retired: std::collections::HashSet<i32>,
}

impl Q3GuestSlots {
    pub fn new() -> Self {
        Self::default()
    }

    /// Actor slots must be within the shared entity range.
    pub fn slot_valid(slot: i32) -> bool {
        slot >= 0 && slot < 1022
    }

    /// Borrow a slot for an actor id.
    pub fn borrow(&mut self, slot: i32, actor: u32) -> Result<(), String> {
        if !Self::slot_valid(slot) {
            return Err("Q3 world and none slots cannot own shared actors".to_string());
        }
        if self.retired.contains(&slot) {
            return Err("Q3 input client is retiring".to_string());
        }
        if self.occupied.contains_key(&slot) {
            return Err("Q3 guest slot is occupied".to_string());
        }
        self.occupied.insert(slot, actor);
        Ok(())
    }

    /// Register a foreign proxy actor.
    pub fn register_foreign(&mut self, slot: i32, actor: u32, provider: &str) -> Result<(), String> {
        if !Self::slot_valid(slot) || self.retired.contains(&slot) {
            return Err("Q3 foreign proxy slot cannot own a shared actor".to_string());
        }
        if self.occupied.contains_key(&slot) {
            return Err("Q3 foreign proxy slot is occupied".to_string());
        }
        let _ = provider;
        self.occupied.insert(slot, actor);
        self.foreign.insert(slot);
        Ok(())
    }

    /// Retire an input client slot.
    pub fn retire_input(&mut self, slot: i32) {
        self.retired.insert(slot);
        self.occupied.remove(&slot);
        self.foreign.remove(&slot);
    }

    pub fn finish_input(&mut self, slot: i32) {
        self.retired.remove(&slot);
    }

    pub fn is_retired(&self, slot: i32) -> bool {
        self.retired.contains(&slot)
    }

    pub fn actor(&self, slot: i32) -> Option<u32> {
        self.occupied.get(&slot).copied()
    }

    pub fn foreign(&self, slot: i32) -> bool {
        self.foreign.contains(&slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> GuestAreaTable {
        GuestAreaTable {
            kind: "q2-bsp",
            areas: vec![
                GuestArea {
                    first: 0,
                    count: 1,
                    portals: vec![GuestAreaPortal { portal: 7, other_area: 1 }],
                },
                GuestArea {
                    first: 1,
                    count: 1,
                    portals: vec![GuestAreaPortal { portal: 7, other_area: 0 }],
                },
            ],
        }
    }

    #[test]
    #[should_panic(expected = "Guest area pair is outside the selected map")]
    fn out_of_range_first_area_is_rejected_before_indexing() {
        let table = table();
        let adjust = |_first: i32, _second: i32, _open: bool| {};
        let contribution = |_portal: i32, _delta: i32| {};
        let mut guest = Q3GuestWorld::new(&table, &adjust, &contribution);
        guest.adjust_area_portal_state(99, 0, true);
    }

    #[test]
    fn reference_ledger_and_restore() {
        let table = table();
        let adjust = |_first: i32, _second: i32, _open: bool| {};
        let contributions: std::cell::RefCell<Vec<(i32, i32)>> = std::cell::RefCell::new(Vec::new());
        let contribution = |portal: i32, delta: i32| contributions.borrow_mut().push((portal, delta));
        let mut guest = Q3GuestWorld::new(&table, &adjust, &contribution);
        guest.adjust_area_portal_state(1, 0, true);
        assert_eq!(contributions.borrow().as_slice(), [(7, 1)]);
        let checkpoint = guest.capture_portal_checkpoint();
        guest.close();
        assert_eq!(contributions.borrow().as_slice(), [(7, 1), (7, -1)]);
        guest.restore_portal_checkpoint(&checkpoint).unwrap();
        assert_eq!(contributions.borrow().as_slice(), [(7, 1), (7, -1), (7, 1)]);
    }

    #[test]
    fn slot_lifecycle_gates() {
        let mut slots = Q3GuestSlots::new();
        assert!(Q3GuestSlots::slot_valid(0));
        assert!(Q3GuestSlots::slot_valid(1021));
        assert!(!Q3GuestSlots::slot_valid(1022));
        assert!(!Q3GuestSlots::slot_valid(-1));
        assert!(slots.borrow(1, 9).is_ok());
        assert!(slots.borrow(1, 8).is_err());
        assert_eq!(slots.actor(1), Some(9));
        assert!(slots.register_foreign(2, 10, "p").is_ok());
        assert!(slots.foreign(2));
        slots.retire_input(1);
        assert!(slots.is_retired(1));
        assert_eq!(slots.actor(1), None);
        slots.finish_input(1);
        assert!(!slots.is_retired(1));
    }
}
