// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 guest runtime readers.
//! Port of `savedQ3GuestClients` / `q3GuestHostState` / `readGuestClients`
//! from `app/bootstrap/simulation/q3/guest-runtime.ts`.

use crate::execution::{GuestCheckpoint, GuestPrivateState};
use crate::save_image::SavedActorId;
use crate::save_value::{decode_checkpoint_value, SaveFormatError, SaveReader};

/// One saved guest client.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestClient {
    pub source_entity: i64,
    pub slot: i64,
    pub generation: i64,
    pub actor: SavedActorId,
    pub phase: String,
    pub userinfo: String,
}

/// `q3GuestHostState`.
pub fn q3_guest_host_state(
    checkpoint: &GuestCheckpoint,
) -> Result<&GuestPrivateState, SaveFormatError> {
    match checkpoint {
        GuestCheckpoint::Qvm { host_state, .. } => Ok(host_state),
        GuestCheckpoint::NativeGuest { runtime_state, .. } => Ok(runtime_state),
        _ => Err(SaveFormatError {
            path: "checkpoint".to_string(),
            message: "Q3 guest checkpoint requires a qvm or native guest".to_string(),
        }),
    }
}

/// `readGuestClients`: the clients list rows.
pub fn read_guest_clients(reader: &SaveReader<'_>) -> Result<Vec<GuestClient>, SaveFormatError> {
    reader.list(|entry| {
        let client = entry.field("client")?;
        Ok(GuestClient {
            source_entity: entry.field("sourceEntity")?.integer(0)?,
            slot: client.field("slot")?.integer(0)?,
            generation: client.field("generation")?.integer(0)?,
            actor: crate::q1_foundation::read_saved_actor(&entry.field("actor")?)?,
            phase: entry.field("phase")?.choice(&["connected", "active"])?,
            userinfo: entry.field("userinfo")?.string()?,
        })
    })
}

/// `savedQ3GuestClients`: validates version/capacity/slot uniqueness.
pub fn saved_q3_guest_clients(
    checkpoint: &GuestCheckpoint,
) -> Result<Vec<GuestClient>, SaveFormatError> {
    let host = q3_guest_host_state(checkpoint)?;
    if host.format != "q3:qagame-host" {
        return Err(SaveFormatError {
            path: "q3.guest.host".to_string(),
            message: "Unsupported Q3 guest host checkpoint format".to_string(),
        });
    }
    let value = decode_checkpoint_value(&host.bytes)?;
    let reader = SaveReader::with_path(&value, "q3.guest.host");
    reader.field("version")?.literal_i64(1)?;
    let maximum = reader.field("maxClients")?.integer(1)?;
    if maximum > 64 {
        return Err(SaveFormatError {
            path: "q3.guest.host.maxClients".to_string(),
            message: "invalid guest client capacity".to_string(),
        });
    }
    let clients_reader = reader.field("clients")?;
    let clients = read_guest_clients(&clients_reader)?;
    let mut slots = std::collections::HashSet::new();
    for entry in &clients {
        if entry.source_entity >= maximum
            || entry.source_entity != entry.slot
            || !slots.insert(entry.source_entity)
        {
            return Err(SaveFormatError {
                path: "q3.guest.host.clients".to_string(),
                message: "invalid or duplicate source client slot".to_string(),
            });
        }
    }
    Ok(clients)
}
