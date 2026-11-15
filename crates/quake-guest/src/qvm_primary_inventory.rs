// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM primary inventory profile validation.
//! Port of the validation kernels in
//! `src/compat/qvm/primary-inventory-profile.ts`
//! (`readQvmPrimaryInventoryProfile`): private field bounds and
//! overlap, capacity stack BSS reservations, capacity-kind
//! checks, and player-record field offsets.

use crate::qvm_player_record::qvm_player_state_bytes;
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
