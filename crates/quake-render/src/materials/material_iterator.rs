// SPDX-License-Identifier: GPL-2.0-or-later
//! CollapseMultitexture/ComputeStageIteratorFunc.
//! Port of `src/materials/material-iterator.ts` (renderer/tr_shader.c).

use crate::materials::fog::FogAdjustment;
use crate::materials::material::{
    FinishedStageBinding, ShaderStage, SourceColorGenerator, SourceTexCoordGenerator,
    SourceWaveStorage,
};
use crate::materials::source_state::SourceStateBit;
use crate::submissions::BlendFactor;

/// `IteratorStageFields["alphaGen"]` in `materials/material-iterator.ts`
/// (the `FinishedAlphaGenerator` names from `material-finish.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IteratorAlphaGen {
    Identity,
    Skip,
    Entity,
    OneMinusEntity,
    Vertex,
    OneMinusVertex,
    LightingSpecular,
    Wave,
    Portal,
    Const,
}

/// `FinishedIteratorStage` in `materials/material-iterator.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct FinishedIteratorStage {
    pub stage: ShaderStage,
    pub state_bits: i64,
    pub rgb_gen: SourceColorGenerator,
    pub fog_adjustment: FogAdjustment,
    /// Source alphaGen_t after ParseStage's numeric CGEN_IDENTITY comparison.
    pub alpha_gen: IteratorAlphaGen,
    pub tc_gen: SourceTexCoordGenerator,
    pub rgb_wave: SourceWaveStorage,
    pub alpha_wave: SourceWaveStorage,
    pub is_lightmap: bool,
    pub vertex_lightmap: bool,
    pub active: bool,
    /// `imageTMU: 0 | 1` when active; `null` when inactive.
    pub image_tmu: Option<i64>,
    pub binding: Option<FinishedStageBinding>,
}

/// `MaterialIteratorProfile` in `materials/material-iterator.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialIteratorProfile {
    pub ignore_fast_path: bool,
    pub multitexture: bool,
    pub texture_env_add: bool,
    pub driver_generic: bool,
}

/// `MaterialIteratorInput` in `materials/material-iterator.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialIteratorInput {
    /// FinishShader has already applied image, detail and vertex-light rules.
    pub stages: Vec<FinishedIteratorStage>,
    pub sky: bool,
    pub polygon_offset: bool,
    pub deform_count: i64,
}

/// `IteratorPass` in `materials/material-iterator.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct IteratorPass {
    pub stage: ShaderStage,
    pub state_bits: i64,
    pub rgb_gen: SourceColorGenerator,
    pub fog_adjustment: FogAdjustment,
    pub alpha_gen: IteratorAlphaGen,
    pub bundles: Vec<usize>,
}

/// `MaterialIterator` in `materials/material-iterator.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialIterator {
    pub kind: MaterialIteratorKind,
    pub passes: Vec<IteratorPass>,
    pub multitexture_env: MultitextureEnv,
}

/// `MaterialIterator["kind"]` in `materials/material-iterator.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialIteratorKind {
    Generic,
    VertexLit,
    LightmappedMultitexture,
    Sky,
}

/// `MaterialIterator["multitextureEnv"]` in `materials/material-iterator.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MultitextureEnv {
    None,
    Modulate,
    Add,
}

fn blend_mask() -> i64 {
    SourceStateBit::SrcBlendBits.value() | SourceStateBit::DstBlendBits.value()
}

fn filter_source() -> i64 {
    SourceStateBit::SrcBlendDstColor.value() | SourceStateBit::DstBlendZero.value()
}

fn filter_destination() -> i64 {
    SourceStateBit::SrcBlendZero.value() | SourceStateBit::DstBlendSrcColor.value()
}

fn additive() -> i64 {
    SourceStateBit::SrcBlendOne.value() | SourceStateBit::DstBlendOne.value()
}

fn collapse_blend(
    first: i64,
    second: i64,
) -> Option<(MultitextureEnv, (BlendFactor, BlendFactor), i64)> {
    if second == filter_source() || second == filter_destination() {
        if first == 0 {
            return Some((
                MultitextureEnv::Modulate,
                (BlendFactor::One, BlendFactor::Zero),
                0,
            ));
        }
        if first == filter_source() || first == filter_destination() {
            return Some((
                MultitextureEnv::Modulate,
                (BlendFactor::DstColor, BlendFactor::Zero),
                filter_source(),
            ));
        }
    }
    if second == additive() {
        if first == 0 {
            return Some((
                MultitextureEnv::Add,
                (BlendFactor::One, BlendFactor::Zero),
                0,
            ));
        }
        if first == additive() {
            return Some((
                MultitextureEnv::Add,
                (BlendFactor::One, BlendFactor::One),
                additive(),
            ));
        }
    }
    None
}

fn same_wave(a: &SourceWaveStorage, b: &SourceWaveStorage) -> bool {
    a.func == b.func
        && (a.base as f32).to_bits() == (b.base as f32).to_bits()
        && (a.amplitude as f32).to_bits() == (b.amplitude as f32).to_bits()
        && (a.phase as f32).to_bits() == (b.phase as f32).to_bits()
        && (a.frequency as f32).to_bits() == (b.frequency as f32).to_bits()
}

/** Only the first two stages are considered once; source does not collapse to a fixed point. */
pub fn source_material_iterator(
    input: &MaterialIteratorInput,
    profile: &MaterialIteratorProfile,
) -> MaterialIterator {
    let mut passes: Vec<IteratorPass> = input
        .stages
        .iter()
        .enumerate()
        .map(|(index, stage)| IteratorPass {
            stage: stage.stage.clone(),
            state_bits: stage.state_bits,
            rgb_gen: stage.rgb_gen,
            fog_adjustment: stage.fog_adjustment,
            alpha_gen: stage.alpha_gen,
            bundles: vec![index],
        })
        .collect();
    let mut multitexture_env = MultitextureEnv::None;
    let (a, b) = (input.stages.first(), input.stages.get(1));
    if let (Some(a), Some(b)) = (a, b) {
        if profile.multitexture
            && a.active
            && b.active
            && (profile.driver_generic || a.image_tmu != b.image_tmu)
            && (a.state_bits & !(blend_mask() | SourceStateBit::DepthMaskTrue.value())) == (b.state_bits & !(blend_mask() | SourceStateBit::DepthMaskTrue.value()))
            && a.rgb_gen == b.rgb_gen
            && a.alpha_gen == b.alpha_gen
            && (a.rgb_gen != SourceColorGenerator::Waveform || same_wave(&a.rgb_wave, &b.rgb_wave))
            // Original typo compares alphaGen to CGEN_WAVEFORM (8), i.e. AGEN_PORTAL.
            && (a.alpha_gen != IteratorAlphaGen::Portal || same_wave(&a.alpha_wave, &b.alpha_wave))
        {
            if let Some((env, blend, bits)) =
                collapse_blend(a.state_bits & blend_mask(), b.state_bits & blend_mask())
            {
                if env != MultitextureEnv::Add
                    || (profile.texture_env_add && a.rgb_gen == SourceColorGenerator::Identity)
                {
                    multitexture_env = env;
                    let merged = IteratorPass {
                        stage: ShaderStage {
                            blend,
                            ..a.stage.clone()
                        },
                        state_bits: (a.state_bits & !blend_mask()) | bits,
                        rgb_gen: a.rgb_gen,
                        fog_adjustment: a.fog_adjustment,
                        alpha_gen: a.alpha_gen,
                        bundles: if a.is_lightmap {
                            vec![1, 0]
                        } else {
                            vec![0, 1]
                        },
                    };
                    passes.splice(0..2, std::iter::once(merged));
                }
            }
        }
    }
    let mut kind = MaterialIteratorKind::Generic;
    let first = passes.first();
    if input.sky {
        kind = MaterialIteratorKind::Sky;
    } else if !profile.ignore_fast_path
        && passes.len() == 1
        && first.is_some()
        && !input.polygon_offset
        && input.deform_count == 0
    {
        let first = first.expect("single pass");
        if first.rgb_gen == SourceColorGenerator::LightingDiffuse
            && first.alpha_gen == IteratorAlphaGen::Identity
            && input.stages[first.bundles[0]].tc_gen == SourceTexCoordGenerator::Texture
            && multitexture_env == MultitextureEnv::None
        {
            kind = MaterialIteratorKind::VertexLit;
        }
        if first.rgb_gen == SourceColorGenerator::Identity
            && first.alpha_gen == IteratorAlphaGen::Identity
            && input.stages[first.bundles[0]].tc_gen == SourceTexCoordGenerator::Texture
            && first
                .bundles
                .get(1)
                .map(|index| input.stages[*index].tc_gen == SourceTexCoordGenerator::Lightmap)
                .unwrap_or(false)
            && multitexture_env != MultitextureEnv::None
        {
            kind = MaterialIteratorKind::LightmappedMultitexture;
        }
    }
    MaterialIterator {
        kind,
        passes,
        multitexture_env,
    }
}

#[cfg(test)]
mod tests;
