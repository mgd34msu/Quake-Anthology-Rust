// SPDX-License-Identifier: GPL-2.0-or-later
//! Clip handles (`world/collision/q3/clip-models.ts`): the map's inline
//! model indexes plus the source's single reusable temporary box hull,
//! including the `CollisionBoxStorage` ("world" vs "private") path, plus
//! the barrel factories (`createBoxModel`/`createCapsuleModel` in
//! `q3/model.ts`) and the patch debug surface (`CollisionDebugSurface`
//! in `q3/patch.ts`) that `world/collision/q3/index.ts` re-exports.

use crate::cells::FVec3;
use crate::q3_allocation::WindingMemory;
use crate::q3_model::{TempModel, TempShape};
use crate::q3_patch::{GeneratedPatchPlane, PatchBorder, PatchCollide, PatchFacet};
use crate::q3_polylib::{CollisionWinding, CollisionWindingLibrary};
use crate::q3_world::{
    CollisionCounters, CollisionWorld, SourceTracePlane, SourceTraceResult, TempBoxStateRef,
    TraceQuery, TraceShape,
};
use quake_contracts::math::{vec3, Bounds, Plane, Vec3};
use quake_core::cvars::{CvarRead, CvarRegistry};
use std::rc::Rc;

fn v3(x: f64, y: f64, z: f64) -> Vec3 {
    vec3(x as f32, y as f32, z as f32)
}

/// `TemporaryTraceQuery` shape conversion (query shape = ours minus modelIndex).
fn temp_shape(shape: TraceShape) -> TempShape {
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

pub const SOURCE_BOX_MODEL_HANDLE: i32 = 255;
pub const SOURCE_CAPSULE_MODEL_HANDLE: i32 = 254;

/// Checkpoint of the temporary box state (unserialized form; persistence
/// serialization is not ported).
#[derive(Clone, Copy, Debug)]
pub struct TempCheckpoint {
    pub bounds: Bounds,
    pub box_bounds: Bounds,
}

enum ClipModel {
    Inline { index: i32 },
    Box { model: Rc<TempModel> },
}

/// Temp box-hull storage (`CollisionBoxStorage` in
/// `world/collision/q3/map-resource.ts`): the source's single reusable
/// box brush/brush bounds. Decoded maps carry `None`; source maps share
/// the world storage. The Rust analogue is the world's `TempBoxState`
/// (world-shared) versus a per-`SourceClipModels` private box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemporaryStorage {
    World,
    Private,
}

/// `SourceClipModels` in `q3/clip-models.ts`. Borrows the world; the
/// temporary box state is cached in the world for `World` storage and
/// in the instance for `Private` storage.
pub struct SourceClipModels<'w, 'a> {
    world: &'w CollisionWorld<'a>,
    storage: TemporaryStorage,
    private_bounds: std::cell::Cell<Bounds>,
    private_box: std::cell::RefCell<Option<Rc<TempModel>>>,
}

impl<'w, 'a> SourceClipModels<'w, 'a> {
    pub fn new(world: &'w CollisionWorld<'a>) -> Self {
        Self::with_storage(world, TemporaryStorage::World)
    }

    /// `SourceClipModels` with the `temporaryStorage` ("world"/"private")
    /// selector (`world/collision/q3/clip-models.ts` ctor).
    pub fn with_storage(world: &'w CollisionWorld<'a>, storage: TemporaryStorage) -> Self {
        let initial = if storage == TemporaryStorage::World {
            world.box_bounds()
        } else {
            Bounds {
                min: vec3(0.0, 0.0, 0.0),
                max: vec3(0.0, 0.0, 0.0),
            }
        };
        // The TS ctor owns the private box eagerly
        // (`#box = createBoxModel(#bounds, ...)`), so a capsule call before
        // any box call leaves that initial hull (not the capsule bounds).
        let private_box = if storage == TemporaryStorage::Private {
            Some(Rc::new(TempModel::new_box_with_counters(
                initial,
                world.counters.clone(),
            )))
        } else {
            None
        };
        Self {
            world,
            storage,
            private_bounds: std::cell::Cell::new(initial),
            private_box: std::cell::RefCell::new(private_box),
        }
    }

    /// Current temporary-storage selector.
    pub fn storage(&self) -> TemporaryStorage {
        self.storage
    }

    /// Whether this instance shares the world's box storage
    /// (`world.boxStorage !== null`).
    pub fn uses_shared_storage(&self) -> bool {
        self.storage == TemporaryStorage::World
    }

    /// Effective bounds for the temporary box hull
    /// (`boxStorage?.bounds ?? #bounds`).
    fn effective_bounds(&self) -> Bounds {
        match self.storage {
            TemporaryStorage::World => self.world.box_bounds(),
            TemporaryStorage::Private => self.private_bounds.get(),
        }
    }

    /// `CollisionBoxStorage.setBounds` analogue: write the hull bounds into
    /// the shared (world) or private storage.
    fn set_storage_bounds(&self, bounds: Bounds) {
        match self.storage {
            TemporaryStorage::World => {
                self.world.box_state_mut().bounds = bounds;
            }
            TemporaryStorage::Private => {
                self.private_bounds.set(bounds);
            }
        }
    }

    /// `boxStorage?.bounds` for checkpoint capture.
    pub fn storage_bounds(&self) -> Bounds {
        self.effective_bounds()
    }

    pub fn model_count(&self) -> usize {
        self.world.model_count()
    }

    pub fn inline_model(&self, index: i32) -> i32 {
        if !index.is_positive() && index != 0 {
            panic!("CM_InlineModel: bad number");
        }
        if index < 0 || (index as usize) >= self.model_count() {
            panic!("CM_InlineModel: bad number");
        }
        index
    }

    fn resolve(&self, handle: i32) -> ClipModel {
        if handle < 0 {
            panic!("CM_ClipHandleToModel: bad handle {handle}");
        }
        if (handle as usize) < self.model_count() {
            return ClipModel::Inline { index: handle };
        }
        if handle == SOURCE_BOX_MODEL_HANDLE {
            return ClipModel::Box {
                model: self.box_model(),
            };
        }
        if handle < 256 {
            panic!(
                "CM_ClipHandleToModel: bad handle {} < {handle} < 256",
                self.model_count()
            );
        }
        panic!(
            "CM_ClipHandleToModel: bad handle {}",
            handle.wrapping_add(256)
        );
    }

    fn box_model(&self) -> Rc<TempModel> {
        match self.storage {
            TemporaryStorage::World => {
                let mut state = self.world.box_state_mut();
                if state.model.is_none() {
                    state.model = Some(Rc::new(TempModel::new_box_with_counters(
                        state.bounds,
                        self.world.counters.clone(),
                    )));
                }
                state.model.clone().unwrap()
            }
            TemporaryStorage::Private => {
                let mut slot = self.private_box.borrow_mut();
                if slot.is_none() {
                    *slot = Some(Rc::new(TempModel::new_box_with_counters(
                        self.private_bounds.get(),
                        self.world.counters.clone(),
                    )));
                }
                slot.clone().unwrap()
            }
        }
    }

    /// `tempBoxModel` in `q3/clip-models.ts`: with `CollisionBoxStorage`
    /// (`World`) the hull goes through `boxStorage.setBounds`; with private
    /// storage the capsule call leaves the box brush intact while the box
    /// call rebuilds the owned `TempCollisionModel`.
    pub fn temp_box_model(&self, mins: Vec3, maxs: Vec3, capsule: bool) -> i32 {
        let bounds = Bounds {
            min: vec3(mins.x, mins.y, mins.z),
            max: vec3(maxs.x, maxs.y, maxs.z),
        };
        // `setBounds` updates the storage bounds for both box and capsule
        // when the world storage is present (and the TS world box reads
        // that storage live); for private storage the box branch below
        // rebuilds the owned model, while a capsule call leaves it intact.
        self.set_storage_bounds(bounds);
        if capsule {
            // World storage stays live: drop the cached hull so the next
            // box query rebuilds from the new bounds.
            if self.storage == TemporaryStorage::World {
                self.world.box_state_mut().model = None;
            }
            return SOURCE_CAPSULE_MODEL_HANDLE;
        }
        match self.storage {
            TemporaryStorage::World => {
                self.world.box_state_mut().model = Some(Rc::new(TempModel::new_box_with_counters(
                    bounds,
                    self.world.counters.clone(),
                )));
            }
            TemporaryStorage::Private => {
                *self.private_box.borrow_mut() = Some(Rc::new(TempModel::new_box_with_counters(
                    bounds,
                    self.world.counters.clone(),
                )));
            }
        }
        SOURCE_BOX_MODEL_HANDLE
    }

    pub fn model_bounds(&self, handle: i32) -> Bounds {
        match self.resolve(handle) {
            ClipModel::Inline { index } => self.world.model_bounds(index as usize),
            ClipModel::Box { .. } => self.effective_bounds(),
        }
    }

    pub fn point_contents(&self, point: Vec3, handle: i32) -> i32 {
        if !self.world.has_nodes() {
            return 0;
        }
        match self.resolve(handle) {
            ClipModel::Inline { index } => self.world.point_contents_model(point, index),
            ClipModel::Box { model } => model.point_contents(point),
        }
    }

    pub fn transformed_point_contents(
        &self,
        point: Vec3,
        handle: i32,
        origin: Vec3,
        angles: Vec3,
    ) -> i32 {
        if !self.world.has_nodes() {
            return 0;
        }
        let model = self.resolve(handle);
        // Even a real submodel occupying index 255 takes the source no-rotation branch.
        let rotation = if handle == SOURCE_BOX_MODEL_HANDLE {
            vec3(0.0, 0.0, 0.0)
        } else {
            angles
        };
        match model {
            ClipModel::Inline { index } => self
                .world
                .transformed_point_contents(point, index, origin, rotation),
            ClipModel::Box { model } => model.transformed_point_contents(point, origin, rotation),
        }
    }

    pub fn trace(&self, query: &TraceQuery, handle: i32) -> SourceTraceResult {
        let model = self.resolve(handle);
        if !self.world.has_nodes() {
            self.world.advance_check_count();
            self.world
                .counters
                .c_traces
                .set(self.world.counters.c_traces.get().wrapping_add(1));
            return crate::q3_world::empty_source_trace();
        }
        if handle == SOURCE_CAPSULE_MODEL_HANDLE {
            self.world.advance_check_count();
            let capsule = self.capsule(query, handle, false);
            return if !matches!(query.shape, TraceShape::Capsule { .. })
                && self.model_count() > 255usize
            {
                model_to_result(
                    &capsule.trace_capsule_replacement_source(
                        query.start,
                        query.end,
                        temp_shape(query.shape),
                        query.mask,
                        self.world,
                        None,
                    ),
                    query.start,
                )
            } else {
                model_to_result(
                    &capsule.trace_source_untransformed(
                        query.start,
                        query.end,
                        temp_shape(query.shape),
                        query.mask,
                    ),
                    query.start,
                )
            };
        }
        match model {
            ClipModel::Inline { index } => {
                let mut q = *query;
                q.model_index = Some(index);
                self.world.trace_source(&q)
            }
            ClipModel::Box { model } => {
                self.world.advance_check_count();
                model_to_result(
                    &model.trace_source_untransformed(
                        query.start,
                        query.end,
                        temp_shape(query.shape),
                        query.mask,
                    ),
                    query.start,
                )
            }
        }
    }

    /// `CM_Trace` checks its handle before the no-node return, without
    /// reading vectors.
    pub fn trace_without_nodes(&self, handle: i32) -> Option<SourceTraceResult> {
        if self.world.has_nodes() {
            return None;
        }
        let _ = self.resolve(handle);
        self.world.advance_check_count();
        self.world
            .counters
            .c_traces
            .set(self.world.counters.c_traces.get().wrapping_add(1));
        Some(crate::q3_world::empty_source_trace())
    }

    pub fn transformed_trace(
        &self,
        query: &TraceQuery,
        handle: i32,
        origin: Vec3,
        angles: Vec3,
    ) -> SourceTraceResult {
        let model = self.resolve(handle);
        if !self.world.has_nodes() {
            self.world.advance_check_count();
            self.world
                .counters
                .c_traces
                .set(self.world.counters.c_traces.get().wrapping_add(1));
            return SourceTraceResult {
                end: crate::q3_world::source_trace_end(query.start, query.end, 1.0),
                ..crate::q3_world::empty_source_trace()
            };
        }
        if handle == SOURCE_CAPSULE_MODEL_HANDLE {
            self.world.advance_check_count();
            let capsule = self.capsule(query, handle, true);
            return if !matches!(query.shape, TraceShape::Capsule { .. })
                && self.model_count() > 255usize
            {
                model_to_result(
                    &capsule.trace_capsule_replacement_source(
                        query.start,
                        query.end,
                        temp_shape(query.shape),
                        query.mask,
                        self.world,
                        Some((origin, angles)),
                    ),
                    query.start,
                )
            } else {
                model_to_result(
                    &capsule.transformed_trace_source(
                        query.start,
                        query.end,
                        temp_shape(query.shape),
                        query.mask,
                        origin,
                        angles,
                    ),
                    query.start,
                )
            };
        }
        let rotation = if handle == SOURCE_BOX_MODEL_HANDLE {
            vec3(0.0, 0.0, 0.0)
        } else {
            angles
        };
        match model {
            ClipModel::Inline { index } => {
                let mut q = *query;
                q.model_index = Some(index);
                self.world.transformed_trace_source(&q, origin, rotation)
            }
            ClipModel::Box { model } => {
                self.world.advance_check_count();
                model_to_result(
                    &model.transformed_trace_source(
                        query.start,
                        query.end,
                        temp_shape(query.shape),
                        query.mask,
                        origin,
                        rotation,
                    ),
                    query.start,
                )
            }
        }
    }

    /// The capsule temp model for the capsule handle, with the box swap.
    fn capsule(&self, query: &TraceQuery, handle: i32, transformed: bool) -> Rc<TempModel> {
        // In the pinned source 254 succeeds only when it names an actual submodel.
        let capsule = Rc::new(TempModel::new_capsule_with_counters(
            self.model_bounds(handle),
            self.world.counters.clone(),
        ));
        if !matches!(query.shape, TraceShape::Capsule { .. }) {
            // Both box-versus-capsule branches replace the retained temporary box.
            let (mins, maxs) = match query.shape {
                TraceShape::Point => (vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, 0.0)),
                TraceShape::Box { mins, maxs } => (mins, maxs),
                TraceShape::Capsule { .. } => unreachable!(),
            };
            let center = v3(
                (mins.x as f64 + maxs.x as f64) * 0.5,
                (mins.y as f64 + maxs.y as f64) * 0.5,
                (mins.z as f64 + maxs.z as f64) * 0.5,
            );
            let (mut size_min, mut size_max) = (
                v3(
                    mins.x as f64 - center.x as f64,
                    mins.y as f64 - center.y as f64,
                    mins.z as f64 - center.z as f64,
                ),
                v3(
                    maxs.x as f64 - center.x as f64,
                    maxs.y as f64 - center.y as f64,
                    maxs.z as f64 - center.z as f64,
                ),
            );
            if transformed {
                let trace_center = v3(
                    (size_min.x as f64 + size_max.x as f64) * 0.5,
                    (size_min.y as f64 + size_max.y as f64) * 0.5,
                    (size_min.z as f64 + size_max.z as f64) * 0.5,
                );
                size_min = v3(
                    size_min.x as f64 - trace_center.x as f64,
                    size_min.y as f64 - trace_center.y as f64,
                    size_min.z as f64 - trace_center.z as f64,
                );
                size_max = v3(
                    size_max.x as f64 - trace_center.x as f64,
                    size_max.y as f64 - trace_center.y as f64,
                    size_max.z as f64 - trace_center.z as f64,
                );
            }
            self.temp_box_model(size_min, size_max, false);
        }
        capsule
    }

    /// `captureTemporaryCheckpoint` in `clip-models.ts`
    /// (`boxStorage?.bounds ?? #bounds`).
    pub fn capture_temporary_checkpoint(&self) -> TempCheckpoint {
        let bounds = self.effective_bounds();
        TempCheckpoint {
            bounds,
            box_bounds: self.box_model().bounds(),
        }
    }

    /// `restoreTemporaryCheckpoint` in `clip-models.ts`
    /// (`tempBoxModel(box…false); tempBoxModel(bounds…true)`).
    pub fn restore_temporary_checkpoint(&self, value: &TempCheckpoint) {
        self.temp_box_model(value.box_bounds.min, value.box_bounds.max, false);
        self.temp_box_model(value.bounds.min, value.bounds.max, true);
    }

    /// World-shared storage is live (`world.boxStorage !== null`).
    pub fn has_shared_box_storage(&self) -> bool {
        self.uses_shared_storage()
    }
}

/// Convert a temp-model source result (f64 interior) to the world result
/// (f32 stored vectors).
fn model_to_result(result: &crate::q3_model::SourceTrace, start: Vec3) -> SourceTraceResult {
    SourceTraceResult {
        start,
        all_solid: result.all_solid,
        start_solid: result.start_solid,
        fraction: result.fraction,
        end: vec3(
            result.end.x as f32,
            result.end.y as f32,
            result.end.z as f32,
        ),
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
        surface_flags: result.surface_flags,
        contents: result.contents,
    }
}

// --- Barrel factories (`createBoxModel`/`createCapsuleModel` in `q3/model.ts`) ---

/// `createBoxModel` in `q3/model.ts`: `new TemporaryCollisionModel("box", bounds)`.
/// The TS `counters`/`storage` parameters default to a fresh `CollisionCounters`
/// and `null`; this null-storage form delegates to `TempModel::new_box`, while
/// the storage forms below delegate to the `TempModel` storage constructors
/// (`q3_model.rs`), which read `storage.brush.bounds` live as in
/// `TemporaryCollisionModel`. The [`SourceClipModels`] path keeps its own
/// world/private `TempBoxState` swaps for that temporary hull.
pub fn create_box_model(bounds: Bounds) -> TempModel {
    TempModel::new_box(bounds)
}

/// `createCapsuleModel` in `q3/model.ts`: `new TemporaryCollisionModel("capsule", bounds)`.
pub fn create_capsule_model(bounds: Bounds) -> TempModel {
    TempModel::new_capsule(bounds)
}

/// `createBoxModel` with a shared `CollisionCounters` (`q3/model.ts`).
pub fn create_box_model_with_counters(
    bounds: Bounds,
    counters: Rc<CollisionCounters>,
) -> TempModel {
    TempModel::new_box_with_counters(bounds, counters)
}

/// `createCapsuleModel` with a shared `CollisionCounters` (`q3/model.ts`).
pub fn create_capsule_model_with_counters(
    bounds: Bounds,
    counters: Rc<CollisionCounters>,
) -> TempModel {
    TempModel::new_capsule_with_counters(bounds, counters)
}

/// `createBoxModel` with an optional `CollisionBoxStorage`
/// (`world/collision/q3/map-resource.ts`; `storage` param in
/// `q3/model.ts`): `None` is the `null`-storage branch, `Some(shared)`
/// is the shared world box storage (`TempBoxState`). The TS box
/// constructor stores a live `bounds` getter over
/// `storage.brush.bounds`; `TempModel` (`q3_model.rs`) mirrors that with
/// live storage. Like the TS constructor, stray `bounds` are validated
/// (`TempModel::new_box_with_*` finite check).
pub fn create_box_model_with_storage(
    bounds: Bounds,
    storage: Option<TempBoxStateRef>,
) -> TempModel {
    match storage {
        Some(shared) => TempModel::new_box_with_storage(bounds, shared),
        None => TempModel::new_box(bounds),
    }
}

/// `createBoxModel` with a shared `CollisionCounters` and an optional
/// `CollisionBoxStorage` (`q3/model.ts` storage param; see
/// [`create_box_model_with_storage`]).
pub fn create_box_model_with_counters_and_storage(
    bounds: Bounds,
    counters: Rc<CollisionCounters>,
    storage: Option<TempBoxStateRef>,
) -> TempModel {
    TempModel::new_box_with_counters_and_storage(bounds, counters, storage)
}

/// `createCapsuleModel` with an optional `CollisionBoxStorage`
/// (`world/collision/q3/map-resource.ts`; `storage` param in
/// `q3/model.ts`). The TS capsule constructor keeps owned bounds and
/// target (`storage` only steers capsule tracing/contents through the
/// storage brush); `TempModel` mirrors that with live storage
/// (`q3_model.rs`).
pub fn create_capsule_model_with_storage(
    bounds: Bounds,
    storage: Option<TempBoxStateRef>,
) -> TempModel {
    match storage {
        Some(shared) => TempModel::new_capsule_with_storage(bounds, shared),
        None => TempModel::new_capsule(bounds),
    }
}

/// `createCapsuleModel` with a shared `CollisionCounters` and an
/// optional `CollisionBoxStorage` (`q3/model.ts` storage param; see
/// [`create_capsule_model_with_storage`]).
pub fn create_capsule_model_with_counters_and_storage(
    bounds: Bounds,
    counters: Rc<CollisionCounters>,
    storage: Option<TempBoxStateRef>,
) -> TempModel {
    TempModel::new_capsule_with_counters_and_storage(bounds, counters, storage)
}

// --- Patch debug surface (`CollisionDebugSurface` in `q3/patch.ts`) ---

/// `Math.fround` in TS.
fn f32r(x: f64) -> f64 {
    (x as f32) as f64
}

/// `DebugBlock` in `q3/patch.ts`: four patch block vertices.
pub type DebugBlock = [Vec3; 4];

/// `CollisionDebugHost` in `q3/patch.ts`: the debug cvar registry, the
/// two print sinks, and the optional winding memory host (`windings?`).
/// The host memory is handed to the seed winding library in
/// [`CollisionDebugSurface::new`] (`new CollisionWindingLibrary(
/// host.windings ?? null)`), so winding allocations route through it.
pub struct CollisionDebugHost {
    pub cvars: CvarRegistry,
    pub print: Box<dyn Fn(&str)>,
    pub developer_print: Box<dyn Fn(&str)>,
    pub windings: Option<Box<dyn WindingMemory>>,
}

/// `CollisionDebugSurface` in `q3/patch.ts`. The common owner borrows this
/// state across server and client collision worlds (`CollisionWorldProfile`
/// in `q3/world.ts`).
pub struct CollisionDebugSurface {
    host: CollisionDebugHost,
    pub windings: CollisionWindingLibrary,
    pub c_total_patch_blocks: i32,
    pub c_total_patch_surfaces: i32,
    pub c_total_patch_edges: i32,
    hit: Option<(PatchCollide, usize)>,
    debug_block: bool,
    debug_block_points: DebugBlock,
    point_update_registered: bool,
    shape_update_registered: bool,
    size_registered: bool,
}

fn winding_fixed(value: f32, digits: usize) -> String {
    if value.is_nan() {
        return if value.is_sign_negative() {
            "-nan".to_string()
        } else {
            "nan".to_string()
        };
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-inf".to_string()
        } else {
            "inf".to_string()
        };
    }
    format!("{:.*}", digits, value)
}

fn patch_at<T>(values: &[T], index: isize) -> &T {
    let idx = index as usize;
    values
        .get(idx)
        .unwrap_or_else(|| panic!("patch index {index} out of range"))
}

fn clone_patch(patch: &PatchCollide) -> PatchCollide {
    PatchCollide {
        planes: patch.planes.clone(),
        facets: patch.facets.clone(),
        bounds: patch.bounds,
    }
}

impl CollisionDebugSurface {
    pub fn new(mut host: CollisionDebugHost) -> Self {
        let windings = CollisionWindingLibrary {
            memory: host.windings.take(),
            ..CollisionWindingLibrary::default()
        };
        Self {
            windings,
            c_total_patch_blocks: 0,
            c_total_patch_surfaces: 0,
            c_total_patch_edges: 0,
            host,
            hit: None,
            debug_block: false,
            debug_block_points: [vec3(0.0, 0.0, 0.0); 4],
            point_update_registered: false,
            shape_update_registered: false,
            size_registered: false,
        }
    }

    /// `printWinding` in `q3/patch.ts` (`windings.pw`): one
    /// `(x, y, z)` line per point.
    pub fn print_winding(&self, winding: &CollisionWinding) {
        for p in winding.points() {
            (self.host.print)(&format!(
                "({:>5}, {:>5}, {:>5})\n",
                winding_fixed(p.x, 1),
                winding_fixed(p.y, 1),
                winding_fixed(p.z, 1),
            ));
        }
    }

    /// `print` in `q3/patch.ts`.
    pub fn print(&self, text: &str) {
        (self.host.print)(text);
    }

    /// `developerPrint` in `q3/patch.ts`.
    pub fn developer_print(&self, text: &str) {
        (self.host.developer_print)(text);
    }

    /// `clearLevelPatches` in `q3/patch.ts`.
    pub fn clear_level_patches(&mut self) {
        self.hit = None;
    }

    /// `recordTrace` in `q3/patch.ts`.
    pub fn record_trace(&mut self, patch: &PatchCollide, facet: &PatchFacet, is_point: bool) {
        let already = if is_point {
            self.point_update_registered
        } else {
            self.shape_update_registered
        };
        if !already {
            self.host.cvars.register("r_debugSurfaceUpdate", "1", 0);
            if is_point {
                self.point_update_registered = true;
            } else {
                self.shape_update_registered = true;
            }
        }
        if self.cvar("r_debugSurfaceUpdate").integer_value != 0 {
            let index = patch
                .facets
                .iter()
                .position(|f| std::ptr::eq(f, facet))
                .or_else(|| patch.facets.iter().position(|f| f == facet))
                .unwrap_or_else(|| panic!("record trace facet is not in the patch"));
            self.hit = Some((clone_patch(patch), index));
        }
    }

    /// `recordMixedBorder` in `q3/patch.ts`.
    pub fn record_mixed_border(&mut self, points: DebugBlock) {
        (self.host.developer_print)("WARNING: CM_SetBorderInward: mixed plane sides\n");
        if self.debug_block {
            return;
        }
        self.debug_block = true;
        self.debug_block_points = [
            vec3(points[0].x, points[0].y, points[0].z),
            vec3(points[1].x, points[1].y, points[1].z),
            vec3(points[2].x, points[2].y, points[2].z),
            vec3(points[3].x, points[3].y, points[3].z),
        ];
    }

    /// `draw` in `q3/patch.ts` (`CM_DrawDebugSurface`'s
    /// `r_debugSurface == 1` branch; the engine owns bot routing).
    pub fn draw<F>(&mut self, mut draw_poly: F)
    where
        F: FnMut(i32, &[Vec3]),
    {
        if self.hit.is_none() {
            return;
        }
        if !self.size_registered {
            self.host.cvars.register("cm_debugSize", "2", 0);
            self.size_registered = true;
        }
        let (patch, hit_index) = self.hit.take().unwrap();
        for (facet_index, facet) in patch.facets.iter().enumerate() {
            let mut planes = facet.borders.clone();
            planes.push(PatchBorder {
                plane: facet.surface,
                inward: false,
                no_adjust: false,
            });
            for border in planes.iter() {
                let original = patch_at(&patch.planes, border.plane);
                let first_plane = self.debug_plane(original, border.inward, 1.0);
                let mut winding: Option<CollisionWinding> =
                    Some(self.windings.base_for_plane(&first_plane));
                for clip in planes.iter() {
                    let Some(w) = winding.take() else { break };
                    if clip.plane == border.plane {
                        winding = Some(w);
                        continue;
                    }
                    let clip_plane = patch_at(&patch.planes, clip.plane);
                    let clip_value = self.debug_plane(clip_plane, !clip.inward, -1.0);
                    winding = self.windings.chop_in_place(w, &clip_value, 0.1);
                }
                if let Some(mut w) = winding {
                    draw_poly(if facet_index == hit_index { 4 } else { 1 }, w.points());
                    self.windings.free(&mut w);
                } else {
                    (self.host.print)("winding chopped away by border planes\n");
                }
            }
        }
        let points = self.debug_block_points;
        draw_poly(
            2,
            &[
                vec3(points[0].x, points[0].y, points[0].z),
                vec3(points[1].x, points[1].y, points[1].z),
                vec3(points[2].x, points[2].y, points[2].z),
            ],
        );
        let points = self.debug_block_points;
        draw_poly(
            2,
            &[
                vec3(points[2].x, points[2].y, points[2].z),
                vec3(points[3].x, points[3].y, points[3].z),
                vec3(points[0].x, points[0].y, points[0].z),
            ],
        );
        self.hit = Some((patch, hit_index));
    }

    fn debug_plane(&self, plane: &GeneratedPatchPlane, flip: bool, direction: f64) -> Plane {
        let normal = if flip {
            vec3(
                0.0 - plane.normal.x,
                0.0 - plane.normal.y,
                0.0 - plane.normal.z,
            )
        } else {
            plane.normal
        };
        let corner = vec3(
            if normal.x > 0.0 { 15.0 } else { -15.0 },
            if normal.y > 0.0 { 15.0 } else { -15.0 },
            if normal.z > 0.0 { 28.0 } else { -28.0 },
        );
        let base = if flip {
            -plane.distance
        } else {
            plane.distance
        };
        let distance = f32r(base + direction * self.cvar("cm_debugSize").numeric_value as f64);
        let neg = vec3(-normal.x, -normal.y, -normal.z);
        let dot = corner.x as f64 * neg.x as f64
            + corner.y as f64 * neg.y as f64
            + corner.z as f64 * neg.z as f64;
        let distance = f32r(distance + direction * dot.abs());
        Plane {
            normal,
            distance: distance as f32,
        }
    }

    fn cvar(&self, name: &str) -> CvarRead {
        self.host
            .cvars
            .get(name)
            .unwrap_or_else(|| panic!("Collision debug cvar {name} is not registered"))
    }
}
