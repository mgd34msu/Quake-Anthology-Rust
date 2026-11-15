// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM inventory validation kernels.
//! Port of `validateProfile` + the weapon-slot admission loop +
//! `publicWeaponSlot` in `compat/qvm/game-inventory.ts`. The
//! memory binding (`qvmInventoryBinding`) and projection writer
//! (`qvmInventoryProjection`) route through the guest memory and
//! stay host-bound.

/// One inventory weapon definition (`QvmInventoryWeapon`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmInventoryWeapon {
    pub weapon: i64,
    pub item: String,
    pub ammo: Option<String>,
}

/// One admitted field (`InventoryField`, staged).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryField {
    pub item: String,
    pub kind: String,
    pub weapon: i64,
}

/// `validateProfile` identity check in
/// `compat/qvm/game-inventory.ts`: the profile must belong to the
/// same source module (id/digest/path/revision/ABI agree).
pub fn validate_inventory_profile(
    module_id: &str,
    module_digest: &str,
    module_path: &str,
    module_revision: &str,
    module_abi: &str,
    data_abi: &str,
    profile_id: &str,
    profile_digest: &str,
    profile_path: &str,
    profile_revision: &str,
    profile_abi: &str,
) -> Result<(), String> {
    if module_id != profile_id
        || module_digest != profile_digest
        || module_path != profile_path
        || module_revision != profile_revision
        || module_abi != profile_abi
        || data_abi != profile_abi
    {
        return Err("QVM inventory profile belongs to another source module".to_owned());
    }
    Ok(())
}

/// Weapon-slot admission loop (`qvmInventoryBinding` refresh in
/// `compat/qvm/game-inventory.ts`): distinct slots 1..16,
/// no item aliasing.
pub fn admit_inventory_weapons(
    weapons: &[QvmInventoryWeapon],
) -> Result<Vec<InventoryField>, String> {
    let mut fields: Vec<InventoryField> = Vec::new();
    let mut slots = std::collections::HashSet::new();
    for definition in weapons {
        if !(1..16).contains(&definition.weapon) || !slots.insert(definition.weapon) {
            return Err("QVM inventory requires distinct public weapon slots".to_owned());
        }
        for (item, kind) in [
            (definition.item.clone(), "weapon"),
            (definition.ammo.clone().unwrap_or_default(), "ammo"),
        ] {
            if item.is_empty() {
                continue;
            }
            if fields.iter().any(|field| field.item == item) {
                return Err(format!("QVM inventory item {item} aliases another source field"));
            }
            fields.push(InventoryField {
                item,
                kind: kind.to_owned(),
                weapon: definition.weapon,
            });
        }
    }
    Ok(fields)
}

/// `publicWeaponSlot` in `compat/qvm/game-inventory.ts`.
pub fn public_weapon_slot(weapon: &QvmInventoryWeapon) -> i64 {
    weapon.weapon
}

/// One projected word (`QvmInventoryWord`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmInventoryWord {
    pub address: i64,
    pub value: i32,
}

/// `qvmInventoryProjection` count gate in
/// `compat/qvm/game-inventory.ts`: int32 counter range.
pub fn check_projection_count(count: i64) -> Result<i32, String> {
    if !(-0x8000_0000..=0x7fff_ffff).contains(&count) {
        return Err("QVM inventory projection requires an int32 counter".to_owned());
    }
    Ok(count as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity() {
        let ok = validate_inventory_profile(
            "id", "sha256:x", "a", "1", "qvm", "qvm", "id", "sha256:x", "a", "1", "qvm",
        );
        assert!(ok.is_ok());
        let bad = validate_inventory_profile(
            "id", "sha256:x", "a", "1", "qvm", "qvm", "id", "sha256:y", "a", "1", "qvm",
        );
        assert!(bad.is_err());
    }

    #[test]
    fn admission() {
        let weapons = vec![
            QvmInventoryWeapon {
                weapon: 1,
                item: "q1:weapon/axe".to_owned(),
                ammo: None,
            },
            QvmInventoryWeapon {
                weapon: 2,
                item: "q1:weapon/shotgun".to_owned(),
                ammo: Some("q1:ammo/shells".to_owned()),
            },
        ];
        let fields = admit_inventory_weapons(&weapons).unwrap();
        assert_eq!(fields.len(), 3);
        let dup = vec![
            weapons[0].clone(),
            QvmInventoryWeapon {
                weapon: 1,
                item: "q1:weapon/shotgun".to_owned(),
                ammo: None,
            },
        ];
        assert!(admit_inventory_weapons(&dup).is_err());
        assert!(check_projection_count(0x8000_0000).is_err());
        assert!(check_projection_count(-5).is_ok());
    }
}
