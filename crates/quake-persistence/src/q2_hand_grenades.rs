// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 hand grenade checkpoints.
//! Port of `src/persistence/q2-hand-grenades.ts`
//! (`readHandGrenadesCheckpoint`, `encodeHandGrenadesCheckpoint`,
//! `decodeHandGrenadesCheckpoint`).

use crate::q1_foundation::read_saved_actor;
use crate::save_image::SavedActorId;
use crate::save_value::{
    decode_checkpoint_value, encode_checkpoint_value, SaveFormatError, SaveReader,
};
use quake_content::q2_hand_grenade::{HandAction, HandGrenadeLoadout};

fn read_loadout(reader: &SaveReader<'_>) -> Result<HandGrenadeLoadout, SaveFormatError> {
    let initial_ammo = reader.field("initialAmmo")?.integer(0)?;
    let capacity = reader.field("capacity")?.integer(0)?;
    if initial_ammo > capacity {
        return reader.fail("initial hand grenade allowance exceeds capacity");
    }
    Ok(HandGrenadeLoadout {
        enabled: reader.field("enabled")?.boolean()?,
        initial_ammo: initial_ammo as i32,
        capacity: capacity as i32,
        infinite_ammo: reader.field("infiniteAmmo")?.boolean()?,
    })
}

fn read_action(reader: &SaveReader<'_>) -> Result<HandAction, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&[
        "idle",
        "disarmed",
        "preparing",
        "cooking",
        "releasing",
        "recovering",
    ])?;
    match kind.as_str() {
        "idle" => Ok(HandAction::Idle),
        "disarmed" => Ok(HandAction::Disarmed),
        "preparing" => {
            let frame = reader.field("frame")?.integer(1)?;
            if frame > 11 {
                return reader
                    .field("frame")?
                    .fail("hand grenade preparation exceeds hold frame");
            }
            Ok(HandAction::Preparing {
                frame: frame as i32,
                next_at: reader.field("nextAt")?.finite()?,
                release_queued: reader.field("releaseQueued")?.boolean()?,
            })
        }
        "cooking" => Ok(HandAction::Cooking {
            expires_at: reader.field("expiresAt")?.finite()?,
        }),
        "releasing" => Ok(HandAction::Releasing {
            expires_at: reader.field("expiresAt")?.finite()?,
            throw_at: reader.field("throwAt")?.finite()?,
        }),
        _ => Ok(HandAction::Recovering {
            ready_at: reader.field("readyAt")?.finite()?,
            require_release: reader.field("requireRelease")?.boolean()?,
        }),
    }
}

/// One hand grenade actor checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct HandGrenadeActor {
    pub actor: SavedActorId,
    pub config: HandGrenadeLoadout,
    pub action: HandAction,
}

/// `HandGrenadesCheckpoint`
#[derive(Clone, Debug, PartialEq)]
pub struct HandGrenadesCheckpoint {
    pub version: i64,
    pub edition: String,
    pub actors: Vec<HandGrenadeActor>,
}

/// `readHandGrenadesCheckpoint`
pub fn read_hand_grenades_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<HandGrenadesCheckpoint, SaveFormatError> {
    Ok(HandGrenadesCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        edition: reader.field("edition")?.choice(&["classic", "rerelease"])?,
        actors: reader.field("actors")?.list(|entry| {
            let state = entry.field("state")?;
            Ok(HandGrenadeActor {
                actor: read_saved_actor(&entry.field("actor")?)?,
                config: read_loadout(&state.field("config")?)?,
                action: read_action(&state.field("action")?)?,
            })
        })?,
    })
}

fn hand_action_value(action: &HandAction) -> serde_json::Value {
    use serde_json::json;
    match action {
        HandAction::Idle => json!({"kind": "idle"}),
        HandAction::Disarmed => json!({"kind": "disarmed"}),
        HandAction::Preparing {
            frame,
            next_at,
            release_queued,
        } => json!({
            "kind": "preparing", "frame": frame, "nextAt": next_at, "releaseQueued": release_queued,
        }),
        HandAction::Cooking { expires_at } => json!({"kind": "cooking", "expiresAt": expires_at}),
        HandAction::Releasing {
            expires_at,
            throw_at,
        } => {
            json!({"kind": "releasing", "expiresAt": expires_at, "throwAt": throw_at})
        }
        HandAction::Recovering {
            ready_at,
            require_release,
        } => {
            json!({"kind": "recovering", "readyAt": ready_at, "requireRelease": require_release})
        }
    }
}

fn checkpoint_value(checkpoint: &HandGrenadesCheckpoint) -> serde_json::Value {
    use serde_json::json;
    json!({
        "version": checkpoint.version,
        "edition": checkpoint.edition,
        "actors": checkpoint.actors.iter().map(|entry| {
            json!({
                "actor": {"slot": entry.actor.slot, "generation": entry.actor.generation},
                "state": {
                    "config": {
                        "enabled": entry.config.enabled,
                        "initialAmmo": entry.config.initial_ammo,
                        "capacity": entry.config.capacity,
                        "infiniteAmmo": entry.config.infinite_ammo,
                    },
                    "action": hand_action_value(&entry.action),
                },
            })
        }).collect::<Vec<_>>(),
    })
}

/// `encodeHandGrenadesCheckpoint`
pub fn encode_hand_grenades_checkpoint(
    checkpoint: &HandGrenadesCheckpoint,
) -> Result<Vec<u8>, String> {
    encode_checkpoint_value(&checkpoint_value(checkpoint)).map_err(|error| error.message)
}

/// `decodeHandGrenadesCheckpoint`
pub fn decode_hand_grenades_checkpoint(bytes: &[u8]) -> Result<HandGrenadesCheckpoint, String> {
    let value = decode_checkpoint_value(bytes).map_err(|error| error.message)?;
    read_hand_grenades_checkpoint(&SaveReader::with_path(&value, "q2-hand-grenades"))
        .map_err(|error| error.message)
}
