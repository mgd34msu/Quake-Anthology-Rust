// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM primary profile agreement.
//! Port of the cross-interface agreement checks in
//! `src/compat/qvm/primary-profile.ts`
//! (`readQvmPrimaryProfile`): stride/pointer/movement agreement
//! and inventory storage agreement. Profile parsing stays
//! host-bound.

/// Stride/pointer view shared by input, weapons, pickups, combat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrimaryStrides {
    pub entity_stride: i64,
    pub client_stride: i64,
    pub client_pointer: i64,
}

/// Movement entry pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovementEntries {
    pub move_entry: i64,
    pub slice_entry: i64,
}

/// `readQvmPrimaryProfile` agreement checks.
pub fn check_primary_agreement(
    input: &PrimaryStrides,
    weapons: &PrimaryStrides,
    pickups: &PrimaryStrides,
    combat: &PrimaryStrides,
    input_entries: &MovementEntries,
    weapon_entries: &MovementEntries,
) -> Result<(), String> {
    let disagree = input.entity_stride != weapons.entity_stride
        || input.client_stride != weapons.client_stride
        || input.client_pointer != weapons.client_pointer
        || input.entity_stride != pickups.entity_stride
        || input.client_stride != pickups.client_stride
        || input.client_pointer != pickups.client_pointer
        || input.entity_stride != combat.entity_stride
        || input.client_stride != combat.client_stride
        || input.client_pointer != combat.client_pointer
        || input_entries.move_entry != weapon_entries.move_entry
        || input_entries.slice_entry != weapon_entries.slice_entry;
    if disagree {
        return Err(
            "primary interfaces disagree about their original player records or movement entries"
                .to_string(),
        );
    }
    Ok(())
}

/// Private-inventory agreement: weapon selection values must have
/// private storage; drop projection must be inventory; region
/// grants with weapons must project through inventory storage.
pub fn check_private_inventory(
    selection_values: &[i64],
    stored_items: &[i64],
    drop_ammo_is_inventory: bool,
    region_grants_project_inventory: bool,
) -> Result<(), String> {
    if selection_values.iter().any(|value| !stored_items.contains(value)) {
        return Err("original weapon selection lacks private inventory storage".to_string());
    }
    if !drop_ammo_is_inventory || !region_grants_project_inventory {
        return Err(
            "private inventory requires original pickup/drop projection through its declared storage"
                .to_string(),
        );
    }
    Ok(())
}

/// Public-inventory agreement: selection values fit 16-bit words.
pub fn check_public_inventory(selection_values: &[i64]) -> Result<(), String> {
    if selection_values.iter().any(|value| *value > 15) {
        return Err("original weapon selection exceeds public inventory storage".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_agreement() {
        let strides = PrimaryStrides {
            entity_stride: 516,
            client_stride: 468,
            client_pointer: 90000,
        };
        let entries = MovementEntries { move_entry: 10, slice_entry: 11 };
        assert!(check_primary_agreement(
            &strides, &strides, &strides, &strides, &entries, &entries
        )
        .is_ok());
        let mut other = strides.clone();
        other.client_stride = 1;
        assert!(check_primary_agreement(
            &strides, &strides, &strides, &other, &entries, &entries
        )
        .is_err());
        let mut bad_entries = entries;
        bad_entries.move_entry = 99;
        assert!(check_primary_agreement(
            &strides, &strides, &strides, &strides, &entries, &bad_entries
        )
        .is_err());
        assert!(check_private_inventory(&[1, 2], &[1, 2, 3], true, true).is_ok());
        assert!(check_private_inventory(&[1, 2], &[1], true, true).is_err());
        assert!(check_private_inventory(&[1], &[1], false, true).is_err());
        assert!(check_public_inventory(&[0, 15]).is_ok());
        assert!(check_public_inventory(&[16]).is_err());
    }
}
