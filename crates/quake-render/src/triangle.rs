// SPDX-License-Identifier: GPL-2.0-or-later
//! CPU fixed-function raster core (`render/cpu/triangle-kernel.ts`).
//! All arithmetic is f64; framebuffer depth is f64 like the TS Float64Array.

use crate::lighting::{interpolate_world_into, shade_q2_fragment_into, CpuTriangleLighting};
use crate::vmath::{Vec2f64, Vec4f64};

/// `Sample` in `render/cpu/triangle-kernel.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowSpan {
    pub min: f64,
    pub max: f64,
}

/// `clamp` in `render/cpu/triangle-kernel.ts`.
pub fn clamp(value: f64) -> f64 {
    // JS Math.max(0, Math.min(1, value)); `.max().min()` is the same.
    value.clamp(0.0, 1.0)
}

/// `byte` in `render/cpu/triangle-kernel.ts`.
pub fn byte(value: f64) -> u8 {
    (clamp(value) * 255.0).round() as u8
}

/// `colorWord` in `render/cpu/triangle-kernel.ts` (little-endian ABGR).
pub fn color_word(r: f64, g: f64, b: f64, a: f64) -> i32 {
    byte(r) as i32 | (byte(g) as i32) << 8 | (byte(b) as i32) << 16 | (byte(a) as i32) << 24
}

/// `BlendFactor` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BlendFactor {
    Zero,
    One,
    SrcColor,
    OneMinusSrcColor,
    DstColor,
    OneMinusDstColor,
    SrcAlpha,
    OneMinusSrcAlpha,
    DstAlpha,
    OneMinusDstAlpha,
    SrcAlphaSaturate,
}

/// `RenderState.blend` subset in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlendState {
    pub source: BlendFactor,
    pub destination: BlendFactor,
}

/// `factor` in `render/cpu/triangle-kernel.ts`.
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
    state: &BlendState,
    alpha_channel: bool,
) -> u8 {
    byte(
        source
            * factor(
                state.source,
                source,
                destination,
                source_alpha,
                destination_alpha,
                alpha_channel,
            )
            + destination
                * factor(
                    state.destination,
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

/// `RenderState.alphaTest` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaTest {
    None,
    Gt0,
    Lt128,
    Ge128,
}

/// `TextureEnvironment` in `contracts/render.ts` (`TextureBundle`).
#[derive(Clone, Copy, Debug, PartialEq)]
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

/// `ImageInternalFormat` in `render/cpu/triangle-kernel.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageInternalFormat {
    Rgb8,
    Rgba8,
}

/// `textureHasAlpha` in `render/cpu/triangle-kernel.ts`.
pub fn texture_has_alpha(internal_format: ImageInternalFormat) -> bool {
    internal_format == ImageInternalFormat::Rgba8
}

/// `TextureStorage` in `render/cpu/triangle-kernel.ts`.
/// `componentMaximum` is always 255.
#[derive(Clone, Debug, PartialEq)]
pub struct TextureStorage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub internal_format: ImageInternalFormat,
    pub has_alpha: bool,
}

impl TextureStorage {
    pub fn new(
        width: u32,
        height: u32,
        pixels: Vec<u8>,
        internal_format: ImageInternalFormat,
    ) -> Self {
        Self {
            width,
            height,
            has_alpha: texture_has_alpha(internal_format),
            pixels,
            internal_format,
        }
    }
}

/// `TextureSampling.wrap` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextureWrap {
    Repeat,
    Clamp,
}

/// `UploadedTexture` in `render/cpu/triangle-kernel.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct UploadedTexture {
    pub internal_format: ImageInternalFormat,
    pub wrap: TextureWrap,
    pub minify_linear: bool,
    pub magnify_linear: bool,
    pub mipmapping: MipMapping,
    pub magnification_limit: f64,
    pub levels: Vec<TextureStorage>,
    pub border_color: Vec4f64,
}

/// `mipmapping` in `UploadedTexture`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MipMapping {
    None,
    Nearest,
    Linear,
}

/// `ConstantTexture` in `triangle-kernel.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ConstantTexture {
    pub internal_format: ImageInternalFormat,
    pub sample: Sample,
}

/// `BoundTexture` in `triangle-kernel.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum BoundTexture {
    Uploaded(UploadedTexture),
    Constant(ConstantTexture),
    Incomplete,
}

/// `TexturePlaneDerivative` in `render/cpu/triangle-kernel.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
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

/// `LineTextureDerivative` in `render/cpu/lines.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineTextureDerivative {
    pub ds_per_pixel: f64,
    pub dt_per_pixel: f64,
}

const COMPONENT_MAXIMUM: f64 = 255.0;

fn wrap_texel(index: i32, size: u32) -> usize {
    // UVs were reduced to [0,1), so bilinear neighbors are at most one
    // texel outside.
    (if index < 0 {
        index + size as i32
    } else if index >= size as i32 {
        index - size as i32
    } else {
        index
    }) as usize
}

/// `sampleLevelRepeat` in `render/cpu/triangle-kernel.ts`.
/// Repeat-wrap sampling: the world/model hot path.
fn sample_level_repeat(
    texture: &TextureStorage,
    u: f64,
    v: f64,
    linear: bool,
    output: &mut Sample,
) {
    let width = texture.width;
    let height = texture.height;
    let data = &texture.pixels;
    let maximum = COMPONENT_MAXIMUM;
    let u = u - u.floor();
    let v = v - v.floor();
    if !linear {
        let x = ((u * width as f64).floor() as u32).min(width - 1);
        let y = ((v * height as f64).floor() as u32).min(height - 1);
        let offset = (y * width + x) as usize * 4;
        output.r = data[offset] as f64 / maximum;
        output.g = data[offset + 1] as f64 / maximum;
        output.b = data[offset + 2] as f64 / maximum;
        output.a = data[offset + 3] as f64 / maximum;
        return;
    }
    let x = u * width as f64 - 0.5;
    let y = v * height as f64 - 0.5;
    let mut x0 = x.floor() as i32;
    let mut y0 = y.floor() as i32;
    let fx = x - x0 as f64;
    let fy = y - y0 as f64;
    let mut x1 = x0 + 1;
    let mut y1 = y0 + 1;
    if (width & (width - 1)) == 0 && (height & (height - 1)) == 0 {
        // Power-of-two masks replicate GLSL bitwise wrap on f64→int32.
        x0 &= width as i32 - 1;
        x1 &= width as i32 - 1;
        y0 &= height as i32 - 1;
        y1 &= height as i32 - 1;
        let (xu0, xu1) = (x0 as usize, x1 as usize);
        let (yu0, yu1) = (y0 as usize, y1 as usize);
        bilinear(
            texture,
            data,
            (yu0, xu0),
            (yu0, xu1),
            (yu1, xu0),
            (yu1, xu1),
            fx,
            fy,
            output,
        );
        return;
    }
    let (xu0, xu1) = (wrap_texel(x0, width), wrap_texel(x1, width));
    let (yu0, yu1) = (wrap_texel(y0, height), wrap_texel(y1, height));
    bilinear(
        texture,
        data,
        (yu0, xu0),
        (yu0, xu1),
        (yu1, xu0),
        (yu1, xu1),
        fx,
        fy,
        output,
    );
}

#[allow(clippy::too_many_arguments)]
fn bilinear(
    texture: &TextureStorage,
    data: &[u8],
    p00: (usize, usize),
    p10: (usize, usize),
    p01: (usize, usize),
    p11: (usize, usize),
    fx: f64,
    fy: f64,
    output: &mut Sample,
) {
    let width = texture.width as usize;
    let maximum = COMPONENT_MAXIMUM;
    let w00 = (1.0 - fx) * (1.0 - fy) / maximum;
    let w10 = fx * (1.0 - fy) / maximum;
    let w01 = (1.0 - fx) * fy / maximum;
    let w11 = fx * fy / maximum;
    let p00 = (p00.0 * width + p00.1) * 4;
    let p10 = (p10.0 * width + p10.1) * 4;
    let p01 = (p01.0 * width + p01.1) * 4;
    let p11 = (p11.0 * width + p11.1) * 4;
    output.r = data[p00] as f64 * w00
        + data[p10] as f64 * w10
        + data[p01] as f64 * w01
        + data[p11] as f64 * w11;
    output.g = data[p00 + 1] as f64 * w00
        + data[p10 + 1] as f64 * w10
        + data[p01 + 1] as f64 * w01
        + data[p11 + 1] as f64 * w11;
    output.b = data[p00 + 2] as f64 * w00
        + data[p10 + 2] as f64 * w10
        + data[p01 + 2] as f64 * w01
        + data[p11 + 2] as f64 * w11;
    output.a = if texture.has_alpha {
        data[p00 + 3] as f64 * w00
            + data[p10 + 3] as f64 * w10
            + data[p01 + 3] as f64 * w01
            + data[p11 + 3] as f64 * w11
    } else {
        1.0
    };
}

/// `sampleLevel` in `render/cpu/triangle-kernel.ts`.
fn sample_level(
    texture: &TextureStorage,
    border: Vec4f64,
    u: f64,
    v: f64,
    wrap: TextureWrap,
    linear: bool,
    output: &mut Sample,
) {
    if wrap == TextureWrap::Repeat {
        sample_level_repeat(texture, u, v, linear, output);
        return;
    }
    let width = texture.width;
    let height = texture.height;
    let data = &texture.pixels;
    let maximum = COMPONENT_MAXIMUM;
    let u = clamp(u);
    let v = clamp(v);
    if !linear {
        let x = ((u * width as f64).floor() as u32).min(width - 1);
        let y = ((v * height as f64).floor() as u32).min(height - 1);
        let offset = (y * width + x) as usize * 4;
        output.r = data[offset] as f64 / maximum;
        output.g = data[offset + 1] as f64 / maximum;
        output.b = data[offset + 2] as f64 / maximum;
        output.a = data[offset + 3] as f64 / maximum;
        return;
    }
    let x = u * width as f64 - 0.5;
    let y = v * height as f64 - 0.5;
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = x - x0 as f64;
    let fy = y - y0 as f64;
    let x1 = x0 + 1;
    let y1 = y0 + 1;
    let w00 = (1.0 - fx) * (1.0 - fy) / maximum;
    let w10 = fx * (1.0 - fy) / maximum;
    let w01 = (1.0 - fx) * fy / maximum;
    let w11 = fx * fy / maximum;
    let has_border = x0 < 0 || y0 < 0 || x1 >= width as i32 || y1 >= height as i32;
    let mut border_weight = 0.0;
    if has_border {
        // A negative offset denotes a GL_CLAMP border tap, not the nearest edge texel.
        let offsets: [isize; 4] = [
            if x0 < 0 || y0 < 0 {
                -1
            } else {
                ((y0 as usize * width as usize + x0 as usize) * 4) as isize
            },
            if x1 >= width as i32 || y0 < 0 {
                -1
            } else {
                ((y0 as usize * width as usize + x1 as usize) * 4) as isize
            },
            if x0 < 0 || y1 >= height as i32 {
                -1
            } else {
                ((y1 as usize * width as usize + x0 as usize) * 4) as isize
            },
            if x1 >= width as i32 || y1 >= height as i32 {
                -1
            } else {
                ((y1 as usize * width as usize + x1 as usize) * 4) as isize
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
            let tap_offset = tap_offset as usize;
            r += data[tap_offset] as f64 * weight;
            g += data[tap_offset + 1] as f64 * weight;
            b += data[tap_offset + 2] as f64 * weight;
            a += data[tap_offset + 3] as f64 * weight;
        }
        border_weight = ((if offsets[0] < 0 { w00 } else { 0.0 })
            + (if offsets[1] < 0 { w10 } else { 0.0 })
            + (if offsets[2] < 0 { w01 } else { 0.0 })
            + (if offsets[3] < 0 { w11 } else { 0.0 }))
            * maximum;
        output.r = r;
        output.g = g;
        output.b = b;
        // RGB storage contributes no alpha to any texture environment.
        output.a = if texture.has_alpha { a } else { 1.0 };
    } else {
        bilinear(
            texture,
            data,
            (y0 as usize, x0 as usize),
            (y0 as usize, x1 as usize),
            (y1 as usize, x0 as usize),
            (y1 as usize, x1 as usize),
            fx,
            fy,
            output,
        );
    }
    if has_border {
        // Math.fround on the border color: the TS side stores border channels
        // as f32 GLSL floats.
        output.r += (border.x as f32) as f64 * border_weight;
        output.g += (border.y as f32) as f64 * border_weight;
        output.b += (border.z as f32) as f64 * border_weight;
        if texture.has_alpha {
            output.a += (border.w as f32) as f64 * border_weight;
        }
    }
}

const NEAREST_MIP_GUARD: f64 = 2.3283064365386963e-10;
const MIN_NEAREST_COMPONENT: f64 = 6.21e-61;
const MAX_NEAREST_COMPONENT: f64 = 1.611e60;

fn derivative_length(x: f64, y: f64) -> f64 {
    if x == 0.0 {
        y.abs()
    } else if y == 0.0 {
        x.abs()
    } else {
        (x * x + y * y).sqrt()
    }
}

fn nearest_rho_estimate(x_u: f64, x_v: f64, y_u: f64, y_v: f64) -> f64 {
    let (ax_u, ax_v, ay_u, ay_v) = (x_u.abs(), x_v.abs(), y_u.abs(), y_v.abs());
    if (ax_u == 0.0 || (MIN_NEAREST_COMPONENT..=MAX_NEAREST_COMPONENT).contains(&ax_u))
        && (ax_v == 0.0 || (MIN_NEAREST_COMPONENT..=MAX_NEAREST_COMPONENT).contains(&ax_v))
        && (ay_u == 0.0 || (MIN_NEAREST_COMPONENT..=MAX_NEAREST_COMPONENT).contains(&ay_u))
        && (ay_v == 0.0 || (MIN_NEAREST_COMPONENT..=MAX_NEAREST_COMPONENT).contains(&ay_v))
    {
        (x_u * x_u + x_v * x_v).max(y_u * y_u + y_v * y_v).sqrt()
    } else {
        0.0
    }
}

/// Borrowed bound texture, so `sampleWorkerNearest`'s fallback can take the
/// same `sampleBound` path as the uniform-LOD sampler.
pub enum BoundRef<'a> {
    Uploaded(&'a UploadedTexture),
    Constant(&'a ConstantTexture),
    Incomplete,
}

impl<'a> BoundRef<'a> {
    pub fn from_bound(texture: &'a BoundTexture) -> Self {
        match texture {
            BoundTexture::Uploaded(texture) => BoundRef::Uploaded(texture),
            BoundTexture::Constant(texture) => BoundRef::Constant(texture),
            BoundTexture::Incomplete => BoundRef::Incomplete,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sample_bound_components(
    texture: BoundRef<'_>,
    u: f64,
    v: f64,
    rho: Option<f64>,
    output: &mut Sample,
    x_u: f64,
    x_v: f64,
    y_u: f64,
    y_v: f64,
) {
    let texture = match texture {
        BoundRef::Uploaded(texture) => texture,
        BoundRef::Constant(texture) => {
            output.r = texture.sample.r;
            output.g = texture.sample.g;
            output.b = texture.sample.b;
            output.a = texture.sample.a;
            return;
        }
        BoundRef::Incomplete => return,
    };
    let mut rho = rho;
    let mut estimated = false;
    if rho.is_none() {
        let estimate = if texture.mipmapping == MipMapping::Nearest {
            nearest_rho_estimate(x_u, x_v, y_u, y_v)
        } else {
            0.0
        };
        if estimate > 0.0
            && (estimate * (1.0 + NEAREST_MIP_GUARD) <= texture.magnification_limit
                || estimate * (1.0 - NEAREST_MIP_GUARD) > texture.magnification_limit)
        {
            rho = Some(estimate);
            estimated = true;
        } else {
            rho = Some(derivative_length(x_u, x_v).max(derivative_length(y_u, y_v)));
        }
    }
    let mut rho = rho.unwrap();
    // OpenGL 2.1 equations 3.18, 3.27-3.29. This CPU profile uses ideal rho;
    // drivers may approximate it, so LOD is deterministic rather than driver exact.
    if rho <= texture.magnification_limit {
        sample_level(
            &texture.levels[0],
            texture.border_color,
            u,
            v,
            texture.wrap,
            texture.magnify_linear,
            output,
        );
        return;
    }
    if texture.mipmapping == MipMapping::None {
        sample_level(
            &texture.levels[0],
            texture.border_color,
            u,
            v,
            texture.wrap,
            texture.minify_linear,
            output,
        );
        return;
    }
    let last_level = texture.levels.len() as i32 - 1;
    let mut lambda = (last_level as f64).min(rho.log2());
    if estimated {
        let shifted = lambda + 0.5;
        let fraction = shifted - shifted.floor();
        if !(fraction > NEAREST_MIP_GUARD && 1.0 - fraction > NEAREST_MIP_GUARD) {
            rho = derivative_length(x_u, x_v).max(derivative_length(y_u, y_v));
            lambda = (last_level as f64).min(rho.log2());
        }
    }
    let between_levels = texture.mipmapping == MipMapping::Linear;
    let selected = if between_levels {
        lambda.floor()
    } else {
        (lambda + 0.5).ceil() - 1.0
    }
    .max(0.0) as usize;
    let first = &texture.levels[selected];
    sample_level(
        first,
        texture.border_color,
        u,
        v,
        texture.wrap,
        texture.minify_linear,
        output,
    );
    let fraction = lambda - selected as f64;
    if !between_levels || fraction == 0.0 {
        return;
    }
    let (r, g, b, a) = (output.r, output.g, output.b, output.a);
    let second = &texture.levels[selected + 1];
    sample_level(
        second,
        texture.border_color,
        u,
        v,
        texture.wrap,
        texture.minify_linear,
        output,
    );
    output.r = r * (1.0 - fraction) + output.r * fraction;
    output.g = g * (1.0 - fraction) + output.g * fraction;
    output.b = b * (1.0 - fraction) + output.b * fraction;
    output.a = a * (1.0 - fraction) + output.a * fraction;
}

/// `sampleBound` in `render/cpu/triangle-kernel.ts` (uniform LOD).
pub fn sample_bound(texture: &BoundTexture, u: f64, v: f64, rho: f64, output: &mut Sample) {
    sample_bound_components(
        BoundRef::from_bound(texture),
        u,
        v,
        Some(rho),
        output,
        0.0,
        0.0,
        0.0,
        0.0,
    );
}

/// `sampleLineBound` in `render/cpu/lines.ts` via `triangle-kernel.ts`.
pub fn sample_line_bound(
    texture: &BoundTexture,
    coordinate: Vec2f64,
    derivative: LineTextureDerivative,
    output: &mut Sample,
) {
    let rho = match texture {
        BoundTexture::Uploaded(texture) if texture.mipmapping != MipMapping::None => {
            (derivative.ds_per_pixel * texture.levels[0].width as f64)
                .hypot(derivative.dt_per_pixel * texture.levels[0].height as f64)
        }
        _ => 0.0,
    };
    sample_bound(texture, coordinate.x, coordinate.y, rho, output);
}

fn sample_perspective_bound(
    texture: &BoundTexture,
    u: f64,
    v: f64,
    reciprocal: f64,
    derivative: &TexturePlaneDerivative,
    output: &mut Sample,
) {
    let mut rho: Option<f64> = Some(0.0);
    let (mut x_u, mut x_v, mut y_u, mut y_v) = (0.0, 0.0, 0.0, 0.0);
    if let BoundTexture::Uploaded(texture) = texture {
        if texture.mipmapping == MipMapping::None {
            sample_level(
                &texture.levels[0],
                texture.border_color,
                derivative.u_anchor + u,
                derivative.v_anchor + v,
                texture.wrap,
                texture.magnify_linear,
                output,
            );
            return;
        }
        let (width, height) = (
            texture.levels[0].width as f64,
            texture.levels[0].height as f64,
        );
        // u/v are the quotient relative to a per-unit anchor. The common offset
        // contributes no derivative and never enters this cancellation-prone sum.
        x_u = (derivative.u_dx - u * derivative.q_dx) * reciprocal * width;
        x_v = (derivative.v_dx - v * derivative.q_dx) * reciprocal * height;
        y_u = (derivative.u_dy - u * derivative.q_dy) * reciprocal * width;
        y_v = (derivative.v_dy - v * derivative.q_dy) * reciprocal * height;
        rho = None;
    }
    sample_bound_components(
        BoundRef::from_bound(texture),
        derivative.u_anchor + u,
        derivative.v_anchor + v,
        rho,
        output,
        x_u,
        x_v,
        y_u,
        y_v,
    );
}

/// Worker nearest-mip cursor (`NearestMipCursor` in `triangle-kernel.ts`).
pub struct NearestMipCursor<'a> {
    pub texture: &'a UploadedTexture,
    pub selected: usize,
    pub lower_squared: f64,
    pub upper_squared: f64,
}

impl<'a> NearestMipCursor<'a> {
    pub fn new(texture: &'a UploadedTexture) -> Self {
        Self {
            texture,
            selected: 0,
            lower_squared: f64::INFINITY,
            upper_squared: f64::NEG_INFINITY,
        }
    }
}

/// `sampleWorkerNearest` in `render/cpu/triangle-kernel.ts`.
pub fn sample_worker_nearest(
    cursor: &mut NearestMipCursor<'_>,
    u: f64,
    v: f64,
    reciprocal: f64,
    derivative: &TexturePlaneDerivative,
    output: &mut Sample,
) {
    let texture = cursor.texture;
    let (width, height) = (
        texture.levels[0].width as f64,
        texture.levels[0].height as f64,
    );
    let x_u = (derivative.u_dx - u * derivative.q_dx) * reciprocal * width;
    let x_v = (derivative.v_dx - v * derivative.q_dx) * reciprocal * height;
    let y_u = (derivative.u_dy - u * derivative.q_dy) * reciprocal * width;
    let y_v = (derivative.v_dy - v * derivative.q_dy) * reciprocal * height;
    let (ax_u, ax_v, ay_u, ay_v) = (x_u.abs(), x_v.abs(), y_u.abs(), y_v.abs());
    if (ax_u == 0.0 || (MIN_NEAREST_COMPONENT..=MAX_NEAREST_COMPONENT).contains(&ax_u))
        && (ax_v == 0.0 || (MIN_NEAREST_COMPONENT..=MAX_NEAREST_COMPONENT).contains(&ax_v))
        && (ay_u == 0.0 || (MIN_NEAREST_COMPONENT..=MAX_NEAREST_COMPONENT).contains(&ay_u))
        && (ay_v == 0.0 || (MIN_NEAREST_COMPONENT..=MAX_NEAREST_COMPONENT).contains(&ay_v))
    {
        let square = (x_u * x_u + x_v * x_v).max(y_u * y_u + y_v * y_v);
        if square > cursor.lower_squared && square < cursor.upper_squared {
            let first = &texture.levels[cursor.selected];
            sample_level(
                first,
                texture.border_color,
                derivative.u_anchor + u,
                derivative.v_anchor + v,
                texture.wrap,
                texture.minify_linear,
                output,
            );
            return;
        }
        let estimate = square.sqrt();
        if estimate > 0.0 {
            // Reviewed Bun/Linux math bounds enclose the original hypot result here.
            let lower = estimate * (1.0 - NEAREST_MIP_GUARD);
            let upper = estimate * (1.0 + NEAREST_MIP_GUARD);
            if upper <= texture.magnification_limit {
                sample_level(
                    &texture.levels[0],
                    texture.border_color,
                    derivative.u_anchor + u,
                    derivative.v_anchor + v,
                    texture.wrap,
                    texture.magnify_linear,
                    output,
                );
                return;
            }
            if lower > texture.magnification_limit {
                let shifted = ((texture.levels.len() - 1) as f64).min(estimate.log2()) + 0.5;
                let fraction = shifted - shifted.floor();
                if fraction > NEAREST_MIP_GUARD && 1.0 - fraction > NEAREST_MIP_GUARD {
                    let selected = (shifted.ceil() - 1.0).max(0.0) as usize;
                    let first = &texture.levels[selected];
                    let _ = first;
                    cursor.selected = selected;
                    if selected <= 30
                        && (texture.magnification_limit == 1.0
                            || texture.magnification_limit == std::f64::consts::SQRT_2)
                    {
                        let boundary = std::f64::consts::SQRT_2 * (1 << selected) as f64;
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
                        cursor.upper_squared = if upper_bin.is_infinite() {
                            f64::INFINITY
                        } else {
                            upper_bin * upper_bin * (1.0 - 4.0 * NEAREST_MIP_GUARD)
                        };
                    } else {
                        cursor.lower_squared = f64::INFINITY;
                        cursor.upper_squared = f64::NEG_INFINITY;
                    }
                    sample_level(
                        &texture.levels[selected],
                        texture.border_color,
                        derivative.u_anchor + u,
                        derivative.v_anchor + v,
                        texture.wrap,
                        texture.minify_linear,
                        output,
                    );
                    return;
                }
            }
        }
    }
    let rho = derivative_length(x_u, x_v).max(derivative_length(y_u, y_v));
    sample_bound_components(
        BoundRef::Uploaded(texture),
        derivative.u_anchor + u,
        derivative.v_anchor + v,
        Some(rho),
        output,
        0.0,
        0.0,
        0.0,
        0.0,
    );
}

/// `Framebuffer` in `render/cpu/triangle-kernel.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Framebuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub color_words: Vec<i32>,
    pub depth: Vec<f32>,
    pub stencil: Option<Vec<u32>>,
    /// Absolute origin of storage; stride is measured in pixels.
    pub origin_x: i32,
    pub origin_y: i32,
    pub stride: i32,
}

/// `stencilFragment` in `render/cpu/triangle-kernel.ts`.
#[allow(clippy::too_many_arguments)]
pub fn stencil_fragment(
    stencil: &mut [u32],
    index: usize,
    depth_passed: bool,
    stencil_function: StencilFunction,
    stencil_compare_mask: u32,
    stencil_write_mask: u32,
    stencil_maximum: u32,
    stencil_depth_fail: StencilOperation,
    stencil_depth_pass: StencilOperation,
) -> bool {
    if stencil_function == StencilFunction::NonZero && (stencil[index] & stencil_compare_mask) == 0
    {
        return false;
    }
    let operation = if depth_passed {
        stencil_depth_pass
    } else {
        stencil_depth_fail
    };
    let previous = stencil[index];
    let next = match operation {
        StencilOperation::Keep => previous,
        StencilOperation::Increment => (previous + 1).min(stencil_maximum),
        StencilOperation::Decrement => previous.saturating_sub(1),
    };
    stencil[index] = (previous & !stencil_write_mask) | (next & stencil_write_mask);
    depth_passed
}

/// `stencilFunction` in `triangle-kernel.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StencilFunction {
    Always,
    NonZero,
}

/// Stencil depth operations in `triangle-kernel.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StencilOperation {
    Keep,
    Increment,
    Decrement,
}

fn trim_span(span: &mut RowSpan, slope: f64, row: f64, constant: f64, inclusive: bool) {
    if span.min > span.max {
        return;
    }
    if slope == 0.0 {
        let value = row + constant;
        if value < 0.0 || (value == 0.0 && !inclusive) {
            span.max = span.min - 1.0;
        }
        return;
    }
    let crossing = -(row + constant) / slope - 0.5;
    // Algebra locates the crossing; the original edge expression corrects
    // rounding and lower-left equality at the boundary. The expression is
    // monotone across the row, so every pixel in the resulting span is covered.
    if slope > 0.0 {
        let mut min = span.min.max((span.max + 1.0).min(crossing.floor()));
        while min > span.min {
            let value = slope * (min - 0.5) + row + constant;
            if !(value > 0.0 || (value == 0.0 && inclusive)) {
                break;
            }
            min -= 1.0;
        }
        while min <= span.max {
            let value = slope * (min + 0.5) + row + constant;
            if value > 0.0 || (value == 0.0 && inclusive) {
                break;
            }
            min += 1.0;
        }
        span.min = min;
    } else {
        let mut max = (span.min - 1.0).max(span.max.min(crossing.ceil()));
        while max < span.max {
            let value = slope * (max + 1.5) + row + constant;
            if !(value > 0.0 || (value == 0.0 && inclusive)) {
                break;
            }
            max += 1.0;
        }
        while max >= span.min {
            let value = slope * (max + 0.5) + row + constant;
            if value > 0.0 || (value == 0.0 && inclusive) {
                break;
            }
            max -= 1.0;
        }
        span.max = max;
    }
}

/// `BatchFog` in `contracts/render.ts` (f64 flavor).
#[derive(Clone, Debug, PartialEq)]
pub enum BatchFog {
    Exp2 {
        effect: FogEffect,
        color: Vec4f64,
        density: f64,
    },
    Constant {
        color: Vec4f64,
        amount: f64,
    },
}

/// Fog `effect` in `BatchFog` (exp2 form).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FogEffect {
    Color,
    None,
    Rgb,
    Alpha,
    Rgba,
    Overlay,
}

/// `RenderState.depthTest` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DepthTest {
    LessEqual,
    Equal,
    Always,
}

/// `blending` in `TriangleSetup`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Blending {
    Opaque,
    Alpha,
    Add,
    Multiply,
    DstColorInverseDstAlpha,
    General,
}

/// `TriangleSetup` in `render/cpu/triangle-kernel.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct TriangleSetup {
    pub fog_depth_scale: f64,
    pub fog: Option<BatchFog>,
    pub texture_effect_luminance_alpha: bool,
    pub lighting: CpuTriangleLighting,
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
    pub inverse_area: f64,
    pub depth_near: f64,
    pub depth_far: f64,
    pub edge_a_x: f64,
    pub edge_a_y: f64,
    pub edge_a_c: f64,
    pub edge_b_x: f64,
    pub edge_b_y: f64,
    pub edge_b_c: f64,
    pub edge_c_x: f64,
    pub edge_c_y: f64,
    pub edge_c_c: f64,
    pub attribute_a_x: f64,
    pub attribute_a_y: f64,
    pub attribute_a_c: f64,
    pub attribute_b_x: f64,
    pub attribute_b_y: f64,
    pub attribute_b_c: f64,
    pub attribute_c_x: f64,
    pub attribute_c_y: f64,
    pub attribute_c_c: f64,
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
    pub width: f64,
    pub height: f64,
    pub state: BlendState,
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

/// `runTriangleRows` in `render/cpu/triangle-kernel.ts`.
pub fn run_triangle_rows(
    setup: &TriangleSetup,
    framebuffer: &mut Framebuffer,
    sampled: &mut Sample,
) -> bool {
    run_triangle_rows_internal(setup, framebuffer, sampled, setup.min_y, setup.max_y)
}

/// `runWorkerTriangleRows` in `render/cpu/triangle-kernel.ts`.
pub fn run_worker_triangle_rows(
    setup: &TriangleSetup,
    framebuffer: &mut Framebuffer,
    sampled: &mut Sample,
    first_y: f64,
    last_y: f64,
) -> bool {
    run_triangle_rows_internal(setup, framebuffer, sampled, first_y, last_y)
}

fn run_triangle_rows_internal(
    setup: &TriangleSetup,
    framebuffer: &mut Framebuffer,
    sampled: &mut Sample,
    first_y: f64,
    last_y: f64,
) -> bool {
    // Limits restrict iteration only; coverage and interpolation retain absolute coordinates.
    let (min_x, max_x, min_y, max_y) = (setup.min_x, setup.max_x, setup.min_y, setup.max_y);
    let (inverse_area, depth_near, depth_far) =
        (setup.inverse_area, setup.depth_near, setup.depth_far);
    let (edge_a_x, edge_a_y, edge_a_c) = (setup.edge_a_x, setup.edge_a_y, setup.edge_a_c);
    let (edge_b_x, edge_b_y, edge_b_c) = (setup.edge_b_x, setup.edge_b_y, setup.edge_b_c);
    let (edge_c_x, edge_c_y, edge_c_c) = (setup.edge_c_x, setup.edge_c_y, setup.edge_c_c);
    let (attribute_a_x, attribute_a_y, attribute_a_c) = (
        setup.attribute_a_x,
        setup.attribute_a_y,
        setup.attribute_a_c,
    );
    let (attribute_b_x, attribute_b_y, attribute_b_c) = (
        setup.attribute_b_x,
        setup.attribute_b_y,
        setup.attribute_b_c,
    );
    let (attribute_c_x, attribute_c_y, attribute_c_c) = (
        setup.attribute_c_x,
        setup.attribute_c_y,
        setup.attribute_c_c,
    );
    let (az, bz, cz) = (setup.az, setup.bz, setup.cz);
    let (polygon_depth_offset, plane_depth) = (setup.polygon_depth_offset, setup.plane_depth);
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
    let (white, depth_write, stencil_enabled, color_write, texture_consumed) = (
        setup.white,
        setup.depth_write,
        setup.stencil_enabled,
        setup.color_write,
        setup.texture_consumed,
    );
    let (primary_alpha, secondary_alpha, constant_depth) = (
        setup.primary_alpha,
        setup.secondary_alpha,
        setup.constant_depth,
    );
    let (blending, depth_test, alpha_test, secondary_environment) = (
        setup.blending,
        setup.depth_test,
        setup.alpha_test,
        setup.secondary_environment,
    );
    let (texture, secondary_texture, derivative, secondary_derivative) = (
        &setup.texture,
        &setup.secondary_texture,
        &setup.derivative,
        &setup.secondary_derivative,
    );
    let (stencil_function, stencil_compare_mask, stencil_write_mask, stencil_maximum) = (
        setup.stencil_function,
        setup.stencil_compare_mask,
        setup.stencil_write_mask,
        setup.stencil_maximum,
    );
    let (stencil_depth_fail, stencil_depth_pass, state, alpha_bits) = (
        setup.stencil_depth_fail,
        setup.stencil_depth_pass,
        &setup.state,
        setup.alpha_bits,
    );
    let lighting = &setup.lighting;
    let fragment_lit =
        texture_consumed && !matches!(lighting.parameters, crate::lighting::BatchLighting::Vertex);
    let luminance_alpha = setup.texture_effect_luminance_alpha;
    let depth_range = depth_far - depth_near;
    let fog = &setup.fog;
    let fog_depth_scale = setup.fog_depth_scale;
    let fb_origin_x = framebuffer.origin_x as f64;
    let fb_origin_y = framebuffer.origin_y as f64;
    let fb_stride = framebuffer.stride as f64;
    let mut did_sample = false;
    let mut span = RowSpan {
        min: min_x,
        max: max_x,
    };
    let mut primary_cursor: Option<NearestMipCursor<'_>> = match texture {
        BoundTexture::Uploaded(texture)
            if texture_consumed && texture.mipmapping == MipMapping::Nearest =>
        {
            Some(NearestMipCursor::new(texture))
        }
        _ => None,
    };
    let mut secondary_cursor: Option<NearestMipCursor<'_>> = match secondary_texture {
        BoundTexture::Uploaded(texture)
            if texture_consumed
                && secondary_environment.is_some()
                && texture.mipmapping == MipMapping::Nearest =>
        {
            Some(NearestMipCursor::new(texture))
        }
        _ => None,
    };
    // Opaque-span specialization: the dominant world/model case (single
    // textured surface, vertex lighting, opaque blending, no alpha test,
    // stencil or fog) runs the identical fragment arithmetic without the
    // per-fragment invariant branches of the general loop below.
    let opaque_fast = texture_consumed
        && !white
        && !fragment_lit
        && secondary_environment.is_none()
        && fog.is_none()
        && !luminance_alpha
        && alpha_test == AlphaTest::None
        && !stencil_enabled
        && blending == Blending::Opaque
        && color_write
        && depth_write
        && *texture != BoundTexture::Incomplete;
    // Depth-only specialization (shadow atlas casters): with no texture
    // consumed, no color write, no stencil and no alpha test, the general
    // loop's only observable effects are the depth test and depth write.
    let depth_only = !texture_consumed
        && !color_write
        && depth_write
        && !stencil_enabled
        && alpha_test == AlphaTest::None;
    if depth_only {
        let mut y = min_y.max(first_y);
        while y <= max_y.min(last_y) {
            let (sample_y, row_a, row_b, row_c) = (
                y + 0.5,
                edge_a_y * (y + 0.5),
                edge_b_y * (y + 0.5),
                edge_c_y * (y + 0.5),
            );
            let (attribute_row_a, attribute_row_b, attribute_row_c) = (
                attribute_a_y * sample_y,
                attribute_b_y * sample_y,
                attribute_c_y * sample_y,
            );
            let row_offset = (y - fb_origin_y) * fb_stride - fb_origin_x;
            span.min = min_x;
            span.max = max_x;
            trim_span(&mut span, edge_a_x, row_a, edge_a_c, edge_a_inclusive);
            trim_span(&mut span, edge_b_x, row_b, edge_b_c, edge_b_inclusive);
            trim_span(&mut span, edge_c_x, row_c, edge_c_c, edge_c_inclusive);
            let mut x = span.min;
            while x <= span.max {
                let sample_x = x + 0.5;
                let wa =
                    (attribute_a_x * sample_x + attribute_row_a + attribute_a_c) * inverse_area;
                let wb =
                    (attribute_b_x * sample_x + attribute_row_b + attribute_b_c) * inverse_area;
                let wc =
                    (attribute_c_x * sample_x + attribute_row_c + attribute_c_c) * inverse_area;
                let depth = (if constant_depth {
                    plane_depth
                } else {
                    clamp(
                        clamp((az * wa + bz * wb + cz * wc) * 0.5 + 0.5) * depth_range
                            + depth_near
                            + polygon_depth_offset,
                    )
                }) as f32;
                let pixel = (row_offset + x) as usize;
                let old_depth = framebuffer.depth[pixel];
                if (depth_test == DepthTest::LessEqual && depth > old_depth)
                    || (depth_test == DepthTest::Equal && depth != old_depth)
                {
                    x += 1.0;
                    continue;
                }
                framebuffer.depth[pixel] = depth;
                x += 1.0;
            }
            y += 1.0;
        }
        return did_sample;
    }
    if opaque_fast {
        let mut y = min_y.max(first_y);
        while y <= max_y.min(last_y) {
            let (sample_y, row_a, row_b, row_c) = (
                y + 0.5,
                edge_a_y * (y + 0.5),
                edge_b_y * (y + 0.5),
                edge_c_y * (y + 0.5),
            );
            let (attribute_row_a, attribute_row_b, attribute_row_c) = (
                attribute_a_y * sample_y,
                attribute_b_y * sample_y,
                attribute_c_y * sample_y,
            );
            let row_offset = (y - fb_origin_y) * fb_stride - fb_origin_x;
            span.min = min_x;
            span.max = max_x;
            trim_span(&mut span, edge_a_x, row_a, edge_a_c, edge_a_inclusive);
            trim_span(&mut span, edge_b_x, row_b, edge_b_c, edge_b_inclusive);
            trim_span(&mut span, edge_c_x, row_c, edge_c_c, edge_c_inclusive);
            let mut x = span.min;
            while x <= span.max {
                let sample_x = x + 0.5;
                let wa =
                    (attribute_a_x * sample_x + attribute_row_a + attribute_a_c) * inverse_area;
                let wb =
                    (attribute_b_x * sample_x + attribute_row_b + attribute_b_c) * inverse_area;
                let wc =
                    (attribute_c_x * sample_x + attribute_row_c + attribute_c_c) * inverse_area;
                let depth = (if constant_depth {
                    plane_depth
                } else {
                    clamp(
                        clamp((az * wa + bz * wb + cz * wc) * 0.5 + 0.5) * depth_range
                            + depth_near
                            + polygon_depth_offset,
                    )
                }) as f32;
                let pixel = (row_offset + x) as usize;
                let old_depth = framebuffer.depth[pixel];
                if (depth_test == DepthTest::LessEqual && depth > old_depth)
                    || (depth_test == DepthTest::Equal && depth != old_depth)
                {
                    x += 1.0;
                    continue;
                }
                let inverse_w = aiw * wa + biw * wb + ciw * wc;
                let reciprocal = 1.0 / inverse_w;
                let mut r = clamp((ar * wa + br * wb + cr * wc) * reciprocal);
                let mut g = clamp((ag * wa + bg * wb + cg * wc) * reciprocal);
                let mut blue = clamp((ab * wa + bb * wb + cb * wc) * reciprocal);
                let mut alpha = clamp((aa * wa + ba * wb + ca * wc) * reciprocal);
                let u = (au * wa + bu * wb + cu * wc) * reciprocal;
                let v = (av * wa + bv * wb + cv * wc) * reciprocal;
                if let Some(cursor) = primary_cursor.as_mut() {
                    sample_worker_nearest(cursor, u, v, reciprocal, derivative, sampled);
                } else {
                    sample_perspective_bound(texture, u, v, reciprocal, derivative, sampled);
                }
                did_sample = true;
                r *= sampled.r;
                g *= sampled.g;
                blue *= sampled.b;
                if primary_alpha {
                    alpha *= sampled.a;
                }
                framebuffer.color_words[pixel] =
                    color_word(r, g, blue, if alpha_bits == 0 { 1.0 } else { alpha });
                framebuffer.depth[pixel] = depth;
                x += 1.0;
            }
            y += 1.0;
        }
        return did_sample;
    }
    let mut y = min_y.max(first_y);
    while y <= max_y.min(last_y) {
        let (sample_y, row_a, row_b, row_c) = (
            y + 0.5,
            edge_a_y * (y + 0.5),
            edge_b_y * (y + 0.5),
            edge_c_y * (y + 0.5),
        );
        let (attribute_row_a, attribute_row_b, attribute_row_c) = (
            attribute_a_y * sample_y,
            attribute_b_y * sample_y,
            attribute_c_y * sample_y,
        );
        let row_offset = (y - fb_origin_y) * fb_stride - fb_origin_x;
        span.min = min_x;
        span.max = max_x;
        trim_span(&mut span, edge_a_x, row_a, edge_a_c, edge_a_inclusive);
        trim_span(&mut span, edge_b_x, row_b, edge_b_c, edge_b_inclusive);
        trim_span(&mut span, edge_c_x, row_c, edge_c_c, edge_c_inclusive);
        let mut x = span.min;
        while x <= span.max {
            let sample_x = x + 0.5;
            let wa = (attribute_a_x * sample_x + attribute_row_a + attribute_a_c) * inverse_area;
            let wb = (attribute_b_x * sample_x + attribute_row_b + attribute_b_c) * inverse_area;
            let wc = (attribute_c_x * sample_x + attribute_row_c + attribute_c_c) * inverse_area;
            let depth = (if constant_depth {
                plane_depth
            } else {
                clamp(
                    clamp((az * wa + bz * wb + cz * wc) * 0.5 + 0.5) * depth_range
                        + depth_near
                        + polygon_depth_offset,
                )
            }) as f32;
            let pixel = (row_offset + x) as usize;
            let old_depth = framebuffer.depth[pixel];
            let depth_passed = !((depth_test == DepthTest::LessEqual && depth > old_depth)
                || (depth_test == DepthTest::Equal && depth != old_depth));
            if !depth_passed && !stencil_enabled {
                x += 1.0;
                continue;
            }
            let inverse_w = aiw * wa + biw * wb + ciw * wc;
            let reciprocal = 1.0 / inverse_w;
            let (mut r, mut g, mut blue, mut alpha) = (0.0, 0.0, 0.0, 0.0);
            // Depth-only fragments (shadow volumes, atlas casters) skip every
            // color term; alpha is only consumed by the alpha test below, which
            // is exactly when texture_consumed holds.
            if texture_consumed {
                let mut vertex_color = crate::vmath::Vec4f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    w: 0.0,
                };
                if white {
                    r = clamp(inverse_w * reciprocal);
                    g = r;
                    blue = r;
                    alpha = r;
                } else {
                    r = clamp((ar * wa + br * wb + cr * wc) * reciprocal);
                    g = clamp((ag * wa + bg * wb + cg * wc) * reciprocal);
                    blue = clamp((ab * wa + bb * wb + cb * wc) * reciprocal);
                    alpha = clamp((aa * wa + ba * wb + ca * wc) * reciprocal);
                }
                vertex_color.x = r;
                vertex_color.y = g;
                vertex_color.z = blue;
                vertex_color.w = alpha;
                let (mut texel_r, mut texel_g, mut texel_b, mut texel_a) = (1.0, 1.0, 1.0, 1.0);
                if *texture != BoundTexture::Incomplete {
                    let u = (au * wa + bu * wb + cu * wc) * reciprocal;
                    let v = (av * wa + bv * wb + cv * wc) * reciprocal;
                    if let Some(cursor) = primary_cursor.as_mut() {
                        sample_worker_nearest(cursor, u, v, reciprocal, derivative, sampled);
                    } else {
                        sample_perspective_bound(texture, u, v, reciprocal, derivative, sampled);
                    }
                    did_sample = true;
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
                    let mut position = crate::vmath::Vec3f64::default();
                    let mut normal = crate::vmath::Vec3f64::default();
                    interpolate_world_into(
                        &mut position,
                        lighting.positions[0],
                        lighting.positions[1],
                        lighting.positions[2],
                        weights_a,
                        weights_b,
                        weights_c,
                    );
                    interpolate_world_into(
                        &mut normal,
                        lighting.normals[0],
                        lighting.normals[1],
                        lighting.normals[2],
                        weights_a,
                        weights_b,
                        weights_c,
                    );
                    let texel = Sample {
                        r: texel_r,
                        g: texel_g,
                        b: texel_b,
                        a: texel_a,
                    };
                    let mut shade = Sample::default();
                    let lighting_cpu = crate::lighting::CpuLighting {
                        parameters: lighting.parameters.clone(),
                        depth: lighting.depth.clone(),
                    };
                    shade_q2_fragment_into(
                        &mut shade,
                        &lighting_cpu,
                        position,
                        normal,
                        vertex_color,
                        &texel,
                    );
                    r = shade.r;
                    g = shade.g;
                    blue = shade.b;
                    alpha = shade.a;
                }
                if let Some(environment) = secondary_environment {
                    if *secondary_texture != BoundTexture::Incomplete {
                        let u = (au2 * wa + bu2 * wb + cu2 * wc) * reciprocal;
                        let v = (av2 * wa + bv2 * wb + cv2 * wc) * reciprocal;
                        if let Some(cursor) = secondary_cursor.as_mut() {
                            sample_worker_nearest(
                                cursor,
                                u,
                                v,
                                reciprocal,
                                secondary_derivative,
                                sampled,
                            );
                        } else {
                            sample_perspective_bound(
                                secondary_texture,
                                u,
                                v,
                                reciprocal,
                                secondary_derivative,
                                sampled,
                            );
                        }
                        did_sample = true;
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
                if let Some(fog) = fog {
                    let effect = fog_effect_of(fog);
                    match effect {
                        FogEffect::None => {}
                        FogEffect::Color => {
                            let color = fog_color_of(fog);
                            let amount = if matches!(fog, BatchFog::Constant { .. }) {
                                fog_amount_of(fog)
                            } else {
                                let d = fog_density_of(fog) * fog_depth_scale * reciprocal / 64.0;
                                1.0 - (-(d * d)).exp()
                            };
                            r = clamp(r);
                            g = clamp(g);
                            blue = clamp(blue);
                            r += (color.x - r) * amount;
                            g += (color.y - g) * amount;
                            blue += (color.z - blue) * amount;
                        }
                        FogEffect::Rgb | FogEffect::Rgba => {
                            let d = fog_density_of(fog) * fog_depth_scale * reciprocal / 64.0;
                            let amount = 1.0 - (-(d * d)).exp();
                            r *= 1.0 - amount;
                            g *= 1.0 - amount;
                            blue *= 1.0 - amount;
                            if effect == FogEffect::Rgba {
                                alpha *= 1.0 - amount;
                            }
                        }
                        FogEffect::Alpha => {
                            let d = fog_density_of(fog) * fog_depth_scale * reciprocal / 64.0;
                            let amount = 1.0 - (-(d * d)).exp();
                            alpha *= 1.0 - amount;
                        }
                        FogEffect::Overlay => {
                            let color = fog_color_of(fog);
                            let d = fog_density_of(fog) * fog_depth_scale * reciprocal / 64.0;
                            let amount = 1.0 - (-(d * d)).exp();
                            r = color.x;
                            g = color.y;
                            blue = color.z;
                            alpha *= amount;
                        }
                    }
                }
            }
            if alpha_test != AlphaTest::None && !passes_alpha(alpha, alpha_test) {
                x += 1.0;
                continue;
            }
            if stencil_enabled {
                let Some(stencil) = framebuffer.stencil.as_mut() else {
                    panic!("Stencil test has no configured storage");
                };
                if !stencil_fragment(
                    stencil,
                    pixel,
                    depth_passed,
                    stencil_function,
                    stencil_compare_mask,
                    stencil_write_mask,
                    stencil_maximum,
                    stencil_depth_fail,
                    stencil_depth_pass,
                ) {
                    x += 1.0;
                    continue;
                }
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
                        state,
                        blending,
                    );
                }
            }
            if depth_write {
                framebuffer.depth[pixel] = depth;
            }
            x += 1.0;
        }
        y += 1.0;
    }
    did_sample
}

fn fog_effect_of(fog: &BatchFog) -> FogEffect {
    match fog {
        BatchFog::Exp2 { effect, .. } => *effect,
        BatchFog::Constant { .. } => FogEffect::Color,
    }
}

fn fog_color_of(fog: &BatchFog) -> Vec4f64 {
    match fog {
        // BatchFog color is Vec3 in TS; w unused here.
        BatchFog::Exp2 { color, .. } => *color,
        BatchFog::Constant { color, .. } => *color,
    }
}

fn fog_amount_of(fog: &BatchFog) -> f64 {
    match fog {
        BatchFog::Constant { amount, .. } => *amount,
        BatchFog::Exp2 { .. } => 0.0,
    }
}

fn fog_density_of(fog: &BatchFog) -> f64 {
    match fog {
        BatchFog::Exp2 { density, .. } => *density,
        BatchFog::Constant { .. } => 0.0,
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
    state: &BlendState,
    mode: Blending,
) {
    let r = clamp(r);
    let g = clamp(g);
    let blue = clamp(blue);
    let alpha = clamp(alpha);
    let destination = framebuffer.color_words[pixel];
    // LITTLE_ENDIAN words in TS: byte order A|B|G|R in the low word.
    let dr = (destination & 255) as f64 / 255.0;
    let dg = ((destination >> 8) & 255) as f64 / 255.0;
    let db = ((destination >> 16) & 255) as f64 / 255.0;
    let da = if alpha_bits == 0 {
        1.0
    } else {
        ((destination >> 24) & 255) as f64 / 255.0
    };
    framebuffer.color_words[pixel] = match mode {
        Blending::Alpha => {
            let inverse_alpha = 1.0 - alpha;
            color_word(
                r * alpha + dr * inverse_alpha,
                g * alpha + dg * inverse_alpha,
                blue * alpha + db * inverse_alpha,
                if alpha_bits == 0 {
                    1.0
                } else {
                    alpha * alpha + da * inverse_alpha
                },
            )
        }
        Blending::Add => color_word(
            r + dr,
            g + dg,
            blue + db,
            if alpha_bits == 0 { 1.0 } else { alpha + da },
        ),
        Blending::Multiply => color_word(
            r * dr,
            g * dg,
            blue * db,
            if alpha_bits == 0 { 1.0 } else { alpha * da },
        ),
        Blending::DstColorInverseDstAlpha => {
            let inverse_destination_alpha = 1.0 - da;
            color_word(
                r * dr + dr * inverse_destination_alpha,
                g * dg + dg * inverse_destination_alpha,
                blue * db + db * inverse_destination_alpha,
                if alpha_bits == 0 {
                    1.0
                } else {
                    alpha * da + da * inverse_destination_alpha
                },
            )
        }
        Blending::General => {
            let offset = pixel * 4;
            framebuffer.pixels[offset] = blend(r, dr, alpha, da, state, false);
            framebuffer.pixels[offset + 1] = blend(g, dg, alpha, da, state, false);
            framebuffer.pixels[offset + 2] = blend(blue, db, alpha, da, state, false);
            framebuffer.pixels[offset + 3] = if alpha_bits == 0 {
                255
            } else {
                blend(alpha, da, alpha, da, state, true)
            };
            framebuffer.color_words[pixel]
        }
        Blending::Opaque => framebuffer.color_words[pixel],
    };
}
