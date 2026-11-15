// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 guest catalog.
//! Port of `src/content/q3/guest-items.ts` (`Q3GuestCatalog`).

use crate::q3_weapon_items::Q3_WEAPON_ITEMS;

/// Q3 guest weapon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3GuestWeapon {
    pub weapon: i32,
    pub item: &'static str,
    pub ammo: Option<&'static str>,
}

/// Standard guest weapons (all 13).
pub fn standard_guest_weapons() -> Vec<Q3GuestWeapon> {
    Q3_WEAPON_ITEMS
        .iter()
        .map(|weapon| Q3GuestWeapon {
            weapon: weapon.weapon,
            item: weapon.item,
            ammo: weapon.ammo,
        })
        .collect()
}

/// Base guest weapons (weapon <= 10).
pub fn base_guest_weapons() -> Vec<Q3GuestWeapon> {
    standard_guest_weapons()
        .into_iter()
        .filter(|weapon| weapon.weapon <= 10)
        .collect()
}

/// `Q3GuestCatalog` shell: product-gated weapon list.
#[derive(Clone, Debug)]
pub struct Q3GuestCatalog {
    pub weapons: Vec<Q3GuestWeapon>,
}

impl Q3GuestCatalog {
    pub fn for_product(missionpack: bool) -> Self {
        Self {
            weapons: if missionpack { standard_guest_weapons() } else { base_guest_weapons() },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_products() {
        assert_eq!(standard_guest_weapons().len(), 13);
        assert_eq!(base_guest_weapons().len(), 10);
        assert!(Q3GuestCatalog::for_product(false).weapons.iter().all(|weapon| weapon.weapon <= 10));
        assert_eq!(Q3GuestCatalog::for_product(true).weapons.len(), 13);
    }
}
