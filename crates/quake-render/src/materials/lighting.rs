// SPDX-License-Identifier: GPL-2.0-or-later
//! Lightstyles, lightmap accumulation and BSPX coordinates.
//! Port of `src/materials/lighting.ts` (gl_rlight.c/gl_light.c/gl_rsurf.c,
//! Ironwail and q2repro).

use crate::resources::ImageLevel;
use crate::vmath::{Vec2f64, Vec3f64, Vec4f64};

/// `Q2LightStyle` in `materials/lighting.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Q2LightStyle {
    pub rgb: Vec3f64,
    pub white: f64,
}

/// `BspLighting` in `contracts/scene.ts` (staged; the scene contracts
/// slice lands later).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rgb8Source {
    Bsp,
    Lit,
    Bspx,
}

/// `BspLighting` in `contracts/scene.ts` (staged).
#[derive(Clone, Debug, PartialEq)]
pub enum BspLighting {
    Luminance8 {
        samples: std::sync::Arc<Vec<u8>>,
    },
    Rgb8 {
        samples: std::sync::Arc<Vec<u8>>,
        source: Rgb8Source,
    },
}

/// `DecoupledLightmap` in `contracts/scene.ts` (staged).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DecoupledLightmap {
    pub width: f64,
    pub height: f64,
    pub lighting_offset: Option<f64>,
    pub axes: [Vec3f64; 2],
    pub offset: Vec2f64,
}

/// `TextureProjection` in `contracts/scene.ts` (staged).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextureProjection {
    pub s: Vec4f64,
    pub t: Vec4f64,
}

/// `Plane` in `contracts/math.ts`, expanded to f64 (staged).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Plane {
    pub normal: Vec3f64,
    pub distance: f64,
}

/// `LightmapProjection` in `materials/lighting.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightmapProjection {
    Classic {
        texture: TextureProjection,
        texture_mins: Vec2f64,
    },
    Decoupled {
        mapping: DecoupledLightmap,
    },
}

/// `LightmapFace` in `materials/lighting.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct LightmapFace {
    pub width: f64,
    pub height: f64,
    pub lighting: Option<BspLighting>,
    pub offset: i64,
    pub styles: Vec<i64>,
    pub plane: Plane,
    pub projection: LightmapProjection,
}

/// `SurfaceDynamicLight` in `materials/lighting.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SurfaceDynamicLight {
    pub origin: Vec3f64,
    pub radius: f64,
    pub minimum: f64,
    pub color: Vec3f64,
}

/// BuiltLightmap encodings (`Q1LightmapEncoding` plus the Q2 variants).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltLightmapEncoding {
    Rgb,
    InvertedLuminance,
    InvertedAlpha,
    Q2Rgb,
    Q2Mono,
}

/// `BuiltLightmap` in `materials/lighting.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct BuiltLightmap {
    pub image: ImageLevel,
    pub encoding: BuiltLightmapEncoding,
}

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

fn dot3(a: Vec3f64, b: Vec3f64) -> f64 {
    fround(fround(fround(a.x * b.x) + fround(a.y * b.y)) + fround(a.z * b.z))
}

fn sub3(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(a.x - b.x),
        y: fround(a.y - b.y),
        z: fround(a.z - b.z),
    }
}

fn scale3(value: Vec3f64, scale: f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(value.x * scale),
        y: fround(value.y * scale),
        z: fround(value.z * scale),
    }
}

/// JS `Math.max` propagates NaN, unlike Rust `f64::max`.
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// JS `ToInt32` (modulo 2^32).
fn to_int32(value: f64) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    let mut remainder = value.trunc() % 4294967296.0;
    if remainder < 0.0 {
        remainder += 4294967296.0;
    }
    (remainder as i64) as i32
}

/// JS typed-array store: truncate, then modulo 2^32.
fn to_uint32(value: f64) -> u32 {
    to_int32(value) as u32
}

fn is_safe_integer(value: f64) -> bool {
    value.is_finite() && value.trunc() == value && value.abs() <= 9007199254740991.0
}

fn is_integer(value: f64) -> bool {
    value.is_finite() && value.trunc() == value
}

fn element_f64(values: &[f64], index: i64) -> f64 {
    match values.get(index as usize) {
        Some(value) => *value,
        None => panic!(
            "Lightmap sample {} is outside {} values",
            index,
            values.len()
        ),
    }
}

fn element_u8(values: &[u8], index: i64) -> f64 {
    match values.get(index as usize) {
        Some(value) => *value as f64,
        None => panic!(
            "Lightmap sample {} is outside {} values",
            index,
            values.len()
        ),
    }
}

fn element_i32(values: &[i32], index: i64) -> i64 {
    match values.get(index as usize) {
        Some(value) => *value as i64,
        None => panic!(
            "Lightmap sample {} is outside {} values",
            index,
            values.len()
        ),
    }
}

/** Q1 stores 8.8 values. Mode 1 leaves jumps of six letters or more unsmoothed. */
pub fn q1_light_style(map: &str, time: f64, interpolation: i64) -> f64 {
    let units: Vec<u16> = map.encode_utf16().collect();
    if units.is_empty() {
        return 256.0;
    }
    let len = units.len() as f64;
    let phase = time * 10.0;
    let frame = phase.floor();
    let index = ((frame % len) + len) % len;
    let index = index as usize;
    let current = units[index] as f64 - 97.0;
    let mut next = units[(index + 1) % units.len()] as f64 - 97.0;
    if interpolation < 2 && (next - current).abs() >= 6.0 {
        next = current;
    }
    (current * 22.0
        + (next - current)
            * 22.0
            * if interpolation == 0 {
                0.0
            } else {
                phase - frame
            })
    .trunc()
}

/** CL_RunLightStyles uses 100 ms ticks and 'm' = 1.0, unlike Q1's m = 264. */
pub fn q2_light_style(map: &str, milliseconds: f64) -> Q2LightStyle {
    let frame = (milliseconds / 100.0).trunc();
    let units: Vec<u16> = map.encode_utf16().collect();
    let value = if units.is_empty() {
        1.0
    } else {
        let len = units.len() as f64;
        let index = ((frame % len) + len) % len;
        (units[index as usize] as f64 - 97.0) / 12.0
    };
    let component = fround(value);
    Q2LightStyle {
        rgb: Vec3f64 {
            x: component,
            y: component,
            z: component,
        },
        white: fround(fround(component + component) + component),
    }
}

pub fn lightmap_coordinates(position: Vec3f64, projection: &LightmapProjection) -> Vec2f64 {
    match projection {
        LightmapProjection::Decoupled { mapping } => Vec2f64 {
            x: dot3(position, mapping.axes[0]) + mapping.offset.x,
            y: dot3(position, mapping.axes[1]) + mapping.offset.y,
        },
        LightmapProjection::Classic {
            texture,
            texture_mins,
        } => Vec2f64 {
            x: (dot3(
                position,
                Vec3f64 {
                    x: texture.s.x,
                    y: texture.s.y,
                    z: texture.s.z,
                },
            ) + texture.s.w
                - texture_mins.x)
                / 16.0,
            y: (dot3(
                position,
                Vec3f64 {
                    x: texture.t.x,
                    y: texture.t.y,
                    z: texture.t.z,
                },
            ) + texture.t.w
                - texture_mins.y)
                / 16.0,
        },
    }
}

fn face_size(face: &LightmapFace) -> usize {
    if !is_safe_integer(face.width)
        || !is_safe_integer(face.height)
        || face.width < 1.0
        || face.height < 1.0
    {
        panic!("Lightmap dimensions must be positive integers");
    }
    (face.width * face.height) as usize
}

fn sample(face: &LightmapFace, style: i64, pixel: i64, channel: i64) -> f64 {
    let lighting = match &face.lighting {
        None => return 255.0,
        Some(lighting) => lighting,
    };
    let (samples, channels) = match lighting {
        BspLighting::Luminance8 { samples } => (samples, 1i64),
        BspLighting::Rgb8 { samples, .. } => (samples, 3i64),
    };
    let width = face.width as i64;
    let height = face.height as i64;
    let offset = face.offset
        + (style * width * height + pixel) * channels
        + if channels == 1 { 0 } else { channel };
    element_u8(samples, offset)
}

/** Mirrors the plane and radius rejection at the top of addDynamicLights, so callers can skip faces a light cannot touch. */
pub fn dynamic_light_reaches_face(face: &LightmapFace, light: &SurfaceDynamicLight) -> bool {
    let distance = fround(dot3(light.origin, face.plane.normal) - face.plane.distance);
    fround(light.radius - distance.abs()) >= light.minimum
}

/**
 * Classic uses the source octagonal distance metric, in 16-unit texel steps.
 * Decoupled maps use their own texel axes rather than a mismatched classic grid.
 */
trait LightBlock {
    fn block_get(&self, index: usize) -> f64;
    fn block_set(&mut self, index: usize, value: f64);
}

impl LightBlock for Vec<u32> {
    fn block_get(&self, index: usize) -> f64 {
        match self.get(index) {
            Some(value) => *value as f64,
            None => panic!("Lightmap sample {} is outside {} values", index, self.len()),
        }
    }
    fn block_set(&mut self, index: usize, value: f64) {
        if let Some(slot) = self.get_mut(index) {
            *slot = to_uint32(value);
        } else {
            panic!("Lightmap sample {} is outside {} values", index, self.len());
        }
    }
}

impl LightBlock for Vec<f32> {
    fn block_get(&self, index: usize) -> f64 {
        match self.get(index) {
            Some(value) => *value as f64,
            None => panic!("Lightmap sample {} is outside {} values", index, self.len()),
        }
    }
    fn block_set(&mut self, index: usize, value: f64) {
        if let Some(slot) = self.get_mut(index) {
            *slot = value as f32;
        } else {
            panic!("Lightmap sample {} is outside {} values", index, self.len());
        }
    }
}

fn add_dynamic_lights<B: LightBlock>(
    block: &mut B,
    face: &LightmapFace,
    lights: &[SurfaceDynamicLight],
    scale: f64,
    width: usize,
    height: usize,
) {
    for light in lights {
        let distance = fround(dot3(light.origin, face.plane.normal) - face.plane.distance);
        let radius = fround(light.radius - distance.abs());
        if radius < light.minimum {
            continue;
        }
        let threshold = radius - light.minimum;
        let impact = sub3(light.origin, scale3(face.plane.normal, distance));
        let uv = lightmap_coordinates(impact, &face.projection);
        let (step_s, step_t) = match &face.projection {
            LightmapProjection::Classic { .. } => (16.0, 16.0),
            LightmapProjection::Decoupled { mapping } => {
                let axis0 = mapping.axes[0];
                let axis1 = mapping.axes[1];
                (
                    1.0 / axis0.x.hypot(axis0.y).hypot(axis0.z),
                    1.0 / axis1.x.hypot(axis1.y).hypot(axis1.z),
                )
            }
        };
        for y in 0..height {
            for x in 0..width {
                let sd = ((uv.x - x as f64) * step_s).trunc().abs();
                let td = ((uv.y - y as f64) * step_t).trunc().abs();
                let separation = if sd > td {
                    sd + (to_int32(td) >> 1) as f64
                } else {
                    td + (to_int32(sd) >> 1) as f64
                };
                if separation >= threshold {
                    continue;
                }
                let value = (radius - separation) * scale;
                let offset = (y * width + x) * 3;
                block.block_set(offset, block.block_get(offset) + value * light.color.x);
                block.block_set(
                    offset + 1,
                    block.block_get(offset + 1) + value * light.color.y,
                );
                block.block_set(
                    offset + 2,
                    block.block_get(offset + 2) + value * light.color.z,
                );
            }
        }
    }
}

/// Q1 accumulates unsigned 8.8 samples and doubles brightness with the >>7 store.
pub fn build_q1_lightmap(
    face: &LightmapFace,
    styles: &[f64],
    encoding: Option<BuiltLightmapEncoding>,
    fullbright: bool,
    dynamic_lights: &[SurfaceDynamicLight],
) -> BuiltLightmap {
    let size = face_size(face);
    let mut block: Vec<u32> = vec![0; size * 3];
    let encoding = match encoding {
        Some(encoding) => encoding,
        None => match &face.lighting {
            Some(BspLighting::Rgb8 { .. }) => BuiltLightmapEncoding::Rgb,
            _ => BuiltLightmapEncoding::InvertedLuminance,
        },
    };
    if fullbright || face.lighting.is_none() {
        block.fill(255 * 256);
    } else {
        for (map, style) in face.styles.iter().enumerate() {
            if *style == 255 {
                break;
            }
            let scale = element_f64(styles, *style);
            for pixel in 0..size as i64 {
                for channel in 0..3i64 {
                    let offset = (pixel * 3 + channel) as usize;
                    block.block_set(
                        offset,
                        block.block_get(offset) + sample(face, map as i64, pixel, channel) * scale,
                    );
                }
            }
        }
    }
    if !fullbright && face.lighting.is_some() {
        add_dynamic_lights(
            &mut block,
            face,
            dynamic_lights,
            256.0,
            face.width as usize,
            face.height as usize,
        );
    }
    let mut pixels = vec![0u8; size * 4];
    for pixel in 0..size {
        let base = pixel * 3;
        let offset = pixel * 4;
        let red = (block[base] as i64 as i32 >> 7).min(255);
        match encoding {
            BuiltLightmapEncoding::Rgb => {
                pixels[offset] = red as u8;
                pixels[offset + 1] = (block[base + 1] as i64 as i32 >> 7).min(255) as u8;
                pixels[offset + 2] = (block[base + 2] as i64 as i32 >> 7).min(255) as u8;
                pixels[offset + 3] = 255;
            }
            BuiltLightmapEncoding::InvertedLuminance => {
                let value = 255 - red;
                pixels[offset] = value as u8;
                pixels[offset + 1] = value as u8;
                pixels[offset + 2] = value as u8;
                pixels[offset + 3] = 255;
            }
            _ => {
                pixels[offset + 3] = (255 - red) as u8;
            }
        }
    }
    BuiltLightmap {
        image: ImageLevel {
            width: face.width as usize,
            height: face.height as usize,
            pixels,
        },
        encoding,
    }
}

pub fn build_q2_lightmap(
    face: &LightmapFace,
    styles: &[Q2LightStyle],
    modulate: f64,
    mono: &str,
    dynamic_lights: &[SurfaceDynamicLight],
) -> BuiltLightmap {
    let size = face_size(face);
    let mut block: Vec<f32> = vec![0.0; size * 3];
    if face.lighting.is_none() {
        block.fill(255.0);
    } else {
        for (map, style_index) in face.styles.iter().enumerate() {
            if *style_index == 255 {
                break;
            }
            let style = match styles.get(*style_index as usize) {
                Some(style) => style,
                None => panic!("Missing Q2 lightstyle {}", style_index),
            };
            let scales = [
                fround(style.rgb.x * modulate),
                fround(style.rgb.y * modulate),
                fround(style.rgb.z * modulate),
            ];
            for pixel in 0..size as i64 {
                for channel in 0..3i64 {
                    let offset = (pixel * 3 + channel) as usize;
                    block.block_set(
                        offset,
                        block.block_get(offset)
                            + fround(
                                sample(face, map as i64, pixel, channel) * scales[channel as usize],
                            ),
                    );
                }
            }
        }
    }
    if face.lighting.is_some() {
        add_dynamic_lights(
            &mut block,
            face,
            dynamic_lights,
            1.0,
            face.width as usize,
            face.height as usize,
        );
    }
    let mut pixels = vec![0u8; size * 4];
    for pixel in 0..size {
        let mut r = js_max(0.0, block[pixel * 3].trunc() as f64);
        let mut g = js_max(0.0, block[pixel * 3 + 1].trunc() as f64);
        let mut b = js_max(0.0, block[pixel * 3 + 2].trunc() as f64);
        let mut a = js_max(r, js_max(g, b));
        if a > 255.0 {
            let scale = fround(255.0 / a);
            r = fround(r * scale).trunc();
            g = fround(g * scale).trunc();
            b = fround(b * scale).trunc();
            a = fround(a * scale).trunc();
        }
        match mono {
            "0" => {}
            "L" | "I" => {
                r = a;
                g = 0.0;
                b = 0.0;
            }
            "A" => {
                r = 0.0;
                g = 0.0;
                b = 0.0;
                a = 255.0 - a;
            }
            "C" => {
                a = 255.0 - ((r + g + b) / 3.0).trunc();
                r = (r * (a / 255.0)).trunc();
                g = (g * (a / 255.0)).trunc();
                b = (b * (a / 255.0)).trunc();
            }
            _ => {}
        }
        let offset = pixel * 4;
        pixels[offset] = to_uint32(r) as u8;
        pixels[offset + 1] = to_uint32(g) as u8;
        pixels[offset + 2] = to_uint32(b) as u8;
        pixels[offset + 3] = to_uint32(a) as u8;
    }
    BuiltLightmap {
        image: ImageLevel {
            width: face.width as usize,
            height: face.height as usize,
            pixels,
        },
        encoding: if mono == "0" {
            BuiltLightmapEncoding::Q2Rgb
        } else {
            BuiltLightmapEncoding::Q2Mono
        },
    }
}

/** BSPX DECOUPLED_LM maps into an atlas with a half-texel center bias. */
pub fn lightmap_atlas_coordinates(
    position: Vec3f64,
    projection: &LightmapProjection,
    location: Vec2f64,
    atlas_width: f64,
    atlas_height: f64,
) -> Vec2f64 {
    let uv = lightmap_coordinates(position, projection);
    Vec2f64 {
        x: (uv.x + location.x + 0.5) / atlas_width,
        y: (uv.y + location.y + 0.5) / atlas_height,
    }
}

/** A sample helper for entity lighting. Source Q1/Q2 classic uses nearest texels. */
pub fn sample_lightmap(image: &ImageLevel, uv: Vec2f64, bilinear: bool) -> Option<Vec4f64> {
    let width = image.width as f64;
    let height = image.height as f64;
    if uv.x < 0.0 || uv.y < 0.0 || uv.x > width - 1.0 || uv.y > height - 1.0 {
        return None;
    }
    let x = uv.x.floor();
    let y = uv.y.floor();
    let read = |sx: f64, sy: f64, channel: usize| {
        element_u8(
            &image.pixels,
            ((sy * width + sx) * 4.0 + channel as f64) as i64,
        )
    };
    let component = |channel: usize| -> f64 {
        if !bilinear {
            return read(x, y, channel);
        }
        let x1 = js_min(x + 1.0, width - 1.0);
        let y1 = js_min(y + 1.0, height - 1.0);
        let fx = uv.x - x;
        let fy = uv.y - y;
        (read(x, y, channel) * (1.0 - fx) + read(x1, y, channel) * fx) * (1.0 - fy)
            + (read(x, y1, channel) * (1.0 - fx) + read(x1, y1, channel) * fx) * fy
    };
    Some(Vec4f64 {
        x: component(0),
        y: component(1),
        z: component(2),
        w: component(3),
    })
}

/** Original skyline allocation, extended to caller-selected BSPX page dimensions. */
#[derive(Clone, Debug, PartialEq)]
pub struct LightmapAtlas {
    width: i64,
    height: i64,
    heights: Vec<i32>,
}

impl LightmapAtlas {
    pub fn new(width: f64, height: f64) -> LightmapAtlas {
        if !is_integer(width) || !is_integer(height) || width < 1.0 || height < 1.0 {
            panic!("Invalid lightmap atlas dimensions");
        }
        LightmapAtlas {
            width: width as i64,
            height: height as i64,
            heights: vec![0; width as usize],
        }
    }

    pub fn clear(&mut self) {
        self.heights.fill(0);
    }

    pub fn allocate(&mut self, width: f64, height: f64) -> Option<Vec2f64> {
        if !is_integer(width) || !is_integer(height) || width < 1.0 || height < 1.0 {
            panic!("Invalid lightmap rectangle");
        }
        let width_i = width as i64;
        let height_i = height as i64;
        let mut best = self.height;
        let mut location = -1i64;
        let mut x = 0i64;
        while x <= self.width - width_i {
            let mut top = 0i64;
            let mut accepted = true;
            let mut column = 0i64;
            while column < width_i {
                let value = element_i32(&self.heights, x + column);
                if value >= best {
                    accepted = false;
                    break;
                }
                top = top.max(value);
                column += 1;
            }
            if accepted {
                best = top;
                location = x;
            }
            x += 1;
        }
        if location < 0 || best + height_i > self.height {
            return None;
        }
        for column in 0..width_i {
            self.heights[(location + column) as usize] = to_int32((best + height_i) as f64);
        }
        Some(Vec2f64 {
            x: location as f64,
            y: best as f64,
        })
    }
}

/** Keep source storage in BuiltLightmap; use this upload when alpha must remain opaque. */
pub fn direct_lightmap_pixels(built: &BuiltLightmap) -> ImageLevel {
    if built.encoding == BuiltLightmapEncoding::Q2Mono {
        panic!("Q2 alternate monochrome encodings require their matching texture environment");
    }
    let mut pixels = built.image.pixels.clone();
    let mut offset = 0usize;
    while offset < pixels.len() {
        match built.encoding {
            BuiltLightmapEncoding::InvertedAlpha => {
                let value = 255 - pixels[offset + 3];
                pixels[offset] = value;
                pixels[offset + 1] = value;
                pixels[offset + 2] = value;
            }
            BuiltLightmapEncoding::InvertedLuminance => {
                for channel in 0..3 {
                    pixels[offset + channel] = 255 - pixels[offset + channel];
                }
            }
            _ => {}
        }
        pixels[offset + 3] = 255;
        offset += 4;
    }
    ImageLevel {
        width: built.image.width,
        height: built.image.height,
        pixels,
    }
}
