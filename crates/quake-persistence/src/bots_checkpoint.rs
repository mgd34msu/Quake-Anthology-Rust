// SPDX-License-Identifier: GPL-2.0-or-later
//! Application bots checkpoints.
//! Port of `decodeApplicationBotsCheckpoint` from
//! `src/app/bootstrap/simulation/bots.ts`, the
//! `savedBotCheckpoint` validation in
//! `src/app/bootstrap/simulation/save.ts`, the persisted validation
//! halves of `ApplicationBots::restoreOrchestration` / `restoreCheckpoint`
//! (`decodeBotTransport`, `RestoredBotReliableCommands`, observation
//! authority, projection/knowledge null-consistency), and the
//! navigation-distance, bot-log resume-position and `applicationBotLog`
//! stream helpers from the same `bots.ts`. The live service layer
//! (`ApplicationBots`, `SimulationBotServices`, `ApplicationBotService`,
//! `ApplicationBotsOptions`, `botAdmissionError`) depends on
//! engine/session/director types outside this crate and is not modeled
//! here.

use std::collections::HashSet;

use serde_json::Value;

use crate::q1_foundation::read_saved_actor;
use crate::save_image::{SaveImage, SavedActorId};
use crate::save_value::{decode_checkpoint_value, SaveFormatError, SaveReader};

/// `MAX_RELIABLE_COMMANDS` from `src/network/q3/reliable.ts`
/// (0x40; the ring is indexed with `sequence & 63`).
pub const MAX_RELIABLE_COMMANDS: usize = 64;
/// Max reliable command text length (`storedText` truncates at 1023).
pub const MAX_RELIABLE_TEXT_LENGTH: usize = 1023;
/// `MAX_WEAPON_STATES` from `src/bots/behavior/library/weapons.ts`.
pub const MAX_WEAPON_STATES: usize = 64;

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

/// TS `ApplicationBotTransportCheckpoint` name for [`BotTransportCheckpoint`].
pub type ApplicationBotTransportCheckpoint = BotTransportCheckpoint;
/// TS `ApplicationBotsCheckpoint` name for [`DecodedApplicationBotsCheckpoint`].
/// Rust keeps every opaque part as `Value`, so the TS typed/unknown split
/// has no separate representation here.
pub type ApplicationBotsCheckpoint = DecodedApplicationBotsCheckpoint;

fn raw_value(reader: &SaveReader<'_>) -> Result<Value, SaveFormatError> {
    Ok(reader.raw().cloned().unwrap_or(Value::Null))
}

/// `decodeApplicationBotsCheckpoint`.
pub fn decode_application_bots_checkpoint(
    value: &Value,
) -> Result<DecodedApplicationBotsCheckpoint, SaveFormatError> {
    let reader = SaveReader::with_path(value, "application.bots");
    Ok(DecodedApplicationBotsCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        transport: decode_bot_transport(&raw_value(&reader.field("transport")?)?)?,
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

/// `decodeBotTransport`.
pub fn decode_bot_transport(value: &Value) -> Result<BotTransportCheckpoint, SaveFormatError> {
    let reader = SaveReader::with_path(value, "application.bots.transport");
    Ok(BotTransportCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        elapsed_milliseconds: reader.field("elapsedMilliseconds")?.finite()?,
        connections: reader.field("connections")?.list(|entry| {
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
        snapshots: reader.field("snapshots")?.list(|entry| {
            Ok(BotTransportSnapshot {
                client: entry.field("client")?.integer(0)?,
                entities: entry.field("entities")?.list(|entity| entity.integer(0))?,
            })
        })?,
    })
}

/// `RestoredBotReliableCommands` constructor validation.
pub fn validate_restored_bot_reliable(image: &BotReliableCommands) -> Result<(), SaveFormatError> {
    let valid_ring = (0..=0x7fff_ffff).contains(&image.sequence)
        && (-0x8000_0000_i64..=0x7fff_ffff).contains(&image.acknowledge)
        && image.slots.len() == MAX_RELIABLE_COMMANDS;
    if !valid_ring {
        return Err(SaveFormatError {
            path: "application.bots.transport".to_string(),
            message: "Invalid saved bot reliable command ring".to_string(),
        });
    }
    for text in &image.slots {
        // JS `text.length` counts UTF-16 code units.
        if text.encode_utf16().count() > MAX_RELIABLE_TEXT_LENGTH || text.contains('\0') {
            return Err(SaveFormatError {
                path: "application.bots.transport".to_string(),
                message: "Invalid saved bot reliable command text".to_string(),
            });
        }
    }
    Ok(())
}

/// Structural half of `ApplicationBots::restoreOrchestration`: the checks
/// over the decoded image that do not need a live session client, actor
/// registry, or game entity count beyond `entity_count`.
pub fn validate_bot_transport_restore(
    image: &BotTransportCheckpoint,
    entity_count: i64,
) -> Result<(), SaveFormatError> {
    if image.version != 1
        || !image.elapsed_milliseconds.is_finite()
        || image.elapsed_milliseconds < 0.0
    {
        return Err(SaveFormatError {
            path: "application.bots.transport".to_string(),
            message: "Invalid bot transport restoration".to_string(),
        });
    }
    let mut clients = HashSet::new();
    let mut actors = HashSet::new();
    for connection in &image.connections {
        if !clients.insert(connection.client.slot)
            || !actors.insert((connection.actor.slot, connection.actor.generation))
        {
            return Err(SaveFormatError {
                path: "application.bots.transport".to_string(),
                message: "Invalid saved bot transport binding".to_string(),
            });
        }
        validate_restored_bot_reliable(&connection.reliable)?;
    }
    let mut snapshots = HashSet::new();
    for snapshot in &image.snapshots {
        if !clients.contains(&snapshot.client)
            || !snapshots.insert(snapshot.client)
            || snapshot
                .entities
                .iter()
                .any(|&entity| entity < 0 || entity >= entity_count)
        {
            return Err(SaveFormatError {
                path: "application.bots.transport".to_string(),
                message: "Invalid saved bot entity snapshot".to_string(),
            });
        }
    }
    Ok(())
}

/// Observation-authority half of `ApplicationBots::restoreCheckpoint`.
///
/// `expected` carries the resolved authority actor for each restored
/// observation number: the native ownership record's actor, or the legacy
/// shared-world lookup. `legacy` is true when the shared-world projection
/// replaces the native Q3 source, where numbers `>= 64` are invalid.
/// Checks follow the TS order: duplicate numbers and the legacy bound,
/// per-entry authority match, then completeness against `expected`.
pub fn validate_bot_observation_authority(
    observations: &[BotObservation],
    expected: &[(i64, SavedActorId)],
    legacy: bool,
) -> Result<(), SaveFormatError> {
    let mut numbers = HashSet::new();
    for observation in observations {
        if !numbers.insert(observation.number) || (legacy && observation.number >= 64) {
            return Err(SaveFormatError {
                path: "application.bots".to_string(),
                message: "Invalid saved bot observation authority".to_string(),
            });
        }
        let current = expected
            .iter()
            .find(|(number, _)| *number == observation.number)
            .map(|(_, actor)| actor);
        if current != Some(&observation.actor) {
            return Err(SaveFormatError {
                path: "application.bots".to_string(),
                message: "Saved bot observation authority differs from restored source".to_string(),
            });
        }
    }
    if observations.len() != expected.len() {
        return Err(SaveFormatError {
            path: "application.bots".to_string(),
            message: "Saved bot observation authority is incomplete".to_string(),
        });
    }
    Ok(())
}

/// Selected-source consistency checks from
/// `ApplicationBots::restoreCheckpoint`: the saved shared-world projection
/// and arsenal knowledge parts must be present exactly when the restoring
/// source provides them.
pub fn validate_bot_checkpoint_projection(
    image: &DecodedApplicationBotsCheckpoint,
    has_shared_world: bool,
    has_knowledge: bool,
) -> Result<(), SaveFormatError> {
    if image.shared_world.is_null() == has_shared_world {
        return Err(SaveFormatError {
            path: "application.bots".to_string(),
            message: "Saved bot world projection differs from selected source".to_string(),
        });
    }
    if image.knowledge.is_null() == has_knowledge {
        return Err(SaveFormatError {
            path: "application.bots".to_string(),
            message: "Saved bot arsenal knowledge differs from selected source".to_string(),
        });
    }
    Ok(())
}

/// `!Number.isInteger(handle) || handle < 0 || handle > MAX_WEAPON_STATES`
/// from `ApplicationBots::restoreCheckpoint` (the reader already guarantees
/// integers, so only the range is checked here).
pub fn is_valid_knowledge_weapon_handle(handle: i64) -> bool {
    (0..=MAX_WEAPON_STATES as i64).contains(&handle)
}

/// Squared path length from `SimulationBotServices::navigation`: the sum of
/// `Math.hypot` between consecutive route points, squared.
pub fn bot_navigation_path_distance_squared(points: &[(f64, f64, f64)]) -> f64 {
    let mut distance = 0.0;
    let mut previous: Option<(f64, f64, f64)> = None;
    for &(x, y, z) in points {
        if let Some((px, py, pz)) = previous {
            distance += ((x - px).powi(2) + (y - py).powi(2) + (z - pz).powi(2)).sqrt();
        }
        previous = Some((x, y, z));
    }
    distance * distance
}

/// `join(homedir(), ".local", "state", "quake-typescript", "bots")`.
/// Returns `None` when the home directory is unavailable.
pub fn application_bot_log_dir() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        std::path::PathBuf::from(home)
            .join(".local")
            .join("state")
            .join("quake-typescript")
            .join("bots"),
    )
}

/// `join(log dir, basename(filename))` with POSIX `basename` semantics.
pub fn application_bot_log_path(filename: &str) -> Option<std::path::PathBuf> {
    let trimmed = filename.trim_end_matches('/');
    let base = trimmed.rsplit('/').next().unwrap_or(trimmed);
    if base.is_empty() || base == "." || base == ".." {
        return None;
    }
    Some(application_bot_log_dir()?.join(base))
}

/// `Number.isSafeInteger(position) && position >= 0 && position <= file size`
/// from `applicationBotLog` resume (Rust `i64` is always a safe integer).
pub fn valid_bot_log_resume_position(position: i64, file_size: u64) -> bool {
    position >= 0 && (position as u64) <= file_size
}

fn bot_log_io_error(error: std::io::Error) -> SaveFormatError {
    SaveFormatError {
        path: "application.bots.log".to_string(),
        message: error.to_string(),
    }
}

/// `applicationBotLog`'s stream: synchronous positioned writes under the
/// bot log directory, with the current position checkpointed for restore.
pub struct ApplicationBotLog {
    file: std::fs::File,
    position: u64,
}

/// `openApplicationBotLog`: create the log directory, then open the
/// basename file (truncate) under [`application_bot_log_dir`].
pub fn open_application_bot_log(filename: &str) -> Result<ApplicationBotLog, SaveFormatError> {
    application_bot_log(filename, None)
}

/// `resumeApplicationBotLog`: reopen the retained file at `position` in
/// read/write mode without truncation.
pub fn resume_application_bot_log(
    filename: &str,
    position: i64,
) -> Result<ApplicationBotLog, SaveFormatError> {
    application_bot_log(filename, Some(position))
}

fn application_bot_log(
    filename: &str,
    resume_position: Option<i64>,
) -> Result<ApplicationBotLog, SaveFormatError> {
    if let Some(position) = resume_position {
        if position < 0 {
            return Err(SaveFormatError {
                path: "application.bots.log".to_string(),
                message: "Invalid saved bot log position".to_string(),
            });
        }
    }
    let dir = application_bot_log_dir().ok_or_else(|| SaveFormatError {
        path: "application.bots.log".to_string(),
        message: "Bot log home directory is unavailable".to_string(),
    })?;
    let path = application_bot_log_path(filename).ok_or_else(|| SaveFormatError {
        path: "application.bots.log".to_string(),
        message: "Invalid bot log filename".to_string(),
    })?;
    let mut options = std::fs::OpenOptions::new();
    match resume_position {
        None => {
            std::fs::create_dir_all(&dir).map_err(bot_log_io_error)?;
            options.write(true).create(true).truncate(true);
        }
        Some(_) => {
            options.read(true).write(true);
        }
    }
    let file = options.open(&path).map_err(bot_log_io_error)?;
    let position = resume_position.unwrap_or(0) as u64;
    if let Some(resume) = resume_position {
        let size = file.metadata().map_err(bot_log_io_error)?.len();
        if size < resume as u64 {
            return Err(SaveFormatError {
                path: "application.bots.log".to_string(),
                message: "Saved bot log position exceeds retained file".to_string(),
            });
        }
    }
    Ok(ApplicationBotLog { file, position })
}

impl ApplicationBotLog {
    /// `checkpoint`: the current byte position for restore.
    pub fn checkpoint(&self) -> i64 {
        self.position as i64
    }

    /// `write`: positioned writes until `bytes` is fully consumed.
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), SaveFormatError> {
        use std::io::{Seek, SeekFrom, Write};
        let mut offset = 0;
        while offset < bytes.len() {
            self.file
                .seek(SeekFrom::Start(self.position))
                .map_err(bot_log_io_error)?;
            let written = self
                .file
                .write(&bytes[offset..])
                .map_err(bot_log_io_error)?;
            if written == 0 {
                return Err(SaveFormatError {
                    path: "application.bots.log".to_string(),
                    message: "Bot log write made no progress".to_string(),
                });
            }
            offset += written;
            self.position += written as u64;
        }
        Ok(())
    }

    /// `flush`: writes are synchronous and need no durability barrier.
    pub fn flush(&self) -> Result<(), SaveFormatError> {
        Ok(())
    }

    /// `close`: drops the file handle.
    pub fn close(self) -> Result<(), SaveFormatError> {
        Ok(())
    }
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
        if player.1.slot != connection.actor.slot
            || player.1.generation != connection.actor.generation
        {
            return Err(SaveFormatError {
                path: "world:bots".to_string(),
                message: "Saved bot connection does not own its shared player".to_string(),
            });
        }
    }
    Ok(Some(bots))
}
