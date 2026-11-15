// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease combat and primary-protection bindings.
//! Port of `src/compat/q2/rerelease/combat-binding.ts`
//! (`RereleaseCombatBindings`: `notarget`, `bind` — armor read/validate/
//! write, traits, source damage) and `pickup-protection.ts`
//! (`withRereleasePrimaryProtection`). The armor/traits derivations live
//! in `q2_rerelease_bindings.rs`; this module reads and writes the
//! source-private bytes through the layout offsets below.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_rerelease_combat_binding;` to `lib.rs`.

use std::collections::HashMap;

use crate::q2_rerelease_bindings::{
    derive_armor, derive_traits, validate_armor_write as kernel_validate, ArmorState, CombatTraits,
    InventoryCapacity, InventorySource, PoweredState, RegularArmorState,
    RereleasePrimaryWorldProfile,
};
use crate::q2_rerelease_layout::Scalar;
use crate::q2_rerelease_public_state::{
    edict_layout, member, nested, private_client_prefix_layout, structure,
};
use crate::q2_rerelease_semantics::ResolvedInventoryItem;

// ---------------------------------------------------------------------
// Source-private field offsets (`g_local.h` prefixes in `layouts.ts`).
// ---------------------------------------------------------------------

fn private_edict_prefix() -> crate::q2_rerelease_layout::GuestLayout {
    structure(
        "edict_t_private_prefix",
        &[
            nested("shared", edict_layout()),
            member("spawn_count", Scalar::Int32),
            member("movetype", Scalar::Int32),
            member("flags", Scalar::Uint64),
        ],
    )
}

/// `source.at("flags")` in `source-state.ts`.
pub fn edict_flags_offset() -> usize {
    crate::q2_rerelease_layout::field_offset(&private_edict_prefix(), "flags").unwrap()
}

/// Source client field offsets (`RereleaseClientProfile` in
/// `client-profile.ts`): the retail profile carries sparse observed
/// offsets; the source profile derives its prefix from `layouts.ts`.
/// Fields the profile layout lacks stay `None`, exactly as TS
/// `fieldOffset` throws for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceClientOffsets {
    pub inventory: usize,
    pub ctf_team: Option<usize>,
    pub invincible_time: Option<usize>,
}

/// Retail observed offsets (`retailRereleaseClientProfile`).
pub fn retail_client_offsets() -> SourceClientOffsets {
    let mut offsets = SourceClientOffsets {
        inventory: 0,
        ctf_team: None,
        invincible_time: None,
    };
    for (name, offset, _, _) in crate::q2_rerelease_client_profile::retail_observed_fields() {
        match name {
            "pers.inventory" => offsets.inventory = offset as usize,
            "resp.ctf_team" => offsets.ctf_team = Some(offset as usize),
            "invincible_time" => offsets.invincible_time = Some(offset as usize),
            _ => {}
        }
    }
    offsets
}

/// Source prefix offsets (`sourceRereleaseClientProfile` over
/// `privateClientPrefixLayout`).
pub fn source_client_offsets() -> SourceClientOffsets {
    let layout = private_client_prefix_layout();
    let inventory = crate::q2_rerelease_layout::field_offset(&layout, "pers.inventory").unwrap();
    SourceClientOffsets {
        inventory,
        ctf_team: None,
        invincible_time: None,
    }
}

/// `client()` in TS, returning the client pointer word.
pub fn client_pointer(edict: &[u8]) -> Option<u64> {
    let offset = crate::q2_rerelease_layout::field_offset(&edict_layout(), "client").unwrap();
    let value = read_u64(edict, offset);
    if value == 0 {
        None
    } else {
        Some(value)
    }
}

/// `source.at("flags")` watch range waiters in `pickup-protection.ts`
/// (8 bytes of the edict flags word).
pub fn protection_flags_offset() -> usize {
    edict_flags_offset()
}

/// `client.at("pers.inventory")` watch range length in
/// `pickup-protection.ts`.
pub fn protection_inventory_length(profile: &RereleasePrimaryWorldProfile) -> usize {
    profile.inventory_count * 4
}

// ---------------------------------------------------------------------
// Byte helpers.
// ---------------------------------------------------------------------

fn read_i32(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn read_u64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

fn read_i64(bytes: &[u8], offset: usize) -> i64 {
    i64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn write_i32(bytes: &mut [u8], offset: usize, value: i32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

// ---------------------------------------------------------------------
// Inventory resolution and protection values.
// ---------------------------------------------------------------------

/// `rereleaseInventoryItems(module, ...)` in `combat-binding.ts`,
/// over the profile's declared inventory rows.
pub fn resolve_inventory(
    profile: &RereleasePrimaryWorldProfile,
    lookup: &dyn Fn(&str) -> Option<i64>,
) -> Result<Vec<ResolvedInventoryItem>, String> {
    let rows: Vec<crate::q2_rerelease_semantics::InventoryRow> = profile
        .inventory
        .iter()
        .map(|row| {
            let (source_kind, source_index, source_name) = match &row.source {
                InventorySource::Classname(name) => ("name", None, Some(name.clone())),
                InventorySource::Index(index) => ("index", Some(*index as i64), None),
                InventorySource::Remaining => ("remaining", None, None),
            };
            crate::q2_rerelease_semantics::InventoryRow {
                item: row.item.clone(),
                source_kind: source_kind.to_string(),
                source_index,
                source_name,
                capacity: match &row.capacity {
                    InventoryCapacity::Ammo(_) => 0,
                    InventoryCapacity::Fixed(count) => *count as i64,
                },
            }
        })
        .collect();
    crate::q2_rerelease_semantics::rerelease_inventory_items(
        &rows,
        profile.inventory_count as i64,
        &profile.armor.cells,
        profile.armor.cells_index as i64,
        lookup,
    )
}

fn item_source_index(items: &[ResolvedInventoryItem], item: &str) -> Result<i64, String> {
    items
        .iter()
        .find(|entry| entry.item == item)
        .map(|entry| entry.source_index)
        .ok_or_else(|| format!("Native armor item is absent: {item}"))
}

fn inventory_count(client: &[u8], base: usize, source_index: i64) -> i32 {
    read_i32(client, base + source_index as usize * 4)
}

/// Protection values from the armor info table (`damage.entries`
/// `armorInfoTable`): each entry is a pointer word into `records`.
pub fn protection_values(
    armor_table: &[u8],
    records: &[u8],
    profile: &RereleasePrimaryWorldProfile,
    items: &[ResolvedInventoryItem],
) -> HashMap<String, (f32, f32)> {
    let mut values = HashMap::new();
    for item in items {
        let info = read_u64(
            armor_table,
            item.source_index as usize * profile.armor.stride,
        );
        let (normal, energy) = if info == 0 {
            (0.0, 0.0)
        } else {
            let info = info as usize;
            (
                read_f32(records, info + profile.armor.normal),
                read_f32(records, info + profile.armor.energy),
            )
        };
        values.insert(item.item.clone(), (normal, energy));
    }
    values
}

/// `armor()` in `combat-binding.ts`.
pub fn read_armor(
    edict: &[u8],
    client: Option<&[u8]>,
    offsets: &SourceClientOffsets,
    armor_table: &[u8],
    records: &[u8],
    profile: &RereleasePrimaryWorldProfile,
    items: &[ResolvedInventoryItem],
) -> ArmorState {
    let Some(client) = client else {
        return ArmorState::none();
    };
    let counts: HashMap<String, i32> = items
        .iter()
        .map(|entry| {
            (
                entry.item.clone(),
                inventory_count(client, offsets.inventory, entry.source_index),
            )
        })
        .collect();
    let protections = protection_values(armor_table, records, profile, items);
    let flags = read_u64(edict, edict_flags_offset());
    derive_armor(&counts, flags, profile, &protections)
}

/// `emptyRegularArmor` in `combat-binding.ts`.
pub fn empty_regular_armor(
    profile: &RereleasePrimaryWorldProfile,
    armor_table: &[u8],
    records: &[u8],
    items: &[ResolvedInventoryItem],
) -> Result<RegularArmorState, String> {
    item_source_index(items, &profile.armor.empty)?;
    let protections = protection_values(armor_table, records, profile, items);
    let (normal, energy) = protections
        .get(&profile.armor.empty)
        .copied()
        .unwrap_or((0.0, 0.0));
    Ok(RegularArmorState::Q2 {
        points: 0,
        item: profile.armor.empty.clone(),
        normal_protection: normal,
        energy_protection: energy,
    })
}

/// `validateArmor` in `combat-binding.ts`.
pub fn validate_armor_write(state: &ArmorState, current: &ArmorState) -> Result<(), String> {
    kernel_validate(state, &current.powered)
}

/// `writeArmor` in `combat-binding.ts`, against the source client bytes.
pub fn write_armor(
    client: &mut [u8],
    state: &ArmorState,
    offsets: &SourceClientOffsets,
    profile: &RereleasePrimaryWorldProfile,
    items: &[ResolvedInventoryItem],
    current: &ArmorState,
) -> Result<(), String> {
    validate_armor_write(state, current)?;
    if let RegularArmorState::Q2 { points, item, .. } = &state.regular {
        if *points != 0 && !profile.armor.regular.contains(item) {
            return Err("Unknown native armor item".to_string());
        }
    }
    for item in &profile.armor.regular {
        if let RegularArmorState::Q2 {
            item: current_item, ..
        } = &state.regular
        {
            if let RegularArmorState::Q2 { item: live, .. } = &current.regular {
                if current_item == live && item != live {
                    continue;
                }
            }
        }
        let address = offsets.inventory + item_source_index(items, item)? as usize * 4;
        let points = match &state.regular {
            RegularArmorState::Q2 {
                points,
                item: wanted,
                ..
            } if wanted == item => *points,
            _ => 0,
        };
        if read_i32(client, address) != points {
            write_i32(client, address, points);
        }
    }
    if let PoweredState::Screen { cells } | PoweredState::Shield { cells } = &state.powered {
        let address =
            offsets.inventory + item_source_index(items, &profile.armor.cells)? as usize * 4;
        write_i32(client, address, *cells);
    }
    Ok(())
}

/// `normalizeLegacyArmor` in `combat-binding.ts`: old power-only views
/// fabricated regular armor with the exact source-owned placeholder.
pub fn normalize_legacy_armor(legacy: &ArmorState, current: &ArmorState) -> ArmorState {
    if let (
        RegularArmorState::None,
        RegularArmorState::Q2 {
            points,
            item,
            normal_protection,
            energy_protection,
        },
    ) = (&current.regular, &legacy.regular)
    {
        if item == "q2:none"
            && *points == 0
            && *normal_protection == 0.0
            && *energy_protection == 0.0
            && std::mem::discriminant(&legacy.powered) == std::mem::discriminant(&current.powered)
            && !matches!(legacy.powered, PoweredState::None)
            && !matches!(current.powered, PoweredState::None)
            && powered_cells(&legacy.powered) == powered_cells(&current.powered)
        {
            return ArmorState {
                regular: RegularArmorState::None,
                powered: legacy.powered.clone(),
            };
        }
    }
    legacy.clone()
}

fn powered_cells(powered: &PoweredState) -> i32 {
    match powered {
        PoweredState::None => 0,
        PoweredState::Screen { cells } | PoweredState::Shield { cells } => *cells,
    }
}

/// `notarget(view)` in `combat-binding.ts`.
pub fn rerelease_notarget(edict: &[u8], profile: &RereleasePrimaryWorldProfile) -> bool {
    (read_u64(edict, edict_flags_offset()) & profile.flags.notarget as u64) != 0
}

/// `traits()` in `combat-binding.ts`. `private_client` is the source
/// client image when the edict has one; `public_client` is the shared
/// client prefix (`playerState().teamId` fallback). `native_time_ms`
/// is the engine time the source reads at `damage.entries.time`.
pub fn combat_traits(
    edict: &[u8],
    private_client: Option<&[u8]>,
    public_client: Option<&[u8]>,
    offsets: &SourceClientOffsets,
    profile: &RereleasePrimaryWorldProfile,
    native_time_ms: i64,
) -> Result<CombatTraits, String> {
    let flags = read_u64(edict, edict_flags_offset());
    let team = match private_client {
        Some(client) => match offsets.ctf_team {
            Some(offset) => read_i32(client, offset),
            // The source profile has no resp.ctf_team field: TS falls
            // back to the public player's team id.
            None => match public_client {
                Some(client) => client[294] as i32,
                None => return Err("API2023 source slot has no public client prefix".to_string()),
            },
        },
        None => match public_client {
            Some(client) => client[294] as i32,
            None => return Err("API2023 source slot has no public client prefix".to_string()),
        },
    };
    let invincible_until = match private_client {
        Some(client) => match offsets.invincible_time {
            Some(offset) => read_i64(client, offset),
            None => {
                return Err(
                    "Unknown q2-rerelease-x64:gclient_t_private_prefix field invincible_time"
                        .to_string(),
                )
            }
        },
        None if (read_u32(
            edict,
            crate::q2_rerelease_layout::field_offset(&edict_layout(), "svflags").unwrap(),
        ) & 4)
            != 0 =>
        {
            read_i64(edict, profile.monster.invincible_time)
        }
        None => 0,
    };
    Ok(derive_traits(
        flags,
        profile.flags.godmode,
        profile.flags.notarget,
        profile.flags.no_knockback,
        invincible_until,
        native_time_ms,
        team,
    ))
}

// ---------------------------------------------------------------------
// Primary protection publication (`pickup-protection.ts`).
// ---------------------------------------------------------------------

/// `ProtectionChannel` in TS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtectionChannel {
    Regular,
    Powered,
}

/// `primaryCurrent()`'s ownership check in `pickup-protection.ts`.
pub fn check_primary_ownership(owned: bool) -> Result<(), String> {
    if owned {
        return Err("Native primary protection ownership changed during its operation".to_string());
    }
    Ok(())
}

/// `publish()` in `pickup-protection.ts`: which store the commit
/// publishes to held damage cursors. The original bytes are already
/// committed; the public write publishes them without rewriting the
/// source. Returns `None` when the caller must not publish.
pub fn primary_protection_publish(
    channel: ProtectionChannel,
    committed: bool,
    observing_damage: bool,
) -> Option<ProtectionChannel> {
    if !committed || observing_damage {
        None
    } else {
        Some(channel)
    }
}

/// `withRereleasePrimaryProtection` in `pickup-protection.ts`.
///
/// Host seam: `owned` is `engine.combat.protectionOwner(actor, channel)
/// !== null`; the outer `observe` publication
/// (`foreignActors.withInventoryPublication`) is host-side. `publish`
/// mirrors the TS `publish()` body (re-read current, then the guarded
/// public write) and fires on writes inside the operation, exactly
/// where the TS write observers (`observeWrites` on the edict flags
/// word and the inventory range) fire.
pub fn with_rerelease_primary_protection<T>(
    owned: bool,
    mut current: impl FnMut(),
    operation: impl FnOnce(&mut dyn FnMut()) -> T,
    mut publish: impl FnMut(),
) -> T {
    if owned {
        operation(&mut || current())
    } else {
        let result = operation(&mut || {
            current();
            publish();
            current();
        });
        current();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q2_rerelease_bindings::retail_primary_world_profile;

    fn items(profile: &RereleasePrimaryWorldProfile) -> Vec<ResolvedInventoryItem> {
        // Every declared classname resolves to a distinct source slot,
        // with exactly one slot left for the remaining row.
        let mut used = std::collections::HashSet::new();
        used.insert(0i64);
        let mut lookup = std::collections::HashMap::new();
        for row in &profile.inventory {
            match &row.source {
                InventorySource::Classname(name) => {
                    let fixed = match name.as_str() {
                        "item_armor_jacket" => Some(10),
                        "item_armor_combat" => Some(11),
                        "item_armor_body" => Some(12),
                        "item_power_screen" => Some(13),
                        "item_power_shield" => Some(14),
                        "ammo_cells" => Some(30),
                        _ => None,
                    };
                    let index = match fixed {
                        Some(index) => index,
                        None => {
                            let mut index = 1i64;
                            while used.contains(&index) {
                                index += 1;
                            }
                            index
                        }
                    };
                    used.insert(index);
                    lookup.insert(name.clone(), index);
                }
                _ => {}
            }
        }
        resolve_inventory(profile, &|name: &str| lookup.get(name).copied()).unwrap()
    }

    #[test]
    fn armor_round_trip_through_bytes() {
        let profile = retail_primary_world_profile();
        let items = items(&profile);
        let offsets = retail_client_offsets();
        let edict = vec![0u8; 4096];
        let mut client = vec![0u8; 7344];
        let base = offsets.inventory;
        client[base + 10 * 4..base + 10 * 4 + 4].copy_from_slice(&50i32.to_le_bytes());
        // TS armorInfoTable maps (inventoryCount-1)*stride+8 = 15944 bytes
        // for the retail profile (native-entries.ts), not 4096.
        let armor = read_armor(
            &edict,
            Some(&client),
            &offsets,
            &[0u8; 16384],
            &[0u8; 1024],
            &profile,
            &items,
        );
        assert_eq!(
            armor.regular,
            RegularArmorState::Q2 {
                points: 50,
                item: "q2:item_armor_jacket".to_string(),
                normal_protection: 0.0,
                energy_protection: 0.0,
            }
        );
        let cleared = ArmorState {
            regular: RegularArmorState::None,
            powered: PoweredState::None,
        };
        write_armor(&mut client, &cleared, &offsets, &profile, &items, &armor).unwrap();
        assert_eq!(
            read_i32(&client, base + 10 * 4),
            0,
            "non-current armor items clear"
        );
        assert!(validate_armor_write(&cleared, &armor).is_ok());
        assert!(!rerelease_notarget(&edict, &profile));
        let mut edict = edict;
        edict[edict_flags_offset()..edict_flags_offset() + 8].copy_from_slice(&32u64.to_le_bytes());
        assert!(rerelease_notarget(&edict, &profile));
    }

    #[test]
    fn client_offsets_match_profiles() {
        assert_eq!(retail_client_offsets().inventory, 2688);
        assert_eq!(retail_client_offsets().ctf_team, Some(0x17dc));
        assert_eq!(retail_client_offsets().invincible_time, Some(6672));
        // TS layouts.ts fieldOffset(privateClientPrefixLayout, "pers.inventory") === 2688.
        assert_eq!(source_client_offsets().inventory, 2688);
        assert_eq!(source_client_offsets().ctf_team, None);
    }

    #[test]
    fn protection_publication_guards() {
        assert_eq!(
            primary_protection_publish(ProtectionChannel::Regular, true, false),
            Some(ProtectionChannel::Regular)
        );
        assert_eq!(
            primary_protection_publish(ProtectionChannel::Powered, false, false),
            None
        );
        assert_eq!(
            primary_protection_publish(ProtectionChannel::Powered, true, true),
            None
        );
        assert!(check_primary_ownership(false).is_ok());
        assert!(check_primary_ownership(true).is_err());
    }

    #[test]
    fn primary_protection_driver() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let order = Rc::new(RefCell::new(Vec::new()));
        let current_order = Rc::clone(&order);
        let publish_order = Rc::clone(&order);
        let result = with_rerelease_primary_protection(
            false,
            move || current_order.borrow_mut().push("current"),
            |consume| {
                consume();
                7
            },
            move || publish_order.borrow_mut().push("publish"),
        );
        assert_eq!(result, 7);
        assert_eq!(*order.borrow(), vec!["current", "publish", "current", "current"]);
    }

    #[test]
    fn legacy_power_only_normalizes() {
        let current = ArmorState {
            regular: RegularArmorState::None,
            powered: PoweredState::Shield { cells: 5 },
        };
        let legacy = ArmorState {
            regular: RegularArmorState::Q2 {
                points: 0,
                item: "q2:none".to_string(),
                normal_protection: 0.0,
                energy_protection: 0.0,
            },
            powered: PoweredState::Shield { cells: 5 },
        };
        let normalized = normalize_legacy_armor(&legacy, &current);
        assert_eq!(normalized.regular, RegularArmorState::None);
    }
}
