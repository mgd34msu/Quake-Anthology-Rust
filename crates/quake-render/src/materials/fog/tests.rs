// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

mod fog_goldens;
use fog_goldens::OBS;

fn fmt15(value: f64) -> String {
    // Number.prototype.toPrecision(15) plus NaN/Infinity spellings.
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
    let text = format!("{value:.14e}");
    let (mant, exp) = text.split_once('e').expect("scientific");
    let exponent: i32 = exp.parse().expect("exponent");
    let negative = mant.starts_with('-');
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let point = exponent + 1;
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

fn vec2(v: Vec2f64) -> String {
    [v.x, v.y]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn vec3(v: Vec3f64) -> String {
    [v.x, v.y, v.z]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn vec4(v: Vec4f64) -> String {
    [v.x, v.y, v.z, v.w]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn err<T, F: FnOnce() -> T>(f: F) -> String {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(_) => "ok".to_string(),
        Err(payload) => {
            let message = if let Some(text) = payload.downcast_ref::<&str>() {
                text.to_string()
            } else if let Some(text) = payload.downcast_ref::<String>() {
                text.clone()
            } else {
                "unknown panic".to_string()
            };
            format!(
                "RangeError:{}",
                message.trim().split('\n').next().unwrap_or("")
            )
        }
    }
}

fn err_as<T, F: FnOnce() -> T>(f: F, kind: &str) -> String {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(_) => "ok".to_string(),
        Err(payload) => {
            let message = if let Some(text) = payload.downcast_ref::<&str>() {
                text.to_string()
            } else if let Some(text) = payload.downcast_ref::<String>() {
                text.clone()
            } else {
                "unknown panic".to_string()
            };
            format!("{kind}:{}", message.trim().split('\n').next().unwrap_or(""))
        }
    }
}

fn plane(nx: f64, ny: f64, nz: f64, d: f64) -> FogPlane {
    FogPlane {
        normal: Vec3f64 {
            x: nx,
            y: ny,
            z: nz,
        },
        distance: d,
    }
}

fn test_map() -> FogBrushMap {
    let planes = vec![
        plane(-1.0, 0.0, 0.0, 10.0),
        plane(1.0, 0.0, 0.0, 20.0),
        plane(0.0, -1.0, 0.0, 30.0),
        plane(0.0, 1.0, 0.0, 40.0),
        plane(0.0, 0.0, -1.0, 50.0),
        plane(0.0, 0.0, 1.0, 60.0),
        plane(0.6, 0.0, 0.8, 5.0),
    ];
    let brush_sides = (0..planes.len() as i64)
        .map(|plane| FogBrushSide { plane })
        .collect();
    FogBrushMap {
        fogs: vec![
            FogEntry {
                brush: 0,
                visible_side: 0,
            },
            FogEntry {
                brush: 0,
                visible_side: -1,
            },
        ],
        brushes: vec![FogBrush {
            first_side: 0,
            side_count: 6,
        }],
        brush_sides,
        planes,
    }
}

fn params() -> FogData {
    FogData {
        color: Vec3f64 {
            x: 0.5,
            y: 0.25,
            z: 0.75,
        },
        depth_for_opaque: 100.0,
    }
}

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    let map = test_map();
    let params = params();
    {
        let vol = prepare_fog_volume(&map, 0, &params, 2.0);
        got.push(format!(
            "vol|{}|{}|{}|{}|{}",
            vec3(vol.bounds_min),
            vec3(vol.bounds_max),
            match vol.surface {
                Some(s) => format!("{},{}", vec3(s.normal), fmt15(s.distance)),
                None => "null".to_string(),
            },
            vec4(vol.color),
            fmt15(vol.tc_scale)
        ));
    }
    {
        let vol2 = prepare_fog_volume(&map, 1, &params, 1.0);
        got.push(format!(
            "vol-nosurface|{}|{}",
            if vol2.surface.is_some() {
                "surface"
            } else {
                "null"
            },
            fmt15(vol2.tc_scale)
        ));
        got.push(format!(
            "vol-oob|{}",
            err(|| prepare_fog_volume(&map, 5, &params, 1.0))
        ));
        let short = FogBrushMap {
            fogs: vec![FogEntry {
                brush: 0,
                visible_side: 1,
            }],
            brushes: vec![FogBrush {
                first_side: 0,
                side_count: 5,
            }],
            brush_sides: map.brush_sides.clone(),
            planes: map.planes.clone(),
        };
        got.push(format!(
            "vol-short|{}",
            err_as(|| prepare_fog_volume(&short, 0, &params, 1.0), "Error")
        ));
    }
    {
        let vol = prepare_fog_volume(&map, 0, &params, 1.0);
        let coords = fog_coordinates(
            &vol,
            Vec3f64 {
                x: 10.0,
                y: 0.0,
                z: 0.0,
            },
            Vec3f64 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
        );
        got.push(format!(
            "coord-a|{}",
            vec2(coords(Vec3f64 {
                x: 5.0,
                y: 7.0,
                z: 9.0
            }))
        ));
        got.push(format!(
            "coord-far|{}",
            vec2(coords(Vec3f64 {
                x: 100.0,
                y: 100.0,
                z: 100.0
            }))
        ));
        let vol2 = prepare_fog_volume(&map, 1, &params, 1.0);
        let coords2 = fog_coordinates(
            &vol2,
            Vec3f64 {
                x: 10.0,
                y: 0.0,
                z: 0.0,
            },
            Vec3f64 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
        );
        got.push(format!(
            "coord-nosurface|{}",
            vec2(coords2(Vec3f64 {
                x: 5.0,
                y: 7.0,
                z: 9.0
            }))
        ));
    }
    for (s, t) in [
        (0.0, 0.0),
        (0.5, 0.5),
        (1.0, 1.0),
        (2.0, 0.5),
        (0.25, 1.0 / 32.0),
        (0.25, 2.0 / 32.0),
        (3.0, 31.0 / 32.0),
        (3.0, 0.99),
        (0.0, 1.0),
        (1.0 / 512.0, 1.0),
        (1.0, 1.0 / 16.0),
    ] {
        got.push(format!("factor-{s},{t}|{}", fmt15(fog_factor(s, t))));
    }
    {
        let tex = create_fog_texture(None);
        let sample = |x: usize, y: usize| {
            let o = (y * 256 + x) * 4;
            tex.pixels[o..o + 4]
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(",")
        };
        got.push(format!(
            "fogtex|{}x{}|{}|{}|{}|{}",
            tex.width,
            tex.height,
            sample(0, 0),
            sample(128, 16),
            sample(255, 31),
            sample(64, 8)
        ));
        got.push(format!(
            "fogtex-bad|{}",
            err(|| create_fog_texture(Some(vec![0u8; 10])))
        ));
    }
    for adjustment in [
        FogAdjustment::None,
        FogAdjustment::Rgb,
        FogAdjustment::Alpha,
        FogAdjustment::Rgba,
    ] {
        let name = match adjustment {
            FogAdjustment::None => "none",
            FogAdjustment::Rgb => "rgb",
            FogAdjustment::Alpha => "alpha",
            FogAdjustment::Rgba => "rgba",
        };
        got.push(format!(
            "atten-{name}|{}",
            vec4(attenuate_fog_color(
                Vec4f64 {
                    x: 0.5,
                    y: 0.5,
                    z: 0.5,
                    w: 0.5
                },
                adjustment,
                Vec2f64 { x: 0.75, y: 0.5 }
            ))
        ));
        got.push(format!(
            "atten2-{name}|{}",
            vec4(attenuate_fog_color(
                Vec4f64 {
                    x: 1.0,
                    y: 0.25,
                    z: 0.0,
                    w: 0.75
                },
                adjustment,
                Vec2f64 { x: 2.0, y: 1.0 }
            ))
        ));
    }
    {
        fn state_json(state: &RenderState) -> String {
            let blend = |f: BlendFactor| match f {
                BlendFactor::Zero => "zero",
                BlendFactor::One => "one",
                BlendFactor::SrcColor => "src-color",
                BlendFactor::OneMinusSrcColor => "one-minus-src-color",
                BlendFactor::DstColor => "dst-color",
                BlendFactor::OneMinusDstColor => "one-minus-dst-color",
                BlendFactor::SrcAlpha => "src-alpha",
                BlendFactor::OneMinusSrcAlpha => "one-minus-src-alpha",
                BlendFactor::DstAlpha => "dst-alpha",
                BlendFactor::OneMinusDstAlpha => "one-minus-dst-alpha",
                BlendFactor::SrcAlphaSaturate => "src-alpha-saturate",
            };
            let depth = |d: DepthTest| match d {
                DepthTest::LessEqual => "less-equal",
                DepthTest::Equal => "equal",
                DepthTest::Always => "always",
            };
            let alpha_test = match state.alpha_test {
                AlphaTest::None => "none",
                AlphaTest::Gt0 => "gt0",
                AlphaTest::Lt128 => "lt128",
                AlphaTest::Ge128 => "ge128",
            };
            let cull = match state.cull {
                CullMode::None => "none",
                CullMode::Back => "back",
                CullMode::Front => "front",
            };
            format!(
                "{{\"blend\":{{\"source\":\"{}\",\"destination\":\"{}\"}},\"depthTest\":\"{}\",\"depthWrite\":{},\"alphaTest\":\"{}\",\"cull\":\"{}\",\"depthRange\":[0,1],\"polygonOffset\":null}}",
                blend(state.blend_source),
                blend(state.blend_destination),
                depth(state.depth_test),
                state.depth_write,
                alpha_test,
                cull,
            )
        }
        got.push(format!(
            "pass-equal|{}",
            state_json(&fog_pass_state(FogPass::Equal, CullMode::Back))
        ));
        got.push(format!(
            "pass-lessequal|{}",
            state_json(&fog_pass_state(FogPass::LessEqual, CullMode::Front))
        ));
    }
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}
