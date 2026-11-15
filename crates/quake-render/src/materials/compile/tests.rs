// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::materials::material::{
    RegisteredImage, RegisteredShaderStage, RegisteredShaderVideo, RegisteredSun,
    SourceImageRequest,
};
use std::cell::Cell;
use std::rc::Rc;

mod compile_goldens;
use compile_goldens::OBS;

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

fn err<T, F: FnOnce() -> Result<T, String>>(f: F) -> String {
    match f() {
        Ok(_) => "ok".to_string(),
        Err(message) => {
            let head = message.trim().split('\n').next().unwrap_or("");
            format!("Error:{head}")
        }
    }
}

fn image(ordinal: u32) -> RegisteredImage {
    RegisteredImage {
        frame: crate::materials::material::FinishedStageImage {
            ordinal: ordinal as u64,
        },
        tmu: 0,
    }
}

struct Host {
    next: Cell<u32>,
    fail_find: std::rc::Rc<std::cell::Cell<bool>>,
}

impl ShaderRegistrationHost for Host {
    fn white_image(&self) -> RegisteredImage {
        image(1)
    }
    fn default_image(&self) -> RegisteredImage {
        image(2)
    }
    fn lightmap_image(&self) -> RegisteredImage {
        image(3)
    }
    fn find_image(&mut self, _request: &SourceImageRequest) -> Option<RegisteredImage> {
        if self.fail_find.get() {
            return None;
        }
        self.next.set(self.next.get() + 1);
        Some(image(self.next.get()))
    }
    fn play_shader_cinematic(&mut self, _name: &str) -> Option<RegisteredShaderVideo> {
        None
    }
    fn apply_sun(&mut self, _sun: &RegisteredSun) {}
    fn initialize_sky_tex_coords(&mut self, _height: f64) {}
    fn print_warning(&mut self, _message: &str) {}
}

fn mt(m: &CompiledMaterial) -> String {
    let material = &m.material;
    format!(
        "q3:{}:stages{}:sort{}:cull{}:poly{}:nomip{}:picmip{}:merge{}:portal{}:clamp{}:parms{}:defs{}:finSort{}:passes{}",
        material.name,
        material.stages.len(),
        material
            .sort
            .map(|v| {
                if v == v.trunc() && v.is_finite() && v.abs() < 1e21 {
                    format!("{}", v as i64)
                } else {
                    format!("{v:?}")
                }
            })
            .unwrap_or("null".to_string()),
        match material.cull { CullMode::None => "none", CullMode::Back => "back", CullMode::Front => "front" },
        material.polygon_offset,
        material.no_mipmaps,
        material.no_picmip,
        material.entity_mergeable,
        fmt15(material.portal_range),
        fmt15(material.clamp_time),
        material.surface_parameters.join(","),
        material.deformations.iter().map(|d| format!("{d:?}")).collect::<Vec<_>>().join(","),
        m.finished.sort,
        m.finished.iterator.passes.len(),
    )
}

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    let mut host_cell: Rc<std::cell::Cell<bool>> = Rc::new(std::cell::Cell::new(false));
    let host = Host {
        next: Cell::new(100),
        fail_find: Rc::clone(&host_cell),
    };
    let mut host = host;
    let mut mats = compile_shader_script(
        "textures/a\n{\n\t{\n\t\tmap textures/a\n\t}\n}\ntextures/b\n{\n\tsort 9\n\tcull disable\n\tnomipmaps\n\tclampTime 0.5\n\t{\n\t\tmap textures/b\n\t\trgbgen wavefunction sin 0.5 0.5 0 1\n\t\ttcmod scroll 0.1 0.2\n\t}\n}",
        &mut host,
        Some("<shader>"),
        -1,
        None,
    )
    .expect("compile");
    got.push(format!("count|{}", mats.len()));
    for m in &mats {
        got.push(format!(
            "{}|{}|sky:{}|failure:{}",
            m.material.name,
            mt(m),
            m.registered.sky.is_none(),
            m.registered.failure.is_none(),
        ));
    }
    {
        let st = &mats[1].material.stages[0];
        let map_kind = match &st.map {
            crate::materials::material::ShaderMap::Image { .. } => "image",
            _ => "other",
        };
        let color_kind = match &st.color {
            crate::materials::material::ColorGenerator::Wave { .. } => "wave",
            crate::materials::material::ColorGenerator::Identity => "identity",
            crate::materials::material::ColorGenerator::IdentityLighting => "identitylighting",
            crate::materials::material::ColorGenerator::Entity => "entity",
            crate::materials::material::ColorGenerator::OneMinusEntity => "oneminusentity",
            crate::materials::material::ColorGenerator::Vertex => "vertex",
            crate::materials::material::ColorGenerator::ExactVertex => "exactvertex",
            crate::materials::material::ColorGenerator::LightingDiffuse => "lightingdiffuse",
            crate::materials::material::ColorGenerator::OneMinusVertex => "oneminusvertex",
            crate::materials::material::ColorGenerator::Const { .. } => "const",
        };
        let wave = match &st.color {
            crate::materials::material::ColorGenerator::Wave { wave } => {
                format!("{{\"kind\":\"{}\",\"base\":{},\"amplitude\":{},\"phase\":{},\"frequency\":{}}}", wave_kind_name(wave), fmt15(wave.base), fmt15(wave.amplitude), fmt15(wave.phase), fmt15(wave.frequency))
            }
            _ => "null".to_string(),
        };
        let mods = st
            .modifiers
            .iter()
            .map(|m| {
                let value = match m {
                    ContractTexCoordModifier::Scroll { amount } => format!(
                        "scroll:{{\"x\":{},\"y\":{}}}",
                        fmt15(amount.x),
                        fmt15(amount.y)
                    ),
                    ContractTexCoordModifier::Scale { amount } => format!(
                        "scale:{{\"x\":{},\"y\":{}}}",
                        fmt15(amount.x),
                        fmt15(amount.y)
                    ),
                    other => format!("{other:?}"),
                };
                value
            })
            .collect::<Vec<_>>()
            .join("+");
        got.push(format!(
            "stage1|{map_kind}|{}/{ }|{color_kind}|{wave}|{mods}|ss:{},{},{},{},{}",
            blend_name(st.blend.0),
            blend_name(st.blend.1),
            st.source_state.active,
            st.source_state.state_bits,
            st.source_state.rgb_gen,
            wave_kind_name(&st.source_state.rgb_wave),
            fmt15(st.source_state.rgb_wave.base),
        ));
    }
    {
        let override_profile = crate::materials::material_finish::FinishShaderProfile {
            detail_textures: false,
            vertex_light: true,
            ui_fullscreen: false,
            hardware_permedia2: true,
            iterator: crate::materials::material_iterator::MaterialIteratorProfile {
                ignore_fast_path: true,
                multitexture: false,
                texture_env_add: false,
                driver_generic: false,
            },
        };
        let mats = compile_shader_script(
            "textures/c\n{\n\t{\n\t\tmap textures/a\n\t}\n}",
            &mut host,
            Some("<shader>"),
            5,
            Some(&override_profile),
        )
        .expect("compile override");
        got.push(format!(
            "override|{}|lm:{}",
            mt(&mats[0]),
            mats[0].finished.lightmap_index,
        ));
    }
    {
        host_cell.set(true);
        got.push(format!(
            "fail-missing|{}",
            err(|| compile_shader_script(
                "textures/x\n{\n\t{\n\t\tmap textures/nope\n\t}\n}",
                &mut host,
                Some("<shader>"),
                -1,
                None,
            ))
        ));
        host_cell.set(false);
    }
    for kind in [
        "sin",
        "square",
        "triangle",
        "sawtooth",
        "invsawtooth",
        "noise",
    ] {
        let mut script = "textures/w".to_string();
        script.push_str(kind);
        script.push_str("\n{\n\t{\n\t\tmap textures/a\n\t\trgbgen wavefunction ");
        script.push_str(kind);
        script.push_str(" 0.1 0.2 0.3 0.4\n\t}\n}");
        let mats = compile_shader_script(&script, &mut host, Some("<shader>"), -1, None)
            .expect("wave compile");
        let w = &mats[0].material.stages[0].source_state.rgb_wave;
        got.push(
            format!(
                "wave-{kind}|{}, {}, {}, {}, {}",
                kind_name_wave(w),
                fmt15(w.base),
                fmt15(w.amplitude),
                fmt15(w.phase),
                fmt15(w.frequency)
            )
            .replace(" ", ""),
        );
    }
    {
        let mats = compile_shader_script(
            "textures/z\n{\n\t{\n\t\tmap textures/z\n\t\trgbgen const 0.1 0.2 0.3\n\t}\n}",
            &mut host,
            Some("<shader>"),
            -1,
            None,
        )
        .expect("z compile");
        let m = &mats[0];
        let color = match &m.material.stages[0].color {
            crate::materials::material::ColorGenerator::Const { color } => fmt15(color.x),
            other => format!("{other:?}"),
        };
        let parsed = match &m.registered.definition.stages[0].stage.rgb_gen {
            crate::materials::material::ColorGenerator::Const { .. } => "const",
            other => {
                let _ = other;
                "other"
            }
        };
        got.push(format!("render-z|{parsed}|{color}|{parsed}"));
    }
    for parms in [
        Vec::<&str>::new(),
        vec!["sky", "water"],
        vec!["nolightmap", "fog", "nodrop"],
        vec!["LAVA", "slick", "water"],
        vec!["ladder", "nodraw", "hint", "clusterportal"],
        vec!["notag"],
        vec!["fog", "FOG"],
    ] {
        let f = shader_surface_flags(&parms.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        got.push(format!(
            "flags-{}|{},{},{}",
            parms.join("+"),
            f.surface,
            f.contents,
            if f.clear_solid { "true" } else { "false" }
        ));
    }
    got.push(format!(
        "defprof|{{\"detailTextures\":{},\"vertexLight\":{},\"uiFullscreen\":{},\"hardware\":\"{}\",\"iterator\":{{\"ignoreFastPath\":{},\"multitexture\":{},\"textureEnvAdd\":{},\"driver\":\"{}\"}}}}",
        default_shader_profile().detail_textures,
        default_shader_profile().vertex_light,
        default_shader_profile().ui_fullscreen,
        if default_shader_profile().hardware_permedia2 { "permedia2" } else { "generic" },
        default_shader_profile().iterator.ignore_fast_path,
        default_shader_profile().iterator.multitexture,
        default_shader_profile().iterator.texture_env_add,
        if default_shader_profile().iterator.driver_generic { "generic" } else { "voodoo" },
    ));
    {
        let input = crate::materials::material_finish::FinishImplicitShaderInput {
            kind: crate::materials::material_finish::ImplicitShaderKind::Dynamic,
            name: "implicit".to_string(),
            base_image: RegisteredShaderStage::Loaded {
                tmu: 0,
                binding: crate::materials::material::FinishedStageBinding::RetainCurrentTexture,
            },
            profile: default_shader_profile(),
            white_image: None,
            lightmap_index: None,
            lightmap_image: None,
        };
        let m = compile_implicit_material(&input);
        got.push(format!("implicit|{}", mt(&m)));
    }
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}

fn blend_name(f: crate::submissions::BlendFactor) -> &'static str {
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

fn wave_kind_name(w: &crate::materials::material::Waveform) -> &'static str {
    match w.kind {
        crate::materials::material::WaveKind::None => "none",
        crate::materials::material::WaveKind::Sin => "sin",
        crate::materials::material::WaveKind::Square => "square",
        crate::materials::material::WaveKind::Triangle => "triangle",
        crate::materials::material::WaveKind::Sawtooth => "sawtooth",
        crate::materials::material::WaveKind::InverseSawtooth => "invsawtooth",
        crate::materials::material::WaveKind::Noise => "noise",
    }
}

fn kind_name_wave(w: &crate::materials::material::Waveform) -> &'static str {
    wave_kind_name(w)
}
