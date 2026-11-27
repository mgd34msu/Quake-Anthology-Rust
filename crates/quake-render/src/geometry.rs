// SPDX-License-Identifier: GPL-2.0-or-later
//! Brush-face float geometry (port of `src/render/scene/geometry.ts`,
//! pure core: `geometryBounds` and `splitWater` from gl_rsurf.c/gl_warp.c).
//! All arithmetic is f64 to match the TS double pipeline (intersections are
//! unfround'd object-literal components).

use quake_contracts::math::{Bounds, Vec3};

use crate::materials::geometry::{MaterialGeometry, MaterialVertex};
use crate::materials::lighting::{
    lightmap_atlas_coordinates, LightmapFace, LightmapProjection, Plane,
};
use crate::models_light_sampler::{prepare_brush_face_lightmap, BspFace, LegacyBspMap};
use crate::vmath::{Vec2f64, Vec3f64 as VMathVec3, Vec4f64};

/// Double-precision 3D vector for water subdivision math.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3f64 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl From<Vec3> for Vec3f64 {
    fn from(value: Vec3) -> Self {
        Self {
            x: f64::from(value.x),
            y: f64::from(value.y),
            z: f64::from(value.z),
        }
    }
}

/// `geometryBounds` in `render/scene/geometry.ts`.
pub fn geometry_bounds(vertices: &[Vec3]) -> Bounds {
    if vertices.is_empty() {
        return Bounds {
            min: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            max: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        };
    }
    let mut min = vertices[0];
    let mut max = vertices[0];
    for vertex in &vertices[1..] {
        min.x = min.x.min(vertex.x);
        min.y = min.y.min(vertex.y);
        min.z = min.z.min(vertex.z);
        max.x = max.x.max(vertex.x);
        max.y = max.y.max(vertex.y);
        max.z = max.z.max(vertex.z);
    }
    Bounds { min, max }
}

fn bounds_of(points: &[Vec3f64]) -> (Vec3f64, Vec3f64) {
    let mut min = points[0];
    let mut max = points[0];
    for point in &points[1..] {
        min.x = min.x.min(point.x);
        min.y = min.y.min(point.y);
        min.z = min.z.min(point.z);
        max.x = max.x.max(point.x);
        max.y = max.y.max(point.y);
        max.z = max.z.max(point.z);
    }
    (min, max)
}

fn axis_value(point: &Vec3f64, axis: usize) -> f64 {
    match axis {
        0 => point.x,
        1 => point.y,
        _ => point.z,
    }
}

/// `splitWater` in `render/scene/geometry.ts`: recursive subdivision of a
/// water polygon into <=64-unit spans along the first sortable axis.
pub fn split_water(points: &[Vec3f64], size: f64) -> Vec<Vec<Vec3f64>> {
    if points.is_empty() {
        return vec![points.to_vec()];
    }
    let (min, max) = bounds_of(points);
    for axis in 0..3 {
        let (lo, hi) = (axis_value(&min, axis), axis_value(&max, axis));
        let middle = size * (((lo + hi) * 0.5 / size) + 0.5).floor();
        if hi - middle < 8.0 || middle - lo < 8.0 {
            continue;
        }
        let mut front: Vec<Vec3f64> = Vec::new();
        let mut back: Vec<Vec3f64> = Vec::new();
        for index in 0..points.len() {
            let point = points[index];
            let next = points[(index + 1) % points.len()];
            let distance = axis_value(&point, axis) - middle;
            let next_distance = axis_value(&next, axis) - middle;
            if distance >= 0.0 {
                front.push(point);
            }
            if distance <= 0.0 {
                back.push(point);
            }
            if distance == 0.0 || next_distance == 0.0 || (distance > 0.0) == (next_distance > 0.0)
            {
                continue;
            }
            let fraction = distance / (distance - next_distance);
            let intersection = Vec3f64 {
                x: point.x + fraction * (next.x - point.x),
                y: point.y + fraction * (next.y - point.y),
                z: point.z + fraction * (next.z - point.z),
            };
            front.push(intersection);
            back.push(intersection);
        }
        let mut result = split_water(&front, size);
        result.extend(split_water(&back, size));
        return result;
    }
    vec![points.to_vec()]
}

fn fr(value: f64) -> f64 {
    value as f32 as f64
}

/// `dot3` in `core/math.ts` (fround per product and per add).
fn dot3f(a: VMathVec3, b: VMathVec3) -> f64 {
    fr(fr(fr(a.x * b.x) + fr(a.y * b.y)) + fr(a.z * b.z))
}

/// `Brush surface index ${index} outside ${values.length}` in
/// `render/scene/geometry.ts`.
fn brush_at<T>(values: &[T], index: i64) -> Result<&T, String> {
    values
        .get(index as usize)
        .ok_or_else(|| format!("Brush surface index {index} outside {}", values.len()))
}

/// `PreparedBrushFace` in `render/scene/geometry.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedBrushFace {
    pub geometry: MaterialGeometry,
    pub plane: Plane,
    pub lightmap: LightmapFace,
    pub decoupled: bool,
}

/// `prepareBrushFace` in `render/scene/geometry.ts`: brush-face position
/// assembly (subdivision, vertex rig, fan triangulation) over the
/// Q1/Q2 classic and BSPX decoupled lightmap projections.
pub fn prepare_brush_face(
    map: &LegacyBspMap,
    face: &BspFace,
    face_index: usize,
    image_size: Vec2f64,
    warp: bool,
    subdivision: f64,
) -> Result<PreparedBrushFace, String> {
    let info = brush_at(&map.texture_info, face.texture_info)?;
    let projection: &crate::materials::lighting::TextureProjection = info.projection();
    let lightmap = prepare_brush_face_lightmap(map, face_index as i64)?;
    let plane = lightmap.plane;
    let texture = |position: VMathVec3| Vec2f64 {
        x: dot3f(
            position,
            VMathVec3 {
                x: projection.s.x,
                y: projection.s.y,
                z: projection.s.z,
            },
        ) + projection.s.w,
        y: dot3f(
            position,
            VMathVec3 {
                x: projection.t.x,
                y: projection.t.y,
                z: projection.t.z,
            },
        ) + projection.t.w,
    };
    let mut points: Vec<VMathVec3> = Vec::new();
    for edge_index in 0..face.edges.count {
        let signed = *brush_at(&map.surface_edges, face.edges.first + edge_index)?;
        let edge = brush_at(&map.edges, signed.unsigned_abs() as i64)?;
        points.push(*brush_at(
            &map.vertices,
            edge.vertices[usize::from(signed < 0)],
        )?);
    }
    let polygons: Vec<Vec<VMathVec3>> = if warp {
        split_water(
            &points
                .iter()
                .map(|point| Vec3f64 {
                    x: point.x,
                    y: point.y,
                    z: point.z,
                })
                .collect::<Vec<_>>(),
            subdivision,
        )
        .into_iter()
        .map(|polygon| {
            polygon
                .into_iter()
                .map(|point| VMathVec3 {
                    x: point.x,
                    y: point.y,
                    z: point.z,
                })
                .collect()
        })
        .collect()
    } else {
        vec![points]
    };
    let (width, height) = (lightmap.width, lightmap.height);
    let decoupled = matches!(lightmap.projection, LightmapProjection::Decoupled { .. });
    let mut vertices: Vec<MaterialVertex> = Vec::new();
    let mut indices: Vec<i64> = Vec::new();
    for polygon in &polygons {
        let first = vertices.len();
        for position in polygon {
            let uv = texture(*position);
            vertices.push(MaterialVertex {
                position: *position,
                normal: plane.normal,
                tex_coord: if warp {
                    uv
                } else {
                    Vec2f64 {
                        x: uv.x / image_size.x,
                        y: uv.y / image_size.y,
                    }
                },
                lightmap_coord: lightmap_atlas_coordinates(
                    *position,
                    &lightmap.projection,
                    Vec2f64 { x: 0.0, y: 0.0 },
                    width,
                    height,
                ),
                color: Vec4f64 {
                    x: 255.0,
                    y: 255.0,
                    z: 255.0,
                    w: 255.0,
                },
            });
        }
        for index in 2..polygon.len() {
            indices.extend([
                first as i64,
                (first + index - 1) as i64,
                (first + index) as i64,
            ]);
        }
    }
    Ok(PreparedBrushFace {
        geometry: MaterialGeometry { vertices, indices },
        plane,
        lightmap,
        decoupled,
    })
}

/// A 3D decal vertex with interpolated texture coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecalVertex {
    pub position: Vec3,
    pub tex_coord: [f32; 2],
}

/// Clip a decal polygon against a list of inward-facing bounding planes
/// `(normal, dist)` keeping points with `dot(p, normal) >= dist - epsilon`,
/// matching Q3 `tr_marks.c` (`R_ChopPolyBehindPlane`) while linearly
/// interpolating texture coordinates along every clipped edge.
pub fn clip_decal_polygon_planes(
    decal_poly: &[DecalVertex],
    planes: &[(Vec3, f32)],
    epsilon: f32,
) -> Vec<DecalVertex> {
    if decal_poly.len() < 3 {
        return Vec::new();
    }
    const MAX_CLIP_VERTS: usize = 64;
    let eps = if epsilon.is_finite() && epsilon >= 0.0 {
        epsilon
    } else {
        0.01
    };
    let mut current: Vec<DecalVertex> = decal_poly.to_vec();
    let mut next_poly: Vec<DecalVertex> = Vec::with_capacity(current.len() + 4);
    let mut dists: Vec<f32> = Vec::with_capacity(current.len() + 4);
    let mut sides: Vec<i8> = Vec::with_capacity(current.len() + 4);

    for &(normal, dist) in planes {
        let count = current.len();
        if !(3..MAX_CLIP_VERTS - 2).contains(&count) {
            return Vec::new();
        }
        dists.clear();
        sides.clear();
        let mut front_count = 0usize;
        let mut back_count = 0usize;
        for v in &current {
            let d =
                v.position.x * normal.x + v.position.y * normal.y + v.position.z * normal.z - dist;
            dists.push(d);
            if d > eps {
                sides.push(1);
                front_count += 1;
            } else if d < -eps {
                sides.push(-1);
                back_count += 1;
            } else {
                sides.push(0);
            }
        }
        if front_count == 0 {
            return Vec::new();
        }
        if back_count == 0 {
            continue;
        }
        next_poly.clear();
        for i in 0..count {
            let p1 = current[i];
            let s1 = sides[i];
            if s1 >= 0 {
                next_poly.push(p1);
            }
            if s1 == 0 {
                continue;
            }
            let j = (i + 1) % count;
            let s2 = sides[j];
            if s2 == 0 || s2 == s1 {
                continue;
            }
            let p2 = current[j];
            let denom = dists[i] - dists[j];
            let frac = if denom.abs() <= 1e-12 {
                0.0
            } else {
                (dists[i] / denom).clamp(0.0, 1.0)
            };
            next_poly.push(DecalVertex {
                position: Vec3 {
                    x: p1.position.x + frac * (p2.position.x - p1.position.x),
                    y: p1.position.y + frac * (p2.position.y - p1.position.y),
                    z: p1.position.z + frac * (p2.position.z - p1.position.z),
                },
                tex_coord: [
                    p1.tex_coord[0] + frac * (p2.tex_coord[0] - p1.tex_coord[0]),
                    p1.tex_coord[1] + frac * (p2.tex_coord[1] - p1.tex_coord[1]),
                ],
            });
        }
        std::mem::swap(&mut current, &mut next_poly);
    }

    if current.len() < 3 {
        Vec::new()
    } else {
        current
    }
}

/// Clip a decal polygon (e.g., an impact quad) against a target BSP face's
/// convex polygon boundary (`R_MarkFragments` / `R_ChopPolyBehindPlane`) so
/// impact decals never overhang wall corners.
///
/// Works identically regardless of whether `face_poly` is CW- or CCW-wound.
pub fn clip_decal_polygon(
    decal_poly: &[DecalVertex],
    face_poly: &[Vec3],
    face_normal: Vec3,
) -> Vec<DecalVertex> {
    if decal_poly.len() < 3 || face_poly.len() < 3 {
        return Vec::new();
    }
    let inv_n = 1.0 / (face_poly.len() as f32);
    let mut center = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    for p in face_poly {
        center.x += p.x * inv_n;
        center.y += p.y * inv_n;
        center.z += p.z * inv_n;
    }
    let mut planes: Vec<(Vec3, f32)> = Vec::with_capacity(face_poly.len());
    for i in 0..face_poly.len() {
        let a = face_poly[i];
        let b = face_poly[(i + 1) % face_poly.len()];
        let edge = Vec3 {
            x: b.x - a.x,
            y: b.y - a.y,
            z: b.z - a.z,
        };
        let mut normal = Vec3 {
            x: face_normal.y * edge.z - face_normal.z * edge.y,
            y: face_normal.z * edge.x - face_normal.x * edge.z,
            z: face_normal.x * edge.y - face_normal.y * edge.x,
        };
        let len = (normal.x * normal.x + normal.y * normal.y + normal.z * normal.z).sqrt();
        if len < 1e-6 {
            continue;
        }
        normal.x /= len;
        normal.y /= len;
        normal.z /= len;
        // Orient the edge plane inward toward the target face centroid so both
        // CW (Q1/Q2) and CCW (Q3) face windings clip cleanly.
        let to_center =
            (center.x - a.x) * normal.x + (center.y - a.y) * normal.y + (center.z - a.z) * normal.z;
        if to_center < 0.0 {
            normal.x = -normal.x;
            normal.y = -normal.y;
            normal.z = -normal.z;
        }
        let dist = a.x * normal.x + a.y * normal.y + a.z * normal.z;
        planes.push((normal, dist));
    }
    clip_decal_polygon_planes(decal_poly, &planes, 0.01)
}
