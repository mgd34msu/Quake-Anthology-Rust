// SPDX-License-Identifier: GPL-2.0-or-later
//! CPU depth fog: true-color depth fog passes. Port of
//! `src/render/cpu/fog.ts` (Q1 depth fog adapted from the reference
//! port, Q2 `GL_DrawFogPass`).
//!
//! `Framebuffer` stages the `render/cpu/triangle-kernel.ts` carrier
//! (origin/stride-relative indexing over f64 depth); `byte`/`clamp`
//! are the triangle-kernel helpers, staged here until that module
//! lands. `Math.fround` is `(v as f32) as f64`.

use crate::fog::{
    global_fog_amount, height_fog_amount, height_fog_dir_z, height_fog_extinction,
    height_fog_fraction, Q1Fog,
};
use crate::submissions::{Rect, SceneCamera, SceneQ2Fog};
use crate::vmath::Vec3f64;
use quake_contracts::math::Mat4;

/// `Framebuffer` in `render/cpu/triangle-kernel.ts`: canonical home is
/// the triangle kernel; aliased here for the fog staging.
pub use crate::triangle_kernel::Framebuffer as CpuFramebuffer;

/// `clamp` in `render/cpu/triangle-kernel.ts`.
pub fn clamp(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// `byte` in `render/cpu/triangle-kernel.ts`.
pub fn byte(value: f64) -> u8 {
    (clamp(value) * 255.0).round() as u8
}

/// `eyeDepthFromWindowDepth` in `render/cpu/fog.ts`.
pub fn eye_depth_from_window_depth(
    projection: &Mat4,
    window_depth: f64,
    depth_range: [f64; 2],
) -> f64 {
    let normalized =
        ((window_depth - depth_range[0]) / (depth_range[1] - depth_range[0])) * 2.0 - 1.0;
    let p = |index: usize| projection[index] as f64;
    ((p(14) - normalized * p(15)) / (normalized * p(11) - p(10))).abs()
}

/// `output` operand of `applyQ1DepthFog` in `render/cpu/fog.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepthFogOutput {
    TrueColor,
    ClassicIndexed,
}

/// `applyQ1DepthFog` in `render/cpu/fog.ts`.
pub fn apply_q1_depth_fog(
    frame: &mut CpuFramebuffer,
    viewport: &Rect,
    projection: &Mat4,
    fog: &Q1Fog,
    sky_fraction: f64,
    output: DepthFogOutput,
    clear_depth: f64,
) -> Result<(), String> {
    if matches!(output, DepthFogOutput::ClassicIndexed) || fog.density <= 0.0 {
        return Ok(());
    }
    let p = |index: usize| projection[index];
    if p(2) != 0.0 || p(6) != 0.0 || p(3) != 0.0 || p(7) != 0.0 {
        return Err(
            "Q1 fog requires a projection whose depth is independent of eye X/Y".to_string(),
        );
    }
    let sky = clamp(sky_fraction);
    let scaled_density = fog.density / 64.0;
    let (fog_red, fog_green, fog_blue) = (fog.color.x, fog.color.y, fog.color.z);
    let mut last_depth = f64::NAN;
    let mut last_amount = 0.0f64;
    let y_start = (viewport.y as i64).max(0);
    let y_end = (frame.height as i64).min((viewport.y + viewport.height) as i64);
    let x_start = (viewport.x as i64).max(0);
    let x_end = (frame.width as i64).min((viewport.x + viewport.width) as i64);
    let mut y = y_start;
    while y < y_end {
        let mut x = x_start;
        while x < x_end {
            let index =
                (y - frame.origin_y) as usize * frame.stride + (x - frame.origin_x) as usize;
            let depth = f64::from(*frame.depth.get(index).ok_or_else(|| {
                "Q1 fog rectangle lies outside its framebuffer storage".to_string()
            })?);
            let offset = index * 4;
            let (red, green, blue) = {
                let pixels = &frame.pixels;
                (
                    *pixels.get(offset).ok_or_else(|| {
                        "Q1 fog rectangle lies outside its framebuffer storage".to_string()
                    })?,
                    *pixels.get(offset + 1).ok_or_else(|| {
                        "Q1 fog rectangle lies outside its framebuffer storage".to_string()
                    })?,
                    *pixels.get(offset + 2).ok_or_else(|| {
                        "Q1 fog rectangle lies outside its framebuffer storage".to_string()
                    })?,
                )
            };
            let mut amount = sky;
            if depth != f64::from(clear_depth as f32) {
                if depth != last_depth {
                    last_amount = global_fog_amount(
                        scaled_density,
                        eye_depth_from_window_depth(projection, depth, [0.0, 1.0]),
                    );
                    last_depth = depth;
                }
                amount = last_amount;
            }
            let (r, g, b) = (
                red as f64 / 255.0,
                green as f64 / 255.0,
                blue as f64 / 255.0,
            );
            frame.pixels[offset] = byte(r + (fog_red - r) * amount);
            frame.pixels[offset + 1] = byte(g + (fog_green - g) * amount);
            frame.pixels[offset + 2] = byte(b + (fog_blue - b) * amount);
            x += 1;
        }
        y += 1;
    }
    Ok(())
}

/// `applyQ2DepthFog` in `render/cpu/fog.ts`.
/// `alpha_bits` is 0 | 8.
pub fn apply_q2_depth_fog(
    frame: &mut CpuFramebuffer,
    camera: &SceneCamera,
    fog: &SceneQ2Fog,
    far_depth: f64,
    sky_drawn: bool,
    alpha_bits: u32,
) -> Result<(), String> {
    let viewport = &camera.viewport;
    let global = fog.density > 0.0;
    let height = fog.height_density > 0.0 && fog.falloff > 0.0;
    let sky = sky_drawn && fog.sky_factor > 0.0;
    if !global && !height && !sky {
        return Ok(());
    }
    let projection = &camera.projection;
    let p = |index: usize| projection[index] as f64;
    let symmetric = p(1) == 0.0
        && p(2) == 0.0
        && p(3) == 0.0
        && p(4) == 0.0
        && p(6) == 0.0
        && p(7) == 0.0
        && p(8) == 0.0
        && p(9) == 0.0
        && p(12) == 0.0
        && p(13) == 0.0
        && p(11) == -1.0
        && p(15) == 0.0
        && p(0) != 0.0
        && p(5) != 0.0;
    if !symmetric {
        return Err("Q2 fog requires the source symmetric perspective projection".to_string());
    }
    let forward = (
        camera.axis.forward.x as f64,
        camera.axis.forward.y as f64,
        camera.axis.forward.z as f64,
    );
    let left = (
        camera.axis.left.x as f64,
        camera.axis.left.y as f64,
        camera.axis.left.z as f64,
    );
    let up = (
        camera.axis.up.x as f64,
        camera.axis.up.y as f64,
        camera.axis.up.z as f64,
    );
    let origin = (
        camera.origin.x as f64,
        camera.origin.y as f64,
        camera.origin.z as f64,
    );
    let fround = |value: f64| (value as f32) as f64;
    let a = fround(-p(10));
    let b = fround(-p(14));
    let tan_x = fround(1.0 / p(0));
    let tan_y = fround(1.0 / p(5));
    let density = fround(fog.density / 64.0);
    let threshold = fround(far_depth);
    let y_start = (viewport.y as i64).max(0);
    let y_end = (frame.height as i64).min((viewport.y + viewport.height) as i64);
    let x_start = (viewport.x as i64).max(0);
    let x_end = (frame.width as i64).min((viewport.x + viewport.width) as i64);
    let mut y = y_start;
    while y < y_end {
        let ndc_y = 1.0 - (((y as f64 + 0.5) - viewport.y) * 2.0) / viewport.height;
        let mut x = x_start;
        while x < x_end {
            let index =
                (y - frame.origin_y) as usize * frame.stride + (x - frame.origin_x) as usize;
            let stored_depth =
                f64::from(*frame.depth.get(index).ok_or_else(|| {
                    "Q2 fog rectangle lies outside its depth storage".to_string()
                })?);
            let offset = index * 4;
            let depth = fround(stored_depth);
            if depth >= threshold {
                if sky {
                    blend_fog(
                        frame,
                        offset,
                        fog.color.x as f64,
                        fog.color.y as f64,
                        fog.color.z as f64,
                        fog.sky_factor,
                        alpha_bits,
                    )?;
                }
                x += 1;
                continue;
            }
            let eye_w = b / (a - (2.0 * depth - 1.0));
            let frag_depth = depth * eye_w;
            if global {
                blend_fog(
                    frame,
                    offset,
                    fog.color.x as f64,
                    fog.color.y as f64,
                    fog.color.z as f64,
                    global_fog_amount(density, frag_depth),
                    alpha_bits,
                )?;
            }
            if height {
                let ndc_x = ((x as f64 + 0.5 - viewport.x) * 2.0) / viewport.width - 1.0;
                let ray = (
                    forward.0 - left.0 * ndc_x * tan_x + up.0 * ndc_y * tan_y,
                    forward.1 - left.1 * ndc_x * tan_x + up.1 * ndc_y * tan_y,
                    forward.2 - left.2 * ndc_x * tan_x + up.2 * ndc_y * tan_y,
                );
                let world = Vec3f64 {
                    x: origin.0 + ray.0 * eye_w,
                    y: origin.1 + ray.1 * eye_w,
                    z: origin.2 + ray.2 * eye_w,
                };
                let dx = world.x - origin.0;
                let dy = world.y - origin.1;
                let dz = world.z - origin.2;
                let distance = (dx * dx + dy * dy + dz * dz).sqrt();
                let direction_z =
                    height_fog_dir_z(if distance == 0.0 { 0.0 } else { dz / distance });
                let extinction = height_fog_extinction(
                    origin.2,
                    world.z,
                    fog.height_start_distance,
                    fog.falloff,
                    direction_z,
                );
                let fraction = height_fog_fraction(
                    world.z,
                    fog.height_start_distance,
                    fog.height_end_distance,
                );
                let height_color = |start: f32, end: f32| -> f64 {
                    (start as f64 + (end as f64 - start as f64) * fraction) * extinction
                };
                blend_fog(
                    frame,
                    offset,
                    height_color(fog.height_start_color.x, fog.height_end_color.x),
                    height_color(fog.height_start_color.y, fog.height_end_color.y),
                    height_color(fog.height_start_color.z, fog.height_end_color.z),
                    height_fog_amount(fog.height_density, frag_depth, extinction),
                    alpha_bits,
                )?;
            }
            x += 1;
        }
        y += 1;
    }
    Ok(())
}

fn blend_fog(
    frame: &mut CpuFramebuffer,
    offset: usize,
    red: f64,
    green: f64,
    blue: f64,
    amount: f64,
    alpha_bits: u32,
) -> Result<(), String> {
    let (r, g, color_b, alpha) = {
        let pixels = &frame.pixels;
        (
            *pixels.get(offset).ok_or_else(|| {
                "Q2 fog rectangle lies outside its framebuffer storage".to_string()
            })?,
            *pixels.get(offset + 1).ok_or_else(|| {
                "Q2 fog rectangle lies outside its framebuffer storage".to_string()
            })?,
            *pixels.get(offset + 2).ok_or_else(|| {
                "Q2 fog rectangle lies outside its framebuffer storage".to_string()
            })?,
            *pixels.get(offset + 3).ok_or_else(|| {
                "Q2 fog rectangle lies outside its framebuffer storage".to_string()
            })?,
        )
    };
    let factor = clamp(amount);
    let inverse = 1.0 - factor;
    frame.pixels[offset] = byte(clamp(red) * factor + (r as f64 / 255.0) * inverse);
    frame.pixels[offset + 1] = byte(clamp(green) * factor + (g as f64 / 255.0) * inverse);
    frame.pixels[offset + 2] = byte(clamp(blue) * factor + (color_b as f64 / 255.0) * inverse);
    frame.pixels[offset + 3] = if alpha_bits == 0 {
        255
    } else {
        byte(factor * factor + (alpha as f64 / 255.0) * inverse)
    };
    Ok(())
}
