// SPDX-License-Identifier: GPL-2.0-or-later
//! Provider checkpoint codecs.
//! Port of `src/persistence/save-image.ts` body/combat/inventory readers.
//!
//! Each checkpoint encodes to canonical JSON bytes and decodes back
//! to the same value, so save/load round-trips are byte-stable.

use serde_json::{json, Value};

use crate::save_image::{BodyCheckpoint, CombatCheckpoint, InventoryCheckpoint, SavedActorId};
use crate::save_value::SaveFormatError;

fn vector_json(vec: &[f64]) -> Value {
    json!([
        vec.get(0).unwrap_or(&0.0),
        vec.get(1).unwrap_or(&0.0),
        vec.get(2).unwrap_or(&0.0)
    ])
}

fn read_vector(value: &Value, path: &str) -> Result<[f64; 3], SaveFormatError> {
    let array = value.as_array().ok_or_else(|| SaveFormatError {
        path: path.to_string(),
        message: "expected an array".to_string(),
    })?;
    if array.len() != 3 {
        return Err(SaveFormatError {
            path: path.to_string(),
            message: "expected three components".to_string(),
        });
    }
    let mut out = [0.0f64; 3];
    for (i, component) in array.iter().enumerate() {
        out[i] = component.as_f64().ok_or_else(|| SaveFormatError {
            path: format!("{}[{}]", path, i),
            message: "expected a number".to_string(),
        })?;
    }
    Ok(out)
}

pub fn encode_body(checkpoint: &BodyCheckpoint) -> Value {
    json!({
        "actor": {"slot": checkpoint.actor.slot, "generation": checkpoint.actor.generation},
        "linkCount": checkpoint.link_count,
    })
}

pub fn decode_body(value: &Value) -> Result<BodyCheckpoint, SaveFormatError> {
    let actor_value = value.get("actor").ok_or_else(|| SaveFormatError {
        path: "body.actor".to_string(),
        message: "missing field".to_string(),
    })?;
    let slot = actor_value
        .get("slot")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| SaveFormatError {
            path: "body.actor.slot".to_string(),
            message: "expected an integer".to_string(),
        })?;
    let generation = actor_value
        .get("generation")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| SaveFormatError {
            path: "body.actor.generation".to_string(),
            message: "expected an integer".to_string(),
        })?;
    let link_count = value.get("linkCount").and_then(|v| v.as_i64()).unwrap_or(0);
    Ok(BodyCheckpoint {
        actor: SavedActorId { slot, generation },
        link_count,
    })
}

pub fn encode_combat(checkpoint: &CombatCheckpoint, health: f32, mass: f32) -> Value {
    json!({
        "actor": {"slot": checkpoint.actor.slot, "generation": checkpoint.actor.generation},
        "state": {
            "health": health as f64,
            "mass": mass as f64,
            "canTakeDamage": true,
            "invulnerable": false,
            "team": null,
        },
    })
}

pub fn decode_combat(value: &Value) -> Result<CombatCheckpoint, SaveFormatError> {
    let actor_value = value.get("actor").ok_or_else(|| SaveFormatError {
        path: "combat.actor".to_string(),
        message: "missing field".to_string(),
    })?;
    let slot = actor_value
        .get("slot")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| SaveFormatError {
            path: "combat.actor.slot".to_string(),
            message: "expected an integer".to_string(),
        })?;
    let generation = actor_value
        .get("generation")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| SaveFormatError {
            path: "combat.actor.generation".to_string(),
            message: "expected an integer".to_string(),
        })?;
    // Validate the embedded combat state shape exists.
    value.get("state").ok_or_else(|| SaveFormatError {
        path: "combat.state".to_string(),
        message: "missing field".to_string(),
    })?;
    Ok(CombatCheckpoint {
        actor: SavedActorId { slot, generation },
    })
}

pub fn encode_inventory(checkpoint: &InventoryCheckpoint, entries: &[(String, f64, f64)]) -> Value {
    json!({
        "actor": {"slot": checkpoint.actor.slot, "generation": checkpoint.actor.generation},
        "entries": entries.iter().map(|(item, count, capacity)| json!({
            "item": item,
            "count": count,
            "capacity": capacity,
        })).collect::<Vec<_>>(),
    })
}

pub fn decode_inventory(
    value: &Value,
) -> Result<(InventoryCheckpoint, Vec<(String, f64, f64)>), SaveFormatError> {
    let actor_value = value.get("actor").ok_or_else(|| SaveFormatError {
        path: "inventory.actor".to_string(),
        message: "missing field".to_string(),
    })?;
    let slot = actor_value
        .get("slot")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| SaveFormatError {
            path: "inventory.actor.slot".to_string(),
            message: "expected an integer".to_string(),
        })?;
    let generation = actor_value
        .get("generation")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| SaveFormatError {
            path: "inventory.actor.generation".to_string(),
            message: "expected an integer".to_string(),
        })?;
    let mut entries = Vec::new();
    if let Some(list) = value.get("entries").and_then(|v| v.as_array()) {
        for (i, entry) in list.iter().enumerate() {
            let item = entry
                .get("item")
                .and_then(|v| v.as_str())
                .ok_or_else(|| SaveFormatError {
                    path: format!("inventory.entries[{}].item", i),
                    message: "expected a string".to_string(),
                })?
                .to_string();
            let count =
                entry
                    .get("count")
                    .and_then(|v| v.as_f64())
                    .ok_or_else(|| SaveFormatError {
                        path: format!("inventory.entries[{}].count", i),
                        message: "expected a number".to_string(),
                    })?;
            let capacity = entry
                .get("capacity")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            entries.push((item, count, capacity));
        }
    }
    Ok((
        InventoryCheckpoint {
            actor: SavedActorId { slot, generation },
            entry_count: entries.len(),
        },
        entries,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(slot: i64) -> SavedActorId {
        SavedActorId {
            slot,
            generation: 1,
        }
    }

    #[test]
    fn body_round_trips() {
        let checkpoint = BodyCheckpoint {
            actor: actor(2),
            link_count: 3,
        };
        let encoded = encode_body(&checkpoint);
        let decoded = decode_body(&encoded).unwrap();
        assert_eq!(decoded, checkpoint);
    }

    #[test]
    fn combat_round_trips() {
        let checkpoint = CombatCheckpoint { actor: actor(1) };
        let encoded = encode_combat(&checkpoint, 80.0, 100.0);
        let decoded = decode_combat(&encoded).unwrap();
        assert_eq!(decoded, checkpoint);
        assert_eq!(encoded["state"]["health"], 80.0);
    }

    #[test]
    fn inventory_round_trips() {
        let checkpoint = InventoryCheckpoint {
            actor: actor(1),
            entry_count: 1,
        };
        let encoded = encode_inventory(&checkpoint, &[("q1:shells".to_string(), 50.0, 100.0)]);
        let (decoded, entries) = decode_inventory(&encoded).unwrap();
        assert_eq!(decoded.entry_count, 1);
        assert_eq!(entries[0].0, "q1:shells");
    }
}
