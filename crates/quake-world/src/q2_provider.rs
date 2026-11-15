// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 brush collision (`world/collision/q2.ts`).
//! All arithmetic goes through `NumericOperations` (store = f32 round).

use crate::adapt::q2_null_surface;
use crate::collision2::{convert_contents, CollisionFamily};
use crate::media::{trace_brush_media, MediumBrush, TraceMedia};
use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_contracts::scene::{BspChild, BspPlane, Q2WorldGeometry, Q2WorldModel};
use quake_contracts::scene_trace::{
    PointContentsQuery, PointContentsResult, Q2SurfaceInfo, TraceContact, TraceFields, TraceHit,
    TracePolicy, TraceQuery, TraceResult,
};
use quake_core::numeric::NumericOperations;
use std::collections::HashSet;

#[path = "q2_goldens.rs"]
#[allow(dead_code)]
mod q2_goldens;

const EPSILON: f32 = 0.03125;

fn at<T>(values: &[T], index: usize) -> &T {
    values
        .get(index)
        .unwrap_or_else(|| panic!("Q2 collision index {index}"))
}

fn dot(a: Vec3, b: Vec3, n: &NumericOperations) -> f32 {
    n.add(
        n.add(n.multiply(a.x, b.x), n.multiply(a.y, b.y)),
        n.multiply(a.z, b.z),
    )
}

fn subtract(a: Vec3, b: Vec3, n: &NumericOperations) -> Vec3 {
    vec3(
        n.subtract(a.x, b.x),
        n.subtract(a.y, b.y),
        n.subtract(a.z, b.z),
    )
}

fn lerp(a: Vec3, b: Vec3, f: f32, n: &NumericOperations) -> Vec3 {
    vec3(
        n.add(a.x, n.multiply(f, n.subtract(b.x, a.x))),
        n.add(a.y, n.multiply(f, n.subtract(b.y, a.y))),
        n.add(a.z, n.multiply(f, n.subtract(b.z, a.z))),
    )
}

/// `axis` in `q2.ts` (Q2 yaw/pitch/roll order, stored trig).
fn axis(angles: Vec3, n: &NumericOperations) -> [Vec3; 3] {
    let yaw = angles.y as f64 * std::f64::consts::PI / 180.0;
    let pitch = angles.x as f64 * std::f64::consts::PI / 180.0;
    let roll = angles.z as f64 * std::f64::consts::PI / 180.0;
    let sy = n.store(yaw.sin());
    let cy = n.store(yaw.cos());
    let sp = n.store(pitch.sin());
    let cp = n.store(pitch.cos());
    let sr = n.store(roll.sin());
    let cr = n.store(roll.cos());
    [
        vec3(n.multiply(cp, cy), n.multiply(cp, sy), -sp),
        vec3(
            n.subtract(n.multiply(n.multiply(sr, sp), cy), n.multiply(cr, sy)),
            n.add(n.multiply(n.multiply(sr, sp), sy), n.multiply(cr, cy)),
            n.multiply(sr, cp),
        ),
        vec3(
            n.add(n.multiply(n.multiply(cr, sp), cy), n.multiply(sr, sy)),
            n.subtract(n.multiply(n.multiply(cr, sp), sy), n.multiply(sr, cy)),
            n.multiply(cr, cp),
        ),
    ]
}

fn rotate(p: Vec3, a: &[Vec3; 3], n: &NumericOperations) -> Vec3 {
    vec3(dot(p, a[0], n), dot(p, a[1], n), dot(p, a[2], n))
}

fn plane_distance(p: Vec3, plane: &BspPlane, n: &NumericOperations) -> f32 {
    n.subtract(
        if plane.plane_type == 0 {
            p.x
        } else if plane.plane_type == 1 {
            p.y
        } else if plane.plane_type == 2 {
            p.z
        } else {
            dot(p, plane.plane.normal, n)
        },
        plane.plane.distance,
    )
}

fn shape_bounds(shape: &quake_contracts::scene_trace::TraceShape) -> Bounds {
    match shape {
        quake_contracts::scene_trace::TraceShape::Point => Bounds {
            min: vec3(0.0, 0.0, 0.0),
            max: vec3(0.0, 0.0, 0.0),
        },
        quake_contracts::scene_trace::TraceShape::Box { bounds } => *bounds,
        quake_contracts::scene_trace::TraceShape::Capsule { bounds } => *bounds,
    }
}

fn expand(
    plane: &BspPlane,
    shape: &quake_contracts::scene_trace::TraceShape,
    n: &NumericOperations,
) -> f32 {
    let bounds = shape_bounds(shape);
    let normal = plane.plane.normal;
    if matches!(
        shape,
        quake_contracts::scene_trace::TraceShape::Capsule { .. }
    ) {
        let center = vec3(
            n.multiply(n.add(bounds.min.x, bounds.max.x), 0.5),
            n.multiply(n.add(bounds.min.y, bounds.max.y), 0.5),
            n.multiply(n.add(bounds.min.z, bounds.max.z), 0.5),
        );
        let halfheight = n.multiply(n.subtract(bounds.max.z, bounds.min.z), 0.5);
        let radius = n
            .multiply(n.subtract(bounds.max.x, bounds.min.x), 0.5)
            .min(halfheight);
        return n.subtract(
            n.add(
                radius,
                n.multiply(normal.z.abs(), n.subtract(halfheight, radius)),
            ),
            dot(center, normal, n),
        );
    }
    -dot(
        vec3(
            if normal.x < 0.0 {
                bounds.max.x
            } else {
                bounds.min.x
            },
            if normal.y < 0.0 {
                bounds.max.y
            } else {
                bounds.min.y
            },
            if normal.z < 0.0 {
                bounds.max.z
            } else {
                bounds.min.z
            },
        ),
        normal,
        n,
    )
}

fn geometry_mask(policy: &TracePolicy) -> i32 {
    crate::collision2::geometry_mask(
        match policy {
            TracePolicy::Q1 { .. } => crate::collision2::TracePolicy::Q1,
            TracePolicy::Q2 { contents_mask, .. } => crate::collision2::TracePolicy::Q2 {
                contents_mask: *contents_mask,
            },
            TracePolicy::Q3 { contents_mask, .. } => crate::collision2::TracePolicy::Q3 {
                contents_mask: *contents_mask,
            },
        },
        CollisionFamily::Q2,
    )
}

pub struct Q2Collision<'a> {
    pub geometry: &'a Q2WorldGeometry,
    open_portals: HashSet<i32>,
    flood: Vec<i32>,
    media_brush_stamps: HashSet<usize>,
    trace_brush_stamps: HashSet<usize>,
}

impl<'a> Q2Collision<'a> {
    pub fn new(geometry: &'a Q2WorldGeometry) -> Self {
        let mut collision = Self {
            geometry,
            open_portals: HashSet::new(),
            flood: vec![0; geometry.areas.len()],
            media_brush_stamps: HashSet::new(),
            trace_brush_stamps: HashSet::new(),
        };
        collision.flood_areas();
        collision
    }

    pub fn model_bounds(&self, index: usize) -> Bounds {
        at(&self.geometry.models, index).bounds
    }

    fn model(&self, index: usize) -> &'a Q2WorldModel {
        at(&self.geometry.models, index)
    }

    pub fn point_leaf(&self, point: Vec3, model: usize) -> usize {
        self.point_leaf_inner(point, self.model(model).headnode, None)
    }

    fn point_leaf_inner(
        &self,
        point: Vec3,
        headnode: i32,
        numeric: Option<&NumericOperations>,
    ) -> usize {
        let mut child: BspChild = if headnode < 0 {
            BspChild::Leaf {
                index: (-1 - headnode) as u32,
            }
        } else {
            BspChild::Node {
                index: headnode as u32,
            }
        };
        while let BspChild::Node { index } = child {
            let node = at(&self.geometry.nodes, index as usize);
            let plane = at(&self.geometry.planes, node.plane as usize);
            let d = match numeric {
                None => {
                    point.x as f64 * plane.plane.normal.x as f64
                        + point.y as f64 * plane.plane.normal.y as f64
                        + point.z as f64 * plane.plane.normal.z as f64
                        - plane.plane.distance as f64
                }
                Some(n) => plane_distance(point, plane, n) as f64,
            };
            child = node.children[if d < 0.0 { 1 } else { 0 }];
        }
        let BspChild::Leaf { index } = child else {
            panic!("cycle in Q2 BSP nodes");
        };
        index as usize
    }

    pub fn leaf_cluster(&self, index: usize) -> i32 {
        at(&self.geometry.leaves, index).cluster
    }

    pub fn leaf_area(&self, index: usize) -> i32 {
        at(&self.geometry.leaves, index).area
    }

    pub fn point_contents(
        &self,
        query: &PointContentsQuery,
        numeric: &NumericOperations,
    ) -> PointContentsResult {
        let n = numeric;
        let mut point = query.point;
        let mut model = 0usize;
        if let quake_contracts::scene_trace::QueryTarget::Model {
            model: target_model,
            origin,
            angles,
        } = &query.target
        {
            model = *target_model as usize;
            point = rotate(subtract(point, *origin, n), &axis(*angles, n), n);
        }
        let leaf = at(
            &self.geometry.leaves,
            self.point_leaf_inner(point, self.model(model).headnode, Some(n)),
        );
        PointContentsResult::Q2 {
            stored: leaf.contents,
            merged: leaf.merged_contents,
        }
    }

    fn trace_media_inner(
        &mut self,
        query: &TraceQuery,
        fraction: f32,
        transform: Option<[Vec3; 3]>,
        model: usize,
        headnode: i32,
        n: &NumericOperations,
    ) -> TraceMedia {
        let local = |point: Vec3| match &transform {
            None => point,
            Some(rotation) => rotate(subtract(point, query_origin(query), n), rotation, n),
        };
        let start = local(query.start);
        let end = local(query.end);
        let bounds = shape_bounds(&query.shape);
        let reached = lerp(start, end, fraction, n);
        let envelope = Bounds {
            min: vec3(
                start.x.min(reached.x) + bounds.min.x - 1.0,
                start.y.min(reached.y) + bounds.min.y - 1.0,
                start.z.min(reached.z) + bounds.min.z - 1.0,
            ),
            max: vec3(
                start.x.max(reached.x) + bounds.max.x + 1.0,
                start.y.max(reached.y) + bounds.max.y + 1.0,
                start.z.max(reached.z) + bounds.max.z + 1.0,
            ),
        };
        let leaves = self.box_leaves(&envelope, self.geometry.leaves.len(), headnode);
        let mut seen = self.media_brush_stamps.clone();
        seen.clear();
        let mut brushes: Vec<MediumBrush> = Vec::new();
        for leaf_index in leaves.0 {
            let leaf = at(&self.geometry.leaves, leaf_index);
            for i in 0..leaf.brushes.1 {
                let brush_index = at(&self.geometry.leaf_brushes, (leaf.brushes.0 + i) as usize);
                if !seen.insert(*brush_index as usize) {
                    continue;
                }
                let brush = at(&self.geometry.brushes, *brush_index as usize);
                if convert_contents(brush.contents, CollisionFamily::Q2, CollisionFamily::Q1) == -1
                {
                    continue;
                }
                let planes = (0..brush.sides.1)
                    .map(|side| {
                        let side = at(&self.geometry.brush_sides, (brush.sides.0 + side) as usize);
                        *at(&self.geometry.planes, side.plane as usize)
                    })
                    .collect();
                brushes.push(MediumBrush {
                    contents: brush.contents,
                    planes,
                });
            }
        }
        self.media_brush_stamps = seen;
        let distance = |plane: &BspPlane, endpoint: crate::media::MediaEndpoint| {
            let point = match endpoint {
                crate::media::MediaEndpoint::Start => start,
                crate::media::MediaEndpoint::End => end,
            };
            n.subtract(
                dot(point, plane.plane.normal, n),
                n.add(plane.plane.distance, expand(plane, &query.shape, n)),
            )
        };
        let _ = model;
        trace_brush_media(&brushes, CollisionFamily::Q2, &distance, n, fraction)
    }

    pub fn trace_media(
        &mut self,
        query: &TraceQuery,
        fraction: f32,
        numeric: &NumericOperations,
    ) -> TraceMedia {
        let n = numeric;
        let model = match &query.target {
            quake_contracts::scene_trace::QueryTarget::World => 0usize,
            quake_contracts::scene_trace::QueryTarget::Model { model, .. } => *model as usize,
        };
        let headnode = self.model(model).headnode;
        let transform = match &query.target {
            quake_contracts::scene_trace::QueryTarget::World => None,
            quake_contracts::scene_trace::QueryTarget::Model { angles, .. } => {
                Some(axis(*angles, n))
            }
        };
        self.trace_media_inner(query, fraction, transform, model, headnode, numeric)
    }

    /// `boxLeaves` in `q2.ts`. Returns (leaves, topnode, overflow).
    pub fn box_leaves(
        &self,
        bounds: &Bounds,
        limit: usize,
        headnode: i32,
    ) -> (Vec<usize>, Option<u32>, bool) {
        let mut leaves = Vec::new();
        let mut topnode: Option<u32> = None;
        let mut overflow = false;
        let mut stack: Vec<BspChild> = vec![if headnode < 0 {
            BspChild::Leaf {
                index: (-1 - headnode) as u32,
            }
        } else {
            BspChild::Node {
                index: headnode as u32,
            }
        }];
        while let Some(child) = stack.pop() {
            match child {
                BspChild::Leaf { index } => {
                    if leaves.len() >= limit {
                        overflow = true;
                    } else {
                        leaves.push(index as usize);
                    }
                }
                BspChild::Node { index } => {
                    let node = at(&self.geometry.nodes, index as usize);
                    let plane = at(&self.geometry.planes, node.plane as usize);
                    let normal = plane.plane.normal;
                    let far = (if normal.x < 0.0 {
                        bounds.min.x
                    } else {
                        bounds.max.x
                    }) as f64
                        * normal.x as f64
                        + (if normal.y < 0.0 {
                            bounds.min.y
                        } else {
                            bounds.max.y
                        }) as f64
                            * normal.y as f64
                        + (if normal.z < 0.0 {
                            bounds.min.z
                        } else {
                            bounds.max.z
                        }) as f64
                            * normal.z as f64;
                    let near = (if normal.x < 0.0 {
                        bounds.max.x
                    } else {
                        bounds.min.x
                    }) as f64
                        * normal.x as f64
                        + (if normal.y < 0.0 {
                            bounds.max.y
                        } else {
                            bounds.min.y
                        }) as f64
                            * normal.y as f64
                        + (if normal.z < 0.0 {
                            bounds.max.z
                        } else {
                            bounds.min.z
                        }) as f64
                            * normal.z as f64;
                    let distance = plane.plane.distance as f64;
                    if far >= distance && near < distance && topnode.is_none() {
                        topnode = Some(index);
                    }
                    if near < distance {
                        stack.push(node.children[1]);
                    }
                    if far >= distance {
                        stack.push(node.children[0]);
                    }
                }
            }
        }
        (leaves, topnode, overflow)
    }
}

fn query_origin(query: &TraceQuery) -> Vec3 {
    match &query.target {
        quake_contracts::scene_trace::QueryTarget::World => vec3(0.0, 0.0, 0.0),
        quake_contracts::scene_trace::QueryTarget::Model { origin, .. } => *origin,
    }
}

struct Work {
    fraction: f32,
    start_solid: bool,
    all_solid: bool,
    contents: i32,
    plane: BspPlane,
    surface: Option<Q2SurfaceInfo>,
    secondary: Option<(BspPlane, Option<Q2SurfaceInfo>)>,
}

impl<'a> Q2Collision<'a> {
    pub fn trace(&mut self, query: &TraceQuery, numeric: &NumericOperations) -> TraceResult {
        let n = numeric;
        let target = &query.target;
        let model = match target {
            quake_contracts::scene_trace::QueryTarget::World => 0usize,
            quake_contracts::scene_trace::QueryTarget::Model { model, .. } => *model as usize,
        };
        let headnode = self.model(model).headnode;
        let transform = match target {
            quake_contracts::scene_trace::QueryTarget::World => None,
            quake_contracts::scene_trace::QueryTarget::Model { angles, .. } => {
                Some(axis(*angles, n))
            }
        };
        let local = |point: Vec3| match &transform {
            None => point,
            Some(rotation) => rotate(subtract(point, query_origin(query), n), rotation, n),
        };
        let start = local(query.start);
        let end = local(query.end);
        let stationary = start.x == end.x && start.y == end.y && start.z == end.z;
        let merged = !matches!(query.policy, TracePolicy::Q2 { .. })
            || matches!(
                &query.policy,
                TracePolicy::Q2 {
                    leaf_contents: quake_contracts::scene_trace::LeafContentsKind::Merged,
                    ..
                }
            );
        let mask = geometry_mask(&query.policy);
        let bounds = shape_bounds(&query.shape);
        let extents = vec3(
            f32::max(-bounds.min.x, bounds.max.x),
            f32::max(-bounds.min.y, bounds.max.y),
            f32::max(-bounds.min.z, bounds.max.z),
        );
        let mut work = Work {
            fraction: 1.0,
            start_solid: false,
            all_solid: false,
            contents: 0,
            plane: BspPlane {
                plane: quake_contracts::math::Plane {
                    normal: vec3(0.0, 0.0, 0.0),
                    distance: 0.0,
                },
                plane_type: 0,
                signbits: 0,
            },
            surface: None,
            secondary: None,
        };
        let mut checked: HashSet<usize> = HashSet::new();
        // Brush trace closure body (inlined walk below needs mutable work).
        #[allow(clippy::too_many_arguments)]
        fn brush_trace(
            work: &mut Work,
            geometry: &Q2WorldGeometry,
            checked: &mut HashSet<usize>,
            index: usize,
            start: Vec3,
            end: Vec3,
            shape: &quake_contracts::scene_trace::TraceShape,
            stationary: bool,
            merged: bool,
            mask: i32,
            n: &NumericOperations,
        ) {
            // TS brushTrace always traces the full rotated start->end segment;
            // walk fractions only gate which leaves are visited.
            if !checked.insert(index) {
                return;
            }
            let brush = at(&geometry.brushes, index);
            if brush.contents & mask == 0 || brush.sides.1 == 0 {
                return;
            }
            let mut enter = -1.0f32;
            let mut enter2 = -1.0f32;
            let mut leave = 1.0f32;
            let mut start_out = false;
            let mut get_out = false;
            let mut lead: Option<(BspPlane, Option<Q2SurfaceInfo>)> = None;
            let mut second: Option<BspPlane> = None;
            for i in 0..brush.sides.1 {
                let side = at(&geometry.brush_sides, (brush.sides.0 + i) as usize);
                let plane = at(&geometry.planes, side.plane as usize);
                let distance = n.add(plane.plane.distance, expand(plane, shape, n));
                let d1 = n.subtract(dot(start, plane.plane.normal, n), distance);
                if stationary {
                    if d1 > 0.0 {
                        return;
                    }
                    continue;
                }
                let d2 = n.subtract(dot(end, plane.plane.normal, n), distance);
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
                    // cmodel.c compares the raw fraction and clamps once a
                    // side is chosen; q2repro clamps first.
                    let raw = n.divide(n.subtract(d1, EPSILON), n.subtract(d1, d2));
                    let f = if merged { raw.max(0.0) } else { raw };
                    if f > enter {
                        enter = f;
                        let surface: Option<Q2SurfaceInfo> = if side.texture_info < 0 {
                            None
                        } else {
                            let info = at(&geometry.texture_info, side.texture_info as usize);
                            Some(Q2SurfaceInfo {
                                name: info.name.clone(),
                                flags: info.flags,
                                value: info.value,
                                material: info.material.clone(),
                            })
                        };
                        lead = Some((*plane, surface));
                    } else if f > enter2 {
                        enter2 = f;
                        second = Some(*plane);
                    }
                } else {
                    leave = leave.min(n.divide(n.add(d1, EPSILON), n.subtract(d1, d2)).min(1.0));
                }
            }
            if !start_out {
                work.start_solid = true;
                if !get_out {
                    work.all_solid = true;
                    if stationary || merged {
                        work.fraction = 0.0;
                        work.contents = brush.contents;
                    }
                }
                return;
            }
            if enter < leave && enter > -1.0 && enter < work.fraction {
                if let Some((plane, surface)) = lead {
                    work.fraction = enter.max(0.0);
                    work.plane = plane;
                    work.surface = surface.clone();
                    work.contents = brush.contents;
                    // q2repro retains the primary surface beside the secondary plane.
                    if let Some(plane) = second {
                        work.secondary = Some((plane, surface));
                    }
                }
            }
        }
        #[allow(clippy::too_many_arguments)]
        fn leaf_trace(
            work: &mut Work,
            geometry: &Q2WorldGeometry,
            checked: &mut HashSet<usize>,
            index: usize,
            start: Vec3,
            end: Vec3,
            shape: &quake_contracts::scene_trace::TraceShape,
            stationary: bool,
            merged: bool,
            mask: i32,
            n: &NumericOperations,
        ) {
            let leaf = at(&geometry.leaves, index);
            let contents = if merged {
                leaf.merged_contents
            } else {
                leaf.contents
            };
            if contents & mask == 0 {
                return;
            }
            for i in 0..leaf.brushes.1 {
                brush_trace(
                    work,
                    geometry,
                    checked,
                    *at(&geometry.leaf_brushes, (leaf.brushes.0 + i) as usize) as usize,
                    start,
                    end,
                    shape,
                    stationary,
                    merged,
                    mask,
                    n,
                );
                if work.fraction == 0.0 {
                    return;
                }
            }
        }
        #[allow(clippy::too_many_arguments)]
        fn walk(
            work: &mut Work,
            geometry: &Q2WorldGeometry,
            checked: &mut HashSet<usize>,
            child: BspChild,
            p1f: f32,
            p2f: f32,
            p1: Vec3,
            p2: Vec3,
            start: Vec3,
            end: Vec3,
            shape: &quake_contracts::scene_trace::TraceShape,
            stationary: bool,
            merged: bool,
            mask: i32,
            extents: Vec3,
            n: &NumericOperations,
        ) {
            if work.fraction <= p1f {
                return;
            }
            match child {
                BspChild::Leaf { index } => {
                    leaf_trace(
                        work,
                        geometry,
                        checked,
                        index as usize,
                        start,
                        end,
                        shape,
                        stationary,
                        merged,
                        mask,
                        n,
                    );
                }
                BspChild::Node { index } => {
                    let node = at(&geometry.nodes, index as usize);
                    let plane = at(&geometry.planes, node.plane as usize);
                    let t1 = plane_distance(p1, plane, n);
                    let t2 = plane_distance(p2, plane, n);
                    let offset = if plane.plane_type == 0 {
                        extents.x
                    } else if plane.plane_type == 1 {
                        extents.y
                    } else if plane.plane_type == 2 {
                        extents.z
                    } else {
                        n.add(
                            n.add(
                                n.multiply(extents.x, plane.plane.normal.x).abs(),
                                n.multiply(extents.y, plane.plane.normal.y).abs(),
                            ),
                            n.multiply(extents.z, plane.plane.normal.z).abs(),
                        )
                    };
                    if t1 >= offset && t2 >= offset {
                        walk(
                            work,
                            geometry,
                            checked,
                            node.children[0],
                            p1f,
                            p2f,
                            p1,
                            p2,
                            start,
                            end,
                            shape,
                            stationary,
                            merged,
                            mask,
                            extents,
                            n,
                        );
                        return;
                    }
                    if t1 < -offset && t2 < -offset {
                        walk(
                            work,
                            geometry,
                            checked,
                            node.children[1],
                            p1f,
                            p2f,
                            p1,
                            p2,
                            start,
                            end,
                            shape,
                            stationary,
                            merged,
                            mask,
                            extents,
                            n,
                        );
                        return;
                    }
                    let mut side = 0usize;
                    let (mut f1, mut f2) = (1.0f32, 0.0f32);
                    if t1 < t2 {
                        let inv = n.divide(1.0, n.subtract(t1, t2));
                        side = 1;
                        f2 = n.multiply(n.add(n.add(t1, offset), EPSILON), inv);
                        f1 = n.multiply(n.add(n.subtract(t1, offset), EPSILON), inv);
                    } else if t1 > t2 {
                        let inv = n.divide(1.0, n.subtract(t1, t2));
                        f2 = n.multiply(n.subtract(n.subtract(t1, offset), EPSILON), inv);
                        f1 = n.multiply(n.add(n.add(t1, offset), EPSILON), inv);
                    }
                    f1 = f1.clamp(0.0, 1.0);
                    f2 = f2.clamp(0.0, 1.0);
                    walk(
                        work,
                        geometry,
                        checked,
                        node.children[side],
                        p1f,
                        n.add(p1f, n.multiply(n.subtract(p2f, p1f), f1)),
                        p1,
                        lerp(p1, p2, f1, n),
                        start,
                        end,
                        shape,
                        stationary,
                        merged,
                        mask,
                        extents,
                        n,
                    );
                    walk(
                        work,
                        geometry,
                        checked,
                        node.children[if side == 0 { 1 } else { 0 }],
                        n.add(p1f, n.multiply(n.subtract(p2f, p1f), f2)),
                        p2f,
                        lerp(p1, p2, f2, n),
                        p2,
                        start,
                        end,
                        shape,
                        stationary,
                        merged,
                        mask,
                        extents,
                        n,
                    );
                }
            }
        }
        if stationary {
            let leaves = self.box_leaves(
                &Bounds {
                    min: vec3(
                        start.x + bounds.min.x - 1.0,
                        start.y + bounds.min.y - 1.0,
                        start.z + bounds.min.z - 1.0,
                    ),
                    max: vec3(
                        start.x + bounds.max.x + 1.0,
                        start.y + bounds.max.y + 1.0,
                        start.z + bounds.max.z + 1.0,
                    ),
                },
                1024,
                headnode,
            );
            for leaf in leaves.0 {
                leaf_trace(
                    &mut work,
                    self.geometry,
                    &mut checked,
                    leaf,
                    start,
                    end,
                    &query.shape,
                    stationary,
                    merged,
                    mask,
                    n,
                );
                if work.all_solid {
                    break;
                }
            }
        } else {
            let root = if headnode < 0 {
                BspChild::Leaf {
                    index: (-1 - headnode) as u32,
                }
            } else {
                BspChild::Node {
                    index: headnode as u32,
                }
            };
            walk(
                &mut work,
                self.geometry,
                &mut checked,
                root,
                0.0,
                1.0,
                start,
                end,
                start,
                end,
                &query.shape,
                stationary,
                merged,
                mask,
                extents,
                n,
            );
        }
        self.trace_brush_stamps = checked;
        let mut plane = work.plane;
        if transform.is_some() && work.fraction != 1.0 {
            if let quake_contracts::scene_trace::QueryTarget::Model { angles, .. } = target {
                // Preserve Q2's inverse-angle conversion; it differs from a general matrix transpose.
                let inverse = axis(vec3(-angles.x, -angles.y, -angles.z), n);
                let normal = rotate(plane.plane.normal, &inverse, n);
                plane = BspPlane {
                    plane: quake_contracts::math::Plane {
                        normal,
                        distance: plane.plane.distance,
                    },
                    plane_type: plane.plane_type,
                    signbits: plane.signbits,
                };
            }
        }
        let hit = if work.fraction < 1.0 || work.start_solid {
            TraceHit::World {
                model: model as u32,
            }
        } else {
            TraceHit::None
        };
        let contact = if work.fraction < 1.0 && !work.all_solid {
            TraceContact::Plane { plane: plane.plane }
        } else {
            TraceContact::None
        };
        TraceResult::Q2 {
            fields: TraceFields {
                fraction: work.fraction,
                end: lerp(query.start, query.end, work.fraction, n),
                start_solid: work.start_solid,
                all_solid: work.all_solid,
                contact,
                hit,
            },
            contents: work.contents,
            surface: Some(work.surface.unwrap_or_else(q2_null_surface)),
            source_plane: plane,
            secondary: work.secondary,
        }
    }

    pub fn set_area_portal_state(&mut self, portal: i32, open: bool) {
        // Retail maps toggle portal numbers that have no lump entry;
        // cmodel.c rejects only a number above the lump count.
        if !portal.is_positive() && portal != 0
            || portal as usize > self.geometry.area_portals.len()
        {
            panic!(
                "Q2 area portal {} is outside the map's {} portals",
                portal,
                self.geometry.area_portals.len()
            );
        }
        if open {
            self.open_portals.insert(portal);
        } else {
            self.open_portals.remove(&portal);
        }
        self.flood_areas();
    }

    pub fn portal_state(&self) -> Vec<i32> {
        let mut portals: Vec<i32> = self.open_portals.iter().copied().collect();
        portals.sort_unstable();
        portals
    }

    pub fn restore_portal_state(&mut self, open: &[i32]) {
        self.open_portals = open.iter().copied().collect();
        self.flood_areas();
    }

    fn flood_areas(&mut self) {
        self.flood.fill(0);
        let mut flood = 0;
        for area in 1..self.geometry.areas.len() {
            if self.flood[area] != 0 {
                continue;
            }
            flood += 1;
            let mut stack = vec![area];
            while let Some(current) = stack.pop() {
                let slot = at(&self.geometry.areas, current);
                if self.flood[current] != 0 {
                    continue;
                }
                self.flood[current] = flood;
                for i in 0..slot.portals.1 {
                    let portal = at(&self.geometry.area_portals, (slot.portals.0 + i) as usize);
                    if self.open_portals.contains(&portal.portal) {
                        stack.push(portal.other_area as usize);
                    }
                }
            }
        }
    }

    pub fn areas_connected(&self, first: usize, second: usize) -> bool {
        at(&self.flood, first) == at(&self.flood, second)
    }

    pub fn area_bits(&self, area: i32) -> Vec<u8> {
        let mut bits = vec![0u8; (self.geometry.areas.len() + 7) >> 3];
        for i in 0..self.geometry.areas.len() {
            if area == 0 || self.areas_connected(area as usize, i) {
                bits[i >> 3] |= 1u8 << (i & 7);
            }
        }
        bits
    }

    pub fn cluster_visible(&self, from: i32, to: i32, phs: bool) -> bool {
        if to < 0 {
            return false;
        }
        let Some(vis) = &self.geometry.visibility else {
            return true;
        };
        if from < 0 || from as usize >= vis.clusters.len() || to as usize >= vis.clusters.len() {
            return false;
        }
        let (pvs_offset, phs_offset) = vis.clusters[from as usize];
        let offset = if phs { phs_offset } else { pvs_offset };
        if offset < 0 {
            return true;
        }
        let mut input = offset as usize;
        let mut output = 0usize;
        let wanted = (to as usize) >> 3;
        while output <= wanted {
            let byte = *vis
                .compressed
                .get(input)
                .unwrap_or_else(|| panic!("Q2 visibility read outside lump"));
            input += 1;
            if byte != 0 {
                if output == wanted {
                    return byte & (1 << (to & 7)) != 0;
                }
                output += 1;
            } else {
                let run = *vis
                    .compressed
                    .get(input)
                    .unwrap_or_else(|| panic!("Invalid Q2 visibility zero run"));
                input += 1;
                if run == 0 {
                    panic!("Invalid Q2 visibility zero run");
                }
                if output + run as usize > wanted {
                    return false;
                }
                output += run as usize;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::{vec3, Plane};
    use quake_contracts::numeric::NumericProfile;
    use quake_contracts::scene::{
        BspChild, BspNode, BspPlane, Q2Area, Q2AreaPortal, Q2Brush, Q2BrushSide, Q2Leaf,
        Q2TextureInfo, Q2Visibility, Q2WorldModel,
    };
    use quake_contracts::scene_trace::{LeafContentsKind, PointContentsQuery, QueryTarget};
    use quake_core::numeric::NumericOperations;

    fn num(value: f32) -> String {
        format!("{}", value as f64)
    }

    /// Oracle geometry from `/tmp/q2_golden.ts`.
    fn geometry() -> Q2WorldGeometry {
        let plane = |normal: Vec3, distance: i32, plane_type: i32| BspPlane {
            plane: Plane {
                normal,
                distance: distance as f32,
            },
            plane_type,
            signbits: 0,
        };
        let envelope = Bounds {
            min: vec3(-16.0, -16.0, -16.0),
            max: vec3(16.0, 16.0, 16.0),
        };
        Q2WorldGeometry {
            planes: vec![
                plane(vec3(1.0, 0.0, 0.0), 2, 0),
                plane(vec3(-1.0, 0.0, 0.0), 2, 3),
                plane(vec3(0.0, 1.0, 0.0), 2, 1),
                plane(vec3(0.0, -1.0, 0.0), 2, 4),
                plane(vec3(0.0, 0.0, 1.0), 2, 2),
                plane(vec3(0.0, 0.0, -1.0), 2, 5),
            ],
            nodes: vec![BspNode {
                plane: 0,
                children: [BspChild::Leaf { index: 0 }, BspChild::Leaf { index: 1 }],
            }],
            leaves: vec![
                Q2Leaf {
                    contents: 0,
                    merged_contents: 0,
                    cluster: 0,
                    area: 1,
                    brushes: (0, 0),
                },
                Q2Leaf {
                    contents: 1,
                    merged_contents: 1,
                    cluster: 0,
                    area: 1,
                    brushes: (0, 1),
                },
            ],
            leaf_brushes: vec![0],
            texture_info: vec![Q2TextureInfo {
                name: "bspbrick".to_string(),
                flags: 0,
                value: 0,
                material: String::new(),
            }],
            brushes: vec![Q2Brush {
                sides: (0, 6),
                contents: 1,
            }],
            brush_sides: vec![
                Q2BrushSide {
                    plane: 0,
                    texture_info: 0,
                },
                Q2BrushSide {
                    plane: 1,
                    texture_info: -1,
                },
                Q2BrushSide {
                    plane: 2,
                    texture_info: -1,
                },
                Q2BrushSide {
                    plane: 3,
                    texture_info: -1,
                },
                Q2BrushSide {
                    plane: 4,
                    texture_info: -1,
                },
                Q2BrushSide {
                    plane: 5,
                    texture_info: -1,
                },
            ],
            models: vec![Q2WorldModel {
                bounds: envelope,
                headnode: 0,
            }],
            areas: vec![Q2Area { portals: (0, 1) }, Q2Area { portals: (0, 1) }],
            area_portals: vec![Q2AreaPortal {
                portal: 1,
                other_area: 1,
            }],
            visibility: Some(Q2Visibility {
                clusters: vec![(0, -1), (0, -1)],
                compressed: vec![0b1010],
            }),
        }
    }

    fn result_string(result: &TraceResult) -> String {
        let fields = result.fields();
        let base = format!(
            "fraction={},allSolid={},startSolid={}",
            num(fields.fraction),
            fields.all_solid,
            fields.start_solid
        );
        match result {
            TraceResult::Q2 {
                contents,
                surface,
                secondary,
                ..
            } => format!(
                "{base},contents={contents},surface={},secondary={}",
                if surface.is_none() { "null" } else { "set" },
                if secondary.is_none() { "null" } else { "set" }
            ),
            _ => base,
        }
    }

    #[test]
    fn q2_collision_match_oracle() {
        let geometry = geometry();
        let mut collision = Q2Collision::new(&geometry);
        let stored = TracePolicy::Q2 {
            contents_mask: 0x1,
            leaf_contents: LeafContentsKind::Stored,
        };
        let numeric = NumericOperations::new(NumericProfile::q3_binary32());
        let mut trace =
            |start: Vec3, end: Vec3, shape: quake_contracts::scene_trace::TraceShape| {
                collision.trace(
                    &TraceQuery {
                        start,
                        end,
                        shape,
                        target: QueryTarget::World,
                        policy: stored.clone(),
                        pass_actor: None,
                    },
                    &numeric,
                )
            };
        let point = quake_contracts::scene_trace::TraceShape::Point;
        let box_shape = quake_contracts::scene_trace::TraceShape::Box {
            bounds: Bounds {
                min: vec3(-1.0, -1.0, -1.0),
                max: vec3(1.0, 1.0, 1.0),
            },
        };
        let mut got = vec![
            (
                "q2-box-hit".to_string(),
                result_string(&trace(
                    vec3(-8.0, 0.0, 0.0),
                    vec3(8.0, 0.0, 0.0),
                    point.clone(),
                )),
            ),
            (
                "q2-box-miss".to_string(),
                result_string(&trace(
                    vec3(-8.0, 10.0, 0.0),
                    vec3(8.0, 10.0, 0.0),
                    point.clone(),
                )),
            ),
        ];
        got.push((
            "q2-shape-hit".to_string(),
            result_string(&trace(
                vec3(-8.0, 0.0, 0.0),
                vec3(8.0, 0.0, 0.0),
                box_shape.clone(),
            )),
        ));
        got.push((
            "q2-stationary".to_string(),
            result_string(&trace(
                vec3(0.0, 0.0, 0.0),
                vec3(0.0, 0.0, 0.0),
                point.clone(),
            )),
        ));
        for (key, target_point) in [
            ("q2-pc-stored", vec3(0.0, 0.0, 0.0)),
            ("q2-pc-merged", vec3(8.0, 0.0, 0.0)),
        ] {
            let pc = collision.point_contents(
                &PointContentsQuery {
                    point: target_point,
                    target: QueryTarget::World,
                    policy: stored.clone(),
                    pass_actor: None,
                },
                &numeric,
            );
            got.push((
                key.to_string(),
                match pc {
                    PointContentsResult::Q2 { stored, merged } => {
                        format!("{stored},{merged}")
                    }
                    _ => "wrong-kind".to_string(),
                },
            ));
        }
        got.push((
            "q2-leaf-cluster".to_string(),
            collision.leaf_cluster(1).to_string(),
        ));
        got.push((
            "q2-leaf-area".to_string(),
            collision.leaf_area(1).to_string(),
        ));
        let bounds = collision.model_bounds(0);
        got.push((
            "q2-model-bounds".to_string(),
            format!("{},{}", num(bounds.min.x), num(bounds.max.x)),
        ));
        got.push((
            "q2-areas-same".to_string(),
            collision.areas_connected(1, 1).to_string(),
        ));
        got.push((
            "q2-areas-cross".to_string(),
            collision.areas_connected(0, 1).to_string(),
        ));
        got.push((
            "q2-area-bits".to_string(),
            collision
                .area_bits(1)
                .iter()
                .map(|b| b.to_string())
                .collect::<Vec<_>>()
                .join(","),
        ));
        got.push((
            "q2-cv-0-0".to_string(),
            collision.cluster_visible(0, 0, false).to_string(),
        ));
        got.push((
            "q2-cv-0-1".to_string(),
            collision.cluster_visible(0, 1, false).to_string(),
        ));
        got.push((
            "q2-cv-negative".to_string(),
            collision.cluster_visible(0, -1, false).to_string(),
        ));
        let media = collision.trace_media(
            &TraceQuery {
                start: vec3(-8.0, 0.0, 0.0),
                end: vec3(8.0, 0.0, 0.0),
                shape: point.clone(),
                target: QueryTarget::World,
                policy: stored.clone(),
                pass_actor: None,
            },
            0.5,
            &numeric,
        );
        got.push((
            "q2-media".to_string(),
            format!("{},{}", media.in_open, media.in_water),
        ));
        let expected: Vec<(String, String)> = q2_goldens::Q2_CASES[0]
            .obs
            .iter()
            .map(|obs| (obs.key.to_string(), obs.value.to_string()))
            .collect();
        assert_eq!(got, expected, "q2 case");
    }
}
