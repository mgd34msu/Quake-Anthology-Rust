// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

mod light_goldens;
use light_goldens::OBS;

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

fn js_num(value: f64) -> String {
    if value == value.trunc() && value.is_finite() && value.abs() < 1e21 {
        format!("{}", value as i64)
    } else {
        format!("{value:?}")
    }
}

fn sample_json(v: Vec4f64) -> String {
    format!(
        "{{\"x\":{},\"y\":{},\"z\":{},\"w\":{}}}",
        js_num(v.x),
        js_num(v.y),
        js_num(v.z),
        js_num(v.w)
    )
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

fn img(built: &BuiltLightmap) -> String {
    let encoding = match built.encoding {
        BuiltLightmapEncoding::Rgb => "rgb",
        BuiltLightmapEncoding::InvertedLuminance => "inverted-luminance",
        BuiltLightmapEncoding::InvertedAlpha => "inverted-alpha",
        BuiltLightmapEncoding::Q2Rgb => "q2-rgb",
        BuiltLightmapEncoding::Q2Mono => "q2-mono",
    };
    format!(
        "{}x{}|{encoding}|{}",
        built.image.width,
        built.image.height,
        built
            .image
            .pixels
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn classic() -> LightmapProjection {
    LightmapProjection::Classic {
        texture: TextureProjection {
            s: Vec4f64 {
                x: 1.5,
                y: 0.5,
                z: 0.25,
                w: 12.0,
            },
            t: Vec4f64 {
                x: -0.5,
                y: 2.0,
                z: 0.0,
                w: -4.0,
            },
        },
        texture_mins: Vec2f64 { x: 3.0, y: 5.0 },
    }
}

fn decoupled() -> LightmapProjection {
    LightmapProjection::Decoupled {
        mapping: DecoupledLightmap {
            width: 16.0,
            height: 8.0,
            lighting_offset: None,
            axes: [
                Vec3f64 {
                    x: 1.0,
                    y: 0.5,
                    z: -0.25,
                },
                Vec3f64 {
                    x: 0.25,
                    y: -1.0,
                    z: 0.5,
                },
            ],
            offset: Vec2f64 { x: 2.5, y: -1.5 },
        },
    }
}

fn face_lum() -> LightmapFace {
    LightmapFace {
        width: 2.0,
        height: 2.0,
        lighting: Some(BspLighting::Luminance8 {
            samples: vec![100, 60, 30, 90],
        }),
        offset: 0,
        styles: vec![0],
        plane: Plane {
            normal: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            distance: 0.0,
        },
        projection: classic(),
    }
}

fn face_rgb() -> LightmapFace {
    LightmapFace {
        width: 2.0,
        height: 2.0,
        lighting: Some(BspLighting::Rgb8 {
            samples: vec![10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120],
            source: Rgb8Source::Bsp,
        }),
        offset: 0,
        styles: vec![0],
        plane: Plane {
            normal: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            distance: 0.0,
        },
        projection: classic(),
    }
}

fn some_light() -> SurfaceDynamicLight {
    SurfaceDynamicLight {
        origin: Vec3f64 {
            x: 32.0,
            y: 0.0,
            z: 40.0,
        },
        radius: 100.0,
        minimum: 32.0,
        color: Vec3f64 {
            x: 1.0,
            y: 0.5,
            z: 0.25,
        },
    }
}

fn q2_styles() -> Vec<Q2LightStyle> {
    vec![
        Q2LightStyle {
            rgb: Vec3f64 {
                x: 1.5,
                y: 0.75,
                z: 0.25,
            },
            white: 2.0,
        },
        Q2LightStyle {
            rgb: Vec3f64 {
                x: 3.0,
                y: 3.0,
                z: 3.0,
            },
            white: 9.0,
        },
    ]
}

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    got.push(format!(
        "q1a|{},{},{}",
        q1_light_style("acmk", 0.15, 0),
        q1_light_style("acmk", 0.15, 1),
        q1_light_style("acmk", 0.15, 2)
    ));
    got.push(format!(
        "q1big|{},{}",
        q1_light_style("aak", 0.05, 0),
        q1_light_style("aak", 0.05, 2)
    ));
    got.push(format!("q1empty|{}", q1_light_style("", 123.5, 0)));
    got.push(format!("q1wrap|{}", q1_light_style("ab", -0.3, 2)));
    for ms in [0.0, 99.0, 100.0, 250.0, -50.0] {
        let st = q2_light_style("mk", ms);
        got.push(format!("q2-{ms}|{}|{}", vec3(st.rgb), fmt15(st.white)));
    }
    got.push(format!(
        "q2empty|{}",
        fmt15(q2_light_style("", 300.0).white)
    ));
    let position = Vec3f64 {
        x: 10.0,
        y: 20.0,
        z: 30.0,
    };
    got.push(format!(
        "coord-classic|{}",
        vec2(lightmap_coordinates(position, &classic()))
    ));
    got.push(format!(
        "coord-decoupled|{}",
        vec2(lightmap_coordinates(position, &decoupled()))
    ));
    got.push(format!(
        "atlas-coord|{}",
        vec2(lightmap_atlas_coordinates(
            position,
            &decoupled(),
            Vec2f64 { x: 10.0, y: 20.0 },
            64.0,
            32.0
        ))
    ));
    got.push(format!(
        "reach-yes|{}",
        dynamic_light_reaches_face(&face_lum(), &some_light())
    ));
    got.push(format!(
        "reach-no|{}",
        dynamic_light_reaches_face(
            &face_lum(),
            &SurfaceDynamicLight {
                origin: Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 32.0
                },
                radius: 40.0,
                ..some_light()
            }
        )
    ));
    {
        let styles = [10.0];
        let face = face_lum();
        got.push(format!(
            "q1-lum|{}",
            img(&build_q1_lightmap(&face, &styles, None, false, &[]))
        ));
        got.push(format!(
            "q1-lum-inv|{}",
            img(&build_q1_lightmap(
                &face,
                &styles,
                Some(BuiltLightmapEncoding::InvertedLuminance),
                false,
                &[]
            ))
        ));
        got.push(format!(
            "q1-lum-alpha|{}",
            img(&build_q1_lightmap(
                &face,
                &styles,
                Some(BuiltLightmapEncoding::InvertedAlpha),
                false,
                &[]
            ))
        ));
        got.push(format!(
            "q1-fullbright|{}",
            img(&build_q1_lightmap(&face, &[0.0], None, true, &[]))
        ));
        let mut nolight = face_lum();
        nolight.lighting = None;
        got.push(format!(
            "q1-nolight|{}",
            img(&build_q1_lightmap(&nolight, &styles, None, false, &[]))
        ));
        got.push(format!(
            "q1-rgb|{}",
            img(&build_q1_lightmap(&face_rgb(), &[16.0], None, false, &[]))
        ));
        let mut skip = face_lum();
        skip.styles = vec![0, 255, 0];
        got.push(format!(
            "q1-rs-skip|{}",
            img(&build_q1_lightmap(&skip, &styles, None, false, &[]))
        ));
        got.push(format!(
            "q1-dlight|{}",
            img(&build_q1_lightmap(
                &face,
                &styles,
                None,
                false,
                &[some_light()]
            ))
        ));
        got.push(format!(
            "q1-dlight-full|{}",
            img(&build_q1_lightmap(
                &face,
                &styles,
                None,
                true,
                &[some_light()]
            ))
        ));
    }
    {
        let styles = q2_styles();
        let face = face_lum();
        got.push(format!(
            "q2-lum|{}",
            img(&build_q2_lightmap(&face, &styles, 1.0, "0", &[]))
        ));
        let mut face8 = face_lum();
        face8.lighting = Some(BspLighting::Luminance8 {
            samples: vec![100, 60, 30, 90, 40, 50, 80, 70],
        });
        face8.styles = vec![0, 1];
        got.push(format!(
            "q2-lum-2style|{}",
            img(&build_q2_lightmap(&face8, &styles, 1.0, "0", &[]))
        ));
        got.push(format!(
            "q2-mod|{}",
            img(&build_q2_lightmap(&face, &styles, 2.0, "0", &[]))
        ));
        got.push(format!(
            "q2-rgb-overbright|{}",
            img(&build_q2_lightmap(&face_rgb(), &styles, 1.0, "0", &[]))
        ));
        for mono in ["L", "I", "A", "C"] {
            got.push(format!(
                "q2-mono-{mono}|{}",
                img(&build_q2_lightmap(&face, &styles, 1.0, mono, &[]))
            ));
        }
        let mut nolight = face_lum();
        nolight.lighting = None;
        got.push(format!(
            "q2-nolight|{}",
            img(&build_q2_lightmap(&nolight, &styles, 1.0, "0", &[]))
        ));
        got.push(format!(
            "q2-dlight|{}",
            img(&build_q2_lightmap(
                &face,
                &styles,
                1.0,
                "0",
                &[some_light()]
            ))
        ));
        let mut missing = face_lum();
        missing.styles = vec![7];
        got.push(format!(
            "q2-missing-style|{}",
            err(|| build_q2_lightmap(&missing, &styles, 1.0, "0", &[]))
        ));
        let mut bad = face_lum();
        bad.width = 0.0;
        got.push(format!(
            "face-bad|{}",
            err(|| build_q2_lightmap(&bad, &styles, 1.0, "0", &[]))
        ));
        let mut oor = face_lum();
        oor.offset = 2;
        got.push(format!(
            "face-oor|{}",
            err(|| build_q1_lightmap(&oor, &[10.0], None, false, &[]))
        ));
    }
    {
        let image = build_q2_lightmap(
            &face_rgb(),
            &[Q2LightStyle {
                rgb: Vec3f64 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                },
                white: 3.0,
            }],
            1.0,
            "0",
            &[],
        )
        .image;
        got.push(format!(
            "sample-nearest|{}",
            sample_lightmap(&image, Vec2f64 { x: 1.9, y: 0.2 }, false)
                .map(sample_json)
                .unwrap_or("null".to_string())
        ));
        got.push(format!(
            "sample-bilinear|{}",
            sample_lightmap(&image, Vec2f64 { x: 0.5, y: 0.5 }, true)
                .map(sample_json)
                .unwrap_or("null".to_string())
        ));
        got.push(format!(
            "sample-out|{}",
            sample_lightmap(&image, Vec2f64 { x: 2.0, y: 0.0 }, false)
                .map(|_| "sample")
                .unwrap_or("null")
        ));
        got.push(format!(
            "sample-neg|{}",
            sample_lightmap(&image, Vec2f64 { x: -0.1, y: 0.0 }, false)
                .map(|_| "sample")
                .unwrap_or("null")
        ));
    }
    {
        let mut atlas = LightmapAtlas::new(16.0, 16.0);
        let a = atlas.allocate(4.0, 4.0);
        let b = atlas.allocate(6.0, 3.0);
        let c = atlas.allocate(12.0, 12.0);
        let fmt = |v: Option<Vec2f64>| match v {
            Some(p) => format!("{{\"x\":{},\"y\":{}}}", p.x as i64, p.y as i64),
            None => "null".to_string(),
        };
        got.push(format!("atlas|[{},{},{}]", fmt(a), fmt(b), fmt(c)));
        atlas.clear();
        got.push(format!("atlas-clear|{}", fmt(atlas.allocate(16.0, 16.0))));
        got.push(format!("atlas-bad|{}", err(|| atlas.allocate(0.0, 2.0))));
        got.push(format!(
            "atlas-dims|{}",
            err(|| LightmapAtlas::new(0.0, 4.0))
        ));
    }
    {
        let built = build_q1_lightmap(
            &face_lum(),
            &[10.0],
            Some(BuiltLightmapEncoding::InvertedLuminance),
            false,
            &[],
        );
        let direct = direct_lightmap_pixels(&built);
        got.push(format!(
            "direct-inv|{}",
            direct
                .pixels
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ));
        let mono_built = build_q2_lightmap(
            &face_lum(),
            &[Q2LightStyle {
                rgb: Vec3f64 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                },
                white: 3.0,
            }],
            1.0,
            "L",
            &[],
        );
        got.push(format!(
            "direct-mono|{}",
            err_as(|| direct_lightmap_pixels(&mono_built), "Error")
        ));
    }
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}
