// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM primary inventory profile validation.
//! Port of the validation kernels in
//! `src/compat/qvm/primary-inventory-profile.ts`
//! (`readQvmPrimaryInventoryProfile`): private field bounds and
//! overlap, capacity stack BSS reservations, capacity-kind
//! checks, and player-record field offsets.

use std::collections::HashSet;

use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};
use crate::qvm_player_record::qvm_player_state_bytes;
use crate::qvm_regions::QvmRegionEvaluation;
use crate::qvm_user_command::QvmAbiProfile;

/// Capacity kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapacityKind {
    Constant,
    Global,
    Counter,
    Stack,
}

/// Private inventory field record placement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivateField {
    pub record: String,
    pub offset: i64,
}

/// `validateQvmItemStorage` private-field check: bound and overlap
/// tracking per `record:offset`, with capacity sharing allowed.
pub fn check_private_fields(
    fields: &[PrivateField],
    client_stride: usize,
    entity_stride: usize,
) -> Result<(), String> {
    let mut occupied: Vec<(String, i64, i64)> = Vec::new();
    for field in fields {
        let bytes = match field.record.as_str() {
            "client" => client_stride as i64,
            "entity" => entity_stride as i64,
            _ => 0,
        };
        let key = (field.record.clone(), field.offset);
        let previous = occupied
            .iter()
            .find(|(record, offset, _)| *record == key.0 && *offset == key.1);
        let overlaps = previous.is_some();
        if field.offset % 4 != 0
            || field.offset < 0
            || field.offset + 4 > bytes
            || overlaps
        {
            return Err("private inventory field is outside or overlaps its source record"
                .to_string());
        }
        occupied.push((key.0, key.1, field.offset));
    }
    Ok(())
}

/// `offset`: weapons/ammo fields in a public player record.
pub fn player_field_offset(name: &str, offset: i64, abi_profile: QvmAbiProfile) -> Result<i64, String> {
    let width = if name == "ammoOffset" { 64 } else { 4 };
    if offset % 4 != 0 || offset + width > qvm_player_state_bytes(abi_profile) as i64 {
        return Err("inventory field exceeds its aligned public player record".to_string());
    }
    Ok(offset)
}

/// Capacity stack BSS reservation check.
pub fn check_stack_reservation(
    kind: CapacityKind,
    start: i64,
    end: i64,
    data_end: usize,
    allocated: usize,
) -> Result<(), String> {
    if matches!(kind, CapacityKind::Counter | CapacityKind::Stack)
        && (start % 4 != 0
            || end % 4 != 0
            || start < data_end as i64
            || start >= end
            || end > allocated as i64)
    {
        return Err(
            "capacity stack must declare an aligned original BSS reservation for a source query"
                .to_string(),
        );
    }
    Ok(())
}

/// Constant capacity limit.
pub fn check_constant_limit(limit: i64) -> Result<i64, String> {
    if limit < 0 {
        return Err("source ammo capacity cannot be negative".to_string());
    }
    Ok(limit)
}

/// Global capacity word.
pub fn check_global_address(address: i64, allocated: usize) -> Result<i64, String> {
    if address < 0 || address % 4 != 0 || address + 4 > allocated as i64 {
        return Err("source capacity word is outside aligned module data".to_string());
    }
    Ok(address)
}

/// `constant` in `primary-inventory-profile.ts`: the instruction
/// must be an original `OP_CONST`.
pub fn constant_operand(image: &QvmImage, index: usize) -> Result<i32, String> {
    match image.instructions.get(index) {
        Some(instruction) if instruction.opcode == QvmOpcode::Const as u8 => {
            Ok(instruction.operand)
        }
        _ => Err("capacity operand must be an original OP_CONST".to_string()),
    }
}

/// One packed pointer override of a `source` capacity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapacityOverride {
    pub instruction: usize,
    pub value: i64,
    pub address: usize,
}

/// Item capacity (`QvmItemCapacity`): field, constant, or source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemCapacity {
    Field(PrivateField),
    Constant { value: i64 },
    Source { instruction: usize, overrides: Vec<CapacityOverride> },
}

/// One packed inventory bit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackedItem {
    pub item: String,
    pub mask: i64,
}

/// Item storage (`QvmItemStorage`): counter or packed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemStorage {
    Counter {
        field: PrivateField,
        item: String,
        capacity: ItemCapacity,
    },
    Packed {
        field: PrivateField,
        private_mask: i64,
        items: Vec<PackedItem>,
    },
}

impl ItemStorage {
    fn field(&self) -> &PrivateField {
        match self {
            ItemStorage::Counter { field, .. } => field,
            ItemStorage::Packed { field, .. } => field,
        }
    }

    fn items(&self) -> Vec<&str> {
        match self {
            ItemStorage::Counter { item, .. } => vec![item.as_str()],
            ItemStorage::Packed { items, .. } => {
                items.iter().map(|value| value.item.as_str()).collect()
            }
        }
    }

    fn capacity_field(&self) -> Option<&PrivateField> {
        match self {
            ItemStorage::Counter {
                capacity: ItemCapacity::Field(field),
                ..
            } => Some(field),
            _ => None,
        }
    }
}

/// Field usage for the private overlap tracker: `capacity`
/// fields may share a slot declared as capacity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldUsage {
    Storage,
    Capacity,
}

/// Private field with its usage (`validateQvmItemStorage` field
/// callback in `primary-inventory-profile.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivateFieldUsage {
    pub record: String,
    pub offset: i64,
    pub usage: FieldUsage,
}

/// Private-inventory field bounds with capacity sharing: a
/// duplicate slot is admitted only when the earlier occupancy
/// and the current use are both `capacity`.
pub fn check_private_field_usage(
    fields: &[PrivateFieldUsage],
    client_stride: usize,
    entity_stride: usize,
) -> Result<(), String> {
    let mut occupied: Vec<(String, i64, FieldUsage)> = Vec::new();
    for field in fields {
        let bytes = match field.record.as_str() {
            "client" => client_stride as i64,
            "entity" => entity_stride as i64,
            _ => 0,
        };
        let previous = occupied
            .iter()
            .find(|(record, offset, _)| *record == field.record && *offset == field.offset);
        let shared = previous.map_or(false, |(_, _, usage)| {
            *usage == FieldUsage::Capacity && field.usage == FieldUsage::Capacity
        });
        if field.offset < 0
            || field.offset % 4 != 0
            || field.offset + 4 > bytes
            || (previous.is_some() && !shared)
        {
            return Err(
                "private inventory field is outside or overlaps its source record".to_string(),
            );
        }
        occupied.push((field.record.clone(), field.offset, field.usage));
    }
    Ok(())
}

/// `validateQvmItemStorage` in `item-storage.ts`: every declared
/// item binds distinct storage; counter fields validate their
/// capacity; packed masks stay within `private_mask`.
pub fn validate_item_storage(
    storage: &[ItemStorage],
    items: &[&str],
    image: &QvmImage,
) -> Result<(), String> {
    let mut bound = HashSet::new();
    for value in storage {
        match value {
            ItemStorage::Counter {
                item, capacity, ..
            } => {
                if !items.contains(&item.as_str()) || !bound.insert(item.as_str()) {
                    return Err("QVM item lacks distinct declared storage".to_string());
                }
                match capacity {
                    ItemCapacity::Field(_) => {}
                    ItemCapacity::Constant { value } => {
                        if *value < -0x8000_0000 || *value > 0x7fff_ffff || *value < 0 {
                            return Err("QVM item capacity exceeds its source ABI".to_string());
                        }
                    }
                    ItemCapacity::Source {
                        instruction,
                        overrides,
                    } => {
                        if constant_operand(image, *instruction)? < 0 {
                            return Err(
                                "QVM item capacity is not its declared original constant"
                                    .to_string(),
                            );
                        }
                        for override_ in overrides {
                            if constant_operand(image, override_.instruction)? < 0 {
                                return Err(
                                    "QVM item capacity is not its declared original constant"
                                        .to_string(),
                                );
                            }
                            let extent = image.initialized_data.len() as i64 + image.bss_length as i64;
                            if override_.value < -0x8000_0000
                                || override_.value > 0x7fff_ffff
                                || override_.address % 4 != 0
                                || override_.address + 4 > extent as usize
                            {
                                return Err(
                                    "QVM capacity selector exceeds original source storage"
                                        .to_string(),
                                );
                            }
                        }
                    }
                }
            }
            ItemStorage::Packed {
                private_mask,
                items: packed,
                ..
            } => {
                if *private_mask < 0
                    || *private_mask > 0xffff_ffff
                    || packed.is_empty()
                {
                    return Err("Invalid QVM private inventory mask".to_string());
                }
                let mut mask = *private_mask;
                for value in packed {
                    if !items.contains(&value.item.as_str())
                        || !bound.insert(value.item.as_str())
                    {
                        return Err("QVM item lacks distinct declared storage".to_string());
                    }
                    if value.mask < 1
                        || value.mask > 0x8000_0000
                        || (value.mask & (value.mask - 1)) != 0
                        || (mask & value.mask) != 0
                    {
                        return Err("QVM packed item masks overlap".to_string());
                    }
                    mask |= value.mask;
                }
            }
        }
    }
    if bound.len() != items.len() {
        return Err("QVM item definition has no source storage".to_string());
    }
    Ok(())
}

/// Stack reservation as declared in the public capacity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapacityStack {
    pub start: i64,
    pub end: i64,
}

/// Public capacity kind (`capacity.kind` in
/// `primary-inventory-profile.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PublicCapacityKind {
    Constant,
    Global,
    Counter,
    Region,
}

/// Counter capacity: owner plus distinct helper entries and an
/// argument count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterCapacity {
    pub owner: usize,
    pub functions: Vec<usize>,
    pub argument_count: usize,
}

/// Region capacity: owner, region, argument and input counts.
#[derive(Clone, Debug, PartialEq)]
pub struct RegionCapacity {
    pub owner: usize,
    pub region: QvmRegionEvaluation,
    pub argument_count: usize,
    pub input_count: usize,
}

/// Public inventory profile (`QvmPublicInventoryProfile` shape:
/// offsets plus the validated capacity declaration).
#[derive(Clone, Debug, PartialEq)]
pub struct PublicInventoryProfile {
    pub abi_profile: QvmAbiProfile,
    pub weapons_offset: i64,
    pub ammo_offset: i64,
    pub kind: PublicCapacityKind,
    pub stack: Option<CapacityStack>,
}

/// Private inventory profile: qualified source records plus the
/// validated storage declarations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivateInventoryProfile {
    pub client_stride: i64,
    pub entity_stride: i64,
    pub storage_count: usize,
    pub field_count: usize,
}

/// `readQvmPrimaryInventoryProfile` private branch: `storage`
/// present requires the qualified primary source records and a
/// `qagame` ABI.
pub fn validate_private_primary_inventory(
    is_qagame: bool,
    client_stride: i64,
    entity_stride: i64,
    storage: &[ItemStorage],
    image: &QvmImage,
) -> Result<PrivateInventoryProfile, String> {
    if !is_qagame {
        return Err("primary inventory declarations require a qagame ABI".to_string());
    }
    let items: Vec<String> = storage
        .iter()
        .flat_map(|value| value.items())
        .map(String::from)
        .collect();
    let item_refs: Vec<&str> = items.iter().map(String::as_str).collect();
    validate_item_storage(storage, &item_refs, image)?;
    // Every storage field participates as `storage` usage and
    // every counter capacity field as `capacity` usage.
    let mut all = Vec::new();
    for value in storage {
        let field = value.field();
        all.push(PrivateFieldUsage {
            record: field.record.clone(),
            offset: field.offset,
            usage: FieldUsage::Storage,
        });
        if let Some(capacity_field) = value.capacity_field() {
            all.push(PrivateFieldUsage {
                record: capacity_field.record.clone(),
                offset: capacity_field.offset,
                usage: FieldUsage::Capacity,
            });
        }
    }
    check_private_field_usage(&all, client_stride as usize, entity_stride as usize)?;
    Ok(PrivateInventoryProfile {
        client_stride,
        entity_stride,
        storage_count: storage.len(),
        field_count: all.len(),
    })
}

/// `readQvmPrimaryInventoryProfile` public branch: stack
/// reservation gate plus the constant/global/counter/region
/// capacity gates and the weapons/ammo offsets.
#[allow(clippy::too_many_arguments)]
pub fn validate_public_primary_inventory(
    is_qagame: bool,
    abi_profile: QvmAbiProfile,
    image: &QvmImage,
    kind: PublicCapacityKind,
    stack: Option<CapacityStack>,
    constant_index: Option<usize>,
    global_address_index: Option<usize>,
    counter: Option<&CounterCapacity>,
    region_capacity: Option<&RegionCapacity>,
    weapons_offset: i64,
    ammo_offset: i64,
) -> Result<PublicInventoryProfile, String> {
    if !is_qagame {
        return Err("primary inventory declarations require a qagame ABI".to_string());
    }
    let data_end = (image.data_length + image.literal_length) as usize;
    let allocated = image.allocated_data_length as usize;
    if let Some(stack) = stack {
        let kind_ok = matches!(
            kind,
            PublicCapacityKind::Counter | PublicCapacityKind::Region
        );
        if !kind_ok
            || stack.start % 4 != 0
            || stack.end % 4 != 0
            || stack.start < data_end as i64
            || stack.start >= stack.end
            || stack.end > allocated as i64
        {
            return Err(
                "capacity stack must declare an aligned original BSS reservation for a source query"
                    .to_string(),
            );
        }
    }
    match kind {
        PublicCapacityKind::Constant => {
            let index = constant_index.ok_or_else(|| {
                "capacity operand must be an original OP_CONST".to_string()
            })?;
            let limit = constant_operand(image, index)?;
            check_constant_limit(limit as i64)?;
        }
        PublicCapacityKind::Global => {
            let index = global_address_index.ok_or_else(|| {
                "capacity operand must be an original OP_CONST".to_string()
            })?;
            check_global_address(constant_operand(image, index)? as i64, allocated)?;
        }
        PublicCapacityKind::Counter => {
            let counter = counter.ok_or_else(|| {
                "counter operation must include its entry and distinct helpers".to_string()
            })?;
            for entry in &counter.functions {
                if image
                    .instructions
                    .get(*entry)
                    .map_or(false, |instruction| instruction.opcode == QvmOpcode::Enter as u8)
                {
                    continue;
                }
                return Err("counter operation requires original function entries".to_string());
            }
            if !counter.functions.contains(&counter.owner)
                || counter.functions.len()
                    != counter
                        .functions
                        .iter()
                        .collect::<HashSet<_>>()
                        .len()
            {
                return Err(
                    "counter operation must include its entry and distinct helpers".to_string(),
                );
            }
            if counter.argument_count > QVM_MAX_PRIVATE_ARGUMENT_WORDS {
                return Err(
                    "counter arguments exceed the private source invocation".to_string(),
                );
            }
        }
        PublicCapacityKind::Region => {
            let capacity = region_capacity.ok_or_else(|| {
                "capacity arguments and live-ins differ from the original source frame".to_string()
            })?;
            let instructions = crate::qvm_primary_player::region_instructions(image);
            crate::qvm_regions::qualify_qvm_region_evaluation(
                &instructions,
                capacity.owner,
                &capacity.region,
                true,
            )?;
            if capacity.argument_count > QVM_MAX_PRIVATE_ARGUMENT_WORDS
                || capacity.input_count != capacity.region.inputs.len()
            {
                return Err(
                    "capacity arguments and live-ins differ from the original source frame"
                        .to_string(),
                );
            }
        }
    }
    let weapons_offset = player_field_offset("weaponsOffset", weapons_offset, abi_profile)?;
    let ammo_offset = player_field_offset("ammoOffset", ammo_offset, abi_profile)?;
    Ok(PublicInventoryProfile {
        abi_profile,
        weapons_offset,
        ammo_offset,
        kind,
        stack,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_kernels() {
        let fields = vec![PrivateField {
            record: "client".to_string(),
            offset: 0,
        }];
        assert!(check_private_fields(&fields, 468, 516).is_ok());
        let duplicate = vec![
            PrivateField { record: "client".to_string(), offset: 0 },
            PrivateField { record: "client".to_string(), offset: 0 },
        ];
        assert!(check_private_fields(&duplicate, 468, 516).is_err());
        let out = vec![PrivateField { record: "client".to_string(), offset: 468 }];
        assert!(check_private_fields(&out, 468, 516).is_err());
        assert_eq!(player_field_offset("weaponsOffset", 8, QvmAbiProfile::Modern).unwrap(), 8);
        assert!(player_field_offset("weaponsOffset", 467, QvmAbiProfile::Modern).is_err());
        assert!(player_field_offset("ammoOffset", 404, QvmAbiProfile::Modern).is_ok());
        assert!(player_field_offset("ammoOffset", 409, QvmAbiProfile::Modern).is_err());
        assert!(check_stack_reservation(CapacityKind::Counter, 100, 200, 64, 512).is_ok());
        assert!(check_stack_reservation(CapacityKind::Counter, 100, 600, 64, 512).is_err());
        assert_eq!(check_constant_limit(3).unwrap(), 3);
        assert!(check_constant_limit(-1).is_err());
        assert_eq!(check_global_address(16, 64).unwrap(), 16);
        assert!(check_global_address(62, 64).is_err());
    }
}
