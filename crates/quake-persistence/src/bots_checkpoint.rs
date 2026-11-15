// SPDX-License-Identifier: GPL-2.0-or-later
//! Application bots checkpoints.
//! Port of `decodeApplicationBotsCheckpoint` from
//! `src/app/bootstrap/simulation/bots.ts` and the
//! `savedBotCheckpoint` validation in
//! `src/app/bootstrap/simulation/save.ts`.

use std::collections::HashSet;

use serde_json::Value;

use crate::q1_foundation::read_saved_actor;
use crate::save_image::{SavedActorId, SaveImage};
use crate::save_value::{decode_checkpoint_value, SaveFormatError, SaveReader};

/// Reliable bot commands.
#[derive(Clone, Debug, PartialEq)]
pub struct BotReliableCommands {
    pub sequence: i64,
    pub acknowledge: i64,
    pub slots: Vec<String>,
}

/// One bot transport connection.
#[derive(Clone, Debug, PartialEq)]
pub struct BotTransportConnection {
    pub client: SavedActorId,
    pub actor: SavedActorId,
    pub reliable: BotReliableCommands,
}

/// One bot snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct BotTransportSnapshot {
    pub client: i64,
    pub entities: Vec<i64>,
}

/// Bot transport checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct BotTransportCheckpoint {
    pub version: i64,
    pub elapsed_milliseconds: f64,
    pub connections: Vec<BotTransportConnection>,
    pub snapshots: Vec<BotTransportSnapshot>,
}

/// One decoded observation.
#[derive(Clone, Debug, PartialEq)]
pub struct BotObservation {
    pub number: i64,
    pub actor: SavedActorId,
}

/// Decoded application bots checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedApplicationBotsCheckpoint {
    pub version: i64,
    pub transport: BotTransportCheckpoint,
    pub director: Value,
    pub navigation: Value,
    pub knowledge: Value,
    pub shared_world: Value,
    pub observations: Vec<BotObservation>,
}

fn raw_value(reader: &SaveReader<'_>) -> Result<Value, SaveFormatError> {
    Ok(reader.raw().cloned().unwrap_or(Value::Null))
}

/// `decodeApplicationBotsCheckpoint`.
pub fn decode_application_bots_checkpoint(
    value: &Value,
) -> Result<DecodedApplicationBotsCheckpoint, SaveFormatError> {
    let reader = SaveReader::with_path(value, "application.bots");
    let transport_reader = reader.field("transport")?;
    let transport = BotTransportCheckpoint {
        version: transport_reader.field("version")?.literal_i64(1)?,
        elapsed_milliseconds: transport_reader
            .field("elapsedMilliseconds")?
            .finite()?,
        connections: transport_reader.field("connections")?.list(|entry| {
            let reliable = entry.field("reliable")?;
            Ok(BotTransportConnection {
                client: read_saved_actor(&entry.field("client")?)?,
                actor: read_saved_actor(&entry.field("actor")?)?,
                reliable: BotReliableCommands {
                    sequence: reliable.field("sequence")?.integer(0)?,
                    acknowledge: reliable.field("acknowledge")?.integer(i64::MIN)?,
                    slots: reliable.field("slots")?.list(|slot| slot.string())?,
                },
            })
        })?,
        snapshots: transport_reader.field("snapshots")?.list(|entry| {
            Ok(BotTransportSnapshot {
                client: entry.field("client")?.integer(0)?,
                entities: entry
                    .field("entities")?
                    .list(|entity| entity.integer(0))?,
            })
        })?,
    };
    Ok(DecodedApplicationBotsCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        transport,
        director: raw_value(&reader.field("director")?)?,
        navigation: raw_value(&reader.field("navigation")?)?,
        knowledge: raw_value(&reader.field("knowledge")?)?,
        shared_world: raw_value(&reader.field("sharedWorld")?)?,
        observations: reader.field("observations")?.list(|entry| {
            Ok(BotObservation {
                number: entry.field("number")?.integer(0)?,
                actor: read_saved_actor(&entry.field("actor")?)?,
            })
        })?,
    })
}

/// `savedBotCheckpoint`.
pub fn saved_bot_checkpoint(
    image: &SaveImage,
) -> Result<Option<DecodedApplicationBotsCheckpoint>, SaveFormatError> {
    if !image
        .providers
        .iter()
        .any(|record| record.schema == "world:bots")
    {
        return Ok(None);
    }
    let record = crate::save_image::simulation_provider_checkpoint(&image.providers, "world:bots")?;
    let value = decode_checkpoint_value(&record.bytes)?;
    let bots = decode_application_bots_checkpoint(&value)?;
    let players = SaveReader::with_path(&image.raw, "save")
        .field("players")?
        .list(|player| {
            Ok((
                player.field("clientSlot")?.integer(0)?,
                read_saved_actor(&player.field("actor")?)?,
            ))
        })?;
    let mut slots = HashSet::new();
    for connection in &bots.transport.connections {
        if !slots.insert(connection.client.slot) {
            return Err(SaveFormatError {
                path: "world:bots".to_string(),
                message: "Duplicate saved bot client slot".to_string(),
            });
        }
        let Some(player) = players
            .iter()
            .find(|(slot, _)| *slot == connection.client.slot)
        else {
            return Err(SaveFormatError {
                path: "world:bots".to_string(),
                message: "Saved bot connection does not own its shared player".to_string(),
            });
        };
        if player.1.slot != connection.actor.slot || player.1.generation != connection.actor.generation {
            return Err(SaveFormatError {
                path: "world:bots".to_string(),
                message: "Saved bot connection does not own its shared player".to_string(),
            });
        }
    }
    Ok(Some(bots))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save_value::encode_checkpoint_value;

    fn fixture() -> DecodedApplicationBotsCheckpoint {
        DecodedApplicationBotsCheckpoint {
            version: 1,
            transport: BotTransportCheckpoint {
                version: 1,
                elapsed_milliseconds: 12.5,
                connections: vec![BotTransportConnection {
                    client: SavedActorId {
                        slot: 1,
                        generation: 0,
                    },
                    actor: SavedActorId {
                        slot: 7,
                        generation: 2,
                    },
                    reliable: BotReliableCommands {
                        sequence: 3,
                        acknowledge: 2,
                        slots: vec!["say hi".to_string()],
                    },
                }],
                snapshots: vec![BotTransportSnapshot {
                    client: 1,
                    entities: vec![4, 5],
                }],
            },
            director: Value::Null,
            navigation: Value::Null,
            knowledge: Value::Null,
            shared_world: Value::Null,
            observations: vec![BotObservation {
                number: 1,
                actor: SavedActorId {
                    slot: 7,
                    generation: 2,
                },
            }],
        }
    }

    fn fixture_value() -> Value {
        serde_json::json!({
            "version": 1,
            "transport": {
                "version": 1,
                "elapsedMilliseconds": 12.5,
                "connections": [{
                    "client": {"slot": 1, "generation": 0},
                    "actor": {"slot": 7, "generation": 2},
                    "reliable": {"sequence": 3, "acknowledge": 2, "slots": ["say hi"]},
                }],
                "snapshots": [{"client": 1, "entities": [4, 5]}],
            },
            "director": null,
            "navigation": null,
            "knowledge": null,
            "sharedWorld": null,
            "observations": [{"number": 1, "actor": {"slot": 7, "generation": 2}}],
        })
    }

    #[test]
    fn decode_application_bots_checkpoint_round_trip_shape() {
        let decoded = decode_application_bots_checkpoint(&fixture_value()).unwrap();
        assert_eq!(decoded, fixture());
    }

    #[test]
    fn saved_bot_checkpoint_validates_player_ownership() {
        let value = fixture_value();
        let record = crate::save_image::ProviderCheckpoint {
            provider: "source:host".to_string(),
            schema: "world:bots".to_string(),
            version: 1,
            bytes: encode_checkpoint_value(&value).unwrap(),
        };
        let image = SaveImage {
            schema_version: 4,
            legacy_armor_layout: false,
            next_event_sequence: 0,
            actors: Vec::new(),
            providers: vec![record],
            bodies: Vec::new(),
            combat: Vec::new(),
            inventories: Vec::new(),
            thinks: Vec::new(),
            raw: serde_json::json!({
                "players": [{"clientSlot": 1, "actor": {"slot": 7, "generation": 2}}],
            }),
        };
        assert_eq!(saved_bot_checkpoint(&image).unwrap(), Some(fixture()));

        let mut wrong = image;
        wrong.providers[0].bytes = encode_checkpoint_value(&serde_json::json!({
            "version": 1,
            "transport": {
                "version": 1,
                "elapsedMilliseconds": 0.0,
                "connections": [{
                    "client": {"slot": 2, "generation": 0},
                    "actor": {"slot": 7, "generation": 2},
                    "reliable": {"sequence": 0, "acknowledge": 0, "slots": []},
                }],
                "snapshots": [],
            },
            "director": null,
            "navigation": null,
            "knowledge": null,
            "sharedWorld": null,
            "observations": [],
        }))
        .unwrap();
        assert!(saved_bot_checkpoint(&wrong).is_err());
    }
}
