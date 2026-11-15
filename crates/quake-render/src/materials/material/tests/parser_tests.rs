// SPDX-License-Identifier: GPL-2.0-or-later
//! Shader-parser golden tests; expectations in `parser_goldens.rs`.

use super::super::*;
use crate::materials::material::tests::parser_goldens::OBS;
use std::collections::HashMap;

fn js_num(value: f64) -> String {
    if value.is_nan() {
        return "null".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        };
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

fn parse_error_text(error: &ShaderParseError) -> String {
    format!(
        "ShaderParseError:{}:{}:{}: {}",
        error.source, error.line, error.column, error.message
    )
}

fn kind_of<T>(option: Option<&T>, f: impl FnOnce(&T) -> String) -> String {
    option.map(f).unwrap_or_else(|| "null".to_string())
}

fn generator(gen: &ColorGenerator) -> String {
    match gen {
        ColorGenerator::Identity => "identity".to_string(),
        ColorGenerator::IdentityLighting => "identitylighting".to_string(),
        ColorGenerator::Entity => "entity".to_string(),
        ColorGenerator::OneMinusEntity => "oneminusentity".to_string(),
        ColorGenerator::Vertex => "vertex".to_string(),
        ColorGenerator::ExactVertex => "exactvertex".to_string(),
        ColorGenerator::LightingDiffuse => "lightingdiffuse".to_string(),
        ColorGenerator::OneMinusVertex => "oneminusvertex".to_string(),
        ColorGenerator::Const { color } => format!(
            "const({},{},{})",
            js_num(color.x),
            js_num(color.y),
            js_num(color.z)
        ),
        ColorGenerator::Wave { wave } => format!(
            "wave({}/{}/{}/{}/{})",
            wave_kind_str(wave.kind),
            js_num(wave.base),
            js_num(wave.amplitude),
            js_num(wave.phase),
            js_num(wave.frequency)
        ),
    }
}

fn wave_kind_str(kind: WaveKind) -> &'static str {
    match kind {
        WaveKind::None => "none",
        WaveKind::Sin => "sin",
        WaveKind::Square => "square",
        WaveKind::Triangle => "triangle",
        WaveKind::Sawtooth => "sawtooth",
        WaveKind::InverseSawtooth => "inversesawtooth",
        WaveKind::Noise => "noise",
    }
}

fn alpha_generator(gen: &AlphaGenerator) -> String {
    match gen {
        AlphaGenerator::Identity => "identity".to_string(),
        AlphaGenerator::Entity => "entity".to_string(),
        AlphaGenerator::OneMinusEntity => "oneminusentity".to_string(),
        AlphaGenerator::Vertex => "vertex".to_string(),
        AlphaGenerator::LightingSpecular => "lightingspecular".to_string(),
        AlphaGenerator::OneMinusVertex => "oneminusvertex".to_string(),
        AlphaGenerator::Const { alpha } => format!("const({alpha})"),
        AlphaGenerator::Wave { wave } => format!(
            "wave({}/{}/{}/{}/{})",
            wave_kind_str(wave.kind),
            js_num(wave.base),
            js_num(wave.amplitude),
            js_num(wave.phase),
            js_num(wave.frequency)
        ),
        AlphaGenerator::Portal { range } => format!("portal({range})"),
    }
}

fn tc_generator(gen: &TexCoordGenerator) -> String {
    match gen {
        TexCoordGenerator::Texture => "texture".to_string(),
        TexCoordGenerator::Lightmap => "lightmap".to_string(),
        TexCoordGenerator::Environment => "environment".to_string(),
        TexCoordGenerator::Vector { s, t } => format!(
            "vector({},{},{},{},{},{})",
            js_num(s.x),
            js_num(s.y),
            js_num(s.z),
            js_num(t.x),
            js_num(t.y),
            js_num(t.z)
        ),
    }
}

fn tc_modifier(descriptor: &TexCoordModifier) -> String {
    match descriptor {
        TexCoordModifier::Scale { amount } => {
            format!("scale:{},{}", js_num(amount.x), js_num(amount.y))
        }
        TexCoordModifier::Scroll { amount } => {
            format!("scroll:{},{}", js_num(amount.x), js_num(amount.y))
        }
        TexCoordModifier::Stretch { .. } => "stretch:w".to_string(),
        TexCoordModifier::Turb { .. } => "turb:w".to_string(),
        TexCoordModifier::Rotate { degrees_per_second } => format!("rotate:{degrees_per_second}"),
        TexCoordModifier::Transform { .. } => "transform".to_string(),
        TexCoordModifier::EntityTranslate => "entitytranslate".to_string(),
        TexCoordModifier::None => "none".to_string(),
    }
}

fn source_stage_state(stage: &SourceShaderStageState) -> String {
    format!(
        "{}/{}/{}/{}/{}",
        stage.rgb_gen as i64,
        stage.alpha_gen as i64,
        stage.tc_gen as i64,
        stage.state_bits,
        u8::from(stage.is_lightmap)
    )
}

fn deform_json(deform: &VertexDeformation) -> String {
    match deform {
        VertexDeformation::ProjectionShadow => "{\"kind\":\"projectionshadow\"}".to_string(),
        VertexDeformation::AutoSprite => "{\"kind\":\"autosprite\"}".to_string(),
        VertexDeformation::AutoSprite2 => "{\"kind\":\"autosprite2\"}".to_string(),
        VertexDeformation::None => "{\"kind\":\"none\"}".to_string(),
        VertexDeformation::Text { index } => format!("{{\"kind\":\"text\",\"index\":{index}}}"),
        VertexDeformation::Wave { spread, wave } => format!(
            "{{\"kind\":\"wave\",\"spread\":{},\"wave\":{}}}",
            js_num(*spread),
            wave_json(wave)
        ),
        VertexDeformation::Normal {
            amplitude,
            frequency,
        } => format!(
            "{{\"kind\":\"normal\",\"amplitude\":{},\"frequency\":{}}}",
            js_num(*amplitude),
            js_num(*frequency)
        ),
        VertexDeformation::Move { direction, wave } => format!(
            "{{\"kind\":\"move\",\"direction\":{{\"x\":{},\"y\":{},\"z\":{}}},\"wave\":{}}}",
            js_num(direction.x),
            js_num(direction.y),
            js_num(direction.z),
            wave_json(wave)
        ),
        VertexDeformation::Bulge {
            width,
            height,
            speed,
        } => format!(
            "{{\"kind\":\"bulge\",\"width\":{},\"height\":{},\"speed\":{}}}",
            js_num(*width),
            js_num(*height),
            js_num(*speed)
        ),
    }
}

fn wave_json(wave: &Waveform) -> String {
    format!(
        "{{\"kind\":\"{}\",\"base\":{},\"amplitude\":{},\"phase\":{},\"frequency\":{}}}",
        wave_kind_str(wave.kind),
        js_num(wave.base),
        js_num(wave.amplitude),
        js_num(wave.phase),
        js_num(wave.frequency)
    )
}

fn describe(definition: &ShaderDefinition) -> String {
    let stages: Vec<String> = definition
        .stages
        .iter()
        .map(|parsed| {
            let stage = &parsed.stage;
            let map = match &stage.map {
                ShaderMap::Image { name, clamp } => {
                    format!("image:{name}{}", if *clamp { ":clamp" } else { "" })
                }
                ShaderMap::Lightmap => "lightmap".to_string(),
                ShaderMap::WhiteImage => "whiteimage".to_string(),
                ShaderMap::Animation { frequency, frames } => {
                    format!("animation:{}@{}", frames.join(","), js_num(*frequency))
                }
                ShaderMap::Video { name } => format!("video:{name}"),
                ShaderMap::None => "none".to_string(),
            };
            let blend = format!(
                "{}/{}",
                blend_factor_str(stage.blend.0),
                blend_factor_str(stage.blend.1)
            );
            let depth = format!(
                "{}{}",
                depth_str(stage.depth_func),
                if stage.depth_write { "+w" } else { "" }
            );
            let mut tc_part = tc_generator(&stage.tc_gen);
            let mods = stage
                .tc_mods
                .iter()
                .map(tc_modifier)
                .collect::<Vec<_>>()
                .join(",");
            if matches!(stage.tc_gen, TexCoordGenerator::Vector { .. }) {
                // oracle appends the vector dump after the plain generator name
                let printed = match &stage.tc_gen {
                    TexCoordGenerator::Vector { s, t } => {
                        format!(
                            "vector({},{},{},{},{},{})",
                            js_num(s.x),
                            js_num(s.y),
                            js_num(s.z),
                            js_num(t.x),
                            js_num(t.y),
                            js_num(t.z)
                        )
                    }
                    _ => unreachable!(),
                };
                tc_part = format!("{printed}");
            }
            [
                map,
                blend,
                depth,
                alpha_test_str(stage.alpha_func).to_string(),
                generator(&stage.rgb_gen),
                alpha_generator(&stage.alpha_gen),
                tc_part,
                mods,
                if stage.detail {
                    "D".to_string()
                } else {
                    "-".to_string()
                },
                source_stage_state(&parsed.source_state),
            ]
            .join("|")
        })
        .collect();
    [
        format!("name={}", definition.name),
        format!("stages={}", definition.stages.len()),
        stages.join(";"),
        format!("parms={}", definition.surface_parms.join(",")),
        format!("cull={}", cull_str(definition.cull)),
        format!(
            "sort={}",
            definition
                .sort
                .map(|sort| sort.to_string())
                .unwrap_or_else(|| "null".to_string())
        ),
        format!("sky={}", kind_of(definition.sky.as_ref(), sky_json)),
        format!("fog={}", kind_of(definition.fog.as_ref(), fog_json)),
        format!("sun={}", kind_of(definition.sun.as_ref(), sun_json)),
        format!(
            "deforms={}",
            definition
                .deforms
                .iter()
                .map(|deform| format!("{}{}", deform_kind_str(deform), deform_json(deform)))
                .collect::<Vec<_>>()
                .join(";")
        ),
        format!(
            "poly={},nomip={},nopic={},merge={},range={},clamp={}",
            definition.polygon_offset,
            definition.no_mip_maps,
            definition.no_pic_mip,
            definition.entity_mergable,
            js_num(definition.portal_range),
            js_num(definition.clamp_time)
        ),
        format!(
            "warn={}",
            definition
                .warnings
                .iter()
                .map(|warning| warning.message.trim().to_string())
                .collect::<Vec<_>>()
                .join(";")
        ),
        format!(
            "dir={}",
            definition
                .compiler_directives
                .iter()
                .map(|directive| format!("{}({})", directive.name, directive.arguments.join(" ")))
                .collect::<Vec<_>>()
                .join(";")
        ),
    ]
    .join("\n")
}

fn blend_factor_str(factor: BlendFactor) -> &'static str {
    match factor {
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

fn depth_str(depth: DepthTest) -> &'static str {
    match depth {
        DepthTest::LessEqual => "less-equal",
        DepthTest::Equal => "equal",
        DepthTest::Always => "always",
    }
}

fn alpha_test_str(alpha_test: AlphaTest) -> &'static str {
    match alpha_test {
        AlphaTest::None => "none",
        AlphaTest::Gt0 => "gt0",
        AlphaTest::Lt128 => "lt128",
        AlphaTest::Ge128 => "ge128",
    }
}

fn cull_str(cull: CullMode) -> &'static str {
    match cull {
        CullMode::None => "none",
        CullMode::Back => "back",
        CullMode::Front => "front",
    }
}

fn sky_json(sky: &SkyData) -> String {
    fn opt(value: &Option<String>) -> String {
        match value {
            Some(text) => format!("\"{text}\""),
            None => "null".to_string(),
        }
    }
    format!(
        "{{\"outerBox\":{},\"cloudHeight\":{},\"innerBox\":{}}}",
        opt(&sky.outer_box),
        js_num(sky.cloud_height),
        opt(&sky.inner_box)
    )
}

fn fog_json(fog: &FogData) -> String {
    format!(
        "{{\"color\":{{\"x\":{},\"y\":{},\"z\":{}}},\"depthForOpaque\":{}}}",
        js_num(fog.color.x),
        js_num(fog.color.y),
        js_num(fog.color.z),
        js_num(fog.depth_for_opaque)
    )
}

fn sun_json(sun: &SunData) -> String {
    format!(
        "{{\"color\":{{\"x\":{},\"y\":{},\"z\":{}}},\"intensity\":{},\"azimuth\":{},\"elevation\":{}}}",
        js_num(sun.color.x),
        js_num(sun.color.y),
        js_num(sun.color.z),
        js_num(sun.intensity),
        js_num(sun.azimuth),
        js_num(sun.elevation)
    )
}

fn deform_kind_str(deform: &VertexDeformation) -> &'static str {
    match deform {
        VertexDeformation::ProjectionShadow => "projectionshadow",
        VertexDeformation::AutoSprite => "autosprite",
        VertexDeformation::AutoSprite2 => "autosprite2",
        VertexDeformation::None => "none",
        VertexDeformation::Text { .. } => "text",
        VertexDeformation::Wave { .. } => "wave",
        VertexDeformation::Normal { .. } => "normal",
        VertexDeformation::Move { .. } => "move",
        VertexDeformation::Bulge { .. } => "bulge",
    }
}

fn wrap(body: &str) -> String {
    format!("shader\n{{\n{body}\n}}\n")
}

fn script(body: &str) -> String {
    wrap(body)
}

#[test]
fn goldens_match() {
    let mut observed: HashMap<String, String> = HashMap::new();
    let parse_one = |body: &str| -> Result<ShaderDefinition, ShaderParseError> {
        let defs = parse_shader_script(&script(body), "<shader>")?;
        Ok(defs[0].clone())
    };
    observed.insert(
        "basic".to_string(),
        describe(&parse_one("{\nmap textures/basic\n}").expect("basic")),
    );
    observed.insert(
        "blend".to_string(),
        describe(&parse_one(
            "{\nmap textures/a\nblendFunc GL_SRC_ALPHA GL_ONE_MINUS_SRC_ALPHA\nalphaGen portal 100\nrgbGen wave sin 0.5 0.25 0 1\n}",
        )
        .expect("blend")),
    );
    observed.insert(
        "lightmap".to_string(),
        describe(&parse_one(
            "{\nmap textures/b\nblendFunc add\ndepthFunc equal\nalphaFunc gt0\ntcGen vector ( 1 0 0 ) ( 0 1 0 )\ntcMod scale 2 3\ntcMod scroll 0.5 0.25\ntcMod rotate 90\n}",
        )
        .expect("lightmap")),
    );
    observed.insert(
        "multi".to_string(),
        describe(&parse_one(
            "surfaceparm trans\nsort additive\ncull none\ndeformVertexes autosprite2\n{\n\tanimMap 5 textures/f1 textures/f2 textures/f3\n}\n{\n\tclampMap textures/c\n}\n{\n\tmap $whiteimage\n}\n{\n\tmap $lightmap\n}\n{\n\tvideoMap textures/movie\n}",
        )
        .expect("multi")),
    );
    observed.insert(
        "skyfog".to_string(),
        describe(&parse_one(
            "skyParms env/outer 256 env/inner\nfogParms ( 0.1 0.2 0.3 ) 1000\nq3map_sun 1 0.9 0.8 1.2 135 -30\ndeformVertexes wave 100 sin 0 2 0 3\ndeformVertexes move 0 0 1 sin 0 1 0 1\ndeformVertexes normal 5 2\n{\n\tmap textures/sky\n}",
        )
        .expect("skyfog")),
    );
    observed.insert(
        "bulgetext".to_string(),
        describe(&parse_one(
            "deformVertexes bulge 10 20 30\ndeformVertexes text3\ndeformVertexes autosprite\n{\n\tmap textures/sky\n}",
        )
        .expect("bulgetext")),
    );
    observed.insert(
        "fifthdeform".to_string(),
        parse_error_text(
            &parse_one(
                "deformVertexes wave 10 sin 0 1 0 1\ndeformVertexes normal 1 1\ndeformVertexes autosprite\ndeformVertexes bulge 10 20 30\n{\n\tmap textures/x\n}",
            )
            .err()
            .expect("fifthdeform err"),
        ),
    );
    observed.insert(
        "unknown".to_string(),
        parse_error_text(
            &parse_shader_script("bad\n{\n{\nmap textures/x\nbogus 1\n}\n}\n", "<shader>")
                .err()
                .expect("unknown err"),
        ),
    );
    observed.insert(
        "inspect".to_string(),
        inspect_shader_script(
            "bad\n{\n{\nmap textures/x\nbogus 1\n}\n}\ngood\n{\n{\nmap textures/y\n}\n}\n",
            "<shader>",
        )
        .expect("inspect")
        .iter()
        .map(|entry| {
            let kind = match &entry.text_result {
                RegistrationTerminal::Accepted { .. } => "accepted",
                RegistrationTerminal::Rejected { .. } => "rejected",
            };
            format!("{}:{}", entry.name, kind)
        })
        .collect::<Vec<_>>()
        .join(","),
    );
    observed.insert(
        "empty".to_string(),
        parse_error_text(
            &parse_shader_script("empty\n{\n}\n", "<shader>")
                .err()
                .expect("empty err"),
        ),
    );
    observed.insert(
        "noclose".to_string(),
        parse_error_text(
            &parse_shader_script("x\n{\n{\nmap textures/x\n", "<shader>")
                .err()
                .expect("noclose err"),
        ),
    );
    observed.insert(
        "tcmod5".to_string(),
        parse_error_text(
            &parse_one("{\nmap textures/x\ntcmod scale 1 1\ntcmod scale 1 1\ntcmod scale 1 1\ntcmod scale 1 1\ntcmod scale 1 1\n}")
                .err()
                .expect("tcmod5 err"),
        ),
    );
    observed.insert(
        "warns".to_string(),
        describe(&parse_one(
            "{\nmap textures/x\nblendFunc GL_ZERO\nblendFunc bogus one\nrgbGen bogus\nalphaGen const 0.5\ntcGen bogus\ntcMod bogus\n}",
        )
        .expect("warns")),
    );
    observed.insert(
        "alphaconst".to_string(),
        parse_error_text(
            &parse_one("{\nmap textures/x\nalphaGen const 999999999999\n}")
                .err()
                .expect("alphaconst err"),
        ),
    );
    observed.insert(
        "missing".to_string(),
        parse_error_text(
            &parse_shader_script("m\n{\n{\nmap\n}\n}\n", "<shader>")
                .err()
                .expect("missing err"),
        ),
    );
    observed.insert(
        "directives".to_string(),
        describe(&parse_one(
            "nomipmaps\npolygonoffset\nentityMergable\nclampTime 2.5\nqer_editorimage textures/d\nq3map_nolightmap\ntessSize 100\nlight 3\n{\n\tmap textures/d\n}",
        )
        .expect("directives")),
    );
    for (key, expected) in OBS {
        assert_eq!(
            observed.get(*key).expect("observed key"),
            *expected,
            "key {key}"
        );
    }
}
