// SPDX-License-Identifier: GPL-2.0-or-later
//! SaveImage schema 4.
//! Port of `src/persistence/save-image.ts` + `src/contracts/session.ts`
//! (`SaveImage`), `src/persistence/save-policy.ts`.
//!
//! The envelope and schema version are validated here; the
//! provider-codec validation (`validate_provider_codecs`) decodes
//! every provider's bytes, checks the owner/version contract for the
//! known session providers, and runs the per-schema structural and
//! coverage checks. Unknown guest codecs keep only the structural
//! decode plus an encoder round-trip. Full shared-state bodies/combat/
//! inventories ride as `crate::world_state::FullBodyCheckpoint` /
//! `FullCombatCheckpoint` / `FullInventoryCheckpoint` decoded from
//! `SaveImage.raw` by `full_world_state_from_raw`.

use serde_json::{json, Value};

use crate::save_value::{SaveFormatError, SaveReader};

pub const SCHEMA_VERSION: i64 = 4;

/// Serialized actor reference; resolved by the restoring registry.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedActorId {
    pub slot: i64,
    pub generation: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ActorLifetime {
    Active { owner: String, definition: String },
    Free { freed_at: Option<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActorSlotCheckpoint {
    pub actor: SavedActorId,
    pub lifetime: ActorLifetime,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderCheckpoint {
    pub provider: String,
    pub schema: String,
    pub version: i64,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BodyCheckpoint {
    pub actor: SavedActorId,
    pub link_count: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CombatCheckpoint {
    pub actor: SavedActorId,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InventoryCheckpoint {
    pub actor: SavedActorId,
    pub entry_count: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThinkCheckpoint {
    pub actor: SavedActorId,
    pub callback: String,
    pub boundary: String,
    pub sequence: i64,
}

/// `SavedBodyState` in `src/persistence/save-image.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedBodyState {
    pub origin: (f64, f64, f64),
    pub angles: (f64, f64, f64),
    pub velocity: (f64, f64, f64),
    pub bounds: [(f64, f64, f64); 2],
    pub ground: Option<SavedActorId>,
}

/// `SavedBodyAttachment` in `src/persistence/save-image.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedBodyAttachment {
    pub anchor: SavedActorId,
    pub follow: SavedBodyFollow,
}

/// `SavedBodyFollow` in `src/persistence/save-image.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SavedBodyFollow {
    Center,
    Translation((f64, f64, f64)),
    BoundsMin((f64, f64, f64)),
}

#[derive(Clone, Debug, PartialEq)]


pub struct SaveImage {
    pub schema_version: i64,
    pub legacy_armor_layout: bool,
    pub next_event_sequence: i64,
    pub actors: Vec<ActorSlotCheckpoint>,
    pub providers: Vec<ProviderCheckpoint>,
    pub bodies: Vec<BodyCheckpoint>,
    pub combat: Vec<CombatCheckpoint>,
    pub inventories: Vec<InventoryCheckpoint>,
    pub thinks: Vec<ThinkCheckpoint>,
    pub raw: Value,
}


/// `savedSourceCvars`: native Q2 server cvars directly, else the
/// `world:source-cvars` provider value when present.
pub fn saved_source_cvars(
    providers: &[ProviderCheckpoint],
    native_server_cvars: Option<&[u8]>,
) -> Result<Option<serde_json::Value>, SaveFormatError> {
    if let Some(bytes) = native_server_cvars {
        return Ok(Some(crate::save_value::decode_checkpoint_value(bytes)?));
    }
    if !providers
        .iter()
        .any(|record| record.schema == "world:source-cvars")
    {
        return Ok(None);
    }
    let record = simulation_provider_checkpoint(providers, "world:source-cvars")?;
    Ok(Some(crate::save_value::decode_checkpoint_value(
        &record.bytes,
    )?))
}

/// `simulationProviderCheckpoint` in `app/bootstrap/simulation/save.ts`:
/// the single matching provider contract row, or an error.
pub fn simulation_provider_checkpoint<'a>(
    providers: &'a [ProviderCheckpoint],
    schema: &str,
) -> Result<&'a ProviderCheckpoint, SaveFormatError> {
    let expected = crate::source_bytes::save_provider_contract(schema, "source:host").map_err(
        |error| SaveFormatError {
            path: schema.to_string(),
            message: match error {
                crate::source_bytes::ProviderError::UnsupportedSession => {
                    "unsupported session provider".to_string()
                }
                crate::source_bytes::ProviderError::DifferentOwner => {
                    "provider has a different owner".to_string()
                }
                crate::source_bytes::ProviderError::UnsupportedVersion => {
                    "unsupported provider version".to_string()
                }
            },
        },
    )?;
    let matches: Vec<&ProviderCheckpoint> = providers
        .iter()
        .filter(|value| value.schema == schema)
        .collect();
    let [value] = matches.as_slice() else {
        return Err(SaveFormatError {
            path: schema.to_string(),
            message: format!("Missing or unsupported saved provider {schema}"),
        });
    };
    if value.provider != expected.provider
        || !crate::source_bytes::save_provider_version_supported(schema, value.version, expected.version)
    {
        return Err(SaveFormatError {
            path: schema.to_string(),
            message: format!("Missing or unsupported saved provider {schema}"),
        });
    }
    Ok(value)
}


/// Duplicate saved-actor-state check from `validateSimulationSave`
/// (per-category actor uniqueness over bodies, combat, inventories, thinks).
pub fn check_duplicate_actor_states(image: &SaveImage) -> Result<(), SaveFormatError> {
    for (label, keys) in [
        ("bodies", image.bodies.iter().map(|entry| format!("{}/{}", entry.actor.slot, entry.actor.generation)).collect::<Vec<_>>()),
        ("combat", image.combat.iter().map(|entry| format!("{}/{}", entry.actor.slot, entry.actor.generation)).collect::<Vec<_>>()),
        ("inventories", image.inventories.iter().map(|entry| format!("{}/{}", entry.actor.slot, entry.actor.generation)).collect::<Vec<_>>()),
        ("thinks", image.thinks.iter().map(|entry| format!("{}/{}", entry.actor.slot, entry.actor.generation)).collect::<Vec<_>>()),
    ] {
        let mut seen = std::collections::HashSet::new();
        for key in keys {
            if !seen.insert(key) {
                return Err(SaveFormatError {
                    path: label.to_string(),
                    message: "Duplicate saved actor state".to_string(),
                });
            }
        }
    }
    Ok(())
}

/// Duplicate saved-provider check from `validateSimulationSave`.
pub fn check_duplicate_providers(image: &SaveImage) -> Result<(), SaveFormatError> {
    let mut seen = std::collections::HashSet::new();
    for record in &image.providers {
        let key = format!("{}/{}", record.provider, record.schema);
        if !seen.insert(key) {
            return Err(SaveFormatError {
                path: record.schema.clone(),
                message: format!("Duplicate saved provider {}", record.schema),
            });
        }
    }
    Ok(())
}

/// Provider-codec validation (`save-image.ts` provider bytes).
/// Validates every provider's checkpoint bytes decode and, for the
/// versioned known codecs, that the record content satisfies its
/// `persistence/*.ts` coverage. Unknown codecs are validated
/// structurally (bytes decode) and delegated to the per-provider
/// codecs upstream.
pub fn validate_provider_codecs(image: &SaveImage) -> Result<(), SaveFormatError> {
    check_duplicate_providers(image)?;
    check_duplicate_actor_states(image)?;
    for record in &image.providers {
        let value = crate::save_value::decode_checkpoint_value(&record.bytes)?;
        if record.version < 0 {
            return Err(SaveFormatError {
                path: record.schema.clone(),
                message: "provider version must be nonnegative".to_string(),
            });
        }
        if record.provider.is_empty() || record.schema.is_empty() {
            return Err(SaveFormatError {
                path: record.schema.clone(),
                message: "provider and schema must not be empty".to_string(),
            });
        }
        // Validate the owner contract for the known session providers;
        // custom guest providers fall through to the structural check.
        match record.schema.as_str() {
            "world:source-slots" | "world:source-items" | "world:primary-protection"
            | "world:source-cvars" | "world:simulation" | "world:bots"
            | "session:campaign-unit" | "app:component-clients"
            | "world:q3-runtime" | "q1:foundation" | "q2:foundation" | "q2:items"
            | "q2:movers" | "q2:monsters" | "q2:weapons" | "q2:players"
            | "q2:base-entities" | "q2:classic-native-original"
            | "q2:rerelease-native-original" => {
                crate::source_bytes::validate_save_provider_owner(record, "source:host").map_err(
                    |error| match error {
                        crate::source_bytes::ProviderError::UnsupportedSession => {
                            SaveFormatError {
                                path: record.schema.clone(),
                                message: "unsupported session provider".to_string(),
                            }
                        }
                        crate::source_bytes::ProviderError::DifferentOwner => {
                            SaveFormatError {
                                path: record.schema.clone(),
                                message: format!("Saved provider {} has a different owner", record.schema),
                            }
                        }
                        crate::source_bytes::ProviderError::UnsupportedVersion => {
                            SaveFormatError {
                                path: record.schema.clone(),
                                message: format!("Unsupported saved provider version {}", record.schema),
                            }
                        }
                    },
                )?;
            }
            _ => {}
        }
        match record.schema.as_str() {
            "world:source-slots" => {
                // `readSourceActorsCheckpoint` in `save-image.ts`.
                let _ = read_source_actors_checkpoint(record)?;
            }
            "world:source-items" => {
                // Delegate to the source-items codec: decode the bytes and
                // validate coverage against the effective inventories.
                let inventories = image
                    .inventories
                    .iter()
                    .map(|inv| crate::source_items::InventoryRows {
                        actor: inv.actor.clone(),
                        entries: Vec::new(),
                    })
                    .collect::<Vec<_>>();
                crate::source_items::read_source_items(&image.providers, &inventories)?;
                // The inventory rows in SaveImage are count-only; a shallow check
                // suffices here. The full coverage check runs in
                // `source_items::prepare_source_item_restore::finish` with the
                // host's complete inventory rows.
            }
            "world:primary-protection" => {
                // `readPrimaryProtection` in `persistence/protection.ts`:
                // the bytes must be a list of hidden-armor entries.
                if !value.is_array() {
                    return Err(SaveFormatError {
                        path: record.schema.clone(),
                        message: "expected a list".to_string(),
                    });
                }
                crate::primary_protection::read_primary_protection(image, |_| {
                    Some(record.provider.clone())
                })?;
            }
            "app:component-clients" => {
                // `readComponentClients` in `component-client-save.ts`:
                // the checkpoint is an object with `version` literal `1`.
                let reader = SaveReader::with_path(&value, &record.schema);
                reader.field("version")?.literal_i64(1)?;
            }
            "world:simulation" => {
                // `savedSimulationSettings` in `save.ts`: settings core
                // (skill/mode/maxClients/seed), host time, player slots.
                crate::simulation_save::read_saved_simulation_settings(&value)?;
                if value.get("nativeClients").is_some() {
                    crate::simulation_save::read_native_q2_saved_clients(&value)?;
                }
            }
            "world:source-cvars" => {
                // `savedSourceCvars` in `app/bootstrap/simulation/save.ts`:
                // the bytes must decode to the cvar registry checkpoint
                // object (`dialect` + `variables` + `order`).
                if !value.is_object() {
                    return Err(SaveFormatError {
                        path: record.schema.clone(),
                        message: "expected an object".to_string(),
                    });
                }
                if value.get("dialect").and_then(|dialect| dialect.as_str()).is_none()
                    || value.get("variables").and_then(|variables| variables.as_array()).is_none()
                    || value.get("order").and_then(|order| order.as_array()).is_none()
                {
                    return Err(SaveFormatError {
                        path: record.schema.clone(),
                        message: "cvar checkpoint requires dialect, variables, and order".to_string(),
                    });
                }
            }
            "world:bots" => {
                // `decodeApplicationBotsCheckpoint` in `bots.ts`: full
                // transport/connections/observations structure.
                crate::bots_checkpoint::decode_application_bots_checkpoint(&value)?;
            }
            "session:campaign-unit" => {
                // `CampaignUnit.restore` in `campaign-unit.ts`: nullable
                // `current` ({content, path}) plus `worlds` ({map, bytes}
                // nested saves).
                let reader = SaveReader::with_path(&value, &record.schema);
                let _ = reader.field("current")?.nullable(|entry| {
                    let content = entry.field("content")?.string()?;
                    if !quake_contracts::content::is_content_id(&content) {
                        return entry.fail("Invalid campaign content identity");
                    }
                    let _ = entry.field("path")?.string()?;
                    Ok(())
                })?;
                let _ = reader.field("worlds")?.list(|entry| {
                    let _ = entry.field("map")?.string()?;
                    let bytes = entry.field("bytes")?.bytes()?;
                    decode_save_image(&bytes).map(|_| ())
                })?;
            }
            "world:q3-runtime" => {
                // `nativeQ3RuntimeReader` in `save.ts`.
                crate::simulation_save::read_q3_runtime_checkpoint(&value)?;
            }
            "q1:foundation" => {
                crate::q1_foundation::decode_q1_foundation_checkpoint(&record.bytes)?;
            }
            "q2:foundation" => {
                crate::q2_foundation::decode_q2_foundation_checkpoint(&record.bytes)?;
            }
            "q2:items" => {
                crate::q2_items::decode_q2_items_checkpoint(&record.bytes)?;
            }
            "q2:movers" => {
                crate::q2_movers::decode_q2_movers_checkpoint(&record.bytes)?;
            }
            "q2:monsters" => {
                crate::q2_monsters::decode_q2_monsters_checkpoint(&record.bytes)?;
            }
            "q2:weapons" => {
                crate::q2_weapons::decode_q2_weapons_checkpoint(&record.bytes)?;
            }
            "q2:players" => {
                crate::q2_players::decode_q2_players_checkpoint(&record.bytes)?;
            }
            "q2:base-entities" => {
                crate::q2_base_entities::decode_q2_base_entities_checkpoint(&record.bytes)?;
            }
            "q2:classic-native-original" | "q2:rerelease-native-original" => {
                // Native originals: object with module/map/server/game;
                // identity is cross-checked against the recipe upstream.
                let reader = SaveReader::with_path(&value, &record.schema);
                let _ = reader.field("module")?;
                let _ = reader.field("map")?.string()?;
                let _ = reader.field("server")?;
                let _ = reader.field("game")?.bytes()?;
            }
            _ => {
                // Unknown / guest codecs: structural decode already proved
                // the bytes are a canonical checkpoint value. Validate
                // that the decoded value round-trips through the encoder.
                let _ = crate::save_value::encode_checkpoint_value(&value).map_err(|e| {
                    SaveFormatError {
                        path: record.schema.clone(),
                        message: format!("checkpoint does not round-trip: {}", e.message),
                    }
                })?;
            }
        }
    }
    Ok(())
}



/// save is refused when there is no active world, while hosting/joining,
/// in deathmatch, during intermission, or with a dead player.
/// (Quake III is exempt from the deathmatch/intermission rules.)
pub struct SavePolicyInput {
    pub has_world: bool,
    pub is_network_game: bool,
    pub is_deathmatch: bool,
    pub is_intermission: bool,
    pub has_players: bool,
    pub player_alive: bool,
    pub is_q3: bool,
    pub is_server_admin: bool,
}

pub fn save_allowed(policy: &SavePolicyInput) -> Result<(), String> {
    if !policy.has_world {
        return Err("no active world".to_string());
    }
    if policy.is_network_game {
        return Err("saves are refused while hosting or joined to a network game".to_string());
    }
    if policy.is_deathmatch && !policy.is_server_admin && !policy.is_q3 {
        return Err("saves are refused in deathmatch".to_string());
    }
    if policy.is_intermission && !policy.is_q3 {
        return Err("saves are refused during intermission".to_string());
    }
    if !policy.has_players {
        return Err("no players".to_string());
    }
    if !policy.player_alive && !policy.is_q3 {
        return Err("player is dead".to_string());
    }
    Ok(())
}

fn parse_saved_actor(value: &Value, path: &str) -> Result<SavedActorId, SaveFormatError> {
    let get = |field: &str| {
        value.get(field).ok_or_else(|| SaveFormatError {
            path: format!("{}.{}", path, field),
            message: "missing field".to_string(),
        })
    };
    let slot = get("slot")?.as_i64().ok_or_else(|| SaveFormatError {
        path: format!("{}.slot", path),
        message: "expected an integer".to_string(),
    })?;
    let generation = get("generation")?.as_i64().ok_or_else(|| SaveFormatError {
        path: format!("{}.generation", path),
        message: "expected an integer".to_string(),
    })?;
    if slot < 0 || generation < 0 {
        return Err(SaveFormatError {
            path: path.to_string(),
            message: "expected nonnegative identifiers".to_string(),
        });
    }
    Ok(SavedActorId { slot, generation })
}

/// Reads a provider bytes checkpoint: a `"bytes:<base64>"` string
/// (post-unpack) or a `{"$qts": "bytes", ...}` tag (pre-unpack).
fn read_provider_bytes(value: Option<&Value>, path: &str) -> Result<Vec<u8>, SaveFormatError> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let Some(value) = value else {
        return Err(SaveFormatError {
            path: path.to_string(),
            message: "missing field".to_string(),
        });
    };
    let encoded = match value {
        Value::String(text) => match text.strip_prefix("bytes:") {
            Some(rest) => rest,
            None => {
                return Err(SaveFormatError {
                    path: path.to_string(),
                    message: "expected bytes checkpoint string".to_string(),
                })
            }
        },
        Value::Object(map) if map.get("$qts").and_then(|v| v.as_str()) == Some("bytes") => {
            map.get("value").and_then(|v| v.as_str()).unwrap_or("")
        }
        _ => {
            return Err(SaveFormatError {
                path: path.to_string(),
                message: "expected bytes".to_string(),
            })
        }
    };
    STANDARD.decode(encoded).map_err(|e| SaveFormatError {
        path: path.to_string(),
        message: format!("invalid base64: {e}"),
    })
}

fn parse_actor_slot(value: &Value, path: &str) -> Result<ActorSlotCheckpoint, SaveFormatError> {
    let actor = parse_saved_actor(value, path)?;
    let lifetime_value = value.get("lifetime").ok_or_else(|| SaveFormatError {
        path: format!("{}.lifetime", path),
        message: "missing field".to_string(),
    })?;
    let kind = lifetime_value
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let lifetime = match kind {
        "free" => ActorLifetime::Free { freed_at: None },
        "active" => {
            let owner = lifetime_value
                .get("owner")
                .and_then(|v| v.as_str())
                .ok_or_else(|| SaveFormatError {
                    path: format!("{}.lifetime.owner", path),
                    message: "expected a string".to_string(),
                })?
                .to_string();
            let definition = lifetime_value
                .get("definition")
                .and_then(|v| v.as_str())
                .ok_or_else(|| SaveFormatError {
                    path: format!("{}.lifetime.definition", path),
                    message: "expected a string".to_string(),
                })?
                .to_string();
            ActorLifetime::Active { owner, definition }
        }
        _ => {
            return Err(SaveFormatError {
                path: format!("{}.lifetime.kind", path),
                message: "expected active or free".to_string(),
            })
        }
    };
    Ok(ActorSlotCheckpoint { actor, lifetime })
}

pub fn parse_save_image(value: &Value) -> Result<SaveImage, SaveFormatError> {
    let version = value
        .get("schemaVersion")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| SaveFormatError {
            path: "save.schemaVersion".to_string(),
            message: "missing schema version".to_string(),
        })?;
    if ![2, 3, 4].contains(&version) {
        return Err(SaveFormatError {
            path: "save.schemaVersion".to_string(),
            message: "unsupported save schema version".to_string(),
        });
    }
    let legacy_armor_layout = value
        .get("legacyArmorLayout")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        || version == 2;
    let next_event_sequence = value
        .get("nextEventSequence")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let mut actors = Vec::new();
    if let Some(list) = value.get("actors").and_then(|v| v.as_array()) {
        for (i, entry) in list.iter().enumerate() {
            actors.push(parse_actor_slot(entry, &format!("save.actors[{}]", i))?);
        }
    }
    let mut providers = Vec::new();
    if let Some(list) = value.get("providers").and_then(|v| v.as_array()) {
        for (i, entry) in list.iter().enumerate() {
            let path = format!("save.providers[{}]", i);
            let provider = entry
                .get("provider")
                .and_then(|v| v.as_str())
                .ok_or_else(|| SaveFormatError {
                    path: format!("{}.provider", path),
                    message: "expected a string".to_string(),
                })?
                .to_string();
            let schema = entry
                .get("schema")
                .and_then(|v| v.as_str())
                .ok_or_else(|| SaveFormatError {
                    path: format!("{}.schema", path),
                    message: "expected a string".to_string(),
                })?
                .to_string();
            let version = entry.get("version").and_then(|v| v.as_i64()).unwrap_or(0);
            // Provider readers reject unknown provider/schema/version;
            // the full table lives in the per-provider codecs.
            let bytes = read_provider_bytes(entry.get("bytes"), &format!("{}.bytes", path))?;
            providers.push(ProviderCheckpoint {
                provider,
                schema,
                version,
                bytes,
            });
        }
    }
    let mut bodies = Vec::new();
    if let Some(list) = value.get("bodies").and_then(|v| v.as_array()) {
        for (i, entry) in list.iter().enumerate() {
            let actor = entry
                .get("actor")
                .ok_or_else(|| SaveFormatError {
                    path: format!("save.bodies[{}].actor", i),
                    message: "missing field".to_string(),
                })
                .and_then(|a| parse_saved_actor(a, &format!("save.bodies[{}].actor", i)))?;
            let link_count = entry.get("linkCount").and_then(|v| v.as_i64()).unwrap_or(0);
            bodies.push(BodyCheckpoint { actor, link_count });
        }
    }
    let mut combat = Vec::new();
    if let Some(list) = value.get("combat").and_then(|v| v.as_array()) {
        for (i, entry) in list.iter().enumerate() {
            let actor = entry
                .get("actor")
                .ok_or_else(|| SaveFormatError {
                    path: format!("save.combat[{}].actor", i),
                    message: "missing field".to_string(),
                })
                .and_then(|a| parse_saved_actor(a, &format!("save.combat[{}].actor", i)))?;
            combat.push(CombatCheckpoint { actor });
        }
    }
    let mut inventories = Vec::new();
    if let Some(list) = value.get("inventories").and_then(|v| v.as_array()) {
        for (i, entry) in list.iter().enumerate() {
            let actor = entry
                .get("actor")
                .ok_or_else(|| SaveFormatError {
                    path: format!("save.inventories[{}].actor", i),
                    message: "missing field".to_string(),
                })
                .and_then(|a| parse_saved_actor(a, &format!("save.inventories[{}].actor", i)))?;
            let entry_count = entry
                .get("entries")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            inventories.push(InventoryCheckpoint { actor, entry_count });
        }
    }
    let mut thinks = Vec::new();
    if let Some(list) = value.get("thinks").and_then(|v| v.as_array()) {
        for (i, entry) in list.iter().enumerate() {
            let actor = entry
                .get("actor")
                .ok_or_else(|| SaveFormatError {
                    path: format!("save.thinks[{}].actor", i),
                    message: "missing field".to_string(),
                })
                .and_then(|a| parse_saved_actor(a, &format!("save.thinks[{}].actor", i)))?;
            let callback = entry
                .get("callback")
                .and_then(|v| v.as_str())
                .ok_or_else(|| SaveFormatError {
                    path: format!("save.thinks[{}].callback", i),
                    message: "expected a string".to_string(),
                })?
                .to_string();
            if !callback.contains(':') {
                return Err(SaveFormatError {
                    path: format!("save.thinks[{}].callback", i),
                    message: "expected a namespaced string".to_string(),
                });
            }
            let boundary = entry
                .get("boundary")
                .and_then(|v| v.as_str())
                .ok_or_else(|| SaveFormatError {
                    path: format!("save.thinks[{}].boundary", i),
                    message: "expected a string".to_string(),
                })?
                .to_string();
            if !["before-physics", "during-physics", "after-physics"].contains(&boundary.as_str()) {
                return Err(SaveFormatError {
                    path: format!("save.thinks[{}].boundary", i),
                    message: "expected before-physics, during-physics, or after-physics"
                        .to_string(),
                });
            }
            let sequence = entry.get("sequence").and_then(|v| v.as_i64()).unwrap_or(0);
            thinks.push(ThinkCheckpoint {
                actor,
                callback,
                boundary,
                sequence,
            });
        }
    }
    // `parseSaveImage` mods gate (`save-image.ts`): selected gameplay
    // mods require their saved checkpoint; a present one must parse.
    let recipe_mods = value
        .get("recipe")
        .and_then(|recipe| recipe.get("mods"))
        .and_then(|mods| mods.as_array())
        .map(|mods| mods.len())
        .unwrap_or(0);
    let mods_value = value.get("mods");
    if recipe_mods != 0 && mods_value.is_none() {
        return Err(SaveFormatError {
            path: "save.mods".to_string(),
            message: "selected gameplay mods require their saved checkpoint".to_string(),
        });
    }
    if let Some(mods) = mods_value {
        crate::mods::read_mod_session(&crate::save_value::SaveReader::with_path(mods, "save.mods"))?;
    }
    Ok(SaveImage {
        schema_version: SCHEMA_VERSION,
        legacy_armor_layout,
        next_event_sequence,
        actors,
        providers,
        bodies,
        combat,
        inventories,
        thinks,
        raw: value.clone(),
    })
}

pub fn save_image_to_json(image: &SaveImage) -> Value {
    let mut actors = Vec::new();
    for slot in &image.actors {
        let lifetime = match &slot.lifetime {
            ActorLifetime::Active { owner, definition } => json!({
                "kind": "active",
                "owner": owner,
                "definition": definition,
            }),
            ActorLifetime::Free { freed_at } => json!({
                "kind": "free",
                "freedAt": freed_at,
            }),
        };
        actors.push(json!({
            "slot": slot.actor.slot,
            "generation": slot.actor.generation,
            "lifetime": lifetime,
        }));
    }
    let actor_id = |id: &SavedActorId| json!({"slot": id.slot, "generation": id.generation});
    let bodies: Vec<Value> = image
        .bodies
        .iter()
        .map(|b| json!({"actor": actor_id(&b.actor), "linkCount": b.link_count}))
        .collect();
    let combat: Vec<Value> = image
        .combat
        .iter()
        .map(|c| json!({"actor": actor_id(&c.actor), "state": {}}))
        .collect();
    let inventories: Vec<Value> = image
        .inventories
        .iter()
        .map(|i| json!({"actor": actor_id(&i.actor), "entries": []}))
        .collect();
    let thinks: Vec<Value> = image
        .thinks
        .iter()
        .map(|t| {
            json!({
                "actor": actor_id(&t.actor),
                "callback": t.callback,
                "boundary": t.boundary,
                "sequence": t.sequence,
            })
        })
        .collect();
    json!({
        "schemaVersion": SCHEMA_VERSION,
        "legacyArmorLayout": if image.legacy_armor_layout { Some(true) } else { None },
        "nextEventSequence": image.next_event_sequence,
        "actors": actors,
        "providers": image.providers.iter().map(|p| json!({
            "provider": p.provider,
            "schema": p.schema,
            "version": p.version,
            "bytes": format!("bytes:{}", base64::Engine::encode(
                &base64::engine::general_purpose::STANDARD,
                &p.bytes,
            )),
        })).collect::<Vec<_>>(),
        "bodies": bodies,
        "combat": combat,
        "inventories": inventories,
        "thinks": thinks,
        "consumption": [],
    })
}

/// `QTSAVE5\n` envelope magic (v5: SaveImage with header).
pub const SAVE_MAGIC: &[u8; 8] = b"QTSAVE5\n";
pub const SAVE_V4_MAGIC: &[u8; 8] = b"QTSAVE4\n";
pub const SAVE_V3_MAGIC: &[u8; 8] = b"QTSAVE3\n";
pub const SAVE_LEGACY_MAGIC: &[u8; 8] = b"QTSAVE2\n";
/// `HEADER_LIMIT`.
pub const SAVE_HEADER_LIMIT: usize = 4096;

/// `SaveHeader` (`{ map, content }`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveHeader {
    pub map: String,
    pub content: String,
}

fn save_header_of(image: &SaveImage) -> SaveHeader {
    let map = image
        .raw
        .pointer("/recipe/map/geometry/requestedPath")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    let content = image
        .raw
        .pointer("/recipe/map/entities/content")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    SaveHeader { map, content }
}

fn read_save_header_value(value: &Value) -> Result<SaveHeader, SaveFormatError> {
    let reader = crate::save_value::SaveReader::new(value);
    Ok(SaveHeader {
        map: reader.field("map")?.string()?,
        content: crate::save_value::namespaced(&reader.field("content")?)?,
    })
}

fn starts_with(bytes: &[u8], magic: &[u8]) -> bool {
    bytes.len() >= magic.len() && &bytes[..magic.len()] == magic
}

fn header_length(bytes: &[u8]) -> Result<usize, SaveFormatError> {
    if bytes.len() < SAVE_MAGIC.len() + 4 {
        return Err(SaveFormatError { path: "save".to_string(), message: "truncated save header".to_string() });
    }
    let length = u32::from_le_bytes(bytes[SAVE_MAGIC.len()..SAVE_MAGIC.len() + 4].try_into().unwrap()) as usize;
    if length > SAVE_HEADER_LIMIT {
        return Err(SaveFormatError { path: "save".to_string(), message: "save header is too large".to_string() });
    }
    Ok(length)
}

/// `encodeSaveImage`.
pub fn encode_save_image(image: &SaveImage) -> Result<Vec<u8>, SaveFormatError> {
    let header = crate::save_value::encode_checkpoint_value(&serde_json::json!({
        "map": save_header_of(image).map,
        "content": save_header_of(image).content,
    }))?;
    let payload = crate::save_value::encode_checkpoint_value(&image.raw)?;
    let mut output = Vec::with_capacity(SAVE_MAGIC.len() + 4 + header.len() + payload.len());
    output.extend_from_slice(SAVE_MAGIC);
    output.extend_from_slice(&(header.len() as u32).to_le_bytes());
    output.extend_from_slice(&header);
    output.extend_from_slice(&payload);
    Ok(output)
}

/// `decodeSaveImage`.
pub fn decode_save_image(bytes: &[u8]) -> Result<SaveImage, SaveFormatError> {
    let version = if starts_with(bytes, SAVE_MAGIC) {
        5
    } else if starts_with(bytes, SAVE_V4_MAGIC) {
        4
    } else if starts_with(bytes, SAVE_V3_MAGIC) {
        3
    } else if starts_with(bytes, SAVE_LEGACY_MAGIC) {
        2
    } else {
        return Err(SaveFormatError { path: "save".to_string(), message: "unsupported unified save signature/version".to_string() });
    };
    if version >= 4 {
        let length = header_length(bytes)?;
        let start = SAVE_MAGIC.len() + 4;
        if bytes.len() < start + length {
            return Err(SaveFormatError { path: "save".to_string(), message: "truncated save header".to_string() });
        }
        let header = read_save_header_value(&crate::save_value::decode_checkpoint_value(&bytes[start..start + length])?)?;
        let value = crate::save_value::decode_checkpoint_value(&bytes[start + length..])?;
        crate::save_value::SaveReader::new(&value)
            .field("schemaVersion")?
            .literal_i64(if version == 5 { 4 } else { 3 })?;
        let image = parse_save_image(&value)?;
        if header != save_header_of(&image) {
            return Err(SaveFormatError { path: "save".to_string(), message: "save header differs from its recipe".to_string() });
        }
        return Ok(image);
    }
    let value = crate::save_value::decode_checkpoint_value(&bytes[SAVE_MAGIC.len()..])?;
    crate::save_value::SaveReader::new(&value).field("schemaVersion")?.literal_i64(version)?;
    parse_save_image(&value)
}

/// `readSaveHeader` (file slice form).
pub fn read_save_header(prefix: &[u8]) -> Result<Option<SaveHeader>, SaveFormatError> {
    if !starts_with(prefix, SAVE_MAGIC) && !starts_with(prefix, SAVE_V4_MAGIC) {
        return Ok(None);
    }
    let length = header_length(prefix)?;
    let start = SAVE_MAGIC.len() + 4;
    if prefix.len() < start + length {
        return Err(SaveFormatError { path: "save".to_string(), message: "truncated save header".to_string() });
    }
    Ok(Some(read_save_header_value(&crate::save_value::decode_checkpoint_value(&prefix[start..start + length])?)?))
}

/// `sourceActorsCheckpoint`.
pub fn source_actors_checkpoint(sources: &[(String, i64, SavedActorId)]) -> ProviderCheckpoint {
    let items: Vec<Value> = sources
        .iter()
        .map(|(provider, source_slot, actor)| {
            json!({
                "provider": provider,
                "sourceSlot": source_slot,
                "actor": {"slot": actor.slot, "generation": actor.generation},
            })
        })
        .collect();
    ProviderCheckpoint {
        provider: "world:actors".to_string(),
        schema: "world:source-slots".to_string(),
        version: 1,
        bytes: crate::save_value::encode_checkpoint_value(&Value::Array(items)).unwrap_or_default(),
    }
}

/// `readSourceActorsCheckpoint`.
pub fn read_source_actors_checkpoint(
    checkpoint: &ProviderCheckpoint,
) -> Result<Vec<(String, i64, SavedActorId)>, SaveFormatError> {
    if checkpoint.provider != "world:actors"
        || checkpoint.schema != "world:source-slots"
        || checkpoint.version != 1
    {
        return Err(SaveFormatError { path: "source-slots".to_string(), message: "unsupported source actor checkpoint".to_string() });
    }
    let value = crate::save_value::decode_checkpoint_value(&checkpoint.bytes)?;
    let reader = crate::save_value::SaveReader::new(&value);
    reader.list(|entry| {
        Ok((
            crate::save_value::namespaced(&entry.field("provider")?)?,
            entry.field("sourceSlot")?.integer(0)?,
            crate::q1_foundation::read_saved_actor(&entry.field("actor")?)?,
        ))
    })
}

#[cfg(test)]
mod framing_tests {
    use super::*;
    use serde_json::json;

    fn sample_image() -> SaveImage {
        let value = json!({
            "schemaVersion": 4,
            "nextEventSequence": 7,
            "actors": [{
                "slot": 0, "generation": 1,
                "lifetime": {"kind": "active", "owner": "q1:logic", "definition": "q1:monster_ogre"},
            }],
            "providers": [],
            "recipe": {
                "map": {
                    "geometry": {"requestedPath": "maps/e1m1.bsp"},
                    "entities": {"content": "q1:id1:base:1"},
                },
                "mods": [],
            },
        });
        parse_save_image(&value).unwrap()
    }

    #[test]
    fn image_framing_round_trip() {
        let image = sample_image();
        let bytes = encode_save_image(&image).unwrap();
        assert!(bytes.starts_with(SAVE_MAGIC));
        let header = read_save_header(&bytes).unwrap().unwrap();
        assert_eq!(header.map, "maps/e1m1.bsp");
        assert_eq!(header.content, "q1:id1:base:1");
        let decoded = decode_save_image(&bytes).unwrap();
        assert_eq!(decoded.raw, image.raw);
        assert!(decode_save_image(b"QTSAVE5\n").is_err());
    }

    #[test]
    fn source_actor_checkpoint_round_trip() {
        let sources = vec![(
            "world:spots".to_string(),
            3,
            SavedActorId { slot: 1, generation: 2 },
        )];
        let checkpoint = source_actors_checkpoint(&sources);
        let decoded = read_source_actors_checkpoint(&checkpoint).unwrap();
        assert_eq!(decoded, sources);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_v4_image() {
        let value = json!({
            "schemaVersion": 4,
            "nextEventSequence": 7,
            "actors": [{
                "slot": 0, "generation": 1,
                "lifetime": {"kind": "active", "owner": "q1:logic", "definition": "q1:monster_ogre"},
            }],
            "providers": [],
        });
        let image = parse_save_image(&value).unwrap();
        assert_eq!(image.schema_version, 4);
        assert_eq!(image.next_event_sequence, 7);
        assert_eq!(image.actors.len(), 1);
        assert_eq!(image.legacy_armor_layout, false);
    }

    #[test]
    fn migrates_v2_armor_layout() {
        let value = json!({"schemaVersion": 2, "actors": []});
        let image = parse_save_image(&value).unwrap();
        assert!(image.legacy_armor_layout);
    }

    #[test]
    fn rejects_unknown_version() {
        let value = json!({"schemaVersion": 9});
        assert!(parse_save_image(&value).is_err());
    }

    #[test]
    fn save_policy_refuses_network() {
        let policy = SavePolicyInput {
            has_world: true,
            is_network_game: true,
            is_deathmatch: false,
            is_intermission: false,
            has_players: true,
            player_alive: true,
            is_q3: false,
            is_server_admin: false,
        };
        assert!(save_allowed(&policy).is_err());
    }
}

/// `savedActorId`: actor identity projection (already a `SavedActorId`).
pub fn saved_actor_id(slot: i64, generation: i64) -> SavedActorId {
    SavedActorId { slot, generation }
}

/// `readSavedBody` in `src/persistence/save-image.ts`.
pub fn read_saved_body(reader: &SaveReader<'_>) -> Result<SavedBodyState, SaveFormatError> {
    Ok(SavedBodyState {
        origin: crate::save_profiles::read_vector(&reader.field("origin")?)?,
        angles: crate::save_profiles::read_vector(&reader.field("angles")?)?,
        velocity: crate::save_profiles::read_vector(&reader.field("velocity")?)?,
        bounds: crate::save_profiles::read_bounds(&reader.field("bounds")?)?,
        ground: reader
            .field("ground")?
            .nullable(|item| crate::q1_foundation::read_saved_actor(&item))?,
    })
}

/// `readSavedBodyAttachment` in `src/persistence/save-image.ts`.
pub fn read_saved_body_attachment(
    reader: &SaveReader<'_>,
) -> Result<SavedBodyAttachment, SaveFormatError> {
    let follow = reader.field("follow")?;
    let kind = follow.field("kind")?.choice(&["translation", "center", "bounds-min"])?;
    let offset = if kind == "center" {
        None
    } else {
        Some(crate::save_profiles::read_vector(&follow.field("offset")?)?)
    };
    let follow = match kind.as_str() {
        "center" => SavedBodyFollow::Center,
        "translation" => SavedBodyFollow::Translation(offset.unwrap()),
        _ => SavedBodyFollow::BoundsMin(offset.unwrap()),
    };
    Ok(SavedBodyAttachment {
        anchor: crate::q1_foundation::read_saved_actor(&reader.field("anchor")?)?,
        follow,
    })
}

#[cfg(test)]
mod saved_body_tests {
    use super::*;

    #[test]
    fn reads_body_and_attachment() {
        let value = serde_json::json!({
            "origin": {"x": 1.0, "y": 2.0, "z": 3.0},
            "angles": {"x": 0.0, "y": 90.0, "z": 0.0},
            "velocity": {"x": 0.0, "y": 0.0, "z": -100.0},
            "bounds": {"min": {"x": -8.0, "y": -8.0, "z": -20.0}, "max": {"x": 8.0, "y": 8.0, "z": 24.0}},
            "ground": {"slot": 5, "generation": 1},
        });
        let body = read_saved_body(&SaveReader::with_path(&value, "body")).unwrap();
        assert_eq!(body.origin, (1.0, 2.0, 3.0));
        assert_eq!(body.velocity, (0.0, 0.0, -100.0));
        assert_eq!(body.ground, Some(SavedActorId { slot: 5, generation: 1 }));
        let attach_value = serde_json::json!({
            "anchor": {"slot": 2, "generation": 0},
            "follow": {"kind": "translation", "offset": {"x": 0.0, "y": 0.0, "z": 4.0}},
        });
        let attach = read_saved_body_attachment(&SaveReader::with_path(&attach_value, "attach")).unwrap();
        assert_eq!(attach.anchor.slot, 2);
        assert_eq!(attach.follow, SavedBodyFollow::Translation((0.0, 0.0, 4.0)));
        let center_value = serde_json::json!({
            "anchor": {"slot": 2, "generation": 0},
            "follow": {"kind": "center"},
        });
        let center = read_saved_body_attachment(&SaveReader::with_path(&center_value, "attach")).unwrap();
        assert_eq!(center.follow, SavedBodyFollow::Center);
        assert_eq!(saved_actor_id(7, 1), SavedActorId { slot: 7, generation: 1 });
    }

    #[test]
    fn duplicate_actor_and_provider_checks() {
        let mut image = SaveImage {
            schema_version: 1,
            legacy_armor_layout: false,
            next_event_sequence: 0,
            actors: Vec::new(),
            providers: Vec::new(),
            bodies: Vec::new(),
            combat: Vec::new(),
            inventories: Vec::new(),
            thinks: Vec::new(),
            raw: serde_json::json!({}),
        };
        image.combat.push(CombatCheckpoint {
            actor: SavedActorId { slot: 1, generation: 1 },
        });
        image.combat.push(CombatCheckpoint {
            actor: SavedActorId { slot: 1, generation: 1 },
        });
        assert!(check_duplicate_actor_states(&image).is_err());
        image.combat.pop();
        assert!(check_duplicate_actor_states(&image).is_ok());
        image.providers.push(ProviderCheckpoint {
            provider: "world:actors".to_string(),
            schema: "x".to_string(),
            version: 1,
            bytes: Vec::new(),
        });
        image.providers.push(ProviderCheckpoint {
            provider: "world:actors".to_string(),
            schema: "x".to_string(),
            version: 1,
            bytes: Vec::new(),
        });
        assert!(check_duplicate_providers(&image).is_err());
    }

    #[test]
    fn simulation_provider_checkpoint_lookup() {
        let providers = vec![ProviderCheckpoint {
            provider: "world:actors".to_string(),
            schema: "world:source-slots".to_string(),
            version: 1,
            bytes: Vec::new(),
        }];
        assert!(simulation_provider_checkpoint(&providers, "world:source-slots").is_ok());
        assert!(simulation_provider_checkpoint(&providers, "world:source-items").is_err());
        let mut wrong = providers.clone();
        wrong[0].provider = "world:gameplay".to_string();
        assert!(simulation_provider_checkpoint(&wrong, "world:source-slots").is_err());
        let mut dup = providers.clone();
        dup.push(providers[0].clone());
        assert!(simulation_provider_checkpoint(&dup, "world:source-slots").is_err());
    }
}
