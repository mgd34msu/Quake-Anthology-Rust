// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease bot behavior checkpoints.
//! Port of `src/bots/behavior/rerelease/checkpoint.ts`
//! (`readRereleaseBehavior`): full SaveReader decode and serializer for the
//! 35+ field `BotBrain` memory, `NavPathT` path state, aim, awareness,
//! unreachable/objective maps, explicit goal, last command, and pending chats.

use serde_json::{json, Value};

use super::aim::BotAimState;
use super::brain::{BotGameMode, ExplicitGoal};
use super::nav::{nav_link_type_from_int, NavGraphLink, NavPath, NavTraversal};
use super::path_follow::BotPathState;
use super::profile::BotChatEvent;
use super::senses::BotAwareness;
use super::world::BotUsercmd;

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, String> {
    value
        .get(name)
        .ok_or_else(|| format!("bot.rerelease: missing field {name}"))
}

fn finite(value: &Value) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .ok_or_else(|| "bot.rerelease: expected a finite number".to_string())
}

fn integer(value: &Value) -> Result<i64, String> {
    value
        .as_i64()
        .ok_or_else(|| "bot.rerelease: expected an integer".to_string())
}

fn non_negative_integer(value: &Value) -> Result<i64, String> {
    let n = integer(value)?;
    if n < 0 {
        return Err("bot.rerelease: expected a non-negative integer".to_string());
    }
    Ok(n)
}

fn boolean(value: &Value) -> Result<bool, String> {
    value
        .as_bool()
        .ok_or_else(|| "bot.rerelease: expected a boolean".to_string())
}

fn string(value: &Value) -> Result<String, String> {
    value
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| "bot.rerelease: expected a string".to_string())
}

fn vec3_tuple(value: &Value) -> Result<(f64, f64, f64), String> {
    Ok((
        finite(field(value, "x")?)?,
        finite(field(value, "y")?)?,
        finite(field(value, "z")?)?,
    ))
}

fn nullable_vec3_tuple(value: &Value) -> Result<Option<(f64, f64, f64)>, String> {
    if value.is_null() {
        Ok(None)
    } else {
        Ok(Some(vec3_tuple(value)?))
    }
}

fn vec3_json(v: (f64, f64, f64)) -> Value {
    json!({ "x": v.0, "y": v.1, "z": v.2 })
}

fn nullable_vec3_json(v: Option<(f64, f64, f64)>) -> Value {
    match v {
        Some(p) => vec3_json(p),
        None => Value::Null,
    }
}

fn read_game_mode(value: &Value) -> Result<BotGameMode, String> {
    let game_type = string(field(value, "gameType")?)?;
    let weapon_stay = boolean(field(value, "weaponStay")?)?;
    let has_teams = match value.get("hasTeams") {
        None | Some(Value::Null) => None,
        Some(v) => Some(boolean(v)?),
    };
    let team_damage = match value.get("teamDamage") {
        None | Some(Value::Null) => None,
        Some(v) => Some(boolean(v)?),
    };
    Ok(BotGameMode {
        game_type,
        weapon_stay,
        has_teams,
        team_damage,
    })
}

fn write_game_mode(mode: &BotGameMode) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("gameType".to_string(), json!(mode.game_type));
    obj.insert("weaponStay".to_string(), json!(mode.weapon_stay));
    if let Some(v) = mode.has_teams {
        obj.insert("hasTeams".to_string(), json!(v));
    }
    if let Some(v) = mode.team_damage {
        obj.insert("teamDamage".to_string(), json!(v));
    }
    Value::Object(obj)
}

fn read_link_type(value: &Value) -> Result<i32, String> {
    let raw = non_negative_integer(value)? as i32;
    nav_link_type_from_int(raw)
        .ok_or_else(|| format!("bot.rerelease: Invalid navigation link type {raw}"))
}

fn read_nav_path(value: &Value) -> Result<Option<NavPath>, String> {
    if value.is_null() {
        return Ok(None);
    }
    let nodes = field(value, "nodes")?
        .as_array()
        .ok_or_else(|| "bot.rerelease: path.nodes must be a list".to_string())?
        .iter()
        .map(|x| non_negative_integer(x).map(|n| n as i32))
        .collect::<Result<Vec<_>, _>>()?;
    let points = field(value, "points")?
        .as_array()
        .ok_or_else(|| "bot.rerelease: path.points must be a list".to_string())?
        .iter()
        .map(vec3_tuple)
        .collect::<Result<Vec<_>, _>>()?;
    let links = field(value, "links")?
        .as_array()
        .ok_or_else(|| "bot.rerelease: path.links must be a list".to_string())?
        .iter()
        .map(|link| -> Result<Option<NavGraphLink>, String> {
            if link.is_null() {
                return Ok(None);
            }
            let from = non_negative_integer(field(link, "from")?)? as i32;
            let to = non_negative_integer(field(link, "to")?)? as i32;
            let link_type = read_link_type(field(link, "type")?)?;
            let traversal_val = field(link, "traversal")?;
            let traversal = if traversal_val.is_null() {
                None
            } else {
                Some(NavTraversal {
                    funnel: vec3_tuple(field(traversal_val, "funnel")?)?,
                    start: vec3_tuple(field(traversal_val, "start")?)?,
                    end: vec3_tuple(field(traversal_val, "end")?)?,
                })
            };
            let bounds_val = field(link, "entityBounds")?;
            let entity_bounds = if bounds_val.is_null() {
                None
            } else {
                Some((
                    vec3_tuple(field(bounds_val, "mins")?)?,
                    vec3_tuple(field(bounds_val, "maxs")?)?,
                ))
            };
            Ok(Some(NavGraphLink {
                from,
                to,
                link_type,
                traversal,
                entity_bounds,
            }))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(NavPath {
        nodes,
        points,
        links,
        cost: finite(field(value, "cost")?)?,
        generation: non_negative_integer(field(value, "generation")?)? as i32,
        map_digest: string(field(value, "mapDigest")?)?,
    }))
}

fn write_nav_path(path: Option<&NavPath>) -> Value {
    let Some(path) = path else {
        return Value::Null;
    };
    let links: Vec<Value> = path
        .links
        .iter()
        .map(|link| match link {
            None => Value::Null,
            Some(l) => json!({
                "from": l.from,
                "to": l.to,
                "type": l.link_type,
                "traversal": match &l.traversal {
                    None => Value::Null,
                    Some(t) => json!({
                        "funnel": vec3_json(t.funnel),
                        "start": vec3_json(t.start),
                        "end": vec3_json(t.end),
                    }),
                },
                "entityBounds": match l.entity_bounds {
                    None => Value::Null,
                    Some((mins, maxs)) => json!({
                        "mins": vec3_json(mins),
                        "maxs": vec3_json(maxs),
                    }),
                },
            }),
        })
        .collect();
    json!({
        "nodes": path.nodes,
        "points": path.points.iter().copied().map(vec3_json).collect::<Vec<_>>(),
        "links": links,
        "cost": path.cost,
        "generation": path.generation,
        "mapDigest": path.map_digest,
    })
}

/// Pending delayed chat entry in a rerelease behavior checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingChatCheckpoint {
    pub time: f64,
    pub event: BotChatEvent,
}

/// Full 1:1 `BotBrainCheckpointMemory` schema from `rerelease/checkpoint.ts:70-173`.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseBrainMemory {
    pub trigger_weapon: i32,
    pub trigger_held_since: f64,
    pub trigger_ready_at: f64,
    pub target_id: i32,
    pub goal_point: Option<(f64, f64, f64)>,
    pub goal_entity_id: i32,
    pub stuck_trips: i32,
    pub goal_is_live: bool,
    pub unstick_until: f64,
    pub press_until: f64,
    pub unstick_side: i32,
    pub explicit_goal_done: bool,
    pub explicit_goal_failed: bool,
    pub wedge_origin: Option<(f64, f64, f64)>,
    pub wedge_since: f64,
    pub last_safe_origin: Option<(f64, f64, f64)>,
    pub rest_point: Option<(f64, f64, f64)>,
    pub rest_until: f64,
    pub guard_refusals: i32,
    pub last_guard_refused: bool,
    pub gap_jumps: i32,
    pub hazard_frames: i32,
    pub own_objective_home: Option<(f64, f64, f64)>,
    pub enemy_objective_home: Option<(f64, f64, f64)>,
    pub objective_role: String,
    pub touch_goal: bool,
    pub hold_position: bool,
    pub gate_shoot_at: Option<(f64, f64, f64)>,
    pub gate_fired_at: f64,
    pub coop_regrouping: bool,
    pub coop_regroup_at: f64,
    pub coop_regroup_until: f64,
    pub level_started: bool,
    pub check_six_until: f64,
    pub check_six_yaw: f64,
    pub check_six_next_at: f64,
    pub roam_point: Option<(f64, f64, f64)>,
    pub roam_until: f64,
    pub spawned_once: bool,
    pub last_weapon_number: i32,
    pub dead_since: f64,
    pub respawn_wait: f64,
    pub respawn_press: bool,
    pub aim: BotAimState,
    pub path_state: BotPathState,
    pub awareness: Vec<(i32, BotAwareness)>,
    pub unreachable_until: Vec<(i32, f64)>,
    pub objective_home: Vec<(i32, (f64, f64, f64))>,
    pub said_this_level: Vec<String>,
    pub explicit_goal: Option<ExplicitGoal>,
    pub last_cmd: BotUsercmd,
}

/// Full `BotBrainCheckpoint` (`brain.ts` / `checkpoint.ts:177-182`).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseBrainCheckpoint {
    pub version: i64,
    pub skill: String,
    pub game_mode: BotGameMode,
    pub memory: RereleaseBrainMemory,
}

/// Full `RereleaseBehaviorCheckpoint` (`checkpoint.ts:183-198`).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseBehaviorCheckpoint {
    pub version: i64,
    pub source: String,
    pub definition: String,
    pub rng: i32,
    pub brain: RereleaseBrainCheckpoint,
    pub pending_chats: Vec<PendingChatCheckpoint>,
}

/// Decode `BotBrainCheckpointMemory` (`checkpoint.ts:70-173`).
pub fn read_brain_memory(value: &Value) -> Result<RereleaseBrainMemory, String> {
    let aim = field(value, "aim")?;
    let follow = field(value, "pathState")?;
    let goal = field(value, "explicitGoal")?;
    let cmd = field(value, "lastCmd")?;

    let awareness = field(value, "awareness")?
        .as_array()
        .ok_or_else(|| "bot.rerelease: awareness must be a list".to_string())?
        .iter()
        .map(|entry| {
            let entity = integer(field(entry, "entity")?)? as i32;
            let val = field(entry, "value")?;
            Ok((
                entity,
                BotAwareness {
                    id: integer(field(val, "id")?)? as i32,
                    sight: finite(field(val, "sight")?)?,
                    weapon: finite(field(val, "weapon")?)?,
                    last_contact: finite(field(val, "lastContact")?)?,
                    last_seen: finite(field(val, "lastSeen")?)?,
                    last_heard: finite(field(val, "lastHeard")?)?,
                    last_known_origin: vec3_tuple(field(val, "lastKnownOrigin")?)?,
                },
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;

    let unreachable_until = field(value, "unreachableUntil")?
        .as_array()
        .ok_or_else(|| "bot.rerelease: unreachableUntil must be a list".to_string())?
        .iter()
        .map(|entry| {
            Ok((
                integer(field(entry, "entity")?)? as i32,
                finite(field(entry, "time")?)?,
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;

    let objective_home = field(value, "objectiveHome")?
        .as_array()
        .ok_or_else(|| "bot.rerelease: objectiveHome must be a list".to_string())?
        .iter()
        .map(|entry| {
            Ok((
                integer(field(entry, "entity")?)? as i32,
                vec3_tuple(field(entry, "origin")?)?,
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;

    let said_this_level = field(value, "saidThisLevel")?
        .as_array()
        .ok_or_else(|| "bot.rerelease: saidThisLevel must be a list".to_string())?
        .iter()
        .map(string)
        .collect::<Result<Vec<_>, String>>()?;

    let explicit_goal = if goal.is_null() {
        None
    } else {
        let owner = match goal.get("owner") {
            None | Some(Value::Null) => "external".to_string(),
            Some(v) => {
                let s = string(v)?;
                if s != "external" && s != "objective" {
                    return Err(format!("bot.rerelease: invalid explicitGoal owner {s}"));
                }
                s
            }
        };
        let kind = string(field(goal, "kind")?)?;
        let point = vec3_tuple(field(goal, "point")?)?;
        let entity_id = integer(field(goal, "entityId")?)? as i32;
        match kind.as_str() {
            "point" => Some(ExplicitGoal::Point { owner, point }),
            "entity" => Some(ExplicitGoal::Entity {
                owner,
                point,
                entity_id,
            }),
            other => {
                return Err(format!("bot.rerelease: invalid explicitGoal kind {other}"));
            }
        }
    };

    let check_six_yaw = match value.get("checkSixYaw") {
        None | Some(Value::Null) => 0.0,
        Some(v) => finite(v)?,
    };

    Ok(RereleaseBrainMemory {
        trigger_weapon: finite(field(value, "triggerWeapon")?)? as i32,
        trigger_held_since: finite(field(value, "triggerHeldSince")?)?,
        trigger_ready_at: finite(field(value, "triggerReadyAt")?)?,
        target_id: finite(field(value, "targetId")?)? as i32,
        goal_point: nullable_vec3_tuple(field(value, "goalPoint")?)?,
        goal_entity_id: finite(field(value, "goalEntityId")?)? as i32,
        stuck_trips: finite(field(value, "stuckTrips")?)? as i32,
        goal_is_live: boolean(field(value, "goalIsLive")?)?,
        unstick_until: finite(field(value, "unstickUntil")?)?,
        press_until: finite(field(value, "pressUntil")?)?,
        unstick_side: finite(field(value, "unstickSide")?)? as i32,
        explicit_goal_done: boolean(field(value, "explicitGoalDone")?)?,
        explicit_goal_failed: boolean(field(value, "explicitGoalFailed")?)?,
        wedge_origin: nullable_vec3_tuple(field(value, "wedgeOrigin")?)?,
        wedge_since: finite(field(value, "wedgeSince")?)?,
        last_safe_origin: nullable_vec3_tuple(field(value, "lastSafeOrigin")?)?,
        rest_point: nullable_vec3_tuple(field(value, "restPoint")?)?,
        rest_until: finite(field(value, "restUntil")?)?,
        guard_refusals: finite(field(value, "guardRefusals")?)? as i32,
        last_guard_refused: boolean(field(value, "lastGuardRefused")?)?,
        gap_jumps: finite(field(value, "gapJumps")?)? as i32,
        hazard_frames: finite(field(value, "hazardFrames")?)? as i32,
        own_objective_home: nullable_vec3_tuple(field(value, "ownObjectiveHome")?)?,
        enemy_objective_home: nullable_vec3_tuple(field(value, "enemyObjectiveHome")?)?,
        objective_role: string(field(value, "objectiveRole")?)?,
        touch_goal: boolean(field(value, "touchGoal")?)?,
        hold_position: boolean(field(value, "holdPosition")?)?,
        gate_shoot_at: nullable_vec3_tuple(field(value, "gateShootAt")?)?,
        gate_fired_at: finite(field(value, "gateFiredAt")?)?,
        coop_regrouping: boolean(field(value, "coopRegrouping")?)?,
        coop_regroup_at: finite(field(value, "coopRegroupAt")?)?,
        coop_regroup_until: finite(field(value, "coopRegroupUntil")?)?,
        level_started: boolean(field(value, "levelStarted")?)?,
        check_six_until: finite(field(value, "checkSixUntil")?)?,
        check_six_yaw,
        check_six_next_at: finite(field(value, "checkSixNextAt")?)?,
        roam_point: nullable_vec3_tuple(field(value, "roamPoint")?)?,
        roam_until: finite(field(value, "roamUntil")?)?,
        spawned_once: boolean(field(value, "spawnedOnce")?)?,
        last_weapon_number: finite(field(value, "lastWeaponNumber")?)? as i32,
        dead_since: finite(field(value, "deadSince")?)?,
        respawn_wait: finite(field(value, "respawnWait")?)?,
        respawn_press: boolean(field(value, "respawnPress")?)?,
        aim: BotAimState {
            pitch: finite(field(aim, "pitch")?)?,
            yaw: finite(field(aim, "yaw")?)?,
            pitch_velocity: finite(field(aim, "pitchVelocity")?)?,
            yaw_velocity: finite(field(aim, "yawVelocity")?)?,
            modifier_until: finite(field(aim, "modifierUntil")?)?,
        },
        path_state: BotPathState {
            path: read_nav_path(field(follow, "path")?)?,
            index: non_negative_integer(field(follow, "index")?)? as usize,
            stuck_origin: vec3_tuple(field(follow, "stuckOrigin")?)?,
            stuck_since: finite(field(follow, "stuckSince")?)?,
            stuck_count: non_negative_integer(field(follow, "stuckCount")?)? as i32,
            lift_wait_since: finite(field(follow, "liftWaitSince")?)?,
            lift_wait_z: finite(field(follow, "liftWaitZ")?)?,
            jump_ready_at: finite(field(follow, "jumpReadyAt")?)?,
            planned_at: finite(field(follow, "plannedAt")?)?,
        },
        awareness,
        unreachable_until,
        objective_home,
        said_this_level,
        explicit_goal,
        last_cmd: BotUsercmd {
            forwardmove: finite(field(cmd, "forwardmove")?)? as i32,
            sidemove: finite(field(cmd, "sidemove")?)? as i32,
            upmove: finite(field(cmd, "upmove")?)? as i32,
            buttons: non_negative_integer(field(cmd, "buttons")?)? as i32,
            impulse: non_negative_integer(field(cmd, "impulse")?)? as i32,
            view_angles: vec3_tuple(field(cmd, "viewAngles")?)?,
        },
    })
}

/// Serialize `RereleaseBrainMemory` to the TS `BotBrainCheckpointMemory` JSON format.
pub fn write_brain_memory(memory: &RereleaseBrainMemory) -> Value {
    let explicit_goal = match &memory.explicit_goal {
        None => Value::Null,
        Some(ExplicitGoal::Point { owner, point }) => json!({
            "owner": owner,
            "kind": "point",
            "point": vec3_json(*point),
            "entityId": -1,
        }),
        Some(ExplicitGoal::Entity {
            owner,
            point,
            entity_id,
        }) => json!({
            "owner": owner,
            "kind": "entity",
            "point": vec3_json(*point),
            "entityId": entity_id,
        }),
    };
    let mut map = serde_json::Map::with_capacity(56);
    map.insert("triggerWeapon".into(), json!(memory.trigger_weapon));
    map.insert("triggerHeldSince".into(), json!(memory.trigger_held_since));
    map.insert("triggerReadyAt".into(), json!(memory.trigger_ready_at));
    map.insert("targetId".into(), json!(memory.target_id));
    map.insert("goalPoint".into(), nullable_vec3_json(memory.goal_point));
    map.insert("goalEntityId".into(), json!(memory.goal_entity_id));
    map.insert("stuckTrips".into(), json!(memory.stuck_trips));
    map.insert("goalIsLive".into(), json!(memory.goal_is_live));
    map.insert("unstickUntil".into(), json!(memory.unstick_until));
    map.insert("pressUntil".into(), json!(memory.press_until));
    map.insert("unstickSide".into(), json!(memory.unstick_side));
    map.insert("explicitGoalDone".into(), json!(memory.explicit_goal_done));
    map.insert(
        "explicitGoalFailed".into(),
        json!(memory.explicit_goal_failed),
    );
    map.insert(
        "wedgeOrigin".into(),
        nullable_vec3_json(memory.wedge_origin),
    );
    map.insert("wedgeSince".into(), json!(memory.wedge_since));
    map.insert(
        "lastSafeOrigin".into(),
        nullable_vec3_json(memory.last_safe_origin),
    );
    map.insert("restPoint".into(), nullable_vec3_json(memory.rest_point));
    map.insert("restUntil".into(), json!(memory.rest_until));
    map.insert("guardRefusals".into(), json!(memory.guard_refusals));
    map.insert("lastGuardRefused".into(), json!(memory.last_guard_refused));
    map.insert("gapJumps".into(), json!(memory.gap_jumps));
    map.insert("hazardFrames".into(), json!(memory.hazard_frames));
    map.insert(
        "ownObjectiveHome".into(),
        nullable_vec3_json(memory.own_objective_home),
    );
    map.insert(
        "enemyObjectiveHome".into(),
        nullable_vec3_json(memory.enemy_objective_home),
    );
    map.insert("objectiveRole".into(), json!(memory.objective_role));
    map.insert("touchGoal".into(), json!(memory.touch_goal));
    map.insert("holdPosition".into(), json!(memory.hold_position));
    map.insert(
        "gateShootAt".into(),
        nullable_vec3_json(memory.gate_shoot_at),
    );
    map.insert("gateFiredAt".into(), json!(memory.gate_fired_at));
    map.insert("coopRegrouping".into(), json!(memory.coop_regrouping));
    map.insert("coopRegroupAt".into(), json!(memory.coop_regroup_at));
    map.insert("coopRegroupUntil".into(), json!(memory.coop_regroup_until));
    map.insert("levelStarted".into(), json!(memory.level_started));
    map.insert("checkSixUntil".into(), json!(memory.check_six_until));
    map.insert("checkSixYaw".into(), json!(memory.check_six_yaw));
    map.insert("checkSixNextAt".into(), json!(memory.check_six_next_at));
    map.insert("roamPoint".into(), nullable_vec3_json(memory.roam_point));
    map.insert("roamUntil".into(), json!(memory.roam_until));
    map.insert("spawnedOnce".into(), json!(memory.spawned_once));
    map.insert("lastWeaponNumber".into(), json!(memory.last_weapon_number));
    map.insert("deadSince".into(), json!(memory.dead_since));
    map.insert("respawnWait".into(), json!(memory.respawn_wait));
    map.insert("respawnPress".into(), json!(memory.respawn_press));
    map.insert(
        "aim".into(),
        json!({
            "pitch": memory.aim.pitch,
            "yaw": memory.aim.yaw,
            "pitchVelocity": memory.aim.pitch_velocity,
            "yawVelocity": memory.aim.yaw_velocity,
            "modifierUntil": memory.aim.modifier_until,
        }),
    );
    map.insert(
        "pathState".into(),
        json!({
            "path": write_nav_path(memory.path_state.path.as_ref()),
            "index": memory.path_state.index,
            "stuckOrigin": vec3_json(memory.path_state.stuck_origin),
            "stuckSince": memory.path_state.stuck_since,
            "stuckCount": memory.path_state.stuck_count,
            "liftWaitSince": memory.path_state.lift_wait_since,
            "liftWaitZ": memory.path_state.lift_wait_z,
            "jumpReadyAt": memory.path_state.jump_ready_at,
            "plannedAt": memory.path_state.planned_at,
        }),
    );
    map.insert(
        "awareness".into(),
        Value::Array(
            memory
                .awareness
                .iter()
                .map(|(entity, a)| {
                    json!({
                        "entity": entity,
                        "value": {
                            "id": a.id,
                            "sight": a.sight,
                            "weapon": a.weapon,
                            "lastContact": a.last_contact,
                            "lastSeen": a.last_seen,
                            "lastHeard": a.last_heard,
                            "lastKnownOrigin": vec3_json(a.last_known_origin),
                        },
                    })
                })
                .collect(),
        ),
    );
    map.insert(
        "unreachableUntil".into(),
        Value::Array(
            memory
                .unreachable_until
                .iter()
                .map(|(entity, time)| json!({ "entity": entity, "time": time }))
                .collect(),
        ),
    );
    map.insert(
        "objectiveHome".into(),
        Value::Array(
            memory
                .objective_home
                .iter()
                .map(|(entity, origin)| json!({ "entity": entity, "origin": vec3_json(*origin) }))
                .collect(),
        ),
    );
    map.insert("saidThisLevel".into(), json!(memory.said_this_level));
    map.insert("explicitGoal".into(), explicit_goal);
    map.insert(
        "lastCmd".into(),
        json!({
            "forwardmove": memory.last_cmd.forwardmove,
            "sidemove": memory.last_cmd.sidemove,
            "upmove": memory.last_cmd.upmove,
            "buttons": memory.last_cmd.buttons,
            "impulse": memory.last_cmd.impulse,
            "viewAngles": vec3_json(memory.last_cmd.view_angles),
        }),
    );
    Value::Object(map)
}

/// Decode `BotBrainCheckpoint` (`checkpoint.ts:177-182`).
pub fn read_brain_checkpoint(value: &Value) -> Result<RereleaseBrainCheckpoint, String> {
    if field(value, "version")?.as_i64() != Some(1) {
        return Err("bot.rerelease: expected brain version 1".to_string());
    }
    Ok(RereleaseBrainCheckpoint {
        version: 1,
        skill: string(field(value, "skill")?)?,
        game_mode: read_game_mode(field(value, "gameMode")?)?,
        memory: read_brain_memory(field(value, "memory")?)?,
    })
}

/// Serialize `RereleaseBrainCheckpoint` to JSON.
pub fn write_brain_checkpoint(checkpoint: &RereleaseBrainCheckpoint) -> Value {
    json!({
        "version": checkpoint.version,
        "skill": checkpoint.skill,
        "gameMode": write_game_mode(&checkpoint.game_mode),
        "memory": write_brain_memory(&checkpoint.memory),
    })
}

/// `readRereleaseBehavior`: decode and validate the complete checkpoint envelope.
pub fn read_rerelease_behavior(value: &Value) -> Result<RereleaseBehaviorCheckpoint, String> {
    if field(value, "version")?.as_i64() != Some(1) {
        return Err("bot.rerelease: expected version 1".to_string());
    }
    let source = string(field(value, "source")?)?;
    if source != "q1-rerelease" && source != "q2-rerelease" {
        return Err(format!("bot.rerelease: invalid source {source}"));
    }
    let definition = string(field(value, "definition")?)?;
    let rng = integer(field(value, "rng")?)? as i32;
    let brain = read_brain_checkpoint(field(value, "brain")?)?;
    let pending_chats = field(value, "pendingChats")?
        .as_array()
        .ok_or_else(|| "bot.rerelease: pendingChats must be a list".to_string())?
        .iter()
        .map(|entry| {
            let ev = field(entry, "event")?;
            Ok(PendingChatCheckpoint {
                time: finite(field(entry, "time")?)?,
                event: BotChatEvent {
                    locstring: string(field(ev, "locstring")?)?,
                    kind: string(field(ev, "type")?)?,
                    delay_ms: finite(field(ev, "delayMs")?)?,
                    team_only: boolean(field(ev, "teamOnly")?)?,
                },
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(RereleaseBehaviorCheckpoint {
        version: 1,
        source,
        definition,
        rng,
        brain,
        pending_chats,
    })
}

/// Serialize a `RereleaseBehaviorCheckpoint` to JSON matching `checkpoint.ts`.
pub fn write_rerelease_behavior(checkpoint: &RereleaseBehaviorCheckpoint) -> Value {
    json!({
        "version": checkpoint.version,
        "source": checkpoint.source,
        "definition": checkpoint.definition,
        "rng": checkpoint.rng,
        "brain": write_brain_checkpoint(&checkpoint.brain),
        "pendingChats": checkpoint.pending_chats.iter().map(|entry| json!({
            "time": entry.time,
            "event": {
                "locstring": entry.event.locstring,
                "type": entry.event.kind,
                "delayMs": entry.event.delay_ms,
                "teamOnly": entry.event.team_only,
            },
        })).collect::<Vec<_>>(),
    })
}
