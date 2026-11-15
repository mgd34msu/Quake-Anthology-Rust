// SPDX-License-Identifier: GPL-2.0-or-later
//! Model transform math (port of `src/render/scene/models/transform.ts`,
//! pure core). All vector math is f32 with per-operation rounding, matching
//! the TS `Math.fround` pipeline in `core/math.ts` exactly.
//! `modelAttachmentTag` needs unported MD3/MD5 pose sampling and is out of
//! scope here; its transform composition (`attachSceneEntity`'s call chain,
//! `composeModelTransform`) is fully ported.

use quake_contracts::math::{Axis, Bounds, Vec3};
use quake_core::math::{cross3, dot3, length3, scale3, sub3, vec3};

/// `ModelTransform` in `contracts/scene.ts`. `Axis` is forward/left/up.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelTransform {
    pub origin: Vec3,
    pub axis: Axis,
    pub scale: Vec3,
}

/// `at` in `render/scene/models/transform.ts`.
pub fn at<'a, T>(values: &'a [T], index: usize, label: &str) -> Result<&'a T, String> {
    values
        .get(index)
        .ok_or_else(|| format!("Missing {label} {index}"))
}

/// `modelWorldDirection` in `render/scene/models/transform.ts`.
pub fn model_world_direction(transform: &ModelTransform, value: Vec3) -> Vec3 {
    let x = value.x * transform.scale.x;
    let y = value.y * transform.scale.y;
    let z = value.z * transform.scale.z;
    vec3(
        (transform.axis.forward.x * x + transform.axis.left.x * y) + transform.axis.up.x * z,
        (transform.axis.forward.y * x + transform.axis.left.y * y) + transform.axis.up.y * z,
        (transform.axis.forward.z * x + transform.axis.left.z * y) + transform.axis.up.z * z,
    )
}

/// `modelWorldPoint` in `render/scene/models/transform.ts`.
pub fn model_world_point(transform: &ModelTransform, value: Vec3) -> Vec3 {
    let direction = model_world_direction(transform, value);
    vec3(
        transform.origin.x + direction.x,
        transform.origin.y + direction.y,
        transform.origin.z + direction.z,
    )
}

/// `q3ModelViewOrigin` in `render/scene/models/transform.ts`: Q3
/// R_RotateForEntity projects onto the axes, with reciprocal first-axis length.
pub fn q3_model_view_origin(
    origin: Vec3,
    axis: &Axis,
    camera: Vec3,
    non_normalized_axes: bool,
) -> Vec3 {
    let delta = sub3(camera, origin);
    let length = length3(axis.forward);
    let scale = if non_normalized_axes {
        if length == 0.0 {
            0.0
        } else {
            1.0 / length
        }
    } else {
        1.0
    };
    vec3(
        dot3(delta, axis.forward) * scale,
        dot3(delta, axis.left) * scale,
        dot3(delta, axis.up) * scale,
    )
}

/// `modelLocalDelta` in `render/scene/models/transform.ts`. The quotients
/// are computed in f64 like the TS object-literal return (which skips the
/// `vec3` fround constructor every other function here uses); storage in the
/// port's f32 `Vec3` then rounds them. Exact-quotient inputs are unaffected.
pub fn model_local_delta(transform: &ModelTransform, value: Vec3) -> Result<Vec3, String> {
    let a = scale3(transform.axis.forward, transform.scale.x);
    let b = scale3(transform.axis.left, transform.scale.y);
    let c = scale3(transform.axis.up, transform.scale.z);
    let bc = cross3(b, c);
    let ca = cross3(c, a);
    let ab = cross3(a, b);
    let determinant = f64::from(dot3(a, bc));
    if determinant == 0.0 {
        return Err("Model transform is singular".to_string());
    }
    Ok(vec3(
        (f64::from(dot3(value, bc)) / determinant) as f32,
        (f64::from(dot3(value, ca)) / determinant) as f32,
        (f64::from(dot3(value, ab)) / determinant) as f32,
    ))
}

/// `composeModelTransform` in `render/scene/models/transform.ts`: compose
/// complete linear transforms into axis columns; this also retains shear.
pub fn compose_model_transform(parent: &ModelTransform, child: &ModelTransform) -> ModelTransform {
    let axis = Axis {
        forward: model_world_direction(parent, scale3(child.axis.forward, child.scale.x)),
        left: model_world_direction(parent, scale3(child.axis.left, child.scale.y)),
        up: model_world_direction(parent, scale3(child.axis.up, child.scale.z)),
    };
    ModelTransform {
        origin: model_world_point(parent, child.origin),
        axis,
        scale: vec3(1.0, 1.0, 1.0),
    }
}

fn empty_bounds() -> Bounds {
    Bounds {
        min: vec3(99999.0, 99999.0, 99999.0),
        max: vec3(-99999.0, -99999.0, -99999.0),
    }
}

fn add_point_to_bounds(bounds: &Bounds, point: Vec3) -> Bounds {
    Bounds {
        min: vec3(
            if point.x < bounds.min.x {
                point.x
            } else {
                bounds.min.x
            },
            if point.y < bounds.min.y {
                point.y
            } else {
                bounds.min.y
            },
            if point.z < bounds.min.z {
                point.z
            } else {
                bounds.min.z
            },
        ),
        max: vec3(
            if point.x > bounds.max.x {
                point.x
            } else {
                bounds.max.x
            },
            if point.y > bounds.max.y {
                point.y
            } else {
                bounds.max.y
            },
            if point.z > bounds.max.z {
                point.z
            } else {
                bounds.max.z
            },
        ),
    }
}

/// `modelWorldBounds` in `render/scene/models/transform.ts`.
pub fn model_world_bounds(transform: &ModelTransform, bounds: &Bounds) -> Bounds {
    let mut result = empty_bounds();
    for corner in 0..8 {
        let corner_point = vec3(
            if corner & 1 != 0 {
                bounds.max.x
            } else {
                bounds.min.x
            },
            if corner & 2 != 0 {
                bounds.max.y
            } else {
                bounds.min.y
            },
            if corner & 4 != 0 {
                bounds.max.z
            } else {
                bounds.min.z
            },
        );
        result = add_point_to_bounds(&result, model_world_point(transform, corner_point));
    }
    result
}

#[cfg(test)]
mod tests;
