// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 movers checkpoint.
//! Port of `src/persistence/q2-movers.ts` (`readQ2LinearMotionCheckpoint`,
//! `readQ2AngularMotionCheckpoint`, `readQ2MoversCheckpoint` and the
//! encode/decode trio).

use serde_json::Value;

use crate::q1_foundation::read_saved_actor;
use crate::save_image::SavedActorId;
use crate::save_profiles::read_vector;
use crate::save_value::{decode_checkpoint_value, encode_checkpoint_value, SaveFormatError, SaveReader};

/// One linear-motion curve.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MotionCurve {
    pub positions: Vec<f64>,
    pub frame: f64,
    pub subframe: f64,
    pub subframes: f64,
}

/// One linear-motion entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2LinearMotionEntry {
    pub actor: SavedActorId,
    pub direction: (f64, f64, f64),
    pub destination: (f64, f64, f64),
    pub reference: (f64, f64, f64),
    pub remaining: f64,
    pub current_speed: f64,
    pub move_speed: f64,
    pub next_speed: f64,
    pub decel_distance: f64,
    pub done: String,
    pub curve: Option<Q2MotionCurve>,
}

/// One angular-motion entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2AngularMotionEntry {
    pub actor: SavedActorId,
    pub destination: (f64, f64, f64),
    pub speed: f64,
    pub done: String,
}

/// One door entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2DoorEntry {
    pub actor: SavedActorId,
    pub master: SavedActorId,
    pub team: Vec<SavedActorId>,
    pub start: (f64, f64, f64),
    pub end: (f64, f64, f64),
    pub distance: f64,
    pub button: bool,
    pub angular: bool,
    pub water: bool,
    pub safe_direction: (f64, f64, f64),
    pub water_divisor: f64,
    pub reversed_flag: bool,
    pub activated: bool,
    pub phase: String,
    pub debounce: f64,
}

/// One train entry. Saves from before the destination wait was recorded
/// omit `wait`; the mover restore then reads 0.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2TrainEntry {
    pub actor: SavedActorId,
    pub destination: Option<SavedActorId>,
    pub debounce: f64,
    pub wait: Option<f64>,
    pub ship: bool,
}

/// The q2-movers checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MoversCheckpoint {
    pub doors: Vec<Q2DoorEntry>,
    pub trains: Vec<Q2TrainEntry>,
    pub linear: Vec<Q2LinearMotionEntry>,
    pub angular: Vec<Q2AngularMotionEntry>,
}

/// Read a linear-motion list.
pub fn read_q2_linear_motion_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Vec<Q2LinearMotionEntry>, SaveFormatError> {
    reader.list(|value| {
        let state = value.field("state")?;
        let n = |key: &str| state.field(key).and_then(|f| f.number());
        Ok(Q2LinearMotionEntry {
            actor: read_saved_actor(&value.field("actor")?)?,
            direction: read_vector(&state.field("direction")?)?,
            destination: read_vector(&state.field("destination")?)?,
            reference: read_vector(&state.field("reference")?)?,
            remaining: n("remaining")?,
            current_speed: n("currentSpeed")?,
            move_speed: n("moveSpeed")?,
            next_speed: n("nextSpeed")?,
            decel_distance: n("decelDistance")?,
            done: state.field("done")?.string()?,
            curve: state.field("curve")?.nullable(|curve| {
                Ok(Q2MotionCurve {
                    positions: curve.field("positions")?.list(|p| p.number())?,
                    frame: curve.field("frame")?.number()?,
                    subframe: curve.field("subframe")?.number()?,
                    subframes: curve.field("subframes")?.number()?,
                })
            })?,
        })
    })
}

/// Read an angular-motion list.
pub fn read_q2_angular_motion_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Vec<Q2AngularMotionEntry>, SaveFormatError> {
    reader.list(|value| {
        Ok(Q2AngularMotionEntry {
            actor: read_saved_actor(&value.field("actor")?)?,
            destination: read_vector(&value.field("destination")?)?,
            speed: value.field("speed")?.number()?,
            done: value.field("done")?.string()?,
        })
    })
}

/// Read the q2-movers checkpoint.
pub fn read_q2_movers_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2MoversCheckpoint, SaveFormatError> {
    Ok(Q2MoversCheckpoint {
        doors: reader.field("doors")?.list(|value| {
            let state = value.field("state")?;
            Ok(Q2DoorEntry {
                actor: read_saved_actor(&value.field("actor")?)?,
                master: read_saved_actor(&value.field("master")?)?,
                team: value
                    .field("team")?
                    .list(|entry| read_saved_actor(&entry))?,
                start: read_vector(&state.field("start")?)?,
                end: read_vector(&state.field("end")?)?,
                distance: state.field("distance")?.number()?,
                button: state.field("button")?.boolean()?,
                angular: state.field("angular")?.boolean()?,
                water: state.field("water")?.boolean()?,
                safe_direction: read_vector(&state.field("safeDirection")?)?,
                water_divisor: state.field("waterDivisor")?.number()?,
                reversed_flag: state.field("reversed")?.boolean()?,
                activated: state.field("activated")?.boolean()?,
                phase: state
                    .field("phase")?
                    .choice(&["bottom", "up", "top", "down"])?,
                debounce: state.field("debounce")?.number()?,
            })
        })?,
        trains: reader.field("trains")?.list(|value| {
            let wait_field = value.field("wait")?;
            let wait = if wait_field.raw().is_none() {
                None
            } else {
                Some(wait_field.number()?)
            };
            Ok(Q2TrainEntry {
                actor: read_saved_actor(&value.field("actor")?)?,
                destination: value
                    .field("destination")?
                    .nullable(|v| read_saved_actor(&v))?,
                debounce: value.field("debounce")?.number()?,
                wait,
                ship: value.field("ship")?.boolean()?,
            })
        })?,
        linear: read_q2_linear_motion_checkpoint(&reader.field("linear")?)?,
        angular: read_q2_angular_motion_checkpoint(&reader.field("angular")?)?,
    })
}

/// Encode a q2-movers checkpoint.
pub fn encode_q2_movers_checkpoint(
    checkpoint: &Q2MoversCheckpoint,
) -> Result<Vec<u8>, SaveFormatError> {
    encode_checkpoint_value(&q2_movers_value(checkpoint))
}

/// Decode a q2-movers checkpoint.
pub fn decode_q2_movers_checkpoint(bytes: &[u8]) -> Result<Q2MoversCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q2_movers_checkpoint(&SaveReader::with_path(&value, "q2-movers"))
}

fn q2_movers_value(checkpoint: &Q2MoversCheckpoint) -> Value {
    use serde_json::json;
    fn actor(actor: &SavedActorId) -> Value {
        json!({"slot": actor.slot, "generation": actor.generation})
    }
    fn vec3(v: &(f64, f64, f64)) -> Value {
        json!({"x": v.0, "y": v.1, "z": v.2})
    }
    json!({
        "doors": checkpoint.doors.iter().map(|door| json!({
            "actor": actor(&door.actor),
            "master": actor(&door.master),
            "team": door.team.iter().map(actor).collect::<Vec<_>>(),
            "state": json!({
                "start": vec3(&door.start),
                "end": vec3(&door.end),
                "distance": door.distance,
                "button": door.button,
                "angular": door.angular,
                "water": door.water,
                "safeDirection": vec3(&door.safe_direction),
                "waterDivisor": door.water_divisor,
                "reversed": door.reversed_flag,
                "activated": door.activated,
                "phase": door.phase,
                "debounce": door.debounce,
            }),
        })).collect::<Vec<_>>(),
        "trains": checkpoint.trains.iter().map(|train| {
            let mut entry = json!({
                "actor": actor(&train.actor),
                "destination": match &train.destination {
                    Some(saved) => actor(saved),
                    None => Value::Null,
                },
                "debounce": train.debounce,
                "ship": train.ship,
            });
            if let Some(wait) = train.wait {
                entry["wait"] = json!(wait);
            }
            entry
        }).collect::<Vec<_>>(),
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
        "angular": checkpoint.angular.iter().map(|entry| json!({
            "actor": actor(&entry.actor),
            "destination": vec3(&entry.destination),
            "speed": entry.speed,
            "done": entry.done,
        })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn actor(slot: i64) -> SavedActorId {
        SavedActorId {
            slot,
            generation: 0,
        }
    }

    fn sample() -> Q2MoversCheckpoint {
        Q2MoversCheckpoint {
            doors: vec![Q2DoorEntry {
                actor: actor(1),
                master: actor(1),
                team: vec![actor(1)],
                start: (0.0, 0.0, 0.0),
                end: (0.0, 0.0, 8.0),
                distance: 8.0,
                button: false,
                angular: false,
                water: false,
                safe_direction: (0.0, 0.0, 1.0),
                water_divisor: 1.0,
                reversed_flag: false,
                activated: true,
                phase: "bottom".to_string(),
                debounce: 0.5,
            }],
            trains: vec![
                Q2TrainEntry {
                    actor: actor(2),
                    destination: None,
                    debounce: 1.0,
                    wait: None,
                    ship: false,
                },
                Q2TrainEntry {
                    actor: actor(3),
                    destination: Some(actor(4)),
                    debounce: 2.0,
                    wait: Some(1.5),
                    ship: true,
                },
            ],
            linear: vec![Q2LinearMotionEntry {
                actor: actor(5),
                direction: (1.0, 0.0, 0.0),
                destination: (8.0, 0.0, 0.0),
                reference: (0.0, 0.0, 0.0),
                remaining: 8.0,
                current_speed: 10.0,
                move_speed: 10.0,
                next_speed: 10.0,
                decel_distance: 2.0,
                done: "trainArrive".to_string(),
                curve: Some(Q2MotionCurve {
                    positions: vec![0.0, 4.0, 8.0],
                    frame: 1.0,
                    subframe: 0.5,
                    subframes: 1.0,
                }),
            }],
            angular: vec![Q2AngularMotionEntry {
                actor: actor(6),
                destination: (0.0, 0.0, 90.0),
                speed: 45.0,
                done: "platTurn".to_string(),
            }],
        }
    }

    #[test]
    fn round_trips() {
        let checkpoint = sample();
        let bytes = encode_q2_movers_checkpoint(&checkpoint).unwrap();
        let decoded = decode_q2_movers_checkpoint(&bytes).unwrap();
        assert_eq!(decoded, checkpoint);
    }

    #[test]
    fn wait_defaults_and_rejects() {
        let mut value = q2_movers_value(&sample());
        value["trains"][0]["wait"] = json!(2.5);
        let parsed = read_q2_movers_checkpoint(&SaveReader::with_path(&value, "q2-movers")).unwrap();
        assert_eq!(parsed.trains[0].wait, Some(2.5));
        let mut bad = q2_movers_value(&sample());
        bad["doors"][0]["state"]["phase"] = json!("sideways");
        assert!(read_q2_movers_checkpoint(&SaveReader::with_path(&bad, "q2-movers")).is_err());
    }
}
