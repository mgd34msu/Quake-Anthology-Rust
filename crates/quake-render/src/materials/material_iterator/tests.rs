// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::materials::material::{AlphaGenerator, ColorGenerator, ShaderMap, TexCoordGenerator};
use crate::submissions::{AlphaTest, DepthTest};

mod iterator_goldens;
use iterator_goldens::OBS;

const SRC: (i64, i64, i64, i64, i64, i64, i64, i64, i64) = (1, 2, 3, 4, 5, 6, 7, 8, 9);
const DST: (i64, i64, i64, i64, i64, i64, i64, i64) =
    (0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70, 0x80);
const DEPTH: i64 = 0x100;

fn blend_bits(s: i64, d: i64) -> i64 {
    s | d
}

fn stage(over: Option<Box<dyn Fn(&mut FinishedIteratorStage)>>) -> FinishedIteratorStage {
    let mut item = FinishedIteratorStage {
        stage: ShaderStage {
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
        },
        state_bits: blend_bits(SRC.1, DST.0) | DEPTH,
        rgb_gen: SourceColorGenerator::Identity,
        fog_adjustment: FogAdjustment::None,
        alpha_gen: IteratorAlphaGen::Identity,
        tc_gen: SourceTexCoordGenerator::Texture,
        rgb_wave: SourceWaveStorage {
            func: crate::materials::material::SourceWaveFunction::Sin,
            base: 0.5,
            amplitude: 0.5,
            phase: 0.0,
            frequency: 1.0,
        },
        alpha_wave: SourceWaveStorage {
            func: crate::materials::material::SourceWaveFunction::Sin,
            base: 0.0,
            amplitude: 0.0,
            phase: 0.0,
            frequency: 0.0,
        },
        is_lightmap: false,
        vertex_lightmap: false,
        active: true,
        image_tmu: Some(0),
        binding: Some(FinishedStageBinding::RetainCurrentTexture),
    };
    if let Some(over) = over {
        over(&mut item);
    }
    item
}

fn profile() -> MaterialIteratorProfile {
    MaterialIteratorProfile {
        ignore_fast_path: true,
        multitexture: true,
        texture_env_add: true,
        driver_generic: true,
    }
}

fn input(stages: Vec<FinishedIteratorStage>) -> MaterialIteratorInput {
    MaterialIteratorInput {
        stages,
        sky: false,
        polygon_offset: false,
        deform_count: 0,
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

fn rgb_name(gen: SourceColorGenerator) -> String {
    // TS SourceColorGenerator is a numeric enum.
    format!("{}", gen as i64)
}

fn alpha_name(gen: IteratorAlphaGen) -> &'static str {
    match gen {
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
    }
}

fn fog_name(adjustment: FogAdjustment) -> &'static str {
    match adjustment {
        FogAdjustment::None => "none",
        FogAdjustment::Rgb => "rgb",
        FogAdjustment::Alpha => "alpha",
        FogAdjustment::Rgba => "rgba",
    }
}

fn blend_name(f: BlendFactor) -> &'static str {
    match f {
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
    }
}

fn sum(result: &MaterialIterator, stages: &[FinishedIteratorStage]) -> String {
    let env = match result.multitexture_env {
        MultitextureEnv::None => "none",
        MultitextureEnv::Modulate => "modulate",
        MultitextureEnv::Add => "add",
    };
    let passes = result
        .passes
        .iter()
        .map(|pass| {
            let bundles = pass
                .bundles
                .iter()
                .map(|index| {
                    let bundle = &stages[*index];
                    let active = match bundle.image_tmu {
                        Some(tmu) => format!("act:{tmu}"),
                        None => "ina".to_string(),
                    };
                    format!("{active}:{}", if bundle.is_lightmap { "lm" } else { "-" })
                })
                .collect::<Vec<_>>()
                .join("+");
            format!(
                "{}|rgb:{}|a:{}|fog:{}|bundles:{}|blend:{}/{}",
                pass.state_bits,
                rgb_name(pass.rgb_gen),
                alpha_name(pass.alpha_gen),
                fog_name(pass.fog_adjustment),
                bundles,
                blend_name(pass.stage.blend.0),
                blend_name(pass.stage.blend.1),
            )
        })
        .collect::<Vec<_>>()
        .join(" ;; ");
    format!("{}|{env}|{passes}", kind_name(result.kind))
}

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    {
        let stages = vec![
            stage(None),
            stage(Some(Box::new(|s| {
                s.state_bits = blend_bits(SRC.4, DST.5) | DEPTH
            }))),
        ];
        let result = source_material_iterator(&input(stages.clone()), &profile());
        got.push(format!("nocollapse|{}", sum(&result, &stages)));
    }
    {
        let stages = vec![
            stage(Some(Box::new(|s| s.state_bits = DEPTH))),
            stage(Some(Box::new(|s| {
                s.state_bits = blend_bits(SRC.2, DST.0) | DEPTH
            }))),
        ];
        let result = source_material_iterator(&input(stages.clone()), &profile());
        got.push(format!("collapse-mod0|{}", sum(&result, &stages)));
        let stages = vec![
            stage(Some(Box::new(|s| {
                s.state_bits = blend_bits(SRC.2, DST.0) | DEPTH
            }))),
            stage(Some(Box::new(|s| {
                s.state_bits = blend_bits(SRC.2, DST.0) | DEPTH
            }))),
        ];
        let result = source_material_iterator(&input(stages.clone()), &profile());
        got.push(format!("collapse-modff|{}", sum(&result, &stages)));
    }
    {
        let a = stage(Some(Box::new(|s| s.state_bits = DEPTH)));
        let b = stage(Some(Box::new(|s| {
            s.state_bits = blend_bits(SRC.1, DST.1) | DEPTH
        })));
        let stages = vec![a.clone(), b.clone()];
        got.push(format!(
            "collapse-add|{}",
            sum(
                &source_material_iterator(&input(stages.clone()), &profile()),
                &stages
            )
        ));
        let mut noadd = profile();
        noadd.texture_env_add = false;
        got.push(format!(
            "collapse-addid|{}",
            sum(
                &source_material_iterator(&input(stages.clone()), &noadd),
                &stages
            )
        ));
        let aw = stage(Some(Box::new(|s| {
            s.state_bits = DEPTH;
            s.rgb_gen = SourceColorGenerator::Waveform;
        })));
        let bw = stage(Some(Box::new(|s| {
            s.state_bits = blend_bits(SRC.1, DST.1) | DEPTH;
            s.rgb_gen = SourceColorGenerator::Waveform;
        })));
        let stages = vec![aw, bw];
        got.push(format!(
            "collapse-addwave|{}",
            sum(
                &source_material_iterator(&input(stages.clone()), &profile()),
                &stages
            )
        ));
    }
    {
        let a = stage(Some(Box::new(|s| {
            s.state_bits = DEPTH;
            s.rgb_gen = SourceColorGenerator::LightingDiffuse;
        })));
        let b = stage(Some(Box::new(|s| {
            s.state_bits = blend_bits(SRC.1, DST.1) | DEPTH;
            s.rgb_gen = SourceColorGenerator::LightingDiffuse;
        })));
        let stages = vec![a, b];
        got.push(format!(
            "collapse-adddiff|{}",
            sum(
                &source_material_iterator(&input(stages.clone()), &profile()),
                &stages
            )
        ));
    }
    {
        let a = stage(Some(Box::new(|s| {
            s.state_bits = DEPTH;
            s.rgb_gen = SourceColorGenerator::Waveform;
            s.rgb_wave.base = 0.5;
        })));
        let b = stage(Some(Box::new(|s| {
            s.state_bits = blend_bits(SRC.2, DST.0) | DEPTH;
            s.rgb_gen = SourceColorGenerator::Waveform;
            s.rgb_wave.base = 0.25;
        })));
        let stages = vec![a.clone(), b];
        got.push(format!(
            "wave-block|{}",
            sum(
                &source_material_iterator(&input(stages.clone()), &profile()),
                &stages
            )
        ));
        let b2 = stage(Some(Box::new(|s| {
            s.state_bits = blend_bits(SRC.2, DST.0) | DEPTH;
            s.rgb_gen = SourceColorGenerator::Waveform;
            s.rgb_wave.base = 0.5;
        })));
        let stages = vec![a, b2];
        got.push(format!(
            "wave-ok|{}",
            sum(
                &source_material_iterator(&input(stages.clone()), &profile()),
                &stages
            )
        ));
    }
    {
        let a = stage(Some(Box::new(|s| {
            s.state_bits = DEPTH;
            s.alpha_gen = IteratorAlphaGen::Portal;
        })));
        let b = stage(Some(Box::new(|s| {
            s.state_bits = blend_bits(SRC.2, DST.0) | DEPTH;
            s.alpha_gen = IteratorAlphaGen::Portal;
        })));
        let mut wb = b.clone();
        wb.alpha_wave.base = 1.0;
        let stages = vec![a.clone(), wb];
        got.push(format!(
            "portal-block|{}",
            sum(
                &source_material_iterator(&input(stages.clone()), &profile()),
                &stages
            )
        ));
    }
    {
        let a = stage(Some(Box::new(|s| {
            s.state_bits = blend_bits(SRC.2, DST.0) | DEPTH;
            s.is_lightmap = true;
            s.image_tmu = Some(1);
        })));
        let b = stage(Some(Box::new(|s| {
            s.state_bits = blend_bits(SRC.2, DST.0) | DEPTH;
            s.image_tmu = Some(0);
        })));
        let stages = vec![a, b];
        got.push(format!(
            "lm-swap|{}",
            sum(
                &source_material_iterator(&input(stages.clone()), &profile()),
                &stages
            )
        ));
    }
    {
        let a = stage(Some(Box::new(|s| {
            s.state_bits = DEPTH;
            s.active = false;
            s.image_tmu = None;
            s.binding = None;
        })));
        let b = stage(Some(Box::new(|s| {
            s.state_bits = blend_bits(SRC.2, DST.0) | DEPTH
        })));
        let stages = vec![a, b];
        got.push(format!(
            "inactive|{}",
            sum(
                &source_material_iterator(&input(stages.clone()), &profile()),
                &stages
            )
        ));
    }
    {
        let mut fast = profile();
        fast.ignore_fast_path = false;
        let diffuse = stage(Some(Box::new(|s| {
            s.rgb_gen = SourceColorGenerator::LightingDiffuse
        })));
        let diffuse_input = |stages: Vec<FinishedIteratorStage>, polygon: bool, deform: i64| {
            MaterialIteratorInput {
                stages,
                sky: false,
                polygon_offset: polygon,
                deform_count: deform,
            }
        };
        let stages = vec![diffuse.clone()];
        got.push(format!(
            "fast-vlit|{}",
            sum(
                &source_material_iterator(&diffuse_input(stages.clone(), false, 0), &fast),
                &stages
            )
        ));
        let stages = vec![diffuse.clone()];
        got.push(format!(
            "fast-vlit-poly|{}",
            sum(
                &source_material_iterator(&diffuse_input(stages.clone(), true, 0), &fast),
                &stages
            )
        ));
        let stages = vec![diffuse];
        got.push(format!(
            "fast-vlit-deform|{}",
            sum(
                &source_material_iterator(&diffuse_input(stages.clone(), false, 1), &fast),
                &stages
            )
        ));
    }
    {
        let mut fast = profile();
        fast.ignore_fast_path = false;
        let a = stage(Some(Box::new(|s| {
            s.state_bits = blend_bits(SRC.2, DST.0) | DEPTH;
            s.is_lightmap = true;
            s.tc_gen = SourceTexCoordGenerator::Lightmap;
        })));
        let b = stage(Some(Box::new(|s| {
            s.state_bits = blend_bits(SRC.2, DST.0) | DEPTH
        })));
        let stages = vec![a, b];
        got.push(format!(
            "fast-lm|{}",
            sum(
                &source_material_iterator(&input(stages.clone()), &fast),
                &stages
            )
        ));
    }
    {
        let mut fast = profile();
        fast.ignore_fast_path = false;
        let a = stage(Some(Box::new(|s| {
            s.state_bits = DEPTH;
            s.is_lightmap = true;
        })));
        let b = stage(Some(Box::new(|s| {
            s.state_bits = blend_bits(SRC.1, DST.1) | DEPTH
        })));
        let stages = vec![a, b];
        got.push(format!(
            "fast-lm-add|{}",
            sum(
                &source_material_iterator(&input(stages.clone()), &fast),
                &stages
            )
        ));
    }
    {
        let stages = vec![stage(None)];
        let sky_input = MaterialIteratorInput {
            stages: stages.clone(),
            sky: true,
            polygon_offset: false,
            deform_count: 0,
        };
        got.push(format!(
            "sky-kind|{}",
            sum(&source_material_iterator(&sky_input, &profile()), &stages)
        ));
    }
    {
        let mut voodoo = profile();
        voodoo.driver_generic = false;
        let a = stage(Some(Box::new(|s| {
            s.state_bits = DEPTH;
            s.image_tmu = Some(0);
        })));
        let b = stage(Some(Box::new(|s| {
            s.state_bits = blend_bits(SRC.2, DST.0) | DEPTH;
            s.image_tmu = Some(0);
        })));
        let stages = vec![a.clone(), b];
        got.push(format!(
            "voodoo-same|{}",
            sum(
                &source_material_iterator(&input(stages.clone()), &voodoo),
                &stages
            )
        ));
        let b2 = stage(Some(Box::new(|s| {
            s.state_bits = blend_bits(SRC.2, DST.0) | DEPTH;
            s.image_tmu = Some(1);
        })));
        let stages = vec![a, b2];
        got.push(format!(
            "voodoo-diff|{}",
            sum(
                &source_material_iterator(&input(stages.clone()), &voodoo),
                &stages
            )
        ));
    }
    {
        let mut off = profile();
        off.multitexture = false;
        let stages = vec![
            stage(Some(Box::new(|s| s.state_bits = DEPTH))),
            stage(Some(Box::new(|s| {
                s.state_bits = blend_bits(SRC.2, DST.0) | DEPTH
            }))),
        ];
        got.push(format!(
            "mt-off|{}",
            sum(
                &source_material_iterator(&input(stages.clone()), &off),
                &stages
            )
        ));
    }
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}
