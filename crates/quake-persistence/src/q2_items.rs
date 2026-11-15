// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 items checkpoint decoding.
//! Pure core of `src/persistence/q2-items.ts` (`readQ2ItemsCheckpoint`):
//! power-cube count, pickup entries, player powerup timers, and
//! power-armor bindings. Encode/decode go through the shared
//! checkpoint value envelope.

use serde_json::Value;

use crate::save_value::{
    decode_checkpoint_value, encode_checkpoint_value, SaveFormatError, SaveReader,
};

use crate::save_image::SavedActorId;

/// Player powerup timers (`Q2PlayerPowerups`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerPowerups {
    pub quad_until: f64,
    pub invulnerability_until: f64,
    pub breather_until: f64,
    pub enviro_until: f64,
    pub haste_until: f64,
    pub regen_until: f64,
    pub flight_until: f64,
    pub invis_until: f64,
}

/// One pickup entry.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemsPickup {
    pub actor: SavedActorId,
    pub classname: String,
    pub targets_used: bool,
    pub retained: bool,
    pub expires_at: Option<f64>,
}

/// One powers entry.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemsPower {
    pub actor: SavedActorId,
    pub state: PlayerPowerups,
}

/// Q2 items checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ItemsCheckpoint {
    pub power_cube_count: f64,
    pub pickups: Vec<ItemsPickup>,
    pub powers: Vec<ItemsPower>,
    pub power_armor_bindings: Vec<SavedActorId>,
}

fn saved_actor(reader: &SaveReader<'_>) -> Result<SavedActorId, SaveFormatError> {
    Ok(SavedActorId {
        slot: reader.field("slot")?.integer(0)?,
        generation: reader.field("generation")?.integer(0)?,
    })
}

fn optional_number(reader: &SaveReader<'_>, name: &str) -> Result<f64, SaveFormatError> {
    let field = reader.field(name)?;
    if field.raw().is_none() {
        Ok(0.0)
    } else {
        field.number()
    }
}

/// `readQ2ItemsCheckpoint` over a decoded value.
pub fn read_q2_items_checkpoint(value: &Value) -> Result<Q2ItemsCheckpoint, SaveFormatError> {
    let root = SaveReader::with_path(value, "q2-items");
    let power_cube_count = root.field("powerCubeCount")?.number()?;
    let pickups = root.field("pickups")?.list(|entry| {
        Ok(ItemsPickup {
            actor: saved_actor(&entry.field("actor")?)?,
            classname: entry.field("classname")?.string()?,
            targets_used: entry.field("targetsUsed")?.boolean()?,
            retained: entry.field("retained")?.boolean()?,
            expires_at: entry.field("expiresAt")?.nullable(|expiry| expiry.number())?,
        })
    })?;
    let powers = root.field("powers")?.list(|entry| {
        let state = entry.field("state")?;
        Ok(ItemsPower {
            actor: saved_actor(&entry.field("actor")?)?,
            state: PlayerPowerups {
                quad_until: state.field("quadUntil")?.number()?,
                invulnerability_until: state.field("invulnerabilityUntil")?.number()?,
                breather_until: state.field("breatherUntil")?.number()?,
                enviro_until: state.field("enviroUntil")?.number()?,
                haste_until: optional_number(&state, "hasteUntil")?,
                regen_until: optional_number(&state, "regenUntil")?,
                flight_until: optional_number(&state, "flightUntil")?,
                invis_until: optional_number(&state, "invisUntil")?,
            },
        })
    })?;
    let power_armor_bindings = root
        .field("powerArmorBindings")?
        .list(|entry| saved_actor(&entry))?;
    Ok(Q2ItemsCheckpoint {
        power_cube_count,
        pickups,
        powers,
        power_armor_bindings,
    })
}

fn actor_value(actor: &SavedActorId) -> Value {
    serde_json::json!({"slot": actor.slot, "generation": actor.generation})
}

/// Checkpoint value for `encodeQ2ItemsCheckpoint`.
pub fn q2_items_checkpoint_value(checkpoint: &Q2ItemsCheckpoint) -> Value {
    use serde_json::json;
    let pickups: Vec<Value> = checkpoint
        .pickups
        .iter()
        .map(|pickup| {
            json!({
                "actor": actor_value(&pickup.actor),
                "classname": pickup.classname,
                "targetsUsed": pickup.targets_used,
                "retained": pickup.retained,
                "expiresAt": pickup.expires_at,
            })
        })
        .collect();
    let powers: Vec<Value> = checkpoint
        .powers
        .iter()
        .map(|power| {
            json!({
                "actor": actor_value(&power.actor),
                "state": {
                    "quadUntil": power.state.quad_until,
                    "invulnerabilityUntil": power.state.invulnerability_until,
                    "breatherUntil": power.state.breather_until,
                    "enviroUntil": power.state.enviro_until,
                    "hasteUntil": power.state.haste_until,
                    "regenUntil": power.state.regen_until,
                    "flightUntil": power.state.flight_until,
                    "invisUntil": power.state.invis_until,
                },
            })
        })
        .collect();
    let bindings: Vec<Value> = checkpoint
        .power_armor_bindings
        .iter()
        .map(actor_value)
        .collect();
    json!({
        "powerCubeCount": checkpoint.power_cube_count,
        "pickups": pickups,
        "powers": powers,
        "powerArmorBindings": bindings,
    })
}

/// `encodeQ2ItemsCheckpoint`.
pub fn encode_q2_items_checkpoint(checkpoint: &Q2ItemsCheckpoint) -> Result<Vec<u8>, String> {
    encode_checkpoint_value(&q2_items_checkpoint_value(checkpoint))
        .map_err(|error| error.message)
}

/// `decodeQ2ItemsCheckpoint`.
pub fn decode_q2_items_checkpoint(bytes: &[u8]) -> Result<Q2ItemsCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q2_items_checkpoint(&value)
}

#[cfg(test)]
mod q2_items_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_checkpoint() {
        let value = json!({
            "powerCubeCount": 2,
            "pickups": [{
                "actor": {"slot": 1, "generation": 0},
                "classname": "ammo_shells",
                "targetsUsed": true,
                "retained": false,
                "expiresAt": null
            }],
            "powers": [{
                "actor": {"slot": 0, "generation": 1},
                "state": {"quadUntil": 90.0, "invulnerabilityUntil": 0.0, "breatherUntil": 0.0, "enviroUntil": 0.0}
            }],
            "powerArmorBindings": [{"slot": 2, "generation": 0}]
        });
        let parsed = read_q2_items_checkpoint(&value).unwrap();
        assert_eq!(parsed.power_cube_count, 2.0);
        assert_eq!(parsed.pickups.len(), 1);
        assert_eq!(parsed.pickups[0].classname, "ammo_shells");
        assert_eq!(parsed.pickups[0].expires_at, None);
        assert_eq!(parsed.powers[0].state.quad_until, 90.0);
        assert_eq!(parsed.powers[0].state.haste_until, 0.0);
        assert_eq!(parsed.power_armor_bindings[0].slot, 2);
    }

    #[test]
    fn encode_round_trips() {
        let parsed = read_q2_items_checkpoint(&json!({
            "powerCubeCount": 2,
            "pickups": [{
                "actor": {"slot": 1, "generation": 0},
                "classname": "ammo_shells",
                "targetsUsed": true,
                "retained": false,
                "expiresAt": 12.5
            }],
            "powers": [],
            "powerArmorBindings": []
        }))
        .unwrap();
        let bytes = encode_q2_items_checkpoint(&parsed).unwrap();
        assert_eq!(decode_q2_items_checkpoint(&bytes).unwrap(), parsed);
    }
}
