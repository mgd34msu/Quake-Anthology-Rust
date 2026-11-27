// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod item validation.
//! Port of `src/compat/qvm/mod-items.ts` (`validateQvmModItems`): source
//! item definitions, storage admission, client record field checks, and
//! the original weapon stage validation from
//! `src/compat/qvm/mod-weapon-stage.ts`.

use crate::qvm_image::QvmImage;
use crate::qvm_item_storage::{validate_qvm_item_storage, QvmItemField, QvmItemStorage};
use std::collections::HashSet;

/// Canonical record field (for overlap checks).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanonicalField {
    pub binding: String,
    pub offset: i32,
    pub byte_length: i32,
}

/// Declared actor record with canonical fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemActorRecord {
    pub id: String,
    pub stride: i32,
    pub fields: Vec<CanonicalField>,
}

/// Source item definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemDefinition {
    pub item: String,
    pub kind: String,
    pub ammo: Option<String>,
}

/// Weapon pointer view (dispatcher/continuation actor, movement projection).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponPointer {
    pub record: String,
    pub argument_index: Option<i64>,
    pub address: Option<i64>,
    pub indirections: Vec<i64>,
    pub offset: i64,
}

/// Weapon source-state predicate view.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponTest {
    pub field: QvmItemField,
    pub value: i64,
    pub mask: Option<i64>,
}

/// Original weapon stage declaration (`QvmWeaponStage` narrow view).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponStage {
    pub dispatcher_entry: usize,
    pub request_entry: usize,
    pub dispatcher_actor: QvmWeaponPointer,
    pub predicates: Vec<usize>,
    pub settled: Vec<QvmWeaponTest>,
    pub selection_field: QvmItemField,
    pub selection_values: Vec<(i64, String)>,
    pub request_argument: i32,
    pub accepted: Vec<QvmWeaponTest>,
    pub continuation_entry: usize,
    pub continuation_actor: QvmWeaponPointer,
    pub continuation_instruction: usize,
    pub original_taken: bool,
    pub when: Vec<QvmWeaponTest>,
    pub continuation_predicates: Vec<usize>,
    pub movement: QvmWeaponPointer,
    pub byte_length: i64,
    pub minimum: i64,
    pub maximum: i64,
    pub view_height: QvmItemField,
    pub ground: QvmItemField,
    pub calls: Vec<(usize, usize)>,
    pub input_entry: usize,
    pub input_matches: usize,
    pub input_movement_slice: bool,
    pub input_after: bool,
    pub clock: QvmItemField,
}

/// Narrow declaration view for item validation.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmItemsDeclaration {
    pub actor_records: Vec<ItemActorRecord>,
    pub client_records: Vec<String>,
    pub definitions: Vec<ItemDefinition>,
    pub storage: Vec<QvmItemStorage>,
    /// Original weapon stage, required when weapon items are defined.
    pub weapon_stage: Option<QvmWeaponStage>,
}

fn field_length(field: &CanonicalField) -> i32 {
    if field.binding == "private" {
        field.byte_length
    } else if [
        "origin",
        "velocity",
        "angles",
        "bounds-min",
        "bounds-max",
        "constant-vector",
    ]
    .contains(&field.binding.as_str())
    {
        12
    } else {
        4
    }
}

fn as_check_pointer(pointer: &QvmWeaponPointer) -> crate::qvm_mod_items_check::WeaponPointer {
    crate::qvm_mod_items_check::WeaponPointer {
        record: pointer.record.clone(),
        argument_index: pointer.argument_index,
        address: pointer.address,
        indirections: pointer.indirections.clone(),
        offset: pointer.offset,
    }
}

/// Original weapon stage validation: dispatcher and continuation
/// kernels, pointer ABI, projection layout, view fields, predicate
/// shapes, selection agreement, input admission, and ammo storage.
fn validate_weapon_stage(
    stage: &QvmWeaponStage,
    definitions: &[ItemDefinition],
    declaration: &QvmItemsDeclaration,
    image: &QvmImage,
) -> Result<(), String> {
    use crate::qvm_mod_items_check as check;
    use crate::qvm_weapon_stage;
    let dispatcher = qvm_weapon_stage::QvmWeaponDispatcher {
        entry: stage.dispatcher_entry,
        request_entry: stage.request_entry,
        predicate_count: stage.predicates.len(),
        settled_count: stage.settled.len(),
        accepted_count: stage.accepted.len(),
        request_argument: stage.request_argument,
    };
    qvm_weapon_stage::validate_qvm_weapon_dispatcher(&dispatcher, &stage.predicates, image)?;
    qvm_weapon_stage::validate_qvm_weapon_continuation(
        stage.continuation_entry,
        stage.continuation_instruction,
        stage.original_taken,
        stage.when.len(),
        &stage.continuation_predicates,
        &stage.calls,
        stage.dispatcher_entry,
        image,
    )?;
    let data_end = image.initialized_data.len() as i64 + image.bss_length as i64;
    check::check_weapon_pointer(
        &as_check_pointer(&stage.dispatcher_actor),
        &declaration.client_records,
        data_end,
    )?;
    check::check_weapon_pointer(
        &as_check_pointer(&stage.continuation_actor),
        &declaration.client_records,
        data_end,
    )?;
    check::check_weapon_pointer(
        &as_check_pointer(&stage.movement),
        &declaration.client_records,
        data_end,
    )?;
    check::check_projection(stage.byte_length, stage.minimum, stage.maximum)?;
    check::check_input(
        image,
        stage.input_entry,
        stage.input_matches,
        stage.input_movement_slice,
        stage.input_after,
    )?;
    // View fields must be valid admitted record storage.
    let view = |field: &QvmItemField| {
        let record = declaration
            .actor_records
            .iter()
            .find(|record| record.id == field.record);
        match record {
            Some(record)
                if declaration.client_records.contains(&record.id)
                    && field.offset >= 0
                    && field.offset % 4 == 0
                    && field.offset + 4 <= record.stride =>
            {
                Ok(())
            }
            _ => Err("Invalid QVM item source field".to_string()),
        }
    };
    view(&stage.selection_field)?;
    view(&stage.clock)?;
    view(&stage.view_height)?;
    view(&stage.ground)?;
    for test in stage
        .settled
        .iter()
        .chain(stage.accepted.iter())
        .chain(stage.when.iter())
    {
        view(&test.field)?;
        check::check_predicate(test.value, test.mask)?;
    }
    let weapon_items: Vec<String> = definitions
        .iter()
        .filter(|definition| definition.kind == "weapon")
        .map(|definition| definition.item.clone())
        .collect();
    let selection_items: Vec<String> = stage
        .selection_values
        .iter()
        .map(|(_, item)| item.clone())
        .collect();
    check::check_selection(&selection_items, &weapon_items)?;
    // Selection values must be distinct integers >= 1.
    let mut values = std::collections::HashSet::new();
    for (value, _) in &stage.selection_values {
        if *value < 1 || *value > 2147483647 || !values.insert(*value) {
            return Err("QVM weapon selection differs from its admitted definitions".to_string());
        }
    }
    for definition in definitions {
        if definition.kind == "weapon" {
            if let Some(ammo) = &definition.ammo {
                if !definitions.iter().any(|other| other.item == *ammo) {
                    return Err("QVM weapon ammo lacks its source storage".to_string());
                }
            }
        }
    }
    Ok(())
}

/// `validateQvmModItems`.
pub fn validate_qvm_mod_items(
    declaration: &QvmItemsDeclaration,
    image: &QvmImage,
) -> Result<(), String> {
    if declaration.client_records.is_empty() || declaration.definitions.is_empty() {
        return Err("QVM items require source client admission".to_string());
    }
    let mut definitions = HashSet::new();
    for definition in &declaration.definitions {
        if !definitions.insert(definition.item.clone()) {
            return Err("Duplicate QVM source item definition".to_string());
        }
    }
    let mut occupied: std::collections::HashMap<String, String> = Default::default();
    let mut field = |source: &QvmItemField, usage: Option<&str>| {
        let usage = usage.unwrap_or("storage");
        let record = declaration
            .actor_records
            .iter()
            .find(|record| record.id == source.record);
        let Some(record) = record else {
            return Err("Invalid QVM item source field".to_string());
        };
        if !declaration.client_records.contains(&record.id) {
            return Err("Invalid QVM item source field".to_string());
        }
        if source.offset < 0 || source.offset % 4 != 0 || source.offset + 4 > record.stride {
            return Err("Invalid QVM item source field".to_string());
        }
        let key = format!("{}:{}", source.record, source.offset);
        if let Some(previous) = occupied.get(&key) {
            if !(*previous == usage && usage == "capacity") {
                return Err("Invalid QVM item source field".to_string());
            }
        }
        occupied.insert(key, usage.to_string());
        for value in &record.fields {
            let length = field_length(value);
            if value.offset < source.offset + 4
                && source.offset < value.offset + length
                && value.binding != "private"
                && value.binding != "constant"
            {
                return Err(
                    "QVM item field overlaps another canonical source projection".to_string(),
                );
            }
        }
        Ok(())
    };
    validate_qvm_item_storage(
        &declaration.storage,
        &declaration
            .definitions
            .iter()
            .map(|d| d.item.clone())
            .collect(),
        image,
        &mut field,
    )?;
    let weapons = declaration
        .definitions
        .iter()
        .filter(|definition| definition.kind == "weapon")
        .count();
    if (weapons == 0) == declaration.weapon_stage.is_some() {
        return Err("QVM weapon items require an original source consumer".to_string());
    }
    if let Some(stage) = &declaration.weapon_stage {
        validate_weapon_stage(stage, &declaration.definitions, declaration, image)?;
    }
    Ok(())
}
