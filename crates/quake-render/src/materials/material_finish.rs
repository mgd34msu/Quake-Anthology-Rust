// SPDX-License-Identifier: GPL-2.0-or-later
//! FinishShader/VertexLightingCollapse.
//! Port of `src/materials/material-finish.ts` (renderer/tr_shader.c).

use crate::materials::fog::FogAdjustment;
use crate::materials::material::{
    AlphaGenerator, ColorGenerator, ParsedShaderStage, RegisteredShaderStage, ShaderDefinition,
    ShaderStage, SourceAlphaGenerator, SourceColorGenerator, SourceTexCoordGenerator,
    SourceWaveFunction, SourceWaveStorage,
};
use crate::materials::material_iterator::{
    source_material_iterator, FinishedIteratorStage, IteratorAlphaGen, MaterialIterator,
    MaterialIteratorInput, MaterialIteratorProfile,
};
use crate::materials::source_state::{source_state_bits, SourceStateBit};
use crate::submissions::{BlendFactor, CullMode, DepthTest};

/// `FinishImageMetadata` in `materials/material-finish.ts`.
pub type FinishImageMetadata = RegisteredShaderStage;

/// `FogColorAdjustment` in `materials/material-finish.ts`.
pub type FogColorAdjustment = FogAdjustment;

/// `FinishShaderProfile` in `materials/material-finish.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct FinishShaderProfile {
    pub detail_textures: bool,
    pub vertex_light: bool,
    pub ui_fullscreen: bool,
    pub hardware_permedia2: bool,
    pub iterator: MaterialIteratorProfile,
}

/// `FinishShaderDiagnostic` in `materials/material-finish.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct FinishShaderDiagnostic {
    pub kind: FinishShaderDiagnosticKind,
    pub stage: Option<i64>,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinishShaderDiagnosticKind {
    MissingImage,
    LightmapCleared,
}

/// `FinishedShaderStage` in `materials/material-finish.ts`
/// (`FinishedIteratorStage` with the finished stage fields).
pub type FinishedShaderStage = FinishedIteratorStage;

/// `FinishedShader` in `materials/material-finish.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct FinishedShader {
    pub sort: i64,
    pub lightmap_index: i64,
    pub has_lightmap_stage: bool,
    /// FinishShader stages immediately before CollapseMultitexture.
    pub source_stages: Vec<FinishedShaderStage>,
    /// Pass count after the optional single CollapseMultitexture call.
    pub num_unfogged_passes: usize,
    pub iterator: MaterialIterator,
    pub fog_pass: FogPass,
    pub diagnostics: Vec<FinishShaderDiagnostic>,
}

/// `FinishFailedShaderInput` in `materials/material-finish.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct FinishFailedShaderInput {
    pub name: String,
    pub lightmap_index: i64,
    pub profile: FinishShaderProfile,
}

/// `FinishShaderInput` in `materials/material-finish.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct FinishShaderInput {
    pub definition: ShaderDefinition,
    pub lightmap_index: i64,
    /// One entry for every parsed stage, after image or cinematic registration.
    pub images: Vec<FinishImageMetadata>,
    pub profile: FinishShaderProfile,
}

/// `FogPass` in `materials/fog.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FogPass {
    None,
    Equal,
    LessEqual,
}

#[derive(Clone, Debug, PartialEq)]
struct WorkingStage {
    stage: ShaderStage,
    state_bits: i64,
    active: bool,
    image_tmu: Option<i64>,
    binding: Option<crate::materials::material::FinishedStageBinding>,
    alpha_gen: IteratorAlphaGen,
    rgb_gen: SourceColorGenerator,
    rgb_wave: SourceWaveStorage,
    alpha_wave: SourceWaveStorage,
    is_lightmap: bool,
    vertex_lightmap: bool,
    tc_gen: SourceTexCoordGenerator,
    fog_adjustment: FogAdjustment,
}

fn copy_wave(wave: &SourceWaveStorage) -> SourceWaveStorage {
    *wave
}

fn alpha_kind(source: SourceAlphaGenerator, semantic: &AlphaGenerator) -> IteratorAlphaGen {
    match source {
        SourceAlphaGenerator::Identity => IteratorAlphaGen::Identity,
        SourceAlphaGenerator::Skip => IteratorAlphaGen::Skip,
        SourceAlphaGenerator::Entity => IteratorAlphaGen::Entity,
        SourceAlphaGenerator::OneMinusEntity => IteratorAlphaGen::OneMinusEntity,
        SourceAlphaGenerator::Vertex => IteratorAlphaGen::Vertex,
        SourceAlphaGenerator::OneMinusVertex => IteratorAlphaGen::OneMinusVertex,
        SourceAlphaGenerator::LightingSpecular => IteratorAlphaGen::LightingSpecular,
        SourceAlphaGenerator::Waveform => match semantic {
            AlphaGenerator::Wave { .. } => IteratorAlphaGen::Wave,
            _ => IteratorAlphaGen::Wave,
        },
        SourceAlphaGenerator::Portal => match semantic {
            AlphaGenerator::Portal { .. } => IteratorAlphaGen::Portal,
            _ => IteratorAlphaGen::Portal,
        },
        SourceAlphaGenerator::Const => match semantic {
            AlphaGenerator::Const { .. } => IteratorAlphaGen::Const,
            _ => IteratorAlphaGen::Const,
        },
    }
}

fn working_stage(
    stage: &ParsedShaderStage,
    image: &FinishImageMetadata,
    portal_range: f64,
) -> WorkingStage {
    let mut finished_semantic = stage.stage.clone();
    if let AlphaGenerator::Portal { .. } = finished_semantic.alpha_gen {
        finished_semantic.alpha_gen = AlphaGenerator::Portal {
            range: portal_range,
        };
    }
    WorkingStage {
        active: stage.source_state.active && matches!(image, RegisteredShaderStage::Loaded { .. }),
        image_tmu: match image {
            RegisteredShaderStage::Loaded { tmu, .. } => Some(*tmu),
            RegisteredShaderStage::Missing => None,
        },
        binding: match image {
            RegisteredShaderStage::Loaded { binding, .. } => Some(binding.clone()),
            RegisteredShaderStage::Missing => None,
        },
        alpha_gen: alpha_kind(stage.source_state.alpha_gen, &stage.stage.alpha_gen),
        rgb_gen: stage.source_state.rgb_gen,
        rgb_wave: copy_wave(&stage.source_state.rgb_wave),
        alpha_wave: copy_wave(&stage.source_state.alpha_wave),
        is_lightmap: stage.source_state.is_lightmap,
        vertex_lightmap: stage.source_state.vertex_lightmap,
        tc_gen: stage.source_state.tc_gen,
        fog_adjustment: FogAdjustment::None,
        stage: finished_semantic,
        state_bits: stage.source_state.state_bits,
    }
}

fn blend_mask() -> i64 {
    SourceStateBit::SrcBlendBits.value() | SourceStateBit::DstBlendBits.value()
}

fn is_blended(stage: &WorkingStage) -> bool {
    stage.state_bits & blend_mask() != 0
}

fn fog_adjustment(stage: &WorkingStage) -> FogAdjustment {
    let blend = stage.state_bits & blend_mask();
    if blend == (SourceStateBit::SrcBlendOne.value() | SourceStateBit::DstBlendOne.value())
        || blend
            == (SourceStateBit::SrcBlendZero.value()
                | SourceStateBit::DstBlendOneMinusSrcColor.value())
    {
        return FogAdjustment::Rgb;
    }
    if blend
        == (SourceStateBit::SrcBlendSrcAlpha.value()
            | SourceStateBit::DstBlendOneMinusSrcAlpha.value())
    {
        return FogAdjustment::Alpha;
    }
    if blend
        == (SourceStateBit::SrcBlendOne.value() | SourceStateBit::DstBlendOneMinusSrcAlpha.value())
    {
        return FogAdjustment::Rgba;
    }
    FogAdjustment::None
}

fn with_bundle(target: &mut ShaderStage, source: &ShaderStage) {
    target.map = source.map.clone();
    target.tc_gen = source.tc_gen;
    target.tc_mods = source.tc_mods.clone();
}

fn vertex_lighting_collapse(
    stages: &mut [Option<WorkingStage>; 8],
    sort: i64,
    lightmap_index: i64,
) {
    let first = match stages.first() {
        Some(Some(first)) => first,
        _ => return,
    };
    let _ = first;
    if sort == 3 {
        let mut best = stages[0].clone().expect("first");
        let mut best_rank = -999999i64;
        for index in 0..8 {
            let candidate = match stages.get(index) {
                Some(Some(candidate)) if candidate.active => candidate.clone(),
                _ => break,
            };
            let mut rank = 0i64;
            if candidate.is_lightmap {
                rank -= 100;
            }
            if candidate.tc_gen != SourceTexCoordGenerator::Texture {
                rank -= 5;
            }
            if !candidate.stage.tc_mods.is_empty() {
                rank -= 5;
            }
            if candidate.rgb_gen != SourceColorGenerator::Identity
                && candidate.rgb_gen != SourceColorGenerator::IdentityLighting
            {
                rank -= 3;
            }
            if rank > best_rank {
                best_rank = rank;
                best = candidate;
            }
        }
        let first = stages[0].as_mut().expect("first");
        with_bundle(&mut first.stage, &best.stage);
        first.image_tmu = best.image_tmu;
        first.binding = best.binding;
        first.is_lightmap = best.is_lightmap;
        first.vertex_lightmap = best.vertex_lightmap;
        first.tc_gen = best.tc_gen;
        first.stage.blend = (BlendFactor::One, BlendFactor::Zero);
        first.stage.depth_write = true;
        first.stage.rgb_gen = if lightmap_index == -1 {
            ColorGenerator::LightingDiffuse
        } else {
            ColorGenerator::ExactVertex
        };
        first.state_bits =
            (first.state_bits & !blend_mask()) | SourceStateBit::DepthMaskTrue.value();
        first.rgb_gen = if lightmap_index == -1 {
            SourceColorGenerator::LightingDiffuse
        } else {
            SourceColorGenerator::ExactVertex
        };
        first.alpha_gen = IteratorAlphaGen::Skip;
    } else {
        let second = match stages.get(1) {
            Some(Some(second)) => second.clone(),
            _ => return,
        };
        if stages[0].as_ref().expect("first").is_lightmap {
            stages[0] = Some(second.clone());
        }
        let collapsed = stages[0].as_mut().expect("collapsed");
        if collapsed.rgb_gen == SourceColorGenerator::OneMinusEntity
            || second.rgb_gen == SourceColorGenerator::OneMinusEntity
        {
            collapsed.stage.rgb_gen = ColorGenerator::IdentityLighting;
            collapsed.rgb_gen = SourceColorGenerator::IdentityLighting;
        }
        if collapsed.rgb_gen == SourceColorGenerator::Waveform
            && second.rgb_gen == SourceColorGenerator::Waveform
        {
            let a = collapsed.rgb_wave.func;
            let b = second.rgb_wave.func;
            if (a == SourceWaveFunction::Sawtooth && b == SourceWaveFunction::InverseSawtooth)
                || (a == SourceWaveFunction::InverseSawtooth && b == SourceWaveFunction::Sawtooth)
            {
                collapsed.stage.rgb_gen = ColorGenerator::IdentityLighting;
                collapsed.rgb_gen = SourceColorGenerator::IdentityLighting;
            }
        }
    }
    for stage in stages.iter_mut().take(8).skip(1) {
        *stage = None;
    }
}

fn finished_stage(stage: &WorkingStage) -> FinishedShaderStage {
    let active = stage.active && stage.image_tmu.is_some() && stage.binding.is_some();
    FinishedIteratorStage {
        stage: stage.stage.clone(),
        state_bits: stage.state_bits,
        rgb_gen: stage.rgb_gen,
        fog_adjustment: stage.fog_adjustment,
        alpha_gen: stage.alpha_gen,
        tc_gen: stage.tc_gen,
        rgb_wave: stage.rgb_wave,
        alpha_wave: stage.alpha_wave,
        is_lightmap: stage.is_lightmap,
        vertex_lightmap: stage.vertex_lightmap,
        active,
        image_tmu: if active { stage.image_tmu } else { None },
        binding: if active { stage.binding.clone() } else { None },
    }
}

pub fn finish_shader(input: &FinishShaderInput) -> FinishedShader {
    let definition = &input.definition;
    let profile = &input.profile;
    if input.lightmap_index < -4 || input.lightmap_index > 0x7fff_ffff {
        panic!(
            "FinishShader lightmapIndex must be a source lightmap sentinel or non-negative int32"
        );
    }
    if input.images.len() != definition.stages.len() {
        panic!("FinishShader needs exactly one image result for each parsed stage");
    }
    let mut stages: [Option<WorkingStage>; 8] = build_stages(definition, &input.images);
    let mut diagnostics: Vec<FinishShaderDiagnostic> = Vec::new();
    let mut sort = definition.sort.unwrap_or(0);
    if definition.sky.is_some() {
        sort = 2;
    }
    if definition.polygon_offset && sort == 0 {
        sort = 4;
    }
    let mut has_lightmap_stage = false;
    let mut stage_index = 0usize;
    loop {
        if stage_index >= 8 {
            break;
        }
        let current = match stages.get(stage_index) {
            Some(Some(current)) => current.clone(),
            _ => break,
        };
        if !current.active {
            diagnostics.push(FinishShaderDiagnostic {
                kind: FinishShaderDiagnosticKind::MissingImage,
                stage: Some(stage_index as i64),
                message: format!("Shader {} has a stage with no image", definition.name),
            });
            stage_index += 1;
            continue;
        }
        if current.stage.detail && !profile.detail_textures {
            if stage_index < 7 {
                let mut move_index = stage_index;
                while move_index < 7 {
                    stages[move_index] = stages[move_index + 1].clone();
                    move_index += 1;
                }
                stages[stage_index + 1] = None;
            }
            stage_index += 1;
            continue;
        }
        if current.tc_gen == SourceTexCoordGenerator::Bad {
            let tc_gen = if current.is_lightmap {
                SourceTexCoordGenerator::Lightmap
            } else {
                SourceTexCoordGenerator::Texture
            };
            let stage_tc = if current.is_lightmap {
                crate::materials::material::TexCoordGenerator::Lightmap
            } else {
                crate::materials::material::TexCoordGenerator::Texture
            };
            let current = stages[stage_index].as_mut().expect("current");
            current.tc_gen = tc_gen;
            current.stage.tc_gen = stage_tc;
        }
        if current.is_lightmap {
            has_lightmap_stage = true;
        }
        let first = stages[0].clone();
        if let Some(first) = first {
            if is_blended(&current) && is_blended(&first) {
                stages[stage_index]
                    .as_mut()
                    .expect("current")
                    .fog_adjustment = fog_adjustment(&current);
                if sort == 0 {
                    sort = if current.state_bits & SourceStateBit::DepthMaskTrue.value() != 0 {
                        5
                    } else {
                        9
                    };
                }
            }
        }
        stage_index += 1;
    }
    if sort == 0 {
        sort = 3;
    }
    if stage_index > 1
        && ((profile.vertex_light && !profile.ui_fullscreen) || profile.hardware_permedia2)
    {
        vertex_lighting_collapse(&mut stages, sort, input.lightmap_index);
        stage_index = 1;
        has_lightmap_stage = false;
    }
    let mut lightmap_index = input.lightmap_index;
    if lightmap_index >= 0 && !has_lightmap_stage {
        diagnostics.push(FinishShaderDiagnostic {
            kind: FinishShaderDiagnosticKind::LightmapCleared,
            stage: None,
            message: format!(
                "Shader {} has lightmap but no lightmap stage",
                definition.name
            ),
        });
        lightmap_index = -1;
    }
    let mut source_stages: Vec<FinishedShaderStage> = Vec::new();
    for index in 0..stage_index {
        match stages.get(index) {
            Some(Some(stage)) => source_stages.push(finished_stage(stage)),
            _ => break,
        }
    }
    let iterator = source_material_iterator(
        &MaterialIteratorInput {
            stages: source_stages.clone(),
            sky: definition.sky.is_some(),
            polygon_offset: definition.polygon_offset,
            deform_count: definition.deforms.len() as i64,
        },
        &profile.iterator,
    );
    let num_unfogged_passes = iterator.passes.len();
    if num_unfogged_passes == 0 {
        sort = 7;
    }
    let fog_pass = if sort <= 3 {
        FogPass::Equal
    } else if definition.surface_parms.iter().any(|parm| parm == "fog") {
        FogPass::LessEqual
    } else {
        FogPass::None
    };
    FinishedShader {
        sort,
        lightmap_index,
        has_lightmap_stage,
        source_stages,
        num_unfogged_passes,
        iterator,
        fog_pass,
        diagnostics,
    }
}

fn build_stages(
    definition: &ShaderDefinition,
    images: &[FinishImageMetadata],
) -> [Option<WorkingStage>; 8] {
    let mut stages: [Option<WorkingStage>; 8] = [None, None, None, None, None, None, None, None];
    for (index, parsed) in definition.stages.iter().enumerate() {
        if index >= 8 {
            break;
        }
        let image = match images.get(index) {
            Some(image) => image,
            None => panic!("validated FinishShader stage input became incomplete"),
        };
        stages[index] = Some(working_stage(parsed, image, definition.portal_range));
    }
    stages
}

// --- implicit shaders ---

/// `FinishImplicitShaderInput` in `materials/material-finish.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct FinishImplicitShaderInput {
    pub kind: ImplicitShaderKind,
    pub name: String,
    pub base_image: FinishImageMetadata,
    pub profile: FinishShaderProfile,
    /// `whiteImage` for the `white` kind.
    pub white_image: Option<FinishImageMetadata>,
    /// `lightmapIndex` for the `lightmap` kind (f64 in TS; int32-validated).
    pub lightmap_index: Option<f64>,
    pub lightmap_image: Option<FinishImageMetadata>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImplicitShaderKind {
    Default,
    StencilShadow,
    Dynamic,
    Vertex,
    Picture,
    White,
    Lightmap,
}

fn zero_wave() -> SourceWaveStorage {
    SourceWaveStorage {
        func: SourceWaveFunction::None,
        base: 0.0,
        amplitude: 0.0,
        phase: 0.0,
        frequency: 0.0,
    }
}

fn implicit_stage(
    map: crate::materials::material::ShaderMap,
    rgb_gen: ColorGenerator,
    source_rgb_gen: SourceColorGenerator,
    alpha_gen: AlphaGenerator,
    source_alpha_gen: SourceAlphaGenerator,
    blend: (BlendFactor, BlendFactor),
    depth_func: DepthTest,
    depth_write: bool,
    is_lightmap: bool,
) -> ParsedShaderStage {
    ParsedShaderStage {
        stage: ShaderStage {
            map,
            blend,
            depth_func,
            depth_write,
            alpha_func: crate::submissions::AlphaTest::None,
            detail: false,
            rgb_gen,
            alpha_gen,
            tc_gen: if is_lightmap {
                crate::materials::material::TexCoordGenerator::Lightmap
            } else {
                crate::materials::material::TexCoordGenerator::Texture
            },
            tc_mods: Vec::new(),
        },
        source_state: crate::materials::material::SourceShaderStageState {
            active: true,
            state_bits: source_state_bits(
                if depth_func == DepthTest::Always {
                    DepthTest::LessEqual
                } else {
                    depth_func
                },
                depth_write,
                if blend == (BlendFactor::One, BlendFactor::Zero) {
                    None
                } else {
                    Some(blend)
                },
                crate::submissions::AlphaTest::None,
                false,
                depth_func != DepthTest::Always,
            )
            .expect("implicit stage blend bits"),
            rgb_gen: source_rgb_gen,
            alpha_gen: source_alpha_gen,
            tc_gen: SourceTexCoordGenerator::Bad,
            rgb_wave: zero_wave(),
            alpha_wave: zero_wave(),
            is_lightmap,
            vertex_lightmap: false,
        },
    }
}

fn implicit_definition(
    name: &str,
    stages: Vec<ParsedShaderStage>,
    sort: Option<i64>,
) -> ShaderDefinition {
    ShaderDefinition {
        name: name.to_string(),
        stages,
        surface_parms: Vec::new(),
        cull: CullMode::Front,
        sort,
        sky: None,
        fog: None,
        sun: None,
        deforms: Vec::new(),
        polygon_offset: false,
        no_mip_maps: false,
        no_pic_mip: false,
        entity_mergable: false,
        portal_range: 0.0,
        clamp_time: 0.0,
        warnings: Vec::new(),
        compiler_directives: Vec::new(),
    }
}

/// Builds CreateInternalShaders and the five R_FindShader stage layouts before running FinishShader.
pub fn implicit_shader_input(input: &FinishImplicitShaderInput) -> FinishShaderInput {
    let base_map = crate::materials::material::ShaderMap::Image {
        name: input.name.clone(),
        clamp: input.kind == ImplicitShaderKind::Picture,
    };
    let opaque_blend = (BlendFactor::One, BlendFactor::Zero);
    let filter_blend = (BlendFactor::DstColor, BlendFactor::Zero);
    let (lightmap_index, stages, images, sort) = match input.kind {
        ImplicitShaderKind::Default | ImplicitShaderKind::StencilShadow => {
            let stage = implicit_stage(
                base_map.clone(),
                ColorGenerator::IdentityLighting,
                SourceColorGenerator::Bad,
                AlphaGenerator::Identity,
                SourceAlphaGenerator::Identity,
                opaque_blend,
                DepthTest::LessEqual,
                true,
                false,
            );
            (
                -1i64,
                vec![stage],
                vec![input.base_image.clone()],
                if input.kind == ImplicitShaderKind::StencilShadow {
                    Some(14)
                } else {
                    None
                },
            )
        }
        ImplicitShaderKind::Dynamic => {
            let stage = implicit_stage(
                base_map,
                ColorGenerator::LightingDiffuse,
                SourceColorGenerator::LightingDiffuse,
                AlphaGenerator::Identity,
                SourceAlphaGenerator::Identity,
                opaque_blend,
                DepthTest::LessEqual,
                true,
                false,
            );
            (-1, vec![stage], vec![input.base_image.clone()], None)
        }
        ImplicitShaderKind::Vertex => {
            let stage = implicit_stage(
                base_map,
                ColorGenerator::ExactVertex,
                SourceColorGenerator::ExactVertex,
                AlphaGenerator::Identity,
                SourceAlphaGenerator::Skip,
                opaque_blend,
                DepthTest::LessEqual,
                true,
                false,
            );
            (-3, vec![stage], vec![input.base_image.clone()], None)
        }
        ImplicitShaderKind::Picture => {
            let stage = implicit_stage(
                base_map,
                ColorGenerator::Vertex,
                SourceColorGenerator::Vertex,
                AlphaGenerator::Vertex,
                SourceAlphaGenerator::Vertex,
                (BlendFactor::SrcAlpha, BlendFactor::OneMinusSrcAlpha),
                DepthTest::Always,
                false,
                false,
            );
            (-4, vec![stage], vec![input.base_image.clone()], None)
        }
        ImplicitShaderKind::White => {
            let white = implicit_stage(
                crate::materials::material::ShaderMap::WhiteImage,
                ColorGenerator::IdentityLighting,
                SourceColorGenerator::IdentityLighting,
                AlphaGenerator::Identity,
                SourceAlphaGenerator::Identity,
                opaque_blend,
                DepthTest::LessEqual,
                true,
                false,
            );
            let base = implicit_stage(
                base_map,
                ColorGenerator::Identity,
                SourceColorGenerator::Identity,
                AlphaGenerator::Identity,
                SourceAlphaGenerator::Identity,
                filter_blend,
                DepthTest::LessEqual,
                false,
                false,
            );
            let white_image = match &input.white_image {
                Some(image) => image.clone(),
                None => panic!("implicit white shader requires its white image"),
            };
            (
                -2,
                vec![white, base],
                vec![white_image, input.base_image.clone()],
                None,
            )
        }
        ImplicitShaderKind::Lightmap => {
            let lightmap = implicit_stage(
                crate::materials::material::ShaderMap::Lightmap,
                ColorGenerator::Identity,
                SourceColorGenerator::Identity,
                AlphaGenerator::Identity,
                SourceAlphaGenerator::Identity,
                opaque_blend,
                DepthTest::LessEqual,
                true,
                true,
            );
            let base = implicit_stage(
                base_map,
                ColorGenerator::Identity,
                SourceColorGenerator::Identity,
                AlphaGenerator::Identity,
                SourceAlphaGenerator::Identity,
                filter_blend,
                DepthTest::LessEqual,
                false,
                false,
            );
            let lightmap_index = match input.lightmap_index {
                Some(index) => index,
                None => panic!("implicit lightmap shader requires its lightmap index"),
            };
            if !lightmap_index.is_finite()
                || lightmap_index.trunc() != lightmap_index
                || lightmap_index < 0.0
                || lightmap_index > 0x7fff_ffff as f64
            {
                panic!("Implicit lightmap index must be a non-negative int32");
            }
            let lightmap_image = match &input.lightmap_image {
                Some(image) => image.clone(),
                None => panic!("implicit lightmap shader requires its lightmap image"),
            };
            (
                lightmap_index as i64,
                vec![lightmap, base],
                vec![lightmap_image, input.base_image.clone()],
                None,
            )
        }
    };
    FinishShaderInput {
        definition: implicit_definition(&input.name, stages, sort),
        lightmap_index,
        images,
        profile: input.profile.clone(),
    }
}
