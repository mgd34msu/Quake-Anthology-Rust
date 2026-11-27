// SPDX-License-Identifier: GPL-2.0-or-later
//! Simulation save readers.
//! Port of `simulationSaveReader` / `savedSimulationSettings` /
//! `nativeQ2SavedClients` from `app/bootstrap/simulation/save.ts`.

#[allow(unused_imports)]
use crate::q3_guest_runtime::GuestClient;
use crate::save_image::ProviderCheckpoint;
use crate::save_value::{decode_checkpoint_value, SaveFormatError, SaveReader};

/// `simulationSaveReader`: the decoded `world:simulation` value.
pub fn simulation_save_value(
    providers: &[ProviderCheckpoint],
) -> Result<serde_json::Value, SaveFormatError> {
    let record = crate::save_image::simulation_provider_checkpoint(providers, "world:simulation")?;
    decode_checkpoint_value(&record.bytes)
}

/// One native saved client row.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeSavedClient {
    pub client_slot: i64,
    pub phase: String,
    pub userinfo: String,
}

/// `nativeQ2SavedClients` rows (duplicate-slot rejection).
pub fn read_native_clients(
    reader: &SaveReader<'_>,
) -> Result<Vec<NativeSavedClient>, SaveFormatError> {
    let clients = reader.field("nativeClients")?.list(|value| {
        Ok(NativeSavedClient {
            client_slot: value.field("clientSlot")?.integer(0)?,
            phase: value.field("phase")?.choice(&["connected", "active"])?,
            userinfo: value.field("userinfo")?.string()?,
        })
    })?;
    let mut slots = std::collections::HashSet::new();
    for client in &clients {
        if !slots.insert(client.client_slot) {
            return Err(SaveFormatError {
                path: "nativeClients".to_string(),
                message: "Duplicate native saved client slot".to_string(),
            });
        }
    }
    Ok(clients)
}

/// `savedSimulationSettings` settings core.
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationSettings {
    pub skill: i64,
    pub mode: String,
    pub max_clients: i64,
    pub seed: i64,
    pub initial_spawn_point: String,
    pub start_items: String,
    pub host_milliseconds: f64,
}

/// Simulation settings rows.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSimulationSettings {
    pub settings: SimulationSettings,
    pub client_slots: Vec<i64>,
}

/// `savedSimulationSettings` with a resolved guest/client source.
pub fn saved_simulation_settings(
    _providers: &[ProviderCheckpoint],
    reader: &SaveReader<'_>,
    client_slots: Vec<i64>,
) -> Result<SavedSimulationSettings, SaveFormatError> {
    let settings = reader.field("settings")?;
    Ok(SavedSimulationSettings {
        settings: SimulationSettings {
            skill: settings.field("skill")?.integer(0)?,
            mode: settings
                .field("mode")?
                .choice(&["singleplayer", "coop", "deathmatch"])?,
            max_clients: settings.field("maxClients")?.integer(1)?,
            seed: settings.field("seed")?.integer(0)?,
            initial_spawn_point: {
                let field = settings.field("initialSpawnPoint")?;
                if field.raw().is_none() {
                    String::new()
                } else {
                    field.string()?
                }
            },
            start_items: {
                let field = settings.field("startItems")?;
                if field.raw().is_none() {
                    String::new()
                } else {
                    field.string()?
                }
            },
            host_milliseconds: reader.field("hostMilliseconds")?.finite()?,
        },
        client_slots,
    })
}

/// Client slots from `players` rows (`clientSlot` integers).
pub fn player_client_slots(reader: &SaveReader<'_>) -> Result<Vec<i64>, SaveFormatError> {
    reader
        .field("players")?
        .list(|value| value.field("clientSlot")?.integer(0))
}

/// Client slots from Q3 guest clients.
pub fn q3_guest_client_slots(clients: &[GuestClient]) -> Vec<i64> {
    clients.iter().map(|client| client.slot).collect()
}
