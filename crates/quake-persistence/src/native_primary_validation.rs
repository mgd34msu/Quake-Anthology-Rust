// SPDX-License-Identifier: GPL-2.0-or-later
//! Native-primary admission validation.
//! Port of `src/compat/q2/native-primary-validation.ts`
//! (`validateNativePrimary`): every declared source record field
//! and executable address is checked against the PE image before
//! `Init` runs. `PeFile` is modelled as a narrow section view.

use crate::native_combat_call::NativeCombatCall;
use crate::native_primary_profiles::{
    NativePrimaryCommands, NativePrimaryDrop, NativePrimaryInventory, NativePrimaryPickups,
    NativePrimaryPlayer, NativePrimaryWeapons,
};
use crate::native_primary_reader::NativeField;
use crate::native_primary_world::ClassicWorldProfile;
use crate::rerelease_world::RereleaseWorldProfile;
use crate::save_value::SaveFormatError;

type Result<T> = std::result::Result<T, SaveFormatError>;

/// One PE image section (`PeFile` section view).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeSection {
    pub rva: u64,
    pub mapped_size: u64,
    pub permissions: String,
}

/// PE image view needed by `validateNativePrimary`.
#[derive(Clone, Debug, PartialEq)]
pub struct PeImage {
    pub image_size: u64,
    pub pointer_bytes: u64,
    pub sections: Vec<PeSection>,
}

/// `widths` table in `compat/q2/native-primary-validation.ts`.
pub fn scalar_width(storage: &str) -> i64 {
    match storage {
        "int8" | "uint8" => 1,
        "int16" | "uint16" => 2,
        "int32" | "uint32" | "float32" => 4,
        _ => 8,
    }
}

fn fail<T>(path: &str, message: &str) -> Result<T> {
    Err(SaveFormatError {
        path: path.to_owned(),
        message: message.to_owned(),
    })
}

fn bound(offset: i64, bytes: i64, limit: i64) -> Result<()> {
    if offset < 0 || bytes < 1 || offset + bytes > limit {
        return fail(
            "native-primary",
            "Native primary field exceeds its declared source record",
        );
    }
    Ok(())
}

fn image(pe: &PeImage, offset: i64, bytes: i64, execute: bool) -> Result<()> {
    bound(offset, bytes, pe.image_size as i64)?;
    let offset = offset as u64;
    let bytes = bytes as u64;
    if !pe.sections.iter().any(|section| {
        offset >= section.rva
            && offset + bytes <= section.rva + section.mapped_size
            && if execute {
                section.permissions.contains("execute")
            } else {
                section.permissions != "none"
            }
    }) {
        return fail(
            "native-primary",
            "Native primary address has no matching image section",
        );
    }
    Ok(())
}

/// The validated profile inputs (digit-only validation over the
/// already-read profiles; world layouts stay opaque here).
pub trait PrimaryWorld {
    fn entity_bytes(&self) -> i64;
    fn combat_calls(&self) -> Vec<NativeCombatCall>;
}

impl PrimaryWorld for ClassicWorldProfile {
    fn entity_bytes(&self) -> i64 {
        self.entity_bytes
    }
    fn combat_calls(&self) -> Vec<NativeCombatCall> {
        self.calls.iter().map(|(_, call)| call.clone()).collect()
    }
}

impl PrimaryWorld for RereleaseWorldProfile {
    fn entity_bytes(&self) -> i64 {
        self.edict.byte_length
    }
    fn combat_calls(&self) -> Vec<NativeCombatCall> {
        self.calls.iter().map(|(_, call)| call.clone()).collect()
    }
}

/// One native-primary profile set.
#[derive(Clone, Debug, PartialEq)]
pub struct NativePrimaryProfile {
    pub weapons: NativePrimaryWeapons,
    pub player: NativePrimaryPlayer,
    pub commands: NativePrimaryCommands,
    pub inventory: NativePrimaryInventory,
    pub drop: NativePrimaryDrop,
    pub pickups: NativePrimaryPickups,
    pub edition: String,
}

/// `validateNativePrimary` in
/// `compat/q2/native-primary-validation.ts`.
pub fn validate_native_primary(
    profile: &NativePrimaryProfile,
    pe: &PeImage,
    entity_bytes: i64,
) -> Result<()> {
    let weapons = &profile.weapons;
    let player = &profile.player;
    let commands = &profile.commands;
    let inventory = &profile.inventory;
    let drop = &profile.drop;
    let pickups = &profile.pickups;
    let client_bytes = weapons.client_byte_length;
    let width = |field: &NativeField| scalar_width(&field.encoding);
    let record = |name: &str, offset: i64, bytes: i64| -> Result<()> {
        match name {
            "image" => image(pe, offset, bytes, false),
            "entity" => bound(offset, bytes, entity_bytes),
            "client" => bound(offset, bytes, client_bytes),
            _ => fail(
                "native-primary",
                "Native primary field has no declared source record",
            ),
        }
    };
    let field = |value: &NativeField| -> Result<()> {
        record(&value.record, value.offset as i64, width(value))
    };
    // Entry + region sweeps mirror the source loops.
    let mut entries: Vec<i64> = vec![
        weapons.spawn_entry as i64,
        weapons.attack_entry as i64,
        player.spawn as i64,
        commands.give_entry as i64,
        commands.give_weapons as i64,
        commands.give_ammo as i64,
        commands.drop_entry as i64,
        inventory.next_region.0 as i64,
        inventory.next_scan as i64,
        inventory.previous_region.0 as i64,
        inventory.previous_scan as i64,
        inventory.validate_entry as i64,
        inventory.use_region.0 as i64,
        inventory.use_call as i64,
        inventory.named_use_region.0 as i64,
        inventory.named_use_call as i64,
        inventory.named_use_lookup_call as i64,
        inventory.named_use_lookup_return as i64,
        drop.named as i64,
        drop.inventory_entry as i64,
        drop.inventory_admitted as i64,
        drop.find as i64,
        drop.lookup_return as i64,
        drop.allocate as i64,
        drop.free as i64,
        pickups.touch as i64,
        pickups.grant_return as i64,
        pickups.targets_return as i64,
        pickups.ammo_entry as i64,
        weapons.dispatcher_rva as i64,
        weapons.attack_entry as i64,
    ];
    let mut regions: Vec<(i64, i64)> = Vec::new();
    for decision in &weapons.decisions {
        regions.push((decision.entry as i64, decision.join as i64));
    }
    for skip in &weapons.attack_skip {
        regions.push((skip.0 as i64, skip.1 as i64));
    }
    regions.push((weapons.delay_region.0 as i64, weapons.delay_region.1 as i64));
    regions.push((
        commands.give_unknown.0 as i64,
        commands.give_unknown.1 as i64,
    ));
    regions.push((
        commands.drop_eligibility.0 as i64,
        commands.drop_eligibility.1 as i64,
    ));
    if let Some(scan) = &inventory.validate_scan {
        regions.push((scan.0 as i64, scan.1 as i64));
    }
    if let Some(consumer) = &drop.consumer {
        regions.push((consumer.0 as i64, consumer.1 as i64));
    }
    for grant in &pickups.grants {
        entries.push(grant.entry as i64);
        regions.push((grant.recipient.0 as i64, grant.recipient.1 as i64));
        for consumer in &grant.consumers {
            entries.push(consumer.entry as i64);
        }
        if let Some(entry) = grant.supply_entry {
            entries.push(entry as i64);
        }
        if let Some(ammo_return) = grant.supply_ammo_return {
            entries.push(ammo_return as i64);
        }
        if let Some(settle) = grant.supply_settle {
            entries.push(settle as i64);
        }
        if let Some(autoswitch) = grant.supply_autoswitch {
            regions.push((autoswitch.0 as i64, autoswitch.1 as i64));
        }
    }
    if let Some(stop) = pickups.ammo_stop {
        entries.push(stop as i64);
    }
    for (entry, join) in &regions {
        entries.push(*entry);
        entries.push(*join);
        if entry == join {
            return fail("native-primary", "Native source region is empty");
        }
    }
    for entry in &entries {
        image(pe, *entry, 1, true)?;
    }
    for value in [
        &weapons.entity_water_level,
        &weapons.entity_view_height,
        &weapons.entity_max_health,
        &weapons.client_buttons,
        &weapons.client_latched_buttons,
        &weapons.delay_flag,
        &weapons.animation_frame,
        &weapons.animation_end,
        &weapons.animation_priority,
        &weapons.animation_duck,
        &weapons.animation_run,
    ] {
        field(value)?;
    }
    for decision in &weapons.decisions {
        for (item_field, clear_mask) in &decision.fields {
            field(item_field)?;
            if !(1..=0xffff_ffff).contains(clear_mask) {
                return fail("native-primary", "Native input mask is outside uint32");
            }
        }
    }
    if weapons.entity_max_health.record != "entity" || weapons.entity_max_health.encoding != "int32"
    {
        return fail(
            "native-primary",
            "Native source max health requires its declared int32 entity field",
        );
    }
    bound(weapons.client_view_angles as i64, 12, client_bytes)?;
    bound(player.command_angles as i64, 12, client_bytes)?;
    if let Some(forward) = player.forward {
        bound(forward as i64, 12, client_bytes)?;
    }
    bound(player.velocity as i64, 12, entity_bytes)?;
    let expected_client = if profile.edition == "classic" {
        84
    } else {
        120
    };
    if inventory.client as i64 != expected_client {
        return fail(
            "native-primary",
            "Native client pointer differs from the selected public game API",
        );
    }
    bound(
        inventory.inventory as i64,
        inventory.count * 4,
        client_bytes,
    )?;
    bound(inventory.cursor as i64, 4, client_bytes)?;
    for (offset, bytes) in &inventory.selection_writes {
        bound(*offset as i64, *bytes, client_bytes)?;
    }
    for offset in [
        commands.client_weapon as i64,
        drop.client_weapon as i64,
        drop.client_pending as i64,
    ] {
        bound(offset, pe.pointer_bytes as i64, client_bytes)?;
    }
    if let Some(ammo_index) = commands.client_ammo_index {
        bound(ammo_index as i64, 4, client_bytes)?;
    }
    for offset in &pickups.ammo_capacities {
        bound(*offset as i64, pickups.ammo_capacity_bytes, client_bytes)?;
    }
    image(
        pe,
        commands.give_argc as i64,
        pe.pointer_bytes as i64,
        false,
    )?;
    image(
        pe,
        commands.give_argv as i64,
        pe.pointer_bytes as i64,
        false,
    )?;
    for offset in [
        commands.items_classname as i64,
        commands.items_icon as i64,
        pickups.items_pickup as i64,
    ] {
        bound(offset, pe.pointer_bytes as i64, commands.items_stride)?;
    }
    for offset in [
        commands.items_flags as i64,
        pickups.supply_flags as i64,
        pickups.ammo_tag as i64,
    ] {
        bound(offset, 4, commands.items_stride)?;
    }
    let ammo_width = pe.pointer_bytes as i64;
    bound(
        commands.ammo_offset as i64,
        ammo_width,
        commands.items_stride,
    )?;
    image(
        pe,
        commands.items_table as i64,
        commands.items_count * commands.items_stride,
        false,
    )?;
    image(
        pe,
        weapons.time_address as i64,
        scalar_width(&weapons.time_encoding),
        false,
    )?;
    image(
        pe,
        pickups.time_address as i64,
        if pickups.time_storage == "float32-seconds" {
            4
        } else {
            8
        },
        false,
    )?;
    for offset in [
        pickups.entity_count as i64,
        pickups.entity_spawnflags as i64,
    ] {
        bound(offset, 4, entity_bytes)?;
    }
    bound(
        pickups.entity_item as i64,
        pe.pointer_bytes as i64,
        entity_bytes,
    )?;
    bound(
        pickups.entity_inuse as i64,
        pickups.entity_inuse_bytes,
        entity_bytes,
    )?;
    if let Some(generation) = pickups.entity_generation {
        bound(generation as i64, 4, entity_bytes)?;
    }
    if commands.items_weapon_flag != pickups.supply_weapon_flag
        || commands.items_classname != pickups.items_classname
        || commands.items_flags != pickups.supply_flags
        || inventory.cursor != drop.client_cursor
        || commands.client_weapon != drop.client_weapon
    {
        return fail(
            "native-primary",
            "Native primary interfaces disagree about original source fields",
        );
    }
    Ok(())
}
