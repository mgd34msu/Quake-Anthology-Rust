// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 equipment profiles kernel. Pure core of
//! `src/content/q3/equipment/*.ts`: QVM address tables for inventory,
//! pickup, combat, weapon, and HUD profiles.

pub const STOCK_DIGEST: &str =
    "sha256:57c52bf22e4f528c064f8af1553a7103723bab0a02276bb11eed944bf829b219";
pub const LRCTF_DIGEST: &str =
    "sha256:b9e396cf5ed2b913548cd92e2b0886ad5992653c8903fa3f9ed0b1f4167ca43e";
pub const THREEWAVE_DIGEST: &str =
    "sha256:9751bad99a2d138f96a9b0436d2ea2d965b86214175dc33e4cea95e059419337";
pub const BASEQ3_CGAME_DIGEST: &str =
    "sha256:a4744482c9b93852cc71f4d7ce03b3e4337e5d89844d27d272c2c16d74df07fa";
pub const MP_CGAME_DIGEST: &str =
    "sha256:14858804fb98609ed8b3b3c3b825f0a7cb544063f7e43735c884cd5e4a51157c";

/// Inventory profile offsets.
pub const INVENTORY_AMMO_OFFSET: i32 = 376;
pub const INVENTORY_WEAPONS_OFFSET_STOCK: i32 = 192;
pub const INVENTORY_WEAPONS_OFFSET_TW: i32 = 204;

/// Inventory capacity instruction pairs (comparison, store).
pub const STOCK_CAP: (i32, i32) = (103202, 103216);
pub const TW_CAP_ORDINARY: (i32, i32) = (166830, 166844);
pub const TW_CAP_FALLBACK: (i32, i32) = (166753, 166764);
pub const TW_GAMETYPE: i32 = 166769;
pub const TW_SPECIAL_MODE: i32 = 166771;
pub const TW_LITHIUM: i32 = 166773;
pub const TW_WEAPON_FIRST: i32 = 166498;
pub const TW_WEAPON_LAST: i32 = 166507;
pub const TW_JUMP_TABLE: i32 = 166514;

/// Pickup field offsets.
pub const PICKUP_FIELDS: [(&str, i32); 6] = [
    ("inuse", 520),
    ("client", 516),
    ("health", 732),
    ("item", 804),
    ("count", 760),
    ("flags", 536),
];
/// Pickup dropped flag.
pub const PICKUP_DROPPED_FLAG: i32 = 4096;
/// Pickup objective types.
pub const PICKUP_OBJECTIVE_TYPES: [i32; 1] = [8];

/// Which profile (if any) owns a digest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProfileKind {
    Stock,
    Lrctf,
    Threewave,
    Baseq3Cgame,
    MpCgame,
    Unknown,
}

/// Classify a module digest into its equipment profile.
pub fn profile_kind(digest: &str) -> ProfileKind {
    match digest {
        STOCK_DIGEST => ProfileKind::Stock,
        LRCTF_DIGEST => ProfileKind::Lrctf,
        THREEWAVE_DIGEST => ProfileKind::Threewave,
        BASEQ3_CGAME_DIGEST => ProfileKind::Baseq3Cgame,
        MP_CGAME_DIGEST => ProfileKind::MpCgame,
        _ => ProfileKind::Unknown,
    }
}

/// Dropped-owner eligibility: mode != 10 (or lithium non-alt) not gated,
/// else item type/tag must match the player's tag.
pub fn dropped_owner(
    mode: i32,
    lithium: bool,
    item_tag: i32,
    item_type: i32,
    player_tag: i32,
) -> bool {
    let alternate = lithium && item_type != 0;
    if mode != 10 && !alternate {
        return true;
    }
    item_type == 2 && item_tag == player_tag
}

/// Stock pickup entry points.
pub struct PickupEntries {
    pub entity_stride: i32,
    pub client_stride: i32,
    pub touch: i32,
    pub gate_entry: i32,
    pub targets_entry: i32,
    pub free: i32,
    pub items_address: i32,
    pub items_count: i32,
    pub items_stride: i32,
}

/// Stock pickup entries.
pub const STOCK_PICKUP: PickupEntries = PickupEntries {
    entity_stride: 808,
    client_stride: 776,
    touch: 103974,
    gate_entry: 65953,
    targets_entry: 129114,
    free: 129805,
    items_address: 2552,
    items_count: 36,
    items_stride: 52,
};

/// Threewave pickup entries.
pub const THREEWAVE_PICKUP: PickupEntries = PickupEntries {
    entity_stride: 876,
    client_stride: 944,
    touch: 168574,
    gate_entry: 20482,
    targets_entry: 210519,
    free: 211210,
    items_address: 5304,
    items_count: 50,
    items_stride: 52,
};

/// Combat armor check entries.
pub const LRCTF_ARMOR_CHECK: i32 = 139839;
pub const THREEWAVE_ARMOR_CHECK: i32 = 161690;
/// Combat armor points stats.
pub const LRCTF_POINTS_STAT: i32 = 3;
pub const THREEWAVE_POINTS_STAT: i32 = 6;
/// Armor protection.
pub const ARMOR_PROTECTION: f64 = 0.66;

/// Primary weapon profile (threewave) key entries.
pub const TW_WEAPON_DROP_ENTRY: i32 = 158347;
pub const TW_WEAPON_GIVE_ENTRY: i32 = 139391;
pub const TW_WEAPON_TELEPORT_ENTRY: i32 = 118339;

/// Equipment weapon offsets.
pub const TW_EQUIP_ENTITY_STRIDE: i32 = 876;
pub const TW_EQUIP_CLIENT_STRIDE: i32 = 944;
pub const TW_EQUIP_CLIENT_POINTER: i32 = 516;
pub const TW_EQUIP_MAX_HEALTH: i32 = 220;
pub const TW_EQUIP_PERSISTENT_MAX_HEALTH: i32 = 548;

/// View weapon visibility entries (baseq3 / missionpack).
pub const BASEQ3_VIEW: (i32, i32, bool) = (107738, 107828, true);
pub const MP_VIEW: (i32, i32, bool) = (105885, 105975, true);

#[cfg(test)]
mod q3_equipment_tests {
    use super::*;

    #[test]
    fn digests() {
        assert_eq!(profile_kind(STOCK_DIGEST), ProfileKind::Stock);
        assert_eq!(profile_kind(LRCTF_DIGEST), ProfileKind::Lrctf);
        assert_eq!(profile_kind(THREEWAVE_DIGEST), ProfileKind::Threewave);
        assert_eq!(profile_kind(BASEQ3_CGAME_DIGEST), ProfileKind::Baseq3Cgame);
        assert_eq!(profile_kind(MP_CGAME_DIGEST), ProfileKind::MpCgame);
        assert_eq!(profile_kind("sha256:unknown"), ProfileKind::Unknown);
    }

    #[test]
    fn tables() {
        assert_eq!(INVENTORY_AMMO_OFFSET, 376);
        assert_eq!(INVENTORY_WEAPONS_OFFSET_STOCK, 192);
        assert_eq!(INVENTORY_WEAPONS_OFFSET_TW, 204);
        assert_eq!(STOCK_CAP, (103202, 103216));
        assert_eq!(TW_CAP_ORDINARY, (166830, 166844));
        assert_eq!(TW_CAP_FALLBACK, (166753, 166764));
        assert_eq!(PICKUP_FIELDS.len(), 6);
        assert_eq!(PICKUP_DROPPED_FLAG, 4096);
        assert_eq!(PICKUP_OBJECTIVE_TYPES, [8]);
        assert_eq!(STOCK_PICKUP.items_count, 36);
        assert_eq!(THREEWAVE_PICKUP.items_count, 50);
        assert_eq!(STOCK_PICKUP.entity_stride, 808);
        assert_eq!(THREEWAVE_PICKUP.entity_stride, 876);
        assert!(!dropped_owner(10, false, 1, 2, 2));
        assert!(dropped_owner(10, false, 2, 2, 2));
        assert!(dropped_owner(7, false, 9, 9, 0));
        assert_eq!(LRCTF_ARMOR_CHECK, 139839);
        assert_eq!(THREEWAVE_ARMOR_CHECK, 161690);
        assert_eq!(ARMOR_PROTECTION, 0.66);
        assert_eq!(TW_EQUIP_MAX_HEALTH, 220);
        assert_eq!(BASEQ3_VIEW, (107738, 107828, true));
        assert_eq!(MP_VIEW, (105885, 105975, true));
    }
}
