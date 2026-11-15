// SPDX-License-Identifier: GPL-2.0-or-later
//! Shader compilation joins the Q3 parser state with shared render contracts.
//! Port of `src/materials/compile.ts`.

use crate::materials::material::{
    ParsedShaderStage, RegisteredExplicitShader, ShaderDefinition, ShaderRegistrationHost,
    SourceWaveFunction, SourceWaveStorage, VertexDeformation, WaveKind, Waveform,
};
use crate::materials::material_finish::{
    finish_shader, implicit_shader_input, FinishImplicitShaderInput, FinishShaderProfile,
    FinishedShader,
};
use crate::materials::material_iterator::MaterialIteratorProfile;
use crate::submissions::CullMode;

pub fn default_shader_profile() -> FinishShaderProfile {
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

/// `CompiledMaterial` in `materials/compile.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CompiledMaterial {
    pub registered: RegisteredExplicitShader,
    pub finished: FinishedShader,
    pub material: RenderMaterialQ3,
}

/// `RenderMaterial` q3 variant in `contracts/render.ts` (staged).
#[derive(Clone, Debug, PartialEq)]
pub struct RenderMaterialQ3 {
    pub name: String,
    pub stages: Vec<ContractShaderStage>,
    pub deformations: Vec<VertexDeformation>,
    pub surface_parameters: Vec<String>,
    pub sort: Option<f64>,
    pub cull: CullMode,
    pub polygon_offset: bool,
    pub no_mipmaps: bool,
    pub no_picmip: bool,
    pub entity_mergeable: bool,
    pub portal_range: f64,
    pub clamp_time: f64,
    pub sky: Option<crate::materials::material::SkyData>,
    pub fog: Option<crate::materials::material::FogData>,
    pub sun: Option<crate::materials::material::SunData>,
}

/// contracts `ShaderStage` in `contracts/render.ts` (staged).
#[derive(Clone, Debug, PartialEq)]
pub struct ContractShaderStage {
    pub map: crate::materials::material::ShaderMap,
    pub blend: (
        crate::submissions::BlendFactor,
        crate::submissions::BlendFactor,
    ),
    pub depth_test: crate::submissions::DepthTest,
    pub depth_write: bool,
    pub alpha_test: crate::submissions::AlphaTest,
    pub detail: bool,
    pub color: crate::materials::material::ColorGenerator,
    pub alpha: crate::materials::material::AlphaGenerator,
    pub coordinates: ContractTexCoordGenerator,
    pub modifiers: Vec<ContractTexCoordModifier>,
    pub source_state: ContractSourceState,
}

/// contracts `TexCoordGenerator` in `contracts/render.ts` (staged).
#[derive(Clone, Debug, PartialEq)]
pub enum ContractTexCoordGenerator {
    Texture,
    Lightmap,
    Environment,
    Vector {
        s: crate::vmath::Vec3f64,
        t: crate::vmath::Vec3f64,
    },
}

/// contracts `TexCoordModifier` in `contracts/render.ts` (staged).
#[derive(Clone, Debug, PartialEq)]
pub enum ContractTexCoordModifier {
    Scale {
        amount: crate::vmath::Vec2f64,
    },
    Scroll {
        amount: crate::vmath::Vec2f64,
    },
    Stretch {
        wave: Waveform,
    },
    Turb {
        wave: Waveform,
    },
    Rotate {
        degrees_per_second: f64,
    },
    Transform {
        matrix: [f64; 4],
        translation: crate::vmath::Vec2f64,
    },
    EntityTranslate,
    None,
}

/// contracts `ShaderStage["sourceState"]` in `contracts/render.ts`
/// (staged): parser fields with semantic waves.
#[derive(Clone, Debug, PartialEq)]
pub struct ContractSourceState {
    pub active: bool,
    pub state_bits: i64,
    pub rgb_gen: i64,
    pub alpha_gen: i64,
    pub tc_gen: i64,
    pub rgb_wave: Waveform,
    pub alpha_wave: Waveform,
    pub is_lightmap: bool,
    pub vertex_lightmap: bool,
}

fn semantic_wave(wave: &SourceWaveStorage) -> Waveform {
    let kind = match wave.func {
        SourceWaveFunction::None => WaveKind::None,
        SourceWaveFunction::Sin => WaveKind::Sin,
        SourceWaveFunction::Square => WaveKind::Square,
        SourceWaveFunction::Triangle => WaveKind::Triangle,
        SourceWaveFunction::Sawtooth => WaveKind::Sawtooth,
        SourceWaveFunction::InverseSawtooth => WaveKind::InverseSawtooth,
        SourceWaveFunction::Noise => WaveKind::Noise,
    };
    Waveform {
        kind,
        base: wave.base,
        amplitude: wave.amplitude,
        phase: wave.phase,
        frequency: wave.frequency,
    }
}

/// Retains parsed stages independently of FinishShader's optional pass collapse.
pub fn shader_render_material(definition: &ShaderDefinition) -> RenderMaterialQ3 {
    let stages: Vec<ContractShaderStage> = definition
        .stages
        .iter()
        .map(|stage: &ParsedShaderStage| {
            let modifiers: Vec<ContractTexCoordModifier> = stage
                .stage
                .tc_mods
                .iter()
                .map(|modifier| match modifier {
                    crate::materials::material::TexCoordModifier::Scale { amount } => {
                        ContractTexCoordModifier::Scale { amount: *amount }
                    }
                    crate::materials::material::TexCoordModifier::Scroll { amount } => {
                        ContractTexCoordModifier::Scroll { amount: *amount }
                    }
                    crate::materials::material::TexCoordModifier::Stretch { wave } => {
                        ContractTexCoordModifier::Stretch { wave: *wave }
                    }
                    crate::materials::material::TexCoordModifier::Turb { wave } => {
                        ContractTexCoordModifier::Turb { wave: *wave }
                    }
                    crate::materials::material::TexCoordModifier::Rotate { degrees_per_second } => {
                        ContractTexCoordModifier::Rotate {
                            degrees_per_second: *degrees_per_second,
                        }
                    }
                    crate::materials::material::TexCoordModifier::Transform {
                        m00,
                        m01,
                        m10,
                        m11,
                        translation,
                    } => ContractTexCoordModifier::Transform {
                        matrix: [*m00, *m01, *m10, *m11],
                        translation: *translation,
                    },
                    crate::materials::material::TexCoordModifier::EntityTranslate => {
                        ContractTexCoordModifier::EntityTranslate
                    }
                    crate::materials::material::TexCoordModifier::None => {
                        ContractTexCoordModifier::None
                    }
                })
                .collect();
            let coordinates = match &stage.stage.tc_gen {
                crate::materials::material::TexCoordGenerator::Texture => {
                    ContractTexCoordGenerator::Texture
                }
                crate::materials::material::TexCoordGenerator::Lightmap => {
                    ContractTexCoordGenerator::Lightmap
                }
                crate::materials::material::TexCoordGenerator::Environment => {
                    ContractTexCoordGenerator::Environment
                }
                crate::materials::material::TexCoordGenerator::Vector { s, t } => {
                    ContractTexCoordGenerator::Vector { s: *s, t: *t }
                }
            };
            ContractShaderStage {
                map: stage.stage.map.clone(),
                blend: stage.stage.blend,
                depth_test: stage.stage.depth_func,
                depth_write: stage.stage.depth_write,
                alpha_test: stage.stage.alpha_func,
                detail: stage.stage.detail,
                color: stage.stage.rgb_gen,
                alpha: stage.stage.alpha_gen,
                coordinates,
                modifiers,
                source_state: ContractSourceState {
                    active: stage.source_state.active,
                    state_bits: stage.source_state.state_bits,
                    rgb_gen: stage.source_state.rgb_gen as i64,
                    alpha_gen: stage.source_state.alpha_gen as i64,
                    tc_gen: stage.source_state.tc_gen as i64,
                    rgb_wave: semantic_wave(&stage.source_state.rgb_wave),
                    alpha_wave: semantic_wave(&stage.source_state.alpha_wave),
                    is_lightmap: stage.source_state.is_lightmap,
                    vertex_lightmap: stage.source_state.vertex_lightmap,
                },
            }
        })
        .collect();
    RenderMaterialQ3 {
        name: definition.name.clone(),
        stages,
        deformations: definition.deforms.clone(),
        surface_parameters: definition.surface_parms.clone(),
        sort: definition.sort.map(|v| v as f64),
        cull: definition.cull,
        polygon_offset: definition.polygon_offset,
        no_mipmaps: definition.no_mip_maps,
        no_picmip: definition.no_pic_mip,
        entity_mergeable: definition.entity_mergable,
        portal_range: definition.portal_range,
        clamp_time: definition.clamp_time,
        sky: definition.sky.clone(),
        fog: definition.fog.clone(),
        sun: definition.sun.clone(),
    }
}

/// `compileShaderScript` in `materials/compile.ts` (sync form; registration
/// is synchronous in this port).
pub fn compile_shader_script(
    text: &str,
    host: &mut dyn ShaderRegistrationHost,
    source: Option<&str>,
    lightmap_index: i64,
    profile: Option<&FinishShaderProfile>,
) -> Result<Vec<CompiledMaterial>, String> {
    let entries =
        crate::materials::material::inspect_shader_script(text, source.unwrap_or("<shader>"))
            .map_err(|error| format!("{error:?}"))?;
    let mut materials: Vec<CompiledMaterial> = Vec::new();
    for entry in &entries {
        let program = crate::materials::material::CompiledShaderRegistrationProgram {
            instructions: entry.instructions.clone(),
            terminal: entry.text_result.clone(),
        };
        let registered = program.register(host)?;
        let finished = finish_shader(&crate::materials::material_finish::FinishShaderInput {
            definition: registered.definition.clone(),
            images: registered.stages.clone(),
            lightmap_index,
            profile: profile.cloned().unwrap_or_else(default_shader_profile),
        });
        materials.push(CompiledMaterial {
            material: shader_render_material(&registered.definition),
            registered,
            finished,
        });
    }
    Ok(materials)
}

/// `SurfaceParameterFlags` in `materials/compile.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceParameterFlags {
    pub surface: u32,
    pub contents: u32,
    pub clear_solid: bool,
}

fn surface_flag(key: &str) -> i64 {
    match key {
        "nodamage" => 1,
        "slick" => 2,
        "sky" => 4,
        "ladder" => 8,
        "noimpact" => 0x10,
        "nomarks" => 0x20,
        "flesh" => 0x40,
        "nodraw" => 0x80,
        "hint" => 0x100,
        "nolightmap" => 0x400,
        "pointlight" => 0x800,
        "metalsteps" => 0x1000,
        "nosteps" => 0x2000,
        "nonsolid" => 0x4000,
        "lightfilter" => 0x8000,
        "alphashadow" => 0x10000,
        "nodlight" => 0x20000,
        "dust" => 0x40000,
        _ => 0,
    }
}

fn content_flag(key: &str) -> i64 {
    match key {
        "lava" => 8,
        "slime" => 16,
        "water" => 32,
        "fog" => 64,
        "areaportal" => 0x8000,
        "playerclip" => 0x10000,
        "monsterclip" => 0x20000,
        "clusterportal" => 0x100000,
        "donotenter" => 0x200000,
        "origin" => 0x1000000,
        "detail" => 0x8000000,
        "structural" => 0x10000000,
        "trans" => 0x20000000,
        "nodrop" => -2147483648i64,
        _ => 0,
    }
}

/** tr_shader.c retains clearSolid metadata but does not clear renderer contents. */
pub fn shader_surface_flags(parameters: &[String]) -> SurfaceParameterFlags {
    let mut surface = 0i64;
    let mut contents = 0i64;
    let mut clear_solid = false;
    for parameter in parameters {
        let key = parameter.to_lowercase();
        surface |= surface_flag(&key);
        contents |= content_flag(&key);
        clear_solid |= matches!(
            key.as_str(),
            "water"
                | "slime"
                | "lava"
                | "playerclip"
                | "monsterclip"
                | "nodrop"
                | "nonsolid"
                | "origin"
                | "areaportal"
                | "clusterportal"
                | "donotenter"
                | "fog"
        );
    }
    SurfaceParameterFlags {
        surface: (surface & 0xffff_ffff) as u32,
        contents: (contents & 0xffff_ffff) as u32,
        clear_solid,
    }
}

/** Implicit shaders retain the same definition and registered bundles as scripts. */
pub fn compile_implicit_material(input: &FinishImplicitShaderInput) -> CompiledMaterial {
    let prepared = implicit_shader_input(input);
    let registered = RegisteredExplicitShader {
        kind: crate::materials::material::ExplicitKind::Defined,
        definition: prepared.definition.clone(),
        stages: prepared.images.clone(),
        sky: None,
        failure: None,
    };
    CompiledMaterial {
        registered,
        finished: finish_shader(&prepared),
        material: shader_render_material(&prepared.definition),
    }
}

#[cfg(test)]
mod tests;
