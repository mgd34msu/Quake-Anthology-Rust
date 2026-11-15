// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease bot behavior checkpoints.
//! Port of `src/bots/behavior/rerelease/checkpoint.ts`
//! (`readRereleaseBehavior`): SaveReader decodes of the brain
//! memory, path state, awareness, and pending chats.

use serde_json::Value;

use quake_contracts::math::Vec3;

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, String> {
    value
        .get(name)
        .ok_or_else(|| format!("bot.rerelease: missing field {name}"))
}

fn finite(value: &Value) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .ok_or("bot.rerelease: expected a finite number".to_string())
}

fn integer(value: &Value) -> Result<i64, String> {
    value
        .as_i64()
        .ok_or("bot.rerelease: expected an integer".to_string())
}

fn boolean(value: &Value) -> Result<bool, String> {
    value
        .as_bool()
        .ok_or("bot.rerelease: expected a boolean".to_string())
}

fn string(value: &Value) -> Result<String, String> {
    value
        .as_str()
        .map(str::to_string)
        .ok_or("bot.rerelease: expected a string".to_string())
}

fn vector(value: &Value) -> Result<Vec3, String> {
    Ok(Vec3 {
        x: finite(field(value, "x")?)? as f32,
        y: finite(field(value, "y")?)? as f32,
        z: finite(field(value, "z")?)? as f32,
    })
}

fn nullable_vector(value: &Value) -> Result<Option<Vec3>, String> {
    if value.is_null() {
        Ok(None)
    } else {
        Ok(Some(vector(value)?))
    }
}

/// rerelease brain memory checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseBrainMemory {
    pub trigger_weapon: f64,
    pub goal_point: Option<Vec3>,
    pub objective_role: String,
    pub spawned_once: bool,
    pub aim_pitch: f64,
    pub path_index: i64,
    pub awareness_count: usize,
}

/// rerelease behavior checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseBehaviorCheckpoint {
    pub version: i64,
    pub source: String,
    pub definition: String,
    pub brain_skill: String,
    pub memory: RereleaseBrainMemory,
}

/// `readRereleaseBehavior`: decode and validate the envelope.
pub fn read_rerelease_behavior(value: &Value) -> Result<RereleaseBehaviorCheckpoint, String> {
    if field(value, "version")?.as_i64() != Some(1) {
        return Err("bot.rerelease: expected version 1".to_string());
    }
    let brain = field(value, "brain")?;
    if field(brain, "version")?.as_i64() != Some(1) {
        return Err("bot.rerelease: expected brain version 1".to_string());
    }
    let memory = field(brain, "memory")?;
    let awareness = field(memory, "awareness")?
        .as_array()
        .ok_or("bot.rerelease: awareness must be a list".to_string())?;
    let follow = field(memory, "pathState")?;
    let aim = field(memory, "aim")?;
    Ok(RereleaseBehaviorCheckpoint {
        version: 1,
        source: string(field(value, "source")?)?,
        definition: string(field(value, "definition")?)?,
        brain_skill: string(field(brain, "skill")?)?,
        memory: RereleaseBrainMemory {
            trigger_weapon: finite(field(memory, "triggerWeapon")?)?,
            goal_point: nullable_vector(field(memory, "goalPoint")?)?,
            objective_role: string(field(memory, "objectiveRole")?)?,
            spawned_once: boolean(field(memory, "spawnedOnce")?)?,
            aim_pitch: finite(field(aim, "pitch")?)?,
            path_index: integer(field(follow, "index")?)?,
            awareness_count: awareness.len(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn fixture() -> Value {
        let text = r#"{
            "version": 1,
            "source": "q1-rerelease",
            "definition": "bot",
            "rng": 3,
            "brain": {
                "version": 1,
                "skill": "normal",
                "gameMode": {"gameType": "dm", "weaponStay": false},
                "memory": {
                    "triggerWeapon": 0, "triggerHeldSince": 0, "triggerReadyAt": 0,
                    "targetId": 0, "goalPoint": null, "goalEntityId": 0,
                    "stuckTrips": 0, "goalIsLive": false, "unstickUntil": 0,
                    "pressUntil": 0, "unstickSide": 0, "explicitGoalDone": false,
                    "explicitGoalFailed": false, "wedgeOrigin": null, "wedgeSince": 0,
                    "lastSafeOrigin": null, "restPoint": null, "restUntil": 0,
                    "guardRefusals": 0, "lastGuardRefused": false, "gapJumps": 0,
                    "hazardFrames": 0, "ownObjectiveHome": null, "enemyObjectiveHome": null,
                    "objectiveRole": "none", "touchGoal": false, "holdPosition": false,
                    "gateShootAt": null, "gateFiredAt": 0, "coopRegrouping": false,
                    "coopRegroupAt": 0, "coopRegroupUntil": 0, "levelStarted": false,
                    "checkSixUntil": 0, "checkSixNextAt": 0, "roamPoint": null,
                    "roamUntil": 0, "spawnedOnce": true, "lastWeaponNumber": 0,
                    "deadSince": 0, "respawnWait": 0, "respawnPress": false,
                    "aim": {"pitch": 1.5, "yaw": 0, "pitchVelocity": 0, "yawVelocity": 0, "modifierUntil": 0},
                    "pathState": {"path": null, "index": 2, "stuckOrigin": {"x": 0, "y": 0, "z": 0}, "stuckSince": 0, "stuckCount": 0, "liftWaitSince": 0, "liftWaitZ": 0, "jumpReadyAt": 0, "plannedAt": 0},
                    "awareness": [], "unreachableUntil": [], "objectiveHome": [],
                    "saidThisLevel": [], "explicitGoal": null,
                    "lastCmd": {"forwardmove": 0, "sidemove": 0, "upmove": 0, "buttons": 0, "impulse": 0, "viewAngles": {"x": 0, "y": 0, "z": 0}}
                }
            },
            "pendingChats": []
        }"#;
        let value: Value = serde_json::from_str(text).unwrap();
        value
    }

    #[test]
    fn reads_minimal_checkpoint() {
        let decoded = read_rerelease_behavior(&fixture()).unwrap();
        assert_eq!(decoded.source, "q1-rerelease");
        assert_eq!(decoded.memory.aim_pitch, 1.5);
        assert_eq!(decoded.memory.path_index, 2);
    }

    #[test]
    fn rejects_bad_version() {
        let value: Value = serde_json::from_str(r#"{"version": 2}"#).unwrap();
        assert!(read_rerelease_behavior(&value).is_err());
    }
}
