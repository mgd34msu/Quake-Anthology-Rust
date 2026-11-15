// SPDX-License-Identifier: GPL-2.0-or-later
//! OpenGL renderer translation surface.
//! Port of `src/render/gl/renderer.ts` (validation, opacity planning,
//! prepared-draw phase machine and immediate-op CPU gates).
//!
//! All GL symbol calls (state, matrices, pointers, uploads, draws,
//! readbacks) are staged out until the GL symbols land; this module
//! carries everything that does not touch them.

use crate::execution::RenderViewState;
use crate::submissions::{Rect, ShadowVolume, SkyStripVertex};
use quake_contracts::math::Vec4;

fn range_error(message: &str) -> String {
    format!("RangeError: {message}")
}

fn is_int32(value: f64) -> bool {
    value.is_finite()
        && value == value.trunc()
        && value >= -2_147_483_648.0
        && value <= 2_147_483_647.0
}

/// `gl_finite32` from `render/gl/renderer.ts` (`finite32` — the float32
/// overflow midpoint test, finite and strictly below the midpoint).
pub fn finite32(v: f64) -> bool {
    v.is_finite() && (v as f32).is_finite() && v.abs() < 3.402_823_567_797_336_6e38
}

/// Validated viewport (`beginView` in `render/gl/renderer.ts`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlViewport {
    pub x: i64,
    pub bottom: i64,
    pub width: u32,
    pub height: u32,
}

/// `beginView` validation from `render/gl/renderer.ts` (the GL calls
/// that follow are staged out).
pub fn begin_view_plan(view: &RenderViewState, height: u32) -> Result<GlViewport, String> {
    let (x, y, width, vv_height) = (
        view.viewport.x,
        view.viewport.y,
        view.viewport.width,
        view.viewport.height,
    );
    let bottom = height as f64 - y - vv_height;
    if !(is_int32(x) && is_int32(y) && is_int32(width) && is_int32(vv_height) && is_int32(bottom))
        || width < 1.0
        || vv_height < 1.0
    {
        return Err(range_error(
            "OpenGL viewport requires positive int32 dimensions",
        ));
    }
    if view
        .view_projection
        .is_some_and(|matrix| !matrix.iter().all(|v| v.is_finite()))
    {
        return Err(range_error("OpenGL view projection must be finite"));
    }
    if view.clip_plane.is_some_and(|plane| {
        !(plane.x.is_finite() && plane.y.is_finite() && plane.z.is_finite() && plane.w.is_finite())
    }) {
        return Err(range_error("OpenGL clip plane must be finite"));
    }
    if let Some(depth) = view.clear_depth {
        let color_ok = view.clear_color.is_none_or(|color| {
            color.x.is_finite()
                && color.y.is_finite()
                && color.z.is_finite()
                && color.w.is_finite()
                && finite32(color.x as f64)
                && finite32(color.y as f64)
                && finite32(color.z as f64)
                && finite32(color.w as f64)
        });
        if !depth.is_finite() || !color_ok {
            return Err(range_error("OpenGL clear values must be finite"));
        }
    }
    Ok(GlViewport {
        x: x as i64,
        bottom: bottom as i64,
        width: width as u32,
        height: vv_height as u32,
    })
}

/// `withObjectOpacity` argument validation from
/// `render/gl/renderer.ts` (the FBO wiring is staged out).
pub fn validate_object_opacity(opacity: f64, already_active: bool) -> Result<(), String> {
    if !opacity.is_finite() || opacity < 0.0 || opacity > 1.0 {
        return Err(range_error("Object opacity must be in 0..1"));
    }
    if already_active {
        return Err("Nested OpenGL object opacity is unsupported".to_string());
    }
    Ok(())
}

/// Composite scissor rectangle from `GlObjectOpacity.composite`
/// (`render/gl/object-opacity.ts` lines 228-233).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompositeRect {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

pub fn composite_rect(
    viewport: Rect,
    scissor: [i64; 4],
    width: u32,
    height: u32,
    clipped: bool,
) -> CompositeRect {
    let (width, height) = (width as f64, height as f64);
    let x = 0.0f64
        .max(viewport.x)
        .max(if clipped { scissor[0] as f64 } else { 0.0 });
    let y = 0.0f64
        .max(viewport.y)
        .max(if clipped { scissor[1] as f64 } else { 0.0 });
    let right = width.min(viewport.x + viewport.width).min(if clipped {
        scissor[0] as f64 + scissor[2] as f64
    } else {
        width
    });
    let top = height.min(viewport.y + viewport.height).min(if clipped {
        scissor[1] as f64 + scissor[3] as f64
    } else {
        height
    });
    CompositeRect {
        x: x as i64,
        y: y as i64,
        width: (right - x).max(0.0) as i64,
        height: (top - y).max(0.0) as i64,
    }
}

/// Prepared-draw phase (`prepareGeometry` in `render/gl/renderer.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreparePhase {
    Prepared,
    Active,
    Drawn,
    Cleaned,
}

/// `begin` phase transitions and their errors.
pub fn check_phase_begin(phase: PreparePhase, active_exists: bool) -> Result<(), String> {
    if phase != PreparePhase::Prepared || active_exists {
        return Err("OpenGL prepared draw is already active".to_string());
    }
    Ok(())
}

/// `applyTexture` phase transitions and their errors.
pub fn check_phase_apply(
    phase: PreparePhase,
    unit: usize,
    next_unit: usize,
    paired: bool,
) -> Result<(), String> {
    if phase != PreparePhase::Active || unit != next_unit || unit > 1 || (unit == 1 && !paired) {
        return Err("OpenGL prepared texture order is invalid".to_string());
    }
    Ok(())
}

/// `draw` phase transitions and their errors.
pub fn check_phase_draw(phase: PreparePhase, next_unit: usize, paired: bool) -> Result<(), String> {
    if phase != PreparePhase::Active || next_unit != if paired { 2 } else { 1 } {
        return Err("OpenGL prepared draw has unapplied texture slots".to_string());
    }
    Ok(())
}

/// `drawImmediate` fog/atlas interruption guards.
pub fn check_immediate_guard(op_kind: &str, active_exists: bool) -> Result<(), String> {
    if active_exists {
        return Err(match op_kind {
            "q2-fog" => "OpenGL fog cannot interrupt a prepared draw",
            "depth-atlas" => "OpenGL depth atlas cannot interrupt a prepared draw",
            _ => "OpenGL operation cannot interrupt a prepared draw",
        }
        .to_string());
    }
    Ok(())
}

/// `sky-side` strip validation from `drawImmediate`.
pub fn validate_sky_strip(strip: &[SkyStripVertex]) -> Result<(), String> {
    if strip.len() < 2 || strip.len() % 2 != 0 {
        return Err(range_error("OpenGL sky strips require paired row vertices"));
    }
    for vertex in strip {
        let finite = vertex.position.x.is_finite()
            && vertex.position.y.is_finite()
            && vertex.position.z.is_finite()
            && vertex.position.w.is_finite()
            && vertex.tex_coord.x.is_finite()
            && vertex.tex_coord.y.is_finite();
        if !finite {
            return Err(range_error("OpenGL sky vertices must be finite"));
        }
    }
    Ok(())
}

/// `shadow-volume` argument validation from `drawImmediate`.
pub fn validate_shadow_volume(volume: &ShadowVolume) -> Result<(), String> {
    for position in &volume.positions {
        if !(finite32(position.x as f64)
            && finite32(position.y as f64)
            && finite32(position.z as f64)
            && finite32(position.w as f64))
        {
            return Err(range_error("OpenGL shadow positions must be finite"));
        }
    }
    for index in &volume.indices {
        if (*index as usize) >= volume.positions.len() || *index > 0x7fff_ffff {
            return Err(range_error("OpenGL shadow vertex index is invalid"));
        }
    }
    if volume.indices.len() % 3 != 0 {
        return Err(range_error("OpenGL shadow triangles are incomplete"));
    }
    Ok(())
}

/// `shadow-finish` position validation from `drawImmediate`.
pub fn validate_shadow_finish(positions: &[Vec4]) -> Result<(), String> {
    for position in positions {
        if !(finite32(position.x as f64)
            && finite32(position.y as f64)
            && finite32(position.z as f64)
            && finite32(position.w as f64))
        {
            return Err(range_error("OpenGL shadow positions must be finite"));
        }
    }
    Ok(())
}

/// Stencil gate shared by both shadow arms (`stencilBits < 4` draws nothing).
pub fn shadow_draws(stencil_bits: u32) -> bool {
    stencil_bits >= 4
}

/// `readPixels` row flip (bottom-up GL readback → top-down pixels).
pub fn flip_read_pixels_rows(pixels: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut top_down = vec![0u8; pixels.len()];
    let row_bytes = width * 4;
    for row in 0..height {
        let source = row * row_bytes;
        let destination = (height - row - 1) * row_bytes;
        top_down[destination..destination + row_bytes]
            .copy_from_slice(&pixels[source..source + row_bytes]);
    }
    top_down
}

/// `drawShowImage` rectangle derivation (proportional 512-normed scale,
/// fround storage).
pub fn show_image_rect(
    rect: Rect,
    image: (u32, u32),
    proportional: bool,
) -> Result<(f64, f64, f64, f64), String> {
    let (width, height) = if proportional {
        (
            (rect.width * (image.0 as f64 / 512.0)) as f32,
            (rect.height * (image.1 as f64 / 512.0)) as f32,
        )
    } else {
        (rect.width as f32, rect.height as f32)
    };
    if !(finite32(rect.x)
        && finite32(rect.y)
        && finite32(width as f64)
        && finite32(height as f64)
        && finite32(rect.x + width as f64)
        && finite32(rect.y + height as f64))
    {
        return Err(range_error("OpenGL image grid rectangle must be finite"));
    }
    Ok((rect.x, rect.y, width as f64, height as f64))
}

/// `readStencilOverdraw` destination gate.
pub fn validate_stencil_destination(len: usize, width: u32, height: u32) -> Result<(), String> {
    if len < width as usize * height as usize {
        return Err(range_error("OpenGL stencil destination is too small"));
    }
    Ok(())
}

/// `readDepthPixel` coordinate gate.
pub fn validate_depth_coordinates(x: i64, y: i64, width: u32, height: u32) -> Result<(), String> {
    if x < 0 || y < 0 || x >= width as i64 || y >= height as i64 {
        return Err(range_error(
            "OpenGL depth coordinates are outside the framebuffer",
        ));
    }
    Ok(())
}

/// `setOutputGamma` prepared-draw interruption guard.
pub fn validate_gamma_not_interrupting(active_exists: bool) -> Result<(), String> {
    if active_exists {
        return Err("OpenGL gamma cannot interrupt a prepared draw".to_string());
    }
    Ok(())
}

/// `state()` destination-blend gate.
pub fn validate_blend_destination(
    destination: crate::submissions::BlendFactor,
) -> Result<(), String> {
    if destination == crate::submissions::BlendFactor::SrcAlphaSaturate {
        return Err(range_error(
            "OpenGL destination blend cannot use source alpha saturate",
        ));
    }
    Ok(())
}

/// `depthRange()` finite gate.
pub fn validate_depth_range(range: [f64; 2]) -> Result<(), String> {
    if !range[0].is_finite() || !range[1].is_finite() {
        return Err(range_error("OpenGL depth range must be finite"));
    }
    Ok(())
}

/// `polygonOffset()` finite gate.
pub fn validate_polygon_offset(offset: (f64, f64)) -> Result<(), String> {
    if !finite32(offset.0) || !finite32(offset.1) {
        return Err(range_error("OpenGL polygon offset must be finite"));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
