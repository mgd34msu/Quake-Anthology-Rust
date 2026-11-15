// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 sprite placement (port of `src/render/scene/models/sprites.ts`, from
//! Q1 r_sprite.c and Q2 gl_rmain.c). Vector math is f32 with per-operation
//! rounding, matching the TS `Math.fround` pipeline.

use quake_contracts::math::{Axis, Vec2, Vec3, Vec4};
use quake_core::math::{add3, dot3, normalize3, scale3, sub3, vec3};

/// `SpriteFrame` in `contracts/scene.ts` (pixel rows are not read here).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteFrame {
    pub width: f32,
    pub height: f32,
    pub origin_x: f32,
    pub origin_y: f32,
}

/// `scale3` with a double scale: `vec3(value.x * scale, ...)` (TS rounds
/// the double product; f32 scale storage would double-round).
fn scale3_f64(value: Vec3, scale: f64) -> Vec3 {
    vec3(
        (f64::from(value.x) * scale) as f32,
        (f64::from(value.y) * scale) as f32,
        (f64::from(value.z) * scale) as f32,
    )
}

/// `Q1SpriteModel` in `contracts/scene.ts` (subset read by placement).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1SpriteModel {
    pub orientation: i64,
    pub beam_length: f32,
}

/// `MaterialVertex` in `materials/geometry.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialVertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub tex_coord: Vec2,
    pub lightmap_coord: Vec2,
    pub color: Vec4,
}

/// `MaterialGeometry` in `materials/geometry.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialGeometry {
    pub vertices: Vec<MaterialVertex>,
    pub indices: Vec<u32>,
}

/// `q1SpriteAxes` in `render/scene/models/sprites.ts`.
pub fn q1_sprite_axes(
    model: &Q1SpriteModel,
    transform_origin: Vec3,
    transform_axis: &Axis,
    camera_origin: Vec3,
    camera_axis: &Axis,
    roll: f64,
) -> Option<Axis> {
    let right = scale3(camera_axis.left, -1.0);
    let up = camera_axis.up;
    match model.orientation {
        0 | 1 => {
            let direction = if model.orientation == 0 {
                normalize3(sub3(transform_origin, camera_origin))
            } else {
                camera_axis.forward
            };
            if direction.z.abs() > 0.999848 {
                return None;
            }
            let r = normalize3(vec3(direction.y, -direction.x, 0.0));
            Some(Axis {
                forward: vec3(-r.y, r.x, 0.0),
                left: scale3(r, -1.0),
                up: vec3(0.0, 0.0, 1.0),
            })
        }
        2 => Some(Axis {
            forward: camera_axis.forward,
            left: camera_axis.left,
            up: camera_axis.up,
        }),
        3 => Some(Axis {
            forward: transform_axis.forward,
            left: transform_axis.left,
            up: transform_axis.up,
        }),
        4 => {
            // TS keeps radians/sine/cosine in double; `scale3` then rounds
            // each product, so carry f64 scales to the multiply.
            let radians = (roll * std::f64::consts::PI) / 180.0;
            let sine = radians.sin();
            let cosine = radians.cos();
            Some(Axis {
                forward: camera_axis.forward,
                left: scale3(add3(scale3_f64(right, cosine), scale3_f64(up, sine)), -1.0),
                up: add3(scale3_f64(right, -sine), scale3_f64(up, cosine)),
            })
        }
        _ => None,
    }
}

/// `spriteQuad` in `render/scene/models/sprites.ts`.
#[allow(clippy::too_many_arguments)]
pub fn sprite_quad(
    origin: Vec3,
    axis: &Axis,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    color: Vec4,
    mirror: bool,
) -> MaterialGeometry {
    let right_vec = scale3(axis.left, if mirror { 1.0 } else { -1.0 });
    let up = axis.up;
    let normal = scale3(axis.forward, -1.0);
    let vertex = |x: f32, y: f32, s: f32, t: f32| -> MaterialVertex {
        MaterialVertex {
            position: add3(add3(origin, scale3(right_vec, x)), scale3(up, y)),
            normal,
            tex_coord: Vec2 { x: s, y: t },
            lightmap_coord: Vec2 { x: s, y: t },
            color,
        }
    };
    MaterialGeometry {
        vertices: vec![
            vertex(left, top, 0.0, 0.0),
            vertex(right, top, 1.0, 0.0),
            vertex(right, bottom, 1.0, 1.0),
            vertex(left, bottom, 0.0, 1.0),
        ],
        indices: vec![0, 1, 3, 3, 1, 2],
    }
}

/// `q1SpriteGeometry` in `render/scene/models/sprites.ts`. `portal_mirror`
/// is `camera.clip.kind === "portal" && camera.clip.mirror`.
#[allow(clippy::too_many_arguments)]
pub fn q1_sprite_geometry(
    model: &Q1SpriteModel,
    frame: &SpriteFrame,
    transform_origin: Vec3,
    transform_axis: &Axis,
    transform_scale: Vec3,
    camera_origin: Vec3,
    camera_axis: &Axis,
    color: Vec4,
    roll: f64,
    portal_mirror: bool,
) -> MaterialGeometry {
    let empty = MaterialGeometry {
        vertices: Vec::new(),
        indices: Vec::new(),
    };
    let Some(axis) = q1_sprite_axes(
        model,
        transform_origin,
        transform_axis,
        camera_origin,
        camera_axis,
        roll,
    ) else {
        return empty;
    };
    // R_RotateSprite displaces the poster along its forward axis by beamlength.
    let origin = add3(transform_origin, scale3(axis.forward, -model.beam_length));
    if dot3(axis.forward, sub3(camera_origin, origin)) >= 0.0 {
        return empty;
    }
    sprite_quad(
        origin,
        &axis,
        frame.origin_x * transform_scale.x,
        (frame.origin_x + frame.width) * transform_scale.x,
        frame.origin_y * transform_scale.z,
        (frame.origin_y - frame.height) * transform_scale.z,
        color,
        portal_mirror,
    )
}

#[cfg(test)]
mod tests;
