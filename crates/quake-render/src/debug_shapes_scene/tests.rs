// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::debug_shapes::DebugLine;
use crate::submissions::{
    BatchLighting, BatchPrimitive, BatchTexturing, DrawBatch, SceneCamera, TextureBinding,
};
use crate::vmath::Vec4f64 as V4;
use quake_contracts::math::{Axis, Vec3};

mod dbgscene_goldens;
use dbgscene_goldens::OBS;

fn fmt15(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value == f64::INFINITY {
        return "Infinity".to_string();
    }
    if value == f64::NEG_INFINITY {
        return "-Infinity".to_string();
    }
    if value == 0.0 {
        return "0.00000000000000".to_string();
    }
    let wide = format!("{value:.40e}");
    let (wmant, wexp) = wide.split_once('e').expect("scientific");
    let wexp: i32 = wexp.parse().expect("exponent");
    let negative = wmant.starts_with('-');
    let mut wdigits: Vec<u8> = wmant.bytes().filter(|b| b.is_ascii_digit()).collect();
    let mut exponent = wexp;
    if wdigits.len() > 15 && wdigits[15] >= b'5' {
        let mut i = 14usize;
        loop {
            if wdigits[i] == b'9' {
                wdigits[i] = b'0';
                if i == 0 {
                    wdigits.insert(0, b'1');
                    exponent += 1;
                    break;
                }
                i -= 1;
            } else {
                wdigits[i] += 1;
                break;
            }
        }
    }
    let digits: String = wdigits.iter().take(15).map(|b| *b as char).collect();
    let point = exponent + 1;
    let sci_exp = exponent;
    if sci_exp < -6 || sci_exp >= 15 {
        // JS toPrecision(15) switches to exponential notation outside
        // 1e-6 <= |x| < 1e15.
        let sign = if negative { "-" } else { "" };
        let frac = &digits[1..];
        let exp_sign = if sci_exp >= 0 { "+" } else { "-" };
        return format!("{sign}{}.{frac}e{exp_sign}{}", &digits[..1], sci_exp.abs());
    }
    let body = if point <= 0 {
        format!("0.{}{}", "0".repeat((-point) as usize), digits)
    } else if (point as usize) >= digits.len() {
        format!("{}{}", digits, "0".repeat(point as usize - digits.len()))
    } else {
        format!(
            "{}.{}",
            &digits[..point as usize],
            &digits[point as usize..]
        )
    };
    format!("{}{}", if negative { "-" } else { "" }, body)
}

fn vec2(v: &quake_contracts::math::Vec2) -> String {
    [f64::from(v.x), f64::from(v.y)]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn vec4(v: &quake_contracts::math::Vec4) -> String {
    [
        f64::from(v.x),
        f64::from(v.y),
        f64::from(v.z),
        f64::from(v.w),
    ]
    .iter()
    .map(|n| fmt15(*n))
    .collect::<Vec<_>>()
    .join(",")
}

const C: V4 = V4 {
    x: 0.5,
    y: 0.25,
    z: 0.75,
    w: 1.0,
};
const C2: V4 = V4 {
    x: 0.0,
    y: 0.0,
    z: 0.5,
    w: 1.0,
};

fn v3f(x: f64, y: f64, z: f64) -> Vec3f64 {
    Vec3f64 { x, y, z }
}

fn camera() -> SceneCamera {
    SceneCamera {
        origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        axis: Axis {
            forward: Vec3 {
                x: 0.0,
                y: 0.0,
                z: -1.0,
            },
            left: Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            up: Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        },
        projection: [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, -2.0, -1.0, 0.0, 0.0, 0.0, 0.0,
        ],
        viewport: crate::submissions::Rect {
            x: 0.0,
            y: 0.0,
            width: 640.0,
            height: 480.0,
        },
        clip: None,
    }
}

fn blend_str(f: crate::submissions::BlendFactor) -> &'static str {
    match f {
        crate::submissions::BlendFactor::Zero => "zero",
        crate::submissions::BlendFactor::One => "one",
        crate::submissions::BlendFactor::SrcColor => "src-color",
        crate::submissions::BlendFactor::OneMinusSrcColor => "one-minus-src-color",
        crate::submissions::BlendFactor::DstColor => "dst-color",
        crate::submissions::BlendFactor::OneMinusDstColor => "one-minus-dst-color",
        crate::submissions::BlendFactor::SrcAlpha => "src-alpha",
        crate::submissions::BlendFactor::OneMinusSrcAlpha => "one-minus-src-alpha",
        crate::submissions::BlendFactor::DstAlpha => "dst-alpha",
        crate::submissions::BlendFactor::OneMinusDstAlpha => "one-minus-dst-alpha",
        crate::submissions::BlendFactor::SrcAlphaSaturate => "src-alpha-saturate",
    }
}

fn depth_str(d: crate::submissions::DepthTest) -> &'static str {
    match d {
        crate::submissions::DepthTest::LessEqual => "less-equal",
        crate::submissions::DepthTest::Equal => "equal",
        crate::submissions::DepthTest::Always => "always",
    }
}

fn sum_batches(batches: &[DrawBatch]) -> String {
    batches
        .iter()
        .map(|b| {
            let (prim, line_width) = match &*b.primitive {
                BatchPrimitive::Triangles => ("triangles", "none".to_string()),
                BatchPrimitive::Lines { line_width } => {
                    ("lines", line_width.map(|w| w.to_string()).unwrap_or_else(|| "none".to_string()))
                }
            };
            let lighting = match &b.lighting {
                BatchLighting::Vertex => "vertex",
                BatchLighting::Q2World { .. } => "q2-world",
                BatchLighting::Q2ModelShadow { .. } => "q2-model-shadow",
            };
            let (texturing, verts) = match &b.texturing {
                BatchTexturing::Single { vertices } => (
                    "single",
                    vertices
                        .iter()
                        .map(|v| format!("{}/{}/{}", vec4(&v.position), vec2(&v.tex_coord), vec4(&v.color)))
                        .collect::<Vec<_>>()
                        .join(";"),
                ),
                BatchTexturing::Pair { vertices, .. } => (
                    "pair",
                    vertices
                        .iter()
                        .map(|v| format!("{}/{}/{}/{}", vec4(&v.base.position), vec2(&v.base.tex_coord), vec2(&v.tex_coord2), vec4(&v.base.color)))
                        .collect::<Vec<_>>()
                        .join(";"),
                ),
            };
            let ordinal = match &*b.texture {
                TextureBinding::BindImage { image } => image.ordinal,
                TextureBinding::RetainCurrentTexture => u32::MAX,
                TextureBinding::DynamicImage { .. } => u32::MAX - 1,
            };
            let state = &b.state;
            format!(
                "{prim}|{line_width}|{lighting}|{texturing}|{ordinal}|{}/{}/{}/{}/{}/{}/{}/none|idx:{}|verts:{verts}",
                blend_str(state.blend_source),
                blend_str(state.blend_destination),
                depth_str(state.depth_test),
                state.depth_write,
                if state.alpha_test == crate::submissions::AlphaTest::None { "none" } else { "other" },
                match state.cull {
                    crate::submissions::CullMode::None => "none",
                    crate::submissions::CullMode::Back => "back",
                    crate::submissions::CullMode::Front => "front",
                },
                state.depth_range.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(","),
                b.indices.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(","),
            )
        })
        .collect::<Vec<_>>()
        .join(" ;; ")
}

#[test]
fn goldens_match() {
    let white = crate::submissions::RendererImage { ordinal: 9 };
    let cam = camera();
    let l1 = DebugLine {
        start: v3f(0.0, 0.0, -10.0),
        end: v3f(0.0, 10.0, -10.0),
        color: C,
        depth_test: true,
    };
    let l2 = DebugLine {
        start: v3f(0.0, 20.0, -20.0),
        end: v3f(0.0, 30.0, -20.0),
        color: C2,
        depth_test: false,
    };
    let l3 = DebugLine {
        start: v3f(5.0, 5.0, -15.0),
        end: v3f(5.0, 6.0, -15.0),
        color: C,
        depth_test: true,
    };
    let mut got: Vec<String> = Vec::new();
    got.push(format!(
        "prep|{}",
        sum_batches(&prepare_debug_shapes(&[l1, l2, l3], &cam, white, 2.0).expect("prep"))
    ));
    got.push(format!(
        "prep-empty|{}",
        sum_batches(&prepare_debug_shapes(&[], &cam, white, 2.0).expect("empty"))
    ));
    got.push(format!(
        "prep-w3|{}",
        sum_batches(&prepare_debug_shapes(&[l1], &cam, white, 3.0).expect("w3"))
    ));
    let msg = match prepare_debug_shapes(&[l1], &cam, white, 0.0) {
        Ok(_) => "ok".to_string(),
        Err(message) => message,
    };
    got.push(format!("prep-bad|RangeError:{msg}"));
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}
