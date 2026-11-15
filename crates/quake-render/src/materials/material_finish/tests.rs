// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::materials::material::parse_shader_script;
use crate::materials::material_iterator::MaterialIteratorKind;
use crate::materials::material_iterator::MultitextureEnv;

mod finish_goldens;
use finish_goldens::OBS;

fn err<T, F: FnOnce() -> T>(f: F) -> String {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(_) => "ok".to_string(),
        Err(payload) => {
            let message = if let Some(text) = payload.downcast_ref::<&str>() {
                text.to_string()
            } else if let Some(text) = payload.downcast_ref::<String>() {
                text.clone()
            } else {
                "unknown panic".to_string()
            };
            let head = message.trim().split('\n').next().unwrap_or("");
            format!("RangeError:{head}")
        }
    }
}

fn def(script: &str) -> ShaderDefinition {
    parse_shader_script(script, "<shader>").expect("shader parses")[0].clone()
}

fn loaded(tmu: i64) -> FinishImageMetadata {
    RegisteredShaderStage::Loaded {
        tmu,
        binding: crate::materials::material::FinishedStageBinding::RetainCurrentTexture,
    }
}

fn prof() -> FinishShaderProfile {
    FinishShaderProfile {
        detail_textures: true,
        vertex_light: false,
        ui_fullscreen: false,
        hardware_permedia2: false,
        iterator: MaterialIteratorProfile {
            ignore_fast_path: false,
            multitexture: true,
            texture_env_add: true,
            driver_generic: true,
        },
    }
}

fn kind_name(kind: MaterialIteratorKind) -> &'static str {
    match kind {
        MaterialIteratorKind::Generic => "generic",
        MaterialIteratorKind::VertexLit => "vertex-lit",
        MaterialIteratorKind::LightmappedMultitexture => "lightmapped-multitexture",
        MaterialIteratorKind::Sky => "sky",
    }
}

fn sum(result: &FinishedShader) -> String {
    let stages = result
        .source_stages
        .iter()
        .enumerate()
        .map(|(index, s)| {
            let rgb = s.rgb_gen as i64;
            let fog = match s.fog_adjustment {
                FogAdjustment::None => "none",
                FogAdjustment::Rgb => "rgb",
                FogAdjustment::Alpha => "alpha",
                FogAdjustment::Rgba => "rgba",
            };
            let alpha = match s.alpha_gen {
                IteratorAlphaGen::Identity => "identity",
                IteratorAlphaGen::Skip => "skip",
                IteratorAlphaGen::Entity => "entity",
                IteratorAlphaGen::OneMinusEntity => "oneminusentity",
                IteratorAlphaGen::Vertex => "vertex",
                IteratorAlphaGen::OneMinusVertex => "oneminusvertex",
                IteratorAlphaGen::LightingSpecular => "lightingspecular",
                IteratorAlphaGen::Wave => "wave",
                IteratorAlphaGen::Portal => "portal",
                IteratorAlphaGen::Const => "const",
            };
            let tc = s.tc_gen as i64;
            let tmu = s.image_tmu.map(|v| v.to_string()).unwrap_or("null".to_string());
            let blend = match (s.stage.blend.0, s.stage.blend.1) {
                (BlendFactor::One, BlendFactor::Zero) => "one/zero",
                (BlendFactor::DstColor, BlendFactor::Zero) => "dst-color/zero",
                (BlendFactor::One, BlendFactor::One) => "one/one",
                (BlendFactor::SrcAlpha, BlendFactor::OneMinusSrcAlpha) => "src-alpha/one-minus-src-alpha",
                other => "other",
            };
            let map = match &s.stage.map {
                crate::materials::material::ShaderMap::Image { .. } => "image",
                crate::materials::material::ShaderMap::Lightmap => "lightmap",
                crate::materials::material::ShaderMap::WhiteImage => "whiteimage",
                _ => "other",
            };
            format!(
                "st{index}:act:{}:tmu:{tmu}:bits:{}:rgb:{rgb}:a:{alpha}:tc:{tc}:lm:{}:fog:{fog}:blend:{blend}:map:{map}",
                s.active, s.state_bits, s.is_lightmap
            )
        })
        .collect::<Vec<_>>()
        .join(" ;; ");
    let diag = result
        .diagnostics
        .iter()
        .map(|d| {
            let kind = match d.kind {
                FinishShaderDiagnosticKind::MissingImage => "missing-image",
                FinishShaderDiagnosticKind::LightmapCleared => "lightmap-cleared",
            };
            let stage = d.stage.map(|v| v.to_string()).unwrap_or("null".to_string());
            format!("{kind}:{stage}")
        })
        .collect::<Vec<_>>()
        .join(",");
    let fog_pass = match result.fog_pass {
        FogPass::None => "none",
        FogPass::Equal => "equal",
        FogPass::LessEqual => "less-equal",
    };
    let env = match result.iterator.multitexture_env {
        MultitextureEnv::None => "none",
        MultitextureEnv::Modulate => "modulate",
        MultitextureEnv::Add => "add",
    };
    format!(
        "sort:{}:lm:{}:haslm:{}:unfog:{}:kind:{}:env:{env}:fogpass:{fog_pass}:diag:{diag}|stages:{stages}",
        result.sort,
        result.lightmap_index,
        result.has_lightmap_stage,
        result.num_unfogged_passes,
        kind_name(result.iterator.kind),
    )
}

fn implicit_input(
    kind: ImplicitShaderKind,
    profile: FinishShaderProfile,
    white_image: Option<FinishImageMetadata>,
    lightmap_index: Option<f64>,
    lightmap_image: Option<FinishImageMetadata>,
) -> FinishImplicitShaderInput {
    FinishImplicitShaderInput {
        kind,
        name: "implicit".to_string(),
        base_image: loaded(0),
        profile,
        white_image,
        lightmap_index,
        lightmap_image,
    }
}

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    {
        let d = def("textures/a\n{\n\t{\n\t\tmap textures/a\n\t}\n}");
        got.push(format!(
            "plain|{}",
            sum(&finish_shader(&FinishShaderInput {
                definition: d,
                lightmap_index: -1,
                images: vec![loaded(0)],
                profile: prof(),
            }))
        ));
    }
    {
        let d = def("textures/b\n{\n\t{\n\t\tmap textures/a\n\t}\n\t{\n\t\tmap textures/b\n\t\tblendfunc dstcolor zero\n\t}\n}");
        got.push(format!(
            "two|{}",
            sum(&finish_shader(&FinishShaderInput {
                definition: d,
                lightmap_index: -1,
                images: vec![loaded(0), loaded(1)],
                profile: prof(),
            }))
        ));
    }
    {
        let d = def("textures/a\n{\n\t{\n\t\tmap textures/a\n\t}\n}");
        let result = finish_shader(&FinishShaderInput {
            definition: d,
            lightmap_index: -1,
            images: vec![RegisteredShaderStage::Missing],
            profile: prof(),
        });
        got.push(format!("missing|{}", sum(&result)));
    }
    {
        let d = def("textures/sky\n{\n\tskyParms - 512 -\n\t{\n\t\tmap textures/a\n\t}\n}");
        got.push(format!(
            "sky|{}",
            sum(&finish_shader(&FinishShaderInput {
                definition: d,
                lightmap_index: -1,
                images: vec![loaded(0)],
                profile: prof(),
            }))
        ));
    }
    {
        let d = def("textures/a\n{\n\t{\n\t\tmap textures/a\n\t}\n}");
        got.push(format!(
            "lmcleared|{}",
            sum(&finish_shader(&FinishShaderInput {
                definition: d,
                lightmap_index: 5,
                images: vec![loaded(0)],
                profile: prof(),
            }))
        ));
    }
    {
        let d = def("textures/a\n{\n\t{\n\t\tmap textures/a\n\t}\n\t{\n\t\tmap $lightmap\n\t\tblendfunc filter\n\t}\n}");
        got.push(format!(
            "twostage-lm|{}",
            sum(&finish_shader(&FinishShaderInput {
                definition: d,
                lightmap_index: 5,
                images: vec![loaded(0), loaded(0)],
                profile: prof(),
            }))
        ));
    }
    {
        let d = def("textures/d\n{\n\t{\n\t\tmap textures/a\n\t}\n\t{\n\t\tmap textures/det\n\t\tblendfunc gl_one gl_one\n\t}\n}");
        let mut no_detail = prof();
        no_detail.detail_textures = false;
        got.push(format!(
            "detail-off|{}",
            sum(&finish_shader(&FinishShaderInput {
                definition: d.clone(),
                lightmap_index: -1,
                images: vec![loaded(0), loaded(1)],
                profile: no_detail,
            }))
        ));
        got.push(format!(
            "detail-on|{}",
            sum(&finish_shader(&FinishShaderInput {
                definition: d,
                lightmap_index: -1,
                images: vec![loaded(0), loaded(1)],
                profile: prof(),
            }))
        ));
    }
    {
        let d = def("textures/v\n{\n\t{\n\t\tmap textures/a\n\t}\n\t{\n\t\tmap textures/b\n\t\tblendfunc dstcolor zero\n\t}\n}");
        let mut vertex = prof();
        vertex.vertex_light = true;
        got.push(format!(
            "vcol|{}",
            sum(&finish_shader(&FinishShaderInput {
                definition: d,
                lightmap_index: -1,
                images: vec![loaded(0), loaded(1)],
                profile: vertex,
            }))
        ));
    }
    {
        let d = def("textures/v3\n{\n\tsort 3\n\t{\n\t\tmap textures/a\n\t}\n}");
        let mut vertex = prof();
        vertex.vertex_light = true;
        got.push(format!(
            "vcol3|{}",
            sum(&finish_shader(&FinishShaderInput {
                definition: d.clone(),
                lightmap_index: -1,
                images: vec![loaded(0)],
                profile: vertex.clone(),
            }))
        ));
        got.push(format!(
            "vcol3lm|{}",
            sum(&finish_shader(&FinishShaderInput {
                definition: d,
                lightmap_index: 2,
                images: vec![loaded(0)],
                profile: vertex,
            }))
        ));
    }
    got.push(format!(
        "err-lmidx|{}",
        err(|| finish_shader(&FinishShaderInput {
            definition: def("textures/a\n{\n\t{\n\t\tmap textures/a\n\t}\n}"),
            lightmap_index: -5,
            images: vec![loaded(0)],
            profile: prof(),
        }))
    ));
    got.push(format!(
        "err-count|{}",
        err(|| finish_shader(&FinishShaderInput {
            definition: def("textures/a\n{\n\t{\n\t\tmap textures/a\n\t}\n}"),
            lightmap_index: -1,
            images: Vec::new(),
            profile: prof(),
        }))
    ));
    for (kind, name) in [
        (ImplicitShaderKind::Default, "default"),
        (ImplicitShaderKind::StencilShadow, "stencil-shadow"),
        (ImplicitShaderKind::Dynamic, "dynamic"),
        (ImplicitShaderKind::Vertex, "vertex"),
        (ImplicitShaderKind::Picture, "picture"),
    ] {
        let result = finish_shader(&implicit_shader_input(&implicit_input(
            kind,
            prof(),
            None,
            None,
            None,
        )));
        got.push(format!("imp-{name}|{}", sum(&result)));
    }
    {
        let result = finish_shader(&implicit_shader_input(&implicit_input(
            ImplicitShaderKind::White,
            prof(),
            Some(loaded(0)),
            None,
            None,
        )));
        got.push(format!("imp-white|{}", sum(&result)));
        let result = finish_shader(&implicit_shader_input(&implicit_input(
            ImplicitShaderKind::Lightmap,
            prof(),
            None,
            Some(7.0),
            Some(loaded(0)),
        )));
        got.push(format!("imp-lm|{}", sum(&result)));
        got.push(format!(
            "imp-lmbad|{}",
            err(|| implicit_shader_input(&implicit_input(
                ImplicitShaderKind::Lightmap,
                prof(),
                None,
                Some(0.5),
                Some(loaded(0)),
            )))
        ));
    }
    {
        let d = def("textures/fog\n{\n\tsurfaceparm fog\n\t{\n\t\tmap textures/a\n\t}\n\t{\n\t\tmap textures/b\n\t\tblendfunc gl_one gl_one\n\t}\n}");
        got.push(format!(
            "fogparm|{}",
            sum(&finish_shader(&FinishShaderInput {
                definition: d,
                lightmap_index: -1,
                images: vec![loaded(0), loaded(1)],
                profile: prof(),
            }))
        ));
    }
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}
