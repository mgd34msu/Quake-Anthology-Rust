// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot prediction probes.
//! Port of `src/app/bootstrap/simulation/bot-prediction.ts`:
//! the gap/liquid probes from `AAS_PredictClientMovement`.

use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::movement::{
    MovementInput, MovementOutcome, MovementProvider, MovementResult, MovementServices,
    Q2RereleaseMovementResult,
};
use quake_contracts::scene_trace::{
    PointContentsQuery, PointContentsResult, QueryTarget, SceneQueries, TraceQuery, TraceShape,
};

use quake_bots::behavior::prediction::{
    project_bot_movement, BotMovementProjection, BotMovementProjectionResult, BotMovementStop,
};
use quake_bots::behavior::q3::navigation::BotMovementPrediction;
use quake_bots::navigation::aas::{aas_point_area, AasAsset};
use quake_bots::navigation::aas_prediction_stop::aas_prediction_stop;
use quake_bots::navigation::runtime::NavigationRuntime;

use crate::player_movement_helpers::{
    movement_observation, player_crouched_bounds, player_trace_policy, LocomotionPlayer,
    MovementMedium,
};

/// Maximum player step.
pub const PHYS_MAXSTEP: f64 = 18.0;

/// Maximum barrier.
pub const PHYS_MAXBARRIER: f64 = 32.0;

/// `SE_GAP` event bit.
pub const SE_GAP: i32 = 64;

/// `SE_HITBOUNDINGBOX` event bit.
pub const SE_HITBOUNDINGBOX: i32 = 2048;

/// `atGap`: a crouch-box trace below the origin that finds no
/// floor within one step.
pub fn at_gap(start_solid: bool, end_z: f64, origin_z: f64, liquid_below: bool) -> bool {
    !start_solid && end_z < origin_z - PHYS_MAXSTEP - 1.0 && !liquid_below
}

/// `liquidBelow`: Q1 uses contents == -3; Q2 and Q3 use bit 32.
pub fn liquid_below(kind: &str, contents: i32, merged: Option<i32>) -> bool {
    if kind == "q1" {
        contents == -3
    } else {
        let value = if kind == "q2" {
            merged.unwrap_or(0)
        } else {
            contents
        };
        value & 32 != 0
    }
}

/// Presence pose override: presence 4 forces sail pose z.
pub fn presence_pose_z(presence: i32, command_z: f64) -> f64 {
    if presence == 4 {
        -400.0
    } else {
        command_z
    }
}

/// `boxesOverlap`: AABB overlap test.
pub fn boxes_overlap(a_min: [f64; 3], a_max: [f64; 3], b_min: [f64; 3], b_max: [f64; 3]) -> bool {
    a_min[0] <= b_max[0]
        && a_max[0] >= b_min[0]
        && a_min[1] <= b_max[1]
        && a_max[1] >= b_min[1]
        && a_min[2] <= b_max[2]
        && a_max[2] >= b_min[2]
}

/// Frame milliseconds for a prediction.
pub fn frame_milliseconds(frame_seconds: f64) -> i64 {
    (frame_seconds * 1000.0).round() as i64
}

// ---------------------------------------------------------------------------
// Live host layer (`predictApplicationBotMovement` from
// `src/app/bootstrap/simulation/bot-prediction.ts`).
//
// The TS composition wires the pure probes above into detached
// movement replay: the numeric-policy gate, the presence-4
// sail-pose input override, the AAS crossing stop, and the
// per-frame ground/medium/stop-area/gap/hitbox flag merge, all
// driving `projectBotMovement`. Rust keeps the replay in
// `quake-bots` (`project_bot_movement`) and the AAS stop in
// `aas_prediction_stop`; this layer supplies the host seams the
// composition reads through.
//
// Movement-base creation (`createPlayerMovementPrediction` in TS:
// combat lookup, Q3 source pool, arsenal runtime, provider
// assembly) has no in-crate seam and is not faked: callers supply
// the base projection (the `SharedSimulation` owner builds it from
// `frame_milliseconds` timing and `query.presence == 4`) and the
// simulation seam below resolves the recipe numeric policy and
// the shared scene. Navigation is supplied through
// `BotPredictionNavigationSeam` (bare `AasAsset` or a shared
// `NavigationRuntime`), mirroring `NavigationRuntime | AasAsset`.
// Scene traces in TS carry a numeric profile; Rust `SceneQueries`
// is numeric-free, so the numeric policy is a presence gate only.
// ---------------------------------------------------------------------------

/// Simulation seam for bot prediction: the recipe numeric policy
/// gate (`recipe.timing.find(...).numeric` in TS throws when absent)
/// and the shared scene (`simulation.scene` in TS).
pub trait BotPredictionSimulationSeam {
    /// Whether the source numeric policy exists for the selected movement.
    fn numeric_present(&self) -> bool;

    /// Shared scene for the gap/liquid probes.
    fn scene(&self) -> &dyn SceneQueries;
}

/// Navigation seam for bot prediction (`NavigationRuntime | AasAsset`
/// in TS): the AAS crossing stop and the per-frame area lookup.
pub trait BotPredictionNavigationSeam {
    /// AAS crossing stop (`aasPredictionStop`), or `None` when the
    /// graph has no AAS asset or no crossing fires on this frame.
    fn aas_stop(
        &self,
        start: Vec3,
        end: Vec3,
        frame: i32,
        events: i32,
        stop_area: i32,
    ) -> Option<BotMovementStop>;

    /// Point area (`NavigationRuntime.areaAt` or `aasPointArea`).
    fn area_at(&self, point: Vec3) -> Result<Option<i32>, String>;
}

impl BotPredictionNavigationSeam for AasAsset {
    fn aas_stop(
        &self,
        start: Vec3,
        end: Vec3,
        frame: i32,
        events: i32,
        stop_area: i32,
    ) -> Option<BotMovementStop> {
        aas_prediction_stop(self, start, end, frame, events, stop_area)
    }

    fn area_at(&self, point: Vec3) -> Result<Option<i32>, String> {
        aas_point_area(self, point).map(Some)
    }
}

impl<'a> BotPredictionNavigationSeam for std::rc::Rc<std::cell::RefCell<NavigationRuntime<'a>>> {
    fn aas_stop(
        &self,
        start: Vec3,
        end: Vec3,
        frame: i32,
        events: i32,
        stop_area: i32,
    ) -> Option<BotMovementStop> {
        let runtime = self.borrow();
        match runtime.graph_asset() {
            Some(asset) => aas_prediction_stop(asset, start, end, frame, events, stop_area),
            None => None,
        }
    }

    fn area_at(&self, point: Vec3) -> Result<Option<i32>, String> {
        self.borrow_mut()
            .area_at(point)
            .map(|node| node.map(|id| id as i32))
    }
}

/// `liquidBelow` over the shared scene: a point-contents query at
/// `point` classified by the `liquid_below` kernel.
pub fn liquid_below_scene(
    scene: &dyn SceneQueries,
    player: &LocomotionPlayer,
    point: Vec3,
) -> bool {
    let sample = scene.point_contents(&PointContentsQuery {
        point,
        target: QueryTarget::World,
        policy: player_trace_policy(player),
        pass_actor: None,
    });
    match sample {
        PointContentsResult::Q1 { contents } => liquid_below("q1", contents, None),
        PointContentsResult::Q2 { stored, merged } => liquid_below("q2", stored, Some(merged)),
        PointContentsResult::Q3 { contents } => liquid_below("q3", contents, None),
    }
}

/// `atGap` over the shared scene: a crouch-box trace below the origin
/// that finds no floor within one step (TS drops by
/// `48 + PHYS_MAXBARRIER`).
pub fn at_gap_scene(scene: &dyn SceneQueries, player: &LocomotionPlayer, origin: Vec3) -> bool {
    let end = Vec3 {
        x: origin.x,
        y: origin.y,
        z: origin.z - ((48.0 + PHYS_MAXBARRIER) as f32),
    };
    let trace = scene.trace(&TraceQuery {
        start: origin,
        end,
        shape: TraceShape::Box {
            bounds: player_crouched_bounds(player),
        },
        target: QueryTarget::World,
        policy: player_trace_policy(player),
        pass_actor: None,
    });
    let fields = trace.fields();
    at_gap(
        fields.start_solid,
        fields.end.z as f64,
        origin.z as f64,
        liquid_below_scene(scene, player, fields.end),
    )
}

/// Bounds of an active movement result (`MovementResultFields.bounds`),
/// or `None` when the projection removed its actor.
fn active_bounds(result: &MovementResult) -> Option<Bounds> {
    match result {
        MovementResult::Q1Netquake(MovementOutcome::Active { fields, .. }) => Some(fields.bounds),
        MovementResult::Q1Quakeworld(MovementOutcome::Active { fields, .. }) => Some(fields.bounds),
        MovementResult::Q2Classic(MovementOutcome::Active { fields, .. }) => Some(fields.bounds),
        MovementResult::Q2Rerelease(Q2RereleaseMovementResult::Active { fields, .. }) => {
            Some(fields.bounds)
        }
        MovementResult::Q3(MovementOutcome::Active { fields, .. }) => Some(fields.bounds),
        _ => None,
    }
}

/// `predictApplicationBotMovement` projection: delegates the movement
/// provider/services to the caller-supplied base projection
/// (`createPlayerMovementPrediction` in TS, owned by the
/// `SharedSimulation` host) and layers the presence-4 sail pose, the
/// AAS crossing stop, and the ground/medium/stop-area/gap/hitbox
/// flag merge on top, mirroring the TS `input`/`stop` closures.
pub struct ApplicationBotPrediction<'a> {
    base: &'a dyn BotMovementProjection,
    query: BotMovementPrediction,
    scene: &'a dyn SceneQueries,
    player: &'a LocomotionPlayer,
    navigation: &'a dyn BotPredictionNavigationSeam,
}

impl<'a> ApplicationBotPrediction<'a> {
    /// Compose a prediction over an existing base projection. The
    /// caller builds the base with `frame_milliseconds` timing and
    /// the presence crouch flag, as TS `createPlayerMovementPrediction`
    /// does.
    pub fn new(
        base: &'a dyn BotMovementProjection,
        query: BotMovementPrediction,
        scene: &'a dyn SceneQueries,
        player: &'a LocomotionPlayer,
        navigation: &'a dyn BotPredictionNavigationSeam,
    ) -> Self {
        Self {
            base,
            query,
            scene,
            player,
            navigation,
        }
    }
}

impl<'a> BotMovementProjection for ApplicationBotPrediction<'a> {
    fn provider(&self) -> &dyn MovementProvider {
        self.base.provider()
    }

    fn services(&self) -> &dyn MovementServices {
        self.base.services()
    }

    fn input(
        &self,
        previous: Option<&MovementResult>,
        frame: i32,
        command_move: Vec3,
    ) -> MovementInput {
        let effective = Vec3 {
            x: command_move.x,
            y: command_move.y,
            z: presence_pose_z(self.query.presence, command_move.z as f64) as f32,
        };
        self.base.input(previous, frame, effective)
    }

    fn stop(
        &self,
        previous: Option<&MovementResult>,
        result: &MovementResult,
        frame: i32,
    ) -> BotMovementStop {
        let observation =
            movement_observation(result).expect("Navigation projection removed its actor");
        let previous_active = previous.and_then(movement_observation);
        let start = previous_active
            .as_ref()
            .map(|prior| prior.origin)
            .unwrap_or(self.query.origin);
        if let Some(crossing) = self.navigation.aas_stop(
            start,
            observation.origin,
            frame,
            self.query.stop_events,
            self.query.stop_area,
        ) {
            return crossing;
        }
        let was_grounded = previous_active
            .as_ref()
            .map(|prior| prior.grounded)
            .unwrap_or(self.query.on_ground);
        let area = match self.navigation.area_at(observation.origin) {
            Ok(area) => area,
            Err(message) => panic!("{message}"),
        };
        let mut flags: i32 = if observation.grounded { 1 } else { 2 };
        if observation.medium != MovementMedium::Dry {
            flags |= match observation.medium {
                MovementMedium::Slime => 8,
                MovementMedium::Lava => 16,
                _ => 4,
            };
        }
        if self.query.stop_area != 0 && area == Some(self.query.stop_area) {
            flags |= 512
                | if !was_grounded && observation.grounded {
                    1024
                } else {
                    0
                };
        }
        if observation.damaging_fall {
            flags |= 32;
        }
        if self.query.stop_events & SE_GAP != 0
            && at_gap_scene(self.scene, self.player, observation.origin)
        {
            flags |= SE_GAP;
        }
        if self.query.stop_events & SE_HITBOUNDINGBOX != 0 {
            if let Some(hit_box) = self.query.hit_box {
                if let Some(bounds) = active_bounds(result) {
                    let body_min = [
                        (observation.origin.x + bounds.min.x) as f64,
                        (observation.origin.y + bounds.min.y) as f64,
                        (observation.origin.z + bounds.min.z) as f64,
                    ];
                    let body_max = [
                        (observation.origin.x + bounds.max.x) as f64,
                        (observation.origin.y + bounds.max.y) as f64,
                        (observation.origin.z + bounds.max.z) as f64,
                    ];
                    let hit_min = [
                        hit_box.min.x as f64,
                        hit_box.min.y as f64,
                        hit_box.min.z as f64,
                    ];
                    let hit_max = [
                        hit_box.max.x as f64,
                        hit_box.max.y as f64,
                        hit_box.max.z as f64,
                    ];
                    if boxes_overlap(body_min, body_max, hit_min, hit_max) {
                        flags |= SE_HITBOUNDINGBOX;
                    }
                }
            }
        }
        BotMovementStop {
            events: flags,
            origin: observation.origin,
            area,
        }
    }
}

/// `predictApplicationBotMovement`: numeric-policy gate plus the
/// detached movement replay over the caller-supplied base projection.
/// Mirrors `src/app/bootstrap/simulation/bot-prediction.ts` exactly;
/// the base projection itself (`createPlayerMovementPrediction` in TS)
/// is the documented host remainder supplied by the caller.
pub fn predict_application_bot_movement<S: BotPredictionSimulationSeam>(
    seam: &S,
    player: &LocomotionPlayer,
    query: &BotMovementPrediction,
    navigation: &dyn BotPredictionNavigationSeam,
    base: &dyn BotMovementProjection,
) -> Result<BotMovementProjectionResult, String> {
    if !seam.numeric_present() {
        return Err("Bot prediction has no source numeric policy".to_string());
    }
    let wrapped = ApplicationBotPrediction::new(base, *query, seam.scene(), player, navigation);
    Ok(project_bot_movement(query, &wrapped))
}
