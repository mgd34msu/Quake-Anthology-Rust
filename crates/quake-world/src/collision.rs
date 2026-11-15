// SPDX-License-Identifier: GPL-2.0-or-later
//! Trace shapes and hull lookup.
//! Port of `src/contracts/scene.ts` trace subset +
//! `src/world/collision/q1/hull.ts` (point/hull entry).

use quake_contracts::math::{Bounds, Plane, Vec3};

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
pub fn trace_point(hull: &Q1Hull, start: Vec3, end: Vec3) -> TraceResult {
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
            if blocks_q1(node) {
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
        if !blocks_q1(far_contents) {
            return walk_node(
                hull,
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
        while blocks_q1(contents_at(hull, hull.first_clipnode, mid)) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::{bounds, plane, vec3};

    fn test_hull() -> Q1Hull {
        // Single plane x=0 (normal +x, distance 0): solid when x<0.
        Q1Hull {
            planes: vec![plane(vec3(1.0, 0.0, 0.0), 0.0)],
            clipnodes: vec![Q1ClipNode {
                plane: 0,
                children: [
                    Q1ClipChild::Contents { value: -1 },
                    Q1ClipChild::Contents { value: -2 },
                ],
            }],
            first_clipnode: 0,
            last_clipnode: 0,
            clip_bounds: bounds(vec3(-100.0, -100.0, -100.0), vec3(100.0, 100.0, 100.0)),
        }
    }

    #[test]
    fn point_contents() {
        let hull = test_hull();
        assert_eq!(hull_point_contents(&hull, vec3(10.0, 0.0, 0.0)), -1);
        assert_eq!(hull_point_contents(&hull, vec3(-10.0, 0.0, 0.0)), -2);
    }

    #[test]
    fn trace_crosses_plane() {
        let hull = test_hull();
        let result = trace_point(&hull, vec3(10.0, 0.0, 0.0), vec3(-10.0, 0.0, 0.0));
        assert!((result.fraction - 0.5).abs() < 0.01);
        assert!(result.fraction < 1.0);
    }
}
