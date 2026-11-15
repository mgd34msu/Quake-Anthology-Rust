// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 base-entities checkpoint.
//! Port of `src/persistence/q2-base-entities.ts` (`readQ2BaseEntitiesCheckpoint`
//! and the encode/decode trio).

use serde_json::Value;

use crate::q1_foundation::read_saved_actor;
use crate::q2_movers::{read_q2_linear_motion_checkpoint, Q2LinearMotionEntry};
use crate::save_image::SavedActorId;
use crate::save_profiles::read_vector;
use crate::save_value::{decode_checkpoint_value, encode_checkpoint_value, SaveFormatError, SaveReader};

/// One platform entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlatformEntry {
    pub actor: SavedActorId,
    pub top: (f64, f64, f64),
    pub bottom: (f64, f64, f64),
    pub phase: String,
}

/// One secret entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SecretEntry {
    pub actor: SavedActorId,
    pub first: (f64, f64, f64),
    pub second: (f64, f64, f64),
    pub home: (f64, f64, f64),
    pub shootable: bool,
    pub blocked_time: f64,
    pub message_time: f64,
}

/// One animation entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2AnimationEntry {
    pub actor: SavedActorId,
    pub first: i64,
    pub end: i64,
}

/// One scenery clock entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SceneryClock {
    pub actor: SavedActorId,
    pub value: f64,
}

/// One turret breach entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2TurretBreach {
    pub actor: SavedActorId,
    pub goal: (f64, f64, f64),
    pub muzzle: (f64, f64, f64),
    pub pitch_max: f64,
    pub pitch_min: f64,
    pub yaw_min: f64,
    pub yaw_max: f64,
}

/// One turret driver entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2TurretDriver {
    pub actor: SavedActorId,
    pub breach: Option<SavedActorId>,
    pub radius: f64,
    pub yaw_offset: f64,
    pub height: f64,
    pub monster_die: String,
}

/// One wind entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WindEntry {
    pub actor: SavedActorId,
    pub until: f64,
}

/// The q2-base-entities checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2BaseEntitiesCheckpoint {
    pub version: i64,
    pub platforms: Vec<Q2PlatformEntry>,
    pub secrets: Vec<Q2SecretEntry>,
    pub linear: Vec<Q2LinearMotionEntry>,
    pub animations: Vec<Q2AnimationEntry>,
    pub clocks: Vec<Q2SceneryClock>,
    pub breaches: Vec<Q2TurretBreach>,
    pub drivers: Vec<Q2TurretDriver>,
    pub wind_times: Vec<Q2WindEntry>,
}

/// Read the q2-base-entities checkpoint.
pub fn read_q2_base_entities_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2BaseEntitiesCheckpoint, SaveFormatError> {
    let movers = reader.field("movers")?;
    let scenery = reader.field("scenery")?;
    let turrets = reader.field("turrets")?;
    Ok(Q2BaseEntitiesCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        platforms: movers.field("platforms")?.list(|value| {
            let state = value.field("state")?;
            Ok(Q2PlatformEntry {
                actor: read_saved_actor(&value.field("actor")?)?,
                top: read_vector(&state.field("top")?)?,
                bottom: read_vector(&state.field("bottom")?)?,
                phase: state.field("phase")?.choice(&["top", "bottom", "up", "down"])?,
            })
        })?,
        secrets: movers.field("secrets")?.list(|value| {
            let state = value.field("state")?;
            Ok(Q2SecretEntry {
                actor: read_saved_actor(&value.field("actor")?)?,
                first: read_vector(&state.field("first")?)?,
                second: read_vector(&state.field("second")?)?,
                home: read_vector(&state.field("home")?)?,
                shootable: state.field("shootable")?.boolean()?,
                blocked_time: state.field("blockedTime")?.number()?,
                message_time: state.field("messageTime")?.number()?,
            })
        })?,
        linear: read_q2_linear_motion_checkpoint(&movers.field("linear")?)?,
        animations: scenery.field("animations")?.list(|value| {
            Ok(Q2AnimationEntry {
                actor: read_saved_actor(&value.field("actor")?)?,
                first: value.field("first")?.integer(0)?,
                end: value.field("end")?.integer(1)?,
            })
        })?,
        clocks: scenery.field("clocks")?.list(|value| {
            Ok(Q2SceneryClock {
                actor: read_saved_actor(&value.field("actor")?)?,
                value: value.field("value")?.number()?,
            })
        })?,
        breaches: turrets.field("breaches")?.list(|value| {
            let state = value.field("state")?;
            Ok(Q2TurretBreach {
                actor: read_saved_actor(&value.field("actor")?)?,
                goal: read_vector(&state.field("goal")?)?,
                muzzle: read_vector(&state.field("muzzle")?)?,
                pitch_max: state.field("pitchMax")?.number()?,
                pitch_min: state.field("pitchMin")?.number()?,
                yaw_min: state.field("yawMin")?.number()?,
                yaw_max: state.field("yawMax")?.number()?,
            })
        })?,
        drivers: turrets.field("drivers")?.list(|value| {
            Ok(Q2TurretDriver {
                actor: read_saved_actor(&value.field("actor")?)?,
                breach: value.field("breach")?.nullable(|v| read_saved_actor(&v))?,
                radius: value.field("radius")?.number()?,
                yaw_offset: value.field("yawOffset")?.number()?,
                height: value.field("height")?.number()?,
                monster_die: value.field("monsterDie")?.string()?,
            })
        })?,
        wind_times: reader.field("windTimes")?.list(|value| {
            Ok(Q2WindEntry {
                actor: read_saved_actor(&value.field("actor")?)?,
                until: value.field("until")?.number()?,
            })
        })?,
    })
}

/// Encode a q2-base-entities checkpoint.
pub fn encode_q2_base_entities_checkpoint(
    checkpoint: &Q2BaseEntitiesCheckpoint,
) -> Result<Vec<u8>, SaveFormatError> {
    encode_checkpoint_value(&q2_base_entities_value(checkpoint))
}

/// Decode a q2-base-entities checkpoint.
pub fn decode_q2_base_entities_checkpoint(
    bytes: &[u8],
) -> Result<Q2BaseEntitiesCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q2_base_entities_checkpoint(&SaveReader::with_path(&value, "q2-base-entities"))
}

fn q2_base_entities_value(checkpoint: &Q2BaseEntitiesCheckpoint) -> Value {
    use serde_json::json;
    fn actor(actor: &SavedActorId) -> Value {
        json!({"slot": actor.slot, "generation": actor.generation})
    }
    fn vec3(v: &(f64, f64, f64)) -> Value {
        json!({"x": v.0, "y": v.1, "z": v.2})
    }
    json!({
        "version": 1,
        "movers": json!({
            "platforms": checkpoint.platforms.iter().map(|entry| json!({
                "actor": actor(&entry.actor),
                "state": json!({
                    "top": vec3(&entry.top),
                    "bottom": vec3(&entry.bottom),
                    "phase": entry.phase,
                }),
            })).collect::<Vec<_>>(),
            "secrets": checkpoint.secrets.iter().map(|entry| json!({
                "actor": actor(&entry.actor),
                "state": json!({
                    "first": vec3(&entry.first),
                    "second": vec3(&entry.second),
                    "home": vec3(&entry.home),
                    "shootable": entry.shootable,
                    "blockedTime": entry.blocked_time,
                    "messageTime": entry.message_time,
                }),
            })).collect::<Vec<_>>(),
            "linear": checkpoint.linear.iter().map(|entry| json!({
                "actor": actor(&entry.actor),
                "state": json!({
                    "direction": vec3(&entry.direction),
                    "destination": vec3(&entry.destination),
                    "reference": vec3(&entry.reference),
                    "remaining": entry.remaining,
                    "currentSpeed": entry.current_speed,
                    "moveSpeed": entry.move_speed,
                    "nextSpeed": entry.next_speed,
                    "decelDistance": entry.decel_distance,
                    "done": entry.done,
                    "curve": match &entry.curve {
                        Some(curve) => json!({
                            "positions": curve.positions,
                            "frame": curve.frame,
                            "subframe": curve.subframe,
                            "subframes": curve.subframes,
                        }),
                        None => Value::Null,
                    },
                }),
            })).collect::<Vec<_>>(),
        }),
        "scenery": json!({
            "animations": checkpoint.animations.iter().map(|entry| json!({
                "actor": actor(&entry.actor),
                "first": entry.first,
                "end": entry.end,
            })).collect::<Vec<_>>(),
            "clocks": checkpoint.clocks.iter().map(|entry| json!({
                "actor": actor(&entry.actor),
                "value": entry.value,
            })).collect::<Vec<_>>(),
        }),
        "turrets": json!({
            "breaches": checkpoint.breaches.iter().map(|entry| json!({
                "actor": actor(&entry.actor),
                "state": json!({
                    "goal": vec3(&entry.goal),
                    "muzzle": vec3(&entry.muzzle),
                    "pitchMax": entry.pitch_max,
                    "pitchMin": entry.pitch_min,
                    "yawMin": entry.yaw_min,
                    "yawMax": entry.yaw_max,
                }),
            })).collect::<Vec<_>>(),
            "drivers": checkpoint.drivers.iter().map(|entry| json!({
                "actor": actor(&entry.actor),
                "breach": match &entry.breach {
                    Some(saved) => actor(saved),
                    None => Value::Null,
                },
                "radius": entry.radius,
                "yawOffset": entry.yaw_offset,
                "height": entry.height,
                "monsterDie": entry.monster_die,
            })).collect::<Vec<_>>(),
        }),
        "windTimes": checkpoint.wind_times.iter().map(|entry| json!({
            "actor": actor(&entry.actor),
            "until": entry.until,
        })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q2_movers::{Q2LinearMotionEntry, Q2MotionCurve};

    fn actor(slot: i64) -> SavedActorId {
        SavedActorId {
            slot,
            generation: 0,
        }
    }

    fn sample() -> Q2BaseEntitiesCheckpoint {
        Q2BaseEntitiesCheckpoint {
            version: 1,
            platforms: vec![Q2PlatformEntry {
                actor: actor(1),
                top: (0.0, 0.0, 8.0),
                bottom: (0.0, 0.0, 0.0),
                phase: "up".to_string(),
            }],
            secrets: vec![Q2SecretEntry {
                actor: actor(2),
                first: (0.0, 0.0, 0.0),
                second: (4.0, 0.0, 0.0),
                home: (0.0, 0.0, 0.0),
                shootable: true,
                blocked_time: 1.0,
                message_time: 2.0,
            }],
            linear: vec![Q2LinearMotionEntry {
                actor: actor(3),
                direction: (0.0, 1.0, 0.0),
                destination: (0.0, 8.0, 0.0),
                reference: (0.0, 0.0, 0.0),
                remaining: 8.0,
                current_speed: 5.0,
                move_speed: 5.0,
                next_speed: 5.0,
                decel_distance: 1.0,
                done: "roof".to_string(),
                curve: None,
            }],
            animations: vec![Q2AnimationEntry {
                actor: actor(4),
                first: 0,
                end: 2,
            }],
            clocks: vec![Q2SceneryClock {
                actor: actor(5),
                value: 3.5,
            }],
            breaches: vec![Q2TurretBreach {
                actor: actor(6),
                goal: (1.0, 2.0, 3.0),
                muzzle: (4.0, 5.0, 6.0),
                pitch_max: 30.0,
                pitch_min: -30.0,
                yaw_min: -90.0,
                yaw_max: 90.0,
            }],
            drivers: vec![Q2TurretDriver {
                actor: actor(7),
                breach: Some(actor(6)),
                radius: 24.0,
                yaw_offset: 0.0,
                height: 18.0,
                monster_die: "turret_die".to_string(),
            }],
            wind_times: vec![Q2WindEntry {
                actor: actor(8),
                until: 9.0,
            }],
        }
    }

    #[test]
    fn round_trips() {
        let checkpoint = sample();
        let bytes = encode_q2_base_entities_checkpoint(&checkpoint).unwrap();
        let decoded = decode_q2_base_entities_checkpoint(&bytes).unwrap();
        assert_eq!(decoded, checkpoint);
    }

    #[test]
    fn rejects_bad_version_and_phase() {
        let mut value = q2_base_entities_value(&sample());
        value["version"] = serde_json::json!(2);
        assert!(read_q2_base_entities_checkpoint(&SaveReader::with_path(&value, "q2-base-entities")).is_err());
        let mut value = q2_base_entities_value(&sample());
        value["movers"]["platforms"][0]["state"]["phase"] = serde_json::json!("flat");
        assert!(read_q2_base_entities_checkpoint(&SaveReader::with_path(&value, "q2-base-entities")).is_err());
    }
}
