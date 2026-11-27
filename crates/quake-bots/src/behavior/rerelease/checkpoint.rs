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
