// SPDX-License-Identifier: GPL-2.0-or-later
//! Geometry deformations and noise (port of `src/materials/deform.ts`).
//!
//! Vertices carry f32 components per the workspace contracts; the
//! deformation math runs in f64 with `fround` at the same points the
//! TS port rounds, mirroring the original C float pipeline.

use crate::materials::geometry::{MaterialDeformState, MaterialGeometry, MaterialVertex};
use crate::materials::material::{evaluate_waveform, VertexDeformation, WaveKind, Waveform};
use crate::vmath::{Vec2f64, Vec3f64};
use quake_core::renderer_math::renderer_sine;

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

/// `DeformGeometry` in `materials/deform.ts` (identical shape to `MaterialGeometry`).
pub type DeformGeometry = MaterialGeometry;

/// `DeformView` in `materials/deform.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DeformView {
    pub axis: Axis,
    pub mirror: bool,
    pub entity_axis: Option<Axis>,
    pub non_normalized_axis: Option<Vec3f64>,
}

/// `ProjectionShadowContext` in `materials/deform.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectionShadowContext {
    pub axis: Axis,
    pub origin: Vec3f64,
    pub shadow_plane: f64,
    pub light_dir: Vec3f64,
}

/// `Axis` in `contracts/math.ts` (f64 flavor for deformation math).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Axis {
    pub forward: Vec3f64,
    pub left: Vec3f64,
    pub up: Vec3f64,
}

impl Axis {
    fn axis_component(&self, row: usize) -> Vec3f64 {
        match row {
            0 => self.forward,
            1 => self.left,
            _ => self.up,
        }
    }
}

fn position3(vertex: &MaterialVertex) -> Vec3f64 {
    vertex.position
}

fn normal3(vertex: &MaterialVertex) -> Vec3f64 {
    vertex.normal
}

fn set_position(vertex: &mut MaterialVertex, position: Vec3f64) {
    vertex.position = position;
}

fn set_normal(vertex: &mut MaterialVertex, normal: Vec3f64) {
    vertex.normal = normal;
}

// Vector helpers mirror `core/math.ts`: each operation stores through
// `vec3()`, rounding every component to f32.
fn dot3(a: Vec3f64, b: Vec3f64) -> f64 {
    fround(fround(fround(a.x * b.x) + fround(a.y * b.y)) + fround(a.z * b.z))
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

fn cross3(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(fround(a.y * b.z) - fround(a.z * b.y)),
        y: fround(fround(a.z * b.x) - fround(a.x * b.z)),
        z: fround(fround(a.x * b.y) - fround(a.y * b.x)),
    }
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

fn normalize_fast3(value: Vec3f64) -> Vec3f64 {
    let length = quake_core::renderer_math::inverse_sqrt32(dot3(value, value) as f32) as f64;
    scale3(value, length)
}

fn at<T>(items: &[T], index: usize) -> T
where
    T: Clone,
{
    items
        .get(index)
        .cloned()
        .unwrap_or_else(|| panic!("deformation index {index} outside {}", items.len()))
}

/// `projectionShadowGeometry` in `materials/deform.ts`.
/// RB_ProjectionShadowDeform operates in the retained entity's local coordinates.
fn projection_shadow_geometry(
    mesh: &MaterialGeometry,
    context: &ProjectionShadowContext,
) -> MaterialGeometry {
    let ground = Vec3f64 {
        x: context.axis.axis_component(0).z,
        y: context.axis.axis_component(1).z,
        z: context.axis.axis_component(2).z,
    };
    let ground_dist = fround(context.origin.z - context.shadow_plane);
    let mut light_dir = context.light_dir;
    let mut d = dot3(light_dir, ground);
    if d < 0.5 {
        // The source macro's 0.5 literal promotes this adjustment to double before storage.
        // TS `vec3()` rounds each component to f32.
        light_dir = Vec3f64 {
            x: fround(light_dir.x + ground.x * (0.5 - d)),
            y: fround(light_dir.y + ground.y * (0.5 - d)),
            z: fround(light_dir.z + ground.z * (0.5 - d)),
        };
        d = dot3(light_dir, ground);
    }
    let light = scale3(light_dir, fround(1.0 / d));
    MaterialGeometry {
        indices: mesh.indices.clone(),
        vertices: mesh
            .vertices
            .iter()
            .map(|vertex| {
                let mut result = vertex.clone();
                let height = fround(dot3(position3(vertex), ground) + ground_dist);
                set_position(&mut result, sub3(position3(vertex), scale3(light, height)));
                result
            })
            .collect(),
    }
}

fn local_direction(direction: Vec3f64, view: &DeformView) -> Vec3f64 {
    match &view.entity_axis {
        None => direction,
        Some(entity_axis) => Vec3f64 {
            x: dot3(direction, entity_axis.axis_component(0)),
            y: dot3(direction, entity_axis.axis_component(1)),
            z: dot3(direction, entity_axis.axis_component(2)),
        },
    }
}

/** Linux rand() sequence: x^31+x^3+1 additive recurrence, Park-Miller initialization. */
fn linux_random(seed: i64) -> Vec<i64> {
    let mut state: Vec<i64> = vec![if seed == 0 { 1 } else { seed }];
    for index in 1..31 {
        state.push((16807 * state[index - 1]) % 2147483647);
    }
    let mut front = 3usize;
    let mut rear = 0usize;
    let mut next = |state: &mut Vec<i64>| -> i64 {
        let value = (state[front] + state[rear]) as u32 as i64;
        state[front] = value;
        front = (front + 1) % 31;
        rear = (rear + 1) % 31;
        value >> 1
    };
    for _ in 0..310 {
        next(&mut state);
    }
    state
}

/// `RendererNoise` in `materials/deform.ts`.
/// R_NoiseInit uses the Linux source target's srand(1001), with immutable tables per world.
pub struct RendererNoise {
    values: Vec<f64>,
    permutation: Vec<i64>,
}

impl Default for RendererNoise {
    fn default() -> Self {
        Self::new()
    }
}

impl RendererNoise {
    pub fn new() -> RendererNoise {
        RendererNoise::with_seed(1001)
    }

    pub fn with_seed(seed: i64) -> RendererNoise {
        let mut state = linux_random(seed);
        let mut front = 3usize;
        let mut rear = 0usize;
        let mut next = |state: &mut Vec<i64>| -> i64 {
            let value = (state[front] + state[rear]) as u32 as i64;
            state[front] = value;
            front = (front + 1) % 31;
            rear = (rear + 1) % 31;
            value >> 1
        };
        let mut values = Vec::with_capacity(256);
        let mut permutation = Vec::with_capacity(256);
        for _ in 0..256 {
            let raw = next(&mut state);
            let value = fround(fround(raw as f64) / fround(2147483647.0));
            values.push(fround(value * 2.0 - 1.0));
            let raw = next(&mut state);
            permutation.push(
                (fround(fround(fround(raw as f64) / fround(2147483647.0)) * 255.0).trunc() as i64)
                    & 255,
            );
        }
        RendererNoise {
            values,
            permutation,
        }
    }

    /// `sample` in `materials/deform.ts`.
    pub fn sample(&self, x: f64, y: f64, z: f64, time: f64) -> f64 {
        let ix = x.floor() as i64;
        let iy = y.floor() as i64;
        let iz = z.floor() as i64;
        let it = time.floor() as i64;
        let fx = fround(x - ix as f64);
        let fy = fround(y - iy as f64);
        let fz = fround(z - iz as f64);
        let ft = fround(time - it as f64);
        let perm = |index: i64| self.permutation[(index & 255) as usize];
        let lattice = |dx: i64, dy: i64, dz: i64, dt: i64| -> f64 {
            self.values[perm(ix + dx + perm(iy + dy + perm(iz + dz + perm(it + dt)))) as usize]
        };
        let lerp = |a: f64, b: f64, amount: f64| -> f64 {
            fround(fround(a * fround(1.0 - amount)) + fround(b * amount))
        };
        let plane = |dz: i64, dt: i64| -> f64 {
            lerp(
                lerp(lattice(0, 0, dz, dt), lattice(1, 0, dz, dt), fx),
                lerp(lattice(0, 1, dz, dt), lattice(1, 1, dz, dt), fx),
                fy,
            )
        };
        lerp(
            lerp(plane(0, 0), plane(1, 0), fz),
            lerp(plane(0, 1), plane(1, 1), fz),
            ft,
        )
    }
}

fn sprite_geometry(mesh: &MaterialGeometry, view: &DeformView) -> MaterialGeometry {
    // tr_shade_calc.c only warns about an odd vertex or index count and then processes whole quads; a trailing partial quad is dropped.
    let mut vertices: Vec<MaterialVertex> = Vec::new();
    let mut indices: Vec<i64> = Vec::new();
    let quad_vertices = mesh.vertices.len() - (mesh.vertices.len() % 4);
    let left_dir = local_direction(view.axis.axis_component(1), view);
    let up_dir = local_direction(view.axis.axis_component(2), view);
    let mut axis_scale = 1.0;
    if let Some(non_normalized) = &view.non_normalized_axis {
        let length = length3(*non_normalized);
        axis_scale = if length == 0.0 {
            0.0
        } else {
            fround(1.0 / length)
        };
    }
    for start in (0..quad_vertices).step_by(4) {
        let first = at(&mesh.vertices, start);
        let center = scale3(
            add3(
                add3(position3(&first), position3(&at(&mesh.vertices, start + 1))),
                add3(
                    position3(&at(&mesh.vertices, start + 2)),
                    position3(&at(&mesh.vertices, start + 3)),
                ),
            ),
            0.25,
        );
        let delta = sub3(position3(&first), center);
        let radius = fround(dot3(delta, delta).sqrt() * 0.707);
        let left = scale3(
            scale3(left_dir, if view.mirror { -radius } else { radius }),
            axis_scale,
        );
        let up = scale3(scale3(up_dir, radius), axis_scale);
        // RB_AddQuadStamp writes the global view normal even for entity-local quads.
        let normal = sub3(Vec3f64::default(), view.axis.axis_component(0));
        let positions = [
            add3(add3(center, left), up),
            add3(sub3(center, left), up),
            sub3(sub3(center, left), up),
            sub3(add3(center, left), up),
        ];
        let coords = [
            Vec2f64 { x: 0.0, y: 0.0 },
            Vec2f64 { x: 1.0, y: 0.0 },
            Vec2f64 { x: 1.0, y: 1.0 },
            Vec2f64 { x: 0.0, y: 1.0 },
        ];
        for corner in 0..4 {
            let mut vertex = first.clone();
            set_position(&mut vertex, positions[corner]);
            set_normal(&mut vertex, normal);
            vertex.tex_coord = coords[corner];
            vertex.lightmap_coord = coords[corner];
            vertices.push(vertex);
        }
        indices.extend([
            start as i64,
            start as i64 + 1,
            start as i64 + 3,
            start as i64 + 3,
            start as i64 + 1,
            start as i64 + 2,
        ]);
    }
    MaterialGeometry { vertices, indices }
}

/// `textGeometry` in `materials/deform.ts`.
/// DeformText and RB_AddQuadStampExt, tr_shade_calc.c:261 and tr_surface.c:77.
fn text_geometry(tess: &mut MaterialDeformState, index: usize, view: &DeformView) {
    let text = at(&tess.render_text, index);
    let quad = tess.text_quad().expect("text quad");
    let mut width = cross3(
        normal3(&quad[0]),
        Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: -1.0,
        },
    );
    let mut mid = Vec3f64::default();
    let mut bottom = 999999.0;
    let mut top = -999999.0;
    for vertex in &quad {
        mid = add3(position3(vertex), mid);
        let z = vertex.position.z;
        if z < bottom {
            bottom = z;
        }
        if z > top {
            top = z;
        }
    }
    let height = Vec3f64 {
        x: 0.0,
        y: 0.0,
        z: fround(fround(top - bottom) * 0.5),
    };
    width = scale3(width, fround(height.z * -0.75));
    let nul = text.find('\0');
    let length = nul.unwrap_or(text.len());
    let mut origin = add3(scale3(mid, 0.25), scale3(width, length as f64 - 1.0));
    let normal = sub3(Vec3f64::default(), view.axis.axis_component(0));
    tess.reset_geometry();
    // Valid refdef rows contain at most 31 glyphs: 124 vertices/186 indexes.
    // Their reset starts below RB_CHECKOVERFLOW's 1000/6000 sentinels.
    for character in 0..length {
        let ch = text.as_bytes()[character];
        if ch != 32 {
            let s = (ch & 15) as f64 * 0.0625;
            let t = (ch >> 4) as f64 * 0.0625;
            let positions = [
                add3(add3(origin, width), height),
                add3(sub3(origin, width), height),
                sub3(sub3(origin, width), height),
                sub3(add3(origin, width), height),
            ];
            let coords = [
                Vec2f64 { x: s, y: t },
                Vec2f64 {
                    x: s + 0.0625,
                    y: t,
                },
                Vec2f64 {
                    x: s + 0.0625,
                    y: t + 0.0625,
                },
                Vec2f64 {
                    x: s,
                    y: t + 0.0625,
                },
            ];
            let mut vertices: Vec<MaterialVertex> = Vec::new();
            for (corner, position) in positions.iter().enumerate() {
                let mut vertex = MaterialVertex {
                    position: Vec3f64::default(),
                    tex_coord: Vec2f64::default(),
                    lightmap_coord: Vec2f64::default(),
                    normal: Vec3f64::default(),
                    color: crate::vmath::Vec4f64::default(),
                };
                set_position(&mut vertex, *position);
                set_normal(&mut vertex, normal);
                vertex.tex_coord = coords[corner];
                vertex.lightmap_coord = coords[corner];
                vertex.color = crate::vmath::Vec4f64 {
                    x: 255.0,
                    y: 255.0,
                    z: 255.0,
                    w: 255.0,
                };
                vertices.push(vertex);
            }
            tess.append_geometry(MaterialGeometry {
                vertices,
                indices: vec![0, 1, 3, 3, 1, 2],
            });
        }
        origin = add3(origin, scale3(width, -2.0));
    }
}

fn pivot_geometry(mesh: &MaterialGeometry, view: &DeformView) -> MaterialGeometry {
    let forward = local_direction(view.axis.axis_component(0), view);
    let mut vertices = mesh.vertices.clone();
    let edges: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
    for start in (0..vertices.len()).step_by(4) {
        if start + 4 > vertices.len() {
            break;
        }
        let mut shortest = 0usize;
        let mut second = 0usize;
        let mut first_length = 999999.0;
        let mut second_length = 999999.0;
        for (index, (a, b)) in edges.iter().enumerate() {
            let delta = sub3(
                position3(&at(&vertices, start + *a)),
                position3(&at(&vertices, start + *b)),
            );
            let length = dot3(delta, delta);
            if length < first_length {
                second = shortest;
                second_length = first_length;
                shortest = index;
                first_length = length;
            } else if length < second_length {
                second = index;
                second_length = length;
            }
        }
        let midpoint = |edge: usize, vertices: &[MaterialVertex]| -> Vec3f64 {
            let (a, b) = edges[edge];
            scale3(
                add3(
                    position3(&at(vertices, start + a)),
                    position3(&at(vertices, start + b)),
                ),
                0.5,
            )
        };
        let first_mid = midpoint(shortest, &vertices);
        let second_mid = midpoint(second, &vertices);
        let minor = normalize3(cross3(sub3(second_mid, first_mid), forward));
        let selected = [
            (shortest, first_mid, first_length),
            (second, second_mid, second_length),
        ];
        for (edge, center, length) in selected {
            let (a, b) = edges[edge];
            let mut follows = false;
            for k in 0..5 {
                let at_index = (start / 4) * 6 + k;
                if mesh.indices.get(at_index) == Some(&((start + a) as i64))
                    && mesh.indices.get(at_index + 1) == Some(&((start + b) as i64))
                {
                    follows = true;
                }
            }
            let radius = length.sqrt() * 0.5 * if follows { -1.0 } else { 1.0 };
            let mut first = vertices[start + a].clone();
            set_position(&mut first, add3(center, scale3(minor, radius)));
            vertices[start + a] = first;
            let mut second = vertices[start + b].clone();
            set_position(&mut second, add3(center, scale3(minor, -radius)));
            vertices[start + b] = second;
        }
    }
    MaterialGeometry {
        vertices,
        indices: mesh.indices.clone(),
    }
}

/// `deformGeometry` in `materials/deform.ts`.
pub fn deform_geometry(
    tess: &mut MaterialDeformState,
    deforms: &[VertexDeformation],
    view: &DeformView,
    time: f64,
    noise: &RendererNoise,
    projection_shadow: Option<&ProjectionShadowContext>,
) -> Result<MaterialGeometry, String> {
    let mut result = tess.snapshot_geometry();
    let last_active = deforms
        .iter()
        .rposition(|deform| *deform != VertexDeformation::None);
    let Some(last_active) = last_active else {
        return Ok(result);
    };
    for (deform_index, deform) in deforms.iter().enumerate() {
        if *deform == VertexDeformation::None {
            continue;
        }
        let has_more = deform_index < last_active;
        match deform {
            VertexDeformation::Text { index } => {
                text_geometry(tess, *index as usize, view);
                result = tess.snapshot_geometry();
                continue;
            }
            VertexDeformation::AutoSprite => {
                result = sprite_geometry(&result, view);
                if has_more {
                    tess.replace_geometry(result.clone());
                }
                continue;
            }
            VertexDeformation::AutoSprite2 => {
                result = pivot_geometry(&result, view);
                if has_more {
                    tess.replace_geometry(result.clone());
                }
                continue;
            }
            VertexDeformation::ProjectionShadow => {
                let Some(projection_shadow) = projection_shadow else {
                    continue;
                };
                result = projection_shadow_geometry(&result, projection_shadow);
                if has_more {
                    tess.replace_geometry(result.clone());
                }
                continue;
            }
            _ => {}
        }
        let wave = match deform {
            VertexDeformation::Move { wave, .. } | VertexDeformation::Wave { wave, .. } => {
                Some(wave)
            }
            _ => None,
        };
        if let Some(wave) = wave {
            if wave.kind == WaveKind::None || wave.kind == WaveKind::Noise {
                let material = tess.material.clone().ok_or_else(|| {
                    "Invalid deformation waveform requires its begun source material".to_string()
                })?;
                let func = if wave.kind == WaveKind::None { 0 } else { 6 };
                return Err(format!("drop:TableForFunc called with invalid function '{func}' in shader '{material}'\n"));
            }
        }
        match deform {
            VertexDeformation::Move { direction, wave } => {
                let offset = scale3(*direction, evaluate_waveform(wave, time)?);
                result = MaterialGeometry {
                    indices: result.indices.clone(),
                    vertices: result
                        .vertices
                        .iter()
                        .map(|vertex| {
                            let mut result = vertex.clone();
                            set_position(&mut result, add3(position3(vertex), offset));
                            result
                        })
                        .collect(),
                };
                tess.replace_geometry(result.clone());
            }
            VertexDeformation::Wave { spread, wave } => {
                let constant_scale = if wave.frequency == 0.0 {
                    Some(evaluate_waveform(wave, time)?)
                } else {
                    None
                };
                let vertices: Result<Vec<MaterialVertex>, String> = result
                    .vertices
                    .iter()
                    .map(|vertex| {
                        let position = position3(vertex);
                        let sum = fround(fround(position.x + position.y) + position.z);
                        let phase = fround(wave.phase + fround(sum * spread));
                        let scale = match constant_scale {
                            Some(scale) => scale,
                            None => evaluate_waveform(&Waveform { phase, ..*wave }, time)?,
                        };
                        let mut result = vertex.clone();
                        set_position(&mut result, add3(position, scale3(normal3(vertex), scale)));
                        Ok(result)
                    })
                    .collect();
                result = MaterialGeometry {
                    indices: result.indices.clone(),
                    vertices: vertices?,
                };
                tess.replace_geometry(result.clone());
            }
            VertexDeformation::Normal {
                amplitude,
                frequency,
            } => {
                result = MaterialGeometry {
                    indices: result.indices.clone(),
                    vertices: result
                        .vertices
                        .iter()
                        .map(|vertex| {
                            let position = position3(vertex);
                            let normal = normal3(vertex);
                            let scale = fround(0.98);
                            let x = fround(position.x * scale);
                            let y = fround(position.y * scale);
                            let z = fround(position.z * scale);
                            let t = fround(time * frequency);
                            let deformed = normalize_fast3(Vec3f64 {
                                x: fround(normal.x + fround(amplitude * noise.sample(x, y, z, t))),
                                y: fround(
                                    normal.y
                                        + fround(
                                            amplitude * noise.sample(fround(100.0 + x), y, z, t),
                                        ),
                                ),
                                z: fround(
                                    normal.z
                                        + fround(
                                            amplitude * noise.sample(fround(200.0 + x), y, z, t),
                                        ),
                                ),
                            });
                            let mut result = vertex.clone();
                            set_normal(&mut result, deformed);
                            result
                        })
                        .collect(),
                };
                tess.replace_geometry(result.clone());
            }
            VertexDeformation::Bulge {
                width,
                height,
                speed,
            } => {
                result = MaterialGeometry {
                    indices: result.indices.clone(),
                    vertices: result
                        .vertices
                        .iter()
                        .map(|vertex| {
                            let position = position3(vertex);
                            let now =
                                fround(fround(fround(tess.refdef_time) * speed) * fround(0.001));
                            let phase = fround(fround(vertex.tex_coord.x * width) + now);
                            let index =
                                (fround(fround(1024.0 / (std::f64::consts::PI * 2.0)) * phase)
                                    .trunc() as i32)
                                    & 1023;
                            let mut result = vertex.clone();
                            set_position(
                                &mut result,
                                add3(
                                    position,
                                    scale3(
                                        normal3(vertex),
                                        fround(renderer_sine(index) as f64 * height),
                                    ),
                                ),
                            );
                            result
                        })
                        .collect(),
                };
                tess.replace_geometry(result.clone());
            }
            VertexDeformation::Text { .. }
            | VertexDeformation::AutoSprite
            | VertexDeformation::AutoSprite2
            | VertexDeformation::ProjectionShadow
            | VertexDeformation::None => {}
        }
    }
    Ok(result)
}
