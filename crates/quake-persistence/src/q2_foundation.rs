// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation checkpoint.
//! Port of `src/persistence/q2-foundation.ts` (`readQ2AttackCheckpoint`,
//! `readQ2FoundationCheckpoint` and the encode/decode trio).

use serde_json::Value;

use quake_contracts::time::SourceTime;

use crate::q1_foundation::read_saved_actor;
use crate::save_image::SavedActorId;
use crate::save_profiles::{read_time, read_vector};
use crate::save_value::{decode_checkpoint_value, encode_checkpoint_value, namespaced, SaveFormatError, SaveReader};

/// Q2 native damage cause.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2NativeCause {
    Classic { game: String, value: i64 },
    Rerelease { id: i64, friendly_fire: bool, no_point_loss: bool },
}

/// Q2 attack cause.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2AttackCause {
    Q1 { death_type: String, armor_effect: Option<String> },
    Q2 { means_of_death: i64, damage_flags: i64, native: Option<Q2NativeCause> },
    Q3 { means_of_death: i64, damage_flags: i64 },
    Environment { hazard: String },
}

/// One attack checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2AttackCheckpoint {
    pub sequence: i64,
    pub time: SourceTime,
    pub attacker: Option<SavedActorId>,
    pub inflictor: Option<SavedActorId>,
    pub originating_projectile: Option<SavedActorId>,
    pub damage_powerup_owner: Option<String>,
    pub weapon: Option<String>,
    pub weapon_provider: String,
    pub combat_provider: String,
    pub inventory_provider: String,
    pub movement_provider: String,
    pub cause: Q2AttackCause,
}

/// One entity spawn value pair.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SpawnValue {
    pub key: String,
    pub value: String,
}

/// Entity checkpoint values.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2EntityValues {
    pub classname: String,
    pub target: String,
    pub targetname: String,
    pub killtarget: String,
    pub combat_target: String,
    pub death_target: String,
    pub health_target: String,
    pub item_target: String,
    pub message: String,
    pub model: String,
    pub model2: String,
    pub model3: String,
    pub model4: String,
    pub spawnflags: f64,
    pub delay: f64,
    pub wait: f64,
    pub speed: f64,
    pub accel: f64,
    pub decel: f64,
    pub damage: f64,
    pub damage_radius: f64,
    pub radius_damage: f64,
    pub count: f64,
    pub max_health: f64,
    pub view_height: f64,
    pub frame: f64,
    pub old_frame: f64,
    pub scale: f64,
    pub alpha: f64,
    pub skin: f64,
    pub effects: f64,
    pub render_flags: f64,
    pub flags: f64,
    pub server_flags: f64,
    pub light_level: f64,
    pub power_cubes: f64,
    pub timestamp: f64,
    pub noise: String,
    pub sound: String,
    pub volume: f64,
    pub attenuation: f64,
    pub random: f64,
    pub map: String,
    pub style: f64,
    pub transition_started: bool,
    pub item_dropped: bool,
    pub clip_mask: f64,
    pub projectile: bool,
    pub dodgeable: bool,
    pub laser_immune: bool,
    pub damageable_target: bool,
    pub visible: bool,
    pub solid: String,
    pub motion: String,
    pub gravity: f64,
    pub gravity_vector: (f64, f64, f64),
    pub angular_velocity: (f64, f64, f64),
    pub movedir: (f64, f64, f64),
    pub pos1: (f64, f64, f64),
    pub pos2: (f64, f64, f64),
    pub next_think: Option<f64>,
}

/// Entity links.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2EntityLinks {
    pub activator: Option<SavedActorId>,
    pub enemy: Option<SavedActorId>,
    pub owner: Option<SavedActorId>,
    pub goal: Option<SavedActorId>,
    pub team_master: Option<SavedActorId>,
    pub team_chain: Option<SavedActorId>,
    pub chain: Option<SavedActorId>,
    pub beam: Option<SavedActorId>,
    pub beam2: Option<SavedActorId>,
    pub proboscus: Option<SavedActorId>,
}

/// Entity callbacks.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2EntityCallbacks {
    pub think: Option<String>,
    pub prethink: Option<String>,
    pub postthink: Option<String>,
    pub use_: Option<String>,
    pub touch: Option<String>,
    pub pain: Option<String>,
    pub die: Option<String>,
    pub blocked: Option<String>,
}

/// One entity checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2EntityCheckpoint {
    pub actor: SavedActorId,
    pub source_slot: Option<i64>,
    pub spawn_classname: String,
    pub spawn_ordinal: i64,
    pub spawn_values: Vec<Q2SpawnValue>,
    pub values: Q2EntityValues,
    pub links: Q2EntityLinks,
    pub last_attack: Option<Q2AttackCheckpoint>,
    pub callbacks: Q2EntityCallbacks,
}

/// The q2-foundation checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FoundationCheckpoint {
    pub version: i64,
    pub next_source_slot: i64,
    pub sequence: i64,
    pub freed_slots: Vec<(i64, f64)>,
    pub total_secrets: f64,
    pub found_secrets: f64,
    pub total_goals: f64,
    pub found_goals: f64,
    pub total_monsters: f64,
    pub killed_monsters: f64,
    pub server_flags: f64,
    pub entities: Vec<Q2EntityCheckpoint>,
}

fn read_native_cause(reader: &SaveReader<'_>) -> Result<Q2NativeCause, SaveFormatError> {
    let edition = reader.field("edition")?.choice(&["classic", "rerelease"])?;
    if edition == "classic" {
        Ok(Q2NativeCause::Classic {
            game: reader.field("game")?.choice(&["base", "xatrix", "rogue", "ctf"])?,
            value: reader.field("value")?.integer(i64::MIN)?,
        })
    } else {
        Ok(Q2NativeCause::Rerelease {
            id: reader.field("id")?.integer(0)?,
            friendly_fire: reader.field("friendlyFire")?.boolean()?,
            no_point_loss: reader.field("noPointLoss")?.boolean()?,
        })
    }
}

fn read_cause(reader: &SaveReader<'_>) -> Result<Q2AttackCause, SaveFormatError> {
    let kind = reader
        .field("kind")?
        .choice(&["q1", "q2", "q3", "environment"])?;
    match kind.as_str() {
        "q1" => {
            let armor_field = reader.field("armorEffect")?;
            let armor_effect = if armor_field.raw().is_none() {
                None
            } else {
                Some(armor_field.choice(&["bypass", "half-effectiveness"])?)
            };
            Ok(Q2AttackCause::Q1 {
                death_type: reader.field("deathType")?.string()?,
                armor_effect,
            })
        }
        "q2" => {
            let native_field = reader.field("native")?;
            let native = if native_field.raw().is_none() {
                None
            } else {
                Some(read_native_cause(&native_field)?)
            };
            Ok(Q2AttackCause::Q2 {
                means_of_death: reader.field("meansOfDeath")?.integer(i64::MIN)?,
                damage_flags: reader.field("damageFlags")?.integer(i64::MIN)?,
                native,
            })
        }
        "q3" => Ok(Q2AttackCause::Q3 {
            means_of_death: reader.field("meansOfDeath")?.integer(i64::MIN)?,
            damage_flags: reader.field("damageFlags")?.integer(i64::MIN)?,
        }),
        _ => Ok(Q2AttackCause::Environment {
            hazard: reader
                .field("hazard")?
                .choice(&["fall", "drown", "lava", "slime", "crush", "trigger"])?,
        }),
    }
}

/// Read an attack checkpoint.
pub fn read_q2_attack_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2AttackCheckpoint, SaveFormatError> {
    let projectile_field = reader.field("originatingProjectile")?;
    let originating_projectile = if projectile_field.raw().is_none() {
        None
    } else {
        Some(read_saved_actor(&projectile_field)?)
    };
    let owner_field = reader.field("damagePowerupOwner")?;
    let damage_powerup_owner = if owner_field.raw().is_none() {
        None
    } else {
        Some(namespaced(&owner_field)?)
    };
    Ok(Q2AttackCheckpoint {
        sequence: reader.field("sequence")?.integer(0)?,
        time: read_time(&reader.field("time")?)?,
        attacker: reader.field("attacker")?.nullable(|v| read_saved_actor(&v))?,
        inflictor: reader.field("inflictor")?.nullable(|v| read_saved_actor(&v))?,
        originating_projectile,
        damage_powerup_owner,
        weapon: reader.field("weapon")?.nullable(|v| namespaced(&v))?,
        weapon_provider: namespaced(&reader.field("weaponProvider")?)?,
        combat_provider: namespaced(&reader.field("combatProvider")?)?,
        inventory_provider: namespaced(&reader.field("inventoryProvider")?)?,
        movement_provider: namespaced(&reader.field("movementProvider")?)?,
        cause: read_cause(&reader.field("cause")?)?,
    })
}

fn read_entity(reader: &SaveReader<'_>) -> Result<Q2EntityCheckpoint, SaveFormatError> {
    let values_reader = reader.field("values")?;
    let links = reader.field("links")?;
    let callbacks = reader.field("callbacks")?;
    let spawn = reader.field("spawn")?;
    let spawn_values = spawn.field("values")?.list(|field| {
        Ok(Q2SpawnValue {
            key: field.field("key")?.string()?,
            value: field.field("value")?.string()?,
        })
    })?;
    let n = |name: &str| values_reader.field(name).and_then(|f| f.number());
    let s = |name: &str| values_reader.field(name).and_then(|f| f.string());
    let b = |name: &str| values_reader.field(name).and_then(|f| f.boolean());
    let link = |name: &str| links.field(name).and_then(|f| f.nullable(|v| read_saved_actor(&v)));
    let callback = |name: &str| {
        callbacks
            .field(name)
            .and_then(|f| f.nullable(|v| v.string()))
    };
    let spawn_target = |key: &str| {
        spawn_values
            .iter()
            .find(|field| field.key == key)
            .map(|field| field.value.clone())
            .unwrap_or_default()
    };
    let health_field = values_reader.field("healthTarget")?;
    let health_target = if health_field.raw().is_none() {
        spawn_target("healthtarget")
    } else {
        health_field.string()?
    };
    let item_field = values_reader.field("itemTarget")?;
    let item_target = if item_field.raw().is_none() {
        spawn_target("itemtarget")
    } else {
        item_field.string()?
    };
    let alpha_field = values_reader.field("alpha")?;
    let alpha = if alpha_field.raw().is_none() {
        1.0
    } else {
        alpha_field.number()?
    };
    let dropped_field = values_reader.field("itemDropped")?;
    let item_dropped = if dropped_field.raw().is_none() {
        false
    } else {
        dropped_field.boolean()?
    };
    Ok(Q2EntityCheckpoint {
        actor: read_saved_actor(&reader.field("actor")?)?,
        source_slot: reader
            .field("sourceSlot")?
            .nullable(|v| v.integer(0))?,
        spawn_classname: spawn.field("classname")?.string()?,
        spawn_ordinal: spawn.field("ordinal")?.integer(i64::MIN)?,
        spawn_values,
        values: Q2EntityValues {
            classname: s("classname")?,
            target: s("target")?,
            targetname: s("targetname")?,
            killtarget: s("killtarget")?,
            combat_target: s("combatTarget")?,
            death_target: s("deathTarget")?,
            health_target,
            item_target,
            message: s("message")?,
            model: s("model")?,
            model2: s("model2")?,
            model3: s("model3")?,
            model4: s("model4")?,
            spawnflags: n("spawnflags")?,
            delay: n("delay")?,
            wait: n("wait")?,
            speed: n("speed")?,
            accel: n("accel")?,
            decel: n("decel")?,
            damage: n("damage")?,
            damage_radius: n("damageRadius")?,
            radius_damage: n("radiusDamage")?,
            count: n("count")?,
            max_health: n("maxHealth")?,
            view_height: n("viewHeight")?,
            frame: n("frame")?,
            old_frame: n("oldFrame")?,
            scale: n("scale")?,
            alpha,
            skin: n("skin")?,
            effects: n("effects")?,
            render_flags: n("renderFlags")?,
            flags: n("flags")?,
            server_flags: n("serverFlags")?,
            light_level: n("lightLevel")?,
            power_cubes: n("powerCubes")?,
            timestamp: n("timestamp")?,
            noise: s("noise")?,
            sound: s("sound")?,
            volume: n("volume")?,
            attenuation: n("attenuation")?,
            random: n("random")?,
            map: s("map")?,
            style: n("style")?,
            transition_started: b("transitionStarted")?,
            item_dropped,
            clip_mask: n("clipMask")?,
            projectile: b("projectile")?,
            dodgeable: b("dodgeable")?,
            laser_immune: b("laserImmune")?,
            damageable_target: b("damageableTarget")?,
            visible: b("visible")?,
            solid: values_reader.field("solid")?.choice(&["none", "trigger", "box", "brush"])?,
            motion: values_reader.field("motion")?.choice(&[
                "stationary", "push", "stop", "toss", "new-toss", "bounce", "wall-bounce",
                "fly-missile", "fly", "step",
            ])?,
            gravity: n("gravity")?,
            gravity_vector: read_vector(&values_reader.field("gravityVector")?)?,
            angular_velocity: read_vector(&values_reader.field("angularVelocity")?)?,
            movedir: read_vector(&values_reader.field("movedir")?)?,
            pos1: read_vector(&values_reader.field("pos1")?)?,
            pos2: read_vector(&values_reader.field("pos2")?)?,
            next_think: values_reader.field("nextThink")?.nullable(|v| v.number())?,
        },
        links: Q2EntityLinks {
            activator: link("activator")?,
            enemy: link("enemy")?,
            owner: link("owner")?,
            goal: link("goal")?,
            team_master: link("teamMaster")?,
            team_chain: link("teamChain")?,
            chain: link("chain")?,
            beam: link("beam")?,
            beam2: link("beam2")?,
            proboscus: link("proboscus")?,
        },
        last_attack: reader
            .field("lastAttack")?
            .nullable(|v| read_q2_attack_checkpoint(&v))?,
        callbacks: Q2EntityCallbacks {
            think: callback("think")?,
            prethink: callback("prethink")?,
            postthink: callback("postthink")?,
            use_: callback("use")?,
            touch: callback("touch")?,
            pain: callback("pain")?,
            die: callback("die")?,
            blocked: callback("blocked")?,
        },
    })
}

/// Read the q2-foundation checkpoint.
pub fn read_q2_foundation_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2FoundationCheckpoint, SaveFormatError> {
    let counters = reader.field("counters")?;
    let n = |name: &str| counters.field(name).and_then(|f| f.number());
    Ok(Q2FoundationCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        next_source_slot: reader.field("nextSourceSlot")?.integer(0)?,
        sequence: reader.field("sequence")?.integer(0)?,
        freed_slots: reader
            .field("freedSlots")?
            .list(|entry| {
                Ok((
                    entry.field("slot")?.integer(0)?,
                    entry.field("time")?.number()?,
                ))
            })?,
        total_secrets: n("totalSecrets")?,
        found_secrets: n("foundSecrets")?,
        total_goals: n("totalGoals")?,
        found_goals: n("foundGoals")?,
        total_monsters: n("totalMonsters")?,
        killed_monsters: n("killedMonsters")?,
        server_flags: n("serverFlags")?,
        entities: reader
            .field("entities")?
            .list(|entry| read_entity(&entry))?,
    })
}

pub(crate) fn attack_json(attack: &Q2AttackCheckpoint) -> Value {
    attack_value(attack)
}

fn attack_value(attack: &Q2AttackCheckpoint) -> Value {
    use serde_json::json;
    fn actor(actor: &SavedActorId) -> Value {
        json!({"slot": actor.slot, "generation": actor.generation})
    }
    fn time(time: &SourceTime) -> Value {
        match time {
            SourceTime::Seconds(value) => json!({"kind": "seconds", "value": value}),
            SourceTime::Milliseconds(value) => json!({"kind": "milliseconds", "value": value}),
        }
    }
    let cause = match &attack.cause {
        Q2AttackCause::Q1 { death_type, armor_effect } => {
            let mut cause = json!({"kind": "q1", "deathType": death_type});
            if let Some(effect) = armor_effect {
                cause["armorEffect"] = json!(effect);
            }
            cause
        }
        Q2AttackCause::Q2 { means_of_death, damage_flags, native } => {
            let mut cause = json!({"kind": "q2", "meansOfDeath": means_of_death, "damageFlags": damage_flags});
            if let Some(native) = native {
                cause["native"] = match native {
                    Q2NativeCause::Classic { game, value } => {
                        json!({"edition": "classic", "game": game, "value": value})
                    }
                    Q2NativeCause::Rerelease { id, friendly_fire, no_point_loss } => {
                        json!({"edition": "rerelease", "id": id, "friendlyFire": friendly_fire, "noPointLoss": no_point_loss})
                    }
                };
            }
            cause
        }
        Q2AttackCause::Q3 { means_of_death, damage_flags } => {
            json!({"kind": "q3", "meansOfDeath": means_of_death, "damageFlags": damage_flags})
        }
        Q2AttackCause::Environment { hazard } => {
            json!({"kind": "environment", "hazard": hazard})
        }
    };
    let mut value = json!({
        "sequence": attack.sequence,
        "time": time(&attack.time),
        "attacker": match &attack.attacker {
            Some(saved) => actor(saved),
            None => Value::Null,
        },
        "inflictor": match &attack.inflictor {
            Some(saved) => actor(saved),
            None => Value::Null,
        },
        "weapon": attack.weapon,
        "weaponProvider": attack.weapon_provider,
        "combatProvider": attack.combat_provider,
        "inventoryProvider": attack.inventory_provider,
        "movementProvider": attack.movement_provider,
        "cause": cause,
    });
    if let Some(projectile) = &attack.originating_projectile {
        value["originatingProjectile"] = actor(projectile);
    }
    if let Some(owner) = &attack.damage_powerup_owner {
        value["damagePowerupOwner"] = json!(owner);
    }
    value
}

fn entity_value(entity: &Q2EntityCheckpoint) -> Value {
    use serde_json::json;
    fn actor(actor: &SavedActorId) -> Value {
        json!({"slot": actor.slot, "generation": actor.generation})
    }
    fn vec3(v: &(f64, f64, f64)) -> Value {
        json!({"x": v.0, "y": v.1, "z": v.2})
    }
    let values = &entity.values;
    let mut values_json = json!({
        "classname": values.classname,
        "target": values.target,
        "targetname": values.targetname,
        "killtarget": values.killtarget,
        "combatTarget": values.combat_target,
        "deathTarget": values.death_target,
        "healthTarget": values.health_target,
        "itemTarget": values.item_target,
        "message": values.message,
        "model": values.model,
        "model2": values.model2,
        "model3": values.model3,
        "model4": values.model4,
        "spawnflags": values.spawnflags,
        "delay": values.delay,
        "wait": values.wait,
        "speed": values.speed,
        "accel": values.accel,
        "decel": values.decel,
        "damage": values.damage,
        "damageRadius": values.damage_radius,
        "radiusDamage": values.radius_damage,
        "count": values.count,
        "maxHealth": values.max_health,
        "viewHeight": values.view_height,
    });
    let mut rest = json!({
        "frame": values.frame,
        "oldFrame": values.old_frame,
        "scale": values.scale,
        "alpha": values.alpha,
        "skin": values.skin,
        "effects": values.effects,
        "renderFlags": values.render_flags,
        "flags": values.flags,
        "serverFlags": values.server_flags,
        "lightLevel": values.light_level,
        "powerCubes": values.power_cubes,
        "timestamp": values.timestamp,
        "noise": values.noise,
        "sound": values.sound,
        "volume": values.volume,
        "attenuation": values.attenuation,
        "random": values.random,
        "map": values.map,
        "style": values.style,
        "transitionStarted": values.transition_started,
        "itemDropped": values.item_dropped,
        "clipMask": values.clip_mask,
        "projectile": values.projectile,
        "dodgeable": values.dodgeable,
        "laserImmune": values.laser_immune,
        "damageableTarget": values.damageable_target,
        "visible": values.visible,
        "solid": values.solid,
        "motion": values.motion,
        "gravity": values.gravity,
        "gravityVector": vec3(&values.gravity_vector),
        "angularVelocity": vec3(&values.angular_velocity),
        "movedir": vec3(&values.movedir),
        "pos1": vec3(&values.pos1),
        "pos2": vec3(&values.pos2),
        "nextThink": values.next_think,
    });
    values_json.as_object_mut().expect("values object").extend(rest.as_object().expect("rest object").clone());
    let links = &entity.links;
    let link = |saved: &Option<SavedActorId>| match saved {
        Some(saved) => actor(saved),
        None => Value::Null,
    };
    let callbacks = &entity.callbacks;
    json!({
        "actor": actor(&entity.actor),
        "sourceSlot": entity.source_slot,
        "spawn": json!({
            "classname": entity.spawn_classname,
            "ordinal": entity.spawn_ordinal,
            "values": entity.spawn_values.iter().map(|field| json!({
                "key": field.key, "value": field.value,
            })).collect::<Vec<_>>(),
        }),
        "values": values_json,
        "links": json!({
            "activator": link(&links.activator),
            "enemy": link(&links.enemy),
            "owner": link(&links.owner),
            "goal": link(&links.goal),
            "teamMaster": link(&links.team_master),
            "teamChain": link(&links.team_chain),
            "chain": link(&links.chain),
            "beam": link(&links.beam),
            "beam2": link(&links.beam2),
            "proboscus": link(&links.proboscus),
        }),
        "lastAttack": match &entity.last_attack {
            Some(attack) => attack_value(attack),
            None => Value::Null,
        },
        "callbacks": json!({
            "think": callbacks.think,
            "prethink": callbacks.prethink,
            "postthink": callbacks.postthink,
            "use": callbacks.use_,
            "touch": callbacks.touch,
            "pain": callbacks.pain,
            "die": callbacks.die,
            "blocked": callbacks.blocked,
        }),
    })
}

fn checkpoint_value(checkpoint: &Q2FoundationCheckpoint) -> Value {
    use serde_json::json;
    json!({
        "version": checkpoint.version,
        "nextSourceSlot": checkpoint.next_source_slot,
        "sequence": checkpoint.sequence,
        "freedSlots": checkpoint.freed_slots.iter().map(|(slot, time)| json!({
            "slot": slot, "time": time,
        })).collect::<Vec<_>>(),
        "counters": json!({
            "totalSecrets": checkpoint.total_secrets,
            "foundSecrets": checkpoint.found_secrets,
            "totalGoals": checkpoint.total_goals,
            "foundGoals": checkpoint.found_goals,
            "totalMonsters": checkpoint.total_monsters,
            "killedMonsters": checkpoint.killed_monsters,
            "serverFlags": checkpoint.server_flags,
        }),
        "entities": checkpoint.entities.iter().map(entity_value).collect::<Vec<_>>(),
    })
}

/// Encode a q2-foundation checkpoint.
pub fn encode_q2_foundation_checkpoint(
    checkpoint: &Q2FoundationCheckpoint,
) -> Result<Vec<u8>, SaveFormatError> {
    encode_checkpoint_value(&checkpoint_value(checkpoint))
}

/// Decode a q2-foundation checkpoint.
pub fn decode_q2_foundation_checkpoint(bytes: &[u8]) -> Result<Q2FoundationCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q2_foundation_checkpoint(&SaveReader::with_path(&value, "q2-foundation"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_vector() -> Value {
        json!({"x": 0.0, "y": 0.0, "z": 0.0})
    }

    fn values_value() -> Value {
        let mut value = json!({
            "classname": "", "target": "", "targetname": "", "killtarget": "",
            "combatTarget": "", "deathTarget": "",
            "message": "", "model": "", "model2": "", "model3": "", "model4": "",
            "spawnflags": 0.0, "delay": 0.0, "wait": 0.0, "speed": 0.0, "accel": 0.0,
            "decel": 0.0, "damage": 0.0, "damageRadius": 0.0, "radiusDamage": 0.0,
            "count": 0.0, "maxHealth": 0.0, "viewHeight": 0.0, "frame": 0.0,
            "oldFrame": 0.0, "scale": 0.0, "skin": 0.0, "effects": 0.0,
            "renderFlags": 0.0, "flags": 0.0, "serverFlags": 0.0, "lightLevel": 0.0,
        });
        let mut rest = json!({
            "powerCubes": 0.0, "timestamp": 0.0, "noise": "", "sound": "",
            "volume": 0.0, "attenuation": 0.0, "random": 0.0, "map": "",
            "style": 0.0, "transitionStarted": false, "clipMask": 0.0,
            "projectile": false, "dodgeable": false, "laserImmune": false,
            "damageableTarget": false, "visible": false,
            "solid": "none", "motion": "stationary", "gravity": 0.0,
            "gravityVector": test_vector(), "angularVelocity": test_vector(),
            "movedir": test_vector(), "pos1": test_vector(), "pos2": test_vector(),
            "nextThink": null,
        });
        value.as_object_mut().unwrap().extend(rest.as_object().unwrap().clone());
        value
    }

    fn entity_value_json() -> Value {
        json!({
            "actor": {"slot": 1, "generation": 0},
            "sourceSlot": null,
            "spawn": {"classname": "func_door", "ordinal": 0, "values": [{"key": "healthtarget", "value": "t1"}]},
            "values": values_value(),
            "links": {
                "activator": null, "enemy": null, "owner": null, "goal": null,
                "teamMaster": null, "teamChain": null, "chain": null, "beam": null,
                "beam2": null, "proboscus": null,
            },
            "lastAttack": null,
            "callbacks": {
                "think": null, "prethink": null, "postthink": null, "use": null,
                "touch": null, "pain": null, "die": null, "blocked": null,
            },
        })
    }

    fn checkpoint_value_json() -> Value {
        json!({
            "version": 1,
            "nextSourceSlot": 10,
            "sequence": 3,
            "freedSlots": [],
            "counters": {
                "totalSecrets": 1.0, "foundSecrets": 0.0, "totalGoals": 0.0,
                "foundGoals": 0.0, "totalMonsters": 5.0, "killedMonsters": 2.0,
                "serverFlags": 0.0,
            },
            "entities": [entity_value_json()],
        })
    }

    #[test]
    fn reads_entity_defaults() {
        let value = checkpoint_value_json();
        let parsed = read_q2_foundation_checkpoint(&SaveReader::with_path(&value, "q2-foundation")).unwrap();
        assert_eq!(parsed.next_source_slot, 10);
        assert_eq!(parsed.entities[0].values.health_target, "t1");
        assert_eq!(parsed.entities[0].values.alpha, 1.0);
        assert_eq!(parsed.entities[0].values.item_dropped, false);
        let bytes = encode_q2_foundation_checkpoint(&parsed).unwrap();
        let decoded = decode_q2_foundation_checkpoint(&bytes).unwrap();
        assert_eq!(decoded, parsed);
    }

    #[test]
    fn attack_cause_kinds() {
        let attack = json!({
            "sequence": 1,
            "time": {"kind": "seconds", "value": 5.0},
            "attacker": {"slot": 2, "generation": 0},
            "inflictor": null,
            "weapon": "q2:blaster",
            "weaponProvider": "q2:weapons",
            "combatProvider": "world:gameplay",
            "inventoryProvider": "world:gameplay",
            "movementProvider": "world:movement",
            "cause": {
                "kind": "q2",
                "meansOfDeath": 5,
                "damageFlags": 0,
                "native": {"edition": "classic", "game": "base", "value": 3},
            },
        });
        let parsed = read_q2_attack_checkpoint(&SaveReader::with_path(&attack, "attack")).unwrap();
        match parsed.cause {
            Q2AttackCause::Q2 { native: Some(Q2NativeCause::Classic { game, value }), .. } => {
                assert_eq!(game, "base");
                assert_eq!(value, 3);
            }
            _ => panic!("expected classic native cause"),
        }
        assert_eq!(parsed.time, SourceTime::Seconds(5.0));
    }

    #[test]
    fn rejects_bad_checkpoint() {
        let mut value = checkpoint_value_json();
        value["version"] = json!(2);
        assert!(read_q2_foundation_checkpoint(&SaveReader::with_path(&value, "q2-foundation")).is_err());
        let mut value = checkpoint_value_json();
        value["entities"][0]["values"]["solid"] = json!("sphere");
        assert!(read_q2_foundation_checkpoint(&SaveReader::with_path(&value, "q2-foundation")).is_err());
    }
}
