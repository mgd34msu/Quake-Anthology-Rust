// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 native inventory profile.
//! Port of `src/content/q3/equipment/inventory-profile.ts`:
//! the inventory field offsets and capacity instruction pairs.

use crate::q3_grapple_profile::THREEWAVE_GRAPPLE_DIGEST;
use crate::q3_pickup_profile::STOCK_Q3_PICKUP_DIGEST;

/// Ammo offset (shared).
pub const AMMO_OFFSET: i32 = 376;

/// Stock weapons offset.
pub const STOCK_WEAPONS_OFFSET: i32 = 192;

/// Threewave weapons offset.
pub const THREEWAVE_WEAPONS_OFFSET: i32 = 204;

/// Stock capacity instruction pair (`Const/Lei` comparison and
/// `Const/Store4` store with equal constants).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapacityPair {
    pub comparison: i32,
    pub store: i32,
}

pub const STOCK_CAPACITY: CapacityPair = CapacityPair {
    comparison: 103202,
    store: 103216,
};

/// Threewave capacity instruction pairs.
pub const THREEWAVE_CAPACITY: (CapacityPair, CapacityPair) = (
    CapacityPair {
        comparison: 166830,
        store: 166844,
    },
    CapacityPair {
        comparison: 166753,
        store: 166764,
    },
);

/// Profile selection by digest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InventoryProfileKind {
    Stock,
    Threewave,
}

pub fn inventory_profile_kind(digest: &str) -> Option<InventoryProfileKind> {
    if digest == STOCK_Q3_PICKUP_DIGEST {
        Some(InventoryProfileKind::Stock)
    } else if digest == THREEWAVE_GRAPPLE_DIGEST {
        Some(InventoryProfileKind::Threewave)
    } else {
        None
    }
}

/// Weapons offset by profile.
pub fn weapons_offset(kind: InventoryProfileKind) -> i32 {
    match kind {
        InventoryProfileKind::Stock => STOCK_WEAPONS_OFFSET,
        InventoryProfileKind::Threewave => THREEWAVE_WEAPONS_OFFSET,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_profile() {
        assert_eq!(AMMO_OFFSET, 376);
        assert_eq!(weapons_offset(InventoryProfileKind::Stock), 192);
        assert_eq!(weapons_offset(InventoryProfileKind::Threewave), 204);
        assert_eq!(inventory_profile_kind(STOCK_Q3_PICKUP_DIGEST), Some(InventoryProfileKind::Stock));
        assert_eq!(
            inventory_profile_kind(THREEWAVE_GRAPPLE_DIGEST),
            Some(InventoryProfileKind::Threewave)
        );
        assert_eq!(inventory_profile_kind("other"), None);
        assert_eq!(STOCK_CAPACITY.comparison, 103202);
        assert_eq!(THREEWAVE_CAPACITY.0.store, 166844);
    }
}
