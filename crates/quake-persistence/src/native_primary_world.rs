// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic Q2 primary world-profile reader.
//! Port of `src/compat/q2/classic/world-profile.ts`
//! (`readClassicPrimaryWorldProfile` + its table validation).
//! The combat-call half reuses `native_combat_call` with the
//! 32-bit classic ABI (`pointerBytes = 4`).

use crate::native_combat_call::{
    read_native_combat_call, NativeCombatCall, NativeCombatOperation,
};
use crate::native_primary_reader::native_offset;
use crate::save_value::{namespaced, SaveFormatError, SaveReader};

type Result<T> = std::result::Result<T, SaveFormatError>;

/// One unnamed item-table entry.
#[derive(Clone, Debug, PartialEq)]
pub struct UnnamedItem {
    pub index: u32,
    pub label: String,
    pub item: String,
}

/// `ClassicPrimaryWorldProfile` in `compat/q2/classic/world-profile.ts`
/// (digest carried by the parent profile in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicWorldProfile {
    pub calls: Vec<(String, NativeCombatCall)>,
    pub game: String,
    pub entity_bytes: i64,
    pub fields_health: u32,
    pub fields_damageable: u32,
    pub fields_flags: u32,
    pub fields_mass: u32,
    pub fields_velocity: u32,
    pub fields_pain: u32,
    pub fields_die: u32,
    pub client_inventory: u32,
    pub client_inventory_count: i64,
    pub client_max_grenades: u32,
    pub client_invincible_frame: u32,
    pub client_userinfo: u32,
    pub client_view_angles: u32,
    pub client_userinfo_bytes: i64,
    pub entries_damage: u32,
    pub entries_power_armor: u32,
    pub entries_regular_armor: u32,
    pub entries_spawn: u32,
    pub entries_free: u32,
    pub globals_level_frame: u32,
    pub globals_item_list: u32,
    pub globals_item_bytes: i64,
    pub items_jacket: u32,
    pub items_combat: u32,
    pub items_body: u32,
    pub items_screen: u32,
    pub items_shield: u32,
    pub items_cells: u32,
    pub items_grenades: u32,
    pub item_fields_class_name: u32,
    pub item_fields_armor_info: u32,
    pub armor_info_normal: u32,
    pub armor_info_energy: u32,
    pub flags_invulnerable: u32,
    pub flags_notarget: u32,
    pub flags_no_knockback: u32,
    pub flags_power_armor: u32,
    pub teams_model: u32,
    pub teams_skin: u32,
    pub armor_regular: Vec<u32>,
    pub armor_empty: u32,
    pub table_count: i64,
    pub table_class_name: u32,
    pub table_label: u32,
    pub table_flags: u32,
    pub table_ammo_flag: i64,
    pub table_tag: u32,
    pub table_capacities: Vec<u32>,
    pub table_unnamed: Vec<UnnamedItem>,
    pub table_empty_index: i64,
    pub table_sentinel: bool,
}

/// `readClassicPrimaryWorldProfile` in
/// `compat/q2/classic/world-profile.ts`.
pub fn read_classic_primary_world_profile(reader: &SaveReader<'_>) -> Result<ClassicWorldProfile> {
    let fields = reader.field("fields")?;
    let client = reader.field("client")?;
    let entries = reader.field("entries")?;
    let globals = reader.field("globals")?;
    let items = reader.field("items")?;
    let item_fields = reader.field("itemFields")?;
    let armor_info = reader.field("armorInfo")?;
    let flags = reader.field("flags")?;
    let teams = reader.field("teams")?;
    let armor = reader.field("armor")?;
    let table = reader.field("inventoryTable")?;
    let calls = reader.field("calls")?;
    let profile = ClassicWorldProfile {
        calls: vec![
            (
                "pain".to_owned(),
                read_native_combat_call(&calls.field("pain")?, NativeCombatOperation::Pain, 4)?,
            ),
            (
                "death".to_owned(),
                read_native_combat_call(&calls.field("death")?, NativeCombatOperation::Death, 4)?,
            ),
            (
                "damage".to_owned(),
                read_native_combat_call(&calls.field("damage")?, NativeCombatOperation::Damage, 4)?,
            ),
            (
                "regularArmor".to_owned(),
                read_native_combat_call(
                    &calls.field("regularArmor")?,
                    NativeCombatOperation::RegularArmor,
                    4,
                )?,
            ),
            (
                "powerArmor".to_owned(),
                read_native_combat_call(
                    &calls.field("powerArmor")?,
                    NativeCombatOperation::PowerArmor,
                    4,
                )?,
            ),
        ],
        game: reader.field("game")?.choice(&["base", "xatrix", "rogue", "ctf"])?,
        entity_bytes: reader.field("entityBytes")?.integer(1)?,
        fields_health: native_offset(&fields.field("health")?)?,
        fields_damageable: native_offset(&fields.field("damageable")?)?,
        fields_flags: native_offset(&fields.field("flags")?)?,
        fields_mass: native_offset(&fields.field("mass")?)?,
        fields_velocity: native_offset(&fields.field("velocity")?)?,
        fields_pain: native_offset(&fields.field("pain")?)?,
        fields_die: native_offset(&fields.field("die")?)?,
        client_inventory: native_offset(&client.field("inventory")?)?,
        client_inventory_count: client.field("inventoryCount")?.integer(1)?,
        client_max_grenades: native_offset(&client.field("maxGrenades")?)?,
        client_invincible_frame: native_offset(&client.field("invincibleFrame")?)?,
        client_userinfo: native_offset(&client.field("userinfo")?)?,
        client_view_angles: native_offset(&client.field("viewAngles")?)?,
        client_userinfo_bytes: client.field("userinfoBytes")?.integer(1)?,
        entries_damage: native_offset(&entries.field("damage")?)?,
        entries_power_armor: native_offset(&entries.field("powerArmor")?)?,
        entries_regular_armor: native_offset(&entries.field("regularArmor")?)?,
        entries_spawn: native_offset(&entries.field("spawn")?)?,
        entries_free: native_offset(&entries.field("free")?)?,
        globals_level_frame: native_offset(&globals.field("levelFrame")?)?,
        globals_item_list: native_offset(&globals.field("itemList")?)?,
        globals_item_bytes: globals.field("itemBytes")?.integer(1)?,
        items_jacket: native_offset(&items.field("jacket")?)?,
        items_combat: native_offset(&items.field("combat")?)?,
        items_body: native_offset(&items.field("body")?)?,
        items_screen: native_offset(&items.field("screen")?)?,
        items_shield: native_offset(&items.field("shield")?)?,
        items_cells: native_offset(&items.field("cells")?)?,
        items_grenades: native_offset(&items.field("grenades")?)?,
        item_fields_class_name: native_offset(&item_fields.field("className")?)?,
        item_fields_armor_info: native_offset(&item_fields.field("armorInfo")?)?,
        armor_info_normal: native_offset(&armor_info.field("normalProtection")?)?,
        armor_info_energy: native_offset(&armor_info.field("energyProtection")?)?,
        flags_invulnerable: native_offset(&flags.field("invulnerable")?)?,
        flags_notarget: native_offset(&flags.field("notarget")?)?,
        flags_no_knockback: native_offset(&flags.field("noKnockback")?)?,
        flags_power_armor: native_offset(&flags.field("powerArmor")?)?,
        teams_model: native_offset(&teams.field("model")?)?,
        teams_skin: native_offset(&teams.field("skin")?)?,
        armor_regular: armor.field("regular")?.list(|entry| native_offset(&entry))?,
        armor_empty: native_offset(&armor.field("empty")?)?,
        table_count: table.field("count")?.integer(1)?,
        table_class_name: native_offset(&table.field("className")?)?,
        table_label: native_offset(&table.field("label")?)?,
        table_flags: native_offset(&table.field("flags")?)?,
        table_ammo_flag: table.field("ammoFlag")?.integer(1)?,
        table_tag: native_offset(&table.field("tag")?)?,
        table_capacities: table.field("capacities")?.list(|entry| native_offset(&entry))?,
        table_unnamed: table.field("unnamed")?.list(|value| {
            Ok(UnnamedItem {
                index: native_offset(&value.field("index")?)?,
                label: value.field("label")?.string()?,
                item: namespaced(&value.field("item")?)?,
            })
        })?,
        table_empty_index: table.field("emptyIndex")?.integer(0)?,
        table_sentinel: table.field("sentinel")?.boolean()?,
    };
    validate_classic_world_profile(&profile, &table)?;
    Ok(profile)
}

/// The table validation half of `readClassicPrimaryWorldProfile`
/// (the `validateClassicCombatProfile` calls themselves are in
/// `native_combat_call` above).
pub fn validate_classic_world_profile(
    profile: &ClassicWorldProfile,
    table: &SaveReader<'_>,
) -> Result<()> {
    if profile.table_count > profile.client_inventory_count
        || profile.table_empty_index >= profile.table_count
    {
        return table.fail("item table exceeds original inventory storage");
    }
    for index in [
        Some(profile.items_jacket),
        Some(profile.items_combat),
        Some(profile.items_body),
        Some(profile.items_screen),
        Some(profile.items_shield),
        Some(profile.items_cells),
        Some(profile.items_grenades),
    ]
    .into_iter()
    .flatten()
    .chain(profile.armor_regular.iter().copied())
    {
        if index as i64 >= profile.table_count {
            return table.fail("combat item is outside the original source table");
        }
    }
    for field in [
        profile.table_class_name,
        profile.table_label,
        profile.table_flags,
        profile.table_tag,
    ] {
        if field as i64 + 4 > profile.globals_item_bytes {
            return table.fail("item field exceeds declared stride");
        }
    }
    let mut indices = std::collections::HashSet::new();
    let mut names = std::collections::HashSet::new();
    for entry in &profile.table_unnamed {
        if entry.index as i64 >= profile.table_count
            || !indices.insert(entry.index)
            || !names.insert(entry.item.clone())
        {
            return table.fail("unnamed item identities must be unique source slots");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn profile(value: serde_json::Value) -> ClassicWorldProfile {
        read_classic_primary_world_profile(&SaveReader::new(&value)).unwrap()
    }

    fn base() -> serde_json::Value {
        let call = |args: Vec<&str>| {
            json!({
                "convention": "cdecl",
                "arguments": args.into_iter().map(|field| json!({"kind": "field", "field": field})).collect::<Vec<_>>(),
            })
        };
        json!({
            "calls": {
                "pain": call(vec!["target", "attacker", "kick", "amount"]),
                "death": call(vec!["target", "inflictor", "attacker"]),
                "damage": call(vec!["target", "inflictor", "attacker", "direction", "point", "normal", "amount", "knockback", "flags", "cause"]),
                "regularArmor": call(vec!["target", "point", "normal", "amount", "sparks", "flags"]),
                "powerArmor": call(vec!["target", "point", "normal", "amount", "flags"]),
            },
            "game": "base", "entityBytes": 1000,
            "fields": {"health": 0, "damageable": 4, "flags": 8, "mass": 12, "velocity": 16, "pain": 20, "die": 24},
            "client": {"inventory": 0, "inventoryCount": 48, "maxGrenades": 4, "invincibleFrame": 8, "userinfo": 12, "viewAngles": 16, "userinfoBytes": 32},
            "entries": {"damage": 0, "powerArmor": 4, "regularArmor": 8, "spawn": 12, "free": 16},
            "globals": {"levelFrame": 0, "itemList": 4, "itemBytes": 76},
            "items": {"jacket": 0, "combat": 1, "body": 2, "screen": 3, "shield": 4, "cells": 5, "grenades": 6},
            "itemFields": {"className": 0, "armorInfo": 4},
            "armorInfo": {"normalProtection": 0, "energyProtection": 4},
            "flags": {"invulnerable": 0, "notarget": 4, "noKnockback": 8, "powerArmor": 12},
            "teams": {"model": 0, "skin": 4},
            "armor": {"regular": [7], "empty": 0},
            "inventoryTable": {"count": 48, "className": 0, "label": 40, "flags": 56, "ammoFlag": 2, "tag": 68, "capacities": [0x6e4], "unnamed": [{"index": 0, "label": "", "item": "q2:none"}], "emptyIndex": 0, "sentinel": true},
        })
    }

    #[test]
    fn reads_world_profile() {
        let world = profile(base());
        assert_eq!(world.entity_bytes, 1000);
        assert_eq!(world.table_capacities, vec![0x6e4]);
        assert_eq!(world.table_unnamed.len(), 1);
    }

    #[test]
    fn table_bounds() {
        let mut value = base();
        value["inventoryTable"]["count"] = json!(64);
        assert!(read_classic_primary_world_profile(&SaveReader::new(&value)).is_err());
    }
}
