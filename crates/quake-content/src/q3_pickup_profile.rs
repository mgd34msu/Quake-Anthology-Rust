// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 native pickup profile.
//! Port of `src/content/q3/equipment/pickup-profile.ts`: the
//! stock and Threewave pickup digests and shared layout.

use crate::q3_grapple_profile::THREEWAVE_GRAPPLE_DIGEST;

/// `STOCK_Q3_PICKUP_DIGEST` in
/// `src/content/q3/equipment/pickup-profile.ts`.
pub const STOCK_Q3_PICKUP_DIGEST: &str =
    "sha256:57c52bf22e4f528c064f8af1553a7103723bab0a02276bb11eed944bf829b219";

/// Shared pickup field offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickupFields {
    pub inuse: i32,
    pub client: i32,
    pub health: i32,
    pub item: i32,
    pub count: i32,
    pub flags: i32,
}

/// `q3NativePickupProfile` common record layout.
pub const PICKUP_FIELDS: PickupFields = PickupFields {
    inuse: 520,
    client: 516,
    health: 732,
    item: 804,
    count: 760,
    flags: 536,
};

/// Dropped-item flag.
pub const DROPPED_FLAG: i32 = 4096;

/// Objective types read at the pickup gate.
pub const OBJECTIVE_TYPES: &[i32] = &[8];

/// Stock strides.
pub const STOCK_STRIDES: (i32, i32) = (808, 776);

/// Threewave strides.
pub const THREEWAVE_STRIDES: (i32, i32) = (876, 944);

/// Item table shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemTable {
    pub address: i32,
    pub count: i32,
    pub stride: i32,
    pub class_name_offset: i32,
    pub pickup_name_offset: i32,
    pub type_offset: i32,
    pub tag_offset: i32,
    pub weapon_type: i32,
    pub ammo_type: i32,
}

/// Stock item table.
pub const STOCK_ITEMS: ItemTable = ItemTable {
    address: 2552,
    count: 36,
    stride: 52,
    class_name_offset: 0,
    pickup_name_offset: 28,
    type_offset: 36,
    tag_offset: 40,
    weapon_type: 1,
    ammo_type: 2,
};

/// Threewave item table.
pub const THREEWAVE_ITEMS: ItemTable = ItemTable {
    address: 5304,
    count: 50,
    stride: 52,
    class_name_offset: 0,
    pickup_name_offset: 28,
    type_offset: 36,
    tag_offset: 40,
    weapon_type: 1,
    ammo_type: 2,
};

/// Profile selection by digest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupProfileKind {
    Stock,
    Threewave,
}

pub fn pickup_profile_kind(digest: &str) -> Option<PickupProfileKind> {
    if digest == STOCK_Q3_PICKUP_DIGEST {
        Some(PickupProfileKind::Stock)
    } else if digest == THREEWAVE_GRAPPLE_DIGEST {
        Some(PickupProfileKind::Threewave)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pickup_profile() {
        assert_eq!(pickup_profile_kind(STOCK_Q3_PICKUP_DIGEST), Some(PickupProfileKind::Stock));
        assert_eq!(
            pickup_profile_kind(THREEWAVE_GRAPPLE_DIGEST),
            Some(PickupProfileKind::Threewave)
        );
        assert_eq!(pickup_profile_kind("other"), None);
        assert_eq!(PICKUP_FIELDS.health, 732);
        assert_eq!(DROPPED_FLAG, 4096);
        assert_eq!(STOCK_ITEMS.count, 36);
        assert_eq!(THREEWAVE_ITEMS.count, 50);
        assert_eq!(OBJECTIVE_TYPES, [8]);
    }
}
