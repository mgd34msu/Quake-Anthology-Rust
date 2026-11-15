// SPDX-License-Identifier: GPL-2.0-or-later
//! Native-primary compatibility profile readers.
//! Port of `src/compat/q2/native-primary-profiles.ts`, built on
//! `native_primary_reader` + `SaveReader`. Digest/abi are carried by
//! the caller's profile container in TS and are represented here by
//! the `abi` argument where the source threads them through.

use crate::mod_match::read_source_primary_match;
use crate::native_primary_reader::{
    native_abi, native_field, native_offset, native_register, native_region, native_scalar,
    native_signature, native_test, GuestSignature, NativeAbi, NativeField, NativeTest,
};
use crate::save_value::{namespaced, SaveFormatError, SaveReader};

type Result<T> = std::result::Result<T, SaveFormatError>;

fn region2(reader: &SaveReader<'_>) -> Result<(u32, u32)> {
    native_region(reader)
}

/// One decisions entry (`readNativePrimaryWeapons`).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponDecision {
    pub entry: u32,
    pub join: u32,
    pub fields: Vec<(NativeField, i64)>,
}

/// Equipment source context.
#[derive(Clone, Debug, PartialEq)]
pub struct EquipmentContext {
    pub provider: String,
    pub item: Option<String>,
}

/// `readNativePrimaryWeapons` in `compat/q2/native-primary-profiles.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativePrimaryWeapons {
    pub equipment_contexts: Vec<EquipmentContext>,
    pub dispatcher_rva: u32,
    pub dispatcher_record: String,
    pub dispatcher_argument: i64,
    pub dispatcher_arguments: i64,
    pub decisions: Vec<WeaponDecision>,
    pub spawn_entry: u32,
    pub accepted: Vec<NativeTest>,
    pub active: Vec<NativeTest>,
    pub committed_input: Vec<Vec<NativeTest>>,
    pub continuations: Vec<Vec<NativeTest>>,
    pub time_address: u32,
    pub time_encoding: String,
    pub milliseconds: f64,
    pub entity_client: u32,
    pub entity_water_level: NativeField,
    pub entity_view_height: NativeField,
    pub entity_max_health: NativeField,
    pub client_byte_length: i64,
    pub client_view_angles: u32,
    pub client_buttons: NativeField,
    pub client_latched_buttons: NativeField,
    pub attack_entry: u32,
    pub attack_skip: Vec<(u32, u32)>,
    pub animation_frame: NativeField,
    pub animation_end: NativeField,
    pub animation_priority: NativeField,
    pub animation_duck: NativeField,
    pub animation_run: NativeField,
    pub delay_flag: NativeField,
    pub delay_region: (u32, u32),
    pub delay_kind: String,
    pub delay_factors: Vec<f64>,
    pub base_line_milliseconds: Option<f64>,
    pub damage_kind: String,
    pub damage_entry: Option<u32>,
    pub damage_result: Option<String>,
    pub damage_address: Option<u32>,
    pub damage_encoding: Option<String>,
    pub damage_factors: Vec<f64>,
    pub damage_region: Option<(u32, u32)>,
}

/// `readNativePrimaryWeapons` in `compat/q2/native-primary-profiles.ts`.
pub fn read_native_primary_weapons(reader: &SaveReader<'_>) -> Result<NativePrimaryWeapons> {
    let dispatcher = reader.field("dispatcher")?;
    let spawn = reader.field("spawn")?;
    let time = reader.field("time")?;
    let entity = reader.field("entity")?;
    let client = reader.field("client")?;
    let animation = reader.field("animation")?;
    let attack = reader.field("attackAnimation")?;
    let delay = reader.field("delay")?;
    let evaluate = delay.field("evaluate")?;
    let damage = reader.field("damage")?;
    dispatcher.field("entry")?.field("kind")?.literal_string("rva")?;
    let argument = dispatcher.field("argument")?.integer(0)?;
    let arguments = dispatcher.field("arguments")?.integer(1)?;
    if argument >= arguments {
        return dispatcher.fail("dispatcher actor argument is outside its call");
    }
    let milliseconds = time.field("milliseconds")?.finite()?;
    if milliseconds <= 0.0 {
        return time.fail("clock scale must be positive");
    }
    let equipment_contexts = reader.field("equipmentContexts")?.list(|value| {
        Ok(EquipmentContext {
            provider: namespaced(&value.field("provider")?)?,
            item: value.field("item")?.nullable(|entry| namespaced(&entry))?,
        })
    })?;
    let mut providers = std::collections::HashSet::new();
    for context in &equipment_contexts {
        if !providers.insert(context.provider.clone()) {
            return reader.field("equipmentContexts")?.fail("duplicate equipment source context");
        }
    }
    let delay_kind = evaluate.field("kind")?.choice(&["source-flag", "source-animation"])?;
    let (delay_factors, base_line_milliseconds) = if delay_kind == "source-flag" {
        (
            evaluate.field("factors")?.list(|value| value.finite())?,
            None,
        )
    } else {
        (Vec::new(), Some(evaluate.field("baselineMilliseconds")?.finite()?))
    };
    let damage_kind = damage.field("kind")?.choice(&["source-result", "source-flag"])?;
    let (damage_entry, damage_result, damage_address, damage_encoding, damage_factors, damage_region) =
        if damage_kind == "source-result" {
            (
                Some(native_offset(&damage.field("entry")?)?),
                Some(damage.field("result")?.choice(&["uint8", "int32"])?),
                None,
                None,
                Vec::new(),
                None,
            )
        } else {
            (
                None,
                None,
                Some(native_offset(&damage.field("address")?)?),
                Some(native_scalar(&damage.field("encoding")?)?),
                damage.field("factors")?.list(|value| value.finite())?,
                Some(region2(&damage.field("region")?)?),
            )
        };
    Ok(NativePrimaryWeapons {
        equipment_contexts,
        dispatcher_rva: native_offset(&dispatcher.field("entry")?.field("rva")?)?,
        dispatcher_record: dispatcher.field("record")?.literal_string("entity")?,
        dispatcher_argument: argument,
        dispatcher_arguments: arguments,
        decisions: reader.field("decisions")?.list(|value| {
            let (entry, join) = region2(&value)?;
            Ok(WeaponDecision {
                entry,
                join,
                fields: value.field("fields")?.list(|entry| {
                    Ok((
                        native_field(&entry.field("field")?)?,
                        entry.field("clearMask")?.integer(1)?,
                    ))
                })?,
            })
        })?,
        spawn_entry: native_offset(&spawn.field("entry")?)?,
        accepted: spawn.field("accepted")?.list(|entry| native_test(&entry))?,
        active: reader.field("active")?.list(|entry| native_test(&entry))?,
        committed_input: reader
            .field("committedInput")?
            .list(|value| value.list(|entry| native_test(&entry)))?,
        continuations: reader
            .field("continuations")?
            .list(|value| value.list(|entry| native_test(&entry)))?,
        time_address: native_offset(&time.field("address")?)?,
        time_encoding: native_scalar(&time.field("encoding")?)?,
        milliseconds,
        entity_client: native_offset(&entity.field("client")?)?,
        entity_water_level: native_field(&entity.field("waterLevel")?)?,
        entity_view_height: native_field(&entity.field("viewHeight")?)?,
        entity_max_health: native_field(&entity.field("maxHealth")?)?,
        client_byte_length: client.field("byteLength")?.integer(1)?,
        client_view_angles: native_offset(&client.field("viewAngles")?)?,
        client_buttons: native_field(&client.field("buttons")?)?,
        client_latched_buttons: native_field(&client.field("latchedButtons")?)?,
        attack_entry: native_offset(&attack.field("entry")?)?,
        attack_skip: attack.field("skip")?.list(|entry| region2(&entry))?,
        animation_frame: native_field(&animation.field("frame")?)?,
        animation_end: native_field(&animation.field("end")?)?,
        animation_priority: native_field(&animation.field("priority")?)?,
        animation_duck: native_field(&animation.field("duck")?)?,
        animation_run: native_field(&animation.field("run")?)?,
        delay_flag: native_field(&delay.field("flag")?)?,
        delay_region: region2(&delay.field("region")?)?,
        delay_kind,
        delay_factors,
        base_line_milliseconds,
        damage_kind,
        damage_entry,
        damage_result,
        damage_address,
        damage_encoding,
        damage_factors,
        damage_region,
    })
}

/// `readNativePrimaryPlayer` in `compat/q2/native-primary-profiles.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativePrimaryPlayer {
    pub spawn: u32,
    pub objectives_kind: String,
    pub objectives_entry: Option<u32>,
    pub command_angles: u32,
    pub velocity: u32,
    pub forward: Option<u32>,
    pub has_match: bool,
}

/// `readNativePrimaryPlayer` in `compat/q2/native-primary-profiles.ts`.
pub fn read_native_primary_player(reader: &SaveReader<'_>) -> Result<NativePrimaryPlayer> {
    let objectives = reader.field("objectives")?;
    if reader.field("match")?.raw().is_some() {
        read_source_primary_match(&reader.field("match")?, 0xffff_ffff)?;
    }
    let objectives_kind = objectives.field("kind")?.choice(&["none", "entry"])?;
    let objectives_entry = if objectives_kind == "none" {
        None
    } else {
        Some(native_offset(&objectives.field("entry")?)?)
    };
    Ok(NativePrimaryPlayer {
        spawn: native_offset(&reader.field("spawn")?)?,
        objectives_kind,
        objectives_entry,
        has_match: reader.field("match")?.raw().is_some(),
        command_angles: native_offset(&reader.field("commandAngles")?)?,
        velocity: native_offset(&reader.field("velocity")?)?,
        forward: reader.field("forward")?.nullable(|value| native_offset(&value))?,
    })
}

/// `readNativePrimaryCommands` in `compat/q2/native-primary-profiles.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativePrimaryCommands {
    pub give_entry: u32,
    pub give_weapons: u32,
    pub give_ammo: u32,
    pub give_unknown: (u32, u32),
    pub give_argc: u32,
    pub give_argv: u32,
    pub drop_entry: u32,
    pub drop_eligibility: (u32, u32),
    pub client_pointer: u32,
    pub client_weapon: u32,
    pub client_ammo_index: Option<u32>,
    pub client_inventory: u32,
    pub items_table: u32,
    pub items_stride: i64,
    pub items_count: i64,
    pub items_classname: u32,
    pub items_flags: u32,
    pub items_weapon_flag: i64,
    pub items_ammunition_flag: i64,
    pub items_icon: u32,
    pub ammo_kind: String,
    pub ammo_offset: u32,
    pub ammo_label: Option<u32>,
}

/// `readNativePrimaryCommands` in `compat/q2/native-primary-profiles.ts`.
pub fn read_native_primary_commands(reader: &SaveReader<'_>) -> Result<NativePrimaryCommands> {
    let give = reader.field("give")?;
    let drop = reader.field("drop")?;
    let client = reader.field("client")?;
    let items = reader.field("items")?;
    let ammo = items.field("ammo")?;
    let ammo_kind = ammo.field("kind")?.choice(&["name", "index"])?;
    Ok(NativePrimaryCommands {
        give_entry: native_offset(&give.field("entry")?)?,
        give_weapons: native_offset(&give.field("weapons")?)?,
        give_ammo: native_offset(&give.field("ammo")?)?,
        give_unknown: region2(&give.field("unknown")?)?,
        give_argc: native_offset(&give.field("argc")?)?,
        give_argv: native_offset(&give.field("argv")?)?,
        drop_entry: native_offset(&drop.field("entry")?)?,
        drop_eligibility: region2(&drop.field("eligibility")?)?,
        client_pointer: native_offset(&client.field("pointer")?)?,
        client_weapon: native_offset(&client.field("weapon")?)?,
        client_ammo_index: client.field("ammoIndex")?.nullable(|value| native_offset(&value))?,
        client_inventory: native_offset(&client.field("inventory")?)?,
        items_table: native_offset(&items.field("table")?)?,
        items_stride: items.field("stride")?.integer(1)?,
        items_count: items.field("count")?.integer(1)?,
        items_classname: native_offset(&items.field("classname")?)?,
        items_flags: native_offset(&items.field("flags")?)?,
        items_weapon_flag: items.field("weaponFlag")?.integer(1)?,
        items_ammunition_flag: items.field("ammunitionFlag")?.integer(1)?,
        items_icon: native_offset(&items.field("icon")?)?,
        ammo_label: if ammo_kind == "name" {
            Some(native_offset(&ammo.field("label")?)?)
        } else {
            None
        },
        ammo_offset: native_offset(&ammo.field("offset")?)?,
        ammo_kind,
    })
}

/// `readNativePrimaryInventory` in `compat/q2/native-primary-profiles.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativePrimaryInventory {
    pub client: u32,
    pub inventory: u32,
    pub count: i64,
    pub cursor: u32,
    pub empty_flag: i64,
    pub prototype_weapon: String,
    pub prototype_ammunition: String,
    pub prototype_usable: String,
    pub prototype_passive: String,
    pub prototype_droppable: String,
    pub prototype_undroppable: String,
    pub selection_writes: Vec<(u32, i64)>,
    pub next_region: (u32, u32),
    pub next_scan: u32,
    pub next_menu_argument: bool,
    pub previous_region: (u32, u32),
    pub previous_scan: u32,
    pub validate_entry: u32,
    pub validate_scan: Option<(u32, u32)>,
    pub use_region: (u32, u32),
    pub use_call: u32,
    pub named_use_region: (u32, u32),
    pub named_use_call: u32,
    pub named_use_lookup_call: u32,
    pub named_use_lookup_return: u32,
}

/// `readNativePrimaryInventory` in `compat/q2/native-primary-profiles.ts`.
pub fn read_native_primary_inventory(reader: &SaveReader<'_>) -> Result<NativePrimaryInventory> {
    let prototypes = reader.field("prototypes")?;
    let next = reader.field("next")?;
    let previous = reader.field("previous")?;
    let validate = reader.field("validate")?;
    let use_region = reader.field("use")?;
    let named_use = reader.field("namedUse")?;
    Ok(NativePrimaryInventory {
        client: native_offset(&reader.field("client")?)?,
        inventory: native_offset(&reader.field("inventory")?)?,
        count: reader.field("count")?.integer(1)?,
        cursor: native_offset(&reader.field("cursor")?)?,
        empty_flag: reader.field("empty")?.integer(i64::MIN)?,
        prototype_weapon: namespaced(&prototypes.field("weapon")?)?,
        prototype_ammunition: namespaced(&prototypes.field("ammunition")?)?,
        prototype_usable: namespaced(&prototypes.field("usable")?)?,
        prototype_passive: namespaced(&prototypes.field("passive")?)?,
        prototype_droppable: namespaced(&prototypes.field("droppable")?)?,
        prototype_undroppable: namespaced(&prototypes.field("undroppable")?)?,
        selection_writes: reader.field("selectionWrites")?.list(|value| {
            Ok((
                native_offset(&value.field("offset")?)?,
                value.field("bytes")?.integer(1)?,
            ))
        })?,
        next_region: region2(&next)?,
        next_scan: native_offset(&next.field("scan")?)?,
        next_menu_argument: next.field("menuArgument")?.boolean()?,
        previous_region: region2(&previous)?,
        previous_scan: native_offset(&previous.field("scan")?)?,
        validate_entry: native_offset(&validate.field("entry")?)?,
        validate_scan: validate.field("scan")?.nullable(|value| region2(&value))?,
        use_region: region2(&use_region)?,
        use_call: native_offset(&use_region.field("call")?)?,
        named_use_region: region2(&named_use)?,
        named_use_call: native_offset(&named_use.field("call")?)?,
        named_use_lookup_call: native_offset(&named_use.field("lookupCall")?)?,
        named_use_lookup_return: native_offset(&named_use.field("lookupReturn")?)?,
    })
}

/// `readNativePrimaryDrop` in `compat/q2/native-primary-profiles.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativePrimaryDrop {
    pub client_pointer: u32,
    pub client_inventory: u32,
    pub client_cursor: u32,
    pub client_weapon: u32,
    pub client_pending: u32,
    pub named: u32,
    pub inventory_entry: u32,
    pub inventory_admitted: u32,
    pub find: u32,
    pub lookup_return: u32,
    pub allocate: u32,
    pub free: u32,
    pub callbacks: Vec<(u32, u32)>,
    pub debits: Vec<(u32, u32)>,
    pub consumer: Option<(u32, u32)>,
}

/// `readNativePrimaryDrop` in `compat/q2/native-primary-profiles.ts`.
pub fn read_native_primary_drop(reader: &SaveReader<'_>) -> Result<NativePrimaryDrop> {
    let client = reader.field("client")?;
    let inventory = reader.field("inventory")?;
    Ok(NativePrimaryDrop {
        client_pointer: native_offset(&client.field("pointer")?)?,
        client_inventory: native_offset(&client.field("inventory")?)?,
        client_cursor: native_offset(&client.field("cursor")?)?,
        client_weapon: native_offset(&client.field("weapon")?)?,
        client_pending: native_offset(&client.field("pending")?)?,
        named: native_offset(&reader.field("named")?)?,
        inventory_entry: native_offset(&inventory.field("entry")?)?,
        inventory_admitted: native_offset(&inventory.field("admitted")?)?,
        find: native_offset(&reader.field("find")?)?,
        lookup_return: native_offset(&reader.field("lookupReturn")?)?,
        allocate: native_offset(&reader.field("allocate")?)?,
        free: native_offset(&reader.field("free")?)?,
        callbacks: reader.field("callbacks")?.list(|entry| region2(&entry))?,
        debits: reader.field("debits")?.list(|entry| region2(&entry))?,
        consumer: reader.field("consumer")?.nullable(|value| region2(&value))?,
    })
}

/// One pickup grant (`readNativePrimaryPickups`).
#[derive(Clone, Debug, PartialEq)]
pub struct NativePickupGrant {
    pub entry: u32,
    pub recipient: (u32, u32),
    pub resource: String,
    pub consumers: Vec<NativePickupConsumer>,
    pub supply_kind: Option<String>,
    pub supply_entry: Option<u32>,
    pub supply_amount: Option<String>,
    pub supply_ammo_return: Option<u32>,
    pub supply_settle: Option<u32>,
    pub supply_autoswitch: Option<(u32, u32)>,
}

/// One pickup consumer.
#[derive(Clone, Debug, PartialEq)]
pub struct NativePickupConsumer {
    pub entry: u32,
    pub signature: GuestSignature,
    pub protection: String,
}

/// `readNativePrimaryPickups` in `compat/q2/native-primary-profiles.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativePrimaryPickups {
    pub touch: u32,
    pub grant_return: u32,
    pub targets_return: u32,
    pub touch_signature: GuestSignature,
    pub grant_signature: GuestSignature,
    pub grants: Vec<NativePickupGrant>,
    pub items_table: u32,
    pub items_stride: i64,
    pub items_count: i64,
    pub items_classname: u32,
    pub items_pickup: u32,
    pub entity_item: u32,
    pub entity_count: u32,
    pub entity_spawnflags: u32,
    pub entity_inuse: u32,
    pub entity_inuse_bytes: i64,
    pub entity_generation: Option<u32>,
    pub time_address: u32,
    pub time_storage: String,
    pub supply_client: u32,
    pub supply_inventory: u32,
    pub supply_flags: u32,
    pub supply_weapon_flag: i64,
    pub ammo_entry: u32,
    pub ammo_signature: GuestSignature,
    pub ammo_stop: Option<u32>,
    pub ammo_tag: u32,
    pub ammo_capacities: Vec<u32>,
    pub ammo_capacity_bytes: i64,
}

/// `readNativePrimaryPickups` in `compat/q2/native-primary-profiles.ts`.
pub fn read_native_primary_pickups(
    reader: &SaveReader<'_>,
    abi: &NativeAbi,
) -> Result<NativePrimaryPickups> {
    let items = reader.field("items")?;
    let entity = reader.field("entity")?;
    let time = reader.field("time")?;
    let supply = reader.field("supply")?;
    let ammo = supply.field("ammo")?;
    let grants = reader.field("grants")?.list(|value| {
        let consumers = match value.field("consumers")?.raw() {
            None => Vec::new(),
            _ => value.field("consumers")?.list(|consumer| {
                Ok(NativePickupConsumer {
                    entry: native_offset(&consumer.field("entry")?)?,
                    signature: native_signature(&consumer.field("signature")?, abi)?,
                    protection: consumer.field("protection")?.choice(&["regular", "powered"])?,
                })
            })?,
        };
        let supply_reader = value.field("supply")?;
        let (supply_kind, supply_entry, supply_amount, supply_ammo_return, supply_settle, supply_autoswitch) =
            match supply_reader.raw() {
                None => (None, None, None, None, None, None),
                _ => {
                    if supply_reader.field("kind")?.choice(&["ammo", "weapon"])? == "ammo" {
                        (
                            Some("ammo".to_owned()),
                            Some(native_offset(&supply_reader.field("entry")?)?),
                            Some(native_register(
                                &supply_reader.field("amount")?,
                            )?),
                            None,
                            None,
                            None,
                        )
                    } else {
                        (
                            Some("weapon".to_owned()),
                            None,
                            None,
                            Some(native_offset(&supply_reader.field("ammoReturn")?)?),
                            Some(native_offset(&supply_reader.field("settle")?)?),
                            Some(region2(&supply_reader.field("autoswitch")?)?),
                        )
                    }
                }
            };
        Ok(NativePickupGrant {
            entry: native_offset(&value.field("entry")?)?,
            recipient: region2(&value.field("recipient")?)?,
            resource: value.field("resource")?.choice(&["regular", "inventory"])?,
            consumers,
            supply_kind,
            supply_entry,
            supply_amount,
            supply_ammo_return,
            supply_settle,
            supply_autoswitch,
        })
    })?;
    Ok(NativePrimaryPickups {
        touch: native_offset(&reader.field("touch")?)?,
        grant_return: native_offset(&reader.field("grantReturn")?)?,
        targets_return: native_offset(&reader.field("targetsReturn")?)?,
        touch_signature: native_signature(&reader.field("touchSignature")?, abi)?,
        grant_signature: native_signature(&reader.field("grantSignature")?, abi)?,
        grants,
        items_table: native_offset(&items.field("table")?)?,
        items_stride: items.field("stride")?.integer(1)?,
        items_count: items.field("count")?.integer(1)?,
        items_classname: native_offset(&items.field("classname")?)?,
        items_pickup: native_offset(&items.field("pickup")?)?,
        entity_item: native_offset(&entity.field("item")?)?,
        entity_count: native_offset(&entity.field("count")?)?,
        entity_spawnflags: native_offset(&entity.field("spawnflags")?)?,
        entity_inuse: native_offset(&entity.field("inuse")?)?,
        entity_inuse_bytes: entity.field("inuseBytes")?.choice_i64(&[1, 4])?,
        entity_generation: entity.field("generation")?.nullable(|value| native_offset(&value))?,
        time_address: native_offset(&time.field("address")?)?,
        time_storage: time
            .field("storage")?
            .choice(&["float32-seconds", "int64-milliseconds"])?,
        supply_client: native_offset(&supply.field("client")?)?,
        supply_inventory: native_offset(&supply.field("inventory")?)?,
        supply_flags: native_offset(&supply.field("flags")?)?,
        supply_weapon_flag: supply.field("weaponFlag")?.integer(1)?,
        ammo_entry: native_offset(&ammo.field("entry")?)?,
        ammo_signature: native_signature(&ammo.field("signature")?, abi)?,
        ammo_stop: ammo.field("stop")?.nullable(|value| native_offset(&value))?,
        ammo_tag: native_offset(&ammo.field("tag")?)?,
        ammo_capacities: ammo.field("capacities")?.list(|entry| native_offset(&entry))?,
        ammo_capacity_bytes: ammo.field("capacityBytes")?.choice_i64(&[2, 4])?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn drop_profile() {
        let value = json!({
            "client": {"pointer": 1, "inventory": 2, "cursor": 3, "weapon": 4, "pending": 5},
            "named": 6,
            "inventory": {"entry": 7, "admitted": 8},
            "find": 9, "lookupReturn": 10, "allocate": 11, "free": 12,
            "callbacks": [{"entry": 1, "join": 2}], "debits": [], "consumer": null,
        });
        let drop = read_native_primary_drop(&SaveReader::new(&value)).unwrap();
        assert_eq!(drop.named, 6);
        assert_eq!(drop.callbacks, vec![(1, 2)]);
        assert_eq!(drop.consumer, None);
    }

    #[test]
    fn player_profile() {
        let value = json!({
            "spawn": 10,
            "objectives": {"kind": "entry", "entry": 20},
            "commandAngles": 30, "velocity": 40, "forward": null,
        });
        let player = read_native_primary_player(&SaveReader::new(&value)).unwrap();
        assert_eq!(player.spawn, 10);
        assert_eq!(player.objectives_entry, Some(20));
        assert_eq!(player.forward, None);
    }
}
