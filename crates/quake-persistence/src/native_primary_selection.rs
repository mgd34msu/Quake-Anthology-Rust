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
        .map(|prefix| prefix.ends_with(':') && prefix.chars().next().is_some_and(|c| c.is_ascii_alphabetic()))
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
    for entry in root.field("modules")?.list(|entry| Ok(entry))? {
        let path = normalize_resource_path(&entry.field("artifactPath")?.string()?)?;
        let key = path.to_lowercase();
        if !seen.insert(key.clone()) {
            return entry.fail("duplicate native module declaration");
        }
        let digest_value = entry.field("artifactDigest")?.raw().cloned().unwrap_or(Value::Null);
        let module_digest = read_digest(&digest_value)?;
        let api = entry.field("apiVersion")?.choice_i64(&[3, 2023])?;
        if key != artifact_path.to_lowercase() {
            continue;
        }
        if module_digest != digest || api != api_version {
            return entry.fail("native primary declaration differs from the selected artifact or API");
        }
        let primary = entry.field("primary")?;
        let weapons = read_native_primary_weapons(&primary.field("weapons")?)?;
        let player = read_native_primary_player(&primary.field("player")?)?;
        let commands = read_native_primary_commands(&primary.field("commands")?)?;
        let inventory = read_native_primary_inventory(&primary.field("inventory")?)?;
        let drop = read_native_primary_drop(&primary.field("drop")?)?;
        let pickups = read_native_primary_pickups(&primary.field("pickups")?, &crate::native_primary_reader::NativeAbi {
            kind: "pe".to_owned(),
            image: "pe64".to_owned(),
            call: "windows".to_owned(),
            pointer_bytes: 8,
        })?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn modules() -> Value {
        let call = || json!({
            "abi": {"kind": "pe", "image": "pe64", "call": "windows", "pointerBytes": 8},
            "parameters": [{"kind": "scalar", "storage": "pointer"}],
            "result": "void", "variadic": false,
        });
        let digest = format!("sha256:{}", "aabbccdd".repeat(8));
        json!({
            "version": 1,
            "modules": [{
                "artifactPath": "mods/x.q3.pk3",
                "artifactDigest": digest,
                "apiVersion": 2023,
                "primary": {
                    "weapons": {
                        "equipmentContexts": [],
                        "dispatcher": {"entry": {"kind": "rva", "rva": 1}, "record": "entity", "argument": 0, "arguments": 1},
                        "decisions": [],
                        "spawn": {"entry": 1, "accepted": []},
                        "active": [], "committedInput": [], "continuations": [],
                        "time": {"address": 1, "encoding": "uint32", "milliseconds": 16.0},
                        "entity": {"client": 7, "waterLevel": {"record": "entity", "offset": 1, "encoding": "uint32"}, "viewHeight": {"record": "entity", "offset": 2, "encoding": "uint32"}, "maxHealth": {"record": "entity", "offset": 3, "encoding": "uint32"}},
                        "client": {"byteLength": 16, "viewAngles": 1, "buttons": {"record": "client", "offset": 1, "encoding": "uint32"}, "latchedButtons": {"record": "client", "offset": 2, "encoding": "uint32"}},
                        "attackAnimation": {"entry": 1, "skip": []},
                        "animation": {"frame": {"record": "entity", "offset": 1, "encoding": "uint32"}, "end": {"record": "entity", "offset": 2, "encoding": "uint32"}, "priority": {"record": "entity", "offset": 3, "encoding": "uint32"}, "duck": {"record": "entity", "offset": 4, "encoding": "uint32"}, "run": {"record": "entity", "offset": 5, "encoding": "uint32"}},
                        "delay": {"flag": {"record": "entity", "offset": 1, "encoding": "uint32"}, "region": {"entry": 1, "join": 2}, "evaluate": {"kind": "source-flag", "factors": []}},
                        "damage": {"kind": "source-result", "entry": 1, "result": "uint8"},
                    },
                    "player": {"spawn": 1, "objectives": {"kind": "none"}, "commandAngles": 2, "velocity": 3, "forward": null},
                    "commands": {
                        "give": {"entry": 1, "weapons": 2, "ammo": 3, "unknown": {"entry": 1, "join": 2}, "ammoGrants": [], "argc": 4, "argv": 5},
                        "drop": {"entry": 1, "eligibility": {"entry": 1, "join": 2}},
                        "client": {"pointer": 7, "weapon": 8, "ammoIndex": null, "inventory": 9},
                        "items": {"table": 10, "stride": 4, "count": 4, "classname": 1, "flags": 2, "weaponFlag": 1, "ammunitionFlag": 2, "icon": 3, "ammo": {"kind": "index", "offset": 4}},
                    },
                    "inventory": {
                        "client": 7, "inventory": 9, "count": 4, "cursor": 1, "empty": 0,
                        "prototypes": {"weapon": "q2:weapon", "ammunition": "q2:ammo", "usable": "q2:usable", "passive": "q2:passive", "droppable": "q2:drop", "undroppable": "q2:undrop"},
                        "selectionWrites": [],
                        "next": {"entry": 1, "join": 2, "scan": 3, "menuArgument": false},
                        "previous": {"entry": 1, "join": 2, "scan": 3},
                        "validate": {"entry": 1, "scan": null},
                        "use": {"entry": 1, "join": 2, "call": 3},
                        "namedUse": {"entry": 1, "join": 2, "call": 3, "lookupCall": 4, "lookupReturn": 5},
                    },
                    "drop": {
                        "client": {"pointer": 7, "inventory": 9, "cursor": 1, "weapon": 2, "pending": 3},
                        "named": 1, "inventory": {"entry": 1, "admitted": 2},
                        "find": 3, "lookupReturn": 4, "allocate": 5, "free": 6,
                        "callbacks": [], "debits": [], "consumer": null,
                    },
                    "pickups": {
                        "touch": 1, "grantReturn": 2, "targetsReturn": 3,
                        "touchSignature": call(), "grantSignature": call(),
                        "grants": [],
                        "items": {"table": 10, "stride": 4, "count": 4, "classname": 1, "pickup": 2},
                        "entity": {"item": 1, "count": 2, "spawnflags": 3, "inuse": 4, "inuseBytes": 1, "generation": null},
                        "time": {"address": 1, "storage": "float32-seconds"},
                        "supply": {"client": 7, "inventory": 9, "flags": 1, "weaponFlag": 1,
                            "ammo": {"entry": 1, "signature": call(), "stop": null, "tag": 2, "capacities": [], "capacityBytes": 4}},
                    },
                },
            }],
        })
    }

    #[test]
    fn selects_matching_module() {
        let digest = format!("sha256:{}", "aabbccdd".repeat(8));
        let selected = parse_native_compatibility(&modules(), "mods/x.q3.pk3", &digest, 2023).unwrap();
        let selected = selected.expect("selected");
        assert_eq!(selected.inventory.client, 7);
        let unmatched = parse_native_compatibility(&modules(), "mods/other", &digest, 2023).unwrap();
        assert!(unmatched.is_none());
    }
}
