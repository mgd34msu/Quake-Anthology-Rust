// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 foundation checkpoint reader and encoder.
//! Port of `src/persistence/q1-foundation.ts` (`readQ1FoundationCheckpoint`,
//! `encodeQ1FoundationCheckpoint`, `decodeQ1FoundationCheckpoint`); the
//! format constants and captured-field tables live in quake-content.
//! Id tables come from `src/content/q1/foundation/types.ts` and `entity.ts`.

use serde_json::{json, Value};

use crate::save_image::SavedActorId;
use crate::save_profiles::{read_bounds, read_vector};
use crate::save_value::{decode_checkpoint_value, encode_checkpoint_value, namespaced, SaveFormatError, SaveReader};

/// All Q1 weapon ids (base + modules).
pub const Q1_WEAPON_IDS: [&str; 20] = [
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "rocketlauncher",
    "lightning",
    "hipnotic:laser",
    "hipnotic:mjolnir",
    "hipnotic:proximity",
    "rogue:lava-nailgun",
    "rogue:lava-supernailgun",
    "rogue:multi-grenade",
    "rogue:multi-rocket",
    "rogue:plasma",
    "rogue:grapple",
    "mg3:laser",
    "mg3:mjolnir",
    "ctf:grapple",
];

/// All Q1 powerup ids.
pub const Q1_POWERUP_IDS: [&str; 12] = [
    "quad",
    "invulnerability",
    "invisibility",
    "suit",
    "hipnotic:wetsuit",
    "hipnotic:empathy",
    "rogue:shield",
    "rogue:antigrav",
    "mg3:lavasuit",
    "q3:haste",
    "q3:regen",
    "q3:flight",
];

/// All Q1 monster species.
pub const Q1_MONSTER_SPECIES: [&str; 28] = [
    "army",
    "dog",
    "knight",
    "enforcer",
    "demon",
    "ogre",
    "hellknight",
    "shambler",
    "wizard",
    "shalrath",
    "tarbaby",
    "fish",
    "zombie",
    "boss",
    "oldone",
    "gremlin",
    "scourge",
    "armagon",
    "spikemine",
    "decoy",
    "eel",
    "sword",
    "wrath",
    "super-wrath",
    "mummy",
    "lava-man",
    "morph",
    "dragon",
];

/// A 3D vector checkpoint field.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// A bounds checkpoint field.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Bounds {
    pub min: Q1Vec3,
    pub max: Q1Vec3,
}

impl Q1Vec3 {
    pub fn to_value(&self) -> Value {
        json!({"x": self.x, "y": self.y, "z": self.z})
    }
}

impl Q1Bounds {
    pub fn to_value(&self) -> Value {
        json!({"min": self.min.to_value(), "max": self.max.to_value()})
    }
}

/// Every mutable builtin source field outside shared stores.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1EntitySourceState {
    pub model: String,
    pub frame: f64,
    pub skin: f64,
    pub effects: f64,
    pub solid: String,
    pub movement: String,
    pub target: String,
    pub targetname: String,
    pub killtarget: String,
    pub message: String,
    pub delay: f64,
    pub spawnflags: f64,
    pub sounds: f64,
    pub wait: f64,
    pub speed: f64,
    pub damage: f64,
    pub max_health: f64,
    pub aimed_damage: bool,
    pub next_think: f64,
    pub original_model: String,
    pub pos1: Q1Vec3,
    pub pos2: Q1Vec3,
    pub dest1: Q1Vec3,
    pub dest2: Q1Vec3,
    pub movedir: Q1Vec3,
    pub mangle: Q1Vec3,
    pub state: String,
    pub trigger_bounds: Option<Q1Bounds>,
    pub attack_finished: f64,
    pub count: f64,
    pub activated: bool,
    pub projectile: Option<String>,
    pub projectile_weapon: Option<String>,
    pub angular_velocity: Q1Vec3,
    pub water_level: f64,
    pub water_type: i64,
    pub movement_flags: f64,
    pub ideal_yaw: f64,
    pub yaw_speed: f64,
    pub attack_state: String,
}

/// One saved QuakeC key/value pair.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1FieldPair {
    pub key: String,
    pub value: String,
}

/// One saved entity reference.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Reference {
    pub key: String,
    pub actor: Option<SavedActorId>,
}

/// Version 5 grunt/dog frame-sequence cursor.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1LegacyAnimation {
    pub mode: String,
    pub first_frame: f64,
    pub frame_index: f64,
}

/// One saved monster.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SavedMonster {
    pub species: String,
    pub mode: String,
    pub enemy: Option<SavedActorId>,
    pub old_enemy: Option<SavedActorId>,
    pub path: String,
    pub pause_until: f64,
    pub attack_finished: f64,
    pub pain_finished: f64,
    pub search_until: f64,
    pub refired: bool,
    pub legacy_animation: Option<Q1LegacyAnimation>,
}

/// One saved move.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SavedMove {
    pub destination: Q1Vec3,
    pub done: String,
}

/// Saved actor callbacks.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SavedCallbacks {
    pub think: Option<String>,
    pub use_: Option<String>,
    pub touch: Option<String>,
    pub pain: Option<String>,
    pub die: Option<String>,
    pub blocked: Option<String>,
    pub path_end: Option<String>,
}

/// One saved entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SavedEntity {
    pub actor: SavedActorId,
    pub source_slot: Option<i64>,
    pub actor_provider: String,
    pub classname: String,
    pub source_ordinal: Option<i64>,
    pub state: Q1EntitySourceState,
    pub fields: Vec<Q1FieldPair>,
    pub references: Vec<Q1Reference>,
    pub owner: Option<SavedActorId>,
    pub activator: Option<SavedActorId>,
    pub door_group: Vec<SavedActorId>,
    pub monster: Option<Q1SavedMonster>,
    pub saved_move: Option<Q1SavedMove>,
    pub callbacks: Q1SavedCallbacks,
}

/// Saved player state (alpha/scale are optional on read, defaulting to 0).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SavedPlayerState {
    pub alpha: f64,
    pub scale: f64,
    pub weapon: String,
    pub primary_holstered: bool,
    pub attack_held: bool,
    pub jump_held: bool,
    pub teleport_until: f64,
    pub attack_finished: f64,
    pub weapon_frame: f64,
    pub weapon_animation_at: f64,
    pub weapon_animation_base: f64,
    pub continuous_firing: bool,
    pub next_weapon_frame: f64,
    pub lightning_sound_at: f64,
    pub punch_angles: Q1Vec3,
    pub nail_side: f64,
    pub max_health: f64,
    pub mega_rot_at: f64,
    pub hostile_until: f64,
    pub view_angles: Q1Vec3,
    pub water_level: f64,
    pub air_finished: f64,
    pub drown_damage: f64,
    pub drown_at: f64,
    pub hazard_at: f64,
    pub auto_switch: String,
}

/// One saved powerup.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SavedPowerup {
    pub kind: String,
    pub expires: f64,
}

/// One saved player.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SavedPlayer {
    pub actor: SavedActorId,
    pub actor_provider: String,
    pub state: Q1SavedPlayerState,
    pub powerups: Vec<Q1SavedPowerup>,
}

/// Saved intermission.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Intermission {
    pub map: String,
    pub cause: Option<SavedActorId>,
    pub exit_after: f64,
}

/// One saved state extension.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Extension {
    pub id: String,
    pub bytes: Vec<u8>,
}

/// Precache tables checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1PrecacheTables {
    pub phase: String,
    pub models: Vec<String>,
    pub sounds: Vec<String>,
}

/// View basis checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Basis {
    pub forward: Q1Vec3,
    pub right: Q1Vec3,
    pub up: Q1Vec3,
}

/// The q1-foundation checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1FoundationCheckpoint {
    pub provider: String,
    pub format: String,
    pub version: i64,
    pub precaches: Q1PrecacheTables,
    pub edition: String,
    pub time: f64,
    pub frame_seconds: f64,
    pub force_retouch: f64,
    pub basis: Q1Basis,
    pub sequence: i64,
    pub next_dynamic_slot: i64,
    pub total_secrets: f64,
    pub found_secrets: f64,
    pub total_monsters: f64,
    pub killed_monsters: f64,
    pub world_type: f64,
    pub map_name: String,
    pub world: Option<SavedActorId>,
    pub sight_entity: Option<SavedActorId>,
    pub sight_time: f64,
    pub intermission: Option<Q1Intermission>,
    pub entities: Vec<Q1SavedEntity>,
    pub players: Vec<Q1SavedPlayer>,
    pub extensions: Vec<Q1Extension>,
}

/// SavedActorId from a `slot`/`generation` reader.
pub fn read_saved_actor(reader: &SaveReader<'_>) -> Result<SavedActorId, SaveFormatError> {
    Ok(SavedActorId {
        slot: reader.field("slot")?.integer(0)?,
        generation: reader.field("generation")?.integer(0)?,
    })
}

fn read_vec3(reader: &SaveReader<'_>) -> Result<Q1Vec3, SaveFormatError> {
    let (x, y, z) = read_vector(reader)?;
    Ok(Q1Vec3 { x, y, z })
}

fn read_bounds3(reader: &SaveReader<'_>) -> Result<Q1Bounds, SaveFormatError> {
    let [min, max] = read_bounds(reader)?;
    Ok(Q1Bounds {
        min: Q1Vec3 {
            x: min.0,
            y: min.1,
            z: min.2,
        },
        max: Q1Vec3 {
            x: max.0,
            y: max.1,
            z: max.2,
        },
    })
}

fn read_source_state(reader: &SaveReader<'_>) -> Result<Q1EntitySourceState, SaveFormatError> {
    let n = |name: &str| reader.field(name).and_then(|f| f.number());
    let s = |name: &str| reader.field(name).and_then(|f| f.string());
    let v = |name: &str| reader.field(name).and_then(|f| read_vec3(&f));
    Ok(Q1EntitySourceState {
        model: s("model")?,
        frame: n("frame")?,
        skin: n("skin")?,
        effects: n("effects")?,
        solid: reader.field("solid")?.choice(&["none", "trigger", "bbox", "slidebox", "bsp", "corpse"])?,
        movement: reader.field("movement")?.choice(&[
            "none", "push", "step", "toss", "bounce", "fly", "flymissile", "noclip", "gib",
        ])?,
        target: s("target")?,
        targetname: s("targetname")?,
        killtarget: s("killtarget")?,
        message: s("message")?,
        delay: n("delay")?,
        spawnflags: n("spawnflags")?,
        sounds: n("sounds")?,
        wait: n("wait")?,
        speed: n("speed")?,
        damage: n("damage")?,
        max_health: n("maxHealth")?,
        aimed_damage: reader.field("aimedDamage")?.boolean()?,
        next_think: n("nextThink")?,
        original_model: s("originalModel")?,
        pos1: v("pos1")?,
        pos2: v("pos2")?,
        dest1: v("dest1")?,
        dest2: v("dest2")?,
        movedir: v("movedir")?,
        mangle: v("mangle")?,
        state: reader.field("state")?.choice(&["bottom", "up", "top", "down"])?,
        trigger_bounds: reader
            .field("triggerBounds")?
            .nullable(|v| read_bounds3(&v))?,
        attack_finished: n("attackFinished")?,
        count: n("count")?,
        activated: reader.field("activated")?.boolean()?,
        projectile: reader.field("projectile")?.nullable(|r| {
            r.choice(&["rocket", "grenade", "spike", "superspike"])
        })?,
        projectile_weapon: reader
            .field("projectileWeapon")?
            .nullable(|r| r.choice(&Q1_WEAPON_IDS))?,
        angular_velocity: v("angularVelocity")?,
        water_level: n("waterLevel")?,
        water_type: reader.field("waterType")?.choice_i64(&[0, -1, -2, -3, -4, -5, -6])?,
        movement_flags: n("movementFlags")?,
        ideal_yaw: n("idealYaw")?,
        yaw_speed: n("yawSpeed")?,
        attack_state: reader.field("attackState")?.choice(&["straight", "melee", "missile", "dodging"])?,
    })
}

/// Version 5 monsters carried the grunt and dog sequence cursor; version 6
/// keeps that animation state in the base controller.
fn read_saved_monster(reader: &SaveReader<'_>, legacy: bool) -> Result<Q1SavedMonster, SaveFormatError> {
    let species = reader.field("species")?.choice(&Q1_MONSTER_SPECIES)?;
    let enemy = reader.field("enemy")?.nullable(|v| read_saved_actor(&v))?;
    let old_enemy = reader.field("oldEnemy")?.nullable(|v| read_saved_actor(&v))?;
    let path = reader.field("path")?.string()?;
    let pause_until = reader.field("pauseUntil")?.number()?;
    let attack_finished = reader.field("attackFinished")?.number()?;
    let pain_finished = reader.field("painFinished")?.number()?;
    let search_until = reader.field("searchUntil")?.number()?;
    let refired = reader.field("refired")?.boolean()?;
    if !legacy {
        return Ok(Q1SavedMonster {
            species,
            mode: reader.field("mode")?.choice(&["stand", "walk", "run"])?,
            enemy,
            old_enemy,
            path,
            pause_until,
            attack_finished,
            pain_finished,
            search_until,
            refired,
            legacy_animation: None,
        });
    }
    let full = reader.field("mode")?.choice(&["stand", "walk", "run", "attack", "leap", "pain", "death"])?;
    let _ = reader.field("deathDrop")?.boolean()?;
    let _ = reader.field("sequence")?.list(|frame| frame.number())?;
    let mode = if full == "stand" || full == "walk" {
        full.clone()
    } else {
        "run".to_string()
    };
    Ok(Q1SavedMonster {
        species,
        mode,
        enemy,
        old_enemy,
        path,
        pause_until,
        attack_finished,
        pain_finished,
        search_until,
        refired,
        legacy_animation: Some(Q1LegacyAnimation {
            mode: full,
            first_frame: reader.field("firstFrame")?.number()?,
            frame_index: reader.field("frameIndex")?.number()?,
        }),
    })
}

fn read_saved_entity(reader: &SaveReader<'_>, legacy: bool) -> Result<Q1SavedEntity, SaveFormatError> {
    let callbacks = reader.field("callbacks")?;
    let name = |key: &str| callbacks.field(key).and_then(|f| f.nullable(|v| v.string()));
    Ok(Q1SavedEntity {
        actor: read_saved_actor(&reader.field("actor")?)?,
        source_slot: reader
            .field("sourceSlot")?
            .nullable(|v| v.integer(0))?,
        actor_provider: namespaced(&reader.field("actorProvider")?)?,
        classname: reader.field("classname")?.string()?,
        source_ordinal: reader
            .field("sourceOrdinal")?
            .nullable(|v| v.integer(i64::MIN))?,
        state: read_source_state(&reader.field("state")?)?,
        fields: reader.field("fields")?.list(|entry| {
            Ok(Q1FieldPair {
                key: entry.field("key")?.string()?,
                value: entry.field("value")?.string()?,
            })
        })?,
        references: reader.field("references")?.list(|entry| {
            Ok(Q1Reference {
                key: entry.field("key")?.string()?,
                actor: entry.field("actor")?.nullable(|v| read_saved_actor(&v))?,
            })
        })?,
        owner: reader.field("owner")?.nullable(|v| read_saved_actor(&v))?,
        activator: reader.field("activator")?.nullable(|v| read_saved_actor(&v))?,
        door_group: reader.field("doorGroup")?.list(|entry| read_saved_actor(&entry))?,
        monster: reader
            .field("monster")?
            .nullable(|v| read_saved_monster(&v, legacy))?,
        saved_move: reader.field("move")?.nullable(|value| {
            Ok(Q1SavedMove {
                destination: read_vec3(&value.field("destination")?)?,
                done: value.field("done")?.string()?,
            })
        })?,
        callbacks: Q1SavedCallbacks {
            think: name("think")?,
            use_: name("use")?,
            touch: name("touch")?,
            pain: name("pain")?,
            die: name("die")?,
            blocked: name("blocked")?,
            path_end: name("pathEnd")?,
        },
    })
}

fn read_saved_player(reader: &SaveReader<'_>) -> Result<Q1SavedPlayer, SaveFormatError> {
    let state = reader.field("state")?;
    let n = |name: &str| state.field(name).and_then(|f| f.number());
    let alpha = if state.field("alpha")?.raw().is_none() {
        0.0
    } else {
        n("alpha")?
    };
    let scale = if state.field("scale")?.raw().is_none() {
        0.0
    } else {
        n("scale")?
    };
    Ok(Q1SavedPlayer {
        actor: read_saved_actor(&reader.field("actor")?)?,
        actor_provider: namespaced(&reader.field("actorProvider")?)?,
        state: Q1SavedPlayerState {
            alpha,
            scale,
            weapon: state.field("weapon")?.choice(&Q1_WEAPON_IDS)?,
            primary_holstered: state.field("primaryHolstered")?.boolean()?,
            attack_held: state.field("attackHeld")?.boolean()?,
            jump_held: state.field("jumpHeld")?.boolean()?,
            teleport_until: n("teleportUntil")?,
            attack_finished: n("attackFinished")?,
            weapon_frame: n("weaponFrame")?,
            weapon_animation_at: n("weaponAnimationAt")?,
            weapon_animation_base: n("weaponAnimationBase")?,
            continuous_firing: state.field("continuousFiring")?.boolean()?,
            next_weapon_frame: n("nextWeaponFrame")?,
            lightning_sound_at: n("lightningSoundAt")?,
            punch_angles: read_vec3(&state.field("punchAngles")?)?,
            nail_side: n("nailSide")?,
            max_health: n("maxHealth")?,
            mega_rot_at: n("megaRotAt")?,
            hostile_until: n("hostileUntil")?,
            view_angles: read_vec3(&state.field("viewAngles")?)?,
            water_level: n("waterLevel")?,
            air_finished: n("airFinished")?,
            drown_damage: n("drownDamage")?,
            drown_at: n("drownAt")?,
            hazard_at: n("hazardAt")?,
            auto_switch: state.field("autoSwitch")?.choice(&["always", "new", "never"])?,
        },
        powerups: reader.field("powerups")?.list(|entry| {
            Ok(Q1SavedPowerup {
                kind: entry.field("kind")?.choice(&Q1_POWERUP_IDS)?,
                expires: entry.field("expires")?.number()?,
            })
        })?,
    })
}

/// Read a q1-foundation checkpoint.
pub fn read_q1_foundation_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q1FoundationCheckpoint, SaveFormatError> {
    let legacy = reader.field("version")?.integer(0)? == 5;
    let n = |name: &str| reader.field(name).and_then(|f| f.number());
    let basis = reader.field("basis")?;
    let precaches = reader.field("precaches")?;
    Ok(Q1FoundationCheckpoint {
        provider: namespaced(&reader.field("provider")?)?,
        format: reader.field("format")?.literal_string("q1-foundation")?,
        version: reader.field("version")?.choice_i64(&[5, 6])?,
        precaches: Q1PrecacheTables {
            phase: precaches.field("phase")?.choice(&["loading", "frozen"])?,
            models: precaches.field("models")?.list(|v| v.string())?,
            sounds: precaches.field("sounds")?.list(|v| v.string())?,
        },
        edition: reader.field("edition")?.choice(&["classic", "rerelease"])?,
        time: n("time")?,
        frame_seconds: n("frameSeconds")?,
        force_retouch: n("forceRetouch")?,
        basis: Q1Basis {
            forward: read_vec3(&basis.field("forward")?)?,
            right: read_vec3(&basis.field("right")?)?,
            up: read_vec3(&basis.field("up")?)?,
        },
        sequence: reader.field("sequence")?.integer(0)?,
        next_dynamic_slot: reader.field("nextDynamicSlot")?.integer(0)?,
        total_secrets: n("totalSecrets")?,
        found_secrets: n("foundSecrets")?,
        total_monsters: n("totalMonsters")?,
        killed_monsters: n("killedMonsters")?,
        world_type: n("worldType")?,
        map_name: reader.field("mapName")?.string()?,
        world: reader.field("world")?.nullable(|v| read_saved_actor(&v))?,
        sight_entity: reader.field("sightEntity")?.nullable(|v| read_saved_actor(&v))?,
        sight_time: n("sightTime")?,
        intermission: reader.field("intermission")?.nullable(|value| {
            Ok(Q1Intermission {
                map: value.field("map")?.string()?,
                cause: value.field("cause")?.nullable(|v| read_saved_actor(&v))?,
                exit_after: value.field("exitAfter")?.number()?,
            })
        })?,
        entities: reader
            .field("entities")?
            .list(|entry| read_saved_entity(&entry, legacy))?,
        players: reader.field("players")?.list(|entry| read_saved_player(&entry))?,
        extensions: reader.field("extensions")?.list(|entry| {
            Ok(Q1Extension {
                id: entry.field("id")?.string()?,
                bytes: entry.field("bytes")?.bytes()?,
            })
        })?,
    })
}

fn actor_value(actor: &SavedActorId) -> Value {
    json!({"slot": actor.slot, "generation": actor.generation})
}

fn actor_option(actor: &Option<SavedActorId>) -> Value {
    match actor {
        Some(saved) => actor_value(saved),
        None => Value::Null,
    }
}

fn bytes_value(bytes: &[u8]) -> Value {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    json!(format!("bytes:{}", STANDARD.encode(bytes)))
}

impl Q1EntitySourceState {
    fn to_value(&self) -> Value {
        json!({
            "model": self.model,
            "frame": self.frame,
            "skin": self.skin,
            "effects": self.effects,
            "solid": self.solid,
            "movement": self.movement,
            "target": self.target,
            "targetname": self.targetname,
            "killtarget": self.killtarget,
            "message": self.message,
            "delay": self.delay,
            "spawnflags": self.spawnflags,
            "sounds": self.sounds,
            "wait": self.wait,
            "speed": self.speed,
            "damage": self.damage,
            "maxHealth": self.max_health,
            "aimedDamage": self.aimed_damage,
            "nextThink": self.next_think,
            "originalModel": self.original_model,
            "pos1": self.pos1.to_value(),
            "pos2": self.pos2.to_value(),
            "dest1": self.dest1.to_value(),
            "dest2": self.dest2.to_value(),
            "movedir": self.movedir.to_value(),
            "mangle": self.mangle.to_value(),
            "state": self.state,
            "triggerBounds": match &self.trigger_bounds {
                Some(bounds) => bounds.to_value(),
                None => Value::Null,
            },
            "attackFinished": self.attack_finished,
            "count": self.count,
            "activated": self.activated,
            "projectile": match &self.projectile {
                Some(projectile) => json!(projectile),
                None => Value::Null,
            },
            "projectileWeapon": match &self.projectile_weapon {
                Some(weapon) => json!(weapon),
                None => Value::Null,
            },
            "angularVelocity": self.angular_velocity.to_value(),
            "waterLevel": self.water_level,
            "waterType": self.water_type,
            "movementFlags": self.movement_flags,
            "idealYaw": self.ideal_yaw,
            "yawSpeed": self.yaw_speed,
            "attackState": self.attack_state,
        })
    }
}

impl Q1SavedMonster {
    fn to_value(&self, legacy: bool) -> Value {
        let mut value = json!({
            "species": self.species,
            "enemy": actor_option(&self.enemy),
            "oldEnemy": actor_option(&self.old_enemy),
            "path": self.path,
            "pauseUntil": self.pause_until,
            "attackFinished": self.attack_finished,
            "painFinished": self.pain_finished,
            "searchUntil": self.search_until,
            "refired": self.refired,
        });
        if legacy {
            let animation = self.legacy_animation.as_ref().expect("legacy monster");
            value["mode"] = json!(animation.mode);
            value["deathDrop"] = json!(false);
            value["sequence"] = json!([]);
            value["firstFrame"] = json!(animation.first_frame);
            value["frameIndex"] = json!(animation.frame_index);
        } else {
            value["mode"] = json!(self.mode);
        }
        value
    }
}

impl Q1SavedEntity {
    fn to_value(&self, legacy: bool) -> Value {
        json!({
            "actor": actor_value(&self.actor),
            "sourceSlot": match self.source_slot {
                Some(slot) => json!(slot),
                None => Value::Null,
            },
            "actorProvider": self.actor_provider,
            "classname": self.classname,
            "sourceOrdinal": match self.source_ordinal {
                Some(ordinal) => json!(ordinal),
                None => Value::Null,
            },
            "state": self.state.to_value(),
            "fields": self.fields.iter().map(|pair| json!({
                "key": pair.key, "value": pair.value,
            })).collect::<Vec<_>>(),
            "references": self.references.iter().map(|reference| json!({
                "key": reference.key,
                "actor": actor_option(&reference.actor),
            })).collect::<Vec<_>>(),
            "owner": actor_option(&self.owner),
            "activator": actor_option(&self.activator),
            "doorGroup": self.door_group.iter().map(actor_value).collect::<Vec<_>>(),
            "monster": match &self.monster {
                Some(monster) => monster.to_value(legacy),
                None => Value::Null,
            },
            "move": match &self.saved_move {
                Some(saved) => json!({
                    "destination": saved.destination.to_value(),
                    "done": saved.done,
                }),
                None => Value::Null,
            },
            "callbacks": json!({
                "think": self.callbacks.think,
                "use": self.callbacks.use_,
                "touch": self.callbacks.touch,
                "pain": self.callbacks.pain,
                "die": self.callbacks.die,
                "blocked": self.callbacks.blocked,
                "pathEnd": self.callbacks.path_end,
            }),
        })
    }
}

impl Q1SavedPlayer {
    fn to_value(&self) -> Value {
        let state = &self.state;
        json!({
            "actor": actor_value(&self.actor),
            "actorProvider": self.actor_provider,
            "state": json!({
                "alpha": state.alpha,
                "scale": state.scale,
                "weapon": state.weapon,
                "primaryHolstered": state.primary_holstered,
                "attackHeld": state.attack_held,
                "jumpHeld": state.jump_held,
                "teleportUntil": state.teleport_until,
                "attackFinished": state.attack_finished,
                "weaponFrame": state.weapon_frame,
                "weaponAnimationAt": state.weapon_animation_at,
                "weaponAnimationBase": state.weapon_animation_base,
                "continuousFiring": state.continuous_firing,
                "nextWeaponFrame": state.next_weapon_frame,
                "lightningSoundAt": state.lightning_sound_at,
                "punchAngles": state.punch_angles.to_value(),
                "nailSide": state.nail_side,
                "maxHealth": state.max_health,
                "megaRotAt": state.mega_rot_at,
                "hostileUntil": state.hostile_until,
                "viewAngles": state.view_angles.to_value(),
                "waterLevel": state.water_level,
                "airFinished": state.air_finished,
                "drownDamage": state.drown_damage,
                "drownAt": state.drown_at,
                "hazardAt": state.hazard_at,
                "autoSwitch": state.auto_switch,
            }),
            "powerups": self.powerups.iter().map(|power| json!({
                "kind": power.kind,
                "expires": power.expires,
            })).collect::<Vec<_>>(),
        })
    }
}

impl Q1FoundationCheckpoint {
    fn to_value(&self) -> Value {
        let legacy = self.version == 5;
        json!({
            "provider": self.provider,
            "format": self.format,
            "version": self.version,
            "precaches": json!({
                "phase": self.precaches.phase,
                "models": self.precaches.models,
                "sounds": self.precaches.sounds,
            }),
            "edition": self.edition,
            "time": self.time,
            "frameSeconds": self.frame_seconds,
            "forceRetouch": self.force_retouch,
            "basis": json!({
                "forward": self.basis.forward.to_value(),
                "right": self.basis.right.to_value(),
                "up": self.basis.up.to_value(),
            }),
            "sequence": self.sequence,
            "nextDynamicSlot": self.next_dynamic_slot,
            "totalSecrets": self.total_secrets,
            "foundSecrets": self.found_secrets,
            "totalMonsters": self.total_monsters,
            "killedMonsters": self.killed_monsters,
            "worldType": self.world_type,
            "mapName": self.map_name,
            "world": actor_option(&self.world),
            "sightEntity": actor_option(&self.sight_entity),
            "sightTime": self.sight_time,
            "intermission": match &self.intermission {
                Some(intermission) => json!({
                    "map": intermission.map,
                    "cause": actor_option(&intermission.cause),
                    "exitAfter": intermission.exit_after,
                }),
                None => Value::Null,
            },
            "entities": self.entities.iter().map(|entity| entity.to_value(legacy)).collect::<Vec<_>>(),
            "players": self.players.iter().map(|player| player.to_value()).collect::<Vec<_>>(),
            "extensions": self.extensions.iter().map(|extension| json!({
                "id": extension.id,
                "bytes": bytes_value(&extension.bytes),
            })).collect::<Vec<_>>(),
        })
    }
}

/// Encode a q1-foundation checkpoint.
pub fn encode_q1_foundation_checkpoint(checkpoint: &Q1FoundationCheckpoint) -> Result<Vec<u8>, SaveFormatError> {
    encode_checkpoint_value(&checkpoint.to_value())
}

/// Decode a q1-foundation checkpoint.
pub fn decode_q1_foundation_checkpoint(bytes: &[u8]) -> Result<Q1FoundationCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q1_foundation_checkpoint(&SaveReader::with_path(&value, "q1-foundation"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vec3(x: f64, y: f64, z: f64) -> Q1Vec3 {
        Q1Vec3 { x, y, z }
    }

    fn source_state() -> Q1EntitySourceState {
        Q1EntitySourceState {
            model: "progs/army.mdl".to_string(),
            frame: 1.0,
            skin: 0.0,
            effects: 0.0,
            solid: "bbox".to_string(),
            movement: "step".to_string(),
            target: "".to_string(),
            targetname: "army1".to_string(),
            killtarget: "".to_string(),
            message: "".to_string(),
            delay: 0.0,
            spawnflags: 0.0,
            sounds: 0.0,
            wait: 0.0,
            speed: 0.0,
            damage: 0.0,
            max_health: 20.0,
            aimed_damage: false,
            next_think: 0.0,
            original_model: "".to_string(),
            pos1: vec3(0.0, 0.0, 0.0),
            pos2: vec3(0.0, 0.0, 0.0),
            dest1: vec3(0.0, 0.0, 0.0),
            dest2: vec3(0.0, 0.0, 0.0),
            movedir: vec3(0.0, 0.0, 0.0),
            mangle: vec3(0.0, 0.0, 0.0),
            state: "bottom".to_string(),
            trigger_bounds: Some(Q1Bounds {
                min: vec3(-16.0, -16.0, -24.0),
                max: vec3(16.0, 16.0, 32.0),
            }),
            attack_finished: 0.0,
            count: 0.0,
            activated: false,
            projectile: None,
            projectile_weapon: None,
            angular_velocity: vec3(0.0, 0.0, 0.0),
            water_level: 0.0,
            water_type: 0,
            movement_flags: 0.0,
            ideal_yaw: 90.0,
            yaw_speed: 0.0,
            attack_state: "straight".to_string(),
        }
    }

    fn sample(version: i64) -> Q1FoundationCheckpoint {
        let monster = Q1SavedMonster {
            species: "army".to_string(),
            mode: if version == 5 { "run".to_string() } else { "walk".to_string() },
            enemy: Some(SavedActorId {
                slot: 1,
                generation: 0,
            }),
            old_enemy: None,
            path: "path1".to_string(),
            pause_until: 1.5,
            attack_finished: 2.5,
            pain_finished: 3.5,
            search_until: 4.5,
            refired: false,
            legacy_animation: if version == 5 {
                Some(Q1LegacyAnimation {
                    mode: "leap".to_string(),
                    first_frame: 3.0,
                    frame_index: 1.0,
                })
            } else {
                None
            },
        };
        Q1FoundationCheckpoint {
            provider: "q1:official".to_string(),
            format: "q1-foundation".to_string(),
            version,
            precaches: Q1PrecacheTables {
                phase: "frozen".to_string(),
                models: vec!["progs/player.mdl".to_string()],
                sounds: vec!["misc/talk.wav".to_string()],
            },
            edition: "classic".to_string(),
            time: 12.0,
            frame_seconds: 0.1,
            force_retouch: 0.0,
            basis: Q1Basis {
                forward: vec3(1.0, 0.0, 0.0),
                right: vec3(0.0, 1.0, 0.0),
                up: vec3(0.0, 0.0, 1.0),
            },
            sequence: 4,
            next_dynamic_slot: 9,
            total_secrets: 3.0,
            found_secrets: 1.0,
            total_monsters: 42.0,
            killed_monsters: 7.0,
            world_type: 0.0,
            map_name: "maps/e1m1.bsp".to_string(),
            world: None,
            sight_entity: None,
            sight_time: 0.0,
            intermission: None,
            entities: vec![Q1SavedEntity {
                actor: SavedActorId {
                    slot: 2,
                    generation: 0,
                },
                source_slot: None,
                actor_provider: "q1:official".to_string(),
                classname: "monster_army".to_string(),
                source_ordinal: None,
                state: source_state(),
                fields: vec![Q1FieldPair {
                    key: "health".to_string(),
                    value: "20".to_string(),
                }],
                references: vec![],
                owner: None,
                activator: None,
                door_group: vec![],
                monster: Some(monster),
                saved_move: None,
                callbacks: Q1SavedCallbacks {
                    think: None,
                    use_: None,
                    touch: None,
                    pain: None,
                    die: None,
                    blocked: None,
                    path_end: None,
                },
            }],
            players: vec![Q1SavedPlayer {
                actor: SavedActorId {
                    slot: 1,
                    generation: 0,
                },
                actor_provider: "q1:official".to_string(),
                state: Q1SavedPlayerState {
                    alpha: 0.0,
                    scale: 0.0,
                    weapon: "shotgun".to_string(),
                    primary_holstered: false,
                    attack_held: false,
                    jump_held: false,
                    teleport_until: 0.0,
                    attack_finished: 0.0,
                    weapon_frame: 0.0,
                    weapon_animation_at: 0.0,
                    weapon_animation_base: 0.0,
                    continuous_firing: false,
                    next_weapon_frame: 0.0,
                    lightning_sound_at: 0.0,
                    punch_angles: vec3(0.0, 0.0, 0.0),
                    nail_side: 0.0,
                    max_health: 100.0,
                    mega_rot_at: 0.0,
                    hostile_until: 0.0,
                    view_angles: vec3(0.0, 90.0, 0.0),
                    water_level: 0.0,
                    air_finished: 0.0,
                    drown_damage: 0.0,
                    drown_at: 0.0,
                    hazard_at: 0.0,
                    auto_switch: "new".to_string(),
                },
                powerups: vec![Q1SavedPowerup {
                    kind: "quad".to_string(),
                    expires: 30.0,
                }],
            }],
            extensions: vec![Q1Extension {
                id: "test".to_string(),
                bytes: vec![1, 2, 3],
            }],
        }
    }

    #[test]
    fn round_trips_v6() {
        let checkpoint = sample(6);
        let bytes = encode_q1_foundation_checkpoint(&checkpoint).unwrap();
        let decoded = decode_q1_foundation_checkpoint(&bytes).unwrap();
        assert_eq!(decoded, checkpoint);
    }

    #[test]
    fn round_trips_v5_legacy() {
        let checkpoint = sample(5);
        let bytes = encode_q1_foundation_checkpoint(&checkpoint).unwrap();
        let decoded = decode_q1_foundation_checkpoint(&bytes).unwrap();
        assert_eq!(decoded, checkpoint);
        let monster = decoded.entities[0].monster.as_ref().unwrap();
        assert_eq!(monster.mode, "run");
        assert_eq!(monster.legacy_animation.as_ref().unwrap().mode, "leap");
    }

    #[test]
    fn readers_validate() {
        assert_eq!(Q1_WEAPON_IDS.len(), 20);
        assert_eq!(Q1_POWERUP_IDS.len(), 12);
        assert_eq!(Q1_MONSTER_SPECIES.len(), 28);
        let checkpoint = sample(6);
        let mut value = checkpoint.to_value();
        value["version"] = json!(7);
        let reader = SaveReader::with_path(&value, "q1-foundation");
        assert!(read_q1_foundation_checkpoint(&reader).is_err());
        let mut value = checkpoint.to_value();
        value["entities"][0]["monster"]["species"] = json!("dragon2");
        let reader = SaveReader::with_path(&value, "q1-foundation");
        assert!(read_q1_foundation_checkpoint(&reader).is_err());
        let mut value = checkpoint.to_value();
        value["players"][0]["state"]["alpha"] = json!(0.5);
        let reader = SaveReader::with_path(&value, "q1-foundation");
        let decoded = read_q1_foundation_checkpoint(&reader).unwrap();
        assert_eq!(decoded.players[0].state.alpha, 0.5);
    }
}
