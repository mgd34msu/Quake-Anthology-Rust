// SPDX-License-Identifier: GPL-2.0-or-later
//! Simulation save provider validation.
//! Port of `src/app/bootstrap/simulation/save.ts`
//! (`simulationProviderCheckpoint`, the provider/actor core of
//! `validateSimulationSave`). The recipe/clock/random/guest halves need
//! the full app session types and stay host-bound.

use std::collections::HashSet;

use crate::save_image::{ProviderCheckpoint, SavedActorId, SaveImage};
use crate::source_bytes::{
    save_provider_contract, save_provider_version_supported, validate_save_provider_owner,
    ProviderError,
};

fn entity_provider(image: &SaveImage) -> &str {
    // The save image carries the entity provider in the recipe context;
    // provider rows identify their owner.
    image
        .providers
        .iter()
        .map(|row| row.provider.as_str())
        .find(|provider| !provider.is_empty())
        .unwrap_or("")
}

fn provider_error_text(schema: &str, error: ProviderError) -> String {
    match error {
        ProviderError::UnsupportedSession => {
            format!("Unsupported session checkpoint {schema}")
        }
        ProviderError::DifferentOwner => {
            format!("Saved provider {schema} has a different owner")
        }
        ProviderError::UnsupportedVersion => {
            format!("Unsupported saved provider version {schema}")
        }
    }
}

/// Find the single provider row for `schema`, checking its owner and
/// version against the provider contract.
pub fn simulation_provider_checkpoint<'a>(
    image: &'a SaveImage,
    schema: &str,
    source: &str,
) -> Result<&'a ProviderCheckpoint, String> {
    let matches: Vec<&ProviderCheckpoint> = image
        .providers
        .iter()
        .filter(|value| value.schema == schema)
        .collect();
    let expected = save_provider_contract(schema, source)
        .map_err(|error| provider_error_text(schema, error))?;
    let missing = format!("Missing or unsupported saved provider {schema}");
    match matches.first() {
        Some(value) => {
            if matches.len() != 1
                || value.provider != expected.provider
                || !save_provider_version_supported(schema, value.version, expected.version)
            {
                Err(missing)
            } else {
                Ok(value)
            }
        }
        None => Err(missing),
    }
}

/// Provider uniqueness and owner validation plus the required
/// `world:simulation` / `world:source-slots` checkpoints.
pub fn validate_save_providers(image: &SaveImage, source: &str) -> Result<(), String> {
    let mut records = HashSet::new();
    for record in &image.providers {
        let key = format!("{}/{}", record.provider, record.schema);
        if !records.insert(key) {
            return Err(format!("Duplicate saved provider {}", record.schema));
        }
        validate_save_provider_owner(record, source)
            .map_err(|error| provider_error_text(&record.schema, error))?;
    }
    simulation_provider_checkpoint(image, "world:simulation", source)?;
    simulation_provider_checkpoint(image, "world:source-slots", source)?;
    Ok(())
}

/// The native server-game execution descriptor the gate needs
/// (`image.recipe.execution` is not carried by the `SaveImage` subset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeSaveExecution {
    pub native: bool,
    pub api_kind: String,
    pub version: i64,
    pub profile_kind: String,
}

/// Which native Q2 save the execution selects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeQ2SaveKind {
    None,
    Classic,
    Rerelease,
}

/// `nativeQ2OriginalSave` / `nativeQ2RereleaseSave` dispatch: the
/// saved-schema/execution mismatches the source throws, with the
/// decode step left to the caller.
pub fn native_q2_save_kind(
    execution: &NativeSaveExecution,
    has_classic_schema: bool,
    has_rerelease_schema: bool,
) -> Result<NativeQ2SaveKind, String> {
    if !execution.native || execution.api_kind == "q3-qagame" {
        if has_classic_schema {
            return Err("Original API 3 save has no matching native execution".to_string());
        }
        if has_rerelease_schema {
            return Err("Rerelease native save has no matching execution".to_string());
        }
        return Ok(NativeQ2SaveKind::None);
    }
    if execution.api_kind == "q2-rerelease-game" {
        if has_classic_schema {
            return Err("Classic native save has a rerelease execution".to_string());
        }
        if execution.version != 2023 || execution.profile_kind != "windows-x86-64" {
            return Err("Unsupported rerelease native save execution".to_string());
        }
        return Ok(NativeQ2SaveKind::Rerelease);
    }
    if execution.api_kind != "q2-classic-game"
        || execution.version != 3
        || execution.profile_kind != "windows-i386"
    {
        return Err("Unsupported native original-save execution".to_string());
    }
    if has_rerelease_schema {
        return Err("Rerelease native save has a classic execution".to_string());
    }
    Ok(NativeQ2SaveKind::Classic)
}

/// `Q3ArsenalRuntimeState` in `src/app/bootstrap/simulation/save.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ArsenalRuntimeState {
    pub product: String,
    pub max_health: f64,
    pub spectator: bool,
    pub persistent_powerup_tag: i64,
    pub holdable_item: i64,
    pub holdable_tag: i64,
    pub respawned: bool,
    pub use_item_held: bool,
    pub event_sequence: i64,
    pub fractional_milliseconds: f64,
    pub external_slot: String,
    pub requested_weapon: Option<i64>,
}

/// `ClientMovementOptions` in `src/app/bootstrap/simulation/save.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientMovementOptions {
    pub trace_mask: i64,
    pub fixed_msec: Option<i64>,
    pub no_footsteps: bool,
    pub gauntlet_hit: bool,
    pub debug_level: i64,
}

/// The `world:q3-runtime` checkpoint (`nativeQ3RuntimeReader`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3RuntimeCheckpoint {
    pub arsenals: Vec<(SavedActorId, Q3ArsenalRuntimeState)>,
    pub movement: Vec<(SavedActorId, Option<ClientMovementOptions>)>,
    pub last_attacks: Vec<(SavedActorId, crate::q2_foundation::Q2AttackCheckpoint)>,
}

/// `nativeQ3RuntimeReader` in `src/app/bootstrap/simulation/save.ts`.
pub fn read_q3_runtime_checkpoint(
    value: &serde_json::Value,
) -> Result<Q3RuntimeCheckpoint, crate::save_value::SaveFormatError> {
    let reader = crate::save_value::SaveReader::with_path(value, "world:q3-runtime");
    let arsenals = reader.field("arsenals")?.list(|entry| {
        let state = entry.field("state")?;
        Ok((
            crate::q1_foundation::read_saved_actor(&entry.field("actor")?)?,
            Q3ArsenalRuntimeState {
                product: state.field("product")?.choice(&["baseq3", "missionpack"])?,
                max_health: state.field("maxHealth")?.number()?,
                spectator: state.field("spectator")?.boolean()?,
                persistent_powerup_tag: state.field("persistentPowerupTag")?.integer(i64::MIN)?,
                holdable_item: state.field("holdableItem")?.integer(i64::MIN)?,
                holdable_tag: state.field("holdableTag")?.integer(i64::MIN)?,
                respawned: state.field("respawned")?.boolean()?,
                use_item_held: state.field("useItemHeld")?.boolean()?,
                event_sequence: state.field("eventSequence")?.integer(i64::MIN)?,
                fractional_milliseconds: state.field("fractionalMilliseconds")?.finite()?,
                external_slot: state
                    .field("externalSlot")?
                    .choice(&["active", "holster-requested", "dropping", "holstered", "resume-requested"])?,
                requested_weapon: state
                    .field("requestedWeapon")?
                    .nullable(|item| item.integer(i64::MIN))?,
            },
        ))
    })?;
    let movement = reader.field("movement")?.list(|entry| {
        Ok((
            crate::q1_foundation::read_saved_actor(&entry.field("actor")?)?,
            entry.field("state")?.nullable(|state| {
                Ok(ClientMovementOptions {
                    trace_mask: state.field("traceMask")?.integer(i64::MIN)?,
                    fixed_msec: state.field("fixedMsec")?.nullable(|item| item.integer(i64::MIN))?,
                    no_footsteps: state.field("noFootsteps")?.boolean()?,
                    gauntlet_hit: state.field("gauntletHit")?.boolean()?,
                    debug_level: state.field("debugLevel")?.integer(i64::MIN)?,
                })
            })?,
        ))
    } )?;
    let last_attacks = reader.field("lastAttacks")?.list(|entry| {
        Ok((
            crate::q1_foundation::read_saved_actor(&entry.field("actor")?)?,
            crate::q2_foundation::read_q2_attack_checkpoint(&entry.field("attack")?)?,
        ))
    })?;
    Ok(Q3RuntimeCheckpoint {
        arsenals,
        movement,
        last_attacks,
    })
}

/// `SavedSimulationSettings` in `src/app/bootstrap/simulation/save.ts`
/// (the world:simulation settings core; client slots come from the
/// player rows or the guest/native readers owned elsewhere).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSimulationSettings {
    pub skill: i64,
    pub mode: String,
    pub max_clients: i64,
    pub seed: i64,
    pub initial_spawn_point: String,
    pub start_items: String,
    pub host_milliseconds: f64,
    pub client_slots: Vec<i64>,
}

/// `savedSimulationSettings` over the decoded `world:simulation` value.
pub fn read_saved_simulation_settings(
    value: &serde_json::Value,
) -> Result<SavedSimulationSettings, crate::save_value::SaveFormatError> {
    let reader = crate::save_value::SaveReader::with_path(value, "world:simulation");
    let settings = reader.field("settings")?;
    let initial_spawn_point = settings
        .field("initialSpawnPoint")?
        .nullable(|item| item.string())?
        .unwrap_or_default();
    let start_items = settings
        .field("startItems")?
        .nullable(|item| item.string())?
        .unwrap_or_default();
    let client_slots = reader
        .field("players")?
        .list(|player| player.field("clientSlot")?.integer(0))?;
    let skill = settings.field("skill")?.integer(0)?;
    if skill > 3 {
        return settings.fail("expected skill 0, 1, 2, or 3");
    }
    Ok(SavedSimulationSettings {
        skill,
        mode: settings
            .field("mode")?
            .choice(&["singleplayer", "coop", "deathmatch"])?,
        max_clients: settings.field("maxClients")?.integer(1)?,
        seed: settings.field("seed")?.integer(0)?,
        initial_spawn_point,
        start_items,
        host_milliseconds: reader.field("hostMilliseconds")?.finite()?,
        client_slots,
    })
}

/// Player/guest ownership validation from `validateSimulationSave`
/// in `src/app/bootstrap/simulation/save.ts`: every player row is a
/// directly-controlled session whose client names it, and the guest
/// player (when present) is a connected guest. Runs over the decoded
/// `world:simulation` value.
pub fn validate_player_ownership(value: &serde_json::Value) -> Result<(), crate::save_value::SaveFormatError> {
    let reader = crate::save_value::SaveReader::with_path(value, "world:simulation");
    let clients = reader.field("clients")?.list(|client| {
        Ok((
            client.field("slot")?.integer(0)?,
            client.field("state")?.string()?,
            client.field("clientState")?.string()?,
            client
                .field("actor")?
                .nullable(|item| crate::q1_foundation::read_saved_actor(&item))?,
        ))
    })?;
    for player in reader.field("players")?.list(|item| Ok(item))?.iter() {
        let state = player.field("state")?.choice(&["playerDirect", "guest"])?;
        let control = player.field("control")?.integer(0)?;
        if state != "playerDirect" {
            return player.fail("saved player is not directly controlled");
        }
        let client = clients
            .iter()
            .find(|(slot, _, _, _)| *slot == control)
            .ok_or_else(|| "saved player has no control client".to_string());
        if client.is_err() {
            return player.fail("saved player has no control client");
        }
        let (_, client_state, client_state_value, actor) = client.unwrap();
        if client_state != "admitted" || client_state_value != "connected" {
            return player.fail("saved control client is not admitted guest");
        }
        let Some(actor) = actor else {
            return player.fail("saved guest has no actor");
        };
        let guest = player
            .field("guest")?
            .nullable(|item| {
                Ok((
                    item.field("slot")?.integer(0)?,
                    item.field("generation")?.integer(0)?,
                ))
            })?;
        match guest {
            Some((slot, generation)) if slot == actor.slot && generation == actor.generation => {}
            _ => return player.fail("saved control client does not name this guest"),
        }
    }
    Ok(())
}

/// `nativeQ2SavedClients` in `src/app/bootstrap/simulation/save.ts`:
/// the native client rows of `world:simulation`, slot-deduped.
pub fn read_native_q2_saved_clients(
    value: &serde_json::Value,
) -> Result<Vec<(i64, String, String)>, crate::save_value::SaveFormatError> {
    let reader = crate::save_value::SaveReader::with_path(value, "world:simulation");
    let clients = reader.field("nativeClients")?.list(|client| {
        Ok((
            client.field("clientSlot")?.integer(0)?,
            client.field("phase")?.choice(&["connected", "active"])?,
            client.field("userinfo")?.string()?,
        ))
    })?;
    let mut seen = std::collections::HashSet::new();
    for (slot, _, _) in &clients {
        if !seen.insert(*slot) {
            return Err(crate::save_value::SaveFormatError {
                path: "world:simulation.nativeClients".to_string(),
                message: "Duplicate native saved client slot".to_string(),
            });
        }
    }
    Ok(clients)
}

/// No collection (bodies, combat, inventories, thinks) may carry the
/// same actor identity twice.
pub fn validate_actor_state_uniqueness(image: &SaveImage) -> Result<(), String> {
    fn check(actors: &[&SavedActorId]) -> Result<(), String> {
        let mut seen = HashSet::new();
        for actor in actors {
            let key = format!("{}/{}", actor.slot, actor.generation);
            if !seen.insert(key) {
                return Err("Duplicate saved actor state".to_string());
            }
        }
        Ok(())
    }
    check(
        &image
            .bodies
            .iter()
            .map(|entry| &entry.actor)
            .collect::<Vec<_>>(),
    )?;
    check(
        &image
            .combat
            .iter()
            .map(|entry| &entry.actor)
            .collect::<Vec<_>>(),
    )?;
    check(
        &image
            .inventories
            .iter()
            .map(|entry| &entry.actor)
            .collect::<Vec<_>>(),
    )?;
    check(
        &image
            .thinks
            .iter()
            .map(|entry| &entry.actor)
            .collect::<Vec<_>>(),
    )?;
    Ok(())
}

#[cfg(test)]
mod simulation_save_tests {
    use super::*;

    fn image_with(providers: Vec<ProviderCheckpoint>) -> SaveImage {
        SaveImage {
            schema_version: 4,
            legacy_armor_layout: false,
            next_event_sequence: 0,
            actors: Vec::new(),
            providers,
            bodies: Vec::new(),
            combat: Vec::new(),
            inventories: Vec::new(),
            thinks: Vec::new(),
            raw: serde_json::Value::Null,
        }
    }

    fn row(provider: &str, schema: &str, version: i64) -> ProviderCheckpoint {
        ProviderCheckpoint {
            provider: provider.to_string(),
            schema: schema.to_string(),
            version,
            bytes: Vec::new(),
        }
    }

    #[test]
    fn checkpoint_lookup() {
        let image = image_with(vec![
            row("world:actors", "world:source-slots", 1),
            row("source:host", "world:simulation", 11),
        ]);
        assert_eq!(
            simulation_provider_checkpoint(&image, "world:simulation", "source:host")
                .unwrap()
                .version,
            11
        );
        assert_eq!(
            simulation_provider_checkpoint(&image, "world:source-slots", "source:host")
                .unwrap()
                .provider,
            "world:actors"
        );
        assert_eq!(
            simulation_provider_checkpoint(&image, "world:q3-runtime", "source:host").unwrap_err(),
            "Missing or unsupported saved provider world:q3-runtime"
        );
    }

    #[test]
    fn checkpoint_duplicates_and_wrong_owner() {
        let image = image_with(vec![
            row("source:host", "world:simulation", 11),
            row("source:host", "world:simulation", 11),
        ]);
        assert_eq!(
            simulation_provider_checkpoint(&image, "world:simulation", "source:host").unwrap_err(),
            "Missing or unsupported saved provider world:simulation"
        );
        assert_eq!(
            validate_save_providers(&image, "source:host").unwrap_err(),
            "Duplicate saved provider world:simulation"
        );
        let foreign = image_with(vec![row("other", "world:simulation", 11)]);
        assert_eq!(
            simulation_provider_checkpoint(&foreign, "world:simulation", "source:host").unwrap_err(),
            "Missing or unsupported saved provider world:simulation"
        );
    }

    #[test]
    fn required_checkpoints() {
        let image = image_with(vec![
            row("world:actors", "world:source-slots", 1),
            row("source:host", "world:simulation", 11),
        ]);
        assert!(validate_save_providers(&image, "source:host").is_ok());
        let incomplete = image_with(vec![row("source:host", "world:simulation", 11)]);
        assert_eq!(
            validate_save_providers(&incomplete, "source:host").unwrap_err(),
            "Missing or unsupported saved provider world:source-slots"
        );
    }

    #[test]
    fn player_ownership_validation() {
        let value = serde_json::json!({
            "clients": [{"slot": 2, "state": "admitted", "clientState": "connected", "actor": {"slot": 5, "generation": 1}}],
            "players": [{"state": "playerDirect", "control": 2, "guest": {"slot": 5, "generation": 1}}],
        });
        assert!(validate_player_ownership(&value).is_ok());
        let foreign = serde_json::json!({
            "clients": [{"slot": 2, "state": "admitted", "clientState": "connected", "actor": {"slot": 5, "generation": 1}}],
            "players": [{"state": "playerDirect", "control": 2, "guest": {"slot": 9, "generation": 1}}],
        });
        assert!(validate_player_ownership(&foreign).is_err());
        let indirect = serde_json::json!({
            "clients": [],
            "players": [{"state": "guest", "control": 2, "guest": null}],
        });
        assert!(validate_player_ownership(&indirect).is_err());
    }

    #[test]
    fn native_clients_read() {
        let value = serde_json::json!({
            "nativeClients": [{"clientSlot": 1, "phase": "active", "userinfo": "\\name\\Bot"}],
        });
        let clients = read_native_q2_saved_clients(&value).unwrap();
        assert_eq!(clients.len(), 1);
        let duplicate = serde_json::json!({
            "nativeClients": [
                {"clientSlot": 1, "phase": "active", "userinfo": "a"},
                {"clientSlot": 1, "phase": "connected", "userinfo": "b"},
            ],
        });
        let error = read_native_q2_saved_clients(&duplicate).unwrap_err();
        assert_eq!(error.message, "Duplicate native saved client slot");
    }

    #[test]
    fn saved_settings_read() {
        let value = serde_json::json!({
            "settings": {"skill": 2, "mode": "coop", "maxClients": 8, "seed": 42, "initialSpawnPoint": "start", "startItems": "shells"},
            "hostMilliseconds": 1000.5,
            "players": [{"clientSlot": 0}, {"clientSlot": 3}],
        });
        let settings = read_saved_simulation_settings(&value).unwrap();
        assert_eq!(settings.skill, 2);
        assert_eq!(settings.mode, "coop");
        assert_eq!(settings.client_slots, vec![0, 3]);
        assert_eq!(settings.initial_spawn_point, "start");
        let missing_optional = serde_json::json!({
            "settings": {"skill": 0, "mode": "singleplayer", "maxClients": 1, "seed": 0},
            "hostMilliseconds": 0.0,
            "players": [],
        });
        let settings = read_saved_simulation_settings(&missing_optional).unwrap();
        assert_eq!(settings.initial_spawn_point, "");
        assert_eq!(settings.start_items, "");
        let bad_skill = serde_json::json!({
            "settings": {"skill": 9, "mode": "coop", "maxClients": 8, "seed": 0},
            "hostMilliseconds": 0.0,
            "players": [],
        });
        assert!(read_saved_simulation_settings(&bad_skill).is_err());
    }

    #[test]
    fn q3_runtime_read() {
        let value = serde_json::json!({
            "arsenals": [{
                "actor": {"slot": 2, "generation": 1},
                "state": {
                    "product": "baseq3", "maxHealth": 100, "spectator": false,
                    "persistentPowerupTag": 0, "holdableItem": 0, "holdableTag": 0,
                    "respawned": false, "useItemHeld": true, "eventSequence": 5,
                    "fractionalMilliseconds": 0.25, "externalSlot": "active",
                    "requestedWeapon": null,
                },
            }],
            "movement": [{
                "actor": {"slot": 2, "generation": 1},
                "state": {"traceMask": 1, "fixedMsec": null, "noFootsteps": true, "gauntletHit": false, "debugLevel": 0},
            }],
            "lastAttacks": [],
        });
        let runtime = read_q3_runtime_checkpoint(&value).unwrap();
        assert_eq!(runtime.arsenals.len(), 1);
        let arsenal = &runtime.arsenals[0].1;
        assert_eq!(arsenal.product, "baseq3");
        assert_eq!(arsenal.event_sequence, 5);
        assert_eq!(arsenal.requested_weapon, None);
    }

    #[test]
    fn native_save_dispatch() {
        let classic = NativeSaveExecution {
            native: true,
            api_kind: "q2-classic-game".to_string(),
            version: 3,
            profile_kind: "windows-i386".to_string(),
        };
        assert_eq!(
            native_q2_save_kind(&classic, true, false).unwrap(),
            NativeQ2SaveKind::Classic
        );
        assert_eq!(
            native_q2_save_kind(&classic, false, false).unwrap(),
            NativeQ2SaveKind::Classic
        );
        assert_eq!(
            native_q2_save_kind(&classic, false, true).unwrap_err(),
            "Rerelease native save has a classic execution"
        );
        let rerelease = NativeSaveExecution {
            native: true,
            api_kind: "q2-rerelease-game".to_string(),
            version: 2023,
            profile_kind: "windows-x86-64".to_string(),
        };
        assert_eq!(
            native_q2_save_kind(&rerelease, false, true).unwrap(),
            NativeQ2SaveKind::Rerelease
        );
        assert_eq!(
            native_q2_save_kind(&rerelease, true, false).unwrap_err(),
            "Classic native save has a rerelease execution"
        );
        let bad_version = NativeSaveExecution {
            api_kind: "q2-rerelease-game".to_string(),
            version: 2022,
            ..rerelease.clone()
        };
        assert_eq!(
            native_q2_save_kind(&bad_version, false, true).unwrap_err(),
            "Unsupported rerelease native save execution"
        );
        let missing = NativeSaveExecution {
            native: false,
            api_kind: String::new(),
            version: 0,
            profile_kind: String::new(),
        };
        assert_eq!(
            native_q2_save_kind(&missing, false, false).unwrap(),
            NativeQ2SaveKind::None
        );
        assert_eq!(
            native_q2_save_kind(&missing, true, false).unwrap_err(),
            "Original API 3 save has no matching native execution"
        );
        assert_eq!(
            native_q2_save_kind(&missing, false, true).unwrap_err(),
            "Rerelease native save has no matching execution"
        );
        let qagame = NativeSaveExecution {
            native: true,
            api_kind: "q3-qagame".to_string(),
            version: 1,
            profile_kind: String::new(),
        };
        assert_eq!(
            native_q2_save_kind(&qagame, false, false).unwrap(),
            NativeQ2SaveKind::None
        );
    }

    #[test]
    fn actor_state_uniqueness() {
        let mut image = image_with(vec![
            row("world:actors", "world:source-slots", 1),
            row("source:host", "world:simulation", 11),
        ]);
        image.bodies.push(crate::save_image::BodyCheckpoint {
            actor: SavedActorId {
                slot: 3,
                generation: 1,
            },
            link_count: 0,
        });
        assert!(validate_actor_state_uniqueness(&image).is_ok());
        image.bodies.push(crate::save_image::BodyCheckpoint {
            actor: SavedActorId {
                slot: 3,
                generation: 1,
            },
            link_count: 0,
        });
        assert_eq!(
            validate_actor_state_uniqueness(&image).unwrap_err(),
            "Duplicate saved actor state"
        );
    }
}
