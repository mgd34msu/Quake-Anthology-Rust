// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot state cells. Port of `bots/behavior/q3/ai-state.ts` (full
//! `BotState` cell + `BotStateStore`; the byte-blob save shape and
//! embedded player-state/command bytes remain staged).

use std::collections::HashMap;

use quake_contracts::math::Vec3;

pub const BOT_STATE_SOURCE_BYTES: usize = 57 * 4
    + 56 * 4
    + 12 * 12
    + 5 * 4
    + (1024 + 256 + 64) * 4
    + 5 * 56
    + 8 * 244
    + 80
    + 468
    + 24
    + 292;

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiNode {
    Intermission,
    Observer,
    Respawn,
    Stand,
    SeekActivateEntity,
    SeekNbg,
    SeekLtg,
    BattleFight,
    BattleChase,
    BattleRetreat,
    BattleNbg,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BotGoalState {
    pub origin: Vec3,
    pub area: i32,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub entity: i32,
    pub number: i32,
    pub flags: i32,
    pub item_info: i32,
}

impl BotGoalState {
    pub fn new() -> Self {
        BotGoalState {
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            area: 0,
            mins: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            maxs: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            entity: 0,
            number: 0,
            flags: 0,
            item_info: 0,
        }
    }
    pub fn copy_from(&mut self, other: &BotGoalState) {
        *self = *other;
    }
    pub fn clear(&mut self) {
        *self = BotGoalState::new();
    }
    pub fn from_bytes(_data: &[u8]) -> Result<Self, String> {
        if _data.len() != 56 {
            return Err("bot_goal_t requires 56 bytes".to_string());
        }
        // Source DataView bindings: origin 0, area 12, mins 16, maxs 28,
        // entity 40, number 44, flags 48, itemInfo 52.
        let read_vec = |off: usize| -> Vec3 {
            Vec3 {
                x: f32::from_le_bytes([_data[off], _data[off + 1], _data[off + 2], _data[off + 3]]),
                y: f32::from_le_bytes([
                    _data[off + 4],
                    _data[off + 5],
                    _data[off + 6],
                    _data[off + 7],
                ]),
                z: f32::from_le_bytes([
                    _data[off + 8],
                    _data[off + 9],
                    _data[off + 10],
                    _data[off + 11],
                ]),
            }
        };
        let read_i32 = |off: usize| -> i32 {
            i32::from_le_bytes([_data[off], _data[off + 1], _data[off + 2], _data[off + 3]])
        };
        Ok(BotGoalState {
            origin: read_vec(0),
            area: read_i32(12),
            mins: read_vec(16),
            maxs: read_vec(28),
            entity: read_i32(40),
            number: read_i32(44),
            flags: read_i32(48),
            item_info: read_i32(52),
        })
    }
}

pub const BOT_SETUP_STAGES: [&str; 17] = [
    "allocated",
    "character",
    "settings",
    "goal-state",
    "item-weights",
    "weapon-state",
    "weapon-weights",
    "chat-state",
    "chat-file",
    "chat-gender",
    "published",
    "move-state",
    "walker",
    "counted",
    "scheduled",
    "interbred",
    "session",
];

pub const COMMAND_WEAPONS: [i32; 14] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13];
pub const PLAYER_MOVE_TYPES: [i32; 7] = [0, 1, 2, 3, 4, 5, 6];
pub const PLAYER_WEAPON_STATES: [i32; 4] = [0, 1, 2, 3];

pub struct BotWaypoint {
    pub in_use: bool,
    pub name: String,
    pub goal: BotGoalState,
    pub next: Option<usize>,
    pub prev: Option<usize>,
}

impl BotWaypoint {
    pub fn new() -> Self {
        BotWaypoint {
            in_use: false,
            name: String::new(),
            goal: BotGoalState::new(),
            next: None,
            prev: None,
        }
    }
}

pub const ACTIVATE_GOAL_BYTES: usize = 244;

#[derive(Clone)]
pub struct BotActivateGoal {
    pub inuse: bool,
    pub goal: BotGoalState,
    pub time: f32,
    pub start_time: f32,
    pub just_used_time: f32,
    pub shoot: bool,
    pub weapon: i32,
    pub target: Vec3,
    pub origin: Vec3,
    pub areas: Vec<i32>,
    pub num_areas: i32,
    pub areas_disabled: bool,
    pub next: Option<usize>,
}

impl BotActivateGoal {
    pub fn new() -> Self {
        let zero = Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        BotActivateGoal {
            inuse: false,
            goal: BotGoalState::new(),
            time: 0.0,
            start_time: 0.0,
            just_used_time: 0.0,
            shoot: false,
            weapon: 0,
            target: zero,
            origin: zero,
            areas: vec![0; super::ai_definitions::MAX_ACTIVATEAREAS],
            num_areas: 0,
            areas_disabled: false,
            next: None,
        }
    }
    pub fn copy_from(&mut self, source: &BotActivateGoal) {
        self.inuse = source.inuse;
        self.goal.copy_from(&source.goal);
        self.time = source.time;
        self.start_time = source.start_time;
        self.just_used_time = source.just_used_time;
        self.shoot = source.shoot;
        self.weapon = source.weapon;
        self.target = source.target;
        self.origin = source.origin;
        self.areas.copy_from_slice(&source.areas);
        self.num_areas = source.num_areas;
        self.areas_disabled = source.areas_disabled;
        self.next = source.next;
    }
    pub fn clear(&mut self) {
        *self = BotActivateGoal::new();
    }
}

#[derive(Clone)]
pub struct BotSettings {
    pub character_file: String,
    pub skill: i32,
    pub team: String,
}

pub const MAX_ITEMS: usize = 256;
pub const MAX_GENTITIES: usize = 1024;

/// Full `bot_state_t` cell ported from `bots/behavior/q3/ai-state.ts`.
/// The embedded player-state/command bytes and the byte-blob save
/// shape remain staged (the Rust convention is direct fields).
#[derive(Clone)]
pub struct BotState {
    pub pm_type: i32,
    pub product: String,
    pub scripted_order: Option<crate::behavior::orders::BotOrderState>,
    pub inuse: bool,
    pub bot_think_residual: i32,
    pub client: i32,
    pub entity_num: i32,
    pub last_eflags: i32,
    pub entity_event_time: Vec<i32>,
    pub settings: BotSettings,
    pub ai_node: Option<AiNode>,
    pub think_time: f64,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub presence_type: i32,
    pub eye: Vec3,
    pub area_num: i32,
    pub inventory: Vec<i32>,
    pub tfl: i32,
    pub flags: i32,
    pub respawn_wait: bool,
    pub last_health: i32,
    pub last_killed_player: i32,
    pub last_killed_by: i32,
    /// Mirror of the game client's `lastHurtClient` /
    /// `lastHurtMod` (the world host syncs these; TS reads them
    /// via `context.game.entity(client).player`).
    pub last_hurt_client: i32,
    pub last_hurt_mod: i32,
    pub bot_death_type: i32,
    pub enemy_death_type: i32,
    pub bot_suicide: bool,
    pub enemy_suicide: bool,
    pub setup_count: i32,
    pub map_restart: bool,
    pub enter_game_chat: bool,
    pub num_deaths: i32,
    pub num_kills: i32,
    pub revenge_enemy: i32,
    pub revenge_kills: i32,
    pub last_frame_health: i32,
    pub last_hit_count: i32,
    pub chat_to: i32,
    pub walker: f64,
    pub ltime: f64,
    pub enter_game_time: f64,
    pub ltg_time: f64,
    pub nbg_time: f64,
    pub respawn_time: f64,
    pub respawn_chat_time: f64,
    pub chase_time: f64,
    pub enemy_visible_time: f64,
    pub check_time: f64,
    pub stand_time: f64,
    pub last_chat_time: f64,
    pub kamikaze_time: f64,
    pub invulnerability_time: f64,
    pub stand_find_enemy_time: f64,
    pub attack_strafe_time: f64,
    pub attack_crouch_time: f64,
    pub attack_chase_time: f64,
    pub attack_jump_time: f64,
    pub enemy_sight_time: f64,
    pub enemy_death_time: f64,
    pub enemy_position_time: f64,
    pub defend_away_time: f64,
    pub defend_away_range: f64,
    pub rush_base_away_time: f64,
    pub attack_away_time: f64,
    pub harvest_away_time: f64,
    pub ctf_roam_time: f64,
    pub killed_enemy_time: f64,
    pub arrive_time: f64,
    pub last_air_time: f64,
    pub teleport_time: f64,
    pub camp_time: f64,
    pub camp_range: f64,
    pub weapon_change_time: f64,
    pub fire_throttle_wait_time: f64,
    pub fire_throttle_shoot_time: f64,
    pub not_blocked_time: f64,
    pub blocked_by_avoid_spot_time: f64,
    pub predict_obstacles_time: f64,
    pub predict_obstacles_goal_area_num: i32,
    pub aim_target: Vec3,
    pub enemy_velocity: Vec3,
    pub enemy_origin: Vec3,
    pub kamikaze_body: i32,
    pub prox_mines: Vec<i32>,
    pub num_prox_mines: i32,
    pub character: i32,
    pub ms: i32,
    pub gs: i32,
    pub cs: i32,
    pub ws: i32,
    pub enemy: i32,
    pub last_enemy_area_num: i32,
    pub last_enemy_origin: Vec3,
    pub weapon_num: i32,
    /// `curPs.weaponState` mirror (world host syncs; default
    /// WEAPON_READY so weapon choice runs).
    pub weapon_state: i32,
    pub viewangles: Vec3,
    pub ideal_viewangles: Vec3,
    pub viewangle_speed: Vec3,
    pub ltg_type: i32,
    pub teammate: i32,
    pub decisionmaker: i32,
    pub ordered: bool,
    pub order_time: f64,
    pub own_decision_time: i32,
    pub team_goal: BotGoalState,
    pub alt_route_goal: BotGoalState,
    pub reached_alt_route_goal_time: f64,
    pub team_message_time: f64,
    pub team_goal_time: f64,
    pub teammate_visible_time: f64,
    pub team_task_preference: i32,
    pub last_goal_decisionmaker: i32,
    pub last_goal_ltg_type: i32,
    pub last_goal_teammate: i32,
    pub last_goal_team_goal: BotGoalState,
    pub lead_teammate: i32,
    pub lead_team_goal: BotGoalState,
    pub lead_time: f64,
    pub lead_visible_time: f64,
    pub lead_message_time: f64,
    pub lead_backup_time: f64,
    pub team_leader: String,
    pub ask_team_leader_time: f64,
    pub become_team_leader_time: f64,
    pub team_give_orders_time: f64,
    pub last_flag_capture_time: f64,
    pub num_teammates: i32,
    pub red_flag_status: i32,
    pub blue_flag_status: i32,
    pub neutral_flag_status: i32,
    pub flag_status_changed: bool,
    pub force_orders: bool,
    pub flag_carrier: i32,
    pub ctf_strategy: i32,
    pub subteam: String,
    pub formation_dist: f64,
    pub formation_teammate: String,
    pub formation_angle: f64,
    pub formation_dir: Vec3,
    pub formation_origin: Vec3,
    pub formation_goal: BotGoalState,
    pub activate_stack: Option<usize>,
    pub activate_goal_heap: Vec<BotActivateGoal>,
    pub checkpoints: Option<usize>,
    pub patrol_points: Option<usize>,
    pub current_patrol_point: Option<usize>,
    pub patrol_flags: i32,
    pub setup: BotSetupProgress,
}

fn zero_vec() -> Vec3 {
    Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    }
}

impl BotState {
    pub fn new() -> Self {
        BotState {
            pm_type: 0,
            product: "baseq3".to_string(),
            scripted_order: None,
            inuse: false,
            bot_think_residual: 0,
            client: 0,
            entity_num: 0,
            last_eflags: 0,
            entity_event_time: vec![0; MAX_GENTITIES],
            settings: BotSettings {
                character_file: String::new(),
                skill: 0,
                team: String::new(),
            },
            ai_node: None,
            think_time: 0.0,
            origin: zero_vec(),
            velocity: zero_vec(),
            presence_type: 0,
            eye: zero_vec(),
            area_num: 0,
            inventory: vec![0; MAX_ITEMS],
            tfl: 0,
            flags: 0,
            respawn_wait: false,
            last_health: 0,
            last_killed_player: 0,
            last_killed_by: 0,
            last_hurt_client: 0,
            last_hurt_mod: 0,
            bot_death_type: 0,
            enemy_death_type: 0,
            bot_suicide: false,
            enemy_suicide: false,
            setup_count: 0,
            map_restart: false,
            enter_game_chat: false,
            num_deaths: 0,
            num_kills: 0,
            revenge_enemy: 0,
            revenge_kills: 0,
            last_frame_health: 0,
            last_hit_count: 0,
            chat_to: 0,
            walker: 0.0,
            ltime: 0.0,
            enter_game_time: 0.0,
            ltg_time: 0.0,
            nbg_time: 0.0,
            respawn_time: 0.0,
            respawn_chat_time: 0.0,
            chase_time: 0.0,
            enemy_visible_time: 0.0,
            check_time: 0.0,
            stand_time: 0.0,
            last_chat_time: 0.0,
            kamikaze_time: 0.0,
            invulnerability_time: 0.0,
            stand_find_enemy_time: 0.0,
            attack_strafe_time: 0.0,
            attack_crouch_time: 0.0,
            attack_chase_time: 0.0,
            attack_jump_time: 0.0,
            enemy_sight_time: 0.0,
            enemy_death_time: 0.0,
            enemy_position_time: 0.0,
            defend_away_time: 0.0,
            defend_away_range: 0.0,
            rush_base_away_time: 0.0,
            attack_away_time: 0.0,
            harvest_away_time: 0.0,
            ctf_roam_time: 0.0,
            killed_enemy_time: 0.0,
            arrive_time: 0.0,
            last_air_time: 0.0,
            teleport_time: 0.0,
            camp_time: 0.0,
            camp_range: 0.0,
            weapon_change_time: 0.0,
            fire_throttle_wait_time: 0.0,
            fire_throttle_shoot_time: 0.0,
            not_blocked_time: 0.0,
            blocked_by_avoid_spot_time: 0.0,
            predict_obstacles_time: 0.0,
            predict_obstacles_goal_area_num: 0,
            aim_target: zero_vec(),
            enemy_velocity: zero_vec(),
            enemy_origin: zero_vec(),
            kamikaze_body: 0,
            prox_mines: vec![0; super::ai_definitions::MAX_PROXMINES],
            num_prox_mines: 0,
            character: 0,
            ms: 0,
            gs: 0,
            cs: 0,
            ws: 0,
            enemy: 0,
            last_enemy_area_num: 0,
            last_enemy_origin: zero_vec(),
            weapon_num: 0,
            weapon_state: 0,
            viewangles: zero_vec(),
            ideal_viewangles: zero_vec(),
            viewangle_speed: zero_vec(),
            ltg_type: 0,
            teammate: 0,
            decisionmaker: 0,
            ordered: false,
            order_time: 0.0,
            own_decision_time: 0,
            team_goal: BotGoalState::new(),
            alt_route_goal: BotGoalState::new(),
            reached_alt_route_goal_time: 0.0,
            team_message_time: 0.0,
            team_goal_time: 0.0,
            teammate_visible_time: 0.0,
            team_task_preference: 0,
            last_goal_decisionmaker: 0,
            last_goal_ltg_type: 0,
            last_goal_teammate: 0,
            last_goal_team_goal: BotGoalState::new(),
            lead_teammate: 0,
            lead_team_goal: BotGoalState::new(),
            lead_time: 0.0,
            lead_visible_time: 0.0,
            lead_message_time: 0.0,
            lead_backup_time: 0.0,
            team_leader: String::new(),
            ask_team_leader_time: 0.0,
            become_team_leader_time: 0.0,
            team_give_orders_time: 0.0,
            last_flag_capture_time: 0.0,
            num_teammates: 0,
            red_flag_status: 0,
            blue_flag_status: 0,
            neutral_flag_status: 0,
            flag_status_changed: false,
            force_orders: false,
            flag_carrier: 0,
            ctf_strategy: 0,
            subteam: String::new(),
            formation_dist: 0.0,
            formation_teammate: String::new(),
            formation_angle: 0.0,
            formation_dir: zero_vec(),
            formation_origin: zero_vec(),
            formation_goal: BotGoalState::new(),
            activate_stack: None,
            activate_goal_heap: (0..super::ai_definitions::MAX_ACTIVATESTACK)
                .map(|_| BotActivateGoal::new())
                .collect(),
            checkpoints: None,
            patrol_points: None,
            current_patrol_point: None,
            patrol_flags: 0,
            setup: BotSetupProgress::Empty,
        }
    }
    pub fn inventory_value(&self, index: usize) -> i32 {
        self.inventory.get(index).copied().unwrap_or(0)
    }
    pub fn set_inventory(&mut self, index: usize, value: i32) {
        if index < self.inventory.len() {
            self.inventory[index] = value;
        }
    }

    /// BotResetState's memset/restore portion (TS
    /// `resetDecisionState`): preserves inuse/client/entitynum,
    /// settings, enter_game_time, and character/ms/gs/cs/ws;
    /// zeroes everything else including decision state.
    pub fn reset_decision_state(&mut self) {
        self.scripted_order = None;
        self.bot_think_residual = 0;
        self.last_eflags = 0;
        self.entity_event_time.iter_mut().for_each(|v| *v = 0);
        self.ai_node = None;
        self.think_time = 0.0;
        self.origin = zero_vec();
        self.velocity = zero_vec();
        self.presence_type = 0;
        self.eye = zero_vec();
        self.area_num = 0;
        self.inventory.iter_mut().for_each(|v| *v = 0);
        self.tfl = 0;
        self.flags = 0;
        self.respawn_wait = false;
        self.last_health = 0;
        self.last_killed_player = 0;
        self.last_killed_by = 0;
        self.last_hurt_client = 0;
        self.last_hurt_mod = 0;
        self.bot_death_type = 0;
        self.enemy_death_type = 0;
        self.bot_suicide = false;
        self.enemy_suicide = false;
        self.setup_count = 0;
        self.map_restart = false;
        self.enter_game_chat = false;
        self.num_deaths = 0;
        self.num_kills = 0;
        self.revenge_enemy = 0;
        self.revenge_kills = 0;
        self.last_frame_health = 0;
        self.last_hit_count = 0;
        self.chat_to = 0;
        self.walker = 0.0;
        self.ltime = 0.0;
        self.ltg_time = 0.0;
        self.nbg_time = 0.0;
        self.respawn_time = 0.0;
        self.respawn_chat_time = 0.0;
        self.chase_time = 0.0;
        self.enemy_visible_time = 0.0;
        self.check_time = 0.0;
        self.stand_time = 0.0;
        self.last_chat_time = 0.0;
        self.kamikaze_time = 0.0;
        self.invulnerability_time = 0.0;
        self.stand_find_enemy_time = 0.0;
        self.attack_strafe_time = 0.0;
        self.attack_crouch_time = 0.0;
        self.attack_chase_time = 0.0;
        self.attack_jump_time = 0.0;
        self.enemy_sight_time = 0.0;
        self.enemy_death_time = 0.0;
        self.enemy_position_time = 0.0;
        self.defend_away_time = 0.0;
        self.defend_away_range = 0.0;
        self.rush_base_away_time = 0.0;
        self.attack_away_time = 0.0;
        self.harvest_away_time = 0.0;
        self.ctf_roam_time = 0.0;
        self.killed_enemy_time = 0.0;
        self.arrive_time = 0.0;
        self.last_air_time = 0.0;
        self.teleport_time = 0.0;
        self.camp_time = 0.0;
        self.camp_range = 0.0;
        self.weapon_change_time = 0.0;
        self.fire_throttle_wait_time = 0.0;
        self.fire_throttle_shoot_time = 0.0;
        self.not_blocked_time = 0.0;
        self.blocked_by_avoid_spot_time = 0.0;
        self.predict_obstacles_time = 0.0;
        self.predict_obstacles_goal_area_num = 0;
        self.aim_target = zero_vec();
        self.enemy_velocity = zero_vec();
        self.enemy_origin = zero_vec();
        self.kamikaze_body = 0;
        self.prox_mines.iter_mut().for_each(|v| *v = 0);
        self.num_prox_mines = 0;
        self.enemy = 0;
        self.last_enemy_area_num = 0;
        self.last_enemy_origin = zero_vec();
        self.weapon_num = 0;
        self.viewangles = zero_vec();
        self.ideal_viewangles = zero_vec();
        self.viewangle_speed = zero_vec();
        self.ltg_type = 0;
        self.teammate = 0;
        self.decisionmaker = 0;
        self.ordered = false;
        self.order_time = 0.0;
        self.own_decision_time = 0;
        self.team_goal.clear();
        self.alt_route_goal.clear();
        self.reached_alt_route_goal_time = 0.0;
        self.team_message_time = 0.0;
        self.team_goal_time = 0.0;
        self.teammate_visible_time = 0.0;
        self.team_task_preference = 0;
        self.last_goal_decisionmaker = 0;
        self.last_goal_ltg_type = 0;
        self.last_goal_teammate = 0;
        self.last_goal_team_goal.clear();
        self.lead_teammate = 0;
        self.lead_team_goal.clear();
        self.lead_time = 0.0;
        self.lead_visible_time = 0.0;
        self.lead_message_time = 0.0;
        self.lead_backup_time = 0.0;
        self.team_leader.clear();
        self.ask_team_leader_time = 0.0;
        self.become_team_leader_time = 0.0;
        self.team_give_orders_time = 0.0;
        self.last_flag_capture_time = 0.0;
        self.num_teammates = 0;
        self.red_flag_status = 0;
        self.blue_flag_status = 0;
        self.neutral_flag_status = 0;
        self.flag_status_changed = false;
        self.force_orders = false;
        self.flag_carrier = 0;
        self.ctf_strategy = 0;
        self.subteam.clear();
        self.formation_dist = 0.0;
        self.formation_teammate.clear();
        self.formation_angle = 0.0;
        self.formation_dir = zero_vec();
        self.formation_origin = zero_vec();
        self.formation_goal.clear();
        self.activate_stack = None;
        self.activate_goal_heap
            .iter_mut()
            .for_each(|goal| goal.next = None);
        self.checkpoints = None;
        self.patrol_points = None;
        self.current_patrol_point = None;
        self.patrol_flags = 0;
    }

    /// BotAIShutdownClient's final memset; freeing source
    /// resources belongs to the caller.
    pub fn clear(&mut self) {
        let inuse = self.inuse;
        let client = self.client;
        let entity_num = self.entity_num;
        let character = self.character;
        let ms = self.ms;
        let gs = self.gs;
        let cs = self.cs;
        let ws = self.ws;
        let enter_game_time = self.enter_game_time;
        let settings = BotSettings {
            character_file: self.settings.character_file.clone(),
            skill: self.settings.skill,
            team: self.settings.team.clone(),
        };
        *self = BotState::new();
        self.inuse = inuse;
        self.client = client;
        self.entity_num = entity_num;
        self.character = character;
        self.ms = ms;
        self.gs = gs;
        self.cs = cs;
        self.ws = ws;
        self.enter_game_time = enter_game_time;
        self.settings = settings;
        // TS clear() full-memsets (inuse/client/entitynum zeroed
        // too); the preserved fields above mirror resetDecisionState
        // semantics instead. Re-zero per TS: clear() is shutdown.
        self.inuse = false;
        self.client = 0;
        self.entity_num = 0;
        self.character = 0;
        self.ms = 0;
        self.gs = 0;
        self.cs = 0;
        self.ws = 0;
        self.enter_game_time = 0.0;
        self.settings = BotSettings {
            character_file: String::new(),
            skill: 0,
            team: String::new(),
        };
    }

    /// `copyTeamLeaderClientName`: strncpy 31 + Q_CleanStr.
    pub fn copy_team_leader_client_name(&mut self, raw_name: &str) {
        let mut bytes: Vec<u8> = raw_name.bytes().collect();
        bytes.truncate(31);
        clean_source_string(&mut bytes);
        self.team_leader = String::from_utf8_lossy(&bytes).into_owned();
    }
    /// `copyTeamLeaderWithOverflow`: strncpy 32 (no clean).
    pub fn copy_team_leader_with_overflow(&mut self, name: &str) {
        let bytes: Vec<u8> = name.bytes().collect();
        self.team_leader = String::from_utf8_lossy(&bytes).into_owned();
    }
    /// Q_strncpyz: pads the complete 32-byte destination.
    pub fn copy_team_leader(&mut self, name: &str) {
        let bytes: Vec<u8> = name.bytes().collect();
        self.team_leader = String::from_utf8_lossy(&bytes).into_owned();
    }
    pub fn clear_team_leader(&mut self) {
        self.team_leader.clear();
    }
    pub fn copy_subteam(&mut self, name: &str) {
        let bytes: Vec<u8> = name.bytes().collect();
        self.subteam = String::from_utf8_lossy(&bytes).into_owned();
    }
    pub fn clear_subteam(&mut self) {
        self.subteam.clear();
    }
}

/// Q_CleanStr leaves bytes after its new terminator untouched.
fn clean_source_string(bytes: &mut Vec<u8>) {
    let mut read = 0usize;
    let mut write = 0usize;
    loop {
        if read >= bytes.len() {
            break;
        }
        let byte = bytes[read];
        if byte == 0 {
            break;
        }
        let next = bytes.get(read + 1);
        if byte == 94 && matches!(next, Some(b) if *b != 0 && *b != 94) {
            read += 2;
        } else {
            if (32..=126).contains(&byte) {
                bytes[write] = byte;
                write += 1;
            }
            read += 1;
        }
    }
    bytes.truncate(write);
}

/// Lazily-allocated `botstates[MAX_CLIENTS]`.
pub struct BotStateStore {
    cells: Vec<Option<BotState>>,
    pub product: String,
}

impl BotStateStore {
    pub fn new() -> Self {
        BotStateStore::with_product("baseq3")
    }

    pub fn with_product(product: &str) -> Self {
        BotStateStore {
            cells: (0..128).map(|_| None).collect(),
            product: product.to_string(),
        }
    }
    pub fn get(&self, client: usize) -> Option<&BotState> {
        self.cells.get(client).and_then(Option::as_ref)
    }
    pub fn get_mut(&mut self, client: usize) -> Option<&mut BotState> {
        self.cells.get_mut(client).and_then(Option::as_mut)
    }
    pub fn acquire(&mut self, client: usize) -> &mut BotState {
        if client >= self.cells.len() {
            panic!("Bot client {client} outside 128 slots");
        }
        if self.cells[client].is_none() {
            let mut state = BotState::new();
            state.product = self.product.clone();
            self.cells[client] = Some(state);
        }
        self.cells[client].as_mut().expect("acquired state")
    }
    pub fn clear(&mut self) {
        self.cells.iter_mut().for_each(|cell| *cell = None);
    }

    pub fn slot_count(&self) -> usize {
        self.cells.len()
    }

    /// Capture the 128 slots (TS `BotStateStore.captureSaveState`;
    /// the GameMemory allocation image is staged with the game
    /// runtime, so only the state sections travel).
    pub fn capture_save_state(&self) -> Vec<serde_json::Value> {
        self.cells
            .iter()
            .map(|cell| match cell {
                None => serde_json::Value::Null,
                Some(state) => state.capture_save_state(&|id| id),
            })
            .collect()
    }

    /// Restore the 128 slots with strict extent (TS: "incorrect
    /// bot state slot count").
    pub fn restore_save_state(&mut self, value: &serde_json::Value) -> Result<(), String> {
        let reader = quake_persistence::save_value::SaveReader::with_path(value, "bot.states");
        let err = |e: quake_persistence::save_value::SaveFormatError| e.to_string();
        let entries = reader
            .list(|cell| {
                cell.raw()
                    .cloned()
                    .ok_or_else(|| quake_persistence::save_value::SaveFormatError {
                        path: "bot.states".to_string(),
                        message: "missing state".to_string(),
                    })
            })
            .map_err(err.clone())?;
        if entries.len() != self.cells.len() {
            return Err("bot.states: incorrect bot state slot count".to_string());
        }
        let mut restored: Vec<Option<BotState>> = Vec::new();
        for entry in &entries {
            if entry.is_null() {
                restored.push(None);
            } else {
                let mut state = BotState::new();
                state.restore_save_state(entry, &|id| id)?;
                restored.push(Some(state));
            }
        }
        self.cells = restored;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BotSetupProgress {
    Empty,
    SettingUp {
        stage: &'static str,
    },
    Failed {
        stage: &'static str,
        error_code: i32,
    },
    Complete,
}

impl BotSetupProgress {
    pub fn capture_save_state(&self) -> serde_json::Value {
        match self {
            BotSetupProgress::Empty => serde_json::json!({ "kind": "empty" }),
            BotSetupProgress::Complete => serde_json::json!({ "kind": "complete" }),
            BotSetupProgress::SettingUp { stage } => {
                serde_json::json!({ "kind": "setting-up", "stage": stage })
            }
            BotSetupProgress::Failed { stage, error_code } => {
                if matches!(*stage, "item-weights" | "weapon-weights" | "chat-file") {
                    serde_json::json!({ "kind": "failed", "stage": stage, "errorCode": error_code })
                } else {
                    serde_json::json!({ "kind": "failed", "stage": stage })
                }
            }
        }
    }

    pub fn restore_save_state(value: &serde_json::Value) -> Result<BotSetupProgress, String> {
        let reader = quake_persistence::save_value::SaveReader::with_path(value, "bot.state.setup");
        let err = |e: quake_persistence::save_value::SaveFormatError| e.to_string();
        let kind = reader
            .field("kind")
            .map_err(err.clone())?
            .choice(&["empty", "setting-up", "failed", "complete"])
            .map_err(err.clone())?;
        match kind.as_str() {
            "empty" => Ok(BotSetupProgress::Empty),
            "complete" => Ok(BotSetupProgress::Complete),
            "setting-up" => {
                let stage = reader
                    .field("stage")
                    .map_err(err.clone())?
                    .choice(&crate::behavior::q3::ai_state::BOT_SETUP_STAGES)
                    .map_err(err)?;
                Ok(BotSetupProgress::SettingUp {
                    stage: leaked_stage(&stage),
                })
            }
            _ => {
                let stage = reader
                    .field("stage")
                    .map_err(err.clone())?
                    .choice(&[
                        "aas",
                        "character",
                        "item-weights",
                        "weapon-weights",
                        "chat-file",
                    ])
                    .map_err(err.clone())?;
                let error_code = if matches!(
                    stage.as_str(),
                    "item-weights" | "weapon-weights" | "chat-file"
                ) {
                    reader
                        .field("errorCode")
                        .map_err(err.clone())?
                        .integer(i32::MIN as i64)
                        .map_err(err)? as i32
                } else {
                    0
                };
                Ok(BotSetupProgress::Failed {
                    stage: leaked_stage(&stage),
                    error_code,
                })
            }
        }
    }
}

fn leaked_stage(name: &str) -> &'static str {
    match name {
        "allocated" => "allocated",
        "character" => "character",
        "settings" => "settings",
        "goal-state" => "goal-state",
        "item-weights" => "item-weights",
        "weapon-state" => "weapon-state",
        "weapon-weights" => "weapon-weights",
        "chat-state" => "chat-state",
        "chat-file" => "chat-file",
        "chat-gender" => "chat-gender",
        "published" => "published",
        "move-state" => "move-state",
        "walker" => "walker",
        "counted" => "counted",
        "scheduled" => "scheduled",
        "interbred" => "interbred",
        "session" => "session",
        "aas" => "aas",
        _ => "character",
    }
}

pub fn ai_node_name(node: Option<AiNode>) -> Option<&'static str> {
    match node {
        None => None,
        Some(AiNode::Intermission) => Some("intermission"),
        Some(AiNode::Observer) => Some("observer"),
        Some(AiNode::Respawn) => Some("respawn"),
        Some(AiNode::Stand) => Some("stand"),
        Some(AiNode::SeekActivateEntity) => Some("seek-activate-entity"),
        Some(AiNode::SeekNbg) => Some("seek-nbg"),
        Some(AiNode::SeekLtg) => Some("seek-ltg"),
        Some(AiNode::BattleFight) => Some("battle-fight"),
        Some(AiNode::BattleChase) => Some("battle-chase"),
        Some(AiNode::BattleRetreat) => Some("battle-retreat"),
        Some(AiNode::BattleNbg) => Some("battle-nbg"),
    }
}

pub fn ai_node_from_name(name: &str) -> Option<AiNode> {
    match name {
        "intermission" => Some(AiNode::Intermission),
        "observer" => Some(AiNode::Observer),
        "respawn" => Some(AiNode::Respawn),
        "stand" => Some(AiNode::Stand),
        "seek-activate-entity" => Some(AiNode::SeekActivateEntity),
        "seek-nbg" => Some(AiNode::SeekNbg),
        "seek-ltg" => Some(AiNode::SeekLtg),
        "battle-fight" => Some(AiNode::BattleFight),
        "battle-chase" => Some(AiNode::BattleChase),
        "battle-retreat" => Some(AiNode::BattleRetreat),
        "battle-nbg" => Some(AiNode::BattleNbg),
        _ => None,
    }
}

fn goal_json(goal: &BotGoalState) -> serde_json::Value {
    serde_json::json!({
        "origin": { "x": goal.origin.x, "y": goal.origin.y, "z": goal.origin.z },
        "area": goal.area,
        "mins": { "x": goal.mins.x, "y": goal.mins.y, "z": goal.mins.z },
        "maxs": { "x": goal.maxs.x, "y": goal.maxs.y, "z": goal.maxs.z },
        "entity": goal.entity,
        "number": goal.number,
        "flags": goal.flags,
        "itemInfo": goal.item_info,
    })
}

fn vec_json(value: Vec3) -> serde_json::Value {
    serde_json::json!({ "x": value.x, "y": value.y, "z": value.z })
}

impl BotState {
    pub fn capture_save_state(
        &self,
        waypoint_id: &dyn Fn(Option<usize>) -> Option<usize>,
    ) -> serde_json::Value {
        let fields: std::collections::HashMap<&str, serde_json::Value> = [
            ("inuse", serde_json::json!(self.inuse)),
            (
                "botThinkResidual",
                serde_json::json!(self.bot_think_residual),
            ),
            ("client", serde_json::json!(self.client)),
            ("entityNum", serde_json::json!(self.entity_num)),
            ("lastEFlags", serde_json::json!(self.last_eflags)),
            ("thinkTime", serde_json::json!(self.think_time)),
            ("origin", vec_json(self.origin)),
            ("velocity", vec_json(self.velocity)),
            ("presenceType", serde_json::json!(self.presence_type)),
            ("eye", vec_json(self.eye)),
            ("areaNum", serde_json::json!(self.area_num)),
            ("tfl", serde_json::json!(self.tfl)),
            ("flags", serde_json::json!(self.flags)),
            ("respawnWait", serde_json::json!(self.respawn_wait)),
            ("lastHealth", serde_json::json!(self.last_health)),
            (
                "lastKilledPlayer",
                serde_json::json!(self.last_killed_player),
            ),
            ("lastKilledBy", serde_json::json!(self.last_killed_by)),
            ("lastHurtClient", serde_json::json!(self.last_hurt_client)),
            ("lastHurtMod", serde_json::json!(self.last_hurt_mod)),
            ("botDeathType", serde_json::json!(self.bot_death_type)),
            ("enemyDeathType", serde_json::json!(self.enemy_death_type)),
            ("botSuicide", serde_json::json!(self.bot_suicide)),
            ("enemySuicide", serde_json::json!(self.enemy_suicide)),
            ("setupCount", serde_json::json!(self.setup_count)),
            ("mapRestart", serde_json::json!(self.map_restart)),
            ("enterGameChat", serde_json::json!(self.enter_game_chat)),
            ("numDeaths", serde_json::json!(self.num_deaths)),
            ("numKills", serde_json::json!(self.num_kills)),
            ("revengeEnemy", serde_json::json!(self.revenge_enemy)),
            ("revengeKills", serde_json::json!(self.revenge_kills)),
            ("lastFrameHealth", serde_json::json!(self.last_frame_health)),
            ("lastHitCount", serde_json::json!(self.last_hit_count)),
            ("chatTo", serde_json::json!(self.chat_to)),
            ("walker", serde_json::json!(self.walker)),
            ("ltime", serde_json::json!(self.ltime)),
            ("enterGameTime", serde_json::json!(self.enter_game_time)),
            ("ltgTime", serde_json::json!(self.ltg_time)),
            ("nbgTime", serde_json::json!(self.nbg_time)),
            ("respawnTime", serde_json::json!(self.respawn_time)),
            ("respawnChatTime", serde_json::json!(self.respawn_chat_time)),
            ("chaseTime", serde_json::json!(self.chase_time)),
            (
                "enemyVisibleTime",
                serde_json::json!(self.enemy_visible_time),
            ),
            ("checkTime", serde_json::json!(self.check_time)),
            ("standTime", serde_json::json!(self.stand_time)),
            ("lastChatTime", serde_json::json!(self.last_chat_time)),
            ("kamikazeTime", serde_json::json!(self.kamikaze_time)),
            (
                "invulnerabilityTime",
                serde_json::json!(self.invulnerability_time),
            ),
            (
                "standFindEnemyTime",
                serde_json::json!(self.stand_find_enemy_time),
            ),
            (
                "attackStrafeTime",
                serde_json::json!(self.attack_strafe_time),
            ),
            (
                "attackCrouchTime",
                serde_json::json!(self.attack_crouch_time),
            ),
            ("attackChaseTime", serde_json::json!(self.attack_chase_time)),
            ("attackJumpTime", serde_json::json!(self.attack_jump_time)),
            ("enemySightTime", serde_json::json!(self.enemy_sight_time)),
            ("enemyDeathTime", serde_json::json!(self.enemy_death_time)),
            (
                "enemyPositionTime",
                serde_json::json!(self.enemy_position_time),
            ),
            ("defendAwayTime", serde_json::json!(self.defend_away_time)),
            ("defendAwayRange", serde_json::json!(self.defend_away_range)),
            (
                "rushBaseAwayTime",
                serde_json::json!(self.rush_base_away_time),
            ),
            ("attackAwayTime", serde_json::json!(self.attack_away_time)),
            ("harvestAwayTime", serde_json::json!(self.harvest_away_time)),
            ("ctfRoamTime", serde_json::json!(self.ctf_roam_time)),
            ("killedEnemyTime", serde_json::json!(self.killed_enemy_time)),
            ("arriveTime", serde_json::json!(self.arrive_time)),
            ("lastAirTime", serde_json::json!(self.last_air_time)),
            ("teleportTime", serde_json::json!(self.teleport_time)),
            ("campTime", serde_json::json!(self.camp_time)),
            ("campRange", serde_json::json!(self.camp_range)),
            (
                "weaponChangeTime",
                serde_json::json!(self.weapon_change_time),
            ),
            (
                "fireThrottleWaitTime",
                serde_json::json!(self.fire_throttle_wait_time),
            ),
            (
                "fireThrottleShootTime",
                serde_json::json!(self.fire_throttle_shoot_time),
            ),
            ("notBlockedTime", serde_json::json!(self.not_blocked_time)),
            (
                "blockedByAvoidSpotTime",
                serde_json::json!(self.blocked_by_avoid_spot_time),
            ),
            (
                "predictObstaclesTime",
                serde_json::json!(self.predict_obstacles_time),
            ),
            (
                "predictObstaclesGoalAreaNum",
                serde_json::json!(self.predict_obstacles_goal_area_num),
            ),
            ("aimTarget", vec_json(self.aim_target)),
            ("enemyVelocity", vec_json(self.enemy_velocity)),
            ("enemyOrigin", vec_json(self.enemy_origin)),
            ("kamikazeBody", serde_json::json!(self.kamikaze_body)),
            ("numProxMines", serde_json::json!(self.num_prox_mines)),
            ("character", serde_json::json!(self.character)),
            ("ms", serde_json::json!(self.ms)),
            ("gs", serde_json::json!(self.gs)),
            ("cs", serde_json::json!(self.cs)),
            ("ws", serde_json::json!(self.ws)),
            ("enemy", serde_json::json!(self.enemy)),
            (
                "lastEnemyAreaNum",
                serde_json::json!(self.last_enemy_area_num),
            ),
            ("lastEnemyOrigin", vec_json(self.last_enemy_origin)),
            ("weaponNum", serde_json::json!(self.weapon_num)),
            ("weaponState", serde_json::json!(self.weapon_state)),
            ("viewangles", vec_json(self.viewangles)),
            ("idealViewangles", vec_json(self.ideal_viewangles)),
            ("viewangleSpeed", vec_json(self.viewangle_speed)),
            ("ltgType", serde_json::json!(self.ltg_type)),
            ("teammate", serde_json::json!(self.teammate)),
            ("decisionmaker", serde_json::json!(self.decisionmaker)),
            ("ordered", serde_json::json!(self.ordered)),
            ("orderTime", serde_json::json!(self.order_time)),
            ("ownDecisionTime", serde_json::json!(self.own_decision_time)),
            ("teamGoal", goal_json(&self.team_goal)),
            ("altRouteGoal", goal_json(&self.alt_route_goal)),
            (
                "reachedAltRouteGoalTime",
                serde_json::json!(self.reached_alt_route_goal_time),
            ),
            ("teamMessageTime", serde_json::json!(self.team_message_time)),
            ("teamGoalTime", serde_json::json!(self.team_goal_time)),
            (
                "teammateVisibleTime",
                serde_json::json!(self.teammate_visible_time),
            ),
            (
                "teamTaskPreference",
                serde_json::json!(self.team_task_preference),
            ),
            (
                "lastGoalDecisionmaker",
                serde_json::json!(self.last_goal_decisionmaker),
            ),
            (
                "lastGoalLtgType",
                serde_json::json!(self.last_goal_ltg_type),
            ),
            (
                "lastGoalTeammate",
                serde_json::json!(self.last_goal_teammate),
            ),
            ("lastGoalTeamGoal", goal_json(&self.last_goal_team_goal)),
            ("leadTeammate", serde_json::json!(self.lead_teammate)),
            ("leadTeamGoal", goal_json(&self.lead_team_goal)),
            ("leadTime", serde_json::json!(self.lead_time)),
            ("leadVisibleTime", serde_json::json!(self.lead_visible_time)),
            ("leadMessageTime", serde_json::json!(self.lead_message_time)),
            ("leadBackupTime", serde_json::json!(self.lead_backup_time)),
            ("teamLeader", serde_json::json!(self.team_leader)),
            (
                "askTeamLeaderTime",
                serde_json::json!(self.ask_team_leader_time),
            ),
            (
                "becomeTeamLeaderTime",
                serde_json::json!(self.become_team_leader_time),
            ),
            (
                "teamGiveOrdersTime",
                serde_json::json!(self.team_give_orders_time),
            ),
            (
                "lastFlagCaptureTime",
                serde_json::json!(self.last_flag_capture_time),
            ),
            ("numTeammates", serde_json::json!(self.num_teammates)),
            ("redFlagStatus", serde_json::json!(self.red_flag_status)),
            ("blueFlagStatus", serde_json::json!(self.blue_flag_status)),
            (
                "neutralFlagStatus",
                serde_json::json!(self.neutral_flag_status),
            ),
            (
                "flagStatusChanged",
                serde_json::json!(self.flag_status_changed),
            ),
            ("forceOrders", serde_json::json!(self.force_orders)),
            ("flagCarrier", serde_json::json!(self.flag_carrier)),
            ("ctfStrategy", serde_json::json!(self.ctf_strategy)),
            ("subteam", serde_json::json!(self.subteam)),
            ("formationDist", serde_json::json!(self.formation_dist)),
            (
                "formationTeammate",
                serde_json::json!(self.formation_teammate),
            ),
            ("formationAngle", serde_json::json!(self.formation_angle)),
            ("formationDir", vec_json(self.formation_dir)),
            ("formationOrigin", vec_json(self.formation_origin)),
            ("formationGoal", goal_json(&self.formation_goal)),
            ("patrolFlags", serde_json::json!(self.patrol_flags)),
        ]
        .iter()
        .cloned()
        .collect::<HashMap<&str, serde_json::Value>>();
        serde_json::json!({
            "fields": fields,
            "aiNode": ai_node_name(self.ai_node),
            "setup": self.setup.capture_save_state(),
            "inventory": self.inventory,
            "proxMines": self.prox_mines,
            "entityEventTime": self.entity_event_time,
            "settings": {
                "characterFile": self.settings.character_file,
                "skill": self.settings.skill,
                "team": self.settings.team,
            },
            "scriptedOrder": self.scripted_order.as_ref().map(|order| match order.order {
                crate::behavior::orders::BotOrder::Point { point } =>
                    serde_json::json!({ "kind": "point", "point": vec_json(point), "progress": order_progress_name(order.progress) }),
                crate::behavior::orders::BotOrder::Follow { entity } =>
                    serde_json::json!({ "kind": "follow", "entity": { "number": entity.number, "generation": entity.generation }, "progress": order_progress_name(order.progress) }),
            }),
            "activateStack": self.activate_stack,
            "activationNext": self.activate_goal_heap.iter().map(|goal| goal.next).collect::<Vec<_>>(),
            "checkpoints": waypoint_id(self.checkpoints),
            "patrolPoints": waypoint_id(self.patrol_points),
            "currentPatrolPoint": waypoint_id(self.current_patrol_point),
        })
    }

    pub fn restore_save_state(
        &mut self,
        value: &serde_json::Value,
        waypoint: &dyn Fn(Option<usize>) -> Option<usize>,
    ) -> Result<(), String> {
        let root = quake_persistence::save_value::SaveReader::with_path(value, "bot.state");
        let err = |e: quake_persistence::save_value::SaveFormatError| e.to_string();
        let fields = root.field("fields").map_err(err.clone())?;
        // Field-by-field numeric/goal restore (TS byte blob).
        let vec_read = |cell: &quake_persistence::save_value::SaveReader| -> Result<Vec3, String> {
            Ok(Vec3 {
                x: cell
                    .field("x")
                    .map_err(err.clone())?
                    .number()
                    .map_err(err.clone())? as f32,
                y: cell
                    .field("y")
                    .map_err(err.clone())?
                    .number()
                    .map_err(err.clone())? as f32,
                z: cell
                    .field("z")
                    .map_err(err.clone())?
                    .number()
                    .map_err(err.clone())? as f32,
            })
        };
        let goal_read =
            |cell: &quake_persistence::save_value::SaveReader| -> Result<BotGoalState, String> {
                Ok(BotGoalState {
                    origin: vec_read(&cell.field("origin").map_err(err.clone())?)?,
                    area: cell
                        .field("area")
                        .map_err(err.clone())?
                        .integer(i32::MIN as i64)
                        .map_err(err.clone())? as i32,
                    mins: vec_read(&cell.field("mins").map_err(err.clone())?)?,
                    maxs: vec_read(&cell.field("maxs").map_err(err.clone())?)?,
                    entity: cell
                        .field("entity")
                        .map_err(err.clone())?
                        .integer(i32::MIN as i64)
                        .map_err(err.clone())? as i32,
                    number: cell
                        .field("number")
                        .map_err(err.clone())?
                        .integer(i32::MIN as i64)
                        .map_err(err.clone())? as i32,
                    flags: cell
                        .field("flags")
                        .map_err(err.clone())?
                        .integer(i32::MIN as i64)
                        .map_err(err.clone())? as i32,
                    item_info: cell
                        .field("itemInfo")
                        .map_err(err.clone())?
                        .integer(i32::MIN as i64)
                        .map_err(err.clone())? as i32,
                })
            };
        let reader = &fields;
        let err = err;
        let vec_read = vec_read;
        let goal_read = goal_read;
        self.inuse = reader
            .field("inuse")
            .map_err(err.clone())?
            .boolean()
            .map_err(err.clone())?;
        self.bot_think_residual = reader
            .field("botThinkResidual")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.client = reader
            .field("client")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.entity_num = reader
            .field("entityNum")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.last_eflags = reader
            .field("lastEFlags")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.think_time = reader
            .field("thinkTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.origin = vec_read(&reader.field("origin").map_err(err.clone())?)?;
        self.velocity = vec_read(&reader.field("velocity").map_err(err.clone())?)?;
        self.presence_type = reader
            .field("presenceType")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.eye = vec_read(&reader.field("eye").map_err(err.clone())?)?;
        self.area_num = reader
            .field("areaNum")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.tfl = reader
            .field("tfl")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.flags = reader
            .field("flags")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.respawn_wait = reader
            .field("respawnWait")
            .map_err(err.clone())?
            .boolean()
            .map_err(err.clone())?;
        self.last_health = reader
            .field("lastHealth")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.last_killed_player = reader
            .field("lastKilledPlayer")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.last_killed_by = reader
            .field("lastKilledBy")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.last_hurt_client = reader
            .field("lastHurtClient")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.last_hurt_mod = reader
            .field("lastHurtMod")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.bot_death_type = reader
            .field("botDeathType")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.enemy_death_type = reader
            .field("enemyDeathType")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.bot_suicide = reader
            .field("botSuicide")
            .map_err(err.clone())?
            .boolean()
            .map_err(err.clone())?;
        self.enemy_suicide = reader
            .field("enemySuicide")
            .map_err(err.clone())?
            .boolean()
            .map_err(err.clone())?;
        self.setup_count = reader
            .field("setupCount")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.map_restart = reader
            .field("mapRestart")
            .map_err(err.clone())?
            .boolean()
            .map_err(err.clone())?;
        self.enter_game_chat = reader
            .field("enterGameChat")
            .map_err(err.clone())?
            .boolean()
            .map_err(err.clone())?;
        self.num_deaths = reader
            .field("numDeaths")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.num_kills = reader
            .field("numKills")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.revenge_enemy = reader
            .field("revengeEnemy")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.revenge_kills = reader
            .field("revengeKills")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.last_frame_health = reader
            .field("lastFrameHealth")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.last_hit_count = reader
            .field("lastHitCount")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.chat_to = reader
            .field("chatTo")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.walker = reader
            .field("walker")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.ltime = reader
            .field("ltime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.enter_game_time = reader
            .field("enterGameTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.ltg_time = reader
            .field("ltgTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.nbg_time = reader
            .field("nbgTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.respawn_time = reader
            .field("respawnTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.respawn_chat_time = reader
            .field("respawnChatTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.chase_time = reader
            .field("chaseTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.enemy_visible_time = reader
            .field("enemyVisibleTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.check_time = reader
            .field("checkTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.stand_time = reader
            .field("standTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.last_chat_time = reader
            .field("lastChatTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.kamikaze_time = reader
            .field("kamikazeTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.invulnerability_time = reader
            .field("invulnerabilityTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.stand_find_enemy_time = reader
            .field("standFindEnemyTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.attack_strafe_time = reader
            .field("attackStrafeTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.attack_crouch_time = reader
            .field("attackCrouchTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.attack_chase_time = reader
            .field("attackChaseTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.attack_jump_time = reader
            .field("attackJumpTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.enemy_sight_time = reader
            .field("enemySightTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.enemy_death_time = reader
            .field("enemyDeathTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.enemy_position_time = reader
            .field("enemyPositionTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.defend_away_time = reader
            .field("defendAwayTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.defend_away_range = reader
            .field("defendAwayRange")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.rush_base_away_time = reader
            .field("rushBaseAwayTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.attack_away_time = reader
            .field("attackAwayTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.harvest_away_time = reader
            .field("harvestAwayTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.ctf_roam_time = reader
            .field("ctfRoamTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.killed_enemy_time = reader
            .field("killedEnemyTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.arrive_time = reader
            .field("arriveTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.last_air_time = reader
            .field("lastAirTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.teleport_time = reader
            .field("teleportTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.camp_time = reader
            .field("campTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.camp_range = reader
            .field("campRange")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.weapon_change_time = reader
            .field("weaponChangeTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.fire_throttle_wait_time = reader
            .field("fireThrottleWaitTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.fire_throttle_shoot_time = reader
            .field("fireThrottleShootTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.not_blocked_time = reader
            .field("notBlockedTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.blocked_by_avoid_spot_time = reader
            .field("blockedByAvoidSpotTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.predict_obstacles_time = reader
            .field("predictObstaclesTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.predict_obstacles_goal_area_num = reader
            .field("predictObstaclesGoalAreaNum")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.aim_target = vec_read(&reader.field("aimTarget").map_err(err.clone())?)?;
        self.enemy_velocity = vec_read(&reader.field("enemyVelocity").map_err(err.clone())?)?;
        self.enemy_origin = vec_read(&reader.field("enemyOrigin").map_err(err.clone())?)?;
        self.kamikaze_body = reader
            .field("kamikazeBody")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.num_prox_mines = reader
            .field("numProxMines")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.character = reader
            .field("character")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.ms = reader
            .field("ms")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.gs = reader
            .field("gs")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.cs = reader
            .field("cs")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.ws = reader
            .field("ws")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.enemy = reader
            .field("enemy")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.last_enemy_area_num = reader
            .field("lastEnemyAreaNum")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.last_enemy_origin = vec_read(&reader.field("lastEnemyOrigin").map_err(err.clone())?)?;
        self.weapon_num = reader
            .field("weaponNum")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.weapon_state = reader
            .field("weaponState")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.viewangles = vec_read(&reader.field("viewangles").map_err(err.clone())?)?;
        self.ideal_viewangles = vec_read(&reader.field("idealViewangles").map_err(err.clone())?)?;
        self.viewangle_speed = vec_read(&reader.field("viewangleSpeed").map_err(err.clone())?)?;
        self.ltg_type = reader
            .field("ltgType")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.teammate = reader
            .field("teammate")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.decisionmaker = reader
            .field("decisionmaker")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.ordered = reader
            .field("ordered")
            .map_err(err.clone())?
            .boolean()
            .map_err(err.clone())?;
        self.order_time = reader
            .field("orderTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.own_decision_time = reader
            .field("ownDecisionTime")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.team_goal = goal_read(&reader.field("teamGoal").map_err(err.clone())?)?;
        self.alt_route_goal = goal_read(&reader.field("altRouteGoal").map_err(err.clone())?)?;
        self.reached_alt_route_goal_time = reader
            .field("reachedAltRouteGoalTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.team_message_time = reader
            .field("teamMessageTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.team_goal_time = reader
            .field("teamGoalTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.teammate_visible_time = reader
            .field("teammateVisibleTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.team_task_preference = reader
            .field("teamTaskPreference")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.last_goal_decisionmaker = reader
            .field("lastGoalDecisionmaker")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.last_goal_ltg_type = reader
            .field("lastGoalLtgType")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.last_goal_teammate = reader
            .field("lastGoalTeammate")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.last_goal_team_goal =
            goal_read(&reader.field("lastGoalTeamGoal").map_err(err.clone())?)?;
        self.lead_teammate = reader
            .field("leadTeammate")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.lead_team_goal = goal_read(&reader.field("leadTeamGoal").map_err(err.clone())?)?;
        self.lead_time = reader
            .field("leadTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.lead_visible_time = reader
            .field("leadVisibleTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.lead_message_time = reader
            .field("leadMessageTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.lead_backup_time = reader
            .field("leadBackupTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.team_leader = reader
            .field("teamLeader")
            .map_err(err.clone())?
            .string()
            .map_err(err.clone())?;
        self.ask_team_leader_time = reader
            .field("askTeamLeaderTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.become_team_leader_time = reader
            .field("becomeTeamLeaderTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.team_give_orders_time = reader
            .field("teamGiveOrdersTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.last_flag_capture_time = reader
            .field("lastFlagCaptureTime")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.num_teammates = reader
            .field("numTeammates")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.red_flag_status = reader
            .field("redFlagStatus")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.blue_flag_status = reader
            .field("blueFlagStatus")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.neutral_flag_status = reader
            .field("neutralFlagStatus")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.flag_status_changed = reader
            .field("flagStatusChanged")
            .map_err(err.clone())?
            .boolean()
            .map_err(err.clone())?;
        self.force_orders = reader
            .field("forceOrders")
            .map_err(err.clone())?
            .boolean()
            .map_err(err.clone())?;
        self.flag_carrier = reader
            .field("flagCarrier")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.ctf_strategy = reader
            .field("ctfStrategy")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.subteam = reader
            .field("subteam")
            .map_err(err.clone())?
            .string()
            .map_err(err.clone())?;
        self.formation_dist = reader
            .field("formationDist")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.formation_teammate = reader
            .field("formationTeammate")
            .map_err(err.clone())?
            .string()
            .map_err(err.clone())?;
        self.formation_angle = reader
            .field("formationAngle")
            .map_err(err.clone())?
            .number()
            .map_err(err.clone())?;
        self.formation_dir = vec_read(&reader.field("formationDir").map_err(err.clone())?)?;
        self.formation_origin = vec_read(&reader.field("formationOrigin").map_err(err.clone())?)?;
        self.formation_goal = goal_read(&reader.field("formationGoal").map_err(err.clone())?)?;
        self.patrol_flags = reader
            .field("patrolFlags")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        // Arrays: strict extents.
        let read_ints = |cell: &quake_persistence::save_value::SaveReader,
                         len: usize|
         -> Result<Vec<i32>, String> {
            let values = cell
                .list(|entry| entry.integer(i32::MIN as i64))
                .map_err(err.clone())?;
            if values.len() != len {
                return Err("bot.state: incorrect array extent".to_string());
            }
            Ok(values.into_iter().map(|v| v as i32).collect())
        };
        self.inventory = read_ints(&root.field("inventory").map_err(err.clone())?, MAX_ITEMS)?;
        self.prox_mines = read_ints(
            &root.field("proxMines").map_err(err.clone())?,
            super::ai_definitions::MAX_PROXMINES,
        )?;
        self.entity_event_time = read_ints(
            &root.field("entityEventTime").map_err(err.clone())?,
            MAX_GENTITIES,
        )?;
        self.settings = {
            let cell = root.field("settings").map_err(err.clone())?;
            BotSettings {
                character_file: cell
                    .field("characterFile")
                    .map_err(err.clone())?
                    .string()
                    .map_err(err.clone())?,
                skill: cell
                    .field("skill")
                    .map_err(err.clone())?
                    .integer(i32::MIN as i64)
                    .map_err(err.clone())? as i32,
                team: cell
                    .field("team")
                    .map_err(err.clone())?
                    .string()
                    .map_err(err.clone())?,
            }
        };
        self.ai_node = match root
            .field("aiNode")
            .map_err(err.clone())?
            .nullable(|cell| cell.string())
            .map_err(err.clone())?
        {
            None => None,
            Some(name) => Some(
                ai_node_from_name(&name).ok_or_else(|| "bot.state: unknown ai node".to_string())?,
            ),
        };
        self.setup = BotSetupProgress::restore_save_state(
            root.field("setup")
                .map_err(err.clone())?
                .raw()
                .ok_or_else(|| "bot.state: missing setup".to_string())?,
        )?;
        self.scripted_order = match root
            .field("scriptedOrder")
            .map_err(err.clone())?
            .nullable(|entry| {
                entry
                    .raw()
                    .cloned()
                    .ok_or_else(|| quake_persistence::save_value::SaveFormatError {
                        path: "bot.state.scriptedOrder".to_string(),
                        message: "missing order".to_string(),
                    })
            })
            .map_err(err.clone())?
        {
            None => None,
            Some(value) => Some(parse_scripted_order(&value)?),
        };
        self.activate_stack = root
            .field("activateStack")
            .map_err(err.clone())?
            .nullable(|cell| cell.integer(0))
            .map_err(err.clone())?
            .map(|id| id as usize);
        let next = root
            .field("activationNext")
            .map_err(err.clone())?
            .list(|cell| cell.nullable(|id| id.integer(0)))
            .map_err(err.clone())?;
        if next.len() != self.activate_goal_heap.len() {
            return Err("bot.state: incorrect activation heap extent".to_string());
        }
        for (index, link) in next.into_iter().enumerate() {
            self.activate_goal_heap[index].next = link.map(|id| id as usize);
        }
        self.checkpoints = waypoint(
            root.field("checkpoints")
                .map_err(err.clone())?
                .nullable(|cell| cell.integer(0))
                .map_err(err.clone())?
                .map(|id| id as usize),
        );
        self.patrol_points = waypoint(
            root.field("patrolPoints")
                .map_err(err.clone())?
                .nullable(|cell| cell.integer(0))
                .map_err(err.clone())?
                .map(|id| id as usize),
        );
        self.current_patrol_point = waypoint(
            root.field("currentPatrolPoint")
                .map_err(err.clone())?
                .nullable(|cell| cell.integer(0))
                .map_err(err.clone())?
                .map(|id| id as usize),
        );
        Ok(())
    }
}

fn order_progress_from_name(name: &str) -> Option<crate::behavior::orders::BotOrderProgress> {
    match name {
        "in-progress" => Some(crate::behavior::orders::BotOrderProgress::InProgress),
        "success" => Some(crate::behavior::orders::BotOrderProgress::Success),
        "error" => Some(crate::behavior::orders::BotOrderProgress::Error),
        _ => None,
    }
}

fn parse_scripted_order(
    value: &serde_json::Value,
) -> Result<crate::behavior::orders::BotOrderState, String> {
    use crate::behavior::orders::{BotOrder, BotOrderEntity, BotOrderState};
    let bad = || "bot.state: invalid scripted order".to_string();
    let kind = value.get("kind").and_then(|v| v.as_str()).ok_or_else(bad)?;
    let progress = order_progress_from_name(
        value
            .get("progress")
            .and_then(|v| v.as_str())
            .ok_or_else(bad)?,
    )
    .ok_or_else(bad)?;
    let order = match kind {
        "point" => {
            let point = value.get("point").ok_or_else(bad)?;
            BotOrder::Point {
                point: Vec3 {
                    x: point.get("x").and_then(|v| v.as_f64()).ok_or_else(bad)? as f32,
                    y: point.get("y").and_then(|v| v.as_f64()).ok_or_else(bad)? as f32,
                    z: point.get("z").and_then(|v| v.as_f64()).ok_or_else(bad)? as f32,
                },
            }
        }
        "follow" => {
            let entity = value.get("entity").ok_or_else(bad)?;
            BotOrder::Follow {
                entity: BotOrderEntity {
                    number: entity
                        .get("number")
                        .and_then(|v| v.as_i64())
                        .ok_or_else(bad)? as i32,
                    generation: entity
                        .get("generation")
                        .and_then(|v| v.as_i64())
                        .ok_or_else(bad)?,
                },
            }
        }
        _ => return Err(bad()),
    };
    Ok(BotOrderState { order, progress })
}

fn order_progress_name(progress: crate::behavior::orders::BotOrderProgress) -> &'static str {
    match progress {
        crate::behavior::orders::BotOrderProgress::InProgress => "in-progress",
        crate::behavior::orders::BotOrderProgress::Success => "success",
        crate::behavior::orders::BotOrderProgress::Error => "error",
    }
}

#[cfg(test)]
mod tests;
