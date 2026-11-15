// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::materials::compile::compile_shader_script;
use crate::materials::material::{
    FinishedImagePlayback, FinishedStageBinding, FinishedStageImage, RegisteredImage,
    RegisteredShaderVideo, SourceImageRequest,
};
use crate::materials::material_finish::FogPass;
use crate::materials::material_iterator::MaterialIteratorProfile;
use crate::submissions::Q2WorldPass;
use std::rc::Rc;

mod eval_goldens;
use eval_goldens::OBS;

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

fn vec4(v: Vec4f64) -> String {
    [v.x, v.y, v.z, v.w]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn image(ordinal: u32) -> crate::submissions::RendererImage {
    crate::submissions::RendererImage { ordinal }
}

fn texture_ordinal(binding: &TextureBinding) -> u32 {
    match binding {
        TextureBinding::BindImage { image } => image.ordinal,
        TextureBinding::RetainCurrentTexture => u32::MAX,
        TextureBinding::DynamicImage { .. } => u32::MAX - 1,
    }
}

struct Host {
    next: std::cell::Cell<u32>,
}

impl crate::materials::material::ShaderRegistrationHost for Host {
    fn white_image(&self) -> RegisteredImage {
        RegisteredImage {
            frame: FinishedStageImage { ordinal: 1 },
            tmu: 0,
        }
    }
    fn default_image(&self) -> RegisteredImage {
        RegisteredImage {
            frame: FinishedStageImage { ordinal: 2 },
            tmu: 0,
        }
    }
    fn lightmap_image(&self) -> RegisteredImage {
        RegisteredImage {
            frame: FinishedStageImage { ordinal: 3 },
            tmu: 0,
        }
    }
    fn find_image(&mut self, _request: &SourceImageRequest) -> Option<RegisteredImage> {
        self.next.set(self.next.get() + 1);
        Some(RegisteredImage {
            frame: FinishedStageImage {
                ordinal: self.next.get() as u64,
            },
            tmu: 0,
        })
    }
    fn play_shader_cinematic(&mut self, _name: &str) -> Option<RegisteredShaderVideo> {
        None
    }
    fn apply_sun(&mut self, _sun: &crate::materials::material::RegisteredSun) {}
    fn initialize_sky_tex_coords(&mut self, _height: f64) {}
    fn print_warning(&mut self, _message: &str) {}
}

fn project(p: Vec3f64) -> Vec4f64 {
    Vec4f64 {
        x: p.x,
        y: p.y,
        z: p.z,
        w: 7.0,
    }
}

fn ids_axis() -> crate::materials::deform::Axis {
    crate::materials::deform::Axis {
        forward: Vec3f64 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        left: Vec3f64 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        up: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    }
}

fn vtx(x: f64, y: f64, z: f64, u: f64, v: f64, r: f64, g: f64, b: f64, a: f64) -> MaterialVertex {
    MaterialVertex {
        position: Vec3f64 { x, y, z },
        normal: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        tex_coord: Vec2f64 { x: u, y: v },
        lightmap_coord: Vec2f64 { x: 0.25, y: 0.75 },
        color: Vec4f64 {
            x: r,
            y: g,
            z: b,
            w: a,
        },
    }
}

fn geom() -> MaterialGeometry {
    MaterialGeometry {
        vertices: vec![
            vtx(1.0, 2.0, 3.0, 10.0, 20.0, 100.0, 150.0, 200.0, 255.0),
            vtx(4.0, 5.0, 6.0, 30.0, 40.0, 50.0, 60.0, 70.0, 255.0),
            vtx(7.0, 8.0, 9.0, 50.0, 60.0, 10.0, 20.0, 30.0, 255.0),
            vtx(9.0, 9.0, 9.0, 1.0, 1.0, 200.0, 200.0, 200.0, 255.0),
        ],
        indices: vec![0, 1, 2, 2, 1, 3],
    }
}

fn sum_batches(batches: &[LegacyDrawBatch]) -> String {
    batches
        .iter()
        .map(|bt| {
            let lighting = match &bt.lighting {
                crate::submissions::BatchLighting::Q2World { pass, .. } => match pass {
                    Q2WorldPass::Lightmap => "q2w-lightmap",
                    Q2WorldPass::Texture => "q2w-texture",
                    Q2WorldPass::MaterialLightmap => "q2w-material-lightmap",
                    Q2WorldPass::Model => "q2w-model",
                },
                crate::submissions::BatchLighting::Vertex => "vertex",
                crate::submissions::BatchLighting::Q2ModelShadow { .. } => "q2-model-shadow",
            };
            let (texturing, verts) = match &bt.texturing {
                LegacyBatchTexturing::Single { vertices } => (
                    "single",
                    vertices
                        .iter()
                        .map(|v| format!("{}/{}/{}", vec4(v.position), vec2(v.tex_coord), vec4(v.color)))
                        .collect::<Vec<_>>()
                        .join(";"),
                ),
                LegacyBatchTexturing::Pair { vertices, .. } => (
                    "pair",
                    vertices
                        .iter()
                        .map(|v| {
                            format!(
                                "{}/{}/{}/{}",
                                vec4(v.base.position),
                                vec2(v.base.tex_coord),
                                vec2(v.tex_coord2),
                                vec4(v.base.color)
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(";"),
                ),
            };
            let state = &bt.state;
            let fog = match &bt.fog {
                Some(crate::submissions::BatchFog::Exp2 { effect, .. }) => {
                    let effect = match effect {
                        Some(crate::submissions::FogEffect::Color) => "color",
                        Some(crate::submissions::FogEffect::None) => "none",
                        Some(crate::submissions::FogEffect::Rgb) => "rgb",
                        Some(crate::submissions::FogEffect::Alpha) => "alpha",
                        Some(crate::submissions::FogEffect::Rgba) => "rgba",
                        Some(crate::submissions::FogEffect::Overlay) => "overlay",
                        None => "null",
                    };
                    format!("exp2:{effect}")
                }
                Some(_) => "constant".to_string(),
                None => "none".to_string(),
            };
            let tex_ordinal = match &*bt.texture {
                TextureBinding::BindImage { image } => image.ordinal,
                TextureBinding::RetainCurrentTexture => u32::MAX,
                TextureBinding::DynamicImage { .. } => u32::MAX - 1,
            };
            let environment = match &bt.texturing {
                LegacyBatchTexturing::Pair { second, .. } => match second.environment {
                    crate::submissions::BlendEnvironment::Modulate => "modulate",
                    crate::submissions::BlendEnvironment::Add => "add",
                    crate::submissions::BlendEnvironment::Replace => "replace",
                },
                LegacyBatchTexturing::Single { .. } => "undefined",
            };
            let indices = bt.indices.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(",");
            let alpha_test = if state.alpha_test == crate::submissions::AlphaTest::None {
                "none"
            } else {
                "other"
            };
            format!(
                "{lighting}|{texturing}|tex:{tex_ordinal}|{environment}|fog:{fog}|state:{}/{}/{}/{}/{alpha_test}|idx:{indices}|verts:{verts}",
                blend_str(state.blend_source),
                blend_str(state.blend_destination),
                depth_str(state.depth_test),
                state.depth_write,
            )
        })
        .collect::<Vec<_>>()
        .join(" ;; ")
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

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    let mut host = Host {
        next: std::cell::Cell::new(100),
    };
    let noise = RendererNoise::new();
    let mkctx = |fog: Option<FogVolumeStage>| MaterialDrawContext {
        time: 0.25,
        time_offset: 0.0,
        refdef_time: 0.5,
        shader_tex_coord: Vec2f64 { x: 0.3, y: 0.4 },
        deform_view: DeformView {
            axis: ids_axis(),
            mirror: false,
            entity_axis: None,
            non_normalized_axis: None,
        },
        projection_shadow: None,
        render_text: Vec::new(),
        noise: &noise,
        identity_light: 1.0,
        entity_rgba: Vec4f64 {
            x: 255.0,
            y: 255.0,
            z: 255.0,
            w: 255.0,
        },
        lighting: None,
        view_origin: Vec3f64::default(),
        local_view_origin: Vec3f64::default(),
        dynamic_lights: None,
        dynamic_light_batches: None,
        model_lighting: None,
        lightmap_lighting: None,
        depth_range: [0.0, 1.0],
        polygon_offset: None,
        q1_fog: None,
        fog,
        project: &project,
    };
    let geom = geom();
    {
        let mats = compile_shader_script(
            "textures/a\n{\n\t{\n\t\tmap textures/a\n\t}\n}",
            &mut host,
            Some("<shader>"),
            -1,
            None,
        )
        .expect("single");
        got.push(format!(
            "single|{}",
            sum_batches(&prepare_material_batches(&mats[0], &geom, &mkctx(None)))
        ));
    }
    {
        let mats = compile_shader_script(
            "textures/b\n{\n\t{\n\t\tmap textures/a\n\t}\n\t{\n\t\tmap textures/b\n\t\tblendfunc dstcolor zero\n\t}\n}",
            &mut host,
            Some("<shader>"),
            -1,
            None,
        )
        .expect("pair");
        got.push(format!(
            "pair|{}",
            sum_batches(&prepare_material_batches(&mats[0], &geom, &mkctx(None)))
        ));
    }
    {
        let mats = compile_shader_script(
            "textures/w\n{\n\t{\n\t\tmap textures/a\n\t\trgbgen wave sin 0.5 0.5 0 1\n\t\talphagen wave sin 0.25 0.5 0 1\n\t}\n}",
            &mut host,
            Some("<shader>"),
            -1,
            None,
        )
        .expect("wave");
        let mut ctx = mkctx(None);
        ctx.time = 2.5;
        got.push(format!(
            "wave|{}",
            sum_batches(&prepare_material_batches(&mats[0], &geom, &ctx))
        ));
    }
    {
        let mats = compile_shader_script(
            "textures/c\n{\n\tclampTime 0.75\n\t{\n\t\tmap textures/a\n\t\trgbgen wave sin 0.5 0.5 0 1\n\t}\n}",
            &mut host,
            Some("<shader>"),
            -1,
            None,
        )
        .expect("clamp");
        let mut ctx = mkctx(None);
        ctx.time = 3.0;
        got.push(format!(
            "clamptime|{}",
            sum_batches(&prepare_material_batches(&mats[0], &geom, &ctx))
        ));
    }
    {
        let mats = compile_shader_script(
            "textures/sky\n{\n\tskyParms - 512 -\n\t{\n\t\tmap textures/a\n\t}\n}",
            &mut host,
            Some("<shader>"),
            -1,
            None,
        )
        .expect("sky");
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            prepare_material_batches(&mats[0], &geom, &mkctx(None))
        }));
        got.push(format!(
            "skythrow|{}",
            match result {
                Ok(_) => "ok".to_string(),
                Err(payload) => {
                    let message = if let Some(text) = payload.downcast_ref::<&str>() {
                        text.to_string()
                    } else if let Some(text) = payload.downcast_ref::<String>() {
                        text.clone()
                    } else {
                        "unknown panic".to_string()
                    };
                    format!("Error:{}", message.trim().split('\n').next().unwrap_or(""))
                }
            }
        ));
    }
    {
        let mats = compile_shader_script(
            "textures/f\n{\n\tsurfaceparm fog\n\t{\n\t\tmap textures/a\n\t\tblendfunc gl_src_alpha gl_one_minus_src_alpha\n\t}\n}",
            &mut host,
            Some("<shader>"),
            -1,
            None,
        )
        .expect("fog");
        let fog = FogVolumeStage {
            coordinates: Box::new(|p: Vec3f64| Vec2f64 {
                x: p.x / 64.0,
                y: p.y / 64.0,
            }),
            texture: TextureBinding::BindImage {
                image: Rc::new(image(90)),
            },
            color: Vec4f64 {
                x: 0.2,
                y: 0.4,
                z: 0.6,
                w: 1.0,
            },
        };
        got.push(format!(
            "fogpass|{}",
            sum_batches(&prepare_material_batches(
                &mats[0],
                &geom,
                &mkctx(Some(fog))
            ))
        ));
    }
    {
        let mats = compile_shader_script(
            "textures/q\n{\n\t{\n\t\tmap textures/a\n\t\tblendfunc gl_src_alpha gl_one_minus_src_alpha\n\t}\n}",
            &mut host,
            Some("<shader>"),
            -1,
            None,
        )
        .expect("q1fog");
        let mut ctx = mkctx(None);
        ctx.q1_fog = Some(Q1FogContext {
            density: 0.03,
            color: Vec3f64 {
                x: 0.1,
                y: 0.2,
                z: 0.3,
            },
            texture: TextureBinding::BindImage {
                image: Rc::new(image(91)),
            },
        });
        got.push(format!(
            "q1fog|{}",
            sum_batches(&prepare_material_batches(&mats[0], &geom, &ctx))
        ));
    }
    {
        let mats = compile_shader_script(
            "textures/l\n{\n\tsurfaceparm nodlight\n\t{\n\t\tmap textures/a\n\t}\n}",
            &mut host,
            Some("<shader>"),
            -1,
            None,
        )
        .expect("dlight off");
        let mut ctx = mkctx(None);
        ctx.dynamic_lights = Some(DynamicLights {
            lights: vec![crate::materials::q3_lighting::DynamicLight {
                origin: Vec3f64 {
                    x: 1.0,
                    y: 2.0,
                    z: 5.0,
                },
                radius: 10.0,
                color: Vec3f64 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                },
                additive: false,
            }],
            mask: 1,
            image: image(92),
        });
        got.push(format!(
            "dlight-off|{}",
            sum_batches(&prepare_material_batches(&mats[0], &geom, &ctx))
        ));
        let mats = compile_shader_script(
            "textures/l2\n{\n\t{\n\t\tmap textures/a\n\t}\n}",
            &mut host,
            Some("<shader>"),
            -1,
            None,
        )
        .expect("dlight on");
        let mut ctx = mkctx(None);
        ctx.dynamic_lights = Some(DynamicLights {
            lights: vec![crate::materials::q3_lighting::DynamicLight {
                origin: Vec3f64 {
                    x: 1.0,
                    y: 2.0,
                    z: 5.0,
                },
                radius: 10.0,
                color: Vec3f64 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                },
                additive: false,
            }],
            mask: 1,
            image: image(92),
        });
        got.push(format!(
            "dlight-on|{}",
            sum_batches(&prepare_material_batches(&mats[0], &geom, &ctx))
        ));
    }
    {
        let mats = compile_shader_script(
            "textures/wd\n{\n\tdeformVertexes wave 100 sin 0.5 1 0 0.1\n\t{\n\t\tmap textures/a\n\t}\n}",
            &mut host,
            Some("<shader>"),
            -1,
            None,
        )
        .expect("deform");
        got.push(format!(
            "deform|{}",
            sum_batches(&prepare_material_batches(&mats[0], &geom, &mkctx(None)))
        ));
    }
    {
        let mats = compile_shader_script(
            "textures/lm\n{\n\t{\n\t\tmap textures/a\n\t\tblendfunc filter\n\t}\n}",
            &mut host,
            Some("<shader>"),
            -1,
            None,
        )
        .expect("lmlight");
        let callback = |_geometry: &MaterialGeometry| crate::submissions::BatchLighting::Q2World {
            pass: Q2WorldPass::Texture,
            atlas: None,
            lights: Rc::new(Vec::new()),
            world_positions: vec![quake_contracts::math::Vec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            }],
            normals: vec![quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            }],
            shade_scale: None,
        };
        let mut ctx = mkctx(None);
        ctx.lightmap_lighting = Some(&callback);
        got.push(format!(
            "lmlight|{}",
            sum_batches(&prepare_material_batches(&mats[0], &geom, &ctx))
        ));
    }
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}
