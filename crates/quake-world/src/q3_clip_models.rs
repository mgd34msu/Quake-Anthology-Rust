// SPDX-License-Identifier: GPL-2.0-or-later
//! Clip handles (`world/collision/q3/clip-models.ts`): the map's inline
//! model indexes plus the source's single reusable temporary box hull,
//! including the `CollisionBoxStorage` ("world" vs "private") path.

use crate::cells::FVec3;
use crate::q3_model::{TempModel, TempShape};
use crate::q3_world::{
    CollisionWorld, SourceTracePlane, SourceTraceResult, TraceQuery, TraceShape,
};
use quake_contracts::math::{vec3, Bounds, Vec3};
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
        Self {
            world,
            storage,
            private_bounds: std::cell::Cell::new(initial),
            private_box: std::cell::RefCell::new(None),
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
        // when the world storage is present; for private storage the box
        // branch below rebuilds the model.
        self.set_storage_bounds(bounds);
        if capsule {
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
                model_to_result(&capsule.trace_capsule_replacement_source(
                    query.start,
                    query.end,
                    temp_shape(query.shape),
                    query.mask,
                    self.world,
                    None,
                ), query.start)
            } else {
                model_to_result(&capsule.trace_source_untransformed(
                    query.start,
                    query.end,
                    temp_shape(query.shape),
                    query.mask,
                ), query.start)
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
                model_to_result(&model.trace_source_untransformed(
                    query.start,
                    query.end,
                    temp_shape(query.shape),
                    query.mask,
                ), query.start)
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
                model_to_result(&capsule.trace_capsule_replacement_source(
                    query.start,
                    query.end,
                    temp_shape(query.shape),
                    query.mask,
                    self.world,
                    Some((origin, angles)),
                ), query.start)
            } else {
                model_to_result(&capsule.transformed_trace_source(
                    query.start,
                    query.end,
                    temp_shape(query.shape),
                    query.mask,
                    origin,
                    angles,
                ), query.start)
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
                model_to_result(&model.transformed_trace_source(
                    query.start,
                    query.end,
                    temp_shape(query.shape),
                    query.mask,
                    origin,
                    rotation,
                ), query.start)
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
