// SPDX-License-Identifier: GPL-2.0-or-later
//! BSP fog volumes, coordinates and lookup texture.
//! Port of `src/materials/fog.ts` (renderer/tr_bsp.c, tr_shade_calc.c,
//! tr_shade.c and tr_image.c).

use crate::materials::material::FogData;
use crate::resources::ImageLevel;
use crate::submissions::{AlphaTest, BlendFactor, CullMode, DepthTest, RenderState};
use crate::vmath::{Vec2f64, Vec3f64, Vec4f64};

/// `FogBrushMap` in `materials/fog.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct FogBrushMap {
    pub fogs: Vec<FogEntry>,
    pub brushes: Vec<FogBrush>,
    pub brush_sides: Vec<FogBrushSide>,
    pub planes: Vec<FogPlane>,
}

/// One `map.fogs` entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogEntry {
    pub brush: i64,
    pub visible_side: i64,
}

/// One `map.brushes` entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogBrush {
    pub first_side: i64,
    pub side_count: i64,
}

/// One `map.brushSides` entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogBrushSide {
    pub plane: i64,
}

/// `Plane` in `contracts/math.ts`, expanded to f64 (staged).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FogPlane {
    pub normal: Vec3f64,
    pub distance: f64,
}

/// `FogVolume` in `materials/fog.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogVolume {
    pub bounds_min: Vec3f64,
    pub bounds_max: Vec3f64,
    /// The inward-facing plane; positive distance is inside fog.
    pub surface: Option<FogPlane>,
    pub color: Vec4f64,
    pub tc_scale: f64,
}

/// `FogAdjustment` in `materials/fog.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FogAdjustment {
    None,
    Rgb,
    Alpha,
    Rgba,
}

/// `FogPass` in `materials/fog.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FogPass {
    None,
    Equal,
    LessEqual,
}

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

fn at<T: Copy>(items: &[T], index: i64) -> T {
    match items.get(index as usize) {
        Some(value) => *value,
        None => panic!("fog index {index} outside {}", items.len()),
    }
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

fn dot3(a: Vec3f64, b: Vec3f64) -> f64 {
    fround(fround(fround(a.x * b.x) + fround(a.y * b.y)) + fround(a.z * b.z))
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

fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/** R_LoadFogs reads the six axial brush sides before the optional visible side. */
/** tr_bsp.c scales the fog color by tr.identityLight, so fog volumes keep the brightness of lit surfaces when overbright shifts them. */
pub fn prepare_fog_volume(
    map: &FogBrushMap,
    index: i64,
    parameters: &FogData,
    identity_light: f64,
) -> FogVolume {
    let fog = at(&map.fogs, index);
    let brush = at(&map.brushes, fog.brush);
    if brush.side_count < 6 {
        panic!("fog brush {} has fewer than six axial sides", fog.brush);
    }
    let plane = |side: i64| -> FogPlane {
        at(
            &map.planes,
            at(&map.brush_sides, brush.first_side + side).plane,
        )
    };
    let bounds_min = Vec3f64 {
        x: -plane(0).distance,
        y: -plane(2).distance,
        z: -plane(4).distance,
    };
    let bounds_max = Vec3f64 {
        x: plane(1).distance,
        y: plane(3).distance,
        z: plane(5).distance,
    };
    let outside_plane = if fog.visible_side < 0 {
        None
    } else {
        Some(plane(fog.visible_side))
    };
    let surface = match outside_plane {
        None => None,
        Some(plane) => Some(FogPlane {
            normal: sub3(Vec3f64::default(), plane.normal),
            distance: -plane.distance,
        }),
    };
    let byte = |value: f64| {
        let scaled = to_int32(fround(fround(value * identity_light) * 255.0));
        (scaled & 255) as f64 / 255.0
    };
    FogVolume {
        bounds_min,
        bounds_max,
        surface,
        color: Vec4f64 {
            x: byte(parameters.color.x),
            y: byte(parameters.color.y),
            z: byte(parameters.color.z),
            w: 1.0,
        },
        tc_scale: fround(1.0 / fround(js_max(1.0, parameters.depth_for_opaque) * 8.0)),
    }
}

/// Renderer distance is camera-forward depth, with the source half-texel S bias.
pub fn fog_coordinates(
    fog: &FogVolume,
    origin: Vec3f64,
    forward: Vec3f64,
) -> Box<dyn Fn(Vec3f64) -> Vec2f64> {
    let distance_vector = scale3(forward, fog.tc_scale);
    let offset = fround(
        fround(dot3(sub3(Vec3f64::default(), origin), forward) * fog.tc_scale) + 1.0 / 512.0,
    );
    let surface = fog.surface;
    let eye_depth = match surface {
        None => 1.0,
        Some(surface) => fround(dot3(origin, surface.normal) - surface.distance),
    };
    Box::new(move |position: Vec3f64| {
        let x = fround(dot3(position, distance_vector) + offset);
        // The original declares non-surface fog constant, but reads an uninitialized
        // depth vector afterwards. Define the documented constant-interior case.
        let surface = match surface {
            None => return Vec2f64 { x, y: 31.0 / 32.0 },
            Some(surface) => surface,
        };
        let depth = fround(dot3(position, surface.normal) - surface.distance);
        let y = if eye_depth < 0.0 {
            if depth < 1.0 {
                1.0 / 32.0
            } else {
                fround(
                    1.0 / 32.0
                        + fround(fround(
                            fround((30.0 / 32.0) * depth) / fround(depth - eye_depth),
                        )),
                )
            }
        } else if depth < 0.0 {
            1.0 / 32.0
        } else {
            31.0 / 32.0
        };
        Vec2f64 { x, y }
    })
}

fn fog_table() -> &'static [f64; 256] {
    static TABLE: std::sync::OnceLock<[f64; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0.0f64; 256];
        for (index, entry) in table.iter_mut().enumerate() {
            *entry = fround(fround(index as f64 / 255.0).sqrt());
        }
        table
    })
}

/** R_FogFactor quantizes sqrt density through the 256-entry renderer table. */
pub fn fog_factor(s: f64, t: f64) -> f64 {
    let table = fog_table();
    let mut distance = fround(s - 1.0 / 512.0);
    if distance < 0.0 || t < 1.0 / 32.0 {
        return 0.0;
    }
    if t < 31.0 / 32.0 {
        distance = fround(distance * fround(fround(t - 1.0 / 32.0) / (30.0 / 32.0)));
    }
    distance = fround(distance * 8.0);
    if distance > 1.0 {
        distance = 1.0;
    }
    table[fround(distance * 255.0).trunc() as usize]
}

pub fn create_fog_texture(pixels: Option<Vec<u8>>) -> ImageLevel {
    let mut pixels = pixels.unwrap_or_else(|| vec![0u8; 256 * 32 * 4]);
    if pixels.len() != 256 * 32 * 4 {
        panic!("Fog texture requires 256x32 RGBA bytes");
    }
    for y in 0..32 {
        for x in 0..256 {
            let density = fog_factor((x as f64 + 0.5) / 256.0, (y as f64 + 0.5) / 32.0);
            let offset = (y * 256 + x) * 4;
            pixels[offset] = 255;
            pixels[offset + 1] = 255;
            pixels[offset + 2] = 255;
            pixels[offset + 3] = fround(255.0 * density).trunc() as u8;
        }
    }
    ImageLevel {
        width: 256,
        height: 32,
        pixels,
    }
}

pub fn attenuate_fog_color(
    color: Vec4f64,
    adjustment: FogAdjustment,
    coordinates: Vec2f64,
) -> Vec4f64 {
    if adjustment == FogAdjustment::None {
        return color;
    }
    let attenuation = fround(1.0 - fog_factor(coordinates.x, coordinates.y));
    let modulate =
        |component: f64| (fround((component * 255.0).round() * attenuation).trunc()) / 255.0;
    let rgb = adjustment == FogAdjustment::Rgb || adjustment == FogAdjustment::Rgba;
    let alpha = adjustment == FogAdjustment::Alpha || adjustment == FogAdjustment::Rgba;
    Vec4f64 {
        x: if rgb { modulate(color.x) } else { color.x },
        y: if rgb { modulate(color.y) } else { color.y },
        z: if rgb { modulate(color.z) } else { color.z },
        w: if alpha { modulate(color.w) } else { color.w },
    }
}

pub fn fog_pass_state(pass: FogPass, cull: CullMode) -> RenderState {
    RenderState {
        blend_source: BlendFactor::SrcAlpha,
        blend_destination: BlendFactor::OneMinusSrcAlpha,
        depth_test: match pass {
            FogPass::Equal => DepthTest::Equal,
            FogPass::LessEqual => DepthTest::LessEqual,
            FogPass::None => panic!("fog pass none has no state"),
        },
        depth_write: false,
        alpha_test: AlphaTest::None,
        cull,
        depth_range: [0.0, 1.0],
        polygon_offset: None,
    }
}

#[cfg(test)]
mod tests;
