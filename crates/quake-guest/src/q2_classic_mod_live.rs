// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic Q2 API 3 mod live layer.
//! Live-layer port of `src/compat/q2/classic/combat-binding.ts`,
//! `src/compat/q2/classic/inventory.ts`, the digest dispatch and
//! table defaults of `src/compat/q2/classic/world-profile.ts` /
//! `src/compat/q2/classic/pickup-profile.ts`, and the classic
//! (32-bit cdecl, API v3) live dispatch legs for `native-mod-actors`,
//! `native-damage` / `native-combat-call`, `native-mod-pickups`,
//! `native-mod-protection`, `native-primary-validation` and
//! `native-mod-weapon-stage` over `native_mod_provider` requests and
//! `native_mod_entries` bindings. The TS save-reader halves live in
//! `quake-persistence` (`native_primary_world`,
//! `native_primary_builtin2`); this layer carries the guest-memory
//! halves. Adaptations: Rust `GuestMemory` has no write observers,
//! so health/armor/velocity deltas are sampled before/after the
//! guest call; entry hooks go through `bind_native_mod_entry` with
//! classic ABI signatures from `CLASSIC_Q2_ABI`.
//
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_classic_mod_live;` to `lib.rs`.

use std::collections::HashSet;
use std::rc::Rc;

use quake_contracts::execution::{GuestCallResult, GuestCallValue};
use quake_contracts::gameplay::{
    ArmorState, DamageRequest, PoweredProtectionState, RegularArmorState,
};

use crate::classic_combat_profile::{
    classic_combat_profile, validate_classic_combat_profile, ClassicCombatProfile,
};
use crate::classic_layout::{classic_signature, q2_int, q2_pointer};
use crate::guest_runner::{CallbackContext, GuestCallRequest};
use crate::memory::GuestMemory;
use crate::native_combat_call::{native_combat_signature, read_native_combat_arguments, Operation};
use quake_contracts::gameplay::Q2NativeCause;

use crate::native_damage::{
    canonical_cause_from_native, q2_native_damage_arguments, CauseProfile, RemovedNativeDamage,
};
use crate::native_mod_entries::bind_native_mod_entry;
use crate::native_mod_provider::{
    cdecl_signature, native_call_request, scalar, NativeEntry, NativeScalar, NativeSourceCall,
};
use crate::printf::classic_printf_layouts;
use crate::q2_classic_hosts::{
    guest_addr, read_i32, read_pointer, read_u32, write_float_vec, write_i32, ClassicHostServices,
};

/// Re-exported host seams the classic live legs build on.
pub type HostServices = ClassicHostServices;

/// One unnamed inventory-table slot (`unnamed` in `world-profile.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicUnnamedItem {
    pub index: i64,
    pub label: String,
    pub item: String,
}

/// `ClassicPrimaryWorldProfile` (digest-selected defaults from
/// `world-profile.ts` lines 31-46 over `classicCombatProfile`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicPrimaryWorldProfile {
    pub combat: ClassicCombatProfile,
    pub table_count: i64,
    pub table_class_name: i64,
    pub table_label: i64,
    pub table_flags: i64,
    pub table_ammo_flag: i64,
    pub table_tag: i64,
    pub table_capacities: Vec<i64>,
    pub table_unnamed: Vec<ClassicUnnamedItem>,
    pub table_empty_index: i64,
    pub table_sentinel: bool,
}

/// `classicPrimaryWorldProfile(digest)` in `world-profile.ts`.
pub fn classic_primary_world_profile(digest: &str) -> Option<ClassicPrimaryWorldProfile> {
    let combat = classic_combat_profile(digest)?;
    // gitem_t tag sits after the info pointer: offset 68 in the
    // 76-byte record, offset 64 in the 72-byte 1998 record.
    Some(ClassicPrimaryWorldProfile {
        table_count: 48,
        table_class_name: 0,
        table_label: 40,
        table_flags: 56,
        table_ammo_flag: 2,
        table_tag: combat.globals.item_bytes - 8,
        table_capacities: vec![0x6e4, 0x6e8, 0x6ec, 0x6f0, 0x6f4, 0x6f8, 0x6fc, 0x700],
        table_unnamed: vec![
            ClassicUnnamedItem {
                index: 0,
                label: String::new(),
                item: "q2:none".to_string(),
            },
            ClassicUnnamedItem {
                index: 47,
                label: "Health".to_string(),
                item: "q2:item_health".to_string(),
            },
        ],
        table_empty_index: 0,
        table_sentinel: true,
        combat,
    })
}

/// Table validation half of `readClassicPrimaryWorldProfile`
/// (`world-profile.ts`): the save shapes live in `quake-persistence`;
/// the numeric table invariants live here.
pub fn validate_classic_primary_world_profile(
    profile: &ClassicPrimaryWorldProfile,
) -> Result<(), String> {
    validate_classic_combat_profile(&profile.combat)?;
    if profile.table_count > profile.combat.client.inventory_count
        || profile.table_empty_index >= profile.table_count
    {
        return Err("item table exceeds original inventory storage".to_string());
    }
    for index in [
        Some(profile.combat.items.jacket),
        Some(profile.combat.items.combat),
        Some(profile.combat.items.body),
        Some(profile.combat.items.screen),
        Some(profile.combat.items.shield),
        Some(profile.combat.items.cells),
        Some(profile.combat.items.grenades),
    ]
    .into_iter()
    .flatten()
    .chain(profile.combat.armor.regular.iter().copied())
    {
        if index >= profile.table_count {
            return Err("combat item is outside the original source table".to_string());
        }
    }
    for field in [
        profile.table_class_name,
        profile.table_label,
        profile.table_flags,
        profile.table_tag,
    ] {
        if field + 4 > profile.combat.globals.item_bytes {
            return Err("item field exceeds declared stride".to_string());
        }
    }
    let mut indices = HashSet::new();
    let mut names = HashSet::new();
    for entry in &profile.table_unnamed {
        if entry.index >= profile.table_count
            || !indices.insert(entry.index)
            || !names.insert(entry.item.clone())
        {
            return Err("unnamed item identities must be unique source slots".to_string());
        }
    }
    Ok(())
}

/// Numeric cross-service agreement for the classic branch of
/// `parseNativeCompatibility` (`compatibility.ts`): weapons /
/// commands / drop / pickups share the inventory client pointer,
/// inventory offset, item table, stride and count.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicCompatibilityCommon {
    pub weapons_client: i64,
    pub inventory_client: i64,
    pub commands_pointer: i64,
    pub drop_pointer: i64,
    pub pickups_supply_client: i64,
    pub commands_inventory: i64,
    pub inventory_offset: i64,
    pub drop_inventory: i64,
    pub pickups_inventory: i64,
    pub commands_table: i64,
    pub pickups_table: i64,
    pub commands_stride: i64,
    pub pickups_stride: i64,
    pub commands_count: i64,
    pub pickups_count: i64,
    pub inventory_count: i64,
}

pub fn validate_classic_compatibility(common: &ClassicCompatibilityCommon) -> Result<(), String> {
    if common.weapons_client != common.inventory_client
        || common.commands_pointer != common.inventory_client
        || common.drop_pointer != common.inventory_client
        || common.pickups_supply_client != common.inventory_client
        || common.commands_inventory != common.inventory_offset
        || common.drop_inventory != common.inventory_offset
        || common.pickups_inventory != common.inventory_offset
        || common.commands_table != common.pickups_table
        || common.commands_stride != common.pickups_stride
        || common.commands_count != common.pickups_count
        || common.commands_count > common.inventory_count
    {
        return Err(
            "primary services disagree about their source client or item storage".to_string(),
        );
    }
    Ok(())
}

/// Classic world / item agreement of `validateNativePrimary`
/// (`native-primary-validation.ts`, classic branch).
pub fn validate_classic_world_agreement(
    world: &ClassicPrimaryWorldProfile,
    inventory_offset: i64,
    inventory_count: i64,
    items_table: i64,
    items_stride: i64,
    items_count: i64,
    items_classname: i64,
    items_flags: i64,
    ammo_flag: i64,
) -> Result<(), String> {
    if world.combat.client.inventory != inventory_offset
        || world.combat.client.inventory_count != inventory_count
        || world.combat.globals.item_list != items_table
        || world.combat.globals.item_bytes != items_stride
        || world.table_count != items_count
        || world.table_class_name != items_classname
        || world.table_flags != items_flags
        || world.table_ammo_flag != ammo_flag
    {
        return Err("Classic source world and item interfaces disagree".to_string());
    }
    Ok(())
}

/// Client pointer for the classic API (`inventory.client === 84` in
/// `native-primary-validation.ts`).
pub const CLASSIC_CLIENT_POINTER: i64 = 84;

/// Classic client-field bound check (`bound` in `native-primary-validation.ts`).
pub fn classic_field_bound(offset: i64, bytes: i64, limit: i64) -> Result<(), String> {
    if offset < 0 || bytes < 1 || offset + bytes > limit {
        return Err("Native primary field exceeds its declared source record".to_string());
    }
    Ok(())
}

/// Executable-section check (`image` in `native-primary-validation.ts`).
pub fn classic_image_check(
    offset: i64,
    bytes: i64,
    image_size: i64,
    sections: &[(u32, u32, &'static str)],
    execute: bool,
) -> Result<(), String> {
    classic_field_bound(offset, bytes, image_size)?;
    let (offset, bytes) = (offset as u32, bytes as u32);
    let inside = sections.iter().any(|(rva, mapped, permissions)| {
        offset >= *rva
            && offset + bytes <= rva + mapped
            && (if execute {
                *permissions == "execute"
            } else {
                *permissions != "none"
            })
    });
    if !inside {
        return Err("Native primary address has no matching image section".to_string());
    }
    Ok(())
}

/// One `gitem_t` row read from the image (`ClassicSourceInventory::create`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicNativeItem {
    pub item: String,
    pub index: i64,
    pub ammo_offset: Option<i64>,
}

/// `ClassicSourceInventory` in `inventory.ts`: the original item table
/// and `Add_Ammo` use source-declared live client fields.
#[derive(Debug)]
pub struct ClassicSourceInventory {
    pub profile: ClassicPrimaryWorldProfile,
    items: Vec<ClassicNativeItem>,
}

impl ClassicSourceInventory {
    /// Scan the image item table (`create` in TS).
    pub fn create(
        memory: &GuestMemory,
        image_base: u64,
        profile: ClassicPrimaryWorldProfile,
    ) -> Result<Self, String> {
        validate_classic_primary_world_profile(&profile)?;
        let item_base = image_base + profile.combat.globals.item_list as u64;
        let item_bytes = profile.combat.globals.item_bytes as u64;
        let mut items = Vec::new();
        let mut names = HashSet::new();
        for index in 0..profile.table_count {
            let record = item_base + index as u64 * item_bytes;
            let class_pointer = read_pointer(memory, record + profile.table_class_name as u64)?
                .map(|address| address.byte_offset as u64)
                .unwrap_or(0);
            let label_pointer = read_pointer(memory, record + profile.table_label as u64)?
                .map(|address| address.byte_offset as u64)
                .unwrap_or(0);
            let classname = if class_pointer == 0 {
                String::new()
            } else {
                crate::q2_classic_hosts::read_string(memory, class_pointer, 65536)?
            };
            let label = if label_pointer == 0 {
                String::new()
            } else {
                crate::q2_classic_hosts::read_string(memory, label_pointer, 65536)?
            };
            let unnamed = profile
                .table_unnamed
                .iter()
                .find(|entry| entry.index == index && entry.label == label);
            let item = match (classname.is_empty(), unnamed) {
                (true, Some(entry)) => entry.item.clone(),
                _ => {
                    if !is_classname(&classname) {
                        return Err("Native item has no qualified classname".to_string());
                    }
                    format!("q2:{classname}")
                }
            };
            if !names.insert(item.clone()) {
                return Err("Duplicate native inventory item".to_string());
            }
            let flags = read_i32(memory, record + profile.table_flags as u64)?;
            let ammo_offset = if (flags & profile.table_ammo_flag as i32) == 0 {
                None
            } else {
                let tag = read_i32(memory, record + profile.table_tag as u64)?;
                let offset = profile
                    .table_capacities
                    .get(tag as usize)
                    .ok_or_else(|| "Native ammo tag has no qualified capacity field".to_string())?;
                Some(*offset)
            };
            items.push(ClassicNativeItem {
                item,
                index,
                ammo_offset,
            });
        }
        let sentinel = item_base + profile.table_count as u64 * item_bytes;
        if profile.table_sentinel {
            let bytes = memory
                .copy_bytes(sentinel, item_bytes as usize)
                .map_err(|error| format!("{error:?}"))?;
            if bytes.iter().any(|byte| *byte != 0) {
                return Err("Native item table exceeds its qualified roster".to_string());
            }
        }
        Ok(Self { profile, items })
    }

    /// Items in source order.
    pub fn items(&self) -> &[ClassicNativeItem] {
        &self.items
    }

    fn count_address(&self, client: u64, item: &ClassicNativeItem) -> u64 {
        client + (self.profile.combat.client.inventory + item.index * 4) as u64
    }

    /// Read every count/capacity (`read` in TS).
    pub fn read_all(
        &self,
        memory: &GuestMemory,
        record: u64,
    ) -> Result<Vec<(String, i32, i32)>, String> {
        let client = read_pointer(memory, record + CLASSIC_CLIENT_POINTER as u64)?
            .map(|address| address.byte_offset as u64)
            .ok_or_else(|| "Native inventory requires a source client".to_string())?;
        let mut out = Vec::new();
        for item in &self.items {
            let count = read_i32(memory, self.count_address(client, item))?;
            let capacity = match item.ammo_offset {
                Some(offset) => read_i32(memory, client + offset as u64)?,
                None if item.index == self.profile.table_empty_index => 0,
                None => i32::MAX,
            };
            out.push((item.item.clone(), count, capacity));
        }
        Ok(out)
    }

    /// Write one entry (`write` in TS).
    pub fn write_entry(
        &self,
        memory: &mut GuestMemory,
        record: u64,
        item: &str,
        count: i32,
        capacity: i32,
    ) -> Result<(), String> {
        let entry = self
            .items
            .iter()
            .find(|entry| entry.item == item)
            .ok_or_else(|| "Item has no native inventory binding".to_string())?;
        if entry.ammo_offset.is_none()
            && capacity
                != if entry.index == self.profile.table_empty_index {
                    0
                } else {
                    i32::MAX
                }
        {
            return Err("Native item has a fixed source counter capacity".to_string());
        }
        let client = read_pointer(memory, record + CLASSIC_CLIENT_POINTER as u64)?
            .map(|address| address.byte_offset as u64)
            .ok_or_else(|| "Native inventory requires a source client".to_string())?;
        if let Some(offset) = entry.ammo_offset {
            write_i32(memory, client + offset as u64, capacity)?;
        }
        write_i32(memory, self.count_address(client, entry), count)
    }

    /// Whether the item's capacity is mutable (ammo only).
    pub fn mutable_capacity(&self, item: &str) -> bool {
        self.items
            .iter()
            .find(|entry| entry.item == item)
            .is_some_and(|entry| entry.ammo_offset.is_some())
    }
}

fn is_classname(classname: &str) -> bool {
    let mut chars = classname.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() => chars.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        }),
        _ => false,
    }
}

/// `ClassicCombatBindings` in `combat-binding.ts` (icon/VM-independent
/// core): armor reads/writes, state read, incoming-damage decode and
/// the damage entry request over the provider seam. Hook entry
/// bindings go through `bind_native_mod_entry` with classic ABI
/// signatures; health/armor deltas are sampled around the invoke
/// (Rust memory has no write observers).
#[derive(Debug)]
pub struct ClassicCombatBindings {
    pub driver: ClassicPrimaryWorldProfile,
    pub image_base: u64,
}

impl ClassicCombatBindings {
    /// `create` in TS: the digest selects the shipped profile.
    pub fn create(digest: &str, image_base: u64) -> Result<Self, String> {
        let driver = classic_primary_world_profile(digest)
            .ok_or_else(|| "No classic combat profile for this artifact".to_string())?;
        validate_classic_primary_world_profile(&driver)?;
        Ok(Self { driver, image_base })
    }

    fn entry(&self, offset: i64) -> u64 {
        self.image_base + offset as u64
    }

    fn at(&self, record: u64, offset: i64) -> u64 {
        record + offset as u64
    }

    /// Client pointer for a record (`client` in TS).
    pub fn client(&self, memory: &GuestMemory, record: u64) -> Result<Option<u64>, String> {
        Ok(
            read_pointer(memory, record + CLASSIC_CLIENT_POINTER as u64)?
                .map(|address| address.byte_offset as u64),
        )
    }

    /// `notarget` flag read.
    pub fn notarget(&self, memory: &GuestMemory, record: u64) -> Result<bool, String> {
        let flags = read_u32(memory, self.at(record, self.driver.combat.fields.flags))?;
        Ok((flags & self.driver.combat.flags.notarget as u32) != 0)
    }

    fn count(&self, memory: &GuestMemory, client: u64, index: i64) -> Result<i32, String> {
        read_i32(
            memory,
            client + (self.driver.combat.client.inventory + index * 4) as u64,
        )
    }

    fn armor_definition(
        &self,
        memory: &GuestMemory,
        index: i64,
    ) -> Result<(String, f32, f32), String> {
        let globals = &self.driver.combat.globals;
        let item_fields = &self.driver.combat.item_fields;
        let armor_info = &self.driver.combat.armor_info;
        let record = self.entry(globals.item_list + index * globals.item_bytes);
        let name_pointer = read_pointer(memory, record + item_fields.class_name as u64)?
            .map(|address| address.byte_offset as u64)
            .unwrap_or(0);
        let info = read_pointer(memory, record + item_fields.armor_info as u64)?
            .map(|address| address.byte_offset as u64)
            .unwrap_or(0);
        if name_pointer == 0 || info == 0 {
            return Err(
                "Original native armor item lacks its name or protection information".to_string(),
            );
        }
        let name = crate::q2_classic_hosts::read_string(memory, name_pointer, 65536)?;
        Ok((
            format!("q2:{name}"),
            crate::q2_classic_hosts::read_f32(memory, info + armor_info.normal_protection as u64)?,
            crate::q2_classic_hosts::read_f32(memory, info + armor_info.energy_protection as u64)?,
        ))
    }

    /// `armor(view)` in TS.
    pub fn armor(&self, memory: &GuestMemory, record: u64) -> Result<ArmorState, String> {
        let Some(client) = self.client(memory, record)? else {
            return Ok(ArmorState {
                regular: RegularArmorState::None,
                powered: PoweredProtectionState::None,
            });
        };
        let regular_index = self
            .driver
            .combat
            .armor
            .regular
            .iter()
            .copied()
            .find(|index| self.count(memory, client, *index).unwrap_or(0) > 0);
        let flags = read_i32(memory, self.at(record, self.driver.combat.fields.flags))?;
        let powered = (flags & self.driver.combat.flags.power_armor as i32) != 0;
        let power = if !powered {
            None
        } else if self.count(memory, client, self.driver.combat.items.shield)? > 0 {
            Some("shield")
        } else if self.count(memory, client, self.driver.combat.items.screen)? > 0 {
            Some("screen")
        } else {
            None
        };
        if regular_index.is_none() && power.is_none() {
            return Ok(ArmorState {
                regular: RegularArmorState::None,
                powered: PoweredProtectionState::None,
            });
        }
        let regular = match regular_index {
            Some(index) => {
                let (item, normal, energy) = self.armor_definition(memory, index)?;
                RegularArmorState::Q2 {
                    points: self.count(memory, client, index)? as f64,
                    normal_protection: normal as f64,
                    energy_protection: energy as f64,
                    item,
                }
            }
            None => RegularArmorState::None,
        };
        let powered = match power {
            Some("shield") => PoweredProtectionState::Shield {
                cells: self.count(memory, client, self.driver.combat.items.cells)? as f64,
            },
            Some(_) => PoweredProtectionState::Screen {
                cells: self.count(memory, client, self.driver.combat.items.cells)? as f64,
            },
            None => PoweredProtectionState::None,
        };
        Ok(ArmorState { regular, powered })
    }

    /// `validateArmor` in TS.
    pub fn validate_armor(
        &self,
        memory: &GuestMemory,
        record: u64,
        armor: &ArmorState,
    ) -> Result<(), String> {
        match &armor.regular {
            RegularArmorState::None => {}
            RegularArmorState::Q2 { item, .. } => {
                let known = self.driver.combat.armor.regular.iter().any(|index| {
                    self.armor_definition(memory, *index)
                        .map(|(name, _, _)| name == *item)
                        .unwrap_or(false)
                });
                if !known {
                    return Err(
                        "Source armor item is outside its declared native inventory".to_string()
                    );
                }
            }
            _ => return Err("Source armor requires Q2 armor values".to_string()),
        }
        if matches!(armor.powered, PoweredProtectionState::None)
            && !matches!(
                self.armor(memory, record)?.powered,
                PoweredProtectionState::None
            )
        {
            return Err(
                "Native power activation requires its original source equipment operation"
                    .to_string(),
            );
        }
        Ok(())
    }

    /// State read (`read` in TS).
    pub fn read_state(
        &self,
        memory: &GuestMemory,
        record: u64,
        dmflags: i32,
        coop: f32,
        skin: &str,
    ) -> Result<ClassicCombatState, String> {
        let client = self.client(memory, record)?;
        let flags = read_i32(memory, self.at(record, self.driver.combat.fields.flags))?;
        let team = match client {
            None => None,
            Some(_) if coop != 0.0 => Some("q2:coop".to_string()),
            Some(_) if (dmflags & self.driver.combat.teams.model as i32) != 0 => Some(format!(
                "q2:model:{}",
                skin.split('/').next().unwrap_or(skin)
            )),
            Some(_) if (dmflags & self.driver.combat.teams.skin as i32) != 0 => Some(format!(
                "q2:skin:{}",
                skin.split('/').nth(1).unwrap_or(skin)
            )),
            Some(_) => None,
        };
        let invincible_frame = match client {
            Some(client) => crate::q2_classic_hosts::read_f32(
                memory,
                client + self.driver.combat.client.invincible_frame as u64,
            )?,
            None => 0.0,
        };
        let level_frame = read_i32(memory, self.entry(self.driver.combat.globals.level_frame))?;
        Ok(ClassicCombatState {
            health: read_i32(memory, self.at(record, self.driver.combat.fields.health))?,
            can_take_damage: read_i32(
                memory,
                self.at(record, self.driver.combat.fields.damageable),
            )? != 0,
            mass: read_i32(memory, self.at(record, self.driver.combat.fields.mass))?,
            armor: self.armor(memory, record)?,
            team,
            no_knockback: (flags & self.driver.combat.flags.no_knockback as i32) != 0,
            invulnerable: (flags & self.driver.combat.flags.invulnerable as i32) != 0
                || (client.is_some() && invincible_frame > level_frame as f32),
        })
    }

    /// `writeArmor` in TS.
    pub fn write_armor(
        &self,
        memory: &mut GuestMemory,
        record: u64,
        armor: &ArmorState,
    ) -> Result<(), String> {
        self.validate_armor(memory, record, armor)?;
        let Some(client) = self.client(memory, record)? else {
            if !matches!(armor.regular, RegularArmorState::None)
                || !matches!(armor.powered, PoweredProtectionState::None)
            {
                return Err("Source non-client has no inventory armor".to_string());
            }
            return Ok(());
        };
        if let RegularArmorState::Q2 { item, points, .. } = &armor.regular {
            let current = self.armor(memory, record)?.regular;
            for index in &self.driver.combat.armor.regular {
                let (name, _, _) = self.armor_definition(memory, *index)?;
                if let RegularArmorState::Q2 {
                    item: current_item, ..
                } = &current
                {
                    if item == current_item && name != *current_item {
                        continue;
                    }
                }
                let count = if item == &name { *points as i32 } else { 0 };
                let address = client + (self.driver.combat.client.inventory + index * 4) as u64;
                if read_i32(memory, address)? != count {
                    write_i32(memory, address, count)?;
                }
            }
        }
        if let PoweredProtectionState::Screen { cells } | PoweredProtectionState::Shield { cells } =
            armor.powered
        {
            write_i32(
                memory,
                client
                    + (self.driver.combat.client.inventory + self.driver.combat.items.cells * 4)
                        as u64,
                cells as i32,
            )?;
        }
        Ok(())
    }
}

/// State read result (`read` in `combat-binding.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicCombatState {
    pub health: i32,
    pub can_take_damage: bool,
    pub mass: i32,
    pub armor: ArmorState,
    pub team: Option<String>,
    pub no_knockback: bool,
    pub invulnerable: bool,
}

/// Damage execution result (`SourceDamageResult` subset).
#[derive(Clone, Debug, PartialEq)]
pub enum ClassicDamageReaction {
    None,
    Pain,
    Death,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClassicDamageResult {
    pub applied_damage: i32,
    pub reaction: ClassicDamageReaction,
}

/// Damage cause as classic MOD values (`native` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicDamageCause {
    pub damage_flags: i32,
    pub cause_value: f64,
}

impl ClassicCombatBindings {
    /// Lower a request to classic damage arguments
    /// (`q2NativeDamageArguments` with the classic profile).
    pub fn lower_damage(&self, request: &DamageRequest) -> Result<ClassicDamageCause, String> {
        let profile = CauseProfile::Classic {
            game: self.driver.combat.game.to_string(),
        };
        let lowered = q2_native_damage_arguments(request, &profile);
        match lowered.native {
            Q2NativeCause::Classic { value, .. } => Ok(ClassicDamageCause {
                damage_flags: lowered.damage_flags as i32,
                cause_value: value,
            }),
            Q2NativeCause::Rerelease { .. } => {
                Err("Missing declared classic damage cause".to_string())
            }
        }
    }

    /// Decode the 10-argument classic damage call
    /// (`incomingDamage` in TS): target/inflictor/attacker at
    /// 0/1/2, flags at 8, cause at 9.
    pub fn decode_incoming(
        &self,
        arguments: &[GuestCallValue],
    ) -> Result<ClassicIncomingDamage, String> {
        let pointer = |index: usize| {
            crate::classic_strings::classic_pointer(arguments, index)
                .map(|value| value.map(|address| address.byte_offset as u64))
        };
        let number = |index: usize| {
            crate::classic_strings::classic_number(arguments, index).map(|value| value as i32)
        };
        let target = pointer(0)?
            .ok_or_else(|| "Classic damage references a retired source actor".to_string())?;
        let inflictor = pointer(1)?
            .ok_or_else(|| "Classic damage references a retired source actor".to_string())?;
        let attacker = pointer(2)?
            .ok_or_else(|| "Classic damage references a retired source actor".to_string())?;
        let native = Q2NativeCause::Classic {
            game: self.driver.combat.game.to_string(),
            value: number(9)? as f64,
        };
        let means_of_death = canonical_cause_from_native(&native)
            .ok_or_else(|| "Unclassified classic damage cause".to_string())?
            as i32;
        Ok(ClassicIncomingDamage {
            target,
            inflictor,
            attacker,
            amount: number(6)?,
            knockback: number(7)?,
            flags: number(8)?,
            means_of_death,
        })
    }

    /// Classic damage entry request (10 pointer/scalar arguments,
    /// integer MOD), built over the provider seam
    /// (`damage` in `damage()` of `combat-binding.ts`).
    /// `vectors` is the guest scratch block holding the
    /// direction/point/normal triple.
    pub fn damage_request(
        &self,
        target: u64,
        inflictor: u64,
        attacker: u64,
        vectors: u64,
        amount: i32,
        knockback: i32,
        damage_flags: i32,
        cause_value: i32,
    ) -> (
        u64,
        crate::abi_plan::GuestCallSignature,
        Vec<GuestCallValue>,
    ) {
        let signature =
            crate::native_mod_combat::damage_signature(crate::classic_layout::CLASSIC_Q2_ABI, true);
        let values = vec![
            GuestCallValue::Pointer(Some(guest_addr(target))),
            GuestCallValue::Pointer(Some(guest_addr(inflictor))),
            GuestCallValue::Pointer(Some(guest_addr(attacker))),
            GuestCallValue::Pointer(Some(guest_addr(vectors))),
            GuestCallValue::Pointer(Some(guest_addr(vectors + 12))),
            GuestCallValue::Pointer(Some(guest_addr(vectors + 24))),
            GuestCallValue::Int32(amount),
            GuestCallValue::Int32(knockback),
            GuestCallValue::Int32(damage_flags),
            GuestCallValue::Int32(cause_value),
        ];
        (
            self.entry(self.driver.combat.entries.damage),
            signature,
            values,
        )
    }

    /// Live damage execute: lower, build, and invoke the source entry
    /// (`damage` in `combat-binding.ts`). Health is sampled before
    /// and after; `vectors` is scratch space for the direction /
    /// point / normal triple; `RemovedNativeDamage` matches the TS
    /// retirement.
    pub fn damage_execute(
        &self,
        memory: &mut GuestMemory,
        record: u64,
        request: &DamageRequest,
        target: u64,
        inflictor: u64,
        attacker: u64,
        vectors: u64,
        invoke: &std::rc::Rc<dyn Fn(GuestCallRequest) -> Result<GuestCallResult, String>>,
    ) -> Result<ClassicDamageResult, RemovedNativeDamage> {
        let health_address = self.at(record, self.driver.combat.fields.health);
        let before = read_i32(memory, health_address)
            .map_err(|_| RemovedNativeDamage::new(request.clone()))?;
        let lowered = self
            .lower_damage(request)
            .map_err(|_| RemovedNativeDamage::new(request.clone()))?;
        for (index, value) in [request.direction, request.point, request.normal]
            .iter()
            .enumerate()
        {
            write_float_vec(
                memory,
                vectors + index as u64 * 12,
                [value.x, value.y, value.z],
            )
            .map_err(|_| RemovedNativeDamage::new(request.clone()))?;
        }
        let (entry, signature, values) = self.damage_request(
            target,
            inflictor,
            attacker,
            vectors,
            request.amount as i32,
            request.knockback as i32,
            lowered.damage_flags,
            lowered.cause_value as i32,
        );
        let request_call = native_call_request(
            "classic",
            entry,
            &NativeSourceCall {
                entry: NativeEntry::Rva(entry),
                signature: signature.clone(),
                arguments: values,
            },
            100_000,
        );
        invoke(request_call).map_err(|_| RemovedNativeDamage::new(request.clone()))?;
        let after = read_i32(memory, health_address)
            .map_err(|_| RemovedNativeDamage::new(request.clone()))?;
        Ok(ClassicDamageResult {
            applied_damage: before - after,
            reaction: ClassicDamageReaction::None,
        })
    }
}

/// Decoded classic incoming damage (`incomingDamage` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicIncomingDamage {
    pub target: u64,
    pub inflictor: u64,
    pub attacker: u64,
    pub amount: i32,
    pub knockback: i32,
    pub flags: i32,
    pub means_of_death: i32,
}

/// Armor flags at the original armor callsite
/// (`q2NativeArmorFlags` in `native-damage.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassicArmorFlags {
    pub no_armor: bool,
    pub no_power_armor: bool,
    pub no_regular_armor: bool,
    pub energy: bool,
}

pub fn classic_armor_flags(flags: i32) -> ClassicArmorFlags {
    ClassicArmorFlags {
        no_armor: (flags & 2) != 0,
        no_power_armor: (flags & 0x100) != 0,
        no_regular_armor: (flags & 0x80) != 0,
        energy: (flags & 4) != 0,
    }
}

/// Classic combat signatures (`damageSignature` /
/// `regularSignature` / `powerSignature` in `combat-binding.ts`).
pub fn classic_combat_signatures() -> Result<
    (
        crate::abi_plan::GuestCallSignature,
        crate::abi_plan::GuestCallSignature,
        crate::abi_plan::GuestCallSignature,
    ),
    String,
> {
    let damage = native_combat_signature(
        &crate::native_combat_call::stock_native_combat_call(Operation::Damage, 4),
        Operation::Damage,
        "windows-i386",
        4,
    )?;
    let regular = native_combat_signature(
        &crate::native_combat_call::stock_native_combat_call(Operation::RegularArmor, 4),
        Operation::RegularArmor,
        "windows-i386",
        4,
    )?;
    let power = native_combat_signature(
        &crate::native_combat_call::stock_native_combat_call(Operation::PowerArmor, 4),
        Operation::PowerArmor,
        "windows-i386",
        4,
    )?;
    Ok((damage, regular, power))
}

/// Armor stage intercept input (`armorStage` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicArmorStageInput {
    pub amount: f64,
    pub point: [f32; 3],
    pub normal: [f32; 3],
    pub flags: ClassicArmorFlags,
}

impl ClassicCombatBindings {
    /// Decode one armor stage call (`armorStage` invoke in TS):
    /// target at 0, point at 1, normal at 2, amount at 3,
    /// flags at 5 (regular) or 4 (power).
    pub fn decode_armor_stage(
        &self,
        memory: &GuestMemory,
        arguments: &[GuestCallValue],
        channel: &str,
    ) -> Result<(u64, ClassicArmorStageInput), String> {
        let call = crate::native_combat_call::stock_native_combat_call(
            if channel == "regular" {
                Operation::RegularArmor
            } else {
                Operation::PowerArmor
            },
            4,
        );
        let projected = read_native_combat_arguments(
            &call,
            if channel == "regular" {
                Operation::RegularArmor
            } else {
                Operation::PowerArmor
            },
            arguments,
            4,
        )?;
        let pointer = |index: usize| {
            crate::classic_strings::classic_pointer(&projected, index)
                .map(|value| value.map(|address| address.byte_offset as u64))
        };
        let number = |index: usize| crate::classic_strings::classic_number(&projected, index);
        let target = pointer(0)?
            .ok_or_else(|| "Classic armor stage has no active source damage request".to_string())?;
        let flags_index = if channel == "regular" { 5 } else { 4 };
        Ok((
            target,
            ClassicArmorStageInput {
                amount: number(3)?,
                point: crate::q2_classic_hosts::read_float_vec(
                    memory,
                    pointer(1)?
                        .ok_or_else(|| "Classic armor stage lacks its point vector".to_string())?,
                )?,
                normal: crate::q2_classic_hosts::read_float_vec(
                    memory,
                    pointer(2)?
                        .ok_or_else(|| "Classic armor stage lacks its normal vector".to_string())?,
                )?,
                flags: classic_armor_flags(number(flags_index)? as i32),
            },
        ))
    }

    /// `spawnProxyEdict` in TS: allocate through the guest `G_Spawn` entry.
    pub fn spawn_proxy_edict(
        &self,
        invoke: &std::rc::Rc<dyn Fn(GuestCallRequest) -> Result<GuestCallResult, String>>,
    ) -> Result<u64, String> {
        let signature = classic_signature(vec![], Some(q2_pointer()), false);
        let entry = self.entry(self.driver.combat.entries.spawn);
        let request = native_call_request(
            "classic",
            entry,
            &NativeSourceCall {
                entry: NativeEntry::Rva(entry),
                signature,
                arguments: vec![],
            },
            100_000,
        );
        match invoke(request)? {
            GuestCallResult::Value(GuestCallValue::Pointer(Some(address))) => {
                Ok(address.byte_offset as u64)
            }
            _ => Err("Source G_Spawn returned no monster projection".to_string()),
        }
    }

    /// `freeProxyEdict` in TS.
    pub fn free_proxy_edict(
        &self,
        invoke: &std::rc::Rc<dyn Fn(GuestCallRequest) -> Result<GuestCallResult, String>>,
        view: u64,
    ) -> Result<(), String> {
        let signature = classic_signature(vec![q2_pointer()], None, false);
        let entry = self.entry(self.driver.combat.entries.free);
        let request = native_call_request(
            "classic",
            entry,
            &NativeSourceCall {
                entry: NativeEntry::Rva(entry),
                signature,
                arguments: vec![GuestCallValue::Pointer(Some(guest_addr(view)))],
            },
            100_000,
        );
        invoke(request)?;
        Ok(())
    }

    /// `syncProxyEdict` in TS: body + combat projection into the edict.
    pub fn sync_proxy_edict(
        &self,
        memory: &mut GuestMemory,
        view: u64,
        origin: [f32; 3],
        angles: [f32; 3],
        mins: [f32; 3],
        maxs: [f32; 3],
        velocity: [f32; 3],
        health: i32,
        can_take_damage: bool,
        mass: i32,
    ) -> Result<(), String> {
        write_float_vec(memory, view + 4, origin)?;
        write_float_vec(memory, view + 16, angles)?;
        write_float_vec(memory, view + 188, mins)?;
        write_float_vec(memory, view + 200, maxs)?;
        write_float_vec(
            memory,
            self.at(view, self.driver.combat.fields.velocity),
            velocity,
        )?;
        write_i32(
            memory,
            self.at(view, self.driver.combat.fields.health),
            health,
        )?;
        write_i32(
            memory,
            self.at(view, self.driver.combat.fields.damageable),
            can_take_damage as i32,
        )?;
        write_i32(memory, self.at(view, self.driver.combat.fields.mass), mass)
    }

    /// `proxyHealth` in TS.
    pub fn proxy_health(&self, memory: &GuestMemory, view: u64) -> Result<i32, String> {
        read_i32(memory, self.at(view, self.driver.combat.fields.health))
    }

    /// `proxyVelocity` in TS.
    pub fn proxy_velocity(&self, memory: &GuestMemory, view: u64) -> Result<[f32; 3], String> {
        crate::q2_classic_hosts::read_float_vec(
            memory,
            self.at(view, self.driver.combat.fields.velocity),
        )
    }

    /// Whether the record can currently take damage (`damageable` field).
    pub fn is_damageable(&self, memory: &GuestMemory, record: u64) -> Result<bool, String> {
        Ok(read_i32(
            memory,
            self.at(record, self.driver.combat.fields.damageable),
        )? != 0)
    }
}

/// Classic pickup grant kinds (`grants` in `pickup-profile.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicPickupGrant {
    pub entry: u64,
    pub recipient_entry: u64,
    pub recipient_join: u64,
    pub resource: &'static str,
}

pub struct ClassicPickupProfile {
    pub digest: String,
    pub touch: u64,
    pub grants: Vec<ClassicPickupGrant>,
}

/// `classicPickupProfile` dispatch in `pickup-profile.ts` (guest leg):
/// RVAs for the two shipped Xatrix builds.
pub fn classic_pickup_profile(digest: &str) -> Option<ClassicPickupProfile> {
    let grants = |rows: &[(u64, u64, u64, &'static str)]| {
        rows.iter()
            .map(
                |(entry, recipient_entry, recipient_join, resource)| ClassicPickupGrant {
                    entry: *entry,
                    recipient_entry: *recipient_entry,
                    recipient_join: *recipient_join,
                    resource,
                },
            )
            .collect()
    };
    match digest {
        "sha256:8187df3fd5b4d435d8227434d3351aad2b47e546236403e52adcd4d275810c45" => {
            Some(ClassicPickupProfile {
                digest: digest.to_string(),
                touch: 0xab00,
                grants: grants(&[
                    (0xa780, 0xa795, 0xa8cb, "regular"),
                    (0xa3e0, 0xa3e4, 0xa4b8, "inventory"),
                    (0x35ff0, 0x36064, 0x36077, "inventory"),
                    (0x9960, 0x996b, 0x9a72, "inventory"),
                    (0x9ac0, 0x9acb, 0x9d98, "inventory"),
                ]),
            })
        }
        "sha256:0b0d119ea9ed1abbce02f32fe1243bcb69457d10a34a49b775c473210bcb65a3" => {
            Some(ClassicPickupProfile {
                digest: digest.to_string(),
                touch: 0xa3a0,
                grants: grants(&[
                    (0xa020, 0xa035, 0xa16b, "regular"),
                    (0x9c30, 0x9c34, 0x9d08, "inventory"),
                    (0x34c10, 0x34c84, 0x34c97, "inventory"),
                    (0x91b0, 0x91bb, 0x92c2, "inventory"),
                    (0x9310, 0x931b, 0x95e8, "inventory"),
                ]),
            })
        }
        _ => None,
    }
}

/// Touch signature: `(pickup, other, origin, angles)` void.
pub fn classic_pickup_touch_signature() -> crate::abi_plan::GuestCallSignature {
    classic_signature(
        vec![q2_pointer(), q2_pointer(), q2_pointer(), q2_pointer()],
        None,
        false,
    )
}

/// Grant signature: `(pickup, other)` returning int32.
pub fn classic_pickup_grant_signature() -> crate::abi_plan::GuestCallSignature {
    classic_signature(vec![q2_pointer(), q2_pointer()], Some(q2_int()), false)
}

/// Touch request over the provider seam (`NativePrimaryPickups::touch` leg).
pub fn classic_pickup_touch_request(
    module: &str,
    image_base: u64,
    touch: u64,
    pickup: u64,
    other: u64,
    instruction_budget: u64,
) -> GuestCallRequest {
    let target = image_base + touch;
    native_call_request(
        module,
        target,
        &NativeSourceCall {
            entry: NativeEntry::Rva(target),
            signature: classic_pickup_touch_signature(),
            arguments: vec![
                GuestCallValue::Pointer(Some(guest_addr(pickup))),
                GuestCallValue::Pointer(Some(guest_addr(other))),
                GuestCallValue::Pointer(None),
                GuestCallValue::Pointer(None),
            ],
        },
        instruction_budget,
    )
}

/// Grant request over the provider seam.
pub fn classic_pickup_grant_request(
    module: &str,
    image_base: u64,
    entry: u64,
    pickup: u64,
    other: u64,
    instruction_budget: u64,
) -> GuestCallRequest {
    let target = image_base + entry;
    native_call_request(
        module,
        target,
        &NativeSourceCall {
            entry: NativeEntry::Rva(target),
            signature: classic_pickup_grant_signature(),
            arguments: vec![
                GuestCallValue::Pointer(Some(guest_addr(pickup))),
                GuestCallValue::Pointer(Some(guest_addr(other))),
            ],
        },
        instruction_budget,
    )
}

/// Classic allocate/release signatures (`allocate_signature` /
/// `release_signature` over `CLASSIC_Q2_ABI`).
pub fn classic_actor_signatures() -> (
    crate::abi_plan::GuestCallSignature,
    crate::abi_plan::GuestCallSignature,
) {
    use quake_contracts::execution::{GuestStorage, GuestValueLayout};
    let allocate = crate::abi_plan::GuestCallSignature {
        abi: crate::classic_layout::CLASSIC_Q2_ABI,
        parameters: vec![],
        result: Some(GuestValueLayout::Scalar {
            storage: GuestStorage::Pointer,
        }),
        variadic: false,
    };
    let release = crate::abi_plan::GuestCallSignature {
        abi: crate::classic_layout::CLASSIC_Q2_ABI,
        parameters: vec![GuestValueLayout::Scalar {
            storage: GuestStorage::Pointer,
        }],
        result: None,
        variadic: false,
    };
    (allocate, release)
}

/// Classic dispatcher signature: N pointer arguments, void result,
/// `CLASSIC_Q2_ABI` (32-bit cdecl).
pub fn classic_dispatcher_signature(argument_count: usize) -> crate::abi_plan::GuestCallSignature {
    use quake_contracts::execution::{GuestStorage, GuestValueLayout};
    let parameters = (0..argument_count)
        .map(|_| GuestValueLayout::Scalar {
            storage: GuestStorage::Pointer,
        })
        .collect();
    crate::abi_plan::GuestCallSignature {
        abi: crate::classic_layout::CLASSIC_Q2_ABI,
        parameters,
        result: None,
        variadic: false,
    }
}

/// Classic armor flags read for one channel (`q2NativeArmorFlags`
/// in `native-damage.ts`, from the lowered damage flags).
pub fn classic_armor_channel_flags(damage_flags: i32, channel: &str) -> ClassicArmorFlags {
    match channel {
        "regular" => ClassicArmorFlags {
            no_armor: (damage_flags & 2) != 0,
            no_power_armor: false,
            no_regular_armor: (damage_flags & 0x80) != 0,
            energy: (damage_flags & 4) != 0,
        },
        "powered" => ClassicArmorFlags {
            no_armor: (damage_flags & 2) != 0,
            no_power_armor: (damage_flags & 0x100) != 0,
            no_regular_armor: false,
            energy: (damage_flags & 4) != 0,
        },
        _ => ClassicArmorFlags {
            no_armor: false,
            no_power_armor: false,
            no_regular_armor: false,
            energy: false,
        },
    }
}

/// Classic armor absorb call: `Q2CheckArmor` / `Q2CheckPower`
/// source calls driven by the original entries with classic ABI.
pub fn classic_armor_absorb_request(
    module: &str,
    bindings: &ClassicCombatBindings,
    channel: &str,
    target: u64,
    point: u64,
    normal: u64,
    amount: i32,
    flags: i32,
    instruction_budget: u64,
) -> Result<GuestCallRequest, String> {
    let (entry, signature) = match channel {
        "regular" => (
            bindings.entry(bindings.driver.combat.entries.regular_armor),
            classic_combat_signatures()?.1,
        ),
        "powered" => (
            bindings.entry(bindings.driver.combat.entries.power_armor),
            classic_combat_signatures()?.2,
        ),
        _ => return Err("Classic armor channel must be regular or powered".to_string()),
    };
    let arguments = if channel == "regular" {
        vec![
            GuestCallValue::Pointer(Some(guest_addr(target))),
            GuestCallValue::Pointer(Some(guest_addr(point))),
            GuestCallValue::Pointer(Some(guest_addr(normal))),
            GuestCallValue::Int32(amount),
            GuestCallValue::Int32(0),
            GuestCallValue::Int32(flags),
        ]
    } else {
        vec![
            GuestCallValue::Pointer(Some(guest_addr(target))),
            GuestCallValue::Pointer(Some(guest_addr(point))),
            GuestCallValue::Pointer(Some(guest_addr(normal))),
            GuestCallValue::Int32(amount),
            GuestCallValue::Int32(flags),
        ]
    };
    Ok(native_call_request(
        module,
        entry,
        &NativeSourceCall {
            entry: NativeEntry::Rva(entry),
            signature,
            arguments,
        },
        instruction_budget,
    ))
}

/// Bind the classic armor stage for one channel over
/// `bind_native_mod_entry` (`installArmorHooks` in TS): each guest
/// call is decoded and routed through `intercept` (the host's
/// `ArmorIntercept`), which decides whether to call `original`.
pub fn bind_classic_armor_stage(
    bindings: ClassicCombatBindings,
    table: &mut crate::guest_runner::GuestCallbackTable,
    module: &str,
    channel: &str,
    invoke: Rc<
        dyn Fn(
            u64,
            &crate::abi_plan::GuestCallSignature,
            &[GuestCallValue],
        ) -> Result<GuestCallResult, String>,
    >,
    stack: Rc<dyn Fn() -> u64>,
    accepts: Rc<dyn Fn() -> bool>,
    read_vec: Rc<dyn Fn(u64) -> Result<[f32; 3], String>>,
    intercept: Rc<
        dyn Fn(
            u64,
            &ClassicArmorStageInput,
            &dyn Fn() -> Result<GuestCallResult, String>,
        ) -> Result<GuestCallResult, String>,
    >,
) -> Result<crate::native_mod_entries::NativeModEntryBinding, String> {
    let (entry, signature) = match channel {
        "regular" => (
            bindings.entry(bindings.driver.combat.entries.regular_armor),
            classic_combat_signatures()?.1,
        ),
        "powered" => (
            bindings.entry(bindings.driver.combat.entries.power_armor),
            classic_combat_signatures()?.2,
        ),
        _ => return Err("Classic armor channel must be regular or powered".to_string()),
    };
    let operation = if channel == "regular" {
        Operation::RegularArmor
    } else {
        Operation::PowerArmor
    };
    let call = crate::native_combat_call::stock_native_combat_call(operation, 4);
    let flags_index = if channel == "regular" { 5 } else { 4 };
    let execute = Rc::new(
        move |values: &[GuestCallValue],
              original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>| {
            let projected = read_native_combat_arguments(&call, operation, values, 4)?;
            let pointer = |index: usize| {
                crate::classic_strings::classic_pointer(&projected, index)
                    .map(|value| value.map(|address| address.byte_offset as u64))
            };
            let number = |index: usize| crate::classic_strings::classic_number(&projected, index);
            let target = pointer(0)?.ok_or_else(|| {
                "Classic armor stage has no active source damage request".to_string()
            })?;
            let input =
                ClassicArmorStageInput {
                    amount: number(3)?,
                    point: read_vec(pointer(1)?.ok_or_else(|| {
                        "Classic armor stage lacks its point vector".to_string()
                    })?)?,
                    normal: read_vec(pointer(2)?.ok_or_else(|| {
                        "Classic armor stage lacks its normal vector".to_string()
                    })?)?,
                    flags: classic_armor_flags(number(flags_index)? as i32),
                };
            intercept(target, &input, &|| original(values))
        },
    )
        as Rc<
            dyn Fn(
                &[GuestCallValue],
                &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
            ) -> Result<GuestCallResult, String>,
        >;
    bind_native_mod_entry(
        table,
        entry,
        format!("{module}:classic-{channel}-armor"),
        signature,
        invoke,
        stack,
        execute,
        accepts,
    )
}

/// Bind the classic damage hook over `bind_native_mod_entry`
/// (`installDamageHooks` in TS): guest damage calls are decoded
/// and routed through `on_incoming` (provenance capture + combat
/// apply stay host-side).
pub fn bind_classic_damage_hook(
    bindings: ClassicCombatBindings,
    table: &mut crate::guest_runner::GuestCallbackTable,
    module: &str,
    invoke: Rc<
        dyn Fn(
            u64,
            &crate::abi_plan::GuestCallSignature,
            &[GuestCallValue],
        ) -> Result<GuestCallResult, String>,
    >,
    stack: Rc<dyn Fn() -> u64>,
    accepts: Rc<dyn Fn() -> bool>,
    on_incoming: Rc<dyn Fn(&ClassicIncomingDamage) -> Result<(), String>>,
) -> Result<crate::native_mod_entries::NativeModEntryBinding, String> {
    let entry = bindings.entry(bindings.driver.combat.entries.damage);
    let signature = classic_combat_signatures()?.0;
    let execute = Rc::new(
        move |values: &[GuestCallValue],
              _original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>| {
            let incoming = bindings.decode_incoming(values)?;
            on_incoming(&incoming)?;
            Ok(GuestCallResult::Void)
        },
    )
        as Rc<
            dyn Fn(
                &[GuestCallValue],
                &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
            ) -> Result<GuestCallResult, String>,
        >;
    bind_native_mod_entry(
        table,
        entry,
        format!("{module}:classic-source-damage"),
        signature,
        invoke,
        stack,
        execute,
        accepts,
    )
}

/// Re-export for callers: the classic ABI kind.
pub fn classic_abi() -> crate::abi_plan::CallAbiKind {
    crate::classic_layout::CLASSIC_Q2_ABI
}

/// `CallbackContext` for classic host messages.
pub fn classic_callback_context(module: &str) -> CallbackContext {
    CallbackContext {
        module: module.to_string(),
        callback_address: None,
    }
}

/// Classic printf layouts passthrough (`variadicLayouts` leg).
pub fn classic_variadic_layouts_for(
    format: &str,
) -> Vec<quake_contracts::execution::GuestValueLayout> {
    classic_printf_layouts(format)
}

/// Cdecl scalar helper passthrough for value marshaling.
pub fn classic_cdecl_scalar(value: f64, kind: NativeScalar) -> Result<GuestCallValue, String> {
    scalar(value, kind)
}

/// Cdecl signature helper passthrough.
pub fn classic_cdecl_signature(
    parameters: Vec<quake_contracts::execution::GuestStorage>,
    result: Option<quake_contracts::execution::GuestStorage>,
) -> crate::abi_plan::GuestCallSignature {
    cdecl_signature(parameters, result)
}

#[cfg(test)]
mod q2_classic_mod_live_tests {
    use super::*;
    use quake_contracts::execution::GuestStorage;
    use quake_contracts::gameplay::{AttackProvenance, AttackProvenanceCause};
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::Vec3;
    use quake_contracts::time::SourceTime;

    const XATRIX: &str = "sha256:8187df3fd5b4d435d8227434d3351aad2b47e546236403e52adcd4d275810c45";

    fn request() -> DamageRequest {
        let owner = create_identity_owner("test");
        DamageRequest {
            attack: AttackProvenance {
                sequence: 0,
                time: SourceTime::Seconds(0.0),
                attacker: None,
                inflictor: None,
                originating_projectile: None,
                weapon: None,
                weapon_provider: "test".to_string(),
                damage_powerup_owner: None,
                combat_provider: "test".to_string(),
                inventory_provider: "test".to_string(),
                movement_provider: "test".to_string(),
                cause: AttackProvenanceCause::Q2 {
                    means_of_death: 0,
                    damage_flags: 0,
                    native: None,
                },
            },
            target: owner.actor(1, 0),
            amount: 10.0,
            knockback: 0.0,
            direction: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            point: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            normal: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            delivery: "direct".to_string(),
        }
    }

    #[test]
    fn shipped_profiles_validate() {
        let profile = classic_primary_world_profile(XATRIX).unwrap();
        assert_eq!(profile.table_tag, 68);
        assert!(validate_classic_primary_world_profile(&profile).is_ok());
        assert!(classic_primary_world_profile("sha256:unknown").is_none());
        let bindings = ClassicCombatBindings::create(XATRIX, 0x1000).unwrap();
        assert!(classic_combat_signatures().is_ok());
        let _ = bindings;
    }

    #[test]
    fn compatibility_agreement() {
        let common = ClassicCompatibilityCommon {
            weapons_client: 84,
            inventory_client: 84,
            commands_pointer: 84,
            drop_pointer: 84,
            pickups_supply_client: 84,
            commands_inventory: 740,
            inventory_offset: 740,
            drop_inventory: 740,
            pickups_inventory: 740,
            commands_table: 0x10,
            pickups_table: 0x10,
            commands_stride: 76,
            pickups_stride: 76,
            commands_count: 48,
            pickups_count: 48,
            inventory_count: 256,
        };
        assert!(validate_classic_compatibility(&common).is_ok());
        let mut bad = common.clone();
        bad.commands_stride = 72;
        assert!(validate_classic_compatibility(&bad).is_err());
    }

    #[test]
    fn armor_flags_decode_bits() {
        assert_eq!(
            classic_armor_flags(2 | 0x80 | 4),
            ClassicArmorFlags {
                no_armor: true,
                no_power_armor: false,
                no_regular_armor: true,
                energy: true
            }
        );
        assert_eq!(
            classic_armor_flags(0x100),
            ClassicArmorFlags {
                no_armor: false,
                no_power_armor: true,
                no_regular_armor: false,
                energy: false
            }
        );
    }

    #[test]
    fn pickup_profiles_and_requests() {
        let profile = classic_pickup_profile(XATRIX).unwrap();
        assert_eq!(profile.touch, 0xab00);
        assert_eq!(profile.grants.len(), 5);
        let touch =
            classic_pickup_touch_request("mod", 0x1000, profile.touch, 0x2000, 0x3000, 1000);
        assert_eq!(touch.target, 0x1000 + 0xab00);
        assert_eq!(touch.arguments.len(), 4);
        let grant = classic_pickup_grant_request(
            "mod",
            0x1000,
            profile.grants[0].entry,
            0x2000,
            0x3000,
            1000,
        );
        assert_eq!(grant.arguments.len(), 2);
        assert!(classic_pickup_profile("sha256:unknown").is_none());
    }

    #[test]
    fn damage_lowering_uses_classic_cause() {
        let bindings = ClassicCombatBindings::create(XATRIX, 0x1000).unwrap();
        let lowered = bindings.lower_damage(&request()).unwrap();
        assert_eq!(lowered.damage_flags, 0);
        assert!(classic_cdecl_scalar(5.9, NativeScalar::Int32).is_ok());
        let signature =
            classic_cdecl_signature(vec![GuestStorage::Pointer], Some(GuestStorage::Int32));
        assert_eq!(signature.parameters.len(), 1);
    }

    #[test]
    fn incoming_damage_decodes_positions() {
        let bindings = ClassicCombatBindings::create(XATRIX, 0x1000).unwrap();
        let values = vec![
            GuestCallValue::Pointer(Some(guest_addr(0x100))),
            GuestCallValue::Pointer(Some(guest_addr(0x200))),
            GuestCallValue::Pointer(Some(guest_addr(0x300))),
            GuestCallValue::Pointer(None),
            GuestCallValue::Pointer(None),
            GuestCallValue::Pointer(None),
            GuestCallValue::Int32(10),
            GuestCallValue::Int32(0),
            GuestCallValue::Int32(0),
            GuestCallValue::Int32(0),
        ];
        let incoming = bindings.decode_incoming(&values).unwrap();
        assert_eq!(incoming.target, 0x100);
        assert_eq!(incoming.amount, 10);
        assert_eq!(incoming.means_of_death, 0);
    }

    #[test]
    fn world_agreement_and_bounds() {
        let profile = classic_primary_world_profile(XATRIX).unwrap();
        assert!(
            validate_classic_world_agreement(&profile, 740, 256, 0x4b828, 76, 48, 0, 56, 2).is_ok()
        );
        assert!(
            validate_classic_world_agreement(&profile, 740, 256, 0x4b828, 72, 48, 0, 56, 2)
                .is_err()
        );
        assert!(classic_field_bound(0, 4, 8).is_ok());
        assert!(classic_field_bound(6, 4, 8).is_err());
        assert!(classic_image_check(0x10, 1, 0x1000, &[(0x10, 0x100, "execute")], true).is_ok());
        assert!(classic_image_check(0x10, 1, 0x1000, &[(0x10, 0x100, "none")], true).is_err());
    }
}
