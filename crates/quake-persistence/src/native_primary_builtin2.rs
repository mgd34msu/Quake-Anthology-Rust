// SPDX-License-Identifier: GPL-2.0-or-later
//! Built-in native primary player/commands/inventory/drop/pickup
//! profiles (classic + retail tables).
//! Port of `compat/q2/native-primary-player-profile.ts`,
//! `native-primary-command-profile.ts`,
//! `native-primary-inventory-profile.ts`,
//! `native-primary-drop-profile.ts` and
//! `compat/q2/classic/pickup-profile.ts`.

use crate::native_primary_builtin::{RETAIL_DIGEST, XATRIX_DIGEST, XATRIX1998_DIGEST};
use crate::native_primary_profiles::{
    NativePickupGrant, NativePrimaryCommands, NativePrimaryDrop, NativePrimaryInventory,
    NativePrimaryPickups, NativePrimaryPlayer,
};
use crate::native_primary_reader::{GuestSignature, NativeAbi};

fn classic_abi() -> NativeAbi {
    NativeAbi {
        kind: "windows-i386".to_owned(),
        image: "pe32".to_owned(),
        call: "cdecl".to_owned(),
        pointer_bytes: 4,
    }
}

/// `nativePrimaryPlayerProfile` dispatch.
pub fn native_primary_player_profile(digest: &str) -> Option<NativePrimaryPlayer> {
    match digest {
        XATRIX1998_DIGEST => Some(NativePrimaryPlayer {
            spawn: 0x307e0,
            objectives_kind: "none".to_owned(),
            objectives_entry: None,
            command_angles: 0xd84,
            velocity: 0x178,
            forward: None,
            has_match: true,
        }),
        XATRIX_DIGEST => Some(NativePrimaryPlayer {
            spawn: 0x312a0,
            objectives_kind: "none".to_owned(),
            objectives_entry: None,
            command_angles: 0xd8c,
            velocity: 0x178,
            forward: None,
            has_match: true,
        }),
        RETAIL_DIGEST => Some(NativePrimaryPlayer {
            spawn: 0xd9050,
            objectives_kind: "entry".to_owned(),
            objectives_entry: Some(0x11eb10),
            command_angles: 0x17cc,
            velocity: 0x694,
            forward: Some(0x19a4),
            has_match: true,
        }),
        _ => None,
    }
}

/// `nativePrimaryCommandProfile` dispatch.
pub fn native_primary_command_profile(digest: &str) -> Option<NativePrimaryCommands> {
    match digest {
        XATRIX_DIGEST => Some(NativePrimaryCommands {
            give_entry: 0x3140,
            give_weapons: 0x3256,
            give_ammo: 0x32af,
            give_unknown: (0x3455, 0x3466),
            give_argc: 0x7677c,
            give_argv: 0x76780,
            drop_entry: 0x307c0,
            drop_eligibility: (0x307e7, 0x3083b),
            client_pointer: 0x54,
            client_weapon: 0x704,
            client_ammo_index: Some(0xdc8),
            client_inventory: 0x2e4,
            items_table: 0x4b828,
            items_stride: 76,
            items_count: 48,
            items_classname: 0,
            items_flags: 0x38,
            items_weapon_flag: 1,
            items_ammunition_flag: 2,
            items_icon: 0x24,
            ammo_kind: "name".to_owned(),
            ammo_offset: 0x34,
            ammo_label: Some(0x28),
        }),
        XATRIX1998_DIGEST => Some(NativePrimaryCommands {
            give_entry: 0x2b60,
            give_weapons: 0x2c76,
            give_ammo: 0x2ccf,
            give_unknown: (0x2e75, 0x2e86),
            give_argc: 0x73f5c,
            give_argv: 0x73f60,
            drop_entry: 0x2fda0,
            drop_eligibility: (0x2fdc7, 0x2fe1b),
            client_pointer: 0x54,
            client_weapon: 0x704,
            client_ammo_index: Some(0xdbc),
            client_inventory: 0x2e4,
            items_table: 0x497c8,
            items_stride: 72,
            items_count: 48,
            items_classname: 0,
            items_flags: 0x38,
            items_weapon_flag: 1,
            items_ammunition_flag: 2,
            items_icon: 0x24,
            ammo_kind: "name".to_owned(),
            ammo_offset: 0x34,
            ammo_label: Some(0x28),
        }),
        RETAIL_DIGEST => Some(NativePrimaryCommands {
            give_entry: 0x56de0,
            give_weapons: 0x57372,
            give_ammo: 0x573f7,
            give_unknown: (0x57091, 0x5781d),
            give_argc: 0x1da780,
            give_argv: 0x1da788,
            drop_entry: 0xd5ec0,
            drop_eligibility: (0xd5eed, 0xd5f30),
            client_pointer: 0x78,
            client_weapon: 0xbe8,
            client_ammo_index: None,
            client_inventory: 0xa80,
            items_table: 0x195320,
            items_stride: 192,
            items_count: 84,
            items_classname: 8,
            items_flags: 0x7c,
            items_weapon_flag: 1,
            items_ammunition_flag: 2,
            items_icon: 0x50,
            ammo_kind: "index".to_owned(),
            ammo_offset: 0x74,
            ammo_label: None,
        }),
        _ => None,
    }
}

/// `nativePrimaryInventoryProfile` dispatch.
pub fn native_primary_inventory_profile(digest: &str) -> Option<NativePrimaryInventory> {
    match digest {
        XATRIX_DIGEST => Some(NativePrimaryInventory {
            client: 0x54,
            inventory: 0x2e4,
            count: 256,
            cursor: 0x2e0,
            empty_flag: -1,
            prototype_weapon: "q2:weapon_blaster".to_owned(),
            prototype_ammunition: "q2:ammo_shells".to_owned(),
            prototype_usable: "q2:item_quad".to_owned(),
            prototype_passive: "q2:key_data_cd".to_owned(),
            prototype_droppable: "q2:item_quad".to_owned(),
            prototype_undroppable: "q2:weapon_blaster".to_owned(),
            selection_writes: vec![(0x2e0, 4)],
            next_region: (0x2fe0, 0x306a),
            next_scan: 0x3003,
            next_menu_argument: false,
            previous_region: (0x3070, 0x30ff),
            previous_scan: 0x3093,
            validate_entry: 0x3110,
            validate_scan: None,
            use_region: (0x3a60, 0x3abe),
            use_call: 0x3abc,
            named_use_region: (0x36d0, 0x384f),
            named_use_call: 0x384c,
            named_use_lookup_call: 0x36dd,
            named_use_lookup_return: 0x36e2,
        }),
        XATRIX1998_DIGEST => Some(NativePrimaryInventory {
            client: 0x54,
            inventory: 0x2e4,
            count: 256,
            cursor: 0x2e0,
            empty_flag: -1,
            prototype_weapon: "q2:weapon_blaster".to_owned(),
            prototype_ammunition: "q2:ammo_shells".to_owned(),
            prototype_usable: "q2:item_quad".to_owned(),
            prototype_passive: "q2:key_data_cd".to_owned(),
            prototype_droppable: "q2:item_quad".to_owned(),
            prototype_undroppable: "q2:weapon_blaster".to_owned(),
            selection_writes: vec![(0x2e0, 4)],
            next_region: (0x2a30, 0x2a9f),
            next_scan: 0x2a4b,
            next_menu_argument: false,
            previous_region: (0x2ab0, 0x2b24),
            previous_scan: 0x2ad0,
            validate_entry: 0x2b30,
            validate_scan: None,
            use_region: (0x3480, 0x34db),
            use_call: 0x34d9,
            named_use_region: (0x30f0, 0x326f),
            named_use_call: 0x326c,
            named_use_lookup_call: 0x30fd,
            named_use_lookup_return: 0x3102,
        }),
        RETAIL_DIGEST => Some(NativePrimaryInventory {
            client: 0x78,
            inventory: 0xa80,
            count: 84,
            cursor: 0xa70,
            empty_flag: 0,
            prototype_weapon: "q2:weapon_blaster".to_owned(),
            prototype_ammunition: "q2:ammo_shells".to_owned(),
            prototype_usable: "q2:item_quad".to_owned(),
            prototype_passive: "q2:key_data_cd".to_owned(),
            prototype_droppable: "q2:item_quad".to_owned(),
            prototype_undroppable: "q2:weapon_blaster".to_owned(),
            selection_writes: vec![(0xa70, 4), (0xa78, 8), (0x10c, 2)],
            next_region: (0x56a40, 0x56b1e),
            next_scan: 0x56a76,
            next_menu_argument: true,
            previous_region: (0x56b30, 0x56c84),
            previous_scan: 0x56bde,
            validate_entry: 0x56c90,
            validate_scan: Some((0x56ca6, 0x56d14)),
            use_region: (0x58670, 0x5877b),
            use_call: 0x58775,
            named_use_region: (0x581f0, 0x583c2),
            named_use_call: 0x583bc,
            named_use_lookup_call: 0x582cf,
            named_use_lookup_return: 0x582d4,
        }),
        _ => None,
    }
}

/// `nativePrimaryDropProfile` dispatch.
pub fn native_primary_drop_profile(digest: &str) -> Option<NativePrimaryDrop> {
    match digest {
        XATRIX_DIGEST => Some(NativePrimaryDrop {
            client_pointer: 0x54,
            client_inventory: 0x2e4,
            client_cursor: 0x2e0,
            client_weapon: 0x704,
            client_pending: 0xddc,
            named: 0x3860,
            inventory_entry: 0x3c80,
            inventory_admitted: 0x3c8b,
            find: 0x9590,
            lookup_return: 0x3872,
            allocate: 0xad00,
            free: 0x19140,
            callbacks: vec![(0x39dc, 0x39df), (0x3cdc, 0x3cde)],
            debits: vec![(0x36b57, 0x36b59), (0xa5ab, 0xa5ae)],
            consumer: None,
        }),
        XATRIX1998_DIGEST => Some(NativePrimaryDrop {
            client_pointer: 0x54,
            client_inventory: 0x2e4,
            client_cursor: 0x2e0,
            client_weapon: 0x704,
            client_pending: 0xdd0,
            named: 0x3280,
            inventory_entry: 0x3680,
            inventory_admitted: 0x368b,
            find: 0x8de0,
            lookup_return: 0x3292,
            allocate: 0xa540,
            free: 0x18750,
            callbacks: vec![(0x33fc, 0x33ff), (0x36d9, 0x36db)],
            debits: vec![(0x35707, 0x35709), (0x9dfb, 0x9dfe)],
            consumer: None,
        }),
        RETAIL_DIGEST => Some(NativePrimaryDrop {
            client_pointer: 0x78,
            client_inventory: 0xa80,
            client_cursor: 0xa70,
            client_weapon: 0xbe8,
            client_pending: 0x1898,
            named: 0x58410,
            inventory_entry: 0x58970,
            inventory_admitted: 0x58998,
            find: 0x660a0,
            lookup_return: 0x58541,
            allocate: 0x680c0,
            free: 0x96600,
            callbacks: vec![(0x58601, 0x58607), (0x58a22, 0x58a28)],
            debits: vec![(0xf0964, 0xf096b), (0x6749f, 0x674a3)],
            consumer: Some((0x674a6, 0x674ab)),
        }),
        _ => None,
    }
}

fn sig(params: &[&str], result: &str) -> GuestSignature {
    GuestSignature {
        parameters: params.iter().map(|p| (*p).to_owned()).collect(),
        result: result.to_owned(),
        variadic: false,
    }
}

/// `classic_grants` in `compat/q2/classic/pickup-profile.ts`.
struct GrantSpec {
    entry: u32,
    recipient: (u32, u32),
    resource: &'static str,
    ammo_entry: Option<u32>,
    weapon_tail: Option<(u32, u32, (u32, u32))>,
}

fn classic_grants(entries: &[GrantSpec]) -> Vec<NativePickupGrant> {
    entries
        .iter()
        .map(|spec| {
            let (supply_kind, supply_entry, supply_amount, supply_ammo_return, supply_settle, supply_autoswitch) =
                if let Some(entry) = spec.ammo_entry {
                    (
                        Some("ammo".to_owned()),
                        Some(entry),
                        None,
                        None,
                        None,
                        None,
                    )
                } else if let Some((ammo_return, settle, autoswitch)) = spec.weapon_tail {
                    (
                        Some("weapon".to_owned()),
                        None,
                        None,
                        Some(ammo_return),
                        Some(settle),
                        Some(autoswitch),
                    )
                } else {
                    (None, None, None, None, None, None)
                };
            NativePickupGrant {
                entry: spec.entry,
                recipient: spec.recipient,
                resource: spec.resource.to_owned(),
                consumers: Vec::new(),
                supply_kind,
                supply_entry,
                supply_amount,
                supply_ammo_return,
                supply_settle,
                supply_autoswitch,
            }
        })
        .collect()
}

fn grant(
    entry: u32,
    recipient: (u32, u32),
    resource: &'static str,
) -> GrantSpec {
    GrantSpec {
        entry,
        recipient,
        resource,
        ammo_entry: None,
        weapon_tail: None,
    }
}

fn grant_ammo(entry: u32, recipient: (u32, u32), ammo_entry: u32) -> GrantSpec {
    GrantSpec {
        entry,
        recipient,
        resource: "inventory",
        ammo_entry: Some(ammo_entry),
        weapon_tail: None,
    }
}

fn grant_weapon(
    entry: u32,
    recipient: (u32, u32),
    ammo_return: u32,
    settle: u32,
    autoswitch: (u32, u32),
) -> GrantSpec {
    GrantSpec {
        entry,
        recipient,
        resource: "inventory",
        ammo_entry: None,
        weapon_tail: Some((ammo_return, settle, autoswitch)),
    }
}

/// `classicPickupProfile` dispatch.
pub fn classic_pickup_profile(digest: &str) -> Option<NativePrimaryPickups> {
    match digest {
        XATRIX_DIGEST => Some(NativePrimaryPickups {
            touch: 0xab00,
            grant_return: 0xab38,
            targets_return: 0xac90,
            touch_signature: sig(&["pointer", "pointer", "pointer", "pointer"], "void"),
            grant_signature: sig(&["pointer", "pointer"], "int32"),
            grants: classic_grants(&[
                grant(0xa780, (0xa795, 0xa8cb), "regular"),
                grant_ammo(0xa3e0, (0xa3e4, 0xa4b8), 0xa41c),
                grant_weapon(0x35ff0, (0x36064, 0x36077), 0x360dc, 0x360e5, (0x3614a, 0x3619b)),
                grant(0x9960, (0x996b, 0x9a72), "inventory"),
                grant(0x9ac0, (0x9acb, 0x9d98), "inventory"),
            ]),
            items_table: 0x4b828,
            items_stride: 76,
            items_count: 48,
            items_classname: 0,
            items_pickup: 4,
            entity_item: 0x288,
            entity_count: 0x214,
            entity_spawnflags: 0x11c,
            entity_inuse: 88,
            entity_inuse_bytes: 4,
            entity_generation: None,
            time_address: 0x76804,
            time_storage: "float32-seconds".to_owned(),
            supply_client: 0x54,
            supply_inventory: 0x2e4,
            supply_flags: 0x38,
            supply_weapon_flag: 1,
            ammo_entry: 0xa310,
            ammo_signature: sig(&["pointer", "pointer", "int32"], "int32"),
            ammo_stop: None,
            ammo_tag: 0x44,
            ammo_capacities: vec![0x6e4, 0x6e8, 0x6ec, 0x6f0, 0x6f4, 0x6f8, 0x6fc, 0x700],
            ammo_capacity_bytes: 4,
        }),
        XATRIX1998_DIGEST => Some(NativePrimaryPickups {
            touch: 0xa3a0,
            grant_return: 0xa3d8,
            targets_return: 0xa4ce,
            touch_signature: sig(&["pointer", "pointer", "pointer", "pointer"], "void"),
            grant_signature: sig(&["pointer", "pointer"], "int32"),
            grants: classic_grants(&[
                grant(0xa020, (0xa035, 0xa16b), "regular"),
                grant_ammo(0x9c30, (0x9c34, 0x9d08), 0x9c6c),
                grant_weapon(0x34c10, (0x34c84, 0x34c97), 0x34ce1, 0x34cea, (0x34d4f, 0x34da1)),
                grant(0x91b0, (0x91bb, 0x92c2), "inventory"),
                grant(0x9310, (0x931b, 0x95e8), "inventory"),
            ]),
            items_table: 0x497c8,
            items_stride: 72,
            items_count: 48,
            items_classname: 0,
            items_pickup: 4,
            entity_item: 0x288,
            entity_count: 0x214,
            entity_spawnflags: 0x11c,
            entity_inuse: 88,
            entity_inuse_bytes: 4,
            entity_generation: None,
            time_address: 0x73fe4,
            time_storage: "float32-seconds".to_owned(),
            supply_client: 0x54,
            supply_inventory: 0x2e4,
            supply_flags: 0x38,
            supply_weapon_flag: 1,
            ammo_entry: 0x9b60,
            ammo_signature: sig(&["pointer", "pointer", "int32"], "int32"),
            ammo_stop: None,
            ammo_tag: 0x40,
            ammo_capacities: vec![0x6e4, 0x6e8, 0x6ec, 0x6f0, 0x6f4, 0x6f8, 0x6fc, 0x700],
            ammo_capacity_bytes: 4,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatches() {
        assert!(native_primary_player_profile("sha256:unknown").is_none());
        assert_eq!(
            native_primary_player_profile(RETAIL_DIGEST).unwrap().forward,
            Some(0x19a4)
        );
        let retail_commands = native_primary_command_profile(RETAIL_DIGEST).unwrap();
        assert_eq!(retail_commands.items_count, 84);
        let classic_inventory = native_primary_inventory_profile(XATRIX_DIGEST).unwrap();
        assert_eq!(classic_inventory.count, 256);
        let retail_drop = native_primary_drop_profile(RETAIL_DIGEST).unwrap();
        assert!(retail_drop.consumer.is_some());
        let pickups = classic_pickup_profile(XATRIX_DIGEST).unwrap();
        assert_eq!(pickups.touch, 0xab00);
        assert_eq!(pickups.grants.len(), 5);
    }
}
