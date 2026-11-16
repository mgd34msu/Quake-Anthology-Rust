// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease brain. Port of `bots/behavior/rerelease/brain.ts`
//! (memory cell, goal-status consts, goal engine, think drive).

use std::collections::{HashMap, HashSet};

use super::aim::{BotAimState, BotAimingSettings};
use super::path_follow::BotPathState;
use super::senses::BotAwareness;
use super::world::BotUsercmd;

pub const GOAL_STATUS_ERROR: i32 = 0;
pub const GOAL_STATUS_SUCCESS: i32 = 1;
pub const GOAL_STATUS_IN_PROGRESS: i32 = 2;

pub struct BotBrainMemory {
    pub trigger_weapon: i32,
    pub trigger_held_since: f64,
    pub trigger_ready_at: f64,
    pub aim: BotAimState,
    pub path_state: BotPathState,
    pub awareness: HashMap<i32, BotAwareness>,
    pub target_id: i32,
    pub goal_point: Option<(f64, f64, f64)>,
    pub goal_entity_id: i32,
    pub unreachable_until: HashMap<i32, f64>,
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
    pub objective_home: HashMap<i32, (f64, f64, f64)>,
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
    pub said_this_level: HashSet<String>,
    pub level_started: bool,
    pub check_six_until: f64,
    pub check_six_yaw: f64,
    pub check_six_next_at: f64,
    pub roam_point: Option<(f64, f64, f64)>,
    pub roam_until: f64,
    pub last_cmd: BotUsercmd,
    pub spawned_once: bool,
    pub last_weapon_number: i32,
    pub dead_since: f64,
    pub respawn_wait: f64,
    pub respawn_press: bool,
}

impl BotBrainMemory {
    pub fn new() -> Self {
        BotBrainMemory {
            trigger_weapon: 0,
            trigger_held_since: -1.0,
            trigger_ready_at: 0.0,
            aim: BotAimState::new(0.0, 0.0),
            path_state: BotPathState::new(),
            awareness: HashMap::new(),
            target_id: -1,
            goal_point: None,
            goal_entity_id: -1,
            unreachable_until: HashMap::new(),
            stuck_trips: 0,
            goal_is_live: false,
            unstick_until: 0.0,
            press_until: 0.0,
            unstick_side: 0,
            explicit_goal_done: false,
            explicit_goal_failed: false,
            wedge_origin: None,
            wedge_since: -1.0,
            last_safe_origin: None,
            rest_point: None,
            rest_until: 0.0,
            guard_refusals: 0,
            last_guard_refused: false,
            gap_jumps: 0,
            hazard_frames: 0,
            objective_home: HashMap::new(),
            own_objective_home: None,
            enemy_objective_home: None,
            objective_role: String::new(),
            touch_goal: false,
            hold_position: false,
            gate_shoot_at: None,
            gate_fired_at: -1.0,
            coop_regrouping: false,
            coop_regroup_at: 0.0,
            coop_regroup_until: 0.0,
            said_this_level: HashSet::new(),
            level_started: false,
            check_six_until: 0.0,
            check_six_yaw: 0.0,
            check_six_next_at: 0.0,
            roam_point: None,
            roam_until: 0.0,
            last_cmd: BotUsercmd::empty(),
            spawned_once: false,
            last_weapon_number: 0,
            dead_since: -1.0,
            respawn_wait: 0.0,
            respawn_press: false,
        }
    }
}

/// `BotBrainCheckpointMemory` (`brain.ts`): `BotBrainMemory`
/// minus the four maps (`awareness`, `unreachableUntil`,
/// `objectiveHome`, `saidThisLevel`), which ride as ordered
/// pairs for checkpoint serialization.
pub struct BotBrainCheckpointMemory {
    pub trigger_weapon: i32,
    pub trigger_held_since: f64,
    pub trigger_ready_at: f64,
    pub aim: BotAimState,
    pub path_state: BotPathState,
    pub awareness: Vec<(i32, BotAwareness)>,
    pub target_id: i32,
    pub goal_point: Option<(f64, f64, f64)>,
    pub goal_entity_id: i32,
    pub unreachable_until: Vec<(i32, f64)>,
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
    pub objective_home: Vec<(i32, (f64, f64, f64))>,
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
    pub said_this_level: Vec<String>,
    pub level_started: bool,
    pub check_six_until: f64,
    pub check_six_yaw: f64,
    pub check_six_next_at: f64,
    pub roam_point: Option<(f64, f64, f64)>,
    pub roam_until: f64,
    pub last_cmd: BotUsercmd,
    pub spawned_once: bool,
    pub last_weapon_number: i32,
    pub dead_since: f64,
    pub respawn_wait: f64,
    pub respawn_press: bool,
}

impl BotBrainCheckpointMemory {
    /// Snapshot a live `BotBrainMemory` (`Omit` + map forms).
    pub fn from_memory(memory: &BotBrainMemory) -> Self {
        fn clone_awareness(entry: &BotAwareness) -> BotAwareness {
            BotAwareness {
                id: entry.id,
                sight: entry.sight,
                weapon: entry.weapon,
                last_contact: entry.last_contact,
                last_seen: entry.last_seen,
                last_heard: entry.last_heard,
                last_known_origin: entry.last_known_origin,
            }
        }
        let mut awareness: Vec<(i32, BotAwareness)> = memory
            .awareness
            .iter()
            .map(|(id, entry)| (*id, clone_awareness(entry)))
            .collect();
        awareness.sort_by_key(|(id, _)| *id);
        let mut unreachable_until: Vec<(i32, f64)> =
            memory.unreachable_until.iter().map(|(id, t)| (*id, *t)).collect();
        unreachable_until.sort_by_key(|(id, _)| *id);
        let mut objective_home: Vec<(i32, (f64, f64, f64))> = memory
            .objective_home
            .iter()
            .map(|(id, origin)| (*id, *origin))
            .collect();
        objective_home.sort_by_key(|(id, _)| *id);
        let mut said_this_level: Vec<String> =
            memory.said_this_level.iter().map(|item| item.clone()).collect();
        said_this_level.sort();
        BotBrainCheckpointMemory {
            trigger_weapon: memory.trigger_weapon,
            trigger_held_since: memory.trigger_held_since,
            trigger_ready_at: memory.trigger_ready_at,
            aim: BotAimState {
                pitch: memory.aim.pitch,
                yaw: memory.aim.yaw,
                pitch_velocity: memory.aim.pitch_velocity,
                yaw_velocity: memory.aim.yaw_velocity,
                modifier_until: memory.aim.modifier_until,
            },
            path_state: BotPathState {
                path: memory.path_state.path.clone(),
                index: memory.path_state.index,
                stuck_origin: memory.path_state.stuck_origin,
                stuck_since: memory.path_state.stuck_since,
                stuck_count: memory.path_state.stuck_count,
                lift_wait_since: memory.path_state.lift_wait_since,
                lift_wait_z: memory.path_state.lift_wait_z,
                jump_ready_at: memory.path_state.jump_ready_at,
                planned_at: memory.path_state.planned_at,
            },
            awareness,
            target_id: memory.target_id,
            goal_point: memory.goal_point,
            goal_entity_id: memory.goal_entity_id,
            unreachable_until,
            stuck_trips: memory.stuck_trips,
            goal_is_live: memory.goal_is_live,
            unstick_until: memory.unstick_until,
            press_until: memory.press_until,
            unstick_side: memory.unstick_side,
            explicit_goal_done: memory.explicit_goal_done,
            explicit_goal_failed: memory.explicit_goal_failed,
            wedge_origin: memory.wedge_origin,
            wedge_since: memory.wedge_since,
            last_safe_origin: memory.last_safe_origin,
            rest_point: memory.rest_point,
            rest_until: memory.rest_until,
            guard_refusals: memory.guard_refusals,
            last_guard_refused: memory.last_guard_refused,
            gap_jumps: memory.gap_jumps,
            hazard_frames: memory.hazard_frames,
            objective_home,
            own_objective_home: memory.own_objective_home,
            enemy_objective_home: memory.enemy_objective_home,
            objective_role: memory.objective_role.clone(),
            touch_goal: memory.touch_goal,
            hold_position: memory.hold_position,
            gate_shoot_at: memory.gate_shoot_at,
            gate_fired_at: memory.gate_fired_at,
            coop_regrouping: memory.coop_regrouping,
            coop_regroup_at: memory.coop_regroup_at,
            coop_regroup_until: memory.coop_regroup_until,
            said_this_level,
            level_started: memory.level_started,
            check_six_until: memory.check_six_until,
            check_six_yaw: memory.check_six_yaw,
            check_six_next_at: memory.check_six_next_at,
            roam_point: memory.roam_point,
            roam_until: memory.roam_until,
            last_cmd: memory.last_cmd.clone(),
            spawned_once: memory.spawned_once,
            last_weapon_number: memory.last_weapon_number,
            dead_since: memory.dead_since,
            respawn_wait: memory.respawn_wait,
            respawn_press: memory.respawn_press,
        }
    }
}

/// `BotBrainCheckpoint` (`brain.ts`).
pub struct BotBrainCheckpoint {
    pub version: i32,
    pub skill: String,
    pub game_mode: BotGameMode,
    pub memory: BotBrainCheckpointMemory,
}

pub const STUCK_SECONDS: f64 = 0.6;
pub const REPLAN_SECONDS: f64 = 2.0;
pub const STUCK_GIVE_UP: i32 = 3;
pub const ROAM_RADIUS: f64 = 4096.0;
pub const EDGE_LOOKAHEAD: f64 = 32.0;
pub const EDGE_STOP_SECONDS: f64 = 0.15;
pub const EDGE_PROBE_STEP: f64 = 16.0;
pub const EDGE_DROP_CHECK: f64 = 1024.0;
pub const JUMP_AIR_SECONDS: f64 = 0.7;
pub const JUMP_VELOCITY: f64 = 270.0;
pub const GRAVITY: f64 = 800.0;
pub const GAP_LANDING_SEARCH: f64 = 320.0;
pub const GAP_LANDING_RISE: f64 = 40.0;
pub const GAP_JUMP_TRIGGER: f64 = 32.0;
pub const GAP_REACH_MARGIN: f64 = 0.85;

pub struct BotMovement {
    pub gravity: f64,
    pub jump_velocity: f64,
    pub jump_air_seconds: f64,
    pub maximum_landing_rise: f64,
    pub start_above: f64,
    pub body_mins: (f64, f64, f64),
    pub body_maxs: (f64, f64, f64),
}

pub enum ExplicitGoal {
    Point {
        owner: String,
        point: (f64, f64, f64),
    },
    Entity {
        owner: String,
        point: (f64, f64, f64),
        entity_id: i32,
    },
}

pub fn default_aim_settings() -> BotAimingSettings {
    BotAimingSettings {
        max_acceleration: 0.0,
        spring_stiffness: 0.0,
        damping: 0.0,
        velocity_offset: 0.0,
        lead_targets: false,
        modifier_max_angle: 0.0,
        modifier_apply_time: 0.0,
        modifier_accel_scalar: 0.0,
        modifier_spring_scalar: 0.0,
        modifier_damping_scalar: 0.0,
    }
}

#[cfg(test)]
mod tests;

pub struct BotBrainConfig {
    pub skill: String,
    pub game_mode: BotGameMode,
    pub game_mode_str: String,
    pub rng: std::cell::RefCell<crate::behavior::rerelease::rng::Xorshift32>,
    pub max_health: i32,
    pub run_speed: f64,
    pub walk_speed: f64,
    pub movement: BotMovement,
    pub on_chat: Option<Box<dyn Fn(crate::behavior::rerelease::profile::BotChatEvent)>>,
    pub weapon_impulse: Option<Box<dyn Fn(i32) -> i32>>,
    pub on_weapon_select: Option<Box<dyn Fn(i32)>>,
    pub human_teammate_near: bool,
    pub knowledge: crate::behavior::rerelease::data::knowledge::BotKnowledge,
}

/// The rerelease brain: memory + config; the think drive lands
/// with the goal pipeline.
pub struct BotBrain {
    pub state: BotBrainMemory,
    pub config: BotBrainConfig,
    pub settings_skill: String,
    pub explicit_goal: Option<ExplicitGoal>,
    planned_goal: Option<(f64, f64, f64)>,
    failed_plan_goal: Option<(f64, f64, f64)>,
    hazard_cache: std::cell::RefCell<HashMap<i32, bool>>,
    hazard_nodes_key: std::cell::RefCell<Option<(usize, Vec<i32>)>>,
}

impl BotBrain {
    pub fn new(config: BotBrainConfig) -> Self {
        let settings_skill = config.skill.clone();
        if config.knowledge.skill(&settings_skill).is_none() && config.knowledge.skills.is_empty() {
            panic!(
                "bot_brain: no skill settings available (asked for \"{}\")",
                settings_skill
            );
        }
        BotBrain {
            state: BotBrainMemory::new(),
            config,
            settings_skill,
            explicit_goal: None,
            planned_goal: None,
            failed_plan_goal: None,
            hazard_cache: std::cell::RefCell::new(HashMap::new()),
            hazard_nodes_key: std::cell::RefCell::new(None),
        }
    }

    pub fn guard_refusals(&self) -> i32 {
        self.state.guard_refusals
    }

    pub fn gap_jumps(&self) -> i32 {
        self.state.gap_jumps
    }

    pub fn hazard_frames(&self) -> i32 {
        self.state.hazard_frames
    }

    /// `bot_movetopoint`: path to a world point.
    pub fn request_move_to_point(&mut self, point: (f64, f64, f64)) {
        self.set_point_goal(point, "external".to_string());
    }

    pub fn set_objective_goal(&mut self, point: Option<(f64, f64, f64)>) {
        if matches!(&self.explicit_goal, Some(ExplicitGoal::Point { owner, .. }) if owner == "external")
        {
            return;
        }
        if matches!(&self.explicit_goal, Some(ExplicitGoal::Entity { owner, .. }) if owner == "external")
        {
            return;
        }
        match point {
            None => {
                if matches!(&self.explicit_goal, Some(ExplicitGoal::Point { owner, .. }) if owner == "objective")
                    || matches!(&self.explicit_goal, Some(ExplicitGoal::Entity { owner, .. }) if owner == "objective")
                {
                    self.clear_explicit_goal();
                }
            }
            Some(point) => {
                let same = matches!(
                    &self.explicit_goal,
                    Some(ExplicitGoal::Point { owner, point: existing })
                        if owner == "objective" && distance(*existing, point) < 8.0
                );
                if !same {
                    self.set_point_goal(point, "objective".to_string());
                }
            }
        }
    }

    fn set_point_goal(&mut self, point: (f64, f64, f64), owner: String) {
        let same = matches!(
            &self.explicit_goal,
            Some(ExplicitGoal::Point { owner: existing_owner, point: existing })
                if existing_owner == &owner && distance(*existing, point) < 8.0
        );
        if same {
            return;
        }
        self.explicit_goal = Some(ExplicitGoal::Point { owner, point });
        self.state.explicit_goal_done = false;
        self.state.explicit_goal_failed = false;
        self.state.path_state.clear();
    }

    /// `bot_followentity`: path to an entity, re-planned as it moves.
    pub fn request_follow_entity(&mut self, entity_id: i32, origin: (f64, f64, f64)) {
        if matches!(
            &self.explicit_goal,
            Some(ExplicitGoal::Entity { entity_id: existing, .. }) if existing == &entity_id
        ) {
            self.explicit_goal = Some(ExplicitGoal::Entity {
                owner: "external".to_string(),
                point: origin,
                entity_id,
            });
            self.state.goal_point = Some(origin);
            return;
        }
        self.explicit_goal = Some(ExplicitGoal::Entity {
            owner: "external".to_string(),
            point: origin,
            entity_id,
        });
        self.state.explicit_goal_done = false;
        self.state.explicit_goal_failed = false;
        self.state.path_state.clear();
    }

    /// The state of the goal the last think left the explicit goal in.
    pub fn goal_status(&self) -> i32 {
        if self.explicit_goal.is_none() {
            return GOAL_STATUS_ERROR;
        }
        if self.state.explicit_goal_failed {
            return GOAL_STATUS_ERROR;
        }
        if self.state.explicit_goal_done {
            return GOAL_STATUS_SUCCESS;
        }
        GOAL_STATUS_IN_PROGRESS
    }

    pub fn clear_explicit_goal(&mut self) {
        if self.explicit_goal.is_some() {
            self.state.path_state.clear();
        }
        self.explicit_goal = None;
        self.state.explicit_goal_done = false;
        self.state.explicit_goal_failed = false;
        self.state.goal_point = None;
        self.state.goal_entity_id = -1;
    }

    pub fn reset_for_level(&mut self) {
        self.state.trigger_weapon = 0;
        self.state.trigger_held_since = -1.0;
        self.state.trigger_ready_at = 0.0;
        self.state.path_state.clear();
        self.state.awareness.clear();
        self.clear_explicit_goal();
        self.state.target_id = -1;
        self.state.goal_point = None;
        self.state.goal_entity_id = -1;
        self.state.unreachable_until.clear();
        self.state.stuck_trips = 0;
        self.state.unstick_until = 0.0;
        self.state.press_until = 0.0;
        self.state.roam_point = None;
        self.state.roam_until = 0.0;
        self.state.check_six_until = 0.0;
        self.state.check_six_yaw = 0.0;
        self.state.check_six_next_at = 0.0;
        self.state.dead_since = -1.0;
        self.state.last_weapon_number = 0;
        self.state.last_cmd = BotUsercmd::empty();
        self.state.wedge_origin = None;
        self.state.last_safe_origin = None;
        self.state.rest_point = None;
        self.state.rest_until = 0.0;
        self.state.wedge_since = -1.0;
        self.state.objective_home.clear();
        self.state.own_objective_home = None;
        self.state.enemy_objective_home = None;
        self.state.objective_role = String::new();
        self.state.coop_regrouping = false;
        self.state.coop_regroup_at = 0.0;
        self.state.coop_regroup_until = 0.0;
        self.state.said_this_level.clear();
        self.state.level_started = false;
    }

    pub fn set_game_mode(&mut self, mode: BotGameMode) {
        self.config.game_mode = mode.clone();
        self.config.game_mode_str = mode.game_type;
    }

    /// The enemy the brain is currently fighting, or -1.
    pub fn current_target(&self) -> i32 {
        self.state.target_id
    }
}

fn distance(left: (f64, f64, f64), right: (f64, f64, f64)) -> f64 {
    ((left.0 - right.0).powi(2) + (left.1 - right.1).powi(2) + (left.2 - right.2).powi(2)).sqrt()
}

fn v3_json(v: (f64, f64, f64)) -> serde_json::Value {
    serde_json::json!({"x": v.0, "y": v.1, "z": v.2})
}

fn vec3_json(v: Option<(f64, f64, f64)>) -> serde_json::Value {
    match v {
        Some(v) => v3_json(v),
        None => serde_json::Value::Null,
    }
}

impl crate::behavior::rerelease::profile::BrainHost for BotBrain {
    fn think(&mut self, world: &dyn crate::behavior::rerelease::world::BotWorld) -> BotUsercmd {
        self.think(world)
    }

    fn set_objective_goal(&mut self, point: Option<(f64, f64, f64)>) {
        self.set_objective_goal(point);
    }

    fn request_move_to_point(&mut self, point: (f64, f64, f64)) {
        self.request_move_to_point(point);
    }

    fn request_follow_entity(&mut self, entity: i32, origin: (f64, f64, f64)) {
        self.request_follow_entity(entity, origin);
    }

    fn clear_explicit_goal(&mut self) {
        self.clear_explicit_goal();
    }

    fn goal_status(&self) -> i32 {
        self.goal_status()
    }

    fn reset_for_level(&mut self) {
        self.reset_for_level();
    }

    fn set_game_mode(&mut self, mode: i32) {
        let mode = BotGameMode {
            game_type: match mode {
                0 => "deathmatch".to_string(),
                1 => "tdm".to_string(),
                3 => "coop".to_string(),
                4 => "horde".to_string(),
                5 => "ctf".to_string(),
                _ => "deathmatch".to_string(),
            },
            weapon_stay: false,
            has_teams: None,
            team_damage: None,
        };
        self.set_game_mode(mode);
    }

    fn checkpoint(&self) -> serde_json::Value {
        let m = &self.state;
        let path_state = &m.path_state;
        let path_json = match &path_state.path {
            None => serde_json::Value::Null,
            Some(path) => serde_json::json!({
                "nodes": path.nodes,
                "points": path.points.iter().map(|p| v3_json(*p)).collect::<Vec<_>>(),
                "links": path.links.iter().map(|link| match link {
                    None => serde_json::Value::Null,
                    Some(link) => serde_json::json!({
                        "from": link.from,
                        "to": link.to,
                        "type": link.link_type,
                        "traversal": match &link.traversal {
                            None => serde_json::Value::Null,
                            Some(t) => serde_json::json!({
                                "funnel": v3_json(t.funnel),
                                "start": v3_json(t.start),
                                "end": v3_json(t.end),
                            }),
                        },
                        "entityBounds": match &link.entity_bounds {
                            None => serde_json::Value::Null,
                            Some((mins, maxs)) => serde_json::json!({
                                "mins": v3_json(*mins),
                                "maxs": v3_json(*maxs),
                            }),
                        },
                    }),
                }).collect::<Vec<_>>(),
                "cost": path.cost,
                "generation": path.generation,
                "mapDigest": path.map_digest,
            }),
        };
        let explicit_goal = match &self.explicit_goal {
            None => serde_json::Value::Null,
            Some(ExplicitGoal::Point { owner, point }) => serde_json::json!({
                "owner": owner,
                "kind": "point",
                "point": v3_json(*point),
                "entityId": -1,
            }),
            Some(ExplicitGoal::Entity {
                owner,
                point,
                entity_id,
            }) => serde_json::json!({
                "owner": owner,
                "kind": "entity",
                "point": v3_json(*point),
                "entityId": *entity_id,
            }),
        };
        let mut awareness = m
            .awareness
            .values()
            .map(|value| {
                serde_json::json!({
                    "entity": value.id,
                    "value": {
                        "id": value.id,
                        "sight": value.sight,
                        "weapon": value.weapon,
                        "lastContact": value.last_contact,
                        "lastSeen": value.last_seen,
                        "lastHeard": value.last_heard,
                        "lastKnownOrigin": v3_json(value.last_known_origin),
                    },
                })
            })
            .collect::<Vec<_>>();
        awareness.sort_by(|a, b| a["entity"].as_i64().cmp(&b["entity"].as_i64()));
        let mut unreachable_until = m
            .unreachable_until
            .iter()
            .map(|(entity, time)| serde_json::json!({"entity": *entity, "time": *time}))
            .collect::<Vec<_>>();
        unreachable_until.sort_by(|a, b| a["entity"].as_i64().cmp(&b["entity"].as_i64()));
        let mut objective_home = m.objective_home.iter().map(|(entity, origin)| {
            serde_json::json!({"entity": *entity, "origin": v3_json(*origin)})
        }).collect::<Vec<_>>();
        objective_home.sort_by(|a, b| a["entity"].as_i64().cmp(&b["entity"].as_i64()));
        let mut said_this_level = m.said_this_level.iter().cloned().collect::<Vec<_>>();
        said_this_level.sort();
        let mut game_mode = serde_json::json!({
            "gameType": self.config.game_mode.game_type,
            "weaponStay": self.config.game_mode.weapon_stay,
        });
        if let Some(has_teams) = self.config.game_mode.has_teams {
            game_mode["hasTeams"] = serde_json::json!(has_teams);
        }
        if let Some(team_damage) = self.config.game_mode.team_damage {
            game_mode["teamDamage"] = serde_json::json!(team_damage);
        }
        let mut memory = serde_json::Map::new();
        let mut put = |k: &str, v: serde_json::Value| {
            memory.insert(k.to_string(), v);
        };
        put("triggerWeapon", serde_json::json!(m.trigger_weapon));
        put("triggerHeldSince", serde_json::json!(m.trigger_held_since));
        put("triggerReadyAt", serde_json::json!(m.trigger_ready_at));
        put("targetId", serde_json::json!(m.target_id));
        put("goalPoint", vec3_json(m.goal_point));
        put("goalEntityId", serde_json::json!(m.goal_entity_id));
        put("stuckTrips", serde_json::json!(m.stuck_trips));
        put("goalIsLive", serde_json::json!(m.goal_is_live));
        put("unstickUntil", serde_json::json!(m.unstick_until));
        put("pressUntil", serde_json::json!(m.press_until));
        put("unstickSide", serde_json::json!(m.unstick_side));
        put("explicitGoalDone", serde_json::json!(m.explicit_goal_done));
        put(
            "explicitGoalFailed",
            serde_json::json!(m.explicit_goal_failed),
        );
        put("wedgeOrigin", vec3_json(m.wedge_origin));
        put("wedgeSince", serde_json::json!(m.wedge_since));
        put("lastSafeOrigin", vec3_json(m.last_safe_origin));
        put("restPoint", vec3_json(m.rest_point));
        put("restUntil", serde_json::json!(m.rest_until));
        put("guardRefusals", serde_json::json!(m.guard_refusals));
        put("lastGuardRefused", serde_json::json!(m.last_guard_refused));
        put("gapJumps", serde_json::json!(m.gap_jumps));
        put("hazardFrames", serde_json::json!(m.hazard_frames));
        put("ownObjectiveHome", vec3_json(m.own_objective_home));
        put("enemyObjectiveHome", vec3_json(m.enemy_objective_home));
        put("objectiveRole", serde_json::json!(m.objective_role));
        put("touchGoal", serde_json::json!(m.touch_goal));
        put("holdPosition", serde_json::json!(m.hold_position));
        put("gateShootAt", vec3_json(m.gate_shoot_at));
        put("gateFiredAt", serde_json::json!(m.gate_fired_at));
        put("coopRegrouping", serde_json::json!(m.coop_regrouping));
        put("coopRegroupAt", serde_json::json!(m.coop_regroup_at));
        put("coopRegroupUntil", serde_json::json!(m.coop_regroup_until));
        put("levelStarted", serde_json::json!(m.level_started));
        put("checkSixUntil", serde_json::json!(m.check_six_until));
        put("checkSixYaw", serde_json::json!(m.check_six_yaw));
        put("checkSixNextAt", serde_json::json!(m.check_six_next_at));
        put("roamPoint", vec3_json(m.roam_point));
        put("roamUntil", serde_json::json!(m.roam_until));
        put("spawnedOnce", serde_json::json!(m.spawned_once));
        put("lastWeaponNumber", serde_json::json!(m.last_weapon_number));
        put("deadSince", serde_json::json!(m.dead_since));
        put("respawnWait", serde_json::json!(m.respawn_wait));
        put("respawnPress", serde_json::json!(m.respawn_press));
        put(
            "aim",
            serde_json::json!({
                "pitch": m.aim.pitch,
                "yaw": m.aim.yaw,
                "pitchVelocity": m.aim.pitch_velocity,
                "yawVelocity": m.aim.yaw_velocity,
                "modifierUntil": m.aim.modifier_until,
            }),
        );
        put(
            "pathState",
            serde_json::json!({
                "path": path_json,
                "index": path_state.index,
                "stuckOrigin": v3_json(path_state.stuck_origin),
                "stuckSince": path_state.stuck_since,
                "stuckCount": path_state.stuck_count,
                "liftWaitSince": path_state.lift_wait_since,
                "liftWaitZ": path_state.lift_wait_z,
                "jumpReadyAt": path_state.jump_ready_at,
                "plannedAt": path_state.planned_at,
            }),
        );
        put("awareness", serde_json::json!(awareness));
        put("unreachableUntil", serde_json::json!(unreachable_until));
        put("objectiveHome", serde_json::json!(objective_home));
        put("saidThisLevel", serde_json::json!(said_this_level));
        put("explicitGoal", explicit_goal);
        put(
            "lastCmd",
            serde_json::json!({
                "forwardmove": m.last_cmd.forwardmove,
                "sidemove": m.last_cmd.sidemove,
                "upmove": m.last_cmd.upmove,
                "buttons": m.last_cmd.buttons,
                "impulse": m.last_cmd.impulse,
                "viewAngles": v3_json(m.last_cmd.view_angles),
            }),
        );
        let memory = serde_json::Value::Object(memory);
        let mut root = serde_json::json!({
            "version": 1,
            "skill": self.settings_skill,
            "gameMode": game_mode,
        });
        root["memory"] = memory;
        root
    }

    fn restore(&mut self, checkpoint: &serde_json::Value) {
        use quake_persistence::save_value::SaveReader;
        let boom = |e: quake_persistence::save_value::SaveFormatError| -> ! {
            panic!(
                "Bot behavior checkpoint invalid at {}: {}",
                e.path, e.message
            );
        };
        let reader = SaveReader::with_path(checkpoint, "bot.brain");
        let version = reader
            .field("version")
            .unwrap_or_else(|e| boom(e))
            .literal_i64(1)
            .unwrap_or_else(|e| boom(e));
        let skill = reader
            .field("skill")
            .unwrap_or_else(|e| boom(e))
            .string()
            .unwrap_or_else(|e| boom(e));
        if version != 1 || skill != self.settings_skill {
            panic!("Bot behavior checkpoint has another source skill/profile version");
        }
        let mode_reader = reader.field("gameMode").unwrap_or_else(|e| boom(e));
        let game_mode = BotGameMode {
            game_type: mode_reader
                .field("gameType")
                .unwrap_or_else(|e| boom(e))
                .string()
                .unwrap_or_else(|e| boom(e)),
            weapon_stay: mode_reader
                .field("weaponStay")
                .unwrap_or_else(|e| boom(e))
                .boolean()
                .unwrap_or_else(|e| boom(e)),
            has_teams: match mode_reader
                .field("hasTeams")
                .unwrap_or_else(|e| boom(e))
                .raw()
            {
                None => None,
                Some(_) => Some(
                    mode_reader
                        .field("hasTeams")
                        .unwrap_or_else(|e| boom(e))
                        .boolean()
                        .unwrap_or_else(|e| boom(e)),
                ),
            },
            team_damage: match mode_reader
                .field("teamDamage")
                .unwrap_or_else(|e| boom(e))
                .raw()
            {
                None => None,
                Some(_) => Some(
                    mode_reader
                        .field("teamDamage")
                        .unwrap_or_else(|e| boom(e))
                        .boolean()
                        .unwrap_or_else(|e| boom(e)),
                ),
            },
        };
        let r = reader.field("memory").unwrap_or_else(|e| boom(e));
        let vec3 = |f: &str| -> (f64, f64, f64) {
            let v = r.field(f).unwrap_or_else(|e| boom(e));
            (
                v.field("x")
                    .unwrap_or_else(|e| boom(e))
                    .finite()
                    .unwrap_or_else(|e| boom(e)),
                v.field("y")
                    .unwrap_or_else(|e| boom(e))
                    .finite()
                    .unwrap_or_else(|e| boom(e)),
                v.field("z")
                    .unwrap_or_else(|e| boom(e))
                    .finite()
                    .unwrap_or_else(|e| boom(e)),
            )
        };
        let vec3_opt = |f: &str| -> Option<(f64, f64, f64)> {
            match r.field(f).unwrap_or_else(|e| boom(e)).raw() {
                None | Some(serde_json::Value::Null) => None,
                Some(_) => Some(vec3(f)),
            }
        };
        let path_state = {
            let f = r.field("pathState").unwrap_or_else(|e| boom(e));
            let path_raw = f.field("path").unwrap_or_else(|e| boom(e));
            let path = match path_raw.raw() {
                None | Some(serde_json::Value::Null) => None,
                Some(_) => {
                    let link_type = |e: &SaveReader| -> i32 {
                        let v = e.integer(0).unwrap_or_else(|e| boom(e));
                        if !(0..=10).contains(&v) {
                            panic!("Invalid navigation link type");
                        }
                        v as i32
                    };
                    Some(super::nav::NavPath {
                        nodes: path_raw
                            .field("nodes")
                            .unwrap_or_else(|e| boom(e))
                            .list(|e| e.integer(0))
                            .unwrap_or_else(|e| boom(e))
                            .into_iter()
                            .map(|v| v as i32)
                            .collect(),
                        points: path_raw
                            .field("points")
                            .unwrap_or_else(|e| boom(e))
                            .list(|e| {
                                Ok((
                                    e.field("x")
                                        .unwrap_or_else(|x| boom(x))
                                        .finite()
                                        .unwrap_or_else(|x| boom(x)),
                                    e.field("y")
                                        .unwrap_or_else(|x| boom(x))
                                        .finite()
                                        .unwrap_or_else(|x| boom(x)),
                                    e.field("z")
                                        .unwrap_or_else(|x| boom(x))
                                        .finite()
                                        .unwrap_or_else(|x| boom(x)),
                                ))
                            })
                            .unwrap_or_else(|e| boom(e)),
                        links: path_raw
                            .field("links")
                            .unwrap_or_else(|e| boom(e))
                            .list(|e| {
                                if e.raw().is_none() || e.raw() == Some(&serde_json::Value::Null) {
                                    return Ok(None);
                                }
                                let trav = e.field("traversal").unwrap_or_else(|x| boom(x));
                                let traversal = match trav.raw() {
                                    None | Some(serde_json::Value::Null) => None,
                                    Some(_) => {
                                        let tf = trav.field("funnel").unwrap_or_else(|x| boom(x));
                                        let ts = trav.field("start").unwrap_or_else(|x| boom(x));
                                        let te = trav.field("end").unwrap_or_else(|x| boom(x));
                                        Some(super::nav::NavTraversal {
                                            funnel: (
                                                tf.field("x")
                                                    .unwrap_or_else(|y| boom(y))
                                                    .finite()
                                                    .unwrap_or_else(|y| boom(y)),
                                                tf.field("y")
                                                    .unwrap_or_else(|y| boom(y))
                                                    .finite()
                                                    .unwrap_or_else(|y| boom(y)),
                                                tf.field("z")
                                                    .unwrap_or_else(|y| boom(y))
                                                    .finite()
                                                    .unwrap_or_else(|y| boom(y)),
                                            ),
                                            start: (
                                                ts.field("x")
                                                    .unwrap_or_else(|y| boom(y))
                                                    .finite()
                                                    .unwrap_or_else(|y| boom(y)),
                                                ts.field("y")
                                                    .unwrap_or_else(|y| boom(y))
                                                    .finite()
                                                    .unwrap_or_else(|y| boom(y)),
                                                ts.field("z")
                                                    .unwrap_or_else(|y| boom(y))
                                                    .finite()
                                                    .unwrap_or_else(|y| boom(y)),
                                            ),
                                            end: (
                                                te.field("x")
                                                    .unwrap_or_else(|y| boom(y))
                                                    .finite()
                                                    .unwrap_or_else(|y| boom(y)),
                                                te.field("y")
                                                    .unwrap_or_else(|y| boom(y))
                                                    .finite()
                                                    .unwrap_or_else(|y| boom(y)),
                                                te.field("z")
                                                    .unwrap_or_else(|y| boom(y))
                                                    .finite()
                                                    .unwrap_or_else(|y| boom(y)),
                                            ),
                                        })
                                    }
                                };
                                let bounds = e.field("entityBounds").unwrap_or_else(|x| boom(x));
                                let entity_bounds = match bounds.raw() {
                                    None | Some(serde_json::Value::Null) => None,
                                    Some(_) => {
                                        let mins = bounds.field("mins").unwrap_or_else(|x| boom(x));
                                        let maxs = bounds.field("maxs").unwrap_or_else(|x| boom(x));
                                        Some((
                                            (
                                                mins.field("x")
                                                    .unwrap_or_else(|y| boom(y))
                                                    .finite()
                                                    .unwrap_or_else(|y| boom(y)),
                                                mins.field("y")
                                                    .unwrap_or_else(|y| boom(y))
                                                    .finite()
                                                    .unwrap_or_else(|y| boom(y)),
                                                mins.field("z")
                                                    .unwrap_or_else(|y| boom(y))
                                                    .finite()
                                                    .unwrap_or_else(|y| boom(y)),
                                            ),
                                            (
                                                maxs.field("x")
                                                    .unwrap_or_else(|y| boom(y))
                                                    .finite()
                                                    .unwrap_or_else(|y| boom(y)),
                                                maxs.field("y")
                                                    .unwrap_or_else(|y| boom(y))
                                                    .finite()
                                                    .unwrap_or_else(|y| boom(y)),
                                                maxs.field("z")
                                                    .unwrap_or_else(|y| boom(y))
                                                    .finite()
                                                    .unwrap_or_else(|y| boom(y)),
                                            ),
                                        ))
                                    }
                                };
                                let from = e
                                    .field("from")
                                    .unwrap_or_else(|x| boom(x))
                                    .integer(0)
                                    .unwrap_or_else(|x| boom(x))
                                    as i32;
                                let to = e
                                    .field("to")
                                    .unwrap_or_else(|x| boom(x))
                                    .integer(0)
                                    .unwrap_or_else(|x| boom(x))
                                    as i32;
                                let lt = link_type(&e.field("type").unwrap_or_else(|x| boom(x)));
                                Ok(Some(super::nav::NavGraphLink {
                                    from,
                                    to,
                                    link_type: lt,
                                    traversal,
                                    entity_bounds,
                                }))
                            })
                            .unwrap_or_else(|e| boom(e)),
                        cost: path_raw
                            .field("cost")
                            .unwrap_or_else(|e| boom(e))
                            .finite()
                            .unwrap_or_else(|e| boom(e)),
                        generation: path_raw
                            .field("generation")
                            .unwrap_or_else(|e| boom(e))
                            .integer(0)
                            .unwrap_or_else(|e| boom(e)) as i32,
                        map_digest: path_raw
                            .field("mapDigest")
                            .unwrap_or_else(|e| boom(e))
                            .string()
                            .unwrap_or_else(|e| boom(e)),
                    })
                }
            };
            let s = f.field("stuckOrigin").unwrap_or_else(|e| boom(e));
            super::path_follow::BotPathState {
                path,
                index: f
                    .field("index")
                    .unwrap_or_else(|e| boom(e))
                    .integer(0)
                    .unwrap_or_else(|e| boom(e)) as usize,
                stuck_origin: (
                    s.field("x")
                        .unwrap_or_else(|e| boom(e))
                        .finite()
                        .unwrap_or_else(|e| boom(e)),
                    s.field("y")
                        .unwrap_or_else(|e| boom(e))
                        .finite()
                        .unwrap_or_else(|e| boom(e)),
                    s.field("z")
                        .unwrap_or_else(|e| boom(e))
                        .finite()
                        .unwrap_or_else(|e| boom(e)),
                ),
                stuck_since: f
                    .field("stuckSince")
                    .unwrap_or_else(|e| boom(e))
                    .finite()
                    .unwrap_or_else(|e| boom(e)),
                stuck_count: f
                    .field("stuckCount")
                    .unwrap_or_else(|e| boom(e))
                    .integer(0)
                    .unwrap_or_else(|e| boom(e)) as i32,
                lift_wait_since: f
                    .field("liftWaitSince")
                    .unwrap_or_else(|e| boom(e))
                    .finite()
                    .unwrap_or_else(|e| boom(e)),
                lift_wait_z: f
                    .field("liftWaitZ")
                    .unwrap_or_else(|e| boom(e))
                    .finite()
                    .unwrap_or_else(|e| boom(e)),
                jump_ready_at: f
                    .field("jumpReadyAt")
                    .unwrap_or_else(|e| boom(e))
                    .finite()
                    .unwrap_or_else(|e| boom(e)),
                planned_at: f
                    .field("plannedAt")
                    .unwrap_or_else(|e| boom(e))
                    .finite()
                    .unwrap_or_else(|e| boom(e)),
            }
        };
        let aim = {
            let a = r.field("aim").unwrap_or_else(|e| boom(e));
            BotAimState {
                pitch: a
                    .field("pitch")
                    .unwrap_or_else(|e| boom(e))
                    .finite()
                    .unwrap_or_else(|e| boom(e)),
                yaw: a
                    .field("yaw")
                    .unwrap_or_else(|e| boom(e))
                    .finite()
                    .unwrap_or_else(|e| boom(e)),
                pitch_velocity: a
                    .field("pitchVelocity")
                    .unwrap_or_else(|e| boom(e))
                    .finite()
                    .unwrap_or_else(|e| boom(e)),
                yaw_velocity: a
                    .field("yawVelocity")
                    .unwrap_or_else(|e| boom(e))
                    .finite()
                    .unwrap_or_else(|e| boom(e)),
                modifier_until: a
                    .field("modifierUntil")
                    .unwrap_or_else(|e| boom(e))
                    .finite()
                    .unwrap_or_else(|e| boom(e)),
            }
        };
        // TS restore also clears the pacing-only plan state.
        self.planned_goal = None;
        self.state = BotBrainMemory {
            trigger_weapon: r
                .field("triggerWeapon")
                .unwrap_or_else(|e| boom(e))
                .integer(0)
                .unwrap_or_else(|e| boom(e)) as i32,
            trigger_held_since: r
                .field("triggerHeldSince")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)),
            trigger_ready_at: r
                .field("triggerReadyAt")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)),
            aim,
            path_state,
            awareness: r
                .field("awareness")
                .unwrap_or_else(|e| boom(e))
                .list(|e| {
                    let value = e.field("value").unwrap_or_else(|x| boom(x));
                    let o = value.field("lastKnownOrigin").unwrap_or_else(|x| boom(x));
                    let id = value
                        .field("id")
                        .unwrap_or_else(|x| boom(x))
                        .integer(0)
                        .unwrap_or_else(|x| boom(x)) as i32;
                    Ok((
                        id,
                        super::senses::BotAwareness {
                            id,
                            sight: value
                                .field("sight")
                                .unwrap_or_else(|x| boom(x))
                                .finite()
                                .unwrap_or_else(|x| boom(x)),
                            weapon: value
                                .field("weapon")
                                .unwrap_or_else(|x| boom(x))
                                .finite()
                                .unwrap_or_else(|x| boom(x)),
                            last_contact: value
                                .field("lastContact")
                                .unwrap_or_else(|x| boom(x))
                                .finite()
                                .unwrap_or_else(|x| boom(x)),
                            last_seen: value
                                .field("lastSeen")
                                .unwrap_or_else(|x| boom(x))
                                .finite()
                                .unwrap_or_else(|x| boom(x)),
                            last_heard: value
                                .field("lastHeard")
                                .unwrap_or_else(|x| boom(x))
                                .finite()
                                .unwrap_or_else(|x| boom(x)),
                            last_known_origin: (
                                o.field("x")
                                    .unwrap_or_else(|y| boom(y))
                                    .finite()
                                    .unwrap_or_else(|y| boom(y)),
                                o.field("y")
                                    .unwrap_or_else(|y| boom(y))
                                    .finite()
                                    .unwrap_or_else(|y| boom(y)),
                                o.field("z")
                                    .unwrap_or_else(|y| boom(y))
                                    .finite()
                                    .unwrap_or_else(|y| boom(y)),
                            ),
                        },
                    ))
                })
                .unwrap_or_else(|e| boom(e))
                .into_iter()
                .collect(),
            target_id: r
                .field("targetId")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)) as i32,
            goal_point: vec3_opt("goalPoint"),
            goal_entity_id: r
                .field("goalEntityId")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)) as i32,
            unreachable_until: r
                .field("unreachableUntil")
                .unwrap_or_else(|e| boom(e))
                .list(|e| {
                    Ok((
                        e.field("entity")
                            .unwrap_or_else(|x| boom(x))
                            .integer(0)
                            .unwrap_or_else(|x| boom(x)) as i32,
                        e.field("time")
                            .unwrap_or_else(|x| boom(x))
                            .finite()
                            .unwrap_or_else(|x| boom(x)),
                    ))
                })
                .unwrap_or_else(|e| boom(e))
                .into_iter()
                .collect(),
            stuck_trips: r
                .field("stuckTrips")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)) as i32,
            goal_is_live: r
                .field("goalIsLive")
                .unwrap_or_else(|e| boom(e))
                .boolean()
                .unwrap_or_else(|e| boom(e)),
            unstick_until: r
                .field("unstickUntil")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)),
            press_until: r
                .field("pressUntil")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)),
            unstick_side: r
                .field("unstickSide")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)) as i32,
            explicit_goal_done: r
                .field("explicitGoalDone")
                .unwrap_or_else(|e| boom(e))
                .boolean()
                .unwrap_or_else(|e| boom(e)),
            explicit_goal_failed: r
                .field("explicitGoalFailed")
                .unwrap_or_else(|e| boom(e))
                .boolean()
                .unwrap_or_else(|e| boom(e)),
            wedge_origin: vec3_opt("wedgeOrigin"),
            wedge_since: r
                .field("wedgeSince")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)),
            last_safe_origin: vec3_opt("lastSafeOrigin"),
            rest_point: vec3_opt("restPoint"),
            rest_until: r
                .field("restUntil")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)),
            guard_refusals: r
                .field("guardRefusals")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)) as i32,
            last_guard_refused: r
                .field("lastGuardRefused")
                .unwrap_or_else(|e| boom(e))
                .boolean()
                .unwrap_or_else(|e| boom(e)),
            gap_jumps: r
                .field("gapJumps")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)) as i32,
            hazard_frames: r
                .field("hazardFrames")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)) as i32,
            objective_home: r
                .field("objectiveHome")
                .unwrap_or_else(|e| boom(e))
                .list(|e| {
                    let o = e.field("origin").unwrap_or_else(|x| boom(x));
                    Ok((
                        e.field("entity")
                            .unwrap_or_else(|x| boom(x))
                            .integer(0)
                            .unwrap_or_else(|x| boom(x)) as i32,
                        (
                            o.field("x")
                                .unwrap_or_else(|y| boom(y))
                                .finite()
                                .unwrap_or_else(|y| boom(y)),
                            o.field("y")
                                .unwrap_or_else(|y| boom(y))
                                .finite()
                                .unwrap_or_else(|y| boom(y)),
                            o.field("z")
                                .unwrap_or_else(|y| boom(y))
                                .finite()
                                .unwrap_or_else(|y| boom(y)),
                        ),
                    ))
                })
                .unwrap_or_else(|e| boom(e))
                .into_iter()
                .collect(),
            own_objective_home: vec3_opt("ownObjectiveHome"),
            enemy_objective_home: vec3_opt("enemyObjectiveHome"),
            objective_role: r
                .field("objectiveRole")
                .unwrap_or_else(|e| boom(e))
                .string()
                .unwrap_or_else(|e| boom(e)),
            touch_goal: r
                .field("touchGoal")
                .unwrap_or_else(|e| boom(e))
                .boolean()
                .unwrap_or_else(|e| boom(e)),
            hold_position: r
                .field("holdPosition")
                .unwrap_or_else(|e| boom(e))
                .boolean()
                .unwrap_or_else(|e| boom(e)),
            gate_shoot_at: vec3_opt("gateShootAt"),
            gate_fired_at: r
                .field("gateFiredAt")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)),
            coop_regrouping: r
                .field("coopRegrouping")
                .unwrap_or_else(|e| boom(e))
                .boolean()
                .unwrap_or_else(|e| boom(e)),
            coop_regroup_at: r
                .field("coopRegroupAt")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)),
            coop_regroup_until: r
                .field("coopRegroupUntil")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)),
            said_this_level: r
                .field("saidThisLevel")
                .unwrap_or_else(|e| boom(e))
                .list(|e| e.string())
                .unwrap_or_else(|e| boom(e))
                .into_iter()
                .collect(),
            level_started: r
                .field("levelStarted")
                .unwrap_or_else(|e| boom(e))
                .boolean()
                .unwrap_or_else(|e| boom(e)),
            check_six_until: r
                .field("checkSixUntil")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)),
            check_six_yaw: match r.field("checkSixYaw").unwrap_or_else(|e| boom(e)).raw() {
                None => 0.0,
                Some(_) => r
                    .field("checkSixYaw")
                    .unwrap_or_else(|e| boom(e))
                    .finite()
                    .unwrap_or_else(|e| boom(e)),
            },
            check_six_next_at: r
                .field("checkSixNextAt")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)),
            roam_point: vec3_opt("roamPoint"),
            roam_until: r
                .field("roamUntil")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)),
            last_cmd: {
                let c = r.field("lastCmd").unwrap_or_else(|e| boom(e));
                let va = c.field("viewAngles").unwrap_or_else(|e| boom(e));
                BotUsercmd {
                    forwardmove: c
                        .field("forwardmove")
                        .unwrap_or_else(|e| boom(e))
                        .finite()
                        .unwrap_or_else(|e| boom(e)) as i32,
                    sidemove: c
                        .field("sidemove")
                        .unwrap_or_else(|e| boom(e))
                        .finite()
                        .unwrap_or_else(|e| boom(e)) as i32,
                    upmove: c
                        .field("upmove")
                        .unwrap_or_else(|e| boom(e))
                        .finite()
                        .unwrap_or_else(|e| boom(e)) as i32,
                    buttons: c
                        .field("buttons")
                        .unwrap_or_else(|e| boom(e))
                        .integer(0)
                        .unwrap_or_else(|e| boom(e)) as i32,
                    impulse: c
                        .field("impulse")
                        .unwrap_or_else(|e| boom(e))
                        .integer(0)
                        .unwrap_or_else(|e| boom(e)) as i32,
                    view_angles: (
                        va.field("x")
                            .unwrap_or_else(|e| boom(e))
                            .finite()
                            .unwrap_or_else(|e| boom(e)),
                        va.field("y")
                            .unwrap_or_else(|e| boom(e))
                            .finite()
                            .unwrap_or_else(|e| boom(e)),
                        va.field("z")
                            .unwrap_or_else(|e| boom(e))
                            .finite()
                            .unwrap_or_else(|e| boom(e)),
                    ),
                }
            },
            spawned_once: r
                .field("spawnedOnce")
                .unwrap_or_else(|e| boom(e))
                .boolean()
                .unwrap_or_else(|e| boom(e)),
            last_weapon_number: r
                .field("lastWeaponNumber")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)) as i32,
            dead_since: r
                .field("deadSince")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)),
            respawn_wait: r
                .field("respawnWait")
                .unwrap_or_else(|e| boom(e))
                .finite()
                .unwrap_or_else(|e| boom(e)),
            respawn_press: r
                .field("respawnPress")
                .unwrap_or_else(|e| boom(e))
                .boolean()
                .unwrap_or_else(|e| boom(e)),
        };
        let goal = r.field("explicitGoal").unwrap_or_else(|e| boom(e));
        self.explicit_goal = match goal.raw() {
            None | Some(serde_json::Value::Null) => None,
            Some(_) => {
                let owner = match goal.field("owner").unwrap_or_else(|e| boom(e)).raw() {
                    None => "external".to_string(),
                    Some(_) => goal
                        .field("owner")
                        .unwrap_or_else(|e| boom(e))
                        .choice(&["external", "objective"])
                        .unwrap_or_else(|e| boom(e)),
                };
                let kind = goal
                    .field("kind")
                    .unwrap_or_else(|e| boom(e))
                    .choice(&["point", "entity"])
                    .unwrap_or_else(|e| boom(e));
                if kind == "entity" {
                    let p = goal.field("point").unwrap_or_else(|e| boom(e));
                    Some(ExplicitGoal::Entity {
                        owner,
                        point: (
                            p.field("x")
                                .unwrap_or_else(|e| boom(e))
                                .finite()
                                .unwrap_or_else(|e| boom(e)),
                            p.field("y")
                                .unwrap_or_else(|e| boom(e))
                                .finite()
                                .unwrap_or_else(|e| boom(e)),
                            p.field("z")
                                .unwrap_or_else(|e| boom(e))
                                .finite()
                                .unwrap_or_else(|e| boom(e)),
                        ),
                        entity_id: goal
                            .field("entityId")
                            .unwrap_or_else(|e| boom(e))
                            .integer(0)
                            .unwrap_or_else(|e| boom(e)) as i32,
                    })
                } else {
                    let p = goal.field("point").unwrap_or_else(|e| boom(e));
                    Some(ExplicitGoal::Point {
                        owner,
                        point: (
                            p.field("x")
                                .unwrap_or_else(|e| boom(e))
                                .finite()
                                .unwrap_or_else(|e| boom(e)),
                            p.field("y")
                                .unwrap_or_else(|e| boom(e))
                                .finite()
                                .unwrap_or_else(|e| boom(e)),
                            p.field("z")
                                .unwrap_or_else(|e| boom(e))
                                .finite()
                                .unwrap_or_else(|e| boom(e)),
                        ),
                    })
                }
            }
        };
        self.config.game_mode = game_mode;
        self.config.game_mode_str = self.config.game_mode.game_type.clone();
    }
}

#[derive(Clone, Copy, Debug)]
pub struct GapAhead {
    pub hazard_at: f64,
    pub crossable: bool,
}

impl BotBrain {
    fn gate_to_shoot(
        &self,
        world: &dyn super::world::BotWorld,
        entities: &[super::world::BotEntity],
        self_state: &super::world::BotSelfState,
        bounds: Option<((f64, f64, f64), (f64, f64, f64))>,
    ) -> Option<(f64, f64, f64)> {
        let (mins, maxs) = bounds?;
        let knowledge = &self.config.knowledge;
        for ent in entities {
            if ent.kind != super::world::ENTITY_KIND_INTERACTABLE {
                continue;
            }
            let c = ent.center;
            if c.0 < mins.0 - 8.0
                || c.0 > maxs.0 + 8.0
                || c.1 < mins.1 - 8.0
                || c.1 > maxs.1 + 8.0
                || c.2 < mins.2 - 8.0
                || c.2 > maxs.2 + 8.0
            {
                continue;
            }
            if knowledge
                .interaction_for(
                    &ent.classname,
                    ent.spawnflags as f64,
                    ent.has_health,
                    ent.has_targetname,
                )
                .as_deref()
                != Some("shoot")
            {
                return None;
            }
            if distance(self_state.eye, c) > GATE_SHOOT_RANGE {
                return None;
            }
            let trace = world.trace_line(self_state.eye, c);
            if trace.fraction < 1.0 && trace.hit_id != ent.id {
                return None;
            }
            return Some(c);
        }
        None
    }

    /**
     * Which way to sidestep out of a wedge: a random side, unless the floor
     * that way ends within a step, in which case the other side, or none.
     */
    fn pick_unstick_side(
        &self,
        world: &dyn super::world::BotWorld,
        self_state: &super::world::BotSelfState,
    ) -> i32 {
        let first = if self.random_chance(50.0) { 1 } else { -1 };
        let right =
            crate::behavior::rerelease::math::angle_vectors(0.0, self_state.view_angles.1, 0.0)
                .right;
        let mut drop_sides = 0;
        for side in [first, -first] {
            let s = side as f64;
            let at = (
                self_state.origin.0 + right.0 * s * UNSTICK_STEP,
                self_state.origin.1 + right.1 * s * UNSTICK_STEP,
                self_state.origin.2 + 8.0,
            );
            let down = world.trace_box(
                at,
                UNSTICK_BOX_MINS,
                UNSTICK_BOX_MAXS,
                (at.0, at.1, at.2 - UNSTICK_MAX_DROP),
            );
            if down.startsolid {
                continue;
            }
            if down.fraction < 1.0 {
                return side;
            }
            drop_sides += 1;
        }
        if drop_sides == 2 {
            first
        } else {
            0
        }
    }

    /** The world-space horizontal direction the command's move presses, or null for no move. */
    fn move_direction(&self, cmd: &super::world::BotUsercmd) -> Option<(f64, f64)> {
        let yaw = self.state.aim.yaw * std::f64::consts::PI / 180.0;
        let fx = yaw.cos();
        let fy = yaw.sin();
        let rx = yaw.sin();
        let ry = -yaw.cos();
        let mx = fx * cmd.forwardmove as f64 + rx * cmd.sidemove as f64;
        let my = fy * cmd.forwardmove as f64 + ry * cmd.sidemove as f64;
        let ml = (mx * mx + my * my).sqrt();
        if ml < 1.0 {
            return None;
        }
        Some((mx / ml, my / ml))
    }

    /**
     * What the move the command presses would carry the bot over: where the
     * hazard starts, and whether a landing the bot can reach lies past it.
     */
    fn gap_ahead(
        &self,
        world: &dyn super::world::BotWorld,
        self_state: &super::world::BotSelfState,
        cmd: &super::world::BotUsercmd,
        steer_at: Option<(f64, f64, f64)>,
    ) -> Option<GapAhead> {
        let (mx, my) = self.move_direction(cmd)?;
        let speed = (self_state.velocity.0 * self_state.velocity.0
            + self_state.velocity.1 * self_state.velocity.1)
            .sqrt();
        let mut ahead = EDGE_LOOKAHEAD + speed * EDGE_STOP_SECONDS;
        if let Some(steer) = steer_at {
            let along = (steer.0 - self_state.origin.0) * mx + (steer.1 - self_state.origin.1) * my;
            if along > EDGE_PROBE_STEP && along < ahead {
                ahead = along;
            }
        }
        let mut hazard_at = -1.0;
        let mut d = EDGE_PROBE_STEP;
        while d <= ahead + 0.01 {
            if hazard_below(
                world,
                self_state.origin.0 + mx * d,
                self_state.origin.1 + my * d,
                self_state.origin.2,
            ) {
                hazard_at = d;
                break;
            }
            d += EDGE_PROBE_STEP;
        }
        if hazard_at < 0.0 {
            return None;
        }
        let floor_z = self_state.origin.2 - 24.0;
        let cap = if self.settings().movement.walk_only {
            self.config.walk_speed
        } else {
            self.config.run_speed
        };
        let run_speed = speed.max(cap);
        let mut landing_start = -1.0;
        let mut landing_z = 0.0;
        let mut d = hazard_at + EDGE_PROBE_STEP;
        while d <= hazard_at + GAP_LANDING_SEARCH {
            let x = self_state.origin.0 + mx * d;
            let y = self_state.origin.1 + my * d;
            let trace = world.trace_line(
                (x, y, self_state.origin.2),
                (x, y, self_state.origin.2 - EDGE_DROP_CHECK),
            );
            if trace.startsolid {
                return Some(GapAhead {
                    hazard_at,
                    crossable: false,
                });
            }
            let land_z = trace.endpos.2;
            let contents = if trace.fraction < 1.0 {
                world.point_contents((x, y, land_z + 2.0))
            } else {
                BOT_CONTENTS_LAVA
            };
            let floor_here = trace.fraction < 1.0
                && contents != BOT_CONTENTS_LAVA
                && contents != BOT_CONTENTS_SLIME;
            if !floor_here {
                landing_start = -1.0;
                d += EDGE_PROBE_STEP;
                continue;
            }
            if land_z > floor_z + self.config.movement.maximum_landing_rise {
                return Some(GapAhead {
                    hazard_at,
                    crossable: false,
                });
            }
            if landing_start < 0.0 || (land_z - landing_z).abs() > 8.0 {
                landing_start = d;
                landing_z = land_z;
                d += EDGE_PROBE_STEP;
                continue;
            }
            let drop = (floor_z - landing_z).max(0.0);
            let jump_velocity = self.config.movement.jump_velocity;
            let gravity = self.config.movement.gravity;
            let airtime = (jump_velocity
                + (jump_velocity * jump_velocity + 2.0 * gravity * drop).sqrt())
                / gravity;
            let reach = run_speed * airtime * GAP_REACH_MARGIN;
            return Some(GapAhead {
                hazard_at,
                crossable: landing_start + 16.0 <= reach,
            });
        }
        Some(GapAhead {
            hazard_at,
            crossable: false,
        })
    }

    /**
     * Whether a jump pressed now would land the bot over lava or slime: the
     * ground under the run it makes in the air is probed every EDGE_PROBE_STEP.
     */
    fn jump_lands_in_hazard(
        &self,
        world: &dyn super::world::BotWorld,
        self_state: &super::world::BotSelfState,
        cmd: &super::world::BotUsercmd,
    ) -> bool {
        let mut vx = self_state.velocity.0;
        let mut vy = self_state.velocity.1;
        let mut speed = (vx * vx + vy * vy).sqrt();
        if speed < 1.0 {
            let Some(dir) = self.move_direction(cmd) else {
                return false;
            };
            speed = self.config.run_speed;
            vx = dir.0 * speed;
            vy = dir.1 * speed;
        }
        let reach = speed * self.config.movement.jump_air_seconds;
        let ux = vx / speed;
        let uy = vy / speed;
        let mut d = EDGE_PROBE_STEP;
        while d <= reach + 0.01 {
            if hazard_below(
                world,
                self_state.origin.0 + ux * d,
                self_state.origin.1 + uy * d,
                self_state.origin.2,
            ) {
                return true;
            }
            d += EDGE_PROBE_STEP;
        }
        false
    }

    fn best_item(
        &mut self,
        world: &dyn super::world::BotWorld,
        entities: &[super::world::BotEntity],
        now: f64,
        in_combat: bool,
    ) -> Option<super::world::BotEntity> {
        let self_state = world.self_state();
        let knowledge = &self.config.knowledge;
        let behaviors = &self.settings().behaviors;
        let defer_power = behaviors.defer_power_items_to_humans && self.config.human_teammate_near;

        let mut best: Option<super::world::BotEntity> = None;
        let mut best_score = 0.0;

        for ent in entities {
            if ent.kind != super::world::ENTITY_KIND_ITEM {
                continue;
            }
            if let Some(blocked_until) = self.state.unreachable_until.get(&ent.id) {
                if *blocked_until > now {
                    continue;
                }
            }
            let Some(item) = knowledge.item(&ent.classname) else {
                continue;
            };
            if distance(self_state.origin, ent.origin) > item.entry.sight_dist {
                continue;
            }
            if in_combat {
                if item.is_weapon && !behaviors.combat_grab_weapons {
                    continue;
                }
                if item.is_health
                    && self_state.health as f64
                        >= (self.config.max_health as f64 * behaviors.combat_min_health_pct) / 100.0
                {
                    continue;
                }
                if item.is_armor
                    && self_state.armor as f64
                        >= ((self_state.max_armor.unwrap_or(200) as f64)
                            * behaviors.combat_min_armor_pct)
                            / 100.0
                {
                    continue;
                }
                if item.is_ammo {
                    if let Some(weapon) =
                        knowledge.weapon_by_number(self_state.current_weapon as f64)
                    {
                        let have = self_state
                            .ammo
                            .iter()
                            .find(|(n, _)| *n == weapon.entry.ammo_name)
                            .map(|(_, c)| *c as f64)
                            .unwrap_or(0.0);
                        if have >= (weapon.entry.max_ammo * behaviors.combat_min_ammo_pct) / 100.0 {
                            continue;
                        }
                    }
                }
            }
            if (item.is_powerup || item.is_mega) && defer_power {
                continue;
            }

            let home = self.state.objective_home.get(&ent.id);
            let ammo_map: std::collections::HashMap<String, f64> = self_state
                .ammo
                .iter()
                .map(|(n, c)| (n.clone(), *c as f64))
                .collect();
            let item_team = item.entry.team.unwrap_or(ent.team as f64);
            let value = crate::behavior::rerelease::data::knowledge::item_value(
                item,
                &crate::behavior::rerelease::data::knowledge::BotItemContext {
                    spawnflags: ent.spawnflags as f64,
                    health: self_state.health as f64,
                    max_health: self.config.max_health as f64,
                    armor: self_state.armor as f64,
                    items: self_state.items as i64,
                    ammo: ammo_map,
                    weapon_stay: self.config.game_mode.weapon_stay,
                    allow_power_items: behaviors.allow_grab_power_items,
                    team: self_state.team as f64,
                    item_team,
                    objective_at_home: home
                        .map(|h| distance(ent.origin, *h) <= OBJECTIVE_AWAY)
                        .unwrap_or(true),
                },
                &knowledge.weapons,
            );
            if value <= 0.0 {
                continue;
            }
            let dist = distance(self_state.origin, ent.origin).max(64.0);
            let score = (value * 1024.0) / dist;
            if score > best_score {
                best_score = score;
                best = Some(ent.clone());
            }
        }
        // Retire expired blocks (TS deletes them during the scan).
        let expired: Vec<i32> = self
            .state
            .unreachable_until
            .iter()
            .filter(|(_, t)| now >= **t)
            .map(|(id, _)| *id)
            .collect();
        for id in expired {
            self.state.unreachable_until.remove(&id);
        }
        best
    }

    fn roam_goal(
        &mut self,
        world: &dyn super::world::BotWorld,
        now: f64,
    ) -> Option<(f64, f64, f64)> {
        let mut nav = world.nav()?;
        let node_count = nav.node_count();
        if node_count == 0 {
            return self.blind_roam_goal(world, now);
        }
        let self_state = world.self_state();
        if let Some(roam) = self.state.roam_point {
            if distance(self_state.origin, roam) > 64.0 && self.state.path_state.path.is_some() {
                let roam = self.state.roam_point;
                return roam;
            }
        }
        let nodes = nav.nodes();
        for _ in 0..8 {
            let index = self.config.rng.borrow_mut().random_index(node_count as i64) as usize;
            let Some(node) = nodes.get(index) else {
                continue;
            };
            if distance(self_state.origin, node.origin) > ROAM_RADIUS {
                continue;
            }
            self.state.roam_point = Some(node.origin);
            self.state.path_state.planned_at = now - REPLAN_SECONDS;
            return self.state.roam_point;
        }
        self.state.roam_point
    }

    /**
     * Roaming on a map with no navigation at all. The point is re-picked
     * when it is reached, when it expires, and whenever the goal is given up.
     */
    fn blind_roam_goal(
        &mut self,
        world: &dyn super::world::BotWorld,
        now: f64,
    ) -> Option<(f64, f64, f64)> {
        let self_state = world.self_state();
        if let Some(roam) = self.state.roam_point {
            if now < self.state.roam_until && distance(self_state.origin, roam) > 64.0 {
                return self.state.roam_point;
            }
        }
        let angle =
            self.config.rng.borrow_mut().random_index(360) as f64 * std::f64::consts::PI / 180.0;
        let reach = BLIND_ROAM_RADIUS / 2.0
            + self
                .config
                .rng
                .borrow_mut()
                .random_index((BLIND_ROAM_RADIUS / 2.0) as i64) as f64;
        self.state.roam_point = Some((
            self_state.origin.0 + angle.cos() * reach,
            self_state.origin.1 + angle.sin() * reach,
            self_state.origin.2,
        ));
        self.state.roam_until = now + BLIND_ROAM_SECONDS;
        self.state.roam_point
    }

    /** How long the goal just given up on is left alone. */
    fn unreachable_rest(&self) -> f64 {
        if self.state.goal_is_live {
            UNREACHABLE_LIVE_SECONDS
        } else {
            UNREACHABLE_SECONDS
        }
    }

    fn abandon_goal(&mut self) {
        self.state.path_state.clear();
        self.state.roam_point = None;
        self.state.roam_until = 0.0;
        self.state.goal_point = None;
        self.state.goal_entity_id = -1;
        if self.explicit_goal.is_some() {
            self.state.explicit_goal_failed = true;
        }
    }

    fn reach_goal(&mut self) {
        self.state.path_state.clear();
        self.state.stuck_trips = 0;
        self.state.press_until = 0.0;
        self.state.roam_point = None;
        self.state.roam_until = 0.0;
        if self.explicit_goal.is_some() {
            self.state.explicit_goal_done = true;
        }
    }

    fn ensure_path(&mut self, world: &dyn super::world::BotWorld, goal: (f64, f64, f64), now: f64) {
        let self_state = world.self_state();
        let mut nav = match world.nav() {
            None => {
                self.state.path_state.clear();
                return;
            }
            Some(nav) => nav,
        };
        let followed = &self.state.path_state;
        let current_link = followed
            .path
            .as_ref()
            .and_then(|p| p.links.get(followed.index))
            .cloned()
            .flatten();
        let previous_link = if followed.index > 0 {
            followed
                .path
                .as_ref()
                .and_then(|p| p.links.get(followed.index - 1))
                .cloned()
                .flatten()
        } else {
            None
        };
        let train = match &current_link {
            Some(l) if l.link_type == 7 => Some(l.clone()),
            _ => match &previous_link {
                Some(l) if l.link_type == 7 => Some(l.clone()),
                _ => None,
            },
        };
        if let Some(train) = &train {
            match nav.transport(train, self_state.origin) {
                Some(crate::behavior::rerelease::nav::BotTransportStep::Ride)
                | Some(crate::behavior::rerelease::nav::BotTransportStep::Wait) => return,
                Some(crate::behavior::rerelease::nav::BotTransportStep::Move {
                    approach, ..
                }) if !approach => return,
                _ => {}
            }
        }
        // Bots start their replan clocks together, so spread the interval by id.
        let interval = REPLAN_SECONDS + ((self_state.id & 3) as f64) * 0.25;
        let paced_failure = self.state.path_state.path.is_none()
            && self.failed_plan_goal.is_some()
            && distance(self.failed_plan_goal.unwrap(), goal) < 96.0
            && now - self.state.path_state.planned_at <= interval;
        if paced_failure {
            return;
        }
        let stale = self.state.path_state.path.is_none()
            || !nav.path_valid(self.state.path_state.path.as_ref().unwrap())
            || now - self.state.path_state.planned_at > interval;
        if !stale {
            if let Some(planned) = self.planned_goal {
                if distance(planned, goal) < 96.0 {
                    return;
                }
            } else {
                let end = self
                    .state
                    .path_state
                    .path
                    .as_ref()
                    .and_then(|p| p.points.last().cloned());
                match end {
                    None => {}
                    Some(end) => {
                        if distance(end, goal) < 96.0 {
                            return;
                        }
                    }
                }
            }
        }

        let caps = traverse_caps(
            &self.hazard_cache,
            &self.hazard_nodes_key,
            !self.settings().movement.walk_only || self.settings().movement.allow_jumping_in_combat,
            world,
        );
        let mut options = crate::behavior::rerelease::nav::NavPlanOptions::new();
        options.caps = Some(&caps);
        let body_mins = self.config.movement.body_mins;
        let body_maxs = self.config.movement.body_maxs;
        let visible = move |from: (f64, f64, f64), to: (f64, f64, f64)| -> bool {
            let t = world.trace_box(from, body_mins, body_maxs, to);
            if t.fraction < 1.0 || t.startsolid {
                return false;
            }
            !super::brain::hazard_under_segment_free(world, from, to)
        };
        options.visible = Some(&visible);
        options.start_above = Some(self.config.movement.start_above);
        let path = nav.plan_path(self_state.origin, goal, &options);
        if path.is_none() {
            self.state.path_state.planned_at = now;
        }
        self.failed_plan_goal = if path.is_none() { Some(goal) } else { None };
        self.planned_goal = Some(goal);
        crate::behavior::rerelease::path_follow::set_path(
            &mut self.state.path_state,
            path,
            self_state.origin,
            now,
        );
    }

    fn select_goal(
        &mut self,
        world: &dyn super::world::BotWorld,
        entities: &[super::world::BotEntity],
        target: Option<&super::world::BotEntity>,
        now: f64,
    ) -> Option<(f64, f64, f64)> {
        self.state.goal_entity_id = -1;
        self.state.goal_is_live = false;
        self.state.touch_goal = false;
        self.state.hold_position = false;

        // The QuakeC's own goal wins over everything the brain would pick.
        if self.explicit_goal.is_some()
            && !self.state.explicit_goal_done
            && !self.state.explicit_goal_failed
        {
            match &self.explicit_goal {
                Some(ExplicitGoal::Entity { entity_id, .. }) => {
                    let entity_id = *entity_id;
                    let found = entities.iter().find(|e| e.id == entity_id).cloned();
                    match found {
                        None => {
                            self.state.explicit_goal_failed = true;
                        }
                        Some(ent) => {
                            self.state.goal_point = Some(ent.origin);
                            return self.state.goal_point;
                        }
                    }
                }
                Some(ExplicitGoal::Point { point, .. }) => {
                    self.state.goal_point = Some(*point);
                    return self.state.goal_point;
                }
                None => {}
            }
        }

        let self_state = world.self_state();

        // An objective is the whole point of the game it belongs to, so it wins
        // over the item run -- and over the fight, for a bot carrying one.
        let objective = self.objective_goal(
            entities,
            self_state.id,
            self_state.team,
            self_state.origin,
            self_state.carrying_objective.unwrap_or(false),
            target,
            now,
        );
        if objective.is_some() {
            self.state.goal_point = objective;
            return self.state.goal_point;
        }

        if let Some(target) = target {
            let aw = self.state.awareness.get(&target.id);
            self.state.goal_point = Some(match aw {
                Some(aw) => aw.last_known_origin,
                None => target.origin,
            });
            if self.settings().behaviors.allow_grab_items_in_combat {
                if let Some(item) = self.best_item(world, entities, now, true) {
                    if distance(self_state.origin, item.origin)
                        < self.settings().behaviors.combat_max_item_dist
                    {
                        self.state.goal_entity_id = item.id;
                        return Some(item.origin);
                    }
                }
            }
            return self.state.goal_point;
        }

        let unblock = self.interactable_goal(entities, self_state.origin, now);
        if unblock.is_some() {
            self.state.goal_point = unblock;
            return self.state.goal_point;
        }

        let regroup = self.coop_regroup_goal(entities, self_state.origin, now);
        if regroup.is_some() {
            self.state.goal_point = regroup;
            return self.state.goal_point;
        }

        let hunt = self.coop_hunt_goal(entities, self_state.origin, now);
        if hunt.is_some() {
            self.state.goal_point = hunt;
            return self.state.goal_point;
        }

        if self.settings().behaviors.allow_grab_items {
            if let Some(item) = self.best_item(world, entities, now, false) {
                self.state.goal_entity_id = item.id;
                self.state.goal_point = Some(item.origin);
                return self.state.goal_point;
            }
        }

        self.roam_goal(world, now)
    }
}

impl BotBrain {
    fn aim_point_for(
        &self,
        target: &super::world::BotEntity,
        from: (f64, f64, f64),
        weapon_number: i32,
    ) -> (f64, f64, f64) {
        let weapon = self.config.knowledge.weapon_by_number(weapon_number as f64);
        let point = weapon
            .map(|w| w.entry.aim_point.as_str())
            .unwrap_or("center");
        if point == "head" {
            return target.head;
        }
        if point == "feet" {
            return target.feet;
        }
        if point == "best" {
            if let Some(weapon) = weapon {
                if weapon.entry.flags.iter().any(|f| f == "explosive")
                    && (target.origin.2 - from.2).abs() < 32.0
                {
                    return target.feet;
                }
            }
            let names = self.config.knowledge.skill_names();
            let rank = names
                .iter()
                .position(|n| *n == self.settings().skill)
                .unwrap_or(names.len());
            if rank + 2 >= names.len() {
                return target.head;
            }
        }
        target.center
    }

    fn select_weapon(
        &self,
        self_state: &super::world::BotSelfState,
        target: &super::world::BotEntity,
    ) -> Option<i32> {
        let ammo: std::collections::HashMap<String, f64> = self_state
            .ammo
            .iter()
            .map(|(n, c)| (n.clone(), *c as f64))
            .collect();
        let pick = crate::behavior::rerelease::data::knowledge::choose_weapon(
            &self.config.knowledge.weapons,
            &crate::behavior::rerelease::data::knowledge::BotWeaponContext {
                items: self_state.items as i64,
                ammo,
                range: distance(self_state.origin, target.origin),
                height_delta: target.origin.2 - self_state.origin.2,
                in_water: self_state.water_level >= 2,
                has_protection: self_state.has_protection,
                target_in_water: target.water_level >= 2,
                allow_melee: self.settings().behaviors.allow_melee,
            },
        )?;
        Some(self.config.knowledge.weapons[pick].entry.number as i32)
    }

    fn weapon_cone(&self, weapon_number: i32) -> f64 {
        if self.settings().weapons.fov_scalar <= 0.0 {
            return self.settings().weapons.fov_angle;
        }
        let weapon = self.config.knowledge.weapon_by_number(weapon_number as f64);
        let ideal = weapon
            .and_then(|w| {
                if w.entry.ideal_fov > 0.0 {
                    Some(w.entry.ideal_fov)
                } else {
                    None
                }
            })
            .unwrap_or(self.settings().senses.fov_angle);
        ideal * self.settings().weapons.fov_scalar
    }

    fn trigger(&mut self, weapon_number: i32, aimed: bool, now: f64) -> bool {
        let weapon = self.config.knowledge.weapon_by_number(weapon_number as f64);
        let Some(weapon) = weapon else {
            self.state.trigger_weapon = 0;
            self.state.trigger_held_since = -1.0;
            self.state.trigger_ready_at = 0.0;
            return aimed;
        };
        if weapon.entry.trigger_type == "continuous" {
            self.state.trigger_weapon = 0;
            self.state.trigger_held_since = -1.0;
            self.state.trigger_ready_at = 0.0;
            return aimed;
        }
        if self.state.trigger_weapon != weapon_number {
            self.state.trigger_weapon = weapon_number;
            self.state.trigger_held_since = -1.0;
            self.state.trigger_ready_at = 0.0;
        }
        if self.state.trigger_held_since >= 0.0 {
            if aimed && now - self.state.trigger_held_since < weapon.entry.trigger_hold {
                return true;
            }
            self.state.trigger_held_since = -1.0;
            self.state.trigger_ready_at = now + weapon.entry.trigger_cooldown;
            return false;
        }
        if !aimed || now < self.state.trigger_ready_at {
            return false;
        }
        self.state.trigger_held_since = now;
        true
    }

    fn should_check_six(&mut self, now: f64) -> bool {
        if !self.settings().behaviors.allow_check_six {
            return false;
        }
        if now < self.state.check_six_until {
            return true;
        }
        if now < self.state.check_six_next_at {
            return false;
        }
        self.state.check_six_next_at = now + self.config.rng.borrow_mut().random_range(3.0, 8.0);
        if !self.config.rng.borrow_mut().random_chance(35.0) {
            return false;
        }
        self.state.check_six_until = now + 0.5;
        self.state.check_six_yaw = self.state.aim.yaw + 180.0;
        true
    }

    fn wants_use(&self, entities: &[super::world::BotEntity], origin: (f64, f64, f64)) -> bool {
        let knowledge = &self.config.knowledge;
        for ent in entities {
            if ent.kind != super::world::ENTITY_KIND_INTERACTABLE {
                continue;
            }
            if distance(origin, ent.center) > 96.0 {
                continue;
            }
            match knowledge
                .interaction_for(
                    &ent.classname,
                    ent.spawnflags as f64,
                    ent.has_health,
                    ent.has_targetname,
                )
                .as_deref()
            {
                Some("use") | Some("push") => return true,
                _ => {}
            }
        }
        false
    }

    pub fn think(&mut self, world: &dyn super::world::BotWorld) -> super::world::BotUsercmd {
        let self_state = world.self_state();
        let now = world.time();
        let dt = world.frame_time();
        let mut cmd = super::world::BotUsercmd::empty();

        if !self.state.spawned_once {
            self.state.spawned_once = true;
            self.emit_chat("connected");
        }
        if !self.state.level_started {
            self.state.level_started = true;
            self.emit_chat("match_start");
        }

        self.state.aim.pitch = self_state.view_angles.0;
        self.state.aim.yaw = self_state.view_angles.1;

        if self_state.dead {
            self.state.trigger_weapon = 0;
            self.state.trigger_held_since = -1.0;
            self.state.trigger_ready_at = 0.0;
            cmd.view_angles = (self.state.aim.pitch, self.state.aim.yaw, 0.0);
            if self.state.dead_since < 0.0 {
                self.state.dead_since = now;
                self.state.respawn_wait = self.config.rng.borrow_mut().random_range(
                    self.settings().behaviors.min_respawn_time,
                    self.settings().behaviors.max_respawn_time,
                );
                self.state.respawn_press = false;
            }
            if now - self.state.dead_since >= self.state.respawn_wait {
                self.state.respawn_press = !self.state.respawn_press;
                if self.state.respawn_press {
                    cmd.buttons |= super::world::BOT_BUTTON_ATTACK;
                }
            }
            self.state.path_state.clear();
            self.state.target_id = -1;
            self.state.awareness.clear();
            self.state.last_cmd = cmd.clone();
            return cmd;
        }
        self.state.dead_since = -1.0;

        let entities = world.entities();
        let sounds = world.hearing();

        //---- senses and target selection
        self.update_senses(world, &entities, &sounds, dt, now);
        self.update_objectives(&entities, self_state.team, self_state.origin);
        let target = self.select_target(&entities, self_state.team, self_state.origin);
        self.state.target_id = target.as_ref().map(|t| t.id).unwrap_or(-1);

        let wedged = self.update_wedge(self_state.origin, now, target.is_some());

        //---- goal
        let goal = self.select_goal(world, &entities, target.as_ref(), now);

        //---- movement
        let mut move_target: Option<(f64, f64, f64)> = None;
        let mut riding_lift = false;
        let mut hazard_face: Option<(f64, f64, f64)> = None;
        let mut in_hazard_now = false;
        if let Some(goal) = goal {
            if self.state.hold_position {
                self.state.path_state.clear();
                self.state.wedge_origin = Some(self_state.origin);
                self.state.wedge_since = now;
            } else {
                self.ensure_path(world, goal, now);

                if self.state.path_state.path.is_none()
                    && world.nav().is_some()
                    && self.state.goal_entity_id >= 0
                {
                    self.state
                        .unreachable_until
                        .insert(self.state.goal_entity_id, now + self.unreachable_rest());
                    self.abandon_goal();
                    self.state.press_until = now + INTERACT_SECONDS;
                }

                let transport = |link: &super::nav::NavGraphLink, origin: (f64, f64, f64)| {
                    let mut nav = world.nav()?;
                    nav.transport(link, origin)
                };
                let walk_speed = self.config.walk_speed;
                let run_speed = self.config.run_speed;
                let follow = {
                    let input = crate::behavior::rerelease::path_follow::BotFollowInput {
                        transport: Some(
                            &transport
                                as &dyn Fn(
                                    &super::nav::NavGraphLink,
                                    (f64, f64, f64),
                                )
                                    -> Option<super::nav::BotTransportStep>,
                        ),
                        origin: self_state.origin,
                        yaw: self.state.aim.yaw,
                        on_ground: self_state.on_ground,
                        water_level: self_state.water_level,
                        air_seconds: self_state.air_seconds,
                        air_above: self_state.water_level >= 3
                            && self.air_above(world, self_state.eye),
                        velocity: Some(self_state.velocity),
                        now,
                        stuck_time: STUCK_SECONDS,
                        run_speed: Some(run_speed),
                        walk_speed: Some(walk_speed),
                    };
                    let movement = self.settings().movement.clone();
                    crate::behavior::rerelease::path_follow::follow_path(
                        &mut self.state.path_state,
                        &input,
                        &movement,
                    )
                };

                if follow.status == crate::behavior::rerelease::path_follow::BOT_PATH_STUCK {
                    self.state.stuck_trips += 1;
                    self.state.unstick_until = now + UNSTICK_SECONDS;
                    self.state.unstick_side = self.pick_unstick_side(world, &self_state);
                    if self.state.stuck_trips >= STUCK_GIVE_UP {
                        if self.state.goal_entity_id >= 0 {
                            self.state
                                .unreachable_until
                                .insert(self.state.goal_entity_id, now + self.unreachable_rest());
                        }
                        self.abandon_goal();
                        self.state.press_until = now + INTERACT_SECONDS;
                        self.state.stuck_trips = 0;
                    } else {
                        self.state.path_state.clear();
                    }
                } else if follow.status == crate::behavior::rerelease::path_follow::BOT_PATH_ARRIVED
                {
                    if self.state.touch_goal && distance(self_state.origin, goal) >= TOUCH_RADIUS {
                        let direct = crate::behavior::rerelease::path_follow::steer_direct(
                            self_state.origin,
                            self.state.aim.yaw,
                            goal,
                            self.settings().movement.walk_only,
                            run_speed,
                            walk_speed,
                        );
                        cmd.forwardmove = direct.0 as i32;
                        cmd.sidemove = direct.1 as i32;
                        move_target = Some(goal);
                    } else {
                        self.rest_static_goal(goal, now);
                        self.reach_goal();
                    }
                } else if follow.status == crate::behavior::rerelease::path_follow::BOT_PATH_MOVING
                {
                    self.state.stuck_trips = 0;
                    cmd.forwardmove = follow.forwardmove as i32;
                    cmd.sidemove = follow.sidemove as i32;
                    cmd.upmove = follow.upmove as i32;
                    if follow.jump {
                        cmd.buttons |= super::world::BOT_BUTTON_JUMP;
                    }
                    riding_lift = follow.riding == Some(true);
                    move_target = follow.target;
                    let bounds = follow.link.as_ref().and_then(|l| l.entity_bounds.clone());
                    self.state.gate_shoot_at =
                        self.gate_to_shoot(world, &entities, &self_state, bounds);
                } else if follow.status == crate::behavior::rerelease::path_follow::BOT_PATH_NO_PATH
                {
                    let reach = if self.state.touch_goal {
                        TOUCH_RADIUS
                    } else {
                        48.0
                    };
                    if distance(self_state.origin, goal) < reach {
                        self.rest_static_goal(goal, now);
                        self.reach_goal();
                    } else {
                        let direct = crate::behavior::rerelease::path_follow::steer_direct(
                            self_state.origin,
                            self.state.aim.yaw,
                            goal,
                            self.settings().movement.walk_only,
                            run_speed,
                            walk_speed,
                        );
                        cmd.forwardmove = direct.0 as i32;
                        cmd.sidemove = direct.1 as i32;
                        move_target = Some(goal);
                    }
                }
            }
        }

        // Lava escape.
        if self.in_hazard(world, self_state.origin) {
            self.state.hazard_frames += 1;
            in_hazard_now = true;
            self.state.path_state.clear();
            let exit = self
                .state
                .last_safe_origin
                .or_else(|| self.hazard_exit(world, self_state.origin));
            if let Some(exit) = exit {
                self.state.aim.yaw =
                    (exit.1 - self_state.origin.1).atan2(exit.0 - self_state.origin.0) * 180.0
                        / std::f64::consts::PI;
                self.state.aim.pitch = 0.0;
                hazard_face = Some(exit);
                let direct = crate::behavior::rerelease::path_follow::steer_direct(
                    self_state.origin,
                    self.state.aim.yaw,
                    exit,
                    false,
                    self.config.run_speed,
                    self.config.walk_speed,
                );
                cmd.forwardmove = direct.0 as i32;
                cmd.sidemove = direct.1 as i32;
                move_target = Some(exit);
            }
            cmd.upmove = if self_state.water_level >= 3 {
                self.config.run_speed as i32
            } else {
                0
            };
            cmd.buttons &= !super::world::BOT_BUTTON_JUMP;
            self.state.wedge_origin = Some(self_state.origin);
            self.state.wedge_since = now;
        } else if self_state.on_ground && self_state.water_level == 0 {
            self.state.last_safe_origin = Some(self_state.origin);
        }

        if target.is_some() {
            let jumped = {
                let mut rng = self.config.rng.borrow_mut();
                let movement = self.settings().movement.clone();
                crate::behavior::rerelease::path_follow::roll_combat_jump(
                    &mut self.state.path_state,
                    &movement,
                    &mut rng,
                    now,
                    self_state.on_ground,
                )
            };
            if jumped {
                cmd.buttons |= super::world::BOT_BUTTON_JUMP;
            }
        }

        if wedged {
            if self.state.unstick_until <= now {
                self.state.unstick_until = now + UNSTICK_SECONDS;
                self.state.unstick_side = self.pick_unstick_side(world, &self_state);
                self.state.path_state.clear();
            }
            if now - self.state.wedge_since >= WEDGED_GIVE_UP_SECONDS {
                if self.state.goal_entity_id >= 0 {
                    self.state
                        .unreachable_until
                        .insert(self.state.goal_entity_id, now + self.unreachable_rest());
                }
                self.abandon_goal();
                self.state.press_until = now + INTERACT_SECONDS;
                self.state.wedge_origin = Some(self_state.origin);
                self.state.wedge_since = now;
            }
        }

        if now < self.state.unstick_until {
            let speed = self.config.run_speed;
            cmd.sidemove = (self.state.unstick_side as f64 * speed) as i32;
            cmd.forwardmove = ((cmd.forwardmove as f64) * 0.5) as i32;
            if self_state.on_ground {
                cmd.buttons |= super::world::BOT_BUTTON_JUMP;
            }
        }

        // The edge guard (P17).
        self.state.last_guard_refused = false;
        if !in_hazard_now && self_state.on_ground {
            let link = self
                .state
                .path_state
                .path
                .as_ref()
                .and_then(|p| p.links.get(self.state.path_state.index))
                .cloned()
                .flatten();
            let planned_jump = match &link {
                Some(l) => {
                    l.link_type == super::nav::NavLinkType::LongJump as i32
                        || l.link_type == super::nav::NavLinkType::ManualLongJump as i32
                }
                None => false,
            };
            let mut gap_jump_pressed = false;
            if !planned_jump && (cmd.forwardmove != 0 || cmd.sidemove != 0) {
                let mut gap = self.gap_ahead(world, &self_state, &cmd, move_target);
                if let Some(g) = &gap {
                    if g.crossable && now < self.state.unstick_until {
                        gap = Some(GapAhead {
                            hazard_at: g.hazard_at,
                            crossable: false,
                        });
                    }
                }
                if let Some(g) = gap.clone() {
                    if !g.crossable && now < self.state.unstick_until {
                        cmd.sidemove = -cmd.sidemove;
                        self.state.unstick_side = -self.state.unstick_side;
                        gap = self.gap_ahead(world, &self_state, &cmd, move_target);
                        if let Some(g2) = gap.clone() {
                            if !g2.crossable {
                                cmd.sidemove = 0;
                                cmd.forwardmove = -(self.config.run_speed as i32);
                                cmd.buttons &= !super::world::BOT_BUTTON_JUMP;
                                gap = self.gap_ahead(world, &self_state, &cmd, move_target);
                            }
                        }
                    }
                }
                if let Some(g) = &gap {
                    if g.crossable {
                        if g.hazard_at <= GAP_JUMP_TRIGGER {
                            cmd.buttons |= super::world::BOT_BUTTON_JUMP;
                            self.state.gap_jumps += 1;
                            gap_jump_pressed = true;
                        }
                    } else {
                        self.state.guard_refusals += 1;
                        self.state.last_guard_refused = true;
                        cmd.forwardmove = 0;
                        cmd.sidemove = 0;
                        cmd.buttons &= !super::world::BOT_BUTTON_JUMP;
                        if self.state.path_state.path.is_none()
                            && self.state.roam_point.is_some()
                            && self.state.goal_entity_id < 0
                            && !self.state.touch_goal
                            && !self.state.hold_position
                        {
                            self.abandon_goal();
                        }
                    }
                }
            }
            if (cmd.buttons & super::world::BOT_BUTTON_JUMP) != 0
                && !planned_jump
                && !gap_jump_pressed
                && self.jump_lands_in_hazard(world, &self_state, &cmd)
            {
                self.state.guard_refusals += 1;
                cmd.buttons &= !super::world::BOT_BUTTON_JUMP;
            }
        }

        if self.state.hold_position {
            cmd.forwardmove = 0;
            cmd.sidemove = 0;
            cmd.upmove = 0;
        }

        if self_state.on_lift == Some(true)
            && !riding_lift
            && cmd.forwardmove == 0
            && cmd.sidemove == 0
        {
            cmd.forwardmove = self.config.walk_speed as i32;
        }

        //---- aim
        let mut aim_at: Option<(f64, f64, f64)> = None;
        if hazard_face.is_some() {
            // held by the escape above
        } else if let Some(target) = &target {
            let aw = self.state.awareness.get(&target.id);
            let point = self.aim_point_for(target, self_state.origin, self_state.current_weapon);
            let aiming_settings = super::aim::BotAimingSettings::from(&self.settings().aiming);
            let mut lead = super::aim::aim_lead_point(point, target.velocity, &aiming_settings);
            let weapon = self
                .config
                .knowledge
                .weapon_by_number(self_state.current_weapon as f64);
            if aiming_settings.lead_targets {
                if let Some(weapon) = &weapon {
                    if weapon.entry.speed > 0.0 {
                        let flight = distance(self_state.eye, point) / weapon.entry.speed;
                        lead = (
                            lead.0 + flight * target.velocity.0,
                            lead.1 + flight * target.velocity.1,
                            lead.2 + flight * target.velocity.2,
                        );
                    }
                }
            }
            aim_at = Some((
                lead.0 - self_state.eye.0,
                lead.1 - self_state.eye.1,
                lead.2 - self_state.eye.2,
            ));
            if let Some(aw) = &aw {
                if aw.last_seen < now {
                    aim_at = Some((
                        aw.last_known_origin.0 - self_state.eye.0,
                        aw.last_known_origin.1 - self_state.eye.1,
                        aw.last_known_origin.2 - self_state.eye.2,
                    ));
                }
            }
        } else if let Some(gate) = self.state.gate_shoot_at {
            aim_at = Some((
                gate.0 - self_state.eye.0,
                gate.1 - self_state.eye.1,
                gate.2 - self_state.eye.2,
            ));
        } else if self.should_check_six(now) {
            let yaw = self.state.check_six_yaw * std::f64::consts::PI / 180.0;
            aim_at = Some((yaw.cos(), yaw.sin(), 0.0));
        } else if let Some(move_target) = move_target {
            aim_at = Some((
                move_target.0 - self_state.origin.0,
                move_target.1 - self_state.origin.1,
                0.0,
            ));
        }

        let yaw_before = self.state.aim.yaw;
        if let Some(dir) = aim_at {
            let aiming_settings = super::aim::BotAimingSettings::from(&self.settings().aiming);
            super::aim::aim_step(&mut self.state.aim, dir, &aiming_settings, dt, now);
        }
        cmd.view_angles = (
            self.state.aim.pitch,
            crate::behavior::rerelease::math::angle_mod(self.state.aim.yaw),
            0.0,
        );
        if self.state.aim.yaw != yaw_before && (cmd.forwardmove != 0 || cmd.sidemove != 0) {
            let before = crate::behavior::rerelease::math::angle_vectors(0.0, yaw_before, 0.0);
            let after =
                crate::behavior::rerelease::math::angle_vectors(0.0, self.state.aim.yaw, 0.0);
            let wx =
                before.forward.0 * cmd.forwardmove as f64 + before.right.0 * cmd.sidemove as f64;
            let wy =
                before.forward.1 * cmd.forwardmove as f64 + before.right.1 * cmd.sidemove as f64;
            cmd.forwardmove = (wx * after.forward.0 + wy * after.forward.1) as i32;
            cmd.sidemove = (wx * after.right.0 + wy * after.right.1) as i32;
        }

        if self.state.gate_shoot_at.is_some()
            && target.is_none()
            && now - self.state.gate_fired_at >= GATE_SHOT_SECONDS
        {
            let gate = self.state.gate_shoot_at.unwrap();
            let dir = (
                gate.0 - self_state.eye.0,
                gate.1 - self_state.eye.1,
                gate.2 - self_state.eye.2,
            );
            if crate::behavior::rerelease::math::angle_between(
                self.state.aim.pitch,
                self.state.aim.yaw,
                dir,
            ) <= GATE_AIM_DEGREES
            {
                cmd.buttons |= super::world::BOT_BUTTON_ATTACK;
                self.state.gate_fired_at = now;
            }
        }

        //---- weapon and trigger
        if let Some(target) = &target {
            let pick = self.select_weapon(&self_state, target);
            if let Some(pick) = pick {
                if pick != self_state.current_weapon && pick != self.state.last_weapon_number {
                    let impulse = self
                        .config
                        .weapon_impulse
                        .as_ref()
                        .map(|f| f(pick))
                        .unwrap_or(0);
                    if impulse > 0 {
                        cmd.impulse = impulse;
                        self.state.last_weapon_number = pick;
                    } else if let Some(on_select) = &self.config.on_weapon_select {
                        on_select(pick);
                        self.state.last_weapon_number = pick;
                    }
                } else if pick == self_state.current_weapon {
                    self.state.last_weapon_number = 0;
                }
            }
            let aw = self.state.awareness.get(&target.id);
            let aimed = aw.map(|aw| super::senses::can_fire(aw)).unwrap_or(false)
                && aim_at
                    .map(|dir| {
                        super::aim::aim_error(&self.state.aim, dir)
                            < self.weapon_cone(self_state.current_weapon) / 2.0
                    })
                    .unwrap_or(false);
            if self.trigger(self_state.current_weapon, aimed, now) {
                cmd.buttons |= super::world::BOT_BUTTON_ATTACK;
            }
        } else {
            self.state.trigger_held_since = -1.0;
        }

        if self.wants_use(&entities, self_state.origin) {
            cmd.buttons |= super::world::BOT_BUTTON_USE;
        }

        self.state.last_cmd = cmd.clone();
        cmd
    }
}

#[cfg(test)]
mod brain_tests {
    use super::*;

    pub fn knowledge() -> crate::behavior::rerelease::data::knowledge::BotKnowledge {
        use crate::behavior::rerelease::data::knowledge::{BotDataFiles, BotKnowledge};
        let files = BotDataFiles {
            weapons: String::new(),
            settings: "skill skill {\n}\n".to_string(),
            characters: String::new(),
            items: String::new(),
            monsters: String::new(),
            interactables: String::new(),
            game_rules: String::new(),
            teams: String::new(),
            chats: String::new(),
            dangers: String::new(),
        };
        BotKnowledge::new(&files, "q1", &|_| None)
    }

    pub fn new_brain() -> BotBrain {
        BotBrain::new(BotBrainConfig {
            skill: "skill".to_string(),
            game_mode: BotGameMode {
                game_type: "deathmatch".to_string(),
                weapon_stay: false,
                has_teams: None,
                team_damage: None,
            },
            game_mode_str: "deathmatch".to_string(),
            rng: std::cell::RefCell::new(crate::behavior::rerelease::rng::Xorshift32::new(1)),
            max_health: 100,
            run_speed: 320.0,
            walk_speed: 160.0,
            movement: BotMovement {
                gravity: 800.0,
                jump_velocity: 270.0,
                jump_air_seconds: 0.7,
                maximum_landing_rise: 40.0,
                start_above: 0.0,
                body_mins: (-16.0, -16.0, -24.0),
                body_maxs: (16.0, 16.0, 32.0),
            },
            on_chat: None,
            weapon_impulse: None,
            on_weapon_select: None,
            human_teammate_near: false,
            knowledge: knowledge(),
        })
    }

    #[test]
    fn order_api_and_reset() {
        let mut brain = new_brain();
        assert_eq!(brain.goal_status(), GOAL_STATUS_ERROR);
        brain.request_move_to_point((10.0, 0.0, 0.0));
        assert_eq!(brain.goal_status(), GOAL_STATUS_IN_PROGRESS);
        // same point within 8 units: no-op
        brain.request_move_to_point((12.0, 0.0, 0.0));
        assert!(matches!(
            brain.explicit_goal,
            Some(ExplicitGoal::Point { ref owner, .. }) if owner == "external"
        ));
        brain.clear_explicit_goal();
        assert_eq!(brain.goal_status(), GOAL_STATUS_ERROR);
        brain.request_follow_entity(7, (1.0, 2.0, 3.0));
        assert!(matches!(
            brain.explicit_goal,
            Some(ExplicitGoal::Entity { entity_id: 7, .. })
        ));
        brain.request_follow_entity(7, (4.0, 5.0, 6.0));
        assert_eq!(brain.state.goal_point, Some((4.0, 5.0, 6.0)));
        brain.set_game_mode(BotGameMode {
            game_type: "tdm".to_string(),
            weapon_stay: false,
            has_teams: None,
            team_damage: None,
        });
        assert_eq!(brain.config.game_mode.game_type, "tdm");
        assert_eq!(brain.current_target(), -1);
        brain.reset_for_level();
        assert_eq!(brain.goal_status(), GOAL_STATUS_ERROR);
        assert_eq!(brain.state.target_id, -1);
        assert_eq!(brain.state.guard_refusals, brain.guard_refusals());
    }

    #[test]
    fn objective_goal_owner() {
        let mut brain = new_brain();
        brain.set_objective_goal(Some((1.0, 1.0, 1.0)));
        assert!(matches!(
            brain.explicit_goal,
            Some(ExplicitGoal::Point { ref owner, .. }) if owner == "objective"
        ));
        // external goal wins over objective updates
        brain.request_move_to_point((5.0, 5.0, 5.0));
        brain.set_objective_goal(Some((9.0, 9.0, 9.0)));
        assert!(matches!(
            brain.explicit_goal,
            Some(ExplicitGoal::Point { ref owner, .. }) if owner == "external"
        ));
        // but the reverse is allowed
        let _brain2 = new_brain();
    }
}

pub const BOT_GAME_DEATHMATCH: &str = "deathmatch";
pub const BOT_GAME_TEAM_DEATHMATCH: &str = "tdm";
pub const BOT_GAME_COOP: &str = "coop";
pub const BOT_GAME_HORDE: &str = "horde";
pub const BOT_GAME_CTF: &str = "ctf";

/// Bot game mode (`BotGameModeT`).
#[derive(Clone, Debug)]
pub struct BotGameMode {
    pub game_type: String,
    pub weapon_stay: bool,
    pub has_teams: Option<bool>,
    pub team_damage: Option<bool>,
}

use super::senses::{
    evaluate_sight_geometry, is_aware, sense_step, should_forget, BotContact, BotSensesSettings,
    BotWeaponSenseSettings,
};

impl BotBrain {
    fn settings(&self) -> &crate::behavior::rerelease::data::botdata::BotSkillSettings {
        // `BotSkillSettings` lives in botdata.rs; the memory
        // constructor resolves it from `config.knowledge.skill`.
        // Kept here so the field access shape matches TS.
        let settings = self.config.knowledge.skill(&self.config.skill);
        let settings = settings.or_else(|| self.config.knowledge.skill(&self.settings_skill));
        settings.expect("bot_brain: no skill settings available")
    }

    fn team_game(&self) -> bool {
        let game_type = &self.config.game_mode_str;
        self.config.game_mode.has_teams.unwrap_or_else(|| {
            game_type == crate::behavior::rerelease::data::knowledge::GAME_TYPES[1]
                || game_type == crate::behavior::rerelease::data::knowledge::GAME_TYPES[4]
                || self.coop_game()
        })
    }

    fn coop_game(&self) -> bool {
        let game_type = &self.config.game_mode_str;
        game_type == crate::behavior::rerelease::data::knowledge::GAME_TYPES[2]
            || game_type == crate::behavior::rerelease::data::knowledge::GAME_TYPES[3]
    }

    pub fn friendly(&self, ent: &super::world::BotEntity, team: i32) -> bool {
        if ent.kind == super::world::ENTITY_KIND_MONSTER {
            // Monsters are hostile unless the knowledge file does not know them at all.
            return self.config.knowledge.monster(&ent.classname).is_none();
        }
        if ent.kind != super::world::ENTITY_KIND_PLAYER {
            return true;
        }
        if !self.team_game() {
            return false;
        }
        if team <= 0 || ent.team <= 0 {
            return false;
        }
        ent.team == team
    }

    /// Senses + target selection (1/2nd of think).
    pub fn update_senses(
        &mut self,
        world: &dyn super::world::BotWorld,
        entities: &[super::world::BotEntity],
        sounds: &[super::world::BotSound],
        dt: f64,
        now: f64,
    ) {
        let self_state = world.self_state();
        let settings = self.settings().clone();
        let senses = BotSensesSettings {
            sight_time: settings.senses.sight_time,
            sight_decay_time: settings.senses.sight_decay_time,
            invis_enemy_sight_scalar: settings.senses.invis_enemy_sight_scalar,
            max_invis_enemy_sight_dist: settings.senses.max_invis_enemy_sight_dist,
            fov_angle: settings.senses.fov_angle,
            forget_non_vis_enemy_time: settings.senses.forget_non_vis_enemy_time,
            sound_range: settings.senses.sound_range,
            sound_time: settings.senses.sound_time,
            sound_decay_time: settings.senses.sound_decay_time,
            sound_persist_time: settings.senses.sound_persist_time,
        };
        let weapons = BotWeaponSenseSettings {
            fov_scalar: settings.weapons.fov_scalar,
            decay_time: settings.weapons.decay_time,
            fov_angle: settings.weapons.fov_angle,
            sight_time: settings.weapons.sight_time,
        };
        for ent in entities {
            if ent.id == self_state.id {
                continue;
            }
            if ent.kind != super::world::ENTITY_KIND_PLAYER
                && ent.kind != super::world::ENTITY_KIND_MONSTER
            {
                continue;
            }
            if ent.dead {
                self.state.awareness.remove(&ent.id);
                continue;
            }
            let geom = evaluate_sight_geometry(
                self_state.eye,
                self.state.aim.pitch,
                self.state.aim.yaw,
                ent.center,
                ent.invisible,
                &senses,
                &weapons,
            );
            let mut clear = false;
            if geom.within_invis_range && (geom.in_sight_fov || geom.in_weapon_fov) {
                let sight = world.trace_line(self_state.eye, ent.center);
                clear = sight.fraction >= 1.0 || sight.hit_id == ent.id;
            }
            let mut audible = false;
            for sound in sounds {
                if sound.source_id != ent.id {
                    continue;
                }
                if super::senses::sound_audible(
                    sound.origin,
                    sound.time,
                    sound.loudness,
                    self_state.origin,
                    &senses,
                    now,
                ) {
                    audible = true;
                    break;
                }
            }
            let contact = BotContact {
                line_of_sight: clear,
                in_sight_fov: geom.in_sight_fov,
                in_weapon_fov: geom.in_weapon_fov,
                audible,
                invisible: ent.invisible,
                distance: geom.distance,
                origin: ent.center,
            };
            let aw = self
                .state
                .awareness
                .entry(ent.id)
                .or_insert_with(|| BotAwareness::new(ent.id, now, ent.center));
            sense_step(aw, &contact, &senses, &weapons, dt, now);
        }
        let forget: Vec<i32> = self
            .state
            .awareness
            .keys()
            .copied()
            .filter(|id| {
                self.state
                    .awareness
                    .get(id)
                    .is_some_and(|aw| should_forget(aw, &senses, now))
            })
            .collect();
        for id in forget {
            self.state.awareness.remove(&id);
        }
    }

    /// Target selection (scores follow the shipped weights).
    pub fn select_target(
        &mut self,
        entities: &[super::world::BotEntity],
        team: i32,
        self_origin: (f64, f64, f64),
    ) -> Option<super::world::BotEntity> {
        if !self.settings().behaviors.allow_combat {
            for ent in entities {
                if let Some(aw) = self.state.awareness.get(&ent.id) {
                    if is_aware(aw) && !self.friendly(ent, team) {
                        return Some(ent.clone());
                    }
                }
            }
            return None;
        }
        let mut best: Option<&super::world::BotEntity> = None;
        let mut best_score = f64::NEG_INFINITY;
        for ent in entities {
            let Some(aw) = self.state.awareness.get(&ent.id) else {
                continue;
            };
            if !is_aware(aw) || self.friendly(ent, team) {
                continue;
            }
            let mut score = 4096.0 - distance(self_origin, aw.last_known_origin);
            if ent.kind == super::world::ENTITY_KIND_PLAYER {
                score += 512.0;
            }
            if ent.carrying_objective == Some(true) {
                score += 1536.0;
            }
            score += aw.weapon * 256.0;
            if ent.id == self.state.target_id {
                score += 128.0;
            }
            if score > best_score {
                best_score = score;
                best = Some(ent);
            }
        }
        best.cloned()
    }
}

#[cfg(test)]
mod sense_tests {
    use super::*;
    use crate::behavior::rerelease::world::BotUsercmd;

    struct StubWorld {
        self_state: super::super::world::BotSelfState,
    }

    impl super::super::world::BotWorld for StubWorld {
        fn time(&self) -> f64 {
            1.0
        }
        fn frame_time(&self) -> f64 {
            0.016
        }
        fn self_state(&self) -> super::super::world::BotSelfState {
            self.self_state.clone()
        }
        fn trace_line(
            &self,
            _start: (f64, f64, f64),
            end: (f64, f64, f64),
        ) -> super::super::world::BotTrace {
            super::super::world::BotTrace {
                fraction: 1.0,
                endpos: end,
                startsolid: false,
                hit_id: -1,
            }
        }
        fn trace_box(
            &self,
            _start: (f64, f64, f64),
            _mins: (f64, f64, f64),
            _maxs: (f64, f64, f64),
            end: (f64, f64, f64),
        ) -> super::super::world::BotTrace {
            super::super::world::BotTrace {
                fraction: 1.0,
                endpos: end,
                startsolid: false,
                hit_id: -1,
            }
        }
        fn point_contents(&self, _point: (f64, f64, f64)) -> i32 {
            0
        }
        fn entities(&self) -> Vec<super::super::world::BotEntity> {
            vec![]
        }
        fn hearing(&self) -> Vec<super::super::world::BotSound> {
            vec![]
        }
        fn nav(&self) -> Option<Box<dyn super::super::nav::BotNavigation>> {
            None
        }
    }

    #[test]
    fn friendly_and_teams() {
        let mut brain = super::super::brain::BotBrain::new(super::super::brain::BotBrainConfig {
            skill: "skill".to_string(),
            game_mode: super::super::brain::BotGameMode {
                game_type: "tdm".to_string(),
                weapon_stay: false,
                has_teams: None,
                team_damage: None,
            },
            game_mode_str: "tdm".to_string(),
            rng: std::cell::RefCell::new(crate::behavior::rerelease::rng::Xorshift32::new(1)),
            max_health: 100,
            run_speed: 320.0,
            walk_speed: 160.0,
            movement: super::super::brain::BotMovement {
                gravity: 800.0,
                jump_velocity: 270.0,
                jump_air_seconds: 0.7,
                maximum_landing_rise: 40.0,
                start_above: 0.0,
                body_mins: (-16.0, -16.0, -24.0),
                body_maxs: (16.0, 16.0, 32.0),
            },
            on_chat: None,
            weapon_impulse: None,
            on_weapon_select: None,
            human_teammate_near: false,
            knowledge: super::super::brain::brain_tests::knowledge(),
        });
        let me = super::super::world::BotSelfState {
            id: 0,
            origin: (0.0, 0.0, 0.0),
            velocity: (0.0, 0.0, 0.0),
            view_angles: (0.0, 0.0, 0.0),
            eye: (0.0, 0.0, 10.0),
            health: 100,
            armor: 0,
            items: 0,
            ammo: vec![],
            current_weapon: 0,
            on_ground: true,
            water_level: 0,
            air_seconds: None,
            on_lift: None,
            team: 1,
            dead: false,
            has_protection: false,
            max_armor: None,
            carrying_objective: None,
        };
        let world = StubWorld {
            self_state: me.clone(),
        };
        let ent = super::super::world::BotEntity {
            id: 5,
            kind: super::super::world::ENTITY_KIND_PLAYER,
            classname: String::new(),
            origin: (100.0, 0.0, 0.0),
            center: (100.0, 0.0, 10.0),
            head: (100.0, 0.0, 20.0),
            feet: (100.0, 0.0, 0.0),
            velocity: (0.0, 0.0, 0.0),
            health: 100,
            team: 1,
            carrying_objective: None,
            dead: false,
            invisible: false,
            water_level: 0,
            is_bot: false,
            spawnflags: 0,
            has_health: true,
            has_targetname: false,
        };
        brain.update_senses(&world, &[ent.clone()], &[], 0.016, 1.0);
        assert!(brain.state.awareness.contains_key(&5));
        // friend on the same team is never a target
        assert!(brain
            .select_target(&[ent.clone()], 1, (0.0, 0.0, 0.0))
            .is_none());
        let _ = BotUsercmd::empty();
    }
}

// BotContents values mirror `world.ts` (`BotContents`): the world trait's
// `point_contents` returns these (Empty 0, Solid 1, Water 2, Slime 3,
// Lava 4). Never use engine content masks here.
pub const BOT_CONTENTS_EMPTY: i32 = 0;
pub const BOT_CONTENTS_SOLID: i32 = 1;
pub const BOT_CONTENTS_LAVA: i32 = 4;
pub const BOT_CONTENTS_SLIME: i32 = 3;

pub const WEDGED_DISPLACEMENT: f64 = 96.0;
pub const WEDGED_SECONDS: f64 = 1.2;
pub const POINT_REST_SECONDS: f64 = 8.0;
pub const UNSTICK_SECONDS: f64 = 0.5;
pub const INTERACT_SECONDS: f64 = 8.0;
pub const WEDGED_GIVE_UP_SECONDS: f64 = 2.5;
pub const UNREACHABLE_SECONDS: f64 = 20.0;
pub const UNREACHABLE_LIVE_SECONDS: f64 = 4.0;
pub const BLIND_ROAM_RADIUS: f64 = 640.0;
pub const BLIND_ROAM_SECONDS: f64 = 4.0;
pub const TOUCH_RADIUS: f64 = 12.0;
pub const GATE_AIM_DEGREES: f64 = 5.0;
pub const GATE_SHOT_SECONDS: f64 = 0.7;
pub const UNSTICK_STEP: f64 = 40.0;
pub const UNSTICK_MAX_DROP: f64 = 96.0;
pub const UNSTICK_BOX_MINS: (f64, f64, f64) = (-16.0, -16.0, -24.0);
pub const UNSTICK_BOX_MAXS: (f64, f64, f64) = (16.0, 16.0, 32.0);
pub const PATH_BODY_MINS: (f64, f64, f64) = (-16.0, -16.0, -6.0);
pub const PATH_BODY_MAXS: (f64, f64, f64) = (16.0, 16.0, 32.0);
pub const CARRIER_HOLD_RADIUS: f64 = 192.0;
pub const OBJECTIVE_AWAY: f64 = 24.0;
pub const OBJECTIVE_GUARD_RADIUS: f64 = 384.0;
pub const OBJECTIVE_GUARD_RADIUS_DIST: f64 = 1024.0;
pub const ESCORT_DISTANCE: f64 = 160.0;
pub const GATE_SHOOT_RANGE: f64 = 768.0;
pub const INTERACT_RADIUS: f64 = 1024.0;
pub const INTERACT_REACHED: f64 = 40.0;
pub const COOP_REGROUP_NEAR: f64 = 250.0;
pub const COOP_REGROUP_SECONDS: f64 = 15.0;
pub const COOP_REGROUP_GIVE_UP: f64 = 12.0;
pub const LAVA_EXIT_SAMPLES: usize = 12;
pub const LAVA_EXIT_REACH: f64 = 96.0;
pub const SURFACE_REACH: f64 = 96.0;
pub fn hazard_is_bad(contents: i32) -> bool {
    contents == BOT_CONTENTS_LAVA || contents == BOT_CONTENTS_SLIME
}

/// Rerelease world point contents: engine mask to bot contents.
pub fn rerelease_bot_contents(engine_contents: i32) -> i32 {
    if engine_contents & 8 != 0 {
        BOT_CONTENTS_LAVA
    } else if engine_contents & 16 != 0 {
        BOT_CONTENTS_SLIME
    } else if engine_contents & 32 != 0 {
        2
    } else if engine_contents & 1 != 0 {
        BOT_CONTENTS_SOLID
    } else {
        BOT_CONTENTS_EMPTY
    }
}

/// Lift ground classes.
pub fn on_lift(classname: Option<&str>) -> bool {
    matches!(classname, Some("func_plat" | "func_plat2" | "func_train"))
}

pub fn traverse_caps<'w>(
    hazard_cache: &'w std::cell::RefCell<HashMap<i32, bool>>,
    hazard_nodes_key: &'w std::cell::RefCell<Option<(usize, Vec<i32>)>>,
    jump: bool,
    world: &'w dyn super::world::BotWorld,
) -> crate::behavior::rerelease::nav::NavTraverseCaps<'w> {
    use crate::behavior::rerelease::nav::NavTraverseCaps;
    let mut caps = NavTraverseCaps::default_caps();
    caps.jump = jump;
    let nodes = world.nav().map(|nav| nav.nodes()).unwrap_or_default();
    let key = (
        nodes.len(),
        nodes.iter().map(|n| n.index).collect::<Vec<_>>(),
    );
    {
        let mut stored = hazard_nodes_key.borrow_mut();
        if stored.as_ref() != Some(&key) {
            *stored = Some(key);
            hazard_cache.borrow_mut().clear();
        }
    }
    let cache = hazard_cache;
    caps.avoid = Some(Box::new(
        move |node: &crate::behavior::rerelease::nav::NavGraphNode| {
            if let Some(cached) = cache.borrow().get(&node.index) {
                return *cached;
            }
            let contents =
                world.point_contents((node.origin.0, node.origin.1, node.origin.2 + 8.0));
            let bad = contents == BOT_CONTENTS_LAVA || contents == BOT_CONTENTS_SLIME;
            cache.borrow_mut().insert(node.index, bad);
            bad
        },
    ));
    caps
}

pub fn hazard_under_segment_free(
    world: &dyn super::world::BotWorld,
    a: (f64, f64, f64),
    b: (f64, f64, f64),
) -> bool {
    let len = distance(a, b);
    let steps = ((len / 64.0).ceil() as i32).max(1);
    for i in 1..steps {
        let f = (i as f64) / (steps as f64);
        if hazard_below(
            world,
            a.0 + (b.0 - a.0) * f,
            a.1 + (b.1 - a.1) * f,
            a.2 + (b.2 - a.2) * f,
        ) {
            return true;
        }
    }
    false
}

pub fn hazard_below(world: &dyn super::world::BotWorld, x: f64, y: f64, z: f64) -> bool {
    let c = world.point_contents((x, y, z));
    if !hazard_is_bad(c) {
        return false;
    }
    let below = world.point_contents((x, y, z - 24.0));
    below == BOT_CONTENTS_EMPTY || below == BOT_CONTENTS_SOLID
}

impl BotBrain {
    pub fn emit_chat(&mut self, ty: &str) {
        let Some(on_chat) = &self.config.on_chat else {
            return;
        };
        let candidates = self.config.knowledge.chats_of_type(ty);
        if candidates.is_empty() {
            return;
        }
        let index = self
            .config
            .rng
            .borrow_mut()
            .random_index(candidates.len() as i64) as usize;
        let chat = &self.config.knowledge.chats[candidates[index]];
        if !self.config.rng.borrow_mut().random_chance(chat.chance) {
            return;
        }
        on_chat(crate::behavior::rerelease::profile::BotChatEvent {
            locstring: chat.locstring.clone(),
            kind: chat.ty.clone(),
            delay_ms: chat.time,
            team_only: chat.team,
        });
    }

    fn emit_chat_once(&mut self, key: &str) {
        if self.state.said_this_level.contains(key) {
            return;
        }
        self.state.said_this_level.insert(key.to_string());
        self.emit_chat(key);
    }

    pub fn update_wedge(&mut self, origin: (f64, f64, f64), now: f64, in_combat: bool) -> bool {
        let cmd = self.state.last_cmd.clone();
        let pressing = cmd.forwardmove != 0 || cmd.sidemove != 0 || self.state.last_guard_refused;
        if in_combat
            || self.state.wedge_origin.is_none()
            || !pressing
            || distance(origin, self.state.wedge_origin.unwrap_or((0.0, 0.0, 0.0)))
                > WEDGED_DISPLACEMENT
        {
            self.state.wedge_origin = Some(origin);
            self.state.wedge_since = now;
            return false;
        }
        now - self.state.wedge_since >= WEDGED_SECONDS
    }

    pub fn update_objectives(
        &mut self,
        entities: &[super::world::BotEntity],
        self_team: i32,
        self_origin: (f64, f64, f64),
    ) {
        for ent in entities {
            if ent.kind != super::world::ENTITY_KIND_ITEM {
                continue;
            }
            let Some(item) = self.config.knowledge.item(&ent.classname) else {
                continue;
            };
            if !item.entry.flags.contains(&"objective".to_string()) {
                continue;
            }
            self.state
                .objective_home
                .entry(ent.id)
                .or_insert(ent.origin);
            let team = item.entry.team.map(|v| v as i64).unwrap_or(ent.team as i64);
            if team <= 0 || self_team as i64 <= 0 {
                continue;
            }
            let home = *self.state.objective_home.get(&ent.id).expect("home");
            if team == self_team as i64 {
                self.state.own_objective_home = Some(home);
            } else {
                self.state.enemy_objective_home = Some(home);
            }
        }
        if self.state.objective_role.is_empty()
            && self.state.own_objective_home.is_some()
            && self.state.enemy_objective_home.is_some()
        {
            self.state.objective_role = if self.random_chance(25.0) {
                "defend".to_string()
            } else {
                "attack".to_string()
            };
            self.emit_chat_once(if self.state.objective_role == "defend" {
                "ctf_on_defense"
            } else {
                "ctf_on_offense"
            });
        }
        if self.state.objective_role == "attack" && self.state.enemy_objective_home.is_some() {
            if distance(self_origin, self.state.enemy_objective_home.unwrap())
                < OBJECTIVE_GUARD_RADIUS
            {
                self.emit_chat_once("ctf_camping_enemy_base");
            }
        }
    }

    pub fn objective_goal(
        &mut self,
        entities: &[super::world::BotEntity],
        self_id: i32,
        self_team: i32,
        self_origin: (f64, f64, f64),
        self_carrying: bool,
        target: Option<&super::world::BotEntity>,
        now: f64,
    ) -> Option<(f64, f64, f64)> {
        if self.state.own_objective_home.is_none() && self.state.enemy_objective_home.is_none() {
            return None;
        }
        if self_carrying && self.state.own_objective_home.is_some() {
            self.emit_chat_once("ctf_delivering_flag");
            self.state.goal_entity_id = -1;
            for ent in entities {
                if ent.kind != super::world::ENTITY_KIND_ITEM {
                    continue;
                }
                let Some(item) = self.config.knowledge.item(&ent.classname) else {
                    continue;
                };
                if !item.entry.flags.contains(&"objective".to_string()) {
                    continue;
                }
                if item.entry.team.map(|v| v as i64).unwrap_or(ent.team as i64) != self_team as i64
                {
                    continue;
                }
                if distance(ent.origin, self.state.own_objective_home.unwrap()) > OBJECTIVE_AWAY {
                    continue;
                }
                self.state.touch_goal = true;
                return Some(ent.origin);
            }
            if distance(self_origin, self.state.own_objective_home.unwrap()) < CARRIER_HOLD_RADIUS {
                self.state.hold_position = true;
            }
            return self.state.own_objective_home;
        }
        let mut enemy_flag: Option<super::world::BotEntity> = None;
        for ent in entities {
            if ent.kind != super::world::ENTITY_KIND_ITEM {
                continue;
            }
            let Some(item) = self.config.knowledge.item(&ent.classname) else {
                continue;
            };
            if !item.entry.flags.contains(&"objective".to_string()) {
                continue;
            }
            let team = item.entry.team.map(|v| v as i64).unwrap_or(ent.team as i64);
            if team <= 0 || self_team as i64 <= 0 {
                continue;
            }
            if team == self_team as i64 {
                if let Some(home) = self.state.objective_home.get(&ent.id) {
                    if distance(ent.origin, *home) > OBJECTIVE_AWAY {
                        self.emit_chat_once("ctf_returning_dropped_flag");
                        self.state.goal_entity_id = ent.id;
                        return Some(ent.origin);
                    }
                }
                continue;
            }
            enemy_flag = Some(ent.clone());
        }
        let mut our_carrier: Option<super::world::BotEntity> = None;
        let mut enemy_carrier: Option<super::world::BotEntity> = None;
        for ent in entities {
            if ent.kind != super::world::ENTITY_KIND_PLAYER
                || ent.carrying_objective != Some(true)
                || ent.id == self_id
                || ent.dead
            {
                continue;
            }
            if ent.team != self_team {
                enemy_carrier = Some(ent.clone());
            } else {
                our_carrier = Some(ent.clone());
            }
        }
        let hunt_enemy_carrier =
            |this: &mut Self, carrier: &super::world::BotEntity| -> (f64, f64, f64) {
                this.emit_chat_once("ctf_attacking_enemy_carrier");
                this.state.goal_entity_id = carrier.id;
                this.state.goal_is_live = true;
                carrier.origin
            };
        if self.state.objective_role == "defend" {
            if target.is_some() {
                return None;
            }
            if let Some(carrier) = enemy_carrier {
                return Some(hunt_enemy_carrier(self, &carrier));
            }
            if self.state.own_objective_home.is_none() {
                return None;
            }
            if distance(self_origin, self.state.own_objective_home.unwrap())
                < OBJECTIVE_GUARD_RADIUS
            {
                return None;
            }
            self.state.goal_entity_id = -1;
            return self.state.own_objective_home;
        }
        if let Some(target) = target {
            if target.kind == super::world::ENTITY_KIND_PLAYER
                && target.carrying_objective == Some(true)
                && target.team > 0
                && target.team != self_team
            {
                self.emit_chat_once("ctf_attacking_enemy_carrier");
            }
        }
        if let Some(flag) = enemy_flag {
            self.state.goal_entity_id = flag.id;
            return Some(flag.origin);
        }
        if let Some(carrier) = our_carrier {
            let carrier_home = self.state.own_objective_home.is_some()
                && distance(carrier.origin, self.state.own_objective_home.unwrap())
                    < CARRIER_HOLD_RADIUS;
            if carrier_home {
                return enemy_carrier.map(|carrier| hunt_enemy_carrier(self, &carrier));
            }
            if distance(self_origin, carrier.origin) < ESCORT_DISTANCE {
                return None;
            }
            self.state.goal_entity_id = carrier.id;
            self.state.goal_is_live = true;
            return Some(carrier.origin);
        }
        if self.state.enemy_objective_home.is_none() {
            return None;
        }
        if self.state.rest_point.is_some()
            && distance(
                self.state.rest_point.unwrap(),
                self.state.enemy_objective_home.unwrap(),
            ) < 1.0
            && now < self.state.rest_until
        {
            return None;
        }
        self.state.goal_entity_id = -1;
        self.state.enemy_objective_home
    }

    pub fn rest_static_goal(&mut self, goal: (f64, f64, f64), now: f64) {
        if self.state.goal_entity_id >= 0 || self.state.touch_goal || self.state.hold_position {
            return;
        }
        self.state.rest_point = Some(goal);
        self.state.rest_until = now + POINT_REST_SECONDS;
    }

    pub fn hazard_under_segment(
        &self,
        world: &dyn super::world::BotWorld,
        a: (f64, f64, f64),
        b: (f64, f64, f64),
    ) -> bool {
        let len = distance(a, b);
        let steps = ((len / 64.0).ceil() as i32).max(1);
        for i in 1..steps {
            let f = (i as f64) / (steps as f64);
            if hazard_below(
                world,
                a.0 + (b.0 - a.0) * f,
                a.1 + (b.1 - a.1) * f,
                a.2 + (b.2 - a.2) * f,
            ) {
                return true;
            }
        }
        false
    }

    pub fn in_hazard(&self, world: &dyn super::world::BotWorld, origin: (f64, f64, f64)) -> bool {
        hazard_is_bad(world.point_contents(origin))
            || hazard_is_bad(world.point_contents((origin.0, origin.1, origin.2 - 20.0)))
    }

    pub fn hazard_exit(
        &self,
        world: &dyn super::world::BotWorld,
        origin: (f64, f64, f64),
    ) -> Option<(f64, f64, f64)> {
        for i in 0..LAVA_EXIT_SAMPLES {
            let a = (i as f64 / LAVA_EXIT_SAMPLES as f64) * std::f64::consts::PI * 2.0;
            let p = (
                origin.0 + a.cos() * LAVA_EXIT_REACH,
                origin.1 + a.sin() * LAVA_EXIT_REACH,
                origin.2,
            );
            let c = world.point_contents(p);
            if c == BOT_CONTENTS_LAVA || c == BOT_CONTENTS_SLIME || c == BOT_CONTENTS_SOLID {
                continue;
            }
            let below = world.point_contents((p.0, p.1, p.2 - 24.0));
            if below == BOT_CONTENTS_LAVA || below == BOT_CONTENTS_SLIME {
                continue;
            }
            return Some(p);
        }
        None
    }

    pub fn air_above(&self, world: &dyn super::world::BotWorld, eye: (f64, f64, f64)) -> bool {
        world.point_contents((eye.0, eye.1, eye.2 + SURFACE_REACH)) == BOT_CONTENTS_EMPTY
    }

    pub fn interactable_goal(
        &mut self,
        entities: &[super::world::BotEntity],
        self_origin: (f64, f64, f64),
        now: f64,
    ) -> Option<(f64, f64, f64)> {
        if now >= self.state.press_until {
            return None;
        }
        if self.state.own_objective_home.is_some() || self.state.enemy_objective_home.is_some() {
            return None;
        }
        let mut best: Option<super::world::BotEntity> = None;
        let mut best_range = f64::INFINITY;
        for ent in entities {
            if ent.kind != super::world::ENTITY_KIND_INTERACTABLE {
                continue;
            }
            if self
                .config
                .knowledge
                .interaction_for(
                    &ent.classname,
                    ent.spawnflags as f64,
                    ent.has_health,
                    ent.has_targetname,
                )
                .as_deref()
                != Some("push")
            {
                continue;
            }
            if ent.has_targetname {
                continue;
            }
            if let Some(blocked) = self.state.unreachable_until.get(&ent.id).copied() {
                if blocked > now {
                    continue;
                }
                self.state.unreachable_until.remove(&ent.id);
            }
            let range = distance(self_origin, ent.center);
            if range > INTERACT_RADIUS || range >= best_range {
                continue;
            }
            best_range = range;
            best = Some(ent.clone());
        }
        let best = best?;
        if best_range <= INTERACT_REACHED {
            self.state.press_until = 0.0;
            return None;
        }
        self.state.goal_entity_id = best.id;
        Some(best.center)
    }

    pub fn coop_regroup_goal(
        &mut self,
        entities: &[super::world::BotEntity],
        self_origin: (f64, f64, f64),
        now: f64,
    ) -> Option<(f64, f64, f64)> {
        if !self.coop_game() {
            return None;
        }
        let mut nearest: Option<super::world::BotEntity> = None;
        let mut best = f64::INFINITY;
        for ent in entities {
            if ent.kind != super::world::ENTITY_KIND_PLAYER || ent.is_bot || ent.dead {
                continue;
            }
            let d = distance(self_origin, ent.origin);
            if d < best {
                best = d;
                nearest = Some(ent.clone());
            }
        }
        let nearest = nearest?;
        if !self.state.coop_regrouping && now >= self.state.coop_regroup_at {
            self.state.coop_regrouping = true;
            self.state.coop_regroup_until = now + COOP_REGROUP_GIVE_UP;
        }
        if self.state.coop_regrouping
            && (best <= COOP_REGROUP_NEAR || now >= self.state.coop_regroup_until)
        {
            self.state.coop_regrouping = false;
            self.state.coop_regroup_at = now + COOP_REGROUP_SECONDS;
        }
        if !self.state.coop_regrouping {
            return None;
        }
        self.state.goal_entity_id = -1;
        Some(nearest.origin)
    }

    pub fn coop_hunt_goal(
        &mut self,
        entities: &[super::world::BotEntity],
        self_origin: (f64, f64, f64),
        now: f64,
    ) -> Option<(f64, f64, f64)> {
        if !self.coop_game() {
            return None;
        }
        let _ = now;
        let mut human: Option<super::world::BotEntity> = None;
        let mut human_range = f64::INFINITY;
        for ent in entities {
            if ent.kind != super::world::ENTITY_KIND_PLAYER || ent.is_bot || ent.dead {
                continue;
            }
            let d = distance(self_origin, ent.origin);
            if d < human_range {
                human_range = d;
                human = Some(ent.clone());
            }
        }
        let human = human?;
        let mut best: Option<super::world::BotEntity> = None;
        let mut best_range = f64::INFINITY;
        for ent in entities {
            if ent.kind != super::world::ENTITY_KIND_MONSTER || ent.dead {
                continue;
            }
            if self.friendly(ent, 0) {
                continue;
            }
            if distance(self_origin, ent.origin) > COOP_HUNT_RANGE
                && distance(human.origin, ent.origin) > COOP_HUNT_RANGE
            {
                continue;
            }
            let range = distance(self_origin, ent.origin);
            if range < best_range {
                best_range = range;
                best = Some(ent.clone());
            }
        }
        let best = best?;
        self.state.goal_entity_id = best.id;
        Some(best.origin)
    }

    fn random_chance(&self, pct: f64) -> bool {
        self.rng_next() < pct / 100.0
    }

    fn rng_next(&self) -> f64 {
        self.config.rng.borrow_mut().next_f64()
    }
}

pub const COOP_HUNT_RANGE: f64 = 1024.0;
