// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 entity geometry prototypes (port of `render/scene/particles/primitives.ts`):
//! rail/ring/lightning capsules, poly fan, camera-facing sprites.
//! Vector math is f32 with per-operation rounding, matching the TS
//! `Math.fround` pipeline in `core/math.ts` exactly. The batch builders
//! (`beamBatch`, `defaultModelBatch`) need the staged `DrawBatch` contract
//! and are not ported here.

use quake_contracts::math::{Axis, Vec2, Vec3, Vec4};
use quake_core::math::{
    add3, cross3, dot3, length3, normalize3, perpendicular_vector, rotate_point_around_vector,
    scale3, sub3, vec3,
};

/// `MaterialVertex` in `materials/geometry.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialVertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub tex_coord: Vec2,
    pub lightmap_coord: Vec2,
    pub color: Vec4,
}

/// `EntityGeometry` in `render/scene/particles/primitives.ts`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct EntityGeometry {
    pub vertices: Vec<MaterialVertex>,
    pub indices: Vec<u32>,
}

/// `RailPose` in `render/scene/particles/primitives.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RailKind {
    RailCore,
    RailRings,
    Lightning,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailPose {
    pub kind: RailKind,
    pub origin: Vec3,
    pub old_origin: Vec3,
    pub shader_rgba: Vec4,
}

/// `SpritePose` in `render/scene/particles/primitives.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpritePose {
    pub origin: Vec3,
    pub radius: f64,
    pub rotation: f64,
    pub shader_rgba: Vec4,
}

/// `RailSettings` in `render/scene/particles/primitives.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailSettings {
    pub core_width: f64,
    pub ring_width: f64,
    pub segment_length: f64,
}

impl Default for RailSettings {
    fn default() -> RailSettings {
        RailSettings {
            core_width: 6.0,
            ring_width: 16.0,
            segment_length: 32.0,
        }
    }
}

fn in_int32(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0 && value >= -2147483648.0 && value <= 2147483647.0
}

fn at<T: Copy>(values: &[T], index: usize) -> Option<T> {
    values.get(index).copied()
}

/// `railGeometry` in `render/scene/particles/primitives.ts`.
pub fn rail_geometry(
    entity: &RailPose,
    view_origin: Vec3,
    settings: &RailSettings,
) -> EntityGeometry {
    let mut vertices: Vec<MaterialVertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let (start, end) = if entity.kind == RailKind::Lightning {
        (entity.origin, entity.old_origin)
    } else {
        (entity.old_origin, entity.origin)
    };
    let delta = sub3(end, start);
    let direction = normalize3(delta);
    let length = length3(delta) as f64;
    if !in_int32(length) {
        return EntityGeometry { vertices, indices };
    }
    let vertex = |position: Vec3, s: f32, t: f32, dim: bool| MaterialVertex {
        position,
        normal: Vec3::default(),
        tex_coord: Vec2 { x: s, y: t },
        lightmap_coord: Vec2::default(),
        color: Vec4 {
            x: if dim {
                (entity.shader_rgba.x as f64 * 0.25) as i64 as f32
            } else {
                entity.shader_rgba.x
            },
            y: if dim {
                (entity.shader_rgba.y as f64 * 0.25) as i64 as f32
            } else {
                entity.shader_rgba.y
            },
            z: if dim {
                (entity.shader_rgba.z as f64 * 0.25) as i64 as f32
            } else {
                entity.shader_rgba.z
            },
            w: 0.0,
        },
    };
    fn core(
        vertices: &mut Vec<MaterialVertex>,
        indices: &mut Vec<u32>,
        start: Vec3,
        end: Vec3,
        right: Vec3,
        width: f64,
        length: f64,
        vertex: &impl Fn(Vec3, f32, f32, bool) -> MaterialVertex,
    ) {
        if !in_int32(width) {
            return;
        }
        let base = vertices.len();
        let offset = scale3(right, width as f32);
        let t = (length as f32) / 256.0;
        vertices.push(vertex(add3(start, offset), 0.0, 0.0, true));
        vertices.push(vertex(sub3(start, offset), 0.0, 1.0, false));
        vertices.push(vertex(add3(end, offset), t, 0.0, false));
        vertices.push(vertex(sub3(end, offset), t, 1.0, false));
        indices.extend_from_slice(&[
            base as u32,
            (base + 1) as u32,
            (base + 2) as u32,
            (base + 2) as u32,
            (base + 1) as u32,
            (base + 3) as u32,
        ]);
    }
    if entity.kind != RailKind::RailRings {
        let mut right = normalize3(cross3(
            normalize3(sub3(start, view_origin)),
            normalize3(sub3(end, view_origin)),
        ));
        for _ in 0..(if entity.kind == RailKind::Lightning {
            4
        } else {
            1
        }) {
            core(
                &mut vertices,
                &mut indices,
                start,
                end,
                right,
                if entity.kind == RailKind::Lightning {
                    8.0
                } else {
                    settings.core_width
                },
                length,
                &vertex,
            );
            if entity.kind == RailKind::Lightning {
                right = rotate_point_around_vector(direction, right, 45.0);
            }
        }
        return EntityGeometry { vertices, indices };
    }
    let seed = Vec3 {
        x: direction.z,
        y: -direction.x,
        z: direction.y,
    };
    let right = normalize3(sub3(seed, scale3(direction, dot3(seed, direction))));
    let up = cross3(right, direction);
    let mut segments = ((length as f32) / (settings.segment_length as f32)) as i64;
    if segments <= 0 {
        segments = 1;
    }
    let seg_f = settings.segment_length as f32;
    let step = Vec3 {
        x: (direction.x as f64 * seg_f as f64) as f32,
        y: (direction.y as f64 * seg_f as f64) as f32,
        z: (direction.z as f64 * seg_f as f64) as f32,
    };
    let width = settings.ring_width;
    if !in_int32(width) || segments > 1_000_000 {
        return EntityGeometry { vertices, indices };
    }
    if segments > 1 {
        segments -= 1;
    }
    let mut positions: Vec<Vec3> = Vec::new();
    for index in 0..4i64 {
        let angle = (45.0 + index as f64 * 90.0) * std::f64::consts::PI / 180.0;
        let c = angle.cos() as f32;
        let s = angle.sin() as f32;
        let offset = scale3(
            scale3(add3(scale3(right, c), scale3(up, s)), 0.25),
            width as f32,
        );
        let position = add3(start, offset);
        positions.push(if segments > 1 {
            add3(position, step)
        } else {
            position
        });
    }
    for segment in 0..segments {
        let base = vertices.len();
        let snapshot = positions.clone();
        for (index, position) in snapshot.iter().enumerate() {
            vertices.push(vertex(
                *position,
                if index < 2 { 1.0 } else { 0.0 },
                if index != 0 && index != 3 { 1.0 } else { 0.0 },
                false,
            ));
            positions[index] = add3(*position, step);
        }
        indices.extend_from_slice(&[
            base as u32,
            (base + 1) as u32,
            (base + 3) as u32,
            (base + 3) as u32,
            (base + 1) as u32,
            (base + 2) as u32,
        ]);
        let _ = segment;
    }
    EntityGeometry { vertices, indices }
}

/// `polyGeometry` in `render/scene/particles/primitives.ts`.
pub fn poly_geometry(vertices_in: &[MaterialVertex]) -> EntityGeometry {
    let vertices = vertices_in
        .iter()
        .map(|v| MaterialVertex {
            normal: Vec3::default(),
            lightmap_coord: Vec2::default(),
            ..*v
        })
        .collect();
    let mut indices: Vec<u32> = Vec::new();
    for index in 0..vertices_in.len().saturating_sub(2) {
        indices.extend_from_slice(&[0, (index + 1) as u32, (index + 2) as u32]);
    }
    EntityGeometry { vertices, indices }
}

/// `spriteGeometry` in `render/scene/particles/primitives.ts`.
pub fn sprite_geometry(entity: &SpritePose, view_axis: &Axis, mirror: bool) -> EntityGeometry {
    let radius = entity.radius as f32;
    let (mut left, mut up) = if entity.rotation == 0.0 {
        (scale3(view_axis.left, radius), scale3(view_axis.up, radius))
    } else {
        let angle = (std::f64::consts::PI * entity.rotation / 180.0) as f32;
        let sine = angle.sin();
        let cosine = angle.cos();
        (
            add3(
                scale3(view_axis.left, cosine * radius),
                scale3(view_axis.up, -sine * radius),
            ),
            add3(
                scale3(view_axis.up, cosine * radius),
                scale3(view_axis.left, sine * radius),
            ),
        )
    };
    if mirror {
        left = scale3(left, -1.0);
    }
    let corner = |l: f32, u: f32| {
        vec3(
            (entity.origin.x + l * left.x) + u * up.x,
            (entity.origin.y + l * left.y) + u * up.y,
            (entity.origin.z + l * left.z) + u * up.z,
        )
    };
    let normal = scale3(view_axis.forward, -1.0);
    let vertex = |position: Vec3, s: f32, t: f32| MaterialVertex {
        position,
        normal,
        tex_coord: Vec2 { x: s, y: t },
        lightmap_coord: Vec2 { x: s, y: t },
        color: entity.shader_rgba,
    };
    EntityGeometry {
        vertices: vec![
            vertex(corner(1.0, 1.0), 0.0, 0.0),
            vertex(corner(-1.0, 1.0), 1.0, 0.0),
            vertex(corner(-1.0, -1.0), 1.0, 1.0),
            vertex(corner(1.0, -1.0), 0.0, 1.0),
        ],
        indices: vec![0, 1, 3, 3, 1, 2],
    }
}

#[cfg(test)]
mod tests;
