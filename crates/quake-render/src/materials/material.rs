// SPDX-License-Identifier: GPL-2.0-or-later
//! Shader stage types + evaluation (part of `src/materials/material.ts`).
//!
//! Carries the data model, name utilities, per-fragment evaluation
//! (`evaluateWaveform`, `evaluateTexCoords`, `stageState`), the shader
//! script parser, and the registration programs whose `register`
//! execution resolves stage/sky images, cinematics, sun and sky state
//! through a [`ShaderRegistrationHost`].

use crate::submissions::{AlphaTest, BlendFactor, CullMode, DepthTest, RenderState};
use crate::vmath::{Vec2f64, Vec3f64};
use quake_core::renderer_math::{inverse_sqrt32, renderer_sine};

/// `Waveform` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WaveKind {
    None,
    Sin,
    Square,
    Triangle,
    Sawtooth,
    InverseSawtooth,
    Noise,
}

/// `Waveform` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Waveform {
    pub kind: WaveKind,
    pub base: f64,
    pub amplitude: f64,
    pub phase: f64,
    pub frequency: f64,
}

/// `SourceWaveFunction` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SourceWaveFunction {
    None = 0,
    Sin = 1,
    Square = 2,
    Triangle = 3,
    Sawtooth = 4,
    InverseSawtooth = 5,
    Noise = 6,
}

/// `SourceColorGenerator` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SourceColorGenerator {
    Bad = 0,
    IdentityLighting = 1,
    Identity = 2,
    Entity = 3,
    OneMinusEntity = 4,
    ExactVertex = 5,
    Vertex = 6,
    OneMinusVertex = 7,
    Waveform = 8,
    LightingDiffuse = 9,
    Fog = 10,
    Const = 11,
}

/// `SourceAlphaGenerator` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SourceAlphaGenerator {
    Identity = 0,
    Skip = 1,
    Entity = 2,
    OneMinusEntity = 3,
    Vertex = 4,
    OneMinusVertex = 5,
    LightingSpecular = 6,
    Waveform = 7,
    Portal = 8,
    Const = 9,
}

/// `SourceTexCoordGenerator` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SourceTexCoordGenerator {
    Bad = 0,
    Identity = 1,
    Lightmap = 2,
    Texture = 3,
    EnvironmentMapped = 4,
    Fog = 5,
    Vector = 6,
}

/// `SourceWaveStorage` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceWaveStorage {
    pub func: SourceWaveFunction,
    pub base: f64,
    pub amplitude: f64,
    pub phase: f64,
    pub frequency: f64,
}

/// `SourceShaderStageState` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceShaderStageState {
    pub active: bool,
    pub state_bits: i64,
    pub rgb_gen: SourceColorGenerator,
    pub alpha_gen: SourceAlphaGenerator,
    pub tc_gen: SourceTexCoordGenerator,
    pub rgb_wave: SourceWaveStorage,
    pub alpha_wave: SourceWaveStorage,
    pub is_lightmap: bool,
    pub vertex_lightmap: bool,
}

/// `ColorGenerator` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColorGenerator {
    Identity,
    IdentityLighting,
    Entity,
    OneMinusEntity,
    Vertex,
    ExactVertex,
    LightingDiffuse,
    OneMinusVertex,
    Const { color: Vec3f64 },
    Wave { wave: Waveform },
}

/// `AlphaGenerator` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaGenerator {
    Identity,
    Entity,
    OneMinusEntity,
    Vertex,
    LightingSpecular,
    OneMinusVertex,
    Const { alpha: f64 },
    Wave { wave: Waveform },
    Portal { range: f64 },
}

/// `TexCoordGenerator` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TexCoordGenerator {
    Texture,
    Lightmap,
    Environment,
    Vector { s: Vec3f64, t: Vec3f64 },
}

/// `TexCoordModifier` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TexCoordModifier {
    Scale {
        amount: Vec2f64,
    },
    Scroll {
        amount: Vec2f64,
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
        m00: f64,
        m01: f64,
        m10: f64,
        m11: f64,
        translation: Vec2f64,
    },
    EntityTranslate,
    None,
}

/// `ShaderMap` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ShaderMap {
    Image { name: String, clamp: bool },
    Lightmap,
    WhiteImage,
    Animation { frequency: f64, frames: Vec<String> },
    Video { name: String },
    None,
}

/// `ShaderStage` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderStage {
    pub map: ShaderMap,
    pub blend: (BlendFactor, BlendFactor),
    pub depth_func: DepthTest,
    pub depth_write: bool,
    pub alpha_func: AlphaTest,
    pub detail: bool,
    pub rgb_gen: ColorGenerator,
    pub alpha_gen: AlphaGenerator,
    pub tc_gen: TexCoordGenerator,
    pub tc_mods: Vec<TexCoordModifier>,
}

/// `ParsedShaderStage` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedShaderStage {
    pub stage: ShaderStage,
    pub source_state: SourceShaderStageState,
}

/// `VertexDeformation` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VertexDeformation {
    ProjectionShadow,
    AutoSprite,
    AutoSprite2,
    None,
    Text { index: i64 },
    Wave { spread: f64, wave: Waveform },
    Normal { amplitude: f64, frequency: f64 },
    Move { direction: Vec3f64, wave: Waveform },
    Bulge { width: f64, height: f64, speed: f64 },
}

/// `ShaderDiagnostic` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderDiagnostic {
    pub source: String,
    pub line: i64,
    pub column: i64,
    pub message: String,
}

/// `ShaderParseError` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderParseError {
    pub source: String,
    pub line: i64,
    pub column: i64,
    pub message: String,
    pub reason: ShaderParseReason,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShaderParseReason {
    SourceRejection,
    Validation,
}

/// `stripShaderExtension` in `materials/material.ts`.
/// q_shared.c COM_StripExtension stops at the first dot, including directory dots.
pub fn strip_shader_extension(name: &str) -> &str {
    let end = name.find(['.', '\0']).unwrap_or(name.len());
    &name[..end]
}

/// `normalizeShaderName` in `materials/material.ts`.
/// A Q_stricmp lookup key. Path separators remain distinct in the comparison.
pub fn normalize_shader_name(name: &str) -> String {
    strip_shader_extension(name).to_ascii_lowercase()
}

/// `shaderNameHash` in `materials/material.ts`.
/// tr_shader.c generateHashValue folds separators only for bucket selection.
pub fn shader_name_hash(name: &str, size: usize) -> usize {
    let mut hash: i32 = 0;
    for (index, byte) in name.bytes().enumerate() {
        let mut letter = byte as i32;
        if letter == 0 || letter == 46 {
            break;
        }
        if (65..=90).contains(&letter) {
            letter += 32;
        }
        if letter == 92 {
            letter = 47;
        }
        if (128..=255).contains(&letter) {
            letter -= 256;
        }
        hash = hash.wrapping_add(letter.wrapping_mul((index + 119) as i32));
    }
    ((hash ^ (hash >> 10) ^ (hash >> 20)) & (size as i32 - 1)) as usize
}

/// `sameShaderName` in `materials/material.ts`.
/// q_shared.c Q_stricmp compares through NUL and folds only ASCII letters.
pub fn same_shader_name(first: &str, second: &str) -> bool {
    for index in 0..99999 {
        let mut a = if index < first.len() {
            first.as_bytes()[index] as i32
        } else {
            0
        };
        let mut b = if index < second.len() {
            second.as_bytes()[index] as i32
        } else {
            0
        };
        if (65..=90).contains(&a) {
            a += 32;
        }
        if (65..=90).contains(&b) {
            b += 32;
        }
        if a != b {
            return false;
        }
        if a == 0 {
            return true;
        }
    }
    true
}

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

/** EvalWaveForm uses a 1024-entry table, including the repeated sine endpoint. */
fn shader_table_index(value: f64) -> i64 {
    let integer = value.trunc();
    // The source's float-to-int conversion yields the x86 "integer indefinite" (INT_MIN) here, which masks to zero.
    if !integer.is_finite() || integer < -2147483648.0 || integer > 2147483647.0 {
        return 0;
    }
    (integer as i64) & 1023
}

fn finite_or_zero(value: f64) -> f64 {
    let single = fround(value);
    if single.is_finite() {
        single
    } else {
        0.0
    }
}

/// `evaluateWaveform` in `materials/material.ts`.
pub fn evaluate_waveform(wave: &Waveform, time: f64) -> Result<f64, String> {
    let phase = (wave.phase + (time * wave.frequency).rem_euclid(1.0)).rem_euclid(1.0);
    let index = shader_table_index(fround(fround(phase) * 1024.0));
    let value = match wave.kind {
        WaveKind::None => {
            return Err("EvalWaveForm does not support GF_NONE".to_string());
        }
        WaveKind::Sin => renderer_sine(index as i32) as f64,
        WaveKind::Square => {
            if index < 512 {
                1.0
            } else {
                -1.0
            }
        }
        WaveKind::Sawtooth => index as f64 / 1024.0,
        WaveKind::InverseSawtooth => 1.0 - index as f64 / 1024.0,
        WaveKind::Triangle => {
            if index < 256 {
                index as f64 / 256.0
            } else if index < 768 {
                2.0 - index as f64 / 256.0
            } else {
                index as f64 / 256.0 - 4.0
            }
        }
        WaveKind::Noise => {
            return Err("Noise waveforms require the renderer's seeded R_NoiseGet4f context; EvalWaveForm does not support GF_NOISE".to_string());
        }
    };
    Ok(fround(wave.base + fround(value * wave.amplitude)))
}

/// `TexCoordContext` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TexCoordContext {
    pub lightmap: Option<Vec2f64>,
    pub view_origin: Option<Vec3f64>,
    pub shader_tex_coord: Option<Vec2f64>,
}

fn dot3(a: Vec3f64, b: Vec3f64) -> f64 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

fn normalize_fast3(value: Vec3f64) -> Vec3f64 {
    let length = inverse_sqrt32(dot3(value, value) as f32) as f64;
    Vec3f64 {
        x: value.x * length,
        y: value.y * length,
        z: value.z * length,
    }
}

/// `evaluateTexCoords` in `materials/material.ts`.
pub fn evaluate_tex_coords(
    stage: &ShaderStage,
    uv: Vec2f64,
    position: Vec3f64,
    normal: Vec3f64,
    time: f64,
    context: &TexCoordContext,
) -> Result<Vec2f64, String> {
    evaluate_tex_coords_with_gen(stage, &stage.tc_gen, uv, position, normal, time, context)
}

/// Zero-allocation variant of [`evaluate_tex_coords`] that borrows `stage`
/// directly while overriding `tc_gen` without cloning `ShaderStage`.
pub fn evaluate_tex_coords_with_gen(
    stage: &ShaderStage,
    tc_gen: &TexCoordGenerator,
    uv: Vec2f64,
    position: Vec3f64,
    normal: Vec3f64,
    time: f64,
    context: &TexCoordContext,
) -> Result<Vec2f64, String> {
    let mut result = match tc_gen {
        TexCoordGenerator::Texture => uv,
        TexCoordGenerator::Lightmap => context
            .lightmap
            .ok_or_else(|| "Lightmap tcGen requires lightmap coordinates".to_string())?,
        TexCoordGenerator::Vector { s, t } => Vec2f64 {
            x: dot3(position, *s),
            y: dot3(position, *t),
        },
        TexCoordGenerator::Environment => {
            let view_origin = context.view_origin.ok_or_else(|| {
                "Environment tcGen requires the view origin in model coordinates".to_string()
            })?;
            let delta = Vec3f64 {
                x: view_origin.x - position.x,
                y: view_origin.y - position.y,
                z: view_origin.z - position.z,
            };
            let viewer = normalize_fast3(delta);
            let d = dot3(normal, viewer);
            let reflected_y = fround(fround(fround(normal.y * 2.0) * d) - viewer.y);
            let reflected_z = fround(fround(fround(normal.z * 2.0) * d) - viewer.z);
            Vec2f64 {
                x: 0.5 + reflected_y * 0.5,
                y: 0.5 - reflected_z * 0.5,
            }
        }
    };
    result = Vec2f64 {
        x: fround(result.x),
        y: fround(result.y),
    };
    for modifier in &stage.tc_mods {
        let Vec2f64 { x: s, y: t } = result;
        match modifier {
            TexCoordModifier::None => {
                return Ok(Vec2f64 {
                    x: fround(result.x),
                    y: fround(result.y),
                });
            }
            TexCoordModifier::Scale { amount } => {
                result = Vec2f64 {
                    x: s * amount.x,
                    y: t * amount.y,
                };
            }
            TexCoordModifier::Scroll { amount } => {
                let x = fround((amount.x * time).rem_euclid(1.0));
                let y = fround((amount.y * time).rem_euclid(1.0));
                result = Vec2f64 { x: s + x, y: t + y };
            }
            TexCoordModifier::EntityTranslate => {
                let shader_tex_coord = context
                    .shader_tex_coord
                    .ok_or_else(|| "entityTranslate requires entity shaderTexCoord".to_string())?;
                let x = fround((shader_tex_coord.x * time).rem_euclid(1.0));
                let y = fround((shader_tex_coord.y * time).rem_euclid(1.0));
                result = Vec2f64 { x: s + x, y: t + y };
            }
            TexCoordModifier::Transform {
                m00,
                m01,
                m10,
                m11,
                translation,
            } => {
                result = Vec2f64 {
                    x: fround(fround(s * m00) + fround(t * m10)) + translation.x,
                    y: fround(fround(s * m01) + fround(t * m11)) + translation.y,
                };
            }
            TexCoordModifier::Rotate { degrees_per_second } => {
                let phase = ((-degrees_per_second * time) / 360.0).rem_euclid(1.0);
                let index = shader_table_index(fround(fround(phase) * 1024.0));
                let sin = renderer_sine(index as i32) as f64;
                let cos = renderer_sine((index + 256) as i32) as f64;
                result = Vec2f64 {
                    x: fround(fround(s * cos) + fround(t * -sin))
                        + fround(0.5 - 0.5 * cos + 0.5 * sin),
                    y: fround(fround(s * sin) + fround(t * cos))
                        + fround(0.5 - 0.5 * sin - 0.5 * cos),
                };
            }
            TexCoordModifier::Stretch { wave } => {
                let denom = match wave.kind {
                    WaveKind::Noise => {
                        static NOISE: std::sync::OnceLock<crate::materials::deform::RendererNoise> =
                            std::sync::OnceLock::new();
                        let noise = NOISE.get_or_init(crate::materials::deform::RendererNoise::new);
                        fround(
                            wave.base
                                + fround(
                                    noise.sample(
                                        0.0,
                                        0.0,
                                        0.0,
                                        fround(fround(time + wave.phase) * wave.frequency),
                                    ) * wave.amplitude,
                                ),
                        )
                    }
                    WaveKind::None => fround(wave.base),
                    _ => evaluate_waveform(wave, time)?,
                };
                let safe_denom = if denom.abs() < 1e-6 {
                    if denom.is_sign_negative() {
                        -1e-6
                    } else {
                        1e-6
                    }
                } else {
                    denom
                };
                let scale = fround(1.0 / safe_denom);
                let translate = fround(0.5 - fround(0.5 * scale));
                result = Vec2f64 {
                    x: fround(fround(s * scale) + fround(t * 0.0)) + translate,
                    y: fround(fround(s * 0.0) + fround(t * scale)) + translate,
                };
            }
            TexCoordModifier::Turb { wave } => {
                let now =
                    fround((wave.phase + (time * wave.frequency).rem_euclid(1.0)).rem_euclid(1.0));
                let sx =
                    shader_table_index((fround(position.x + position.z) / 1024.0 + now) * 1024.0);
                let sy = shader_table_index((position.y / 1024.0 + now) * 1024.0);
                result = Vec2f64 {
                    x: s + fround(renderer_sine(sx as i32) as f64 * wave.amplitude),
                    y: t + fround(renderer_sine(sy as i32) as f64 * wave.amplitude),
                };
            }
        }
        result = Vec2f64 {
            x: fround(result.x),
            y: fround(result.y),
        };
    }
    Ok(Vec2f64 {
        x: finite_or_zero(result.x),
        y: finite_or_zero(result.y),
    })
}

/// `stageState` in `materials/material.ts`.
/// cull is the GL face to discard, matching tr_backend.c GL_Cull.
pub fn stage_state(stage: &ShaderStage, cull: CullMode) -> RenderState {
    RenderState {
        blend_source: stage.blend.0,
        blend_destination: stage.blend.1,
        depth_test: stage.depth_func,
        depth_write: stage.depth_write,
        alpha_test: stage.alpha_func,
        cull,
        depth_range: [0.0, 1.0],
        polygon_offset: None,
    }
}

/// `SourceImageRequest` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceImageRequest {
    pub name: String,
    pub mipmap: bool,
    pub allow_picmip: bool,
    pub wrap: ImageWrap,
}

/// `wrap` in `SourceImageRequest`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageWrap {
    Repeat,
    Clamp,
}

/// `RegisteredSun` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredSun {
    pub light: Vec3f64,
    pub direction: Vec3f64,
}

/// `ShaderDefinition["sky"]` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SkyData {
    pub outer_box: Option<String>,
    pub cloud_height: f64,
    pub inner_box: Option<String>,
}

/// `ShaderDefinition["fog"]` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct FogData {
    pub color: Vec3f64,
    pub depth_for_opaque: f64,
}

/// `ShaderDefinition["sun"]` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SunData {
    pub color: Vec3f64,
    pub intensity: f64,
    pub azimuth: f64,
    pub elevation: f64,
}

/// `ShaderDefinition` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderDefinition {
    pub name: String,
    pub stages: Vec<ParsedShaderStage>,
    pub surface_parms: Vec<String>,
    pub cull: CullMode,
    pub sort: Option<i64>,
    pub sky: Option<SkyData>,
    pub fog: Option<FogData>,
    pub sun: Option<SunData>,
    pub deforms: Vec<VertexDeformation>,
    pub polygon_offset: bool,
    pub no_mip_maps: bool,
    pub no_pic_mip: bool,
    pub entity_mergable: bool,
    pub portal_range: f64,
    pub clamp_time: f64,
    pub warnings: Vec<ShaderDiagnostic>,
    pub compiler_directives: Vec<CompilerDirective>,
}

/// One `compilerDirectives` entry in `ShaderDefinition`.
#[derive(Clone, Debug, PartialEq)]
pub struct CompilerDirective {
    pub name: String,
    pub arguments: Vec<String>,
}

/// `SourceSkyFaceName` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SkyFaceName {
    Rt,
    Bk,
    Lf,
    Ft,
    Up,
    Dn,
}

impl SkyFaceName {
    pub fn suffix(self) -> &'static str {
        match self {
            SkyFaceName::Rt => "rt",
            SkyFaceName::Bk => "bk",
            SkyFaceName::Lf => "lf",
            SkyFaceName::Ft => "ft",
            SkyFaceName::Up => "up",
            SkyFaceName::Dn => "dn",
        }
    }
}

/// `ShaderStageSlot` / `ShaderAnimationSlot` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageSlot(pub i64);

/// `StageImageTarget` in `materials/material.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StageImageTarget {
    Primary {
        stage: StageSlot,
    },
    Animation {
        stage: StageSlot,
        frame: StageSlot,
        count_after_success: i64,
    },
}

/// `RegistrationInstruction` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum RegistrationInstruction {
    Warning {
        message: String,
    },
    FindStageImage {
        request: SourceImageRequest,
        target: StageImageTarget,
        missing: ShaderDefinition,
    },
    SetAnimationFrequency {
        stage: StageSlot,
        frequency: f64,
    },
    BindWhite {
        stage: StageSlot,
    },
    BindLightmap {
        stage: StageSlot,
    },
    PlayVideo {
        stage: StageSlot,
        name: String,
    },
    FindSkyImage {
        box_outer: bool,
        face: SkyFaceName,
        request: SourceImageRequest,
    },
    InitializeSky {
        height: f64,
    },
    ApplySun {
        value: RegisteredSun,
    },
    Drop {
        message: String,
    },
}

/// `RegistrationTerminal` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum RegistrationTerminal {
    Accepted {
        definition: ShaderDefinition,
    },
    Rejected {
        partial: ShaderDefinition,
        error: ShaderParseError,
    },
}

/// `ShaderCatalogEntry` in `materials/material.ts` (the TS `program`
/// is the compiled registration program over `instructions` +
/// `text_result`; see [`ShaderCatalogEntry::program`]).
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderCatalogEntry {
    pub name: String,
    pub instructions: Vec<RegistrationInstruction>,
    pub text_result: RegistrationTerminal,
}

impl ShaderCatalogEntry {
    /// `ShaderCatalogEntry.program` in `materials/material.ts`
    /// (`CompiledShaderRegistrationProgram`).
    pub fn program(&self) -> CompiledShaderRegistrationProgram {
        CompiledShaderRegistrationProgram {
            instructions: self.instructions.clone(),
            terminal: self.text_result.clone(),
        }
    }

    /// `entry.program.register(host)` in `materials/compile.ts`:
    /// execute this entry's registration instructions against `host`
    /// (image resolve, cinematic play, sky/sun application).
    pub fn register(
        &self,
        host: &mut dyn ShaderRegistrationHost,
    ) -> Result<RegisteredExplicitShader, String> {
        self.program().register(host)
    }
}

/// `ShaderScriptInspection` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderScriptInspection {
    pub entries: Vec<ShaderCatalogEntry>,
}

/// `normalizeImageName` in `materials/material.ts`.
fn normalize_image_name(name: &str) -> String {
    if name.starts_with('*') {
        name.to_string()
    } else {
        name.replace('\\', "/").to_lowercase()
    }
}

fn source_wave(wave: &Waveform) -> SourceWaveStorage {
    let func = match wave.kind {
        WaveKind::None => SourceWaveFunction::None,
        WaveKind::Sin => SourceWaveFunction::Sin,
        WaveKind::Square => SourceWaveFunction::Square,
        WaveKind::Triangle => SourceWaveFunction::Triangle,
        WaveKind::Sawtooth => SourceWaveFunction::Sawtooth,
        WaveKind::InverseSawtooth => SourceWaveFunction::InverseSawtooth,
        WaveKind::Noise => SourceWaveFunction::Noise,
    };
    SourceWaveStorage {
        func,
        base: wave.base,
        amplitude: wave.amplitude,
        phase: wave.phase,
        frequency: wave.frequency,
    }
}

/// `sourceColorGenerator` in `materials/material.ts`.
fn source_color_generator(generator: &ColorGenerator) -> SourceColorGenerator {
    match generator {
        ColorGenerator::IdentityLighting => SourceColorGenerator::IdentityLighting,
        ColorGenerator::Identity => SourceColorGenerator::Identity,
        ColorGenerator::Entity => SourceColorGenerator::Entity,
        ColorGenerator::OneMinusEntity => SourceColorGenerator::OneMinusEntity,
        ColorGenerator::ExactVertex => SourceColorGenerator::ExactVertex,
        ColorGenerator::Vertex => SourceColorGenerator::Vertex,
        ColorGenerator::OneMinusVertex => SourceColorGenerator::OneMinusVertex,
        ColorGenerator::Wave { .. } => SourceColorGenerator::Waveform,
        ColorGenerator::LightingDiffuse => SourceColorGenerator::LightingDiffuse,
        ColorGenerator::Const { .. } => SourceColorGenerator::Const,
    }
}

/// `sourceAlphaGenerator` in `materials/material.ts`.
fn source_alpha_generator(generator: &AlphaGenerator) -> SourceAlphaGenerator {
    match generator {
        AlphaGenerator::Identity => SourceAlphaGenerator::Identity,
        AlphaGenerator::Entity => SourceAlphaGenerator::Entity,
        AlphaGenerator::OneMinusEntity => SourceAlphaGenerator::OneMinusEntity,
        AlphaGenerator::Vertex => SourceAlphaGenerator::Vertex,
        AlphaGenerator::LightingSpecular => SourceAlphaGenerator::LightingSpecular,
        AlphaGenerator::OneMinusVertex => SourceAlphaGenerator::OneMinusVertex,
        AlphaGenerator::Wave { .. } => SourceAlphaGenerator::Waveform,
        AlphaGenerator::Portal { .. } => SourceAlphaGenerator::Portal,
        AlphaGenerator::Const { .. } => SourceAlphaGenerator::Const,
    }
}

/// `sourceTexCoordGenerator` in `materials/material.ts`.
fn source_tex_coord_generator(generator: &TexCoordGenerator) -> SourceTexCoordGenerator {
    match generator {
        TexCoordGenerator::Texture => SourceTexCoordGenerator::Texture,
        TexCoordGenerator::Lightmap => SourceTexCoordGenerator::Lightmap,
        TexCoordGenerator::Environment => SourceTexCoordGenerator::EnvironmentMapped,
        TexCoordGenerator::Vector { .. } => SourceTexCoordGenerator::Vector,
    }
}

use crate::materials::source_state::{source_state_bits, SourceStateBit};
use quake_core::common_parse::{CommonParseCursor, CommonParseState, Token, Tokenizer};
use quake_core::numeric::native_atof;

/// Build state for the definition currently being parsed.
struct DefinitionBuilder {
    name: String,
    stages: Vec<ParsedShaderStage>,
    surface_parms: Vec<String>,
    deforms: Vec<VertexDeformation>,
    compiler_directives: Vec<CompilerDirective>,
    cull: CullMode,
    sort: Option<i64>,
    sky: Option<SkyData>,
    fog: Option<FogData>,
    sun: Option<SunData>,
    polygon_offset: bool,
    no_mip_maps: bool,
    no_pic_mip: bool,
    entity_mergable: bool,
    clamp_time: f64,
    warnings: Vec<ShaderDiagnostic>,
    portal_range: f64,
    current_stage: Option<ParsedShaderStage>,
}

impl DefinitionBuilder {
    fn new(name: String) -> DefinitionBuilder {
        DefinitionBuilder {
            name,
            stages: Vec::new(),
            surface_parms: Vec::new(),
            deforms: Vec::new(),
            compiler_directives: Vec::new(),
            cull: CullMode::Front,
            sort: None,
            sky: None,
            fog: None,
            sun: None,
            polygon_offset: false,
            no_mip_maps: false,
            no_pic_mip: false,
            entity_mergable: false,
            clamp_time: 0.0,
            warnings: Vec::new(),
            portal_range: 0.0,
            current_stage: None,
        }
    }

    fn definition(&self, partial: Option<ParsedShaderStage>) -> ShaderDefinition {
        let mut stages = self.stages.clone();
        if let Some(partial) = partial {
            stages.push(partial);
        }
        ShaderDefinition {
            name: self.name.clone(),
            stages,
            surface_parms: self.surface_parms.clone(),
            cull: self.cull,
            sort: self.sort,
            sky: self.sky.clone(),
            fog: self.fog.clone(),
            sun: self.sun.clone(),
            deforms: self.deforms.clone(),
            polygon_offset: self.polygon_offset,
            no_mip_maps: self.no_mip_maps,
            no_pic_mip: self.no_pic_mip,
            entity_mergable: self.entity_mergable,
            portal_range: self.portal_range,
            clamp_time: self.clamp_time,
            warnings: self.warnings.clone(),
            compiler_directives: self.compiler_directives.clone(),
        }
    }

    fn partial(&mut self, stage: ParsedShaderStage) -> ShaderDefinition {
        self.current_stage = Some(stage.clone());
        self.definition(Some(stage))
    }
}

struct ShaderParser {
    tokens: Tokenizer,
    common: CommonParseState,
    pending: Option<Token>,
    depth: i64,
    last_line: usize,
    last_column: usize,
    shader_name: String,
    registration_name: Option<String>,
    input: Option<(CommonParseCursor, Option<usize>)>,
    source: String,
    instructions: Vec<RegistrationInstruction>,
    collecting: bool,
}

impl ShaderParser {
    fn new(text: &str, source: &str, registration_name: Option<String>) -> ShaderParser {
        ShaderParser {
            tokens: Tokenizer::named(text, source),
            common: CommonParseState::new(),
            pending: None,
            depth: 0,
            last_line: 1,
            last_column: 1,
            shader_name: registration_name.clone().unwrap_or_default(),
            registration_name,
            input: None,
            source: source.to_string(),
            instructions: Vec::new(),
            collecting: false,
        }
    }

    fn parse_error(&self, message: &str) -> ShaderParseError {
        ShaderParseError {
            source: self.source.clone(),
            line: self.location().0 as i64,
            column: self.location().1 as i64,
            message: message.to_string(),
            reason: ShaderParseReason::SourceRejection,
        }
    }

    fn location(&self) -> (usize, usize) {
        (self.last_line, self.last_column)
    }

    fn fail(&self, message: &str) -> ShaderParseError {
        self.parse_error(message)
    }

    fn warn(&mut self, builder: &mut DefinitionBuilder, message: &str) {
        builder.warnings.push(ShaderDiagnostic {
            source: self.source.clone(),
            line: self.location().0 as i64,
            column: self.location().1 as i64,
            message: message.to_string(),
        });
        if self.collecting {
            self.instructions.push(RegistrationInstruction::Warning {
                message: message.to_string(),
            });
        }
    }

    fn reject(&mut self, builder: &mut DefinitionBuilder, message: &str) -> ShaderParseError {
        self.warn(builder, message);
        self.fail(message)
    }

    fn source_next(&mut self, allow_line_breaks: bool) -> Option<Token> {
        if self.input.is_none() {
            return self.tokens.next_token(allow_line_breaks).unwrap_or(None);
        }
        let input = self.input.as_mut().expect("input checked");
        input.0.set_offset(input.1);
        let value = self.common.parse(&mut input.0, allow_line_breaks);
        input.1 = input.0.offset();
        if value.is_empty() {
            None
        } else {
            Some(Token {
                value,
                line: (self.common.line() + 1) as usize,
                column: 1,
                quoted: false,
            })
        }
    }

    fn next(&mut self, allow_line_breaks: bool) -> Option<Token> {
        let was_pending = self.pending.is_some();
        let token = match self.pending.take() {
            Some(pending) => Some(pending),
            None => self.source_next(allow_line_breaks),
        };
        if let Some(token) = token {
            self.last_line = token.line;
            self.last_column = token.column;
            if !was_pending {
                if token.value.starts_with('{') {
                    self.depth += 1;
                }
                if token.value.starts_with('}') {
                    self.depth -= 1;
                }
            }
            Some(token)
        } else {
            None
        }
    }

    fn stage_parameter(
        &mut self,
        builder: &mut DefinitionBuilder,
        keyword: &str,
    ) -> Result<String, ShaderParseError> {
        let token = self.next(false);
        match token {
            Some(token) => Ok(token.value),
            None => Err(self.reject(
                builder,
                &format!(
                    "WARNING: missing parameter for '{keyword}' keyword in shader '{}'\n",
                    self.shader_name
                ),
            )),
        }
    }

    fn required(&mut self, allow_line_breaks: bool) -> Result<String, ShaderParseError> {
        match self.next(allow_line_breaks) {
            Some(token) => Ok(token.value),
            None => Err(self.fail("Missing shader parameter")),
        }
    }

    fn number(&mut self) -> Result<f64, ShaderParseError> {
        let required = self.required(false)?;
        Ok(self.source_atof(&required))
    }

    fn source_atof(&self, value: &str) -> f64 {
        fround(native_atof(value))
    }

    fn source_vector(
        &mut self,
        builder: &mut DefinitionBuilder,
        previous: Vec3f64,
    ) -> (Vec3f64, bool) {
        if self.next(false).is_none_or(|token| token.value != "(") {
            self.warn(
                builder,
                &format!(
                    "WARNING: missing parenthesis in shader '{}'\n",
                    self.shader_name
                ),
            );
            return (previous, false);
        }
        let mut value = previous;
        for field in ["x", "y", "z"] {
            match self.next(false) {
                None => {
                    self.warn(
                        builder,
                        &format!(
                            "WARNING: missing vector element in shader '{}'\n",
                            self.shader_name
                        ),
                    );
                    return (value, false);
                }
                Some(token) => {
                    let parsed = self.source_atof(&token.value);
                    match field {
                        "x" => value.x = parsed,
                        "y" => value.y = parsed,
                        _ => value.z = parsed,
                    }
                }
            }
        }
        if self.next(false).is_none_or(|token| token.value != ")") {
            self.warn(
                builder,
                &format!(
                    "WARNING: missing parenthesis in shader '{}'\n",
                    self.shader_name
                ),
            );
            return (value, false);
        }
        (value, true)
    }

    fn line_arguments(&mut self) -> Vec<String> {
        if let Some(input) = self.input.as_mut() {
            input.0.set_offset(input.1);
            self.common.skip_rest_of_line(&mut input.0);
            input.1 = input.0.offset();
            return Vec::new();
        }
        let mut args = Vec::new();
        loop {
            match self.next(false) {
                None => return args,
                Some(token) if token.value == "}" || token.value == "{" => {
                    self.pending = Some(token);
                    return args;
                }
                Some(token) => args.push(token.value),
            }
        }
    }

    fn source_line_value(&mut self) -> Option<String> {
        self.next(false).map(|token| token.value)
    }
}

impl ShaderParser {
    fn sun_directive(&mut self) -> (SunData, RegisteredSun) {
        let red = {
            let value = self.source_line_value().unwrap_or_default();
            self.source_atof(&value)
        };
        let green = {
            let value = self.source_line_value().unwrap_or_default();
            self.source_atof(&value)
        };
        let blue = {
            let value = self.source_line_value().unwrap_or_default();
            self.source_atof(&value)
        };
        let intensity = {
            let value = self.source_line_value().unwrap_or_default();
            self.source_atof(&value)
        };
        let azimuth = {
            let value = self.source_line_value().unwrap_or_default();
            self.source_atof(&value)
        };
        let elevation = {
            let value = self.source_line_value().unwrap_or_default();
            self.source_atof(&value)
        };
        let color = Vec3f64 {
            x: red,
            y: green,
            z: blue,
        };
        // TS: `scale3(normalize3(color), intensity)` with staged f32 rounding.
        let dot = fround(
            fround(fround(color.x * color.x) + fround(color.y * color.y))
                + fround(color.z * color.z),
        );
        let length = fround(dot.sqrt());
        let normalized = if length == 0.0 {
            color
        } else {
            let inv = fround(1.0 / length);
            Vec3f64 {
                x: fround(color.x * inv),
                y: fround(color.y * inv),
                z: fround(color.z * inv),
            }
        };
        let light = Vec3f64 {
            x: fround(normalized.x * intensity),
            y: fround(normalized.y * intensity),
            z: fround(normalized.z * intensity),
        };
        let azimuth_radians = fround(fround(azimuth / 180.0) * std::f64::consts::PI);
        let elevation_radians = fround(fround(elevation / 180.0) * std::f64::consts::PI);
        let direction = Vec3f64 {
            x: fround(azimuth_radians.cos() * elevation_radians.cos()),
            y: fround(azimuth_radians.sin() * elevation_radians.cos()),
            z: fround(elevation_radians.sin()),
        };
        (
            SunData {
                color,
                intensity,
                azimuth,
                elevation,
            },
            RegisteredSun { light, direction },
        )
    }

    fn sky_images(&mut self, box_outer: bool, base: &str, wrap: ImageWrap) {
        for face in [
            SkyFaceName::Rt,
            SkyFaceName::Bk,
            SkyFaceName::Lf,
            SkyFaceName::Ft,
            SkyFaceName::Up,
            SkyFaceName::Dn,
        ] {
            self.instructions
                .push(RegistrationInstruction::FindSkyImage {
                    box_outer,
                    face,
                    request: SourceImageRequest {
                        name: format!("{base}_{}.tga", face.suffix()),
                        mipmap: true,
                        allow_picmip: true,
                        wrap,
                    },
                });
        }
    }

    fn sky_directive(
        &mut self,
        builder: &mut DefinitionBuilder,
        previous: Option<SkyData>,
    ) -> Result<Option<SkyData>, ShaderParseError> {
        let outer_token = self.next(false);
        let Some(outer_token) = outer_token else {
            self.warn(
                builder,
                &format!(
                    "WARNING: 'skyParms' missing parameter in shader '{}'\n",
                    self.shader_name
                ),
            );
            return Ok(previous);
        };
        let outer_name = if outer_token.value == "-" {
            previous.as_ref().and_then(|sky| sky.outer_box.clone())
        } else {
            let name = normalize_image_name(&outer_token.value);
            self.sky_images(true, &outer_token.value, ImageWrap::Clamp);
            Some(name)
        };
        let height_token = self.next(false);
        let Some(height_token) = height_token else {
            self.warn(
                builder,
                &format!(
                    "WARNING: 'skyParms' missing parameter in shader '{}'\n",
                    self.shader_name
                ),
            );
            return Ok(match previous {
                Some(mut sky) => {
                    sky.outer_box = outer_name;
                    Some(sky)
                }
                None => None,
            });
        };
        let parsed_height = self.source_atof(&height_token.value);
        let cloud_height = if parsed_height == 0.0 {
            512.0
        } else {
            parsed_height
        };
        self.instructions
            .push(RegistrationInstruction::InitializeSky {
                height: cloud_height,
            });
        let inner_token = self.next(false);
        let Some(inner_token) = inner_token else {
            self.warn(
                builder,
                &format!(
                    "WARNING: 'skyParms' missing parameter in shader '{}'\n",
                    self.shader_name
                ),
            );
            return Ok(match previous {
                Some(mut sky) => {
                    sky.outer_box = outer_name;
                    sky.cloud_height = cloud_height;
                    Some(sky)
                }
                None => None,
            });
        };
        let inner_name = if inner_token.value == "-" {
            previous.as_ref().and_then(|sky| sky.inner_box.clone())
        } else {
            let name = normalize_image_name(&inner_token.value);
            self.sky_images(false, &inner_token.value, ImageWrap::Repeat);
            Some(name)
        };
        Ok(Some(SkyData {
            outer_box: outer_name,
            cloud_height,
            inner_box: inner_name,
        }))
    }

    fn wave(
        &mut self,
        builder: &mut DefinitionBuilder,
        previous: Option<Waveform>,
        missing: &str,
    ) -> Result<Waveform, ShaderParseError> {
        let token = self.next(false);
        let Some(token) = token else {
            self.warn(builder, missing);
            return match previous {
                Some(previous) => Ok(previous),
                None => Err(self.fail(missing)),
            };
        };
        let kind = match token.value.to_lowercase().as_str() {
            "sin" => WaveKind::Sin,
            "square" => WaveKind::Square,
            "triangle" => WaveKind::Triangle,
            "sawtooth" => WaveKind::Sawtooth,
            "inversesawtooth" => WaveKind::InverseSawtooth,
            "noise" => WaveKind::Noise,
            _ => {
                self.warn(
                    builder,
                    &format!(
                        "WARNING: invalid genfunc name '{}' in shader '{}'\n",
                        token.value, self.shader_name
                    ),
                );
                WaveKind::Sin
            }
        };
        let mut result = match previous {
            Some(previous) => Waveform { kind, ..previous },
            None => Waveform {
                kind,
                base: 0.0,
                amplitude: 0.0,
                phase: 0.0,
                frequency: 0.0,
            },
        };
        for field in ["base", "amplitude", "phase", "frequency"] {
            let value = self.next(false);
            let Some(value) = value else {
                self.warn(builder, missing);
                return match previous {
                    Some(_) => Ok(result),
                    None => Err(self.fail(missing)),
                };
            };
            self.pending = Some(value);
            let parsed = self.number()?;
            match field {
                "base" => result.base = parsed,
                "amplitude" => result.amplitude = parsed,
                "phase" => result.phase = parsed,
                _ => result.frequency = parsed,
            }
        }
        Ok(result)
    }

    fn rgb(
        &mut self,
        builder: &mut DefinitionBuilder,
        previous_wave: Waveform,
    ) -> Result<Option<ColorGenerator>, ShaderParseError> {
        let token = self.next(false);
        let Some(token) = token else {
            self.warn(
                builder,
                &format!(
                    "WARNING: missing parameters for rgbGen in shader '{}'\n",
                    self.shader_name
                ),
            );
            return Ok(None);
        };
        Ok(match token.value.to_lowercase().as_str() {
            "identity" => Some(ColorGenerator::Identity),
            "identitylighting" => Some(ColorGenerator::IdentityLighting),
            "entity" => Some(ColorGenerator::Entity),
            "oneminusentity" => Some(ColorGenerator::OneMinusEntity),
            "vertex" => Some(ColorGenerator::Vertex),
            "exactvertex" => Some(ColorGenerator::ExactVertex),
            "lightingdiffuse" => Some(ColorGenerator::LightingDiffuse),
            "oneminusvertex" => Some(ColorGenerator::OneMinusVertex),
            "const" => {
                let (color, _) = self.source_vector(
                    builder,
                    Vec3f64 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                );
                Some(ColorGenerator::Const { color })
            }
            "wave" => Some(ColorGenerator::Wave {
                wave: self.wave(
                    builder,
                    Some(previous_wave),
                    format!(
                        "WARNING: missing waveform parm in shader '{}
",
                        self.shader_name
                    )
                    .as_str(),
                )?,
            }),
            _ => {
                self.warn(
                    builder,
                    &format!(
                        "WARNING: unknown rgbGen parameter '{}' in shader '{}'\n",
                        token.value, self.shader_name
                    ),
                );
                None
            }
        })
    }

    fn alpha(
        &mut self,
        builder: &mut DefinitionBuilder,
        previous_wave: Waveform,
    ) -> Result<Option<AlphaGenerator>, ShaderParseError> {
        let token = self.next(false);
        let Some(token) = token else {
            self.warn(
                builder,
                &format!(
                    "WARNING: missing parameters for alphaGen in shader '{}'\n",
                    self.shader_name
                ),
            );
            return Ok(None);
        };
        Ok(match token.value.to_lowercase().as_str() {
            "identity" => Some(AlphaGenerator::Identity),
            "entity" => Some(AlphaGenerator::Entity),
            "oneminusentity" => Some(AlphaGenerator::OneMinusEntity),
            "vertex" => Some(AlphaGenerator::Vertex),
            "lightingspecular" => Some(AlphaGenerator::LightingSpecular),
            "oneminusvertex" => Some(AlphaGenerator::OneMinusVertex),
            "const" => {
                let alpha = native_atof(&self.source_line_value().unwrap_or_default());
                let integer = (255.0 * alpha).trunc();
                if !integer.is_finite() || integer < -2147483648.0 || integer > 2147483647.0 {
                    return Err(ShaderParseError {
                        source: self.source.clone(),
                        line: self.location().0 as i64,
                        column: self.location().1 as i64,
                        message: "alphaGen const reaches undefined source byte conversion"
                            .to_string(),
                        reason: ShaderParseReason::Validation,
                    });
                }
                Some(AlphaGenerator::Const { alpha })
            }
            "wave" => Some(AlphaGenerator::Wave {
                wave: self.wave(
                    builder,
                    Some(previous_wave),
                    format!(
                        "WARNING: missing waveform parm in shader '{}
",
                        self.shader_name
                    )
                    .as_str(),
                )?,
            }),
            "portal" => match self.next(false) {
                None => {
                    builder.portal_range = 256.0;
                    self.warn(
                            builder,
                            &format!(
                                "WARNING: missing range parameter for alphaGen portal in shader '{}', defaulting to 256\n",
                                self.shader_name
                            ),
                        );
                    Some(AlphaGenerator::Portal { range: 256.0 })
                }
                Some(token) => {
                    self.pending = Some(token);
                    let range = self.number()?;
                    builder.portal_range = range;
                    Some(AlphaGenerator::Portal { range })
                }
            },
            _ => {
                self.warn(
                    builder,
                    &format!(
                        "WARNING: unknown alphaGen parameter '{}' in shader '{}'\n",
                        token.value, self.shader_name
                    ),
                );
                None
            }
        })
    }

    fn tc_gen(
        &mut self,
        builder: &mut DefinitionBuilder,
        vectors: TexCoordGenerator,
    ) -> Result<Option<TexCoordGenerator>, ShaderParseError> {
        let token = self.next(false);
        let Some(token) = token else {
            self.warn(
                builder,
                &format!(
                    "WARNING: missing texgen parm in shader '{}'\n",
                    self.shader_name
                ),
            );
            return Ok(None);
        };
        Ok(match token.value.to_lowercase().as_str() {
            "environment" => Some(TexCoordGenerator::Environment),
            "lightmap" => Some(TexCoordGenerator::Lightmap),
            "texture" | "base" => Some(TexCoordGenerator::Texture),
            "vector" => {
                let (s, _) = match vectors {
                    TexCoordGenerator::Vector { s, .. } => (s, ()),
                    _ => (Vec3f64::default(), ()),
                };
                let (t, _) = match vectors {
                    TexCoordGenerator::Vector { t, .. } => (t, ()),
                    _ => (Vec3f64::default(), ()),
                };
                let (s, _) = self.source_vector(builder, s);
                let (t, _) = self.source_vector(builder, t);
                Some(TexCoordGenerator::Vector { s, t })
            }
            _ => {
                self.warn(
                    builder,
                    &format!(
                        "WARNING: unknown texgen parm in shader '{}'\n",
                        self.shader_name
                    ),
                );
                None
            }
        })
    }
}

impl ShaderParser {
    fn tc_mod(
        &mut self,
        builder: &mut DefinitionBuilder,
    ) -> Result<TexCoordModifier, ShaderParseError> {
        let token_raw = self
            .next(false)
            .map(|token| token.value)
            .unwrap_or_default();
        let kind = token_raw.to_lowercase();
        let mut count = 0;
        let mut number = || -> Result<f64, ShaderParseError> {
            match self.next(false) {
                Some(token) => {
                    count += 1;
                    Ok(self.source_atof(&token.value))
                }
                None => {
                    let label = match kind.as_str() {
                        "scale" => "scale parms",
                        "scroll" => "scale scroll parms",
                        "transform" => "transform parms",
                        "turb" => {
                            if count == 0 {
                                "tcMod turb parms"
                            } else {
                                "tcMod turb"
                            }
                        }
                        _ => "tcMod rotate parms",
                    };
                    let message = format!(
                        "WARNING: missing {label} in shader '{}'\n",
                        self.shader_name
                    );
                    self.warn(builder, &message);
                    Err(self.fail(&message))
                }
            }
        };
        match kind.as_str() {
            "scale" | "scroll" => {
                let x = number()?;
                let y = number()?;
                let amount = v2f(x, y);
                Ok(if kind == "scale" {
                    TexCoordModifier::Scale { amount }
                } else {
                    TexCoordModifier::Scroll { amount }
                })
            }
            "stretch" => {
                let missing = format!(
                    "WARNING: missing stretch parms in shader '{}'\n",
                    self.shader_name
                );
                Ok(TexCoordModifier::Stretch {
                    wave: self.wave(builder, None, &missing)?,
                })
            }
            "turb" => {
                let base = number()?;
                let amplitude = number()?;
                let phase = number()?;
                let frequency = number()?;
                Ok(TexCoordModifier::Turb {
                    wave: Waveform {
                        kind: WaveKind::Sin,
                        base,
                        amplitude,
                        phase,
                        frequency,
                    },
                })
            }
            "rotate" => Ok(TexCoordModifier::Rotate {
                degrees_per_second: number()?,
            }),
            "transform" => {
                let m00 = number()?;
                let m01 = number()?;
                let m10 = number()?;
                let m11 = number()?;
                let tx = number()?;
                let ty = number()?;
                Ok(TexCoordModifier::Transform {
                    m00,
                    m01,
                    m10,
                    m11,
                    translation: v2f(tx, ty),
                })
            }
            "entitytranslate" => Ok(TexCoordModifier::EntityTranslate),
            _ => {
                self.warn(
                    builder,
                    &format!(
                        "WARNING: unknown tcMod '{token_raw}' in shader '{}'\n",
                        self.shader_name
                    ),
                );
                Ok(TexCoordModifier::None)
            }
        }
    }

    fn blend_factor(
        &mut self,
        builder: &mut DefinitionBuilder,
        value: &str,
        destination: bool,
    ) -> (BlendFactor, i64) {
        let name = value.to_lowercase();
        let zero = if destination {
            SourceStateBit::DstBlendZero.value()
        } else {
            SourceStateBit::SrcBlendZero.value()
        };
        let one = if destination {
            SourceStateBit::DstBlendOne.value()
        } else {
            SourceStateBit::SrcBlendOne.value()
        };
        match name.as_str() {
            "gl_zero" => (BlendFactor::Zero, zero),
            "gl_one" => (BlendFactor::One, one),
            "gl_src_alpha" => (
                BlendFactor::SrcAlpha,
                if destination {
                    SourceStateBit::DstBlendSrcAlpha.value()
                } else {
                    SourceStateBit::SrcBlendSrcAlpha.value()
                },
            ),
            "gl_one_minus_src_alpha" => (
                BlendFactor::OneMinusSrcAlpha,
                if destination {
                    SourceStateBit::DstBlendOneMinusSrcAlpha.value()
                } else {
                    SourceStateBit::SrcBlendOneMinusSrcAlpha.value()
                },
            ),
            "gl_dst_alpha" => (
                BlendFactor::DstAlpha,
                if destination {
                    SourceStateBit::DstBlendDstAlpha.value()
                } else {
                    SourceStateBit::SrcBlendDstAlpha.value()
                },
            ),
            "gl_one_minus_dst_alpha" => (
                BlendFactor::OneMinusDstAlpha,
                if destination {
                    SourceStateBit::DstBlendOneMinusDstAlpha.value()
                } else {
                    SourceStateBit::SrcBlendOneMinusDstAlpha.value()
                },
            ),
            "gl_dst_color" if !destination => (
                BlendFactor::DstColor,
                SourceStateBit::SrcBlendDstColor.value(),
            ),
            "gl_one_minus_dst_color" if !destination => (
                BlendFactor::OneMinusDstColor,
                SourceStateBit::SrcBlendOneMinusDstColor.value(),
            ),
            "gl_src_alpha_saturate" if !destination => (
                BlendFactor::SrcAlphaSaturate,
                SourceStateBit::SrcBlendAlphaSaturate.value(),
            ),
            "gl_src_color" if destination => (
                BlendFactor::SrcColor,
                SourceStateBit::DstBlendSrcColor.value(),
            ),
            "gl_one_minus_src_color" if destination => (
                BlendFactor::OneMinusSrcColor,
                SourceStateBit::DstBlendOneMinusSrcColor.value(),
            ),
            _ => {
                self.warn(
                    builder,
                    &format!("WARNING: unknown blend mode '{value}' in shader '{}', substituting GL_ONE\n", self.shader_name),
                );
                (BlendFactor::One, one)
            }
        }
    }

    fn blend(
        &mut self,
        builder: &mut DefinitionBuilder,
        previous: (BlendFactor, BlendFactor),
        previous_destination_bits: i64,
    ) -> Result<((BlendFactor, BlendFactor), i64, i64, bool), ShaderParseError> {
        let value = self.required(true)?;
        Ok(match value.to_lowercase().as_str() {
            "add" => (
                (BlendFactor::One, BlendFactor::One),
                SourceStateBit::SrcBlendOne.value(),
                SourceStateBit::DstBlendOne.value(),
                true,
            ),
            "filter" => (
                (BlendFactor::DstColor, BlendFactor::Zero),
                SourceStateBit::SrcBlendDstColor.value(),
                SourceStateBit::DstBlendZero.value(),
                true,
            ),
            "blend" => (
                (BlendFactor::SrcAlpha, BlendFactor::OneMinusSrcAlpha),
                SourceStateBit::SrcBlendSrcAlpha.value(),
                SourceStateBit::DstBlendOneMinusSrcAlpha.value(),
                true,
            ),
            _ => {
                let (source, source_bits) = self.blend_factor(builder, &value, false);
                match self.next(false) {
                    None => {
                        self.warn(
                            builder,
                            &format!(
                                "WARNING: missing parm for blendFunc in shader '{}'\n",
                                self.shader_name
                            ),
                        );
                        (
                            (source, previous.1),
                            source_bits,
                            previous_destination_bits,
                            false,
                        )
                    }
                    Some(token) => {
                        let (destination, destination_bits) =
                            self.blend_factor(builder, &token.value, true);
                        ((source, destination), source_bits, destination_bits, true)
                    }
                }
            }
        })
    }
}

fn v2f(x: f64, y: f64) -> Vec2f64 {
    Vec2f64 { x, y }
}

struct StageLocals {
    map: ShaderMap,
    blend: (BlendFactor, BlendFactor),
    source_blend_bits: i64,
    destination_blend_bits: i64,
    depth_func: DepthTest,
    depth_write: bool,
    explicit_depth_write: bool,
    alpha_func: AlphaTest,
    detail: bool,
    rgb_gen: Option<ColorGenerator>,
    alpha_gen: AlphaGenerator,
    tc_gen: Option<TexCoordGenerator>,
    tc_vectors: TexCoordGenerator,
    raw_rgb_gen: SourceColorGenerator,
    raw_alpha_gen: SourceAlphaGenerator,
    raw_tc_gen: SourceTexCoordGenerator,
    rgb_wave: Waveform,
    alpha_wave: Waveform,
    is_lightmap: bool,
    animation_count: i64,
    tc_mods: Vec<TexCoordModifier>,
}

impl StageLocals {
    fn new() -> StageLocals {
        StageLocals {
            map: ShaderMap::None,
            blend: (BlendFactor::One, BlendFactor::Zero),
            source_blend_bits: 0,
            destination_blend_bits: 0,
            depth_func: DepthTest::LessEqual,
            depth_write: true,
            explicit_depth_write: false,
            alpha_func: AlphaTest::None,
            detail: false,
            rgb_gen: None,
            alpha_gen: AlphaGenerator::Identity,
            tc_gen: None,
            tc_vectors: TexCoordGenerator::Vector {
                s: Vec3f64::default(),
                t: Vec3f64::default(),
            },
            raw_rgb_gen: SourceColorGenerator::Bad,
            raw_alpha_gen: SourceAlphaGenerator::Identity,
            raw_tc_gen: SourceTexCoordGenerator::Bad,
            rgb_wave: Waveform {
                kind: WaveKind::None,
                base: 0.0,
                amplitude: 0.0,
                phase: 0.0,
                frequency: 0.0,
            },
            alpha_wave: Waveform {
                kind: WaveKind::None,
                base: 0.0,
                amplitude: 0.0,
                phase: 0.0,
                frequency: 0.0,
            },
            is_lightmap: false,
            animation_count: 0,
            tc_mods: Vec::new(),
        }
    }

    fn value(&self, completed: bool) -> ParsedShaderStage {
        let mut stage_rgb_gen = self.rgb_gen.unwrap_or(ColorGenerator::IdentityLighting);
        let mut stage_raw_rgb_gen = self.raw_rgb_gen;
        let stage_tc_gen = self.tc_gen.unwrap_or({
            if self.is_lightmap {
                TexCoordGenerator::Lightmap
            } else {
                TexCoordGenerator::Texture
            }
        });
        let mut stage_blend = self.blend;
        let mut stage_depth_func = self.depth_func;
        let mut stage_depth_write = self.depth_write;
        let mut stage_alpha_func = self.alpha_func;
        let mut stage_raw_alpha_gen = self.raw_alpha_gen;
        let mut state_bits = 0;
        if completed {
            if self.rgb_gen.is_none() {
                stage_rgb_gen = if self.source_blend_bits == 0
                    || self.source_blend_bits == SourceStateBit::SrcBlendOne.value()
                    || self.source_blend_bits == SourceStateBit::SrcBlendSrcAlpha.value()
                {
                    ColorGenerator::IdentityLighting
                } else {
                    ColorGenerator::Identity
                };
                stage_raw_rgb_gen = source_color_generator(&stage_rgb_gen);
            }
            let mut blend_bits = self.source_blend_bits | self.destination_blend_bits;
            if self.source_blend_bits == SourceStateBit::SrcBlendOne.value()
                && self.destination_blend_bits == SourceStateBit::DstBlendZero.value()
            {
                blend_bits = 0;
                stage_depth_write = true;
            }
            state_bits = blend_bits
                | source_state_bits(
                    stage_depth_func,
                    stage_depth_write,
                    None,
                    stage_alpha_func,
                    false,
                    true,
                )
                .expect("state bits");
            // ParseStage accidentally compares alphaGen_t to CGEN_IDENTITY (numeric 2).
            if stage_raw_alpha_gen == SourceAlphaGenerator::Entity
                && (stage_raw_rgb_gen == SourceColorGenerator::Identity
                    || stage_raw_rgb_gen == SourceColorGenerator::LightingDiffuse)
            {
                stage_raw_alpha_gen = SourceAlphaGenerator::Skip;
            }
        } else {
            // ParseStage keeps these in locals and writes stateBits only after the closing brace.
            stage_blend = (BlendFactor::One, BlendFactor::Zero);
            stage_depth_func = DepthTest::LessEqual;
            stage_depth_write = false;
            stage_alpha_func = AlphaTest::None;
        }
        ParsedShaderStage {
            stage: ShaderStage {
                map: self.map.clone(),
                blend: stage_blend,
                depth_func: stage_depth_func,
                depth_write: stage_depth_write,
                alpha_func: stage_alpha_func,
                detail: self.detail,
                rgb_gen: stage_rgb_gen,
                alpha_gen: self.alpha_gen,
                tc_gen: stage_tc_gen,
                tc_mods: self.tc_mods.clone(),
            },
            source_state: SourceShaderStageState {
                active: true,
                state_bits,
                rgb_gen: stage_raw_rgb_gen,
                alpha_gen: stage_raw_alpha_gen,
                tc_gen: self.raw_tc_gen,
                rgb_wave: source_wave(&self.rgb_wave),
                alpha_wave: source_wave(&self.alpha_wave),
                is_lightmap: self.is_lightmap,
                vertex_lightmap: false,
            },
        }
    }
}

impl ShaderParser {
    #[allow(clippy::too_many_arguments)]
    fn stage(
        &mut self,
        slot: StageSlot,
        no_mip_maps: bool,
        no_pic_mip: bool,
        builder: &mut DefinitionBuilder,
    ) -> Result<ParsedShaderStage, ShaderParseError> {
        let mut locals = StageLocals::new();
        builder.partial(locals.value(false));
        loop {
            let token = match self.next(true) {
                Some(token) => token,
                None => return Err(self.reject(builder, "WARNING: no matching '}' found\n")),
            };
            let keyword = token.value.to_lowercase();
            if keyword.starts_with('}') {
                let result = locals.value(true);
                builder.partial(result.clone());
                return Ok(result);
            }
            match keyword.as_str() {
                "map" | "clampmap" => {
                    let source_name = self.stage_parameter(builder, &keyword)?;
                    let name = normalize_image_name(&source_name);
                    let wrap = if keyword == "clampmap" {
                        ImageWrap::Clamp
                    } else {
                        ImageWrap::Repeat
                    };
                    if keyword == "map" && name == "$lightmap" {
                        locals.map = ShaderMap::Lightmap;
                        locals.is_lightmap = true;
                        builder.partial(locals.value(false));
                        self.instructions
                            .push(RegistrationInstruction::BindLightmap { stage: slot });
                    } else if keyword == "map" && name == "$whiteimage" {
                        locals.map = ShaderMap::WhiteImage;
                        builder.partial(locals.value(false));
                        self.instructions
                            .push(RegistrationInstruction::BindWhite { stage: slot });
                    } else {
                        locals.map = ShaderMap::Image {
                            name: name.clone(),
                            clamp: wrap == ImageWrap::Clamp,
                        };
                        let snapshot = builder.partial(locals.value(false));
                        self.instructions
                            .push(RegistrationInstruction::FindStageImage {
                                request: SourceImageRequest {
                                    name: source_name.clone(),
                                    mipmap: !no_mip_maps,
                                    allow_picmip: !no_pic_mip,
                                    wrap,
                                },
                                target: StageImageTarget::Primary { stage: slot },
                                missing: snapshot,
                            });
                    }
                }
                "animmap" => {
                    let frequency_parameter = self.stage_parameter(builder, "animMmap")?;
                    let frequency = self.source_atof(&frequency_parameter);
                    self.instructions
                        .push(RegistrationInstruction::SetAnimationFrequency {
                            stage: slot,
                            frequency,
                        });
                    let mut frames: Vec<String> = Vec::new();
                    locals.map = ShaderMap::Animation {
                        frequency,
                        frames: Vec::new(),
                    };
                    while let Some(token) = self.next(false) {
                        if self.input.is_none() && (token.value == "}" || token.value == "{") {
                            self.pending = Some(token);
                            break;
                        }
                        if frames.len() < 8 {
                            frames.push(normalize_image_name(&token.value));
                        }
                        locals.map = ShaderMap::Animation {
                            frequency,
                            frames: frames.clone(),
                        };
                        if locals.animation_count >= 8 {
                            continue;
                        }
                        let snapshot = builder.partial(locals.value(false));
                        let frame = StageSlot(locals.animation_count);
                        locals.animation_count += 1;
                        self.instructions
                            .push(RegistrationInstruction::FindStageImage {
                                request: SourceImageRequest {
                                    name: token.value.clone(),
                                    mipmap: !no_mip_maps,
                                    allow_picmip: !no_pic_mip,
                                    wrap: ImageWrap::Repeat,
                                },
                                target: StageImageTarget::Animation {
                                    stage: slot,
                                    frame,
                                    count_after_success: locals.animation_count,
                                },
                                missing: snapshot,
                            });
                    }
                }
                "videomap" => {
                    let source_name = self.stage_parameter(builder, "videoMmap")?;
                    locals.map = ShaderMap::Video {
                        name: normalize_image_name(&source_name),
                    };
                    builder.partial(locals.value(false));
                    self.instructions.push(RegistrationInstruction::PlayVideo {
                        stage: slot,
                        name: source_name,
                    });
                }
                "blendfunc" => {
                    let token = self.next(false);
                    let Some(token) = token else {
                        self.warn(
                            builder,
                            &format!(
                                "WARNING: missing parm for blendFunc in shader '{}'\n",
                                self.shader_name
                            ),
                        );
                        builder.partial(locals.value(false));
                        continue;
                    };
                    self.pending = Some(token);
                    let (parsed_blend, source_bits, destination_bits, complete) =
                        self.blend(builder, locals.blend, locals.destination_blend_bits)?;
                    locals.blend = parsed_blend;
                    locals.source_blend_bits = source_bits;
                    locals.destination_blend_bits = destination_bits;
                    if complete && !locals.explicit_depth_write {
                        locals.depth_write = false;
                    }
                }
                "depthwrite" => {
                    locals.depth_write = true;
                    locals.explicit_depth_write = true;
                }
                "depthfunc" => {
                    let raw = self.stage_parameter(builder, "depthfunc")?;
                    let value = raw.to_lowercase();
                    if value == "equal" {
                        locals.depth_func = DepthTest::Equal;
                    } else if value == "lequal" {
                        locals.depth_func = DepthTest::LessEqual;
                    } else {
                        self.warn(
                            builder,
                            &format!(
                                "WARNING: unknown depthfunc '{}' in shader '{}'\n",
                                raw, self.shader_name
                            ),
                        );
                    }
                }
                "alphafunc" => {
                    let raw = self.stage_parameter(builder, "alphaFunc")?;
                    let value = raw.to_lowercase();
                    if value == "gt0" {
                        locals.alpha_func = AlphaTest::Gt0;
                    } else if value == "lt128" {
                        locals.alpha_func = AlphaTest::Lt128;
                    } else if value == "ge128" {
                        locals.alpha_func = AlphaTest::Ge128;
                    } else {
                        self.warn(
                            builder,
                            &format!(
                                "WARNING: invalid alphaFunc name '{}' in shader '{}'\n",
                                raw, self.shader_name
                            ),
                        );
                        locals.alpha_func = AlphaTest::None;
                    }
                }
                "detail" => locals.detail = true,
                "rgbgen" => {
                    if let Some(parsed) = self.rgb(builder, locals.rgb_wave)? {
                        if let ColorGenerator::Wave { wave } = &parsed {
                            locals.rgb_wave = *wave;
                        }
                        if parsed == ColorGenerator::Vertex
                            && locals.raw_alpha_gen == SourceAlphaGenerator::Identity
                        {
                            locals.alpha_gen = AlphaGenerator::Vertex;
                            locals.raw_alpha_gen = SourceAlphaGenerator::Vertex;
                        }
                        locals.raw_rgb_gen = source_color_generator(&parsed);
                        locals.rgb_gen = Some(parsed);
                    }
                }
                "alphagen" => {
                    if let Some(parsed) = self.alpha(builder, locals.alpha_wave)? {
                        if let AlphaGenerator::Wave { wave } = &parsed {
                            locals.alpha_wave = *wave;
                        }
                        locals.raw_alpha_gen = source_alpha_generator(&parsed);
                        locals.alpha_gen = parsed;
                    }
                }
                "tcgen" | "texgen" => {
                    if let Some(parsed) = self.tc_gen(builder, locals.tc_vectors)? {
                        locals.raw_tc_gen = source_tex_coord_generator(&parsed);
                        if let TexCoordGenerator::Vector { .. } = parsed {
                            locals.tc_vectors = parsed;
                        }
                        locals.tc_gen = Some(parsed);
                    }
                }
                "tcmod" => {
                    // ParseStage strips token quotes while copying the entire line,
                    // including braces, before ParseTexMod parses that separate buffer.
                    let mut sub_parser: Option<ShaderParser> = None;
                    if self.input.is_some() {
                        let mut arguments: Vec<String> = Vec::new();
                        let mut length = 0usize;
                        while let Some(token) = self.next(false) {
                            length += token.value.len() + 1;
                            if length >= 1024 {
                                return Err(ShaderParseError {
                                    source: self.source.clone(),
                                    line: self.location().0 as i64,
                                    column: self.location().1 as i64,
                                    message: "tcMod arguments exceed the source 1024-byte buffer"
                                        .to_string(),
                                    reason: ShaderParseReason::SourceRejection,
                                });
                            }
                            arguments.push(token.value);
                        }
                        let text = format!("{} ", arguments.join(" "));
                        let mut sub = ShaderParser::new(
                            &text,
                            &self.source.clone(),
                            Some(self.shader_name.clone()),
                        );
                        // TS sub-parser forwards warns via `message => this.warn`,
                        // which records a diagnostic and a warning instruction.
                        // The diagnostic already lands on `builder` through
                        // `sub.tc_mod(builder)`; collecting here captures the
                        // instruction half for forwarding below.
                        sub.collecting = true;
                        sub.input = Some((CommonParseCursor::new(&text), Some(0)));
                        sub_parser = Some(sub);
                    }
                    if locals.tc_mods.len() == 4 {
                        let shader = builder.partial(locals.value(false));
                        self.instructions.push(RegistrationInstruction::Drop {
                            message: format!(
                                "ERROR: too many tcMod stages in shader '{}'\n",
                                shader.name
                            ),
                        });
                        return Err(self.fail("A stage cannot exceed four tcMod directives"));
                    }
                    let index = locals.tc_mods.len();
                    // ParseTexMod increments numTexMods before reading its arguments.
                    locals.tc_mods.push(TexCoordModifier::None);
                    builder.partial(locals.value(false));
                    let parsed = match sub_parser {
                        Some(mut sub) => {
                            let sub_result = sub.tc_mod(builder);
                            // Diagnostics were recorded on `builder` by the
                            // sub-parser's warns. Forward only the instruction
                            // half so outer warnings are not duplicated.
                            let captured_warnings: Vec<String> = sub
                                .instructions
                                .iter()
                                .filter_map(|instruction| match instruction {
                                    RegistrationInstruction::Warning { message } => {
                                        Some(message.clone())
                                    }
                                    _ => None,
                                })
                                .collect();
                            drop(sub);
                            if self.collecting {
                                for message in captured_warnings {
                                    self.instructions
                                        .push(RegistrationInstruction::Warning { message });
                                }
                            }
                            sub_result
                        }
                        None => {
                            let result = self.tc_mod(builder);
                            self.line_arguments();
                            result
                        }
                    };
                    match parsed {
                        Ok(parsed) => locals.tc_mods[index] = parsed,
                        Err(error) => {
                            if error.reason != ShaderParseReason::SourceRejection {
                                return Err(error);
                            }
                        }
                    }
                }
                _ => {
                    return Err(self.reject(
                        builder,
                        &format!(
                            "WARNING: unknown parameter '{}' in shader '{}'\n",
                            token.value, self.shader_name
                        ),
                    ));
                }
            }
            builder.partial(locals.value(false));
        }
    }
}

impl ShaderParser {
    fn deform_number(&mut self, builder: &mut DefinitionBuilder, bulge: bool) -> Option<f64> {
        match self.next(false) {
            Some(token) => Some(self.source_atof(&token.value)),
            None => {
                self.warn(
                    builder,
                    &format!(
                        "WARNING: missing deformVertexes {}parm in shader '{}'\n",
                        if bulge { "bulge " } else { "" },
                        self.shader_name
                    ),
                );
                None
            }
        }
    }

    fn deform(
        &mut self,
        builder: &mut DefinitionBuilder,
    ) -> Result<VertexDeformation, ShaderParseError> {
        let token = self.required(true)?;
        let kind = token.to_lowercase();
        let zero_wave = Waveform {
            kind: WaveKind::None,
            base: 0.0,
            amplitude: 0.0,
            phase: 0.0,
            frequency: 0.0,
        };
        Ok(match kind.as_str() {
            "projectionshadow" => VertexDeformation::ProjectionShadow,
            "autosprite" => VertexDeformation::AutoSprite,
            "autosprite2" => VertexDeformation::AutoSprite2,
            "bulge" => {
                if let Some(width) = self.deform_number(builder, true) {
                    if let Some(height) = self.deform_number(builder, true) {
                        match self.deform_number(builder, true) {
                            Some(speed) => VertexDeformation::Bulge {
                                width,
                                height,
                                speed,
                            },
                            None => VertexDeformation::None,
                        }
                    } else {
                        VertexDeformation::None
                    }
                } else {
                    VertexDeformation::None
                }
            }
            "normal" => {
                if let Some(amplitude) = self.deform_number(builder, false) {
                    match self.deform_number(builder, false) {
                        Some(frequency) => VertexDeformation::Normal {
                            amplitude,
                            frequency,
                        },
                        None => VertexDeformation::None,
                    }
                } else {
                    VertexDeformation::None
                }
            }
            "move" => {
                if let Some(x) = self.deform_number(builder, false) {
                    if let Some(y) = self.deform_number(builder, false) {
                        match self.deform_number(builder, false) {
                            Some(z) => VertexDeformation::Move {
                                direction: Vec3f64 { x, y, z },
                                wave: self.wave(builder, Some(zero_wave), "")?,
                            },
                            None => VertexDeformation::None,
                        }
                    } else {
                        VertexDeformation::None
                    }
                } else {
                    VertexDeformation::None
                }
            }
            "wave" => {
                if let Some(divisor) = self.deform_number(builder, false) {
                    if divisor == 0.0 {
                        self.warn(
                            builder,
                            &format!(
                                "WARNING: illegal div value of 0 in deformVertexes command for shader '{}'\n",
                                self.shader_name
                            ),
                        );
                    }
                    VertexDeformation::Wave {
                        spread: if divisor == 0.0 {
                            100.0
                        } else {
                            fround(1.0 / divisor)
                        },
                        wave: self.wave(builder, Some(zero_wave), "")?,
                    }
                } else {
                    VertexDeformation::None
                }
            }
            _ => {
                if kind.starts_with("text") {
                    let character = kind.as_bytes().get(4).copied().unwrap_or(0);
                    if (48..=55).contains(&character) {
                        VertexDeformation::Text {
                            index: (character - 48) as i64,
                        }
                    } else {
                        VertexDeformation::Text { index: 0 }
                    }
                } else {
                    self.warn(
                        builder,
                        &format!("WARNING: unknown deformVertexes subtype '{token}' found in shader '{}\n'", self.shader_name),
                    );
                    VertexDeformation::None
                }
            }
        })
    }

    fn sort(&mut self, builder: &mut DefinitionBuilder) -> Option<i64> {
        let token = match self.next(false) {
            Some(token) => token,
            None => {
                self.warn(
                    builder,
                    &format!(
                        "WARNING: missing sort parameter in shader '{}'\n",
                        self.shader_name
                    ),
                );
                return None;
            }
        };
        let value = token.value.to_lowercase();
        Some(match value.as_str() {
            "portal" => 1,
            "sky" => 2,
            "opaque" => 3,
            "decal" => 4,
            "seethrough" => 5,
            "banner" => 6,
            "underwater" => 8,
            "additive" => 10,
            "nearest" => 16,
            _ => self.source_atof(&value) as i64,
        })
    }
}

impl ShaderParser {
    /// `definition` generator in `materials/material.ts`.
    fn definition(&mut self, name: &str) -> RegistrationTerminal {
        let mut builder = DefinitionBuilder::new(name.to_string());
        self.shader_name = self
            .registration_name
            .clone()
            .unwrap_or_else(|| name.to_string());
        let result = self.definition_body(name, &mut builder);
        match result {
            Ok(()) => RegistrationTerminal::Accepted {
                definition: builder.definition(None),
            },
            Err(error) => RegistrationTerminal::Rejected {
                partial: builder.definition(builder.current_stage.clone()),
                error,
            },
        }
    }

    fn definition_body(
        &mut self,
        name: &str,
        builder: &mut DefinitionBuilder,
    ) -> Result<(), ShaderParseError> {
        let opening = self.next(true).map(|token| token.value).unwrap_or_default();
        if !opening.starts_with('{') {
            return Err(self.reject(
                builder,
                &format!(
                    "WARNING: expecting '{{', found '{opening}' instead in shader '{}'\n",
                    self.shader_name
                ),
            ));
        }
        loop {
            let next = match self.next(true) {
                Some(token) => token,
                None => {
                    return Err(self.reject(
                        builder,
                        &format!(
                            "WARNING: no concluding '}}' in shader {}\n",
                            self.shader_name
                        ),
                    ))
                }
            };
            let token = next.value.to_lowercase();
            if token.starts_with('}') {
                break;
            }
            let keyword = if token.starts_with('{') {
                "{".to_string()
            } else {
                token.clone()
            };
            match keyword.as_str() {
                "{" => {
                    if builder.stages.len() == 8 {
                        return Err(ShaderParseError {
                            source: self.source.clone(),
                            line: self.location().0 as i64,
                            column: self.location().1 as i64,
                            message: "A shader cannot exceed eight stages".to_string(),
                            reason: ShaderParseReason::Validation,
                        });
                    }
                    let slot = StageSlot(builder.stages.len() as i64);
                    let no_mip_maps = builder.no_mip_maps;
                    let no_pic_mip = builder.no_pic_mip;
                    let parsed = self.stage(slot, no_mip_maps, no_pic_mip, builder)?;
                    builder.stages.push(parsed);
                    builder.current_stage = None;
                }
                "surfaceparm" => {
                    if let Some(token) = self.next(false) {
                        builder.surface_parms.push(token.value.to_lowercase());
                    }
                }
                "nomipmaps" => {
                    builder.no_mip_maps = true;
                    builder.no_pic_mip = true;
                }
                "nopicmip" => builder.no_pic_mip = true,
                "polygonoffset" => builder.polygon_offset = true,
                "entitymergable" => builder.entity_mergable = true,
                "clamptime" => {
                    if let Some(token) = self.next(false) {
                        builder.clamp_time = self.source_atof(&token.value);
                    }
                }
                "portal" => builder.sort = Some(1),
                "sort" => {
                    if let Some(sort) = self.sort(builder) {
                        builder.sort = Some(sort);
                    }
                }
                "cull" => {
                    let Some(token) = self.next(false) else {
                        self.warn(
                            builder,
                            &format!(
                                "WARNING: missing cull parms in shader '{}'\n",
                                self.shader_name
                            ),
                        );
                        continue;
                    };
                    let value = token.value.to_lowercase();
                    if value == "none" || value == "twosided" || value == "disable" {
                        builder.cull = CullMode::None;
                    } else if value == "back" || value == "backside" || value == "backsided" {
                        builder.cull = CullMode::Back;
                    } else {
                        self.warn(
                            builder,
                            &format!(
                                "WARNING: invalid cull parm '{}' in shader '{}'\n",
                                token.value, self.shader_name
                            ),
                        );
                    }
                }
                "deformvertexes" => {
                    let Some(token) = self.next(false) else {
                        self.warn(
                            builder,
                            &format!(
                                "WARNING: missing deform parm in shader '{}'\n",
                                self.shader_name
                            ),
                        );
                        continue;
                    };
                    if builder.deforms.len() == 3 {
                        self.warn(
                            builder,
                            &format!("WARNING: MAX_SHADER_DEFORMS in '{}'\n", self.shader_name),
                        );
                        continue;
                    }
                    self.pending = Some(token);
                    let deformed = self.deform(builder)?;
                    builder.deforms.push(deformed);
                }
                "skyparms" => {
                    builder.sky = self.sky_directive(builder, builder.sky.clone())?;
                }
                "fogparms" => {
                    let (color, complete) = self.source_vector(
                        builder,
                        builder
                            .fog
                            .as_ref()
                            .map(|fog| fog.color)
                            .unwrap_or_default(),
                    );
                    builder.fog = Some(FogData {
                        color,
                        depth_for_opaque: builder
                            .fog
                            .as_ref()
                            .map(|fog| fog.depth_for_opaque)
                            .unwrap_or(0.0),
                    });
                    if !complete {
                        return Err(self.fail("Incomplete fogParms color vector"));
                    }
                    let Some(token) = self.next(false) else {
                        self.warn(
                            builder,
                            &format!(
                                "WARNING: missing parm for 'fogParms' keyword in shader '{}'\n",
                                self.shader_name
                            ),
                        );
                        continue;
                    };
                    builder.fog = Some(FogData {
                        color,
                        depth_for_opaque: self.source_atof(&token.value),
                    });
                    self.line_arguments();
                }
                "q3map_sun" => {
                    let (source, registered) = self.sun_directive();
                    builder.sun = Some(source);
                    self.instructions
                        .push(RegistrationInstruction::ApplySun { value: registered });
                }
                "light" => {
                    let arguments = match self.next(false) {
                        Some(token) => vec![token.value],
                        None => Vec::new(),
                    };
                    builder.compiler_directives.push(CompilerDirective {
                        name: keyword.clone(),
                        arguments,
                    });
                }
                _ => {
                    if keyword.starts_with("qer")
                        || keyword.starts_with("q3map")
                        || keyword == "tesssize"
                    {
                        let arguments = self.line_arguments();
                        builder.compiler_directives.push(CompilerDirective {
                            name: keyword.clone(),
                            arguments,
                        });
                    } else {
                        return Err(self.reject(
                            builder,
                            &format!(
                                "WARNING: unknown general shader parameter '{}' in '{}'\n",
                                next.value, self.shader_name
                            ),
                        ));
                    }
                }
            }
            let _ = name;
        }
        if builder.stages.is_empty()
            && builder.sky.is_none()
            && !builder.surface_parms.iter().any(|parm| parm == "fog")
        {
            return Err(self.fail(
                "Shader has no stages and is neither sky nor fog; source uses an implicit material",
            ));
        }
        Ok(())
    }

    /// `parse` in `materials/material.ts`.
    fn parse(&mut self, recover: bool) -> Result<Vec<ShaderCatalogEntry>, ShaderParseError> {
        let mut entries = Vec::new();
        loop {
            let name_token = match self.next(true) {
                Some(token) => token,
                None => return Ok(entries),
            };
            if name_token.value == "{" || name_token.value == "}" {
                if !recover {
                    return Err(self.fail("Expected shader name"));
                }
                // A stray brace is skipped with its section, as SkipBracedSection does, so sibling shaders survive.
                if name_token.value == "}" {
                    self.depth = 0;
                } else {
                    while self.depth > 0 {
                        if self.next(true).is_none() {
                            return Ok(entries);
                        }
                    }
                }
                continue;
            }
            let name = name_token.value.clone();
            self.instructions.clear();
            self.collecting = true;
            let terminal = self.definition(&name);
            self.collecting = false;
            let instructions = std::mem::take(&mut self.instructions);
            if let RegistrationTerminal::Rejected { error, .. } = &terminal {
                if !recover {
                    return Err(error.clone());
                }
            }
            entries.push(ShaderCatalogEntry {
                name,
                instructions,
                text_result: terminal.clone(),
            });
            if let RegistrationTerminal::Rejected { .. } = terminal {
                while self.depth > 0 {
                    if self.next(true).is_none() {
                        return Ok(entries);
                    }
                }
            }
        }
    }
}

/// `parseShaderScript` in `materials/material.ts`.
pub fn parse_shader_script(
    text: &str,
    source: &str,
) -> Result<Vec<ShaderDefinition>, ShaderParseError> {
    let mut parser = ShaderParser::new(text, source, None);
    let entries = parser.parse(false)?;
    let mut definitions = Vec::new();
    for entry in entries {
        match entry.text_result {
            RegistrationTerminal::Accepted { definition } => definitions.push(definition),
            RegistrationTerminal::Rejected { error, .. } => return Err(error),
        }
    }
    Ok(definitions)
}

/// `inspectShaderScript` in `materials/material.ts`.
/// Retains valid sibling definitions when a retail script contains obsolete syntax.
pub fn inspect_shader_script(
    text: &str,
    source: &str,
) -> Result<Vec<ShaderCatalogEntry>, ShaderParseError> {
    Ok(inspect_shader_script_named(text, source, None)?.entries)
}

/// `inspectShaderScript(text, source, registrationName)` in
/// `materials/material.ts`: with a registration name, diagnostics and
/// image requests are attributed to that shader (the
/// `SourceShaderRegistrationProgram` re-parse path).
pub fn inspect_shader_script_named(
    text: &str,
    source: &str,
    registration_name: Option<&str>,
) -> Result<ShaderScriptInspection, ShaderParseError> {
    let mut parser =
        ShaderParser::new(text, source, registration_name.map(|name| name.to_string()));
    Ok(ShaderScriptInspection {
        entries: parser.parse(true)?,
    })
}

/// `ShaderCinematicSource` in `materials/cinematic.ts`
/// (`DynamicImageSource` with a renderer `image`; the image facet is
/// carried by [`RegisteredShaderVideo::image`] at registration and by
/// the resolved texture binding at draw time).
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderCinematicSource {
    pub path: String,
}

impl ShaderCinematicSource {
    /// Identity of this source as a staged
    /// `submissions::DynamicImageSource` id: TS passes the source
    /// object itself as the `dynamic-image` binding, whose
    /// `resolve(apply)` uploads the current frame and returns its
    /// renderer image. The staged contract tracks numeric identity,
    /// derived here from the cinematic path in one place (consumed by
    /// `materials/evaluate.ts`'s `textureBinding`).
    pub fn dynamic_id(&self) -> u32 {
        let mut hash: u32 = 0;
        for byte in self.path.bytes() {
            hash = hash.wrapping_mul(31).wrapping_add(byte as u32);
        }
        hash
    }
}

/// `FinishedStageImage` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct FinishedStageImage {
    pub ordinal: u64,
}

/// `FinishedStageBinding` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum FinishedStageBinding {
    Images { playback: FinishedImagePlayback },
    Video { source: ShaderCinematicSource },
    RetainCurrentTexture,
}

/// `FinishedImagePlayback` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum FinishedImagePlayback {
    Single {
        image: FinishedStageImage,
    },
    Animation {
        frequency: f64,
        frames: Vec<FinishedStageImage>,
    },
}

/// `RegisteredShaderStage` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum RegisteredShaderStage {
    Loaded {
        tmu: i64,
        binding: FinishedStageBinding,
    },
    Missing,
}

/// `RegisteredImage` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredImage {
    pub frame: FinishedStageImage,
    pub tmu: i64,
}

/// `RegisteredShaderVideo` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredShaderVideo {
    pub source: ShaderCinematicSource,
    pub image: RegisteredImage,
}

/// `RegisteredSkyBox` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredSkyBox {
    pub rt: FinishedStageImage,
    pub bk: FinishedStageImage,
    pub lf: FinishedStageImage,
    pub ft: FinishedStageImage,
    pub up: FinishedStageImage,
    pub dn: FinishedStageImage,
}

impl RegisteredSkyBox {
    pub fn image(&self, face: SkyFaceName) -> FinishedStageImage {
        match face {
            SkyFaceName::Rt => self.rt.clone(),
            SkyFaceName::Bk => self.bk.clone(),
            SkyFaceName::Lf => self.lf.clone(),
            SkyFaceName::Ft => self.ft.clone(),
            SkyFaceName::Up => self.up.clone(),
            SkyFaceName::Dn => self.dn.clone(),
        }
    }
}

/// `RegisteredSky` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredSky {
    pub outer: Option<RegisteredSkyBox>,
    pub inner: Option<RegisteredSkyBox>,
    pub cloud_height: f64,
}

/// `ShaderRegistrationHost` in `materials/material.ts`.
pub trait ShaderRegistrationHost {
    fn white_image(&self) -> RegisteredImage;
    fn default_image(&self) -> RegisteredImage;
    fn lightmap_image(&self) -> RegisteredImage;
    fn find_image(&mut self, request: &SourceImageRequest) -> Option<RegisteredImage>;
    fn play_shader_cinematic(&mut self, name: &str) -> Option<RegisteredShaderVideo>;
    fn apply_sun(&mut self, sun: &RegisteredSun);
    fn initialize_sky_tex_coords(&mut self, height: f64);
    fn print_warning(&mut self, message: &str);
}

/// `ShaderRegistrationFailure` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ShaderRegistrationFailure {
    SourceText { error: ShaderParseError },
    MissingImage { request: SourceImageRequest },
}

/// `RegisteredExplicitShader` in `materials/material.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredExplicitShader {
    pub kind: ExplicitKind,
    pub definition: ShaderDefinition,
    pub stages: Vec<RegisteredShaderStage>,
    pub sky: Option<RegisteredSky>,
    pub failure: Option<ShaderRegistrationFailure>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExplicitKind {
    Defined,
    Defaulted,
}

struct WorkingRegisteredBundle {
    images: [Option<RegisteredImage>; 8],
    animation_count: i64,
    animation_frequency: f64,
    video_enabled: bool,
    video: Option<RegisteredShaderVideo>,
}

impl WorkingRegisteredBundle {
    fn new() -> WorkingRegisteredBundle {
        WorkingRegisteredBundle {
            images: Default::default(),
            animation_count: 0,
            animation_frequency: 0.0,
            video_enabled: false,
            video: None,
        }
    }
}

#[derive(Default)]
struct WorkingRegisteredSkyBox {
    rt: Option<FinishedStageImage>,
    bk: Option<FinishedStageImage>,
    lf: Option<FinishedStageImage>,
    ft: Option<FinishedStageImage>,
    up: Option<FinishedStageImage>,
    dn: Option<FinishedStageImage>,
}

impl WorkingRegisteredSkyBox {
    fn set(&mut self, face: SkyFaceName, image: FinishedStageImage) {
        match face {
            SkyFaceName::Rt => self.rt = Some(image),
            SkyFaceName::Bk => self.bk = Some(image),
            SkyFaceName::Lf => self.lf = Some(image),
            SkyFaceName::Ft => self.ft = Some(image),
            SkyFaceName::Up => self.up = Some(image),
            SkyFaceName::Dn => self.dn = Some(image),
        }
    }

    fn any_set(&self) -> bool {
        self.rt.is_some()
            || self.bk.is_some()
            || self.lf.is_some()
            || self.ft.is_some()
            || self.up.is_some()
            || self.dn.is_some()
    }

    fn register(self) -> Result<Option<RegisteredSkyBox>, String> {
        if !self.any_set() {
            return Ok(None);
        }
        let rt = self
            .rt
            .ok_or_else(|| "source sky box registration became incomplete".to_string())?;
        let bk = self
            .bk
            .ok_or_else(|| "source sky box registration became incomplete".to_string())?;
        let lf = self
            .lf
            .ok_or_else(|| "source sky box registration became incomplete".to_string())?;
        let ft = self
            .ft
            .ok_or_else(|| "source sky box registration became incomplete".to_string())?;
        let up = self
            .up
            .ok_or_else(|| "source sky box registration became incomplete".to_string())?;
        let dn = self
            .dn
            .ok_or_else(|| "source sky box registration became incomplete".to_string())?;
        Ok(Some(RegisteredSkyBox {
            rt,
            bk,
            lf,
            ft,
            up,
            dn,
        }))
    }
}

struct WorkingRegisteredSky {
    outer: WorkingRegisteredSkyBox,
    inner: WorkingRegisteredSkyBox,
    cloud_height: f64,
}

fn registered_sky(sky: WorkingRegisteredSky) -> Result<Option<RegisteredSky>, String> {
    if !sky.outer.any_set() && !sky.inner.any_set() && sky.cloud_height == 0.0 {
        return Ok(None);
    }
    Ok(Some(RegisteredSky {
        outer: sky.outer.register()?,
        inner: sky.inner.register()?,
        cloud_height: sky.cloud_height,
    }))
}

fn registered_stage(bundle: &WorkingRegisteredBundle) -> Result<RegisteredShaderStage, String> {
    let primary = match bundle.images.first() {
        Some(Some(primary)) => primary,
        _ => return Ok(RegisteredShaderStage::Missing),
    };
    if bundle.video_enabled {
        return Ok(match &bundle.video {
            None => RegisteredShaderStage::Loaded {
                tmu: primary.tmu,
                binding: FinishedStageBinding::RetainCurrentTexture,
            },
            Some(video) => RegisteredShaderStage::Loaded {
                tmu: primary.tmu,
                binding: FinishedStageBinding::Video {
                    source: video.source.clone(),
                },
            },
        });
    }
    if bundle.animation_count > 0 {
        let first = match bundle.images.first() {
            Some(Some(first)) => first,
            _ => return Ok(RegisteredShaderStage::Missing),
        };
        let mut frames = vec![first.frame.clone()];
        for index in 1..bundle.animation_count as usize {
            match bundle.images.get(index) {
                Some(Some(frame)) => frames.push(frame.frame.clone()),
                _ => {
                    return Err("source animation count includes an unregistered frame".to_string())
                }
            }
        }
        return Ok(RegisteredShaderStage::Loaded {
            tmu: primary.tmu,
            binding: FinishedStageBinding::Images {
                playback: FinishedImagePlayback::Animation {
                    frequency: bundle.animation_frequency,
                    frames,
                },
            },
        });
    }
    Ok(RegisteredShaderStage::Loaded {
        tmu: primary.tmu,
        binding: FinishedStageBinding::Images {
            playback: FinishedImagePlayback::Single {
                image: primary.frame.clone(),
            },
        },
    })
}

fn registered_stages(
    definition: &ShaderDefinition,
    bundles: &[WorkingRegisteredBundle],
) -> Result<Vec<RegisteredShaderStage>, String> {
    let mut result = Vec::new();
    for index in 0..definition.stages.len() {
        let bundle = bundles
            .get(index)
            .ok_or_else(|| "shader definition exceeds the registered stage store".to_string())?;
        result.push(registered_stage(bundle)?);
    }
    Ok(result)
}

/// `registerShader` in `materials/material.ts` (sync form).
pub fn register_shader(
    instructions: &[RegistrationInstruction],
    terminal: &RegistrationTerminal,
    host: &mut dyn ShaderRegistrationHost,
) -> Result<RegisteredExplicitShader, String> {
    let mut bundles: Vec<WorkingRegisteredBundle> =
        (0..8).map(|_| WorkingRegisteredBundle::new()).collect();
    let mut sky = WorkingRegisteredSky {
        outer: WorkingRegisteredSkyBox::default(),
        inner: WorkingRegisteredSkyBox::default(),
        cloud_height: 0.0,
    };
    for instruction in instructions {
        match instruction {
            RegistrationInstruction::Warning { message } => host.print_warning(message),
            RegistrationInstruction::FindStageImage {
                request,
                target,
                missing,
            } => {
                let image = host.find_image(request);
                let (stage_index, frame_index) = match target {
                    StageImageTarget::Primary { stage } => (stage.0 as usize, 0),
                    StageImageTarget::Animation {
                        stage,
                        frame,
                        count_after_success,
                    } => {
                        let _ = count_after_success;
                        (stage.0 as usize, frame.0 as usize)
                    }
                };
                let bundle = &mut bundles[stage_index];
                // TS stores the result (including null) before the
                // missing-image return, so a failed resolve clears
                // any previously bound frame in the defaulted stages.
                bundle.images[frame_index] = image.clone();
                if image.is_none() {
                    host.print_warning(&format!(
                        "WARNING: R_FindImageFile could not find '{}' in shader '{}'\n",
                        request.name, missing.name
                    ));
                    return Ok(RegisteredExplicitShader {
                        kind: ExplicitKind::Defaulted,
                        definition: missing.clone(),
                        stages: registered_stages(missing, &bundles)?,
                        sky: registered_sky(sky)?,
                        failure: Some(ShaderRegistrationFailure::MissingImage {
                            request: request.clone(),
                        }),
                    });
                }
                if let StageImageTarget::Animation {
                    count_after_success,
                    ..
                } = target
                {
                    bundles
                        .get_mut(stage_index)
                        .expect("bundle")
                        .animation_count = *count_after_success;
                }
            }
            RegistrationInstruction::SetAnimationFrequency { stage, frequency } => {
                bundles[stage.0 as usize].animation_frequency = *frequency;
            }
            RegistrationInstruction::BindWhite { stage } => {
                bundles[stage.0 as usize].images[0] = Some(host.white_image());
            }
            RegistrationInstruction::BindLightmap { stage } => {
                bundles[stage.0 as usize].images[0] = Some(host.lightmap_image());
            }
            RegistrationInstruction::PlayVideo { stage, name } => {
                let video = host.play_shader_cinematic(name);
                let bundle = &mut bundles[stage.0 as usize];
                // TS assigns `bundle.video = video` unconditionally: a
                // later null play clears the source (the stage then
                // retains the current texture) but leaves
                // `videoEnabled` and the bound image untouched.
                if let Some(video) = &video {
                    bundle.video_enabled = true;
                    bundle.images[0] = Some(video.image.clone());
                }
                bundle.video = video;
            }
            RegistrationInstruction::FindSkyImage {
                box_outer,
                face,
                request,
            } => {
                let image = host.find_image(request);
                let frame = image
                    .map(|image| image.frame)
                    .unwrap_or_else(|| host.default_image().frame);
                if *box_outer {
                    sky.outer.set(*face, frame);
                } else {
                    sky.inner.set(*face, frame);
                }
            }
            RegistrationInstruction::InitializeSky { height } => {
                sky.cloud_height = *height;
                host.initialize_sky_tex_coords(*height);
            }
            RegistrationInstruction::ApplySun { value } => host.apply_sun(value),
            RegistrationInstruction::Drop { message } => {
                return Err(format!("drop:{message}"));
            }
        }
    }
    match terminal {
        RegistrationTerminal::Rejected { partial, error } => Ok(RegisteredExplicitShader {
            kind: ExplicitKind::Defaulted,
            definition: partial.clone(),
            stages: registered_stages(partial, &bundles)?,
            sky: registered_sky(sky)?,
            failure: Some(ShaderRegistrationFailure::SourceText {
                error: error.clone(),
            }),
        }),
        RegistrationTerminal::Accepted { definition } => Ok(RegisteredExplicitShader {
            kind: ExplicitKind::Defined,
            definition: definition.clone(),
            stages: registered_stages(definition, &bundles)?,
            sky: registered_sky(sky)?,
            failure: None,
        }),
    }
}

/// `CompiledShaderRegistrationProgram` in `materials/material.ts`.
#[derive(Clone, Debug)]
pub struct CompiledShaderRegistrationProgram {
    pub instructions: Vec<RegistrationInstruction>,
    pub terminal: RegistrationTerminal,
}

impl CompiledShaderRegistrationProgram {
    pub fn register(
        &self,
        host: &mut dyn ShaderRegistrationHost,
    ) -> Result<RegisteredExplicitShader, String> {
        register_shader(&self.instructions, &self.terminal, host)
    }
}

/// `SourceShaderRegistrationProgram` in `materials/material.ts`.
/// FindShaderInShaderText returns the cursor after the matched name. The
/// body is consumed only when R_FindShader reaches ParseShader.
pub struct SourceShaderRegistrationProgram {
    cursor: CommonParseCursor,
    offset: Option<usize>,
    source: String,
    name: String,
}

impl SourceShaderRegistrationProgram {
    pub fn new(
        cursor: CommonParseCursor,
        offset: Option<usize>,
        source: String,
        name: String,
    ) -> SourceShaderRegistrationProgram {
        SourceShaderRegistrationProgram {
            cursor,
            offset,
            source,
            name,
        }
    }

    pub fn register(
        &self,
        host: &mut dyn ShaderRegistrationHost,
    ) -> Result<RegisteredExplicitShader, String> {
        let mut parser =
            ShaderParser::new(self.cursor.source(), &self.source, Some(self.name.clone()));
        // TS SourceShaderRegistrationProgram passes `message => host.printWarning`
        // to the parser, so parse warnings reach the host. Collect them as
        // instructions here so `register_shader` replays them the same way.
        parser.collecting = true;
        parser.input = Some((CommonParseCursor::new(self.cursor.source()), self.offset));
        let terminal = parser.definition(&self.name);
        register_shader(&parser.instructions, &terminal, host)
    }
}
