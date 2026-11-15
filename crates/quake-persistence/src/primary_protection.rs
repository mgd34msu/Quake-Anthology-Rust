// SPDX-License-Identifier: GPL-2.0-or-later
//! Hidden primary protection checkpoints.
//! Port of `src/persistence/protection.ts`
//! (`capturePrimaryProtection` entry shape, `readPrimaryProtection`).

use std::collections::HashSet;

use crate::armor::{read_armor, ArmorState, PoweredProtection, RegularArmor};
use crate::q1_foundation::read_saved_actor;
use crate::save_image::{ProviderCheckpoint, SaveImage, SavedActorId};
use crate::save_value::{
    decode_checkpoint_value, encode_checkpoint_value, namespaced, SaveFormatError, SaveReader,
};

/// Checkpoint schema.
pub const PRIMARY_PROTECTION_SCHEMA: &str = "world:primary-protection";

/// Checkpoint provider.
pub const PRIMARY_PROTECTION_PROVIDER: &str = "world:gameplay";

/// One hidden armor entry.
#[derive(Clone, Debug, PartialEq)]
pub struct HiddenArmor {
    pub actor: SavedActorId,
    pub owner: String,
    pub regular: Option<RegularArmor>,
    pub powered: Option<PoweredProtection>,
}

/// `readPrimaryProtection` result.
#[derive(Clone, Debug, PartialEq)]
pub struct PrimaryProtectionRead {
    pub recorded: bool,
    pub entries: Vec<HiddenArmor>,
}

/// `readPrimaryProtection`: `resolve` maps a saved actor id to its live
/// owner (None when the actor no longer exists).
pub fn read_primary_protection(
    save: &SaveImage,
    resolve: impl Fn(&SavedActorId) -> Option<String>,
) -> Result<PrimaryProtectionRead, SaveFormatError> {
    let records: Vec<&ProviderCheckpoint> = save
        .providers
        .iter()
        .filter(|provider| provider.schema == PRIMARY_PROTECTION_SCHEMA)
        .collect();
    if records.len() > 1 {
        return Err(SaveFormatError {
            path: PRIMARY_PROTECTION_SCHEMA.to_string(),
            message: "duplicate primary protection checkpoint".to_string(),
        });
    }
    let Some(record) = records.first() else {
        return Ok(PrimaryProtectionRead { recorded: false, entries: Vec::new() });
    };
    if record.provider != PRIMARY_PROTECTION_PROVIDER || record.version != 1 {
        return Err(SaveFormatError {
            path: PRIMARY_PROTECTION_SCHEMA.to_string(),
            message: "unsupported primary protection checkpoint".to_string(),
        });
    }
    let value = decode_checkpoint_value(&record.bytes)?;
    if !value.is_array() {
        return Err(SaveFormatError {
            path: PRIMARY_PROTECTION_SCHEMA.to_string(),
            message: "expected a list".to_string(),
        });
    }
    // Decode through SaveReader so failures keep path context.
    let mut decoded = Vec::new();
    let mut seen: HashSet<(i64, i64)> = HashSet::new();
    for raw in value.as_array().cloned().unwrap_or_default() {
        let reader = SaveReader::with_path(&raw, PRIMARY_PROTECTION_SCHEMA);
        let saved = read_saved_actor(&reader.field("actor")?)?;
        let owner = namespaced(&reader.field("owner")?)?;
        let live_owner = resolve(&saved);
        if live_owner.as_deref() != Some(owner.as_str())
            || !seen.insert((saved.slot, saved.generation))
        {
            return reader.fail("missing or duplicate primary protection owner");
        }
        let regular = reader.field("regular")?;
        let powered = reader.field("powered")?;
        let has_regular = regular.raw().is_some();
        let has_powered = powered.raw().is_some();
        if !has_regular && !has_powered {
            return reader.fail("empty hidden primary armor");
        }
        let armor_value = serde_json::json!({
            "regular": regular.raw().cloned().unwrap_or(serde_json::json!({"kind": "none"})),
            "powered": powered.raw().cloned().unwrap_or(serde_json::json!({"kind": "none"})),
        });
        let armor: ArmorState = read_armor(&SaveReader::with_path(&armor_value, PRIMARY_PROTECTION_SCHEMA))?;
        if matches!(armor.regular, RegularArmor::Source { .. }) {
            return reader.field("regular")?.fail("copied primary armor cannot own a source formula");
        }
        decoded.push(HiddenArmor {
            actor: saved,
            owner,
            regular: if has_regular { Some(armor.regular) } else { None },
            powered: if has_powered { Some(armor.powered) } else { None },
        });
    }
    Ok(PrimaryProtectionRead { recorded: true, entries: decoded })
}

/// `encodeCheckpointValue(entries)` half of `capturePrimaryProtection`.
pub fn encode_primary_protection(entries: &[HiddenArmor]) -> Result<Vec<u8>, String> {
    fn regular_value(regular: &RegularArmor) -> serde_json::Value {
        use serde_json::json;
        match regular {
            RegularArmor::None => json!({"kind": "none"}),
            RegularArmor::Source { points, item } => {
                json!({"kind": "source", "points": points, "item": item})
            }
            RegularArmor::Q1 { points, absorption, item } => {
                json!({"kind": "q1", "points": points, "absorption": absorption, "item": item})
            }
            RegularArmor::Q3 { points, protection } => {
                json!({"kind": "q3", "points": points, "protection": protection})
            }
            RegularArmor::Q2 { points, normal_protection, energy_protection, item } => json!({
                "kind": "q2", "points": points,
                "normalProtection": normal_protection,
                "energyProtection": energy_protection,
                "item": item,
            }),
        }
    }
    fn powered_value(powered: &PoweredProtection) -> serde_json::Value {
        use serde_json::json;
        match powered {
            PoweredProtection::None => json!({"kind": "none"}),
            PoweredProtection::Screen { cells } => json!({"kind": "screen", "cells": cells}),
            PoweredProtection::Shield { cells } => json!({"kind": "shield", "cells": cells}),
        }
    }
    let mut value = Vec::new();
    for entry in entries {
        let mut record = serde_json::json!({
            "actor": {"slot": entry.actor.slot, "generation": entry.actor.generation},
            "owner": entry.owner,
        });
        if let Some(regular) = &entry.regular {
            record["regular"] = regular_value(regular);
        }
        if let Some(powered) = &entry.powered {
            record["powered"] = powered_value(powered);
        }
        value.push(record);
    }
    encode_checkpoint_value(&serde_json::Value::Array(value)).map_err(|error| error.message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::armor::{PoweredProtection, RegularArmor};
    use serde_json::json;

    fn actor(slot: i64) -> SavedActorId {
        SavedActorId { slot, generation: 0 }
    }

    fn save_with(bytes: Vec<u8>, provider: &str, version: i64) -> SaveImage {
        SaveImage {
            schema_version: 1,
            legacy_armor_layout: false,
            next_event_sequence: 0,
            actors: Vec::new(),
            providers: vec![ProviderCheckpoint {
                provider: provider.to_string(),
                schema: PRIMARY_PROTECTION_SCHEMA.to_string(),
                version,
                bytes,
            }],
            bodies: Vec::new(),
            combat: Vec::new(),
            inventories: Vec::new(),
            thinks: Vec::new(),
            raw: json!({}),
        }
    }

    #[test]
    fn empty_when_unrecorded() {
        let save = SaveImage {
            schema_version: 1,
            legacy_armor_layout: false,
            next_event_sequence: 0,
            actors: Vec::new(),
            providers: Vec::new(),
            bodies: Vec::new(),
            combat: Vec::new(),
            inventories: Vec::new(),
            thinks: Vec::new(),
            raw: json!({}),
        };
        let read = read_primary_protection(&save, |_| None).unwrap();
        assert!(!read.recorded);
        assert!(read.entries.is_empty());
    }

    #[test]
    fn round_trips_entries() {
        let entries = vec![
            HiddenArmor {
                actor: actor(1),
                owner: "q1:base".to_string(),
                regular: Some(RegularArmor::Q1 { points: 100.0, absorption: 0.33, item: "q1:item/armor".to_string() }),
                powered: Some(PoweredProtection::Shield { cells: 50.0 }),
            },
            HiddenArmor {
                actor: actor(2),
                owner: "q1:base".to_string(),
                regular: Some(RegularArmor::Q3 { points: 75.0, protection: 0.9 }),
                powered: None,
            },
        ];
        let bytes = encode_primary_protection(&entries).unwrap();
        let save = save_with(bytes, PRIMARY_PROTECTION_PROVIDER, 1);
        let read = read_primary_protection(&save, |saved| {
            if saved.slot == 1 || saved.slot == 2 {
                Some("q1:base".to_string())
            } else {
                None
            }
        })
        .unwrap();
        assert!(read.recorded);
        assert_eq!(read.entries, entries);
    }

    #[test]
    fn rejects_bad_checkpoints() {
        let bytes = encode_primary_protection(&[HiddenArmor {
            actor: actor(1),
            owner: "q1:base".to_string(),
            regular: Some(RegularArmor::Q1 { points: 10.0, absorption: 0.5, item: "q1:item/armor".to_string() }),
            powered: None,
        }])
        .unwrap();
        let save = save_with(bytes.clone(), "other:provider", 1);
        assert!(read_primary_protection(&save, |_| Some("q1:base".to_string())).is_err());
        let save = save_with(bytes, PRIMARY_PROTECTION_PROVIDER, 2);
        assert!(read_primary_protection(&save, |_| Some("q1:base".to_string())).is_err());
        let source_bytes = encode_checkpoint_value(&json!([{
            "actor": {"slot": 1, "generation": 0}, "owner": "q1:base",
            "regular": {"kind": "source", "points": 10.0, "item": null},
        }]))
        .unwrap();
        let save = save_with(source_bytes, PRIMARY_PROTECTION_PROVIDER, 1);
        assert!(read_primary_protection(&save, |_| Some("q1:base".to_string())).is_err());
    }
}
