// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack checkpoints.
//! Port of `src/persistence/q2-missionpacks.ts`: powers,
//! monsters, rogue entities, tag, and deathball checkpoints.

use serde_json::json;

use crate::q1_foundation::read_saved_actor;
use crate::save_image::SavedActorId;
use crate::save_value::{
    decode_checkpoint_value, encode_checkpoint_value, SaveFormatError, SaveReader,
};

/// Missionpack powers state.
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackPowers {
    pub quad_fire_until: f64,
    pub double_until: f64,
    pub ir_until: f64,
}

/// Missionpack powers entry.
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackPowerEntry {
    pub actor: SavedActorId,
    pub state: MissionPackPowers,
}

/// Missionpack powers checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackPowersCheckpoint {
    pub powers: Vec<MissionPackPowerEntry>,
}

/// `readQ2MissionPackItemsCheckpoint`.
pub fn read_q2_mission_pack_items_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<MissionPackPowersCheckpoint, SaveFormatError> {
    let powers = reader.field("powers")?.list(|value| {
        let actor = read_saved_actor(&value.field("actor")?)?;
        let state = value.field("state")?;
        Ok(MissionPackPowerEntry {
            actor,
            state: MissionPackPowers {
                quad_fire_until: state.field("quadFireUntil")?.number()?,
                double_until: state.field("doubleUntil")?.number()?,
                ir_until: state.field("irUntil")?.number()?,
            },
        })
    })?;
    Ok(MissionPackPowersCheckpoint { powers })
}

/// Flyer next move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlyerNextMove {
    None,
    Run,
}

/// Monster checkpoint state.
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackMonsterState {
    pub blocked: bool,
    pub turret_orientation: f64,
    pub healer: Option<SavedActorId>,
    pub bad_medic1: Option<SavedActorId>,
    pub bad_medic2: Option<SavedActorId>,
    pub medic_tries: f64,
    pub chosen_reinforcements: Vec<i64>,
    pub react_to_damage_time: f64,
    pub summon_strength: f64,
    pub last_player_enemy: Option<SavedActorId>,
    pub bad_area: Option<SavedActorId>,
    pub good_guy: bool,
    pub widow_quad_until: f64,
    pub widow_double_until: f64,
    pub widow_invulnerable_until: f64,
}

/// Monster actor entry.
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackMonsterEntry {
    pub actor: SavedActorId,
    pub state: MissionPackMonsterState,
}

/// `Q2MissionPackMonsters` checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MissionPackMonsters {
    pub version: i64,
    pub flyer_next_move: FlyerNextMove,
    pub hints: Option<serde_json::Value>,
    pub widow_shots_fired: f64,
    pub widow_damage_multiplier: i64,
    pub actors: Vec<MissionPackMonsterEntry>,
}

/// `readQ2MissionPackMonstersCheckpoint`.
pub fn read_q2_mission_pack_monsters_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2MissionPackMonsters, SaveFormatError> {
    let version = reader.field("version")?.literal_i64(1)?;
    let flyer_next_move = match reader
        .field("flyerNextMove")?
        .choice(&["none", "run"])?
        .as_str()
    {
        "none" => FlyerNextMove::None,
        _ => FlyerNextMove::Run,
    };
    let hints = match reader.field("hints")?.raw().cloned() {
        Some(serde_json::Value::Null) | None => None,
        other => other,
    };
    let widow_shots_fired = reader.field("widowShotsFired")?.number()?;
    let widow_damage_multiplier = reader
        .field("widowDamageMultiplier")?
        .choice_i64(&[1, 2, 4])?;
    let actors = reader.field("actors")?.list(|value| {
        let actor = read_saved_actor(&value.field("actor")?)?;
        let state = value.field("state")?;
        let chosen_reinforcements = state.field("chosenReinforcements")?.list(|entry| {
            let index = entry.integer(0)?;
            if index >= 255 {
                return entry.fail("expected a reinforcement index below 255");
            }
            Ok(index)
        })?;
        Ok(MissionPackMonsterEntry {
            actor,
            state: MissionPackMonsterState {
                blocked: state.field("blocked")?.boolean()?,
                turret_orientation: state.field("turretOrientation")?.number()?,
                healer: state.field("healer")?.nullable(|r| read_saved_actor(&r))?,
                bad_medic1: state
                    .field("badMedic1")?
                    .nullable(|r| read_saved_actor(&r))?,
                bad_medic2: state
                    .field("badMedic2")?
                    .nullable(|r| read_saved_actor(&r))?,
                medic_tries: state.field("medicTries")?.number()?,
                chosen_reinforcements,
                react_to_damage_time: state.field("reactToDamageTime")?.finite()?,
                summon_strength: state.field("summonStrength")?.number()?,
                last_player_enemy: state
                    .field("lastPlayerEnemy")?
                    .nullable(|r| read_saved_actor(&r))?,
                bad_area: state.field("badArea")?.nullable(|r| read_saved_actor(&r))?,
                good_guy: state.field("goodGuy")?.boolean()?,
                widow_quad_until: state.field("widowQuadUntil")?.number()?,
                widow_double_until: state.field("widowDoubleUntil")?.number()?,
                widow_invulnerable_until: state.field("widowInvulnerableUntil")?.number()?,
            },
        })
    })?;
    Ok(Q2MissionPackMonsters {
        version,
        flyer_next_move,
        hints,
        widow_shots_fired,
        widow_damage_multiplier,
        actors,
    })
}

/// Rogue entities checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RogueEntitiesCheckpoint {
    pub steam_id: f64,
}

/// `readQ2RogueEntitiesCheckpoint`.
pub fn read_q2_rogue_entities_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2RogueEntitiesCheckpoint, SaveFormatError> {
    Ok(Q2RogueEntitiesCheckpoint {
        steam_id: reader.field("steamId")?.number()?,
    })
}

/// Tag checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2TagCheckpoint {
    pub token: Option<SavedActorId>,
    pub owner: Option<SavedActorId>,
    pub count: f64,
}

/// `readQ2TagCheckpoint`.
pub fn read_q2_tag_checkpoint(reader: &SaveReader<'_>) -> Result<Q2TagCheckpoint, SaveFormatError> {
    Ok(Q2TagCheckpoint {
        token: reader.field("token")?.nullable(|r| read_saved_actor(&r))?,
        owner: reader.field("owner")?.nullable(|r| read_saved_actor(&r))?,
        count: reader.field("count")?.number()?,
    })
}

/// Deathball checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2DeathBallCheckpoint {
    pub ball: Option<SavedActorId>,
    pub starts: f64,
    pub team1_score: f64,
    pub team2_score: f64,
}

/// `readQ2DeathBallCheckpoint`.
pub fn read_q2_deathball_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2DeathBallCheckpoint, SaveFormatError> {
    Ok(Q2DeathBallCheckpoint {
        ball: reader.field("ball")?.nullable(|r| read_saved_actor(&r))?,
        starts: reader.field("starts")?.number()?,
        team1_score: reader.field("team1Score")?.number()?,
        team2_score: reader.field("team2Score")?.number()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn checkpoint_shapes() {
        let data = json!({
            "version": 1,
            "flyerNextMove": "run",
            "hints": null,
            "widowShotsFired": 3,
            "widowDamageMultiplier": 2,
            "actors": []
        });
        let value = data;
        let checkpoint =
            read_q2_mission_pack_monsters_checkpoint(&SaveReader::new(&value)).unwrap();
        assert_eq!(checkpoint.version, 1);
        assert_eq!(checkpoint.flyer_next_move, FlyerNextMove::Run);
        assert_eq!(checkpoint.widow_damage_multiplier, 2);
        assert!(checkpoint.actors.is_empty());
        let powers = json!({
            "powers": [{"actor": {"slot": 1, "generation": 0}, "state": {"quadFireUntil": 1.0, "doubleUntil": 2.0, "irUntil": 3.0}}]
        });
        let checkpoint = read_q2_mission_pack_items_checkpoint(&SaveReader::new(&powers)).unwrap();
        assert_eq!(checkpoint.powers.len(), 1);
        assert_eq!(checkpoint.powers[0].state.quad_fire_until, 1.0);
        let balls = json!({"ball": null, "starts": 0, "team1Score": 0, "team2Score": 0});
        let checkpoint = read_q2_deathball_checkpoint(&SaveReader::new(&balls)).unwrap();
        assert_eq!(checkpoint.ball, None);
    }
}

fn saved_actor_json(actor: &SavedActorId) -> serde_json::Value {
    json!({"slot": actor.slot, "generation": actor.generation})
}

fn nullable_actor_json(actor: &Option<SavedActorId>) -> serde_json::Value {
    match actor {
        None => serde_json::Value::Null,
        Some(actor) => saved_actor_json(actor),
    }
}

/// `encodeQ2MissionPackItemsCheckpoint` in `persistence/q2-missionpacks.ts`.
pub fn encode_q2_mission_pack_items_checkpoint(
    checkpoint: &MissionPackPowersCheckpoint,
) -> Result<Vec<u8>, SaveFormatError> {
    let powers: Vec<_> = checkpoint
        .powers
        .iter()
        .map(|entry| {
            json!({
                "actor": saved_actor_json(&entry.actor),
                "state": {
                    "quadFireUntil": entry.state.quad_fire_until,
                    "doubleUntil": entry.state.double_until,
                    "irUntil": entry.state.ir_until,
                },
            })
        })
        .collect();
    encode_checkpoint_value(&json!({"powers": powers}))
}

/// `decodeQ2MissionPackItemsCheckpoint`.
pub fn decode_q2_mission_pack_items_checkpoint(
    bytes: &[u8],
) -> Result<MissionPackPowersCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q2_mission_pack_items_checkpoint(&SaveReader::new(&value))
}

/// `encodeQ2MissionPackMonstersCheckpoint`.
pub fn encode_q2_mission_pack_monsters_checkpoint(
    checkpoint: &Q2MissionPackMonsters,
) -> Result<Vec<u8>, SaveFormatError> {
    let flyer = match checkpoint.flyer_next_move {
        FlyerNextMove::None => "none",
        FlyerNextMove::Run => "run",
    };
    let hints = checkpoint.hints.clone().unwrap_or(serde_json::Value::Null);
    let actors: Vec<_> = checkpoint
        .actors
        .iter()
        .map(|entry| {
            let state = &entry.state;
            json!({
                "actor": saved_actor_json(&entry.actor),
                "state": {
                    "blocked": state.blocked,
                    "turretOrientation": state.turret_orientation,
                    "healer": nullable_actor_json(&state.healer),
                    "badMedic1": nullable_actor_json(&state.bad_medic1),
                    "badMedic2": nullable_actor_json(&state.bad_medic2),
                    "medicTries": state.medic_tries,
                    "chosenReinforcements": state.chosen_reinforcements,
                    "reactToDamageTime": state.react_to_damage_time,
                    "summonStrength": state.summon_strength,
                    "lastPlayerEnemy": nullable_actor_json(&state.last_player_enemy),
                    "badArea": nullable_actor_json(&state.bad_area),
                    "goodGuy": state.good_guy,
                    "widowQuadUntil": state.widow_quad_until,
                    "widowDoubleUntil": state.widow_double_until,
                    "widowInvulnerableUntil": state.widow_invulnerable_until,
                },
            })
        })
        .collect();
    encode_checkpoint_value(&json!({
        "version": checkpoint.version,
        "flyerNextMove": flyer,
        "hints": hints,
        "widowShotsFired": checkpoint.widow_shots_fired,
        "widowDamageMultiplier": checkpoint.widow_damage_multiplier,
        "actors": actors,
    }))
}

/// `decodeQ2MissionPackMonstersCheckpoint`.
pub fn decode_q2_mission_pack_monsters_checkpoint(
    bytes: &[u8],
) -> Result<Q2MissionPackMonsters, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q2_mission_pack_monsters_checkpoint(&SaveReader::new(&value))
}

/// `encodeQ2RogueEntitiesCheckpoint`.
pub fn encode_q2_rogue_entities_checkpoint(
    checkpoint: &Q2RogueEntitiesCheckpoint,
) -> Result<Vec<u8>, SaveFormatError> {
    encode_checkpoint_value(&json!({"steamId": checkpoint.steam_id}))
}

/// `decodeQ2RogueEntitiesCheckpoint`.
pub fn decode_q2_rogue_entities_checkpoint(
    bytes: &[u8],
) -> Result<Q2RogueEntitiesCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q2_rogue_entities_checkpoint(&SaveReader::new(&value))
}

/// `encodeQ2TagCheckpoint`.
pub fn encode_q2_tag_checkpoint(checkpoint: &Q2TagCheckpoint) -> Result<Vec<u8>, SaveFormatError> {
    encode_checkpoint_value(&json!({
        "token": nullable_actor_json(&checkpoint.token),
        "owner": nullable_actor_json(&checkpoint.owner),
        "count": checkpoint.count,
    }))
}

/// `decodeQ2TagCheckpoint`.
pub fn decode_q2_tag_checkpoint(bytes: &[u8]) -> Result<Q2TagCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q2_tag_checkpoint(&SaveReader::new(&value))
}

/// `encodeQ2DeathBallCheckpoint`.
pub fn encode_q2_deathball_checkpoint(
    checkpoint: &Q2DeathBallCheckpoint,
) -> Result<Vec<u8>, SaveFormatError> {
    encode_checkpoint_value(&json!({
        "ball": nullable_actor_json(&checkpoint.ball),
        "starts": checkpoint.starts,
        "team1Score": checkpoint.team1_score,
        "team2Score": checkpoint.team2_score,
    }))
}

/// `decodeQ2DeathBallCheckpoint`.
pub fn decode_q2_deathball_checkpoint(
    bytes: &[u8],
) -> Result<Q2DeathBallCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q2_deathball_checkpoint(&SaveReader::new(&value))
}

#[cfg(test)]
mod missionpack_triplet_tests {
    use super::*;

    #[test]
    fn powers_triplet() {
        let checkpoint = MissionPackPowersCheckpoint {
            powers: vec![MissionPackPowerEntry {
                actor: SavedActorId {
                    slot: 1,
                    generation: 0,
                },
                state: MissionPackPowers {
                    quad_fire_until: 1.0,
                    double_until: 2.0,
                    ir_until: 3.0,
                },
            }],
        };
        let bytes = encode_q2_mission_pack_items_checkpoint(&checkpoint).unwrap();
        let back = decode_q2_mission_pack_items_checkpoint(&bytes).unwrap();
        assert_eq!(back, checkpoint);
    }

    #[test]
    fn monsters_triplet() {
        let checkpoint = Q2MissionPackMonsters {
            version: 1,
            flyer_next_move: FlyerNextMove::Run,
            hints: None,
            widow_shots_fired: 3.0,
            widow_damage_multiplier: 2,
            actors: vec![],
        };
        let bytes = encode_q2_mission_pack_monsters_checkpoint(&checkpoint).unwrap();
        let back = decode_q2_mission_pack_monsters_checkpoint(&bytes).unwrap();
        assert_eq!(back, checkpoint);
    }

    #[test]
    fn rogue_tag_deathball_triplets() {
        let rogue = Q2RogueEntitiesCheckpoint { steam_id: 42.0 };
        let back = decode_q2_rogue_entities_checkpoint(
            &encode_q2_rogue_entities_checkpoint(&rogue).unwrap(),
        )
        .unwrap();
        assert_eq!(back, rogue);
        let tag = Q2TagCheckpoint {
            token: None,
            owner: Some(SavedActorId {
                slot: 2,
                generation: 1,
            }),
            count: 5.0,
        };
        let back = decode_q2_tag_checkpoint(&encode_q2_tag_checkpoint(&tag).unwrap()).unwrap();
        assert_eq!(back, tag);
        let balls = Q2DeathBallCheckpoint {
            ball: None,
            starts: 1.0,
            team1_score: 2.0,
            team2_score: 3.0,
        };
        let back = decode_q2_deathball_checkpoint(&encode_q2_deathball_checkpoint(&balls).unwrap())
            .unwrap();
        assert_eq!(back, balls);
    }
}
