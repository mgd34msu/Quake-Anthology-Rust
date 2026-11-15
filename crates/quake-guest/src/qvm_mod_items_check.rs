// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod items validation.
//! Port of the validation kernels in
//! `src/compat/qvm/mod-items.ts` (`validateQvmModItems`):
//! definition uniqueness, weapon/pointer checks, projection
//! bounds, input admission, predicate shapes, and selection
//! agreement. Item execution stays host-bound.

use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};

/// Item field view.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemField {
    pub record: String,
    pub offset: i64,
}

/// Weapon pointer view.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponPointer {
    pub record: String,
    pub argument_index: Option<i64>,
    pub address: Option<i64>,
    pub indirections: Vec<i64>,
    pub offset: i64,
}

/// `validateQvmModItems` mode checks: definitions unique and
/// non-empty; weapon items require a weapon consumer.
pub fn check_item_modes(has_clients: bool, definitions: &[String], weapons: usize, has_stage: bool) -> Result<(), String> {
    if !has_clients || definitions.is_empty() {
        return Err("QVM items require source client admission".to_string());
    }
    let mut unique: Vec<&String> = Vec::new();
    for item in definitions {
        if unique.contains(&item) {
            return Err("Duplicate QVM source item definition".to_string());
        }
        unique.push(item);
    }
    if (weapons == 0) == has_stage {
        return Err("QVM weapon items require an original source consumer".to_string());
    }
    Ok(())
}

/// Weapon pointer checks: argument index within the private
/// invocation extent, or aligned address inside writable data;
/// indirections and offsets aligned non-negative.
pub fn check_weapon_pointer(
    pointer: &WeaponPointer,
    client_records: &[String],
    data_end: i64,
) -> Result<(), String> {
    if !client_records.contains(&pointer.record) {
        return Err("QVM weapon pointer is not an admitted client record".to_string());
    }
    match (pointer.argument_index, pointer.address) {
        (Some(index), _) => {
            if index < 0 || (index as usize) >= QVM_MAX_PRIVATE_ARGUMENT_WORDS {
                return Err("QVM weapon pointer exceeds its original call ABI".to_string());
            }
        }
        (None, Some(address)) => {
            if address < 0 || address % 4 != 0 || address + 4 > data_end {
                return Err("QVM weapon pointer exceeds its original call ABI".to_string());
            }
        }
        _ => return Err("QVM weapon pointer exceeds its original call ABI".to_string()),
    }
    for value in pointer.indirections.iter().chain(std::iter::once(&pointer.offset)) {
        if *value < 0 || value % 4 != 0 {
            return Err("QVM weapon pointer is not aligned source storage".to_string());
        }
    }
    Ok(())
}

/// Movement projection layout: byte length >= 12, aligned;
/// min/max bounds inside the projection, 12 apart.
pub fn check_projection(byte_length: i64, minimum: i64, maximum: i64) -> Result<(), String> {
    if byte_length < 12 || byte_length % 4 != 0 {
        return Err("QVM weapon movement projection lacks its caller layout".to_string());
    }
    for offset in [minimum, maximum] {
        if offset < 0 || offset % 4 != 0 || offset + 12 > byte_length {
            return Err("QVM weapon bounds exceed their original caller storage".to_string());
        }
    }
    if (minimum - maximum).abs() < 12 {
        return Err("QVM weapon caller bounds overlap".to_string());
    }
    Ok(())
}

/// Predicate shape: int32 value, mask range.
pub fn check_predicate(value: i64, mask: Option<i64>) -> Result<(), String> {
    fn integer(value: i64) -> bool {
        value >= -2147483648 && value <= 2147483647
    }
    let valid_mask = mask.map_or(true, |mask| mask >= 0 && mask <= 0x7fffffff);
    if !integer(value) || !valid_mask {
        return Err("Invalid QVM weapon source state predicate".to_string());
    }
    Ok(())
}

/// Selection agreement with weapon definitions.
pub fn check_selection(selection: &[String], weapons: &[String]) -> Result<(), String> {
    if selection.len() != weapons.len() {
        return Err("QVM weapon selection differs from its admitted definitions".to_string());
    }
    let mut unique_items: Vec<&String> = Vec::new();
    for item in selection {
        if unique_items.contains(&item) || !weapons.contains(item) {
            return Err("QVM weapon selection differs from its admitted definitions".to_string());
        }
        unique_items.push(item);
    }
    Ok(())
}

/// Input admission: one movement-slice callback after movement,
// on an original function entry.
pub fn check_input(
    image: &QvmImage,
    entry: usize,
    matches: usize,
    scope_movement_slice: bool,
    phase_after: bool,
) -> Result<(), String> {
    let is_enter = image
        .instructions
        .get(entry)
        .map_or(false, |instruction| instruction.opcode == QvmOpcode::Enter as u8);
    if !is_enter || matches != 1 || !scope_movement_slice || !phase_after {
        return Err(
            "QVM weapon input requires one declared original callback after authoritative movement"
                .to_string(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_validation() {
        assert!(check_item_modes(true, &["a".to_string()], 0, false).is_ok());
        assert!(check_item_modes(true, &["a".to_string()], 1, true).is_ok());
        assert!(check_item_modes(true, &["a".to_string(), "a".to_string()], 0, false).is_err());
        assert!(check_item_modes(true, &[], 0, false).is_err());
        assert!(check_item_modes(true, &["a".to_string()], 1, false).is_err());
        let pointer = WeaponPointer {
            record: "clients".to_string(),
            argument_index: Some(0),
            address: None,
            indirections: vec![],
            offset: 0,
        };
        assert!(check_weapon_pointer(&pointer, &["clients".to_string()], 4096).is_ok());
        let bad = WeaponPointer { argument_index: Some(62), ..pointer.clone() };
        assert!(check_weapon_pointer(&bad, &["clients".to_string()], 4096).is_err());
        let bad = WeaponPointer { record: "ents".to_string(), ..pointer.clone() };
        assert!(check_weapon_pointer(&bad, &["clients".to_string()], 4096).is_err());
        assert!(check_projection(64, 0, 12).is_ok());
        assert!(check_projection(8, 0, 12).is_err());
        assert!(check_projection(64, 0, 6).is_err());
        assert!(check_projection(64, 12, 12).is_err());
        assert!(check_predicate(1, Some(1)).is_ok());
        assert!(check_predicate(1, Some(-1)).is_err());
        assert!(check_selection(&["a".to_string()], &["a".to_string()]).is_ok());
        assert!(check_selection(&["a".to_string(), "a".to_string()], &["a".to_string()]).is_err());
    }
}
