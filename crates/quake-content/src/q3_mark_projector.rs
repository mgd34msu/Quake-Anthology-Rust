// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 mark projector kernels. Pure core of
//! `src/content/q3/presentation/mark-projector.ts` (tr_marks.c): clip
//! limits, bounds seeds, depth clamps, and facing thresholds.

pub const MAX_CLIP_VERTICES: usize = 64;
pub const MAX_MARK_SURFACES: usize = 64;
pub const CLIP_EPSILON: f64 = 0.5;
pub const BOUNDS_SEED_MIN: f64 = 99999.0;
pub const BOUNDS_SEED_MAX: f64 = -99999.0;
pub const BACK_PROJECT: f64 = 20.0;
pub const DEPTH_CLAMP_FORWARD: f64 = 32.0;
pub const DEPTH_CLAMP_BACKWARD: f64 = 20.0;
pub const FACE_THRESHOLD: f64 = -0.5;
pub const GRID_THRESHOLD_1: f64 = -0.1;
pub const GRID_THRESHOLD_2: f64 = -0.05;
pub const PLANE_SIDE_FRONT: i32 = 1;
pub const PLANE_SIDE_BACK: i32 = 2;
pub const PLANE_SIDE_CROSS: i32 = 3;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Clip-side classification from a signed distance (q_math SignBits).
pub fn clip_side(distance: f64) -> i32 {
    if distance > CLIP_EPSILON {
        0
    } else if distance < -CLIP_EPSILON {
        1
    } else {
        2
    }
}

/// Clip input cap: polygons at 62+ vertices chop to nothing.
pub fn clip_rejects(point_count: usize) -> bool {
    point_count >= MAX_CLIP_VERTICES - 2
}

/// Mark input points kept: first 64.
pub fn kept_points(point_count: i32) -> i32 {
    point_count.min(MAX_CLIP_VERTICES as i32)
}

/// Plane distance for a depth clamp offset.
pub fn depth_distance(direction: [f64; 3], point: [f64; 3], back: bool) -> f64 {
    let clamp = if back {
        DEPTH_CLAMP_BACKWARD
    } else {
        DEPTH_CLAMP_FORWARD
    };
    let dot = direction[0] * point[0] + direction[1] * point[1] + direction[2] * point[2];
    f(dot - clamp)
}

/// Facing gate: surface normal must face against the projection.
pub fn is_facing(normal_dot: f64, threshold: f64) -> bool {
    normal_dot <= threshold
}

// --- BSP implementation ---
// Full `BspMarkProjector`/`worldMarkProjector` port of
// `src/content/q3/presentation/mark-projector.ts` (tr_marks.c).
// Coordinates stay `[f64; 3]` with f32 rounding at TS `f()` sites.

#[derive(Clone, Debug, PartialEq)]
struct Bounds3 {
    min: [f64; 3],
    max: [f64; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct MarkPlane {
    pub normal: [f64; 3],
    pub distance: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MarkVertex {
    pub position: [f64; 3],
    pub normal: [f64; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct PatchMesh {
    pub width: usize,
    pub height: usize,
    pub vertices: Vec<MarkVertex>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MarkSurface {
    Skip,
    Face {
        surface_flags: i32,
        content_flags: i32,
        plane: MarkPlane,
        vertices: Vec<MarkVertex>,
        indices: Vec<usize>,
    },
    Grid {
        surface_flags: i32,
        content_flags: i32,
        mesh: PatchMesh,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct BspNodeChild {
    pub is_node: bool,
    pub index: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BspNode {
    pub plane: usize,
    pub children: [BspNodeChild; 2],
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct BspMap {
    pub nodes: Vec<BspNode>,
    pub planes: Vec<MarkPlane>,
    pub leaves: Vec<(usize, usize)>,
    pub leaf_surfaces: Vec<usize>,
    pub surface_count: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MarkGeometry {
    pub map: BspMap,
    pub surfaces: Vec<MarkSurface>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MarkFragment {
    pub first_point: usize,
    pub point_count: usize,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    f(a[0] * b[0] + a[1] * b[1] + a[2] * b[2])
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] - b[0]), f(a[1] - b[1]), f(a[2] - b[2])]
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}

fn scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [f(a[0] * s), f(a[1] * s), f(a[2] * s)]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        f(a[1] * b[2] - a[2] * b[1]),
        f(a[2] * b[0] - a[0] * b[2]),
        f(a[0] * b[1] - a[1] * b[0]),
    ]
}

fn normalize_or_zero(value: [f64; 3]) -> [f64; 3] {
    let length = (value[0] * value[0] + value[1] * value[1] + value[2] * value[2]).sqrt();
    if length == 0.0 || !length.is_finite() {
        [0.0, 0.0, 0.0]
    } else {
        [f(value[0] / length), f(value[1] / length), f(value[2] / length)]
    }
}

fn finite_point(value: [f64; 3]) -> Result<[f64; 3], String> {
    if value.iter().any(|component| !f(*component).is_finite()) {
        return Err("mark coordinates must be finite float32 values".to_string());
    }
    Ok([f(value[0]), f(value[1]), f(value[2])])
}

fn check_capacity(value: usize) -> Result<(), String> {
    if value > 1_000_000 {
        return Err("mark buffer capacity must be an integer in [0, 1000000]".to_string());
    }
    Ok(())
}

fn box_on_plane_side(bounds: &Bounds3, plane: &MarkPlane) -> i32 {
    // q_math axial fast path: max == distance counts as behind.
    let normal = plane.normal;
    let axis = if normal[0] == 1.0 {
        Some(0)
    } else if normal[1] == 1.0 {
        Some(1)
    } else if normal[2] == 1.0 {
        Some(2)
    } else {
        None
    };
    if let Some(axis) = axis {
        if plane.distance <= bounds.min[axis] {
            return 1;
        }
        if plane.distance >= bounds.max[axis] {
            return 2;
        }
        return 3;
    }
    // General box/plane: evaluate all box corners.
    let mut front = false;
    let mut back = false;
    for &x in &[bounds.min[0], bounds.max[0]] {
        for &y in &[bounds.min[1], bounds.max[1]] {
            for &z in &[bounds.min[2], bounds.max[2]] {
                let distance = f(dot([x, y, z], normal) - plane.distance);
                if distance > CLIP_EPSILON {
                    front = true;
                } else if distance < -CLIP_EPSILON {
                    back = true;
                }
            }
        }
    }
    match (front, back) {
        (true, false) => 1,
        (false, true) => 2,
        _ => 3,
    }
}

fn chop(points: &[[f64; 3]], plane: &MarkPlane) -> Vec<[f64; 3]> {
    if points.len() >= MAX_CLIP_VERTICES - 2 {
        return Vec::new();
    }
    let distances: Vec<f64> = points.iter().map(|p| f(dot(*p, plane.normal) - plane.distance)).collect();
    let sides: Vec<i32> = distances.iter().map(|&d| clip_side(d)).collect();
    if !sides.contains(&0) {
        return Vec::new();
    }
    if !sides.contains(&1) {
        return points.to_vec();
    }
    let mut result = Vec::new();
    for index in 0..points.len() {
        let first = points[index];
        let side = sides[index];
        let next = (index + 1) % points.len();
        if side == 2 {
            result.push(first);
            continue;
        }
        if side == 0 {
            result.push(first);
        }
        let next_side = sides[next];
        if next_side == 2 || next_side == side {
            continue;
        }
        let difference = f(distances[index] - distances[next]);
        let fraction = if difference == 0.0 { 0.0 } else { f(distances[index] / difference) };
        result.push(add(first, scale(sub(points[next], first), fraction)));
    }
    result
}

/// `BspMarkProjector` (`markFragments`/`markFragmentsRecord`).
pub struct BspMarkProjector {
    pub geometry: MarkGeometry,
}

impl BspMarkProjector {
    pub fn new(geometry: MarkGeometry) -> Result<Self, String> {
        if geometry.surfaces.len() != geometry.map.surface_count {
            return Err("mark geometry must retain every BSP surface index".to_string());
        }
        Ok(Self { geometry })
    }

    pub fn mark_fragments(
        &self,
        points: &[[f64; 3]],
        projection: [f64; 3],
        max_points: usize,
        max_fragments: usize,
    ) -> Result<(Vec<[f64; 3]>, Vec<MarkFragment>), String> {
        let (all_points, fragments) = self.mark_fragments_record(points, projection, max_points, max_fragments)?;
        Ok((all_points, fragments))
    }

    pub fn mark_fragments_record(
        &self,
        points_in: &[[f64; 3]],
        projection_in: [f64; 3],
        max_points: usize,
        max_fragments: usize,
    ) -> Result<(Vec<[f64; 3]>, Vec<MarkFragment>), String> {
        check_capacity(max_points)?;
        check_capacity(max_fragments)?;
        if points_in.is_empty() {
            return Err("mark projection requires at least one input point".to_string());
        }
        let projection = finite_point(projection_in)?;
        let direction = normalize_or_zero(projection);
        let mut points: Vec<[f64; 3]> = Vec::new();
        let mut minimum = [BOUNDS_SEED_MIN; 3];
        let mut maximum = [BOUNDS_SEED_MAX; 3];
        for (index, raw) in points_in.iter().enumerate() {
            let point = finite_point(*raw)?;
            if index < MAX_CLIP_VERTICES {
                points.push(point);
            }
            for bound in [point, add(point, projection), add(point, scale(direction, -BACK_PROJECT))] {
                for i in 0..3 {
                    minimum[i] = minimum[i].min(bound[i]);
                    maximum[i] = maximum[i].max(bound[i]);
                }
            }
        }
        // Source maxFragments == 0 writes past its output; a
        // zero-capacity query owns no slots.
        if max_fragments == 0 || max_points == 0 {
            return Ok((Vec::new(), Vec::new()));
        }
        let count = points.len();
        let mut planes: Vec<MarkPlane> = Vec::new();
        for index in 0..count {
            let point = points[index];
            let edge = sub(points[(index + 1) % count], point);
            let reverse = sub(point, add(point, projection));
            let normal = normalize_or_zero(cross(edge, reverse));
            planes.push(MarkPlane {
                normal,
                distance: dot(normal, point),
            });
        }
        let first = points[0];
        let inverse = scale(direction, -1.0);
        planes.push(MarkPlane {
            normal: direction,
            distance: f(dot(direction, first) - DEPTH_CLAMP_FORWARD),
        });
        planes.push(MarkPlane {
            normal: inverse,
            distance: f(dot(inverse, first) - DEPTH_CLAMP_BACKWARD),
        });
        let bounds = Bounds3 { min: minimum, max: maximum };
        let surfaces = self.box_surfaces(&bounds, direction);
        let mut returned_points: Vec<[f64; 3]> = Vec::new();
        let mut fragments: Vec<MarkFragment> = Vec::new();
        let mut append = |triangle: &[[f64; 3]], returned_points: &mut Vec<[f64; 3]>, fragments: &mut Vec<MarkFragment>| -> bool {
            let mut clipped: Vec<[f64; 3]> = triangle.to_vec();
            for plane in &planes {
                clipped = chop(&clipped, plane);
                if clipped.is_empty() {
                    return true;
                }
            }
            if clipped.len() + returned_points.len() > max_points {
                return true;
            }
            fragments.push(MarkFragment {
                first_point: returned_points.len(),
                point_count: clipped.len(),
            });
            returned_points.extend(clipped);
            fragments.len() >= max_fragments
        };
        for surface in &surfaces {
            match surface {
                MarkSurface::Face { plane, vertices, indices, .. } => {
                    if dot(plane.normal, direction) > FACE_THRESHOLD {
                        continue;
                    }
                    for chunk in indices.chunks(3) {
                        if chunk.len() < 3 {
                            continue;
                        }
                        let triangle: Vec<[f64; 3]> = chunk
                            .iter()
                            .map(|&i| add(vertices[i].position, scale(plane.normal, 0.0)))
                            .collect();
                        if append(&triangle, &mut returned_points, &mut fragments) {
                            return Ok((returned_points, fragments));
                        }
                    }
                }
                MarkSurface::Grid { mesh, .. } => {
                    for row in 0..mesh.height.saturating_sub(1) {
                        for column in 0..mesh.width.saturating_sub(1) {
                            let base = row * mesh.width + column;
                            for (indexes, threshold) in [
                                ([base, base + mesh.width, base + 1], GRID_THRESHOLD_1),
                                ([base + 1, base + mesh.width, base + mesh.width + 1], GRID_THRESHOLD_2),
                            ] {
                                let vertices: Vec<[f64; 3]> = indexes
                                    .iter()
                                    .map(|&i| add(mesh.vertices[i].position, scale(mesh.vertices[i].normal, 0.0)))
                                    .collect();
                                let normal =
                                    normalize_or_zero(cross(sub(vertices[0], vertices[1]), sub(vertices[2], vertices[1])));
                                if dot(normal, direction) >= threshold {
                                    continue;
                                }
                                if append(&vertices, &mut returned_points, &mut fragments) {
                                    return Ok((returned_points, fragments));
                                }
                            }
                        }
                    }
                }
                MarkSurface::Skip => {}
            }
        }
        Ok((returned_points, fragments))
    }

    fn box_surfaces(&self, bounds: &Bounds3, direction: [f64; 3]) -> Vec<MarkSurface> {
        let map = &self.geometry.map;
        let mut visited = std::collections::HashSet::new();
        let mut result: Vec<MarkSurface> = Vec::new();
        let mut stack: Vec<i32> = if map.nodes.is_empty() {
            if map.leaves.is_empty() { Vec::new() } else { vec![-1] }
        } else {
            vec![0]
        };
        while let Some(index) = stack.pop() {
            if index >= 0 {
                let node = &map.nodes[index as usize];
                let side = box_on_plane_side(bounds, &map.planes[node.plane]);
                if (side & 2) != 0 {
                    let child = &node.children[1];
                    stack.push(if child.is_node { child.index as i32 } else { -1 - child.index as i32 });
                }
                if (side & 1) != 0 {
                    let child = &node.children[0];
                    stack.push(if child.is_node { child.index as i32 } else { -1 - child.index as i32 });
                }
                continue;
            }
            let leaf = map.leaves[(-index - 1) as usize];
            for offset in 0..leaf.1 {
                if result.len() >= MAX_MARK_SURFACES {
                    break;
                }
                let surface_index = map.leaf_surfaces[leaf.0 + offset];
                if !visited.insert(surface_index) {
                    continue;
                }
                let surface = &self.geometry.surfaces[surface_index];
                let (surface_flags, content_flags) = match surface {
                    MarkSurface::Skip => continue,
                    MarkSurface::Face { surface_flags, content_flags, plane, .. } => {
                        if (surface_flags & 0x30) != 0 || (content_flags & 64) != 0 {
                            continue;
                        }
                        if box_on_plane_side(bounds, plane) != 3 || dot(plane.normal, direction) > FACE_THRESHOLD {
                            continue;
                        }
                        (*surface_flags, *content_flags)
                    }
                    MarkSurface::Grid { surface_flags, content_flags, .. } => {
                        if (surface_flags & 0x30) != 0 || (content_flags & 64) != 0 {
                            continue;
                        }
                        (*surface_flags, *content_flags)
                    }
                };
                let _ = (surface_flags, content_flags);
                result.push(surface.clone());
            }
        }
        result
    }
}

// --- World-to-mark mapping (`worldMarkProjector`) ---
// Port of `worldMarkProjector` in
// `src/content/q3/presentation/mark-projector.ts`: maps the selected
// `WorldScene` surfaces to `MarkSurface` entries (grid vs face vs skip)
// and reuses the decoded BSP nodes/planes/leaves/leafSurfaces. Pure
// data-only; the host `WorldScene` preparation stays host-side.

/// Shader flags for a Q3 BSP shader entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarkShaderFlags {
    pub surface_flags: i32,
    pub content_flags: i32,
}

/// Legacy material discriminator for `worldMarkProjector`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LegacyMarkMaterial {
    Q1 { surface: String },
    Q2 { surface_flags: i32 },
}

/// One `WorldSurface` entry as seen by `worldMarkProjector`.
#[derive(Clone, Debug, PartialEq)]
pub enum WorldMarkSurface {
    Q3 {
        shader_index: usize,
        is_planar: bool,
        plane: Option<MarkPlane>,
        vertices: Vec<MarkVertex>,
        indices: Vec<usize>,
        grid: Option<PatchMesh>,
    },
    Legacy {
        plane: Option<MarkPlane>,
        vertices: Vec<MarkVertex>,
        indices: Vec<usize>,
        material: LegacyMarkMaterial,
    },
}

/// Pure input for `world_mark_projector`: the decoded BSP owner plus the
/// prepared world surfaces in order.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldMarkInput {
    pub is_q3_bsp: bool,
    pub shaders: Vec<MarkShaderFlags>,
    pub map: BspMap,
    pub surfaces: Vec<WorldMarkSurface>,
}

/// `worldMarkProjector(world)`: reuse prepared faces/grids per game family.
///
/// Rejects a Q3 surface that has a foreign BSP owner or no source shader;
/// non-planar or plane-less Q3 faces and failing legacy material checks
/// become `Skip`; grids keep their shader flags.
pub fn world_mark_projector(input: WorldMarkInput) -> Result<BspMarkProjector, String> {
    let WorldMarkInput { is_q3_bsp, shaders, map, surfaces } = input;
    let mut mapped: Vec<MarkSurface> = Vec::with_capacity(surfaces.len());
    for surface in surfaces {
        match surface {
            WorldMarkSurface::Q3 { shader_index, is_planar, plane, vertices, indices, grid } => {
                if !is_q3_bsp {
                    return Err("Q3 material surface has a foreign BSP owner".to_string());
                }
                let shader = shaders.get(shader_index).ok_or_else(|| "Mark surface has no source shader".to_string())?;
                let MarkShaderFlags { surface_flags, content_flags } = *shader;
                if let Some(mesh) = grid {
                    mapped.push(MarkSurface::Grid { surface_flags, content_flags, mesh });
                } else if !is_planar || plane.is_none() {
                    mapped.push(MarkSurface::Skip);
                } else {
                    mapped.push(MarkSurface::Face {
                        surface_flags,
                        content_flags,
                        plane: plane.unwrap(),
                        vertices,
                        indices,
                    });
                }
            }
            WorldMarkSurface::Legacy { plane, vertices, indices, material } => {
                if plane.is_none() {
                    mapped.push(MarkSurface::Skip);
                    continue;
                }
                let skip = match material {
                    LegacyMarkMaterial::Q1 { surface } => surface != "ordinary" && surface != "fence",
                    LegacyMarkMaterial::Q2 { surface_flags } => (surface_flags & (4 | 8 | 128)) != 0,
                };
                if skip {
                    mapped.push(MarkSurface::Skip);
                    continue;
                }
                mapped.push(MarkSurface::Face {
                    surface_flags: 0,
                    content_flags: 0,
                    plane: plane.unwrap(),
                    vertices,
                    indices,
                });
            }
        }
    }
    let surface_count = mapped.len();
    let new_map = BspMap {
        nodes: map.nodes,
        planes: map.planes,
        leaves: map.leaves,
        leaf_surfaces: map.leaf_surfaces,
        surface_count,
    };
    BspMarkProjector::new(MarkGeometry { map: new_map, surfaces: mapped })
}

#[cfg(test)]
mod q3_mark_projector_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MAX_CLIP_VERTICES, 64);
        assert_eq!(MAX_MARK_SURFACES, 64);
        assert_eq!(CLIP_EPSILON, 0.5);
        assert_eq!(BOUNDS_SEED_MIN, 99999.0);
        assert_eq!(BOUNDS_SEED_MAX, -99999.0);
        assert_eq!(BACK_PROJECT, 20.0);
        assert_eq!(DEPTH_CLAMP_FORWARD, 32.0);
        assert_eq!(DEPTH_CLAMP_BACKWARD, 20.0);
        assert_eq!(FACE_THRESHOLD, -0.5);
        assert_eq!(GRID_THRESHOLD_1, -0.1);
        assert_eq!(GRID_THRESHOLD_2, -0.05);
    }

    #[test]
    fn clipping() {
        assert_eq!(clip_side(1.0), 0);
        assert_eq!(clip_side(-1.0), 1);
        assert_eq!(clip_side(0.0), 2);
        assert_eq!(clip_side(0.5), 2);
        assert_eq!(clip_side(-0.5), 2);
        assert!(!clip_rejects(61));
        assert!(clip_rejects(62));
        assert!(clip_rejects(100));
        assert_eq!(kept_points(10), 10);
        assert_eq!(kept_points(100), 64);
        assert!(is_facing(-0.6, FACE_THRESHOLD));
        assert!(!is_facing(-0.4, FACE_THRESHOLD));
        assert!(is_facing(-0.1, GRID_THRESHOLD_1));
        assert!(is_facing(-0.05, GRID_THRESHOLD_2));
        assert_eq!(PLANE_SIDE_CROSS, 3);
        let distance = depth_distance([1.0, 0.0, 0.0], [50.0, 0.0, 0.0], false);
        assert_eq!(distance, 18.0);
    }
}
