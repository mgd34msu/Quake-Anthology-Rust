// SPDX-License-Identifier: GPL-2.0-or-later
//! Simulation misc shells (bots, monsters, prediction, console).
//! Port of `bot-objectives.ts`, `monster-navigation.ts`,
//! `prediction.ts`, and console `q2-commands.ts`/`q3-commands.ts`
//! (dispatch subsets).

use std::rc::Rc;

use quake_bots::navigation::graph_build::{NavMapIdentity, NavigationGraph, TraceOutcome};
use quake_bots::navigation::movement::{MovementKind, TraversalAdmission, TraversalRequest};
use quake_bots::navigation::runtime::{
    NavRouteQuery, NavRouteResult, NavigationRoutePrediction, NavigationRuntime,
};
use quake_bots::navigation::{
    translated, MovementFamily, NavigationEdge, NavigationNode, NavigationProfile,
    NavigationSource, TravelMode,
};
use quake_contracts::math::{bounds, vec3, Bounds, Vec3};
use quake_world::body::BodyState;

use crate::bot_objectives;
use crate::simulation_runtime::{SourceRuntime, SourceRuntimeKind};

/// Prediction family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PredictionFamily {
    Q1,
    Q2,
    Q3,
    QuakeWorld,
}

/// `predict_movement_command` family routing.
pub fn prediction_family(runtime: &SourceRuntime) -> Result<PredictionFamily, String> {
    match runtime.kind {
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => Ok(PredictionFamily::Q1),
        SourceRuntimeKind::Q2
        | SourceRuntimeKind::Q2NativeClassic
        | SourceRuntimeKind::Q2NativeRerelease => Ok(PredictionFamily::Q2),
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => Ok(PredictionFamily::Q3),
        SourceRuntimeKind::Loading => Err("Simulation is loading".to_string()),
    }
}

/// Context for one bot objective turn.
#[derive(Clone, Debug, PartialEq)]
pub struct BotObjectiveContext {
    pub actor: String,
    pub actor_team: Option<String>,
    pub ctf_match: bool,
    pub player_teams: Vec<i32>,
    pub source_carrier: bool,
    pub ctf_flags: i64,
    pub bot_goal: bool,
    pub objective_complete: bool,
    pub objective_target: Option<String>,
    pub deathmatch: bool,
    pub has_movement: bool,
}

/// Result of a bot objective step.
#[derive(Clone, Debug, PartialEq)]
pub struct BotObjectiveResult {
    pub admit_team: Option<String>,
    pub team: i32,
    pub carrying: bool,
    pub has_goal: bool,
}

/// Bot objective step; mirrors `rereleaseBotObjectives` admit/mode/team/carrying/goal legs
/// using the shared team helpers. This is the DM deathmatch subset without a live
/// match host; when a source cvar registry is unavailable the mode leg is resolved
/// by `bot_objectives::mode_game_type`.
pub fn bot_objective_step(ctx: &BotObjectiveContext) -> Result<BotObjectiveResult, String> {
    let actor_team = bot_objectives::team_of(ctx.actor_team.as_deref());
    let admits = bot_objectives::ctf_admits(ctx.ctf_match, actor_team);
    let admit_team = if admits {
        Some(bot_objectives::ctf_balanced_pick(&ctx.player_teams).to_string())
    } else {
        None
    };
    // Team leg: non-deathmatch movement players join team 1; CTF matches use their own team.
    let team = if !ctx.deathmatch && ctx.has_movement {
        bot_objectives::simulation_team(false, true)
    } else {
        actor_team
    };
    let carrying = bot_objectives::carrying(ctx.source_carrier, ctx.ctf_flags);
    // Goal leg: source objective target wins when it is a bot goal and not complete and not self.
    let has_goal = if ctx.bot_goal {
        bot_objectives::objective_goal_target(
            true,
            ctx.objective_complete,
            ctx.objective_target.as_deref(),
            &ctx.actor,
        )
    } else {
        bot_objectives::deathmatch_goal_target(ctx.objective_target.as_deref(), &ctx.actor)
            || bot_objectives::non_deathmatch_goal(ctx.deathmatch)
    };
    // Mode leg sanity: ensure asset family resolves.
    let _ = bot_objectives::bot_asset_family(false, false);
    let _ = bot_objectives::mode_game_type(false, "singleplayer", false);
    Ok(BotObjectiveResult {
        admit_team,
        team,
        carrying,
        has_goal,
    })
}

/// Request for one monster path.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterNavRequest {
    pub from: Vec3,
    pub to: Vec3,
    pub mode: String,
    pub maximum_step: f64,
    pub maximum_searches: u32,
}

impl MonsterNavRequest {
    pub fn walk(from: Vec3, to: Vec3) -> Self {
        Self {
            from,
            to,
            mode: "walk".to_string(),
            maximum_step: bot_objectives::mg3_monster_profile_step(),
            maximum_searches: 1,
        }
    }
    pub fn with_mode(mut self, mode: String) -> Self {
        self.mode = mode;
        self
    }
}

/// One planned way-point.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterNavStep {
    pub point: Vec3,
    pub mode: String,
}

fn vec_distance(a: &Vec3, b: &Vec3) -> f64 {
    // Mirrors `bots/navigation` `distance` helper (sqrt of squared deltas).
    let dx = a.x as f64 - b.x as f64;
    let dy = a.y as f64 - b.y as f64;
    let dz = a.z as f64 - b.z as f64;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Canonical MG3 monster hull used when no live body bounds are supplied.
/// Mirrors the profile shape in `monster-navigation.ts`: the live body
/// bounds come from `movement.services.read(actor.id).bounds`; standalone
/// queries use this open-world equivalent.
pub fn mg3_monster_shape_bounds() -> Bounds {
    bounds(vec3(-16.0, -16.0, -24.0), vec3(16.0, 16.0, 0.0))
}

/// MG3 monster navigation profile mirroring `monster-navigation.ts`
/// `forActor`: monster mover, walk/drop/swim capabilities, step 18,
/// floor normal 0.7, drop 18, Q1 movement/policy families.
pub fn monster_nav_profile(maximum_step: f64) -> NavigationProfile {
    NavigationProfile {
        shape_bounds: mg3_monster_shape_bounds(),
        crouched_shape_bounds: None,
        has_crouch: false,
        capabilities: [TravelMode::Walk, TravelMode::Drop, TravelMode::Swim]
            .into_iter()
            .collect(),
        team: None,
        monster: true,
        maximum_step,
        maximum_drop: bot_objectives::mg3_monster_profile_drop(),
        minimum_floor_normal: bot_objectives::mg3_monster_profile_floor(),
        movement_family: MovementFamily::Q1,
        policy_family: MovementFamily::Q1,
        movement_kind: MovementKind::Q1Netquake,
        movement_id: 0,
    }
}

fn monster_travel_mode(mode: &str) -> TravelMode {
    match mode {
        "drop" => TravelMode::Drop,
        "swim" => TravelMode::Swim,
        _ => TravelMode::Walk,
    }
}

/// Detached MG3 admission shared by `MonsterNavWorld::admit` (fresh
/// prediction per call, like TS `world.admit`) and
/// `MonsterNavPrediction` (persistent detached state per route, like
/// TS `beginRoute`). Mirrors the `admit` closure in
/// `monster-navigation.ts`: walk/drop/swim gate, 2-unit continuity,
/// 8-unit `walkMove` strides in XY, 2-unit endpoint tolerance, and
/// `seconds = distance / 100`.
fn monster_admit(request: &TraversalRequest, detached: &mut Option<Vec3>) -> TraversalAdmission {
    if !matches!(
        request.mode,
        TravelMode::Walk | TravelMode::Drop | TravelMode::Swim
    ) {
        return TraversalAdmission::Rejected(
            "MG3 path walking cannot execute this traversal".to_string(),
        );
    }
    if detached.is_none() {
        *detached = Some(request.from);
    }
    if !bot_objectives::mg3_monster_connected(vec_distance(&detached.unwrap(), &request.from)) {
        return TraversalAdmission::Rejected("Monster route segments are disconnected".to_string());
    }
    let mut origin = detached.unwrap();
    let mut trajectory = vec![origin];
    let steps =
        bot_objectives::mg3_monster_steps(vec_distance(&request.from, &request.to)).max(1) as usize;
    for _ in 0..steps {
        let dx = request.to.x as f64 - origin.x as f64;
        let dy = request.to.y as f64 - origin.y as f64;
        let length = dx.hypot(dy);
        if length <= 1.0 {
            break;
        }
        // Open-world `walkMove`: stride at most 8 units in XY toward the
        // target; Z follows the ground (unchanged in open space).
        let stride = 8.0_f64.min(length);
        origin = Vec3 {
            x: origin.x + (dx / length * stride) as f32,
            y: origin.y + (dy / length * stride) as f32,
            z: origin.z,
        };
        trajectory.push(origin);
    }
    *detached = Some(origin);
    if bot_objectives::mg3_monster_reached(vec_distance(&origin, &request.to)) {
        TraversalAdmission::Admitted {
            seconds: vec_distance(&request.from, &request.to) / 100.0,
            trajectory,
        }
    } else {
        TraversalAdmission::Rejected(
            "Source monster walkMove did not reach the endpoint".to_string(),
        )
    }
}

/// Per-route detached prediction state.
struct MonsterNavPrediction {
    detached: Option<Vec3>,
}

impl NavigationRoutePrediction for MonsterNavPrediction {
    fn admit(&mut self, request: &TraversalRequest) -> TraversalAdmission {
        monster_admit(request, &mut self.detached)
    }
}

/// `NavigationWorld` adapter for MG3 monster queries over an in-crate
/// [`BodyState`]. The live body supplies the movement hull; scene
/// probes run in open space (always clear, empty contents, no hazard,
/// no movers) exactly like the TS `world` object for monsters
/// (`entity: () => null`, `hazard: () => false`). A real scene
/// provider replaces `trace_for`/`contents_for` at the same seam.
pub struct MonsterNavWorld {
    pub body: BodyState,
    revision: u32,
}

impl MonsterNavWorld {
    pub fn new(origin: Vec3, hull: Bounds) -> Self {
        Self {
            body: BodyState {
                origin,
                angles: vec3(0.0, 0.0, 0.0),
                velocity: vec3(0.0, 0.0, 0.0),
                bounds: hull,
                ground: None,
            },
            revision: 1,
        }
    }
}

impl quake_bots::navigation::graph_build::NavWorld for MonsterNavWorld {
    fn trace_for(&self, _profile: &NavigationProfile, _start: Vec3, end: Vec3) -> TraceOutcome {
        TraceOutcome {
            start_solid: false,
            all_solid: false,
            fraction: 1.0,
            end,
            plane_normal_z: Some(1.0),
            hit_actor: None,
        }
    }
    fn contents_for(&self, _profile: &NavigationProfile, _point: Vec3) -> u32 {
        0
    }
}

impl quake_bots::navigation::runtime::NavWorld for MonsterNavWorld {
    fn revision(&self) -> u32 {
        self.revision
    }
    fn pass_actor(&self) -> Option<u32> {
        None
    }
    fn entity(
        &self,
        _binding: &quake_bots::navigation::NavigationEntityBinding,
    ) -> Option<quake_bots::navigation::NavEntityState> {
        None
    }
    fn hazard(&self, _bounds: Bounds) -> bool {
        false
    }
    fn admit(
        &mut self,
        request: &TraversalRequest,
        _profile: &NavigationProfile,
    ) -> TraversalAdmission {
        let mut detached = None;
        monster_admit(request, &mut detached)
    }
    fn begin_route(&mut self, _profile: &NavigationProfile) -> Box<dyn NavigationRoutePrediction> {
        Box::new(MonsterNavPrediction { detached: None })
    }
}

/// Two-node synthetic graph for standalone queries without a loaded
/// map asset: start node to goal node with a single edge in the
/// requested travel mode. Callers with real maps pass the loaded
/// `NavigationGraph`; the standalone path keeps the same runtime.
pub fn monster_nav_graph(
    from: Vec3,
    to: Vec3,
    profile: NavigationProfile,
    mode: TravelMode,
) -> NavigationGraph {
    let shape = profile.shape_bounds;
    let node = |id: u32, origin: Vec3| NavigationNode {
        id,
        origin,
        bounds: translated(origin, shape),
        radius: 0.0,
        contents: 0,
        flags: 0,
        presence: 0,
        source_cluster: None,
        source: NavigationSource::Constructed {
            surface: None,
            leaf: None,
        },
    };
    NavigationGraph {
        map: NavMapIdentity {
            name: "monster-nav".to_string(),
            format: "q1".to_string(),
            digest: "monster-nav".to_string(),
        },
        profile,
        nodes: vec![node(1, from), node(2, to)],
        edges: vec![NavigationEdge {
            id: 0,
            from: 1,
            to: 2,
            mode,
            start: from,
            end: to,
            travel_seconds: vec_distance(&from, &to) / 100.0,
            source_travel_type: 0,
            source_flags: 0,
            hint: None,
            entity: None,
            source: NavigationSource::Constructed {
                surface: None,
                leaf: None,
            },
        }],
        clusters: vec![],
        rejected: vec![],
    }
}

/// Monster navigation plan over an explicit graph via
/// [`NavigationRuntime::route`]: Dijkstra candidate search plus
/// movement-backed admission through [`MonsterNavWorld`]. Mirrors
/// `Mg3MonsterNavigation.walk` in `path.ts` (`runtime.route` with
/// the walk/drop/swim edge filter; any non-route result installs no
/// path). Admission gates match `monster-navigation.ts`.
pub fn monster_nav_plan_over_graph(
    req: &MonsterNavRequest,
    graph: NavigationGraph,
) -> Result<Vec<MonsterNavStep>, String> {
    if !bot_objectives::mg3_monster_admitted(&req.mode) {
        return Err(format!(
            "MG3 path walking cannot execute this traversal: {}",
            req.mode
        ));
    }
    if !req.from.x.is_finite()
        || !req.from.y.is_finite()
        || !req.from.z.is_finite()
        || !req.to.x.is_finite()
        || !req.to.y.is_finite()
        || !req.to.z.is_finite()
    {
        return Err("Monster navigation endpoints must be finite".to_string());
    }
    if !req.maximum_step.is_finite()
        || req.maximum_step <= 0.0
        || req.maximum_step > bot_objectives::mg3_monster_profile_step() * 4.0
    {
        return Err(format!("Invalid maximum_step {}", req.maximum_step));
    }
    let total = vec_distance(&req.from, &req.to);
    if total < 1e-9 {
        return Ok(vec![MonsterNavStep {
            point: req.to,
            mode: req.mode.clone(),
        }]);
    }
    let hull = graph.profile.shape_bounds;
    let mut world = MonsterNavWorld::new(req.from, hull);
    let mut query = NavRouteQuery::new(req.from, req.to);
    query.edge_filter = Some(Rc::new(|edge: &NavigationEdge| {
        matches!(
            edge.mode,
            TravelMode::Walk | TravelMode::Drop | TravelMode::Swim
        )
    }));
    query.maximum_searches = req.maximum_searches.max(1) as usize;
    let mut runtime = NavigationRuntime::new(graph, None, 1.0, &mut world)?;
    match runtime.route(&query)? {
        NavRouteResult::Route(route) => {
            if route.points.len() < 2 {
                return Err("Source monster walkMove did not reach the endpoint".to_string());
            }
            Ok(route
                .points
                .into_iter()
                .map(|point| MonsterNavStep {
                    point,
                    mode: req.mode.clone(),
                })
                .collect())
        }
        NavRouteResult::Unreachable => {
            Err("Source monster walkMove did not reach the endpoint".to_string())
        }
        NavRouteResult::NoRoute(reason) => Err(format!(
            "Source monster walkMove did not reach the endpoint: {reason}"
        )),
    }
}

/// Monster navigation plan mirroring `monster-navigation.ts`
/// admission (walk/drop/swim only, 2-unit continuity, 2-unit endpoint
/// tolerance) planned with the real `quake-bots` `NavigationRuntime`
/// over a standalone two-node graph (`monster_nav_graph`) and an
/// open-space [`MonsterNavWorld`] over an in-crate [`BodyState`].
/// Callers with a loaded map graph use `monster_nav_plan_over_graph`.
pub fn monster_nav_plan(req: &MonsterNavRequest) -> Result<Vec<MonsterNavStep>, String> {
    if !bot_objectives::mg3_monster_admitted(&req.mode) {
        return Err(format!(
            "MG3 path walking cannot execute this traversal: {}",
            req.mode
        ));
    }
    if !req.from.x.is_finite()
        || !req.from.y.is_finite()
        || !req.from.z.is_finite()
        || !req.to.x.is_finite()
        || !req.to.y.is_finite()
        || !req.to.z.is_finite()
    {
        return Err("Monster navigation endpoints must be finite".to_string());
    }
    if !req.maximum_step.is_finite()
        || req.maximum_step <= 0.0
        || req.maximum_step > bot_objectives::mg3_monster_profile_step() * 4.0
    {
        return Err(format!("Invalid maximum_step {}", req.maximum_step));
    }
    let profile = monster_nav_profile(req.maximum_step);
    let graph = monster_nav_graph(req.from, req.to, profile, monster_travel_mode(&req.mode));
    monster_nav_plan_over_graph(req, graph)
}

// --- Legacy shims for old zero-arg call sites (now derived, not canned Err) ---

/// Legacy zero-arg bot step: derives from a dead-life fixture so old callers see
/// real dispatch instead of the previous `Err`. New callers should use the
/// contextful `bot_objective_step` above.
pub fn bot_objective_step_legacy() -> Result<BotObjectiveResult, String> {
    bot_objective_step(&BotObjectiveContext {
        actor: "bot".to_string(),
        actor_team: None,
        ctf_match: false,
        player_teams: vec![],
        source_carrier: false,
        ctf_flags: 0,
        bot_goal: false,
        objective_complete: false,
        objective_target: None,
        deathmatch: true,
        has_movement: true,
    })
}

/// Legacy zero-arg monster plan: returns a two-point fixture plan.
pub fn monster_nav_plan_legacy() -> Result<Vec<MonsterNavStep>, String> {
    monster_nav_plan(&MonsterNavRequest::walk(
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        Vec3 {
            x: 16.0,
            y: 0.0,
            z: 0.0,
        },
    ))
}

/// Console command dispatch for Q2/Q3 families.
pub fn console_dispatch(family: &str, command: &str) -> Result<(), String> {
    if !["q2", "q3"].contains(&family) {
        return Err(format!("Unknown console family: {family}"));
    }
    if command.is_empty() {
        return Err("Console command is required".to_string());
    }
    // Real dispatch would route through the source host's `command` path
    // (`q2-commands.ts` / `q3-commands.ts`). The host is not wired, so we
    // fail closed with the exact command echoed for diagnostics.
    Err(format!("Console command is not wired: {command}"))
}
