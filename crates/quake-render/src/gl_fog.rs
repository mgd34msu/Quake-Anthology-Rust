// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 depth-snapshot and ordered global/height/sky fog passes.
//! Port of `src/render/gl/fog.ts` (`Q2FogPass.draw` planner).
//!
//! The GL state save/restore, texture copy and fullscreen-quad emission
//! are staged out until the GL symbols land; this module carries the
//! planner: the skip gate, viewport/projection validation, and the
//! per-pass uniform values.

use crate::gl_fog_shader::FogPassKind;
use crate::submissions::{SceneCamera, SceneQ2Fog};
use quake_contracts::math::Vec3;

fn range_error(message: &str) -> String {
    format!("RangeError: {message}")
}

/// Per-pass uniform values (`Q2FogPass.draw` in `render/gl/fog.ts`).
#[derive(Debug, Clone, PartialEq)]
pub struct FogPassUniforms {
    pub kind: FogPassKind,
    pub far_depth: f64,
    /// `u_proj` (a, b, 0, 0) for the global/height passes.
    pub proj: Option<(f64, f64)>,
    /// `u_fog_color` (u_fog_color.w is density/64 or skyFactor).
    pub fog_color: Option<(f64, f64, f64, f64)>,
    pub vieworg: Option<Vec3>,
    pub forward: Option<Vec3>,
    pub right: Option<Vec3>,
    pub up: Option<Vec3>,
    pub tan: Option<(f64, f64)>,
    pub hf_start: Option<(f64, f64, f64, f64)>,
    pub hf_end: Option<(f64, f64, f64, f64)>,
    pub hf_density: Option<f64>,
    pub hf_falloff: Option<f64>,
}

/// Fog-plan gate: global, height and sky passes in order, each with its
/// skip rule applied.
pub fn fog_passes(
    camera: &SceneCamera,
    fog: &SceneQ2Fog,
    far_depth: f64,
    sky_drawn: bool,
    target: (u32, u32),
) -> Result<Vec<FogPassUniforms>, String> {
    if fog.density <= 0.0
        && (fog.height_density <= 0.0 || fog.falloff <= 0.0)
        && (fog.sky_factor <= 0.0 || !sky_drawn)
    {
        return Ok(vec![]);
    }
    let rect = &camera.viewport;
    let (tw, th) = (target.0 as f64, target.1 as f64);
    let integer = |v: f64| v.is_finite() && v == v.trunc();
    if !(integer(rect.x) && integer(rect.y) && integer(rect.width) && integer(rect.height))
        || rect.x < 0.0
        || rect.y < 0.0
        || rect.width < 1.0
        || rect.height < 1.0
        || rect.x + rect.width > tw
        || rect.y + rect.height > th
    {
        return Err(range_error(
            "OpenGL fog viewport is outside its render target",
        ));
    }
    let p = |index: usize| camera.projection[index] as f64;
    if p(1) != 0.0
        || p(2) != 0.0
        || p(3) != 0.0
        || p(4) != 0.0
        || p(6) != 0.0
        || p(7) != 0.0
        || p(8) != 0.0
        || p(9) != 0.0
        || p(12) != 0.0
        || p(13) != 0.0
        || p(0) == 0.0
        || p(5) == 0.0
        || p(11) != -1.0
        || p(15) != 0.0
    {
        return Err(range_error(
            "Q2 fog requires the source symmetric perspective projection",
        ));
    }
    let (a, b) = (-p(10), -p(14));
    let (tan_x, tan_y) = (1.0 / p(0), 1.0 / p(5));
    let mut passes = Vec::new();
    if fog.density > 0.0 {
        passes.push(FogPassUniforms {
            kind: FogPassKind::Global,
            far_depth,
            proj: Some((a, b)),
            fog_color: Some((
                fog.color.x as f64,
                fog.color.y as f64,
                fog.color.z as f64,
                fog.density / 64.0,
            )),
            vieworg: None,
            forward: None,
            right: None,
            up: None,
            tan: None,
            hf_start: None,
            hf_end: None,
            hf_density: None,
            hf_falloff: None,
        });
    }
    if fog.height_density > 0.0 && fog.falloff > 0.0 {
        let axis = &camera.axis;
        passes.push(FogPassUniforms {
            kind: FogPassKind::Height,
            far_depth,
            proj: Some((a, b)),
            fog_color: None,
            vieworg: Some(camera.origin),
            forward: Some(axis.forward),
            right: Some(Vec3 {
                x: -axis.left.x,
                y: -axis.left.y,
                z: -axis.left.z,
            }),
            up: Some(axis.up),
            tan: Some((tan_x, tan_y)),
            hf_start: Some((
                fog.height_start_color.x as f64,
                fog.height_start_color.y as f64,
                fog.height_start_color.z as f64,
                fog.height_start_distance,
            )),
            hf_end: Some((
                fog.height_end_color.x as f64,
                fog.height_end_color.y as f64,
                fog.height_end_color.z as f64,
                fog.height_end_distance,
            )),
            hf_density: Some(fog.height_density),
            hf_falloff: Some(fog.falloff),
        });
    }
    if fog.sky_factor > 0.0 && sky_drawn {
        passes.push(FogPassUniforms {
            kind: FogPassKind::Sky,
            far_depth,
            proj: None,
            fog_color: Some((
                fog.color.x as f64,
                fog.color.y as f64,
                fog.color.z as f64,
                fog.sky_factor,
            )),
            vieworg: None,
            forward: None,
            right: None,
            up: None,
            tan: None,
            hf_start: None,
            hf_end: None,
            hf_density: None,
            hf_falloff: None,
        });
    }
    Ok(passes)
}

#[cfg(test)]
mod tests;
