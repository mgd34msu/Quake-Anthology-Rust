// SPDX-License-Identifier: GPL-2.0-or-later
//! BotMoveInDirection/BotMoveToGoal and travel helpers from id
//! Software `be_ai_move.c`. Port of
//! `bots/behavior/q3/travel/controller.ts`.

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::scene_trace::{TraceQuery, TraceResult};
use quake_core::math::vector_to_angles_rule;
use quake_core::math::{
    add3, cross3, dot3, length3, normalize3, scale3, sub3, vec3, VectorToAnglesRule,
};

use crate::behavior::library::actions::BotActionBuffer;
use crate::behavior::library::goals::BotGoal;
use crate::behavior::q3::movement_state::{
    BotMoveFlag, BotMoveResult, BotMoveResultFlag, BotMoveResultType, BotMoveState, BotMoveType,
};
use crate::behavior::q3::navigation::SourceBotNavigationHost;
use crate::behavior::q3::navigation::{BotMovementPrediction, SourceBotNavigation};
use crate::behavior::q3::travel::ground::{
    finish_travel_barrier_jump, finish_travel_jump, finish_travel_jump_pad,
    finish_travel_walk_off_ledge, finish_travel_water_jump, travel_barrier_jump, travel_crouch,
    travel_jump, travel_jump_pad, travel_ladder, travel_swim, travel_teleport, travel_walk,
    travel_walk_off_ledge, travel_water_jump,
};
use crate::behavior::q3::travel::special::{
    finish_travel_elevator, finish_travel_func_bobbing, finish_travel_weapon_jump,
    reset_grapple_calls, travel_bfg_jump, travel_elevator, travel_func_bobbing,
    travel_grapple_calls, travel_rocket_jump,
};
use crate::behavior::q3::travel::{
    travel_flag_for_type, travel_flags, travel_type, SelectionStart, TravelGraph,
    TravelReachability,
};
use crate::navigation::runtime::NavRouteQuery;
use crate::navigation::runtime::NavigationRuntime;
use crate::navigation::{TravelMode, KEX_TRAVEL_ELEVATOR};

fn f(value: f64) -> f64 {
    value as f32 as f64
}

fn zero() -> Vec3 {
    vec3(0.0, 0.0, 0.0)
}

const SOLID: i32 = 1;
const WATER: i32 = 32;
const PLAYERCLIP: i32 = 0x10000;
const BODY: i32 = 0x2000000;

/// botlib AAS_InitSettings default for the phys_maxvelocity libvar.
const PHYS_MAX_VELOCITY: f64 = 320.0;

fn ma(origin: Vec3, distance: f64, direction: Vec3) -> Vec3 {
    add3(origin, scale3(direction, distance as f32))
}

fn copy_result(target: &mut BotMoveResult, source: &BotMoveResult) {
    target.failure = source.failure;
    target.result_type = source.result_type;
    target.blocked = source.blocked;
    target.block_entity = source.block_entity;
    target.travel_type = source.travel_type;
    target.flags = source.flags;
    target.weapon = source.weapon;
    target.move_direction = source.move_direction;
    target.ideal_view_angles = source.ideal_view_angles;
}

fn reachability_time(reach: &TravelReachability) -> f64 {
    match reach.travel_type & travel_type::MASK {
        t if t == travel_type::WALK
            || t == travel_type::CROUCH
            || t == travel_type::BARRIERJUMP
            || t == travel_type::WALKOFFLEDGE
            || t == travel_type::JUMP
            || t == travel_type::SWIM
            || t == travel_type::WATERJUMP
            || t == travel_type::TELEPORT =>
        {
            5.0
        }
        t if t == travel_type::LADDER
            || t == travel_type::ROCKETJUMP
            || t == travel_type::BFGJUMP =>
        {
            6.0
        }
        t if t == travel_type::ELEVATOR
            || t == travel_type::JUMPPAD
            || t == travel_type::FUNCBOB =>
        {
            10.0
        }
        _ => 8.0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TravelWeaponMode {
    RocketJump,
    BfgJump,
    Grapple,
}

/// Mover-model kind (`BotTravelModel.kind` union in
/// `bots/behavior/q3/travel/types.ts`: `"elevator" | "bobbing" | "door"
/// | "train" | "static"`). The struct field stays `&'static str` for
/// compatibility with construction sites in other crates; `kind_enum`
/// maps it onto these typed arms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotTravelModelKind {
    Elevator,
    Bobbing,
    Door,
    Train,
    Static,
}

impl BotTravelModelKind {
    /// Map a stored kind string onto its typed arm; `None` for
    /// non-union strings (e.g. the `"none"` fallback for unknown models).
    pub fn from_str(kind: &str) -> Option<Self> {
        match kind {
            "elevator" => Some(BotTravelModelKind::Elevator),
            "bobbing" => Some(BotTravelModelKind::Bobbing),
            "door" => Some(BotTravelModelKind::Door),
            "train" => Some(BotTravelModelKind::Train),
            "static" => Some(BotTravelModelKind::Static),
            _ => None,
        }
    }

    /// Exact union spelling as in the TS interface.
    pub fn as_str(self) -> &'static str {
        match self {
            BotTravelModelKind::Elevator => "elevator",
            BotTravelModelKind::Bobbing => "bobbing",
            BotTravelModelKind::Door => "door",
            BotTravelModelKind::Train => "train",
            BotTravelModelKind::Static => "static",
        }
    }
}

/// Rich prediction from the selected movement provider (full
/// `BotTravelPredictionResult` from `travel/types.ts`). Travel
/// decisions read `end`, `velocity`, `frames`, `stop_event`, and
/// `end_area`; the `trajectory`/`seconds`/`grounded`/`water_level`/
/// `trace`/`bounds` fields mirror `BotMovementProjectionResult` in
/// `behavior/prediction.rs`, and `from_projection` carries all of
/// them across.
pub struct BotTravelPredictionResult {
    pub end: Vec3,
    pub velocity: Vec3,
    pub frames: i32,
    pub stop_event: i32,
    pub end_area: Option<i32>,
    pub trajectory: Vec<Vec3>,
    pub seconds: f64,
    pub grounded: bool,
    pub water_level: i32,
    pub trace: Option<(TraceQuery, TraceResult)>,
    pub bounds: Option<Bounds>,
}

impl BotTravelPredictionResult {
    /// Carry the full replay output into the travel result shape.
    pub fn from_projection(
        source: &crate::behavior::prediction::BotMovementProjectionResult,
    ) -> Self {
        BotTravelPredictionResult {
            end: source.end,
            velocity: source.velocity,
            frames: source.frames,
            stop_event: source.stop_event,
            end_area: source.end_area,
            trajectory: source.trajectory.clone(),
            seconds: source.seconds,
            grounded: source.grounded,
            water_level: source.water_level,
            trace: source.trace.clone(),
            bounds: source.bounds,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BotTravelModel {
    pub entity: i32,
    pub origin: Vec3,
    pub bounds: Bounds,
    pub kind: &'static str,
}

impl BotTravelModel {
    /// Typed view of [`BotTravelModel::kind`]; `None` for strings
    /// outside the `BotTravelModelKind` union.
    pub fn kind_enum(&self) -> Option<BotTravelModelKind> {
        BotTravelModelKind::from_str(self.kind)
    }
}

/// Execution host for the travel controller (subset of
/// `SourceBotTravelHost`) plus the server-trace surface.
pub trait BotTravelHost: Clone {
    fn time(&self) -> f64;
    fn print(&self, severity: u8, text: &str);
    fn lib_var(&self, name: &'static str) -> f32;
    fn lib_var_str(&self, name: &'static str) -> String;
    fn point_contents(&self, point: Vec3) -> i32;
    fn random_next(&self) -> i32;
    fn model_info(&self, model: i32) -> Option<BotTravelModel>;
    fn next_entity(&self, after: i32) -> i32;
    fn entity_type(&self, entity: i32) -> i32;
    fn entity_weapon(&self, entity: i32) -> i32;
    fn travel_weapon(&self, client: i32, mode: TravelWeaponMode) -> Option<i32>;
    fn entity_model_index(&self, entity: i32) -> i32;
    fn predict(&self, query: BotMovementPrediction) -> BotTravelPredictionResult;
    fn server_trace(
        &self,
        start: Vec3,
        end: Vec3,
        hull: Option<Bounds>,
        pass_entity: i32,
        mask: i32,
    ) -> crate::behavior::q3::navigation::ServerTrace;
}

/// Cvar-name union in `travel/types.ts`: the move-state libvars a travel
/// decision can read. The string-keyed `variable`/`variable_str` lookups
/// spell the same names directly; `name`/`from_name` map between the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotMovementVariableName {
    SvMaxStep,
    SvMaxBarrier,
    SvGravity,
    RocketLauncherIndex,
    BfgIndex,
    GrappleIndex,
    MissileEntityType,
    OffhandGrapple,
    GrappleOnCommand,
    GrappleOffCommand,
}

impl BotMovementVariableName {
    /// Exact cvar name as spelled in the TS union.
    pub fn name(self) -> &'static str {
        match self {
            BotMovementVariableName::SvMaxStep => "svMaxStep",
            BotMovementVariableName::SvMaxBarrier => "svMaxBarrier",
            BotMovementVariableName::SvGravity => "svGravity",
            BotMovementVariableName::RocketLauncherIndex => "rocketLauncherIndex",
            BotMovementVariableName::BfgIndex => "bfgIndex",
            BotMovementVariableName::GrappleIndex => "grappleIndex",
            BotMovementVariableName::MissileEntityType => "missileEntityType",
            BotMovementVariableName::OffhandGrapple => "offhandGrapple",
            BotMovementVariableName::GrappleOnCommand => "grappleOnCommand",
            BotMovementVariableName::GrappleOffCommand => "grappleOffCommand",
        }
    }

    /// Map a cvar name back onto its variant; `None` outside the union.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "svMaxStep" => Some(BotMovementVariableName::SvMaxStep),
            "svMaxBarrier" => Some(BotMovementVariableName::SvMaxBarrier),
            "svGravity" => Some(BotMovementVariableName::SvGravity),
            "rocketLauncherIndex" => Some(BotMovementVariableName::RocketLauncherIndex),
            "bfgIndex" => Some(BotMovementVariableName::BfgIndex),
            "grappleIndex" => Some(BotMovementVariableName::GrappleIndex),
            "missileEntityType" => Some(BotMovementVariableName::MissileEntityType),
            "offhandGrapple" => Some(BotMovementVariableName::OffhandGrapple),
            "grappleOnCommand" => Some(BotMovementVariableName::GrappleOnCommand),
            "grappleOffCommand" => Some(BotMovementVariableName::GrappleOffCommand),
            _ => None,
        }
    }
}

/// Travel-decision context from `travel/types.ts` (`BotTravelContext`).
/// The source `TravelStep` class implements this interface; in the Rust
/// port the structural members (`host`, `actions`) stay on the struct, so
/// this trait covers the behavioral surface only. The TS `variable` returns
/// the live `BotMoveVariable` record; the Rust port narrows it to the
/// numeric value, with `TravelStep::variable_str` covering the string
/// payload, matching the existing string-keyed helpers.
pub trait BotTravelContext {
    fn variable(&self, name: BotMovementVariableName) -> f32;
    fn time(&self) -> f64;
    fn print(&self, severity: u8, text: &str);
    fn area_presence(&self, area: i32) -> i32;
    fn point_area(&self, point: Vec3) -> i32;
    fn point_contents(&self, point: Vec3) -> i32;
    fn reachability(&self, number: i32) -> Option<TravelReachability>;
    fn model_info(&self, model: i32) -> Option<BotTravelModel>;
    fn on_mover(&self, state: &BotMoveState, reach: &TravelReachability) -> bool;
    fn mover_down(&self, reach: &TravelReachability) -> bool;
    fn weapon(&self, client: i32, mode: TravelWeaponMode) -> i32;
    fn vector_to_angles(&self, direction: Vec3) -> Vec3;
    fn gap_distance(&self, origin: Vec3, direction: Vec3, entity: i32) -> f64;
    fn check_barrier_jump(&mut self, state: &mut BotMoveState, direction: Vec3, speed: f64)
        -> bool;
    fn check_blocked(
        &mut self,
        state: &mut BotMoveState,
        direction: Vec3,
        bottom: bool,
        result: &mut BotMoveResult,
    );
    fn jump_run_start(&self, state: &BotMoveState, reach: &TravelReachability) -> Vec3;
    fn jump_speed(
        &self,
        state: &BotMoveState,
        start: Vec3,
        end: Vec3,
        initial_vertical_velocity: f64,
    ) -> (bool, f64);
    fn air_control(&self, state: &BotMoveState, goal: Vec3) -> (bool, Vec3, f64);
}

type SharedNavigation<'a, H> = Rc<SourceBotNavigation<'a, H>>;

/// One decision borrows the current actor runtime; all persistent state stays in BotMoveState.
pub struct TravelStep<'a, 's, H: BotTravelHost + SourceBotNavigationHost> {
    pub(crate) host: H,
    pub(crate) navigation: SharedNavigation<'a, H>,
    pub(crate) runtime: Rc<RefCell<NavigationRuntime<'a>>>,
    pub(crate) actions: &'s mut BotActionBuffer<'a>,
}

impl<'a, 's, H: BotTravelHost + SourceBotNavigationHost> TravelStep<'a, 's, H> {
    pub fn new(
        host: H,
        navigation: SharedNavigation<'a, H>,
        runtime: Rc<RefCell<NavigationRuntime<'a>>>,
        actions: &'s mut BotActionBuffer<'a>,
    ) -> TravelStep<'a, 's, H> {
        TravelStep {
            host,
            navigation,
            runtime,
            actions,
        }
    }

    pub fn actions(&mut self) -> &mut BotActionBuffer<'a> {
        self.actions
    }

    fn with_graph<R>(&self, think: impl FnOnce(&mut TravelGraph<'_, 'a>) -> R) -> R {
        let mut guard = self.runtime.borrow_mut();
        let mut graph = TravelGraph::new(&mut guard);
        graph.time = f(BotTravelHost::time(&self.host));
        think(&mut graph)
    }

    pub fn reachability(&self, number: i32) -> Option<TravelReachability> {
        self.with_graph(|graph| graph.reach(number))
    }

    pub fn time(&self) -> f64 {
        BotTravelHost::time(&self.host)
    }

    pub fn print(&self, severity: u8, text: &str) {
        self.host.print(severity, text);
    }

    pub fn variable(&self, name: &'static str) -> f32 {
        self.host.lib_var(name)
    }

    pub fn variable_str(&self, name: &'static str) -> String {
        self.host.lib_var_str(name)
    }

    /// Typed form of `variable` mirroring `BotTravelContext.variable`; the
    /// existing string-literal call sites are unchanged.
    pub fn variable_named(&self, name: BotMovementVariableName) -> f32 {
        self.variable(name.name())
    }

    /// Typed string form for variants whose payload is a command string.
    pub fn variable_str_named(&self, name: BotMovementVariableName) -> String {
        self.variable_str(name.name())
    }

    pub fn point_contents(&self, point: Vec3) -> i32 {
        BotTravelHost::point_contents(&self.host, point)
    }

    pub fn random_centered(&self) -> f64 {
        2.0 * (f((self.host.random_next() & 0x7fff) as f64 / 0x7fff as f64) - 0.5)
    }

    pub fn model_info(&self, model: i32) -> Option<BotTravelModel> {
        self.host.model_info(model)
    }

    pub fn weapon(&self, client: i32, mode: TravelWeaponMode) -> i32 {
        self.host
            .travel_weapon(client, mode)
            .unwrap_or_else(|| panic!("Selected arsenal cannot execute {mode:?}"))
    }

    pub fn vector_to_angles(&self, direction: Vec3) -> Vec3 {
        vector_to_angles_rule(direction, VectorToAnglesRule::BotQ3)
    }

    pub fn point_area(&self, point: Vec3) -> i32 {
        self.navigation.point_area(point)
    }

    pub fn area_presence(&self, area: i32) -> i32 {
        let presence = self.navigation.area(area).presence_type;
        if self.graph_offset() == 0 || presence != 0 {
            return presence;
        }
        let node_id = (area - self.graph_offset()).max(0) as u32;
        if let Some(node) = self.runtime.borrow().node(node_id) {
            if matches!(node.source, crate::navigation::NavigationSource::Nav { .. })
                && (node.flags & 512) != 0
            {
                return 4;
            }
        }
        2
    }

    fn graph_offset(&self) -> i32 {
        if self.runtime.borrow().graph_asset().is_some() {
            0
        } else {
            1
        }
    }

    pub fn trace_box(
        &self,
        start: Vec3,
        end: Vec3,
        presence: i32,
        entity: i32,
    ) -> crate::behavior::q3::navigation::ServerTrace {
        self.host.server_trace(
            start,
            end,
            Some(
                self.navigation
                    .presence_bounds(if presence == 2 { 2 } else { 4 }),
            ),
            entity,
            SOLID | PLAYERCLIP,
        )
    }

    fn on_ground(&self, state: &BotMoveState) -> bool {
        let trace = self.trace_box(
            state.origin(),
            vec3(state.origin().x, state.origin().y, state.origin().z - 10.0),
            state.presence_type(),
            state.entity_num(),
        );
        trace.solidity == "clear"
            && trace.fraction < 1.0
            && f(state.origin().z as f64 - trace.end.z as f64) <= 10.0
    }

    fn against_ladder(&self, state: &BotMoveState) -> bool {
        let runtime = self.runtime_client(state.client());
        let (profile, has_aas) = {
            let rt = runtime.borrow();
            (rt.profile().clone(), rt.graph_asset().is_some())
        };
        if !profile.capabilities.contains(&TravelMode::Ladder) {
            return false;
        }
        let origin = state.origin();
        if !has_aas {
            let merged = runtime.borrow().world_contents_for(&profile, origin);
            return (merged & 0x20000000) != 0;
        }
        let mut number = 0;
        for offset in [
            zero(),
            vec3(1.0, 0.0, 0.0),
            vec3(1.0, 1.0, 0.0),
            vec3(-1.0, 1.0, 0.0),
            vec3(-1.0, -1.0, 0.0),
        ] {
            number = self.point_area(add3(origin, offset));
            if number != 0 {
                break;
            }
        }
        let rt = runtime.borrow();
        let asset = rt.graph_asset().expect("AAS ladder check needs asset");
        let Some(area) = asset.areas.get(number as usize).copied() else {
            return false;
        };
        let Some(settings) = asset.settings.get(number as usize).copied() else {
            return false;
        };
        if number == 0 || (settings.flags & 2) == 0 || (settings.presence & 2) == 0 {
            return false;
        }
        for index in area.first_face..(area.first_face + area.face_count) {
            let signed = asset.face_indexes[index as usize];
            if (asset.faces[signed.unsigned_abs() as usize].flags & 2) == 0 {
                continue;
            }
            let face = asset.faces[signed.unsigned_abs() as usize];
            let plane = asset.planes[(face.plane ^ if signed < 0 { 1 } else { 0 }) as usize];
            let edge_plane = asset.planes[face.plane as usize];
            if (dot3(plane.normal, origin) - plane.distance).trunc().abs() >= 3.0 {
                continue;
            }
            let mut inside = true;
            for edge_index in face.first_edge..(face.first_edge + face.edge_count) {
                let signed_edge = asset.edge_indexes[edge_index as usize];
                let edge = asset.edges[signed_edge.unsigned_abs() as usize];
                let first =
                    asset.vertices[edge[if signed_edge < 0 { 1usize } else { 0usize }] as usize];
                let second =
                    asset.vertices[edge[if signed_edge < 0 { 0usize } else { 1usize }] as usize];
                if dot3(
                    sub3(origin, first),
                    cross3(sub3(second, first), edge_plane.normal),
                ) < f(-0.1) as f32
                {
                    inside = false;
                    break;
                }
            }
            if inside {
                return true;
            }
        }
        false
    }

    fn runtime_client(&self, client: i32) -> Rc<RefCell<NavigationRuntime<'a>>> {
        self.navigation
            .with_client(client, |scope| scope.graph_rc())
    }

    fn on_top_of_entity(&self, state: &BotMoveState) -> i32 {
        let trace = self.trace_box(
            state.origin(),
            vec3(state.origin().x, state.origin().y, state.origin().z - 3.0),
            state.presence_type(),
            state.entity_num(),
        );
        if trace.solidity == "clear" && trace.entity_num != 1022 && trace.entity_num != 1023 {
            trace.entity_num
        } else {
            -1
        }
    }

    pub fn on_mover(&self, state: &BotMoveState, reach: &TravelReachability) -> bool {
        let Some(model) = self.model_info(reach.face & 0xffff) else {
            return false;
        };
        let bounds = self.runtime.borrow().graph_profile_shape_bounds();
        if state.origin().x > model.origin.x + model.bounds.max.x - bounds.min.x
            || state.origin().x < model.origin.x + model.bounds.min.x - bounds.max.x
            || state.origin().y > model.origin.y + model.bounds.max.y - bounds.min.y
            || state.origin().y < model.origin.y + model.bounds.min.y - bounds.max.y
        {
            return false;
        }
        let shape = bounds;
        let trace = self.host.server_trace(
            vec3(state.origin().x, state.origin().y, state.origin().z + 24.0),
            vec3(state.origin().x, state.origin().y, state.origin().z - 48.0),
            Some(quake_contracts::math::bounds(
                vec3(shape.min.x, shape.min.y, -8.0),
                vec3(shape.max.x, shape.max.y, 8.0),
            )),
            state.entity_num(),
            SOLID | PLAYERCLIP,
        );
        trace.solidity == "clear"
            && trace.entity_num != 1023
            && BotTravelHost::entity_model_index(&self.host, trace.entity_num)
                == (reach.face & 0xffff)
    }

    pub fn mover_down(&self, reach: &TravelReachability) -> bool {
        let Some(model) = self.model_info(reach.face & 0xffff) else {
            return false;
        };
        f(model.origin.z as f64 + model.bounds.max.z as f64) < reach.start.z as f64
    }

    pub fn gap_distance(&self, origin: Vec3, direction: Vec3, entity: i32) -> f64 {
        let mut trace =
            self.trace_box(origin, vec3(origin.x, origin.y, origin.z - 60.0), 4, entity);
        if trace.fraction >= 1.0 {
            return 1.0;
        }
        let mut start_z = f(trace.end.z as f64 + 1.0);
        for distance in (8..=100).step_by(8) {
            let horizontal = ma(origin, distance as f64, direction);
            let start = vec3(horizontal.x, horizontal.y, f(start_z + 24.0) as f32);
            trace = self.trace_box(
                start,
                vec3(
                    start.x,
                    start.y,
                    start.z - f(48.0 + self.variable("svMaxBarrier") as f64) as f32,
                ),
                4,
                entity,
            );
            if trace.solidity == "clear" {
                if (trace.end.z as f64) < f(f(start_z - self.variable("svMaxStep") as f64) - 8.0) {
                    if (self.point_contents(vec3(trace.end.x, trace.end.y, trace.end.z - 20.0))
                        & WATER)
                        != 0
                    {
                        break;
                    }
                    return distance as f64;
                }
                start_z = trace.end.z as f64;
            }
        }
        0.0
    }

    pub fn check_barrier_jump(
        &mut self,
        state: &mut BotMoveState,
        direction: Vec3,
        speed: f64,
    ) -> bool {
        if !self
            .runtime
            .borrow()
            .profile()
            .capabilities
            .contains(&TravelMode::Jump)
        {
            return false;
        }
        let end = vec3(
            state.origin().x,
            state.origin().y,
            state.origin().z + self.variable("svMaxBarrier"),
        );
        let mut trace = self.trace_box(state.origin(), end, 2, state.entity_num());
        if trace.solidity != "clear"
            || f(trace.end.z as f64 - state.origin().z as f64) < self.variable("svMaxStep") as f64
        {
            return false;
        }
        let horizontal = normalize3(vec3(direction.x, direction.y, 0.0));
        let distance = f(state.think_time() as f64 * speed) * 0.5;
        let end = vec3(
            state.origin().x + distance as f32 * horizontal.x,
            state.origin().y + distance as f32 * horizontal.y,
            trace.end.z,
        );
        trace = self.trace_box(trace.end, end, 2, state.entity_num());
        if trace.solidity != "clear" {
            return false;
        }
        trace = self.trace_box(
            trace.end,
            vec3(trace.end.x, trace.end.y, state.origin().z),
            2,
            state.entity_num(),
        );
        if trace.solidity != "clear"
            || trace.fraction >= 1.0
            || f(trace.end.z as f64 - state.origin().z as f64) < self.variable("svMaxStep") as f64
        {
            return false;
        }
        if self.runtime.borrow().graph_asset().is_none() {
            // Non-AAS: the route admission probes the selected provider.
            let admitted = self
                .runtime
                .borrow_mut()
                .admit_jump(state.origin(), trace.end);
            if !admitted {
                return false;
            }
        }
        self.actions.jump(state.client() as usize);
        self.actions
            .r#move(state.client() as usize, horizontal, speed as f32);
        state.set_move_flags(state.move_flags() | BotMoveFlag::BarrierJump as i32);
        true
    }

    pub fn check_blocked(
        &mut self,
        state: &mut BotMoveState,
        direction: Vec3,
        bottom: bool,
        result: &mut BotMoveResult,
    ) {
        let mut bounds = self
            .navigation
            .presence_bounds(if state.presence_type() == 2 { 2 } else { 4 });
        if direction.z.abs() < 0.7 {
            bounds.min.z += self.variable("svMaxStep");
            bounds.max.z -= 10.0;
        }
        let mut trace = self.host.server_trace(
            state.origin(),
            ma(state.origin(), 3.0, direction),
            Some(bounds),
            state.entity_num(),
            SOLID | PLAYERCLIP | BODY,
        );
        if trace.solidity == "clear" && trace.entity_num != 1022 && trace.entity_num != 1023 {
            result.blocked = true;
            result.block_entity = trace.entity_num;
        } else if bottom && self.navigation.area(state.area()).reachable_area_count == 0 {
            trace = self.trace_box(
                state.origin(),
                vec3(state.origin().x, state.origin().y, state.origin().z - 3.0),
                state.presence_type(),
                state.entity_num(),
            );
            if trace.solidity == "clear" && trace.entity_num != 1022 && trace.entity_num != 1023 {
                result.blocked = true;
                result.block_entity = trace.entity_num;
                result.flags |= BotMoveResultFlag::OnTopOfObstacle as i32;
            }
        }
    }

    pub fn jump_run_start(&self, state: &BotMoveState, reach: &TravelReachability) -> Vec3 {
        let direction = normalize3(vec3(
            reach.start.x - reach.end.x,
            reach.start.y - reach.end.y,
            0.0,
        ));
        let start = vec3(reach.start.x, reach.start.y, reach.start.z + 1.0);
        let result = self.host.predict(BotMovementPrediction {
            entity_num: state.entity_num(),
            origin: start,
            presence: 2,
            on_ground: true,
            velocity: zero(),
            command_move: scale3(direction, 400.0),
            command_frames: 1,
            max_frames: 2,
            frame_time: f(0.1),
            stop_events: 4 | 8 | 16 | 32 | 64,
            stop_area: 0,
            hit_box: None,
            visualize: false,
        });
        if (result.stop_event & (8 | 16 | 32)) != 0 {
            start
        } else {
            result.end
        }
    }

    /// AAS_HorizontalVelocityForJump: closed form, failing above phys_maxvelocity.
    pub fn jump_speed(
        &self,
        start: Vec3,
        end: Vec3,
        initial_vertical_velocity: f64,
    ) -> (bool, f64) {
        let gravity = self.variable("svGravity") as f64;
        let ascent = f(initial_vertical_velocity / gravity);
        let height = f(f(start.z as f64 + f(f(0.5 * gravity) * ascent * ascent)) - end.z as f64);
        if height < 0.0 {
            return (false, PHYS_MAX_VELOCITY);
        }
        let time = f(f(height / f(0.5 * gravity)).sqrt());
        let total = f(time + ascent);
        if total == 0.0 {
            return (false, PHYS_MAX_VELOCITY);
        }
        let dx = f(end.x as f64 - start.x as f64);
        let dy = f(end.y as f64 - start.y as f64);
        let velocity = f(f(f(dx * dx) + f(dy * dy)).sqrt() / total);
        if velocity > PHYS_MAX_VELOCITY {
            (false, PHYS_MAX_VELOCITY)
        } else {
            (true, velocity)
        }
    }

    pub fn air_control(&self, state: &BotMoveState, goal: Vec3) -> (bool, Vec3, f64) {
        // BotAirControl integrates free flight: no collision, 0.1 s of velocity per step.
        let gravity = self.variable("svGravity") as f64;
        let mut org = state.origin();
        let mut vel = scale3(state.velocity(), 0.1);
        for _ in 0..50 {
            vel = vec3(vel.x, vel.y, f(vel.z as f64 - gravity * 0.01) as f32);
            if vel.z < 0.0 && f(org.z as f64 + vel.z as f64) < goal.z as f64 {
                vel = scale3(
                    vel,
                    f(f(goal.z as f64 - org.z as f64) / vel.z as f64) as f32,
                );
                org = add3(org, vel);
                let direction = sub3(goal, org);
                let distance = (length3(direction) as f64).min(32.0);
                return (
                    true,
                    normalize3(direction),
                    f(400.0 - f(400.0 - f(13.0 * distance))),
                );
            }
            org = add3(org, vel);
        }
        (false, zero(), 400.0)
    }

    fn add_to_avoid_reach(&self, state: &mut BotMoveState, number: i32, avoid_time: f64) {
        // Avoid-spot ownership is stored on the move state itself.
        let now = f(self.time());
        if state.avoid_reach() == number && (state.avoid_reach_times() as f64) > now {
            state.set_avoid_reach_tries(state.avoid_reach_tries() + 1);
            return;
        }
        state.set_avoid_reach(number);
        state.set_avoid_reach_times(f(now + f(avoid_time)));
        state.set_avoid_reach_tries(0);
    }

    pub fn move_in_direction(
        &mut self,
        state: &mut BotMoveState,
        direction: Vec3,
        speed: f64,
        move_type: i32,
    ) -> bool {
        let capabilities = self.runtime.borrow().profile().capabilities.clone();
        let speed = f(speed);
        if self.navigation.swimming(state.origin()) {
            if !capabilities.contains(&TravelMode::Swim) {
                return false;
            }
            self.actions
                .r#move(state.client() as usize, normalize3(direction), speed as f32);
            return true;
        }
        if self.on_ground(state) {
            state.set_move_flags(state.move_flags() | BotMoveFlag::OnGround as i32);
        }
        if (state.move_flags() & BotMoveFlag::OnGround as i32) != 0 {
            if self.check_barrier_jump(state, direction, speed) {
                return true;
            }
            state.set_move_flags(state.move_flags() & (!(BotMoveFlag::BarrierJump as i32)));
            let presence = if (move_type & BotMoveType::Crouch as i32) != 0
                && (move_type & BotMoveType::Jump as i32) == 0
            {
                4
            } else {
                2
            };
            let horizontal = normalize3(vec3(direction.x, direction.y, 0.0));
            let mut move_type = move_type;
            if (move_type & BotMoveType::Jump as i32) == 0
                && self.gap_distance(state.origin(), horizontal, state.entity_num()) > 0.0
            {
                move_type |= BotMoveType::Jump as i32;
            }
            let jumping = (move_type & BotMoveType::Jump as i32) != 0;
            let crouching = (move_type & BotMoveType::Crouch as i32) != 0;
            if (jumping && !capabilities.contains(&TravelMode::Jump))
                || (crouching && !capabilities.contains(&TravelMode::Crouch))
            {
                return false;
            }
            let move_scaled = scale3(horizontal, speed as f32);
            let maximum_frames = if jumping { 30 } else { 2 };
            let prediction = self.host.predict(BotMovementPrediction {
                entity_num: state.entity_num(),
                origin: vec3(state.origin().x, state.origin().y, state.origin().z + 0.5),
                presence,
                on_ground: true,
                velocity: state.velocity(),
                command_move: if jumping {
                    vec3(move_scaled.x, move_scaled.y, 400.0)
                } else {
                    move_scaled
                },
                command_frames: if jumping { 1 } else { 2 },
                max_frames: maximum_frames,
                frame_time: f(0.1),
                stop_events: (if jumping { 1 } else { 0 }) | 32 | 4 | 8 | 16,
                stop_area: 0,
                hit_box: None,
                visualize: false,
            });
            if (jumping && prediction.frames >= maximum_frames)
                || (prediction.stop_event & (8 | 16 | 32)) != 0
            {
                return false;
            }
            if (prediction.stop_event & 1) != 0
                && (self.gap_distance(
                    prediction.end,
                    normalize3(prediction.velocity),
                    state.entity_num(),
                ) > 0.0
                    || self.gap_distance(prediction.end, horizontal, state.entity_num()) > 0.0)
            {
                return false;
            }
            if (length3(vec3(
                prediction.end.x - state.origin().x,
                prediction.end.y - state.origin().y,
                0.0,
            )) as f64)
                < f(speed * state.think_time() as f64) * 0.5
            {
                return false;
            }
            if jumping {
                self.actions.jump(state.client() as usize);
            }
            if crouching {
                self.actions.crouch(state.client() as usize);
            }
            self.actions
                .r#move(state.client() as usize, horizontal, speed as f32);
            return true;
        }
        if (state.move_flags() & BotMoveFlag::BarrierJump as i32) != 0 && state.velocity().z < 50.0
        {
            self.actions
                .r#move(state.client() as usize, direction, speed as f32);
        }
        true
    }

    pub fn move_in_goal_area(&mut self, state: &mut BotMoveState, goal: &BotGoal) -> BotMoveResult {
        let mut result = BotMoveResult::new();
        let swimming = (state.move_flags() & BotMoveFlag::Swimming as i32) != 0;
        let delta = vec3(
            goal.origin.x - state.origin().x,
            goal.origin.y - state.origin().y,
            if swimming {
                goal.origin.z - state.origin().z
            } else {
                0.0
            },
        );
        result.travel_type = if swimming {
            travel_type::SWIM
        } else {
            travel_type::WALK
        };
        let direction = normalize3(delta);
        let distance = (length3(delta) as f64).min(100.0);
        let mut speed = f(400.0 - f(400.0 - f(4.0 * distance)));
        if speed < 10.0 {
            speed = 0.0;
        }
        self.check_blocked(state, direction, true, &mut result);
        self.actions
            .r#move(state.client() as usize, direction, speed as f32);
        result.move_direction = direction;
        if swimming {
            result.flags |= BotMoveResultFlag::SwimView as i32;
        }
        state.set_last_reachability(0);
        state.set_last_area(0);
        state.set_last_goal_area(goal.area);
        state.set_last_origin(state.origin());
        result
    }

    pub fn travel(
        &mut self,
        state: &mut BotMoveState,
        reach: &TravelReachability,
        airborne: bool,
    ) -> Option<BotMoveResult> {
        let mode = reach.graph_edge.mode;
        let runtime = Rc::clone(&self.runtime);
        if !runtime.borrow().profile().capabilities.contains(&mode) {
            let mut result = BotMoveResult::new();
            result.failure = true;
            return Some(result);
        }
        let weapon_mode = match mode {
            TravelMode::RocketJump => Some(TravelWeaponMode::RocketJump),
            TravelMode::BfgJump => Some(TravelWeaponMode::BfgJump),
            TravelMode::Grapple => Some(TravelWeaponMode::Grapple),
            _ => None,
        };
        if let Some(weapon_mode) = weapon_mode {
            let required =
                mode != TravelMode::Grapple || (self.host.lib_var("offhandGrapple") as i64) == 0;
            if required
                && self
                    .host
                    .travel_weapon(state.client(), weapon_mode)
                    .is_none()
            {
                let mut result = BotMoveResult::new();
                result.failure = true;
                return Some(result);
            }
        }
        match reach.travel_type & travel_type::MASK {
            t if t == travel_type::WALK => {
                let boarding = runtime.borrow().boarding_elevator(reach.graph_edge.to);
                if !airborne
                    && boarding.as_ref().is_some_and(|b| {
                        b.platform.phase != crate::navigation::ElevatorPhase::Bottom
                    })
                {
                    let edge = boarding.unwrap().edge;
                    let described = self.with_graph(|graph| graph.describe(&edge));
                    if !self.on_mover(state, &described) && !self.mover_down(&described) {
                        let mut retargeted = described.clone();
                        retargeted.start = reach.start;
                        retargeted.graph_edge = reach.graph_edge.clone();
                        return Some(travel_elevator(self, state, &retargeted));
                    }
                }
                Some(travel_walk(self, state, reach))
            }
            t if t == travel_type::CROUCH => {
                if airborne {
                    None
                } else {
                    Some(travel_crouch(self, state, reach))
                }
            }
            t if t == travel_type::BARRIERJUMP => {
                if airborne {
                    Some(finish_travel_barrier_jump(self, state, reach))
                } else {
                    Some(travel_barrier_jump(self, state, reach))
                }
            }
            t if t == travel_type::LADDER => Some(travel_ladder(self, state, reach)),
            t if t == travel_type::WALKOFFLEDGE => {
                if airborne {
                    Some(finish_travel_walk_off_ledge(self, state, reach))
                } else {
                    Some(travel_walk_off_ledge(self, state, reach))
                }
            }
            t if t == travel_type::JUMP => {
                if airborne {
                    Some(finish_travel_jump(self, state, reach))
                } else {
                    Some(travel_jump(self, state, reach))
                }
            }
            t if t == travel_type::SWIM => Some(travel_swim(self, state, reach)),
            t if t == travel_type::WATERJUMP => {
                if airborne {
                    Some(finish_travel_water_jump(self, state, reach))
                } else {
                    Some(travel_water_jump(self, state, reach))
                }
            }
            t if t == travel_type::TELEPORT => {
                if airborne {
                    None
                } else {
                    Some(travel_teleport(self, state, reach))
                }
            }
            t if t == travel_type::ELEVATOR => {
                let boarding = runtime.borrow().boarding_elevator(reach.graph_edge.from);
                let selected = match boarding {
                    Some(b)
                        if b.platform.phase != crate::navigation::ElevatorPhase::Bottom
                            && !self.on_mover(state, reach)
                            && !self.mover_down(reach) =>
                    {
                        TravelReachability {
                            graph_edge: reach.graph_edge.clone(),
                            start: reach
                                .graph_edge
                                .hint
                                .as_ref()
                                .map(|hint| hint.funnel)
                                .unwrap_or(reach.start),
                            ..reach.clone()
                        }
                    }
                    _ => reach.clone(),
                };
                if airborne {
                    Some(finish_travel_elevator(self, state, &selected))
                } else {
                    Some(travel_elevator(self, state, &selected))
                }
            }
            t if t == travel_type::GRAPPLEHOOK => Some(travel_grapple_calls(self, state, reach)),
            t if t == travel_type::ROCKETJUMP => {
                if airborne {
                    Some(finish_travel_weapon_jump(self, state, reach))
                } else {
                    Some(travel_rocket_jump(self, state, reach))
                }
            }
            t if t == travel_type::BFGJUMP => {
                if airborne {
                    Some(finish_travel_weapon_jump(self, state, reach))
                } else {
                    Some(travel_bfg_jump(self, state, reach))
                }
            }
            t if t == travel_type::JUMPPAD => {
                if airborne {
                    Some(finish_travel_jump_pad(self, state, reach))
                } else {
                    Some(travel_jump_pad(self, state, reach))
                }
            }
            t if t == travel_type::FUNCBOB => {
                if self.model_info(reach.face & 0xffff).is_none() {
                    // BotFuncBobStartEnd prints and returns; the port ends the reachability instead of consuming its undefined origin.
                    self.print(
                        1,
                        &format!(
                            "BotFuncBobStartEnd: no entity with model {}\n",
                            reach.face & 0xffff
                        ),
                    );
                    let mut result = BotMoveResult::new();
                    result.failure = true;
                    state.set_reachability_time(0.0);
                    return Some(result);
                }
                if airborne {
                    Some(finish_travel_func_bobbing(self, state, reach))
                } else {
                    Some(travel_func_bobbing(self, state, reach))
                }
            }
            _ => panic!(
                "Source bot travel {} has no implemented action routine",
                reach.travel_type & travel_type::MASK
            ),
        }
    }

    pub fn move_to_goal(
        &mut self,
        result: &mut BotMoveResult,
        state: &mut BotMoveState,
        goal: Option<BotGoal>,
        travel_flags: i32,
    ) {
        reset_grapple_calls(self, state);
        let Some(goal) = goal else {
            result.failure = true;
            return;
        };
        let mut result_flags = 0i32;
        state.set_move_flags(
            state.move_flags()
                & !(BotMoveFlag::Swimming as i32 | BotMoveFlag::AgainstLadder as i32),
        );
        if self.on_ground(state) {
            state.set_move_flags(state.move_flags() | BotMoveFlag::OnGround as i32);
        }
        if (state.move_flags() & BotMoveFlag::OnGround as i32) != 0 {
            let entity = self.on_top_of_entity(state);
            if entity != -1 {
                let model_number = BotTravelHost::entity_model_index(&self.host, entity);
                let kind = self.model_info(model_number).and_then(|m| m.kind_enum());
                if matches!(
                    kind,
                    Some(BotTravelModelKind::Elevator) | Some(BotTravelModelKind::Bobbing)
                ) {
                    let type_ = if kind == Some(BotTravelModelKind::Elevator) {
                        travel_type::ELEVATOR
                    } else {
                        travel_type::FUNCBOB
                    };
                    let prior = self.reachability(state.last_reachability());
                    let matches = prior.as_ref().is_some_and(|p| {
                        (p.travel_type & travel_type::MASK) == type_
                            && (p.face & 0xffff) == model_number
                    });
                    if !matches {
                        let edge = self.runtime.borrow().mover_edge(model_number as u32);
                        let Some(edge) = edge else {
                            result.blocked = true;
                            result.block_entity = entity;
                            result.flags |= BotMoveResultFlag::OnTopOfObstacle as i32;
                            return;
                        };
                        state.set_last_reachability(self.with_graph(|graph| graph.handle(&edge)));
                        let described = self.with_graph(|graph| graph.describe(&edge));
                        state.set_reachability_time(f(
                            f(self.time()) + reachability_time(&described)
                        ));
                    }
                    result.flags |= if kind == Some(BotTravelModelKind::Elevator) {
                        BotMoveResultFlag::OnTopOfElevator as i32
                    } else {
                        BotMoveResultFlag::OnTopOfFuncBob as i32
                    };
                } else if matches!(
                    kind,
                    Some(BotTravelModelKind::Door) | Some(BotTravelModelKind::Static)
                ) {
                    state.set_area(
                        self.navigation
                            .fuzzy_point_reachability_area(state.origin()),
                    );
                    if self.navigation.area(state.area()).reachable_area_count == 0 {
                        result.blocked = true;
                        result.block_entity = entity;
                        result.flags |= BotMoveResultFlag::OnTopOfObstacle as i32;
                        return;
                    }
                } else {
                    result.blocked = true;
                    result.block_entity = entity;
                    result.flags |= BotMoveResultFlag::OnTopOfObstacle as i32;
                    return;
                }
            }
        }
        if self.navigation.swimming(state.origin()) {
            state.set_move_flags(state.move_flags() | BotMoveFlag::Swimming as i32);
        }
        if self.against_ladder(state) {
            state.set_move_flags(state.move_flags() | BotMoveFlag::AgainstLadder as i32);
        }
        if (state.move_flags()
            & (BotMoveFlag::OnGround as i32
                | BotMoveFlag::Swimming as i32
                | BotMoveFlag::AgainstLadder as i32))
            != 0
        {
            state.set_area(
                self.navigation
                    .fuzzy_point_reachability_area(state.origin()),
            );
            let riding = self.reachability(state.last_reachability());
            if let Some(riding) = &riding {
                if matches!(
                    riding.graph_edge.source,
                    crate::navigation::NavigationSource::Nav { .. }
                ) && riding.graph_edge.source_travel_type == KEX_TRAVEL_ELEVATOR
                    && self.on_mover(state, riding)
                {
                    state.set_area(self.with_graph(|graph| graph.area(riding.graph_edge.from)));
                    state.set_reachability_time(f(f(self.time()) + 5.0));
                }
            }
            if state.area() == 0 {
                result.failure = true;
                result.blocked = true;
                result.block_entity = 0;
                result.result_type = BotMoveResultType::InSolidArea as i32;
                return;
            }
            if state.area() == goal.area {
                let goal_result = self.move_in_goal_area(state, &goal);
                copy_result(result, &goal_result);
                return;
            }
            let mut number = state.last_reachability();
            let prior = self.reachability(number);
            if prior.is_none() {
                number = 0;
            } else if let Some(prior) = prior {
                let type_ = prior.travel_type & travel_type::MASK;
                let allowed = (travel_flag_for_type(prior.travel_type) & travel_flags) != 0
                    && self.runtime.borrow().edge_allowed(
                        &prior.graph_edge,
                        &NavRouteQuery::new(prior.start, prior.end),
                    );
                if !allowed {
                    number = 0;
                } else if type_ == travel_type::GRAPPLEHOOK {
                    if ((state.reachability_time() as f64) < f(self.time()))
                        || (state.move_flags() & BotMoveFlag::GrappleReset as i32) != 0
                    {
                        number = 0;
                    }
                } else if type_ == travel_type::ELEVATOR || type_ == travel_type::FUNCBOB {
                    if (result.flags & BotMoveResultFlag::OnTopOfFuncBob as i32) != 0 {
                        state.set_reachability_time(f(f(self.time()) + 5.0));
                    }
                    if state.area() == prior.area
                        || ((state.reachability_time() as f64) < f(self.time()))
                    {
                        number = 0;
                    }
                } else if state.last_goal_area() != goal.area
                    || ((state.reachability_time() as f64) < f(self.time()))
                    || state.last_area() != state.area()
                {
                    number = 0;
                }
            }
            if number == 0 {
                state.set_walk_edge(None);
                let (selected, flags) = self.with_graph(|graph| {
                    graph.select(Some(state), goal, travel_flags, travel_flags, None)
                });
                result_flags = flags;
                number = selected;
                state.set_reach_area(state.area());
                state.set_jump_reach(0);
                state.set_move_flags(state.move_flags() & !(BotMoveFlag::GrappleReset as i32));
                if let Some(reach) = self.reachability(number) {
                    state.set_reachability_time(f(f(self.time()) + reachability_time(&reach)));
                    self.add_to_avoid_reach(state, number, 6.0);
                }
            }
            state.set_last_reachability(number);
            state.set_last_goal_area(goal.area);
            state.set_last_area(state.area());
            match self.reachability(number) {
                None => {
                    result.failure = true;
                    result.flags |= result_flags;
                }
                Some(prior) => {
                    if let Some(moved) = self.travel(state, &prior, false) {
                        copy_result(result, &moved);
                    }
                    result.travel_type = prior.travel_type;
                    result.flags |= result_flags;
                }
            }
        } else {
            let end = ma(
                state.origin(),
                f(-2.0 * state.think_time() as f64),
                state.velocity(),
            );
            let areas = self.navigation.trace_areas(state.origin(), end, 16);
            for (crossing_area, _point) in areas.into_iter().rev() {
                if (self.navigation.area(crossing_area).contents & 128) == 0 {
                    continue;
                }
                // C passes the extrapolated `end` as the origin for the avoid-spot test.
                let (selected, _flags) = self.with_graph(|graph| {
                    graph.select(
                        Some(state),
                        goal,
                        travel_flags,
                        travel_flags::JUMPPAD,
                        Some(SelectionStart {
                            area: crossing_area,
                            origin: end,
                            last_goal_area: state.last_goal_area(),
                            last_area: state.last_area(),
                            avoid: Some(state.clone()),
                        }),
                    )
                });
                let fallback = self.with_graph(|graph| {
                    graph.outgoing(crossing_area).into_iter().find(|reach| {
                        (reach.travel_type & travel_type::MASK) == travel_type::JUMPPAD
                    })
                });
                let number = if selected != 0 {
                    selected
                } else {
                    fallback
                        .map(|reach| self.with_graph(|graph| graph.handle(&reach.graph_edge)))
                        .unwrap_or(0)
                };
                if number != 0 {
                    state.set_last_reachability(number);
                    state.set_last_area(crossing_area);
                    break;
                }
            }
            if let Some(reach) = self.reachability(state.last_reachability()) {
                if let Some(moved) = self.travel(state, &reach, true) {
                    copy_result(result, &moved);
                }
                result.travel_type = reach.travel_type;
            }
        }
        if result.blocked {
            let blocked_time = f(10.0 * state.think_time() as f64);
            state.set_reachability_time(f(state.reachability_time() as f64 - blocked_time));
        }
        state.set_last_origin(state.origin());
    }
}

impl<'a, 's, H: BotTravelHost + SourceBotNavigationHost> BotTravelContext
    for TravelStep<'a, 's, H>
{
    fn variable(&self, name: BotMovementVariableName) -> f32 {
        self.variable_named(name)
    }

    fn time(&self) -> f64 {
        self.time()
    }

    fn print(&self, severity: u8, text: &str) {
        self.print(severity, text)
    }

    fn area_presence(&self, area: i32) -> i32 {
        self.area_presence(area)
    }

    fn point_area(&self, point: Vec3) -> i32 {
        self.point_area(point)
    }

    fn point_contents(&self, point: Vec3) -> i32 {
        self.point_contents(point)
    }

    fn reachability(&self, number: i32) -> Option<TravelReachability> {
        self.reachability(number)
    }

    fn model_info(&self, model: i32) -> Option<BotTravelModel> {
        self.model_info(model)
    }

    fn on_mover(&self, state: &BotMoveState, reach: &TravelReachability) -> bool {
        self.on_mover(state, reach)
    }

    fn mover_down(&self, reach: &TravelReachability) -> bool {
        self.mover_down(reach)
    }

    fn weapon(&self, client: i32, mode: TravelWeaponMode) -> i32 {
        self.weapon(client, mode)
    }

    fn vector_to_angles(&self, direction: Vec3) -> Vec3 {
        self.vector_to_angles(direction)
    }

    fn gap_distance(&self, origin: Vec3, direction: Vec3, entity: i32) -> f64 {
        self.gap_distance(origin, direction, entity)
    }

    fn check_barrier_jump(
        &mut self,
        state: &mut BotMoveState,
        direction: Vec3,
        speed: f64,
    ) -> bool {
        self.check_barrier_jump(state, direction, speed)
    }

    fn check_blocked(
        &mut self,
        state: &mut BotMoveState,
        direction: Vec3,
        bottom: bool,
        result: &mut BotMoveResult,
    ) {
        self.check_blocked(state, direction, bottom, result)
    }

    fn jump_run_start(&self, state: &BotMoveState, reach: &TravelReachability) -> Vec3 {
        self.jump_run_start(state, reach)
    }

    fn jump_speed(
        &self,
        _state: &BotMoveState,
        start: Vec3,
        end: Vec3,
        initial_vertical_velocity: f64,
    ) -> (bool, f64) {
        self.jump_speed(start, end, initial_vertical_velocity)
    }

    fn air_control(&self, state: &BotMoveState, goal: Vec3) -> (bool, Vec3, f64) {
        self.air_control(state, goal)
    }
}

pub struct SourceBotTravel<'a, H: BotTravelHost + SourceBotNavigationHost> {
    host: H,
    navigation: SharedNavigation<'a, H>,
}

impl<'a, H: BotTravelHost + SourceBotNavigationHost> SourceBotTravel<'a, H> {
    pub fn new(host: H, navigation: SharedNavigation<'a, H>) -> SourceBotTravel<'a, H> {
        SourceBotTravel { host, navigation }
    }

    fn step<'b>(&'b mut self, actions: &'b mut BotActionBuffer<'a>) -> TravelStep<'a, 'b, H> {
        TravelStep {
            host: self.host.clone(),
            navigation: Rc::clone(&self.navigation),
            runtime: self.navigation.graph_rc(),
            actions,
        }
    }

    pub fn move_in_direction<'b>(
        &'b mut self,
        actions: &'b mut BotActionBuffer<'a>,
        state: &mut BotMoveState,
        direction: Vec3,
        speed: f64,
        move_type: i32,
    ) -> bool {
        self.step(actions)
            .move_in_direction(state, direction, speed, move_type)
    }

    pub fn move_to_goal<'b>(
        &'b mut self,
        result: &mut BotMoveResult,
        actions: &'b mut BotActionBuffer<'a>,
        state: &mut BotMoveState,
        goal: Option<BotGoal>,
        travel_flags: i32,
    ) {
        result.failure = false;
        result.result_type = 0;
        result.blocked = false;
        result.block_entity = 0;
        result.travel_type = 0;
        result.flags = 0;
        self.step(actions)
            .move_to_goal(result, state, goal, travel_flags);
    }
}
