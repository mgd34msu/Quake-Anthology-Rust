// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::materials::material::{ShaderMap, SourceColorGenerator, WaveKind, Waveform};
use std::collections::HashMap;

mod color_goldens;
use color_goldens::OBS;

fn fmt15(value: f64) -> String {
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

fn stage(rgb_gen: ColorGenerator, alpha_gen: AlphaGenerator) -> ShaderStage {
    ShaderStage {
        map: ShaderMap::WhiteImage,
        blend: (
            crate::submissions::BlendFactor::One,
            crate::submissions::BlendFactor::Zero,
        ),
        depth_func: crate::submissions::DepthTest::LessEqual,
        depth_write: true,
        alpha_func: crate::submissions::AlphaTest::None,
        detail: false,
        rgb_gen,
        alpha_gen,
        tc_gen: crate::materials::material::TexCoordGenerator::Texture,
        tc_mods: Vec::new(),
    }
}

fn vertex(color: Vec4f64) -> MaterialVertex {
    MaterialVertex {
        position: Vec3f64 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        tex_coord: crate::vmath::Vec2f64 { x: 0.0, y: 0.0 },
        lightmap_coord: crate::vmath::Vec2f64 { x: 0.0, y: 0.0 },
        normal: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        color,
    }
}

fn stage_context<'a>(noise: &'a RendererNoise, identity_light: f64) -> StageColorContext<'a> {
    StageColorContext {
        time: 1.0,
        identity_light,
        entity_rgba: Vec4f64 {
            x: 10.0,
            y: 20.0,
            z: 30.0,
            w: 40.0,
        },
        lighting: None,
        view_origin: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 100.0,
        },
        local_view_origin: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 100.0,
        },
        noise,
        previous_color: Vec4f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
    }
}

fn bytes(value: Vec4f64) -> String {
    [value.x, value.y, value.z, value.w]
        .iter()
        .map(|component| fmt15(*component))
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn goldens_match() {
    let mut observed: HashMap<String, String> = HashMap::new();
    let noise = RendererNoise::new();
    let color = Vec4f64 {
        x: 128.0,
        y: 64.0,
        z: 32.0,
        w: 200.0,
    };
    let triangle = vertex(color);
    observed.insert(
        "identity".to_string(),
        bytes(
            evaluate_stage_color(
                &stage(ColorGenerator::Identity, AlphaGenerator::Identity),
                &triangle,
                &stage_context(&noise, 1.0),
                false,
                None,
            )
            .expect("identity"),
        ),
    );
    observed.insert(
        "idl".to_string(),
        bytes(
            evaluate_stage_color(
                &stage(ColorGenerator::IdentityLighting, AlphaGenerator::Identity),
                &triangle,
                &stage_context(&noise, 0.5),
                false,
                None,
            )
            .expect("idl"),
        ),
    );
    observed.insert(
        "entity".to_string(),
        bytes(
            evaluate_stage_color(
                &stage(ColorGenerator::Entity, AlphaGenerator::Entity),
                &triangle,
                &stage_context(&noise, 1.0),
                false,
                None,
            )
            .expect("entity"),
        ),
    );
    observed.insert(
        "oneminusentity".to_string(),
        bytes(
            evaluate_stage_color(
                &stage(
                    ColorGenerator::OneMinusEntity,
                    AlphaGenerator::OneMinusEntity,
                ),
                &triangle,
                &stage_context(&noise, 1.0),
                false,
                None,
            )
            .expect("oneminusentity"),
        ),
    );
    observed.insert(
        "const".to_string(),
        bytes(
            evaluate_stage_color(
                &stage(
                    ColorGenerator::Const {
                        color: Vec3f64 {
                            x: 0.5,
                            y: 0.25,
                            z: 0.75,
                        },
                    },
                    AlphaGenerator::Const { alpha: 0.5 },
                ),
                &triangle,
                &stage_context(&noise, 1.0),
                false,
                None,
            )
            .expect("const"),
        ),
    );
    observed.insert(
        "vertex".to_string(),
        bytes(
            evaluate_stage_color(
                &stage(ColorGenerator::Vertex, AlphaGenerator::Identity),
                &triangle,
                &stage_context(&noise, 1.0),
                false,
                None,
            )
            .expect("vertex"),
        ),
    );
    observed.insert(
        "vertex-half".to_string(),
        bytes(
            evaluate_stage_color(
                &stage(ColorGenerator::Vertex, AlphaGenerator::Identity),
                &triangle,
                &stage_context(&noise, 0.5),
                false,
                None,
            )
            .expect("vertex-half"),
        ),
    );
    observed.insert(
        "exactvertex".to_string(),
        bytes(
            evaluate_stage_color(
                &stage(ColorGenerator::ExactVertex, AlphaGenerator::Vertex),
                &triangle,
                &stage_context(&noise, 1.0),
                false,
                None,
            )
            .expect("exactvertex"),
        ),
    );
    observed.insert(
        "oneminusvertex".to_string(),
        bytes(
            evaluate_stage_color(
                &stage(
                    ColorGenerator::OneMinusVertex,
                    AlphaGenerator::OneMinusVertex,
                ),
                &triangle,
                &stage_context(&noise, 0.5),
                false,
                None,
            )
            .expect("oneminusvertex"),
        ),
    );
    observed.insert(
        "wave".to_string(),
        bytes(
            evaluate_stage_color(
                &stage(
                    ColorGenerator::Wave {
                        wave: Waveform {
                            kind: WaveKind::Sin,
                            base: 0.5,
                            amplitude: 0.5,
                            phase: 0.0,
                            frequency: 2.0,
                        },
                    },
                    AlphaGenerator::Wave {
                        wave: Waveform {
                            kind: WaveKind::Square,
                            base: 1.0,
                            amplitude: 1.0,
                            phase: 0.0,
                            frequency: 1.0,
                        },
                    },
                ),
                &triangle,
                &stage_context(&noise, 1.0),
                false,
                None,
            )
            .expect("wave"),
        ),
    );
    observed.insert(
        "portal".to_string(),
        bytes(
            evaluate_stage_color(
                &stage(
                    ColorGenerator::Identity,
                    AlphaGenerator::Portal { range: 64.0 },
                ),
                &triangle,
                &stage_context(&noise, 1.0),
                false,
                None,
            )
            .expect("portal"),
        ),
    );
    {
        let lighting = EntityLighting {
            ambient_light: Vec3f64 {
                x: 10.0,
                y: 20.0,
                z: 30.0,
            },
            directed_light: Vec3f64 {
                x: 5.0,
                y: 6.0,
                z: 7.0,
            },
            light_dir: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            ambient_light_int: 0xff20140a,
        };
        let mut context = stage_context(&noise, 1.0);
        context.lighting = Some(lighting.clone());
        observed.insert(
            "diffuse".to_string(),
            bytes(
                evaluate_stage_color(
                    &stage(ColorGenerator::LightingDiffuse, AlphaGenerator::Identity),
                    &triangle,
                    &context,
                    false,
                    None,
                )
                .expect("diffuse"),
            ),
        );
        let facing = EntityLighting {
            light_dir: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: -1.0,
            },
            ..lighting
        };
        observed.insert("diffuse-back".to_string(), {
            let back = diffuse_color(
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
                &facing,
            );
            format!("{},{},{}", back.x as i64, back.y as i64, back.z as i64)
        });
        observed.insert(
            "specular".to_string(),
            specular_alpha(
                Vec3f64 {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 100.0,
                },
            )
            .to_string(),
        );
        observed.insert(
            "lighting-missing".to_string(),
            evaluate_stage_color(
                &stage(ColorGenerator::LightingDiffuse, AlphaGenerator::Identity),
                &triangle,
                &stage_context(&noise, 1.0),
                false,
                None,
            )
            .err()
            .expect("err"),
        );
    }
    observed.insert(
        "bad-rgb".to_string(),
        bytes(
            evaluate_stage_color(
                &stage(ColorGenerator::Identity, AlphaGenerator::Identity),
                &triangle,
                &stage_context(&noise, 0.75),
                false,
                Some(SourceColorGenerator::Bad),
            )
            .expect("bad-rgb"),
        ),
    );
    observed.insert(
        "skip-alpha".to_string(),
        bytes(
            evaluate_stage_color(
                &stage(
                    ColorGenerator::Identity,
                    AlphaGenerator::Const { alpha: 0.25 },
                ),
                &triangle,
                &stage_context(&noise, 1.0),
                true,
                None,
            )
            .expect("skip-alpha"),
        ),
    );
    observed.insert(
        "anim".to_string(),
        [
            animated_picture_index(0.5, 2.0, 4).expect("anim"),
            animated_picture_index(3.9, 1.0, 7).expect("anim"),
            animated_picture_index(-0.5, 4.0, 3).expect("anim"),
        ]
        .iter()
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(","),
    );
    observed.insert(
        "anim-err".to_string(),
        animated_picture_index(1.0, 1.0, 0).err().expect("err"),
    );
    for (key, expected) in OBS {
        assert_eq!(
            observed.get(*key).expect("observed key"),
            *expected,
            "key {key}"
        );
    }
}
