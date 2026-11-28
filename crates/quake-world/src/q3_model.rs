// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 temporary collision models (`world/collision/q3/model.ts`).
//! Owned temporary box/capsule hulls translated from id Software's
//! `cm_load.c`/`cm_trace.c`. Math mirrors the TS precision exactly:
//! `add3`/`sub3`/`scale3` are plain f64, `dot3`/`length3` are f32-rounded,
//! and each `Math.fround` point in the source is rounded here.

use crate::cells::{add, scale, sub, FVec3};
use crate::q3_world::{CollisionCounters, CollisionWorld, TempBoxStateRef};
use quake_contracts::math::{vec3, Bounds, Vec3};
use std::rc::Rc;

const BODY: i32 = 0x0200_0000;
const EPSILON: f64 = 0.125;

/// `Math.fround` in TS: the f64→f32 narrowing.
fn f32r(x: f64) -> f64 {
    (x as f32) as f64
}

/// `dot3` in `src/core/math.ts` (f32-rounded products and sums).
fn d3(a: FVec3, b: FVec3) -> f64 {
    f32r(f32r(f32r(a.x * b.x) + f32r(a.y * b.y)) + f32r(a.z * b.z))
}

/// `length3` in `src/core/math.ts`.
fn len3(a: FVec3) -> f64 {
    f32r(d3(a, a).sqrt())
}

fn finite(v: FVec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

/// Prepared query shape (`PreparedShape` in `q3/model.ts`).
#[derive(Clone, Copy, Debug)]
pub struct PreparedShape {
    pub center: FVec3,
    pub mins: FVec3,
    pub extents: FVec3,
    pub capsule: bool,
    pub radius: f64,
    pub halfheight: f64,
    pub offset: FVec3,
}

fn prepare(mins: FVec3, maxs: FVec3, capsule: bool) -> PreparedShape {
    if !finite(mins) || !finite(maxs) {
        panic!("trace shape requires finite bounds");
    }
    let center = scale(add(mins, maxs), 0.5);
    let mins = sub(mins, center);
    let extents = sub(maxs, center);
    let radius = extents.x.min(extents.z);
    PreparedShape {
        center,
        mins,
        extents,
        capsule,
        radius,
        halfheight: extents.z,
        offset: FVec3 {
            x: 0.0,
            y: 0.0,
            z: f32r(extents.z - radius),
        },
    }
}

/// f32-stored world vector from the f64 interior.
pub fn fvec_to_vec3(f: FVec3) -> Vec3 {
    Vec3 {
        x: f.x as f32,
        y: f.y as f32,
        z: f.z as f32,
    }
}

/// Source trace plane (`SourceTracePlane` in `q3/world.ts`).
#[derive(Clone, Copy, Debug, Default)]
pub struct SourcePlane {
    pub normal: FVec3,
    pub distance: f64,
    pub plane_type: i32,
    pub signbits: i32,
}

/// Source trace result (`SourceTraceResult` in `q3/world.ts`).
#[derive(Clone, Copy, Debug)]
pub struct SourceTrace {
    pub fraction: f64,
    pub all_solid: bool,
    pub start_solid: bool,
    pub plane: SourcePlane,
    pub surface_flags: i32,
    pub contents: i32,
    pub end: FVec3,
}

fn zero_plane() -> SourcePlane {
    SourcePlane {
        normal: FVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        distance: 0.0,
        plane_type: 0,
        signbits: 0,
    }
}

/// `sourceTraceEnd` in `q3/world.ts`. Takes the original query endpoints.
pub fn source_trace_end(start: FVec3, end: FVec3, fraction: f64) -> FVec3 {
    FVec3 {
        x: start.x + f32r(fraction * f32r(end.x - start.x)),
        y: start.y + f32r(fraction * f32r(end.y - start.y)),
        z: start.z + f32r(fraction * f32r(end.z - start.z)),
    }
}

fn computed_box_plane(min: FVec3, max: FVec3, index: usize) -> SourcePlane {
    let (normal, distance, plane_type, signbits) = match index {
        0 => (
            FVec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            max.x,
            0,
            0,
        ),
        1 => (
            FVec3 {
                x: -1.0,
                y: 0.0,
                z: 0.0,
            },
            -min.x,
            3,
            1,
        ),
        2 => (
            FVec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            max.y,
            1,
            0,
        ),
        3 => (
            FVec3 {
                x: 0.0,
                y: -1.0,
                z: 0.0,
            },
            -min.y,
            4,
            2,
        ),
        4 => (
            FVec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            max.z,
            2,
            0,
        ),
        5 => (
            FVec3 {
                x: 0.0,
                y: 0.0,
                z: -1.0,
            },
            -min.z,
            5,
            4,
        ),
        _ => panic!("computed temporary box side outside six planes"),
    };
    SourcePlane {
        normal,
        distance,
        plane_type,
        signbits,
    }
}

/// `traceBox` in `q3/model.ts`, shared by the `storage === null` and
/// live-storage legs. The temporary box brush is a solid six-sided
/// axis-aligned hull (`CollisionBrush` initialized from its bounds, per
/// the `pointContents` comment in `q3/model.ts`): contents [`BODY`],
/// zero surface flags, and the six [`computed_box_plane`]s of its live
/// bounds. `retained` is the `retainedPositionBounds` override
/// (`{ min: add3(start, shape.mins), max: add3(start, shape.extents) }`
/// in the capsule swap leg). The source `brush.checkCount === storage.checkCount`
/// visit stamp is not representable here (`TempBoxState` carries no check
/// counters); the caller advances the world check count once per temp trace
/// (`SourceClipModels`), so the single-brush stamp never skips a trace a
/// plain call would perform.
#[allow(clippy::too_many_arguments)]
fn trace_box(
    work: &mut SourceTrace,
    brush_min: FVec3,
    brush_max: FVec3,
    start: FVec3,
    end: FVec3,
    shape: &PreparedShape,
    stationary: bool,
    mask: i32,
    counters: &CollisionCounters,
    retained: Option<(FVec3, FVec3)>,
) {
    // Static brushes carry BODY contents, so the content-mask pre-check is
    // the only gate on this path.
    if mask & BODY == 0 {
        return;
    }
    if !stationary {
        counters
            .c_brush_traces
            .set(counters.c_brush_traces.get().wrapping_add(1));
    }
    if stationary {
        let (min, max) = match retained {
            Some((rmin, rmax)) => (rmin, rmax),
            None if shape.capsule => (
                FVec3 {
                    x: start.x - shape.offset.x.abs() - shape.radius,
                    y: start.y - shape.offset.y.abs() - shape.radius,
                    z: start.z - shape.offset.z.abs() - shape.radius,
                },
                FVec3 {
                    x: start.x + shape.offset.x.abs() + shape.radius,
                    y: start.y + shape.offset.y.abs() + shape.radius,
                    z: start.z + shape.offset.z.abs() + shape.radius,
                },
            ),
            None => (add(start, shape.mins), add(start, shape.extents)),
        };
        if min.x > brush_max.x
            || min.y > brush_max.y
            || min.z > brush_max.z
            || max.x < brush_min.x
            || max.y < brush_min.y
            || max.z < brush_min.z
        {
            return;
        }
    }
    let mut enter = -1.0f64;
    let mut leave = 1.0f64;
    let mut start_out = false;
    let mut get_out = false;
    let mut lead: Option<SourcePlane> = None;
    let start_index = if stationary { 6 } else { 0 };
    for index in start_index..6 {
        let plane = computed_box_plane(brush_min, brush_max, index);
        let n = plane.normal;
        let mut expansion = shape.radius;
        if !shape.capsule {
            let signs = plane.signbits;
            if signs >= 8 {
                panic!("CM brush plane signbits outside trace offsets");
            }
            let x = if signs & 1 != 0 {
                shape.extents.x
            } else {
                shape.mins.x
            };
            let y = if signs & 2 != 0 {
                shape.extents.y
            } else {
                shape.mins.y
            };
            let z = if signs & 4 != 0 {
                shape.extents.z
            } else {
                shape.mins.z
            };
            expansion =
                -f32r(f32r(f32r(n.x * f32r(x)) + f32r(n.y * f32r(y))) + f32r(n.z * f32r(z)));
        }
        let distance = f32r(plane.distance + expansion);
        let (mut first, mut last) = (start, end);
        if shape.capsule {
            let offset = if d3(n, shape.offset) > 0.0 {
                scale(shape.offset, -1.0)
            } else {
                shape.offset
            };
            first = add(start, offset);
            last = add(end, offset);
        }
        let d1 = f32r(d3(first, n) - distance);
        if stationary {
            if d1 > 0.0 {
                return;
            }
            continue;
        }
        let d2 = f32r(d3(last, n) - distance);
        if d1 > 0.0 {
            start_out = true;
        }
        if d2 > 0.0 {
            get_out = true;
        }
        if d1 > 0.0 && (d2 >= EPSILON || d2 >= d1) {
            return;
        }
        if d1 <= 0.0 && d2 <= 0.0 {
            continue;
        }
        if d1 > d2 {
            let fraction = (f32r(f32r(d1 - EPSILON) / f32r(d1 - d2))).max(0.0);
            if fraction > enter {
                enter = fraction;
                lead = Some(plane);
            }
        } else {
            leave = leave.min(f32r(f32r(d1 + EPSILON) / f32r(d1 - d2)).min(1.0));
        }
    }
    if !start_out {
        work.start_solid = true;
        if !get_out {
            work.all_solid = true;
            work.fraction = 0.0;
            work.contents = BODY;
        }
    } else if enter < leave && enter > -1.0 && enter < work.fraction {
        if let Some(plane) = lead {
            work.fraction = enter.max(0.0);
            work.plane = plane;
            work.surface_flags = 0;
            work.contents = BODY;
        }
    }
}

/// The source capsule quadratic uses two inverse-square-root Newton steps
/// (`capsuleSquareRoot` in `q3/model.ts`).
fn capsule_square_root(number: f64) -> f64 {
    let x = f32r(number * 0.5);
    let mut y = f32::from_bits(0x5f37_59df - (((number as f32).to_bits()) >> 1)) as f64;
    y = f32r(y * f32r(1.5 - f32r(f32r(x * y) * y)));
    y = f32r(y * f32r(1.5 - f32r(f32r(x * y) * y)));
    f32r(number * y)
}

fn distance_from_line_squared(point: FVec3, start: FVec3, end: FVec3, direction: FVec3) -> f64 {
    let projection = add(start, scale(direction, d3(sub(point, start), direction)));
    for (projected, first, last) in [
        (projection.x, start.x, end.x),
        (projection.y, start.y, end.y),
        (projection.z, start.z, end.z),
    ] {
        if (projected > first && projected > last) || (projected < first && projected < last) {
            let nearer = if (projected - first).abs() < (projected - last).abs() {
                start
            } else {
                end
            };
            let delta = sub(point, nearer);
            return d3(delta, delta);
        }
    }
    let delta = sub(point, projection);
    d3(delta, delta)
}

/// `traceRounded` in `q3/model.ts`.
#[allow(clippy::too_many_arguments)]
fn trace_rounded(
    work: &mut SourceTrace,
    origin: FVec3,
    radius: f64,
    halfheight: Option<f64>,
    start: FVec3,
    end: FVec3,
    model_origin: FVec3,
) {
    let cylinder = halfheight.is_some();
    let zero_z = |v: FVec3| FVec3 {
        x: v.x,
        y: v.y,
        z: 0.0,
    };
    let start2d = if cylinder { zero_z(start) } else { start };
    let end2d = if cylinder { zero_z(end) } else { end };
    let origin2d = if cylinder { zero_z(origin) } else { origin };
    let delta = sub(start2d, origin2d);
    let radius_sq = f32r(radius * radius);
    if (halfheight.is_none()
        || (start.z <= f32r(origin.z + halfheight.unwrap())
            && start.z >= f32r(origin.z - halfheight.unwrap())))
        && d3(delta, delta) < radius_sq
    {
        work.fraction = 0.0;
        work.start_solid = true;
        let end_delta = sub(end2d, origin2d);
        if d3(end_delta, end_delta) < radius_sq {
            work.all_solid = true;
        }
        return;
    }
    let movement = sub(end2d, start2d);
    let length = len3(movement);
    let direction = if length == 0.0 {
        FVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }
    } else {
        scale(movement, f32r(1.0 / length))
    };
    let closest = distance_from_line_squared(origin2d, start2d, end2d, direction);
    let end_delta = sub(end2d, origin2d);
    let near_radius = f32r(radius + EPSILON);
    if closest >= radius_sq && d3(end_delta, end_delta) > f32r(near_radius * near_radius) {
        return;
    }
    let inflated = f32r(radius + 1.0);
    let b = f32r(2.0 * d3(direction, delta));
    let c = f32r(d3(delta, delta) - f32r(inflated * inflated));
    let determinant = f32r(f32r(b * b) - f32r(4.0 * c));
    if determinant <= 0.0 {
        return;
    }
    let mut fraction = f32r(f32r(-b - capsule_square_root(determinant)) * 0.5);
    fraction = if fraction < 0.0 {
        0.0
    } else {
        f32r(fraction / length)
    };
    // TS: `if (!(fraction < work.fraction)) return;` — a NaN fraction never
    // updates the work (plain `<` keeps that NaN behavior).
    let improves = fraction < work.fraction;
    if !improves {
        return;
    }
    let intersection = source_trace_end(start, end, fraction);
    if let Some(halfheight) = halfheight {
        if intersection.z > f32r(origin.z + halfheight)
            || intersection.z < f32r(origin.z - halfheight)
        {
            return;
        }
    }
    let mut normal = sub(intersection, origin);
    if cylinder {
        normal = FVec3 {
            x: normal.x,
            y: normal.y,
            z: 0.0,
        };
    }
    normal = scale(normal, f32r(1.0 / inflated));
    work.fraction = fraction;
    work.plane = SourcePlane {
        normal,
        distance: d3(normal, add(model_origin, intersection)),
        plane_type: work.plane.plane_type,
        signbits: work.plane.signbits,
    };
    work.contents = BODY;
}

/// `positionCapsule` in `q3/model.ts`.
fn position_capsule(
    work: &mut SourceTrace,
    target: &PreparedShape,
    start: FVec3,
    shape: &PreparedShape,
) {
    let top = add(start, shape.offset);
    let bottom = sub(start, shape.offset);
    let upper = add(target.center, target.offset);
    let lower = sub(target.center, target.offset);
    let radius = f32r(shape.radius + target.radius);
    let squared = f32r(radius * radius);
    for endpoint in [top, bottom] {
        for target_endpoint in [upper, lower] {
            let delta = sub(target_endpoint, endpoint);
            if d3(delta, delta) < squared {
                work.all_solid = true;
                work.start_solid = true;
                work.fraction = 0.0;
            }
        }
    }
    // Preserve CM_TestCapsuleInCapsule's original upper/lower comparison order.
    if (top.z >= upper.z && top.z <= lower.z) || (bottom.z >= upper.z && bottom.z <= lower.z) {
        let delta = FVec3 {
            x: top.x - upper.x,
            y: top.y - upper.y,
            z: 0.0,
        };
        if d3(delta, delta) < squared {
            work.all_solid = true;
            work.start_solid = true;
            work.fraction = 0.0;
        }
    }
}

/// Query shape input for a temporary-model trace: the prepared shape's raw
/// mins/maxs, or a point trace.
#[derive(Clone, Copy, Debug)]
pub struct TempShape {
    pub mins: Option<FVec3>,
    pub maxs: Option<FVec3>,
    pub capsule: bool,
}

impl TempShape {
    pub fn point() -> Self {
        Self {
            mins: None,
            maxs: None,
            capsule: false,
        }
    }

    pub fn from_bounds(mins: FVec3, maxs: FVec3, capsule: bool) -> Self {
        Self {
            mins: Some(mins),
            maxs: Some(maxs),
            capsule,
        }
    }

    fn prepare(&self) -> PreparedShape {
        match (self.mins, self.maxs) {
            (None, None) => PreparedShape {
                center: FVec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                mins: FVec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                extents: FVec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                capsule: false,
                radius: 0.0,
                halfheight: 0.0,
                offset: FVec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            },
            (Some(mins), Some(maxs)) => prepare(mins, maxs, self.capsule),
            _ => panic!("trace shape requires finite bounds"),
        }
    }
}

/// Temporary collision model (`TemporaryCollisionModel` in `q3/model.ts`).
/// `storage` is the Rust analogue of `CollisionBoxStorage` (`TempBoxStateRef`
/// in `q3_world.rs`): `None` is the `storage === null` branch (owned bounds),
/// `Some` is the live-storage branch (bounds/sides read from the shared box
/// state on every call). As in the TS constructor, stray `bounds` keep being
/// validated. Do not cache a storage-backed model in its own storage state
/// (`TempBoxState::model`): the `Rc` cycle would leak.
#[derive(Clone)]
pub enum TempModel {
    Box {
        bounds: Bounds,
        counters: Rc<CollisionCounters>,
        storage: Option<TempBoxStateRef>,
    },
    Capsule {
        bounds: Bounds,
        target: PreparedShape,
        counters: Rc<CollisionCounters>,
        storage: Option<TempBoxStateRef>,
    },
}

impl std::fmt::Debug for TempModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Box {
                bounds,
                counters,
                storage,
            } => f
                .debug_struct("Box")
                .field("bounds", bounds)
                .field("counters", counters)
                .field("storage_live", &storage.is_some())
                .finish(),
            Self::Capsule {
                bounds,
                target,
                counters,
                storage,
            } => f
                .debug_struct("Capsule")
                .field("bounds", bounds)
                .field("target", target)
                .field("counters", counters)
                .field("storage_live", &storage.is_some())
                .finish(),
        }
    }
}

/// Fresh counters (the TS `new CollisionCounters()` default).
fn fresh_counters() -> Rc<CollisionCounters> {
    Rc::new(CollisionCounters::default())
}

impl TempModel {
    pub fn new_box(bounds: Bounds) -> Self {
        Self::new_box_with_counters(bounds, fresh_counters())
    }

    pub fn new_box_with_counters(bounds: Bounds, counters: Rc<CollisionCounters>) -> Self {
        Self::new_box_with_counters_and_storage(bounds, counters, None)
    }

    /// Box model with live storage (`CollisionBoxStorage` in `q3/model.ts`):
    /// bounds/trace/contents read the shared box state on every call.
    pub fn new_box_with_storage(bounds: Bounds, storage: TempBoxStateRef) -> Self {
        Self::new_box_with_counters_and_storage(bounds, fresh_counters(), Some(storage))
    }

    pub fn new_box_with_counters_and_storage(
        bounds: Bounds,
        counters: Rc<CollisionCounters>,
        storage: Option<TempBoxStateRef>,
    ) -> Self {
        if !bounds.min.x.is_finite()
            || !bounds.min.y.is_finite()
            || !bounds.min.z.is_finite()
            || !bounds.max.x.is_finite()
            || !bounds.max.y.is_finite()
            || !bounds.max.z.is_finite()
        {
            panic!("temporary box requires finite plane distances");
        }
        Self::Box {
            bounds,
            counters,
            storage,
        }
    }

    pub fn new_capsule(bounds: Bounds) -> Self {
        Self::new_capsule_with_counters(bounds, fresh_counters())
    }

    pub fn new_capsule_with_counters(bounds: Bounds, counters: Rc<CollisionCounters>) -> Self {
        Self::new_capsule_with_counters_and_storage(bounds, counters, None)
    }

    /// Capsule model with live storage (`CollisionBoxStorage` in `q3/model.ts`):
    /// owned bounds/target are kept, but contents and the box-versus-capsule
    /// swap trace go through the shared box state.
    pub fn new_capsule_with_storage(bounds: Bounds, storage: TempBoxStateRef) -> Self {
        Self::new_capsule_with_counters_and_storage(bounds, fresh_counters(), Some(storage))
    }

    pub fn new_capsule_with_counters_and_storage(
        bounds: Bounds,
        counters: Rc<CollisionCounters>,
        storage: Option<TempBoxStateRef>,
    ) -> Self {
        let (min, max) = (FVec3::from(bounds.min), FVec3::from(bounds.max));
        if !finite(min) || !finite(max) || min.x > max.x || min.y > max.y || min.z > max.z {
            panic!("temporary hull requires finite ordered bounds");
        }
        let target = prepare(min, max, true);
        Self::Capsule {
            bounds,
            target,
            counters,
            storage,
        }
    }

    pub fn counters(&self) -> &CollisionCounters {
        match self {
            Self::Box { counters, .. } => counters,
            Self::Capsule { counters, .. } => counters,
        }
    }

    /// Live storage box bounds as interior vectors (`storage.brush.bounds`).
    fn storage_bounds_f64(storage: &TempBoxStateRef) -> (FVec3, FVec3) {
        let state = storage.borrow();
        (FVec3::from(state.bounds.min), FVec3::from(state.bounds.max))
    }

    pub fn bounds(&self) -> Bounds {
        match self {
            // Box with storage reads `storage.brush.bounds` live; capsule
            // keeps its owned construction bounds (`q3/model.ts` ctor).
            Self::Box {
                bounds, storage, ..
            } => match storage {
                Some(storage) => storage.borrow().bounds,
                None => *bounds,
            },
            Self::Capsule { bounds, .. } => *bounds,
        }
    }

    /// `TemporaryCollisionModel.pointContents` in `q3/model.ts`. With storage
    /// the source tests the temporary box brush (`storage.brush`, live sides);
    /// owned models test the box from their bounds.
    pub fn point_contents(&self, point: Vec3) -> i32 {
        if !point.x.is_finite() || !point.y.is_finite() || !point.z.is_finite() {
            panic!("point contents requires finite coordinates");
        }
        let storage = match self {
            Self::Box { storage, .. } | Self::Capsule { storage, .. } => storage,
        };
        if let Some(storage) = storage {
            let (min, max) = Self::storage_bounds_f64(storage);
            let point_f = FVec3::from(point);
            for index in 0..6 {
                let plane = computed_box_plane(min, max, index);
                if d3(point_f, plane.normal) > plane.distance {
                    return 0;
                }
            }
            return BODY;
        }
        let bounds = self.bounds();
        let inside = point.x >= bounds.min.x
            && point.x <= bounds.max.x
            && point.y >= bounds.min.y
            && point.y <= bounds.max.y
            && point.z >= bounds.min.z
            && point.z <= bounds.max.z;
        if inside {
            BODY
        } else {
            0
        }
    }

    /// `TemporaryCollisionModel.transformedPointContents` in `q3/model.ts`.
    pub fn transformed_point_contents(&self, point: Vec3, origin: Vec3, angles: Vec3) -> i32 {
        if !origin.x.is_finite() || !origin.y.is_finite() || !origin.z.is_finite() {
            panic!("model transform requires finite coordinates");
        }
        if !angles.x.is_finite() || !angles.y.is_finite() || !angles.z.is_finite() {
            panic!("model transform requires finite coordinates");
        }
        let mut local = sub(FVec3::from(point), FVec3::from(origin));
        if matches!(self, Self::Capsule { .. }) {
            let axis = quake_core::math::angles_to_axis(angles);
            local = FVec3 {
                x: d3(local, FVec3::from(axis.forward)),
                y: d3(local, FVec3::from(axis.left)),
                z: d3(local, FVec3::from(axis.up)),
            };
        }
        self.point_contents(Vec3 {
            x: local.x as f32,
            y: local.y as f32,
            z: local.z as f32,
        })
    }

    /// `TemporaryCollisionModel.traceSource` in `q3/model.ts`: the
    /// untransformed form (no origin translation, no re-centering).
    pub fn trace_source_untransformed(
        &self,
        query_start: Vec3,
        query_end: Vec3,
        shape: TempShape,
        mask: i32,
    ) -> SourceTrace {
        let (qstart, qend) = (FVec3::from(query_start), FVec3::from(query_end));
        let prepared = shape.prepare();
        let start = add(qstart, prepared.center);
        let finish = add(qend, prepared.center);
        let stationary = query_start.x == query_end.x
            && query_start.y == query_end.y
            && query_start.z == query_end.z;
        let mut result = self.trace(
            qstart,
            qend,
            &prepared,
            start,
            finish,
            stationary,
            mask,
            FVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        );
        result.end = if result.fraction == 1.0 {
            qend
        } else {
            source_trace_end(qstart, qend, result.fraction)
        };
        result
    }

    /// `TemporaryCollisionModel.transformedTraceSource` in `q3/model.ts`.
    pub fn transformed_trace_source(
        &self,
        query_start: Vec3,
        query_end: Vec3,
        shape: TempShape,
        mask: i32,
        origin: Vec3,
        angles: Vec3,
    ) -> SourceTrace {
        let (qstart, qend) = (FVec3::from(query_start), FVec3::from(query_end));
        let (origin, angles) = (FVec3::from(origin), FVec3::from(angles));
        if !finite(origin) || !finite(angles) {
            panic!("model transform requires finite coordinates");
        }
        let mut prepared = shape.prepare();
        let axis = if !matches!(self, Self::Box { .. })
            && (angles.x != 0.0 || angles.y != 0.0 || angles.z != 0.0)
        {
            Some(quake_core::math::angles_to_axis(Vec3 {
                x: angles.x as f32,
                y: angles.y as f32,
                z: angles.z as f32,
            }))
        } else {
            None
        };
        if let Some(axis) = &axis {
            prepared.offset = FVec3 {
                x: axis.forward.z as f64 * prepared.offset.z,
                y: -(axis.left.z as f64) * prepared.offset.z,
                z: axis.up.z as f64 * prepared.offset.z,
            };
        }
        let rot = |point: FVec3| -> FVec3 {
            match &axis {
                None => point,
                Some(axis) => FVec3 {
                    x: d3(point, FVec3::from(axis.forward)),
                    y: d3(point, FVec3::from(axis.left)),
                    z: d3(point, FVec3::from(axis.up)),
                },
            }
        };
        let centered_start = add(qstart, prepared.center);
        let centered_end = add(qend, prepared.center);
        let mut start = rot(sub(centered_start, origin));
        let mut finish = rot(sub(centered_end, origin));
        let stationary = start.x == finish.x && start.y == finish.y && start.z == finish.z;
        // CM_Trace centers CM_TransformedBoxTrace's stored bounds a second time.
        let center = scale(add(prepared.mins, prepared.extents), 0.5);
        prepared.mins = sub(prepared.mins, center);
        prepared.extents = sub(prepared.extents, center);
        start = add(start, center);
        finish = add(finish, center);
        let mut result = self.trace(
            qstart, qend, &prepared, start, finish, stationary, mask, origin,
        );
        result.end = if result.fraction == 1.0 {
            qend
        } else {
            source_trace_end(qstart, qend, result.fraction)
        };
        if let Some(axis) = &axis {
            if result.fraction != 1.0 {
                let n = result.plane.normal;
                result.plane.normal = FVec3 {
                    x: f32r(f32r(axis.forward.x as f64 * n.x) + f32r(axis.left.x as f64 * n.y))
                        + f32r(axis.up.x as f64 * n.z),
                    y: f32r(f32r(axis.forward.y as f64 * n.x) + f32r(axis.left.y as f64 * n.y))
                        + f32r(axis.up.y as f64 * n.z),
                    z: f32r(f32r(axis.forward.z as f64 * n.x) + f32r(axis.left.z as f64 * n.y))
                        + f32r(axis.up.z as f64 * n.z),
                };
            }
        }
        result
    }

    /// `TemporaryCollisionModel.traceCapsuleReplacementSource` in
    /// `q3/model.ts`: the capsule swap resolved through the world.
    pub fn trace_capsule_replacement_source(
        &self,
        query_start: Vec3,
        query_end: Vec3,
        shape: TempShape,
        mask: i32,
        world: &CollisionWorld,
        transform: Option<(Vec3, Vec3)>,
    ) -> SourceTrace {
        let (qstart, qend) = (FVec3::from(query_start), FVec3::from(query_end));
        let (origin, angles) = match transform {
            None => (
                FVec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                FVec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            ),
            Some((origin, angles)) => (FVec3::from(origin), FVec3::from(angles)),
        };
        if transform.is_some() && (!finite(origin) || !finite(angles)) {
            panic!("model transform requires finite coordinates");
        }
        let mut prepared = shape.prepare();
        let axis = if !matches!(self, Self::Box { .. })
            && (angles.x != 0.0 || angles.y != 0.0 || angles.z != 0.0)
        {
            Some(quake_core::math::angles_to_axis(Vec3 {
                x: angles.x as f32,
                y: angles.y as f32,
                z: angles.z as f32,
            }))
        } else {
            None
        };
        if let Some(axis) = &axis {
            prepared.offset = FVec3 {
                x: axis.forward.z as f64 * prepared.offset.z,
                y: -(axis.left.z as f64) * prepared.offset.z,
                z: axis.up.z as f64 * prepared.offset.z,
            };
        }
        let rot = |point: FVec3| -> FVec3 {
            match &axis {
                None => point,
                Some(axis) => FVec3 {
                    x: d3(point, FVec3::from(axis.forward)),
                    y: d3(point, FVec3::from(axis.left)),
                    z: d3(point, FVec3::from(axis.up)),
                },
            }
        };
        let centered_start = add(qstart, prepared.center);
        let centered_end = add(qend, prepared.center);
        let (start, finish, stationary) = if transform.is_none() {
            let stationary = query_start.x == query_end.x
                && query_start.y == query_end.y
                && query_start.z == query_end.z;
            (centered_start, centered_end, stationary)
        } else {
            let start = rot(sub(centered_start, origin));
            let finish = rot(sub(centered_end, origin));
            let stationary = start.x == finish.x && start.y == finish.y && start.z == finish.z;
            // CM_Trace centers CM_TransformedBoxTrace's stored bounds a second time.
            let center = scale(add(prepared.mins, prepared.extents), 0.5);
            prepared.mins = sub(prepared.mins, center);
            prepared.extents = sub(prepared.extents, center);
            (add(start, center), add(finish, center), stationary)
        };
        // Capsule swap: the box-versus-capsule trace world entry gets the
        // capsule brush replaced by the swapped stored bounds.
        let Self::Capsule { target, .. } = self else {
            panic!("capsule replacement requires a capsule model");
        };
        let replacement = crate::q3_world::CapsuleReplacementTrace {
            start: fvec_to_vec3(sub(start, target.center)),
            end: fvec_to_vec3(sub(finish, target.center)),
            mins: fvec_to_vec3(prepared.mins),
            extents: fvec_to_vec3(prepared.extents),
            radius: target.radius,
            offset: fvec_to_vec3(target.offset),
            bounds: quake_contracts::math::Bounds {
                min: fvec_to_vec3(add(start, prepared.mins)),
                max: fvec_to_vec3(add(start, prepared.extents)),
            },
            stationary,
            point_trace: prepared.mins.x == 0.0 && prepared.mins.y == 0.0 && prepared.mins.z == 0.0,
        };
        let world_query = crate::q3_world::TraceQuery::new(
            query_start,
            query_end,
            crate::q3_world::TraceShape::Point,
            mask,
        );
        let result = world.trace_capsule_replacement_source(&world_query, &replacement);
        result.to_source_trace()
    }

    /// `transformedTraceSource` with zero angles (the actor-trace form):
    /// identity rotation, origin translation, second centering.
    pub fn trace_source(
        &self,
        query_start: Vec3,
        query_end: Vec3,
        shape: TempShape,
        mask: i32,
        origin: Vec3,
    ) -> SourceTrace {
        let qstart = FVec3::from(query_start);
        let qend = FVec3::from(query_end);
        let origin_f = FVec3::from(origin);
        let mut prepared = shape.prepare();
        let centered_start = add(qstart, prepared.center);
        let centered_end = add(qend, prepared.center);
        let mut start = sub(centered_start, origin_f);
        let mut finish = sub(centered_end, origin_f);
        let stationary = start.x == finish.x && start.y == finish.y && start.z == finish.z;
        // CM_Trace centers CM_TransformedBoxTrace's stored bounds a second time.
        let center = scale(add(prepared.mins, prepared.extents), 0.5);
        prepared.mins = sub(prepared.mins, center);
        prepared.extents = sub(prepared.extents, center);
        start = add(start, center);
        finish = add(finish, center);
        let mut result = self.trace(
            qstart, qend, &prepared, start, finish, stationary, mask, origin_f,
        );
        result.end = if result.fraction == 1.0 {
            qend
        } else {
            source_trace_end(qstart, qend, result.fraction)
        };
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn trace(
        &self,
        query_start: FVec3,
        query_end: FVec3,
        shape: &PreparedShape,
        start: FVec3,
        end: FVec3,
        stationary: bool,
        mask: i32,
        model_origin: FVec3,
    ) -> SourceTrace {
        self.counters()
            .c_traces
            .set(self.counters().c_traces.get().wrapping_add(1));
        let mut work = SourceTrace {
            fraction: 1.0,
            all_solid: false,
            start_solid: false,
            plane: zero_plane(),
            surface_flags: 0,
            contents: 0,
            end: FVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        };
        match self {
            Self::Box {
                bounds,
                counters,
                storage,
            } => {
                // With storage the brush bounds are read live
                // (`storage.brush.bounds`); owned models use `bounds`.
                let (brush_min, brush_max) = match storage {
                    Some(storage) => Self::storage_bounds_f64(storage),
                    None => (FVec3::from(bounds.min), FVec3::from(bounds.max)),
                };
                trace_box(
                    &mut work, brush_min, brush_max, start, end, shape, stationary, mask, counters,
                    None,
                );
            }
            Self::Capsule {
                target,
                counters,
                storage,
                ..
            } => {
                if !shape.capsule {
                    // CM_TraceBoundingBoxThroughCapsule swaps the stationary
                    // box and capsule.
                    if let Some(storage) = storage {
                        let (brush_min, brush_max) = Self::storage_bounds_f64(storage);
                        trace_box(
                            &mut work,
                            brush_min,
                            brush_max,
                            sub(start, target.center),
                            sub(end, target.center),
                            target,
                            stationary,
                            mask,
                            counters,
                            Some((add(start, shape.mins), add(start, shape.extents))),
                        );
                    } else if stationary {
                        let min = add(start, shape.mins);
                        let max = add(start, shape.extents);
                        if (mask & BODY) != 0
                            && min.x <= shape.extents.x
                            && min.y <= shape.extents.y
                            && min.z <= shape.extents.z
                            && max.x >= shape.mins.x
                            && max.y >= shape.mins.y
                            && max.z >= shape.mins.z
                        {
                            work.fraction = 0.0;
                            work.all_solid = true;
                            work.start_solid = true;
                            work.contents = BODY;
                        }
                    } else {
                        trace_box(
                            &mut work,
                            shape.mins,
                            shape.extents,
                            sub(start, target.center),
                            sub(end, target.center),
                            target,
                            stationary,
                            mask,
                            counters,
                            None,
                        );
                    }
                } else if stationary {
                    position_capsule(&mut work, target, start, shape);
                } else {
                    let sweep_min = FVec3 {
                        x: start.x.min(end.x) - shape.offset.x.abs() - shape.radius,
                        y: start.y.min(end.y) - shape.offset.y.abs() - shape.radius,
                        z: start.z.min(end.z) - shape.offset.z.abs() - shape.radius,
                    };
                    let sweep_max = FVec3 {
                        x: start.x.max(end.x) + shape.offset.x.abs() + shape.radius,
                        y: start.y.max(end.y) + shape.offset.y.abs() + shape.radius,
                        z: start.z.max(end.z) + shape.offset.z.abs() + shape.radius,
                    };
                    let (min, max) = (
                        FVec3::from(self.bounds().min),
                        FVec3::from(self.bounds().max),
                    );
                    if !(sweep_min.x > f32r(max.x + 1.0)
                        || sweep_min.y > f32r(max.y + 1.0)
                        || sweep_min.z > f32r(max.z + 1.0)
                        || sweep_max.x < f32r(min.x - 1.0)
                        || sweep_max.y < f32r(min.y - 1.0)
                        || sweep_max.z < f32r(min.z - 1.0))
                    {
                        let radius = f32r(target.radius + shape.radius);
                        let halfheight = f32r(f32r(target.halfheight + shape.halfheight) - radius);
                        if (start.x != end.x || start.y != end.y) && halfheight > 0.0 {
                            trace_rounded(
                                &mut work,
                                target.center,
                                radius,
                                Some(halfheight),
                                start,
                                end,
                                model_origin,
                            );
                        }
                        trace_rounded(
                            &mut work,
                            add(target.center, target.offset),
                            radius,
                            None,
                            sub(start, shape.offset),
                            sub(end, shape.offset),
                            model_origin,
                        );
                        trace_rounded(
                            &mut work,
                            sub(target.center, target.offset),
                            radius,
                            None,
                            add(start, shape.offset),
                            add(end, shape.offset),
                            model_origin,
                        );
                    }
                }
            }
        }
        work.end = if work.fraction == 1.0 {
            query_end
        } else {
            source_trace_end(query_start, query_end, work.fraction)
        };
        work
    }
}

/// `sourceTraceView` in `q3/world.ts`: the gameplay-facing view of a source
/// trace. Contact is None unless the source plane is valid.
pub struct SourceView {
    pub fraction: f32,
    pub end: Vec3,
    pub start_solid: bool,
    pub all_solid: bool,
    pub contact: Option<(Vec3, f32)>,
    pub contents: i32,
    pub surface_flags: i32,
}

pub fn source_trace_view(source: &SourceTrace) -> SourceView {
    let normal = source.plane.normal;
    let contact = if source.all_solid
        || source.fraction == 1.0
        || (normal.x == 0.0 && normal.y == 0.0 && normal.z == 0.0)
    {
        None
    } else {
        Some((
            vec3(normal.x as f32, normal.y as f32, normal.z as f32),
            source.plane.distance as f32,
        ))
    };
    SourceView {
        fraction: source.fraction as f32,
        end: vec3(
            source.end.x as f32,
            source.end.y as f32,
            source.end.z as f32,
        ),
        start_solid: source.start_solid,
        all_solid: source.all_solid,
        contact,
        contents: source.contents,
        surface_flags: source.surface_flags,
    }
}
