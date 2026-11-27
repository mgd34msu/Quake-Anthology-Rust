// SPDX-License-Identifier: GPL-2.0-or-later
//! Native-primary compatibility selection.
//! Port of `parseNativeCompatibility` in
//! `compat/q2/compatibility.ts`: pick the declared module matching
//! the selected artifact/digest/API, then cross-check that the
//! primary services agree on the source client and item storage.
//! The rerelease world-profile reader is out of scope and is
//! represented by an opaque field.

use crate::native_primary_profiles::{
    read_native_primary_commands, read_native_primary_drop, read_native_primary_inventory,
    read_native_primary_pickups, read_native_primary_player, read_native_primary_weapons,
    NativePrimaryCommands, NativePrimaryDrop, NativePrimaryInventory, NativePrimaryPickups,
    NativePrimaryPlayer, NativePrimaryWeapons,
};
use crate::save_profiles::read_digest;
use crate::save_value::{SaveFormatError, SaveReader};
use serde_json::Value;

type Result<T> = std::result::Result<T, SaveFormatError>;

/// `normalizeResourcePath` in `content/mounts/paths.ts`.
pub fn normalize_resource_path(path: &str) -> Result<String> {
    let normalized = path.replace('\\', "/");
    let invalid = normalized.is_empty()
        || normalized.contains('\0')
        || normalized
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    let drive = normalized
        .get(..2)
        .map(|prefix| {
            prefix.ends_with(':')
                && prefix
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic())
        })
        .unwrap_or(false);
    if invalid || drive {
        return Err(SaveFormatError {
            path: "resource".to_owned(),
            message: format!("Invalid relative resource path: {path}"),
        });
    }
    Ok(normalized)
}

/// A selected native primary declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct NativePrimarySelection {
    pub artifact_path: String,
    pub digest: String,
    pub api_version: i64,
    pub weapons: NativePrimaryWeapons,
    pub player: NativePrimaryPlayer,
    pub commands: NativePrimaryCommands,
    pub inventory: NativePrimaryInventory,
    pub drop: NativePrimaryDrop,
    pub pickups: NativePrimaryPickups,
}

/// `parseNativeCompatibility` in `compat/q2/compatibility.ts`.
pub fn parse_native_compatibility(
    value: &Value,
    artifact_path: &str,
    digest: &str,
    api_version: i64,
) -> Result<Option<NativePrimarySelection>> {
    let root = SaveReader::new(value);
    root.field("version")?.literal_i64(1)?;
    let mut selected: Option<NativePrimarySelection> = None;
    let mut seen = std::collections::HashSet::new();
    for entry in root.field("modules")?.list(Ok)? {
        let path = normalize_resource_path(&entry.field("artifactPath")?.string()?)?;
        let key = path.to_lowercase();
        if !seen.insert(key.clone()) {
            return entry.fail("duplicate native module declaration");
        }
        let digest_value = entry
            .field("artifactDigest")?
            .raw()
            .cloned()
            .unwrap_or(Value::Null);
        let module_digest = read_digest(&digest_value)?;
        let api = entry.field("apiVersion")?.choice_i64(&[3, 2023])?;
        if key != artifact_path.to_lowercase() {
            continue;
        }
        if module_digest != digest || api != api_version {
            return entry
                .fail("native primary declaration differs from the selected artifact or API");
        }
        let primary = entry.field("primary")?;
        let weapons = read_native_primary_weapons(&primary.field("weapons")?)?;
        let player = read_native_primary_player(&primary.field("player")?)?;
        let commands = read_native_primary_commands(&primary.field("commands")?)?;
        let inventory = read_native_primary_inventory(&primary.field("inventory")?)?;
        let drop = read_native_primary_drop(&primary.field("drop")?)?;
        let pickups = read_native_primary_pickups(
            &primary.field("pickups")?,
            &crate::native_primary_reader::NativeAbi {
                kind: "pe".to_owned(),
                image: "pe64".to_owned(),
                call: "windows".to_owned(),
                pointer_bytes: 8,
            },
        )?;
        if weapons.entity_client != inventory.client
            || commands.client_pointer != inventory.client
            || drop.client_pointer != inventory.client
            || pickups.supply_client != inventory.client
            || commands.client_inventory != inventory.inventory
            || drop.client_inventory != inventory.inventory
            || pickups.supply_inventory != inventory.inventory
            || commands.items_table != pickups.items_table
            || commands.items_stride != pickups.items_stride
            || commands.items_count != pickups.items_count
            || commands.items_count > inventory.count
        {
            return reader_fail();
        }
        selected = Some(NativePrimarySelection {
            artifact_path: path,
            digest: module_digest,
            api_version: api,
            weapons,
            player,
            commands,
            inventory,
            drop,
            pickups,
        });
    }
    Ok(selected)
}

fn reader_fail<T>() -> Result<T> {
    Err(SaveFormatError {
        path: "native-compatibility".to_owned(),
        message: "primary services disagree about their source client or item storage".to_owned(),
    })
}
