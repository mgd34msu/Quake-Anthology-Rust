// SPDX-License-Identifier: GPL-2.0-or-later
//! Renderer wire protocol: structured-clone encode/decode for worker
//! command packets. Port of `src/render/worker-protocol.ts`.
//!
//! The wire format is the `structuredClone` product of encode methods:
//! plain JSON-like records plus `Uint8Array`/`Float32Array`/`Float64Array`
//! typed-array carriers for pixel payloads, palette data, and depth atlas
//! positions. `WireValue` stages that carrier set; ordered record fields
//! preserve TS insertion order. Decoding `deferred` encoder failures
//! restores the verbatim TS error strings via `record` (`workerFailure`).

use crate::execution::{
    ExecutionCommand, ExecutionOperation, ExecutionView, RenderViewState, RendererDrawBuffer,
};
use crate::resources::{
    ImageContentLevel, ImageLevel, ImageResourceOperation, Palette, PaletteTransparency,
    RenderImage, RendererImage, RendererImageSource, RendererResourceOwner,
    ResolvedResourceReference, TextureFilter, TextureSampling,
};
use crate::submissions::{
    BatchLighting, BlendFactor, DepthAtlasDraw, DepthAtlasPass, DrawBatch, DynamicImageSource,
    Q2FragmentLight, Q2LightCone, Q2ModelShadowLight, Q2ShadowAtlas, Q2ShadowProjection,
    Q2WorldPass, Rect, RenderOperation, RenderState, RenderVertex, SceneCamera, SceneQ2Fog,
    ShadowVolume, SkyStripVertex, TextureBinding, TextureBundle,
};
use quake_contracts::math::{Axis, Mat4, Plane, Vec2, Vec3, Vec4};
use std::collections::HashMap;
use std::rc::Rc;

/// Structured-clone wire carrier. `U8`/`F32`/`F64` stage the JS typed
/// arrays (`Uint8Array`/`Float32Array`/`Float64Array`).
#[derive(Clone, Debug, PartialEq)]
pub enum WireValue {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<WireValue>),
    Record(Vec<(String, WireValue)>),
    U8(Vec<u8>),
    F32(Vec<f32>),
    F64(Vec<f64>),
}

impl WireValue {
    pub fn text(value: &str) -> Self {
        WireValue::Text(value.to_string())
    }

    pub fn record(fields: Vec<(&str, WireValue)>) -> Self {
        WireValue::Record(
            fields
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        )
    }

    pub fn get<'v>(&'v self, key: &str) -> Option<&'v WireValue> {
        match self {
            WireValue::Record(fields) => fields
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }
}

/// Wire validation error; messages are verbatim TS strings.
#[derive(Debug, Clone, PartialEq)]
pub struct WireError(pub String);

type WireResult<T> = Result<T, WireError>;

fn err(message: &str) -> WireError {
    WireError(message.to_string())
}

pub fn wire_record(value: &WireValue) -> WireResult<&[(String, WireValue)]> {
    match value {
        WireValue::Record(fields) => {
            if fields.iter().any(|(key, _)| key == "workerFailure") {
                let message = fields
                    .iter()
                    .find(|(key, _)| key == "workerFailure")
                    .map(|(_, value)| value);
                return Err(match message {
                    Some(WireValue::Text(text)) => err(text),
                    _ => err("Renderer encoding failed"),
                });
            }
            Ok(fields)
        }
        _ => Err(err("Invalid renderer wire record")),
    }
}

fn field<'v>(record: &'v [(String, WireValue)], key: &str) -> WireResult<&'v WireValue> {
    record
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
        .ok_or_else(|| err("Invalid renderer wire record"))
}

fn opt_field<'v>(record: &'v [(String, WireValue)], key: &str) -> Option<&'v WireValue> {
    record
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
}

pub fn wire_number(value: &WireValue) -> WireResult<f64> {
    match value {
        WireValue::Number(next) => Ok(*next),
        _ => Err(err("Invalid renderer wire number")),
    }
}

pub fn wire_integer(value: &WireValue) -> WireResult<u64> {
    let next = wire_number(value)?;
    if !next.is_finite() || next.fract() != 0.0 || next < 0.0 || next > 9007199254740991.0 {
        return Err(err("Invalid renderer wire integer"));
    }
    Ok(next as u64)
}

pub fn wire_boolean(value: &WireValue) -> WireResult<bool> {
    match value {
        WireValue::Bool(next) => Ok(*next),
        _ => Err(err("Invalid renderer wire boolean")),
    }
}

pub fn wire_string(value: &WireValue) -> WireResult<String> {
    match value {
        WireValue::Text(next) => Ok(next.clone()),
        _ => Err(err("Invalid renderer wire string")),
    }
}

pub fn wire_list(value: &WireValue) -> WireResult<&[WireValue]> {
    match value {
        WireValue::List(next) => Ok(next),
        _ => Err(err("Invalid renderer wire list")),
    }
}

fn choice_str<'v>(value: &'v WireValue, choices: &[&str]) -> WireResult<&'v str> {
    if let WireValue::Text(next) = value {
        if choices.contains(&next.as_str()) {
            return Ok(next);
        }
    }
    Err(err("Invalid renderer wire variant"))
}

pub fn wire_vec2(value: &WireValue) -> WireResult<Vec2> {
    let p = wire_record(value)?;
    Ok(Vec2 {
        x: wire_number(field(p, "x")?)? as f32,
        y: wire_number(field(p, "y")?)? as f32,
    })
}

pub fn wire_vec3(value: &WireValue) -> WireResult<Vec3> {
    let p = wire_record(value)?;
    Ok(Vec3 {
        x: wire_number(field(p, "x")?)? as f32,
        y: wire_number(field(p, "y")?)? as f32,
        z: wire_number(field(p, "z")?)? as f32,
    })
}

pub fn wire_vec4(value: &WireValue) -> WireResult<Vec4> {
    let p = wire_record(value)?;
    Ok(Vec4 {
        x: wire_number(field(p, "x")?)? as f32,
        y: wire_number(field(p, "y")?)? as f32,
        z: wire_number(field(p, "z")?)? as f32,
        w: wire_number(field(p, "w")?)? as f32,
    })
}

pub fn wire_rect(value: &WireValue) -> WireResult<Rect> {
    let p = wire_record(value)?;
    let base = wire_vec2(value)?;
    Ok(Rect {
        x: base.x as f64,
        y: base.y as f64,
        width: wire_number(field(p, "width")?)?,
        height: wire_number(field(p, "height")?)?,
    })
}

fn wire_pair(value: &WireValue) -> WireResult<(f64, f64)> {
    let list = wire_list(value)?;
    if list.len() != 2 {
        return Err(err("Invalid renderer pair"));
    }
    Ok((wire_number(&list[0])?, wire_number(&list[1])?))
}

pub fn wire_matrix(value: &WireValue) -> WireResult<Mat4> {
    let list = wire_list(value)?;
    if list.len() != 16 {
        return Err(err("Invalid renderer matrix"));
    }
    let mut matrix = [0f32; 16];
    for (index, cell) in list.iter().enumerate() {
        matrix[index] = wire_number(cell)? as f32;
    }
    Ok(matrix)
}

fn wire_offset(value: &WireValue) -> WireResult<Option<(f64, f64)>> {
    match value {
        WireValue::Null => Ok(None),
        _ => {
            let p = wire_record(value)?;
            Ok(Some((
                wire_number(field(p, "factor")?)?,
                wire_number(field(p, "units")?)?,
            )))
        }
    }
}

fn wire_cull(value: &WireValue) -> WireResult<crate::submissions::CullMode> {
    match choice_str(value, &["none", "back", "front"])? {
        "none" => Ok(crate::submissions::CullMode::None),
        "back" => Ok(crate::submissions::CullMode::Back),
        "front" => Ok(crate::submissions::CullMode::Front),
        _ => Err(err("Invalid renderer wire variant")),
    }
}

fn wire_blend(value: &WireValue) -> WireResult<BlendFactor> {
    match choice_str(
        value,
        &[
            "zero",
            "one",
            "src-color",
            "one-minus-src-color",
            "dst-color",
            "one-minus-dst-color",
            "src-alpha",
            "one-minus-src-alpha",
            "dst-alpha",
            "one-minus-dst-alpha",
            "src-alpha-saturate",
        ],
    )? {
        "zero" => Ok(BlendFactor::Zero),
        "one" => Ok(BlendFactor::One),
        "src-color" => Ok(BlendFactor::SrcColor),
        "one-minus-src-color" => Ok(BlendFactor::OneMinusSrcColor),
        "dst-color" => Ok(BlendFactor::DstColor),
        "one-minus-dst-color" => Ok(BlendFactor::OneMinusDstColor),
        "src-alpha" => Ok(BlendFactor::SrcAlpha),
        "one-minus-src-alpha" => Ok(BlendFactor::OneMinusSrcAlpha),
        "dst-alpha" => Ok(BlendFactor::DstAlpha),
        "one-minus-dst-alpha" => Ok(BlendFactor::OneMinusDstAlpha),
        "src-alpha-saturate" => Ok(BlendFactor::SrcAlphaSaturate),
        _ => Err(err("Invalid renderer wire variant")),
    }
}

fn wire_filter(value: &WireValue) -> WireResult<TextureFilter> {
    match choice_str(
        value,
        &[
            "nearest",
            "linear",
            "nearest-mipmap-nearest",
            "linear-mipmap-nearest",
            "nearest-mipmap-linear",
            "linear-mipmap-linear",
        ],
    )? {
        "nearest" => Ok(TextureFilter::Nearest),
        "linear" => Ok(TextureFilter::Linear),
        "nearest-mipmap-nearest" => Ok(TextureFilter::NearestMipmapNearest),
        "linear-mipmap-nearest" => Ok(TextureFilter::LinearMipmapNearest),
        "nearest-mipmap-linear" => Ok(TextureFilter::NearestMipmapLinear),
        "linear-mipmap-linear" => Ok(TextureFilter::LinearMipmapLinear),
        _ => Err(err("Invalid renderer wire variant")),
    }
}

fn wire_state(value: &WireValue) -> WireResult<RenderState> {
    let p = wire_record(value)?;
    let blend = wire_record(field(p, "blend")?)?;
    let blend_source = wire_blend(field(blend, "source")?)?;
    let blend_destination = wire_blend(field(blend, "destination")?)?;
    let depth_test = match choice_str(field(p, "depthTest")?, &["less-equal", "equal", "always"])? {
        "less-equal" => crate::submissions::DepthTest::LessEqual,
        "equal" => crate::submissions::DepthTest::Equal,
        "always" => crate::submissions::DepthTest::Always,
        _ => return Err(err("Invalid renderer wire variant")),
    };
    let alpha_test = match choice_str(field(p, "alphaTest")?, &["none", "gt0", "lt128", "ge128"])? {
        "none" => crate::submissions::AlphaTest::None,
        "gt0" => crate::submissions::AlphaTest::Gt0,
        "lt128" => crate::submissions::AlphaTest::Lt128,
        "ge128" => crate::submissions::AlphaTest::Ge128,
        _ => return Err(err("Invalid renderer wire variant")),
    };
    let cull = wire_cull(field(p, "cull")?)?;
    let depth_range = wire_pair(field(p, "depthRange")?)?;
    let depth_range = [depth_range.0, depth_range.1];
    let polygon_offset = wire_offset(field(p, "polygonOffset")?)?;
    Ok(RenderState {
        blend_source,
        blend_destination,
        depth_test,
        depth_write: wire_boolean(field(p, "depthWrite")?)?,
        alpha_test,
        cull,
        depth_range,
        polygon_offset,
    })
}

fn wire_vertex(value: &WireValue) -> WireResult<RenderVertex> {
    let p = wire_record(value)?;
    Ok(RenderVertex {
        position: wire_vec4(field(p, "position")?)?,
        tex_coord: wire_vec2(field(p, "texCoord")?)?,
        color: wire_vec4(field(p, "color")?)?,
    })
}

fn wire_fog(value: &WireValue) -> WireResult<crate::submissions::BatchFog> {
    let p = wire_record(value)?;
    let color = wire_vec3(field(p, "color")?)?;
    match field(p, "kind")? {
        WireValue::Text(kind) if kind == "constant" => Ok(crate::submissions::BatchFog::Constant {
            color,
            amount: wire_number(field(p, "amount")?)?,
        }),
        WireValue::Text(kind) if kind == "exp2" => {
            let effect = match opt_field(p, "effect") {
                None => None,
                Some(value) => Some(
                    match choice_str(value, &["color", "none", "rgb", "alpha", "rgba", "overlay"])?
                    {
                        "color" => crate::submissions::FogEffect::Color,
                        "none" => crate::submissions::FogEffect::None,
                        "rgb" => crate::submissions::FogEffect::Rgb,
                        "alpha" => crate::submissions::FogEffect::Alpha,
                        "rgba" => crate::submissions::FogEffect::Rgba,
                        "overlay" => crate::submissions::FogEffect::Overlay,
                        _ => return Err(err("Invalid renderer wire variant")),
                    },
                ),
            };
            Ok(crate::submissions::BatchFog::Exp2 {
                effect,
                color,
                density: wire_number(field(p, "density")?)?,
            })
        }
        _ => Err(err("Invalid renderer fog")),
    }
}

fn wire_shadow(value: &WireValue) -> WireResult<Q2ShadowProjection> {
    let p = wire_record(value)?;
    match field(p, "kind")? {
        WireValue::Text(kind) if kind == "none" => Ok(Q2ShadowProjection::None),
        WireValue::Text(kind) if kind == "point" => Ok(Q2ShadowProjection::Point {
            atlas_rect: wire_vec4(field(p, "atlasRect")?)?,
        }),
        WireValue::Text(kind) if kind == "cone" => Ok(Q2ShadowProjection::Cone {
            matrix: wire_matrix(field(p, "matrix")?)?,
            atlas_rect: wire_vec4(field(p, "atlasRect")?)?,
        }),
        _ => Err(err("Invalid renderer shadow projection")),
    }
}

fn wire_light_with_fraction(value: &WireValue) -> WireResult<(Q2FragmentLight, Option<Vec3>)> {
    let p = wire_record(value)?;
    let cone = field(p, "cone")?;
    let cone = match cone {
        WireValue::Null => None,
        _ => {
            let c = wire_record(cone)?;
            Some(Q2LightCone {
                direction: wire_vec3(field(c, "direction")?)?,
                cos_half_angle: wire_number(field(c, "cosHalfAngle")?)?,
            })
        }
    };
    let light = Q2FragmentLight {
        origin: wire_vec3(field(p, "origin")?)?,
        radius: wire_number(field(p, "radius")?)?,
        color: wire_vec3(field(p, "color")?)?,
        scale: wire_number(field(p, "scale")?)?,
        cone,
        fraction: None,
        shadow: wire_shadow(field(p, "shadow")?)?,
    };
    let fraction = opt_field(p, "fraction").map(wire_vec3).transpose()?;
    Ok((light, fraction))
}

fn wire_camera(value: &WireValue) -> WireResult<SceneCamera> {
    let p = wire_record(value)?;
    let axes = wire_list(field(p, "axis")?)?;
    if axes.len() != 3 {
        return Err(err("Invalid renderer axes"));
    }
    let axis = Axis {
        forward: wire_vec3(&axes[0])?,
        left: wire_vec3(&axes[1])?,
        up: wire_vec3(&axes[2])?,
    };
    let clip = field(p, "clip")?;
    let clip = match clip {
        WireValue::Record(_) => {
            let c = wire_record(clip)?;
            match field(c, "kind")? {
                WireValue::Text(kind) if kind == "none" => None,
                WireValue::Text(kind) if kind == "portal" => {
                    let plane = wire_record(field(c, "plane")?)?;
                    Some((
                        Plane {
                            normal: wire_vec3(field(plane, "normal")?)?,
                            distance: wire_number(field(plane, "distance")?)? as f32,
                        },
                        wire_boolean(field(c, "mirror")?)?,
                    ))
                }
                _ => return Err(err("Invalid renderer camera clip")),
            }
        }
        WireValue::Null => None,
        _ => return Err(err("Invalid renderer camera clip")),
    };
    Ok(SceneCamera {
        origin: wire_vec3(field(p, "origin")?)?,
        axis,
        projection: wire_matrix(field(p, "projection")?)?,
        viewport: wire_rect(field(p, "viewport")?)?,
        clip,
    })
}

/// `decodeImageLevel` in `render/worker-protocol.ts`.
pub fn decode_image_level(value: &WireValue) -> WireResult<ImageLevel> {
    let p = wire_record(value)?;
    let width = wire_integer(field(p, "width")?)? as usize;
    let height = wire_integer(field(p, "height")?)?;
    let pixels = field(p, "pixels")?;
    let pixels = match pixels {
        WireValue::U8(data) => data.clone(),
        _ => return Err(err("Invalid renderer RGBA readback")),
    };
    let height = height as usize;
    if pixels.len() != width * height * 4 {
        return Err(err("Invalid renderer RGBA readback"));
    }
    Ok(ImageLevel {
        width,
        height,
        pixels,
    })
}

pub(crate) fn worker_failure(message: &str) -> WireValue {
    WireValue::record(vec![("workerFailure", WireValue::text(message))])
}

// ---------------------------------------------------------------------------
// WireEncoder (encode side)
// ---------------------------------------------------------------------------

pub fn wire_vec2_encode(value: &Vec2) -> WireValue {
    WireValue::record(vec![
        ("x", WireValue::Number(value.x as f64)),
        ("y", WireValue::Number(value.y as f64)),
    ])
}

pub fn wire_vec3_encode(value: &Vec3) -> WireValue {
    WireValue::record(vec![
        ("x", WireValue::Number(value.x as f64)),
        ("y", WireValue::Number(value.y as f64)),
        ("z", WireValue::Number(value.z as f64)),
    ])
}

pub fn wire_vec4_encode(value: &Vec4) -> WireValue {
    WireValue::record(vec![
        ("x", WireValue::Number(value.x as f64)),
        ("y", WireValue::Number(value.y as f64)),
        ("z", WireValue::Number(value.z as f64)),
        ("w", WireValue::Number(value.w as f64)),
    ])
}

pub fn wire_rect_encode(value: &Rect) -> WireValue {
    WireValue::record(vec![
        ("x", WireValue::Number(value.x)),
        ("y", WireValue::Number(value.y)),
        ("width", WireValue::Number(value.width)),
        ("height", WireValue::Number(value.height)),
    ])
}

fn wire_matrix_encode(value: &Mat4) -> WireValue {
    WireValue::List(
        value
            .iter()
            .map(|cell| WireValue::Number(*cell as f64))
            .collect(),
    )
}

fn wire_pair_encode(value: &[f64; 2]) -> WireValue {
    WireValue::List(vec![
        WireValue::Number(value[0]),
        WireValue::Number(value[1]),
    ])
}

fn wire_offset_encode(value: &Option<(f64, f64)>) -> WireValue {
    match value {
        None => WireValue::Null,
        Some((factor, units)) => WireValue::record(vec![
            ("factor", WireValue::Number(*factor)),
            ("units", WireValue::Number(*units)),
        ]),
    }
}

fn wire_cull_encode(value: crate::submissions::CullMode) -> WireValue {
    match value {
        crate::submissions::CullMode::None => WireValue::text("none"),
        crate::submissions::CullMode::Back => WireValue::text("back"),
        crate::submissions::CullMode::Front => WireValue::text("front"),
    }
}

fn wire_blend_encode(value: BlendFactor) -> WireValue {
    match value {
        BlendFactor::Zero => WireValue::text("zero"),
        BlendFactor::One => WireValue::text("one"),
        BlendFactor::SrcColor => WireValue::text("src-color"),
        BlendFactor::OneMinusSrcColor => WireValue::text("one-minus-src-color"),
        BlendFactor::DstColor => WireValue::text("dst-color"),
        BlendFactor::OneMinusDstColor => WireValue::text("one-minus-dst-color"),
        BlendFactor::SrcAlpha => WireValue::text("src-alpha"),
        BlendFactor::OneMinusSrcAlpha => WireValue::text("one-minus-src-alpha"),
        BlendFactor::DstAlpha => WireValue::text("dst-alpha"),
        BlendFactor::OneMinusDstAlpha => WireValue::text("one-minus-dst-alpha"),
        BlendFactor::SrcAlphaSaturate => WireValue::text("src-alpha-saturate"),
    }
}

fn wire_filter_encode(value: TextureFilter) -> WireValue {
    match value {
        TextureFilter::Nearest => WireValue::text("nearest"),
        TextureFilter::Linear => WireValue::text("linear"),
        TextureFilter::NearestMipmapNearest => WireValue::text("nearest-mipmap-nearest"),
        TextureFilter::LinearMipmapNearest => WireValue::text("linear-mipmap-nearest"),
        TextureFilter::NearestMipmapLinear => WireValue::text("nearest-mipmap-linear"),
        TextureFilter::LinearMipmapLinear => WireValue::text("linear-mipmap-linear"),
    }
}

fn wire_state_encode(value: &RenderState) -> WireValue {
    WireValue::record(vec![
        (
            "blend",
            WireValue::record(vec![
                ("source", wire_blend_encode(value.blend_source)),
                ("destination", wire_blend_encode(value.blend_destination)),
            ]),
        ),
        (
            "depthTest",
            match value.depth_test {
                crate::submissions::DepthTest::LessEqual => WireValue::text("less-equal"),
                crate::submissions::DepthTest::Equal => WireValue::text("equal"),
                crate::submissions::DepthTest::Always => WireValue::text("always"),
            },
        ),
        ("depthWrite", WireValue::Bool(value.depth_write)),
        (
            "alphaTest",
            match value.alpha_test {
                crate::submissions::AlphaTest::None => WireValue::text("none"),
                crate::submissions::AlphaTest::Gt0 => WireValue::text("gt0"),
                crate::submissions::AlphaTest::Lt128 => WireValue::text("lt128"),
                crate::submissions::AlphaTest::Ge128 => WireValue::text("ge128"),
            },
        ),
        ("cull", wire_cull_encode(value.cull)),
        ("depthRange", wire_pair_encode(&value.depth_range)),
        ("polygonOffset", wire_offset_encode(&value.polygon_offset)),
    ])
}

fn wire_vertex_encode(value: &RenderVertex) -> WireValue {
    WireValue::record(vec![
        ("position", wire_vec4_encode(&value.position)),
        ("texCoord", wire_vec2_encode(&value.tex_coord)),
        ("color", wire_vec4_encode(&value.color)),
    ])
}

fn wire_fog_encode(value: &crate::submissions::BatchFog) -> WireValue {
    match value {
        crate::submissions::BatchFog::Constant { color, amount } => WireValue::record(vec![
            ("kind", WireValue::text("constant")),
            ("color", wire_vec3_encode(color)),
            ("amount", WireValue::Number(*amount)),
        ]),
        crate::submissions::BatchFog::Exp2 {
            effect,
            color,
            density,
        } => {
            let mut fields = vec![
                ("kind", WireValue::text("exp2")),
                ("color", wire_vec3_encode(color)),
                ("density", WireValue::Number(*density)),
            ];
            if let Some(effect) = effect {
                fields.push((
                    "effect",
                    match effect {
                        crate::submissions::FogEffect::Color => WireValue::text("color"),
                        crate::submissions::FogEffect::None => WireValue::text("none"),
                        crate::submissions::FogEffect::Rgb => WireValue::text("rgb"),
                        crate::submissions::FogEffect::Alpha => WireValue::text("alpha"),
                        crate::submissions::FogEffect::Rgba => WireValue::text("rgba"),
                        crate::submissions::FogEffect::Overlay => WireValue::text("overlay"),
                    },
                ));
            }
            WireValue::record(fields)
        }
    }
}

fn wire_shadow_encode(value: &Q2ShadowProjection) -> WireValue {
    match value {
        Q2ShadowProjection::None => WireValue::record(vec![("kind", WireValue::text("none"))]),
        Q2ShadowProjection::Point { atlas_rect } => WireValue::record(vec![
            ("kind", WireValue::text("point")),
            ("atlasRect", wire_vec4_encode(atlas_rect)),
        ]),
        Q2ShadowProjection::Cone { matrix, atlas_rect } => WireValue::record(vec![
            ("kind", WireValue::text("cone")),
            ("atlasRect", wire_vec4_encode(atlas_rect)),
            ("matrix", wire_matrix_encode(matrix)),
        ]),
    }
}

fn wire_light_encode(value: &Q2FragmentLight) -> WireValue {
    let cone = match &value.cone {
        None => WireValue::Null,
        Some(cone) => WireValue::record(vec![
            ("direction", wire_vec3_encode(&cone.direction)),
            ("cosHalfAngle", WireValue::Number(cone.cos_half_angle)),
        ]),
    };
    let mut fields = vec![
        ("origin", wire_vec3_encode(&value.origin)),
        ("radius", WireValue::Number(value.radius)),
        ("color", wire_vec3_encode(&value.color)),
        ("scale", WireValue::Number(value.scale)),
        ("cone", cone),
        ("shadow", wire_shadow_encode(&value.shadow)),
    ];
    if let Some(fraction) = &value.fraction {
        fields.push(("fraction", wire_vec3_encode(fraction)));
    }
    WireValue::record(fields)
}

fn wire_camera_encode(value: &SceneCamera) -> WireValue {
    let clip = match &value.clip {
        None => WireValue::record(vec![("kind", WireValue::text("none"))]),
        Some((plane, mirror)) => WireValue::record(vec![
            ("kind", WireValue::text("portal")),
            ("mirror", WireValue::Bool(*mirror)),
            (
                "plane",
                WireValue::record(vec![
                    ("normal", wire_vec3_encode(&plane.normal)),
                    ("distance", WireValue::Number(plane.distance as f64)),
                ]),
            ),
        ]),
    };
    WireValue::record(vec![
        ("origin", wire_vec3_encode(&value.origin)),
        (
            "axis",
            WireValue::List(vec![
                wire_vec3_encode(&value.axis.forward),
                wire_vec3_encode(&value.axis.left),
                wire_vec3_encode(&value.axis.up),
            ]),
        ),
        ("projection", wire_matrix_encode(&value.projection)),
        ("viewport", wire_rect_encode(&value.viewport)),
        ("clip", clip),
    ])
}

fn wire_resource_ref_encode(value: &ResolvedResourceReference) -> WireValue {
    let provenance = match &value.provenance {
        crate::resources::ResourceProvenance::Archive {
            mount,
            member_path,
            member_index,
        } => WireValue::record(vec![
            ("kind", WireValue::text("archive")),
            ("mount", WireValue::text(mount)),
            ("memberPath", WireValue::text(member_path)),
            ("memberIndex", WireValue::Number(*member_index as f64)),
        ]),
        crate::resources::ResourceProvenance::Loose { mount, member_path } => {
            WireValue::record(vec![
                ("kind", WireValue::text("loose")),
                ("mount", WireValue::text(mount)),
                ("memberPath", WireValue::text(member_path)),
            ])
        }
    };
    let resolution = match &value.resolution {
        crate::resources::ResourceResolution::DefaultOrder { plan, rank } => {
            WireValue::record(vec![
                ("kind", WireValue::text("default-order")),
                ("plan", WireValue::text(plan)),
                ("rank", WireValue::Number(*rank as f64)),
            ])
        }
        crate::resources::ResourceResolution::PrefixOrder { plan, prefix, rank } => {
            WireValue::record(vec![
                ("kind", WireValue::text("prefix-order")),
                ("plan", WireValue::text(plan)),
                ("prefix", WireValue::text(prefix)),
                ("rank", WireValue::Number(*rank as f64)),
            ])
        }
        crate::resources::ResourceResolution::Link {
            plan,
            source_prefix,
            target_path,
        } => WireValue::record(vec![
            ("kind", WireValue::text("link")),
            ("plan", WireValue::text(plan)),
            ("sourcePrefix", WireValue::text(source_prefix)),
            ("targetPath", WireValue::text(target_path)),
        ]),
    };
    let _ = provenance;
    WireValue::record(vec![
        ("id", WireValue::text(&value.id)),
        ("requestedPath", WireValue::text(&value.requested_path)),
        ("byteLength", WireValue::Number(value.byte_length as f64)),
        ("digest", WireValue::text(&value.digest)),
        ("provenance", provenance),
        ("resolution", resolution),
    ])
}

/// `WireEncoder` in `render/worker-protocol.ts`.
pub struct WireEncoder {
    owner: Rc<RendererResourceOwner>,
    images: HashMap<u64, Rc<RendererImage>>,
    tokens: HashMap<u32, u64>,
    sources: HashMap<u64, Rc<DynamicImageSource>>,
    next_token: u64,
    next_acknowledgment: u64,
    acknowledgments: HashMap<u64, ImageResourceOperation>,
}

impl WireEncoder {
    /// `new WireEncoder(owner)` in `render/worker-protocol.ts`.
    pub fn new(owner: Rc<RendererResourceOwner>) -> Self {
        WireEncoder {
            owner,
            images: HashMap::new(),
            tokens: HashMap::new(),
            sources: HashMap::new(),
            next_token: 1,
            next_acknowledgment: 1,
            acknowledgments: HashMap::new(),
        }
    }

    /// `originalImage` in `render/worker-protocol.ts`.
    pub fn original_image(&self, ordinal: u64) -> WireResult<Rc<RendererImage>> {
        let image = self.images.get(&ordinal);
        match image {
            Some(image) => Ok(image.clone()),
            None => Err(err("Unknown renderer image ordinal")),
        }
    }

    /// `source` in `render/worker-protocol.ts`.
    pub fn source(&self, token: u64) -> WireResult<Rc<DynamicImageSource>> {
        let source = self.sources.get(&token);
        match source {
            Some(source) => Ok(source.clone()),
            None => Err(err("Unknown renderer dynamic token")),
        }
    }

    /// `clearSources` in `render/worker-protocol.ts`.
    pub fn clear_sources(&mut self) {
        self.tokens.clear();
        self.sources.clear();
    }

    /// `clear` in `render/worker-protocol.ts`.
    pub fn clear(&mut self) {
        self.images.clear();
        self.clear_sources();
        self.acknowledgments.clear();
    }

    /// `acknowledge` in `render/worker-protocol.ts`.
    pub fn acknowledge(&mut self, token: u64) -> WireResult<ImageResourceOperation> {
        let operation = match self.acknowledgments.remove(&token) {
            Some(operation) => operation,
            None => return Err(err("Unknown renderer image acknowledgment")),
        };
        // Ordinals are never reused, so a released image's handle can go
        // once the release is acknowledged.
        if let ImageResourceOperation::ReleaseImage { image } = &operation {
            self.images.remove(&image.ordinal);
        }
        Ok(operation)
    }

    /// Staged `submissions::RendererImage` (ordinal-only) resolves through
    /// the registry the frontend populates via image operations first —
    /// the TS `image()` contract requires the full image at encode time.
    fn try_staged_image(&mut self, ordinal: u32) -> WireResult<WireValue> {
        let image = match self.images.get(&(ordinal as u64)) {
            Some(image) => image.clone(),
            None => return Err(err("Unknown renderer image ordinal")),
        };
        self.try_image(&image)
    }

    fn try_image(&mut self, image: &Rc<RendererImage>) -> WireResult<WireValue> {
        if image.owner.session != self.owner.session
            || image.owner.generation != self.owner.generation
        {
            return Err(err("Image belongs to another renderer lifetime"));
        }
        match self.images.get(&image.ordinal) {
            Some(previous) => {
                if !Rc::ptr_eq(previous, image) {
                    return Err(err("Renderer image ordinal has another identity"));
                }
            }
            None => {
                self.images.insert(image.ordinal, image.clone());
            }
        }
        let name = match &image.source {
            RendererImageSource::Generated { name } => name.clone(),
            RendererImageSource::Resource { resource } => resource.requested_path.clone(),
        };
        Ok(WireValue::record(vec![
            ("ordinal", WireValue::Number(image.ordinal as f64)),
            ("width", WireValue::Number(image.width as f64)),
            ("height", WireValue::Number(image.height as f64)),
            ("name", WireValue::text(&name)),
        ]))
    }

    /// `image` in `render/worker-protocol.ts` (`deferred`).
    pub fn image(&mut self, image: &Rc<RendererImage>) -> WireValue {
        match self.try_image(image) {
            Ok(value) => value,
            Err(error) => worker_failure(&error.0),
        }
    }

    fn try_binding(&mut self, binding: &TextureBinding) -> WireResult<WireValue> {
        match binding {
            TextureBinding::BindImage { image } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("bind-image")),
                ("image", self.try_staged_image(image.ordinal)?),
            ])),
            TextureBinding::RetainCurrentTexture => Ok(WireValue::record(vec![(
                "kind",
                WireValue::text("retain-current-texture"),
            )])),
            TextureBinding::DynamicImage { source } => {
                let token = match self.tokens.get(&source.id) {
                    Some(token) => *token,
                    None => {
                        let token = self.next_token;
                        self.next_token += 1;
                        self.tokens.insert(source.id, token);
                        self.sources.insert(token, source.clone());
                        token
                    }
                };
                Ok(WireValue::record(vec![
                    ("kind", WireValue::text("dynamic-image")),
                    ("token", WireValue::Number(token as f64)),
                ]))
            }
        }
    }

    /// `binding` in `render/worker-protocol.ts` (`deferred`).
    pub fn binding(&mut self, binding: &TextureBinding) -> WireValue {
        match self.try_binding(binding) {
            Ok(value) => value,
            Err(error) => worker_failure(&error.0),
        }
    }

    fn try_image_operation(&mut self, operation: &ImageResourceOperation) -> WireResult<WireValue> {
        let acknowledgment = self.next_acknowledgment;
        self.next_acknowledgment += 1;
        let image = match operation {
            ImageResourceOperation::TextureMode { .. } => WireValue::Null,
            other => {
                let image = match other {
                    ImageResourceOperation::CreateImage { image, .. }
                    | ImageResourceOperation::UpdateImage { image, .. }
                    | ImageResourceOperation::ReleaseImage { image } => image,
                    ImageResourceOperation::TextureMode { .. } => unreachable!(),
                };
                self.try_image(image)?
            }
        };
        // The wire copy detaches from later owner writes; in Rust staging
        // the acknowledged operation is cloned by value either way.
        let stored = operation.clone();
        self.acknowledgments.insert(acknowledgment, stored);
        let ack = ("acknowledgment", WireValue::Number(acknowledgment as f64));
        match operation {
            ImageResourceOperation::TextureMode { filter } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("texture-mode")),
                ("filter", wire_filter_encode(*filter)),
                ack,
            ])),
            ImageResourceOperation::ReleaseImage { .. } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("release-image")),
                ("image", image),
                ack,
            ])),
            ImageResourceOperation::UpdateImage { level, content, .. } => {
                let content = match content {
                    ImageContentLevel::Pixels(level) => WireValue::record(vec![
                        ("width", WireValue::Number(level.width as f64)),
                        ("height", WireValue::Number(level.height as f64)),
                        ("pixels", WireValue::U8(level.pixels.clone())),
                    ]),
                    ImageContentLevel::PixelsSubRect {
                        x,
                        y,
                        width,
                        height,
                        pixels,
                    } => WireValue::record(vec![
                        ("x", WireValue::Number(*x as f64)),
                        ("y", WireValue::Number(*y as f64)),
                        ("width", WireValue::Number(*width as f64)),
                        ("height", WireValue::Number(*height as f64)),
                        ("pixels", WireValue::U8(pixels.clone())),
                    ]),
                    ImageContentLevel::Depth(level) => WireValue::record(vec![
                        ("width", WireValue::Number(level.width as f64)),
                        ("height", WireValue::Number(level.height as f64)),
                        ("pixels", WireValue::F32(level.pixels.clone())),
                    ]),
                };
                Ok(WireValue::record(vec![
                    ("kind", WireValue::text("update-image")),
                    ("image", image),
                    ("level", WireValue::Number(*level as f64)),
                    ("content", content),
                    ack,
                ]))
            }
            ImageResourceOperation::CreateImage {
                content, sampling, ..
            } => {
                let content = match content {
                    RenderImage::Rgba8 {
                        levels,
                        border_color,
                    } => WireValue::record(vec![
                        ("kind", WireValue::text("rgba8")),
                        (
                            "levels",
                            WireValue::List(
                                levels
                                    .iter()
                                    .map(|level| {
                                        WireValue::record(vec![
                                            ("width", WireValue::Number(level.width as f64)),
                                            ("height", WireValue::Number(level.height as f64)),
                                            ("pixels", WireValue::U8(level.pixels.clone())),
                                        ])
                                    })
                                    .collect(),
                            ),
                        ),
                        ("borderColor", wire_vec4_encode(border_color)),
                    ]),
                    RenderImage::Depth32f { levels } => WireValue::record(vec![
                        ("kind", WireValue::text("depth32f")),
                        (
                            "levels",
                            WireValue::List(
                                levels
                                    .iter()
                                    .map(|level| {
                                        WireValue::record(vec![
                                            ("width", WireValue::Number(level.width as f64)),
                                            ("height", WireValue::Number(level.height as f64)),
                                            ("pixels", WireValue::F32(level.pixels.clone())),
                                        ])
                                    })
                                    .collect(),
                            ),
                        ),
                    ]),
                    RenderImage::Indexed8 {
                        levels,
                        palette,
                        transparency,
                        fullbright,
                        translation,
                    } => {
                        let palette = WireValue::record(vec![
                            ("colors", WireValue::U8(palette.colors.clone())),
                            ("source", wire_resource_ref_encode(&palette.source)),
                        ]);
                        let transparency = match transparency {
                            PaletteTransparency::Opaque => {
                                WireValue::record(vec![("kind", WireValue::text("opaque"))])
                            }
                            PaletteTransparency::Index { index } => WireValue::record(vec![
                                ("kind", WireValue::text("index")),
                                ("index", WireValue::Number(*index as f64)),
                            ]),
                            PaletteTransparency::Q1Fence { index } => WireValue::record(vec![
                                ("kind", WireValue::text("q1-fence")),
                                ("index", WireValue::Number(*index as f64)),
                            ]),
                        };
                        let fullbright = match fullbright {
                            None => WireValue::Null,
                            Some((first, last)) => WireValue::record(vec![
                                ("first", WireValue::Number(*first as f64)),
                                ("last", WireValue::Number(*last as f64)),
                            ]),
                        };
                        let translation = match translation {
                            None => WireValue::Null,
                            Some(data) => WireValue::U8(data.clone()),
                        };
                        WireValue::record(vec![
                            ("kind", WireValue::text("indexed8")),
                            (
                                "levels",
                                WireValue::List(
                                    levels
                                        .iter()
                                        .map(|level| {
                                            WireValue::record(vec![
                                                ("width", WireValue::Number(level.width as f64)),
                                                ("height", WireValue::Number(level.height as f64)),
                                                ("pixels", WireValue::U8(level.pixels.clone())),
                                            ])
                                        })
                                        .collect(),
                                ),
                            ),
                            ("palette", palette),
                            ("transparency", transparency),
                            ("fullbright", fullbright),
                            ("translation", translation),
                        ])
                    }
                };
                let sampling = WireValue::record(vec![
                    (
                        "wrap",
                        if sampling.wrap_repeat {
                            WireValue::text("repeat")
                        } else {
                            WireValue::text("clamp")
                        },
                    ),
                    ("filter", wire_filter_encode(sampling.filter)),
                ]);
                Ok(WireValue::record(vec![
                    ("kind", WireValue::text("create-image")),
                    ("image", image),
                    ("content", content),
                    ("sampling", sampling),
                    ack,
                ]))
            }
        }
    }

    /// `imageOperation` in `render/worker-protocol.ts` (`deferred`).
    pub fn image_operation(&mut self, operation: &ImageResourceOperation) -> WireValue {
        match self.try_image_operation(operation) {
            Ok(value) => value,
            Err(error) => worker_failure(&error.0),
        }
    }

    fn try_atlas(&mut self, value: &crate::submissions::Q2ShadowAtlas) -> WireResult<WireValue> {
        Ok(WireValue::record(vec![
            ("image", self.try_staged_image(value.id)?),
            ("texelSize", WireValue::Number(value.texel_size)),
            ("nearPlane", WireValue::Number(value.near_plane)),
        ]))
    }

    fn try_lighting(&mut self, value: &BatchLighting) -> WireResult<WireValue> {
        let atlas_image = |encoder: &mut WireEncoder| -> WireResult<WireValue> {
            match &value {
                BatchLighting::Vertex | BatchLighting::VertexOverbright { .. } => unreachable!(),
                BatchLighting::Q2World { atlas, .. } => match atlas {
                    None => Ok(WireValue::Null),
                    Some(atlas) => encoder.try_atlas(atlas),
                },
                BatchLighting::Q2ModelShadow { atlas, .. } => encoder.try_atlas(atlas),
            }
        };
        match value {
            BatchLighting::Vertex => {
                Ok(WireValue::record(vec![("kind", WireValue::text("vertex"))]))
            }
            BatchLighting::VertexOverbright { scale } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("vertex-overbright")),
                ("scale", WireValue::Number(*scale)),
            ])),
            BatchLighting::Q2World {
                pass,
                lights,
                world_positions,
                normals,
                shade_scale,
                ..
            } => {
                let atlas = atlas_image(self)?;
                let mut fields = vec![
                    ("kind", WireValue::text("q2-world")),
                    (
                        "pass",
                        match pass {
                            Q2WorldPass::Lightmap => WireValue::text("lightmap"),
                            Q2WorldPass::Texture => WireValue::text("texture"),
                            Q2WorldPass::MaterialLightmap => WireValue::text("material-lightmap"),
                            Q2WorldPass::Model => WireValue::text("model"),
                        },
                    ),
                    (
                        "worldPositions",
                        WireValue::List(world_positions.iter().map(wire_vec3_encode).collect()),
                    ),
                    (
                        "normals",
                        WireValue::List(normals.iter().map(wire_vec3_encode).collect()),
                    ),
                    ("atlas", atlas),
                    (
                        "lights",
                        WireValue::List(lights.iter().map(wire_light_encode).collect()),
                    ),
                ];
                // TS snapshot preserves `shadeScale` verbatim: the model
                // pass always carries it (number or null); other passes
                // omit it. Emit Null for model+None so `lighting()`
                // decodes instead of rejecting a missing field.
                if matches!(pass, Q2WorldPass::Model) || shade_scale.is_some() {
                    fields.push((
                        "shadeScale",
                        match shade_scale {
                            Some(scale) => WireValue::Number(*scale),
                            None => WireValue::Null,
                        },
                    ));
                }
                Ok(WireValue::record(fields))
            }
            BatchLighting::Q2ModelShadow {
                world_positions,
                lights,
                shade_scale,
                ..
            } => {
                let atlas = atlas_image(self)?;
                Ok(WireValue::record(vec![
                    ("kind", WireValue::text("q2-model-shadow")),
                    (
                        "worldPositions",
                        WireValue::List(world_positions.iter().map(wire_vec3_encode).collect()),
                    ),
                    ("atlas", atlas),
                    ("shadeScale", WireValue::Number(*shade_scale)),
                    (
                        "lights",
                        WireValue::List(
                            lights
                                .iter()
                                .map(|light| {
                                    WireValue::record(vec![
                                        ("origin", wire_vec3_encode(&light.origin)),
                                        ("radius", WireValue::Number(light.radius)),
                                        ("fraction", wire_vec3_encode(&light.fraction)),
                                        ("shadow", wire_shadow_encode(&light.shadow)),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                ]))
            }
        }
    }

    fn try_batch(&mut self, batch: &DrawBatch) -> WireResult<WireValue> {
        let lighting = self.try_lighting(&batch.lighting)?;
        let texture = self.try_binding(&batch.texture)?;
        // TS `batch()` spreads the primitive discriminant flat: a
        // `primitive: "lines"` string plus a sibling `lineWidth` field,
        // matching `p["primitive"]` / `p["lineWidth"]` on decode.
        let mut fields = Vec::new();
        match &*batch.primitive {
            crate::submissions::BatchPrimitive::Triangles => {
                fields.push(("primitive", WireValue::text("triangles")));
            }
            crate::submissions::BatchPrimitive::Lines { line_width } => {
                fields.push(("primitive", WireValue::text("lines")));
                fields.push(("lineWidth", WireValue::Number(line_width.unwrap_or(0.0))));
            }
        }
        fields.push(("texturing", WireValue::text("single")));
        fields.push(("texture", texture));
        fields.push(("lighting", lighting));
        match &batch.texturing {
            crate::submissions::BatchTexturing::Single { vertices } => {
                fields.push((
                    "vertices",
                    WireValue::List(vertices.iter().map(wire_vertex_encode).collect()),
                ));
            }
            crate::submissions::BatchTexturing::Pair { vertices, second } => {
                fields.push(("texturing", WireValue::text("pair")));
                fields.push((
                    "vertices",
                    WireValue::List(
                        vertices
                            .iter()
                            .map(|vertex| {
                                let mut base = wire_vertex_encode(&vertex.base);
                                if let WireValue::Record(ref mut record) = base {
                                    record.push((
                                        "texCoord2".to_string(),
                                        wire_vec2_encode(&vertex.tex_coord2),
                                    ));
                                }
                                base
                            })
                            .collect(),
                    ),
                ));
                fields.push((
                    "secondTexture",
                    WireValue::record(vec![
                        ("binding", self.try_binding(&second.binding)?),
                        (
                            "environment",
                            match second.environment {
                                crate::submissions::BlendEnvironment::Modulate => {
                                    WireValue::text("modulate")
                                }
                                crate::submissions::BlendEnvironment::Add => WireValue::text("add"),
                                crate::submissions::BlendEnvironment::Replace => {
                                    WireValue::text("replace")
                                }
                            },
                        ),
                    ]),
                ));
            }
        };
        fields.push((
            "indices",
            WireValue::List(
                batch
                    .indices
                    .iter()
                    .map(|index| WireValue::Number(*index as f64))
                    .collect(),
            ),
        ));
        fields.push(("state", wire_state_encode(&batch.state)));
        if let Some(fog) = &batch.fog {
            fields.push(("fog", wire_fog_encode(fog)));
        }
        if batch.texture_effect.is_some() {
            fields.push(("textureEffect", WireValue::text("luminance-alpha")));
        }
        match &batch.space {
            crate::submissions::BatchSpace::Clip => {}
            crate::submissions::BatchSpace::World => {
                fields.push(("space", WireValue::text("world")));
            }
        }
        Ok(WireValue::record(fields))
    }

    /// Deferred wrapper around the staged-ordinal image lookup.
    pub fn staged_image(&mut self, ordinal: u32) -> WireValue {
        match self.try_staged_image(ordinal) {
            Ok(value) => value,
            Err(error) => worker_failure(&error.0),
        }
    }

    /// `batch` in `render/worker-protocol.ts` (`deferred`).
    pub fn batch(&mut self, batch: &DrawBatch) -> WireValue {
        match self.try_batch(batch) {
            Ok(value) => value,
            Err(error) => worker_failure(&error.0),
        }
    }

    fn try_operation(&mut self, operation: &RenderOperation) -> WireResult<WireValue> {
        match operation {
            RenderOperation::Draw { batches } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("draw")),
                (
                    "batches",
                    WireValue::List(batches.iter().map(|batch| self.batch(batch)).collect()),
                ),
            ])),
            RenderOperation::ObjectOpacity { opacity, batches } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("object-opacity")),
                ("opacity", WireValue::Number(*opacity)),
                (
                    "batches",
                    WireValue::List(batches.iter().map(|batch| self.batch(batch)).collect()),
                ),
            ])),
            RenderOperation::DepthAtlas { image, passes } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("depth-atlas")),
                ("image", self.try_staged_image(image.ordinal)?),
                (
                    "passes",
                    WireValue::List(
                        passes
                            .iter()
                            .map(|pass| {
                                WireValue::record(vec![
                                    ("viewport", wire_rect_encode(&pass.viewport)),
                                    (
                                        "clearDepth",
                                        match pass.clear_depth {
                                            None => WireValue::Null,
                                            Some(depth) => WireValue::Number(depth),
                                        },
                                    ),
                                    (
                                        "draws",
                                        WireValue::List(
                                            pass.draws
                                                .iter()
                                                .map(|draw| {
                                                    WireValue::record(vec![
                                                        (
                                                            "positions",
                                                            WireValue::F64(draw.positions.clone()),
                                                        ),
                                                        (
                                                            "indices",
                                                            WireValue::List(
                                                                draw.indices
                                                                    .iter()
                                                                    .map(|index| {
                                                                        WireValue::Number(
                                                                            *index as f64,
                                                                        )
                                                                    })
                                                                    .collect(),
                                                            ),
                                                        ),
                                                        ("cull", wire_cull_encode(draw.cull)),
                                                        (
                                                            "polygonOffset",
                                                            wire_offset_encode(
                                                                &draw.polygon_offset,
                                                            ),
                                                        ),
                                                    ])
                                                })
                                                .collect(),
                                        ),
                                    ),
                                ])
                            })
                            .collect(),
                    ),
                ),
            ])),
            RenderOperation::SkySide {
                image,
                color,
                strips,
            } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("sky-side")),
                ("image", self.try_staged_image(image.ordinal)?),
                ("color", wire_vec4_encode(color)),
                (
                    "strips",
                    WireValue::List(
                        strips
                            .iter()
                            .map(|strip| {
                                WireValue::List(
                                    strip
                                        .iter()
                                        .map(|vertex| {
                                            WireValue::record(vec![
                                                ("position", wire_vec4_encode(&vertex.position)),
                                                ("texCoord", wire_vec2_encode(&vertex.tex_coord)),
                                            ])
                                        })
                                        .collect(),
                                )
                            })
                            .collect(),
                    ),
                ),
            ])),
            RenderOperation::ShadowVolume(volume) => Ok(WireValue::record(vec![
                ("kind", WireValue::text("shadow-volume")),
                (
                    "whiteImage",
                    self.try_staged_image(volume.white_image.ordinal)?,
                ),
                (
                    "positions",
                    WireValue::List(volume.positions.iter().map(wire_vec4_encode).collect()),
                ),
                (
                    "indices",
                    WireValue::List(
                        volume
                            .indices
                            .iter()
                            .map(|index| WireValue::Number(*index as f64))
                            .collect(),
                    ),
                ),
                ("mirror", WireValue::Bool(volume.mirror)),
            ])),
            RenderOperation::ShadowFinish {
                positions,
                white_image,
            } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("shadow-finish")),
                ("whiteImage", self.try_staged_image(white_image.ordinal)?),
                (
                    "positions",
                    WireValue::List(positions.iter().map(wire_vec4_encode).collect()),
                ),
            ])),
            RenderOperation::Q2Fog {
                camera,
                fog,
                far_depth,
                sky_drawn,
            } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("q2-fog")),
                ("camera", wire_camera_encode(camera)),
                ("farDepth", WireValue::Number(*far_depth)),
                ("skyDrawn", WireValue::Bool(*sky_drawn)),
                (
                    "fog",
                    WireValue::record(vec![
                        ("kind", WireValue::text("q2")),
                        ("color", wire_vec3_encode(&fog.color)),
                        ("density", WireValue::Number(fog.density)),
                        ("skyFactor", WireValue::Number(fog.sky_factor)),
                        (
                            "height",
                            WireValue::record(vec![
                                (
                                    "start",
                                    WireValue::record(vec![
                                        ("color", wire_vec3_encode(&fog.height_start_color)),
                                        ("distance", WireValue::Number(fog.height_start_distance)),
                                    ]),
                                ),
                                (
                                    "end",
                                    WireValue::record(vec![
                                        ("color", wire_vec3_encode(&fog.height_end_color)),
                                        ("distance", WireValue::Number(fog.height_end_distance)),
                                    ]),
                                ),
                                ("density", WireValue::Number(fog.height_density)),
                                ("falloff", WireValue::Number(fog.falloff)),
                            ]),
                        ),
                    ]),
                ),
            ])),
            RenderOperation::DepthRange { range } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("depth-range")),
                ("range", wire_pair_encode(range)),
            ])),
            RenderOperation::Cull { cull } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("cull")),
                ("cull", wire_cull_encode(*cull)),
            ])),
            RenderOperation::PolygonOffset { value } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("polygon-offset")),
                ("value", wire_offset_encode(value)),
            ])),
            RenderOperation::DisablePortalClip => Ok(WireValue::record(vec![(
                "kind",
                WireValue::text("disable-portal-clip"),
            )])),
        }
    }

    /// `operation` in `render/worker-protocol.ts` (`deferred`).
    pub fn operation(&mut self, operation: &RenderOperation) -> WireValue {
        match self.try_operation(operation) {
            Ok(value) => value,
            Err(error) => worker_failure(&error.0),
        }
    }

    fn try_command(
        &mut self,
        command: &ExecutionCommand,
        captures: &[u64],
    ) -> WireResult<WireValue> {
        match command {
            ExecutionCommand::View { view } => {
                let state = &view.state;
                let clear = match state.clear_depth {
                    None => WireValue::Null,
                    Some(depth) => WireValue::record(vec![
                        ("depth", WireValue::Number(depth)),
                        (
                            "color",
                            match state.clear_color {
                                None => WireValue::Null,
                                Some(color) => wire_vec4_encode(&color),
                            },
                        ),
                        ("stencil", WireValue::Bool(state.clear_stencil)),
                    ]),
                };
                let mut view_fields = vec![
                    ("viewport", wire_rect_encode(&state.viewport)),
                    ("clear", clear),
                    (
                        "clipPlane",
                        match state.clip_plane {
                            None => WireValue::Null,
                            Some(plane) => wire_vec4_encode(&plane),
                        },
                    ),
                ];
                if let Some(matrix) = &state.view_projection {
                    view_fields.push(("viewProjection", wire_matrix_encode(matrix)));
                }
                view_fields.push((
                    "beforeView",
                    WireValue::List(
                        view.before_view
                            .iter()
                            .map(|operation| self.operation(operation))
                            .collect(),
                    ),
                ));
                view_fields.push((
                    "operations",
                    WireValue::List(
                        view.operations
                            .iter()
                            .map(|operation| self.operation(operation))
                            .collect(),
                    ),
                ));
                Ok(WireValue::record(vec![
                    ("kind", WireValue::text("view")),
                    ("view", WireValue::record(view_fields)),
                ]))
            }
            ExecutionCommand::ImageResource { operation } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("image-resource")),
                ("operation", self.image_operation(operation)),
            ])),
            ExecutionCommand::StretchPic { rect, uv, image } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("stretch-pic")),
                ("rect", wire_rect_encode(rect)),
                (
                    "uv",
                    WireValue::record(vec![
                        ("s1", WireValue::Number(uv.0)),
                        ("t1", WireValue::Number(uv.1)),
                        ("s2", WireValue::Number(uv.2)),
                        ("t2", WireValue::Number(uv.3)),
                    ]),
                ),
                ("image", self.try_staged_image(image.ordinal)?),
            ])),
            ExecutionCommand::SwapBuffers {
                captures: field_captures,
            } => {
                // TS `RenderCommand` swap-buffers carries no captures; the
                // `command(..., captures)` parameter is authoritative
                // (`worker.ts` `execute` arms it once). Prefer the
                // parameter when armed, else preserve the staged field
                // so decoded commands re-encode without loss.
                let effective: &[u64] = if captures.is_empty() {
                    field_captures
                } else {
                    captures
                };
                Ok(WireValue::record(vec![
                    ("kind", WireValue::text("swap-buffers")),
                    (
                        "captures",
                        WireValue::List(
                            effective
                                .iter()
                                .map(|item| WireValue::Number(*item as f64))
                                .collect(),
                        ),
                    ),
                ]))
            }
            ExecutionCommand::DrawBuffer { buffer, clear } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("draw-buffer")),
                (
                    "buffer",
                    match buffer {
                        RendererDrawBuffer::Front => WireValue::text("front"),
                        RendererDrawBuffer::Back => WireValue::text("back"),
                        RendererDrawBuffer::BackLeft => WireValue::text("back-left"),
                        RendererDrawBuffer::BackRight => WireValue::text("back-right"),
                    },
                ),
                ("clear", WireValue::Bool(*clear)),
            ])),
            ExecutionCommand::SetColor { color } => Ok(WireValue::record(vec![
                ("kind", WireValue::text("set-color")),
                ("color", wire_vec4_encode(color)),
            ])),
        }
    }

    /// `command` in `render/worker-protocol.ts` (`deferred`).
    pub fn command(&mut self, command: &ExecutionCommand, captures: &[u64]) -> WireValue {
        match self.try_command(command, captures) {
            Ok(value) => value,
            Err(error) => worker_failure(&error.0),
        }
    }
}

/// `begin-view` wire is the view-state snapshot itself
/// (`beginView(view)` in `render/worker.ts`); the view wrapper lives in
/// `command()` above. Shared by the worker frontend.
pub fn encode_view_state(state: &crate::execution::RenderViewState) -> WireValue {
    let clear = match state.clear_depth {
        None => WireValue::Null,
        Some(depth) => WireValue::record(vec![
            ("depth", WireValue::Number(depth)),
            (
                "color",
                match state.clear_color {
                    None => WireValue::Null,
                    Some(color) => wire_vec4_encode(&color),
                },
            ),
            ("stencil", WireValue::Bool(state.clear_stencil)),
        ]),
    };
    let mut fields = vec![
        ("viewport", wire_rect_encode(&state.viewport)),
        ("clear", clear),
        (
            "clipPlane",
            match state.clip_plane {
                None => WireValue::Null,
                Some(plane) => wire_vec4_encode(&plane),
            },
        ),
    ];
    if let Some(matrix) = &state.view_projection {
        fields.push(("viewProjection", wire_matrix_encode(matrix)));
    }
    WireValue::Record(
        fields
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

// ---------------------------------------------------------------------------
// WireDecoder (decode side)
// ---------------------------------------------------------------------------

/// Decoded level payload: `Uint8Array` -> color, `Float32Array` -> depth.
#[derive(Debug, Clone, PartialEq)]
pub enum DecodedLevel {
    Pixels(ImageLevel),
    Depth(crate::resources::DepthImageLevel),
}

/// `WireDecoder` in `render/worker-protocol.ts`.
///
/// Acknowledgment identity: TS `WeakMap<ImageResourceOperation, number>`
/// keys by object identity; Rust staging keys by operation pointer. The
/// decoded operation is consumed while that pointer stays valid.
pub struct WireDecoder {
    owner: Rc<RendererResourceOwner>,
    reached_dynamic: Box<dyn Fn(u64, &mut dyn FnMut(&ImageResourceOperation)) -> WireValue>,
    palette_source: ResolvedResourceReference,
    images: HashMap<u64, Rc<RendererImage>>,
    sources: HashMap<u64, Rc<DynamicImageSource>>,
    acknowledgments: HashMap<usize, u64>,
}

impl WireDecoder {
    /// `new WireDecoder(owner, reachedDynamic, paletteSource)` in
    /// `render/worker-protocol.ts`.
    pub fn new(
        owner: Rc<RendererResourceOwner>,
        reached_dynamic: Box<dyn Fn(u64, &mut dyn FnMut(&ImageResourceOperation)) -> WireValue>,
        palette_source: ResolvedResourceReference,
    ) -> Self {
        WireDecoder {
            owner,
            reached_dynamic,
            palette_source,
            images: HashMap::new(),
            sources: HashMap::new(),
            acknowledgments: HashMap::new(),
        }
    }

    /// `clearSources` in `render/worker-protocol.ts`.
    pub fn clear_sources(&mut self) {
        self.sources.clear();
    }

    /// Invoke the `reachedDynamic` host round-trip for a dynamic token
    /// and decode the returned wire image record through the canonical
    /// identity registry.
    pub fn resolve_token(
        &mut self,
        token: u64,
        apply: &mut dyn FnMut(&ImageResourceOperation),
    ) -> WireResult<Rc<RendererImage>> {
        let wire = (self.reached_dynamic)(token, apply);
        self.image(&wire)
    }

    /// `image` in `render/worker-protocol.ts`.
    pub fn image(&mut self, value: &WireValue) -> WireResult<Rc<RendererImage>> {
        let p = wire_record(value)?;
        let ordinal = wire_integer(field(p, "ordinal")?)?;
        let width = wire_integer(field(p, "width")?)? as usize;
        let height = wire_integer(field(p, "height")?)? as usize;
        let name = wire_string(field(p, "name")?)?;
        if let Some(existing) = self.images.get(&ordinal) {
            let same = existing.width == width
                && existing.height == height
                && matches!(&existing.source, crate::resources::RendererImageSource::Generated { name: kept } if kept == &name);
            if !same {
                return Err(err("Renderer image metadata changed"));
            }
            return Ok(existing.clone());
        }
        let image = Rc::new(RendererImage {
            owner: self.owner.clone(),
            ordinal,
            source: RendererImageSource::Generated { name },
            width,
            height,
        });
        self.images.insert(ordinal, image.clone());
        Ok(image)
    }

    pub(crate) fn staged_image(
        &mut self,
        value: &WireValue,
    ) -> WireResult<crate::submissions::RendererImage> {
        let image = self.image(value)?;
        Ok(crate::submissions::RendererImage {
            ordinal: image.ordinal as u32,
        })
    }

    /// `binding` in `render/worker-protocol.ts`.
    pub fn binding(&mut self, value: &WireValue) -> WireResult<TextureBinding> {
        let p = wire_record(value)?;
        match field(p, "kind")? {
            WireValue::Text(kind) if kind == "bind-image" => Ok(TextureBinding::BindImage {
                image: Rc::new(self.staged_image(field(p, "image")?)?),
            }),
            WireValue::Text(kind) if kind == "retain-current-texture" => {
                Ok(TextureBinding::RetainCurrentTexture)
            }
            WireValue::Text(kind) if kind == "dynamic-image" => {
                let token = wire_integer(field(p, "token")?);
                Ok({
                    let token = token?;
                    let source = self
                        .sources
                        .entry(token)
                        .or_insert_with(|| Rc::new(DynamicImageSource { id: token as u32 }))
                        .clone();
                    TextureBinding::DynamicImage { source }
                })
            }
            _ => Err(err("Invalid renderer texture binding")),
        }
    }

    pub fn level(&self, value: &WireValue) -> WireResult<DecodedLevel> {
        let p = wire_record(value)?;
        let width = wire_integer(field(p, "width")?);
        let height = wire_integer(field(p, "height")?);
        let pixels = field(p, "pixels")?;
        let (width, height) = (width? as usize, height? as usize);
        match pixels {
            WireValue::U8(data) => Ok(DecodedLevel::Pixels(ImageLevel {
                width,
                height,
                pixels: data.clone(),
            })),
            WireValue::F32(data) => Ok(DecodedLevel::Depth(crate::resources::DepthImageLevel {
                width,
                height,
                pixels: data.clone(),
            })),
            _ => Err(err("Invalid renderer image pixels")),
        }
    }

    fn content(&self, value: &WireValue) -> WireResult<RenderImage> {
        let p = wire_record(value)?;
        let levels = wire_list(field(p, "levels")?)?;
        let decode_levels = |pixels: &str| -> WireResult<Vec<DecodedLevel>> {
            levels
                .iter()
                .map(|item| {
                    let level = self.level(item)?;
                    match (&level, pixels) {
                        (DecodedLevel::Pixels(_), "color") => Ok(level),
                        (DecodedLevel::Depth(_), "depth") => Ok(level),
                        _ => Err(err(if pixels == "depth" {
                            "Invalid depth pixels"
                        } else {
                            "Invalid color pixels"
                        })),
                    }
                })
                .collect()
        };
        match field(p, "kind")? {
            WireValue::Text(kind) if kind == "depth32f" => {
                let decoded = decode_levels("depth")?;
                let mut levels = Vec::new();
                for level in decoded {
                    match level {
                        DecodedLevel::Depth(depth) => levels.push(depth),
                        DecodedLevel::Pixels(_) => return Err(err("Invalid depth pixels")),
                    }
                }
                if levels.is_empty() {
                    return Err(err("Image has no levels"));
                }
                Ok(RenderImage::Depth32f { levels })
            }
            WireValue::Text(kind) if kind == "rgba8" => {
                let decoded = decode_levels("color")?;
                let mut levels = Vec::new();
                for level in decoded {
                    match level {
                        DecodedLevel::Pixels(pixels) => levels.push(pixels),
                        DecodedLevel::Depth(_) => return Err(err("Invalid color pixels")),
                    }
                }
                if levels.is_empty() {
                    return Err(err("Image has no levels"));
                }
                Ok(RenderImage::Rgba8 {
                    levels,
                    border_color: wire_vec4(field(p, "borderColor")?)?,
                })
            }
            WireValue::Text(kind) if kind == "indexed8" => {
                let decoded = decode_levels("color")?;
                let mut levels = Vec::new();
                for level in decoded {
                    match level {
                        DecodedLevel::Pixels(pixels) => levels.push(pixels),
                        DecodedLevel::Depth(_) => return Err(err("Invalid color pixels")),
                    }
                }
                if levels.is_empty() {
                    return Err(err("Image has no levels"));
                }
                let palette = wire_record(field(p, "palette")?)?;
                let colors = match field(palette, "colors")? {
                    WireValue::U8(data) => data.clone(),
                    _ => return Err(err("Invalid indexed palette")),
                };
                let translation = match field(p, "translation")? {
                    WireValue::Null => None,
                    WireValue::U8(data) => Some(data.clone()),
                    _ => return Err(err("Invalid indexed palette")),
                };
                if colors.len() != 768 {
                    return Err(err("Invalid indexed palette"));
                }
                let palette = Palette {
                    colors,
                    source: self.palette_source.clone(),
                };
                let fullbright = match field(p, "fullbright")? {
                    WireValue::Null => None,
                    other => {
                        let f = wire_record(other)?;
                        Some((
                            wire_integer(field(f, "first")?)? as usize,
                            wire_integer(field(f, "last")?)? as usize,
                        ))
                    }
                };
                let transparency = match field(p, "transparency")? {
                    WireValue::Record(transparency) => {
                        let owned = WireValue::Record(transparency.clone());
                        let t = wire_record(&owned)?;
                        match field(t, "kind")? {
                            WireValue::Text(kind) if kind == "opaque" => {
                                PaletteTransparency::Opaque
                            }
                            WireValue::Text(kind) if kind == "index" => {
                                PaletteTransparency::Index {
                                    index: wire_integer(field(t, "index")?)? as usize,
                                }
                            }
                            WireValue::Text(kind) if kind == "q1-fence" => {
                                let index = wire_integer(field(t, "index")?);
                                if index? != 255 {
                                    return Err(err("Invalid palette transparency"));
                                }
                                PaletteTransparency::Q1Fence { index: 255 }
                            }
                            _ => return Err(err("Invalid palette transparency")),
                        }
                    }
                    _ => return Err(err("Invalid palette transparency")),
                };
                Ok(RenderImage::Indexed8 {
                    levels,
                    palette,
                    transparency,
                    fullbright,
                    translation,
                })
            }
            _ => Err(err("Invalid renderer image encoding")),
        }
    }

    /// `acknowledgment` in `render/worker-protocol.ts`. Keyed by
    /// reference pointer: decoder-issued ops are heap-stable for their
    /// whole lifetime (staged `Rc` pointee), matching TS object
    /// identity through moves.
    pub fn acknowledgment(&self, operation: &ImageResourceOperation) -> WireResult<u64> {
        match self
            .acknowledgments
            .get(&(operation as *const ImageResourceOperation as usize))
        {
            Some(token) => Ok(*token),
            None => Err(err("Renderer image operation has no acknowledgment")),
        }
    }

    /// `imageOperation` in `render/worker-protocol.ts`. Returns `Rc`
    /// identity so `acknowledgment` can key on the same object.
    pub fn image_operation(&mut self, value: &WireValue) -> WireResult<Rc<ImageResourceOperation>> {
        let p = wire_record(value)?;
        let token = wire_integer(field(p, "acknowledgment")?);
        let operation = Rc::new(self.decode_image_operation(p)?);
        let token = token?;
        self.acknowledgments
            .insert(Rc::as_ptr(&operation) as usize, token);
        Ok(operation)
    }

    fn decode_image_operation(
        &mut self,
        p: &[(String, WireValue)],
    ) -> WireResult<ImageResourceOperation> {
        match field(p, "kind")? {
            WireValue::Text(kind) if kind == "texture-mode" => {
                Ok(ImageResourceOperation::TextureMode {
                    filter: wire_filter(field(p, "filter")?)?,
                })
            }
            WireValue::Text(kind) if kind == "release-image" => {
                let image = self.image(field(p, "image")?)?;
                self.images.remove(&image.ordinal);
                Ok(ImageResourceOperation::ReleaseImage { image })
            }
            WireValue::Text(kind) if kind == "update-image" => {
                let image = self.image(field(p, "image")?)?;
                let level = wire_integer(field(p, "level")?)? as usize;
                let content_val = field(p, "content")?;
                let content = if let Ok(rec) = wire_record(content_val) {
                    if let (Ok(xv), Ok(yv)) = (field(rec, "x"), field(rec, "y")) {
                        let x = wire_integer(xv)? as usize;
                        let y = wire_integer(yv)? as usize;
                        let width = wire_integer(field(rec, "width")?)? as usize;
                        let height = wire_integer(field(rec, "height")?)? as usize;
                        let WireValue::U8(pixels) = field(rec, "pixels")? else {
                            return Err(err("Invalid sub-rect pixel payload"));
                        };
                        ImageContentLevel::PixelsSubRect {
                            x,
                            y,
                            width,
                            height,
                            pixels: pixels.clone(),
                        }
                    } else {
                        match self.level(content_val)? {
                            DecodedLevel::Pixels(pixels) => ImageContentLevel::Pixels(pixels),
                            DecodedLevel::Depth(depth) => ImageContentLevel::Depth(depth),
                        }
                    }
                } else {
                    match self.level(content_val)? {
                        DecodedLevel::Pixels(pixels) => ImageContentLevel::Pixels(pixels),
                        DecodedLevel::Depth(depth) => ImageContentLevel::Depth(depth),
                    }
                };
                Ok(ImageResourceOperation::UpdateImage {
                    image,
                    level,
                    content,
                })
            }
            WireValue::Text(kind) if kind == "create-image" => {
                let sampling = wire_record(field(p, "sampling")?)?;
                let sampling = TextureSampling {
                    wrap_repeat: match choice_str(field(sampling, "wrap")?, &["repeat", "clamp"])? {
                        "repeat" => true,
                        "clamp" => false,
                        _ => return Err(err("Invalid renderer wire variant")),
                    },
                    filter: wire_filter(field(sampling, "filter")?)?,
                };
                Ok(ImageResourceOperation::CreateImage {
                    image: self.image(field(p, "image")?)?,
                    content: self.content(field(p, "content")?)?,
                    sampling,
                })
            }
            _ => Err(err("Invalid renderer resource operation")),
        }
    }

    fn atlas(&mut self, value: &WireValue) -> WireResult<Q2ShadowAtlas> {
        let p = wire_record(value)?;
        Ok(Q2ShadowAtlas {
            id: self.staged_image(field(p, "image")?)?.ordinal,
            texel_size: wire_number(field(p, "texelSize")?)?,
            near_plane: wire_number(field(p, "nearPlane")?)?,
        })
    }

    fn lighting(&mut self, value: &WireValue) -> WireResult<BatchLighting> {
        let p = wire_record(value)?;
        match field(p, "kind")? {
            WireValue::Text(kind) if kind == "vertex" => Ok(BatchLighting::Vertex),
            WireValue::Text(kind) if kind == "vertex-overbright" => {
                Ok(BatchLighting::VertexOverbright {
                    scale: wire_number(field(p, "scale")?)?,
                })
            }
            WireValue::Text(kind) if kind == "q2-model-shadow" => {
                let world_positions = wire_list(field(p, "worldPositions")?)?;
                let world_positions = world_positions
                    .iter()
                    .map(wire_vec3)
                    .collect::<Result<Vec<_>, _>>()?;
                let atlas = self.atlas(field(p, "atlas")?)?;
                let lights = wire_list(field(p, "lights")?)?;
                let mut decoded = Vec::new();
                for item in lights {
                    let l = wire_record(item)?;
                    decoded.push(Q2ModelShadowLight {
                        origin: wire_vec3(field(l, "origin")?)?,
                        radius: wire_number(field(l, "radius")?)?,
                        fraction: wire_vec3(field(l, "fraction")?)?,
                        shadow: wire_shadow(field(l, "shadow")?)?,
                    });
                }
                Ok(BatchLighting::Q2ModelShadow {
                    world_positions,
                    lights: Rc::new(decoded),
                    shade_scale: wire_number(field(p, "shadeScale")?)?,
                    atlas: Rc::new(atlas),
                })
            }
            WireValue::Text(kind) if kind == "q2-world" => {
                let world_positions = wire_list(field(p, "worldPositions")?)?;
                let world_positions = world_positions
                    .iter()
                    .map(wire_vec3)
                    .collect::<Result<Vec<_>, _>>()?;
                let normals = wire_list(field(p, "normals")?)?;
                let normals = normals
                    .iter()
                    .map(wire_vec3)
                    .collect::<Result<Vec<_>, _>>()?;
                let atlas = match field(p, "atlas")? {
                    WireValue::Null => None,
                    other => Some(Rc::new(self.atlas(other)?)),
                };
                let lights = wire_list(field(p, "lights")?)?;
                let pass_value = field(p, "pass")?;
                let mut decoded = Vec::new();
                for item in lights {
                    let (light, fraction) = wire_light_with_fraction(item)?;
                    // `light()` never reads `fraction`; only the model
                    // pass adds `fraction: vec3(...)` on top.
                    let fraction = if matches!(pass_value, WireValue::Text(kind) if kind == "model")
                    {
                        Some(fraction.ok_or_else(|| err("Invalid renderer wire record"))?)
                    } else {
                        None
                    };
                    decoded.push(Q2FragmentLight { fraction, ..light });
                }
                if matches!(pass_value, WireValue::Text(kind) if kind == "model") {
                    let shade_scale = match field(p, "shadeScale")? {
                        WireValue::Null => None,
                        other => Some(wire_number(other)?),
                    };
                    Ok(BatchLighting::Q2World {
                        pass: Q2WorldPass::Model,
                        atlas,
                        lights: Rc::new(decoded),
                        world_positions,
                        normals,
                        shade_scale,
                    })
                } else {
                    let pass = match choice_str(
                        pass_value,
                        &["lightmap", "texture", "material-lightmap"],
                    )? {
                        "lightmap" => Q2WorldPass::Lightmap,
                        "texture" => Q2WorldPass::Texture,
                        "material-lightmap" => Q2WorldPass::MaterialLightmap,
                        _ => return Err(err("Invalid renderer wire variant")),
                    };
                    Ok(BatchLighting::Q2World {
                        pass,
                        atlas,
                        lights: Rc::new(decoded),
                        world_positions,
                        normals,
                        shade_scale: None,
                    })
                }
            }
            _ => Err(err("Invalid batch lighting")),
        }
    }

    /// `batch` in `render/worker-protocol.ts`.
    pub fn batch(&mut self, value: &WireValue) -> WireResult<DrawBatch> {
        let p = wire_record(value)?;
        let primitive = match field(p, "primitive")? {
            WireValue::Text(kind) if kind == "lines" => crate::submissions::BatchPrimitive::Lines {
                line_width: Some(wire_number(field(p, "lineWidth")?)?),
            },
            WireValue::Text(kind) if kind == "triangles" => {
                crate::submissions::BatchPrimitive::Triangles
            }
            _ => return Err(err("Invalid renderer wire variant")),
        };
        let indices = wire_list(field(p, "indices")?)?;
        let indices = indices
            .iter()
            .map(|item| wire_integer(item).map(|value| value as u32))
            .collect::<Result<Vec<_>, _>>()?;
        let texture = self.binding(field(p, "texture")?)?;
        let state = wire_state(field(p, "state")?)?;
        let lighting = self.lighting(field(p, "lighting")?)?;
        let space = match opt_field(p, "space") {
            None => crate::submissions::BatchSpace::Clip,
            Some(value) => match choice_str(value, &["clip", "world"])? {
                "clip" => crate::submissions::BatchSpace::Clip,
                "world" => crate::submissions::BatchSpace::World,
                _ => return Err(err("Invalid renderer wire variant")),
            },
        };
        let fog = opt_field(p, "fog").map(wire_fog).transpose()?;
        let texture_effect = match opt_field(p, "textureEffect") {
            None => None,
            Some(value) => {
                choice_str(value, &["luminance-alpha"])?;
                Some(())
            }
        };
        let texturing = match field(p, "texturing")? {
            WireValue::Text(kind) if kind == "single" => {
                let vertices = wire_list(field(p, "vertices")?)?;
                let vertices = vertices
                    .iter()
                    .map(wire_vertex)
                    .collect::<Result<Vec<_>, _>>()?;
                crate::submissions::BatchTexturing::Single { vertices }
            }
            WireValue::Text(kind) if kind == "pair" => {
                let vertices = wire_list(field(p, "vertices")?)?;
                let mut decoded = Vec::new();
                for item in vertices {
                    let base = wire_vertex(item)?;
                    let record = wire_record(item)?;
                    decoded.push(crate::submissions::MultitextureVertex {
                        base,
                        tex_coord2: wire_vec2(field(record, "texCoord2")?)?,
                    });
                }
                let second = wire_record(field(p, "secondTexture")?)?;
                let environment = match choice_str(
                    field(second, "environment")?,
                    &["modulate", "add", "replace"],
                )? {
                    "modulate" => crate::submissions::BlendEnvironment::Modulate,
                    "add" => crate::submissions::BlendEnvironment::Add,
                    "replace" => crate::submissions::BlendEnvironment::Replace,
                    _ => return Err(err("Invalid renderer wire variant")),
                };
                crate::submissions::BatchTexturing::Pair {
                    vertices: decoded,
                    second: TextureBundle {
                        binding: Rc::new(self.binding(field(second, "binding")?)?),
                        environment,
                    },
                }
            }
            _ => return Err(err("Invalid renderer texturing")),
        };
        Ok(DrawBatch {
            fog,
            texture_effect,
            space,
            primitive: Rc::new(primitive),
            indices,
            texture: Rc::new(texture),
            state,
            lighting,
            texturing,
        })
    }

    /// `operation` in `render/worker-protocol.ts`.
    pub fn operation(&mut self, value: &WireValue) -> WireResult<ExecutionOperation> {
        let p = wire_record(value)?;
        match field(p, "kind")? {
            WireValue::Text(kind) if kind == "draw" => {
                let batches = wire_list(field(p, "batches")?)?;
                let mut decoded = Vec::new();
                for item in batches {
                    decoded.push(self.batch(item)?);
                }
                Ok(RenderOperation::Draw { batches: decoded })
            }
            WireValue::Text(kind) if kind == "object-opacity" => {
                let batches = wire_list(field(p, "batches")?)?;
                let mut decoded = Vec::new();
                for item in batches {
                    decoded.push(self.batch(item)?);
                }
                Ok(RenderOperation::ObjectOpacity {
                    opacity: wire_number(field(p, "opacity")?)?,
                    batches: decoded,
                })
            }
            WireValue::Text(kind) if kind == "disable-portal-clip" => {
                Ok(RenderOperation::DisablePortalClip)
            }
            WireValue::Text(kind) if kind == "depth-range" => {
                let range = wire_pair(field(p, "range")?)?;
                Ok(RenderOperation::DepthRange {
                    range: [range.0, range.1],
                })
            }
            WireValue::Text(kind) if kind == "cull" => Ok(RenderOperation::Cull {
                cull: wire_cull(field(p, "cull")?)?,
            }),
            WireValue::Text(kind) if kind == "polygon-offset" => {
                Ok(RenderOperation::PolygonOffset {
                    value: wire_offset(field(p, "value")?)?,
                })
            }
            WireValue::Text(kind) if kind == "depth-atlas" => {
                let image = self.staged_image(field(p, "image")?)?;
                let passes = wire_list(field(p, "passes")?)?;
                let mut decoded = Vec::new();
                for item in passes {
                    decoded.push(self.depth_pass(item)?);
                }
                Ok(RenderOperation::DepthAtlas {
                    image,
                    passes: decoded,
                })
            }
            WireValue::Text(kind) if kind == "sky-side" => {
                let image = self.staged_image(field(p, "image")?)?;
                let color = wire_vec4(field(p, "color")?)?;
                let strips = wire_list(field(p, "strips")?)?;
                let mut decoded = Vec::new();
                for strip in strips {
                    let strip = wire_list(strip)?;
                    let mut decoded_strip = Vec::new();
                    for vertex in strip {
                        let v = wire_record(vertex)?;
                        decoded_strip.push(SkyStripVertex {
                            position: wire_vec4(field(v, "position")?)?,
                            tex_coord: wire_vec2(field(v, "texCoord")?)?,
                        });
                    }
                    decoded.push(decoded_strip);
                }
                Ok(RenderOperation::SkySide {
                    image,
                    color,
                    strips: decoded,
                })
            }
            WireValue::Text(kind) if kind == "shadow-volume" => {
                let white_image = self.staged_image(field(p, "whiteImage")?)?;
                let positions = wire_list(field(p, "positions")?)?;
                let positions = positions
                    .iter()
                    .map(wire_vec4)
                    .collect::<Result<Vec<_>, _>>()?;
                let indices = wire_list(field(p, "indices")?)?;
                let indices = indices
                    .iter()
                    .map(|item| wire_integer(item).map(|value| value as u32))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(RenderOperation::ShadowVolume(ShadowVolume {
                    positions,
                    indices,
                    mirror: wire_boolean(field(p, "mirror")?)?,
                    white_image,
                }))
            }
            WireValue::Text(kind) if kind == "shadow-finish" => {
                let white_image = self.staged_image(field(p, "whiteImage")?)?;
                let positions = wire_list(field(p, "positions")?)?;
                if positions.len() != 4 {
                    return Err(err("Invalid shadow finish quad"));
                }
                let mut decoded = [Vec4::default(); 4];
                for (index, item) in positions.iter().enumerate() {
                    decoded[index] = wire_vec4(item)?;
                }
                Ok(RenderOperation::ShadowFinish {
                    positions: decoded,
                    white_image,
                })
            }
            WireValue::Text(kind) if kind == "q2-fog" => {
                let camera = wire_camera(field(p, "camera")?)?;
                let far_depth = wire_number(field(p, "farDepth")?)?;
                let sky_drawn = wire_boolean(field(p, "skyDrawn")?)?;
                let fog = wire_record(field(p, "fog")?)?;
                match field(fog, "kind")? {
                    WireValue::Text(kind) if kind == "q2" => {}
                    _ => return Err(err("Invalid Q2 fog kind")),
                }
                let height = wire_record(field(fog, "height")?)?;
                let start = wire_record(field(height, "start")?)?;
                let end = wire_record(field(height, "end")?)?;
                Ok(RenderOperation::Q2Fog {
                    camera,
                    fog: SceneQ2Fog {
                        color: wire_vec3(field(fog, "color")?)?,
                        density: wire_number(field(fog, "density")?)?,
                        sky_factor: wire_number(field(fog, "skyFactor")?)?,
                        height_start_color: wire_vec3(field(start, "color")?)?,
                        height_start_distance: wire_number(field(start, "distance")?)?,
                        height_end_color: wire_vec3(field(end, "color")?)?,
                        height_end_distance: wire_number(field(end, "distance")?)?,
                        height_density: wire_number(field(height, "density")?)?,
                        falloff: wire_number(field(height, "falloff")?)?,
                    },
                    far_depth,
                    sky_drawn,
                })
            }
            _ => Err(err("Invalid renderer operation")),
        }
    }

    fn depth_pass(&mut self, value: &WireValue) -> WireResult<DepthAtlasPass> {
        let p = wire_record(value)?;
        let viewport = wire_rect(field(p, "viewport")?)?;
        let clear_depth = match field(p, "clearDepth")? {
            WireValue::Null => None,
            other => Some(wire_number(other)?),
        };
        let draws = wire_list(field(p, "draws")?)?;
        let mut decoded = Vec::new();
        for item in draws {
            let d = wire_record(item)?;
            let positions = match field(d, "positions")? {
                WireValue::F64(data) => data.clone(),
                _ => return Err(err("Invalid depth atlas positions")),
            };
            let indices = wire_list(field(d, "indices")?)?;
            let indices = indices
                .iter()
                .map(|entry| wire_integer(entry).map(|value| value as u32))
                .collect::<Result<Vec<_>, _>>()?;
            decoded.push(DepthAtlasDraw {
                positions,
                indices,
                cull: wire_cull(field(d, "cull")?)?,
                polygon_offset: wire_offset(field(d, "polygonOffset")?)?,
            });
        }
        Ok(DepthAtlasPass {
            viewport,
            clear_depth,
            draws: decoded,
        })
    }

    /// `viewState` in `render/worker-protocol.ts`.
    pub fn view_state(&mut self, value: &WireValue) -> WireResult<RenderViewState> {
        let p = wire_record(value)?;
        let viewport = wire_rect(field(p, "viewport")?)?;
        let clip_plane = match field(p, "clipPlane")? {
            WireValue::Null => None,
            other => Some(wire_vec4(other)?),
        };
        let clear = field(p, "clear")?;
        let (clear_depth, clear_color, clear_stencil) = match clear {
            WireValue::Null => (None, None, false),
            _ => {
                let c = wire_record(clear)?;
                let depth = wire_number(field(c, "depth")?)?;
                let color = match field(c, "color")? {
                    WireValue::Null => None,
                    other => Some(wire_vec4(other)?),
                };
                let stencil = wire_boolean(field(c, "stencil")?)?;
                (Some(depth), color, stencil)
            }
        };
        let view_projection = match opt_field(p, "viewProjection") {
            None => None,
            Some(matrix) => Some(wire_matrix(matrix)?),
        };
        Ok(RenderViewState {
            viewport,
            clear_depth,
            clear_color,
            clear_stencil,
            clip_plane,
            view_projection,
        })
    }

    /// `command` in `render/worker-protocol.ts`. TS decodes view leaves
    /// lazily; Rust staging decodes eagerly via `view_state`.
    pub fn command(&mut self, value: &WireValue) -> WireResult<ExecutionCommand> {
        let p = wire_record(value)?;
        match field(p, "kind")? {
            WireValue::Text(kind) if kind == "draw-buffer" => {
                let buffer = match choice_str(
                    field(p, "buffer")?,
                    &["front", "back", "back-left", "back-right"],
                )? {
                    "front" => RendererDrawBuffer::Front,
                    "back" => RendererDrawBuffer::Back,
                    "back-left" => RendererDrawBuffer::BackLeft,
                    "back-right" => RendererDrawBuffer::BackRight,
                    _ => return Err(err("Invalid renderer wire variant")),
                };
                Ok(ExecutionCommand::DrawBuffer {
                    buffer,
                    clear: wire_boolean(field(p, "clear")?)?,
                })
            }
            WireValue::Text(kind) if kind == "set-color" => Ok(ExecutionCommand::SetColor {
                color: wire_vec4(field(p, "color")?)?,
            }),
            WireValue::Text(kind) if kind == "image-resource" => {
                Ok(ExecutionCommand::ImageResource {
                    operation: self.image_operation(field(p, "operation")?)?,
                })
            }
            WireValue::Text(kind) if kind == "stretch-pic" => {
                let uv = wire_record(field(p, "uv")?)?;
                Ok(ExecutionCommand::StretchPic {
                    rect: wire_rect(field(p, "rect")?)?,
                    uv: (
                        wire_number(field(uv, "s1")?)?,
                        wire_number(field(uv, "t1")?)?,
                        wire_number(field(uv, "s2")?)?,
                        wire_number(field(uv, "t2")?)?,
                    ),
                    image: self.staged_image(field(p, "image")?)?,
                })
            }
            WireValue::Text(kind) if kind == "swap-buffers" => {
                let captures = wire_list(field(p, "captures")?)?;
                let captures = captures
                    .iter()
                    .map(wire_integer)
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(ExecutionCommand::SwapBuffers { captures })
            }
            WireValue::Text(kind) if kind == "view" => {
                let view = wire_record(field(p, "view")?)?;
                let state = self.view_state(&WireValue::Record(view.to_vec()))?;
                let mut before_view = Vec::new();
                for item in wire_list(field(view, "beforeView")?)? {
                    before_view.push(self.operation(item)?);
                }
                let mut operations = Vec::new();
                for item in wire_list(field(view, "operations")?)? {
                    operations.push(self.operation(item)?);
                }
                Ok(ExecutionCommand::View {
                    view: ExecutionView {
                        state,
                        before_view,
                        operations,
                    },
                })
            }
            _ => Err(err("Invalid renderer command")),
        }
    }
}
