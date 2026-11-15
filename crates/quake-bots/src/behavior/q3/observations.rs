// SPDX-License-Identifier: GPL-2.0-or-later
//! Aas entity observations. Port of `bots/behavior/q3/observations.ts`
//! (pure cell; capture/restore orchestration remains staged).

use quake_contracts::math::Vec3;

#[derive(Clone)]
pub struct AasEntityInfo {
    pub generation: Option<i32>,
    pub valid: bool,
    pub number: i32,
    pub entity_type: i32,
    pub flags: i32,
    pub origin: Vec3,
    pub angles: Vec3,
    pub old_origin: Vec3,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub last_visible_origin: Vec3,
    pub last_update_time: f64,
    pub update_interval: f64,
    pub ground_entity: i32,
    pub solid: i32,
    pub model_index: i32,
    pub model_index2: i32,
    pub frame: i32,
    pub event: i32,
    pub event_parameter: i32,
    pub powerups: i32,
    pub weapon: i32,
    pub legs_animation: i32,
    pub torso_animation: i32,
    /// `generic1` game-entity state mirror (the world host
    /// syncs this; `entityCarriesCubes` reads it).
    pub generic1: i32,
}

impl AasEntityInfo {
    pub fn empty(number: i32) -> Self {
        let zero = Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        AasEntityInfo {
            generation: None,
            valid: false,
            number,
            entity_type: 0,
            flags: 0,
            origin: zero,
            angles: zero,
            old_origin: zero,
            mins: zero,
            maxs: zero,
            last_visible_origin: zero,
            last_update_time: 0.0,
            update_interval: 0.0,
            ground_entity: 0,
            solid: 0,
            model_index: 0,
            model_index2: 0,
            frame: 0,
            event: 0,
            event_parameter: 0,
            powerups: 0,
            weapon: 0,
            legs_animation: 0,
            torso_animation: 0,
            generic1: 0,
        }
    }
}

#[cfg(test)]
mod tests;

/// `BotEntityUpdate`: sensory update presented to the observers.
#[derive(Clone)]
pub struct BotEntityUpdate {
    pub generation: Option<i32>,
    pub entity_type: i32,
    pub flags: i32,
    pub origin: Vec3,
    pub angles: Vec3,
    pub old_origin: Vec3,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub ground_entity: i32,
    pub solid: i32,
    pub model_index: i32,
    pub model_index2: i32,
    pub frame: i32,
    pub event: i32,
    pub event_parameter: i32,
    pub powerups: i32,
    pub weapon: i32,
    pub legs_animation: i32,
    pub torso_animation: i32,
    pub generic1: i32,
}

fn vec(value: Vec3) -> Vec3 {
    Vec3 {
        x: value.x as f32,
        y: value.y as f32,
        z: value.z as f32,
    }
}

/// Detached sensory history; linking, collision, and
/// authoritative actors remain shared.
pub struct BotEntityObservations {
    capacity: usize,
    records: Vec<AasEntityInfo>,
}

impl BotEntityObservations {
    pub fn new(capacity: usize) -> Self {
        BotEntityObservations {
            capacity,
            records: (0..capacity)
                .map(|number| AasEntityInfo::empty(number as i32))
                .collect(),
        }
    }

    pub fn invalidate(&mut self) {
        for record in &mut self.records {
            record.valid = false;
        }
    }

    pub fn update(&mut self, number: i32, source: Option<&BotEntityUpdate>, time: f64) {
        let index = number as usize;
        let Some(previous) = self.records.get(index).cloned() else {
            panic!(
                "Bot observation {} exceeds source capacity {}",
                number, self.capacity
            );
        };
        let Some(source) = source else {
            return;
        };
        let previous = if previous.generation != source.generation {
            AasEntityInfo::empty(number)
        } else {
            previous
        };
        let last_visible = previous.origin;
        let now = time as f32 as f64;
        let record = AasEntityInfo {
            valid: true,
            number,
            entity_type: source.entity_type,
            flags: source.flags,
            origin: vec(source.origin),
            angles: vec(source.angles),
            old_origin: vec(source.old_origin),
            mins: vec(source.mins),
            maxs: vec(source.maxs),
            last_visible_origin: last_visible,
            last_update_time: now,
            update_interval: (now - previous.last_update_time) as f32 as f64,
            ground_entity: source.ground_entity,
            solid: source.solid,
            model_index: source.model_index,
            model_index2: source.model_index2,
            frame: source.frame,
            event: source.event,
            event_parameter: source.event_parameter,
            powerups: source.powerups,
            weapon: source.weapon,
            legs_animation: source.legs_animation,
            torso_animation: source.torso_animation,
            generic1: source.generic1,
            generation: source.generation,
        };
        self.records[index] = record;
    }

    pub fn info(&self, number: i32) -> AasEntityInfo {
        match self.records.get(number as usize) {
            Some(record) => record.clone(),
            None => AasEntityInfo::empty(number),
        }
    }

    pub fn next_entity(&self, after: i32) -> i32 {
        for number in after + 1..self.capacity as i32 {
            if let Some(record) = self.records.get(number as usize) {
                if record.valid {
                    return number;
                }
            }
        }
        0
    }
}

impl AasEntityInfo {
    pub fn generation(&self) -> Option<i32> {
        self.generation
    }
}

impl BotEntityObservations {
    pub fn capture_save_state(&self) -> Vec<serde_json::Value> {
        (0..self.capacity as i32).map(|number| {
            let value = self.info(number);
            serde_json::json!({
                "valid": value.valid,
                "number": value.number,
                "generation": value.generation,
                "type": value.entity_type,
                "flags": value.flags,
                "origin": { "x": value.origin.x, "y": value.origin.y, "z": value.origin.z },
                "angles": { "x": value.angles.x, "y": value.angles.y, "z": value.angles.z },
                "oldOrigin": { "x": value.old_origin.x, "y": value.old_origin.y, "z": value.old_origin.z },
                "mins": { "x": value.mins.x, "y": value.mins.y, "z": value.mins.z },
                "maxs": { "x": value.maxs.x, "y": value.maxs.y, "z": value.maxs.z },
                "lastVisibleOrigin": { "x": value.last_visible_origin.x, "y": value.last_visible_origin.y, "z": value.last_visible_origin.z },
                "lastUpdateTime": value.last_update_time,
                "updateInterval": value.update_interval,
                "groundEntity": value.ground_entity,
                "solid": value.solid,
                "modelIndex": value.model_index,
                "modelIndex2": value.model_index2,
                "frame": value.frame,
                "event": value.event,
                "eventParameter": value.event_parameter,
                "powerups": value.powerups,
                "weapon": value.weapon,
                "legsAnimation": value.legs_animation,
                "torsoAnimation": value.torso_animation,
                "generic1": value.generic1,
            })
        }).collect()
    }

    pub fn restore_save_state(
        &mut self,
        value: &serde_json::Value,
        remap: &dyn Fn(i32, i32) -> (i32, Option<i32>),
    ) -> Result<(), String> {
        use quake_persistence::save_value::SaveReader;
        let err = |e: quake_persistence::save_value::SaveFormatError| e.to_string();
        let reader = SaveReader::with_path(value, "bot.observations");
        let records = reader
            .list(|cell| {
                let number = cell.field("number").and_then(|f| f.integer(0))? as i32;
                let generation = cell
                    .field("generation")
                    .and_then(|f| f.nullable(|entry| entry.integer(0)))?;
                let (number, generation) = match generation {
                    None => (number, None),
                    Some(g) => remap(number, g as i32),
                };
                let vector =
                    |name: &str| -> Result<Vec3, quake_persistence::save_value::SaveFormatError> {
                        let entry = cell.field(name)?;
                        Ok(Vec3 {
                            x: entry.field("x")?.number()? as f32,
                            y: entry.field("y")?.number()? as f32,
                            z: entry.field("z")?.number()? as f32,
                        })
                    };
                Ok(AasEntityInfo {
                    generation,
                    number,
                    valid: cell.field("valid")?.boolean()?,
                    entity_type: cell.field("type")?.number()? as i32,
                    flags: cell.field("flags")?.number()? as i32,
                    origin: vector("origin")?,
                    angles: vector("angles")?,
                    old_origin: vector("oldOrigin")?,
                    mins: vector("mins")?,
                    maxs: vector("maxs")?,
                    last_visible_origin: vector("lastVisibleOrigin")?,
                    last_update_time: cell.field("lastUpdateTime")?.number()?,
                    update_interval: cell.field("updateInterval")?.number()?,
                    ground_entity: cell.field("groundEntity")?.number()? as i32,
                    solid: cell.field("solid")?.number()? as i32,
                    model_index: cell.field("modelIndex")?.number()? as i32,
                    model_index2: cell.field("modelIndex2")?.number()? as i32,
                    frame: cell.field("frame")?.number()? as i32,
                    event: cell.field("event")?.number()? as i32,
                    event_parameter: cell.field("eventParameter")?.number()? as i32,
                    powerups: cell.field("powerups")?.number()? as i32,
                    weapon: cell.field("weapon")?.number()? as i32,
                    legs_animation: cell.field("legsAnimation")?.number()? as i32,
                    torso_animation: cell.field("torsoAnimation")?.number()? as i32,
                    generic1: cell.field("generic1")?.number()? as i32,
                })
            })
            .map_err(err.clone())?;
        if records.len() != self.capacity {
            return reader.fail("incorrect observation extent").map_err(err);
        }
        let mut slots = std::collections::HashSet::new();
        for record in &records {
            if record.number as usize >= self.capacity || !slots.insert(record.number) {
                return reader
                    .fail("invalid remapped observation slot")
                    .map_err(err);
            }
        }
        for record in records {
            let number = record.number;
            let clone = record.clone();
            self.records[number as usize] = clone;
        }
        Ok(())
    }
}
