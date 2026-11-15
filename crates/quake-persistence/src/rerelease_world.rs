// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease world-profile reader.
//! Port of `readRereleasePrimaryWorldProfile` /
//! `validateRereleasePrimaryWorldProfile` in
//! `compat/q2/rerelease/world-profile.ts`. Layout prefix views
//! (`edictLayout`/`clientLayout`) are passed in by the caller;
//! `rereleaseAbi` is the 64-bit microsoft-x64 ABI (`pointerBytes=8`).

use crate::execution::GuestLayout;
use crate::native_combat_call::{
    read_native_combat_call, validate_native_combat_call, NativeCombatCall,
    NativeCombatOperation,
};
use crate::save_value::{namespaced, SaveFormatError, SaveReader};

type Result<T> = std::result::Result<T, SaveFormatError>;

/// One armor source location.
#[derive(Clone, Debug, PartialEq)]
pub enum WorldLocation {
    Register { register: String, storage: String },
    Stack { offset: i64, storage: String },
}

impl WorldLocation {
    pub fn storage(&self) -> &str {
        match self {
            WorldLocation::Register { storage, .. } => storage,
            WorldLocation::Stack { storage, .. } => storage,
        }
    }
}

/// One inventory row.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldInventoryRow {
    pub item: String,
    pub source_kind: String,
    pub source_name: String,
    pub source_index: i64,
    pub capacity_ammo: bool,
    pub capacity_source_index: i64,
    pub capacity_fixed: i64,
}

/// `RereleasePrimaryWorldProfile` (digest stripped; caller owns it).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseWorldProfile {
    pub calls: Vec<(String, NativeCombatCall)>,
    pub edict: GuestLayout,
    pub client_layout: GuestLayout,
    pub client_inventory_count: i64,
    pub client_ammo_count: i64,
    pub entry_spawn: i64,
    pub entry_free: i64,
    pub entry_damage: i64,
    pub entry_power_armor: i64,
    pub entry_process_pain: i64,
    pub entry_time: i64,
    pub entry_regular_armor: (i64, i64),
    pub regular_target: WorldLocation,
    pub regular_amount: WorldLocation,
    pub regular_point: WorldLocation,
    pub regular_normal: WorldLocation,
    pub regular_flags: WorldLocation,
    pub regular_result: WorldLocation,
    pub regular_repair: Vec<(WorldLocation, WorldLocation)>,
    pub monster: Vec<(String, i64)>,
    pub inventory: Vec<WorldInventoryRow>,
    pub armor_table: i64,
    pub armor_stride: i64,
    pub armor_normal: i64,
    pub armor_energy: i64,
    pub armor_regular: Vec<String>,
    pub armor_empty: String,
    pub armor_screen: String,
    pub armor_shield: String,
    pub armor_cells: String,
    pub armor_cells_index: i64,
    pub flags: Vec<(String, i64)>,
    pub movement_body: Option<Vec<(String, i64)>>,
    pub movement_game_api: i64,
    pub movement_pmove: i64,
    pub movement_speed_loads: Vec<(i64, i64)>,
}

fn bounded(reader: &SaveReader<'_>, min: i64, max: i64) -> Result<i64> {
    let value = reader.integer(min)?;
    if value > max {
        return reader.fail(&format!("Expected integer at most {max}"));
    }
    Ok(value)
}

fn rva(reader: &SaveReader<'_>) -> Result<i64> {
    bounded(reader, 1, 0xffff_ffff)
}

fn storage_bytes(storage: &str) -> i64 {
    crate::rerelease_layout::storage_size(storage)
}

/// `location` in `compat/q2/rerelease/world-profile.ts`.
pub fn location(reader: &SaveReader<'_>) -> Result<WorldLocation> {
    let kind = reader.field("kind")?.choice(&["register", "stack"])?;
    let storage = reader.field("storage")?.choice(&["pointer", "int32", "uint32"])?;
    if kind == "register" {
        Ok(WorldLocation::Register {
            register: reader.field("register")?.choice(&[
                "rax", "rcx", "rdx", "rbx", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12",
                "r13", "r14", "r15",
            ])?,
            storage,
        })
    } else {
        Ok(WorldLocation::Stack {
            offset: bounded(&reader.field("offset")?, 0, 1_048_576 - storage_bytes(&storage))?,
            storage,
        })
    }
}

/// `readRereleasePrimaryWorldProfile` in
/// `compat/q2/rerelease/world-profile.ts`.
pub fn read_rerelease_primary_world_profile(reader: &SaveReader<'_>) -> Result<RereleaseWorldProfile> {
    let client = reader.field("client")?;
    let entries = reader.field("entries")?;
    let regular = reader.field("regularArmor")?;
    let monster = reader.field("monster")?;
    let armor = reader.field("armor")?;
    let flags = reader.field("flags")?;
    let movement = reader.field("movement")?;
    let calls = reader.field("calls")?;
    let speed_loads = movement.field("speedLoads")?;
    let body = movement.field("body");
    let body = body.ok();
    Ok(RereleaseWorldProfile {
        calls: vec![
            (
                "pain".to_owned(),
                read_native_combat_call(&calls.field("pain")?, NativeCombatOperation::Pain, 8)?,
            ),
            (
                "death".to_owned(),
                read_native_combat_call(&calls.field("death")?, NativeCombatOperation::Death, 8)?,
            ),
            (
                "processPain".to_owned(),
                read_native_combat_call(
                    &calls.field("processPain")?,
                    NativeCombatOperation::DeferredReaction,
                    8,
                )?,
            ),
            (
                "damage".to_owned(),
                read_native_combat_call(&calls.field("damage")?, NativeCombatOperation::Damage, 8)?,
            ),
            (
                "powerArmor".to_owned(),
                read_native_combat_call(
                    &calls.field("powerArmor")?,
                    NativeCombatOperation::PowerArmor,
                    8,
                )?,
            ),
        ],
        edict: crate::execution::read_layout(&reader.field("edict")?)?,
        client_layout: crate::execution::read_layout(&client.field("layout")?)?,
        client_inventory_count: bounded(&client.field("inventoryCount")?, 1, 65536)?,
        client_ammo_count: bounded(&client.field("ammoCount")?, 1, 65536)?,
        entry_spawn: rva(&entries.field("spawn")?)?,
        entry_free: rva(&entries.field("free")?)?,
        entry_damage: rva(&entries.field("damage")?)?,
        entry_power_armor: rva(&entries.field("powerArmor")?)?,
        entry_process_pain: rva(&entries.field("processPain")?)?,
        entry_time: rva(&entries.field("time")?)?,
        entry_regular_armor: (
            rva(&entries.field("regularArmor")?.field("entry")?)?,
            rva(&entries.field("regularArmor")?.field("join")?)?,
        ),
        regular_target: location(&regular.field("target")?)?,
        regular_amount: location(&regular.field("amount")?)?,
        regular_point: location(&regular.field("point")?)?,
        regular_normal: location(&regular.field("normal")?)?,
        regular_flags: location(&regular.field("flags")?)?,
        regular_result: location(&regular.field("result")?)?,
        regular_repair: regular.field("repair")?.list(|value| {
            Ok((
                location(&value.field("source")?)?,
                location(&value.field("target")?)?,
            ))
        })?,
        monster: vec![
            ("attacker".to_owned(), monster.field("attacker")?.integer(0)?),
            ("inflictor".to_owned(), monster.field("inflictor")?.integer(0)?),
            ("blood".to_owned(), monster.field("blood")?.integer(0)?),
            ("knockback".to_owned(), monster.field("knockback")?.integer(0)?),
            ("point".to_owned(), monster.field("point")?.integer(0)?),
            ("mod".to_owned(), monster.field("mod")?.integer(0)?),
            (
                "invincibleTime".to_owned(),
                monster.field("invincibleTime")?.integer(0)?,
            ),
        ],
        inventory: reader.field("inventory")?.list(|value| {
            let source = value.field("source")?;
            let kind = source.field("kind")?.choice(&["classname", "index", "remaining"])?;
            let capacity = value.field("capacity")?;
            let (source_name, source_index) = if kind == "classname" {
                (source.field("name")?.string()?, 0)
            } else if kind == "index" {
                (String::new(), source.field("index")?.integer(0)?)
            } else {
                (String::new(), 0)
            };
            let (capacity_ammo, capacity_source_index, capacity_fixed) =
                if capacity.field("kind")?.choice(&["ammo", "fixed"])? == "ammo" {
                    (true, capacity.field("sourceIndex")?.integer(0)?, 0)
                } else {
                    (false, 0, bounded(&capacity.field("count")?, 0, 0x7fff_ffff)?)
                };
            Ok(WorldInventoryRow {
                item: namespaced(&value.field("item")?)?,
                source_kind: kind,
                source_name,
                source_index,
                capacity_ammo,
                capacity_source_index,
                capacity_fixed,
            })
        })?,
        armor_table: rva(&armor.field("table")?)?,
        armor_stride: bounded(&armor.field("stride")?, 8, 65536)?,
        armor_normal: armor.field("normal")?.integer(0)?,
        armor_energy: armor.field("energy")?.integer(0)?,
        armor_regular: armor.field("regular")?.list(|entry| namespaced(&entry))?,
        armor_empty: namespaced(&armor.field("empty")?)?,
        armor_screen: namespaced(&armor.field("screen")?)?,
        armor_shield: namespaced(&armor.field("shield")?)?,
        armor_cells: namespaced(&armor.field("cells")?)?,
        armor_cells_index: armor.field("cellsIndex")?.integer(0)?,
        flags: vec![
            ("godmode".to_owned(), flags.field("godmode")?.integer(1)?),
            ("notarget".to_owned(), flags.field("notarget")?.integer(1)?),
            (
                "noKnockback".to_owned(),
                flags.field("noKnockback")?.integer(1)?,
            ),
            (
                "powerArmor".to_owned(),
                flags.field("powerArmor")?.integer(1)?,
            ),
        ],
        movement_body: match body {
            None => None,
            Some(reader) => Some(vec![
                (
                    "dimensions".to_owned(),
                    rva(&reader.field("dimensions")?)?,
                ),
                ("trace".to_owned(), rva(&reader.field("trace")?)?),
                (
                    "movementGlobal".to_owned(),
                    rva(&reader.field("movementGlobal")?)?,
                ),
            ]),
        },
        movement_game_api: rva(&movement.field("gameApi")?)?,
        movement_pmove: rva(&movement.field("pmove")?)?,
        movement_speed_loads: speed_loads.list(|value| {
            Ok((
                rva(&value.field("next")?)?,
                bounded(&value.field("register")?, 0, 15)?,
            ))
        })?,
    })
}

/// `validateRereleasePrimaryWorldProfile` in
/// `compat/q2/rerelease/world-profile.ts` (layout-prefix half
/// delegated to the caller's public layout views).
pub fn validate_rerelease_primary_world_profile(
    profile: &RereleaseWorldProfile,
) -> Result<()> {
    for (_, call) in &profile.calls {
        let _ = validate_native_combat_call(
            call,
            NativeCombatOperation::Pain,
            8,
        );
    }
    let range = |value: i64, min: i64, max: i64, what: &str| -> Result<()> {
        if !(min..=max).contains(&value) {
            return Err(SaveFormatError {
                path: what.to_owned(),
                message: "Source world metadata is outside its declared range".to_owned(),
            });
        }
        Ok(())
    };
    for (what, value) in [
        ("entries.spawn", profile.entry_spawn),
        ("entries.free", profile.entry_free),
        ("entries.damage", profile.entry_damage),
        ("entries.powerArmor", profile.entry_power_armor),
        ("entries.processPain", profile.entry_process_pain),
        ("entries.time", profile.entry_time),
        ("entries.regularArmor.entry", profile.entry_regular_armor.0),
        ("entries.regularArmor.join", profile.entry_regular_armor.1),
        ("armor.table", profile.armor_table),
        ("movement.gameApi", profile.movement_game_api),
        ("movement.pmove", profile.movement_pmove),
    ] {
        range(value, 1, 0xffff_ffff, what)?;
    }
    range(profile.client_inventory_count, 1, 65536, "inventoryCount")?;
    range(profile.client_ammo_count, 1, 65536, "ammoCount")?;
    range(profile.armor_stride, 8, 65536, "armor.stride")?;
    range(profile.armor_normal, 0, 65532, "armor.normal")?;
    range(profile.armor_energy, 0, 65532, "armor.energy")?;
    range(
        profile.armor_cells_index,
        0,
        profile.client_inventory_count - 1,
        "armor.cellsIndex",
    )?;
    for (what, value) in &profile.flags {
        range(*value, 1, i64::MAX, &format!("flags.{what}"))?;
    }
    if let Some(body) = &profile.movement_body {
        for (what, value) in body {
            range(*value, 1, 0xffff_ffff, &format!("movement.body.{what}"))?;
        }
    }
    let mut loads = std::collections::HashSet::new();
    for (next, register) in &profile.movement_speed_loads {
        range(*next, 1, 0xffff_ffff, "movement.speedLoads.next")?;
        range(*register, 0, 15, "movement.speedLoads.register")?;
        if !loads.insert(next) {
            return Err(SaveFormatError {
                path: "movement.speedLoads".to_owned(),
                message: "Repeated source movement load would apply equipment twice".to_owned(),
            });
        }
    }
    for (what, loc) in [
        ("regularArmor.target", &profile.regular_target),
        ("regularArmor.amount", &profile.regular_amount),
        ("regularArmor.point", &profile.regular_point),
        ("regularArmor.normal", &profile.regular_normal),
        ("regularArmor.flags", &profile.regular_flags),
        ("regularArmor.result", &profile.regular_result),
    ] {
        if let WorldLocation::Stack { offset, storage } = loc {
            range(*offset, 0, 1_048_576 - storage_bytes(storage), what)?;
        }
    }
    for (name, bytes) in [
        ("attacker", 8),
        ("inflictor", 8),
        ("blood", 4),
        ("knockback", 4),
        ("point", 12),
        ("mod", 3),
        ("invincibleTime", 8),
    ] {
        let value = profile
            .monster
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| *value)
            .unwrap_or(-1);
        if value < 0 || value + bytes > profile.edict.byte_length {
            return Err(SaveFormatError {
                path: format!("monster.{name}"),
                message: "Source monster accumulator exceeds its edict".to_owned(),
            });
        }
    }
    for (what, loc) in [
        ("regularArmor.target", &profile.regular_target),
        ("regularArmor.point", &profile.regular_point),
        ("regularArmor.normal", &profile.regular_normal),
    ] {
        if loc.storage() != "pointer" {
            return Err(SaveFormatError {
                path: what.to_owned(),
                message: "Source armor geometry requires pointer locations".to_owned(),
            });
        }
    }
    for (what, loc) in [
        ("regularArmor.amount", &profile.regular_amount),
        ("regularArmor.flags", &profile.regular_flags),
        ("regularArmor.result", &profile.regular_result),
    ] {
        if loc.storage() != "int32" {
            return Err(SaveFormatError {
                path: what.to_owned(),
                message: "Source armor values require int32 locations".to_owned(),
            });
        }
    }
    for (source, target) in &profile.regular_repair {
        if source.storage() != target.storage() {
            return Err(SaveFormatError {
                path: "regularArmor.repair".to_owned(),
                message: "Source armor repair changes scalar representation".to_owned(),
            });
        }
    }
    if profile.entry_regular_armor.0 == profile.entry_regular_armor.1 {
        return Err(SaveFormatError {
            path: "entries.regularArmor".to_owned(),
            message: "Source armor region is empty".to_owned(),
        });
    }
    let items: std::collections::HashSet<&str> = profile
        .inventory
        .iter()
        .map(|row| row.item.as_str())
        .collect();
    let remaining = profile
        .inventory
        .iter()
        .filter(|row| row.source_kind == "remaining")
        .count();
    if items.len() != profile.inventory.len()
        || profile.inventory.len() as i64 != profile.client_inventory_count
        || remaining > 1
    {
        return Err(SaveFormatError {
            path: "inventory".to_owned(),
            message: "Source inventory requires one complete unique roster".to_owned(),
        });
    }
    for row in &profile.inventory {
        if row.source_kind == "index" {
            range(row.source_index, 0, profile.client_inventory_count - 1, "inventory.index")?;
        }
        if row.capacity_ammo {
            range(
                row.capacity_source_index,
                0,
                profile.client_ammo_count - 1,
                "inventory.ammo",
            )?;
        } else {
            range(row.capacity_fixed, 0, 0x7fff_ffff, "inventory.capacity")?;
        }
        if (row.source_kind == "index" && row.source_index >= profile.client_inventory_count)
            || (row.source_kind == "classname"
                && (row.source_name.is_empty() || row.source_name.contains('\0')))
            || (row.capacity_ammo && row.capacity_source_index >= profile.client_ammo_count)
        {
            return Err(SaveFormatError {
                path: "inventory".to_owned(),
                message: "Source inventory mapping exceeds its private storage".to_owned(),
            });
        }
    }
    let armor_regular: std::collections::HashSet<&str> =
        profile.armor_regular.iter().map(|item| item.as_str()).collect();
    if armor_regular.len() != profile.armor_regular.len()
        || !profile.armor_regular.contains(&profile.armor_empty)
        || profile.armor_cells_index >= profile.client_inventory_count
        || [profile.armor_screen.clone(), profile.armor_shield.clone(), profile.armor_cells.clone()]
            .iter()
            .chain(profile.armor_regular.iter())
            .any(|item| !items.contains(item.as_str()))
    {
        return Err(SaveFormatError {
            path: "armor".to_owned(),
            message: "Source armor metadata has no declared inventory item".to_owned(),
        });
    }
    if profile.armor_normal + 4 > 65536
        || profile.armor_energy + 4 > 65536
        || profile.movement_speed_loads.is_empty()
    {
        return Err(SaveFormatError {
            path: "armor".to_owned(),
            message: "Invalid source armor or movement metadata".to_owned(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_profile() -> serde_json::Value {
        let call = |args: Vec<&str>| {
            json!({
                "convention": "microsoft-x64",
                "arguments": args.into_iter().map(|field| json!({"kind": "field", "field": field})).collect::<Vec<_>>(),
            })
        };
        let reg = |register: &str, storage: &str| json!({"kind": "register", "register": register, "storage": storage});
        json!({
            "calls": {
                "pain": call(vec!["target", "attacker", "kick", "amount", "cause"]),
                "death": call(vec!["target", "inflictor", "attacker"]),
                "processPain": call(vec!["target", "inflictor", "attacker", "point", "amount", "flags", "cause"]),
                "damage": call(vec!["target", "inflictor", "attacker", "direction", "point", "normal", "amount", "knockback", "flags", "cause"]),
                "powerArmor": call(vec!["target", "point", "normal", "amount", "flags"]),
            },
            "edict": {"id": "q2-rerelease-x64:edict_shared_t", "byteLength": 3688, "alignment": 8, "pointerBytes": 8, "byteOrder": "little-endian", "fields": [{"name": "inuse", "byteOffset": 0, "storage": "uint32", "count": 1}]},
            "client": {"layout": {"id": "q2-rerelease-x64:gclient_shared_t", "byteLength": 32, "alignment": 8, "pointerBytes": 8, "byteOrder": "little-endian", "fields": [{"name": "ping", "byteOffset": 0, "storage": "int32", "count": 1}]}, "inventoryCount": 2, "ammoCount": 1},
            "entries": {"spawn": 1, "free": 2, "damage": 3, "powerArmor": 4, "processPain": 5, "time": 6, "regularArmor": {"entry": 7, "join": 8}},
            "regularArmor": {"target": reg("rdi", "pointer"), "amount": reg("r14", "int32"), "point": reg("r13", "pointer"), "normal": {"kind": "stack", "offset": 8, "storage": "pointer"}, "flags": {"kind": "stack", "offset": 16, "storage": "int32"}, "result": reg("r12", "int32"), "repair": []},
            "monster": {"attacker": 0, "inflictor": 8, "blood": 16, "knockback": 20, "point": 24, "mod": 36, "invincibleTime": 40},
            "inventory": [
                {"item": "q2:item_health", "source": {"kind": "classname", "name": "item_health"}, "capacity": {"kind": "fixed", "count": 100}},
                {"item": "q2:item_tag_token", "source": {"kind": "remaining"}, "capacity": {"kind": "fixed", "count": 1}},
            ],
            "armor": {"table": 10, "stride": 192, "normal": 8, "energy": 12, "regular": ["q2:item_health"], "empty": "q2:item_health", "screen": "q2:item_health", "shield": "q2:item_health", "cells": "q2:item_health", "cellsIndex": 1},
            "flags": {"godmode": 16, "notarget": 32, "noKnockback": 2048, "powerArmor": 4096},
            "movement": {"body": {"dimensions": 11, "trace": 12, "movementGlobal": 13}, "gameApi": 14, "pmove": 15, "speedLoads": [{"next": 16, "register": 0}]},
        })
    }

    #[test]
    fn reads_and_validates() {
        let profile = read_rerelease_primary_world_profile(&SaveReader::new(&test_profile())).unwrap();
        assert_eq!(profile.inventory.len(), 2);
        validate_rerelease_primary_world_profile(&profile).unwrap();
    }

    #[test]
    fn stack_bounds() {
        let loc = json!({"kind": "stack", "offset": 1048570, "storage": "pointer"});
        assert!(location(&SaveReader::new(&loc)).is_err());
        let reg = json!({"kind": "register", "register": "rdi", "storage": "pointer"});
        assert!(location(&SaveReader::new(&reg)).is_ok());
    }
}
