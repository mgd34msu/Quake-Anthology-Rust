// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease gl_shadowmap.ts depth passes, using already projected
//! caster geometry. Port of `src/render/gl/depth-atlas.ts` validation.
//!
//! The framebuffer/target/capability management is staged out until the
//! GL symbols land; pass/draw validation survives here.

use crate::gl_programs::finite_uniforms;
use crate::submissions::{DepthAtlasDraw, DepthAtlasPass};

fn range_error(message: &str) -> String {
    format!("RangeError: {message}")
}

/// `DepthAtlasTarget.draw` pass validation in `render/gl/depth-atlas.ts`.
pub fn validate_depth_atlas_pass(
    pass: &DepthAtlasPass,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let viewport = pass.viewport;
    let integer = |v: f64| v.is_finite() && v == v.trunc();
    if !(integer(viewport.x)
        && integer(viewport.y)
        && integer(viewport.width)
        && integer(viewport.height))
        || viewport.x < 0.0
        || viewport.y < 0.0
        || viewport.width <= 0.0
        || viewport.height <= 0.0
        || viewport.x + viewport.width > width as f64
        || viewport.y + viewport.height > height as f64
    {
        return Err(range_error(
            "OpenGL depth atlas viewport is outside its image",
        ));
    }
    if let Some(clear_depth) = pass.clear_depth {
        if !clear_depth.is_finite() || clear_depth < 0.0 || clear_depth > 1.0 {
            return Err(range_error("OpenGL depth atlas clear must be in 0..1"));
        }
    }
    Ok(())
}

/// `DepthAtlasTarget.draw` caster validation in
/// `render/gl/depth-atlas.ts` (previously memoised by draw identity).
pub fn validate_depth_atlas_draw(draw: &DepthAtlasDraw) -> Result<(), String> {
    if draw.indices.len() % 3 != 0 || draw.positions.len() % 4 != 0 {
        return Err(range_error("OpenGL depth atlas triangles are incomplete"));
    }
    finite_uniforms(&draw.positions)
        .map_err(|_| range_error("OpenGL depth atlas vertices must be finite float32"))?;
    let vertex_count = draw.positions.len() / 4;
    for index in &draw.indices {
        if (*index as usize) >= vertex_count || *index > 0x7fff_ffff {
            return Err(range_error("OpenGL depth atlas vertex index is invalid"));
        }
    }
    Ok(())
}

/// Full pass-set validation (pass then draws, per TS order).
pub fn validate_depth_atlas(
    passes: &[DepthAtlasPass],
    width: u32,
    height: u32,
) -> Result<(), String> {
    for pass in passes {
        validate_depth_atlas_pass(pass, width, height)?;
        for draw in &pass.draws {
            validate_depth_atlas_draw(draw)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
