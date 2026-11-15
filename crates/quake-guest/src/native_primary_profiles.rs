// SPDX-License-Identifier: GPL-2.0-or-later
//! Native primary drop and inventory profiles.
//! Pure digest-gated data of `src/compat/q2/native-primary-drop-profile.ts`
//! and `src/compat/q2/native-primary-inventory-profile.ts`: per-build
//! client record offsets, entry maps, and inventory counts.

use crate::native_primary_player_profile::{XATRIX_1998_DIGEST, XATRIX_DIGEST};

/// Digest of the 2022 rerelease build.
pub const RERELEASE_DIGEST: &str = "sha256:045d49c53722d9b922caf14f168dd28a97d4c514a6e443a3140560f8668baccd";

/// ABI shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Abi {
    pub pointer_bytes: i64,
    pub is_64: bool,
}

/// Client record offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientOffsets {
    pub pointer: i64,
    pub inventory: i64,
    pub cursor: i64,
    pub weapon: i64,
    pub pending: i64,
}

/// Entry/join region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub entry: i64,
    pub join: i64,
}

/// Drop profile.
#[derive(Clone, Debug, PartialEq)]
pub struct DropProfile {
    pub digest: &'static str,
    pub abi: Abi,
    pub client: ClientOffsets,
    pub named: i64,
    pub inventory_entry: i64,
    pub inventory_admitted: i64,
    pub find: i64,
    pub lookup_return: i64,
    pub allocate: i64,
    pub free: i64,
    pub callbacks: Vec<Region>,
    pub consumer: Option<Region>,
    pub debits: Vec<Region>,
}

/// `nativePrimaryDropProfile`.
pub fn native_primary_drop_profile(digest: &str) -> Option<DropProfile> {
    let digest: &'static str = match digest {
        XATRIX_DIGEST => XATRIX_DIGEST,
        XATRIX_1998_DIGEST => XATRIX_1998_DIGEST,
        RERELEASE_DIGEST => RERELEASE_DIGEST,
        _ => return None,
    };
    let classic_abi = Abi { pointer_bytes: 4, is_64: false };
    let retail_abi = Abi { pointer_bytes: 8, is_64: true };
    match digest {
        XATRIX_DIGEST => Some(DropProfile {
            digest,
            abi: classic_abi,
            client: ClientOffsets { pointer: 0x54, inventory: 0x2e4, cursor: 0x2e0, weapon: 0x704, pending: 0xddc },
            named: 0x3860,
            inventory_entry: 0x3c80,
            inventory_admitted: 0x3c8b,
            find: 0x9590,
            lookup_return: 0x3872,
            allocate: 0xad00,
            free: 0x19140,
            callbacks: vec![Region { entry: 0x39dc, join: 0x39df }, Region { entry: 0x3cdc, join: 0x3cde }],
            consumer: None,
            debits: vec![Region { entry: 0x36b57, join: 0x36b59 }, Region { entry: 0xa5ab, join: 0xa5ae }],
        }),
        XATRIX_1998_DIGEST => Some(DropProfile {
            digest,
            abi: classic_abi,
            client: ClientOffsets { pointer: 0x54, inventory: 0x2e4, cursor: 0x2e0, weapon: 0x704, pending: 0xdd0 },
            named: 0x3280,
            inventory_entry: 0x3680,
            inventory_admitted: 0x368b,
            find: 0x8de0,
            lookup_return: 0x3292,
            allocate: 0xa540,
            free: 0x18750,
            callbacks: vec![Region { entry: 0x33fc, join: 0x33ff }, Region { entry: 0x36d9, join: 0x36db }],
            consumer: None,
            debits: vec![Region { entry: 0x35707, join: 0x35709 }, Region { entry: 0x9dfb, join: 0x9dfe }],
        }),
        _ => Some(DropProfile {
            digest,
            abi: retail_abi,
            client: ClientOffsets { pointer: 0x78, inventory: 0xa80, cursor: 0xa70, weapon: 0xbe8, pending: 0x1898 },
            named: 0x58410,
            inventory_entry: 0x58970,
            inventory_admitted: 0x58998,
            find: 0x660a0,
            lookup_return: 0x58541,
            allocate: 0x680c0,
            free: 0x96600,
            callbacks: vec![Region { entry: 0x58601, join: 0x58607 }, Region { entry: 0x58a22, join: 0x58a28 }],
            consumer: Some(Region { entry: 0x674a6, join: 0x674ab }),
            debits: vec![Region { entry: 0xf0964, join: 0xf096b }, Region { entry: 0x6749f, join: 0x674a3 }],
        }),
    }
}

/// Item prototypes.
#[derive(Clone, Debug, PartialEq)]
pub struct Prototypes {
    pub weapon: &'static str,
    pub ammunition: &'static str,
    pub usable: &'static str,
    pub passive: &'static str,
    pub droppable: &'static str,
    pub undroppable: &'static str,
}

/// Scan region (optional).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scan {
    pub entry: i64,
    pub join: i64,
}

/// Selection/next/previous/use regions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavRegion {
    pub entry: i64,
    pub scan: Option<i64>,
    pub join: i64,
}

/// Named-use region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NamedUse {
    pub entry: i64,
    pub lookup_call: i64,
    pub lookup_return: i64,
    pub call: i64,
    pub join: i64,
}

/// Inventory profile.
#[derive(Clone, Debug, PartialEq)]
pub struct InventoryProfile {
    pub digest: &'static str,
    pub prototypes: Prototypes,
    pub abi: Abi,
    pub client: i64,
    pub inventory: i64,
    pub count: i64,
    pub cursor: i64,
    pub empty: i64,
    pub selection_writes: Vec<(i64, i64)>,
    pub next: NavRegion,
    pub previous: NavRegion,
    pub validate: NavRegion,
    pub use_: (i64, i64, i64),
    pub named_use: NamedUse,
}

/// `nativePrimaryInventoryProfile`.
pub fn native_primary_inventory_profile(digest: &str) -> Option<InventoryProfile> {
    let digest: &'static str = match digest {
        XATRIX_DIGEST => XATRIX_DIGEST,
        XATRIX_1998_DIGEST => XATRIX_1998_DIGEST,
        RERELEASE_DIGEST => RERELEASE_DIGEST,
        _ => return None,
    };
    let prototypes = || Prototypes {
        weapon: "q2:weapon_blaster",
        ammunition: "q2:ammo_shells",
        usable: "q2:item_quad",
        passive: "q2:key_data_cd",
        droppable: "q2:item_quad",
        undroppable: "q2:weapon_blaster",
    };
    let classic_abi = Abi { pointer_bytes: 4, is_64: false };
    let retail_abi = Abi { pointer_bytes: 8, is_64: true };
    match digest {
        XATRIX_DIGEST => Some(InventoryProfile {
            digest,
            prototypes: prototypes(),
            abi: classic_abi,
            client: 0x54,
            inventory: 0x2e4,
            count: 256,
            cursor: 0x2e0,
            empty: -1,
            selection_writes: vec![(0x2e0, 4)],
            next: NavRegion { entry: 0x2fe0, scan: Some(0x3003), join: 0x306a },
            previous: NavRegion { entry: 0x3070, scan: Some(0x3093), join: 0x30ff },
            validate: NavRegion { entry: 0x3110, scan: None, join: 0x3110 },
            use_: (0x3a60, 0x3abc, 0x3abe),
            named_use: NamedUse { entry: 0x36d0, lookup_call: 0x36dd, lookup_return: 0x36e2, call: 0x384c, join: 0x384f },
        }),
        XATRIX_1998_DIGEST => Some(InventoryProfile {
            digest,
            prototypes: prototypes(),
            abi: classic_abi,
            client: 0x54,
            inventory: 0x2e4,
            count: 256,
            cursor: 0x2e0,
            empty: -1,
            selection_writes: vec![(0x2e0, 4)],
            next: NavRegion { entry: 0x2a30, scan: Some(0x2a4b), join: 0x2a9f },
            previous: NavRegion { entry: 0x2ab0, scan: Some(0x2ad0), join: 0x2b24 },
            validate: NavRegion { entry: 0x2b30, scan: None, join: 0x2b30 },
            use_: (0x3480, 0x34d9, 0x34db),
            named_use: NamedUse { entry: 0x30f0, lookup_call: 0x30fd, lookup_return: 0x3102, call: 0x326c, join: 0x326f },
        }),
        _ => Some(InventoryProfile {
            digest,
            prototypes: prototypes(),
            abi: retail_abi,
            client: 0x78,
            inventory: 0xa80,
            count: 84,
            cursor: 0xa70,
            empty: 0,
            selection_writes: vec![(0xa70, 4), (0xa78, 8), (0x10c, 2)],
            next: NavRegion { entry: 0x56a40, scan: Some(0x56a76), join: 0x56b1e },
            previous: NavRegion { entry: 0x56b30, scan: Some(0x56bde), join: 0x56c84 },
            validate: NavRegion { entry: 0x56c90, scan: None, join: 0x56c90 },
            use_: (0x58670, 0x58775, 0x5877b),
            named_use: NamedUse { entry: 0x581f0, lookup_call: 0x582cf, lookup_return: 0x582d4, call: 0x583bc, join: 0x583c2 },
        }),
    }
}

/// Ammo grant region with descriptor register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmmoGrant {
    pub entry: i64,
    pub join: i64,
    pub descriptor: &'static str,
    pub is_add: bool,
}

/// Give command profile fields.
#[derive(Clone, Debug, PartialEq)]
pub struct GiveProfile {
    pub entry: i64,
    pub weapons: i64,
    pub ammo: i64,
    pub unknown: Region,
    pub ammo_grants: Vec<AmmoGrant>,
    pub argc: i64,
    pub argv: i64,
}

/// Command client offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandClient {
    pub pointer: i64,
    pub weapon: i64,
    pub ammo_index: Option<i64>,
    pub inventory: i64,
}

/// Items table shape.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemsTable {
    pub weapon_flag: i64,
    pub ammunition_flag: i64,
    pub table: i64,
    pub stride: i64,
    pub count: i64,
    pub classname: i64,
    pub flags: i64,
    pub icon: i64,
    pub ammo_name: Option<(i64, i64)>,
    pub ammo_index_offset: Option<i64>,
}

/// Primary command profile.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandProfile {
    pub digest: &'static str,
    pub abi: Abi,
    pub give: GiveProfile,
    pub drop_entry: i64,
    pub drop_eligibility: Region,
    pub client: CommandClient,
    pub items: ItemsTable,
}

/// `nativePrimaryCommandProfile`.
pub fn native_primary_command_profile(digest: &str) -> Option<CommandProfile> {
    let digest: &'static str = match digest {
        XATRIX_DIGEST => XATRIX_DIGEST,
        XATRIX_1998_DIGEST => XATRIX_1998_DIGEST,
        RERELEASE_DIGEST => RERELEASE_DIGEST,
        _ => return None,
    };
    let classic_abi = Abi { pointer_bytes: 4, is_64: false };
    let retail_abi = Abi { pointer_bytes: 8, is_64: true };
    match digest {
        XATRIX_DIGEST => Some(CommandProfile {
            digest,
            abi: classic_abi,
            give: GiveProfile {
                entry: 0x3140, weapons: 0x3256, ammo: 0x32af,
                unknown: Region { entry: 0x3455, join: 0x3466 },
                ammo_grants: vec![
                    AmmoGrant { entry: 0x34ce, join: 0x34d5, descriptor: "rsi", is_add: false },
                    AmmoGrant { entry: 0x34db, join: 0x34f3, descriptor: "rsi", is_add: true },
                ],
                argc: 0x7677c, argv: 0x76780,
            },
            drop_entry: 0x307c0,
            drop_eligibility: Region { entry: 0x307e7, join: 0x3083b },
            client: CommandClient { pointer: 0x54, weapon: 0x704, ammo_index: Some(0xdc8), inventory: 0x2e4 },
            items: ItemsTable { weapon_flag: 1, ammunition_flag: 2, table: 0x4b828, stride: 76, count: 48, classname: 0, flags: 0x38, icon: 0x24, ammo_name: Some((0x34, 0x28)), ammo_index_offset: None },
        }),
        XATRIX_1998_DIGEST => Some(CommandProfile {
            digest,
            abi: classic_abi,
            give: GiveProfile {
                entry: 0x2b60, weapons: 0x2c76, ammo: 0x2ccf,
                unknown: Region { entry: 0x2e75, join: 0x2e86 },
                ammo_grants: vec![
                    AmmoGrant { entry: 0x2eee, join: 0x2ef5, descriptor: "rsi", is_add: false },
                    AmmoGrant { entry: 0x2efb, join: 0x2f13, descriptor: "rsi", is_add: true },
                ],
                argc: 0x73f5c, argv: 0x73f60,
            },
            drop_entry: 0x2fda0,
            drop_eligibility: Region { entry: 0x2fdc7, join: 0x2fe1b },
            client: CommandClient { pointer: 0x54, weapon: 0x704, ammo_index: Some(0xdbc), inventory: 0x2e4 },
            items: ItemsTable { weapon_flag: 1, ammunition_flag: 2, table: 0x497c8, stride: 72, count: 48, classname: 0, flags: 0x38, icon: 0x24, ammo_name: Some((0x34, 0x28)), ammo_index_offset: None },
        }),
        _ => Some(CommandProfile {
            digest,
            abi: retail_abi,
            give: GiveProfile {
                entry: 0x56de0, weapons: 0x57372, ammo: 0x573f7,
                unknown: Region { entry: 0x57091, join: 0x5781d },
                ammo_grants: vec![
                    AmmoGrant { entry: 0x57127, join: 0x5712e, descriptor: "rdi", is_add: false },
                    AmmoGrant { entry: 0x57133, join: 0x5713d, descriptor: "rdi", is_add: true },
                ],
                argc: 0x1da780, argv: 0x1da788,
            },
            drop_entry: 0xd5ec0,
            drop_eligibility: Region { entry: 0xd5eed, join: 0xd5f30 },
            client: CommandClient { pointer: 0x78, weapon: 0xbe8, ammo_index: None, inventory: 0xa80 },
            items: ItemsTable { weapon_flag: 1, ammunition_flag: 2, table: 0x195320, stride: 192, count: 84, classname: 8, flags: 0x7c, icon: 0x50, ammo_name: None, ammo_index_offset: Some(0x74) },
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_profiles_gate_by_digest() {
        let classic = native_primary_drop_profile(XATRIX_DIGEST).unwrap();
        assert_eq!(classic.abi.pointer_bytes, 4);
        assert_eq!(classic.client.pending, 0xddc);
        assert_eq!(classic.consumer, None);
        let older = native_primary_drop_profile(XATRIX_1998_DIGEST).unwrap();
        assert_eq!(older.client.pending, 0xdd0);
        assert_eq!(older.named, 0x3280);
        let retail = native_primary_drop_profile(RERELEASE_DIGEST).unwrap();
        assert_eq!(retail.abi.pointer_bytes, 8);
        assert!(retail.consumer.is_some());
        assert_eq!(native_primary_drop_profile("sha256:0000"), None);
    }

    #[test]
    #[test]
    fn command_profiles_gate_and_shape() {
        let classic = native_primary_command_profile(XATRIX_DIGEST).unwrap();
        assert_eq!(classic.items.stride, 76);
        assert_eq!(classic.client.ammo_index, Some(0xdc8));
        assert_eq!(classic.give.ammo_grants.len(), 2);
        let older = native_primary_command_profile(XATRIX_1998_DIGEST).unwrap();
        assert_eq!(older.items.stride, 72);
        assert_eq!(older.client.ammo_index, Some(0xdbc));
        let retail = native_primary_command_profile(RERELEASE_DIGEST).unwrap();
        assert_eq!(retail.items.stride, 192);
        assert_eq!(retail.items.count, 84);
        assert_eq!(retail.client.ammo_index, None);
        assert_eq!(retail.give.ammo_grants[0].descriptor, "rdi");
        assert!(retail.give.ammo_grants[1].is_add);
        assert_eq!(native_primary_command_profile("sha256:0000"), None);
    }

    #[test]
    fn inventory_counts_differ_by_abi() {
        let classic = native_primary_inventory_profile(XATRIX_DIGEST).unwrap();
        assert_eq!(classic.count, 256);
        assert_eq!(classic.empty, -1);
        let retail = native_primary_inventory_profile(RERELEASE_DIGEST).unwrap();
        assert_eq!(retail.count, 84);
        assert_eq!(retail.empty, 0);
        assert_eq!(retail.selection_writes.len(), 3);
        assert_eq!(classic.prototypes.weapon, retail.prototypes.weapon);
        assert_eq!(native_primary_inventory_profile("sha256:0000"), None);
    }
}
