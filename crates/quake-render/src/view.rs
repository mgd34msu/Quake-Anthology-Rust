// SPDX-License-Identifier: GPL-2.0-or-later
//! View matrices, frustum and clip conversion (port of
//! `src/render/scene/view.ts`, from Q3 tr_main.c/tr_backend.c). All math is
//! f32 with per-operation rounding, matching the TS `Math.fround` pipeline.
//! `multiply_mat4` projects TS double intermediates onto the port's f32
//! `Mat4`; the `project_point` stage re-rounds every component, and the
//! oracle covers the general case.

use quake_contracts::math::{Axis, Bounds, Mat4, Plane, Vec3, Vec4};
use quake_core::math::{add3, dot3, scale3, sub3, vec3};

/// `ModelTransform` in `render/scene/view.ts` (scalar scale variant).
#[derive(Clone, Debug, PartialEq)]
pub struct ViewModelTransform {
    pub origin: Vec3,
    pub axis: Axis,
    pub scale: Option<f32>,
}

/// `SceneCamera` in `contracts/render.ts` (view-relevant subset).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneCamera {
    pub origin: Vec3,
    pub axis: Axis,
    pub projection: Mat4,
    pub clip: ClipKind,
}

/// `camera.clip` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ClipKind {
    None,
    Portal { mirror: bool, plane: Plane },
}

/// `modelScale` in `render/scene/view.ts`.
pub fn model_scale(model: &ViewModelTransform) -> Result<f32, String> {
    let scale = model.scale.unwrap_or(1.0);
    if !scale.is_finite() || scale == 0.0 {
        return Err("Model scale must be finite and nonzero".to_string());
    }
    Ok(scale)
}

/// `localVector` in `render/scene/view.ts`.
pub fn local_vector(vector: Vec3, model: &ViewModelTransform) -> Result<Vec3, String> {
    let scale = model_scale(model)?;
    Ok(vec3(
        dot3(vector, model.axis.forward) / scale,
        dot3(vector, model.axis.left) / scale,
        dot3(vector, model.axis.up) / scale,
    ))
}

/// `localPoint` in `render/scene/view.ts`.
pub fn local_point(point: Vec3, model: &ViewModelTransform) -> Result<Vec3, String> {
    local_vector(sub3(point, model.origin), model)
}

/// `perspectiveProjection` in `render/scene/view.ts` (column-major).
/// fround steps computed in f64, then stored into f32 `Mat4`.
pub fn perspective_projection(
    fov_x: f64,
    fov_y: f64,
    far: f64,
    near: Option<f64>,
) -> Result<Mat4, String> {
    let near = near.unwrap_or(4.0);
    if !(fov_x.is_finite() && fov_x > 0.0 && fov_x < 180.0)
        || !(fov_y.is_finite() && fov_y > 0.0 && fov_y < 180.0)
        || !far.is_finite()
        || !near.is_finite()
        || near <= 0.0
        || far <= near
    {
        return Err(
            "Camera requires finite fields of view and ordered positive clipping distances"
                .to_string(),
        );
    }
    let fro = |value: f64| value as f32 as f64;
    let width = fro(2.0 * fro(near * (fov_x * std::f64::consts::PI / 360.0).tan()));
    let height = fro(2.0 * fro(near * (fov_y * std::f64::consts::PI / 360.0).tan()));
    let depth = fro(far - near);
    let values = [
        fro((2.0 * near) / width),
        0.0,
        0.0,
        0.0,
        0.0,
        fro((2.0 * near) / height),
        0.0,
        0.0,
        0.0,
        0.0,
        fro(-fro(far + near) / depth),
        -1.0,
        0.0,
        0.0,
        fro(fro(-2.0 * far * near) / depth),
        0.0,
    ];
    Ok(values.map(|value| value as f32))
}

/// `multiplyMat4` in `core/math.ts`, projected onto f32 `Mat4`: the TS
/// product/sum chain runs in doubles, so intermediates stay f64 here.
pub fn multiply_mat4(a: &Mat4, b: &Mat4) -> Mat4 {
    let of64 = |m: &Mat4| m.map(f64::from);
    let (a, b) = (of64(a), of64(b));
    let mut out = [0.0f64; 16];
    for col in 0..4 {
        for row in 0..4 {
            out[col * 4 + row] = a[row] * b[col * 4]
                + a[4 + row] * b[col * 4 + 1]
                + a[8 + row] * b[col * 4 + 2]
                + a[12 + row] * b[col * 4 + 3];
        }
    }
    out.map(|value| value as f32)
}

/// `viewProjectionMatrix` in `render/scene/view.ts`: projection * view
/// (column-major).
pub fn view_projection_matrix(camera: &SceneCamera) -> Mat4 {
    let eye_x = Vec4 {
        x: -camera.axis.left.x,
        y: -camera.axis.left.y,
        z: -camera.axis.left.z,
        w: dot3(camera.origin, camera.axis.left),
    };
    let eye_y = Vec4 {
        x: camera.axis.up.x,
        y: camera.axis.up.y,
        z: camera.axis.up.z,
        w: -dot3(camera.origin, camera.axis.up),
    };
    let eye_z = Vec4 {
        x: -camera.axis.forward.x,
        y: -camera.axis.forward.y,
        z: -camera.axis.forward.z,
        w: dot3(camera.origin, camera.axis.forward),
    };
    let view: Mat4 = [
        eye_x.x, eye_y.x, eye_z.x, 0.0, eye_x.y, eye_y.y, eye_z.y, 0.0, eye_x.z, eye_y.z, eye_z.z,
        0.0, eye_x.w, eye_y.w, eye_z.w, 1.0,
    ];
    multiply_mat4(&camera.projection, &view)
}

/// `createViewProjector` in `render/scene/view.ts`: eye rows with the
/// optional model-basis transform, then stage-frounded projection. Returns
/// the projector rows plus the projection matrix; project points with
/// `view_projector_point`.
pub struct ViewProjector {
    pub eye_x: Vec4,
    pub eye_y: Vec4,
    pub eye_z: Vec4,
    pub projection: Mat4,
}

impl ViewProjector {
    pub fn point(&self, point: Vec3) -> Vec4 {
        let component = |x: f32, y: f32, z: f32, a: f32, b: f32, c: f32, d: f32| -> f32 {
            let s1 = (f64::from(x) * f64::from(a)) as f32;
            let s2 = (f64::from(y) * f64::from(b)) as f32;
            let s3 = (f64::from(z) * f64::from(c)) as f32;
            let s4 = (f64::from(s1) + f64::from(s2)) as f32;
            let s5 = (f64::from(s4) + f64::from(s3)) as f32;
            (f64::from(s5) + f64::from(d)) as f32
        };
        let x = (f64::from(dot3(point, vec3(self.eye_x.x, self.eye_x.y, self.eye_x.z)))
            + f64::from(self.eye_x.w)) as f32;
        let y = (f64::from(dot3(point, vec3(self.eye_y.x, self.eye_y.y, self.eye_y.z)))
            + f64::from(self.eye_y.w)) as f32;
        let z = (f64::from(dot3(point, vec3(self.eye_z.x, self.eye_z.y, self.eye_z.z)))
            + f64::from(self.eye_z.w)) as f32;
        let p = &self.projection;
        Vec4 {
            x: component(x, y, z, p[0], p[4], p[8], p[12]),
            y: component(x, y, z, p[1], p[5], p[9], p[13]),
            z: component(x, y, z, p[2], p[6], p[10], p[14]),
            w: component(x, y, z, p[3], p[7], p[11], p[15]),
        }
    }
}

pub fn create_view_projector(
    camera: &SceneCamera,
    model: Option<&ViewModelTransform>,
) -> Result<ViewProjector, String> {
    let row = |axis: Vec3, translation: f32| -> Result<Vec4, String> {
        match model {
            None => Ok(Vec4 {
                x: axis.x,
                y: axis.y,
                z: axis.z,
                w: translation,
            }),
            Some(model) => {
                let scale = model_scale(model)?;
                Ok(Vec4 {
                    x: (f64::from(dot3(model.axis.forward, axis)) * f64::from(scale)) as f32,
                    y: (f64::from(dot3(model.axis.left, axis)) * f64::from(scale)) as f32,
                    z: (f64::from(dot3(model.axis.up, axis)) * f64::from(scale)) as f32,
                    w: (f64::from(dot3(model.origin, axis)) + f64::from(translation)) as f32,
                })
            }
        }
    };
    Ok(ViewProjector {
        eye_x: row(
            scale3(camera.axis.left, -1.0),
            dot3(camera.origin, camera.axis.left),
        )?,
        eye_y: row(camera.axis.up, -dot3(camera.origin, camera.axis.up))?,
        eye_z: row(
            scale3(camera.axis.forward, -1.0),
            dot3(camera.origin, camera.axis.forward),
        )?,
        projection: camera.projection,
    })
}

/// `projectPoint` in `render/scene/view.ts`: stage-frounded projection.
pub fn project_point(matrix: &Mat4, point: Vec3) -> Vec4 {
    let component = |a: f32, b: f32, c: f32, d: f32| -> f32 {
        let step1 = (f64::from(point.x) * f64::from(a)) as f32;
        let step2 = (f64::from(point.y) * f64::from(b)) as f32;
        let step3 = (f64::from(point.z) * f64::from(c)) as f32;
        let step4 = (f64::from(step1) + f64::from(step2)) as f32;
        let step5 = (f64::from(step4) + f64::from(step3)) as f32;
        (f64::from(step5) + f64::from(d)) as f32
    };
    Vec4 {
        x: component(matrix[0], matrix[4], matrix[8], matrix[12]),
        y: component(matrix[1], matrix[5], matrix[9], matrix[13]),
        z: component(matrix[2], matrix[6], matrix[10], matrix[14]),
        w: component(matrix[3], matrix[7], matrix[11], matrix[15]),
    }
}

/// `cameraFrustum` in `render/scene/view.ts`.
pub fn camera_frustum(camera: &SceneCamera) -> Vec<Plane> {
    // `1 / Math.hypot(1, scale)` is an unfround'd double in TS; the products
    // land in f32 via the scale3/add3 fround constructors (evaluated here as
    // f64 products cast to f32, identical rounding).
    let side = |direction: Vec3, scale: f32, sign: f32| -> Plane {
        let inverse = 1.0 / (1.0 + f64::from(scale) * f64::from(scale)).sqrt();
        let factor = f64::from(scale) * inverse * f64::from(sign);
        let scale_of = |value: f32, factor: f64| (f64::from(value) * factor) as f32;
        let normal = add3(
            vec3(
                scale_of(camera.axis.forward.x, inverse),
                scale_of(camera.axis.forward.y, inverse),
                scale_of(camera.axis.forward.z, inverse),
            ),
            vec3(
                scale_of(direction.x, factor),
                scale_of(direction.y, factor),
                scale_of(direction.z, factor),
            ),
        );
        let distance = dot3(camera.origin, normal);
        Plane { normal, distance }
    };
    let mut result = vec![
        side(camera.axis.left, camera.projection[0], 1.0),
        side(camera.axis.left, camera.projection[0], -1.0),
        side(camera.axis.up, camera.projection[5], 1.0),
        side(camera.axis.up, camera.projection[5], -1.0),
    ];
    if let ClipKind::Portal { plane, .. } = &camera.clip {
        result.push(*plane);
    }
    result
}

/// `boundsInFrustum` in `render/scene/view.ts` (p-vertex test).
pub fn bounds_in_frustum(bounds: &Bounds, planes: &[Plane]) -> bool {
    for plane in planes {
        let x = if plane.normal.x >= 0.0 {
            bounds.max.x
        } else {
            bounds.min.x
        };
        let y = if plane.normal.y >= 0.0 {
            bounds.max.y
        } else {
            bounds.min.y
        };
        let z = if plane.normal.z >= 0.0 {
            bounds.max.z
        } else {
            bounds.min.z
        };
        let dot = f64::from(x) * f64::from(plane.normal.x)
            + f64::from(y) * f64::from(plane.normal.y)
            + f64::from(z) * f64::from(plane.normal.z);
        if dot < f64::from(plane.distance) {
            return false;
        }
    }
    true
}

/// `farClip` in `render/scene/view.ts`: max corner distance (fround once).
pub fn far_clip(origin: Vec3, bounds: &Bounds) -> f32 {
    let mut maximum = 0.0f32;
    for &x in &[bounds.min.x, bounds.max.x] {
        for &y in &[bounds.min.y, bounds.max.y] {
            for &z in &[bounds.min.z, bounds.max.z] {
                let relative = sub3(vec3(x, y, z), origin);
                maximum = maximum.max(dot3(relative, relative));
            }
        }
    }
    maximum.sqrt()
}

/// `portalClipPlane` in `render/scene/view.ts`. Divisions are unfround'd
/// doubles in TS, so the result is f64 (`Vec4f64`), not the f32 `Vec4`.
pub fn portal_clip_plane(camera: &SceneCamera) -> Option<crate::vmath::Vec4f64> {
    let ClipKind::Portal { plane, .. } = &camera.clip else {
        return None;
    };
    let projection = &camera.projection;
    let a = dot3(camera.axis.forward, plane.normal);
    let b = dot3(camera.axis.left, plane.normal);
    let c = dot3(camera.axis.up, plane.normal);
    // Divisions are unfround'd doubles in TS; computed in f64, stored f32.
    let d = f64::from((dot3(plane.normal, camera.origin) - plane.distance) as f32);
    Some(crate::vmath::Vec4f64 {
        x: f64::from(-b) / f64::from(projection[0]),
        y: f64::from(c) / f64::from(projection[5]),
        z: d / f64::from(projection[14]),
        w: f64::from(a) + (d * f64::from(projection[10])) / f64::from(projection[14]),
    })
}

/// `worldVector` in `render/scene/view.ts`.
pub fn world_vector(point: Vec3, model: &ViewModelTransform) -> Result<Vec3, String> {
    let scale = model_scale(model)?;
    Ok(add3(
        add3(
            scale3(model.axis.forward, point.x * scale),
            scale3(model.axis.left, point.y * scale),
        ),
        scale3(model.axis.up, point.z * scale),
    ))
}

/// `worldPoint` in `render/scene/view.ts`.
pub fn world_point(point: Vec3, model: &ViewModelTransform) -> Result<Vec3, String> {
    Ok(add3(model.origin, world_vector(point, model)?))
}

#[cfg(test)]
mod tests;
