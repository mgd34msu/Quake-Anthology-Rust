// SPDX-License-Identifier: GPL-2.0-or-later
//! Trace shapes and hull lookup.
//! Port of `src/contracts/scene.ts` trace subset +
//! `src/world/collision/q1/hull.ts` (point/hull entry) +
//! `src/world/collision/q1/index.ts` (`Q1Collision`).

use quake_contracts::math::{vec3, Bounds, Plane, Vec3};
use quake_contracts::scene::Q1WorldGeometry;
use quake_contracts::scene_trace::{
    PointContentsQuery, PointContentsResult, QueryTarget, TraceContact, TraceFields,
    TraceHit as ContractTraceHit, TracePolicy, TraceQuery,
};

#[derive(Clone, Debug, PartialEq)]
pub enum TraceShape {
    Point(Vec3),
    Hull(Bounds),
}

#[derive(Clone, Debug, PartialEq)]
pub enum TraceHit {
    None,
    World { model: u32 },
    Actor { slot: u32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct TraceResult {
    pub fraction: f32,
    pub hit: TraceHit,
    pub plane: Option<Plane>,
    pub endpos: Vec3,
    pub allsolid: bool,
    pub startsolid: bool,
    pub in_open: bool,
    pub in_water: bool,
    pub contents: i32,
    /// Q1 `surfaceFlags` from the provider trace (None when not computed).
    pub surface_flags: Option<i32>,
}

impl TraceResult {
    pub fn none(start: Vec3) -> Self {
        Self {
            fraction: 1.0,
            hit: TraceHit::None,
            plane: None,
            endpos: start,
            allsolid: false,
            startsolid: false,
            in_open: false,
            in_water: false,
            contents: Q1_CONTENTS_EMPTY,
            surface_flags: None,
        }
    }
}

/// Q1 clipnode hull: planes + clip children.
/// `clipnode` indices with the high bit set are leaf contents.
#[derive(Clone, Debug)]
pub struct Q1Hull {
    pub planes: Vec<Plane>,
    pub clipnodes: Vec<Q1ClipNode>,
    pub first_clipnode: i32,
    pub last_clipnode: i32,
    pub clip_bounds: Bounds,
}

#[derive(Clone, Debug)]
pub struct Q1ClipNode {
    pub plane: i32,
    pub children: [Q1ClipChild; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q1ClipChild {
    ClipNode { index: u32 },
    Contents { value: i32 },
}

/// Q1 contents: EMPTY is open air, SOLID is the only blocking leaf.
/// (See `src/world/collision/q1/hull.ts`.)
pub const Q1_CONTENTS_EMPTY: i32 = -1;
pub const Q1_CONTENTS_SOLID: i32 = -2;

fn blocks_q1(contents: i32) -> bool {
    contents == Q1_CONTENTS_SOLID
}

/// Point-vs-hull contents: descend the clipnode tree.
pub fn hull_point_contents(hull: &Q1Hull, point: Vec3) -> i32 {
    let mut index = hull.first_clipnode;
    let mut visits = 0usize;
    while index >= 0 {
        visits += 1;
        assert!(visits <= hull.clipnodes.len(), "Cycle in Quake hull");
        assert!(index <= hull.last_clipnode, "Invalid Quake hull node");
        let node = &hull.clipnodes[index as usize];
        let plane = &hull.planes[node.plane as usize];
        let dist = plane.normal.x * point.x + plane.normal.y * point.y + plane.normal.z * point.z
            - plane.distance;
        let child = if dist < 0.0 {
            node.children[1]
        } else {
            node.children[0]
        };
        match child {
            Q1ClipChild::ClipNode { index: next } => index = next as i32,
            Q1ClipChild::Contents { value } => return value,
        }
    }
    index
}

/// Swept-hull trace (Q1 hull + actor hull bounds).
/// Implemented as 8 offset point traces (hull corners) taking the
/// minimum fraction; exact plane-clipping with epsilon/backoff is
/// not yet ported.
pub fn trace_hull(hull: &Q1Hull, start: Vec3, end: Vec3, hull_bounds: &Bounds) -> TraceResult {
    let mut best = trace_point(hull, start, end);
    let offsets = [
        (hull_bounds.min.x, hull_bounds.min.y, hull_bounds.min.z),
        (hull_bounds.min.x, hull_bounds.min.y, hull_bounds.max.z),
        (hull_bounds.min.x, hull_bounds.max.y, hull_bounds.min.z),
        (hull_bounds.min.x, hull_bounds.max.y, hull_bounds.max.z),
        (hull_bounds.max.x, hull_bounds.min.y, hull_bounds.min.z),
        (hull_bounds.max.x, hull_bounds.min.y, hull_bounds.max.z),
        (hull_bounds.max.x, hull_bounds.max.y, hull_bounds.min.z),
        (hull_bounds.max.x, hull_bounds.max.y, hull_bounds.max.z),
    ];
    for (ox, oy, oz) in offsets {
        let s = Vec3 {
            x: start.x + ox,
            y: start.y + oy,
            z: start.z + oz,
        };
        let e = Vec3 {
            x: end.x + ox,
            y: end.y + oy,
            z: end.z + oz,
        };
        let result = trace_point(hull, s, e);
        if result.fraction < best.fraction {
            best = TraceResult {
                fraction: result.fraction,
                hit: result.hit,
                plane: result.plane,
                endpos: Vec3 {
                    x: result.endpos.x - ox,
                    y: result.endpos.y - oy,
                    z: result.endpos.z - oz,
                },
                allsolid: result.allsolid,
                startsolid: result.startsolid,
                in_open: result.in_open,
                in_water: result.in_water,
                contents: result.contents,
                surface_flags: None,
            };
        }
        if best.fraction == 0.0 {
            break;
        }
    }
    best
}

const Q1_DISTANCE_EPSILON: f32 = 0.03125;

fn interpolate(a: Vec3, b: Vec3, fraction: f32) -> Vec3 {
    Vec3 {
        x: a.x + fraction * (b.x - a.x),
        y: a.y + fraction * (b.y - a.y),
        z: a.z + fraction * (b.z - a.z),
    }
}

fn child_number(child: &Q1ClipChild) -> i32 {
    match child {
        Q1ClipChild::ClipNode { index } => *index as i32,
        Q1ClipChild::Contents { value } => *value,
    }
}

/// Full `traceQ1Hull` recursion from `src/world/collision/q1/hull.ts`.
/// Uses the default contents-blocking predicate (solid only).
pub fn trace_point(hull: &Q1Hull, start: Vec3, end: Vec3) -> TraceResult {
    trace_point_with_blocks(hull, start, end, blocks_q1)
}

/// `traceQ1Hull` in `src/world/collision/q1/hull.ts` with a caller-supplied
/// contents-blocking predicate (`blocksContents` in `Q1Collision.trace`).
pub fn trace_point_with_blocks(
    hull: &Q1Hull,
    start: Vec3,
    end: Vec3,
    blocks: impl Fn(i32) -> bool,
) -> TraceResult {
    struct Walk {
        fraction: f32,
        endpos: Vec3,
        start_solid: bool,
        all_solid: bool,
        contents: i32,
        plane: Option<Plane>,
        in_open: bool,
        in_water: bool,
    }
    fn contents_at(hull: &Q1Hull, mut node: i32, point: Vec3) -> i32 {
        let mut visits = 0usize;
        while node >= 0 {
            visits += 1;
            assert!(visits <= hull.clipnodes.len(), "Cycle in Quake hull");
            let clip = &hull.clipnodes[node as usize];
            let plane = &hull.planes[clip.plane as usize];
            let dist =
                plane.normal.x * point.x + plane.normal.y * point.y + plane.normal.z * point.z
                    - plane.distance;
            node = child_number(if dist < 0.0 {
                &clip.children[1]
            } else {
                &clip.children[0]
            });
        }
        node
    }
    fn walk_node(
        hull: &Q1Hull,
        blocks: &dyn Fn(i32) -> bool,
        state: &mut Walk,
        node: i32,
        p1f: f32,
        p2f: f32,
        p1: Vec3,
        p2: Vec3,
        depth: usize,
    ) -> bool {
        assert!(depth <= hull.clipnodes.len(), "Cycle in Quake trace hull");
        if node < 0 {
            if blocks(node) {
                state.start_solid = true;
                state.contents = node;
            } else {
                state.all_solid = false;
                if node == Q1_CONTENTS_EMPTY {
                    state.in_open = true;
                } else {
                    state.in_water = true;
                }
                state.contents = node;
            }
            return true;
        }
        let clip = &hull.clipnodes[node as usize];
        let plane = &hull.planes[clip.plane as usize];
        let t1 =
            plane.normal.x * p1.x + plane.normal.y * p1.y + plane.normal.z * p1.z - plane.distance;
        let t2 =
            plane.normal.x * p2.x + plane.normal.y * p2.y + plane.normal.z * p2.z - plane.distance;
        if t1 >= 0.0 && t2 >= 0.0 {
            return walk_node(
                hull,
                blocks,
                state,
                child_number(&clip.children[0]),
                p1f,
                p2f,
                p1,
                p2,
                depth + 1,
            );
        }
        if t1 < 0.0 && t2 < 0.0 {
            return walk_node(
                hull,
                blocks,
                state,
                child_number(&clip.children[1]),
                p1f,
                p2f,
                p1,
                p2,
                depth + 1,
            );
        }
        let adjusted = t1
            + if t1 < 0.0 {
                Q1_DISTANCE_EPSILON
            } else {
                -Q1_DISTANCE_EPSILON
            };
        let mut fraction = (adjusted / (t1 - t2)).clamp(0.0, 1.0);
        let mut midf = p1f + (p2f - p1f) * fraction;
        let mut mid = interpolate(p1, p2, fraction);
        let near = if t1 < 0.0 {
            &clip.children[1]
        } else {
            &clip.children[0]
        };
        let far = if t1 < 0.0 {
            &clip.children[0]
        } else {
            &clip.children[1]
        };
        if !walk_node(
            hull,
            blocks,
            state,
            child_number(near),
            p1f,
            midf,
            p1,
            mid,
            depth + 1,
        ) {
            return false;
        }
        let far_contents = contents_at(hull, child_number(far), mid);
        if !blocks(far_contents) {
            return walk_node(
                hull,
                blocks,
                state,
                child_number(far),
                midf,
                p2f,
                mid,
                p2,
                depth + 1,
            );
        }
        if state.all_solid {
            return false;
        }
        state.plane = Some(if t1 < 0.0 {
            Plane {
                normal: Vec3 {
                    x: -plane.normal.x,
                    y: -plane.normal.y,
                    z: -plane.normal.z,
                },
                distance: -plane.distance,
            }
        } else {
            *plane
        });
        state.contents = far_contents;
        while blocks(contents_at(hull, hull.first_clipnode, mid)) {
            fraction -= 0.1;
            if fraction < 0.0 {
                state.fraction = midf;
                state.endpos = mid;
                return false;
            }
            midf = p1f + (p2f - p1f) * fraction;
            mid = interpolate(p1, p2, fraction);
        }
        state.fraction = midf;
        state.endpos = mid;
        state.contents = far_contents;
        false
    }
    let mut walk = Walk {
        fraction: 1.0,
        endpos: end,
        start_solid: false,
        all_solid: true,
        contents: Q1_CONTENTS_EMPTY,
        plane: None,
        in_open: false,
        in_water: false,
    };
    walk_node(
        hull,
        &blocks,
        &mut walk,
        hull.first_clipnode,
        0.0,
        1.0,
        start,
        end,
        0,
    );
    let hit = if walk.start_solid || walk.fraction < 1.0 {
        TraceHit::World { model: 0 }
    } else {
        TraceHit::None
    };
    // allSolid is true when the trace never left solid space.
    let all_solid = walk.all_solid;
    TraceResult {
        fraction: walk.fraction,
        hit,
        plane: walk.plane,
        endpos: walk.endpos,
        allsolid: all_solid,
        startsolid: walk.start_solid,
        in_open: walk.in_open,
        in_water: walk.in_water,
        contents: walk.contents,
        surface_flags: None,
    }
}

/// `Q1CollisionOptions` in `src/world/collision/q1/index.ts`: optional
/// contents-blocking predicate. The default (`blocks_contents: None`)
/// blocks only `Q1_CONTENTS_SOLID`, matching the TS default
/// `contents === -2`.
#[derive(Default)]
pub struct Q1CollisionOptions {
    pub blocks_contents: Option<Box<dyn Fn(i32, &TracePolicy) -> bool>>,
}

/// `Q1CollisionTrace` in `src/world/collision/q1/index.ts`: the Q1 variant
/// of `TraceResult` (`src/contracts/scene-trace.ts`) with `contents` always
/// present. Instances are always the `Q1` variant with `contents: Some(..)`.
pub type Q1CollisionTrace = quake_contracts::scene_trace::TraceResult;

/// `q1HullPointContents` in `src/world/collision/q1/hull.ts`: native-hull
/// point contents. Delegates to `hull_point_contents`; numeric profiles and
/// start nodes are not modeled (hull walks run on f32 directly).
pub fn q1_hull_point_contents(hull: &Q1Hull, point: Vec3) -> i32 {
    hull_point_contents(hull, point)
}

fn q1_basis(angles: Vec3) -> [Vec3; 3] {
    if angles == vec3(0.0, 0.0, 0.0) {
        return [
            vec3(1.0, 0.0, 0.0),
            vec3(0.0, 1.0, 0.0),
            vec3(0.0, 0.0, 1.0),
        ];
    }
    let vectors = quake_core::math::angle_vectors(angles);
    [
        vectors.forward,
        vec3(-vectors.right.x, -vectors.right.y, -vectors.right.z),
        vectors.up,
    ]
}

fn q1_to_local(v: Vec3, axis: &[Vec3; 3]) -> Vec3 {
    vec3(
        v.x * axis[0].x + v.y * axis[0].y + v.z * axis[0].z,
        v.x * axis[1].x + v.y * axis[1].y + v.z * axis[1].z,
        v.x * axis[2].x + v.y * axis[2].y + v.z * axis[2].z,
    )
}

fn q1_from_local(v: Vec3, axis: &[Vec3; 3]) -> Vec3 {
    vec3(
        axis[0].x * v.x + axis[1].x * v.y + axis[2].x * v.z,
        axis[0].y * v.x + axis[1].y * v.y + axis[2].y * v.z,
        axis[0].z * v.x + axis[1].z * v.y + axis[2].z * v.z,
    )
}

fn q1_world_plane(plane: Plane, axis: &[Vec3; 3], origin: Vec3) -> Plane {
    let normal = q1_from_local(plane.normal, axis);
    Plane {
        normal,
        distance: plane.distance + normal.x * origin.x + normal.y * origin.y + normal.z * origin.z,
    }
}

fn q1_trace_to_contract(trace: TraceResult, model: u32) -> Q1CollisionTrace {
    let plane = trace.plane.unwrap_or_default();
    Q1CollisionTrace::Q1 {
        fields: TraceFields {
            fraction: trace.fraction,
            end: trace.endpos,
            start_solid: trace.startsolid,
            all_solid: trace.allsolid,
            contact: if trace.fraction < 1.0 {
                TraceContact::Plane { plane }
            } else {
                TraceContact::None
            },
            hit: if trace.fraction < 1.0 || trace.startsolid {
                ContractTraceHit::World { model }
            } else {
                ContractTraceHit::None
            },
        },
        in_open: trace.in_open,
        in_water: trace.in_water,
        source_plane: plane,
        surface_flags: trace.surface_flags,
        contents: Some(trace.contents),
    }
}

/// `Q1Collision` in `src/world/collision/q1/index.ts`: geometry-only Q1
/// scene queries over native hulls and derived cell sweeps. Actor handling
/// lives in the dispatcher (`crate::scene_queries::Q1SceneQueries`).
pub struct Q1Collision<'a> {
    pub geometry: &'a Q1WorldGeometry,
    blocks_contents: Option<Box<dyn Fn(i32, &TracePolicy) -> bool>>,
}

impl<'a> Q1Collision<'a> {
    pub fn new(geometry: &'a Q1WorldGeometry, options: Q1CollisionOptions) -> Self {
        Self {
            geometry,
            blocks_contents: options.blocks_contents,
        }
    }

    fn blocks(&self, contents: i32, policy: &TracePolicy) -> bool {
        match &self.blocks_contents {
            Some(blocks) => blocks(contents, policy),
            None => blocks_q1(contents),
        }
    }

    /// Native-hull branch of `Q1Collision.trace` in
    /// `src/world/collision/q1/index.ts`: the hull trace runs with the
    /// custom `blocksContents` predicate (`traceQ1Hull`'s `blocks`).
    fn native_hull_trace(
        &self,
        query: &TraceQuery,
        model_index: usize,
        origin: Vec3,
        angles: Vec3,
    ) -> TraceResult {
        let hulls = crate::q1_provider::create_q1_hulls(self.geometry, model_index);
        let axis = q1_basis(angles);
        let bounds = match &query.shape {
            quake_contracts::scene_trace::TraceShape::Point => {
                crate::q1_provider::q1_hull_bounds(0)
            }
            quake_contracts::scene_trace::TraceShape::Box { bounds } => *bounds,
            quake_contracts::scene_trace::TraceShape::Capsule { bounds } => *bounds,
        };
        let hull_index =
            crate::q1_provider::select_hull_index(query).expect("native hull required");
        let hull = hulls
            .get(hull_index)
            .unwrap_or_else(|| panic!("Unsupported Quake native hull {hull_index}"));
        let offset = vec3(
            origin.x + (hull.clip_bounds.min.x - bounds.min.x),
            origin.y + (hull.clip_bounds.min.y - bounds.min.y),
            origin.z + (hull.clip_bounds.min.z - bounds.min.z),
        );
        let start = q1_to_local(
            vec3(
                query.start.x - offset.x,
                query.start.y - offset.y,
                query.start.z - offset.z,
            ),
            &axis,
        );
        let end = q1_to_local(
            vec3(
                query.end.x - offset.x,
                query.end.y - offset.y,
                query.end.z - offset.z,
            ),
            &axis,
        );
        let mut trace = trace_point_with_blocks(hull, start, end, |contents| {
            self.blocks(contents, &query.policy)
        });
        if hull_index == 0 && trace.fraction < 1.0 && !trace.allsolid {
            if let Some(plane) = trace.plane {
                trace.surface_flags = crate::q1_provider::q1_surface_flags(
                    self.geometry,
                    model_index,
                    trace.endpos,
                    plane,
                );
            }
        }
        if trace.fraction != 1.0 {
            let local_end = trace.endpos;
            trace.endpos = q1_from_local(local_end, &axis);
            trace.endpos = vec3(
                trace.endpos.x + offset.x,
                trace.endpos.y + offset.y,
                trace.endpos.z + offset.z,
            );
        }
        if let Some(plane) = trace.plane {
            trace.plane = Some(q1_world_plane(plane, &axis, offset));
        }
        trace
    }

    /// `nativeHulls` in `src/world/collision/q1/index.ts`.
    pub fn native_hulls(&self, model: usize) -> Vec<Q1Hull> {
        crate::q1_provider::create_q1_hulls(self.geometry, model)
    }

    /// `Q1Collision.trace` in `src/world/collision/q1/index.ts`.
    pub fn trace(&self, query: &TraceQuery) -> Q1CollisionTrace {
        let (model_index, origin, angles) = match &query.target {
            QueryTarget::World => (0usize, vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, 0.0)),
            QueryTarget::Model {
                model,
                origin,
                angles,
            } => (*model as usize, *origin, *angles),
        };
        let local = if crate::q1_provider::select_hull_index(query).is_some() {
            self.native_hull_trace(query, model_index, origin, angles)
        } else {
            crate::q1_provider::derived_sweep_trace(
                self.geometry,
                query,
                model_index,
                origin,
                angles,
                |contents| self.blocks(contents, &query.policy),
            )
        };
        q1_trace_to_contract(local, model_index as u32)
    }

    /// `Q1Collision.pointContents` in `src/world/collision/q1/index.ts`.
    pub fn point_contents(&self, query: &PointContentsQuery) -> PointContentsResult {
        let (model_index, point) = match &query.target {
            QueryTarget::World => (0usize, query.point),
            QueryTarget::Model {
                model,
                origin,
                angles,
            } => {
                let local = q1_to_local(
                    vec3(
                        query.point.x - origin.x,
                        query.point.y - origin.y,
                        query.point.z - origin.z,
                    ),
                    &q1_basis(*angles),
                );
                (*model as usize, local)
            }
        };
        let hulls = crate::q1_provider::create_q1_hulls(self.geometry, model_index);
        let hull = hulls.first().expect("Missing Quake point hull");
        PointContentsResult::Q1 {
            contents: q1_hull_point_contents(hull, point),
        }
    }
}

/// `createQ1Collision` in `src/world/collision/q1/index.ts`.
pub fn create_q1_collision<'a>(
    geometry: &'a Q1WorldGeometry,
    options: Q1CollisionOptions,
) -> Q1Collision<'a> {
    Q1Collision::new(geometry, options)
}
