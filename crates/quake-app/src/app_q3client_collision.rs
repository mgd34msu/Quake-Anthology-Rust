// NEEDS-LIB-REGISTRATION: pub mod app_q3client_collision; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client collision live layer.
//! Port of `src/app/bootstrap/q3-client/collision.ts`
//! (`q3ClientCollision`: the cgame `CollisionWorld` over scene
//! queries, with its own `CollisionCounters`, the `q3:cgame`
//! numeric profile, model targets at `modelIndex ?? 0`, Q3
//! curve/player-curve-clip policy from `CollisionMapSettings`,
//! and the `result.kind !== "q3"` policy-loss errors) and
//! `src/app/bootstrap/q3-client/guest-collision.ts`
//! (`SharedQvmClientClipModels`: geometry-only guest traces,
//! box/capsule temporaries, `CM_InlineModel` validation,
//! live policy from `cm_noCurves`/`cm_playerCurveClip`,
//! temporary-checkpoint capture/restore). Geometry kernels
//! stay with `quake-world`; this module owns the app-level
//! query construction, handle resolution, and result mapping.

use std::cell::Cell;
use std::rc::Rc;

use std::collections::HashMap;

use quake_contracts::identity::ActorId;
use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_contracts::numeric::{ArithmeticProfile, FloatToIntProfile, NumericProfile};
use quake_contracts::scene::{
    CollisionFamily, DecodedWorld, Q1WorldGeometry, Q1WorldGeometryFull, Q2WorldGeometry,
    Q2WorldGeometryFull, Q3WorldGeometry, Q3WorldGeometryFull,
};
use quake_contracts::scene_trace::{
    PointContentsQuery, PointContentsResult, QueryTarget as ContractQueryTarget, TracePolicy,
    TraceQuery as ContractTraceQuery, TraceResult as ContractTraceResult,
    TraceShape as ContractTraceShape,
};
use quake_core::cvars::CvarRegistry;
use quake_core::numeric::NumericOperations;
use quake_guest::qvm_cvar_syscalls::QvmCvarServices;
use quake_persistence::save_profiles::read_bounds;
use quake_persistence::save_value::SaveReader;
use quake_world::body::{BodyState, LinkedBody};
use quake_world::cells::FVec3;
use quake_world::collision::{Q1_CONTENTS_EMPTY, Q1_CONTENTS_SOLID};
use quake_world::media::TraceMedia;
use quake_world::q2_provider::Q2Collision;
use quake_world::q3_collision::Q3Collision;
use quake_world::q3_model::{SourceTrace, TempModel, TempShape};
use quake_world::q3_world::{
    empty_source_trace, CollisionCounters, SourceTracePlane, SourceTraceResult, TraceQuery,
    TraceShape,
};
/// Canonical decoded-world conversion types (`world/collision/index.ts`:
/// `createSceneQueries(world: DecodedWorld)`), previously duplicated here
/// and now re-exported from `quake-world` (`scene_queries.rs`). Keeping the
/// local names preserves this module's public API.
pub use quake_world::scene_queries::{DecodedSlimWorld, SharedSceneGeometryKind};
use quake_world::spatial::{ActorCollision, CollisionRole, SpatialActor, SpatialIndex};

/// Source box/capsule temporary handles (`q3/clip-models.ts`:
/// 255/254, resolved only after the inline-model range).
pub use quake_world::q3_clip_models::{SOURCE_BOX_MODEL_HANDLE, SOURCE_CAPSULE_MODEL_HANDLE};

/// Cgame numeric profile id (`numeric.id` in `collision.ts`).
pub const CGAME_NUMERIC_ID: &str = "q3:cgame";

/// Maximum VM cvar handles is 1024 (`MAX_CVARS`, cvars module).
pub const MAX_CVARS: usize = 1024;

/// Checkpoint reader path for the guest temporaries
/// (`new SaveReader(value, "cgame-temporary-collision")`).
pub const TEMPORARY_CHECKPOINT_PATH: &str = "cgame-temporary-collision";

fn zero() -> Vec3 {
    vec3(0.0, 0.0, 0.0)
}

fn bump(counter: &Cell<i32>) {
    counter.set(counter.get().wrapping_add(1));
}

/// The `numeric` profile in `collision.ts` (`q3:cgame`,
/// binary32/each-operation, qvm-indefinite, wrap32). Rust
/// contract queries carry no numeric field, so the profile is
/// exposed for the provider binding rather than per query.
pub fn cgame_numeric_profile() -> NumericProfile {
    NumericProfile {
        id: CGAME_NUMERIC_ID.to_string(),
        arithmetic: ArithmeticProfile::Binary32,
        float_to_int: FloatToIntProfile::QvmIndefinite,
    }
}

/// `Q3_BINARY32_PROFILE` (`core/numeric.ts`), the guest traces'
/// numeric profile in `guest-collision.ts`.
pub fn guest_numeric_profile() -> NumericProfile {
    NumericProfile::q3_binary32()
}

/// Collision map settings (`CollisionMapSettings` getters in
/// `world/collision/q3/settings.ts`, snapshot form).
#[derive(Clone, Debug, PartialEq)]
pub struct CollisionMapSettings {
    pub no_areas: bool,
    pub no_curves: bool,
    pub player_curve_clip: bool,
}

impl Default for CollisionMapSettings {
    /// The registered cvar defaults (`cm_noAreas 0`,
    /// `cm_noCurves 0`, `cm_playerCurveClip 1`).
    fn default() -> Self {
        Self {
            no_areas: false,
            no_curves: false,
            player_curve_clip: true,
        }
    }
}

impl CollisionMapSettings {
    /// Settings from cvar integer values; a missing cvar is the
    /// TS getter error (`Collision map cvar … is not registered`).
    pub fn from_cvar_integers(
        cm_no_areas: Option<i32>,
        cm_no_curves: Option<i32>,
        cm_player_curve_clip: Option<i32>,
    ) -> Result<Self, String> {
        Ok(Self {
            no_areas: collision_map_enabled("cm_noAreas", cm_no_areas)?,
            no_curves: collision_map_enabled("cm_noCurves", cm_no_curves)?,
            player_curve_clip: collision_map_enabled("cm_playerCurveClip", cm_player_curve_clip)?,
        })
    }

    /// Settings read live from a cvar registry (register first
    /// with [`register_collision_map_cvars`], as `CM_LoadMap`
    /// does through `registerMap()`).
    pub fn from_cvars(cvars: &CvarRegistry) -> Result<Self, String> {
        Self::from_cvar_integers(
            cvars.get("cm_noAreas").map(|read| read.integer_value),
            cvars.get("cm_noCurves").map(|read| read.integer_value),
            cvars
                .get("cm_playerCurveClip")
                .map(|read| read.integer_value),
        )
    }
}

/// One `CollisionMapSettings` getter (`integerValue !== 0`).
pub fn collision_map_enabled(name: &str, integer_value: Option<i32>) -> Result<bool, String> {
    match integer_value {
        Some(value) => Ok(value != 0),
        None => Err(format!("Collision map cvar {name} is not registered")),
    }
}

/// `CollisionMapSettings.registerMap()` (`collisionMapCvarDefinitions`).
pub fn register_collision_map_cvars(cvars: &mut CvarRegistry) {
    quake_world::q3_settings::CvarMapSettings::register_map(cvars);
}

/// Effective curve policy for a trace query
/// (`!settings.noCurves && (query.curves ?? true)`).
pub fn curves_enabled(settings: &CollisionMapSettings, query_override: Option<bool>) -> bool {
    !settings.no_curves && query_override.unwrap_or(true)
}

/// Effective player-curve-clip policy for a trace query
/// (`settings.playerCurveClip && (query.playerCurveClip ?? true)`).
pub fn player_curve_clip_enabled(
    settings: &CollisionMapSettings,
    query_override: Option<bool>,
) -> bool {
    settings.player_curve_clip && query_override.unwrap_or(true)
}

/// Cgame trace policy (`collision.ts` `trace`).
pub fn cgame_trace_policy(
    settings: &CollisionMapSettings,
    mask: i32,
    curves: Option<bool>,
    player_curve_clip: Option<bool>,
) -> TracePolicy {
    TracePolicy::Q3 {
        contents_mask: mask,
        curves: curves_enabled(settings, curves),
        player_curve_clip: player_curve_clip_enabled(settings, player_curve_clip),
    }
}

/// Cgame contents policy (`collision.ts` `contents`: mask -1,
/// settings only, no per-query overrides).
pub fn cgame_contents_policy(settings: &CollisionMapSettings) -> TracePolicy {
    TracePolicy::Q3 {
        contents_mask: -1,
        curves: !settings.no_curves,
        player_curve_clip: settings.player_curve_clip,
    }
}

/// Trace solidity classification (`TraceResult.solidity` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceSolidity {
    AllSolid,
    StartSolid,
    Clear,
}

impl TraceSolidity {
    /// `allSolid ? "all-solid" : startSolid ? "start-solid" : "clear"`.
    pub fn classify(all_solid: bool, start_solid: bool) -> Self {
        if all_solid {
            TraceSolidity::AllSolid
        } else if start_solid {
            TraceSolidity::StartSolid
        } else {
            TraceSolidity::Clear
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            TraceSolidity::AllSolid => "all-solid",
            TraceSolidity::StartSolid => "start-solid",
            TraceSolidity::Clear => "clear",
        }
    }
}

/// Trace query target (`target()` in `collision.ts`:
/// `{ kind: "model", model: model ?? 0, origin, angles }`).
/// Cgame clips its own snapshot entities after the geometry trace.
#[derive(Clone, Debug, PartialEq)]
pub struct QueryTarget {
    pub model: i32,
    pub origin: Vec3,
    pub angles: Vec3,
}

/// Build a model target (cgame clips snapshot entities).
pub fn query_target(model: Option<i32>, origin: Vec3, angles: Vec3) -> QueryTarget {
    QueryTarget {
        model: model.unwrap_or(0),
        origin,
        angles,
    }
}

impl QueryTarget {
    pub fn to_contract(&self) -> ContractQueryTarget {
        ContractQueryTarget::Model {
            model: self.model as u32,
            origin: self.origin,
            angles: self.angles,
        }
    }
}

/// `Number.isInteger` over a JS number.
pub fn is_integer_number(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0
}

/// `CM_InlineModel`: bad numbers are out of range
/// (`RangeError` in `guest-collision.ts`).
pub fn inline_model(index: i32, model_count: usize) -> Result<i32, String> {
    if index < 0 || index as usize >= model_count {
        return Err("CM_InlineModel: bad number".to_string());
    }
    Ok(index)
}

/// `inlineModel` over a JS number: non-integers fail before the
/// range check, with the same message.
pub fn inline_model_number(index: f64, model_count: usize) -> Result<i32, String> {
    if !is_integer_number(index) {
        return Err("CM_InlineModel: bad number".to_string());
    }
    inline_model(index as i32, model_count)
}

/// `CM_ClipHandleToModel` handle kind (`temporary()` resolution:
/// the inline range wins over the 255/254 temporaries).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipHandleKind {
    Model,
    TemporaryBox,
    TemporaryCapsule,
}

/// Classify a clip handle (`temporary()` in `guest-collision.ts`).
pub fn clip_handle_kind(handle: i32, model_count: usize) -> Result<ClipHandleKind, String> {
    if handle >= 0 && (handle as usize) < model_count {
        return Ok(ClipHandleKind::Model);
    }
    if handle == SOURCE_BOX_MODEL_HANDLE {
        return Ok(ClipHandleKind::TemporaryBox);
    }
    if handle == SOURCE_CAPSULE_MODEL_HANDLE {
        return Ok(ClipHandleKind::TemporaryCapsule);
    }
    Err(format!("CM_ClipHandleToModel: bad handle {handle}"))
}

/// Temporary box-model handle for capsule flag (`tempBoxModel` return).
pub fn temp_box_handle(capsule: bool) -> i32 {
    if capsule {
        SOURCE_CAPSULE_MODEL_HANDLE
    } else {
        SOURCE_BOX_MODEL_HANDLE
    }
}

/// Guest policy facts from cvars (`policy()` in
/// `guest-collision.ts`): missing `cm_noCurves` reads as 0
/// (curves on), missing `cm_playerCurveClip` reads as 1 (on).
pub fn guest_policy(cm_no_curves: Option<i32>, cm_player_curve_clip: Option<i32>) -> (bool, bool) {
    (
        cm_no_curves.unwrap_or(0) == 0,
        cm_player_curve_clip.unwrap_or(1) != 0,
    )
}

/// Guest trace/contents policy read live from QVM cvar services
/// (`policy()`, mask -1 until a trace overrides it).
pub fn guest_policy_from_cvars(cvars: &dyn QvmCvarServices) -> TracePolicy {
    let (curves, player_curve_clip) = guest_policy(
        cvars.get("cm_noCurves").map(|value| value.integer_value),
        cvars
            .get("cm_playerCurveClip")
            .map(|value| value.integer_value),
    );
    TracePolicy::Q3 {
        contents_mask: -1,
        curves,
        player_curve_clip,
    }
}

/// Guest policy with a trace query's mask
/// (`{ ...this.policy(), contentsMask: query.mask }`).
pub fn guest_trace_policy(cvars: &dyn QvmCvarServices, mask: i32) -> TracePolicy {
    match guest_policy_from_cvars(cvars) {
        TracePolicy::Q3 {
            curves,
            player_curve_clip,
            ..
        } => TracePolicy::Q3 {
            contents_mask: mask,
            curves,
            player_curve_clip,
        },
        other => other,
    }
}

/// Trace policy contents mask defaults.
pub fn trace_contents_mask(query_mask: Option<i32>, guest: bool) -> i32 {
    match (query_mask, guest) {
        (Some(mask), _) => mask,
        (None, true) => -1,
        (None, false) => -1,
    }
}

/// Point contents when the world has no nodes (`return 0`).
pub fn contents_without_nodes() -> i32 {
    0
}

/// Solidity constants are shared with the Q1 hull kernel.
pub fn solid_contents() -> i32 {
    Q1_CONTENTS_SOLID
}

/// Empty point contents in the Q1 hull kernel.
pub fn empty_contents() -> i32 {
    Q1_CONTENTS_EMPTY
}

/// World trace shape to the scene-contract shape (`point`
/// passthrough, else `{ kind, bounds: { min: mins, max: maxs } }`).
pub fn contract_shape(shape: TraceShape) -> ContractTraceShape {
    match shape {
        TraceShape::Point => ContractTraceShape::Point,
        TraceShape::Box { mins, maxs } => ContractTraceShape::Box {
            bounds: Bounds {
                min: mins,
                max: maxs,
            },
        },
        TraceShape::Capsule { mins, maxs } => ContractTraceShape::Capsule {
            bounds: Bounds {
                min: mins,
                max: maxs,
            },
        },
    }
}

/// World trace shape to the temporary-model shape.
pub fn temp_shape(shape: TraceShape) -> TempShape {
    match shape {
        TraceShape::Point => TempShape::point(),
        TraceShape::Box { mins, maxs } => {
            TempShape::from_bounds(FVec3::from(mins), FVec3::from(maxs), false)
        }
        TraceShape::Capsule { mins, maxs } => {
            TempShape::from_bounds(FVec3::from(mins), FVec3::from(maxs), true)
        }
    }
}

/// Cgame trace result (`TraceResult` in `collision-host.ts` /
/// `q3/world.ts`, as returned by `collision.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct CgameTraceResult {
    pub fraction: f32,
    pub end: Vec3,
    pub solidity: TraceSolidity,
    pub contact: quake_contracts::scene_trace::TraceContact,
    pub contents: i32,
    pub surface_flags: i32,
}

/// Scene queries the cgame collision world needs
/// (`SceneQueries.trace`/`pointContents` in `contracts/scene.ts`).
pub trait CgameSceneQueries {
    fn scene_trace(&self, query: &ContractTraceQuery) -> ContractTraceResult;
    fn scene_point_contents(&self, query: &PointContentsQuery) -> PointContentsResult;
}

impl<'a> CgameSceneQueries for Q3Collision<'a> {
    fn scene_trace(&self, query: &ContractTraceQuery) -> ContractTraceResult {
        self.trace(query)
    }

    fn scene_point_contents(&self, query: &PointContentsQuery) -> PointContentsResult {
        self.point_contents(query)
    }
}

/// Shared scene queries the guest clip models need
/// (`SharedSceneQueries.geometryTrace`/`pointContents` plus
/// `scene.geometry.nodes`/`models` in `world/collision/index.ts`).
pub trait SharedQvmSceneQueries {
    fn geometry_trace(&self, query: &ContractTraceQuery) -> ContractTraceResult;
    fn scene_point_contents(&self, query: &PointContentsQuery) -> PointContentsResult;
    fn has_nodes(&self) -> bool;
    fn model_count(&self) -> usize;
}

impl<'a> SharedQvmSceneQueries for Q3Collision<'a> {
    fn geometry_trace(&self, query: &ContractTraceQuery) -> ContractTraceResult {
        self.trace(query)
    }

    fn scene_point_contents(&self, query: &PointContentsQuery) -> PointContentsResult {
        self.point_contents(query)
    }

    fn has_nodes(&self) -> bool {
        self.world().has_nodes()
    }

    fn model_count(&self) -> usize {
        self.world().model_count()
    }
}

/// The cgame collision world (`q3ClientCollision` return value:
/// `CollisionWorld` = traces, contents, and counters).
pub struct Q3ClientCollision<Q> {
    queries: Q,
    settings: CollisionMapSettings,
    counters: Rc<CollisionCounters>,
}

impl<Q: CgameSceneQueries> Q3ClientCollision<Q> {
    /// `q3ClientCollision(queries, settings)`: a fresh
    /// `CollisionCounters` per collision world.
    pub fn new(queries: Q, settings: CollisionMapSettings) -> Self {
        Self {
            queries,
            settings,
            counters: Rc::new(CollisionCounters::default()),
        }
    }

    pub fn queries(&self) -> &Q {
        &self.queries
    }

    pub fn settings(&self) -> &CollisionMapSettings {
        &self.settings
    }

    /// The shared `CollisionWorld.counters` instance.
    pub fn counters(&self) -> Rc<CollisionCounters> {
        self.counters.clone()
    }

    /// `trace: query => trace(query, zero, zero)`.
    pub fn trace(&self, query: &TraceQuery) -> Result<CgameTraceResult, String> {
        self.transformed_trace(query, zero(), zero())
    }

    /// `transformedTrace`: counts one `c_traces`, traces the
    /// model target with the cgame Q3 policy and `passActor: null`,
    /// and fails when the shared map loses the Q3 policy kind.
    pub fn transformed_trace(
        &self,
        query: &TraceQuery,
        origin: Vec3,
        angles: Vec3,
    ) -> Result<CgameTraceResult, String> {
        bump(&self.counters.c_traces);
        let result = self.queries.scene_trace(&ContractTraceQuery {
            start: query.start,
            end: query.end,
            shape: contract_shape(query.shape),
            target: query_target(query.model_index, origin, angles).to_contract(),
            policy: cgame_trace_policy(
                &self.settings,
                query.mask,
                query.curves,
                query.player_curve_clip,
            ),
            pass_actor: None,
        });
        match result {
            ContractTraceResult::Q3 {
                fields,
                contents,
                surface_flags,
                ..
            } => Ok(CgameTraceResult {
                fraction: fields.fraction,
                end: fields.end,
                solidity: TraceSolidity::classify(fields.all_solid, fields.start_solid),
                contact: fields.contact,
                contents,
                surface_flags,
            }),
            _ => Err("Shared map did not apply cgame Q3 collision policy".to_string()),
        }
    }

    /// `pointContents: (point, model) => contents(point, model, zero, zero)`.
    pub fn point_contents(&self, point: Vec3, model: Option<i32>) -> Result<i32, String> {
        self.transformed_point_contents(point, model, zero(), zero())
    }

    /// `transformedPointContents`: counts one `c_pointcontents`
    /// and fails when the shared map loses the Q3 policy kind.
    pub fn transformed_point_contents(
        &self,
        point: Vec3,
        model: Option<i32>,
        origin: Vec3,
        angles: Vec3,
    ) -> Result<i32, String> {
        bump(&self.counters.c_pointcontents);
        let result = self.queries.scene_point_contents(&PointContentsQuery {
            point,
            target: query_target(model, origin, angles).to_contract(),
            policy: cgame_contents_policy(&self.settings),
            pass_actor: None,
        });
        match result {
            PointContentsResult::Q3 { contents } => Ok(contents),
            _ => Err("Shared map did not apply cgame Q3 contents policy".to_string()),
        }
    }
}

/// Temporary-checkpoint value (`captureTemporaryCheckpoint`:
/// current `bounds` plus the retained box hull's `box` bounds;
/// the two diverge after a capsule `tempBoxModel`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TemporaryCheckpoint {
    pub bounds: Bounds,
    pub box_bounds: Bounds,
}

fn bounds_from_read(read: [(f64, f64, f64); 2]) -> Bounds {
    Bounds {
        min: vec3(read[0].0 as f32, read[0].1 as f32, read[0].2 as f32),
        max: vec3(read[1].0 as f32, read[1].1 as f32, read[1].2 as f32),
    }
}

fn bounds_value(bounds: Bounds) -> serde_json::Value {
    serde_json::json!({
        "min": { "x": bounds.min.x, "y": bounds.min.y, "z": bounds.min.z },
        "max": { "x": bounds.max.x, "y": bounds.max.y, "z": bounds.max.z },
    })
}

/// Temporary-model source trace (f64 interior) as the world
/// source trace result (f32 stored vectors).
pub fn temp_source_to_result(result: &SourceTrace, start: Vec3) -> SourceTraceResult {
    SourceTraceResult {
        fraction: result.fraction,
        start,
        end: vec3(
            result.end.x as f32,
            result.end.y as f32,
            result.end.z as f32,
        ),
        start_solid: result.start_solid,
        all_solid: result.all_solid,
        contents: result.contents,
        surface_flags: result.surface_flags,
        plane: SourceTracePlane {
            normal: vec3(
                result.plane.normal.x as f32,
                result.plane.normal.y as f32,
                result.plane.normal.z as f32,
            ),
            distance: result.plane.distance as f32,
            plane_type: result.plane.plane_type,
            signbits: result.plane.signbits,
        },
    }
}

/// Cgame guest clip models over the shared scene
/// (`SharedQvmClientClipModels` in `guest-collision.ts`).
/// Cgame traces geometry only; its entity clipping remains in
/// the guest module.
pub struct SharedQvmClientClipModels<S, C> {
    scene: S,
    cvars: C,
    bounds: Bounds,
    box_model: TempModel,
    has_nodes: bool,
}

impl<S: SharedQvmSceneQueries, C: QvmCvarServices> SharedQvmClientClipModels<S, C> {
    /// `world.hasNodes` is snapshotted from the scene geometry;
    /// the box temporary starts as `createBoxModel(zero bounds)`.
    pub fn new(scene: S, cvars: C) -> Self {
        let bounds = Bounds {
            min: zero(),
            max: zero(),
        };
        let has_nodes = scene.has_nodes();
        Self {
            scene,
            cvars,
            bounds,
            box_model: TempModel::new_box(bounds),
            has_nodes,
        }
    }

    pub fn scene(&self) -> &S {
        &self.scene
    }

    pub fn cvars(&self) -> &C {
        &self.cvars
    }

    /// `world.hasNodes` (`scene.geometry.nodes.length !== 0`).
    pub fn world_has_nodes(&self) -> bool {
        self.has_nodes
    }

    /// Current temporary bounds (the last `tempBoxModel` bounds,
    /// capsule calls included).
    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    /// Bounds of the retained box hull (`this.box.bounds`;
    /// capsule calls leave it intact).
    pub fn box_bounds(&self) -> Bounds {
        self.box_model.bounds()
    }

    /// `get modelCount()` (`scene.geometry.models.length`, live).
    pub fn model_count(&self) -> usize {
        self.scene.model_count()
    }

    /// `CM_InlineModel` (`inlineModel`).
    pub fn inline_model(&self, index: i32) -> Result<i32, String> {
        inline_model(index, self.model_count())
    }

    /// `tempBoxModel`: stores the bounds, rebuilds the box hull
    /// only for box calls, and returns the temporary handle.
    pub fn temp_box_model(&mut self, min: Vec3, max: Vec3, capsule: bool) -> i32 {
        self.bounds = Bounds { min, max };
        if !capsule {
            self.box_model = TempModel::new_box(self.bounds);
        }
        temp_box_handle(capsule)
    }

    /// `captureTemporaryCheckpoint()`.
    pub fn capture_temporary_checkpoint(&self) -> TemporaryCheckpoint {
        TemporaryCheckpoint {
            bounds: self.bounds,
            box_bounds: self.box_model.bounds(),
        }
    }

    /// The captured checkpoint as a checkpoint value
    /// (`{ bounds, box }` with `min`/`max` vectors).
    pub fn capture_temporary_checkpoint_value(&self) -> serde_json::Value {
        let checkpoint = self.capture_temporary_checkpoint();
        serde_json::json!({
            "bounds": bounds_value(checkpoint.bounds),
            "box": bounds_value(checkpoint.box_bounds),
        })
    }

    /// `restoreTemporaryCheckpoint(value)`: reads `box` then
    /// `bounds`, restores the box hull first, then replays the
    /// capsule call so the current bounds diverge again.
    pub fn restore_temporary_checkpoint(
        &mut self,
        value: &serde_json::Value,
    ) -> Result<(), String> {
        let reader = SaveReader::with_path(value, TEMPORARY_CHECKPOINT_PATH);
        let restore = |models: &mut Self| -> Result<(), String> {
            let box_field = reader.field("box").map_err(|error| error.to_string())?;
            let box_bounds =
                bounds_from_read(read_bounds(&box_field).map_err(|error| error.to_string())?);
            let bounds_field = reader.field("bounds").map_err(|error| error.to_string())?;
            let bounds =
                bounds_from_read(read_bounds(&bounds_field).map_err(|error| error.to_string())?);
            models.temp_box_model(box_bounds.min, box_bounds.max, false);
            models.temp_box_model(bounds.min, bounds.max, true);
            Ok(())
        };
        restore(self)
    }

    /// `policy()`: Q3 policy read live from the cvars, mask -1.
    pub fn policy(&self) -> TracePolicy {
        guest_policy_from_cvars(&self.cvars)
    }

    /// `temporary(handle)`: `None` for an inline model, the
    /// retained box for the box handle, a fresh capsule model
    /// over the current bounds for the capsule handle.
    fn temporary(&self, handle: i32) -> Result<Option<TempModel>, String> {
        match clip_handle_kind(handle, self.model_count())? {
            ClipHandleKind::Model => Ok(None),
            ClipHandleKind::TemporaryBox => Ok(Some(self.box_model.clone())),
            ClipHandleKind::TemporaryCapsule => Ok(Some(TempModel::new_capsule(self.bounds))),
        }
    }

    /// `pointContents` (`transformedPointContents` at zero).
    pub fn point_contents(&self, point: Vec3, handle: i32) -> Result<i32, String> {
        self.transformed_point_contents(point, handle, zero(), zero())
    }

    /// `transformedPointContents`: the handle resolves before
    /// the no-nodes return, so a bad handle fails either way.
    pub fn transformed_point_contents(
        &self,
        point: Vec3,
        handle: i32,
        origin: Vec3,
        angles: Vec3,
    ) -> Result<i32, String> {
        let temporary = self.temporary(handle)?;
        if !self.has_nodes {
            return Ok(contents_without_nodes());
        }
        if let Some(model) = temporary {
            return Ok(model.transformed_point_contents(point, origin, angles));
        }
        let result = self.scene.scene_point_contents(&PointContentsQuery {
            point,
            target: ContractQueryTarget::Model {
                model: handle as u32,
                origin,
                angles,
            },
            pass_actor: None,
            policy: self.policy(),
        });
        match result {
            PointContentsResult::Q3 { contents } => Ok(contents),
            _ => Err("QVM client contents lost Q3 policy".to_string()),
        }
    }

    /// `traceWithoutNodes`: validates the handle, then reports
    /// the empty trace only when the world has no nodes.
    pub fn trace_without_nodes(&self, handle: i32) -> Result<Option<SourceTraceResult>, String> {
        self.temporary(handle)?;
        Ok(if self.has_nodes {
            None
        } else {
            Some(empty_source_trace())
        })
    }

    /// `trace` (`transformedTrace` at zero). The query's
    /// `model_index`/curve overrides are not guest inputs
    /// (`TemporaryTraceQuery`); the policy comes from the cvars.
    pub fn trace(&self, query: &TraceQuery, handle: i32) -> Result<SourceTraceResult, String> {
        self.transformed_trace(query, handle, zero(), zero())
    }

    /// `transformedTrace`: temporaries trace their own hull;
    /// inline models go through `scene.geometryTrace` with the
    /// guest policy at the query mask.
    pub fn transformed_trace(
        &self,
        query: &TraceQuery,
        handle: i32,
        origin: Vec3,
        angles: Vec3,
    ) -> Result<SourceTraceResult, String> {
        let temporary = self.temporary(handle)?;
        if !self.has_nodes {
            return Ok(SourceTraceResult {
                end: query.end,
                ..empty_source_trace()
            });
        }
        if let Some(model) = temporary {
            return Ok(temp_source_to_result(
                &model.transformed_trace_source(
                    query.start,
                    query.end,
                    temp_shape(query.shape),
                    query.mask,
                    origin,
                    angles,
                ),
                query.start,
            ));
        }
        let result = self.scene.geometry_trace(&ContractTraceQuery {
            start: query.start,
            end: query.end,
            shape: contract_shape(query.shape),
            target: ContractQueryTarget::Model {
                model: handle as u32,
                origin,
                angles,
            },
            pass_actor: None,
            policy: guest_trace_policy(&self.cvars, query.mask),
        });
        match result {
            ContractTraceResult::Q3 {
                fields,
                contents,
                surface_flags,
                source_plane,
            } => Ok(SourceTraceResult {
                fraction: f64::from(fields.fraction),
                start: query.start,
                end: fields.end,
                all_solid: fields.all_solid,
                start_solid: fields.start_solid,
                contents,
                surface_flags,
                plane: SourceTracePlane {
                    normal: source_plane.plane.normal,
                    distance: source_plane.plane.distance,
                    plane_type: source_plane.plane_type,
                    signbits: source_plane.signbits,
                },
            }),
            _ => Err("QVM client trace lost Q3 policy".to_string()),
        }
    }
}

// ---------------------------------------------------------------------------
// Decoded-world geometry conversion and shared scene-query session state
// (`world/collision/index.ts`: `SharedSceneQueries` +
// `createSceneQueries(world: DecodedWorld)`).
// ---------------------------------------------------------------------------

/// `Q1WorldGeometry` (collision subset) from its codec-full shape
/// (`Q1WorldGeometryFull`). Drops render/codec-only fields (format,
/// entities, node/faces bounds, leaf bounds/ambient, lightmaps,
/// extensions, face styles); `null` mip textures map to an empty
/// name (the slim subset has no `null` leg, so a null texture
/// reads as non-sky with 0 surface flags rather than TS's absent
/// `surfaceFlags`).
pub fn q1_geometry_from_full(full: &Q1WorldGeometryFull) -> Q1WorldGeometry {
    quake_world::scene_queries::q1_geometry_from_full(full)
}

/// `Q2WorldGeometry` (trace subset) from its codec-full shape
/// (`Q2WorldGeometryFull`). Drops format/entities, node bounds,
/// leaf bounds/faces, texture projections, model origins/faces,
/// lighting and lightgrid data.
pub fn q2_geometry_from_full(full: &Q2WorldGeometryFull) -> Q2WorldGeometry {
    quake_world::scene_queries::q2_geometry_from_full(full)
}

/// `Q3WorldGeometry` (collision subset) from its codec-full shape
/// (`Q3WorldGeometryFull`). Drops node bounds, vertex
/// texcoords/normals/colors, fogs, surface lightmaps, lightmaps
/// and the lightgrid.
pub fn q3_geometry_from_full(full: &Q3WorldGeometryFull) -> Q3WorldGeometry {
    quake_world::scene_queries::q3_geometry_from_full(full)
}

/// `createSceneQueries(world: DecodedWorld)` in `world/collision/index.ts`:
/// the single decoded-world entry point. Delegates to the canonical
/// `quake-world` implementation (`DecodedSlimWorld` and
/// `SharedSceneGeometryKind` are re-exported above).
pub fn create_scene_queries(world: &DecodedWorld) -> DecodedSlimWorld {
    quake_world::scene_queries::create_scene_queries(world)
}

fn zero_bounds() -> Bounds {
    Bounds {
        min: zero(),
        max: zero(),
    }
}

/// `provider.modelBounds(0)` for seeding the shared `SpatialIndex`
/// (`new SpatialIndex(this.#geometry.provider.modelBounds(0))`).
pub fn slim_model_zero_bounds(world: &DecodedSlimWorld) -> Bounds {
    match world {
        DecodedSlimWorld::Q1(geometry) => geometry
            .models
            .first()
            .map(|model| model.bounds)
            .unwrap_or_else(zero_bounds),
        DecodedSlimWorld::Q2(geometry) => geometry
            .models
            .first()
            .map(|model| model.bounds)
            .unwrap_or_else(zero_bounds),
        DecodedSlimWorld::Q3(geometry) => geometry
            .models
            .first()
            .map(|model| model.bounds)
            .unwrap_or_else(zero_bounds),
    }
}

// ---------------------------------------------------------------------------
// Shared scene-query session state: link/bind/portal/media members of
// `SharedSceneQueries` in `world/collision/index.ts`.
// ---------------------------------------------------------------------------

/// Q2 portal contribution entry (`#q2PortalContributions` value in
/// `index.ts`: `{ primary, count }`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2PortalContribution {
    pub primary: bool,
    pub count: i32,
}

/// Session-owned link/bind/portal state of `SharedSceneQueries`
/// (`spatial`, `#q2PortalContributions`, `#actorStates` /
/// `#readActorCollision`, and the bound Q3 `CollisionMapSettings`).
/// Geometry providers stay with `quake-world`; the host applies the
/// effective portal open value returned here to the provider's
/// `setAreaPortalState`.
///
/// Bindings are snapshot maps (`bind_actor_state` /
/// `bind_actor_collision`): TS also accepts live closures
/// (`(actor) => BodyState | null`). The live form stays host-side;
/// the host refreshes these maps (or calls the explicit refresh
/// helpers through its own readers) before querying. The snapshot
/// refresh below follows `#currentActor` / `#snapshotActor` /
/// `queryActors` exactly for the map form.
pub struct SharedSceneLink {
    kind: SharedSceneGeometryKind,
    spatial: SpatialIndex,
    actor_states: Option<HashMap<ActorId, BodyState>>,
    actor_collisions: Option<HashMap<ActorId, ActorCollision>>,
    q2_contributions: HashMap<i32, Q2PortalContribution>,
    collision_settings: Option<CollisionMapSettings>,
}

impl SharedSceneLink {
    /// `new SpatialIndex(provider.modelBounds(0))` in the
    /// `SharedSceneQueries` constructor.
    pub fn new(kind: SharedSceneGeometryKind, model_bounds: Bounds) -> Self {
        Self {
            kind,
            spatial: SpatialIndex::new(model_bounds),
            actor_states: None,
            actor_collisions: None,
            q2_contributions: HashMap::new(),
            collision_settings: None,
        }
    }

    /// Session state from decoded-world geometry (single
    /// `createSceneQueries` shape).
    pub fn from_decoded(world: &DecodedWorld) -> Self {
        let slim = create_scene_queries(world);
        Self::new(
            SharedSceneGeometryKind::from_decoded(world),
            slim_model_zero_bounds(&slim),
        )
    }

    /// Session state from already-converted slim geometry.
    pub fn from_slim(world: &DecodedSlimWorld) -> Self {
        Self::new(
            SharedSceneGeometryKind::from_slim(world),
            slim_model_zero_bounds(world),
        )
    }

    pub fn kind(&self) -> SharedSceneGeometryKind {
        self.kind
    }

    pub fn spatial(&self) -> &SpatialIndex {
        &self.spatial
    }

    /// `link(body, collision)` in `index.ts`.
    pub fn link(&mut self, body: LinkedBody, collision: ActorCollision) -> Result<(), String> {
        self.spatial.link(body, collision)
    }

    /// `unlink(actor)` in `index.ts`.
    pub fn unlink(&mut self, actor: &ActorId) {
        self.spatial.unlink(actor);
    }

    fn refresh(&self, linked: &SpatialActor) -> Option<SpatialActor> {
        if self.actor_states.is_none() && self.actor_collisions.is_none() {
            return Some(linked.clone());
        }
        let collision = match &self.actor_collisions {
            None => linked.collision.clone(),
            Some(read) => read.get(&linked.body.actor).cloned()?,
        };
        let state = match &self.actor_states {
            None => linked.body.state.clone(),
            Some(source) => source.get(&linked.body.actor).cloned()?,
        };
        let mut body = linked.body.clone();
        body.state = state;
        Some(SpatialActor { body, collision })
    }

    /// `linkedActor(actor)` in `index.ts` (`#currentActor`).
    pub fn linked_actor(&self, actor: &ActorId) -> Option<SpatialActor> {
        let linked = self.spatial.get(actor)?;
        self.refresh(linked)
    }

    /// `queryActors(bounds, role)` in `index.ts`. `None` is the
    /// default `"both"` role; `Some(Solid)`/`Some(Trigger)` filter
    /// to that role after the bind refresh.
    pub fn query_actors(&self, bounds: &Bounds, role: Option<CollisionRole>) -> Vec<SpatialActor> {
        let spatial_role = if self.actor_collisions.is_none() {
            role
        } else {
            None
        };
        let mut actors = Vec::new();
        for linked in self.spatial.query(bounds, spatial_role) {
            let collision = if self.actor_collisions.is_none() {
                Some(linked.collision.clone())
            } else {
                self.actor_collisions
                    .as_ref()
                    .and_then(|read| read.get(&linked.body.actor).cloned())
            };
            let collision = match collision {
                Some(collision) => collision,
                None => continue,
            };
            if let Some(wanted) = role {
                if collision.role != wanted {
                    continue;
                }
            }
            let actor = if self.actor_states.is_none() && self.actor_collisions.is_none() {
                Some(linked)
            } else {
                self.refresh(&linked)
            };
            if let Some(actor) = actor {
                actors.push(actor);
            }
        }
        actors
    }

    /// `bindActorState(source)` in `index.ts` (snapshot-map form;
    /// `None` clears the binding).
    pub fn bind_actor_state(&mut self, states: Option<HashMap<ActorId, BodyState>>) {
        self.actor_states = states;
    }

    /// `bindActorCollision(read)` in `index.ts` (snapshot-map form;
    /// `None` clears the binding).
    pub fn bind_actor_collision(&mut self, collisions: Option<HashMap<ActorId, ActorCollision>>) {
        self.actor_collisions = collisions;
    }

    pub fn has_actor_state_binding(&self) -> bool {
        self.actor_states.is_some()
    }

    pub fn has_actor_collision_binding(&self) -> bool {
        self.actor_collisions.is_some()
    }

    /// `bindCollisionSettings(settings)` in `index.ts`: forwards
    /// to `provider.world.bindSettings(settings)` for Q3
    /// geometry only (no-op otherwise). The Rust
    /// `CollisionMapSettings` is already a snapshot; the host
    /// registers the cvars with [`register_collision_map_cvars`]
    /// before binding.
    pub fn bind_collision_settings(&mut self, settings: CollisionMapSettings) {
        if self.kind.is_q3() {
            self.collision_settings = Some(settings);
        }
    }

    pub fn bound_collision_settings(&self) -> Option<&CollisionMapSettings> {
        self.collision_settings.as_ref()
    }

    /// `setAreaPortalState(portal, open)` contribution layer in
    /// `index.ts` (Q2 only). Returns the effective open value the
    /// host applies to the provider; the provider still owns the
    /// flood computation.
    pub fn set_area_portal_state(&mut self, portal: i32, open: bool) -> Result<bool, String> {
        if !self.kind.is_q2() {
            return Err("Portal identifiers belong to Quake II maps".to_string());
        }
        if let Some(contribution) = self.q2_contributions.get_mut(&portal) {
            contribution.primary = open;
        }
        let count = self
            .q2_contributions
            .get(&portal)
            .map(|contribution| contribution.count)
            .unwrap_or(0);
        Ok(open || count > 0)
    }

    /// `adjustAreaPortalContribution(portal, delta)` in `index.ts`
    /// (Q2 only). `provider_has_portal` is
    /// `provider.portalState().includes(portal)` for the initial
    /// contribution entry.
    pub fn adjust_area_portal_contribution(
        &mut self,
        portal: i32,
        delta: i32,
        provider_has_portal: bool,
    ) -> Result<bool, String> {
        if !self.kind.is_q2() {
            return Err("Portal identifiers belong to Quake II maps".to_string());
        }
        let contribution =
            self.q2_contributions
                .get(&portal)
                .copied()
                .unwrap_or(Q2PortalContribution {
                    primary: provider_has_portal,
                    count: 0,
                });
        let count = contribution.count.wrapping_add(delta);
        if count < 0 {
            return Err("Area portal contribution underflow".to_string());
        }
        let effective = contribution.primary || count > 0;
        if count == 0 {
            self.q2_contributions.remove(&portal);
        } else {
            self.q2_contributions.insert(
                portal,
                Q2PortalContribution {
                    primary: contribution.primary,
                    count,
                },
            );
        }
        Ok(effective)
    }

    pub fn q2_portal_contributions(&self) -> &HashMap<i32, Q2PortalContribution> {
        &self.q2_contributions
    }

    /// `q2PortalState()` kind gate in `index.ts`: the host reads
    /// the provider's `portalState()` once this succeeds.
    pub fn require_q2_portal_kind(&self) -> Result<(), String> {
        if self.kind.is_q2() {
            Ok(())
        } else {
            Err("Portal identifiers belong to Quake II maps".to_string())
        }
    }

    /// `adjustAreaPortalState(first, second, open)` kind gate in
    /// `index.ts` (Q3 pair form): the host applies the call to
    /// the Q3 provider's `adjustAreaPortalState` once this succeeds.
    pub fn require_q3_portal_kind(&self) -> Result<(), String> {
        if self.kind.is_q3() {
            Ok(())
        } else {
            Err("Area-pair portal references belong to Quake III maps".to_string())
        }
    }
}

/// `geometryTrace` media merge in `index.ts`:
/// `if (result.kind !== "q1" || geometry.kind === "q1") return result;`
/// — media merges exactly when the adapted result is Q1 over non-Q1
/// geometry.
pub fn geometry_trace_needs_media(
    result: &ContractTraceResult,
    geometry: SharedSceneGeometryKind,
) -> bool {
    result.kind_family() == CollisionFamily::Q1 && !geometry.is_q1()
}

/// Spread of `traceMedia` into a trace result (`{ ...result,
/// ...media }` in `index.ts`). Only the Q1 variant carries
/// `in_open`/`in_water`; other variants pass through.
pub fn apply_trace_media(result: ContractTraceResult, media: TraceMedia) -> ContractTraceResult {
    match result {
        ContractTraceResult::Q1 {
            fields,
            source_plane,
            surface_flags,
            contents,
            ..
        } => ContractTraceResult::Q1 {
            fields,
            in_open: media.in_open,
            in_water: media.in_water,
            source_plane,
            surface_flags,
            contents,
        },
        other => other,
    }
}

/// `Q2Collision.traceMedia` in `world/collision/q2.ts`.
pub fn q2_trace_media(
    collision: &mut Q2Collision,
    query: &ContractTraceQuery,
    fraction: f32,
    numeric: &NumericOperations,
) -> TraceMedia {
    collision.trace_media(query, fraction, numeric)
}

/// `Q3Collision.traceMedia` in `world/collision/q3/index.ts`.
pub fn q3_trace_media(
    collision: &Q3Collision,
    query: &ContractTraceQuery,
    fraction: f32,
) -> TraceMedia {
    collision.trace_media(query, fraction)
}

/// `nativeQ3ClipModels()` in `index.ts`: the source clip models
/// for Q3 geometry (`None` for Q1/Q2, which the host matches on
/// [`SharedSceneGeometryKind`]).
pub fn native_q3_clip_models<'w, 'a>(
    collision: &'w Q3Collision<'a>,
) -> quake_world::q3_clip_models::SourceClipModels<'w, 'a>
where
    'w: 'a,
{
    quake_world::q3_clip_models::SourceClipModels::new(collision.world())
}
