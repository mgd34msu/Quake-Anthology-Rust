// SPDX-License-Identifier: GPL-2.0-or-later
//! Native primary drop and inventory profiles.
//! Pure digest-gated data of `src/compat/q2/native-primary-drop-profile.ts`
//! and `src/compat/q2/native-primary-inventory-profile.ts`: per-build
//! client record offsets, entry maps, and inventory counts.
//!
//! Compatibility section (appended): ports of
//! `src/compat/q2/native-primary-profiles.ts` readers,
//! `src/compat/q2/native-primary-validation.ts`
//! (`validateNativePrimary`), and `src/compat/q2/compatibility.ts`
//! (`parseNativeCompatibility`) over `serde_json` + `PeFile`.
//!
//! NEEDS-LIB-REGISTRATION: already registered (`pub mod native_primary_profiles;`).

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

// --- `native-primary-profiles.ts` / `compatibility.ts` /
// --- `native-primary-validation.ts` compatibility section ---

use serde_json::Value;

/// Declared primary service offsets (JSON `primary` slice).
#[derive(Clone, Debug, PartialEq)]
pub struct DeclaredPrimary {
    pub digest: String,
    pub edition: String,
    pub entity_client: i64,
    pub inventory_client: i64,
    pub inventory_cursor: i64,
    pub inventory_count: i64,
    pub command_weapon: i64,
    pub drop_weapon: i64,
    pub drop_cursor: i64,
    pub items_table: i64,
    pub items_stride: i64,
    pub items_count: i64,
    pub items_classname: i64,
    pub items_flags: i64,
    pub supply_flags: i64,
    pub weapon_flag: i64,
    pub time_address: i64,
    pub dispatcher_rva: i64,
    pub spawn_entry: i64,
    pub client_byte_length: i64,
}

fn json_field<'a>(value: &'a Value, key: &str) -> Result<&'a Value, String> {
    value
        .get(key)
        .ok_or_else(|| format!("native compatibility missing field {key}"))
}

fn json_int(value: &Value, key: &str) -> Result<i64, String> {
    let field = json_field(value, key)?;
    field
        .as_i64()
        .ok_or_else(|| format!("native compatibility field {key} must be an integer"))
}

fn json_offset(value: &Value, key: &str) -> Result<i64, String> {
    let offset = json_int(value, key)?;
    crate::native_primary_reader::native_offset(offset)
}

fn json_digest(value: &Value, key: &str) -> Result<String, String> {
    let field = json_field(value, key)?;
    let digest = field
        .as_str()
        .ok_or_else(|| format!("native compatibility field {key} must be a digest"))?;
    if !digest.starts_with("sha256:") || digest.len() != 71 {
        return Err("native primary declaration differs from the selected artifact or API".to_string());
    }
    Ok(digest.to_string())
}

fn json_string(value: &Value, key: &str) -> Result<String, String> {
    json_field(value, key)?
        .as_str()
        .map(|value| value.to_string())
        .ok_or_else(|| format!("native compatibility field {key} must be a string"))
}

/// `parseNativeCompatibility` in `compatibility.ts`.
pub fn parse_native_compatibility(
    document: &Value,
    requested_path: &str,
    requested_digest: &str,
    requested_api: i64,
) -> Result<Option<DeclaredPrimary>, String> {
    if document.get("version").and_then(|value| value.as_i64()) != Some(1) {
        return Err("native-compatibility.json version must be 1".to_string());
    }
    let modules = document
        .get("modules")
        .and_then(|value| value.as_array())
        .ok_or_else(|| "native-compatibility.json requires modules".to_string())?;
    let mut seen: Vec<String> = Vec::new();
    let mut selected: Option<DeclaredPrimary> = None;
    for entry in modules {
        let path = json_string(entry, "artifactPath")?;
        let key = path.to_lowercase();
        if seen.contains(&key) {
            return Err("duplicate native module declaration".to_string());
        }
        seen.push(key.clone());
        let digest = json_digest(entry, "artifactDigest")?;
        let api = json_int(entry, "apiVersion")?;
        if api != 3 && api != 2023 {
            return Err("native primary declaration differs from the selected artifact or API".to_string());
        }
        if key != requested_path.to_lowercase() {
            continue;
        }
        if digest != requested_digest || api != requested_api {
            return Err("native primary declaration differs from the selected artifact or API".to_string());
        }
        let primary = json_field(entry, "primary")?;
        let weapons = json_field(primary, "weapons")?;
        let entity = json_field(weapons, "entity")?;
        let inventory = json_field(primary, "inventory")?;
        let commands = json_field(primary, "commands")?;
        let drop = json_field(primary, "drop")?;
        let pickups = json_field(primary, "pickups")?;
        let drop_client = json_field(drop, "client")?;
        let command_client = json_field(commands, "client")?;
        let command_items = json_field(commands, "items")?;
        let supply = json_field(pickups, "supply")?;
        let pickup_items = json_field(pickups, "items")?;
        let dispatcher = json_field(weapons, "dispatcher")?;
        let time = json_field(weapons, "time")?;
        let spawn = json_field(weapons, "spawn")?;
        let client = json_field(weapons, "client")?;
        let entity_client = json_offset(entity, "client")?;
        let inventory_client = json_offset(inventory, "client")?;
        let command_pointer = json_offset(command_client, "pointer")?;
        let drop_pointer = json_offset(drop_client, "pointer")?;
        let supply_client = json_offset(supply, "client")?;
        let command_inventory = json_offset(command_client, "inventory")?;
        let drop_inventory = json_offset(drop_client, "inventory")?;
        let supply_inventory = json_offset(supply, "inventory")?;
        let command_table = json_offset(command_items, "table")?;
        let pickup_table = json_offset(pickup_items, "table")?;
        let command_stride = json_int(command_items, "stride")?;
        let pickup_stride = json_int(pickup_items, "stride")?;
        let command_count = json_int(command_items, "count")?;
        let pickup_count = json_int(pickup_items, "count")?;
        let inventory_count = json_int(inventory, "count")?;
        if entity_client != inventory_client
            || command_pointer != inventory_client
            || drop_pointer != inventory_client
            || supply_client != inventory_client
            || command_inventory != supply_inventory
            || drop_inventory != supply_inventory
            || command_inventory != json_offset(inventory, "inventory")?
        {
            return Err("primary services disagree about their source client or item storage".to_string());
        }
        if command_table != pickup_table
            || command_stride != pickup_stride
            || command_count != pickup_count
            || command_count > inventory_count
        {
            return Err("primary services disagree about their source client or item storage".to_string());
        }
        let dispatcher_entry = json_field(dispatcher, "entry")?;
        if json_string(dispatcher_entry, "kind")? != "rva" {
            return Err("Primary source dispatcher requires a declared executable address".to_string());
        }
        let dispatcher_rva = json_offset(dispatcher_entry, "rva")?;
        selected = Some(DeclaredPrimary {
            digest: digest.clone(),
            edition: if api == 3 { "classic".to_string() } else { "rerelease".to_string() },
            entity_client,
            inventory_client,
            inventory_cursor: json_offset(inventory, "cursor")?,
            inventory_count,
            command_weapon: json_offset(command_client, "weapon")?,
            drop_weapon: json_offset(drop_client, "weapon")?,
            drop_cursor: json_offset(drop_client, "cursor")?,
            items_table: command_table,
            items_stride: command_stride,
            items_count: command_count,
            items_classname: json_offset(command_items, "classname")?,
            items_flags: json_offset(command_items, "flags")?,
            supply_flags: json_offset(supply, "flags")?,
            weapon_flag: json_int(command_items, "weaponFlag")?,
            time_address: json_offset(time, "address")?,
            dispatcher_rva,
            spawn_entry: json_offset(spawn, "entry")?,
            client_byte_length: json_int(client, "byteLength")?,
        });
    }
    Ok(selected)
}

#[allow(dead_code)]
fn scalar_width(encoding: &str) -> Result<i64, String> {
    match encoding {
        "int8" | "uint8" => Ok(1),
        "int16" | "uint16" => Ok(2),
        "int32" | "uint32" | "float32" => Ok(4),
        "int64" | "uint64" | "float64" => Ok(8),
        _ => Err("Native primary field has no declared source record".to_string()),
    }
}

fn image_bound(offset: i64, bytes: i64, pe: &crate::pe::PeFile, execute: bool) -> Result<(), String> {
    if offset < 0 || bytes < 1 || offset + bytes > pe.image_size as i64 {
        return Err("Native primary field exceeds its declared source record".to_string());
    }
    let offset = offset as u32;
    let end = offset + bytes as u32;
    let ok = pe.sections.iter().any(|section| {
        offset >= section.rva
            && end <= section.rva + section.mapped_size
            && if execute {
                section.permissions.contains("execute")
            } else {
                section.permissions != "none"
            }
    });
    if !ok {
        return Err("Native primary address has no matching image section".to_string());
    }
    Ok(())
}

fn record_bound(offset: i64, bytes: i64, limit: i64) -> Result<(), String> {
    if offset < 0 || bytes < 1 || offset + bytes > limit {
        return Err("Native primary field exceeds its declared source record".to_string());
    }
    Ok(())
}

/// `validateNativePrimary` in `native-primary-validation.ts` (declared slice).
pub fn validate_native_primary(primary: &DeclaredPrimary, pe: &crate::pe::PeFile) -> Result<(), String> {
    let client_bytes = primary.client_byte_length;
    image_bound(primary.dispatcher_rva, 1, pe, true)?;
    image_bound(primary.spawn_entry, 1, pe, true)?;
    image_bound(primary.time_address, 4, pe, false)?;
    image_bound(primary.items_table, primary.items_count * primary.items_stride, pe, false)?;
    record_bound(primary.entity_client, 4, client_bytes)?;
    record_bound(primary.inventory_cursor, 4, client_bytes)?;
    record_bound(primary.command_weapon, pe.pointer_bytes as i64, client_bytes)?;
    record_bound(primary.drop_weapon, pe.pointer_bytes as i64, client_bytes)?;
    record_bound(primary.items_classname, pe.pointer_bytes as i64, primary.items_stride)?;
    record_bound(primary.items_flags, 4, primary.items_stride)?;
    record_bound(primary.supply_flags, 4, primary.items_stride)?;
    if primary.weapon_flag != 1 && primary.weapon_flag != 2 {
        return Err("Native primary interfaces disagree about original source fields".to_string());
    }
    if primary.inventory_client != primary.entity_client || primary.inventory_cursor != primary.drop_cursor {
        return Err("Native primary interfaces disagree about original source fields".to_string());
    }
    if primary.command_weapon != primary.drop_weapon {
        return Err("Native primary interfaces disagree about original source fields".to_string());
    }
    let expected_client = if primary.edition == "classic" { 84 } else { 120 };
    if primary.inventory_client != expected_client {
        return Err("Native client pointer differs from the selected public game API".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod compatibility_tests {
    use super::*;

    fn pe() -> crate::pe::PeFile {
        crate::pe::PeFile {
            is_64bit: false,
            pointer_bytes: 4,
            preferred_base: 0x100000,
            entry_point_rva: 0x1000,
            image_size: 0x10000,
            header_size: 0x400,
            section_alignment: 0x1000,
            file_alignment: 0x200,
            characteristics: 2,
            dll_characteristics: 0,
            sections: vec![
                crate::pe::PeSection {
                    name: ".text".to_string(),
                    rva: 0x1000,
                    virtual_size: 0x1000,
                    mapped_size: 0x1000,
                    raw_offset: 0x400,
                    raw_size: 0x1000,
                    characteristics: 0,
                    permissions: "read-execute",
                },
                crate::pe::PeSection {
                    name: ".data".to_string(),
                    rva: 0x2000,
                    virtual_size: 0x1000,
                    mapped_size: 0x1000,
                    raw_offset: 0x1400,
                    raw_size: 0x1000,
                    characteristics: 0,
                    permissions: "read-write",
                },
            ],
            directories: vec![],
        }
    }

    fn primary_value() -> Value {
        serde_json::json!({
            "version": 1,
            "modules": [{
                "artifactPath": "game.dll",
                "artifactDigest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "apiVersion": 3,
                "primary": {
                    "weapons": {
                        "dispatcher": {"entry": {"kind": "rva", "rva": 0x1000}, "record": "entity", "argument": 0, "arguments": 1},
                        "spawn": {"entry": 0x1010},
                        "time": {"address": 0x2000, "encoding": "int32", "milliseconds": 16},
                        "entity": {"client": 84},
                        "client": {"byteLength": 4096}
                    },
                    "inventory": {"client": 84, "inventory": 100, "count": 48, "cursor": 96},
                    "commands": {"client": {"pointer": 84, "weapon": 200, "inventory": 100}, "items": {"table": 0x2000, "stride": 76, "count": 4, "classname": 0, "flags": 8, "weaponFlag": 1}},
                    "drop": {"client": {"pointer": 84, "inventory": 100, "weapon": 200, "cursor": 96}},
                    "pickups": {"supply": {"client": 84, "inventory": 100, "flags": 8}, "items": {"table": 0x2000, "stride": 76, "count": 4}}
                }
            }]
        })
    }

    #[test]
    fn parse_selects_declared_module() {
        let value = primary_value();
        let primary = parse_native_compatibility(
            &value,
            "GAME.DLL",
            "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            3,
        )
        .unwrap()
        .unwrap();
        assert_eq!(primary.edition, "classic");
        assert_eq!(primary.inventory_client, 84);
        validate_native_primary(&primary, &pe()).unwrap();
    }

    #[test]
    fn parse_rejects_digest_mismatch() {
        let value = primary_value();
        let error = parse_native_compatibility(&value, "game.dll", "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", 3)
            .unwrap_err();
        assert!(error.contains("differs from the selected artifact"));
    }

    #[test]
    fn parse_rejects_disagreeing_services() {
        let mut value = primary_value();
        value["modules"][0]["primary"]["inventory"]["client"] = serde_json::json!(85);
        let error = parse_native_compatibility(
            &value,
            "game.dll",
            "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            3,
        )
        .unwrap_err();
        assert!(error.contains("disagree"));
    }

    #[test]
    fn validate_rejects_unmapped_entries() {
        let mut primary = parse_native_compatibility(
            &primary_value(),
            "game.dll",
            "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            3,
        )
        .unwrap()
        .unwrap();
        primary.spawn_entry = 0x9000;
        let error = validate_native_primary(&primary, &pe()).unwrap_err();
        assert!(error.contains("no matching image section"));
    }
}

