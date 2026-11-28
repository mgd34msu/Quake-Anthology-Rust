// SPDX-License-Identifier: GPL-2.0-or-later
//! CPU triangle kernel: fixed-function state, texture sampling, and the
//! row loop core. Port of `src/render/cpu/triangle-kernel.ts` (CPU
//! implementation of the fixed-function state used by Quake III Arena
//! code/renderer/tr_backend.c GL_State/GL_Cull and tr_image.c
//! R_CreateImage; clipping/rasterization are new algorithm ports).
//!
//! Slice A: shared state + sampling core. The row loop
//! (`run_triangle_rows`), `write_fragment`, and the secondary
//! environment/fog fragment effects land with `lighting.ts`.

use crate::submissions::{AlphaTest, BatchFog, BlendFactor, DepthTest};
use quake_contracts::math::{Vec2, Vec4};

/// `ImageInternalFormat` in `render/cpu/triangle-kernel.ts`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImageInternalFormat {
    Rgb8,
    Rgba8,
}

/// `Sample` in `render/cpu/triangle-kernel.ts`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

/// `LITTLE_ENDIAN` in `render/cpu/triangle-kernel.ts`.
#[cfg(target_endian = "little")]
pub const LITTLE_ENDIAN: bool = true;
#[cfg(not(target_endian = "little"))]
pub const LITTLE_ENDIAN: bool = false;

/// `clamp` in `render/cpu/triangle-kernel.ts`.
pub fn clamp(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// Fast `f32` clamp for SIMD-friendly inner scanline loops.
#[inline(always)]
pub fn clamp_f32(value: f32) -> f32 {
    value.clamp(0.0, 1.0)
}

/// Fast `f32` packed RGBA8 color word (avoids `f64` round/cast overhead in hot span loops).
#[inline(always)]
pub fn color_word_f32(r: f32, g: f32, b: f32, a: f32) -> i32 {
    let rb = (clamp_f32(r) * 255.0 + 0.5) as u32;
    let gb = (clamp_f32(g) * 255.0 + 0.5) as u32;
    let bb = (clamp_f32(b) * 255.0 + 0.5) as u32;
    let ab = (clamp_f32(a) * 255.0 + 0.5) as u32;
    if LITTLE_ENDIAN {
        (rb | (gb << 8) | (bb << 16) | (ab << 24)) as i32
    } else {
        ((rb << 24) | (gb << 16) | (bb << 8) | ab) as i32
    }
}

/// `byte` in `render/cpu/triangle-kernel.ts`.
pub fn byte(value: f64) -> u32 {
    (clamp(value) * 255.0).round() as u32
}

/// `colorWord` in `render/cpu/triangle-kernel.ts`.
pub fn color_word(r: f64, g: f64, b: f64, a: f64) -> i32 {
    if LITTLE_ENDIAN {
        (byte(r) | (byte(g) << 8) | (byte(b) << 16) | (byte(a) << 24)) as i32
    } else {
        ((byte(r) << 24) | (byte(g) << 16) | (byte(b) << 8) | byte(a)) as i32
    }
}

fn factor(
    kind: BlendFactor,
    source: f64,
    destination: f64,
    source_alpha: f64,
    destination_alpha: f64,
    alpha_channel: bool,
) -> f64 {
    match kind {
        BlendFactor::Zero => 0.0,
        BlendFactor::One => 1.0,
        BlendFactor::SrcColor => source,
        BlendFactor::OneMinusSrcColor => 1.0 - source,
        BlendFactor::DstColor => destination,
        BlendFactor::OneMinusDstColor => 1.0 - destination,
        BlendFactor::SrcAlpha => source_alpha,
        BlendFactor::OneMinusSrcAlpha => 1.0 - source_alpha,
        BlendFactor::DstAlpha => destination_alpha,
        BlendFactor::OneMinusDstAlpha => 1.0 - destination_alpha,
        BlendFactor::SrcAlphaSaturate => {
            if alpha_channel {
                1.0
            } else {
                source_alpha.min(1.0 - destination_alpha)
            }
        }
    }
}

/// `blend` in `render/cpu/triangle-kernel.ts`.
pub fn blend(
    source: f64,
    destination: f64,
    source_alpha: f64,
    destination_alpha: f64,
    blend_source: BlendFactor,
    blend_destination: BlendFactor,
    alpha_channel: bool,
) -> u32 {
    byte(
        source
            * factor(
                blend_source,
                source,
                destination,
                source_alpha,
                destination_alpha,
                alpha_channel,
            )
            + destination
                * factor(
                    blend_destination,
                    source,
                    destination,
                    source_alpha,
                    destination_alpha,
                    alpha_channel,
                ),
    )
}

/// `passesAlpha` in `render/cpu/triangle-kernel.ts`.
pub fn passes_alpha(alpha: f64, test: AlphaTest) -> bool {
    match test {
        AlphaTest::None => true,
        AlphaTest::Gt0 => alpha > 0.0,
        AlphaTest::Lt128 => alpha < 0.5,
        AlphaTest::Ge128 => alpha >= 0.5,
    }
}

/// Texture environment (`TextureBundle["environment"]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TextureEnvironment {
    Modulate,
    Add,
    Replace,
}

/// `textureColor` in `render/cpu/triangle-kernel.ts`.
pub fn texture_color(previous: f64, texel: f64, environment: TextureEnvironment) -> f64 {
    match environment {
        TextureEnvironment::Modulate => previous * texel,
        TextureEnvironment::Add => clamp(previous + texel),
        TextureEnvironment::Replace => texel,
    }
}

/// `TextureStorage` in `render/cpu/triangle-kernel.ts`.
#[derive(Debug, Clone, PartialEq)]
pub struct TextureStorage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub internal_format: ImageInternalFormat,
    pub has_alpha: bool,
    pub component_maximum: f64,
}

/// `UploadedTexture` in `render/cpu/triangle-kernel.ts`.
#[derive(Debug, Clone, PartialEq)]
pub struct UploadedTexture {
    pub internal_format: ImageInternalFormat,
    pub wrap_repeat: bool,
    pub minify_linear: bool,
    pub magnify_linear: bool,
    pub mipmapping: Mipmapping,
    pub magnification_limit: f64,
    pub levels: Vec<TextureStorage>,
    pub border_color: Vec4,
}

/// `ConstantTexture` in `render/cpu/triangle-kernel.ts`.
#[derive(Debug, Clone, PartialEq)]
pub struct ConstantTexture {
    pub internal_format: ImageInternalFormat,
    pub sample: Sample,
}

/// Mipmapping mode in `render/cpu/triangle-kernel.ts`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mipmapping {
    None,
    Nearest,
    Linear,
}

/// `BoundTexture` in `render/cpu/triangle-kernel.ts`.
#[derive(Debug, Clone, PartialEq)]
pub enum BoundTexture {
    Uploaded(std::sync::Arc<UploadedTexture>),
    Constant(ConstantTexture),
    Incomplete,
}

/// `textureHasAlpha` in `render/cpu/triangle-kernel.ts`.
pub fn texture_has_alpha(internal_format: ImageInternalFormat) -> bool {
    matches!(internal_format, ImageInternalFormat::Rgba8)
}

fn wrap_texel(index: i64, size: i64) -> i64 {
    // UVs were reduced to [0,1), so bilinear neighbors are at most one
    // texel outside.
    if index < 0 {
        index + size
    } else if index >= size {
        index - size
    } else {
        index
    }
}

/// `sampleLevelRepeat` in `render/cpu/triangle-kernel.ts`.
fn sample_level_repeat(
    texture: &TextureStorage,
    u: f64,
    v: f64,
    linear: bool,
    output: &mut Sample,
) {
    let width = texture.width as i64;
    let height = texture.height as i64;
    let data = &texture.pixels;
    let maximum = texture.component_maximum;
    let u = u - u.floor();
    let v = v - v.floor();
    let byte_at = |offset: i64| -> f64 {
        let index = offset as usize;
        if index < data.len() {
            data[index] as f64
        } else {
            0.0
        }
    };
    if !linear {
        let x = (width - 1).min((u * width as f64).floor() as i64);
        let y = (height - 1).min((v * height as f64).floor() as i64);
        let offset = (y * width + x) * 4;
        output.r = byte_at(offset) / maximum;
        output.g = byte_at(offset + 1) / maximum;
        output.b = byte_at(offset + 2) / maximum;
        output.a = byte_at(offset + 3) / maximum;
        return;
    }
    let x = u * width as f64 - 0.5;
    let y = v * height as f64 - 0.5;
    let mut x0 = x.floor() as i64;
    let mut y0 = y.floor() as i64;
    let fx = x - x0 as f64;
    let fy = y - y0 as f64;
    let mut x1 = x0 + 1;
    let mut y1 = y0 + 1;
    if (width & (width - 1)) == 0 && (height & (height - 1)) == 0 {
        x0 &= width - 1;
        x1 &= width - 1;
        y0 &= height - 1;
        y1 &= height - 1;
    } else {
        x0 = wrap_texel(x0, width);
        x1 = wrap_texel(x1, width);
        y0 = wrap_texel(y0, height);
        y1 = wrap_texel(y1, height);
    }
    let w00 = ((1.0 - fx) * (1.0 - fy)) / maximum;
    let w10 = (fx * (1.0 - fy)) / maximum;
    let w01 = ((1.0 - fx) * fy) / maximum;
    let w11 = (fx * fy) / maximum;
    let p00 = (y0 * width + x0) * 4;
    let p10 = (y0 * width + x1) * 4;
    let p01 = (y1 * width + x0) * 4;
    let p11 = (y1 * width + x1) * 4;
    output.r = byte_at(p00) * w00 + byte_at(p10) * w10 + byte_at(p01) * w01 + byte_at(p11) * w11;
    output.g = byte_at(p00 + 1) * w00
        + byte_at(p10 + 1) * w10
        + byte_at(p01 + 1) * w01
        + byte_at(p11 + 1) * w11;
    output.b = byte_at(p00 + 2) * w00
        + byte_at(p10 + 2) * w10
        + byte_at(p01 + 2) * w01
        + byte_at(p11 + 2) * w11;
    output.a = if texture.has_alpha {
        byte_at(p00 + 3) * w00
            + byte_at(p10 + 3) * w10
            + byte_at(p01 + 3) * w01
            + byte_at(p11 + 3) * w11
    } else {
        1.0
    };
}

/// `sampleLevel` in `render/cpu/triangle-kernel.ts`.
fn sample_level(
    texture: &TextureStorage,
    border: Vec4,
    u: f64,
    v: f64,
    wrap_repeat: bool,
    linear: bool,
    output: &mut Sample,
) {
    if wrap_repeat {
        sample_level_repeat(texture, u, v, linear, output);
        return;
    }
    let width = texture.width as i64;
    let height = texture.height as i64;
    let data = &texture.pixels;
    let maximum = texture.component_maximum;
    let u = clamp(u);
    let v = clamp(v);
    let byte_at = |offset: i64| -> f64 {
        let index = offset as usize;
        if index < data.len() {
            data[index] as f64
        } else {
            0.0
        }
    };
    if !linear {
        let x = (width - 1).min((u * width as f64).floor() as i64);
        let y = (height - 1).min((v * height as f64).floor() as i64);
        let offset = (y * width + x) * 4;
        output.r = byte_at(offset) / maximum;
        output.g = byte_at(offset + 1) / maximum;
        output.b = byte_at(offset + 2) / maximum;
        output.a = byte_at(offset + 3) / maximum;
        return;
    }
    let x = u * width as f64 - 0.5;
    let y = v * height as f64 - 0.5;
    let x0 = x.floor() as i64;
    let y0 = y.floor() as i64;
    let fx = x - x0 as f64;
    let fy = y - y0 as f64;
    let x1 = x0 + 1;
    let y1 = y0 + 1;
    let w00 = ((1.0 - fx) * (1.0 - fy)) / maximum;
    let w10 = (fx * (1.0 - fy)) / maximum;
    let w01 = ((1.0 - fx) * fy) / maximum;
    let w11 = (fx * fy) / maximum;
    let has_border = x0 < 0 || y0 < 0 || x1 >= width || y1 >= height;
    let mut border_weight = 0.0;
    if has_border {
        // A negative offset denotes a GL_CLAMP border tap, not the nearest
        // edge texel.
        let offsets: [i64; 4] = [
            if x0 < 0 || y0 < 0 {
                -1
            } else {
                (y0 * width + x0) * 4
            },
            if x1 >= width || y0 < 0 {
                -1
            } else {
                (y0 * width + x1) * 4
            },
            if x0 < 0 || y1 >= height {
                -1
            } else {
                (y1 * width + x0) * 4
            },
            if x1 >= width || y1 >= height {
                -1
            } else {
                (y1 * width + x1) * 4
            },
        ];
        let weights = [w00, w10, w01, w11];
        let (mut r, mut g, mut b, mut a) = (0.0, 0.0, 0.0, 0.0);
        for index in 0..4 {
            let tap_offset = offsets[index];
            let weight = weights[index];
            if tap_offset < 0 {
                continue;
            }
            r += byte_at(tap_offset) * weight;
            g += byte_at(tap_offset + 1) * weight;
            b += byte_at(tap_offset + 2) * weight;
            a += byte_at(tap_offset + 3) * weight;
        }
        border_weight = ((if offsets[0] < 0 { w00 } else { 0.0 })
            + (if offsets[1] < 0 { w10 } else { 0.0 })
            + (if offsets[2] < 0 { w01 } else { 0.0 })
            + (if offsets[3] < 0 { w11 } else { 0.0 }))
            * maximum;
        output.r = r;
        output.g = g;
        output.b = b;
        output.a = if texture.has_alpha { a } else { 1.0 };
        // `Math.fround` in TS rounds to f32 and back; staged `Vec4` is
        // already f32, so the widening is exact.
        output.r += border.x as f64 * border_weight;
        output.g += border.y as f64 * border_weight;
        output.b += border.z as f64 * border_weight;
        if texture.has_alpha {
            output.a += border.w as f64 * border_weight;
        }
    } else {
        let p00 = (y0 * width + x0) * 4;
        let p10 = (y0 * width + x1) * 4;
        let p01 = (y1 * width + x0) * 4;
        let p11 = (y1 * width + x1) * 4;
        output.r =
            byte_at(p00) * w00 + byte_at(p10) * w10 + byte_at(p01) * w01 + byte_at(p11) * w11;
        output.g = byte_at(p00 + 1) * w00
            + byte_at(p10 + 1) * w10
            + byte_at(p01 + 1) * w01
            + byte_at(p11 + 1) * w11;
        output.b = byte_at(p00 + 2) * w00
            + byte_at(p10 + 2) * w10
            + byte_at(p01 + 2) * w01
            + byte_at(p11 + 2) * w11;
        output.a = if texture.has_alpha {
            byte_at(p00 + 3) * w00
                + byte_at(p10 + 3) * w10
                + byte_at(p01 + 3) * w01
                + byte_at(p11 + 3) * w11
        } else {
            1.0
        };
        let _ = border_weight;
    }
}

fn derivative_length(x: f64, y: f64) -> f64 {
    if x == 0.0 {
        y.abs()
    } else if y == 0.0 {
        x.abs()
    } else {
        x.hypot(y)
    }
}

const NEAREST_MIP_GUARD: f64 = 2.3283064365386963e-10;
const MIN_NEAREST_COMPONENT: f64 = 6.223_015_302_279_57e-61;
const MAX_NEAREST_COMPONENT: f64 = 1.6069380442589903e60;

fn nearest_rho_estimate(x_u: f64, x_v: f64, y_u: f64, y_v: f64) -> f64 {
    let ax_u = x_u.abs();
    let ax_v = x_v.abs();
    let ay_u = y_u.abs();
    let ay_v = y_v.abs();
    let plausible = |a: f64| -> bool {
        a == 0.0 || (MIN_NEAREST_COMPONENT..=MAX_NEAREST_COMPONENT).contains(&a)
    };
    if plausible(ax_u) && plausible(ax_v) && plausible(ay_u) && plausible(ay_v) {
        return (x_u * x_u + x_v * x_v).max(y_u * y_u + y_v * y_v).sqrt();
    }
    0.0
}

/// `TexturePlaneDerivative` in `render/cpu/triangle-kernel.ts`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TexturePlaneDerivative {
    pub u_anchor: f64,
    pub v_anchor: f64,
    pub u_dx: f64,
    pub v_dx: f64,
    pub q_dx: f64,
    pub u_dy: f64,
    pub v_dy: f64,
    pub q_dy: f64,
}

/// `NearestMipCursor` in `render/cpu/triangle-kernel.ts`.
#[derive(Debug, Clone)]
pub struct NearestMipCursor {
    pub texture_index: usize,
    pub selected: usize,
    pub lower_squared: f64,
    pub upper_squared: f64,
}

#[allow(clippy::too_many_arguments)]
fn sample_bound_components(
    texture: &UploadedTexture,
    u: f64,
    v: f64,
    rho: Option<f64>,
    output: &mut Sample,
    x_u: f64,
    x_v: f64,
    y_u: f64,
    y_v: f64,
) -> Result<(), String> {
    let (mut rho, estimated) = match rho {
        Some(rho) => (rho, false),
        None => {
            let estimate = if texture.mipmapping == Mipmapping::Nearest {
                nearest_rho_estimate(x_u, x_v, y_u, y_v)
            } else {
                0.0
            };
            if estimate > 0.0
                && (estimate * (1.0 + NEAREST_MIP_GUARD) <= texture.magnification_limit
                    || estimate * (1.0 - NEAREST_MIP_GUARD) > texture.magnification_limit)
            {
                (estimate, true)
            } else {
                (
                    derivative_length(x_u, x_v).max(derivative_length(y_u, y_v)),
                    false,
                )
            }
        }
    };
    // OpenGL 2.1 equations 3.18, 3.27-3.29. This CPU profile uses ideal
    // rho; drivers may approximate it, so LOD is deterministic rather
    // than driver exact.
    if rho <= texture.magnification_limit {
        sample_level(
            &texture.levels[0],
            texture.border_color,
            u,
            v,
            texture.wrap_repeat,
            texture.magnify_linear,
            output,
        );
        return Ok(());
    }
    if texture.mipmapping == Mipmapping::None {
        sample_level(
            &texture.levels[0],
            texture.border_color,
            u,
            v,
            texture.wrap_repeat,
            texture.minify_linear,
            output,
        );
        return Ok(());
    }
    let last_level = texture.levels.len() as i64 - 1;
    let mut lambda = (last_level as f64).min(rho.log2());
    if estimated {
        let shifted = lambda + 0.5;
        let fraction = shifted - shifted.floor();
        if !(fraction > NEAREST_MIP_GUARD && 1.0 - fraction > NEAREST_MIP_GUARD) {
            rho = derivative_length(x_u, x_v).max(derivative_length(y_u, y_v));
            lambda = (last_level as f64).min(rho.log2());
        }
    }
    let between_levels = texture.mipmapping == Mipmapping::Linear;
    let selected = if between_levels {
        lambda.floor() as i64
    } else {
        (lambda + 0.5).ceil() as i64 - 1
    };
    let selected = selected.max(0) as usize;
    let first = texture.levels.get(selected);
    let Some(first) = first else {
        return Err("Texture LOD is outside its complete mip chain".to_string());
    };
    sample_level(
        first,
        texture.border_color,
        u,
        v,
        texture.wrap_repeat,
        texture.minify_linear,
        output,
    );
    let fraction = lambda - selected as f64;
    if !between_levels || fraction == 0.0 {
        return Ok(());
    }
    let second = texture.levels.get(selected + 1);
    let Some(second) = second else {
        return Err("Texture LOD blend is outside its complete mip chain".to_string());
    };
    let (r, g, b, a) = (output.r, output.g, output.b, output.a);
    sample_level(
        second,
        texture.border_color,
        u,
        v,
        texture.wrap_repeat,
        texture.minify_linear,
        output,
    );
    output.r = r * (1.0 - fraction) + output.r * fraction;
    output.g = g * (1.0 - fraction) + output.g * fraction;
    output.b = b * (1.0 - fraction) + output.b * fraction;
    output.a = a * (1.0 - fraction) + output.a * fraction;
    Ok(())
}

/// `sampleBound` in `render/cpu/triangle-kernel.ts`.
pub fn sample_bound(
    texture: &BoundTexture,
    u: f64,
    v: f64,
    rho: f64,
    output: &mut Sample,
) -> Result<(), String> {
    match texture {
        BoundTexture::Constant(texture) => {
            output.r = texture.sample.r;
            output.g = texture.sample.g;
            output.b = texture.sample.b;
            output.a = texture.sample.a;
            Ok(())
        }
        BoundTexture::Incomplete => unreachable!("incomplete filtered by caller"),
        BoundTexture::Uploaded(texture) => {
            sample_bound_components(texture, u, v, Some(rho), output, 0.0, 0.0, 0.0, 0.0)
        }
    }
}

fn sample_perspective_bound(
    texture: &UploadedTexture,
    u: f64,
    v: f64,
    reciprocal: f64,
    derivative: &TexturePlaneDerivative,
    output: &mut Sample,
) -> Result<(), String> {
    if texture.mipmapping == Mipmapping::None {
        sample_level(
            &texture.levels[0],
            texture.border_color,
            derivative.u_anchor + u,
            derivative.v_anchor + v,
            texture.wrap_repeat,
            texture.magnify_linear,
            output,
        );
        return Ok(());
    }
    let (width, height) = (
        texture.levels[0].width as f64,
        texture.levels[0].height as f64,
    );
    // u/v are the quotient relative to a per-unit anchor. The common
    // offset contributes no derivative and never enters this
    // cancellation-prone sum.
    let x_u = (derivative.u_dx - u * derivative.q_dx) * reciprocal * width;
    let x_v = (derivative.v_dx - v * derivative.q_dx) * reciprocal * height;
    let y_u = (derivative.u_dy - u * derivative.q_dy) * reciprocal * width;
    let y_v = (derivative.v_dy - v * derivative.q_dy) * reciprocal * height;
    sample_bound_components(
        texture,
        derivative.u_anchor + u,
        derivative.v_anchor + v,
        None,
        output,
        x_u,
        x_v,
        y_u,
        y_v,
    )
}

fn sample_worker_nearest(
    cursor: &mut NearestMipCursor,
    texture: &UploadedTexture,
    u: f64,
    v: f64,
    reciprocal: f64,
    derivative: &TexturePlaneDerivative,
    output: &mut Sample,
) -> Result<(), String> {
    let (width, height) = (
        texture.levels[0].width as f64,
        texture.levels[0].height as f64,
    );
    let x_u = (derivative.u_dx - u * derivative.q_dx) * reciprocal * width;
    let x_v = (derivative.v_dx - v * derivative.q_dx) * reciprocal * height;
    let y_u = (derivative.u_dy - u * derivative.q_dy) * reciprocal * width;
    let y_v = (derivative.v_dy - v * derivative.q_dy) * reciprocal * height;
    let ax_u = x_u.abs();
    let ax_v = x_v.abs();
    let ay_u = y_u.abs();
    let ay_v = y_v.abs();
    let plausible = |a: f64| -> bool {
        a == 0.0 || (MIN_NEAREST_COMPONENT..=MAX_NEAREST_COMPONENT).contains(&a)
    };
    if plausible(ax_u) && plausible(ax_v) && plausible(ay_u) && plausible(ay_v) {
        let square = (x_u * x_u + x_v * x_v).max(y_u * y_u + y_v * y_v);
        if square > cursor.lower_squared && square < cursor.upper_squared {
            let first = texture.levels.get(cursor.selected);
            let Some(first) = first else {
                return Err("Texture LOD is outside its complete mip chain".to_string());
            };
            sample_level(
                first,
                texture.border_color,
                derivative.u_anchor + u,
                derivative.v_anchor + v,
                texture.wrap_repeat,
                texture.minify_linear,
                output,
            );
            return Ok(());
        }
        let estimate = square.sqrt();
        if estimate > 0.0 {
            // Reviewed Bun/Linux math bounds enclose the original hypot
            // result here.
            let lower = estimate * (1.0 - NEAREST_MIP_GUARD);
            let upper = estimate * (1.0 + NEAREST_MIP_GUARD);
            if upper <= texture.magnification_limit {
                sample_level(
                    &texture.levels[0],
                    texture.border_color,
                    derivative.u_anchor + u,
                    derivative.v_anchor + v,
                    texture.wrap_repeat,
                    texture.magnify_linear,
                    output,
                );
                return Ok(());
            }
            if lower > texture.magnification_limit {
                let shifted = (texture.levels.len() as f64 - 1.0).min(estimate.log2()) + 0.5;
                let fraction = shifted - shifted.floor();
                if fraction > NEAREST_MIP_GUARD && 1.0 - fraction > NEAREST_MIP_GUARD {
                    let selected = ((shifted.ceil() as i64 - 1).max(0)) as usize;
                    let first = texture.levels.get(selected);
                    let Some(first) = first else {
                        return Err("Texture LOD is outside its complete mip chain".to_string());
                    };
                    cursor.selected = selected;
                    if (selected as i64) <= 30
                        && (texture.magnification_limit == 1.0
                            || texture.magnification_limit == std::f64::consts::SQRT_2)
                    {
                        let boundary = std::f64::consts::SQRT_2 * (1_i64 << selected) as f64;
                        let lower_bin = texture.magnification_limit.max(if selected == 0 {
                            0.0
                        } else {
                            boundary * 0.5 * (1.0 + 2.0 * NEAREST_MIP_GUARD)
                        });
                        let upper_bin = if selected == texture.levels.len() - 1 {
                            f64::INFINITY
                        } else {
                            boundary * (1.0 - 2.0 * NEAREST_MIP_GUARD)
                        };
                        cursor.lower_squared =
                            lower_bin * lower_bin * (1.0 + 4.0 * NEAREST_MIP_GUARD);
                        cursor.upper_squared = if upper_bin == f64::INFINITY {
                            f64::INFINITY
                        } else {
                            upper_bin * upper_bin * (1.0 - 4.0 * NEAREST_MIP_GUARD)
                        };
                    } else {
                        cursor.lower_squared = f64::INFINITY;
                        cursor.upper_squared = f64::NEG_INFINITY;
                    }
                    sample_level(
                        first,
                        texture.border_color,
                        derivative.u_anchor + u,
                        derivative.v_anchor + v,
                        texture.wrap_repeat,
                        texture.minify_linear,
                        output,
                    );
                    return Ok(());
                }
            }
        }
    }
    let rho = derivative_length(x_u, x_v).max(derivative_length(y_u, y_v));
    sample_bound_components(
        texture,
        derivative.u_anchor + u,
        derivative.v_anchor + v,
        Some(rho),
        output,
        0.0,
        0.0,
        0.0,
        0.0,
    )
}

/// `sampleLineBound` in `render/cpu/triangle-kernel.ts`.
pub fn sample_line_bound(
    texture: &BoundTexture,
    coordinate: Vec2,
    derivative: &crate::cpu_lines::LineTextureDerivative,
    output: &mut Sample,
) -> Result<(), String> {
    let rho = match texture {
        BoundTexture::Uploaded(texture) if texture.mipmapping != Mipmapping::None => {
            (derivative.ds_per_pixel * texture.levels[0].width as f64)
                .hypot(derivative.dt_per_pixel * texture.levels[0].height as f64)
        }
        _ => 0.0,
    };
    sample_bound(
        texture,
        coordinate.x as f64,
        coordinate.y as f64,
        rho,
        output,
    )
}

/// `Framebuffer` in `render/cpu/triangle-kernel.ts`.
#[derive(Debug, Clone, PartialEq)]
pub struct Framebuffer {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    pub color_words: Vec<i32>,
    pub depth: Vec<f32>,
    pub stencil: Option<Vec<u32>>,
    pub origin_x: i64,
    pub origin_y: i64,
    pub stride: usize,
}

impl Framebuffer {
    /// Fresh framebuffer with identity origin.
    pub fn new(width: usize, height: usize, clear_depth: f64) -> Self {
        Framebuffer {
            width,
            height,
            pixels: vec![0; width * height * 4],
            color_words: vec![0; width * height],
            depth: vec![clear_depth as f32; width * height],
            stencil: None,
            origin_x: 0,
            origin_y: 0,
            stride: width,
        }
    }

    /// Copy packed words into the RGBA byte plane (TS aliases them).
    pub fn sync_pixels_to_words(&mut self) {
        for (word, chunk) in self
            .color_words
            .iter()
            .zip(self.pixels.as_chunks_mut::<4>().0)
        {
            *chunk = word.to_le_bytes();
        }
    }

    /// Copy RGBA bytes into packed words (TS aliases them).
    pub fn sync_words_to_pixels(&mut self) {
        for (word, chunk) in self
            .color_words
            .iter_mut()
            .zip(self.pixels.as_chunks::<4>().0)
        {
            *word = i32::from_le_bytes(*chunk);
        }
    }
}

/// `TriangleSetup` in `render/cpu/triangle-kernel.ts` (staged; the
/// `lighting` shading step lands with `lighting.ts`).
#[derive(Debug, Clone, PartialEq)]
pub struct TriangleSetup {
    pub fog_depth_scale: f64,
    pub fog: Option<BatchFog>,
    pub luminance_alpha: bool,
    pub lighting: crate::cpu_lighting::CpuTriangleLighting,
    pub min_x: i64,
    pub max_x: i64,
    pub min_y: i64,
    pub max_y: i64,
    pub inverse_area: f64,
    pub depth_near: f64,
    pub depth_far: f64,
    pub edge_ax: f64,
    pub edge_ay: f64,
    pub edge_ac: f64,
    pub edge_bx: f64,
    pub edge_by: f64,
    pub edge_bc: f64,
    pub edge_cx: f64,
    pub edge_cy: f64,
    pub edge_cc: f64,
    pub attribute_ax: f64,
    pub attribute_ay: f64,
    pub attribute_ac: f64,
    pub attribute_bx: f64,
    pub attribute_by: f64,
    pub attribute_bc: f64,
    pub attribute_cx: f64,
    pub attribute_cy: f64,
    pub attribute_cc: f64,
    pub az: f64,
    pub bz: f64,
    pub cz: f64,
    pub polygon_depth_offset: f64,
    pub plane_depth: f64,
    pub aiw: f64,
    pub biw: f64,
    pub ciw: f64,
    pub au: f64,
    pub bu: f64,
    pub cu: f64,
    pub av: f64,
    pub bv: f64,
    pub cv: f64,
    pub au2: f64,
    pub bu2: f64,
    pub cu2: f64,
    pub av2: f64,
    pub bv2: f64,
    pub cv2: f64,
    pub ar: f64,
    pub br: f64,
    pub cr: f64,
    pub ag: f64,
    pub bg: f64,
    pub cg: f64,
    pub ab: f64,
    pub bb: f64,
    pub cb: f64,
    pub aa: f64,
    pub ba: f64,
    pub ca: f64,
    pub edge_a_inclusive: bool,
    pub edge_b_inclusive: bool,
    pub edge_c_inclusive: bool,
    pub white: bool,
    pub depth_write: bool,
    pub stencil_enabled: bool,
    pub color_write: bool,
    pub texture_consumed: bool,
    pub primary_alpha: bool,
    pub secondary_alpha: bool,
    pub constant_depth: bool,
    pub width: i64,
    pub height: i64,
    pub blend_source: BlendFactor,
    pub blend_destination: BlendFactor,
    pub alpha_bits: u32,
    pub blending: Blending,
    pub depth_test: DepthTest,
    pub alpha_test: AlphaTest,
    pub secondary_environment: Option<TextureEnvironment>,
    pub texture: BoundTexture,
    pub secondary_texture: BoundTexture,
    pub derivative: TexturePlaneDerivative,
    pub secondary_derivative: TexturePlaneDerivative,
    pub stencil_function: StencilFunction,
    pub stencil_compare_mask: u32,
    pub stencil_write_mask: u32,
    pub stencil_maximum: u32,
    pub stencil_depth_fail: StencilOperation,
    pub stencil_depth_pass: StencilOperation,
}

/// Triangle blending mode in `TriangleSetup` (`render/cpu/triangle-kernel.ts`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Blending {
    Opaque,
    Alpha,
    Add,
    Multiply,
    DstColorInverseDstAlpha,
    General,
}

/// Stencil function in `TriangleSetup`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StencilFunction {
    Always,
    Nonzero,
}

/// Stencil operation in `TriangleSetup`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StencilOperation {
    Keep,
    Increment,
    Decrement,
}

/// `stencilFragment` in `render/cpu/triangle-kernel.ts`.
pub fn stencil_fragment(
    stencil: &mut Option<Vec<u32>>,
    index: usize,
    depth_passed: bool,
    function: StencilFunction,
    compare_mask: u32,
    write_mask: u32,
    maximum: u32,
    depth_fail: StencilOperation,
    depth_pass: StencilOperation,
) -> Result<bool, String> {
    let Some(stencil) = stencil else {
        return Err("Stencil test has no configured storage".to_string());
    };
    let Some(previous) = stencil.get(index).copied() else {
        return Err("RangeError: Fragment is outside the stencil buffer".to_string());
    };
    if function == StencilFunction::Nonzero && (previous & compare_mask) == 0 {
        return Ok(false);
    }
    let operation = if depth_passed { depth_pass } else { depth_fail };
    let next = match operation {
        StencilOperation::Increment => maximum.min(previous + 1),
        StencilOperation::Decrement => previous.saturating_sub(1),
        StencilOperation::Keep => previous,
    };
    stencil[index] = (previous & !write_mask) | (next & write_mask);
    Ok(depth_passed)
}

// ---------------------------------------------------------------------------
// Row loop (`runTriangleRows`) and fragment write-out
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
struct RowSpan {
    min: i64,
    max: i64,
}

fn trim_span(span: &mut RowSpan, slope: f64, row: f64, constant: f64, inclusive: bool) {
    if span.min > span.max {
        return;
    }
    if slope == 0.0 {
        let value = row + constant;
        if value < 0.0 || (value == 0.0 && !inclusive) {
            span.max = span.min - 1;
        }
        return;
    }
    let crossing = -(row + constant) / slope - 0.5;
    // Algebra locates the crossing; the original edge expression corrects
    // rounding and lower-left equality at the boundary. The expression is
    // monotone across the row, so every pixel in the resulting span is
    // covered.
    if slope > 0.0 {
        let mut min = span.min.max((span.max + 1).min(crossing.floor() as i64));
        while min > span.min {
            let value = slope * (min as f64 - 0.5) + row + constant;
            if !(value > 0.0 || (value == 0.0 && inclusive)) {
                break;
            }
            min -= 1;
        }
        while min <= span.max {
            let value = slope * (min as f64 + 0.5) + row + constant;
            if value > 0.0 || (value == 0.0 && inclusive) {
                break;
            }
            min += 1;
        }
        span.min = min;
    } else {
        let mut max = (span.min - 1).max(span.max.min(crossing.ceil() as i64));
        while max < span.max {
            let value = slope * (max as f64 + 1.5) + row + constant;
            if !(value > 0.0 || (value == 0.0 && inclusive)) {
                break;
            }
            max += 1;
        }
        while max >= span.min {
            let value = slope * (max as f64 + 0.5) + row + constant;
            if value > 0.0 || (value == 0.0 && inclusive) {
                break;
            }
            max -= 1;
        }
        span.max = max;
    }
}

#[allow(clippy::too_many_arguments)]
fn write_fragment(
    framebuffer: &mut Framebuffer,
    alpha_bits: u32,
    pixel: usize,
    r: f64,
    g: f64,
    blue: f64,
    alpha: f64,
    blend_source: BlendFactor,
    blend_destination: BlendFactor,
    mode: Blending,
) -> Result<(), String> {
    let r = clamp(r);
    let g = clamp(g);
    let blue = clamp(blue);
    let alpha = clamp(alpha);
    let destination = *framebuffer
        .color_words
        .get(pixel)
        .ok_or_else(|| "Fragment is outside the color buffer".to_string())?;
    let dr = if LITTLE_ENDIAN {
        destination & 255
    } else {
        destination >> 24
    } as f64
        / 255.0;
    let dg = if LITTLE_ENDIAN {
        (destination >> 8) & 255
    } else {
        (destination >> 16) & 255
    } as f64
        / 255.0;
    let db = if LITTLE_ENDIAN {
        (destination >> 16) & 255
    } else {
        (destination >> 8) & 255
    } as f64
        / 255.0;
    let da = if alpha_bits == 0 {
        1.0
    } else {
        let word = if LITTLE_ENDIAN {
            destination >> 24
        } else {
            destination & 255
        };
        word as f64 / 255.0
    };
    if mode == Blending::Alpha {
        let inverse_alpha = 1.0 - alpha;
        framebuffer.color_words[pixel] = color_word(
            r * alpha + dr * inverse_alpha,
            g * alpha + dg * inverse_alpha,
            blue * alpha + db * inverse_alpha,
            if alpha_bits == 0 {
                1.0
            } else {
                alpha * alpha + da * inverse_alpha
            },
        );
    } else if mode == Blending::Add {
        framebuffer.color_words[pixel] = color_word(
            r + dr,
            g + dg,
            blue + db,
            if alpha_bits == 0 { 1.0 } else { alpha + da },
        );
    } else if mode == Blending::Multiply {
        framebuffer.color_words[pixel] = color_word(
            r * dr,
            g * dg,
            blue * db,
            if alpha_bits == 0 { 1.0 } else { alpha * da },
        );
    } else if mode == Blending::DstColorInverseDstAlpha {
        let inverse = 1.0 - da;
        framebuffer.color_words[pixel] = color_word(
            r * dr + dr * inverse,
            g * dg + dg * inverse,
            blue * db + db * inverse,
            if alpha_bits == 0 {
                1.0
            } else {
                alpha * da + da * inverse
            },
        );
    } else {
        let br = blend(r, dr, alpha, da, blend_source, blend_destination, false) as u8;
        let bg = blend(g, dg, alpha, da, blend_source, blend_destination, false) as u8;
        let bb = blend(blue, db, alpha, da, blend_source, blend_destination, false) as u8;
        let ba = if alpha_bits == 0 {
            255u8
        } else {
            blend(alpha, da, alpha, da, blend_source, blend_destination, true) as u8
        };
        framebuffer.color_words[pixel] = if LITTLE_ENDIAN {
            i32::from_le_bytes([br, bg, bb, ba])
        } else {
            i32::from_be_bytes([br, bg, bb, ba])
        };
    }
    Ok(())
}

/// `runTriangleRows` in `render/cpu/triangle-kernel.ts`.
/// `sampled` is the caller-owned scratch sample (TS allocates per
/// call); Rust threads it explicitly.
pub fn run_triangle_rows(
    setup: &mut TriangleSetup,
    framebuffer: &mut Framebuffer,
    sampled: &mut Sample,
    first_y: Option<i64>,
    last_y: Option<i64>,
) -> Result<bool, String> {
    run_triangle_rows_internal(
        setup,
        framebuffer,
        sampled,
        first_y.unwrap_or(setup.min_y),
        last_y.unwrap_or(setup.max_y),
    )
}

fn run_triangle_rows_internal(
    setup: &mut TriangleSetup,
    framebuffer: &mut Framebuffer,
    sampled: &mut Sample,
    first_y: i64,
    last_y: i64,
) -> Result<bool, String> {
    let (min_x, max_x, min_y, max_y) = (setup.min_x, setup.max_x, setup.min_y, setup.max_y);
    let inverse_area = setup.inverse_area;
    let (depth_near, depth_far) = (setup.depth_near, setup.depth_far);
    let depth_range = depth_far - depth_near;
    let (edge_ax, edge_ay, edge_ac) = (setup.edge_ax, setup.edge_ay, setup.edge_ac);
    let (edge_bx, edge_by, edge_bc) = (setup.edge_bx, setup.edge_by, setup.edge_bc);
    let (edge_cx, edge_cy, edge_cc) = (setup.edge_cx, setup.edge_cy, setup.edge_cc);
    let (attribute_ax, attribute_ay, attribute_ac) =
        (setup.attribute_ax, setup.attribute_ay, setup.attribute_ac);
    let (attribute_bx, attribute_by, attribute_bc) =
        (setup.attribute_bx, setup.attribute_by, setup.attribute_bc);
    let (attribute_cx, attribute_cy, attribute_cc) =
        (setup.attribute_cx, setup.attribute_cy, setup.attribute_cc);
    let (az, bz, cz) = (setup.az, setup.bz, setup.cz);
    let polygon_depth_offset = setup.polygon_depth_offset;
    let plane_depth = setup.plane_depth;
    let (aiw, biw, ciw) = (setup.aiw, setup.biw, setup.ciw);
    let (au, bu, cu) = (setup.au, setup.bu, setup.cu);
    let (av, bv, cv) = (setup.av, setup.bv, setup.cv);
    let (au2, bu2, cu2) = (setup.au2, setup.bu2, setup.cu2);
    let (av2, bv2, cv2) = (setup.av2, setup.bv2, setup.cv2);
    let (ar, br, cr) = (setup.ar, setup.br, setup.cr);
    let (ag, bg, cg) = (setup.ag, setup.bg, setup.cg);
    let (ab, bb, cb) = (setup.ab, setup.bb, setup.cb);
    let (aa, ba, ca) = (setup.aa, setup.ba, setup.ca);
    let (edge_a_inclusive, edge_b_inclusive, edge_c_inclusive) = (
        setup.edge_a_inclusive,
        setup.edge_b_inclusive,
        setup.edge_c_inclusive,
    );
    let white = setup.white;
    let depth_write = setup.depth_write;
    let stencil_enabled = setup.stencil_enabled;
    let color_write = setup.color_write;
    let texture_consumed = setup.texture_consumed;
    let primary_alpha = setup.primary_alpha;
    let secondary_alpha = setup.secondary_alpha;
    let constant_depth = setup.constant_depth;
    let blending = setup.blending;
    let depth_test = setup.depth_test;
    let alpha_test = setup.alpha_test;
    let secondary_environment = setup.secondary_environment;
    let derivative = setup.derivative;
    let secondary_derivative = setup.secondary_derivative;
    let (stencil_function, stencil_compare_mask, stencil_write_mask, stencil_maximum) = (
        setup.stencil_function,
        setup.stencil_compare_mask,
        setup.stencil_write_mask,
        setup.stencil_maximum,
    );
    let (stencil_depth_fail, stencil_depth_pass) =
        (setup.stencil_depth_fail, setup.stencil_depth_pass);
    let alpha_bits = setup.alpha_bits;
    let (blend_source, blend_destination) = (setup.blend_source, setup.blend_destination);
    let luminance_alpha = setup.luminance_alpha;
    let fb_origin_x = framebuffer.origin_x;
    let fb_origin_y = framebuffer.origin_y;
    let fb_stride = framebuffer.stride;

    let mut span = RowSpan {
        min: min_x,
        max: max_x,
    };
    let primary_cursor: Option<NearestMipCursor> = if texture_consumed
        && matches!(&setup.texture, BoundTexture::Uploaded(texture) if texture.mipmapping == Mipmapping::Nearest)
    {
        Some(NearestMipCursor {
            texture_index: 0,
            selected: 0,
            lower_squared: f64::INFINITY,
            upper_squared: f64::NEG_INFINITY,
        })
    } else {
        None
    };
    let secondary_cursor: Option<NearestMipCursor> = if texture_consumed
        && secondary_environment.is_some()
        && matches!(&setup.secondary_texture, BoundTexture::Uploaded(texture) if texture.mipmapping == Mipmapping::Nearest)
    {
        Some(NearestMipCursor {
            texture_index: 1,
            selected: 0,
            lower_squared: f64::INFINITY,
            upper_squared: f64::NEG_INFINITY,
        })
    } else {
        None
    };
    let mut primary_cursor = primary_cursor;
    let mut secondary_cursor = secondary_cursor;
    let fragment_lit = texture_consumed
        && !matches!(
            setup.lighting.parameters,
            crate::submissions::BatchLighting::Vertex
        );
    // Depth-only specialization (shadow atlas casters): with no
    // texture consumed, no color write, no stencil and no alpha test,
    // the general loop's only observable effects are the depth test
    // and depth write; the perspective divide it still performs per
    // fragment is dead work.
    let depth_only = !texture_consumed
        && !color_write
        && depth_write
        && !stencil_enabled
        && alpha_test == AlphaTest::None;
    if depth_only {
        for y in min_y.max(first_y)..=max_y.min(last_y) {
            let sample_y = y as f64 + 0.5;
            let row_a = edge_ay * sample_y;
            let row_b = edge_by * sample_y;
            let row_c = edge_cy * sample_y;
            let attribute_row_a = attribute_ay * sample_y;
            let attribute_row_b = attribute_by * sample_y;
            let attribute_row_c = attribute_cy * sample_y;
            let row_base = (y - fb_origin_y) as usize * fb_stride;
            span.min = min_x;
            span.max = max_x;
            trim_span(&mut span, edge_ax, row_a, edge_ac, edge_a_inclusive);
            trim_span(&mut span, edge_bx, row_b, edge_bc, edge_b_inclusive);
            trim_span(&mut span, edge_cx, row_c, edge_cc, edge_c_inclusive);
            let dz_dx = (az * attribute_ax + bz * attribute_bx + cz * attribute_cx) * inverse_area;
            let z_row_base = (az * (attribute_row_a + attribute_ac)
                + bz * (attribute_row_b + attribute_bc)
                + cz * (attribute_row_c + attribute_cc))
                * inverse_area;
            let plane_depth_f32 = plane_depth as f32;
            for x in span.min..=span.max {
                let sample_x = x as f64 + 0.5;
                let depth = if constant_depth {
                    plane_depth_f32
                } else {
                    clamp(
                        clamp((z_row_base + dz_dx * sample_x) * 0.5 + 0.5) * depth_range
                            + depth_near
                            + polygon_depth_offset,
                    ) as f32
                };
                let pixel = row_base + (x - fb_origin_x) as usize;
                let old_depth = *framebuffer
                    .depth
                    .get(pixel)
                    .ok_or_else(|| "Fragment is outside the depth buffer".to_string())?;
                if (depth_test == DepthTest::LessEqual && depth > old_depth)
                    || (depth_test == DepthTest::Equal && depth != old_depth)
                {
                    continue;
                }
                framebuffer.depth[pixel] = depth;
            }
        }
        return Ok(false);
    }
    // Opaque-span specialization: the dominant world/model case
    // (single textured or diffuse*lightmap multitexture surface, vertex
    // lighting, opaque blending, no alpha test, stencil or fog) runs the
    // identical fragment arithmetic using incremental row stepping and
    // hoisted row slices without the per-fragment invariant branches.
    let opaque_base = texture_consumed
        && !fragment_lit
        && setup.fog.is_none()
        && !luminance_alpha
        && alpha_test == AlphaTest::None
        && !stencil_enabled
        && blending == Blending::Opaque
        && color_write
        && depth_write
        && !matches!(&setup.texture, BoundTexture::Incomplete);
    let opaque_fast = opaque_base && !white && secondary_environment.is_none();
    let opaque_modulate_fast = opaque_base
        && secondary_environment == Some(TextureEnvironment::Modulate)
        && !matches!(&setup.secondary_texture, BoundTexture::Incomplete);
    let mut did_sample = false;
    if opaque_fast || opaque_modulate_fast {
        let texture = setup.texture.clone();
        let secondary_texture = if opaque_modulate_fast {
            setup.secondary_texture.clone()
        } else {
            BoundTexture::Incomplete
        };
        let dwa_dx = attribute_ax * inverse_area;
        let dwb_dx = attribute_bx * inverse_area;
        let dwc_dx = attribute_cx * inverse_area;
        let diw_dx = aiw * dwa_dx + biw * dwb_dx + ciw * dwc_dx;
        let du_dx = au * dwa_dx + bu * dwb_dx + cu * dwc_dx;
        let dv_dx = av * dwa_dx + bv * dwb_dx + cv * dwc_dx;
        let du2_dx = au2 * dwa_dx + bu2 * dwb_dx + cu2 * dwc_dx;
        let dv2_dx = av2 * dwa_dx + bv2 * dwb_dx + cv2 * dwc_dx;
        let dr_dx = ar * dwa_dx + br * dwb_dx + cr * dwc_dx;
        let dg_dx = ag * dwa_dx + bg * dwb_dx + cg * dwc_dx;
        let db_dx = ab * dwa_dx + bb * dwb_dx + cb * dwc_dx;
        let da_dx = aa * dwa_dx + ba * dwb_dx + ca * dwc_dx;
        let y_start = min_y.max(first_y);
        let y_end = max_y.min(last_y);
        let depth_len = framebuffer.depth.len();
        let color_len = framebuffer.color_words.len();
        let total_rows = (y_end - y_start + 1).max(0) as usize;
        let bbox_area = (max_x - min_x + 1).max(0) as usize * total_rows;
        let dz_dx = (az * attribute_ax + bz * attribute_bx + cz * attribute_cx) * inverse_area;
        let plane_depth_f32 = plane_depth as f32;
        let raster_band = |band_y0: i64,
                           band_y1: i64,
                           band_base_pixel: usize,
                           band_depth: &mut [f32],
                           band_color: &mut [i32]|
         -> Result<bool, String> {
            let mut local_did_sample = false;
            let mut local_sampled = Sample {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            };
            let mut local_primary_cursor = primary_cursor.clone();
            let mut local_secondary_cursor = secondary_cursor.clone();
            let mut local_span = RowSpan {
                min: min_x,
                max: max_x,
            };
            let b_depth_len = band_depth.len();
            let b_color_len = band_color.len();
            for y in band_y0..=band_y1 {
                let sample_y = y as f64 + 0.5;
                let row_a = edge_ay * sample_y;
                let row_b = edge_by * sample_y;
                let row_c = edge_cy * sample_y;
                local_span.min = min_x;
                local_span.max = max_x;
                trim_span(&mut local_span, edge_ax, row_a, edge_ac, edge_a_inclusive);
                trim_span(&mut local_span, edge_bx, row_b, edge_bc, edge_b_inclusive);
                trim_span(&mut local_span, edge_cx, row_c, edge_cc, edge_c_inclusive);
                if local_span.min > local_span.max {
                    continue;
                }
                let row_base = (y - fb_origin_y) as usize * fb_stride;
                let p_start = row_base + (local_span.min - fb_origin_x) as usize - band_base_pixel;
                let p_end = row_base + (local_span.max - fb_origin_x) as usize - band_base_pixel;
                if p_end >= b_depth_len || p_end >= b_color_len {
                    return Err("Fragment is outside the depth buffer".to_string());
                }
                let depth_slice = &mut band_depth[p_start..=p_end];
                let color_slice = &mut band_color[p_start..=p_end];
                let attribute_row_a = attribute_ay * sample_y;
                let attribute_row_b = attribute_by * sample_y;
                let attribute_row_c = attribute_cy * sample_y;
                let sample_x0 = local_span.min as f64 + 0.5;
                let wa0 =
                    (attribute_ax * sample_x0 + attribute_row_a + attribute_ac) * inverse_area;
                let wb0 =
                    (attribute_bx * sample_x0 + attribute_row_b + attribute_bc) * inverse_area;
                let wc0 =
                    (attribute_cx * sample_x0 + attribute_row_c + attribute_cc) * inverse_area;
                let mut iw_cur = aiw * wa0 + biw * wb0 + ciw * wc0;
                let mut u_cur = au * wa0 + bu * wb0 + cu * wc0;
                let mut v_cur = av * wa0 + bv * wb0 + cv * wc0;
                let mut u2_cur = au2 * wa0 + bu2 * wb0 + cu2 * wc0;
                let mut v2_cur = av2 * wa0 + bv2 * wb0 + cv2 * wc0;
                let mut r_cur = ar * wa0 + br * wb0 + cr * wc0;
                let mut g_cur = ag * wa0 + bg * wb0 + cg * wc0;
                let mut b_cur = ab * wa0 + bb * wb0 + cb * wc0;
                let mut a_cur = aa * wa0 + ba * wb0 + ca * wc0;
                let z_row_base = (az * (attribute_row_a + attribute_ac)
                    + bz * (attribute_row_b + attribute_bc)
                    + cz * (attribute_row_c + attribute_cc))
                    * inverse_area;
                for i in 0..depth_slice.len() {
                    let depth = if constant_depth {
                        plane_depth_f32
                    } else {
                        let sample_x = (local_span.min + i as i64) as f64 + 0.5;
                        clamp(
                            clamp((z_row_base + dz_dx * sample_x) * 0.5 + 0.5) * depth_range
                                + depth_near
                                + polygon_depth_offset,
                        ) as f32
                    };
                    let old_depth = depth_slice[i];
                    let pass = !((depth_test == DepthTest::LessEqual && depth > old_depth)
                        || (depth_test == DepthTest::Equal && depth != old_depth));
                    if pass {
                        // Fast `f32` inner scanline path (Item 8): avoids `f64` reciprocal & byte
                        // conversion overhead on opaque diffuse & diffuse*lightmap surfaces.
                        let reciprocal = (1.0f32 / iw_cur as f32) as f64;
                        let recip_f32 = reciprocal as f32;
                        let (mut r, mut g, mut blue, mut alpha) = if white {
                            (1.0f32, 1.0f32, 1.0f32, 1.0f32)
                        } else {
                            (
                                clamp_f32(r_cur as f32 * recip_f32),
                                clamp_f32(g_cur as f32 * recip_f32),
                                clamp_f32(b_cur as f32 * recip_f32),
                                clamp_f32(a_cur as f32 * recip_f32),
                            )
                        };
                        let u = u_cur * reciprocal;
                        let v = v_cur * reciprocal;
                        local_did_sample = true;
                        match &texture {
                            BoundTexture::Uploaded(tex) => {
                                if let Some(cursor) = &mut local_primary_cursor {
                                    sample_worker_nearest(
                                        cursor,
                                        tex,
                                        u,
                                        v,
                                        reciprocal,
                                        &derivative,
                                        &mut local_sampled,
                                    )?;
                                } else {
                                    sample_perspective_bound(
                                        tex,
                                        u,
                                        v,
                                        reciprocal,
                                        &derivative,
                                        &mut local_sampled,
                                    )?;
                                }
                            }
                            BoundTexture::Constant(_) => {
                                sample_bound(&texture, u, v, 0.0, &mut local_sampled)?
                            }
                            BoundTexture::Incomplete => {}
                        }
                        r *= local_sampled.r as f32;
                        g *= local_sampled.g as f32;
                        blue *= local_sampled.b as f32;
                        if primary_alpha {
                            alpha *= local_sampled.a as f32;
                        }
                        if opaque_modulate_fast {
                            let u2 = u2_cur * reciprocal;
                            let v2 = v2_cur * reciprocal;
                            match &secondary_texture {
                                BoundTexture::Uploaded(tex2) => {
                                    if let Some(cursor) = &mut local_secondary_cursor {
                                        sample_worker_nearest(
                                            cursor,
                                            tex2,
                                            u2,
                                            v2,
                                            reciprocal,
                                            &secondary_derivative,
                                            &mut local_sampled,
                                        )?;
                                    } else {
                                        sample_perspective_bound(
                                            tex2,
                                            u2,
                                            v2,
                                            reciprocal,
                                            &secondary_derivative,
                                            &mut local_sampled,
                                        )?;
                                    }
                                }
                                BoundTexture::Constant(_) => sample_bound(
                                    &secondary_texture,
                                    u2,
                                    v2,
                                    0.0,
                                    &mut local_sampled,
                                )?,
                                BoundTexture::Incomplete => {}
                            }
                            r *= local_sampled.r as f32;
                            g *= local_sampled.g as f32;
                            blue *= local_sampled.b as f32;
                            if secondary_alpha {
                                alpha *= local_sampled.a as f32;
                            }
                        }
                        color_slice[i] =
                            color_word_f32(r, g, blue, if alpha_bits == 0 { 1.0 } else { alpha });
                        depth_slice[i] = depth;
                    }
                    iw_cur += diw_dx;
                    u_cur += du_dx;
                    v_cur += dv_dx;
                    u2_cur += du2_dx;
                    v2_cur += dv2_dx;
                    r_cur += dr_dx;
                    g_cur += dg_dx;
                    b_cur += db_dx;
                    a_cur += da_dx;
                }
            }
            Ok(local_did_sample)
        };

        // Row-stripe parallel dispatch for large screen-filling triangles
        // (disjoint horizontal bands across up to 4 threads via safe
        // `std::thread::scope`). Threshold avoids OS thread-spawn overhead on
        // medium-sized triangles.
        let parallel_ok = total_rows >= 160
            && bbox_area >= 48_000
            && y_start >= fb_origin_y
            && min_x >= fb_origin_x
            && ((y_end - fb_origin_y + 1) as usize * fb_stride) <= depth_len
            && ((y_end - fb_origin_y + 1) as usize * fb_stride) <= color_len;
        if parallel_ok {
            let num_bands = 4usize.min(total_rows / 12).max(1);
            let rows_per_band = total_rows.div_ceil(num_bands);
            let base_row = (y_start - fb_origin_y) as usize;
            let base_pixel = base_row * fb_stride;
            let end_pixel = ((y_end - fb_origin_y + 1) as usize) * fb_stride;
            let mut rem_depth = &mut framebuffer.depth[base_pixel..end_pixel];
            let mut rem_color = &mut framebuffer.color_words[base_pixel..end_pixel];
            let mut band_tasks = Vec::with_capacity(num_bands);
            let mut cur_y = y_start;
            let mut cur_pixel = base_pixel;
            while cur_y <= y_end {
                let by1 = (cur_y + rows_per_band as i64 - 1).min(y_end);
                let nrows = (by1 - cur_y + 1) as usize;
                let npix = nrows * fb_stride;
                let (d_head, d_tail) = rem_depth.split_at_mut(npix);
                let (c_head, c_tail) = rem_color.split_at_mut(npix);
                rem_depth = d_tail;
                rem_color = c_tail;
                band_tasks.push((cur_y, by1, cur_pixel, d_head, c_head));
                cur_y = by1 + 1;
                cur_pixel += npix;
            }
            let band_results: Vec<Result<bool, String>> = std::thread::scope(|scope| {
                let handles: Vec<_> = band_tasks
                    .into_iter()
                    .map(|(by0, by1, bpix, bd, bc)| {
                        let raster_ref = &raster_band;
                        scope.spawn(move || raster_ref(by0, by1, bpix, bd, bc))
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| {
                        h.join()
                            .unwrap_or_else(|_| Err("CPU raster worker panicked".to_string()))
                    })
                    .collect()
            });
            for res in band_results {
                if res? {
                    did_sample = true;
                }
            }
            return Ok(did_sample);
        }
        if y_start <= y_end {
            did_sample = raster_band(
                y_start,
                y_end,
                0,
                &mut framebuffer.depth,
                &mut framebuffer.color_words,
            )?;
        }
        return Ok(did_sample);
    }
    let texture = setup.texture.clone();
    let secondary_texture = setup.secondary_texture.clone();
    let fog = setup.fog.clone();
    let fog_depth_scale = setup.fog_depth_scale;
    let dz_dx = (az * attribute_ax + bz * attribute_bx + cz * attribute_cx) * inverse_area;
    let plane_depth_f32 = plane_depth as f32;
    for y in min_y.max(first_y)..=max_y.min(last_y) {
        let sample_y = y as f64 + 0.5;
        let row_a = edge_ay * sample_y;
        let row_b = edge_by * sample_y;
        let row_c = edge_cy * sample_y;
        let attribute_row_a = attribute_ay * sample_y;
        let attribute_row_b = attribute_by * sample_y;
        let attribute_row_c = attribute_cy * sample_y;
        let z_row_base = (az * (attribute_row_a + attribute_ac)
            + bz * (attribute_row_b + attribute_bc)
            + cz * (attribute_row_c + attribute_cc))
            * inverse_area;
        let row_base = (y - fb_origin_y) as usize * fb_stride;
        span.min = min_x;
        span.max = max_x;
        trim_span(&mut span, edge_ax, row_a, edge_ac, edge_a_inclusive);
        trim_span(&mut span, edge_bx, row_b, edge_bc, edge_b_inclusive);
        trim_span(&mut span, edge_cx, row_c, edge_cc, edge_c_inclusive);
        for x in span.min..=span.max {
            let row_offset = row_base + (x - fb_origin_x) as usize;
            let sample_x = x as f64 + 0.5;
            let wa = (attribute_ax * sample_x + attribute_row_a + attribute_ac) * inverse_area;
            let wb = (attribute_bx * sample_x + attribute_row_b + attribute_bc) * inverse_area;
            let wc = (attribute_cx * sample_x + attribute_row_c + attribute_cc) * inverse_area;
            let depth = if constant_depth {
                plane_depth_f32
            } else {
                clamp(
                    clamp((z_row_base + dz_dx * sample_x) * 0.5 + 0.5) * depth_range
                        + depth_near
                        + polygon_depth_offset,
                ) as f32
            };
            let pixel = row_offset;
            let old_depth = *framebuffer
                .depth
                .get(pixel)
                .ok_or_else(|| "Fragment is outside the depth buffer".to_string())?;
            let depth_passed = !((depth_test == DepthTest::LessEqual && depth > old_depth)
                || (depth_test == DepthTest::Equal && depth != old_depth));
            if !depth_passed && !stencil_enabled {
                continue;
            }
            let inverse_w = aiw * wa + biw * wb + ciw * wc;
            let reciprocal = 1.0 / inverse_w;
            let (mut r, mut g, mut blue, mut alpha) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
            // Depth-only fragments (shadow volumes, atlas casters) skip
            // every color term; alpha is only consumed by the alpha
            // test below, which is exactly when textureConsumed holds.
            if texture_consumed {
                if white {
                    let c = clamp(inverse_w * reciprocal);
                    r = c;
                    g = c;
                    blue = c;
                    alpha = c;
                } else {
                    r = clamp((ar * wa + br * wb + cr * wc) * reciprocal);
                    g = clamp((ag * wa + bg * wb + cg * wc) * reciprocal);
                    blue = clamp((ab * wa + bb * wb + cb * wc) * reciprocal);
                    alpha = clamp((aa * wa + ba * wb + ca * wc) * reciprocal);
                }
                let vertex_color = Sample {
                    r,
                    g,
                    b: blue,
                    a: alpha,
                };
                let (mut texel_r, mut texel_g, mut texel_b, mut texel_a) = (1.0, 1.0, 1.0, 1.0);
                if !matches!(&texture, BoundTexture::Incomplete) {
                    let u = (au * wa + bu * wb + cu * wc) * reciprocal;
                    let v = (av * wa + bv * wb + cv * wc) * reciprocal;
                    did_sample = true;
                    match &texture {
                        BoundTexture::Uploaded(texture) => {
                            if let Some(cursor) = &mut primary_cursor {
                                sample_worker_nearest(
                                    cursor,
                                    texture,
                                    u,
                                    v,
                                    reciprocal,
                                    &derivative,
                                    sampled,
                                )?;
                            } else {
                                sample_perspective_bound(
                                    texture,
                                    u,
                                    v,
                                    reciprocal,
                                    &derivative,
                                    sampled,
                                )?;
                            }
                        }
                        BoundTexture::Constant(_) => sample_bound(&texture, u, v, 0.0, sampled)?,
                        BoundTexture::Incomplete => {}
                    }
                    texel_r = sampled.r;
                    texel_g = sampled.g;
                    texel_b = sampled.b;
                    texel_a = if primary_alpha { sampled.a } else { 1.0 };
                    if luminance_alpha {
                        let modulation = ((sampled.r + sampled.g + sampled.b) / 3.0) * alpha;
                        sampled.r *= modulation;
                        sampled.g *= modulation;
                        sampled.b *= modulation;
                        texel_r = sampled.r;
                        texel_g = sampled.g;
                        texel_b = sampled.b;
                    }
                    r *= sampled.r;
                    g *= sampled.g;
                    blue *= sampled.b;
                    if primary_alpha {
                        alpha *= sampled.a;
                    }
                }
                if fragment_lit {
                    let weights_a = aiw * wa * reciprocal;
                    let weights_b = biw * wb * reciprocal;
                    let weights_c = ciw * wc * reciprocal;
                    let (mut position, mut normal) = (
                        quake_contracts::math::Vec3::default(),
                        quake_contracts::math::Vec3::default(),
                    );
                    crate::cpu_lighting::interpolate_world_into(
                        &mut position,
                        setup.lighting.positions[0],
                        setup.lighting.positions[1],
                        setup.lighting.positions[2],
                        weights_a,
                        weights_b,
                        weights_c,
                    );
                    crate::cpu_lighting::interpolate_world_into(
                        &mut normal,
                        setup.lighting.normals[0],
                        setup.lighting.normals[1],
                        setup.lighting.normals[2],
                        weights_a,
                        weights_b,
                        weights_c,
                    );
                    let fragment_texel = Sample {
                        r: texel_r,
                        g: texel_g,
                        b: texel_b,
                        a: texel_a,
                    };
                    let result = crate::cpu_lighting::shade_q2_fragment(
                        &crate::cpu_lighting::CpuLighting {
                            parameters: setup.lighting.parameters.clone(),
                            depth: setup.lighting.depth.clone(),
                        },
                        position,
                        normal,
                        Vec4 {
                            x: vertex_color.r as f32,
                            y: vertex_color.g as f32,
                            z: vertex_color.b as f32,
                            w: vertex_color.a as f32,
                        },
                        &fragment_texel,
                    )?;
                    r = result.r;
                    g = result.g;
                    blue = result.b;
                    alpha = result.a;
                }
                if let Some(environment) = secondary_environment {
                    if !matches!(&secondary_texture, BoundTexture::Incomplete) {
                        let u = (au2 * wa + bu2 * wb + cu2 * wc) * reciprocal;
                        let v = (av2 * wa + bv2 * wb + cv2 * wc) * reciprocal;
                        did_sample = true;
                        match &secondary_texture {
                            BoundTexture::Uploaded(texture) => {
                                if let Some(cursor) = &mut secondary_cursor {
                                    sample_worker_nearest(
                                        cursor,
                                        texture,
                                        u,
                                        v,
                                        reciprocal,
                                        &secondary_derivative,
                                        sampled,
                                    )?;
                                } else {
                                    sample_perspective_bound(
                                        texture,
                                        u,
                                        v,
                                        reciprocal,
                                        &secondary_derivative,
                                        sampled,
                                    )?;
                                }
                            }
                            BoundTexture::Constant(_) => {
                                sample_bound(&secondary_texture, u, v, 0.0, sampled)?
                            }
                            BoundTexture::Incomplete => {}
                        }
                        match environment {
                            TextureEnvironment::Modulate => {
                                r *= sampled.r;
                                g *= sampled.g;
                                blue *= sampled.b;
                                if secondary_alpha {
                                    alpha *= sampled.a;
                                }
                            }
                            TextureEnvironment::Add => {
                                r = clamp(r + sampled.r);
                                g = clamp(g + sampled.g);
                                blue = clamp(blue + sampled.b);
                                if secondary_alpha {
                                    alpha *= sampled.a;
                                }
                            }
                            TextureEnvironment::Replace => {
                                r = sampled.r;
                                g = sampled.g;
                                blue = sampled.b;
                                if secondary_alpha {
                                    alpha = sampled.a;
                                }
                            }
                        }
                    }
                }
                if let Some(fog) = &fog {
                    let d = match fog {
                        crate::submissions::BatchFog::Exp2 { density, .. } => {
                            (density * fog_depth_scale * reciprocal) / 64.0
                        }
                        crate::submissions::BatchFog::Constant { .. } => 0.0,
                    };
                    let amount = match fog {
                        crate::submissions::BatchFog::Constant { amount, .. } => *amount,
                        crate::submissions::BatchFog::Exp2 { .. } => 1.0 - (-d * d).exp(),
                    };
                    let effect = match fog {
                        crate::submissions::BatchFog::Constant { .. } => {
                            crate::submissions::FogEffect::Color
                        }
                        crate::submissions::BatchFog::Exp2 { effect, .. } => {
                            effect.unwrap_or(crate::submissions::FogEffect::Color)
                        }
                    };
                    let (fog_r, fog_g, fog_b) = match fog {
                        crate::submissions::BatchFog::Constant { color, .. } => {
                            (color.x as f64, color.y as f64, color.z as f64)
                        }
                        crate::submissions::BatchFog::Exp2 { color, .. } => {
                            (color.x as f64, color.y as f64, color.z as f64)
                        }
                    };
                    if effect != crate::submissions::FogEffect::None {
                        r = clamp(r);
                        g = clamp(g);
                        blue = clamp(blue);
                    }
                    match effect {
                        crate::submissions::FogEffect::Color => {
                            r += (fog_r - r) * amount;
                            g += (fog_g - g) * amount;
                            blue += (fog_b - blue) * amount;
                        }
                        crate::submissions::FogEffect::Rgb => {
                            r *= 1.0 - amount;
                            g *= 1.0 - amount;
                            blue *= 1.0 - amount;
                        }
                        crate::submissions::FogEffect::Alpha => {
                            alpha *= 1.0 - amount;
                        }
                        crate::submissions::FogEffect::Rgba => {
                            r *= 1.0 - amount;
                            g *= 1.0 - amount;
                            blue *= 1.0 - amount;
                            alpha *= 1.0 - amount;
                        }
                        crate::submissions::FogEffect::None => {}
                        crate::submissions::FogEffect::Overlay => {
                            r = fog_r;
                            g = fog_g;
                            blue = fog_b;
                            alpha *= amount;
                        }
                    }
                }
            }
            if alpha_test != AlphaTest::None && !passes_alpha(alpha, alpha_test) {
                continue;
            }
            if stencil_enabled
                && !stencil_fragment(
                    &mut framebuffer.stencil,
                    pixel,
                    depth_passed,
                    stencil_function,
                    stencil_compare_mask,
                    stencil_write_mask,
                    stencil_maximum,
                    stencil_depth_fail,
                    stencil_depth_pass,
                )?
            {
                continue;
            }
            if color_write {
                if blending == Blending::Opaque {
                    framebuffer.color_words[pixel] =
                        color_word(r, g, blue, if alpha_bits == 0 { 1.0 } else { alpha });
                } else {
                    write_fragment(
                        framebuffer,
                        alpha_bits,
                        pixel,
                        r,
                        g,
                        blue,
                        alpha,
                        blend_source,
                        blend_destination,
                        blending,
                    )?;
                }
            }
            if depth_write {
                framebuffer.depth[pixel] = depth;
            }
        }
    }
    Ok(did_sample)
}

/// Cache-packed, 100% `Send + Sync` opaque triangle setup (drops non-`Sync` `Rc`
/// fragment-lighting/fog fields that are guaranteed unused on the fast opaque path).
struct FastOpaqueSetup<'a> {
    min_x: i64,
    max_x: i64,
    min_y: i64,
    max_y: i64,
    inverse_area: f64,
    depth_near: f64,
    depth_range: f64,
    edge_ax: f64,
    edge_ay: f64,
    edge_ac: f64,
    edge_bx: f64,
    edge_by: f64,
    edge_bc: f64,
    edge_cx: f64,
    edge_cy: f64,
    edge_cc: f64,
    attribute_ax: f64,
    attribute_ay: f64,
    attribute_ac: f64,
    attribute_bx: f64,
    attribute_by: f64,
    attribute_bc: f64,
    attribute_cx: f64,
    attribute_cy: f64,
    attribute_cc: f64,
    az: f64,
    bz: f64,
    cz: f64,
    polygon_depth_offset: f64,
    plane_depth: f64,
    aiw: f64,
    biw: f64,
    ciw: f64,
    au: f64,
    bu: f64,
    cu: f64,
    av: f64,
    bv: f64,
    cv: f64,
    au2: f64,
    bu2: f64,
    cu2: f64,
    av2: f64,
    bv2: f64,
    cv2: f64,
    ar: f64,
    br: f64,
    cr: f64,
    ag: f64,
    bg: f64,
    cg: f64,
    ab: f64,
    bb: f64,
    cb: f64,
    aa: f64,
    ba: f64,
    ca: f64,
    edge_a_inclusive: bool,
    edge_b_inclusive: bool,
    edge_c_inclusive: bool,
    white: bool,
    primary_alpha: bool,
    secondary_alpha: bool,
    constant_depth: bool,
    alpha_bits: u32,
    depth_test: DepthTest,
    opaque_modulate_fast: bool,
    texture: &'a BoundTexture,
    secondary_texture: &'a BoundTexture,
    derivative: TexturePlaneDerivative,
    secondary_derivative: TexturePlaneDerivative,
}

impl<'a> FastOpaqueSetup<'a> {
    fn from_setup(s: &'a TriangleSetup) -> Self {
        Self {
            min_x: s.min_x,
            max_x: s.max_x,
            min_y: s.min_y,
            max_y: s.max_y,
            inverse_area: s.inverse_area,
            depth_near: s.depth_near,
            depth_range: s.depth_far - s.depth_near,
            edge_ax: s.edge_ax,
            edge_ay: s.edge_ay,
            edge_ac: s.edge_ac,
            edge_bx: s.edge_bx,
            edge_by: s.edge_by,
            edge_bc: s.edge_bc,
            edge_cx: s.edge_cx,
            edge_cy: s.edge_cy,
            edge_cc: s.edge_cc,
            attribute_ax: s.attribute_ax,
            attribute_ay: s.attribute_ay,
            attribute_ac: s.attribute_ac,
            attribute_bx: s.attribute_bx,
            attribute_by: s.attribute_by,
            attribute_bc: s.attribute_bc,
            attribute_cx: s.attribute_cx,
            attribute_cy: s.attribute_cy,
            attribute_cc: s.attribute_cc,
            az: s.az,
            bz: s.bz,
            cz: s.cz,
            polygon_depth_offset: s.polygon_depth_offset,
            plane_depth: s.plane_depth,
            aiw: s.aiw,
            biw: s.biw,
            ciw: s.ciw,
            au: s.au,
            bu: s.bu,
            cu: s.cu,
            av: s.av,
            bv: s.bv,
            cv: s.cv,
            au2: s.au2,
            bu2: s.bu2,
            cu2: s.cu2,
            av2: s.av2,
            bv2: s.bv2,
            cv2: s.cv2,
            ar: s.ar,
            br: s.br,
            cr: s.cr,
            ag: s.ag,
            bg: s.bg,
            cg: s.cg,
            ab: s.ab,
            bb: s.bb,
            cb: s.cb,
            aa: s.aa,
            ba: s.ba,
            ca: s.ca,
            edge_a_inclusive: s.edge_a_inclusive,
            edge_b_inclusive: s.edge_b_inclusive,
            edge_c_inclusive: s.edge_c_inclusive,
            white: s.white,
            primary_alpha: s.primary_alpha,
            secondary_alpha: s.secondary_alpha,
            constant_depth: s.constant_depth,
            alpha_bits: s.alpha_bits,
            depth_test: s.depth_test,
            opaque_modulate_fast: s.secondary_environment == Some(TextureEnvironment::Modulate)
                && !matches!(&s.secondary_texture, BoundTexture::Incomplete),
            texture: &s.texture,
            secondary_texture: &s.secondary_texture,
            derivative: s.derivative,
            secondary_derivative: s.secondary_derivative,
        }
    }
}

/// Zero-serialization multi-threaded batch rasterizer (Items 7 & 8):
/// Splits the union vertical bounds of `setups` into disjoint horizontal bands
/// across available CPU cores via `std::thread::scope`. Each worker reads
/// `&[FastOpaqueSetup]` directly (zero 129-`f64` encoding, zero texture cloning)
/// and writes exclusively to its disjoint `&mut [f64]`/`&mut [i32]`
/// framebuffer band slices.
pub fn run_triangle_batch_parallel(
    setups: &[TriangleSetup],
    framebuffer: &mut Framebuffer,
    sampled: &mut Sample,
) -> Result<bool, String> {
    if setups.is_empty() {
        return Ok(false);
    }
    if setups.len() == 1 {
        let mut s = setups[0].clone();
        return run_triangle_rows(&mut s, framebuffer, sampled, None, None);
    }

    let fb_origin_x = framebuffer.origin_x;
    let fb_origin_y = framebuffer.origin_y;
    let fb_stride = framebuffer.stride;
    let fb_max_y = fb_origin_y + framebuffer.height as i64 - 1;

    let mut min_y = i64::MAX;
    let mut max_y = i64::MIN;
    let mut total_area = 0usize;
    let mut all_opaque_fast = true;
    for setup in setups {
        let sy0 = setup.min_y.max(fb_origin_y);
        let sy1 = setup.max_y.min(fb_max_y);
        if sy0 <= sy1 && setup.min_x <= setup.max_x {
            min_y = min_y.min(sy0);
            max_y = max_y.max(sy1);
            total_area = total_area.saturating_add(
                ((setup.max_x - setup.min_x + 1).max(0) as usize)
                    .saturating_mul((sy1 - sy0 + 1) as usize),
            );
            let fragment_lit = setup.texture_consumed
                && !matches!(
                    setup.lighting.parameters,
                    crate::submissions::BatchLighting::Vertex
                );
            let opaque_base = setup.texture_consumed
                && !fragment_lit
                && setup.fog.is_none()
                && !setup.luminance_alpha
                && setup.alpha_test == AlphaTest::None
                && !setup.stencil_enabled
                && setup.blending == Blending::Opaque
                && setup.color_write
                && setup.depth_write
                && !matches!(&setup.texture, BoundTexture::Incomplete);
            let is_fast = (opaque_base && !setup.white && setup.secondary_environment.is_none())
                || (opaque_base
                    && setup.secondary_environment == Some(TextureEnvironment::Modulate)
                    && !matches!(&setup.secondary_texture, BoundTexture::Incomplete));
            if !is_fast {
                all_opaque_fast = false;
            }
        }
    }
    if min_y > max_y {
        return Ok(false);
    }

    let total_rows = (max_y - min_y + 1) as usize;
    let max_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(2, 8);
    let end_pixel = ((max_y - fb_origin_y + 1) as usize) * fb_stride;
    let can_parallel = all_opaque_fast
        && total_rows >= 24
        && total_area >= 6_144
        && end_pixel <= framebuffer.depth.len()
        && end_pixel <= framebuffer.color_words.len();

    if !can_parallel {
        let mut did_sample = false;
        for setup in setups {
            let mut s = setup.clone();
            if run_triangle_rows(&mut s, framebuffer, sampled, None, None)? {
                did_sample = true;
            }
        }
        return Ok(did_sample);
    }

    let fast_setups: Vec<FastOpaqueSetup<'_>> =
        setups.iter().map(FastOpaqueSetup::from_setup).collect();
    let fast_slice = fast_setups.as_slice();
    let num_bands = max_threads.min(total_rows / 8).max(1);
    let rows_per_band = total_rows.div_ceil(num_bands);
    let base_row = (min_y - fb_origin_y) as usize;
    let base_pixel = base_row * fb_stride;
    let mut rem_depth = &mut framebuffer.depth[base_pixel..end_pixel];
    let mut rem_color = &mut framebuffer.color_words[base_pixel..end_pixel];
    let mut bands = Vec::with_capacity(num_bands);
    let mut cur_y = min_y;
    let mut cur_pixel = base_pixel;
    while cur_y <= max_y {
        let by1 = (cur_y + rows_per_band as i64 - 1).min(max_y);
        let nrows = (by1 - cur_y + 1) as usize;
        let npix = nrows * fb_stride;
        let (d_head, d_tail) = rem_depth.split_at_mut(npix);
        let (c_head, c_tail) = rem_color.split_at_mut(npix);
        rem_depth = d_tail;
        rem_color = c_tail;
        bands.push((cur_y, by1, cur_pixel, d_head, c_head));
        cur_y = by1 + 1;
        cur_pixel += npix;
    }

    let results: Vec<Result<bool, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = bands
            .into_iter()
            .map(|(by0, by1, bpix, band_depth, band_color)| {
                scope.spawn(move || -> Result<bool, String> {
                    raster_opaque_batch_band(
                        fast_slice,
                        by0,
                        by1,
                        bpix,
                        fb_origin_x,
                        fb_origin_y,
                        fb_stride,
                        band_depth,
                        band_color,
                    )
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err("CPU batch raster worker panicked".to_string()))
            })
            .collect()
    });
    let mut did_sample = false;
    for r in results {
        if r? {
            did_sample = true;
        }
    }
    Ok(did_sample)
}

#[allow(clippy::too_many_arguments)]
fn raster_opaque_batch_band(
    setups: &[FastOpaqueSetup<'_>],
    band_y0: i64,
    band_y1: i64,
    band_base_pixel: usize,
    fb_origin_x: i64,
    fb_origin_y: i64,
    fb_stride: usize,
    band_depth: &mut [f32],
    band_color: &mut [i32],
) -> Result<bool, String> {
    let mut local_did_sample = false;
    let mut local_sampled = Sample {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    let b_depth_len = band_depth.len();
    let b_color_len = band_color.len();
    for setup in setups {
        let y0 = setup.min_y.max(band_y0);
        let y1 = setup.max_y.min(band_y1);
        if y0 > y1 || setup.min_x > setup.max_x {
            continue;
        }
        let opaque_modulate_fast = setup.opaque_modulate_fast;
        let inverse_area = setup.inverse_area;
        let depth_near = setup.depth_near;
        let depth_range = setup.depth_range;
        let dwa_dx = setup.attribute_ax * inverse_area;
        let dwb_dx = setup.attribute_bx * inverse_area;
        let dwc_dx = setup.attribute_cx * inverse_area;
        let diw_dx = setup.aiw * dwa_dx + setup.biw * dwb_dx + setup.ciw * dwc_dx;
        let du_dx = setup.au * dwa_dx + setup.bu * dwb_dx + setup.cu * dwc_dx;
        let dv_dx = setup.av * dwa_dx + setup.bv * dwb_dx + setup.cv * dwc_dx;
        let du2_dx = setup.au2 * dwa_dx + setup.bu2 * dwb_dx + setup.cu2 * dwc_dx;
        let dv2_dx = setup.av2 * dwa_dx + setup.bv2 * dwb_dx + setup.cv2 * dwc_dx;
        let dr_dx = setup.ar * dwa_dx + setup.br * dwb_dx + setup.cr * dwc_dx;
        let dg_dx = setup.ag * dwa_dx + setup.bg * dwb_dx + setup.cg * dwc_dx;
        let db_dx = setup.ab * dwa_dx + setup.bb * dwb_dx + setup.cb * dwc_dx;
        let da_dx = setup.aa * dwa_dx + setup.ba * dwb_dx + setup.ca * dwc_dx;
        let mut local_primary_cursor = if matches!(
            setup.texture,
            BoundTexture::Uploaded(t) if t.mipmapping == Mipmapping::Nearest
        ) {
            Some(NearestMipCursor {
                texture_index: 0,
                selected: 0,
                lower_squared: f64::INFINITY,
                upper_squared: f64::NEG_INFINITY,
            })
        } else {
            None
        };
        let mut local_secondary_cursor = if opaque_modulate_fast
            && matches!(
                setup.secondary_texture,
                BoundTexture::Uploaded(t) if t.mipmapping == Mipmapping::Nearest
            ) {
            Some(NearestMipCursor {
                texture_index: 1,
                selected: 0,
                lower_squared: f64::INFINITY,
                upper_squared: f64::NEG_INFINITY,
            })
        } else {
            None
        };
        let mut local_span = RowSpan {
            min: setup.min_x,
            max: setup.max_x,
        };
        for y in y0..=y1 {
            let sample_y = y as f64 + 0.5;
            local_span.min = setup.min_x;
            local_span.max = setup.max_x;
            trim_span(
                &mut local_span,
                setup.edge_ax,
                setup.edge_ay * sample_y,
                setup.edge_ac,
                setup.edge_a_inclusive,
            );
            trim_span(
                &mut local_span,
                setup.edge_bx,
                setup.edge_by * sample_y,
                setup.edge_bc,
                setup.edge_b_inclusive,
            );
            trim_span(
                &mut local_span,
                setup.edge_cx,
                setup.edge_cy * sample_y,
                setup.edge_cc,
                setup.edge_c_inclusive,
            );
            if local_span.min > local_span.max {
                continue;
            }
            let row_base = (y - fb_origin_y) as usize * fb_stride;
            let p_start = row_base + (local_span.min - fb_origin_x) as usize - band_base_pixel;
            let p_end = row_base + (local_span.max - fb_origin_x) as usize - band_base_pixel;
            if p_end >= b_depth_len || p_end >= b_color_len {
                return Err("Fragment is outside the depth buffer".to_string());
            }
            let depth_slice = &mut band_depth[p_start..=p_end];
            let color_slice = &mut band_color[p_start..=p_end];
            let attribute_row_a = setup.attribute_ay * sample_y;
            let attribute_row_b = setup.attribute_by * sample_y;
            let attribute_row_c = setup.attribute_cy * sample_y;
            let sample_x0 = local_span.min as f64 + 0.5;
            let wa0 = (setup.attribute_ax * sample_x0 + attribute_row_a + setup.attribute_ac)
                * inverse_area;
            let wb0 = (setup.attribute_bx * sample_x0 + attribute_row_b + setup.attribute_bc)
                * inverse_area;
            let wc0 = (setup.attribute_cx * sample_x0 + attribute_row_c + setup.attribute_cc)
                * inverse_area;
            let mut iw_cur = setup.aiw * wa0 + setup.biw * wb0 + setup.ciw * wc0;
            let mut u_cur = setup.au * wa0 + setup.bu * wb0 + setup.cu * wc0;
            let mut v_cur = setup.av * wa0 + setup.bv * wb0 + setup.cv * wc0;
            let mut u2_cur = setup.au2 * wa0 + setup.bu2 * wb0 + setup.cu2 * wc0;
            let mut v2_cur = setup.av2 * wa0 + setup.bv2 * wb0 + setup.cv2 * wc0;
            let mut r_cur = setup.ar * wa0 + setup.br * wb0 + setup.cr * wc0;
            let mut g_cur = setup.ag * wa0 + setup.bg * wb0 + setup.cg * wc0;
            let mut b_cur = setup.ab * wa0 + setup.bb * wb0 + setup.cb * wc0;
            let mut a_cur = setup.aa * wa0 + setup.ba * wb0 + setup.ca * wc0;
            let dz_dx = (setup.az * setup.attribute_ax
                + setup.bz * setup.attribute_bx
                + setup.cz * setup.attribute_cx)
                * inverse_area;
            let z_row_base = (setup.az * (attribute_row_a + setup.attribute_ac)
                + setup.bz * (attribute_row_b + setup.attribute_bc)
                + setup.cz * (attribute_row_c + setup.attribute_cc))
                * inverse_area;
            let plane_depth_f32 = setup.plane_depth as f32;
            for (idx, (d_slot, c_slot)) in depth_slice
                .iter_mut()
                .zip(color_slice.iter_mut())
                .enumerate()
            {
                let depth = if setup.constant_depth {
                    plane_depth_f32
                } else {
                    let sample_x = (local_span.min + idx as i64) as f64 + 0.5;
                    clamp(
                        clamp((z_row_base + dz_dx * sample_x) * 0.5 + 0.5) * depth_range
                            + depth_near
                            + setup.polygon_depth_offset,
                    ) as f32
                };
                let old_depth = *d_slot;
                let pass = !((setup.depth_test == DepthTest::LessEqual && depth > old_depth)
                    || (setup.depth_test == DepthTest::Equal && depth != old_depth));
                if pass {
                    let reciprocal = (1.0f32 / iw_cur as f32) as f64;
                    let recip_f32 = reciprocal as f32;
                    let (mut r, mut g, mut blue, mut alpha) = if setup.white {
                        (1.0f32, 1.0f32, 1.0f32, 1.0f32)
                    } else {
                        (
                            clamp_f32(r_cur as f32 * recip_f32),
                            clamp_f32(g_cur as f32 * recip_f32),
                            clamp_f32(b_cur as f32 * recip_f32),
                            clamp_f32(a_cur as f32 * recip_f32),
                        )
                    };
                    let u = u_cur * reciprocal;
                    let v = v_cur * reciprocal;
                    local_did_sample = true;
                    match setup.texture {
                        BoundTexture::Uploaded(tex) => {
                            if let Some(cursor) = &mut local_primary_cursor {
                                sample_worker_nearest(
                                    cursor,
                                    tex,
                                    u,
                                    v,
                                    reciprocal,
                                    &setup.derivative,
                                    &mut local_sampled,
                                )?;
                            } else {
                                sample_perspective_bound(
                                    tex,
                                    u,
                                    v,
                                    reciprocal,
                                    &setup.derivative,
                                    &mut local_sampled,
                                )?;
                            }
                        }
                        BoundTexture::Constant(_) => {
                            sample_bound(setup.texture, u, v, 0.0, &mut local_sampled)?
                        }
                        BoundTexture::Incomplete => {}
                    }
                    r *= local_sampled.r as f32;
                    g *= local_sampled.g as f32;
                    blue *= local_sampled.b as f32;
                    if setup.primary_alpha {
                        alpha *= local_sampled.a as f32;
                    }
                    if opaque_modulate_fast {
                        let u2 = u2_cur * reciprocal;
                        let v2 = v2_cur * reciprocal;
                        match setup.secondary_texture {
                            BoundTexture::Uploaded(tex2) => {
                                if let Some(cursor) = &mut local_secondary_cursor {
                                    sample_worker_nearest(
                                        cursor,
                                        tex2,
                                        u2,
                                        v2,
                                        reciprocal,
                                        &setup.secondary_derivative,
                                        &mut local_sampled,
                                    )?;
                                } else {
                                    sample_perspective_bound(
                                        tex2,
                                        u2,
                                        v2,
                                        reciprocal,
                                        &setup.secondary_derivative,
                                        &mut local_sampled,
                                    )?;
                                }
                            }
                            BoundTexture::Constant(_) => sample_bound(
                                setup.secondary_texture,
                                u2,
                                v2,
                                0.0,
                                &mut local_sampled,
                            )?,
                            BoundTexture::Incomplete => {}
                        }
                        r *= local_sampled.r as f32;
                        g *= local_sampled.g as f32;
                        blue *= local_sampled.b as f32;
                        if setup.secondary_alpha {
                            alpha *= local_sampled.a as f32;
                        }
                    }
                    *c_slot =
                        color_word_f32(r, g, blue, if setup.alpha_bits == 0 { 1.0 } else { alpha });
                    *d_slot = depth;
                }
                iw_cur += diw_dx;
                u_cur += du_dx;
                v_cur += dv_dx;
                u2_cur += du2_dx;
                v2_cur += dv2_dx;
                r_cur += dr_dx;
                g_cur += dg_dx;
                b_cur += db_dx;
                a_cur += da_dx;
            }
        }
    }
    Ok(local_did_sample)
}
