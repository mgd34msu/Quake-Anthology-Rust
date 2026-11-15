// SPDX-License-Identifier: GPL-2.0-or-later
//! Sky polygon projection, cube subdivision and spherical cloud coordinates.
//! Port of `src/materials/sky.ts` (renderer/tr_sky.c).

use crate::materials::geometry::{MaterialGeometry, MaterialVertex};
use crate::vmath::{Vec2f64, Vec3f64, Vec4f64};

/// `SkyFace` in `materials/sky.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SkyFace {
    pub face: i64,
    /// `DeformGeometry` in `materials/deform.ts`; structurally `MaterialGeometry`.
    pub geometry: MaterialGeometry,
    pub strips: Vec<Vec<i64>>,
}

/// `SkyGeometry` in `materials/sky.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SkyGeometry {
    pub r#box: Vec<SkyFace>,
    /// `DeformGeometry` in `materials/deform.ts`; structurally `MaterialGeometry`.
    pub clouds: MaterialGeometry,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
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

/// Face order follows sky_texorder, including the source's bk/lf permutation.
pub const SKY_FACE_SUFFIXES: [&str; 6] = ["rt", "lf", "bk", "ft", "up", "dn"];

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

fn at<T: Clone>(items: &[T], index: i64) -> T {
    match items.get(index as usize) {
        Some(value) => value.clone(),
        None => panic!("sky index {index} outside {}", items.len()),
    }
}

fn add3(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(a.x + b.x),
        y: fround(a.y + b.y),
        z: fround(a.z + b.z),
    }
}

fn sub3(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(a.x - b.x),
        y: fround(a.y - b.y),
        z: fround(a.z - b.z),
    }
}

fn scale3(value: Vec3f64, scale: f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(value.x * scale),
        y: fround(value.y * scale),
        z: fround(value.z * scale),
    }
}

fn dot3(a: Vec3f64, b: Vec3f64) -> f64 {
    fround(fround(fround(a.x * b.x) + fround(a.y * b.y)) + fround(a.z * b.z))
}

fn length3(value: Vec3f64) -> f64 {
    fround(dot3(value, value).sqrt())
}

fn normalize3(value: Vec3f64) -> Vec3f64 {
    let length = length3(value);
    if length == 0.0 {
        return Vec3f64 {
            x: fround(value.x),
            y: fround(value.y),
            z: fround(value.z),
        };
    }
    scale3(value, fround(1.0 / length))
}

pub fn sky_vector(face: i64, s: f64, t: f64, size: f64) -> Vec3f64 {
    let size = fround(size);
    let horizontal = fround(fround(s) * size);
    let vertical = fround(fround(t) * size);
    match face {
        0 => Vec3f64 {
            x: size,
            y: -horizontal,
            z: vertical,
        },
        1 => Vec3f64 {
            x: -size,
            y: horizontal,
            z: vertical,
        },
        2 => Vec3f64 {
            x: horizontal,
            y: size,
            z: vertical,
        },
        3 => Vec3f64 {
            x: -horizontal,
            y: -size,
            z: vertical,
        },
        4 => Vec3f64 {
            x: -vertical,
            y: -horizontal,
            z: size,
        },
        5 => Vec3f64 {
            x: vertical,
            y: -horizontal,
            z: -size,
        },
        _ => panic!("sky face must be 0..5"),
    }
}

fn project_polygon(points: &[Vec3f64], bounds: &mut [FaceBounds]) {
    let mut sum = Vec3f64::default();
    for point in points {
        sum = add3(sum, *point);
    }
    let x = sum.x.abs();
    let y = sum.y.abs();
    let z = sum.z.abs();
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
    let range = &mut bounds[face as usize];
    for point in points {
        let (divisor, mut s, mut t) = match face {
            0 => (point.x, -point.y, point.z),
            1 => (-point.x, point.y, point.z),
            2 => (point.y, point.x, point.z),
            3 => (-point.y, -point.x, point.z),
            4 => (point.z, -point.y, -point.x),
            5 => (-point.z, -point.y, point.x),
            _ => panic!("invalid sky projection face"),
        };
        if divisor < 0.001 {
            continue;
        }
        s = fround(s / divisor);
        t = fround(t / divisor);
        range.min_s = range.min_s.min(s);
        range.min_t = range.min_t.min(t);
        range.max_s = range.max_s.max(s);
        range.max_t = range.max_t.max(t);
    }
}

fn clip_polygon(points: &[Vec3f64], stage: i64, bounds: &mut [FaceBounds]) {
    if points.len() > 62 {
        panic!("sky polygon exceeds source clip vertex limit");
    }
    if stage == 6 {
        project_polygon(points, bounds);
        return;
    }
    let normal = at(&CLIP_PLANES, stage);
    let distances: Vec<f64> = points.iter().map(|point| dot3(*point, normal)).collect();
    let threshold = fround(0.1);
    let sides: Vec<i64> = distances
        .iter()
        .map(|distance| {
            if *distance > threshold {
                1
            } else if *distance < -threshold {
                -1
            } else {
                0
            }
        })
        .collect();
    if !sides.contains(&1) || !sides.contains(&-1) {
        clip_polygon(points, stage + 1, bounds);
        return;
    }
    let mut front: Vec<Vec3f64> = Vec::new();
    let mut back: Vec<Vec3f64> = Vec::new();
    for i in 0..points.len() {
        let point = at(points, i as i64);
        let next = ((i + 1) % points.len()) as i64;
        let side = at(&sides, i as i64);
        let next_side = at(&sides, next);
        if side >= 0 {
            front.push(point);
        }
        if side <= 0 {
            back.push(point);
        }
        if side == 0 || next_side == 0 || next_side == side {
            continue;
        }
        let distance = distances[i];
        let fraction = fround(distance / fround(distance - distances[next as usize]));
        let intersection = add3(point, scale3(sub3(at(points, next), point), fraction));
        front.push(intersection);
        back.push(intersection);
    }
    clip_polygon(&front, stage + 1, bounds);
    clip_polygon(&back, stage + 1, bounds);
}

pub fn cloud_tex_coord(face: i64, s: f64, t: f64, height: f64) -> Vec2f64 {
    let height = fround(height);
    if !height.is_finite() {
        panic!("sky cloud height must be finite float32");
    }
    let direction = sky_vector(face, s, t, 1024.0 / 1.75);
    let radius = 4096.0f64;
    let xx = fround(direction.x * direction.x);
    let yy = fround(direction.y * direction.y);
    let zz = fround(direction.z * direction.z);
    let hh = fround(height * height);
    // R_InitSkyTexCoords evaluates this float sum before promotion into sqrt(double).
    let mut discriminant = fround(zz * fround(radius * radius));
    discriminant = fround(discriminant + fround(fround(fround(2.0 * xx) * radius) * height));
    discriminant = fround(discriminant + fround(xx * hh));
    discriminant = fround(discriminant + fround(fround(fround(2.0 * yy) * radius) * height));
    discriminant = fround(discriminant + fround(yy * hh));
    discriminant = fround(discriminant + fround(fround(fround(2.0 * zz) * radius) * height));
    discriminant = fround(discriminant + fround(zz * hh));
    let inverse = fround(1.0 / fround(2.0 * dot3(direction, direction)));
    let p =
        fround(inverse * (fround(fround(-2.0 * direction.z) * radius) + 2.0 * discriminant.sqrt()));
    let intersection = normalize3(Vec3f64 {
        x: fround(direction.x * p),
        y: fround(direction.y * p),
        z: fround(fround(direction.z * p) + radius),
    });
    // Q_acos does not clamp its input; negative cloud heights can leave NaN coordinates.
    Vec2f64 {
        x: fround(intersection.x.acos()),
        y: fround(intersection.y.acos()),
    }
}

/// Renderer-global source cloud table; every parsed skyParms height overwrites it.
#[derive(Clone, Debug)]
pub struct SkyBuilder {
    cloud_coords: Vec<Vec<Vec2f64>>,
    bounds: Vec<FaceBounds>,
}

impl Default for SkyBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl SkyBuilder {
    pub fn new() -> SkyBuilder {
        SkyBuilder {
            cloud_coords: vec![vec![Vec2f64::default(); 81]; 6],
            bounds: Vec::new(),
        }
    }

    pub fn initialize_cloud_coordinates(&mut self, height: f64) {
        if !fround(height).is_finite() {
            panic!("sky cloud height must be finite float32");
        }
        // The source leaves NaN here as a visual glitch; texture coordinates must stay finite for upload.
        let finite = |value: f64| if value.is_finite() { value } else { 0.0 };
        self.cloud_coords = (0..6)
            .map(|face| {
                (0..81)
                    .map(|index| {
                        let coordinate = cloud_tex_coord(
                            face as i64,
                            ((index as f64 % 9.0) - 4.0) / 4.0,
                            ((index as f64 / 9.0).floor() - 4.0) / 4.0,
                            height,
                        );
                        Vec2f64 {
                            x: finite(coordinate.x),
                            y: finite(coordinate.y),
                        }
                    })
                    .collect()
            })
            .collect();
    }

    pub fn clip(&mut self, meshes: &[MaterialGeometry], origin: Vec3f64) {
        let bounds: Vec<FaceBounds> = (0..6)
            .map(|_| FaceBounds {
                min_s: 9999.0,
                min_t: 9999.0,
                max_s: -9999.0,
                max_t: -9999.0,
            })
            .collect();
        self.bounds = bounds;
        for mesh in meshes {
            let mut index = 0i64;
            while index < mesh.indices.len() as i64 {
                let points: Vec<Vec3f64> = [0, 1, 2]
                    .iter()
                    .map(|offset| {
                        let vertex = at(&mesh.vertices, at(&mesh.indices, index + offset));
                        sub3(vertex.position, origin)
                    })
                    .collect();
                clip_polygon(&points, 0, &mut self.bounds);
                index += 3;
            }
        }
    }

    pub fn build(&self, origin: Vec3f64, far: f64) -> SkyGeometry {
        let mut box_faces: Vec<SkyFace> = Vec::new();
        let mut cloud_vertices: Vec<MaterialVertex> = Vec::new();
        let mut cloud_indices: Vec<i64> = Vec::new();
        for (face, bounds_for_face) in self.bounds.iter().enumerate() {
            let clamp = |value: f64| value.max(-4.0).min(4.0);
            let raw_min_s = (bounds_for_face.min_s * 4.0).floor();
            let raw_min_t = (bounds_for_face.min_t * 4.0).floor();
            let raw_max_s = (bounds_for_face.max_s * 4.0).ceil();
            let raw_max_t = (bounds_for_face.max_t * 4.0).ceil();
            if raw_min_s >= raw_max_s || raw_min_t >= raw_max_t {
                continue;
            }
            let min_s = clamp(raw_min_s);
            let min_t = clamp(raw_min_t);
            let max_s = clamp(raw_max_s);
            let max_t = clamp(raw_max_t);
            let mut vertices: Vec<MaterialVertex> = Vec::new();
            let mut indices: Vec<i64> = Vec::new();
            let width = (max_s - min_s + 1.0) as i64;
            let mut t = min_t;
            while t <= max_t {
                let mut s = min_s;
                while s <= max_s {
                    let direction = sky_vector(face as i64, s / 4.0, t / 4.0, far / 1.75);
                    let position = add3(direction, origin);
                    vertices.push(MaterialVertex {
                        position,
                        normal: normalize3(scale3(direction, -1.0)),
                        tex_coord: Vec2f64 {
                            x: (s / 4.0 + 1.0) / 2.0,
                            y: 1.0 - (t / 4.0 + 1.0) / 2.0,
                        },
                        lightmap_coord: Vec2f64::default(),
                        color: Vec4f64 {
                            x: 255.0,
                            y: 255.0,
                            z: 255.0,
                            w: 255.0,
                        },
                    });
                    s += 1.0;
                }
                t += 1.0;
            }
            let mut strips: Vec<Vec<i64>> = Vec::new();
            let mut t = 0i64;
            while t < (max_t - min_t) as i64 {
                let mut strip: Vec<i64> = Vec::new();
                let mut s = 0i64;
                while s < width {
                    strip.push(s + t * width);
                    strip.push(s + (t + 1) * width);
                    s += 1;
                }
                strips.push(strip);
                let mut s = 0i64;
                while s < (max_s - min_s) as i64 {
                    let index = s + t * width;
                    indices.extend([
                        index,
                        index + width,
                        index + 1,
                        index + width,
                        index + width + 1,
                        index + 1,
                    ]);
                    s += 1;
                }
                t += 1;
            }
            box_faces.push(SkyFace {
                face: face as i64,
                geometry: MaterialGeometry {
                    vertices: vertices.clone(),
                    indices: indices.clone(),
                },
                strips,
            });
            if face == 5 {
                continue;
            }
            let cloud_start = cloud_vertices.len() as i64;
            let mut t = min_t;
            while t <= max_t {
                let mut s = min_s;
                while s <= max_s {
                    let vertex = at(&vertices, (s - min_s + (t - min_t) * width as f64) as i64);
                    let tex_coord = at(
                        &at(&self.cloud_coords, face as i64),
                        (s + 4.0 + (t + 4.0) * 9.0) as i64,
                    );
                    cloud_vertices.push(MaterialVertex {
                        tex_coord,
                        ..vertex
                    });
                    s += 1.0;
                }
                t += 1.0;
            }
            for index in &indices {
                cloud_indices.push(cloud_start + index);
            }
        }
        SkyGeometry {
            r#box: box_faces,
            clouds: MaterialGeometry {
                vertices: cloud_vertices,
                indices: cloud_indices,
            },
        }
    }
}

#[cfg(test)]
mod tests;
