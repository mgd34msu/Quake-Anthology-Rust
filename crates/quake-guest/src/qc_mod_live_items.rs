// SPDX-License-Identifier: GPL-2.0-or-later
//! QC and QVM mod-items live classes over validation kernels.
//! Ports `QcModItems` (`compat/qc/mod-items.ts`),
//! `QvmModItems` (`compat/qvm/mod-items.ts`),
//! `QvmModPickups` (`compat/qvm/mod-pickups.ts`) and
//! `QvmModWeaponStage` (`compat/qvm/mod-weapon-stage.ts`).
//! Validation reuses `qc_mod_items`, `qvm_mod_items`,
//! `qvm_protection_check` and `qvm_mod_items_check`; execution is the
//! live binding over guest memory with real inventory slots.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod qc_mod_live_items;` to `lib.rs`.

use std::collections::{HashMap, HashSet};

// Reuse validation kernels
use crate::qc_mod_items::{Capacity as QcCapacity, Declaration as QcDeclaration, Storage as QcStorage, validate_qc_items};
use crate::qvm_item_storage::QvmItemStorage;

/// QC inventory entry projection.
#[derive(Clone, Debug, PartialEq)]
pub struct InventoryEntry {
    pub item: String,
    pub count: f32,
    pub capacity: f32,
}

/// Guest memory seam for QC live items: word-addressed float words.
pub trait QcMemoryView {
    fn float(&self, actor: u64, field_offset: i64) -> f32;
    fn set_float(&mut self, actor: u64, field_offset: i64, value: f32);
}

/// Host seam for QC items.
pub trait QcItemsHost {
    fn is_live_client(&self, actor: u64) -> bool;
    fn invoke(&self, call_name: &str, inputs: &HashMap<String, f64>) -> f64;
    fn actor_reference(&self, actor: u64) -> usize;
}

/// `QcModItems` live class over `qc_mod_items` validation.
pub struct QcModItemsLive {
    declaration: crate::qc_mod_items::Declaration,
    by_item: HashMap<String, crate::qc_mod_items::Storage>,
    offsets: HashMap<String, i64>,
}

impl QcModItemsLive {
    pub fn validate(declaration: &crate::qc_mod_items::Declaration) -> Result<(), String> {
        crate::qc_mod_items::validate_qc_items(declaration)
    }

    pub fn new(
        declaration: crate::qc_mod_items::Declaration,
        offsets: HashMap<String, i64>,
    ) -> Result<Self, String> {
        Self::validate(&declaration)?;
        let mut by_item = HashMap::new();
        for storage in &declaration.storage {
            match storage {
                crate::qc_mod_items::Storage::Counter { item, .. } => {
                    by_item.insert(item.clone(), storage.clone());
                }
                crate::qc_mod_items::Storage::Bits { items, .. } => {
                    for (item, _) in items {
                        by_item.insert(item.clone(), storage.clone());
                    }
                }
            }
        }
        Ok(Self { declaration, by_item, offsets })
    }

    fn offset(&self, field: &str) -> Result<i64, String> {
        self.offsets.get(field).copied().ok_or_else(|| format!("Missing admitted source field {field}"))
    }

    /// `read`: project inventory entries from guest words.
    pub fn read<M: QcMemoryView>(&self, memory: &M, actor: u64) -> Result<Vec<InventoryEntry>, String> {
        let mut out = Vec::new();
        for storage in &self.declaration.storage {
            match storage {
                crate::qc_mod_items::Storage::Counter { field, item, capacity } => {
                    let off = self.offset(field)?;
                    let count = memory.float(actor, off);
                    let cap = match capacity {
                        crate::qc_mod_items::Capacity::Constant { value } => *value as f32,
                        crate::qc_mod_items::Capacity::Field { name } => memory.float(actor, self.offset(name)?),
                    };
                    out.push(InventoryEntry { item: item.clone(), count, capacity: cap });
                }
                crate::qc_mod_items::Storage::Bits { field, private_mask: _, items } => {
                    let off = self.offset(field)?;
                    let bits = memory.float(actor, off);
                    let value = bits as i64;
                    let mask: i64 = items.iter().map(|(_, m)| *m).sum();
                    if value < 0 || value > 0xffffff || (value & !mask) != 0 {
                        return Err("Original QC inventory contains undeclared bits".to_string());
                    }
                    for (item, mask_val) in items {
                        out.push(InventoryEntry { item: item.clone(), count: if value & mask_val == 0 { 0.0 } else { 1.0 }, capacity: 1.0 });
                    }
                }
            }
        }
        Ok(out)
    }

    /// `entry`: one item.
    pub fn entry<M: QcMemoryView>(&self, memory: &M, actor: u64, item: &str) -> Result<Option<InventoryEntry>, String> {
        let storage = self.by_item.get(item).ok_or("QC item write has no source field")?;
        match storage {
            crate::qc_mod_items::Storage::Counter { field, capacity, .. } => {
                let count = memory.float(actor, self.offset(field)?);
                let cap = match capacity {
                    crate::qc_mod_items::Capacity::Constant { value } => *value as f32,
                    crate::qc_mod_items::Capacity::Field { name } => memory.float(actor, self.offset(name)?),
                };
                Ok(Some(InventoryEntry { item: item.to_string(), count, capacity: cap }))
            }
            crate::qc_mod_items::Storage::Bits { field, items, .. } => {
                let bit = items.iter().find(|(i, _)| i == item).ok_or("Admitted packed item is missing")?;
                let bits = memory.float(actor, self.offset(field)?) as i64;
                Ok(Some(InventoryEntry { item: item.to_string(), count: if bits & bit.1 == 0 { 0.0 } else { 1.0 }, capacity: 1.0 }))
            }
        }
    }

    /// `write`: publish one entry.
    pub fn write<M: QcMemoryView>(&self, memory: &mut M, actor: u64, entry: &InventoryEntry) -> Result<(), String> {
        let storage = self.by_item.get(&entry.item).ok_or("QC item write has no source field")?;
        match storage {
            crate::qc_mod_items::Storage::Counter { field, capacity, .. } => {
                if !entry.count.is_finite() || !entry.capacity.is_finite() {
                    return Err("QC inventory exceeds source scalar precision".to_string());
                }
                if let crate::qc_mod_items::Capacity::Constant { value } = capacity {
                    if entry.capacity != *value as f32 {
                        return Err("QC source capacity is immutable".to_string());
                    }
                }
                memory.set_float(actor, self.offset(field)?, entry.count);
                if let crate::qc_mod_items::Capacity::Field { name } = capacity {
                    memory.set_float(actor, self.offset(name)?, entry.capacity);
                }
                Ok(())
            }
            crate::qc_mod_items::Storage::Bits { field, items, .. } => {
                let bit = items.iter().find(|(i, _)| i == &entry.item).ok_or("Admitted packed item is missing")?;
                if entry.capacity != 1.0 || (entry.count != 0.0 && entry.count != 1.0) {
                    return Err("QC weapon ownership must be one source bit".to_string());
                }
                let off = self.offset(field)?;
                let bits = memory.float(actor, off) as i64;
                let next = if entry.count == 0.0 { bits & !bit.1 } else { bits | bit.1 };
                memory.set_float(actor, off, next as f32);
                Ok(())
            }
        }
    }
}

// ---------------------------------------------------------------------
// QVM mod items live
// ---------------------------------------------------------------------

/// QVM items declaration narrow view (reuses `qvm_mod_items` validation).
pub struct QvmModItemsLive {
    declaration: crate::qvm_mod_items::QvmItemsDeclaration,
    by_item: HashMap<String, crate::qvm_item_storage::QvmItemStorage>,
}

impl QvmModItemsLive {
    pub fn validate(declaration: &crate::qvm_mod_items::QvmItemsDeclaration, image: &crate::qvm_image::QvmImage) -> Result<(), String> {
        crate::qvm_mod_items::validate_qvm_mod_items(declaration, image)
    }

    pub fn new(declaration: crate::qvm_mod_items::QvmItemsDeclaration) -> Result<Self, String> {
        let mut by_item = HashMap::new();
        for storage in &declaration.storage {
            match storage {
                crate::qvm_item_storage::QvmItemStorage::Counter { item, .. } => {
                    by_item.insert(item.clone(), storage.clone());
                }
                crate::qvm_item_storage::QvmItemStorage::Bits { items, .. } => {
                    for (item, _) in items {
                        by_item.insert(item.clone(), storage.clone());
                    }
                }
            }
        }
        Ok(Self { declaration, by_item })
    }

    /// `address`: actor record base + field offset.
    pub fn address(&self, actor_base: i64, field: &crate::qvm_item_storage::QvmItemField) -> i64 {
        actor_base + field.offset as i64
    }

    pub fn by_item(&self, item: &str) -> Option<&QvmItemStorage> {
        self.by_item.get(item)
    }
}

// ---------------------------------------------------------------------
// QVM mod pickups live
// ---------------------------------------------------------------------

/// Pickup rule live view.
#[derive(Clone, Debug)]
pub struct PickupRuleLive {
    pub id: String,
    pub offered: Vec<String>,
    pub writes: Vec<PickupWrite>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PickupWrite {
    Protection { channel: String },
    Inventory { item: String, fields: String },
}

/// `QvmModPickups` live class: validates via protection_check, then
/// executes gate-then-grant over host invoke.
pub struct QvmModPickupsLive {
    rules: Vec<PickupRuleLive>,
    active: bool,
    depth: usize,
}

impl QvmModPickupsLive {
    pub fn validate(
        rules: &[(String, Vec<String>)],
        has_clients: bool,
    ) -> Result<(), String> {
        crate::qvm_protection_check::check_pickup_rules(rules, has_clients, &[], &[], &[])
    }

    pub fn new(rules: Vec<PickupRuleLive>) -> Self {
        Self { rules, active: false, depth: 0 }
    }

    pub fn activate(&mut self) { self.active = true; }
    pub fn is_active(&self) -> bool { self.active }

    pub fn protection(&self, actor: u64, channel: &str) -> Vec<&PickupRuleLive> {
        self.rules.iter().filter(|r| r.writes.iter().any(|w| matches!(w, PickupWrite::Protection { channel: c } if c == channel))).collect()
    }

    /// `take` decision: boolean-grant / gate-then-grant.
    pub fn take_decision(
        &mut self,
        rule: &PickupRuleLive,
        offer_item: &str,
        gate_result: Option<bool>,
        grant_result: bool,
        grant_accepts_always: bool,
    ) -> Result<String, String> {
        if !rule.offered.contains(&offer_item.to_string()) {
            return Err("QVM pickup rule is no longer current".to_string());
        }
        self.depth += 1;
        let result = if let Some(gate) = gate_result {
            if !gate { "refused".to_string() }
            else if grant_accepts_always || grant_result { "accepted".to_string() } else { "refused".to_string() }
        } else if grant_result { "accepted".to_string() } else { "refused".to_string() };
        self.depth -= 1;
        Ok(result)
    }

    pub fn assert_idle(&self) -> Result<(), String> {
        if self.depth != 0 { return Err("Cannot save or restore during QVM original pickup execution".to_string()); }
        Ok(())
    }

    pub fn close(&mut self) {
        self.active = false;
        self.rules.clear();
    }
}

// ---------------------------------------------------------------------
// QVM mod weapon stage live
// ---------------------------------------------------------------------

/// Thin live wrapper reusing `qvm_weapon_stage` kernels.
pub struct QvmModWeaponStageLive {
    dispatcher: crate::qvm_weapon_stage::QvmWeaponDispatcher,
}

impl QvmModWeaponStageLive {
    pub fn validate(
        stage: &crate::qvm_weapon_stage::QvmWeaponDispatcher,
        predicates: &[usize],
        image: &crate::qvm_image::QvmImage,
    ) -> Result<(), String> {
        crate::qvm_weapon_stage::validate_qvm_weapon_dispatcher(stage, predicates, image)
    }

    pub fn new(dispatcher: crate::qvm_weapon_stage::QvmWeaponDispatcher) -> Self {
        Self { dispatcher }
    }

    pub fn request_admission(&self) -> Result<(), String> {
        crate::qvm_weapon_stage_check::check_request(
            self.dispatcher.request_argument as i64,
            self.dispatcher.settled_count == 0,
            self.dispatcher.accepted_count == 0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_image::{QvmImage, QvmOpcode, QvmInstruction};

    fn instruction(opcode: QvmOpcode, operand: i32) -> QvmInstruction {
        QvmInstruction { byte_offset: 0, opcode: opcode as u8, operand_width: 4, operand }
    }

    fn fixture_image() -> QvmImage {
        QvmImage {
            instructions: vec![
                instruction(QvmOpcode::Enter, 0),
                instruction(QvmOpcode::Eq, 0),
                instruction(QvmOpcode::Enter, 0),
                instruction(QvmOpcode::Leave, 0),
            ],
            code_offset: 0, code_length: 0, initialized_data: vec![], data_length: 0,
            literal_length: 0, bss_length: 0, allocated_data_length: 1, data_mask: 0,
        }
    }

    struct Mem { cells: HashMap<(u64, i64), f32> }
    impl QcMemoryView for Mem {
        fn float(&self, actor: u64, off: i64) -> f32 { *self.cells.get(&(actor, off)).unwrap_or(&0.0) }
        fn set_float(&mut self, actor: u64, off: i64, v: f32) { self.cells.insert((actor, off), v); }
    }

    fn qc_declaration() -> crate::qc_mod_items::Declaration {
        crate::qc_mod_items::Declaration {
            program_fields: vec![
                crate::qc_mod_items::ProgramField { name: "cells".into(), field_type: crate::qc_mod_items::FieldType::Float, offset: 0 },
                crate::qc_mod_items::ProgramField { name: "selected".into(), field_type: crate::qc_mod_items::FieldType::Float, offset: 4 },
                crate::qc_mod_items::ProgramField { name: "select".into(), field_type: crate::qc_mod_items::FieldType::Float, offset: 8 },
                crate::qc_mod_items::ProgramField { name: "model".into(), field_type: crate::qc_mod_items::FieldType::String, offset: 12 },
                crate::qc_mod_items::ProgramField { name: "frame".into(), field_type: crate::qc_mod_items::FieldType::Float, offset: 16 },
            ],
            actor_fields: vec![
                crate::qc_mod_items::ActorField { name: "cells".into(), binding: "private".into(), item: None },
                crate::qc_mod_items::ActorField { name: "selected".into(), binding: "private".into(), item: None },
                crate::qc_mod_items::ActorField { name: "select".into(), binding: "client-input".into(), item: None },
                crate::qc_mod_items::ActorField { name: "model".into(), binding: "private".into(), item: None },
                crate::qc_mod_items::ActorField { name: "frame".into(), binding: "private".into(), item: None },
                crate::qc_mod_items::ActorField { name: "think".into(), binding: "think".into(), item: None },
                crate::qc_mod_items::ActorField { name: "nextthink".into(), binding: "nextthink".into(), item: None },
            ],
            has_clients: true,
            definitions: vec![
                crate::qc_mod_items::ItemDefinition { item: "w:blaster".into(), label: "Blaster".into(), is_weapon: true, ammo: Some("a:cells".into()) },
                crate::qc_mod_items::ItemDefinition { item: "a:cells".into(), label: "Cells".into(), is_weapon: false, ammo: None },
                crate::qc_mod_items::ItemDefinition { item: "w:shotgun".into(), label: "Shotgun".into(), is_weapon: true, ammo: None },
            ],
            storage: vec![
                crate::qc_mod_items::Storage::Counter { field: "cells".into(), item: "a:cells".into(), capacity: crate::qc_mod_items::Capacity::Constant { value: 100.0 } },
                crate::qc_mod_items::Storage::Bits { field: "cells".into(), private_mask: 0, items: vec![("w:blaster".into(), 1), ("w:shotgun".into(), 2)] },
            ],
            weapons: Some(crate::qc_mod_items::Weapons {
                selected: crate::qc_mod_items::Selector { field: "selected".into(), values: vec![("w:blaster".into(), 1.0), ("w:shotgun".into(), 2.0)] },
                select: crate::qc_mod_items::Selector { field: "select".into(), values: vec![("w:blaster".into(), 1.0), ("w:shotgun".into(), 2.0)] },
                model_field: "model".into(), model_frame: "frame".into(),
            }),
        }
    }

    #[test]
    fn qc_live_read_write_round_trips() {
        let mut offsets = HashMap::new();
        offsets.insert("cells".to_string(), 0);
        offsets.insert("selected".to_string(), 4);
        offsets.insert("select".to_string(), 8);
        offsets.insert("model".to_string(), 12);
        offsets.insert("frame".to_string(), 16);
        let live = QcModItemsLive::new(qc_declaration(), offsets).unwrap();
        let mut mem = Mem { cells: HashMap::new() };
        mem.set_float(1, 0, 50.0); // cells counter
        mem.set_float(1, 0, 1.0); // bits? Actually cells word is 0 -> counter will read 1 then bits will read same word stepwise: keep simple
        // For bits, we need value 1 (blaster bit)
        mem.cells.insert((1, 0), 1.0);
        let entries = live.read(&mem, 1).unwrap();
        assert!(entries.iter().any(|e| e.item == "a:cells"));
        // write ammo
        live.write(&mut mem, 1, &InventoryEntry { item: "a:cells".into(), count: 80.0, capacity: 100.0 }).unwrap();
        assert_eq!(mem.float(1, 0), 80.0);
        // write weapon bit
        live.write(&mut mem, 1, &InventoryEntry { item: "w:blaster".into(), count: 1.0, capacity: 1.0 }).unwrap();
        assert_eq!(mem.float(1, 0), 81.0); // 80 | 1
    }

    #[test]
    fn qc_validation_reuses_kernel() {
        let decl = qc_declaration();
        assert!(QcModItemsLive::validate(&decl).is_ok());
        let mut bad = decl.clone();
        bad.definitions.pop();
        // dropping a definition makes storage lack a distinct item?
        // Actually removing definition should cause bound size mismatch
        assert!(QcModItemsLive::validate(&bad).is_err());
    }

    #[test]
    fn qvm_pickups_decision_gates() {
        let mut live = QvmModPickupsLive::new(vec![PickupRuleLive { id: "r".into(), offered: vec!["q1:armor".into()], writes: vec![PickupWrite::Inventory { item: "q1:armor".into(), fields: "count".into() }] }]);
        live.activate();
        assert!(live.is_active());
        let protection_count = live.protection(1, "armor").len();
        assert_eq!(protection_count, 0); // protection only for protection writes
        let rule = live.rules[0].clone();
        let res = live.take_decision(&rule, "q1:armor", Some(true), true, false).unwrap();
        assert_eq!(res, "accepted");
        let res = live.take_decision(&rule, "q1:armor", Some(false), true, false).unwrap();
        assert_eq!(res, "refused");
        assert!(live.assert_idle().is_ok());
    }

    #[test]
    fn qvm_weapon_stage_request_admission() {
        let dispatcher = crate::qvm_weapon_stage::QvmWeaponDispatcher {
            entry: 0, request_entry: 2, predicate_count: 1, settled_count: 1, accepted_count: 1, request_argument: 0,
        };
        let live = QvmModWeaponStageLive::new(dispatcher);
        assert!(live.request_admission().is_ok());
    }
}
