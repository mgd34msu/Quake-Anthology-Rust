// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 players checkpoint.
//! Port of `src/persistence/q2-players.ts` (`readQ2PlayerStateCheckpoint`,
//! `readQ2PlayersCheckpoint`, `readQ2CharacterCheckpoint` and the
//! encode/decode trios).

use crate::armor::{read_armor, read_inventory_entry, ArmorState, InventoryEntry};
use crate::q1_foundation::read_saved_actor;
use crate::q2_foundation::{read_q2_attack_checkpoint, Q2AttackCheckpoint};
use crate::save_image::SavedActorId;
use crate::save_profiles::read_vector;
use crate::save_value::{decode_checkpoint_value, encode_checkpoint_value, namespaced, SaveFormatError, SaveReader};

/// Player carry state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerCarry {
    pub health: f64,
    pub maximum_health: f64,
    pub armor: ArmorState,
    pub inventory: Vec<InventoryEntry>,
    pub weapon: Option<String>,
    pub selected_item: Option<String>,
    pub score: f64,
    pub flags: f64,
    pub power_cubes: f64,
}

/// Player rules.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerRules {
    pub password: String,
    pub spectator_password: String,
    pub max_spectators: f64,
    pub cheats: bool,
    pub time_limit_minutes: f64,
    pub frag_limit: f64,
    pub map_list: Vec<String>,
    pub map_list_shuffle: bool,
    pub next_map: String,
    pub spawn_point: String,
    pub flood_messages: f64,
    pub flood_seconds: f64,
    pub flood_wait_seconds: f64,
    pub roll_speed: f64,
    pub roll_angle: f64,
    pub run_pitch: f64,
    pub run_roll: f64,
    pub bob_up: f64,
    pub bob_pitch: f64,
    pub bob_roll: f64,
    pub gun_offset: (f64, f64, f64),
}

/// Intermission landmark.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2IntermissionLandmark {
    pub player: SavedActorId,
    pub name: String,
    pub relative_origin: (f64, f64, f64),
    pub relative_velocity: (f64, f64, f64),
    pub relative_view_angles: (f64, f64, f64),
}

/// Intermission checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2PlayerIntermission {
    Playing,
    Intermission {
        map: String,
        started: f64,
        exit: bool,
        landmark: Option<Q2IntermissionLandmark>,
    },
}

/// One player state checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerState {
    pub slot: i64,
    pub entered_at: f64,
    pub use_q2_weapons: bool,
    pub use_q2_inventory: bool,
    pub spawn_inventory: Vec<InventoryEntry>,
    pub userinfo: String,
    pub name: String,
    pub skin: String,
    pub gender: String,
    pub fov: f64,
    pub hand: String,
    pub spectator: bool,
    pub requested_spectator: bool,
    pub connected: bool,
    pub dead: bool,
    pub gibbed: bool,
    pub noclip: bool,
    pub god: bool,
    pub notarget: bool,
    pub score: f64,
    pub ping: f64,
    pub respawn_time: f64,
    pub air_finished: f64,
    pub next_drown_time: f64,
    pub drown_damage: f64,
    pub old_water_level: f64,
    pub breather_sound: f64,
    pub pain_debounce: f64,
    pub damage_blood: f64,
    pub damage_armor: f64,
    pub damage_power_armor: f64,
    pub damage_knockback: f64,
    pub damage_from: (f64, f64, f64),
    pub damage_blend: (f64, f64, f64),
    pub damage_alpha: f64,
    pub bonus_alpha: f64,
    pub damage_pitch: f64,
    pub damage_roll: f64,
    pub damage_time: f64,
    pub power_armor_time: f64,
    pub fall_time: f64,
    pub fall_value: f64,
    pub landmark_free_fall: bool,
    pub landmark_noise_time: f64,
    pub old_velocity: (f64, f64, f64),
    pub old_view_angles: (f64, f64, f64),
    pub killer_yaw: f64,
    pub buttons: f64,
    pub latched_buttons: f64,
    pub weapon_thunk: bool,
    pub bob_time: f64,
    pub bob_move: f64,
    pub event: String,
    pub animation_priority: f64,
    pub animation_end: f64,
    pub animation_duck: bool,
    pub animation_run: bool,
    pub loop_sound: String,
    pub selected_item: Option<String>,
    pub jump_held: bool,
    pub show_scores: bool,
    pub show_inventory: bool,
    pub show_help: bool,
    pub help_changed: f64,
    pub game_help_changed: f64,
    pub chase_target: Option<SavedActorId>,
    pub coop_respawn: Option<Q2PlayerCarry>,
    pub flood_times: Vec<f64>,
    pub flood_lock_until: f64,
}

/// The q2-players checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayersCheckpoint {
    pub version: i64,
    pub corpse_index: i64,
    pub death_animation: f64,
    pub pain_animation: f64,
    pub rules: Q2PlayerRules,
    pub intermission: Q2PlayerIntermission,
    pub players: Vec<(SavedActorId, Q2PlayerState)>,
}

/// Character entity fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CharacterEntity {
    pub model: String,
    pub model2: String,
    pub model3: String,
    pub model4: String,
    pub skin: f64,
    pub frame: f64,
    pub old_frame: f64,
    pub scale: f64,
    pub effects: f64,
    pub render_flags: f64,
    pub flags: f64,
    pub server_flags: f64,
    pub view_height: f64,
    pub max_health: f64,
    pub sound: String,
    pub visible: bool,
}

/// The q2-character checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CharacterCheckpoint {
    pub version: i64,
    pub pain_index: f64,
    pub death_index: f64,
    pub state: Q2PlayerState,
    pub rules: Q2PlayerRules,
    pub last_attack: Option<Q2AttackCheckpoint>,
    pub entity: Q2CharacterEntity,
}

fn read_carry(reader: &SaveReader<'_>) -> Result<Q2PlayerCarry, SaveFormatError> {
    Ok(Q2PlayerCarry {
        health: reader.field("health")?.number()?,
        maximum_health: reader.field("maximumHealth")?.number()?,
        armor: read_armor(&reader.field("armor")?)?,
        inventory: reader.field("inventory")?.list(|entry| read_inventory_entry(&entry))?,
        weapon: reader.field("weapon")?.nullable(|v| v.string())?,
        selected_item: reader.field("selectedItem")?.nullable(|v| namespaced(&v))?,
        score: reader.field("score")?.number()?,
        flags: reader.field("flags")?.number()?,
        power_cubes: reader.field("powerCubes")?.number()?,
    })
}

fn read_rules(reader: &SaveReader<'_>) -> Result<Q2PlayerRules, SaveFormatError> {
    let n = |key: &str| reader.field(key).and_then(|f| f.number());
    let s = |key: &str| reader.field(key).and_then(|f| f.string());
    let shuffle_field = reader.field("mapListShuffle")?;
    let map_list_shuffle = if shuffle_field.raw().is_none() {
        false
    } else {
        shuffle_field.boolean()?
    };
    Ok(Q2PlayerRules {
        password: s("password")?,
        spectator_password: s("spectatorPassword")?,
        max_spectators: n("maxSpectators")?,
        cheats: reader.field("cheats")?.boolean()?,
        time_limit_minutes: n("timeLimitMinutes")?,
        frag_limit: n("fragLimit")?,
        map_list: reader.field("mapList")?.list(|v| v.string())?,
        map_list_shuffle,
        next_map: s("nextMap")?,
        spawn_point: s("spawnPoint")?,
        flood_messages: n("floodMessages")?,
        flood_seconds: n("floodSeconds")?,
        flood_wait_seconds: n("floodWaitSeconds")?,
        roll_speed: n("rollSpeed")?,
        roll_angle: n("rollAngle")?,
        run_pitch: n("runPitch")?,
        run_roll: n("runRoll")?,
        bob_up: n("bobUp")?,
        bob_pitch: n("bobPitch")?,
        bob_roll: n("bobRoll")?,
        gun_offset: read_vector(&reader.field("gunOffset")?)?,
    })
}

fn read_intermission(reader: &SaveReader<'_>) -> Result<Q2PlayerIntermission, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["playing", "intermission"])?;
    if kind == "playing" {
        Ok(Q2PlayerIntermission::Playing)
    } else {
        Ok(Q2PlayerIntermission::Intermission {
            map: reader.field("map")?.string()?,
            started: reader.field("started")?.number()?,
            exit: reader.field("exit")?.boolean()?,
            landmark: reader.field("landmark")?.nullable(|value| {
                Ok(Q2IntermissionLandmark {
                    player: read_saved_actor(&value.field("player")?)?,
                    name: value.field("name")?.string()?,
                    relative_origin: read_vector(&value.field("relativeOrigin")?)?,
                    relative_velocity: read_vector(&value.field("relativeVelocity")?)?,
                    relative_view_angles: read_vector(&value.field("relativeViewAngles")?)?,
                })
            })?,
        })
    }
}

/// Timers added after the first save revision read as expired from older saves.
fn optional_number(reader: &SaveReader<'_>, name: &str) -> Result<f64, SaveFormatError> {
    let field = reader.field(name)?;
    if field.raw().is_none() {
        Ok(0.0)
    } else {
        field.number()
    }
}

/// Read a player state checkpoint.
pub fn read_q2_player_state_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2PlayerState, SaveFormatError> {
    let n = |key: &str| reader.field(key).and_then(|f| f.number());
    let s = |key: &str| reader.field(key).and_then(|f| f.string());
    let b = |key: &str| reader.field(key).and_then(|f| f.boolean());
    let vector = |key: &str| reader.field(key).and_then(|f| read_vector(&f));
    Ok(Q2PlayerState {
        slot: reader.field("slot")?.integer(0)?,
        entered_at: n("enteredAt")?,
        use_q2_weapons: b("useQ2Weapons")?,
        use_q2_inventory: b("useQ2Inventory")?,
        spawn_inventory: reader
            .field("spawnInventory")?
            .list(|entry| read_inventory_entry(&entry))?,
        userinfo: s("userinfo")?,
        name: s("name")?,
        skin: s("skin")?,
        gender: reader.field("gender")?.choice(&["male", "female", "neutral"])?,
        fov: n("fov")?,
        hand: reader.field("hand")?.choice(&["right", "left", "center"])?,
        spectator: b("spectator")?,
        requested_spectator: b("requestedSpectator")?,
        connected: b("connected")?,
        dead: b("dead")?,
        gibbed: b("gibbed")?,
        noclip: b("noclip")?,
        god: b("god")?,
        notarget: b("notarget")?,
        score: n("score")?,
        ping: n("ping")?,
        respawn_time: n("respawnTime")?,
        air_finished: n("airFinished")?,
        next_drown_time: n("nextDrownTime")?,
        drown_damage: n("drownDamage")?,
        old_water_level: n("oldWaterLevel")?,
        breather_sound: n("breatherSound")?,
        pain_debounce: n("painDebounce")?,
        damage_blood: n("damageBlood")?,
        damage_armor: n("damageArmor")?,
        damage_power_armor: n("damagePowerArmor")?,
        damage_knockback: n("damageKnockback")?,
        damage_from: vector("damageFrom")?,
        damage_blend: vector("damageBlend")?,
        damage_alpha: n("damageAlpha")?,
        bonus_alpha: n("bonusAlpha")?,
        damage_pitch: n("damagePitch")?,
        damage_roll: n("damageRoll")?,
        damage_time: n("damageTime")?,
        power_armor_time: n("powerArmorTime")?,
        fall_time: n("fallTime")?,
        fall_value: n("fallValue")?,
        landmark_free_fall: b("landmarkFreeFall")?,
        landmark_noise_time: n("landmarkNoiseTime")?,
        old_velocity: vector("oldVelocity")?,
        old_view_angles: vector("oldViewAngles")?,
        killer_yaw: n("killerYaw")?,
        buttons: n("buttons")?,
        latched_buttons: n("latchedButtons")?,
        weapon_thunk: b("weaponThunk")?,
        bob_time: n("bobTime")?,
        bob_move: n("bobMove")?,
        event: s("event")?,
        animation_priority: n("animationPriority")?,
        animation_end: n("animationEnd")?,
        animation_duck: b("animationDuck")?,
        animation_run: b("animationRun")?,
        loop_sound: s("loopSound")?,
        selected_item: reader.field("selectedItem")?.nullable(|v| namespaced(&v))?,
        jump_held: false,
        show_scores: b("showScores")?,
        show_inventory: b("showInventory")?,
        show_help: b("showHelp")?,
        help_changed: optional_number(reader, "helpChanged")?,
        game_help_changed: optional_number(reader, "gameHelpChanged")?,
        chase_target: reader.field("chaseTarget")?.nullable(|v| read_saved_actor(&v))?,
        coop_respawn: reader.field("coopRespawn")?.nullable(|v| read_carry(&v))?,
        flood_times: reader.field("floodTimes")?.list(|value| value.number())?,
        flood_lock_until: n("floodLockUntil")?,
    })
}

/// Read the q2-players checkpoint.
pub fn read_q2_players_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2PlayersCheckpoint, SaveFormatError> {
    Ok(Q2PlayersCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        corpse_index: reader.field("corpseIndex")?.integer(0)?,
        death_animation: reader.field("deathAnimation")?.number()?,
        pain_animation: reader.field("painAnimation")?.number()?,
        rules: read_rules(&reader.field("rules")?)?,
        intermission: read_intermission(&reader.field("intermission")?)?,
        players: reader.field("players")?.list(|value| {
            Ok((
                read_saved_actor(&value.field("actor")?)?,
                read_q2_player_state_checkpoint(&value.field("state")?)?,
            ))
        })?,
    })
}

/// Read the q2-character checkpoint.
pub fn read_q2_character_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2CharacterCheckpoint, SaveFormatError> {
    let entity = reader.field("entity")?;
    let n = |key: &str| entity.field(key).and_then(|f| f.number());
    let s = |key: &str| entity.field(key).and_then(|f| f.string());
    Ok(Q2CharacterCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        pain_index: reader.field("painIndex")?.number()?,
        death_index: reader.field("deathIndex")?.number()?,
        state: read_q2_player_state_checkpoint(&reader.field("state")?)?,
        rules: read_rules(&reader.field("rules")?)?,
        last_attack: reader
            .field("lastAttack")?
            .nullable(|v| read_q2_attack_checkpoint(&v))?,
        entity: Q2CharacterEntity {
            model: s("model")?,
            model2: s("model2")?,
            model3: s("model3")?,
            model4: s("model4")?,
            skin: n("skin")?,
            frame: n("frame")?,
            old_frame: n("oldFrame")?,
            scale: n("scale")?,
            effects: n("effects")?,
            render_flags: n("renderFlags")?,
            flags: n("flags")?,
            server_flags: n("serverFlags")?,
            view_height: n("viewHeight")?,
            max_health: n("maxHealth")?,
            sound: s("sound")?,
            visible: entity.field("visible")?.boolean()?,
        },
    })
}

/// Encode a q2-players checkpoint.
pub fn encode_q2_players_checkpoint(
    checkpoint: &Q2PlayersCheckpoint,
) -> Result<Vec<u8>, SaveFormatError> {
    encode_checkpoint_value(&q2_players_value(checkpoint))
}

/// Decode a q2-players checkpoint.
pub fn decode_q2_players_checkpoint(bytes: &[u8]) -> Result<Q2PlayersCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q2_players_checkpoint(&SaveReader::with_path(&value, "q2-players"))
}

/// Encode a q2-character checkpoint.
pub fn encode_q2_character_checkpoint(
    checkpoint: &Q2CharacterCheckpoint,
) -> Result<Vec<u8>, SaveFormatError> {
    encode_checkpoint_value(&q2_character_value(checkpoint))
}

/// Decode a q2-character checkpoint.
pub fn decode_q2_character_checkpoint(bytes: &[u8]) -> Result<Q2CharacterCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q2_character_checkpoint(&SaveReader::with_path(&value, "q2-character"))
}

fn q2_players_value(checkpoint: &Q2PlayersCheckpoint) -> serde_json::Value {
    use serde_json::{json, Value};
    fn actor(saved: &SavedActorId) -> Value {
        json!({"slot": saved.slot, "generation": saved.generation})
    }
    fn vec3(v: &(f64, f64, f64)) -> Value {
        json!({"x": v.0, "y": v.1, "z": v.2})
    }
    fn carry(carry: &Q2PlayerCarry) -> Value {
        json!({
            "health": carry.health,
            "maximumHealth": carry.maximum_health,
            "armor": crate::armor::armor_value(&carry.armor),
            "inventory": carry.inventory.iter().map(crate::armor::inventory_entry_value).collect::<Vec<_>>(),
            "weapon": carry.weapon,
            "selectedItem": carry.selected_item,
            "score": carry.score,
            "flags": carry.flags,
            "powerCubes": carry.power_cubes,
        })
    }
    fn rules(rules: &Q2PlayerRules) -> Value {
        json!({
            "password": rules.password,
            "spectatorPassword": rules.spectator_password,
            "maxSpectators": rules.max_spectators,
            "cheats": rules.cheats,
            "timeLimitMinutes": rules.time_limit_minutes,
            "fragLimit": rules.frag_limit,
            "mapList": rules.map_list,
            "mapListShuffle": rules.map_list_shuffle,
            "nextMap": rules.next_map,
            "spawnPoint": rules.spawn_point,
            "floodMessages": rules.flood_messages,
            "floodSeconds": rules.flood_seconds,
            "floodWaitSeconds": rules.flood_wait_seconds,
            "rollSpeed": rules.roll_speed,
            "rollAngle": rules.roll_angle,
            "runPitch": rules.run_pitch,
            "runRoll": rules.run_roll,
            "bobUp": rules.bob_up,
            "bobPitch": rules.bob_pitch,
            "bobRoll": rules.bob_roll,
            "gunOffset": vec3(&rules.gun_offset),
        })
    }
    fn intermission(intermission: &Q2PlayerIntermission) -> Value {
        match intermission {
            Q2PlayerIntermission::Playing => json!({"kind": "playing"}),
            Q2PlayerIntermission::Intermission { map, started, exit, landmark } => {
                let mut value = json!({"kind": "intermission", "map": map, "started": started, "exit": exit});
                value["landmark"] = match landmark {
                    Some(landmark) => json!({
                        "player": actor(&landmark.player),
                        "name": landmark.name,
                        "relativeOrigin": vec3(&landmark.relative_origin),
                        "relativeVelocity": vec3(&landmark.relative_velocity),
                        "relativeViewAngles": vec3(&landmark.relative_view_angles),
                    }),
                    None => Value::Null,
                };
                value
            }
        }
    }
    fn state(state: &Q2PlayerState) -> Value {
        let mut value = json!({
            "slot": state.slot,
            "enteredAt": state.entered_at,
            "useQ2Weapons": state.use_q2_weapons,
            "useQ2Inventory": state.use_q2_inventory,
            "spawnInventory": state.spawn_inventory.iter().map(crate::armor::inventory_entry_value).collect::<Vec<_>>(),
            "userinfo": state.userinfo,
            "name": state.name,
            "skin": state.skin,
            "gender": state.gender,
            "fov": state.fov,
            "hand": state.hand,
            "spectator": state.spectator,
            "requestedSpectator": state.requested_spectator,
            "connected": state.connected,
            "dead": state.dead,
            "gibbed": state.gibbed,
            "noclip": state.noclip,
            "god": state.god,
            "notarget": state.notarget,
            "score": state.score,
            "ping": state.ping,
            "respawnTime": state.respawn_time,
            "airFinished": state.air_finished,
            "nextDrownTime": state.next_drown_time,
            "drownDamage": state.drown_damage,
            "oldWaterLevel": state.old_water_level,
            "breatherSound": state.breather_sound,
            "painDebounce": state.pain_debounce,
            "damageBlood": state.damage_blood,
            "damageArmor": state.damage_armor,
            "damagePowerArmor": state.damage_power_armor,
            "damageKnockback": state.damage_knockback,
            "damageFrom": vec3(&state.damage_from),
            "damageBlend": vec3(&state.damage_blend),
        });
        let mut rest = json!({
            "damageAlpha": state.damage_alpha,
            "bonusAlpha": state.bonus_alpha,
            "damagePitch": state.damage_pitch,
            "damageRoll": state.damage_roll,
            "damageTime": state.damage_time,
            "powerArmorTime": state.power_armor_time,
            "fallTime": state.fall_time,
            "fallValue": state.fall_value,
            "landmarkFreeFall": state.landmark_free_fall,
            "landmarkNoiseTime": state.landmark_noise_time,
            "oldVelocity": vec3(&state.old_velocity),
            "oldViewAngles": vec3(&state.old_view_angles),
            "killerYaw": state.killer_yaw,
            "buttons": state.buttons,
            "latchedButtons": state.latched_buttons,
            "weaponThunk": state.weapon_thunk,
            "bobTime": state.bob_time,
            "bobMove": state.bob_move,
            "event": state.event,
            "animationPriority": state.animation_priority,
            "animationEnd": state.animation_end,
            "animationDuck": state.animation_duck,
            "animationRun": state.animation_run,
            "loopSound": state.loop_sound,
            "selectedItem": state.selected_item,
            "showScores": state.show_scores,
            "showInventory": state.show_inventory,
            "showHelp": state.show_help,
            "helpChanged": state.help_changed,
            "gameHelpChanged": state.game_help_changed,
            "chaseTarget": match &state.chase_target {
                Some(saved) => actor(saved),
                None => Value::Null,
            },
            "coopRespawn": match &state.coop_respawn {
                Some(saved) => carry(saved),
                None => Value::Null,
            },
            "floodTimes": state.flood_times,
            "floodLockUntil": state.flood_lock_until,
        });
        value.as_object_mut().unwrap().extend(rest.as_object().unwrap().clone());
        value
    }
    json!({
        "version": checkpoint.version,
        "corpseIndex": checkpoint.corpse_index,
        "deathAnimation": checkpoint.death_animation,
        "painAnimation": checkpoint.pain_animation,
        "rules": rules(&checkpoint.rules),
        "intermission": intermission(&checkpoint.intermission),
        "players": checkpoint.players.iter().map(|(saved, saved_state)| json!({
            "actor": actor(saved),
            "state": state(saved_state),
        })).collect::<Vec<_>>(),
    })
}

fn q2_character_value(checkpoint: &Q2CharacterCheckpoint) -> serde_json::Value {
    use serde_json::{json, Value};
    fn vec3(v: &(f64, f64, f64)) -> Value {
        json!({"x": v.0, "y": v.1, "z": v.2})
    }
    fn rules(rules: &Q2PlayerRules) -> Value {
        json!({
            "password": rules.password,
            "spectatorPassword": rules.spectator_password,
            "maxSpectators": rules.max_spectators,
            "cheats": rules.cheats,
            "timeLimitMinutes": rules.time_limit_minutes,
            "fragLimit": rules.frag_limit,
            "mapList": rules.map_list,
            "mapListShuffle": rules.map_list_shuffle,
            "nextMap": rules.next_map,
            "spawnPoint": rules.spawn_point,
            "floodMessages": rules.flood_messages,
            "floodSeconds": rules.flood_seconds,
            "floodWaitSeconds": rules.flood_wait_seconds,
            "rollSpeed": rules.roll_speed,
            "rollAngle": rules.roll_angle,
            "runPitch": rules.run_pitch,
            "runRoll": rules.run_roll,
            "bobUp": rules.bob_up,
            "bobPitch": rules.bob_pitch,
            "bobRoll": rules.bob_roll,
            "gunOffset": vec3(&rules.gun_offset),
        })
    }
    fn state(state: &Q2PlayerState) -> Value {
        let mut inside = json!({
            "slot": state.slot,
            "enteredAt": state.entered_at,
            "useQ2Weapons": state.use_q2_weapons,
            "useQ2Inventory": state.use_q2_inventory,
            "spawnInventory": state.spawn_inventory.iter().map(crate::armor::inventory_entry_value).collect::<Vec<_>>(),
            "userinfo": state.userinfo,
            "name": state.name,
            "skin": state.skin,
            "gender": state.gender,
            "fov": state.fov,
            "hand": state.hand,
            "spectator": state.spectator,
            "requestedSpectator": state.requested_spectator,
            "connected": state.connected,
            "dead": state.dead,
            "gibbed": state.gibbed,
            "noclip": state.noclip,
            "god": state.god,
            "notarget": state.notarget,
            "score": state.score,
            "ping": state.ping,
            "respawnTime": state.respawn_time,
            "airFinished": state.air_finished,
            "nextDrownTime": state.next_drown_time,
            "drownDamage": state.drown_damage,
            "oldWaterLevel": state.old_water_level,
            "breatherSound": state.breather_sound,
            "painDebounce": state.pain_debounce,
            "damageBlood": state.damage_blood,
            "damageArmor": state.damage_armor,
            "damagePowerArmor": state.damage_power_armor,
            "damageKnockback": state.damage_knockback,
            "damageFrom": vec3(&state.damage_from),
            "damageBlend": vec3(&state.damage_blend),
            "damageAlpha": state.damage_alpha,
            "bonusAlpha": state.bonus_alpha,
            "damagePitch": state.damage_pitch,
            "damageRoll": state.damage_roll,
            "damageTime": state.damage_time,
        });
        let mut tail = json!({
            "powerArmorTime": state.power_armor_time,
            "fallTime": state.fall_time,
            "fallValue": state.fall_value,
            "landmarkFreeFall": state.landmark_free_fall,
            "landmarkNoiseTime": state.landmark_noise_time,
            "oldVelocity": vec3(&state.old_velocity),
            "oldViewAngles": vec3(&state.old_view_angles),
            "killerYaw": state.killer_yaw,
            "buttons": state.buttons,
            "latchedButtons": state.latched_buttons,
            "weaponThunk": state.weapon_thunk,
            "bobTime": state.bob_time,
            "bobMove": state.bob_move,
            "event": state.event,
            "animationPriority": state.animation_priority,
            "animationEnd": state.animation_end,
            "animationDuck": state.animation_duck,
            "animationRun": state.animation_run,
            "loopSound": state.loop_sound,
            "selectedItem": state.selected_item,
            "showScores": state.show_scores,
            "showInventory": state.show_inventory,
            "showHelp": state.show_help,
            "helpChanged": state.help_changed,
            "gameHelpChanged": state.game_help_changed,
            "chaseTarget": match &state.chase_target {
                Some(saved) => json!({"slot": saved.slot, "generation": saved.generation}),
                None => Value::Null,
            },
            "coopRespawn": match &state.coop_respawn {
                Some(saved) => json!({
                    "health": saved.health,
                    "maximumHealth": saved.maximum_health,
                    "armor": crate::armor::armor_value(&saved.armor),
                    "inventory": saved.inventory.iter().map(crate::armor::inventory_entry_value).collect::<Vec<_>>(),
                    "weapon": saved.weapon,
                    "selectedItem": saved.selected_item,
                    "score": saved.score,
                    "flags": saved.flags,
                    "powerCubes": saved.power_cubes,
                }),
                None => Value::Null,
            },
            "floodTimes": state.flood_times,
            "floodLockUntil": state.flood_lock_until,
        });
        inside.as_object_mut().unwrap().extend(tail.as_object().unwrap().clone());
        inside
    }
    let entity = &checkpoint.entity;
    json!({
        "version": checkpoint.version,
        "painIndex": checkpoint.pain_index,
        "deathIndex": checkpoint.death_index,
        "state": state(&checkpoint.state),
        "rules": rules(&checkpoint.rules),
        "lastAttack": match &checkpoint.last_attack {
            Some(attack) => crate::q2_foundation::attack_json(attack),
            None => Value::Null,
        },
        "entity": json!({
            "model": entity.model,
            "model2": entity.model2,
            "model3": entity.model3,
            "model4": entity.model4,
            "skin": entity.skin,
            "frame": entity.frame,
            "oldFrame": entity.old_frame,
            "scale": entity.scale,
            "effects": entity.effects,
            "renderFlags": entity.render_flags,
            "flags": entity.flags,
            "serverFlags": entity.server_flags,
            "viewHeight": entity.view_height,
            "maxHealth": entity.max_health,
            "sound": entity.sound,
            "visible": entity.visible,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_vector() -> serde_json::Value {
        json!({"x": 0.0, "y": 0.0, "z": 0.0})
    }

    fn state_value() -> serde_json::Value {
        serde_json::from_str(r#"{"slot":0,"enteredAt":0.0,"useQ2Weapons":true,"useQ2Inventory":true,"spawnInventory":[],"userinfo":"","name":"player","skin":"male","gender":"male","fov":90.0,"hand":"right","spectator":false,"requestedSpectator":false,"connected":true,"dead":false,"gibbed":false,"noclip":false,"god":false,"notarget":false,"score":0.0,"ping":0.0,"respawnTime":0.0,"airFinished":0.0,"nextDrownTime":0.0,"drownDamage":0.0,"oldWaterLevel":0.0,"breatherSound":0.0,"painDebounce":0.0,"damageBlood":0.0,"damageArmor":0.0,"damagePowerArmor":0.0,"damageKnockback":0.0,"damageFrom":{"x":0.0,"y":0.0,"z":0.0},"damageBlend":{"x":0.0,"y":0.0,"z":0.0},"damageAlpha":0.0,"bonusAlpha":0.0,"damagePitch":0.0,"damageRoll":0.0,"damageTime":0.0,"powerArmorTime":0.0,"fallTime":0.0,"fallValue":0.0,"landmarkFreeFall":false,"landmarkNoiseTime":0.0,"oldVelocity":{"x":0.0,"y":0.0,"z":0.0},"oldViewAngles":{"x":0.0,"y":0.0,"z":0.0},"killerYaw":0.0,"buttons":0.0,"latchedButtons":0.0,"weaponThunk":false,"bobTime":0.0,"bobMove":0.0,"event":"","animationPriority":0.0,"animationEnd":0.0,"animationDuck":false,"animationRun":false,"loopSound":"","selectedItem":null,"showScores":false,"showInventory":false,"showHelp":false,"chaseTarget":null,"coopRespawn":null,"floodTimes":[],"floodLockUntil":0.0}"#).unwrap()
    }

    fn rules_value() -> serde_json::Value {
        serde_json::from_str(r#"{"password":"","spectatorPassword":"","maxSpectators":8.0,"cheats":false,"timeLimitMinutes":0.0,"fragLimit":0.0,"mapList":[],"nextMap":"","spawnPoint":"","floodMessages":0.0,"floodSeconds":0.0,"floodWaitSeconds":0.0,"rollSpeed":0.0,"rollAngle":0.0,"runPitch":0.0,"runRoll":0.0,"bobUp":0.0,"bobPitch":0.0,"bobRoll":0.0,"gunOffset":{"x":0.0,"y":0.0,"z":0.0}}"#).unwrap()
    }

    #[test]
    fn players_round_trip() {
        let value: serde_json::Value = serde_json::from_str(r#"{"version":1,"corpseIndex":0,"deathAnimation":0.0,"painAnimation":0.0,"rules":{},"intermission":{"kind":"playing"},"players":[]}"#).unwrap();
        let mut value = value;
        value["rules"] = rules_value();
        let parsed = read_q2_players_checkpoint(&SaveReader::with_path(&value, "q2-players")).unwrap();
        assert_eq!(parsed.intermission, Q2PlayerIntermission::Playing);
        let bytes = encode_q2_players_checkpoint(&parsed).unwrap();
        let decoded = decode_q2_players_checkpoint(&bytes).unwrap();
        assert_eq!(decoded, parsed);
    }

    #[test]
    fn defaults_and_character() {
        let mut state = state_value();
        assert!(state.get("helpChanged").is_none());
        let parsed = read_q2_player_state_checkpoint(&SaveReader::with_path(&state, "state")).unwrap();
        assert_eq!(parsed.help_changed, 0.0);
        assert_eq!(parsed.jump_held, false);
        state["helpChanged"] = json!(3.0);
        let parsed = read_q2_player_state_checkpoint(&SaveReader::with_path(&state, "state")).unwrap();
        assert_eq!(parsed.help_changed, 3.0);

        let mut character: serde_json::Value = serde_json::from_str(r#"{"version":1,"painIndex":0.0,"deathIndex":0.0,"state":{},"rules":{},"lastAttack":null,"entity":{}}"#).unwrap();
        character["state"] = state_value();
        character["rules"] = rules_value();
        character["entity"] = serde_json::from_str(r#"{"model":"players/male/tris.md2","model2":"","model3":"","model4":"","skin":0.0,"frame":0.0,"oldFrame":0.0,"scale":1.0,"effects":0.0,"renderFlags":0.0,"flags":0.0,"serverFlags":0.0,"viewHeight":0.0,"maxHealth":100.0,"sound":"","visible":true}"#).unwrap();
        let parsed = read_q2_character_checkpoint(&SaveReader::with_path(&character, "q2-character")).unwrap();
        assert_eq!(parsed.entity.max_health, 100.0);
        let bytes = encode_q2_character_checkpoint(&parsed).unwrap();
        let decoded = decode_q2_character_checkpoint(&bytes).unwrap();
        assert_eq!(decoded, parsed);
    }
}
