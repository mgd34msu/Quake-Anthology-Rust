// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 world collision trace.
//! Port of `world/collision/q3/world.ts` (`CollisionWorld`, `traceSource`,
//! `pointContents`, `transformedPointContents`, `traceMedia`) and the
//! dispatcher helpers from `world/collision/q3/index.ts`
//! (`sourceTraceView`, `sourceTraceEnd`, `emptySourceTrace`,
//! `collisionVectorDistanceSquared`). C++-numeric details (`Math.fround`
//! staging) are reproduced with `f32r`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::q3_clip_models::CollisionDebugSurface;
use crate::q3_collision::CollisionMapSettings;

use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_contracts::scene::BspPlane;
use quake_core::math::angles_to_axis;

pub use crate::q3_topology::CollisionTopology;

/// Trace shape (`TraceShape` in `world/collision/q3/world.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TraceShape {
    Point,
    Box { mins: Vec3, maxs: Vec3 },
    Capsule { mins: Vec3, maxs: Vec3 },
}

/// Trace query (`TraceQuery` in source space).
#[derive(Clone, Copy, Debug)]
pub struct TraceQuery {
    pub start: Vec3,
    pub end: Vec3,
    pub shape: TraceShape,
    pub mask: i32,
    pub model_index: Option<i32>,
    pub curves: Option<bool>,
    pub player_curve_clip: Option<bool>,
}

/// Trace contact (`TraceContact` in `world/collision/q3/world.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TraceContact {
    None,
    Plane(quake_contracts::math::Plane),
}

/// `SourceTraceResult` in `world/collision/q3/world.ts`.
#[derive(Clone, Copy, Debug)]
pub struct SourceTraceResult {
    pub fraction: f64,
    pub start: Vec3,
    pub end: Vec3,
    pub start_solid: bool,
    pub all_solid: bool,
    pub contents: i32,
    pub surface_flags: i32,
    pub plane: SourceTracePlane,
}

/// Convert the world result back to the temp-model form (f64 interior).
impl SourceTraceResult {
    pub fn to_source_trace(&self) -> crate::q3_model::SourceTrace {
        crate::q3_model::SourceTrace {
            fraction: self.fraction,
            all_solid: self.all_solid,
            start_solid: self.start_solid,
            plane: crate::q3_model::SourcePlane {
                normal: crate::cells::FVec3::from(self.plane.normal),
                distance: f64::from(self.plane.distance),
                plane_type: self.plane.plane_type,
                signbits: self.plane.signbits,
            },
            surface_flags: self.surface_flags,
            contents: self.contents,
            end: crate::cells::FVec3::from(self.end),
        }
    }
}

/// Fraction conversion (temp models are f64-interior).
pub fn source_fraction(fraction: f64) -> f32 {
    fraction as f32
}

/// `CapsuleReplacementTrace` box (temp-model capsule swap).
#[derive(Clone, Copy, Debug)]
pub struct CapsuleReplacementTrace {
    pub start: Vec3,
    pub end: Vec3,
    pub mins: Vec3,
    pub extents: Vec3,
    pub radius: f64,
    pub offset: Vec3,
    pub bounds: Bounds,
    pub stationary: bool,
    pub point_trace: bool,
}

/// `SourceTracePlane` in `world/collision/q3/world.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceTracePlane {
    pub normal: Vec3,
    pub distance: f32,
    pub plane_type: i32,
    pub signbits: i32,
}

/// View of a source trace result (contracts conversion).
#[derive(Debug, Clone, PartialEq)]
pub struct SourceTraceView {
    pub contact: TraceContact,
    pub fraction: f64,
    pub end: Vec3,
    pub start_solid: bool,
    pub all_solid: bool,
    pub contents: i32,
    pub surface_flags: i32,
}

/// `TraceQuery` constructor (TS object-literal form).
impl TraceQuery {
    pub fn new(start: Vec3, end: Vec3, shape: TraceShape, mask: i32) -> Self {
        Self {
            start,
            end,
            shape,
            mask,
            model_index: None,
            curves: None,
            player_curve_clip: None,
        }
    }
}

fn f32r(x: f64) -> f64 {
    (x as f32) as f64
}

fn at<T>(values: &[T], index: usize) -> &T {
    values
        .get(index)
        .unwrap_or_else(|| panic!("collision index {index} out of range"))
}

fn finite(point: Vec3) -> bool {
    point.x.is_finite() && point.y.is_finite() && point.z.is_finite()
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    vec3(a.x + b.x, a.y + b.y, a.z + b.z)
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    vec3(a.x - b.x, a.y - b.y, a.z - b.z)
}

fn scale(a: Vec3, s: f32) -> Vec3 {
    vec3(a.x * s, a.y * s, a.z * s)
}

fn lerp(from: Vec3, to: Vec3, t: f32) -> Vec3 {
    vec3(
        from.x + t * (to.x - from.x),
        from.y + t * (to.y - from.y),
        from.z + t * (to.z - from.z),
    )
}

/// `dot3` in `src/core/math.ts` (f32-rounded stage).
fn dot3(a: Vec3, b: Vec3) -> f32 {
    let x = f32r(a.x as f64 * b.x as f64);
    let y = f32r(a.y as f64 * b.y as f64);
    let z = f32r(a.z as f64 * b.z as f64);
    let s = f32r(x + y);
    f32r(s + z) as f32
}

fn bsp_trace_plane(plane: &BspPlane) -> SourceTracePlane {
    SourceTracePlane {
        normal: plane.plane.normal,
        distance: plane.plane.distance,
        plane_type: plane.plane_type,
        signbits: plane.signbits,
    }
}

/// `emptySourceTrace` in `world/collision/q3/world.ts`.
pub fn empty_source_trace() -> SourceTraceResult {
    SourceTraceResult {
        fraction: 1.0,
        start: vec3(0.0, 0.0, 0.0),
        end: vec3(0.0, 0.0, 0.0),
        start_solid: false,
        all_solid: false,
        contents: 0,
        surface_flags: 0,
        plane: SourceTracePlane {
            normal: vec3(0.0, 0.0, 0.0),
            distance: 0.0,
            plane_type: 0,
            signbits: 0,
        },
    }
}

/// `collisionVectorDistanceSquared` in `world/collision/q3/world.ts`.
pub fn collision_vector_distance_squared(first: Vec3, second: Vec3) -> f32 {
    let delta = sub(second, first);
    dot3(delta, delta)
}

/// `sourceTraceEnd` in `world/collision/q3/world.ts` (f32-staged lerp).
pub fn source_trace_end(start: Vec3, end: Vec3, fraction: f32) -> Vec3 {
    vec3(
        start.x + ((fraction as f64 * f32r(end.x as f64 - start.x as f64)) as f32),
        start.y + ((fraction as f64 * f32r(end.y as f64 - start.y as f64)) as f32),
        start.z + ((fraction as f64 * f32r(end.z as f64 - start.z as f64)) as f32),
    )
}

/// `sourceTraceView` in `world/collision/q3/world.ts`.
pub fn source_trace_view(result: &SourceTraceResult) -> SourceTraceView {
    let normal = result.plane.normal;
    let contact = if result.all_solid
        || result.fraction == 1.0
        || (normal.x == 0.0 && normal.y == 0.0 && normal.z == 0.0)
    {
        TraceContact::None
    } else {
        TraceContact::Plane(quake_contracts::math::Plane {
            normal,
            distance: result.plane.distance,
        })
    };
    SourceTraceView {
        contact,
        fraction: result.fraction,
        end: result.end,
        start_solid: result.start_solid,
        all_solid: result.all_solid,
        contents: result.contents,
        surface_flags: result.surface_flags,
    }
}

/// Collision counters (`CollisionCounters` in `q3/counters.ts`).
#[derive(Clone, Debug, Default)]
pub struct CollisionCounters {
    pub c_traces: Cell<i32>,
    pub c_brush_traces: Cell<i32>,
    pub c_patch_traces: Cell<i32>,
    pub c_pointcontents: Cell<i32>,
}

impl CollisionCounters {
    pub fn reset(&self) {
        self.c_traces.set(0);
        self.c_brush_traces.set(0);
        self.c_patch_traces.set(0);
        self.c_pointcontents.set(0);
    }
}

/// Temporary box state (`box_state`).
#[derive(Clone, Default)]
pub struct TempBoxState {
    pub bounds: Bounds,
    pub model: Option<Rc<crate::q3_model::TempModel>>,
}

/// Shared box state (`Rc<RefCell>`); clip models mutate it in place.
pub type TempBoxStateRef = Rc<std::cell::RefCell<TempBoxState>>;

struct ShapeInfo {
    center: Vec3,
    mins: Vec3,
    shape: crate::q3_patch::PatchShape,
}

fn shape_info(shape: TraceShape) -> ShapeInfo {
    match shape {
        TraceShape::Point => ShapeInfo {
            center: vec3(0.0, 0.0, 0.0),
            mins: vec3(0.0, 0.0, 0.0),
            shape: crate::q3_patch::PatchShape::Point {
                mins: vec3(0.0, 0.0, 0.0),
                extents: vec3(0.0, 0.0, 0.0),
            },
        },
        TraceShape::Box { mins, maxs } => {
            if !finite(mins) || !finite(maxs) {
                panic!("trace shape requires finite bounds");
            }
            let center = scale(add(mins, maxs), 0.5);
            let mins_r = sub(mins, center);
            let extents = sub(maxs, center);
            ShapeInfo {
                center,
                mins: mins_r,
                shape: crate::q3_patch::PatchShape::Box {
                    mins: mins_r,
                    extents,
                },
            }
        }
        TraceShape::Capsule { mins, maxs } => {
            if !finite(mins) || !finite(maxs) {
                panic!("trace shape requires finite bounds");
            }
            let center = scale(add(mins, maxs), 0.5);
            let mins_r = sub(mins, center);
            let extents = sub(maxs, center);
            let radius = (extents.x.min(extents.z)) as f64;
            let offset = vec3(0.0, 0.0, extents.z - radius as f32);
            ShapeInfo {
                center,
                mins: mins_r,
                shape: crate::q3_patch::PatchShape::Capsule {
                    extents,
                    radius,
                    offset,
                },
            }
        }
    }
}

fn shape_extents(shape: &crate::q3_patch::PatchShape) -> Vec3 {
    match *shape {
        crate::q3_patch::PatchShape::Point { extents, .. } => extents,
        crate::q3_patch::PatchShape::Box { extents, .. } => extents,
        crate::q3_patch::PatchShape::Capsule { extents, .. } => extents,
    }
}

fn expansion(shape: &crate::q3_patch::PatchShape, plane: &BspPlane) -> f64 {
    match *shape {
        crate::q3_patch::PatchShape::Point { .. } => 0.0,
        crate::q3_patch::PatchShape::Capsule { radius, offset, .. } => {
            radius + (dot3(plane.plane.normal, offset) as f64).abs()
        }
        crate::q3_patch::PatchShape::Box { mins, extents } => {
            let signs = plane.signbits;
            if signs >= 8 {
                panic!("CM brush plane signbits outside trace offsets");
            }
            let x = if signs & 1 != 0 { extents.x } else { mins.x };
            let y = if signs & 2 != 0 { extents.y } else { mins.y };
            let z = if signs & 4 != 0 { extents.z } else { mins.z };
            let n = plane.plane.normal;
            let v = f32r(
                f32r(f32r(n.x as f64 * f32r(x as f64)) + f32r(n.y as f64 * f32r(y as f64)))
                    + f32r(n.z as f64 * f32r(z as f64)),
            );
            -v
        }
    }
}

/// `CollisionWorld` in `world/collision/q3/world.ts`.
pub struct CollisionWorld<'a> {
    map: &'a crate::q3_map::CollisionMapData,
    topology: CollisionTopology<'a>,
    pub counters: Rc<CollisionCounters>,
    pub check_count: Cell<i32>,
    box_state: TempBoxStateRef,
    /// `CollisionDebugSurface` in `world/collision/q3/world.ts` (`#debug`,
    /// from `CollisionWorldProfile::Shared { owner }`); `None` disables
    /// patch debug (`debug: null` in TS).
    debug: RefCell<Option<CollisionDebugSurface>>,
    /// `CollisionWorld.#settings` in `world/collision/q3/world.ts`:
    /// the shared `cm_noAreas` / `cm_noCurves` / `cm_playerCurveClip`
    /// snapshot bound with [`CollisionWorld::bind_settings`]; `None`
    /// while unbound (TS `#settings === null` / `settings: null`).
    settings: RefCell<Option<CollisionMapSettings>>,
}

impl<'a> CollisionWorld<'a> {
    pub fn new(map: &'a crate::q3_map::CollisionMapData) -> Self {
        Self::new_with_debug(map, None)
    }

    /// With the shared patch debug surface (`CollisionWorldProfile` in
    /// `world/collision/q3/world.ts`); `None` matches the `new` path.
    pub fn new_with_debug(
        map: &'a crate::q3_map::CollisionMapData,
        debug: Option<CollisionDebugSurface>,
    ) -> Self {
        Self {
            topology: CollisionTopology::new(map),
            map,
            counters: Rc::new(CollisionCounters::default()),
            check_count: Cell::new(map.check_count.get()),
            box_state: Rc::new(std::cell::RefCell::new(TempBoxState {
                bounds: Bounds {
                    min: vec3(0.0, 0.0, 0.0),
                    max: vec3(0.0, 0.0, 0.0),
                },
                model: None,
            })),
            debug: RefCell::new(debug),
            settings: RefCell::new(None),
        }
    }

    /// `CollisionWorld.bindSettings` in `world/collision/q3/world.ts`:
    /// stores the bound `CollisionMapSettings` snapshot for later
    /// traces and area queries. The TS call also runs
    /// `settings.registerMap()` (cvar registration); the Rust snapshot
    /// form has no registry, so hosts register the cvars beforehand
    /// (see `CvarMapSettings`) and binding only stores the snapshot,
    /// exactly as `Q3Collision::bind_collision_settings` does.
    pub fn bind_settings(&self, settings: CollisionMapSettings) {
        let mut stored = self.settings.borrow_mut();
        *stored = Some(settings);
    }

    /// The snapshot last passed to [`CollisionWorld::bind_settings`],
    /// or `None` while unbound (TS `CollisionWorld.#settings === null`).
    pub fn bound_settings(&self) -> Option<CollisionMapSettings> {
        self.settings.borrow().clone()
    }

    /// Bound `cm_noAreas` (`CollisionWorld.#settings?.noAreas` in
    /// `world.ts`), used as the override for area queries.
    fn bound_no_areas(&self) -> Option<bool> {
        self.settings
            .borrow()
            .as_ref()
            .map(|settings| settings.no_areas)
    }

    pub fn advance_check_count(&self) {
        let next = self.check_count.get().wrapping_add(1);
        self.check_count.set(next);
        self.map.check_count.set(next);
    }

    pub fn has_nodes(&self) -> bool {
        !self.map.nodes.is_empty()
    }

    pub fn point_leafnum(&self, point: Vec3) -> i32 {
        let leaf = self.topology.point_leafnum(point);
        self.counters
            .c_pointcontents
            .set(self.counters.c_pointcontents.get().wrapping_add(1));
        leaf
    }

    fn point_contents_inner(&self, point: Vec3, model: i32) -> i32 {
        if !finite(point) {
            panic!("point contents requires finite coordinates");
        }
        let map = self.map;
        let model_ref = at(&map.models, model as usize);
        let mut contents = 0i32;
        if model != 0 {
            for i in 0..model_ref.brushes.len() {
                let brush = at(&map.brushes, model_ref.brushes.at(i) as usize);
                let mut inside = true;
                for s in 0..brush.side_count {
                    let side = at(&map.brush_sides, brush.first_side + s);
                    let plane = at(&map.planes, side.plane as usize);
                    if dot3(point, plane.plane.normal) as f64 > plane.plane.distance as f64 {
                        inside = false;
                        break;
                    }
                }
                if inside {
                    contents |= brush.contents;
                }
            }
            return contents;
        }
        let leaf_idx = self.point_leafnum(point) as usize;
        let leaf = at(&map.leaves, leaf_idx);
        for i in 0..leaf.brush_count {
            let brush = at(
                &map.brushes,
                map.leaf_brushes.at(leaf.first_brush + i) as usize,
            );
            let mut inside = true;
            for s in 0..brush.side_count {
                let side = at(&map.brush_sides, brush.first_side + s);
                let plane = at(&map.planes, side.plane as usize);
                if dot3(point, plane.plane.normal) as f64 > plane.plane.distance as f64 {
                    inside = false;
                    break;
                }
            }
            if inside {
                contents |= brush.contents;
            }
        }
        contents
    }

    /// `CM_PointContents` / `CollisionWorld.pointContents` in `world/collision/q3/world.ts`.
    pub fn point_contents_model(&self, point: Vec3, model: i32) -> i32 {
        self.point_contents_inner(point, model)
    }

    /// `CM_TransformedPointContents` / `CollisionWorld.transformedPointContents`.
    pub fn transformed_point_contents(
        &self,
        point: Vec3,
        model: i32,
        origin: Vec3,
        angles: Vec3,
    ) -> i32 {
        if !finite(origin) || !finite(angles) {
            panic!("model transform requires finite coordinates");
        }
        let local = sub(point, origin);
        if model == crate::q3_clip_models::SOURCE_BOX_MODEL_HANDLE
            || (angles.x == 0.0 && angles.y == 0.0 && angles.z == 0.0)
        {
            return self.point_contents_inner(local, model);
        }
        let axis = angles_to_axis(angles);
        let rotated = vec3(
            dot3(local, axis.forward),
            dot3(local, axis.left),
            dot3(local, axis.up),
        );
        self.point_contents_inner(rotated, model)
    }

    pub fn box_leafnums(&self, bounds: &Bounds, limit: usize) -> crate::q3_topology::BoxLeafList {
        self.topology.box_leafnums(bounds, limit)
    }

    pub fn leaf_area(&self, index: usize) -> i32 {
        self.topology.leaf_area(index)
    }

    pub fn leaf_cluster(&self, index: usize) -> i32 {
        self.topology.leaf_cluster(index)
    }

    pub fn model_count(&self) -> usize {
        self.map.models.len()
    }

    pub fn model_bounds(&self, index: usize) -> Bounds {
        self.map
            .models
            .get(index)
            .map(|model| model.bounds)
            .unwrap_or(Bounds {
                min: vec3(0.0, 0.0, 0.0),
                max: vec3(0.0, 0.0, 0.0),
            })
    }

    pub fn box_bounds(&self) -> Bounds {
        self.box_state.borrow().bounds
    }

    pub fn box_state(&self) -> std::cell::Ref<'_, TempBoxState> {
        self.box_state.borrow()
    }

    pub fn box_state_mut(&self) -> std::cell::RefMut<'_, TempBoxState> {
        self.box_state.borrow_mut()
    }

    pub fn cluster_count(&self) -> i32 {
        self.map.cluster_count
    }

    pub fn cluster_byte_row(&self, cluster: i32) -> Vec<u8> {
        let row_bytes = self.map.visibility_row_bytes.unwrap_or(0) as usize;
        let mut row = Vec::with_capacity(row_bytes);
        for offset in 0..row_bytes {
            row.push(self.topology.cluster_byte(cluster, offset));
        }
        row
    }

    pub fn cluster_visible(&self, from: i32, to: i32) -> bool {
        self.topology.cluster_visible(from, to)
    }

    pub fn area_count(&self) -> i32 {
        self.map.areas.len() as i32
    }

    pub fn area_bits(&self, area: i32, buffer: &mut [u8]) {
        // `CollisionWorld.areaBits` passes the bound `noAreas` override
        // through to topology; the topology flag on this world is always
        // false (no setter is exposed), so a bound `true` short-circuits
        // while a bound `false` (or unbound) matches that override.
        if let Some(true) = self.bound_no_areas() {
            let bytes = (self.map.areas.len() + 7) >> 3;
            if buffer.len() < bytes {
                panic!("area bits need {bytes} bytes");
            }
            buffer[..bytes].fill(255);
            return;
        }
        self.topology.area_bits(area, buffer);
    }

    pub fn areas_connected(&self, first: i32, second: i32) -> bool {
        if let Some(true) = self.bound_no_areas() {
            return true;
        }
        self.topology.areas_connected(first, second)
    }

    pub fn adjust_area_portal_state(&self, area1: i32, area2: i32, open: bool) {
        self.topology.adjust_area_portal_state(area1, area2, open);
    }

    fn trace_impl(
        &self,
        query: &TraceQuery,
        start: Vec3,
        end: Vec3,
        shape: crate::q3_patch::PatchShape,
        size_mins: Vec3,
        stationary: bool,
        replacement: Option<&CapsuleReplacementTrace>,
    ) -> SourceTraceResult {
        if !finite(query.start) || !finite(query.end) {
            panic!("trace requires finite coordinates and integer contents mask");
        }
        // Bound `cm_noCurves` / `cm_playerCurveClip` gate the per-query
        // curve flags (`CollisionWorld.#settings` in `world.ts` `#trace`):
        // unbound worlds keep the raw per-query flags, bound worlds AND
        // them with the snapshot. The resolved flags ride back into the
        // owned query so every patch/leaf site below sees one gate.
        let bound = self.bound_settings();
        let curves = query.curves.unwrap_or(true)
            && bound
                .as_ref()
                .map(|settings| !settings.no_curves)
                .unwrap_or(true);
        let player_curve_clip = query.player_curve_clip.unwrap_or(true)
            && bound
                .as_ref()
                .map(|settings| settings.player_curve_clip)
                .unwrap_or(true);
        let query_owned = TraceQuery {
            curves: Some(curves),
            player_curve_clip: Some(player_curve_clip),
            ..*query
        };
        let query = &query_owned;
        let map = self.map;
        let model_index = query.model_index.unwrap_or(0);
        let check = map.check_count.get();
        if replacement.is_none() {
            self.advance_check_count();
            self.counters
                .c_traces
                .set(self.counters.c_traces.get().wrapping_add(1));
        }
        let _ = check;
        let mut fraction: f32 = 1.0;
        let mut all_solid = false;
        let mut start_solid = false;
        let mut trace_plane = empty_source_trace().plane;
        let mut contents = 0i32;
        let mut surface_flags = 0i32;
        let point_trace =
            !stationary && size_mins.x == 0.0 && size_mins.y == 0.0 && size_mins.z == 0.0;
        let mut position_bounds: Option<Bounds> = None;
        if stationary {
            if let Some(rep) = replacement {
                position_bounds = Some(rep.bounds);
            } else if let crate::q3_patch::PatchShape::Capsule { radius, offset, .. } = shape {
                position_bounds = Some(Bounds {
                    min: vec3(
                        start.x - offset.x.abs() - radius as f32,
                        start.y - offset.y.abs() - radius as f32,
                        start.z - offset.z.abs() - radius as f32,
                    ),
                    max: vec3(
                        start.x + offset.x.abs() + radius as f32,
                        start.y + offset.y.abs() + radius as f32,
                        start.z + offset.z.abs() + radius as f32,
                    ),
                });
            } else {
                let extents = shape_extents(&shape);
                position_bounds = Some(Bounds {
                    min: add(start, size_mins),
                    max: add(start, extents),
                });
            }
        }
        let extents_for_offset = shape_extents(&shape);
        let brush_trace = |index: usize,
                           fraction: &mut f32,
                           all_solid: &mut bool,
                           start_solid: &mut bool,
                           trace_plane: &mut SourceTracePlane,
                           contents: &mut i32,
                           surface_flags: &mut i32,
                           counters: &CollisionCounters,
                           check: i32|
         -> bool {
            let brush = at(&map.brushes, index);
            if brush.check_count.get() == check {
                return false;
            }
            brush.check_count.set(check);
            let flags = brush.contents;
            if (flags & query.mask) == 0 || brush.side_count == 0 {
                return false;
            }
            if !stationary {
                counters
                    .c_brush_traces
                    .set(counters.c_brush_traces.get().wrapping_add(1));
            }
            let mut enter = -1.0f32;
            let mut leave = 1.0f32;
            let mut start_out = false;
            let mut get_out = false;
            let mut lead: Option<(BspPlane, i32)> = None;
            if let Some(bounds) = &position_bounds {
                let bb = brush.bounds;
                if bounds.min.x > bb.max.x
                    || bounds.min.y > bb.max.y
                    || bounds.min.z > bb.max.z
                    || bounds.max.x < bb.min.x
                    || bounds.max.y < bb.min.y
                    || bounds.max.z < bb.min.z
                {
                    return false;
                }
            }
            let start_idx = if stationary { 6 } else { 0 };
            for i in start_idx..brush.side_count {
                let side = at(&map.brush_sides, brush.first_side + i);
                let plane = at(&map.planes, side.plane as usize);
                let distance = f32r(plane.plane.distance as f64 + expansion(&shape, plane));
                let mut first = start;
                let mut last = end;
                if let crate::q3_patch::PatchShape::Capsule { offset, .. } = shape {
                    if dot3(plane.plane.normal, offset) > 0.0 {
                        first = sub(start, offset);
                        last = sub(end, offset);
                    } else {
                        first = add(start, offset);
                        last = add(end, offset);
                    }
                }
                let d1 = f32r(dot3(first, plane.plane.normal) as f64 - distance) as f32;
                if stationary {
                    if d1 > 0.0 {
                        return false;
                    }
                    continue;
                }
                let d2 = f32r(dot3(last, plane.plane.normal) as f64 - distance) as f32;
                if d1 > 0.0 {
                    start_out = true;
                }
                if d2 > 0.0 {
                    get_out = true;
                }
                if d1 > 0.0 && (d2 >= 0.125 || d2 >= d1) {
                    return false;
                }
                if d1 <= 0.0 && d2 <= 0.0 {
                    continue;
                }
                if d1 > d2 {
                    let f = (f32r(f32r(d1 as f64 - 0.125) / f32r(d1 as f64 - d2 as f64)) as f32)
                        .max(0.0);
                    if f > enter {
                        enter = f;
                        lead = Some((*plane, side.surface_flags));
                    }
                } else {
                    let v = f32r(f32r(d1 as f64 + 0.125) / f32r(d1 as f64 - d2 as f64)) as f32;
                    leave = leave.min(v.min(1.0));
                }
            }
            if !start_out {
                *start_solid = true;
                if !get_out {
                    *all_solid = true;
                    *fraction = 0.0;
                    *contents = flags;
                }
                return false;
            }
            if enter < leave && enter > -1.0 && enter < *fraction {
                if let Some((plane, sf)) = lead {
                    *fraction = enter.max(0.0);
                    *trace_plane = bsp_trace_plane(&plane);
                    *contents = flags;
                    *surface_flags = sf;
                }
            }
            *fraction == 0.0
        };
        let patch_trace = |index: usize,
                           fraction: &mut f32,
                           all_solid: &mut bool,
                           start_solid: &mut bool,
                           trace_plane: &mut SourceTracePlane,
                           contents: &mut i32,
                           surface_flags: &mut i32,
                           counters: &CollisionCounters,
                           check: i32,
                           debug: &RefCell<Option<CollisionDebugSurface>>|
         -> bool {
            let Some(patch) = map.patch(index) else {
                return false;
            };
            if patch.check_count.get() == check {
                return false;
            }
            patch.check_count.set(check);
            if (patch.contents & query.mask) == 0 {
                return false;
            }
            if stationary {
                let position_shape = match shape {
                    crate::q3_patch::PatchShape::Point { mins, extents } => {
                        crate::q3_patch::PatchShape::Box { mins, extents }
                    }
                    ref other => *other,
                };
                if crate::q3_patch::position_in_patch(&patch.collide, start, &position_shape) {
                    *all_solid = true;
                    *start_solid = true;
                    *fraction = 0.0;
                    *contents = patch.contents;
                }
            } else {
                counters
                    .c_patch_traces
                    .set(counters.c_patch_traces.get().wrapping_add(1));
                let use_point = if let Some(rep) = replacement {
                    rep.point_trace
                } else {
                    point_trace
                };
                let patch_shape = if use_point {
                    crate::q3_patch::PatchShape::Point {
                        mins: size_mins,
                        extents: extents_for_offset,
                    }
                } else {
                    shape
                };
                if let crate::q3_patch::PatchShape::Point { .. } = patch_shape {
                    if query.player_curve_clip == Some(false) {
                        return false;
                    }
                }
                let mut debug_guard = debug.borrow_mut();
                let hit = crate::q3_patch::trace_patch_max_with_debug(
                    &patch.collide,
                    start,
                    end,
                    &patch_shape,
                    *fraction as f64,
                    debug_guard.as_mut(),
                );
                if let Some(h) = hit {
                    *fraction = h.fraction as f32;
                    trace_plane.normal = h.normal;
                    trace_plane.distance = h.distance as f32;
                    *contents = patch.contents;
                    *surface_flags = patch.surface_flags;
                }
            }
            *fraction == 0.0
        };
        let check_now = map.check_count.get();
        if model_index != 0 {
            let model = if (model_index as usize) < map.models.len() {
                Some(at(&map.models, model_index as usize))
            } else {
                None
            };
            if let Some(model) = model {
                for i in 0..model.brushes.len() {
                    if fraction == 0.0 {
                        break;
                    }
                    let idx = model.brushes.at(i) as usize;
                    let done = brush_trace(
                        idx,
                        &mut fraction,
                        &mut all_solid,
                        &mut start_solid,
                        &mut trace_plane,
                        &mut contents,
                        &mut surface_flags,
                        &self.counters,
                        check_now,
                    );
                    if done || fraction == 0.0 {
                        break;
                    }
                }
                if fraction != 0.0 && query.curves != Some(false) {
                    for i in 0..model.surfaces.len() {
                        if fraction == 0.0 {
                            break;
                        }
                        let idx = model.surfaces.at(i) as usize;
                        let done = patch_trace(
                            idx,
                            &mut fraction,
                            &mut all_solid,
                            &mut start_solid,
                            &mut trace_plane,
                            &mut contents,
                            &mut surface_flags,
                            &self.counters,
                            check_now,
                            &self.debug,
                        );
                        if done || fraction == 0.0 {
                            break;
                        }
                    }
                }
            }
        } else if stationary {
            let extents = match shape {
                crate::q3_patch::PatchShape::Point { .. } => vec3(0.0, 0.0, 0.0),
                _ => extents_for_offset,
            };
            let leaf_bounds = Bounds {
                min: sub(add(start, size_mins), vec3(1.0, 1.0, 1.0)),
                max: add(add(start, extents), vec3(1.0, 1.0, 1.0)),
            };
            let leaves = self.topology.box_leafnums(&leaf_bounds, 1024).leaves;
            self.advance_check_count();
            let check2 = map.check_count.get();
            for leaf_idx in leaves {
                if all_solid {
                    break;
                }
                if fraction == 0.0 {
                    break;
                }
                let leaf = at(&map.leaves, leaf_idx);
                let mut stop = false;
                for i in 0..leaf.brush_count {
                    let idx = map.leaf_brushes.at(leaf.first_brush + i) as usize;
                    let done = brush_trace(
                        idx,
                        &mut fraction,
                        &mut all_solid,
                        &mut start_solid,
                        &mut trace_plane,
                        &mut contents,
                        &mut surface_flags,
                        &self.counters,
                        check2,
                    );
                    if done || fraction == 0.0 {
                        stop = true;
                        break;
                    }
                }
                if stop {
                    break;
                }
                if query.curves == Some(false) {
                    continue;
                }
                for i in 0..leaf.surface_count {
                    let idx = map.leaf_surfaces.at(leaf.first_surface + i) as usize;
                    let done = patch_trace(
                        idx,
                        &mut fraction,
                        &mut all_solid,
                        &mut start_solid,
                        &mut trace_plane,
                        &mut contents,
                        &mut surface_flags,
                        &self.counters,
                        check2,
                        &self.debug,
                    );
                    if done || fraction == 0.0 {
                        stop = true;
                        break;
                    }
                }
                if stop {
                    break;
                }
            }
        } else {
            fn tree_trace(
                map: &crate::q3_map::CollisionMapData,
                query: &TraceQuery,
                start: Vec3,
                end: Vec3,
                shape: crate::q3_patch::PatchShape,
                size_mins: Vec3,
                point_trace: bool,
                fraction: &mut f32,
                all_solid: &mut bool,
                start_solid: &mut bool,
                trace_plane: &mut SourceTracePlane,
                contents: &mut i32,
                surface_flags: &mut i32,
                counters: &CollisionCounters,
                check: i32,
                debug: &RefCell<Option<CollisionDebugSurface>>,
                p1f: f32,
                p2f: f32,
                p1: Vec3,
                p2: Vec3,
                index: i32,
                extents_for_offset: Vec3,
                position_bounds: Option<Bounds>,
                stationary: bool,
            ) {
                if *fraction <= p1f {
                    return;
                }
                if index < 0 {
                    let leaf_idx = (-1 - index) as usize;
                    let leaf = at(&map.leaves, leaf_idx);
                    for i in 0..leaf.brush_count {
                        if *fraction == 0.0 {
                            return;
                        }
                        let idx = map.leaf_brushes.at(leaf.first_brush + i) as usize;
                        let brush = at(&map.brushes, idx);
                        if brush.check_count.get() == check {
                            continue;
                        }
                        brush.check_count.set(check);
                        let flags = brush.contents;
                        if (flags & query.mask) == 0 || brush.side_count == 0 {
                            continue;
                        }
                        if !stationary {
                            counters
                                .c_brush_traces
                                .set(counters.c_brush_traces.get().wrapping_add(1));
                        }
                        let mut enter = -1.0f32;
                        let mut leave = 1.0f32;
                        let mut start_out = false;
                        let mut get_out = false;
                        let mut lead: Option<(BspPlane, i32)> = None;
                        if let Some(bounds) = &position_bounds {
                            let bb = brush.bounds;
                            if bounds.min.x > bb.max.x
                                || bounds.min.y > bb.max.y
                                || bounds.min.z > bb.max.z
                                || bounds.max.x < bb.min.x
                                || bounds.max.y < bb.min.y
                                || bounds.max.z < bb.min.z
                            {
                                continue;
                            }
                        }
                        let mut early_out = false;
                        for s in 0..brush.side_count {
                            let side = at(&map.brush_sides, brush.first_side + s);
                            let plane = at(&map.planes, side.plane as usize);
                            let distance =
                                f32r(plane.plane.distance as f64 + expansion(&shape, plane));
                            let mut first = start;
                            let mut last = end;
                            if let crate::q3_patch::PatchShape::Capsule { offset, .. } = shape {
                                if dot3(plane.plane.normal, offset) > 0.0 {
                                    first = sub(start, offset);
                                    last = sub(end, offset);
                                } else {
                                    first = add(start, offset);
                                    last = add(end, offset);
                                }
                            }
                            let d1 = f32r(dot3(first, plane.plane.normal) as f64 - distance) as f32;
                            let d2 = f32r(dot3(last, plane.plane.normal) as f64 - distance) as f32;
                            if d1 > 0.0 {
                                start_out = true;
                            }
                            if d2 > 0.0 {
                                get_out = true;
                            }
                            if d1 > 0.0 && (d2 >= 0.125 || d2 >= d1) {
                                early_out = true;
                                break;
                            }
                            if d1 <= 0.0 && d2 <= 0.0 {
                                continue;
                            }
                            if d1 > d2 {
                                let f =
                                    (f32r(f32r(d1 as f64 - 0.125) / f32r(d1 as f64 - d2 as f64))
                                        as f32)
                                        .max(0.0);
                                if f > enter {
                                    enter = f;
                                    lead = Some((*plane, side.surface_flags));
                                }
                            } else {
                                let v = f32r(f32r(d1 as f64 + 0.125) / f32r(d1 as f64 - d2 as f64))
                                    as f32;
                                leave = leave.min(v.min(1.0));
                            }
                        }
                        if early_out {
                            continue;
                        }
                        if !start_out {
                            *start_solid = true;
                            if !get_out {
                                *all_solid = true;
                                *fraction = 0.0;
                                *contents = flags;
                            }
                        } else if enter < leave && enter > -1.0 && enter < *fraction {
                            if let Some((plane, sf)) = lead {
                                *fraction = enter.max(0.0);
                                *trace_plane = bsp_trace_plane(&plane);
                                *contents = flags;
                                *surface_flags = sf;
                            }
                        }
                        if *fraction == 0.0 {
                            return;
                        }
                    }
                    if query.curves == Some(false) {
                        return;
                    }
                    for i in 0..leaf.surface_count {
                        if *fraction == 0.0 {
                            return;
                        }
                        let idx = map.leaf_surfaces.at(leaf.first_surface + i) as usize;
                        let Some(patch) = map.patch(idx) else {
                            continue;
                        };
                        if patch.check_count.get() == check {
                            continue;
                        }
                        patch.check_count.set(check);
                        if (patch.contents & query.mask) == 0 {
                            continue;
                        }
                        counters
                            .c_patch_traces
                            .set(counters.c_patch_traces.get().wrapping_add(1));
                        let use_point = point_trace;
                        let patch_shape = if use_point {
                            crate::q3_patch::PatchShape::Point {
                                mins: size_mins,
                                extents: extents_for_offset,
                            }
                        } else {
                            shape
                        };
                        if let crate::q3_patch::PatchShape::Point { .. } = patch_shape {
                            if query.player_curve_clip == Some(false) {
                                continue;
                            }
                        }
                        let mut debug_guard = debug.borrow_mut();
                        let hit = crate::q3_patch::trace_patch_max_with_debug(
                            &patch.collide,
                            start,
                            end,
                            &patch_shape,
                            *fraction as f64,
                            debug_guard.as_mut(),
                        );
                        if let Some(h) = hit {
                            *fraction = h.fraction as f32;
                            trace_plane.normal = h.normal;
                            trace_plane.distance = h.distance as f32;
                            *contents = patch.contents;
                            *surface_flags = patch.surface_flags;
                        }
                    }
                    return;
                }
                let node = at(&map.nodes, index as usize);
                let plane = at(&map.planes, node.0 as usize);
                let coord = |p: Vec3| -> f64 {
                    match plane.plane_type {
                        0 => p.x as f64,
                        1 => p.y as f64,
                        2 => p.z as f64,
                        _ => dot3(p, plane.plane.normal) as f64,
                    }
                };
                let t1 = f32r(coord(p1) - plane.plane.distance as f64) as f32;
                let t2 = f32r(coord(p2) - plane.plane.distance as f64) as f32;
                let mut offset = 0.0f32;
                if !point_trace && !matches!(shape, crate::q3_patch::PatchShape::Point { .. }) {
                    offset = match plane.plane_type {
                        0 => extents_for_offset.x,
                        1 => extents_for_offset.y,
                        2 => extents_for_offset.z,
                        _ => 2048.0,
                    };
                }
                if t1 >= offset + 1.0 && t2 >= offset + 1.0 {
                    tree_trace(
                        map,
                        query,
                        start,
                        end,
                        shape,
                        size_mins,
                        point_trace,
                        fraction,
                        all_solid,
                        start_solid,
                        trace_plane,
                        contents,
                        surface_flags,
                        counters,
                        check,
                        debug,
                        p1f,
                        p2f,
                        p1,
                        p2,
                        node.1[0],
                        extents_for_offset,
                        position_bounds,
                        stationary,
                    );
                    return;
                }
                if t1 < -offset - 1.0 && t2 < -offset - 1.0 {
                    tree_trace(
                        map,
                        query,
                        start,
                        end,
                        shape,
                        size_mins,
                        point_trace,
                        fraction,
                        all_solid,
                        start_solid,
                        trace_plane,
                        contents,
                        surface_flags,
                        counters,
                        check,
                        debug,
                        p1f,
                        p2f,
                        p1,
                        p2,
                        node.1[1],
                        extents_for_offset,
                        position_bounds,
                        stationary,
                    );
                    return;
                }
                let mut side = 0usize;
                let mut f1 = 1.0f32;
                let mut f2 = 0.0f32;
                if t1 < t2 {
                    side = 1;
                    f2 = (t1 + offset + 0.125) / (t1 - t2);
                    f1 = (t1 - offset + 0.125) / (t1 - t2);
                } else if t1 > t2 {
                    f2 = (t1 - offset - 0.125) / (t1 - t2);
                    f1 = (t1 + offset + 0.125) / (t1 - t2);
                }
                f1 = (f32r(f1 as f64) as f32).clamp(0.0, 1.0);
                f2 = (f32r(f2 as f64) as f32).clamp(0.0, 1.0);
                let first_child = node.1[side];
                let second_child = node.1[1 - side];
                let mid1 = lerp(p1, p2, f1);
                let mid2 = lerp(p1, p2, f2);
                tree_trace(
                    map,
                    query,
                    start,
                    end,
                    shape,
                    size_mins,
                    point_trace,
                    fraction,
                    all_solid,
                    start_solid,
                    trace_plane,
                    contents,
                    surface_flags,
                    counters,
                    check,
                    debug,
                    p1f,
                    f32r(p1f as f64 + (p2f as f64 - p1f as f64) * f1 as f64) as f32,
                    p1,
                    mid1,
                    first_child,
                    extents_for_offset,
                    position_bounds,
                    stationary,
                );
                tree_trace(
                    map,
                    query,
                    start,
                    end,
                    shape,
                    size_mins,
                    point_trace,
                    fraction,
                    all_solid,
                    start_solid,
                    trace_plane,
                    contents,
                    surface_flags,
                    counters,
                    check,
                    debug,
                    f32r(p1f as f64 + (p2f as f64 - p1f as f64) * f2 as f64) as f32,
                    p2f,
                    mid2,
                    p2,
                    second_child,
                    extents_for_offset,
                    position_bounds,
                    stationary,
                );
            }
            let start_idx = if map.nodes.is_empty() { -1 } else { 0 };
            tree_trace(
                self.map,
                query,
                start,
                end,
                shape,
                size_mins,
                point_trace,
                &mut fraction,
                &mut all_solid,
                &mut start_solid,
                &mut trace_plane,
                &mut contents,
                &mut surface_flags,
                &self.counters,
                self.map.check_count.get(),
                &self.debug,
                0.0,
                1.0,
                start,
                end,
                start_idx,
                extents_for_offset,
                position_bounds,
                stationary,
            );
        }
        SourceTraceResult {
            fraction: fraction as f64,
            start: query.start,
            end: if fraction == 1.0 {
                query.end
            } else {
                source_trace_end(query.start, query.end, fraction)
            },
            start_solid,
            all_solid,
            contents,
            surface_flags,
            plane: trace_plane,
        }
    }

    /// `traceSource` in `world/collision/q3/world.ts`.
    pub fn trace_source(&self, query: &TraceQuery) -> SourceTraceResult {
        if query.model_index == Some(crate::q3_clip_models::SOURCE_CAPSULE_MODEL_HANDLE) {
            return crate::q3_clip_models::SourceClipModels::new(self)
                .trace(query, crate::q3_clip_models::SOURCE_CAPSULE_MODEL_HANDLE);
        }
        let info = shape_info(query.shape);
        let stationary = query.start.x == query.end.x
            && query.start.y == query.end.y
            && query.start.z == query.end.z;
        self.trace_impl(
            query,
            add(query.start, info.center),
            add(query.end, info.center),
            info.shape,
            info.mins,
            stationary,
            None,
        )
    }

    /// `traceCapsuleReplacementSource` in `world/collision/q3/world.ts`.
    pub fn trace_capsule_replacement_source(
        &self,
        query: &TraceQuery,
        replacement: &CapsuleReplacementTrace,
    ) -> SourceTraceResult {
        let shape = crate::q3_patch::PatchShape::Capsule {
            extents: replacement.extents,
            radius: replacement.radius,
            offset: replacement.offset,
        };
        let mut with_model = *query;
        with_model.model_index = Some(crate::q3_clip_models::SOURCE_BOX_MODEL_HANDLE);
        self.trace_impl(
            &with_model,
            replacement.start,
            replacement.end,
            shape,
            replacement.mins,
            replacement.stationary,
            Some(replacement),
        )
    }

    /// `transformedTraceSource` in `world/collision/q3/world.ts`.
    pub fn transformed_trace_source(
        &self,
        query: &TraceQuery,
        origin: Vec3,
        angles: Vec3,
    ) -> SourceTraceResult {
        if query.model_index == Some(crate::q3_clip_models::SOURCE_CAPSULE_MODEL_HANDLE) {
            return crate::q3_clip_models::SourceClipModels::new(self).transformed_trace(
                query,
                crate::q3_clip_models::SOURCE_CAPSULE_MODEL_HANDLE,
                origin,
                angles,
            );
        }
        if !finite(origin) {
            panic!("model transform requires finite coordinates");
        }
        if query.model_index != Some(crate::q3_clip_models::SOURCE_BOX_MODEL_HANDLE)
            && !finite(angles)
        {
            panic!("model transform requires finite coordinates");
        }
        let info = shape_info(query.shape);
        let axis = if query.model_index != Some(crate::q3_clip_models::SOURCE_BOX_MODEL_HANDLE)
            && (angles.x != 0.0 || angles.y != 0.0 || angles.z != 0.0)
        {
            Some(angles_to_axis(angles))
        } else {
            None
        };
        let rotate = |point: Vec3| -> Vec3 {
            match &axis {
                None => point,
                Some(a) => vec3(
                    dot3(point, a.forward),
                    dot3(point, a.left),
                    dot3(point, a.up),
                ),
            }
        };
        let start0 = rotate(sub(add(query.start, info.center), origin));
        let finish0 = rotate(sub(add(query.end, info.center), origin));
        let stationary = start0.x == finish0.x && start0.y == finish0.y && start0.z == finish0.z;
        let first_extents = shape_extents(&info.shape);
        let center2 = scale(add(info.mins, first_extents), 0.5);
        let mins2 = sub(info.mins, center2);
        let shape = match info.shape {
            crate::q3_patch::PatchShape::Capsule {
                extents,
                radius,
                offset,
            } => {
                let new_offset = match &axis {
                    None => offset,
                    Some(a) => vec3(
                        a.forward.z * offset.z,
                        -a.left.z * offset.z,
                        a.up.z * offset.z,
                    ),
                };
                crate::q3_patch::PatchShape::Capsule {
                    extents: sub(extents, center2),
                    radius,
                    offset: new_offset,
                }
            }
            crate::q3_patch::PatchShape::Box { extents, .. } => crate::q3_patch::PatchShape::Box {
                mins: mins2,
                extents: sub(extents, center2),
            },
            other => other,
        };
        let mins_for_trace = match shape {
            crate::q3_patch::PatchShape::Box { mins, .. } => mins,
            _ => mins2,
        };
        let result = self.trace_impl(
            query,
            add(start0, center2),
            add(finish0, center2),
            shape,
            mins_for_trace,
            stationary,
            None,
        );
        let end = source_trace_end(query.start, query.end, result.fraction as f32);
        if result.fraction == 1.0 {
            return SourceTraceResult { end, ..result };
        }
        if axis.is_none() {
            return SourceTraceResult { end, ..result };
        }
        let a = axis.unwrap();
        let n = result.plane.normal;
        let normal = vec3(
            a.forward.x * n.x + a.left.x * n.y + a.up.x * n.z,
            a.forward.y * n.x + a.left.y * n.y + a.up.y * n.z,
            a.forward.z * n.x + a.left.z * n.y + a.up.z * n.z,
        );
        SourceTraceResult {
            end,
            plane: SourceTracePlane {
                normal,
                distance: result.plane.distance,
                plane_type: result.plane.plane_type,
                signbits: result.plane.signbits,
            },
            ..result
        }
    }

    /// `trace` in `world/collision/q3/world.ts` (view).
    pub fn trace(&self, query: &TraceQuery) -> SourceTraceView {
        source_trace_view(&self.trace_source(query))
    }

    /// `transformedTrace` view.
    pub fn transformed_trace(
        &self,
        query: &TraceQuery,
        origin: Vec3,
        angles: Vec3,
    ) -> SourceTraceView {
        source_trace_view(&self.transformed_trace_source(query, origin, angles))
    }

    /// `traceMedia` in `world/collision/q3/world.ts`.
    pub fn trace_media(&self, query: &TraceQuery, fraction: f32) -> crate::media::TraceMedia {
        let info = shape_info(query.shape);
        let model_index = query.model_index.unwrap_or(0);
        let start_c = add(query.start, info.center);
        let end_c = add(query.end, info.center);
        let shape = info.shape;
        let extents = shape_extents(&shape);
        let mins = info.mins;
        let size_max = match shape {
            crate::q3_patch::PatchShape::Capsule { offset, radius, .. } => vec3(
                offset.x.abs() + radius as f32,
                offset.y.abs() + radius as f32,
                offset.z.abs() + radius as f32,
            ),
            _ => extents,
        };
        let size_min = match shape {
            crate::q3_patch::PatchShape::Capsule { .. } => scale(size_max, -1.0),
            _ => mins,
        };
        let reached = source_trace_end(start_c, end_c, fraction);
        let envelope = Bounds {
            min: vec3(
                start_c.x.min(reached.x) + size_min.x - 1.0,
                start_c.y.min(reached.y) + size_min.y - 1.0,
                start_c.z.min(reached.z) + size_min.z - 1.0,
            ),
            max: vec3(
                start_c.x.max(reached.x) + size_max.x + 1.0,
                start_c.y.max(reached.y) + size_max.y + 1.0,
                start_c.z.max(reached.z) + size_max.z + 1.0,
            ),
        };
        let map = self.map;
        let mut candidates: Vec<usize> = Vec::new();
        if model_index != 0 {
            if (model_index as usize) < map.models.len() {
                let m = at(&map.models, model_index as usize);
                for i in 0..m.brushes.len() {
                    candidates.push(m.brushes.at(i) as usize);
                }
            }
        } else {
            self.topology.visit_leaves(&envelope, |leaf_idx| {
                let leaf = at(&map.leaves, leaf_idx);
                for i in 0..leaf.brush_count {
                    candidates.push(map.leaf_brushes.at(leaf.first_brush + i) as usize);
                }
            });
        }
        let mut seen = std::collections::HashSet::new();
        let mut brushes: Vec<crate::media::MediumBrush> = Vec::new();
        for idx in candidates {
            if !seen.insert(idx) {
                continue;
            }
            let brush = at(&map.brushes, idx);
            if crate::collision2::convert_contents(
                brush.contents,
                crate::collision2::CollisionFamily::Q3,
                crate::collision2::CollisionFamily::Q1,
            ) == -1
            {
                continue;
            }
            let mut planes = Vec::with_capacity(brush.side_count);
            for s in 0..brush.side_count {
                let side = at(&map.brush_sides, brush.first_side + s);
                planes.push(*at(&map.planes, side.plane as usize));
            }
            brushes.push(crate::media::MediumBrush {
                contents: brush.contents,
                planes,
            });
        }
        let numeric = quake_core::numeric::NumericOperations::new(
            quake_contracts::numeric::NumericProfile::q3_binary32(),
        );
        let shape_clone = shape;
        let distance = |probe: &BspPlane, endpoint: crate::media::MediaEndpoint| -> f32 {
            let point = match endpoint {
                crate::media::MediaEndpoint::Start => start_c,
                crate::media::MediaEndpoint::End => end_c,
            };
            let distance = ((probe.plane.distance as f64)
                + (if let crate::q3_patch::PatchShape::Capsule { radius, .. } = shape_clone {
                    radius
                } else {
                    expansion(&shape_clone, probe)
                })) as f32;
            let mut p = point;
            if let crate::q3_patch::PatchShape::Capsule { offset, .. } = shape_clone {
                if dot3(probe.plane.normal, offset) > 0.0 {
                    p = sub(point, offset);
                } else {
                    p = add(point, offset);
                }
            }
            f32r(dot3(p, probe.plane.normal) as f64 - distance as f64) as f32
        };
        crate::media::trace_brush_media(
            &brushes,
            crate::collision2::CollisionFamily::Q3,
            &distance,
            &numeric,
            fraction,
        )
    }
}
