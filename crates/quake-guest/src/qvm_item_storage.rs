// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM item storage binding.
//! Port of `src/compat/qvm/item-storage.ts`: validate declared storage
//! against the item set, and read/write inventory through admitted fields.

use crate::qvm_image::{QvmImage, QvmOpcode};
use std::collections::HashSet;

/// `QvmItemField`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct QvmItemField {
    pub record: String,
    pub offset: i32,
}

/// `QvmItemCapacity`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QvmItemCapacity {
    Constant {
        value: i32,
    },
    Field {
        field: QvmItemField,
    },
    Source {
        instruction: usize,
        overrides: Vec<CapacityOverride>,
    },
}

/// Selector override.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapacityOverride {
    pub address: i32,
    pub not_equals: bool,
    pub value: i32,
    pub instruction: usize,
}

/// `QvmItemStorage`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QvmItemStorage {
    Counter {
        field: QvmItemField,
        item: String,
        capacity: QvmItemCapacity,
    },
    Bits {
        field: QvmItemField,
        private_mask: u32,
        items: Vec<(String, u32)>,
    },
}

/// `InventoryEntry`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryEntry {
    pub item: String,
    pub count: i32,
    pub capacity: i32,
}

/// Field access for reading/glo bals/writes (host memory adapter).
pub trait ItemStorageAccess {
    fn read(&self, field: &QvmItemField) -> i32;
    fn global(&self, address: i32) -> i32;
    fn write(&mut self, field: &QvmItemField, value: i32);
}

fn integer(value: i32) -> bool {
    (i32::MIN..=i32::MAX).contains(&value)
}

fn constant(image: &QvmImage, instruction: usize) -> Result<i32, String> {
    let value = image.instructions.get(instruction);
    match value {
        Some(instruction)
            if instruction.opcode == QvmOpcode::Const as u8 && instruction.operand >= 0 =>
        {
            Ok(instruction.operand)
        }
        _ => Err("QVM item capacity is not its declared original constant".to_string()),
    }
}

/// `validateQvmItemStorage`: every declared item binds to distinct storage.
pub fn validate_qvm_item_storage(
    storages: &[QvmItemStorage],
    items: &HashSet<String>,
    image: &QvmImage,
    field: &mut dyn FnMut(&QvmItemField, Option<&str>) -> Result<(), String>,
) -> Result<(), String> {
    let mut bound = HashSet::new();
    let bind = |item: &str, bound: &mut HashSet<String>| -> Result<(), String> {
        if !items.contains(item) || !bound.insert(item.to_string()) {
            return Err("QVM item lacks distinct declared storage".to_string());
        }
        Ok(())
    };
    for storage in storages {
        match storage {
            QvmItemStorage::Counter {
                field: f,
                item,
                capacity,
            } => {
                field(f, None)?;
                bind(item, &mut bound)?;
                match capacity {
                    QvmItemCapacity::Field {
                        field: capacity_field,
                    } => {
                        field(capacity_field, Some("capacity"))?;
                    }
                    QvmItemCapacity::Constant { value } => {
                        if !integer(*value) || *value < 0 {
                            return Err("QVM item capacity exceeds its source ABI".to_string());
                        }
                    }
                    QvmItemCapacity::Source {
                        instruction,
                        overrides,
                    } => {
                        constant(image, *instruction)?;
                        for value in overrides {
                            constant(image, value.instruction)?;
                            let address = value.address;
                            if !integer(value.value)
                                || address < 0
                                || address % 4 != 0
                                || (address + 4) as usize
                                    > image.initialized_data.len() + image.bss_length as usize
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
            QvmItemStorage::Bits {
                field: f,
                private_mask,
                items: pack,
            } => {
                if pack.is_empty() {
                    // u32 mask check is inherent; keep the emptiness rule.
                    return Err("Invalid QVM private inventory mask".to_string());
                }
                field(f, None)?;
                let mut mask = *private_mask;
                for (item, bit) in pack {
                    bind(item, &mut bound)?;
                    if *bit < 1
                        || *bit > 0x8000_0000
                        || (*bit & (*bit - 1)) != 0
                        || (mask & bit) != 0
                    {
                        return Err("QVM packed item masks overlap".to_string());
                    }
                    mask |= bit;
                }
            }
        }
    }
    if bound.len() != items.len() {
        return Err("QVM item definition has no source storage".to_string());
    }
    Ok(())
}

/// `qvmItemCapacity`.
pub fn qvm_item_capacity(
    image: &QvmImage,
    capacity: &QvmItemCapacity,
    access: &dyn ItemStorageAccess,
) -> Result<i32, String> {
    match capacity {
        QvmItemCapacity::Constant { value } => Ok(*value),
        QvmItemCapacity::Field { field } => Ok(access.read(field)),
        QvmItemCapacity::Source {
            instruction,
            overrides,
        } => {
            for value in overrides {
                let matches = access.global(value.address) == value.value;
                if value.not_equals != matches {
                    return constant(image, value.instruction);
                }
            }
            constant(image, *instruction)
        }
    }
}

/// `readQvmItemStorage`.
pub fn read_qvm_item_storage(
    image: &QvmImage,
    storage: &QvmItemStorage,
    access: &dyn ItemStorageAccess,
) -> Result<Vec<InventoryEntry>, String> {
    match storage {
        QvmItemStorage::Counter {
            field,
            item,
            capacity,
        } => {
            let count = access.read(field);
            Ok(vec![InventoryEntry {
                item: item.clone(),
                count,
                capacity: qvm_item_capacity(image, capacity, access)?,
            }])
        }
        QvmItemStorage::Bits {
            field,
            private_mask,
            items,
        } => {
            let count = access.read(field) as u32 as i64;
            let mut mask = *private_mask as i64;
            for (_, bit) in items {
                mask |= *bit as i64;
            }
            if (count & !mask) != 0 {
                return Err("Original QVM inventory contains undeclared bits".to_string());
            }
            Ok(items
                .iter()
                .map(|(item, bit)| InventoryEntry {
                    item: item.clone(),
                    count: if (count & *bit as i64) == 0 { 0 } else { 1 },
                    capacity: 1,
                })
                .collect())
        }
    }
}

/// `writeQvmItemStorage`.
pub fn write_qvm_item_storage(
    image: &QvmImage,
    storage: &QvmItemStorage,
    entry: &InventoryEntry,
    access: &mut dyn ItemStorageAccess,
) -> Result<(), String> {
    match storage {
        QvmItemStorage::Counter {
            field, capacity, ..
        } => {
            if !integer(entry.count) || !integer(entry.capacity) || entry.capacity < 0 {
                return Err("QVM item exceeds its signed source representation".to_string());
            }
            if !matches!(capacity, QvmItemCapacity::Field { .. })
                && entry.capacity != qvm_item_capacity(image, capacity, access)?
            {
                return Err("QVM capacity is owned by its original source".to_string());
            }
            access.write(field, entry.count);
            if let QvmItemCapacity::Field {
                field: capacity_field,
            } = capacity
            {
                access.write(capacity_field, entry.capacity);
            }
        }
        QvmItemStorage::Bits { field, items, .. } => {
            let bit = items
                .iter()
                .find(|(item, _)| item == &entry.item)
                .map(|(_, bit)| *bit);
            if bit.is_none() || entry.capacity != 1 || (entry.count != 0 && entry.count != 1) {
                return Err("QVM packed ownership requires one admitted bit".to_string());
            }
            let bit = bit.unwrap();
            let previous = access.read(field) as u32;
            let next = if entry.count == 0 {
                previous & !bit
            } else {
                previous | bit
            };
            access.write(field, next as i32);
        }
    }
    Ok(())
}
