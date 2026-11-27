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
    let dot_value = dot(direction, point);
    f(dot_value - clamp)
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

/// `MarkProjection`: query points, projection vector, and buffer caps
/// (`markFragments` input).
#[derive(Clone, Debug, PartialEq)]
pub struct MarkProjection {
    pub points: Vec<[f64; 3]>,
    pub projection: [f64; 3],
    pub max_points: usize,
    pub max_fragments: usize,
}

/// Borrowed inputs and reached output stores (`SourceMarkProjection`).
pub trait SourceMarkProjection {
    fn point_count(&self) -> usize;
    fn max_points(&self) -> usize;
    fn max_fragments(&self) -> usize;
    fn read_point(&self, index: usize) -> [f64; 3];
    fn read_projection(&self) -> [f64; 3];
    fn write_fragment(&mut self, index: usize, fragment: MarkFragment);
    fn write_points(&mut self, first_point: usize, points: &[[f64; 3]]);
}

/// `dot3` in `core/math.ts`: products rounded to binary32 first,
/// then the partial sum, then the last term.
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    f(f(f(a[0] * b[0]) + f(a[1] * b[1])) + f(a[2] * b[2]))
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

/// `cross3` in `core/math.ts`: each product rounded to binary32
/// before the subtraction.
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        f(f(a[1] * b[2]) - f(a[2] * b[1])),
        f(f(a[2] * b[0]) - f(a[0] * b[2])),
        f(f(a[0] * b[1]) - f(a[1] * b[0])),
    ]
}

fn length3(value: [f64; 3]) -> f64 {
    f(dot(value, value).sqrt())
}

/// `normalize3OrZero` in `core/math.ts`: zeroes only on a stored
/// zero length; otherwise scales by the binary32 reciprocal.
fn normalize3_or_zero(value: [f64; 3]) -> [f64; 3] {
    let length = length3(value);
    if length == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        scale(value, f(1.0 / length))
    }
}

/// q_math.c Q_rsqrt with the original 32-bit alias and one
/// refinement (`inverseSqrt32` in `core/renderer-math.ts`).
fn inverse_sqrt32(square: f64) -> f64 {
    let square = f(square);
    let source_bits = (square as f32).to_bits() as i32;
    let approximate_bits = 0x5f3759df_i32.wrapping_sub(source_bits >> 1);
    let mut inverse = f32::from_bits(approximate_bits as u32) as f64;
    let half_square = f(square * 0.5);
    let half_times_inverse = f(half_square * inverse);
    let correction_product = f(half_times_inverse * inverse);
    let correction = f(1.5 - correction_product);
    inverse = f(inverse * correction);
    inverse
}

/// q_math.c VectorNormalizeFast (`normalizeFast3` in
/// `core/renderer-math.ts`).
fn normalize_fast3(value: [f64; 3]) -> [f64; 3] {
    scale(value, inverse_sqrt32(dot(value, value)))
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
    // General box/plane (`boxOnPlaneSide` in `core/math.ts`):
    // distances of the extreme corners along the normal, with no
    // clipping epsilon.
    let front_point = [
        f(if normal[0] < 0.0 {
            bounds.min[0]
        } else {
            bounds.max[0]
        }),
        f(if normal[1] < 0.0 {
            bounds.min[1]
        } else {
            bounds.max[1]
        }),
        f(if normal[2] < 0.0 {
            bounds.min[2]
        } else {
            bounds.max[2]
        }),
    ];
    let back_point = [
        f(if normal[0] < 0.0 {
            bounds.max[0]
        } else {
            bounds.min[0]
        }),
        f(if normal[1] < 0.0 {
            bounds.max[1]
        } else {
            bounds.min[1]
        }),
        f(if normal[2] < 0.0 {
            bounds.max[2]
        } else {
            bounds.min[2]
        }),
    ];
    let front_distance = dot(normal, front_point) - plane.distance;
    let back_distance = dot(normal, back_point) - plane.distance;
    let mut sides = 0;
    if front_distance >= 0.0 {
        sides = 1;
    }
    if back_distance < 0.0 {
        sides |= 2;
    }
    sides
}

fn chop(points: &[[f64; 3]], plane: &MarkPlane) -> Vec<[f64; 3]> {
    if points.len() >= MAX_CLIP_VERTICES - 2 {
        return Vec::new();
    }
    let distances: Vec<f64> = points
        .iter()
        .map(|p| f(dot(*p, plane.normal) - plane.distance))
        .collect();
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
        let fraction = if difference == 0.0 {
            0.0
        } else {
            f(distances[index] / difference)
        };
        result.push(add(first, scale(sub(points[next], first), fraction)));
    }
    result
}

/// Collecting `SourceMarkProjection` over borrowed slice inputs
/// (`markFragments` in `mark-projector.ts` pushes into fresh
/// points/fragments arrays).
struct CollectSource<'a> {
    points_in: &'a [[f64; 3]],
    projection_in: [f64; 3],
    max_points: usize,
    max_fragments: usize,
    points: Vec<[f64; 3]>,
    fragments: Vec<MarkFragment>,
}

impl SourceMarkProjection for CollectSource<'_> {
    fn point_count(&self) -> usize {
        self.points_in.len()
    }

    fn max_points(&self) -> usize {
        self.max_points
    }

    fn max_fragments(&self) -> usize {
        self.max_fragments
    }

    fn read_point(&self, index: usize) -> [f64; 3] {
        self.points_in[index]
    }

    fn read_projection(&self) -> [f64; 3] {
        self.projection_in
    }

    fn write_fragment(&mut self, _index: usize, fragment: MarkFragment) {
        self.fragments.push(fragment);
    }

    fn write_points(&mut self, _first_point: usize, points: &[[f64; 3]]) {
        self.points.extend_from_slice(points);
    }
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
        let (all_points, fragments) =
            self.mark_fragments_record(points, projection, max_points, max_fragments)?;
        Ok((all_points, fragments))
    }

    /// `markFragmentsRecord` (`SourceMarkProjection` borrow form):
    /// reads through the query, writes fragments into the reached
    /// stores, and returns the fragment count.
    pub fn mark_fragments_record_source(
        &self,
        source: &mut impl SourceMarkProjection,
    ) -> Result<usize, String> {
        check_capacity(source.max_points())?;
        check_capacity(source.max_fragments())?;
        let point_count = source.point_count();
        if point_count < 1 {
            return Err("mark projection requires at least one input point".to_string());
        }
        let projection = finite_point(source.read_projection())?;
        let direction = normalize3_or_zero(projection);
        let mut points: Vec<[f64; 3]> = Vec::new();
        let mut minimum = [BOUNDS_SEED_MIN; 3];
        let mut maximum = [BOUNDS_SEED_MAX; 3];
        for index in 0..point_count {
            let point = finite_point(source.read_point(index))?;
            if index < MAX_CLIP_VERTICES {
                points.push(point);
            }
            for bound in [
                point,
                add(point, projection),
                add(point, scale(direction, -BACK_PROJECT)),
            ] {
                for i in 0..3 {
                    minimum[i] = minimum[i].min(bound[i]);
                    maximum[i] = maximum[i].max(bound[i]);
                }
            }
        }
        // Source maxFragments == 0 writes past its output; a
        // zero-capacity query owns no slots.
        let max_points = source.max_points();
        let max_fragments = source.max_fragments();
        if max_fragments == 0 || max_points == 0 {
            return Ok(0);
        }
        let count = points.len();
        let mut planes: Vec<MarkPlane> = Vec::new();
        for index in 0..count {
            let point = points[index];
            let edge = sub(points[(index + 1) % count], point);
            let reverse = sub(point, add(point, projection));
            let normal = normalize_fast3(cross(edge, reverse));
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
        let bounds = Bounds3 {
            min: minimum,
            max: maximum,
        };
        let surfaces = self.box_surfaces(&bounds, direction)?;
        let mut returned_points: usize = 0;
        let mut returned_fragments: usize = 0;
        let append = |triangle: &[[f64; 3]],
                      source: &mut dyn SourceMarkProjection,
                      returned_points: &mut usize,
                      returned_fragments: &mut usize|
         -> bool {
            let mut clipped: Vec<[f64; 3]> = triangle.to_vec();
            for plane in &planes {
                clipped = chop(&clipped, plane);
                if clipped.is_empty() {
                    // `append` skips this triangle; later triangles
                    // still project.
                    return false;
                }
            }
            if clipped.len() + *returned_points > max_points {
                return false;
            }
            source.write_fragment(
                *returned_fragments,
                MarkFragment {
                    first_point: *returned_points,
                    point_count: clipped.len(),
                },
            );
            source.write_points(*returned_points, &clipped);
            *returned_points += clipped.len();
            *returned_fragments += 1;
            *returned_fragments >= max_fragments
        };
        for surface in &surfaces {
            match surface {
                MarkSurface::Face {
                    plane,
                    vertices,
                    indices,
                    ..
                } => {
                    if dot(plane.normal, direction) > FACE_THRESHOLD {
                        continue;
                    }
                    let mut index = 0;
                    while index < indices.len() {
                        let mut triangle: Vec<[f64; 3]> = Vec::with_capacity(3);
                        for offset in 0..3 {
                            let vertex_index = *indices.get(index + offset).ok_or_else(|| {
                                format!(
                                    "mark geometry index {} outside {}",
                                    index + offset,
                                    indices.len()
                                )
                            })?;
                            let vertex = vertices.get(vertex_index).ok_or_else(|| {
                                format!(
                                    "mark geometry index {} outside {}",
                                    vertex_index,
                                    vertices.len()
                                )
                            })?;
                            triangle.push(add(vertex.position, scale(plane.normal, 0.0)));
                        }
                        if append(
                            &triangle,
                            &mut *source,
                            &mut returned_points,
                            &mut returned_fragments,
                        ) {
                            return Ok(returned_fragments);
                        }
                        index += 3;
                    }
                }
                MarkSurface::Grid { mesh, .. } => {
                    for row in 0..mesh.height.saturating_sub(1) {
                        for column in 0..mesh.width.saturating_sub(1) {
                            let base = row.saturating_mul(mesh.width).saturating_add(column);
                            for (indexes, threshold) in [
                                (
                                    [
                                        base,
                                        base.saturating_add(mesh.width),
                                        base.saturating_add(1),
                                    ],
                                    GRID_THRESHOLD_1,
                                ),
                                (
                                    [
                                        base.saturating_add(1),
                                        base.saturating_add(mesh.width),
                                        base.saturating_add(mesh.width).saturating_add(1),
                                    ],
                                    GRID_THRESHOLD_2,
                                ),
                            ] {
                                let vertices: Vec<[f64; 3]> = indexes
                                    .iter()
                                    .map(|&i| {
                                        mesh.vertices
                                            .get(i)
                                            .map(|vertex| {
                                                add(vertex.position, scale(vertex.normal, 0.0))
                                            })
                                            .ok_or_else(|| {
                                                format!(
                                                    "mark geometry index {} outside {}",
                                                    i,
                                                    mesh.vertices.len()
                                                )
                                            })
                                    })
                                    .collect::<Result<_, String>>()?;
                                let normal = normalize_fast3(cross(
                                    sub(vertices[0], vertices[1]),
                                    sub(vertices[2], vertices[1]),
                                ));
                                if dot(normal, direction) >= threshold {
                                    continue;
                                }
                                if append(
                                    &vertices,
                                    &mut *source,
                                    &mut returned_points,
                                    &mut returned_fragments,
                                ) {
                                    return Ok(returned_fragments);
                                }
                            }
                        }
                    }
                }
                MarkSurface::Skip => {}
            }
        }
        Ok(returned_fragments)
    }

    /// `markFragments` (`MarkProjection` query form).
    pub fn mark_fragments_projection(
        &self,
        query: &MarkProjection,
    ) -> Result<(Vec<[f64; 3]>, Vec<MarkFragment>), String> {
        self.mark_fragments_record(
            &query.points,
            query.projection,
            query.max_points,
            query.max_fragments,
        )
    }

    pub fn mark_fragments_record(
        &self,
        points_in: &[[f64; 3]],
        projection_in: [f64; 3],
        max_points: usize,
        max_fragments: usize,
    ) -> Result<(Vec<[f64; 3]>, Vec<MarkFragment>), String> {
        let mut source = CollectSource {
            points_in,
            projection_in,
            max_points,
            max_fragments,
            points: Vec::new(),
            fragments: Vec::new(),
        };
        self.mark_fragments_record_source(&mut source)?;
        Ok((source.points, source.fragments))
    }

    fn box_surfaces(
        &self,
        bounds: &Bounds3,
        direction: [f64; 3],
    ) -> Result<Vec<MarkSurface>, String> {
        let map = &self.geometry.map;
        let mut visited = std::collections::HashSet::new();
        let mut result: Vec<MarkSurface> = Vec::new();
        let mut stack: Vec<i32> = if map.nodes.is_empty() {
            if map.leaves.is_empty() {
                Vec::new()
            } else {
                vec![-1]
            }
        } else {
            vec![0]
        };
        while let Some(index) = stack.pop() {
            if index >= 0 {
                let node = map.nodes.get(index as usize).ok_or_else(|| {
                    format!("mark geometry index {} outside {}", index, map.nodes.len())
                })?;
                let node_plane = map.planes.get(node.plane).ok_or_else(|| {
                    format!(
                        "mark geometry index {} outside {}",
                        node.plane,
                        map.planes.len()
                    )
                })?;
                let side = box_on_plane_side(bounds, node_plane);
                if (side & 2) != 0 {
                    let child = &node.children[1];
                    stack.push(if child.is_node {
                        child.index as i32
                    } else {
                        -1 - child.index as i32
                    });
                }
                if (side & 1) != 0 {
                    let child = &node.children[0];
                    stack.push(if child.is_node {
                        child.index as i32
                    } else {
                        -1 - child.index as i32
                    });
                }
                continue;
            }
            let leaf_index = (-index - 1) as usize;
            let leaf = map.leaves.get(leaf_index).ok_or_else(|| {
                format!(
                    "mark geometry index {} outside {}",
                    leaf_index,
                    map.leaves.len()
                )
            })?;
            for offset in 0..leaf.1 {
                if result.len() >= MAX_MARK_SURFACES {
                    break;
                }
                let surface_offset = leaf.0.saturating_add(offset);
                let surface_index = map.leaf_surfaces.get(surface_offset).ok_or_else(|| {
                    format!(
                        "mark geometry index {} outside {}",
                        surface_offset,
                        map.leaf_surfaces.len()
                    )
                })?;
                if !visited.insert(*surface_index) {
                    continue;
                }
                let surface = self.geometry.surfaces.get(*surface_index).ok_or_else(|| {
                    format!(
                        "mark geometry index {} outside {}",
                        surface_index,
                        self.geometry.surfaces.len()
                    )
                })?;
                let (surface_flags, content_flags) = match surface {
                    MarkSurface::Skip => continue,
                    MarkSurface::Face {
                        surface_flags,
                        content_flags,
                        plane,
                        ..
                    } => {
                        if (surface_flags & 0x30) != 0 || (content_flags & 64) != 0 {
                            continue;
                        }
                        if box_on_plane_side(bounds, plane) != 3
                            || dot(plane.normal, direction) > FACE_THRESHOLD
                        {
                            continue;
                        }
                        (*surface_flags, *content_flags)
                    }
                    MarkSurface::Grid {
                        surface_flags,
                        content_flags,
                        ..
                    } => {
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
        Ok(result)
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
    let WorldMarkInput {
        is_q3_bsp,
        shaders,
        map,
        surfaces,
    } = input;
    let mut mapped: Vec<MarkSurface> = Vec::with_capacity(surfaces.len());
    for surface in surfaces {
        match surface {
            WorldMarkSurface::Q3 {
                shader_index,
                is_planar,
                plane,
                vertices,
                indices,
                grid,
            } => {
                if !is_q3_bsp {
                    return Err("Q3 material surface has a foreign BSP owner".to_string());
                }
                let shader = shaders
                    .get(shader_index)
                    .ok_or_else(|| "Mark surface has no source shader".to_string())?;
                let MarkShaderFlags {
                    surface_flags,
                    content_flags,
                } = *shader;
                if let Some(mesh) = grid {
                    mapped.push(MarkSurface::Grid {
                        surface_flags,
                        content_flags,
                        mesh,
                    });
                } else if let Some(plane) = plane.filter(|_| is_planar) {
                    mapped.push(MarkSurface::Face {
                        surface_flags,
                        content_flags,
                        plane,
                        vertices,
                        indices,
                    });
                } else {
                    mapped.push(MarkSurface::Skip);
                }
            }
            WorldMarkSurface::Legacy {
                plane,
                vertices,
                indices,
                material,
            } => {
                if plane.is_none() {
                    mapped.push(MarkSurface::Skip);
                    continue;
                }
                let skip = match material {
                    LegacyMarkMaterial::Q1 { surface } => {
                        surface != "ordinary" && surface != "fence"
                    }
                    LegacyMarkMaterial::Q2 { surface_flags } => {
                        (surface_flags & (4 | 8 | 128)) != 0
                    }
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
    BspMarkProjector::new(MarkGeometry {
        map: new_map,
        surfaces: mapped,
    })
}
