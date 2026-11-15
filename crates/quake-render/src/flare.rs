// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease flare fan (pure core of `src/render/scene/flare.ts`, adapted
//! from q2repro tess.c). All math is f32 with per-operation rounding.
//! `prepareFlare` needs the ported view projector plus renderer shapes and
//! is out of scope here.

use crate::view::SceneCamera;
use quake_contracts::math::{Vec3, Vec4};
use quake_core::math::{add3, cross3, dot3, length3, normalize3, scale3, sub3, vec3};

/// `SceneFlare` in `contracts/flare.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneFlare {
    pub fade_start: f32,
    pub fade_end: f32,
    pub scale: f32,
    pub color: Vec3,
    pub rim_color: Option<Vec3>,
    pub lock_angle: bool,
}

/// `MaterialVertex` in `materials/geometry.ts` (flare-relevant subset).
#[derive(Clone, Debug, PartialEq)]
pub struct FlareVertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub tex_coord: [f32; 2],
    pub lightmap_coord: [f32; 2],
    pub color: Vec4,
}

/// `MaterialGeometry` in `materials/geometry.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct FlareGeometry {
    pub vertices: Vec<FlareVertex>,
    pub indices: Vec<usize>,
}

/// `defaultFlareImage` in `render/scene/flare.ts`.
pub fn default_flare_image(path: &str) -> bool {
    let name = path.to_lowercase().replace('\\', "/");
    name == "misc/flare.tga" || name.starts_with("sprites/psx_flare")
}

/// `flareGeometry` in `render/scene/flare.ts`.
pub fn flare_geometry(
    flare: &SceneFlare,
    origin: Vec3,
    camera: &SceneCamera,
    image_path: &str,
) -> FlareGeometry {
    let empty = || FlareGeometry {
        vertices: Vec::new(),
        indices: Vec::new(),
    };
    let delta = sub3(origin, camera.origin);
    let distance = length3(delta);
    if distance < flare.fade_start {
        return empty();
    }
    let fraction = if distance >= flare.fade_end {
        1.0
    } else {
        (distance - flare.fade_start) / (flare.fade_end - flare.fade_start)
    };
    let standard = default_flare_image(image_path);
    let size = (if standard { 50.0 } else { 25.0 }) * flare.scale;
    let direction = normalize3(delta);
    let rotated = vec3(direction.z, -direction.x, direction.y);
    let right = if flare.lock_angle {
        scale3(camera.axis.left, -1.0)
    } else {
        normalize3(sub3(rotated, scale3(direction, dot3(rotated, direction))))
    };
    let up = if flare.lock_angle {
        camera.axis.up
    } else {
        cross3(right, direction)
    };
    let alpha = ((if standard { 160.0 } else { 128.0 }) * fraction) as i64 as f32;
    let vertex = |horizontal: f32, vertical: f32, s: f32, t: f32, color: Vec3| FlareVertex {
        position: add3(
            origin,
            add3(
                scale3(right, horizontal * size),
                scale3(up, vertical * size),
            ),
        ),
        normal: scale3(direction, -1.0),
        tex_coord: [s, t],
        lightmap_coord: [0.0, 0.0],
        color: Vec4 {
            x: color.x,
            y: color.y,
            z: color.z,
            w: alpha,
        },
    };
    let rim = flare.rim_color.unwrap_or(flare.color);
    FlareGeometry {
        vertices: vec![
            vertex(0.0, 0.0, 0.5, 0.5, flare.color),
            vertex(-1.0, -1.0, 0.0, 1.0, rim),
            vertex(-1.0, 1.0, 0.0, 0.0, rim),
            vertex(1.0, 1.0, 1.0, 0.0, rim),
            vertex(1.0, -1.0, 1.0, 1.0, rim),
        ],
        indices: vec![0, 2, 3, 0, 3, 4, 0, 4, 1, 0, 1, 2],
    }
}

#[cfg(test)]
mod tests;
