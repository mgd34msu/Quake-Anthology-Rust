// NEEDS-LIB-REGISTRATION: pub mod save_image_schema; in crates/quake-persistence/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Remaining SaveImage schema codecs (`save-image.ts`).
//!
//! The lightweight `crate::save_image::SaveImage` tables (actors /
//! providers / link-count bodies / combat actors / inventory counts
//! / thinks) are what the migration path needs; this module ports
//! the remaining `parseSaveImage` legs the subset left as stubs:
//!
//! * `clocks` — `readTime` rows,
//! * `random` — `readRandom` rows,
//! * `configurations` — per-actor provider choices,
//! * `thinks` — full rows (`due`, `provider`, `executionProvider`),
//! * `guests` — `readGuest` checkpoints.
//!
//! They decode from the same `SaveReader` envelope the subset uses
//! and mirror `src/persistence/save-image.ts` `parseSaveImage`
//! field-for-field. No FFI or filesystem access is involved.

use serde_json::Value;

use crate::recipe::{CharacterSelection, ProviderReference};
use quake_contracts::numeric::RandomState;
use quake_contracts::time::SourceTime;

use crate::execution::read_guest;
use crate::execution::GuestCheckpoint;
use crate::q1_foundation::read_saved_actor;
use crate::recipe::{read_character, read_provider};
use crate::save_image::SavedActorId;
use crate::save_profiles::{read_random, read_time};
use crate::save_value::{namespaced, SaveFormatError, SaveReader};

/// One `SaveImage.clocks` row.
#[derive(Clone, Debug, PartialEq)]
pub struct ClockEntry {
    pub provider: String,
    pub time: SourceTime,
}

/// One `SaveImage.random` row.
#[derive(Clone, Debug, PartialEq)]
pub struct RandomEntry {
    pub provider: String,
    pub state: RandomState,
}

/// One `SaveImage.configurations` row.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigurationEntry {
    pub actor: SavedActorId,
    pub movement: ProviderReference,
    pub character: CharacterSelection,
    pub weapons: Vec<ProviderReference>,
    pub inventory: ProviderReference,
}

/// One full `SaveImage.thinks` row.
#[derive(Clone, Debug, PartialEq)]
pub struct ThinkEntryFull {
    pub execution_provider: Option<String>,
    pub actor: SavedActorId,
    pub callback: String,
    pub due: SourceTime,
    pub boundary: String,
    pub provider: String,
    pub sequence: i64,
}

/// `clocks: list(entry => ({ provider: namespaced(...), time: readTime(...) }))`
pub fn parse_clocks(value: &Value) -> Result<Vec<ClockEntry>, SaveFormatError> {
    SaveReader::with_path(value, "save.clocks").list(|entry| {
        Ok(ClockEntry {
            provider: namespaced(&entry.field("provider")?)?,
            time: read_time(&entry.field("time")?)?,
        })
    })
}

/// `random: list(entry => ({ provider: namespaced(...), state: readRandom(...) }))`
pub fn parse_random(value: &Value) -> Result<Vec<RandomEntry>, SaveFormatError> {
    SaveReader::with_path(value, "save.random").list(|entry| {
        Ok(RandomEntry {
            provider: namespaced(&entry.field("provider")?)?,
            state: read_random(&entry.field("state")?)?,
        })
    })
}

/// `configurations` leg of `parseSaveImage`.
pub fn parse_configurations(
    value: &Value,
) -> Result<Vec<ConfigurationEntry>, SaveFormatError> {
    SaveReader::with_path(value, "save.configurations").list(|entry| {
        Ok(ConfigurationEntry {
            actor: read_saved_actor(&entry.field("actor")?)?,
            movement: read_provider(&entry.field("movement")?)?,
            character: read_character(&entry.field("character")?)?,
            weapons: entry.field("weapons")?.list(|weapon| read_provider(&weapon))?,
            inventory: read_provider(&entry.field("inventory")?)?,
        })
    })
}

fn read_execution_provider(reader: &SaveReader<'_>) -> Result<Option<String>, SaveFormatError> {
    match reader.field("executionProvider") {
        Ok(field) => {
            if field.raw().is_none() {
                Ok(None)
            } else if field.raw() == Some(&Value::Null) {
                Ok(None)
            } else {
                Ok(Some(namespaced(&field)?))
            }
        }
        Err(_) => Ok(None),
    }
}

/// Full `thinks` leg of `parseSaveImage` (adds `due` / `provider` /
/// `executionProvider` over the subset `ThinkCheckpoint`).
pub fn parse_thinks_full(value: &Value) -> Result<Vec<ThinkEntryFull>, SaveFormatError> {
    SaveReader::with_path(value, "save.thinks").list(|entry| {
        Ok(ThinkEntryFull {
            execution_provider: read_execution_provider(&entry)?,
            actor: read_saved_actor(&entry.field("actor")?)?,
            callback: namespaced(&entry.field("callback")?)?,
            due: read_time(&entry.field("due")?)?,
            boundary: entry
                .field("boundary")?
                .choice(&["before-physics", "during-physics", "after-physics"])?,
            provider: namespaced(&entry.field("provider")?)?,
            sequence: entry.field("sequence")?.integer(0)?,
        })
    })
}

/// `guests` leg of `parseSaveImage` (`readGuest`).
pub fn parse_guests(value: &Value) -> Result<Vec<GuestCheckpoint>, SaveFormatError> {
    SaveReader::with_path(value, "save.guests").list(|entry| read_guest(&entry))
}

/// Consumes the remaining legs in one validated pass over a
/// `SaveImage` Value, returning them as a tuple. Helpful for
/// callers that already hold the envelope and want everything the
/// subset left out.
#[derive(Clone, Debug)]
pub struct RemainingSchemaTables {
    pub clocks: Vec<ClockEntry>,
    pub random: Vec<RandomEntry>,
    pub configurations: Vec<ConfigurationEntry>,
    pub thinks: Vec<ThinkEntryFull>,
    pub guests: Vec<GuestCheckpoint>,
}

/// Decodes every remaining leg at once from a `SaveImage` value.
/// Each leg is optional in the envelope; a missing leg decodes to
/// the empty list, matching `parseSaveImage` list defaults.
pub fn parse_remaining_tables(
    value: &Value,
) -> Result<RemainingSchemaTables, SaveFormatError> {
    let reader = SaveReader::with_path(value, "save");
    let clocks = match reader.field("clocks") {
        Ok(field) => field.list(|entry| {
            Ok(ClockEntry {
                provider: namespaced(&entry.field("provider")?)?,
                time: read_time(&entry.field("time")?)?,
            })
        })?,
        Err(_) => Vec::new(),
    };
    let random = match reader.field("random") {
        Ok(field) => field.list(|entry| {
            Ok(RandomEntry {
                provider: namespaced(&entry.field("provider")?)?,
                state: read_random(&entry.field("state")?)?,
            })
        })?,
        Err(_) => Vec::new(),
    };
    let configurations = match reader.field("configurations") {
        Ok(field) => field.list(|entry| {
            Ok(ConfigurationEntry {
                actor: read_saved_actor(&entry.field("actor")?)?,
                movement: read_provider(&entry.field("movement")?)?,
                character: read_character(&entry.field("character")?)?,
                weapons: entry.field("weapons")?.list(|w| read_provider(&w))?,
                inventory: read_provider(&entry.field("inventory")?)?,
            })
        })?,
        Err(_) => Vec::new(),
    };
    let thinks = match reader.field("thinks") {
        Ok(field) => field.list(|entry| {
            Ok(ThinkEntryFull {
                execution_provider: read_execution_provider(&entry)?,
                actor: read_saved_actor(&entry.field("actor")?)?,
                callback: namespaced(&entry.field("callback")?)?,
                due: read_time(&entry.field("due")?)?,
                boundary: entry
                    .field("boundary")?
                    .choice(&["before-physics", "during-physics", "after-physics"])?,
                provider: namespaced(&entry.field("provider")?)?,
                sequence: entry.field("sequence")?.integer(0)?,
            })
        })?,
        Err(_) => Vec::new(),
    };
    let guests = match reader.field("guests") {
        Ok(field) => field.list(|entry| read_guest(&entry))?,
        Err(_) => Vec::new(),
    };
    Ok(RemainingSchemaTables {
        clocks,
        random,
        configurations,
        thinks,
        guests,
    })
}
