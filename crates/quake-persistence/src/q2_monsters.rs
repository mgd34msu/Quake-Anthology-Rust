// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 monsters checkpoint.
//! Port of `src/persistence/q2-monsters.ts` (`readQ2MonstersCheckpoint`
//! and the encode/decode trio).

use serde_json::Value;

use crate::q1_foundation::read_saved_actor;
use crate::q2_foundation::{read_q2_attack_checkpoint, Q2AttackCheckpoint};
use crate::save_image::SavedActorId;
use crate::save_profiles::read_vector;
use crate::save_value::{decode_checkpoint_value, encode_checkpoint_value, SaveFormatError, SaveReader};

/// Alternate-fly monster state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2AlternateFlyState {
    pub alternate_fly: bool,
    pub fly_min_distance: f64,
    pub fly_max_distance: f64,
    pub fly_acceleration: f64,
    pub fly_speed: f64,
    pub fly_ideal_position: (f64, f64, f64),
    pub fly_position_time: f64,
    pub fly_buzzard: bool,
    pub fly_above: bool,
    pub fly_pinned: bool,
    pub fly_thrusters: bool,
    pub fly_recovery_time: f64,
    pub fly_recovery_direction: (f64, f64, f64),
    pub hint_path: bool,
    pub pathing: Option<((f64, f64, f64), (f64, f64, f64), bool)>,
}

impl Default for Q2AlternateFlyState {
    fn default() -> Self {
        Self {
            alternate_fly: false,
            fly_min_distance: 0.0,
            fly_max_distance: 0.0,
            fly_acceleration: 0.0,
            fly_speed: 0.0,
            fly_ideal_position: (0.0, 0.0, 0.0),
            fly_position_time: 0.0,
            fly_buzzard: false,
            fly_above: false,
            fly_pinned: false,
            fly_thrusters: false,
            fly_recovery_time: 0.0,
            fly_recovery_direction: (0.0, 0.0, 0.0),
            hint_path: false,
            pathing: None,
        }
    }
}

/// `createAlternateFlyState`: the all-zero Q2 rerelease fly state.
pub fn create_alternate_fly_state() -> Q2AlternateFlyState {
    Q2AlternateFlyState::default()
}

/// One monster state checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MonsterState {
    pub initial_power_armor_type: String,
    pub max_power_armor_power: f64,
    pub base_health: f64,
    pub health_scaling: i64,
    pub fly: Q2AlternateFlyState,
    pub kind: String,
    pub weapon: String,
    pub locomotion: String,
    pub has_melee: bool,
    pub has_ranged_attack: bool,
    pub has_idle: bool,
    pub has_search: bool,
    pub blind_fire: bool,
    pub good_guy: bool,
    pub target_anger: bool,
    pub ignore_shots: bool,
    pub do_not_count: bool,
    pub spawned_by: String,
    pub commander: Option<SavedActorId>,
    pub monster_slots: f64,
    pub monster_used: f64,
    pub brutal: bool,
    pub medic: bool,
    pub resurrecting: bool,
    pub saved_move: String,
    pub next_move: Option<String>,
    pub next_frame: f64,
    pub next_move_time: f64,
    pub scale: f64,
    pub gib_health: f64,
    pub can_take_damage: bool,
    pub dead: bool,
    pub corpse: bool,
    pub gibbed: bool,
    pub stand_ground: bool,
    pub temporary_stand_ground: bool,
    pub hold_frame: bool,
    pub ducked: bool,
    pub dodging: bool,
    pub charging: bool,
    pub manual_steering: bool,
    pub combat_point: bool,
    pub attack_state: String,
    pub lefty: bool,
    pub ideal_yaw: f64,
    pub yaw_speed: f64,
    pub pause_time: f64,
    pub idle_time: f64,
    pub pain_time: f64,
    pub fire_wait: f64,
    pub duck_wait: f64,
    pub next_duck_time: f64,
    pub dodge_time: f64,
    pub attack_finished: f64,
    pub check_attack_time: f64,
    pub strafe_time: f64,
    pub had_visibility: bool,
    pub close_sight_tripped: bool,
    pub bad_move_time: f64,
    pub reached_hold_combat: bool,
    pub third_eye: bool,
    pub bump_time: f64,
    pub no_step: bool,
    pub random_change_time: f64,
    pub melee_time: f64,
    pub search_time: f64,
    pub trail_time: f64,
    pub show_hostile: f64,
    pub last_sighting: (f64, f64, f64),
    pub saved_goal: Option<(f64, f64, f64)>,
    pub lost_sight: bool,
    pub pursue_next: bool,
    pub pursue_temporary: bool,
    pub pursuit_last_seen: bool,
    pub blind_fire_target: (f64, f64, f64),
    pub blind_fire_delay: f64,
    pub sound_target: Option<(SavedActorId, SavedActorId, (f64, f64, f64), f64)>,
    pub old_enemy: Option<SavedActorId>,
    pub move_target: Option<SavedActorId>,
    pub combat_target: String,
    pub cocked: bool,
    pub force_refire: bool,
    pub normal_height: f64,
    pub air_finished: f64,
    pub environmental_damage_time: f64,
    pub water_level: i64,
    pub water_type: f64,
    pub last_link_count: f64,
    pub jump_time: f64,
    pub flies_time: Option<f64>,
}

/// Pending damage reaction.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PendingReaction {
    pub damage: f64,
    pub kick: f64,
    pub point: (f64, f64, f64),
    pub attacker: Option<SavedActorId>,
    pub inflictor: Option<SavedActorId>,
}

/// Pending damage.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PendingDamage {
    pub reaction: Q2PendingReaction,
    pub attack: Option<Q2AttackCheckpoint>,
}

/// One monster actor checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MonsterActor {
    pub actor: SavedActorId,
    pub definition: String,
    pub state: Q2MonsterState,
    pub pending_damage: Option<Q2PendingDamage>,
}

/// One perception sighting.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Sighting {
    pub actor: SavedActorId,
    pub time: f64,
}

/// One perception noise.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Noise {
    pub actor: SavedActorId,
    pub time: f64,
    pub owner: SavedActorId,
    pub origin: (f64, f64, f64),
}

/// One perception noise entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2NoiseEntry {
    pub actor: SavedActorId,
    pub primary: SavedActorId,
    pub secondary: SavedActorId,
    pub primary_record: Option<Q2Noise>,
    pub secondary_record: Option<Q2Noise>,
}

/// One perception trail point.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2TrailPoint {
    pub origin: (f64, f64, f64),
    pub time: f64,
    pub yaw: f64,
}

/// One perception trail.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Trail {
    pub actor: SavedActorId,
    pub points: Vec<Q2TrailPoint>,
}

/// Monster perception checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MonsterPerception {
    pub sight_client: Option<SavedActorId>,
    pub sight: Option<Q2Sighting>,
    pub alerted: Vec<(SavedActorId, Q2Sighting)>,
    pub primary: Option<Q2Noise>,
    pub secondary: Option<Q2Noise>,
    pub noises: Vec<Q2NoiseEntry>,
    pub trails: Vec<Q2Trail>,
    pub player_origins: Vec<(SavedActorId, (f64, f64, f64))>,
    pub hostile: Vec<Q2Sighting>,
    pub last_frame: Option<f64>,
}

/// The q2-monsters checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MonstersCheckpoint {
    pub version: i64,
    pub actors: Vec<Q2MonsterActor>,
    pub perception: Q2MonsterPerception,
}

fn read_fly(reader: &SaveReader<'_>) -> Result<Q2AlternateFlyState, SaveFormatError> {
    let n = |name: &str| reader.field(name).and_then(|f| f.number());
    let b = |name: &str| reader.field(name).and_then(|f| f.boolean());
    Ok(Q2AlternateFlyState {
        alternate_fly: b("alternateFly")?,
        fly_min_distance: n("flyMinDistance")?,
        fly_max_distance: n("flyMaxDistance")?,
        fly_acceleration: n("flyAcceleration")?,
        fly_speed: n("flySpeed")?,
        fly_ideal_position: read_vector(&reader.field("flyIdealPosition")?)?,
        fly_position_time: n("flyPositionTime")?,
        fly_buzzard: b("flyBuzzard")?,
        fly_above: b("flyAbove")?,
        fly_pinned: b("flyPinned")?,
        fly_thrusters: b("flyThrusters")?,
        fly_recovery_time: n("flyRecoveryTime")?,
        fly_recovery_direction: read_vector(&reader.field("flyRecoveryDirection")?)?,
        hint_path: b("hintPath")?,
        pathing: reader.field("pathing")?.nullable(|value| {
            Ok((
                read_vector(&value.field("firstMovePoint")?)?,
                read_vector(&value.field("secondMovePoint")?)?,
                value.field("traversalPending")?.boolean()?,
            ))
        })?,
    })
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

fn read_state(reader: &SaveReader<'_>) -> Result<Q2MonsterState, SaveFormatError> {
    let n = |name: &str| reader.field(name).and_then(|f| f.number());
    let b = |name: &str| reader.field(name).and_then(|f| f.boolean());
    let flag = |name: &str| {
        Ok(reader.field(name)?.raw() == Some(&Value::Bool(true)))
    };
    Ok(Q2MonsterState {
        initial_power_armor_type: reader
            .field("initialPowerArmorType")?
            .choice(&["none", "screen", "shield"])?,
        max_power_armor_power: reader.field("maxPowerArmorPower")?.finite()?,
        base_health: reader.field("baseHealth")?.finite()?,
        health_scaling: reader.field("healthScaling")?.integer(1)?,
        fly: read_fly(reader)?,
        kind: reader.field("kind")?.string()?,
        weapon: reader
            .field("weapon")?
            .choice(&["blaster", "shotgun", "machinegun"])?,
        locomotion: reader
            .field("locomotion")?
            .choice(&["walk", "fly", "swim", "stationary"])?,
        has_melee: b("hasMelee")?,
        has_ranged_attack: b("hasRangedAttack")?,
        has_idle: b("hasIdle")?,
        has_search: b("hasSearch")?,
        blind_fire: b("blindFire")?,
        good_guy: b("goodGuy")?,
        target_anger: b("targetAnger")?,
        ignore_shots: b("ignoreShots")?,
        do_not_count: b("doNotCount")?,
        spawned_by: reader
            .field("spawnedBy")?
            .choice(&["none", "carrier", "medic", "widow"])?,
        commander: reader.field("commander")?.nullable(|v| read_saved_actor(&v))?,
        monster_slots: n("monsterSlots")?,
        monster_used: n("monsterUsed")?,
        brutal: b("brutal")?,
        medic: b("medic")?,
        resurrecting: b("resurrecting")?,
        saved_move: reader.field("move")?.string()?,
        next_move: reader.field("nextMove")?.nullable(|v| v.string())?,
        next_frame: n("nextFrame")?,
        next_move_time: n("nextMoveTime")?,
        scale: n("scale")?,
        gib_health: n("gibHealth")?,
        can_take_damage: b("canTakeDamage")?,
        dead: b("dead")?,
        corpse: b("corpse")?,
        gibbed: b("gibbed")?,
        stand_ground: b("standGround")?,
        temporary_stand_ground: b("temporaryStandGround")?,
        hold_frame: b("holdFrame")?,
        ducked: b("ducked")?,
        dodging: b("dodging")?,
        charging: b("charging")?,
        manual_steering: b("manualSteering")?,
        combat_point: b("combatPoint")?,
        attack_state: reader
            .field("attackState")?
            .choice(&["straight", "sliding", "melee", "missile", "blind"])?,
        lefty: b("lefty")?,
        ideal_yaw: n("idealYaw")?,
        yaw_speed: n("yawSpeed")?,
        pause_time: n("pauseTime")?,
        idle_time: n("idleTime")?,
        pain_time: n("painTime")?,
        fire_wait: n("fireWait")?,
        duck_wait: n("duckWait")?,
        next_duck_time: n("nextDuckTime")?,
        dodge_time: n("dodgeTime")?,
        attack_finished: n("attackFinished")?,
        check_attack_time: n("checkAttackTime")?,
        strafe_time: n("strafeTime")?,
        had_visibility: b("hadVisibility")?,
        close_sight_tripped: b("closeSightTripped")?,
        bad_move_time: optional_number(reader, "badMoveTime")?,
        reached_hold_combat: flag("reachedHoldCombat")?,
        third_eye: flag("thirdEye")?,
        bump_time: optional_number(reader, "bumpTime")?,
        no_step: flag("noStep")?,
        random_change_time: optional_number(reader, "randomChangeTime")?,
        melee_time: n("meleeTime")?,
        search_time: n("searchTime")?,
        trail_time: n("trailTime")?,
        show_hostile: n("showHostile")?,
        last_sighting: read_vector(&reader.field("lastSighting")?)?,
        saved_goal: reader
            .field("savedGoal")?
            .nullable(|v| read_vector(&v))?,
        lost_sight: b("lostSight")?,
        pursue_next: b("pursueNext")?,
        pursue_temporary: b("pursueTemporary")?,
        pursuit_last_seen: b("pursuitLastSeen")?,
        blind_fire_target: read_vector(&reader.field("blindFireTarget")?)?,
        blind_fire_delay: n("blindFireDelay")?,
        sound_target: reader.field("soundTarget")?.nullable(|value| {
            Ok((
                read_saved_actor(&value.field("actor")?)?,
                read_saved_actor(&value.field("owner")?)?,
                read_vector(&value.field("origin")?)?,
                value.field("time")?.number()?,
            ))
        })?,
        old_enemy: reader.field("oldEnemy")?.nullable(|v| read_saved_actor(&v))?,
        move_target: reader.field("moveTarget")?.nullable(|v| read_saved_actor(&v))?,
        combat_target: reader.field("combatTarget")?.string()?,
        cocked: b("cocked")?,
        force_refire: b("forceRefire")?,
        normal_height: n("normalHeight")?,
        air_finished: n("airFinished")?,
        environmental_damage_time: n("environmentalDamageTime")?,
        water_level: reader.field("waterLevel")?.choice_i64(&[0, 1, 2, 3])?,
        water_type: n("waterType")?,
        last_link_count: n("lastLinkCount")?,
        jump_time: n("jumpTime")?,
        flies_time: reader.field("fliesTime")?.nullable(|v| v.number())?,
    })
}

fn read_sighting(reader: &SaveReader<'_>) -> Result<Q2Sighting, SaveFormatError> {
    Ok(Q2Sighting {
        actor: read_saved_actor(&reader.field("actor")?)?,
        time: reader.field("time")?.number()?,
    })
}

fn read_noise(reader: &SaveReader<'_>) -> Result<Q2Noise, SaveFormatError> {
    Ok(Q2Noise {
        actor: read_saved_actor(&reader.field("actor")?)?,
        time: reader.field("time")?.number()?,
        owner: read_saved_actor(&reader.field("owner")?)?,
        origin: read_vector(&reader.field("origin")?)?,
    })
}

fn read_perception(reader: &SaveReader<'_>) -> Result<Q2MonsterPerception, SaveFormatError> {
    Ok(Q2MonsterPerception {
        sight_client: reader.field("sightClient")?.nullable(|v| read_saved_actor(&v))?,
        sight: reader.field("sight")?.nullable(|v| read_sighting(&v))?,
        alerted: reader
            .field("alerted")?
            .list(|value| {
                Ok((
                    read_saved_actor(&value.field("actor")?)?,
                    read_sighting(&value.field("sighting")?)?,
                ))
            })?,
        primary: reader.field("primary")?.nullable(|v| read_noise(&v))?,
        secondary: reader.field("secondary")?.nullable(|v| read_noise(&v))?,
        noises: reader.field("noises")?.list(|value| {
            let primary_field = value.field("primaryRecord")?;
            let primary_record = if primary_field.raw().is_none() {
                None
            } else {
                primary_field.nullable(|v| read_noise(&v))?
            };
            let secondary_field = value.field("secondaryRecord")?;
            let secondary_record = if secondary_field.raw().is_none() {
                None
            } else {
                secondary_field.nullable(|v| read_noise(&v))?
            };
            Ok(Q2NoiseEntry {
                actor: read_saved_actor(&value.field("actor")?)?,
                primary: read_saved_actor(&value.field("primary")?)?,
                secondary: read_saved_actor(&value.field("secondary")?)?,
                primary_record,
                secondary_record,
            })
        })?,
        trails: reader.field("trails")?.list(|value| {
            Ok(Q2Trail {
                actor: read_saved_actor(&value.field("actor")?)?,
                points: value.field("points")?.list(|point| {
                    Ok(Q2TrailPoint {
                        origin: read_vector(&point.field("origin")?)?,
                        time: point.field("time")?.number()?,
                        yaw: point.field("yaw")?.number()?,
                    })
                })?,
            })
        })?,
        player_origins: reader
            .field("playerOrigins")?
            .list(|value| {
                Ok((
                    read_saved_actor(&value.field("actor")?)?,
                    read_vector(&value.field("origin")?)?,
                ))
            })?,
        hostile: reader.field("hostile")?.list(|value| read_sighting(&value))?,
        last_frame: reader.field("lastFrame")?.nullable(|v| v.number())?,
    })
}

/// Read the q2-monsters checkpoint.
pub fn read_q2_monsters_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2MonstersCheckpoint, SaveFormatError> {
    Ok(Q2MonstersCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        actors: reader.field("actors")?.list(|value| {
            Ok(Q2MonsterActor {
                actor: read_saved_actor(&value.field("actor")?)?,
                definition: value.field("definition")?.string()?,
                state: read_state(&value.field("state")?)?,
                pending_damage: value.field("pendingDamage")?.nullable(|pending| {
                    let reaction = pending.field("reaction")?;
                    Ok(Q2PendingDamage {
                        reaction: Q2PendingReaction {
                            damage: reaction.field("damage")?.number()?,
                            kick: reaction.field("kick")?.number()?,
                            point: read_vector(&reaction.field("point")?)?,
                            attacker: reaction
                                .field("attacker")?
                                .nullable(|v| read_saved_actor(&v))?,
                            inflictor: reaction
                                .field("inflictor")?
                                .nullable(|v| read_saved_actor(&v))?,
                        },
                        attack: pending
                            .field("attack")?
                            .nullable(|v| read_q2_attack_checkpoint(&v))?,
                    })
                })?,
            })
        })?,
        perception: read_perception(&reader.field("perception")?)?,
    })
}

/// Encode a q2-monsters checkpoint.
pub fn encode_q2_monsters_checkpoint(
    checkpoint: &Q2MonstersCheckpoint,
) -> Result<Vec<u8>, SaveFormatError> {
    encode_checkpoint_value(&q2_monsters_value(checkpoint))
}

/// Decode a q2-monsters checkpoint.
pub fn decode_q2_monsters_checkpoint(bytes: &[u8]) -> Result<Q2MonstersCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q2_monsters_checkpoint(&SaveReader::with_path(&value, "q2-monsters"))
}

fn actor(actor: &SavedActorId) -> Value {
    serde_json::json!({"slot": actor.slot, "generation": actor.generation})
}

fn actor_option(saved: &Option<SavedActorId>) -> Value {
    match saved {
        Some(saved) => actor(saved),
        None => Value::Null,
    }
}

fn vec3(v: &(f64, f64, f64)) -> Value {
    serde_json::json!({"x": v.0, "y": v.1, "z": v.2})
}

fn fly_value(fly: &Q2AlternateFlyState) -> Value {
    serde_json::json!({
        "alternateFly": fly.alternate_fly,
        "flyMinDistance": fly.fly_min_distance,
        "flyMaxDistance": fly.fly_max_distance,
        "flyAcceleration": fly.fly_acceleration,
        "flySpeed": fly.fly_speed,
        "flyIdealPosition": vec3(&fly.fly_ideal_position),
        "flyPositionTime": fly.fly_position_time,
        "flyBuzzard": fly.fly_buzzard,
        "flyAbove": fly.fly_above,
        "flyPinned": fly.fly_pinned,
        "flyThrusters": fly.fly_thrusters,
        "flyRecoveryTime": fly.fly_recovery_time,
        "flyRecoveryDirection": vec3(&fly.fly_recovery_direction),
        "hintPath": fly.hint_path,
        "pathing": match &fly.pathing {
            Some((first, second, pending)) => serde_json::json!({
                "firstMovePoint": vec3(first),
                "secondMovePoint": vec3(second),
                "traversalPending": pending,
            }),
            None => Value::Null,
        },
    })
}

fn state_value(state: &Q2MonsterState) -> Value {
    let mut value = serde_json::json!({
        "initialPowerArmorType": state.initial_power_armor_type,
        "maxPowerArmorPower": state.max_power_armor_power,
        "baseHealth": state.base_health,
        "healthScaling": state.health_scaling,
    });
    value
        .as_object_mut()
        .unwrap()
        .extend(fly_value(&state.fly).as_object().unwrap().clone());
    let mut rest = serde_json::json!({
        "kind": state.kind,
        "weapon": state.weapon,
        "locomotion": state.locomotion,
        "hasMelee": state.has_melee,
        "hasRangedAttack": state.has_ranged_attack,
        "hasIdle": state.has_idle,
        "hasSearch": state.has_search,
        "blindFire": state.blind_fire,
        "goodGuy": state.good_guy,
        "targetAnger": state.target_anger,
        "ignoreShots": state.ignore_shots,
        "doNotCount": state.do_not_count,
        "spawnedBy": state.spawned_by,
        "commander": actor_option(&state.commander),
        "monsterSlots": state.monster_slots,
        "monsterUsed": state.monster_used,
        "brutal": state.brutal,
        "medic": state.medic,
        "resurrecting": state.resurrecting,
        "move": state.saved_move,
        "nextMove": state.next_move,
        "nextFrame": state.next_frame,
        "nextMoveTime": state.next_move_time,
        "scale": state.scale,
        "gibHealth": state.gib_health,
        "canTakeDamage": state.can_take_damage,
        "dead": state.dead,
        "corpse": state.corpse,
    });
    let mut mid = serde_json::json!({
        "gibbed": state.gibbed,
        "standGround": state.stand_ground,
        "temporaryStandGround": state.temporary_stand_ground,
        "holdFrame": state.hold_frame,
        "ducked": state.ducked,
        "dodging": state.dodging,
        "charging": state.charging,
        "manualSteering": state.manual_steering,
        "combatPoint": state.combat_point,
        "attackState": state.attack_state,
        "lefty": state.lefty,
        "idealYaw": state.ideal_yaw,
        "yawSpeed": state.yaw_speed,
        "pauseTime": state.pause_time,
        "idleTime": state.idle_time,
        "painTime": state.pain_time,
        "fireWait": state.fire_wait,
    });
    rest.as_object_mut()
        .unwrap()
        .extend(mid.as_object().unwrap().clone());
    value
        .as_object_mut()
        .unwrap()
        .extend(rest.as_object().unwrap().clone());
    let mut tail = serde_json::json!({
        "duckWait": state.duck_wait,
        "nextDuckTime": state.next_duck_time,
        "dodgeTime": state.dodge_time,
        "attackFinished": state.attack_finished,
        "checkAttackTime": state.check_attack_time,
        "strafeTime": state.strafe_time,
        "hadVisibility": state.had_visibility,
        "closeSightTripped": state.close_sight_tripped,
        "badMoveTime": state.bad_move_time,
        "reachedHoldCombat": state.reached_hold_combat,
        "thirdEye": state.third_eye,
        "bumpTime": state.bump_time,
        "noStep": state.no_step,
        "randomChangeTime": state.random_change_time,
        "meleeTime": state.melee_time,
        "searchTime": state.search_time,
        "trailTime": state.trail_time,
        "showHostile": state.show_hostile,
        "lastSighting": vec3(&state.last_sighting),
        "savedGoal": match &state.saved_goal {
            Some(saved) => vec3(saved),
            None => Value::Null,
        },
        "lostSight": state.lost_sight,
        "pursueNext": state.pursue_next,
        "pursueTemporary": state.pursue_temporary,
        "pursuitLastSeen": state.pursuit_last_seen,
        "blindFireTarget": vec3(&state.blind_fire_target),
        "blindFireDelay": state.blind_fire_delay,
        "soundTarget": match &state.sound_target {
            Some((saved, owner, origin, time)) => serde_json::json!({
                "actor": actor(saved),
                "owner": actor(owner),
                "origin": vec3(origin),
                "time": time,
            }),
            None => Value::Null,
        },
        "oldEnemy": actor_option(&state.old_enemy),
        "moveTarget": actor_option(&state.move_target),
        "combatTarget": state.combat_target,
        "cocked": state.cocked,
        "forceRefire": state.force_refire,
        "normalHeight": state.normal_height,
        "airFinished": state.air_finished,
        "environmentalDamageTime": state.environmental_damage_time,
        "waterLevel": state.water_level,
        "waterType": state.water_type,
        "lastLinkCount": state.last_link_count,
        "jumpTime": state.jump_time,
        "fliesTime": state.flies_time,
    });
    value
        .as_object_mut()
        .unwrap()
        .extend(tail.as_object().unwrap().clone());
    value
}

fn sighting_value(sighting: &Q2Sighting) -> Value {
    serde_json::json!({
        "actor": actor(&sighting.actor),
        "time": sighting.time,
    })
}

fn noise_value(noise: &Q2Noise) -> Value {
    serde_json::json!({
        "actor": actor(&noise.actor),
        "time": noise.time,
        "owner": actor(&noise.owner),
        "origin": vec3(&noise.origin),
    })
}

fn perception_value(perception: &Q2MonsterPerception) -> Value {
    serde_json::json!({
        "sightClient": actor_option(&perception.sight_client),
        "sight": match &perception.sight {
            Some(sighting) => sighting_value(sighting),
            None => Value::Null,
        },
        "alerted": perception.alerted.iter().map(|(saved, sighting)| serde_json::json!({
            "actor": actor(saved),
            "sighting": sighting_value(sighting),
        })).collect::<Vec<_>>(),
        "primary": match &perception.primary {
            Some(noise) => noise_value(noise),
            None => Value::Null,
        },
        "secondary": match &perception.secondary {
            Some(noise) => noise_value(noise),
            None => Value::Null,
        },
        "noises": perception.noises.iter().map(|entry| serde_json::json!({
            "actor": actor(&entry.actor),
            "primary": actor(&entry.primary),
            "secondary": actor(&entry.secondary),
            "primaryRecord": match &entry.primary_record {
                Some(record) => noise_value(record),
                None => Value::Null,
            },
            "secondaryRecord": match &entry.secondary_record {
                Some(record) => noise_value(record),
                None => Value::Null,
            },
        })).collect::<Vec<_>>(),
        "trails": perception.trails.iter().map(|trail| serde_json::json!({
            "actor": actor(&trail.actor),
            "points": trail.points.iter().map(|point| serde_json::json!({
                "origin": vec3(&point.origin),
                "time": point.time,
                "yaw": point.yaw,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "playerOrigins": perception.player_origins.iter().map(|(saved, origin)| serde_json::json!({
            "actor": actor(saved),
            "origin": vec3(origin),
        })).collect::<Vec<_>>(),
        "hostile": perception.hostile.iter().map(sighting_value).collect::<Vec<_>>(),
        "lastFrame": perception.last_frame,
    })
}

fn q2_monsters_value(checkpoint: &Q2MonstersCheckpoint) -> Value {
    serde_json::json!({
        "version": checkpoint.version,
        "actors": checkpoint.actors.iter().map(|entry| serde_json::json!({
            "actor": actor(&entry.actor),
            "definition": entry.definition,
            "state": state_value(&entry.state),
            "pendingDamage": match &entry.pending_damage {
                Some(pending) => serde_json::json!({
                    "reaction": serde_json::json!({
                        "damage": pending.reaction.damage,
                        "kick": pending.reaction.kick,
                        "point": vec3(&pending.reaction.point),
                        "attacker": actor_option(&pending.reaction.attacker),
                        "inflictor": actor_option(&pending.reaction.inflictor),
                    }),
                    "attack": match &pending.attack {
                        Some(attack) => crate::q2_foundation::attack_json(attack),
                        None => Value::Null,
                    },
                }),
                None => Value::Null,
            },
        })).collect::<Vec<_>>(),
        "perception": perception_value(&checkpoint.perception),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fly_state_starts_zeroed() {
        let state = create_alternate_fly_state();
        assert!(!state.alternate_fly);
        assert_eq!(state.fly_speed, 0.0);
        assert_eq!(state.fly_ideal_position, (0.0, 0.0, 0.0));
        assert_eq!(state.fly_recovery_direction, (0.0, 0.0, 0.0));
        assert!(!state.hint_path);
        assert_eq!(state.pathing, None);
    }

    fn actor(slot: i64) -> SavedActorId {
        SavedActorId {
            slot,
            generation: 0,
        }
    }

    fn state_value_json() -> Value {
        serde_json::from_str(r#"{"initialPowerArmorType": "none","maxPowerArmorPower": 0.0,"baseHealth": 20.0,"healthScaling": 1,"alternateFly": false,"flyMinDistance": 0.0,"flyMaxDistance": 0.0,"flyAcceleration": 0.0,"flySpeed": 0.0,"flyIdealPosition": {"x": 0.0, "y": 0.0, "z": 0.0},"flyPositionTime": 0.0,"flyBuzzard": false,"flyAbove": false,"flyPinned": false,"flyThrusters": false,"flyRecoveryTime": 0.0,"flyRecoveryDirection": {"x": 0.0, "y": 0.0, "z": 0.0},"hintPath": false,"pathing": null,"kind": "grunt","weapon": "shotgun","locomotion": "walk","hasMelee": false,"hasRangedAttack": true,"hasIdle": true,"hasSearch": true,"blindFire": false,"goodGuy": false,"targetAnger": false,"ignoreShots": false,"doNotCount": false,"spawnedBy": "none","commander": null,"monsterSlots": 0.0,"monsterUsed": 0.0,"brutal": false,"medic": false,"resurrecting": false,"move": "walk","nextMove": null,"nextFrame": 0.0,"nextMoveTime": 0.0,"scale": 1.0,"gibHealth": 30.0,"canTakeDamage": true,"dead": false,"corpse": false,"gibbed": false,"standGround": false,"temporaryStandGround": false,"holdFrame": false,"ducked": false,"dodging": false,"charging": false,"manualSteering": false,"combatPoint": false,"attackState": "straight","lefty": false,"idealYaw": 90.0,"yawSpeed": 0.0,"pauseTime": 0.0,"idleTime": 0.0,"painTime": 0.0,"fireWait": 0.0,"duckWait": 0.0,"nextDuckTime": 0.0,"dodgeTime": 0.0,"attackFinished": 0.0,"checkAttackTime": 0.0,"strafeTime": 0.0,"hadVisibility": false,"closeSightTripped": false,"meleeTime": 0.0,"searchTime": 0.0,"trailTime": 0.0,"showHostile": 0.0,"lastSighting": {"x": 0.0, "y": 0.0, "z": 0.0},"savedGoal": null,"lostSight": false,"pursueNext": false,"pursueTemporary": false,"pursuitLastSeen": false,"blindFireTarget": {"x": 0.0, "y": 0.0, "z": 0.0},"blindFireDelay": 0.0,"soundTarget": null,"oldEnemy": null,"moveTarget": null,"combatTarget": "b","cocked": false,"forceRefire": false,"normalHeight": 0.0,"airFinished": 0.0,"environmentalDamageTime": 0.0,"waterLevel": 0,"waterType": 0.0,"lastLinkCount": 0.0,"jumpTime": 0.0,"fliesTime": null}"#).unwrap()
    }

    fn perception_value_json() -> Value {
        serde_json::from_str(r#"{"sightClient": null,"sight": null,"alerted": [],"primary": null,"secondary": null,"noises": [],"trails": [],"playerOrigins": [],"hostile": [],"lastFrame": null}"#).unwrap()
    }

    fn checkpoint_value_json() -> Value {
        let mut value: serde_json::Value = serde_json::from_str(r#"{"version": 1,"actors": [{"actor": {"slot": 1, "generation": 0},"definition": "monster_grunt","state": {},"pendingDamage": null}],"perception": {}}"#).unwrap();
        value["actors"][0]["state"] = state_value_json();
        value["perception"] = perception_value_json();
        value
    }

    #[test]
    fn reads_and_round_trips() {
        let value = checkpoint_value_json();
        let parsed = read_q2_monsters_checkpoint(&SaveReader::with_path(&value, "q2-monsters")).unwrap();
        assert_eq!(parsed.actors[0].definition, "monster_grunt");
        assert_eq!(parsed.actors[0].state.bad_move_time, 0.0);
        assert_eq!(parsed.actors[0].state.reached_hold_combat, false);
        let bytes = encode_q2_monsters_checkpoint(&parsed).unwrap();
        let decoded = decode_q2_monsters_checkpoint(&bytes).unwrap();
        assert_eq!(decoded, parsed);
    }

    #[test]
    fn optional_timers_and_flags() {
        let mut value = checkpoint_value_json();
        value["actors"][0]["state"]["badMoveTime"] = json!(2.5);
        value["actors"][0]["state"]["reachedHoldCombat"] = json!(true);
        let parsed = read_q2_monsters_checkpoint(&SaveReader::with_path(&value, "q2-monsters")).unwrap();
        assert_eq!(parsed.actors[0].state.bad_move_time, 2.5);
        assert_eq!(parsed.actors[0].state.reached_hold_combat, true);
        let mut bad = checkpoint_value_json();
        bad["version"] = json!(2);
        assert!(read_q2_monsters_checkpoint(&SaveReader::with_path(&bad, "q2-monsters")).is_err());
    }
}
