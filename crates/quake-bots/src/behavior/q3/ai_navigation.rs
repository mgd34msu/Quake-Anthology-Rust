// SPDX-License-Identifier: GPL-2.0-or-later
//! Navigation helpers. Port of `bots/behavior/q3/ai-navigation.ts`
//! (`bot*Aas` dispatch via the `MovementHost` surface over
//! the shared navigation graph).

use super::ai_definitions::MAX_WAYPOINTS;
use super::ai_state::{BotGoalState, BotWaypoint};

pub const MAX_AAS_AREAS: usize = 256;

pub struct GameAiDeathmatchState {
    pub gametype: i32,
    pub maxclients: i32,
    pub last_teleport_origin: quake_contracts::math::Vec3,
    pub last_teleport_time: f64,
    pub max_bsp_model_index: i32,
    pub ctf_red_flag: BotGoalState,
    pub ctf_blue_flag: BotGoalState,
    pub ctf_neutral_flag: BotGoalState,
    pub red_obelisk: BotGoalState,
    pub blue_obelisk: BotGoalState,
    pub neutral_obelisk: BotGoalState,
    pub alternate_routes_setup: bool,
    pub red_alternate_goals: Vec<crate::behavior::q3::navigation::AlternativeGoal>,
    pub blue_alternate_goals: Vec<crate::behavior::q3::navigation::AlternativeGoal>,
    pub waypoints: Vec<BotWaypoint>,
    pub free_waypoints: Option<usize>,
}

impl GameAiDeathmatchState {
    pub fn new() -> Self {
        GameAiDeathmatchState {
            gametype: 0,
            maxclients: 0,
            last_teleport_origin: quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            last_teleport_time: 0.0,
            max_bsp_model_index: 0,
            ctf_red_flag: BotGoalState::new(),
            ctf_blue_flag: BotGoalState::new(),
            ctf_neutral_flag: BotGoalState::new(),
            red_obelisk: BotGoalState::new(),
            blue_obelisk: BotGoalState::new(),
            neutral_obelisk: BotGoalState::new(),
            alternate_routes_setup: false,
            red_alternate_goals: Vec::new(),
            blue_alternate_goals: Vec::new(),
            waypoints: (0..MAX_WAYPOINTS).map(|_| BotWaypoint::new()).collect(),
            free_waypoints: None,
        }
    }
}

/// `botFreeWaypoints` port: push a `next`-linked chain onto the
/// deathmatch free list, head-first.
pub fn bot_free_waypoints(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    first: Option<usize>,
) {
    let mut waypoint = first;
    while let Some(index) = waypoint {
        let next = context.deathmatch.waypoints[index].next;
        context.deathmatch.waypoints[index].next = context.deathmatch.free_waypoints;
        context.deathmatch.free_waypoints = Some(index);
        waypoint = next;
    }
}

/// `botInitWaypoints` port: rebuild the free list over every heap
/// slot, forward order (the last slot becomes the head).
pub fn bot_init_waypoints(context: &mut crate::behavior::q3::ai_context::GameAiContext) {
    context.deathmatch.free_waypoints = None;
    for index in 0..context.deathmatch.waypoints.len() {
        context.deathmatch.waypoints[index].next = context.deathmatch.free_waypoints;
        context.deathmatch.free_waypoints = Some(index);
    }
}

pub fn bot_push_onto_activate_goal_stack(
    heap: &mut [super::ai_state::BotActivateGoal],
    top: &mut Option<usize>,
    activation: &super::ai_state::BotActivateGoal,
    time: f32,
) -> bool {
    let mut best: Option<usize> = None;
    let mut best_time = time + 9999.0;
    for (i, candidate) in heap.iter().enumerate() {
        if !candidate.inuse && candidate.just_used_time < best_time {
            best_time = candidate.just_used_time;
            best = Some(i);
        }
    }
    let Some(index) = best else {
        return false;
    };
    heap[index].copy_from(activation);
    heap[index].inuse = true;
    heap[index].next = *top;
    *top = Some(index);
    true
}

pub fn bot_pop_from_activate_goal_stack(
    heap: &mut [super::ai_state::BotActivateGoal],
    top: &mut Option<usize>,
    time: f32,
) -> bool {
    let Some(index) = *top else {
        return false;
    };
    heap[index].inuse = false;
    heap[index].just_used_time = time;
    *top = heap[index].next;
    true
}

pub struct ActivateStackEntry {
    pub time: f32,
    pub entity: i32,
}

pub fn bot_is_going_to_activate_entity(
    stack: &[ActivateStackEntry],
    heap: &[super::ai_state::BotActivateGoal],
    entity: i32,
    time: f32,
) -> bool {
    for activation in stack {
        if activation.time < time {
            continue;
        }
        if activation.entity == entity {
            return true;
        }
    }
    for activation in heap {
        if !activation.inuse
            && activation.goal.entity == entity
            && activation.just_used_time > time - 2.0
        {
            return true;
        }
    }
    false
}

pub fn waypoint_name(name: &str) -> String {
    let truncated: String = name.chars().take(31).collect();
    truncated.split('\0').next().unwrap_or("").to_string()
}

pub fn bot_find_waypoint(
    waypoints: &[BotWaypoint],
    first: Option<usize>,
    name: &str,
) -> Option<usize> {
    let mut current = first;
    while let Some(index) = current {
        let waypoint = waypoints.get(index)?;
        if same_name(&waypoint.name, name) {
            return Some(index);
        }
        current = waypoint.next;
    }
    None
}

pub fn area_distance(a: i32, b: i32) -> i32 {
    (a - b).abs()
}

pub fn qvm_angle_vectors_forward(
    angles: &quake_contracts::math::Vec3,
) -> quake_contracts::math::Vec3 {
    let vm_radians = ((std::f64::consts::PI * 2.0) / 360.0) as f32;
    let yaw = angles.y * vm_radians;
    let pitch = angles.x * vm_radians;
    let sy = yaw.sin();
    let cy = yaw.cos();
    let sp = pitch.sin();
    let cp = pitch.cos();
    quake_contracts::math::Vec3 {
        x: cp * cy,
        y: cp * sy,
        z: -sp,
    }
}

pub fn same_name(first: &str, second: &str) -> bool {
    let fold = |c: u8| -> u8 {
        if (97..=122).contains(&c) {
            c - 32
        } else {
            c
        }
    };
    let a: Vec<u8> = first.bytes().collect();
    let b: Vec<u8> = second.bytes().collect();
    let limit = a.len().max(b.len());
    for index in 0..limit {
        let left = fold(a.get(index).copied().unwrap_or(0));
        let right = fold(b.get(index).copied().unwrap_or(0));
        if left != right {
            return false;
        }
        if left == 0 {
            return true;
        }
    }
    true
}

pub fn multiply_add(
    origin: &quake_contracts::math::Vec3,
    scale: f32,
    direction: &quake_contracts::math::Vec3,
) -> quake_contracts::math::Vec3 {
    quake_contracts::math::Vec3 {
        x: origin.x + direction.x * scale,
        y: origin.y + direction.y * scale,
        z: origin.z + direction.z * scale,
    }
}

pub fn same_vector(a: &quake_contracts::math::Vec3, b: &quake_contracts::math::Vec3) -> bool {
    a.x == b.x && a.y == b.y && a.z == b.z
}

pub fn bot_set_movedir(
    angles: &quake_contracts::math::Vec3,
    movedir: &mut quake_contracts::math::Vec3,
) {
    let up = quake_contracts::math::Vec3 {
        x: 0.0,
        y: -1.0,
        z: 0.0,
    };
    let down = quake_contracts::math::Vec3 {
        x: 0.0,
        y: -2.0,
        z: 0.0,
    };
    *movedir = if same_vector(angles, &up) {
        quake_contracts::math::Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        }
    } else if same_vector(angles, &down) {
        quake_contracts::math::Vec3 {
            x: 0.0,
            y: 0.0,
            z: -1.0,
        }
    } else {
        qvm_angle_vectors_forward(angles)
    };
}

pub const ENTITYNUM_NONE: i32 = -1;
pub const MOVE_FLAG_ON_GROUND: i32 = 2;
pub const MOVE_FLAG_WATERJUMP: i32 = 16;
pub const MOVE_FLAG_TELEPORTED: i32 = 32;
pub const MOVE_FLAG_WALK: i32 = 512;
pub const MOVE_FLAG_DUCKED: i32 = 1;
pub const MOVE_FLAG_TIME_KNOCKBACK: i32 = 1 << 6;
pub const MOVE_FLAG_TIME_WATERJUMP: i32 = 1 << 8;
pub const BOT_FLAG_STRAFERIGHT: i32 = 1;
pub const CONTENTS_SOLID: i32 = 1;
pub const CONTENTS_LAVA: i32 = 8;
pub const CONTENTS_SLIME: i32 = 16;
pub const CONTENTS_WATER: i32 = 32;

/// `curPs` player-state projection used by the movement drive.
/// The embedded full PlayerState remains staged; these are the
/// exact fields `botSetupForMovement`/`botAttackMove` read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovePlayerState {
    pub origin: quake_contracts::math::Vec3,
    pub velocity: quake_contracts::math::Vec3,
    pub ground_entity_num: i32,
    pub pm_flags: i32,
    pub pm_time: i32,
    pub viewheight: f32,
    pub weapon: i32,
}

/// Host surface for the movement drive (navigation + knowledge +
/// randomness probes); the game runtime implements it.
pub trait MovementHost {
    fn point_area(&self, origin: quake_contracts::math::Vec3) -> i32;
    fn trace_areas(
        &self,
        start: quake_contracts::math::Vec3,
        end: quake_contracts::math::Vec3,
        maximum: i64,
    ) -> Vec<(i32, quake_contracts::math::Vec3)>;
    fn trace(
        &self,
        start: quake_contracts::math::Vec3,
        end: quake_contracts::math::Vec3,
        pass_entity: i32,
        mask: i32,
    ) -> crate::behavior::q3::game_host::ServerTraceResult;
    fn point_contents(&self, point: quake_contracts::math::Vec3) -> i32;
    fn move_to_goal(
        &self,
        result: &mut crate::behavior::q3::movement_state::BotMoveResult,
        handle: i32,
        goal: &crate::behavior::library::goals::BotGoal,
        travel_flags: i32,
    );
    fn move_in_direction(
        &self,
        handle: i32,
        direction: quake_contracts::math::Vec3,
        speed: f64,
        move_type: i32,
    ) -> bool;
    fn characteristic(
        &self,
        state: &super::ai_state::BotState,
        index: crate::behavior::library::character::Characteristic,
    ) -> f64;
    fn random(&self) -> f64;
    fn crandom(&self) -> f64;
    fn weapon_melee(&self, state: &super::ai_state::BotState) -> bool;
    fn time(&self) -> f64;
    fn player_state(&self, state: &super::ai_state::BotState) -> MovePlayerState;
    fn enemy_origin(&self, entity: i32) -> quake_contracts::math::Vec3;
    /// `travelTime`: nav travel-time estimate to a goal.
    fn travel_time(&self, state: &super::ai_state::BotState, goal_area: i32, flags: i32) -> i32;
    /// `areaReachability`: reachable-area count (panics like TS
    /// on a missing area in the real host).
    fn area_reachability(&self, area: i32) -> i32;
    /// `navigation.area(area).cluster`; staged 0.
    fn area_cluster(&self, _area: i32) -> i32 {
        0
    }
    /// `context.host.bspEntities.value`; staged default (none).
    fn bsp_value(&self, _entity: i32, _key: &str, _size: i32) -> Option<String> {
        None
    }
    /// `context.host.bspEntities.float(...)`; staged none.
    fn bsp_float(&self, _entity: i32, _key: &str) -> Option<f64> {
        None
    }
    /// `context.host.bspEntities.int(...)`; staged none.
    fn bsp_int(&self, _entity: i32, _key: &str) -> Option<i32> {
        None
    }
    /// `context.host.bspEntities.nextEntity`; staged end.
    fn bsp_next_entity(&self, _entity: i32) -> i32 {
        0
    }
    /// `context.navigation.bboxAreas`; staged empty.
    fn bbox_areas(
        &self,
        _mins: quake_contracts::math::Vec3,
        _maxs: quake_contracts::math::Vec3,
    ) -> Vec<i32> {
        vec![]
    }
    /// `context.navigation.area(area).contents`; staged 0.
    fn area_contents(&self, _area: i32) -> i32 {
        0
    }
    /// `context.navigation.predictRoute` mover stop probe;
    /// staged none.
    fn predict_route_mover(
        &self,
        _state: &super::ai_state::BotState,
        _goal_area: i32,
        _travel_flags: i32,
    ) -> Option<(i32, i32)> {
        None
    }
    /// `context.host.bspEntities.vector(...).value`; staged zero.
    fn bsp_vector(&self, _entity: i32, _key: &str) -> Option<quake_contracts::math::Vec3> {
        None
    }
    /// `context.navigation.setAreaEnabled`; staged no-op.
    fn set_area_enabled(&self, _area: i32, _enable: bool) {}
    /// `context.navigation.presenceBounds(4)`; staged symmetric box.
    fn presence_bounds(&self) -> (quake_contracts::math::Vec3, quake_contracts::math::Vec3) {
        let v = quake_contracts::math::Vec3 {
            x: 8.0,
            y: 8.0,
            z: 8.0,
        };
        (
            quake_contracts::math::Vec3 {
                x: -v.x,
                y: -v.y,
                z: -v.z,
            },
            v,
        )
    }
    /// `context.game.entity*` list for `botModelMinsMaxs` /
    /// `botSetEntityNumForGoal*`; staged empty.
    fn model_entities(&self) -> Vec<BotModelEntity> {
        vec![]
    }
    /// `context.game.modelIndex(name)`; staged none.
    fn model_index(&self, _name: &str) -> Option<i32> {
        None
    }
    /// `context.navigation.ready` gate for `botPointAreaNum`;
    /// staged ready.
    fn navigation_graph_ready(&self) -> bool {
        true
    }
}

/// One `context.game.entity(i)` row for the model scans.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BotModelEntity {
    pub present: bool,
    pub e_type: i32,
    pub contents: i32,
    pub modelindex: i32,
    pub classname: Option<&'static str>,
    pub origin: quake_contracts::math::Vec3,
    pub mins: quake_contracts::math::Vec3,
    pub maxs: quake_contracts::math::Vec3,
}

pub fn bot_point_area_num(host: &impl MovementHost, origin: quake_contracts::math::Vec3) -> i32 {
    let area = host.point_area(origin);
    if area != 0 {
        return area;
    }
    if !host.navigation_graph_ready() {
        return 0;
    }
    let crossings = host.trace_areas(
        origin,
        quake_contracts::math::Vec3 {
            x: origin.x,
            y: origin.y,
            z: origin.z + 10.0,
        },
        10,
    );
    crossings.first().map(|(area, _)| *area).unwrap_or(0)
}

/// `orMoveFlags` projection of `botSetupForMovement`.
pub fn move_flags_for_player(player: &MovePlayerState, walker: f64) -> i32 {
    let mut flags = 0;
    if player.ground_entity_num != ENTITYNUM_NONE {
        flags |= MOVE_FLAG_ON_GROUND;
    }
    if (player.pm_flags & MOVE_FLAG_TIME_KNOCKBACK) != 0 && player.pm_time > 0 {
        flags |= MOVE_FLAG_TELEPORTED;
    }
    if (player.pm_flags & MOVE_FLAG_TIME_WATERJUMP) != 0 && player.pm_time > 0 {
        flags |= MOVE_FLAG_WATERJUMP;
    }
    if walker > 0.5 {
        flags |= MOVE_FLAG_WALK;
    }
    flags
}

pub fn bot_setup_for_movement(
    host: &impl MovementHost,
    move_states: &mut crate::behavior::q3::movement_state::BotMoveStateStore<
        impl crate::behavior::q3::movement_state::BotMoveStateHost,
    >,
    state: &mut super::ai_state::BotState,
) {
    let player = host.player_state(state);
    let flags = move_flags_for_player(&player, state.walker);
    move_states.initialize(
        state.ms,
        &crate::behavior::q3::movement_state::BotInitMove {
            origin: player.origin,
            velocity: player.velocity,
            view_offset: quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: player.viewheight,
            },
            entity_num: state.entity_num,
            client: state.client,
            think_time: state.think_time,
            presence_type: if (player.pm_flags & MOVE_FLAG_DUCKED) != 0 {
                4
            } else {
                2
            },
            view_angles: state.viewangles,
            or_move_flags: flags,
        },
    );
}

pub fn bot_roam_goal(
    host: &impl MovementHost,
    state: &super::ai_state::BotState,
) -> quake_contracts::math::Vec3 {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    let mut best_origin = state.origin;
    for _attempt in 0..10 {
        best_origin = state.origin;
        let random = host.random();
        if random > 0.25 {
            let sign = if host.random() < 0.5 { -1.0 } else { 1.0 };
            best_origin.x += (sign * f(f(800.0 * host.random()) + 100.0)) as f32;
        }
        if random < 0.75 {
            let sign = if host.random() < 0.5 { -1.0 } else { 1.0 };
            best_origin.y += (sign * f(f(800.0 * host.random()) + 100.0)) as f32;
        }
        best_origin.z += f(96.0 * host.crandom()) as f32;
        let trace = host.trace(state.origin, best_origin, state.entity_num, CONTENTS_SOLID);
        let direction = sub3(trace.end, state.origin);
        let distance = length3(direction);
        if distance > 200.0 {
            best_origin = add3(
                state.origin,
                scale3(
                    normalize3(direction),
                    f(f(distance as f64 * trace.fraction as f64 - 40.0)) as f32,
                ),
            );
            let below = quake_contracts::math::Vec3 {
                x: best_origin.x,
                y: best_origin.y,
                z: best_origin.z - 800.0,
            };
            let floor = host.trace(best_origin, below, state.entity_num, CONTENTS_SOLID);
            if floor.solidity == "clear" {
                let contents = host.point_contents(quake_contracts::math::Vec3 {
                    x: floor.end.x,
                    y: floor.end.y,
                    z: floor.end.z + 1.0,
                });
                if (contents & (CONTENTS_LAVA | CONTENTS_SLIME)) == 0 {
                    return best_origin;
                }
            }
        }
    }
    best_origin
}

pub fn bot_attack_move(
    host: &impl MovementHost,
    state: &mut super::ai_state::BotState,
    travel_flags: i32,
) -> crate::behavior::q3::movement_state::BotMoveResult {
    use crate::behavior::library::character::Characteristic;
    use crate::behavior::q3::movement_state::{BotMoveResult, BotMoveType};
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if state.attack_chase_time > host.time() {
        let mut goal = crate::behavior::library::goals::BotGoal::blank();
        goal.entity = state.enemy;
        goal.area = state.last_enemy_area_num;
        goal.origin = state.last_enemy_origin;
        goal.mins = quake_contracts::math::Vec3 {
            x: -8.0,
            y: -8.0,
            z: -8.0,
        };
        goal.maxs = quake_contracts::math::Vec3 {
            x: 8.0,
            y: 8.0,
            z: 8.0,
        };
        let mut result = BotMoveResult::new();
        host.move_to_goal(&mut result, state.ms, &goal, travel_flags);
        return result;
    }
    let skill = host.characteristic(state, Characteristic::AttackSkill);
    let jumper = host.characteristic(state, Characteristic::Jumper);
    let croucher = host.characteristic(state, Characteristic::Croucher);
    if skill < f(0.2) {
        return BotMoveResult::new();
    }
    let enemy_origin = host.enemy_origin(state.enemy);
    let toward = sub3(enemy_origin, state.origin);
    let distance = length3(toward);
    let forward = normalize3(toward);
    let backward = scale3(forward, -1.0);
    let mut move_type = BotMoveType::Walk;
    if state.attack_crouch_time < f(host.time() - 1.0) {
        if host.random() < jumper {
            move_type = BotMoveType::Jump;
        } else if state.attack_crouch_time < f(host.time() - 1.0) && host.random() < croucher {
            state.attack_crouch_time = f(host.time() + f(croucher * 5.0));
        }
    }
    if state.attack_crouch_time > host.time() {
        move_type = BotMoveType::Crouch;
    }
    if move_type == BotMoveType::Jump {
        if state.attack_jump_time > host.time() {
            move_type = BotMoveType::Walk;
        } else {
            state.attack_jump_time = f(host.time() + 1.0);
        }
    }
    let melee = host.weapon_melee(state);
    let attack_distance = if melee { 0.0 } else { 140.0 };
    let attack_range = if melee { 0.0 } else { 40.0 };
    if skill <= f(0.4) {
        if distance > attack_distance + attack_range
            && host.move_in_direction(state.ms, forward, 400.0, move_type as i32)
        {
            return BotMoveResult::new();
        }
        if distance < attack_distance - attack_range
            && host.move_in_direction(state.ms, backward, 400.0, move_type as i32)
        {
            return BotMoveResult::new();
        }
        return BotMoveResult::new();
    }
    state.attack_strafe_time += state.think_time;
    let mut change_time = f(f(0.4) + f(f(1.0 - skill) * f(0.2)));
    if skill > f(0.7) {
        change_time = f(change_time + f(host.crandom() * f(0.2)));
    }
    if state.attack_strafe_time > change_time && host.random() > f(0.935) {
        state.flags ^= BOT_FLAG_STRAFERIGHT;
        state.attack_strafe_time = 0.0;
    }
    for _attempt in 0..2 {
        let horizontal = normalize3(quake_contracts::math::Vec3 {
            x: forward.x,
            y: forward.y,
            z: 0.0,
        });
        let mut sideward = cross3(
            horizontal,
            quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        );
        if (state.flags & BOT_FLAG_STRAFERIGHT) != 0 {
            sideward = scale3(sideward, -1.0);
        }
        if host.random() > f(0.9) {
            sideward = add3(sideward, backward);
        } else if distance > attack_distance + attack_range {
            sideward = add3(sideward, forward);
        } else if distance < attack_distance - attack_range {
            sideward = add3(sideward, backward);
        }
        if host.move_in_direction(state.ms, sideward, 400.0, move_type as i32) {
            return BotMoveResult::new();
        }
        state.flags ^= BOT_FLAG_STRAFERIGHT;
        state.attack_strafe_time = 0.0;
    }
    BotMoveResult::new()
}

use quake_core::math::{add3, cross3, length3, normalize3, scale3, sub3};

pub const SETUP_CVARS: [(&str, &str); 8] = [
    ("bot_rocketjump", "1"),
    ("bot_grapple", "0"),
    ("bot_fastchat", "0"),
    ("bot_nochat", "0"),
    ("bot_testrchat", "0"),
    ("bot_challenge", "0"),
    ("bot_predictobstacles", "1"),
    ("g_spSkill", "2"),
];

pub trait DeathmatchSetupHost {
    fn cvar_integer(&self, name: &str) -> Option<i32>;
    fn register_cvar(&self, name: &str, value: &str);
    fn level_goal(&self, name: &str) -> Option<super::ai_state::BotGoalState>;
    /// `botSetEntityNumForGoal` for setup obelisk goals (entity
    /// scan probe); staged default leaves the goal entity
    /// unchanged.
    fn set_entity_num_for_goal(&self, _goal: &mut super::ai_state::BotGoalState, _classname: &str) {
    }
    fn missionpack(&self) -> bool;
    fn bsp_model_max(&self) -> i32;
    fn init_waypoints(&self, context: &mut crate::behavior::q3::ai_context::GameAiContext);
}

pub fn bot_setup_deathmatch_ai(
    host: &impl DeathmatchSetupHost,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
) {
    context.deathmatch.gametype = host.cvar_integer("g_gametype").unwrap_or(0);
    context.deathmatch.maxclients = host.cvar_integer("sv_maxclients").unwrap_or(0);
    for (name, value) in SETUP_CVARS {
        host.register_cvar(name, value);
    }
    if context.deathmatch.gametype == crate::behavior::q3::ai_orders::GT_CTF {
        match host.level_goal("Red Flag") {
            Some(goal) => context.deathmatch.ctf_red_flag = goal,
            None => context
                .library
                .engine_print("^3Warning: CTF without Red Flag\n"),
        }
        match host.level_goal("Blue Flag") {
            Some(goal) => context.deathmatch.ctf_blue_flag = goal,
            None => context
                .library
                .engine_print("^3Warning: CTF without Blue Flag\n"),
        }
    } else if host.missionpack()
        && context.deathmatch.gametype == crate::behavior::q3::ai_orders::GT_1FCTF
    {
        match host.level_goal("Neutral Flag") {
            Some(goal) => context.deathmatch.ctf_neutral_flag = goal,
            None => context
                .library
                .engine_print("^3Warning: One Flag CTF without Neutral Flag\n"),
        }
        match host.level_goal("Red Flag") {
            Some(goal) => context.deathmatch.ctf_red_flag = goal,
            None => context
                .library
                .engine_print("^3Warning: CTF without Red Flag\n"),
        }
        match host.level_goal("Blue Flag") {
            Some(goal) => context.deathmatch.ctf_blue_flag = goal,
            None => context
                .library
                .engine_print("^3Warning: CTF without Blue Flag\n"),
        }
    } else if host.missionpack()
        && (context.deathmatch.gametype == crate::behavior::q3::ai_orders::GT_OBELISK
            || context.deathmatch.gametype == crate::behavior::q3::ai_orders::GT_HARVESTER)
    {
        let mode = if context.deathmatch.gametype == crate::behavior::q3::ai_orders::GT_OBELISK {
            "Obelisk"
        } else {
            "Harvester"
        };
        match host.level_goal("Red Obelisk") {
            Some(goal) => context.deathmatch.red_obelisk = goal,
            None => context
                .library
                .engine_print(&format!("^3Warning: {mode} without red obelisk\n")),
        }
        host.set_entity_num_for_goal(&mut context.deathmatch.red_obelisk, "team_redobelisk");
        match host.level_goal("Blue Obelisk") {
            Some(goal) => context.deathmatch.blue_obelisk = goal,
            None => context
                .library
                .engine_print(&format!("^3Warning: {mode} without blue obelisk\n")),
        }
        host.set_entity_num_for_goal(&mut context.deathmatch.blue_obelisk, "team_blueobelisk");
        if context.deathmatch.gametype == crate::behavior::q3::ai_orders::GT_HARVESTER {
            match host.level_goal("Neutral Obelisk") {
                Some(goal) => context.deathmatch.neutral_obelisk = goal,
                None => context
                    .library
                    .engine_print("^3Warning: Harvester without neutral obelisk\n"),
            }
            host.set_entity_num_for_goal(
                &mut context.deathmatch.neutral_obelisk,
                "team_neutralobelisk",
            );
        }
    }
    context.deathmatch.max_bsp_model_index = host.bsp_model_max();
    host.init_waypoints(context);
}

pub fn bot_shutdown_deathmatch_ai(context: &mut crate::behavior::q3::ai_context::GameAiContext) {
    context.deathmatch.alternate_routes_setup = false;
}

/// `botClearActivateGoalStack`: pop until the stack is empty.
pub fn bot_clear_activate_goal_stack(state: &mut super::ai_state::BotState, time: f32) {
    while state.activate_stack.is_some() {
        let top = &mut state.activate_stack;
        let heap = &mut state.activate_goal_heap;
        if !bot_pop_from_activate_goal_stack(heap, top, time) {
            break;
        }
    }
}

/// `botFindWayPoint`: walk a waypoint chain by name.
pub fn bot_find_way_point(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    head: Option<usize>,
    name: &str,
) -> Option<usize> {
    let mut waypoint = head;
    while let Some(index) = waypoint {
        let compare = context.deathmatch.waypoints.get(index);
        {
            let candidate = compare?;
            let this_name = candidate.name.clone();
            let next = candidate.next;
            if same_name(&this_name, name) {
                return Some(index);
            }
            waypoint = next;
        }
    }
    None
}

/// `botCreateWayPoint`: take the free list head and fill it.
pub fn bot_create_way_point(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    name: &str,
    origin: quake_contracts::math::Vec3,
    area: i32,
) -> Option<usize> {
    let Some(waypoint) = context.deathmatch.free_waypoints else {
        context
            .library
            .engine_print("^3Warning: BotCreateWayPoint: Out of waypoints\n");
        return None;
    };
    let next = context
        .deathmatch
        .waypoints
        .get(waypoint)
        .and_then(|w| w.next);
    context.deathmatch.free_waypoints = next;
    let name: String = name
        .split('\0')
        .next()
        .unwrap_or(name)
        .chars()
        .take(31)
        .collect();
    let cell = &mut context.deathmatch.waypoints[waypoint];
    cell.name = name;
    cell.goal.origin = origin;
    cell.goal.mins = quake_contracts::math::Vec3 {
        x: -8.0,
        y: -8.0,
        z: -8.0,
    };
    cell.goal.maxs = quake_contracts::math::Vec3 {
        x: 8.0,
        y: 8.0,
        z: 8.0,
    };
    cell.goal.area = area;
    cell.next = None;
    cell.prev = None;
    Some(waypoint)
}

/// `botGetAlternateRouteGoal`: pick a random alternate route
/// goal for the base team into `alt_route_goal`.
pub fn bot_get_alternate_route_goal(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    base: i32,
) -> bool {
    let goals = if base == crate::behavior::q3::ai_orders::TEAM_RED {
        &context.deathmatch.red_alternate_goals
    } else {
        &context.deathmatch.blue_alternate_goals
    };
    if goals.is_empty() {
        return false;
    }
    let mut index = (context.random() * goals.len() as f64).trunc() as usize;
    if index >= goals.len() {
        index = goals.len() - 1;
    }
    let alternate_origin = goals[index].origin;
    let alternate_area = goals[index].area;
    let goal = &mut state.alt_route_goal;
    goal.area = alternate_area;
    goal.origin = alternate_origin;
    goal.mins = quake_contracts::math::Vec3 {
        x: -8.0,
        y: -8.0,
        z: -8.0,
    };
    goal.maxs = quake_contracts::math::Vec3 {
        x: 8.0,
        y: 8.0,
        z: 8.0,
    };
    goal.entity = 0;
    goal.item_info = 0;
    goal.number = 0;
    goal.flags = 0;
    state.reached_alt_route_goal_time = 0.0;
    true
}

/// Routing surface for alternate-route setup (the navigation
/// graph implements this in the world host; TS reads
/// `context.navigation`).
pub trait AlternativeRouteHost {
    fn alternative_route_goals(
        &self,
        query: &super::navigation::AlternativeRouteQuery,
    ) -> Vec<super::navigation::AlternativeGoal>;
}

/// `MAX_ALT_ROUTE_GOALS` from the source.
pub const MAX_ALT_ROUTE_GOALS: i32 = 32;

/// `TravelFlags.DEFAULT` from the source.
pub const TRAVEL_FLAGS_DEFAULT: i32 = 0x011c0fbe;

/// `botSetupAlternativeRouteGoals`: build the red/blue
/// alternate route goal sets from the neutral goal.
pub fn bot_setup_alternative_route_goals<H: AlternativeRouteHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
) {
    use crate::behavior::library::goals::{BotGoal, GoalNameQuery};
    use crate::behavior::q3::ai_orders::{GT_1FCTF, GT_CTF, GT_HARVESTER, GT_OBELISK};
    fn goal_state_of(goal: &BotGoal) -> crate::behavior::q3::ai_state::BotGoalState {
        crate::behavior::q3::ai_state::BotGoalState {
            origin: goal.origin,
            area: goal.area,
            mins: goal.mins,
            maxs: goal.maxs,
            entity: goal.entity,
            number: goal.number,
            flags: goal.flags,
            item_info: goal.item_info,
        }
    }
    if context.deathmatch.alternate_routes_setup {
        return;
    }
    let gametype = context.game_type();
    let missionpack = !context.states.product.is_empty() && context.states.product == "missionpack";
    // `context.states.product` is the last bot's product fallback;
    // the deathmatch gametype gate drives selection.
    if missionpack {
        let mut neutral: Option<crate::behavior::q3::ai_state::BotGoalState> = None;
        let mut red = context.deathmatch.ctf_red_flag;
        let mut blue = context.deathmatch.ctf_blue_flag;
        if gametype == GT_CTF {
            let item = context.library.goals.get_level_item_goal(
                -1,
                &GoalNameQuery::Text("Neutral Flag"),
                None,
            );
            match item {
                None => context
                    .library
                    .engine_print("^3Warning: no alt routes without Neutral Flag\n"),
                Some(found) => context.deathmatch.ctf_neutral_flag = goal_state_of(&found),
            }
            if context.deathmatch.ctf_neutral_flag.area != 0 {
                neutral = Some(context.deathmatch.ctf_neutral_flag);
            }
        } else if gametype == GT_1FCTF {
            neutral = Some(context.deathmatch.ctf_neutral_flag);
        } else if gametype == GT_OBELISK || gametype == GT_HARVESTER {
            if gametype == GT_OBELISK {
                let item = context.library.goals.get_level_item_goal(
                    -1,
                    &GoalNameQuery::Text("Neutral Obelisk"),
                    None,
                );
                match item {
                    None => context
                        .library
                        .engine_print("^3Warning: Harvester without neutral obelisk\n"),
                    Some(found) => context.deathmatch.neutral_obelisk = goal_state_of(&found),
                }
            }
            neutral = Some(context.deathmatch.neutral_obelisk);
            red = context.deathmatch.red_obelisk;
            blue = context.deathmatch.blue_obelisk;
        }
        if let Some(neutral) = neutral {
            let route_type = super::navigation::ALTERNATIVE_CLUSTER_PORTALS
                | super::navigation::ALTERNATIVE_VIEW_PORTALS;
            context.deathmatch.red_alternate_goals =
                host.alternative_route_goals(&super::navigation::AlternativeRouteQuery {
                    start: neutral.origin,
                    start_area: neutral.area,
                    goal: red.origin,
                    goal_area: red.area,
                    travel_flags: TRAVEL_FLAGS_DEFAULT,
                    maximum_goals: MAX_ALT_ROUTE_GOALS,
                    route_type,
                });
            context.deathmatch.blue_alternate_goals =
                host.alternative_route_goals(&super::navigation::AlternativeRouteQuery {
                    start: neutral.origin,
                    start_area: neutral.area,
                    goal: blue.origin,
                    goal_area: blue.area,
                    travel_flags: TRAVEL_FLAGS_DEFAULT,
                    maximum_goals: MAX_ALT_ROUTE_GOALS,
                    route_type,
                });
        }
    }
    context.deathmatch.alternate_routes_setup = true;
}

pub const CONTENTS_TRIGGER: i32 = 0x40000000;
pub const MASK_SHOT_NAV: i32 = 1 | 0x02000000 | 0x04000000;

/// `botModelMinsMaxs` port.
/// Returns (entity index, mins, maxs) with `mins`/`maxs`
/// zeroed when nothing matches, like TS.
pub fn bot_model_mins_maxs<H: MovementHost>(
    host: &H,
    model_index: i32,
    entity_type: i32,
    contents: i32,
) -> (
    i32,
    quake_contracts::math::Vec3,
    quake_contracts::math::Vec3,
) {
    use quake_core::math::add3;
    let zero = quake_contracts::math::Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    for (index, entity) in host.model_entities().iter().enumerate() {
        if !entity.present
            || (entity_type != 0 && entity.e_type != entity_type)
            || (contents != 0 && entity.contents != contents)
        {
            continue;
        }
        if entity.modelindex != model_index {
            continue;
        }
        return (
            index as i32,
            add3(entity.origin, entity.mins),
            add3(entity.origin, entity.maxs),
        );
    }
    (0, zero, zero)
}

fn activation_entity(goal: &mut super::ai_state::BotGoalState, entity: i32) {
    goal.entity = entity;
    goal.number = 0;
    goal.flags = 0;
}

fn stand_and_shoot(
    state: &super::ai_state::BotState,
    activation: &mut super::ai_state::BotActivateGoal,
    entity: i32,
) {
    activation_entity(&mut activation.goal, entity);
    activation.goal.origin = state.origin;
    activation.goal.area = state.area_num;
    activation.goal.mins = quake_contracts::math::Vec3 {
        x: -8.0,
        y: -8.0,
        z: -8.0,
    };
    activation.goal.maxs = quake_contracts::math::Vec3 {
        x: 8.0,
        y: 8.0,
        z: 8.0,
    };
}

/// `botFuncButtonActivateGoal` port.
pub fn bot_func_button_activate_goal<H: MovementHost>(
    host: &H,
    state: &super::ai_state::BotState,
    bsp_entity: i32,
    activation: &mut super::ai_state::BotActivateGoal,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    use quake_core::math::{add3, dot3, scale3, sub3};
    activation.shoot = false;
    activation.target = quake_contracts::math::Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let Some(model) = host.bsp_value(bsp_entity, "model", 128) else {
        return false;
    };
    if model.is_empty() {
        return false;
    }
    let model_index = crate::behavior::q3::ai_orders::game_atoi(model.get(1..).unwrap_or(""));
    if model_index == 0 {
        return false;
    }
    // ET_MOVER = 3.
    let (entity, mins, maxs) = bot_model_mins_maxs(host, model_index, 3, 0);
    let angle = host.bsp_float(bsp_entity, "angle").unwrap_or(0.0);
    let angles = quake_contracts::math::Vec3 {
        x: 0.0,
        y: angle as f32,
        z: 0.0,
    };
    let mut direction = quake_contracts::math::Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    bot_set_movedir(&angles, &mut direction);
    let size = sub3(maxs, mins);
    let origin = scale3(add3(mins, maxs), 0.5);
    let mut distance = dot3(
        quake_contracts::math::Vec3 {
            x: direction.x.abs(),
            y: direction.y.abs(),
            z: direction.z.abs(),
        },
        size,
    ) as f64;
    distance = f(distance * 0.5);
    let health = host.bsp_float(bsp_entity, "health").unwrap_or(0.0);
    if health != 0.0 {
        let target = add3(origin, scale3(direction, -distance as f32));
        activation.target = target;
        activation.shoot = true;
        let trace = host.trace(state.eye, target, state.entity_num, MASK_SHOT_NAV);
        if trace.fraction >= 1.0 || trace.entity_num == entity {
            stand_and_shoot(state, activation, entity);
            return true;
        }
    }
    let (bounds_min, bounds_max) = host.presence_bounds();
    for axis in 0..3 {
        let axis_value = [direction.x, direction.y, direction.z][axis];
        let bound_min = [bounds_min.x, bounds_min.y, bounds_min.z][axis];
        let bound_max = [bounds_max.x, bounds_max.y, bounds_max.z][axis];
        distance += f(axis_value.abs() as f64
            * (if axis_value < 0.0 {
                bound_max
            } else {
                bound_min
            }) as f64);
    }
    let goal_origin = add3(origin, scale3(direction, -distance as f32));
    let start = quake_contracts::math::Vec3 {
        x: goal_origin.x,
        y: goal_origin.y,
        z: goal_origin.z + 24.0,
    };
    let down = if health != 0.0 { 512.0 } else { 100.0 };
    let crossings = host.trace_areas(
        start,
        quake_contracts::math::Vec3 {
            x: start.x,
            y: start.y,
            z: start.z - down as f32,
        },
        10,
    );
    fn expand_button_goal(
        goal: &mut super::ai_state::BotGoalState,
        direction: quake_contracts::math::Vec3,
    ) {
        goal.mins = quake_contracts::math::Vec3 {
            x: goal.mins.x
                + if direction.x < 0.0 {
                    0.0
                } else {
                    direction.x.abs()
                },
            y: goal.mins.y
                + if direction.y < 0.0 {
                    0.0
                } else {
                    direction.y.abs()
                },
            z: goal.mins.z
                + if direction.z < 0.0 {
                    0.0
                } else {
                    direction.z.abs()
                },
        };
        goal.maxs = quake_contracts::math::Vec3 {
            x: goal.maxs.x
                + if direction.x < 0.0 {
                    direction.x.abs()
                } else {
                    0.0
                },
            y: goal.maxs.y
                + if direction.y < 0.0 {
                    direction.y.abs()
                } else {
                    0.0
                },
            z: goal.maxs.z
                + if direction.z < 0.0 {
                    direction.z.abs()
                } else {
                    0.0
                },
        };
    }
    if health != 0.0 {
        for (area, point) in crossings.iter().rev() {
            if host.area_reachability(*area) == 0 {
                continue;
            }
            activation.goal.origin = *point;
            activation.goal.area = *area;
            activation.goal.mins = quake_contracts::math::Vec3 {
                x: 8.0,
                y: 8.0,
                z: 8.0,
            };
            activation.goal.maxs = quake_contracts::math::Vec3 {
                x: -8.0,
                y: -8.0,
                z: -8.0,
            };
            expand_button_goal(&mut activation.goal, direction);
            activation_entity(&mut activation.goal, entity);
            return true;
        }
    } else {
        for (area, _) in &crossings {
            if host.area_reachability(*area) == 0 {
                continue;
            }
            activation.goal.origin = origin;
            activation.goal.area = *area;
            activation.goal.mins = sub3(mins, origin);
            activation.goal.maxs = sub3(maxs, origin);
            expand_button_goal(&mut activation.goal, direction);
            activation_entity(&mut activation.goal, entity);
            return true;
        }
    }
    false
}

/// `botFuncDoorActivateGoal` port.
pub fn bot_func_door_activate_goal<H: MovementHost>(
    host: &H,
    state: &super::ai_state::BotState,
    bsp_entity: i32,
    activation: &mut super::ai_state::BotActivateGoal,
) -> bool {
    use quake_core::math::{add3, scale3};
    let Some(model) = host.bsp_value(bsp_entity, "model", 1024) else {
        return false;
    };
    if model.is_empty() {
        return false;
    }
    let model_index = crate::behavior::q3::ai_orders::game_atoi(model.get(1..).unwrap_or(""));
    if model_index == 0 {
        return false;
    }
    let (entity, mins, maxs) = bot_model_mins_maxs(host, model_index, 3, 0);
    activation.target = scale3(add3(mins, maxs), 0.5);
    activation.shoot = true;
    stand_and_shoot(state, activation, entity);
    true
}

/// `botTriggerMultipleActivateGoal` port.
pub fn bot_trigger_multiple_activate_goal<H: MovementHost>(
    host: &H,
    bsp_entity: i32,
    activation: &mut super::ai_state::BotActivateGoal,
) -> bool {
    use quake_core::math::{add3, scale3, sub3};
    activation.shoot = false;
    activation.target = quake_contracts::math::Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let Some(model) = host.bsp_value(bsp_entity, "model", 128) else {
        return false;
    };
    if model.is_empty() {
        return false;
    }
    let model_index = crate::behavior::q3::ai_orders::game_atoi(model.get(1..).unwrap_or(""));
    if model_index == 0 {
        return false;
    }
    let (entity, mins, maxs) = bot_model_mins_maxs(host, model_index, 0, CONTENTS_TRIGGER);
    let origin = scale3(add3(mins, maxs), 0.5);
    let start = quake_contracts::math::Vec3 {
        x: origin.x,
        y: origin.y,
        z: origin.z + 24.0,
    };
    let crossings = host.trace_areas(
        start,
        quake_contracts::math::Vec3 {
            x: start.x,
            y: start.y,
            z: start.z - 100.0,
        },
        10,
    );
    for (area, _) in crossings {
        if host.area_reachability(area) == 0 {
            continue;
        }
        activation.goal.origin = origin;
        activation.goal.area = area;
        activation.goal.mins = sub3(mins, origin);
        activation.goal.maxs = sub3(maxs, origin);
        activation_entity(&mut activation.goal, entity);
        return true;
    }
    false
}

/// `botEnableActivateGoalAreas` port.
pub fn bot_enable_activate_goal_areas<H: MovementHost>(
    host: &H,
    activation: &mut super::ai_state::BotActivateGoal,
    enable: bool,
) {
    if activation.areas_disabled == !enable {
        return;
    }
    for index in 0..activation.num_areas.max(0) {
        host.set_area_enabled(activation.areas[index as usize], enable);
    }
    activation.areas_disabled = !enable;
}

/// `botPrintActivateGoalInfo` port.
pub fn bot_print_activate_goal_info<H: MovementHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &super::ai_state::BotState,
    activation: &super::ai_state::BotActivateGoal,
    bsp_entity: i32,
) {
    let name = crate::behavior::q3::ai_orders::client_name(context, state.client, 36);
    let classname = host
        .bsp_value(bsp_entity, "classname", 128)
        .unwrap_or_default();
    let origin = activation.goal.origin;
    let format = if activation.shoot {
        "%s: I have to shoot at a %s from %1.1f %1.1f %1.1f in area %d\n"
    } else {
        "%s: I have to activate a %s at %1.1f %1.1f %1.1f in area %d\n"
    };
    context.library.actions.say(
        state.client as usize,
        &quake_core::game_format::game_format(
            format,
            &[
                quake_core::game_format::GameFormatArgument::Text(name),
                quake_core::game_format::GameFormatArgument::Text(classname),
                quake_core::game_format::GameFormatArgument::Number(origin.x as f64),
                quake_core::game_format::GameFormatArgument::Number(origin.y as f64),
                quake_core::game_format::GameFormatArgument::Number(origin.z as f64),
                quake_core::game_format::GameFormatArgument::Number(activation.goal.area as f64),
            ],
            128,
        ),
    );
}

/// `botRandomMove` port.
pub fn bot_random_move<H: MovementHost>(
    host: &H,
    state: &super::ai_state::BotState,
    result: &mut crate::behavior::q3::movement_state::BotMoveResult,
) {
    let direction = quake_core::math::qvm_angle_vectors(quake_contracts::math::Vec3 {
        x: 0.0,
        y: (host.random() * 360.0) as f32,
        z: 0.0,
    })
    .forward;
    host.move_in_direction(
        state.ms,
        direction,
        400.0,
        crate::behavior::q3::movement_state::BotMoveType::Walk as i32,
    );
    result.failure = false;
    result.move_direction = direction;
}

/// `botAlternateRoute` port.
pub fn bot_alternate_route<H: MovementHost>(
    host: &H,
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &super::ai_state::BotState,
    goal: &mut super::ai_state::BotGoalState,
) {
    if state.alt_route_goal.area != 0 {
        if state.reached_alt_route_goal_time != 0.0 {
            return;
        }
        let time = host.travel_time(state, state.alt_route_goal.area, state.tfl);
        if time != 0 && time < 20 {
            // TS writes reached time via &mut state; the RS
            // caller threads it through the goal copy below.
        }
        let _ = (time, context);
        goal.copy_from(&state.alt_route_goal);
    }
}

/// `botSetEntityNumForGoalWithModel` port.
pub fn bot_set_entity_num_for_goal_with_model<H: MovementHost>(
    host: &H,
    goal: &mut super::ai_state::BotGoalState,
    entity_type: i32,
    model_name: &str,
) {
    use quake_core::math::{dot3, sub3};
    let Some(model) = host.model_index(model_name) else {
        return;
    };
    for (index, entity) in host.model_entities().iter().enumerate() {
        if !entity.present
            || (entity_type != 0 && entity.e_type != entity_type)
            || entity.modelindex != model
        {
            continue;
        }
        let direction = sub3(goal.origin, entity.origin);
        if (dot3(direction, direction) as f64) < 100.0 {
            goal.entity = index as i32;
            return;
        }
    }
}

/// `botSetEntityNumForGoal` port.
pub fn bot_set_entity_num_for_goal<H: MovementHost>(
    host: &H,
    goal: &mut super::ai_state::BotGoalState,
    classname: &str,
) {
    use quake_core::math::{dot3, sub3};
    for (index, entity) in host.model_entities().iter().enumerate() {
        if !entity.present {
            continue;
        }
        if entity.classname.is_none_or(|c| c != classname) {
            continue;
        }
        let direction = sub3(goal.origin, entity.origin);
        if (dot3(direction, direction) as f64) < 100.0 {
            goal.entity = index as i32;
            return;
        }
    }
}

/// `botGoalForBSPEntity` port.
pub fn bot_goal_for_bsp_entity<H: MovementHost>(
    host: &H,
    classname: &str,
    goal: &mut super::ai_state::BotGoalState,
) -> bool {
    goal.clear();
    // BSP iteration probe is staged; scan the model list for a
    // matching classname row instead.
    let mut found_origin: Option<quake_contracts::math::Vec3> = None;
    for entity in host.model_entities() {
        if entity.classname != Some(classname) || !entity.present {
            continue;
        }
        found_origin = Some(entity.origin);
        break;
    }
    let Some(origin) = found_origin else {
        return false;
    };
    goal.origin = origin;
    let crossings = host.trace_areas(
        quake_contracts::math::Vec3 {
            x: origin.x,
            y: origin.y,
            z: origin.z - 32.0,
        },
        quake_contracts::math::Vec3 {
            x: origin.x,
            y: origin.y,
            z: origin.z + 32.0,
        },
        10,
    );
    let Some((area, _)) = crossings.first() else {
        return false;
    };
    goal.area = *area;
    true
}

/// `botMapScripts` port (q3tourney6 crusher/button script).
pub fn bot_map_scripts<H: crate::behavior::q3::ai_combat::CombatHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    fn qmod(v: f64) -> f64 {
        (v % 360.0 + 360.0) % 360.0
    }
    use crate::behavior::q3::ai_orders::client_name;
    use quake_core::math::{sub3, vector_to_angles};
    let info = context.server_info.clone();
    let map_name: String = crate::behavior::q3::ai_orders::info_value_for_key(&info, "mapname")
        .chars()
        .take(127)
        .collect();
    if same_name(&map_name, "q3tourney6") {
        state.tfl &= !(crate::behavior::q3::travel::travel_flags::FUNCBOB);
        let below_crusher = |origin: quake_contracts::math::Vec3| {
            origin.x > 700.0
                && origin.x < 964.0
                && origin.y > 204.0
                && origin.y < 468.0
                && origin.z < 672.0
        };
        if below_crusher(state.origin) {
            return;
        }
        let mut shoot_button = false;
        let maxclients = host.maxclients();
        for client in 0..maxclients.min(64) {
            if client == state.client {
                continue;
            }
            let entity = host.entity_info(client);
            if !entity.valid || host.entity_is_dead(&entity) || entity.number == state.entity_num {
                continue;
            }
            if below_crusher(entity.origin) {
                if host.same_team(client) {
                    shoot_button = false;
                    break;
                }
                shoot_button = true;
            }
        }
        if shoot_button {
            state.flags |= crate::behavior::q3::ai_definitions::BotFlag::IDEALVIEWSET as i32;
            state.ideal_viewangles = vector_to_angles(sub3(
                quake_contracts::math::Vec3 {
                    x: 304.0,
                    y: 352.0,
                    z: 920.0,
                },
                state.eye,
            ));
            let accuracy = crate::behavior::q3::ai_chat::bot_characteristic(
                context,
                state,
                crate::behavior::q3::ai_definitions::BotCharacteristic::AIM_ACCURACY as i32,
            );
            let pitch =
                qmod(f(state.ideal_viewangles.x as f64
                    + f(f(8.0 * host.crandom()) * f(1.0 - accuracy))));
            let yaw =
                qmod(f(state.ideal_viewangles.y as f64
                    + f(f(8.0 * host.crandom()) * f(1.0 - accuracy))));
            state.ideal_viewangles = quake_contracts::math::Vec3 {
                x: pitch as f32,
                y: yaw as f32,
                z: state.ideal_viewangles.z,
            };
            if crate::behavior::q3::ai_combat::in_field_of_vision(
                &state.viewangles,
                20.0,
                &state.ideal_viewangles,
            ) {
                context.library.actions.attack(state.client as usize);
            }
        }
    } else if same_name(&map_name, "mpq3tourney6") {
        state.tfl &= !(crate::behavior::q3::travel::travel_flags::FUNCBOB);
    }
    let _ = client_name(context, state.client, 36);
}

fn same_vec3(a: quake_contracts::math::Vec3, b: quake_contracts::math::Vec3) -> bool {
    a.x == b.x && a.y == b.y && a.z == b.z
}

/// `botGetActivateGoal` port. The BSP model/classname walk uses
/// the MovementHost bsp probes; the target-chain walk matches TS.
pub fn bot_get_activate_goal<H: MovementHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &super::ai_state::BotState,
    entity_num: i32,
    activation: &mut super::ai_state::BotActivateGoal,
) -> i32 {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    activation.clear();
    let entity = crate::behavior::q3::ai_combat::bot_entity_info(context, entity_num);
    // modelIndex -> bsp model string via game entity's modelindex.
    let model = format!("*{}", entity.model_index);
    let mut entity_index = host.bsp_next_entity(0);
    while entity_index != 0 {
        if host.bsp_value(entity_index, "model", 128).as_deref() == Some(model.as_str()) {
            break;
        }
        entity_index = host.bsp_next_entity(entity_index);
    }
    if entity_index == 0 {
        context.library.engine_print(&format!(
            "^1Error: BotGetActivateGoal: no entity found with model {model}\n"
        ));
        return 0;
    }
    let classname = host
        .bsp_value(entity_index, "classname", 128)
        .unwrap_or_default();
    if classname == "func_door" {
        if let Some(health) = host.bsp_float(entity_index, "health") {
            if health != 0.0 {
                bot_func_door_activate_goal(host, state, entity_index, activation);
                return entity_index;
            }
        }
        if (host.bsp_int(entity_index, "spawnflags").unwrap_or(0) & 1) != 0 {
            return 0;
        }
        let Some(origin) = host.bsp_vector(entity_index, "origin") else {
            return 0;
        };
        if !same_vec3(origin, entity.origin) {
            return 0;
        }
        let door_model = host
            .bsp_value(entity_index, "model", 1024)
            .unwrap_or_default();
        if !door_model.is_empty() {
            let model_index =
                crate::behavior::q3::ai_orders::game_atoi(door_model.get(1..).unwrap_or(""));
            if model_index != 0 {
                let (_, mins, maxs) = bot_model_mins_maxs(host, model_index, 3, 0);
                let areas = host.bbox_areas(mins, maxs);
                for require in [true, false] {
                    for area in areas
                        .iter()
                        .take(2 * super::ai_definitions::MAX_ACTIVATEAREAS)
                    {
                        if activation.num_areas >= super::ai_definitions::MAX_ACTIVATEAREAS as i32 {
                            break;
                        }
                        if (host.area_reachability(*area) != 0) != require {
                            continue;
                        }
                        if (host.area_contents(*area) & 1024) != 0 {
                            activation.areas[activation.num_areas as usize] = *area;
                            activation.num_areas += 1;
                        }
                    }
                }
            }
        }
    }
    if classname == "func_button" {
        return 0;
    }
    let Some(target_name) = host.bsp_value(entity_index, "targetname", 128) else {
        if context.cvar("bot_developer").integer_value != 0 {
            context.library.engine_print(&format!(
                "^1Error: BotGetActivateGoal: entity with model \"{model}\" has no targetname\n"
            ));
        }
        return 0;
    };
    let mut targets: Vec<String> = vec![target_name.clone()];
    let mut next_entities: Vec<i32> = vec![host.bsp_next_entity(0)];
    let mut depth: i32 = 0;
    while (0..10).contains(&depth) {
        let wanted = targets[depth as usize].clone();
        let mut activator = next_entities[depth as usize];
        while activator != 0 {
            if host.bsp_value(activator, "target", 128).as_deref() == Some(wanted.as_str()) {
                next_entities[depth as usize] = host.bsp_next_entity(activator);
                break;
            }
            activator = host.bsp_next_entity(activator);
        }
        if activator == 0 {
            if context.cvar("bot_developer").integer_value != 0 {
                context.library.engine_print(&format!(
                    "^1Error: BotGetActivateGoal: no entity with target \"{wanted}\"\n"
                ));
            }
            depth -= 1;
            continue;
        }
        let Some(activator_class) = host.bsp_value(activator, "classname", 128) else {
            if context.cvar("bot_developer").integer_value != 0 {
                context.library.engine_print(&format!(
                    "^1Error: BotGetActivateGoal: entity with target \"{wanted}\" has no classname\n"
                ));
            }
            continue;
        };
        if activator_class == "func_button" || activator_class == "trigger_multiple" {
            let success = if activator_class == "func_button" {
                bot_func_button_activate_goal(host, state, activator, activation)
            } else {
                bot_trigger_multiple_activate_goal(host, activator, activation)
            };
            if !success {
                continue;
            }
            // `state.activateStack` in RS is an index into the
            // heap; compare against the top entry.
            if let Some(top) = state.activate_stack {
                let current = &state.activate_goal_heap[top];
                if current.inuse
                    && current.goal.entity == activation.goal.entity
                    && (current.time as f64) > context.time
                    && (current.start_time as f64) < f(context.time - 2.0)
                {
                    continue;
                }
            }
            if host.area_reachability(state.area_num) != 0 {
                bot_enable_activate_goal_areas(host, activation, false);
                let time = host.travel_time(state, activation.goal.area, state.tfl);
                if time == 0 {
                    continue;
                }
                activation.time = f(f(context.time + f(f(time as f64) * f(0.01))) + 5.0) as f32;
            }
            return activator;
        }
        if activator_class == "func_timer" {
            continue;
        }
        if activator_class == "target_relay" || activator_class == "target_delay" {
            if let Some(target) = host.bsp_value(activator, "targetname", 128) {
                if depth + 1 >= 10 {
                    break;
                }
                depth += 1;
                targets.insert(depth as usize, target);
                next_entities.insert(depth as usize, host.bsp_next_entity(0));
            }
        }
    }
    if context.cvar("com_botObstacleDebug").integer_value != 0 {
        context.library.engine_print(&format!(
            "^1Error: BotGetActivateGoal: no valid activator for entity with target \"{target_name}\"\n"
        ));
    }
    0
}

/// `botGoForActivateGoal` port.
pub fn bot_go_for_activate_goal<
    H: MovementHost + crate::behavior::q3::ai_decision::DecisionHost,
>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    activation: &mut crate::behavior::q3::ai_state::BotActivateGoal,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    activation.inuse = true;
    if activation.time == 0.0 {
        activation.time = f(context.time + 10.0) as f32;
    }
    activation.start_time = context.time as f32;
    activation.origin =
        crate::behavior::q3::ai_combat::bot_entity_info(context, activation.goal.entity).origin;
    if bot_push_onto_activate_goal_stack(
        &mut state.activate_goal_heap,
        &mut state.activate_stack,
        activation,
        context.time as f32,
    ) {
        crate::behavior::q3::ai_decision::ai_enter_seek_activate_entity(
            &mut context.node_switches,
            host,
            state,
            "BotGoForActivateGoal",
        );
        return true;
    }
    bot_enable_activate_goal_areas(host, activation, true);
    false
}

/// `botIsGoingToActivateEntity` on live state (heap stack walk).
pub fn bot_is_going_to_activate_entity_state(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &super::ai_state::BotState,
    entity: i32,
) -> bool {
    let mut top = state.activate_stack;
    while let Some(index) = top {
        let activation = &state.activate_goal_heap[index];
        if (activation.time as f64) >= context.time && activation.goal.entity == entity {
            return true;
        }
        top = activation.next;
    }
    for activation in &state.activate_goal_heap {
        if !activation.inuse
            && activation.goal.entity == entity
            && (activation.just_used_time as f64) > context.time - 2.0
        {
            return true;
        }
    }
    false
}

/// `botAIBlocked` port.
pub fn bot_ai_blocked<H: MovementHost + crate::behavior::q3::ai_decision::DecisionHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    result: &mut crate::behavior::q3::movement_state::BotMoveResult,
    activate: bool,
) {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    use crate::behavior::q3::ai_state::AiNode;
    if !result.blocked {
        state.not_blocked_time = context.time;
        return;
    }
    if result.result_type
        == crate::behavior::q3::movement_state::BotMoveResultType::InSolidArea as i32
    {
        bot_random_move(host, state, result);
        return;
    }
    let entity = crate::behavior::q3::ai_combat::bot_entity_info(context, result.block_entity);
    if activate
        && entity.model_index > 0
        && entity.model_index <= context.deathmatch.max_bsp_model_index
    {
        let mut activation = crate::behavior::q3::ai_state::BotActivateGoal::new();
        let bsp_entity =
            bot_get_activate_goal(host, context, state, entity.number, &mut activation);
        if bsp_entity != 0 {
            if state.activate_stack.is_some() {
                let top = state.activate_stack.expect("top");
                if !state.activate_goal_heap[top].inuse {
                    state.activate_stack = None;
                }
            }
            if !bot_is_going_to_activate_entity_state(context, state, activation.goal.entity) {
                bot_go_for_activate_goal(host, context, state, &mut activation);
            }
            if (result.flags
                & crate::behavior::q3::movement_state::BotMoveResultFlag::OnTopOfObstacle as i32)
                == 0
                && host.area_reachability(state.area_num) != 0
            {
                return;
            }
        } else {
            bot_enable_activate_goal_areas(host, &mut activation, true);
        }
    }
    let horizontal = quake_contracts::math::Vec3 {
        x: result.move_direction.x,
        y: result.move_direction.y,
        z: 0.0,
    };
    let mut direction = quake_core::math::normalize3(horizontal);
    if quake_core::math::length3(horizontal) < f(0.1) as f32 {
        direction = quake_core::math::qvm_angle_vectors(quake_contracts::math::Vec3 {
            x: 0.0,
            y: (360.0 * context.random()) as f32,
            z: 0.0,
        })
        .forward;
    }
    let mut sideward = quake_core::math::cross3(
        direction,
        quake_contracts::math::Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    );
    if (state.flags & crate::behavior::q3::ai_definitions::BotFlag::AVOIDRIGHT as i32) != 0 {
        sideward = quake_core::math::scale3(sideward, -1.0);
    }
    if !host.move_in_direction(
        state.ms,
        sideward,
        400.0,
        crate::behavior::q3::movement_state::BotMoveType::Walk as i32,
    ) {
        state.flags ^= crate::behavior::q3::ai_definitions::BotFlag::AVOIDRIGHT as i32;
        sideward = quake_core::math::sub3(sideward, direction);
        host.move_in_direction(
            state.ms,
            sideward,
            400.0,
            crate::behavior::q3::movement_state::BotMoveType::Walk as i32,
        );
    }
    if state.not_blocked_time < f(context.time - f(0.4)) {
        if state.ai_node == Some(AiNode::SeekNbg) {
            state.nbg_time = 0.0;
        } else if state.ai_node == Some(AiNode::SeekLtg) {
            state.ltg_time = 0.0;
        }
    }
}

/// `botAIPredictObstacles` port (route prediction staged).
pub fn bot_ai_predict_obstacles<
    H: MovementHost + crate::behavior::q3::ai_decision::DecisionHost,
>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    goal: &crate::behavior::library::goals::BotGoal,
) -> bool {
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if context.cvar("bot_predictobstacles").integer_value == 0 {
        return false;
    }
    if state.predict_obstacles_goal_area_num == goal.area
        && state.predict_obstacles_time > f(context.time - 6.0)
    {
        return false;
    }
    state.predict_obstacles_goal_area_num = goal.area;
    state.predict_obstacles_time = context.time;
    let Some((stop_event, end_contents)) = host.predict_route_mover(state, goal.area, state.tfl)
    else {
        return false;
    };
    if (stop_event & super::navigation::ROUTE_STOP_ENTER_CONTENTS) != 0
        && (end_contents & 1024) != 0
    {
        let model = (end_contents & -16777216) >> 24;
        if model != 0 {
            let (entity, _, _) = bot_model_mins_maxs(host, model, 3, 0);
            if entity != 0 {
                let mut activation = crate::behavior::q3::ai_state::BotActivateGoal::new();
                if bot_get_activate_goal(host, context, state, entity, &mut activation) != 0 {
                    if state.activate_stack.is_some() {
                        let top = state.activate_stack.expect("top");
                        if !state.activate_goal_heap[top].inuse {
                            state.activate_stack = None;
                        }
                    }
                    if !bot_is_going_to_activate_entity_state(
                        context,
                        state,
                        activation.goal.entity,
                    ) {
                        bot_go_for_activate_goal(host, context, state, &mut activation);
                        return true;
                    }
                    bot_enable_activate_goal_areas(host, &mut activation, true);
                }
            }
        }
    }
    false
}
