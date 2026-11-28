// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 native hull creation and trace (`world/collision/q1/hull.ts`,
//! `world/collision/q1/index.ts` native-hull path), plus the derived
//! cell-sweep path and face contact surfaceFlags classification.

use crate::collision::{trace_point, trace_point_with_blocks, Q1ClipChild, Q1ClipNode, Q1Hull};
use quake_contracts::math::{vec3, Bounds, Plane, Vec3};
use quake_contracts::scene::{BspChild, Q1WorldGeometry};

pub const Q1_CONTENTS_EMPTY: i32 = -1;
pub const Q1_CONTENTS_SOLID: i32 = -2;

pub fn q1_hull_bounds(index: usize) -> Bounds {
    match index {
        0 => Bounds {
            min: vec3(0.0, 0.0, 0.0),
            max: vec3(0.0, 0.0, 0.0),
        },
        1 => Bounds {
            min: vec3(-16.0, -16.0, -24.0),
            max: vec3(16.0, 16.0, 32.0),
        },
        _ => Bounds {
            min: vec3(-32.0, -32.0, -24.0),
            max: vec3(32.0, 32.0, 64.0),
        },
    }
}

/// Drawing nodes converted to clipnodes: leaf children become their contents.
pub fn drawing_nodes(geometry: &Q1WorldGeometry) -> Vec<Q1ClipNode> {
    geometry
        .nodes
        .iter()
        .map(|node| {
            let convert = |child: BspChild| -> Q1ClipChild {
                match child {
                    BspChild::Node { index } => Q1ClipChild::ClipNode { index },
                    BspChild::Leaf { index } => {
                        let leaf = geometry
                            .leaves
                            .get(index as usize)
                            .unwrap_or_else(|| panic!("Unknown Quake hull-zero leaf"));
                        Q1ClipChild::Contents {
                            value: leaf.contents,
                        }
                    }
                }
            };
            Q1ClipNode {
                plane: node.plane,
                children: [convert(node.children[0]), convert(node.children[1])],
            }
        })
        .collect()
}

/// `createQ1Hulls` in `src/world/collision/q1/hull.ts`.
pub fn create_q1_hulls(geometry: &Q1WorldGeometry, model_index: usize) -> Vec<Q1Hull> {
    let model = geometry
        .models
        .get(model_index)
        .unwrap_or_else(|| panic!("Unknown Quake model {model_index}"));
    let drawing = drawing_nodes(geometry);
    let authored: Vec<Q1ClipNode> = geometry
        .clipnodes
        .iter()
        .map(|node| {
            let convert = |child: quake_contracts::scene::Q1ClipChild| -> Q1ClipChild {
                match child {
                    quake_contracts::scene::Q1ClipChild::Contents { value } => {
                        Q1ClipChild::Contents { value }
                    }
                    quake_contracts::scene::Q1ClipChild::ClipNode { index } => {
                        Q1ClipChild::ClipNode { index }
                    }
                }
            };
            Q1ClipNode {
                plane: node.plane,
                children: [convert(node.children[0]), convert(node.children[1])],
            }
        })
        .collect();
    (0..3)
        .map(|index| {
            let mut first_clipnode = *model
                .headnodes
                .get(index)
                .unwrap_or_else(|| panic!("Missing Quake hull {index}"));
            if index == 0 && first_clipnode < 0 {
                let leaf = geometry
                    .leaves
                    .get((-1 - first_clipnode) as usize)
                    .unwrap_or_else(|| panic!("Unknown Quake hull root leaf"));
                first_clipnode = leaf.contents;
            }
            Q1Hull {
                planes: geometry.planes.iter().map(|plane| plane.plane).collect(),
                clipnodes: if index == 0 {
                    drawing.clone()
                } else {
                    authored.clone()
                },
                first_clipnode,
                last_clipnode: 0,
                clip_bounds: q1_hull_bounds(index),
            }
        })
        .collect()
}

fn to_local(v: Vec3, axis: &[Vec3; 3]) -> Vec3 {
    vec3(
        v.x * axis[0].x + v.y * axis[0].y + v.z * axis[0].z,
        v.x * axis[1].x + v.y * axis[1].y + v.z * axis[1].z,
        v.x * axis[2].x + v.y * axis[2].y + v.z * axis[2].z,
    )
}

fn from_local(v: Vec3, axis: &[Vec3; 3]) -> Vec3 {
    vec3(
        axis[0].x * v.x + axis[1].x * v.y + axis[2].x * v.z,
        axis[0].y * v.x + axis[1].y * v.y + axis[2].y * v.z,
        axis[0].z * v.x + axis[1].z * v.y + axis[2].z * v.z,
    )
}

fn basis(angles: Vec3) -> [Vec3; 3] {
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

fn world_plane(plane: Plane, axis: &[Vec3; 3], origin: Vec3) -> Plane {
    let normal = from_local(plane.normal, axis);
    Plane {
        normal,
        distance: plane.distance
            + (normal.x * origin.x + normal.y * origin.y + normal.z * origin.z),
    }
}

/// Hull selection by shape width (`SV_HullForEntity` in `Q1Collision.trace`).
pub fn select_hull_index(query: &quake_contracts::scene_trace::TraceQuery) -> Option<usize> {
    let bounds = match &query.shape {
        quake_contracts::scene_trace::TraceShape::Point => q1_hull_bounds(0),
        quake_contracts::scene_trace::TraceShape::Box { bounds } => *bounds,
        quake_contracts::scene_trace::TraceShape::Capsule { bounds } => *bounds,
    };
    let mut hull_index = None;
    if matches!(query.shape, quake_contracts::scene_trace::TraceShape::Point) {
        hull_index = Some(0);
    }
    if let quake_contracts::scene_trace::TracePolicy::Q1 { hull, derived, .. } = &query.policy {
        if let Some(hull) = hull {
            hull_index = Some(*hull as usize);
        } else if matches!(
            query.shape,
            quake_contracts::scene_trace::TraceShape::Box { .. }
        ) && !derived
        {
            let width = bounds.max.x - bounds.min.x;
            hull_index = Some(if width < 3.0 {
                0
            } else if width <= 32.0 {
                1
            } else {
                2
            });
        }
    }
    hull_index
}

/// Face vertices (`q1FaceVertices` in
/// `src/formats/q1-map/queries.ts`).
fn q1_face_vertices(geometry: &Q1WorldGeometry, face_index: usize) -> Vec<Vec3> {
    let face = geometry
        .faces
        .get(face_index)
        .unwrap_or_else(|| panic!("Missing Quake face"));
    let (first, count) = face.edges;
    let mut vertices = Vec::new();
    for i in 0..count {
        let edge_index = *geometry
            .surface_edges
            .get((first + i) as usize)
            .unwrap_or_else(|| panic!("Missing Quake surface edge"));
        let edge = geometry
            .edges
            .get(edge_index.unsigned_abs() as usize)
            .unwrap_or_else(|| panic!("Missing Quake edge"));
        let vertex = if edge_index >= 0 { edge.0 } else { edge.1 };
        vertices.push(
            *geometry
                .vertices
                .get(vertex as usize)
                .unwrap_or_else(|| panic!("Missing Quake vertex")),
        );
    }
    vertices
}

/// `q1FaceAtContact` in `src/formats/q1-map/queries.ts`: identify the
/// authored face at an existing hull-zero contact, without retracing.
fn q1_face_at_contact(
    geometry: &Q1WorldGeometry,
    candidates: &[usize],
    point: Vec3,
    plane: Plane,
) -> Option<usize> {
    let normal = plane.normal;
    let distance = (point.x * normal.x + point.y * normal.y + point.z * normal.z - plane.distance)
        / (normal.x * normal.x + normal.y * normal.y + normal.z * normal.z);
    let projected = vec3(
        point.x - normal.x * distance,
        point.y - normal.y * distance,
        point.z - normal.z * distance,
    );
    for &face_index in candidates {
        let vertices = q1_face_vertices(geometry, face_index);
        let mut positive = false;
        let mut negative = false;
        for i in 0..vertices.len() {
            let a = vertices[i];
            let b = vertices[(i + 1) % vertices.len()];
            let edge = vec3(b.x - a.x, b.y - a.y, b.z - a.z);
            let offset = vec3(projected.x - a.x, projected.y - a.y, projected.z - a.z);
            let side = (edge.y * offset.z - edge.z * offset.y) * normal.x
                + (edge.z * offset.x - edge.x * offset.z) * normal.y
                + (edge.x * offset.y - edge.y * offset.x) * normal.z;
            positive |= side > 0.0;
            negative |= side < 0.0;
            if positive && negative {
                break;
            }
        }
        if vertices.len() >= 3 && !(positive && negative) {
            return Some(face_index);
        }
    }
    None
}

/// `Q1Collision.surfaceFlags` in `src/world/collision/q1/index.ts`.
///
/// Indexes the model's authored faces by oriented plane, then resolves the
/// contact face's texture: Q1 `model.c` SURF_DRAWSKY derives from the
/// authored miptexture name (sky -> 4, anything else -> 0).
pub fn q1_surface_flags(
    geometry: &Q1WorldGeometry,
    model_index: usize,
    point: Vec3,
    plane: Plane,
) -> Option<i32> {
    let key = |plane: Plane| -> String {
        format!(
            "{:?},{:?},{:?},{:?}",
            plane.normal.x, plane.normal.y, plane.normal.z, plane.distance
        )
    };
    let (first, count) = geometry
        .models
        .get(model_index)
        .unwrap_or_else(|| panic!("Unknown Quake model {model_index}"))
        .faces;
    let mut indexed: std::collections::HashMap<String, Vec<usize>> =
        std::collections::HashMap::new();
    for i in 0..count {
        let face_index = (first + i) as usize;
        let face = geometry
            .faces
            .get(face_index)
            .unwrap_or_else(|| panic!("Missing Quake face plane"));
        let authored = geometry
            .planes
            .get(face.plane as usize)
            .unwrap_or_else(|| panic!("Missing Quake face plane"));
        let oriented = if face.back {
            Plane {
                normal: vec3(
                    -authored.plane.normal.x,
                    -authored.plane.normal.y,
                    -authored.plane.normal.z,
                ),
                distance: -authored.plane.distance,
            }
        } else {
            authored.plane
        };
        indexed.entry(key(oriented)).or_default().push(face_index);
    }
    let candidates = indexed.get(&key(plane))?;
    let index = q1_face_at_contact(geometry, candidates, point, plane)?;
    let face = geometry.faces.get(index)?;
    let info = geometry.texture_info.get(face.texture_info as usize)?;
    let texture = geometry.textures.get(info.texture as usize)?;
    Some(
        if quake_contracts::materials::q1_surface_kind(&texture.name)
            == quake_contracts::materials::Q1SurfaceKind::Sky
        {
            4
        } else {
            0
        },
    )
}

/// Native-hull trace (`Q1Collision.trace` with a hull branch).
///
/// Like `Q1Collision.trace` in `src/world/collision/q1/index.ts`, the hull
/// trace runs with the contents-blocking predicate `this.blocks(contents,
/// query.policy)` (`blocksQ1Contents` as injected by
/// `SharedSceneQueries` in `src/world/collision/index.ts`), following the
/// `trace_point_with_blocks` threading in `collision.rs` native-hull path.
pub fn native_hull_trace(
    geometry: &Q1WorldGeometry,
    query: &quake_contracts::scene_trace::TraceQuery,
    model_index: usize,
    origin: Vec3,
    angles: Vec3,
) -> crate::collision::TraceResult {
    let hulls = create_q1_hulls(geometry, model_index);
    let axis = basis(angles);
    let bounds = match &query.shape {
        quake_contracts::scene_trace::TraceShape::Point => q1_hull_bounds(0),
        quake_contracts::scene_trace::TraceShape::Box { bounds } => *bounds,
        quake_contracts::scene_trace::TraceShape::Capsule { bounds } => *bounds,
    };
    let hull_index = select_hull_index(query).expect("native hull required");
    let hull = hulls
        .get(hull_index)
        .unwrap_or_else(|| panic!("Unsupported Quake native hull {hull_index}"));
    let offset = vec3(
        origin.x + (hull.clip_bounds.min.x - bounds.min.x),
        origin.y + (hull.clip_bounds.min.y - bounds.min.y),
        origin.z + (hull.clip_bounds.min.z - bounds.min.z),
    );
    let start = to_local(
        vec3(
            query.start.x - offset.x,
            query.start.y - offset.y,
            query.start.z - offset.z,
        ),
        &axis,
    );
    let end = to_local(
        vec3(
            query.end.x - offset.x,
            query.end.y - offset.y,
            query.end.z - offset.z,
        ),
        &axis,
    );
    let policy = match &query.policy {
        quake_contracts::scene_trace::TracePolicy::Q1 { .. } => crate::collision2::TracePolicy::Q1,
        quake_contracts::scene_trace::TracePolicy::Q2 { contents_mask, .. } => {
            crate::collision2::TracePolicy::Q2 {
                contents_mask: *contents_mask,
            }
        }
        quake_contracts::scene_trace::TracePolicy::Q3 { contents_mask, .. } => {
            crate::collision2::TracePolicy::Q3 {
                contents_mask: *contents_mask,
            }
        }
    };
    let mut trace = trace_point_with_blocks(hull, start, end, |contents| {
        crate::collision2::contents_block(contents, crate::collision2::CollisionFamily::Q1, policy)
    });
    if hull_index == 0 && trace.fraction < 1.0 && !trace.allsolid {
        if let Some(plane) = trace.plane {
            trace.surface_flags = q1_surface_flags(geometry, model_index, trace.endpos, plane);
        }
    }
    if trace.fraction != 1.0 {
        let end_local = trace.endpos;
        trace.endpos = from_local(end_local, &axis);
        trace.endpos = vec3(
            trace.endpos.x + offset.x,
            trace.endpos.y + offset.y,
            trace.endpos.z + offset.z,
        );
    }
    if let Some(plane) = trace.plane {
        trace.plane = Some(world_plane(plane, &axis, offset));
    }
    trace
}

/// Derived cell-sweep trace (`Q1Collision.trace` with no native hull).
/// The derived path never reports surfaceFlags (as in TS), so the trace
/// carries `surface_flags: None`.
pub fn derived_sweep_trace(
    geometry: &Q1WorldGeometry,
    query: &quake_contracts::scene_trace::TraceQuery,
    model_index: usize,
    origin: Vec3,
    angles: Vec3,
    blocks: impl Fn(i32) -> bool + Copy,
) -> crate::collision::TraceResult {
    let axis = basis(angles);
    let bounds = match &query.shape {
        quake_contracts::scene_trace::TraceShape::Point => q1_hull_bounds(0),
        quake_contracts::scene_trace::TraceShape::Box { bounds } => *bounds,
        quake_contracts::scene_trace::TraceShape::Capsule { bounds } => *bounds,
    };
    let center_offset = vec3(
        (bounds.min.x + bounds.max.x) * 0.5,
        (bounds.min.y + bounds.max.y) * 0.5,
        (bounds.min.z + bounds.max.z) * 0.5,
    );
    let extents = vec3(
        (bounds.max.x - bounds.min.x) * 0.5,
        (bounds.max.y - bounds.min.y) * 0.5,
        (bounds.max.z - bounds.min.z) * 0.5,
    );
    let local = |p: Vec3| to_local(vec3(p.x - origin.x, p.y - origin.y, p.z - origin.z), &axis);
    let center_start = to_local(
        vec3(
            query.start.x + center_offset.x - origin.x,
            query.start.y + center_offset.y - origin.y,
            query.start.z + center_offset.z - origin.z,
        ),
        &axis,
    );
    let center_end = to_local(
        vec3(
            query.end.x + center_offset.x - origin.x,
            query.end.y + center_offset.y - origin.y,
            query.end.z + center_offset.z - origin.z,
        ),
        &axis,
    );
    let local_axes: [Vec3; 3] = [
        to_local(vec3_of(crate::cells::AXES[0]), &axis),
        to_local(vec3_of(crate::cells::AXES[1]), &axis),
        to_local(vec3_of(crate::cells::AXES[2]), &axis),
    ];
    let radius = extents.x.min(extents.y).min(extents.z);
    let shape = if matches!(
        query.shape,
        quake_contracts::scene_trace::TraceShape::Capsule { .. }
    ) {
        crate::sweep::CellShape::Capsule {
            axis: to_fvec(local_axes[2]),
            radius: radius as f64,
            half_segment: (extents.z - radius).max(0.0) as f64,
        }
    } else {
        crate::sweep::CellShape::Box {
            axes: [
                to_fvec(local_axes[0]),
                to_fvec(local_axes[1]),
                to_fvec(local_axes[2]),
            ],
            extents: to_fvec(extents),
        }
    };
    let pad = vec3(
        crate::sweep::shape_support(&shape, crate::cells::AXES[0]) as f32 + 1.0,
        crate::sweep::shape_support(&shape, crate::cells::AXES[1]) as f32 + 1.0,
        crate::sweep::shape_support(&shape, crate::cells::AXES[2]) as f32 + 1.0,
    );
    let envelope_to = |end: Vec3| -> Bounds {
        Bounds {
            min: vec3(
                center_start.x.min(end.x) - pad.x,
                center_start.y.min(end.y) - pad.y,
                center_start.z.min(end.z) - pad.z,
            ),
            max: vec3(
                center_start.x.max(end.x) + pad.x,
                center_start.y.max(end.y) + pad.y,
                center_start.z.max(end.z) + pad.z,
            ),
        }
    };
    let envelope = envelope_to(center_end);
    #[derive(Clone, Copy)]
    struct Interval {
        enter: f64,
        exit: f64,
        contact: f64,
        plane: crate::cells::FPlane,
        contents: i32,
    }
    let authored = geometry
        .brush_list
        .as_ref()
        .and_then(|list| list.iter().find(|entry| entry.model == model_index as i32));
    // Authored (BSPX brushlist) solids replace the drawing-space walk.
    let brush_cells: Vec<(crate::cells::ConvexCell, i32)> = authored
        .map(|entry| {
            let mut cells = Vec::new();
            for brush in &entry.brushes {
                if !blocks(brush.contents) {
                    continue;
                }
                let bounds = brush.bounds;
                if bounds.max.x < envelope.min.x
                    || bounds.min.x > envelope.max.x
                    || bounds.max.y < envelope.min.y
                    || bounds.min.y > envelope.max.y
                    || bounds.max.z < envelope.min.z
                    || bounds.min.z > envelope.max.z
                {
                    continue;
                }
                let mut cell = crate::cells::box_cell(&brush.bounds);
                let mut kept = true;
                for plane in &brush.planes {
                    match crate::cells::clip_cell(&cell, crate::cells::FPlane::from(*plane)) {
                        Some(next) => cell = next,
                        None => {
                            kept = false;
                            break;
                        }
                    }
                }
                if kept {
                    cells.push((cell, brush.contents));
                }
            }
            cells
        })
        .unwrap_or_default();
    let mut intervals: Vec<Interval> = Vec::new();
    let solids: Vec<(crate::cells::ConvexCell, i32)> = if authored.is_some() {
        brush_cells
    } else {
        let space = crate::solid_space::Q1SolidSpace::new(geometry);
        space
            .cells(&envelope, model_index, blocks)
            .into_iter()
            .map(|solid| (solid.cell, solid.contents))
            .collect()
    };
    for (cell, contents) in &solids {
        let hit = match &shape {
            crate::sweep::CellShape::Box { .. } => crate::sweep::sweep_box_cell(
                cell,
                to_fvec(center_start),
                to_fvec(center_end),
                &shape,
                0.03125,
            ),
            crate::sweep::CellShape::Capsule { .. } => crate::sweep::sweep_capsule_cell(
                cell,
                to_fvec(center_start),
                to_fvec(center_end),
                &shape,
                0.03125,
            ),
        };
        if let Some(hit) = hit {
            intervals.push(Interval {
                enter: hit.enter,
                exit: hit.exit,
                contact: hit.contact,
                plane: hit.plane,
                contents: *contents,
            });
        }
    }
    if authored.is_none() && blocks(-2) {
        let drawing_count = intervals.len();
        let first = intervals
            .iter()
            .map(|interval| interval.enter)
            .fold(1.0f64, f64::min);
        let prefix = if first > 0.0 && first < 1.0 {
            let mid = crate::cells::lerp(to_fvec(center_start), to_fvec(center_end), first);
            envelope_to(vec3(mid.x as f32, mid.y as f32, mid.z as f32))
        } else {
            envelope
        };
        let hulls = create_q1_hulls(geometry, model_index);
        let mut starts_solid = false;
        let collect = |bounds: &Bounds, intervals: &mut Vec<Interval>, starts_solid: &mut bool| {
            for cell in crate::clip_solids::derive_q1_clip_solids(&hulls, bounds) {
                let hit = match &shape {
                    crate::sweep::CellShape::Box { .. } => crate::sweep::sweep_box_cell(
                        &cell,
                        to_fvec(center_start),
                        to_fvec(center_end),
                        &shape,
                        0.03125,
                    ),
                    crate::sweep::CellShape::Capsule { .. } => crate::sweep::sweep_capsule_cell(
                        &cell,
                        to_fvec(center_start),
                        to_fvec(center_end),
                        &shape,
                        0.03125,
                    ),
                };
                if let Some(hit) = hit {
                    intervals.push(Interval {
                        enter: hit.enter,
                        exit: hit.exit,
                        contact: hit.contact,
                        plane: hit.plane,
                        contents: -2,
                    });
                    if hit.enter <= 0.0 {
                        *starts_solid = true;
                    }
                }
            }
        };
        collect(&prefix, &mut intervals, &mut starts_solid);
        if starts_solid && prefix != envelope {
            intervals.truncate(drawing_count);
            let mut starts_solid2 = false;
            collect(&envelope, &mut intervals, &mut starts_solid2);
        }
    }
    intervals.sort_by(|a, b| {
        a.enter
            .partial_cmp(&b.enter)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut start_solid = false;
    let mut covered = f64::NEG_INFINITY;
    let mut fraction = 1.0f64;
    let mut plane = crate::cells::FPlane {
        normal: crate::cells::FVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        distance: 0.0,
    };
    let mut contents = -1;
    for interval in &intervals {
        if interval.enter <= 0.0 {
            start_solid = true;
            contents = interval.contents;
            covered = covered.max(interval.exit);
            continue;
        }
        if start_solid && interval.enter <= covered + 1e-8 {
            covered = covered.max(interval.exit);
            continue;
        }
        fraction = interval.contact.max(0.0);
        plane = interval.plane;
        contents = interval.contents;
        break;
    }
    let hulls = create_q1_hulls(geometry, model_index);
    let point_hull = hulls.first().expect("Missing Quake point hull");
    let trace_end = vec3(
        query.start.x + (query.end.x - query.start.x) * fraction as f32,
        query.start.y + (query.end.y - query.start.y) * fraction as f32,
        query.start.z + (query.end.z - query.start.z) * fraction as f32,
    );
    let environment = trace_point(point_hull, local(query.start), local(trace_end));
    let local_plane = Plane {
        normal: vec3(
            plane.normal.x as f32,
            plane.normal.y as f32,
            plane.normal.z as f32,
        ),
        distance: plane.distance as f32,
    };
    let transformed = world_plane(local_plane, &axis, origin);
    crate::collision::TraceResult {
        fraction: fraction as f32,
        hit: if fraction < 1.0 || start_solid {
            crate::collision::TraceHit::World {
                model: model_index as u32,
            }
        } else {
            crate::collision::TraceHit::None
        },
        plane: if fraction < 1.0 {
            Some(transformed)
        } else {
            None
        },
        endpos: if fraction == 1.0 {
            query.end
        } else {
            trace_end
        },
        allsolid: start_solid && covered >= 1.0,
        startsolid: start_solid,
        in_open: environment.in_open,
        in_water: environment.in_water,
        contents,
        surface_flags: None,
    }
}

fn vec3_of(v: crate::cells::FVec3) -> Vec3 {
    vec3(v.x as f32, v.y as f32, v.z as f32)
}

fn to_fvec(v: Vec3) -> crate::cells::FVec3 {
    crate::cells::FVec3 {
        x: v.x as f64,
        y: v.y as f64,
        z: v.z as f64,
    }
}

/// `sweptBounds` in `src/world/collision/index.ts`.
pub fn swept_bounds(query: &quake_contracts::scene_trace::TraceQuery) -> Bounds {
    let b = match &query.shape {
        quake_contracts::scene_trace::TraceShape::Point => Bounds {
            min: vec3(0.0, 0.0, 0.0),
            max: vec3(0.0, 0.0, 0.0),
        },
        quake_contracts::scene_trace::TraceShape::Box { bounds } => *bounds,
        quake_contracts::scene_trace::TraceShape::Capsule { bounds } => *bounds,
    };
    if matches!(
        query.policy,
        quake_contracts::scene_trace::TracePolicy::Q3 { .. }
    ) {
        let fround = |v: f32| v;
        let axis = |start: f32, end: f32, bound: f32, minimum: bool| -> f32 {
            let v = if minimum {
                start.min(end) + bound - 1.0
            } else {
                start.max(end) + bound + 1.0
            };
            fround(v)
        };
        return Bounds {
            min: vec3(
                axis(query.start.x, query.end.x, b.min.x, true),
                axis(query.start.y, query.end.y, b.min.y, true),
                axis(query.start.z, query.end.z, b.min.z, true),
            ),
            max: vec3(
                axis(query.start.x, query.end.x, b.max.x, false),
                axis(query.start.y, query.end.y, b.max.y, false),
                axis(query.start.z, query.end.z, b.max.z, false),
            ),
        };
    }
    Bounds {
        min: vec3(
            query.start.x.min(query.end.x) + b.min.x - 1.0,
            query.start.y.min(query.end.y) + b.min.y - 1.0,
            query.start.z.min(query.end.z) + b.min.z - 1.0,
        ),
        max: vec3(
            query.start.x.max(query.end.x) + b.max.x + 1.0,
            query.start.y.max(query.end.y) + b.max.y + 1.0,
            query.start.z.max(query.end.z) + b.max.z + 1.0,
        ),
    }
}
