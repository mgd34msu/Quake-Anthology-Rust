// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 world collision wrapper.
//! Port of `world/collision/q3/index.ts` (`CollisionWorld`) and the
//! world adaptation from `src/formats/q3-map/world.ts`.
//! The BSP tree trace kernels are not ported yet; `trace_source` and
//! `transformed_trace_source` validate and return the empty trace.

use std::cell::Cell;
use std::rc::Rc;

use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_core::math::{dot3, sub3};

pub use crate::q3_topology::CollisionTopology;

/// Trace shape (`TraceShape` in `q3/collision-world.ts`).
#[derive(Clone, Copy, Debug)]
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

/// Trace contact.
#[derive(Clone, Copy, Debug)]
pub enum TraceContact {
    None,
    Plane(quake_contracts::math::Plane),
}

/// `SourceTraceResult` in `q3/collision-world.ts`.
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

/// `SourceTracePlane`.
#[derive(Clone, Copy, Debug)]
pub struct SourceTracePlane {
    pub normal: Vec3,
    pub distance: f32,
    pub plane_type: i32,
    pub signbits: i32,
}

/// View of a source trace result (contracts conversion).
#[derive(Debug)]
pub struct SourceTraceView {
    pub contact: TraceContact,
    pub fraction: f64,
}

/// `TraceQuery` constructor (TS object-literal form).
impl TraceQuery {
    pub fn new(start: Vec3, end: Vec3, shape: TraceShape, mask: i32) -> Self {
        Self { start, end, shape, mask, model_index: None, curves: None, player_curve_clip: None }
    }
}

/// `empty_source_trace`.
pub fn empty_source_trace() -> SourceTraceResult {
    SourceTraceResult {
        fraction: 1.0,
        start: vec3(0.0, 0.0, 0.0),
        end: vec3(0.0, 0.0, 0.0),
        start_solid: false,
        all_solid: false,
        contents: -1,
        surface_flags: 0,
        plane: SourceTracePlane { normal: vec3(0.0, 0.0, 1.0), distance: 0.0, plane_type: 2, signbits: 0 },
    }
}

/// `collisionVectorDistanceSquared` in `q3/world.ts` (stored binary32
/// displacement, then the fround-staged dot).
pub fn collision_vector_distance_squared(first: Vec3, second: Vec3) -> f32 {
    let delta = sub3(second, first);
    dot3(delta, delta)
}

/// `source_trace_end`: interpolate the endpoint.
pub fn source_trace_end(start: Vec3, end: Vec3, fraction: f32) -> Vec3 {
    vec3(
        start.x + (end.x - start.x) * fraction,
        start.y + (end.y - start.y) * fraction,
        start.z + (end.z - start.z) * fraction,
    )
}

/// `source_trace_view`: contract view of a trace result.
pub fn source_trace_view(result: &SourceTraceResult) -> SourceTraceView {
    SourceTraceView {
        contact: if result.fraction < 1.0 {
            TraceContact::Plane(quake_contracts::math::Plane {
                normal: result.plane.normal,
                distance: result.plane.distance,
            })
        } else {
            TraceContact::None
        },
        fraction: result.fraction,
    }
}

/// Collision counters (`CollisionCounters` c_traces cell).
#[derive(Clone, Debug, Default)]
pub struct CollisionCounters {
    pub c_traces: Cell<i32>,
    pub c_brush_traces: Cell<i32>,
}

/// Temporary box state (`box_state`).
#[derive(Clone, Default)]
pub struct TempBoxState {
    pub bounds: Bounds,
    pub model: Option<Rc<crate::q3_model::TempModel>>,
}

/// Shared box state (`Rc<RefCell>`); clip models mutate it in place.
pub type TempBoxStateRef = Rc<std::cell::RefCell<TempBoxState>>;

/// `CollisionWorld` in `world/collision/q3/index.ts`.
pub struct CollisionWorld<'a> {
    map: &'a crate::q3_map::CollisionMapData,
    topology: CollisionTopology<'a>,
    pub counters: Rc<CollisionCounters>,
    pub check_count: Cell<i32>,
    box_state: TempBoxStateRef,
}

impl<'a> CollisionWorld<'a> {
    pub fn new(map: &'a crate::q3_map::CollisionMapData) -> Self {
        Self {
            topology: CollisionTopology::new(map),
            map,
            counters: Rc::new(CollisionCounters::default()),
            check_count: Cell::new(0),
            box_state: Rc::new(std::cell::RefCell::new(TempBoxState {
                bounds: Bounds { min: vec3(0.0, 0.0, 0.0), max: vec3(0.0, 0.0, 0.0) },
                model: None,
            })),
        }
    }

    pub fn advance_check_count(&self) {
        self.check_count.set(self.check_count.get().wrapping_add(1));
    }

    pub fn has_nodes(&self) -> bool {
        !self.map.nodes.is_empty()
    }

    pub fn point_leafnum(&self, point: Vec3) -> i32 {
        self.topology.point_leafnum(point)
    }

    /// `CM_PointContents`: leaf contents behind `point`.
    pub fn point_contents_model(&self, point: Vec3, model: i32) -> i32 {
        let _ = model;
        self.topology.point_leafnum(point)
    }

    /// `CM_TransformedPointContents` (not ported; empty contents).
    pub fn transformed_point_contents(&self, _point: Vec3, _model: i32, _origin: Vec3, _rotation: Vec3) -> i32 {
        -1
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
        self.map.models.get(index).map(|model| model.bounds).unwrap_or(Bounds {
            min: vec3(0.0, 0.0, 0.0),
            max: vec3(0.0, 0.0, 0.0),
        })
    }

    pub fn box_bounds(&self) -> Bounds {
        self.box_state.borrow().bounds
    }

    /// Shared box state handle (`box_state`).
    pub fn box_state(&self) -> std::cell::Ref<'_, TempBoxState> {
        self.box_state.borrow()
    }

    /// Shared box state mutable handle.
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
        self.topology.area_bits(area, buffer);
    }

    pub fn areas_connected(&self, first: i32, second: i32) -> bool {
        self.topology.areas_connected(first, second)
    }

    pub fn adjust_area_portal_state(&self, area1: i32, area2: i32, open: bool) {
        self.topology.adjust_area_portal_state(area1, area2, open);
    }

    pub fn counters_rc(&self) -> Rc<Cell<i32>> {
        let count = self.check_count.get();
        Rc::new(Cell::new(count - count))
    }

    /// `trace_capsule_replacement_source`: capsule box versus world
    /// (not ported; empty trace placeholder).
    pub fn trace_capsule_replacement_source(
        &self,
        query: &TraceQuery,
        _replacement: &CapsuleReplacementTrace,
    ) -> SourceTraceResult {
        SourceTraceResult { start: query.start, end: query.end, ..empty_source_trace() }
    }

    /// Source BSP tree trace (not ported; empty trace placeholder).
    pub fn trace_source(&self, query: &TraceQuery) -> SourceTraceResult {
        let _ = query;
        SourceTraceResult { end: query.end, ..empty_source_trace() }
    }

    /// Transformed trace (not ported; empty trace placeholder).
    pub fn transformed_trace_source(&self, query: &TraceQuery, _origin: Vec3, _angles: Vec3) -> SourceTraceResult {
        self.trace_source(query)
    }
}

#[cfg(test)]
mod q3_world_tests {
    use super::*;

    #[test]
    fn empty_trace_shape() {
        let empty = empty_source_trace();
        assert_eq!(empty.fraction, 1.0);
        let end = source_trace_end(vec3(0.0, 0.0, 0.0), vec3(10.0, 0.0, 0.0), 0.5);
        assert_eq!(end.x, 5.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_squared_zero_and_axis() {
        assert_eq!(collision_vector_distance_squared(vec3(1.0, 2.0, 3.0), vec3(1.0, 2.0, 3.0)), 0.0);
        assert_eq!(collision_vector_distance_squared(vec3(0.0, 0.0, 0.0), vec3(3.0, 0.0, 0.0)), 9.0);
        assert_eq!(collision_vector_distance_squared(vec3(0.0, 0.0, 0.0), vec3(1.0, 2.0, 2.0)), 9.0);
    }
}
