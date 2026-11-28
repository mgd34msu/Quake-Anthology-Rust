// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 sky clipping and face strips.
//! Port of `src/render/scene/q2-sky.ts` (gl_warp.c ClipSkyPolygon,
//! MakeSkyVec and R_DrawSkyBox).

use crate::materials::geometry::MaterialGeometry;
use crate::materials::sky::sky_vector;
use crate::submissions::{RenderOperation, RendererImage, SkyStripVertex};
use crate::vmath::Vec3f64;
use quake_contracts::math::{Vec3, Vec4};
use quake_core::math::{dot3, normalize3_or_zero, rotate_point_around_vector};

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

/// `Q2SkyView` in `render/scene/q2-sky.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SkyView {
    /// Faces in SKY_FACE_SUFFIXES order: rt, lf, bk, ft, up, dn.
    pub images: Vec<RendererImage>,
    pub rotation: f64,
    pub auto_rotate: bool,
    pub axis: Vec3f64,
}

#[derive(Clone, Copy, Debug, Default)]
struct FaceBounds {
    min_s: f64,
    min_t: f64,
    max_s: f64,
    max_t: f64,
}

const CLIP_PLANES: [Vec3f64; 6] = [
    Vec3f64 {
        x: 1.0,
        y: 1.0,
        z: 0.0,
    },
    Vec3f64 {
        x: 1.0,
        y: -1.0,
        z: 0.0,
    },
    Vec3f64 {
        x: 0.0,
        y: -1.0,
        z: 1.0,
    },
    Vec3f64 {
        x: 0.0,
        y: 1.0,
        z: 1.0,
    },
    Vec3f64 {
        x: 1.0,
        y: 0.0,
        z: 1.0,
    },
    Vec3f64 {
        x: -1.0,
        y: 0.0,
        z: 1.0,
    },
];

fn at<T: Clone>(values: &[T], index: usize) -> Result<T, String> {
    match values.get(index) {
        Some(value) => Ok(value.clone()),
        None => Err(format!("Q2 sky index {index} outside {}", values.len())),
    }
}

fn project_polygon(points: &[Vec3f64], bounds: &mut [FaceBounds; 6]) -> Result<(), String> {
    let mut sum = Vec3f64::default();
    for point in points {
        sum = add3_f64(sum, *point);
    }
    let (x, y, z) = (sum.x.abs(), sum.y.abs(), sum.z.abs());
    let face = if x > y && x > z {
        if sum.x < 0.0 {
            1
        } else {
            0
        }
    } else if y > z && y > x {
        if sum.y < 0.0 {
            3
        } else {
            2
        }
    } else if sum.z < 0.0 {
        5
    } else {
        4
    };
    let range = &mut bounds[face];
    for point in points {
        let (divisor, mut s, mut t) = match face {
            0 => (point.x, -point.y, point.z),
            1 => (-point.x, point.y, point.z),
            2 => (point.y, point.x, point.z),
            3 => (-point.y, -point.x, point.z),
            4 => (point.z, -point.y, -point.x),
            5 => (-point.z, -point.y, point.x),
            _ => return Err("Invalid Q2 sky face".to_string()),
        };
        if divisor < 0.001 {
            continue;
        }
        s = fround(s / divisor);
        t = fround(t / divisor);
        if s < range.min_s {
            range.min_s = s;
        }
        if t < range.min_t {
            range.min_t = t;
        }
        if s > range.max_s {
            range.max_s = s;
        }
        if t > range.max_t {
            range.max_t = t;
        }
    }
    Ok(())
}

fn clip_polygon(
    points: &[Vec3f64],
    stage: usize,
    bounds: &mut [FaceBounds; 6],
) -> Result<(), String> {
    if points.len() > 62 {
        return Err("Q2 sky polygon exceeds MAX_CLIP_VERTS".to_string());
    }
    if stage == 6 {
        return project_polygon(points, bounds);
    }
    let normal = at(&CLIP_PLANES, stage)?;
    let distances: Vec<f64> = points
        .iter()
        .map(|point| dot3_f64(*point, normal))
        .collect();
    let sides: Vec<i32> = distances
        .iter()
        .map(|distance| {
            if *distance > 0.1 {
                1
            } else if *distance < -0.1 {
                -1
            } else {
                0
            }
        })
        .collect();
    if !sides.contains(&1) || !sides.contains(&-1) {
        return clip_polygon(points, stage + 1, bounds);
    }
    let mut front: Vec<Vec3f64> = Vec::new();
    let mut back: Vec<Vec3f64> = Vec::new();
    for index in 0..points.len() {
        let point = at(points, index)?;
        let next = (index + 1) % points.len();
        let side = at(&sides, index)?;
        let next_side = at(&sides, next)?;
        if side >= 0 {
            front.push(point);
        }
        if side <= 0 {
            back.push(point);
        }
        if side == 0 || next_side == 0 || side == next_side {
            continue;
        }
        let distance = at(&distances, index)?;
        let fraction = fround(distance / fround(distance - at(&distances, next)?));
        let intersection = add3_f64(
            point,
            scale3_f64(sub3_f64(at(points, next)?, point), fraction),
        );
        front.push(intersection);
        back.push(intersection);
    }
    clip_polygon(&front, stage + 1, bounds)?;
    clip_polygon(&back, stage + 1, bounds)
}

fn add3_f64(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(a.x + b.x),
        y: fround(a.y + b.y),
        z: fround(a.z + b.z),
    }
}

fn sub3_f64(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(a.x - b.x),
        y: fround(a.y - b.y),
        z: fround(a.z - b.z),
    }
}

fn scale3_f64(value: Vec3f64, scale: f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(value.x * scale),
        y: fround(value.y * scale),
        z: fround(value.z * scale),
    }
}

fn dot3_f64(a: Vec3f64, b: Vec3f64) -> f64 {
    fround(a.x * b.x) + fround(a.y * b.y) + fround(a.z * b.z)
}

fn narrow(value: Vec3f64) -> Vec3 {
    Vec3 {
        x: value.x as f32,
        y: value.y as f32,
        z: value.z as f32,
    }
}

/// Accumulates Q2 skybox face bounds across all visible sky faces in a frame
/// (`R_ClearSkyBox` / `R_AddSkySurface` / `R_DrawSkyBox`), emitting a single
/// batched skybox pass instead of per-face skybox draws.
#[derive(Clone, Debug)]
pub struct Q2SkyAccumulator {
    bounds: [FaceBounds; 6],
    has_geometry: bool,
}

impl Default for Q2SkyAccumulator {
    fn default() -> Self {
        Self::new()
    }
}

impl Q2SkyAccumulator {
    pub fn new() -> Self {
        Self {
            bounds: [FaceBounds {
                min_s: 9999.0,
                min_t: 9999.0,
                max_s: -9999.0,
                max_t: -9999.0,
            }; 6],
            has_geometry: false,
        }
    }

    pub fn is_empty(&self) -> bool {
        !self.has_geometry
    }

    pub fn add_geometry(
        &mut self,
        geometry: &MaterialGeometry,
        origin: Vec3f64,
    ) -> Result<(), String> {
        let mut index = 0usize;
        while index + 2 < geometry.indices.len() {
            let v0 = at(&geometry.vertices, at(&geometry.indices, index)? as usize)?;
            let v1 = at(
                &geometry.vertices,
                at(&geometry.indices, index + 1)? as usize,
            )?;
            let v2 = at(
                &geometry.vertices,
                at(&geometry.indices, index + 2)? as usize,
            )?;
            let triangle = [
                sub3_f64(v0.position, origin),
                sub3_f64(v1.position, origin),
                sub3_f64(v2.position, origin),
            ];
            clip_polygon(&triangle, 0, &mut self.bounds)?;
            self.has_geometry = true;
            index += 3;
        }
        Ok(())
    }

    pub fn finish(
        &self,
        origin: Vec3f64,
        sky: &Q2SkyView,
        seconds: f64,
        project: &dyn Fn(Vec3f64) -> Vec4,
    ) -> Result<Vec<RenderOperation>, String> {
        if sky.images.len() != 6 {
            return Err("Q2 sky requires six registered images".to_string());
        }
        let visible = |range: &FaceBounds| range.min_s < range.max_s && range.min_t < range.max_t;
        if !self.bounds.iter().any(visible) {
            return Ok(Vec::new());
        }
        let angle = if sky.auto_rotate {
            seconds * sky.rotation
        } else {
            sky.rotation
        };
        let axis = normalize3_or_zero(narrow(sky.axis));
        let rotate = angle != 0.0 && dot3(axis, axis) != 0.0_f32;
        let seam: f64 = if sky.rotation != 0.0 {
            1.0 / 256.0
        } else {
            1.0 / 512.0
        };
        let coordinate = |value: f64| -> f64 { seam.max((1.0 - seam).min((value + 1.0) * 0.5)) };
        let mut operations: Vec<RenderOperation> = Vec::new();
        for (face, clipped) in self.bounds.iter().enumerate() {
            let range = if sky.rotation != 0.0 {
                FaceBounds {
                    min_s: -1.0,
                    min_t: -1.0,
                    max_s: 1.0,
                    max_t: 1.0,
                }
            } else {
                *clipped
            };
            if !visible(&range) {
                continue;
            }
            let vertex = |s: f64, t: f64| -> SkyStripVertex {
                let point = sky_vector(face as i64, s, t, 2300.0);
                let direction = if rotate {
                    let rotated = rotate_point_around_vector(axis, narrow(point), angle as f32);
                    Vec3f64 {
                        x: fround(f64::from(rotated.x)),
                        y: fround(f64::from(rotated.y)),
                        z: fround(f64::from(rotated.z)),
                    }
                } else {
                    point
                };
                SkyStripVertex {
                    position: project(add3_f64(origin, direction)),
                    tex_coord: quake_contracts::math::Vec2 {
                        x: coordinate(s) as f32,
                        y: (1.0 - coordinate(t)) as f32,
                    },
                }
            };
            operations.push(RenderOperation::SkySide {
                image: at(&sky.images, face)?,
                color: quake_contracts::math::Vec4 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                    w: 1.0,
                },
                strips: vec![vec![
                    vertex(range.min_s, range.min_t),
                    vertex(range.min_s, range.max_t),
                    vertex(range.max_s, range.min_t),
                    vertex(range.max_s, range.max_t),
                ]],
            });
        }
        Ok(operations)
    }
}

/// `q2SkySides` in `render/scene/q2-sky.ts`.
pub fn q2_sky_sides(
    geometry: &MaterialGeometry,
    origin: Vec3f64,
    sky: &Q2SkyView,
    seconds: f64,
    project: &dyn Fn(Vec3f64) -> Vec4,
) -> Result<Vec<RenderOperation>, String> {
    if sky.images.len() != 6 {
        return Err("Q2 sky requires six registered images".to_string());
    }
    let mut accumulator = Q2SkyAccumulator::new();
    accumulator.add_geometry(geometry, origin)?;
    accumulator.finish(origin, sky, seconds, project)
}
