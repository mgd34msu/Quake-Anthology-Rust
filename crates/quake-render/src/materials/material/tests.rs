// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use std::collections::HashMap;

mod material_goldens;
pub mod parser_goldens;
mod parser_tests;
pub mod reg_goldens;
mod reg_tests;
use material_goldens::OBS;

fn js_num(value: f64) -> String {
    // JS `JSON.stringify`: shortest round-trip decimal in plain form
    // below 1e21 and at/above 1e-6, exponential otherwise. Candidates
    // are generated with round-half-even precision formatting so the
    // closest decimal wins, matching the JS shortest-repr choice.
    if value.is_infinite() {
        return if value > 0.0 {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        };
    }
    if value.is_nan() {
        return "null".to_string();
    }
    if value == 0.0 {
        return "0".to_string();
    }
    let mut digits = String::new();
    let mut exponent = 0i32;
    let mut found = false;
    for precision in 0..=16usize {
        let candidate = format!("{:.*e}", precision, value);
        if candidate.parse::<f64>().map(|parsed| parsed.to_bits()) == Ok(value.to_bits()) {
            let (mant, exp) = candidate.split_once('e').expect("exponent form");
            exponent = exp.parse::<i32>().expect("exponent value");
            digits = mant.replace(['-', '.'], "");
            found = true;
            break;
        }
    }
    assert!(found, "round-trip candidate found for {value:?}");
    debug_assert!(!digits.is_empty());
    let sign = if value < 0.0 { "-" } else { "" };
    let absolute = value.abs();
    if (1e-6..1e21).contains(&absolute) {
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
        format!("{sign}{body}")
    } else {
        let mantissa = if digits.len() > 1 {
            format!("{}.{}", &digits[..1], &digits[1..])
        } else {
            digits.clone()
        };
        format!("{sign}{mantissa}e{exponent:+}")
    }
}

fn v2(x: f64, y: f64) -> Vec2f64 {
    Vec2f64 { x, y }
}

fn v3(x: f64, y: f64, z: f64) -> Vec3f64 {
    Vec3f64 { x, y, z }
}

fn wave(kind: WaveKind, base: f64, amplitude: f64, phase: f64, frequency: f64) -> Waveform {
    Waveform {
        kind,
        base,
        amplitude,
        phase,
        frequency,
    }
}

fn base_stage() -> ShaderStage {
    ShaderStage {
        map: ShaderMap::WhiteImage,
        blend: (BlendFactor::One, BlendFactor::Zero),
        depth_func: DepthTest::LessEqual,
        depth_write: true,
        alpha_func: AlphaTest::None,
        detail: false,
        rgb_gen: ColorGenerator::Identity,
        alpha_gen: AlphaGenerator::Identity,
        tc_gen: TexCoordGenerator::Texture,
        tc_mods: Vec::new(),
    }
}

#[test]
fn goldens_match() {
    let mut observed: HashMap<String, String> = HashMap::new();
    observed.insert(
        "strip".to_string(),
        [
            strip_shader_extension("a/b.texture"),
            strip_shader_extension("noext"),
            strip_shader_extension("x.y.z"),
            strip_shader_extension("a\0b"),
        ]
        .iter()
        .map(|value| format!("\"{value}\""))
        .collect::<Vec<_>>()
        .join(","),
    );
    observed.insert(
        "norm".to_string(),
        [
            normalize_shader_name("A/B.Texture"),
            normalize_shader_name("MiXeD.PCX"),
        ]
        .join(","),
    );
    observed.insert(
        "hash".to_string(),
        [
            shader_name_hash("some/shader", 1024),
            shader_name_hash("A\\B", 2048),
            shader_name_hash("", 1024),
        ]
        .iter()
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(","),
    );
    observed.insert(
        "same".to_string(),
        [
            same_shader_name("AbC", "aBc"),
            same_shader_name("a", "b"),
            same_shader_name("dir/name.x", "DIR/NAME"),
            same_shader_name("x\0y", "x\0z"),
        ]
        .iter()
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(","),
    );
    let uv = v2(0.25, 0.75);
    let position = v3(1.0, 2.0, 3.0);
    let normal = v3(0.0, 0.0, 1.0);
    for (key, kind, time) in [
        ("wave-sin-0", WaveKind::Sin, 0.0),
        ("wave-sin-0.25", WaveKind::Sin, 0.25),
        ("wave-sin-0.5", WaveKind::Sin, 0.5),
        ("wave-square-0", WaveKind::Square, 0.0),
        ("wave-square-0.5", WaveKind::Square, 0.5),
        ("wave-sawtooth-0.25", WaveKind::Sawtooth, 0.25),
        ("wave-inversesawtooth-0.25", WaveKind::InverseSawtooth, 0.25),
        ("wave-triangle-0", WaveKind::Triangle, 0.0),
        ("wave-triangle-0.25", WaveKind::Triangle, 0.25),
        ("wave-triangle-0.5", WaveKind::Triangle, 0.5),
        ("wave-triangle-0.75", WaveKind::Triangle, 0.75),
    ] {
        observed.insert(
            key.to_string(),
            js_num(evaluate_waveform(&wave(kind, 0.5, 0.25, 0.0, 1.0), time).expect("wave")),
        );
    }
    observed.insert(
        "wave-none".to_string(),
        evaluate_waveform(&wave(WaveKind::None, 0.5, 0.25, 0.0, 1.0), 0.0)
            .err()
            .expect("err"),
    );
    observed.insert(
        "wave-noise".to_string(),
        evaluate_waveform(&wave(WaveKind::Noise, 0.5, 0.25, 0.0, 1.0), 0.0)
            .err()
            .expect("err"),
    );
    let mut tc = |key: &str, stage: &ShaderStage, context: &TexCoordContext, time: f64| {
        observed.insert(
            key.to_string(),
            match evaluate_tex_coords(stage, uv, position, normal, time, context) {
                Ok(result) => format!("{{\"x\":{},\"y\":{}}}", js_num(result.x), js_num(result.y)),
                Err(error) => error,
            },
        );
    };
    tc(
        "tc-texture",
        &base_stage(),
        &TexCoordContext::default(),
        1.0,
    );
    tc(
        "tc-lightmap-missing",
        &ShaderStage {
            tc_gen: TexCoordGenerator::Lightmap,
            ..base_stage()
        },
        &TexCoordContext::default(),
        1.0,
    );
    tc(
        "tc-lightmap",
        &ShaderStage {
            tc_gen: TexCoordGenerator::Lightmap,
            ..base_stage()
        },
        &TexCoordContext {
            lightmap: Some(v2(0.125, 0.875)),
            ..Default::default()
        },
        1.0,
    );
    tc(
        "tc-vector",
        &ShaderStage {
            tc_gen: TexCoordGenerator::Vector {
                s: v3(1.0, 0.0, 0.0),
                t: v3(0.0, 1.0, 0.0),
            },
            ..base_stage()
        },
        &TexCoordContext::default(),
        1.0,
    );
    tc(
        "tc-env",
        &ShaderStage {
            tc_gen: TexCoordGenerator::Environment,
            ..base_stage()
        },
        &TexCoordContext {
            view_origin: Some(v3(1.0, 2.0, 10.0)),
            ..Default::default()
        },
        1.0,
    );
    tc(
        "tc-scale",
        &ShaderStage {
            tc_mods: vec![TexCoordModifier::Scale {
                amount: v2(2.0, 3.0),
            }],
            ..base_stage()
        },
        &TexCoordContext::default(),
        1.0,
    );
    tc(
        "tc-scroll",
        &ShaderStage {
            tc_mods: vec![TexCoordModifier::Scroll {
                amount: v2(0.5, -0.25),
            }],
            ..base_stage()
        },
        &TexCoordContext::default(),
        1.0,
    );
    tc(
        "tc-rotate",
        &ShaderStage {
            tc_mods: vec![TexCoordModifier::Rotate {
                degrees_per_second: 90.0,
            }],
            ..base_stage()
        },
        &TexCoordContext::default(),
        1.0,
    );
    tc(
        "tc-transform",
        &ShaderStage {
            tc_mods: vec![TexCoordModifier::Transform {
                m00: 2.0,
                m01: 0.0,
                m10: 0.0,
                m11: 3.0,
                translation: v2(0.1, 0.2),
            }],
            ..base_stage()
        },
        &TexCoordContext::default(),
        1.0,
    );
    tc(
        "tc-entitytranslate",
        &ShaderStage {
            tc_mods: vec![TexCoordModifier::EntityTranslate],
            ..base_stage()
        },
        &TexCoordContext::default(),
        1.0,
    );
    tc(
        "tc-entitytranslate-ok",
        &ShaderStage {
            tc_mods: vec![TexCoordModifier::EntityTranslate],
            ..base_stage()
        },
        &TexCoordContext {
            shader_tex_coord: Some(v2(0.5, 0.25)),
            ..Default::default()
        },
        0.5,
    );
    tc(
        "tc-stretch",
        &ShaderStage {
            tc_mods: vec![TexCoordModifier::Stretch {
                wave: wave(WaveKind::Sin, 0.5, 0.25, 0.0, 1.0),
            }],
            ..base_stage()
        },
        &TexCoordContext::default(),
        0.25,
    );
    tc(
        "tc-turb",
        &ShaderStage {
            tc_mods: vec![TexCoordModifier::Turb {
                wave: wave(WaveKind::Sin, 0.0, 0.1, 0.0, 1.0),
            }],
            ..base_stage()
        },
        &TexCoordContext::default(),
        1.0,
    );
    for (key, expected) in OBS {
        assert_eq!(
            observed.get(*key).expect("observed key"),
            *expected,
            "key {key}"
        );
    }
}

#[test]
fn stage_state_defaults() {
    let state = stage_state(&base_stage(), CullMode::Front);
    assert_eq!(state.blend_source, BlendFactor::One);
    assert_eq!(state.blend_destination, BlendFactor::Zero);
    assert_eq!(state.depth_test, DepthTest::LessEqual);
    assert_eq!(state.depth_range, [0.0, 1.0]);
    assert_eq!(state.polygon_offset, None);
}
