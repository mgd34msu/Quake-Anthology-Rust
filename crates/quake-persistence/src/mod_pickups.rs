// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod pickup rule decoding.
//! Pure core of `src/content/mods/pickups.ts` (`readModPickupRule`):
//! id/offered validation, resource/writes exclusivity, distinct
//! resource keys, and the grant/gate operation shape. Call payloads
//! stay as raw values; the adapter decodes them.

use serde_json::Value;

use crate::save_value::{namespaced, SaveFormatError, SaveReader};

/// One resource write.
#[derive(Clone, Debug, PartialEq)]
pub enum PickupWrite {
    Protection { channel: String },
    Inventory { item: String, fields: String },
}

/// Grant operation.
#[derive(Clone, Debug, PartialEq)]
pub enum PickupOperation {
    BooleanGrant { grant: Value },
    GateThenGrant { gate: Value, grant: Value, grant_accepts: String },
}

/// Mod pickup rule.
#[derive(Clone, Debug, PartialEq)]
pub struct ModPickupRule {
    pub id: String,
    pub offered: Vec<String>,
    pub writes: Vec<PickupWrite>,
    pub operation: PickupOperation,
}

fn write(reader: &SaveReader<'_>, legacy: bool) -> Result<PickupWrite, SaveFormatError> {
    if reader.field("kind")?.choice(&["protection", "inventory"])? == "protection" {
        Ok(PickupWrite::Protection { channel: reader.field("channel")?.choice(&["regular", "powered"])? })
    } else {
        Ok(PickupWrite::Inventory {
            item: namespaced(&reader.field("item")?)?,
            fields: if legacy {
                "count".to_string()
            } else {
                reader.field("fields")?.choice(&["count", "capacity", "count-and-capacity"])?
            },
        })
    }
}

fn write_key(value: &PickupWrite) -> String {
    match value {
        PickupWrite::Protection { channel } => format!("protection:{channel}"),
        PickupWrite::Inventory { item, .. } => format!("inventory:{item}"),
    }
}

fn call_value(reader: &SaveReader<'_>) -> Value {
    reader.raw().cloned().unwrap_or(Value::Null)
}

/// `readModPickupRule` over a decoded value.
pub fn read_mod_pickup_rule(value: &Value) -> Result<ModPickupRule, SaveFormatError> {
    let root = SaveReader::with_path(value, "mod-pickup");
    let id = root.field("id")?.string()?;
    let offered = root.field("offered")?.list(|entry| namespaced(&entry))?;
    let resource = root.field("resource")?;
    let operation = root.field("operation")?;
    if id.is_empty() || offered.is_empty() {
        return root.fail("Pickup rule requires an id and distinct offered items");
    }
    let mut distinct = offered.clone();
    distinct.sort();
    distinct.dedup();
    if distinct.len() != offered.len() {
        return root.fail("Pickup rule requires an id and distinct offered items");
    }
    let has_resource = resource.raw().is_some();
    let has_writes = root.field("writes")?.raw().is_some();
    if has_resource && has_writes {
        return root.fail("Pickup rule has both resource and writes");
    }
    let writes: Vec<PickupWrite> = if has_resource {
        vec![write(&resource, true)?]
    } else {
        root.field("writes")?.list(|entry| write(&entry, false))?
    };
    if writes.is_empty() {
        return root.fail("Pickup rule requires a nonempty write set");
    }
    let mut keys: Vec<String> = writes.iter().map(write_key).collect();
    keys.sort();
    keys.dedup();
    if keys.len() != writes.len() {
        return root.fail("Pickup rule has duplicate resource writes");
    }
    let grant = call_value(&operation.field("grant")?);
    let operation = if operation.field("kind")?.choice(&["boolean-grant", "gate-then-grant"])? == "boolean-grant" {
        PickupOperation::BooleanGrant { grant }
    } else {
        PickupOperation::GateThenGrant {
            gate: call_value(&operation.field("gate")?),
            grant,
            grant_accepts: operation.field("grantAccepts")?.choice(&["nonzero", "always"])?,
        }
    };
    Ok(ModPickupRule {
        id,
        offered,
        writes,
        operation,
    })
}

#[cfg(test)]
mod mod_pickups_tests {
    use super::*;
    use serde_json::json;

    fn rule() -> Value {
        json!({
            "id": "mymod:grenade",
            "offered": ["q1:ammo/rockets"],
            "writes": [
                {"kind": "inventory", "item": "q1:ammo/rockets", "fields": "count"},
                {"kind": "protection", "channel": "regular"}
            ],
            "operation": {"kind": "boolean-grant", "grant": {"call": "give_rockets"}}
        })
    }

    #[test]
    fn reads_rule() {
        let parsed = read_mod_pickup_rule(&rule()).unwrap();
        assert_eq!(parsed.id, "mymod:grenade");
        assert_eq!(parsed.writes.len(), 2);
        assert!(matches!(parsed.operation, PickupOperation::BooleanGrant { .. }));
        let legacy = json!({
            "id": "legacy",
            "offered": ["q1:ammo/shells"],
            "resource": {"kind": "inventory", "item": "q1:ammo/shells"},
            "operation": {"kind": "gate-then-grant", "gate": 1, "grant": 2, "grantAccepts": "nonzero"}
        });
        let parsed = read_mod_pickup_rule(&legacy).unwrap();
        assert_eq!(parsed.writes.len(), 1);
        assert!(matches!(parsed.operation, PickupOperation::GateThenGrant { .. }));
    }

    #[test]
    fn rejects_both_and_dupes() {
        let both = json!({
            "id": "x",
            "offered": ["q1:ammo/shells"],
            "resource": {"kind": "inventory", "item": "q1:ammo/shells"},
            "writes": [{"kind": "inventory", "item": "q1:ammo/shells", "fields": "count"}],
            "operation": {"kind": "boolean-grant", "grant": 1}
        });
        assert!(read_mod_pickup_rule(&both).is_err());
        let dupe = json!({
            "id": "x",
            "offered": ["q1:ammo/shells"],
            "writes": [
                {"kind": "inventory", "item": "q1:ammo/shells", "fields": "count"},
                {"kind": "inventory", "item": "q1:ammo/shells", "fields": "capacity"}
            ],
            "operation": {"kind": "boolean-grant", "grant": 1}
        });
        assert!(read_mod_pickup_rule(&dupe).is_err());
    }
}
