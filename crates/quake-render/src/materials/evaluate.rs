// SPDX-License-Identifier: GPL-2.0-or-later
//! Ordered Q3 stage evaluation.
//! Port of `src/materials/evaluate.ts` (renderer/tr_shade.c and
//! tr_shade_calc.c).

use crate::materials::color::{animated_picture_index, evaluate_stage_color, StageColorContext};
use crate::materials::compile::CompiledMaterial;
use crate::materials::deform::{deform_geometry, DeformView, RendererNoise};
use crate::materials::dlight::{project_dlight_texture, receives_projected_dlights};
use crate::materials::fog::{attenuate_fog_color, fog_pass_state, FogAdjustment};
use crate::materials::geometry::{MaterialDeformState, MaterialGeometry, MaterialVertex};
use crate::materials::legacy::{LegacyBatchTexturing, LegacyDrawBatch, SubmissionTextureBundle};
use crate::materials::material::{
    evaluate_tex_coords_with_gen, stage_state, FinishedStageBinding, ShaderDefinition, ShaderStage,
    SourceColorGenerator, SourceTexCoordGenerator, TexCoordContext, VertexDeformation,
};
use crate::materials::material_finish::FogPass;
use crate::materials::material_iterator::{
    source_material_iterator, IteratorAlphaGen, MaterialIteratorKind, MultitextureEnv,
};
use crate::materials::source_state::{source_state_changes, PolygonMode, SourceStateChange};
use crate::submissions::{
    BatchFog, BatchLighting, BlendEnvironment, BlendFactor, DepthTest, FogEffect, Q2WorldPass,
    RenderState, TextureBinding,
};
use crate::vmath::{Vec2f64, Vec3f64, Vec4f64};
use std::rc::Rc;

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

fn fog_effect(adjustment: FogAdjustment) -> FogEffect {
    match adjustment {
        FogAdjustment::None => FogEffect::None,
        FogAdjustment::Rgb => FogEffect::Rgb,
        FogAdjustment::Alpha => FogEffect::Alpha,
        FogAdjustment::Rgba => FogEffect::Rgba,
    }
}

fn fog_pass(pass: FogPass) -> crate::materials::fog::FogPass {
    match pass {
        FogPass::None => crate::materials::fog::FogPass::None,
        FogPass::Equal => crate::materials::fog::FogPass::Equal,
        FogPass::LessEqual => crate::materials::fog::FogPass::LessEqual,
    }
}

fn fog_color(color: Vec3f64) -> quake_contracts::math::Vec3 {
    quake_contracts::math::Vec3 {
        x: color.x as f32,
        y: color.y as f32,
        z: color.z as f32,
    }
}

fn retained_state(bits: i64, initial: RenderState) -> RenderState {
    let mut result = initial;
    let changes = source_state_changes(None, bits).unwrap_or_else(|message| panic!("{message}"));
    for change in changes {
        match change {
            SourceStateChange::DepthFunction { value } => {
                result.depth_test = value;
            }
            SourceStateChange::BlendEnabled {
                source,
                destination,
            } => {
                result.blend_source = source;
                result.blend_destination = destination;
            }
            SourceStateChange::BlendDisabled => {
                result.blend_source = BlendFactor::One;
                result.blend_destination = BlendFactor::Zero;
            }
            SourceStateChange::DepthWrite { value } => {
                result.depth_write = value;
            }
            SourceStateChange::PolygonMode { value } => {
                if value == PolygonMode::Line {
                    panic!("Material polygon-line state requires explicit line geometry");
                }
            }
            SourceStateChange::DepthTest { enabled } => {
                if !enabled {
                    result.depth_test = DepthTest::Always;
                    result.depth_write = false;
                }
            }
            SourceStateChange::AlphaTest { value } => {
                result.alpha_test = value;
            }
        }
    }
    result
}

pub fn texture_binding(binding: &FinishedStageBinding, time: f64) -> TextureBinding {
    match binding {
        FinishedStageBinding::RetainCurrentTexture => TextureBinding::RetainCurrentTexture,
        FinishedStageBinding::Video { source } => {
            // TS returns the cinematic source itself as a
            // `DynamicImageSource`; its `resolve(apply)` uploads the
            // current frame at draw execution. The staged Rust
            // contract tracks numeric identity (see
            // `ShaderCinematicSource::dynamic_id`).
            TextureBinding::DynamicImage {
                source: Rc::new(crate::submissions::DynamicImageSource {
                    id: source.dynamic_id(),
                }),
            }
        }
        FinishedStageBinding::Images { playback } => {
            let frame = match playback {
                crate::materials::material::FinishedImagePlayback::Single { image: frame } => frame,
                crate::materials::material::FinishedImagePlayback::Animation {
                    frequency,
                    frames,
                } => {
                    let index = animated_picture_index(time, *frequency, frames.len() as i64)
                        .unwrap_or_else(|message| panic!("{message}"));
                    match frames.get(index as usize) {
                        Some(frame) => frame,
                        None => {
                            panic!("Animation frame is outside the registered image bundle")
                        }
                    }
                }
            };
            TextureBinding::BindImage {
                image: Rc::new(crate::submissions::RendererImage {
                    ordinal: frame.ordinal as u32,
                }),
            }
        }
    }
}

fn evaluate_coordinates(
    stage: &ShaderStage,
    tc_gen: SourceTexCoordGenerator,
    vertex: &MaterialVertex,
    time: f64,
    context: &MaterialDrawContext,
    fog_coordinates: Option<&dyn Fn(Vec3f64) -> Vec2f64>,
) -> Vec2f64 {
    let mut generator = stage.tc_gen;
    let mut input = vertex.tex_coord;
    match tc_gen {
        SourceTexCoordGenerator::Bad => {
            panic!("Uninitialized source texture coordinates need retained tess storage")
        }
        SourceTexCoordGenerator::Identity => {
            input = Vec2f64::default();
            generator = crate::materials::material::TexCoordGenerator::Texture;
        }
        SourceTexCoordGenerator::Texture => {
            generator = crate::materials::material::TexCoordGenerator::Texture;
        }
        SourceTexCoordGenerator::Lightmap => {
            generator = crate::materials::material::TexCoordGenerator::Lightmap;
        }
        SourceTexCoordGenerator::EnvironmentMapped => {
            generator = crate::materials::material::TexCoordGenerator::Environment;
        }
        SourceTexCoordGenerator::Fog => {
            match fog_coordinates {
                Some(coordinates) => {
                    input = coordinates(vertex.position);
                }
                None => {
                    input = Vec2f64::default();
                }
            }
            generator = crate::materials::material::TexCoordGenerator::Texture;
        }
        SourceTexCoordGenerator::Vector => {
            if !matches!(
                generator,
                crate::materials::material::TexCoordGenerator::Vector { .. }
            ) {
                panic!("Vector texture coordinates lost source projection vectors");
            }
        }
    }
    evaluate_tex_coords_with_gen(
        stage,
        &generator,
        input,
        vertex.position,
        vertex.normal,
        time,
        &TexCoordContext {
            lightmap: Some(vertex.lightmap_coord),
            view_origin: Some(context.local_view_origin),
            shader_tex_coord: Some(context.shader_tex_coord),
        },
    )
    .unwrap_or_else(|message| panic!("{message}"))
}

/// `MaterialDrawContext.fog` in `materials/evaluate.ts`.
pub struct FogVolumeStage {
    pub coordinates: Box<dyn Fn(Vec3f64) -> Vec2f64>,
    pub texture: TextureBinding,
    pub color: Vec4f64,
}

/// One Q1 exponential fog volume in `MaterialDrawContext.q1Fog`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1FogContext {
    pub density: f64,
    pub color: Vec3f64,
    pub texture: TextureBinding,
}

/// `MaterialDrawContext` in `materials/evaluate.ts`.
pub struct MaterialDrawContext<'a> {
    pub time: f64,
    pub time_offset: f64,
    pub refdef_time: f64,
    pub shader_tex_coord: Vec2f64,
    pub deform_view: DeformView,
    pub projection_shadow: Option<crate::materials::deform::ProjectionShadowContext>,
    pub render_text: Vec<String>,
    pub noise: &'a RendererNoise,
    pub identity_light: f64,
    pub entity_rgba: Vec4f64,
    pub lighting: Option<crate::materials::q3_lighting::EntityLighting>,
    pub view_origin: Vec3f64,
    pub local_view_origin: Vec3f64,
    pub dynamic_lights: Option<DynamicLights>,
    pub dynamic_light_batches: Option<&'a dyn Fn(&MaterialGeometry) -> Vec<LegacyDrawBatch>>,
    pub model_lighting: Option<&'a dyn Fn(&MaterialGeometry) -> BatchLighting>,
    pub lightmap_lighting: Option<&'a dyn Fn(&MaterialGeometry) -> BatchLighting>,
    pub depth_range: [f64; 2],
    pub polygon_offset: Option<(f64, f64)>,
    pub q1_fog: Option<Q1FogContext>,
    pub fog: Option<FogVolumeStage>,
    pub project: &'a dyn Fn(Vec3f64) -> Vec4f64,
}

/// `MaterialDrawContext.dynamicLights` in `materials/evaluate.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DynamicLights {
    pub lights: Vec<crate::materials::q3_lighting::DynamicLight>,
    pub mask: i64,
    pub image: crate::submissions::RendererImage,
}

/** Invoke per draw at execution time. Sky surfaces require the sky geometry path. */
pub fn prepare_material_batches(
    compiled: &CompiledMaterial,
    input: &MaterialGeometry,
    context: &MaterialDrawContext,
) -> Vec<LegacyDrawBatch> {
    if compiled.finished.iterator.kind == MaterialIteratorKind::Sky {
        panic!("Sky materials require sky-box/cloud geometry preparation before ordinary stage evaluation");
    }
    evaluate_material_passes(compiled, input, context)
}

/// Sky frontend may call this after generating the source cloud coordinates.
pub fn evaluate_material_passes(
    compiled: &CompiledMaterial,
    input: &MaterialGeometry,
    context: &MaterialDrawContext,
) -> Vec<LegacyDrawBatch> {
    let definition: &ShaderDefinition = &compiled.registered.definition;
    let mut time = context.time - context.time_offset;
    if definition.clamp_time != 0.0 && time >= definition.clamp_time {
        time = definition.clamp_time;
    }
    time = fround(time);
    let has_active_deform = definition
        .deforms
        .iter()
        .any(|deform| *deform != VertexDeformation::None);
    let geometry: std::borrow::Cow<'_, MaterialGeometry> = if has_active_deform {
        let mut deform_state = MaterialDeformState::new(
            input.clone(),
            context.refdef_time,
            context.render_text.clone(),
            Some(definition.name.clone()),
        );
        std::borrow::Cow::Owned(
            deform_geometry(
                &mut deform_state,
                &definition.deforms,
                &context.deform_view,
                time,
                context.noise,
                context.projection_shadow.as_ref(),
            )
            .unwrap_or_else(|message| panic!("{message}")),
        )
    } else {
        std::borrow::Cow::Borrowed(input)
    };
    let mut batches: Vec<LegacyDrawBatch> = Vec::new();
    let mut previous_colors: Vec<Vec4f64> = vec![Vec4f64::default(); geometry.vertices.len()];
    let lightmap_lighting = match (
        &context.lightmap_lighting,
        compiled.finished.has_lightmap_stage,
    ) {
        (Some(callback), true) => Some(callback(&geometry)),
        _ => None,
    };
    let model_lighting = match (
        &context.model_lighting,
        compiled
            .finished
            .source_stages
            .iter()
            .any(|stage| stage.rgb_gen == SourceColorGenerator::LightingDiffuse),
    ) {
        (Some(callback), true) => Some(callback(&geometry)),
        _ => None,
    };
    let iterator = match (&lightmap_lighting, &model_lighting) {
        (None, None) => compiled.finished.iterator.clone(),
        _ => source_material_iterator(
            &crate::materials::material_iterator::MaterialIteratorInput {
                stages: compiled.finished.source_stages.clone(),
                sky: definition.sky.is_some(),
                polygon_offset: definition.polygon_offset,
                deform_count: definition.deforms.len() as i64,
            },
            &crate::materials::material_iterator::MaterialIteratorProfile {
                ignore_fast_path: true,
                multitexture: false,
                texture_env_add: false,
                driver_generic: true,
            },
        ),
    };
    let mut first_vertices: Option<Vec<crate::materials::legacy::LegacyRenderVertex>> = None;
    for pass in &iterator.passes {
        let first = &pass
            .bundles
            .first()
            .map(|bundle| at(&compiled.finished.source_stages, *bundle))
            .unwrap_or_else(|| panic!("Material pass lost its registered stage"));
        if !first.active {
            continue;
        }
        let mut render_state =
            retained_state(pass.state_bits, stage_state(&pass.stage, definition.cull));
        render_state.depth_range = context.depth_range;
        render_state.polygon_offset = if definition.polygon_offset {
            context.polygon_offset
        } else {
            None
        };
        let Some(binding) = &first.binding else {
            continue;
        };
        let texture = texture_binding(binding, time);
        let adjustment = pass.fog_adjustment;
        let fragment_fog = match &context.q1_fog {
            Some(q1_fog) if q1_fog.density > 0.0 => Some(BatchFog::Exp2 {
                effect: Some(fog_effect(adjustment)),
                color: fog_color(q1_fog.color),
                density: q1_fog.density,
            }),
            _ => None,
        };
        let vertices: Vec<crate::materials::legacy::LegacyRenderVertex> = geometry
            .vertices
            .iter()
            .enumerate()
            .map(|(index, vertex)| {
                let previous_color = previous_colors.get(index).copied().unwrap_or_default();
                let color_context = StageColorContext {
                    time,
                    identity_light: context.identity_light,
                    entity_rgba: context.entity_rgba,
                    lighting: context.lighting,
                    view_origin: context.view_origin,
                    local_view_origin: context.local_view_origin,
                    noise: context.noise,
                    previous_color,
                };
                let color = evaluate_stage_color(
                    &pass.stage,
                    vertex,
                    &color_context,
                    pass.alpha_gen == IteratorAlphaGen::Skip,
                    Some(pass.rgb_gen),
                )
                .unwrap_or_else(|message| panic!("{message}"));
                let color = match &context.fog {
                    Some(fog) => {
                        attenuate_fog_color(color, adjustment, (fog.coordinates)(vertex.position))
                    }
                    None => color,
                };
                previous_colors[index] = color;
                let position = match first_vertices.as_ref().and_then(|verts| verts.get(index)) {
                    Some(previous) => previous.position,
                    None => (context.project)(vertex.position),
                };
                let tex_coord = evaluate_coordinates(
                    &first.stage,
                    first.tc_gen,
                    vertex,
                    time,
                    context,
                    context
                        .fog
                        .as_ref()
                        .map(|fog| fog.coordinates.as_ref() as &dyn Fn(Vec3f64) -> Vec2f64),
                );
                crate::materials::legacy::LegacyRenderVertex {
                    position,
                    tex_coord,
                    color,
                }
            })
            .collect();
        if first_vertices.is_none() {
            first_vertices = Some(vertices.clone());
        }
        match pass.bundles.get(1) {
            None => {
                let lighting = if first.is_lightmap && lightmap_lighting.is_some() {
                    // `{ ...lightmapLighting, pass: "material-lightmap" }`
                    let mut lighting = lightmap_lighting.clone().expect("lightmap");
                    if let BatchLighting::Q2World { pass: q2_pass, .. } = &mut lighting {
                        *q2_pass = Q2WorldPass::MaterialLightmap;
                    }
                    lighting
                } else if pass.rgb_gen == SourceColorGenerator::LightingDiffuse
                    && model_lighting.is_some()
                {
                    model_lighting.clone().expect("model")
                } else {
                    BatchLighting::Vertex
                };
                batches.push(LegacyDrawBatch {
                    fog: fragment_fog.clone(),
                    indices: geometry.indices.iter().map(|index| *index as u32).collect(),
                    texture: Rc::new(texture),
                    state: render_state,
                    lighting,
                    texturing: LegacyBatchTexturing::Single { vertices },
                });
            }
            Some(_) => {
                let second = at(&compiled.finished.source_stages, pass.bundles[1]);
                let Some(second_binding) =
                    second.active.then_some(second.binding.as_ref()).flatten()
                else {
                    batches.push(LegacyDrawBatch {
                        fog: fragment_fog.clone(),
                        indices: geometry.indices.iter().map(|index| *index as u32).collect(),
                        texture: Rc::new(texture),
                        state: render_state,
                        lighting: BatchLighting::Vertex,
                        texturing: LegacyBatchTexturing::Single { vertices },
                    });
                    continue;
                };
                let second_texture = texture_binding(second_binding, time);
                let environment = if iterator.multitexture_env == MultitextureEnv::Add {
                    BlendEnvironment::Add
                } else {
                    BlendEnvironment::Modulate
                };
                let paired: Vec<crate::materials::legacy::LegacyMultitextureVertex> = vertices
                    .iter()
                    .enumerate()
                    .map(|(index, vertex)| {
                        let source = match geometry.vertices.get(index) {
                            Some(source) => source,
                            None => panic!("Material vertex indexing escaped the source geometry"),
                        };
                        let tex_coord2 = evaluate_coordinates(
                            &second.stage,
                            second.tc_gen,
                            source,
                            time,
                            context,
                            context
                                .fog
                                .as_ref()
                                .map(|fog| fog.coordinates.as_ref() as &dyn Fn(Vec3f64) -> Vec2f64),
                        );
                        crate::materials::legacy::LegacyMultitextureVertex {
                            base: *vertex,
                            tex_coord2,
                        }
                    })
                    .collect();
                batches.push(LegacyDrawBatch {
                    fog: fragment_fog.clone(),
                    indices: geometry.indices.iter().map(|index| *index as u32).collect(),
                    texture: Rc::new(texture),
                    state: render_state,
                    lighting: BatchLighting::Vertex,
                    texturing: LegacyBatchTexturing::Pair {
                        vertices: paired,
                        second: Rc::new(SubmissionTextureBundle {
                            binding: Rc::new(second_texture),
                            environment,
                        }),
                    },
                });
            }
        }
    }
    if context.dynamic_light_batches.is_some() || context.dynamic_lights.is_some() {
        let receives =
            receives_projected_dlights(&crate::materials::dlight::DlightCompiledMaterial {
                sort: compiled.finished.sort as f64,
                iterator_kind: compiled.finished.iterator.kind,
                surface_parms: definition.surface_parms.clone(),
            });
        if receives {
            match &context.dynamic_light_batches {
                Some(callback) => batches.extend(callback(&geometry)),
                None => {
                    let dynamic = context.dynamic_lights.as_ref().expect("dynamic lights");
                    for batch in project_dlight_texture(
                        &geometry,
                        dynamic.mask as f64,
                        &dynamic.lights,
                        dynamic.image,
                        context.project,
                        definition.cull,
                    ) {
                        let mut batch = batch;
                        batch.state.depth_range = context.depth_range;
                        batch.state.polygon_offset = if definition.polygon_offset {
                            context.polygon_offset
                        } else {
                            None
                        };
                        batches.push(batch);
                    }
                }
            }
        }
    }
    if let Some(fog) = context.fog.as_ref() {
        if compiled.finished.fog_pass != FogPass::None {
            let mut fog_state =
                fog_pass_state(fog_pass(compiled.finished.fog_pass), definition.cull);
            fog_state.depth_range = context.depth_range;
            fog_state.polygon_offset = if definition.polygon_offset {
                context.polygon_offset
            } else {
                None
            };
            batches.push(LegacyDrawBatch {
                fog: None,
                indices: geometry.indices.iter().map(|index| *index as u32).collect(),
                texture: Rc::new(fog.texture.clone()),
                state: fog_state,
                lighting: BatchLighting::Vertex,
                texturing: LegacyBatchTexturing::Single {
                    vertices: geometry
                        .vertices
                        .iter()
                        .map(|vertex| crate::materials::legacy::LegacyRenderVertex {
                            position: (context.project)(vertex.position),
                            tex_coord: (fog.coordinates)(vertex.position),
                            color: fog.color,
                        })
                        .collect(),
                },
            });
        }
    }
    if let Some(q1_fog) = &context.q1_fog {
        if q1_fog.density > 0.0 {
            for batch in &mut batches {
                if batch.fog.is_none() {
                    batch.fog = Some(BatchFog::Exp2 {
                        effect: Some(FogEffect::None),
                        color: fog_color(q1_fog.color),
                        density: q1_fog.density,
                    });
                }
            }
            if compiled.finished.fog_pass != FogPass::None {
                let mut fog_state =
                    fog_pass_state(fog_pass(compiled.finished.fog_pass), definition.cull);
                fog_state.depth_range = context.depth_range;
                fog_state.polygon_offset = if definition.polygon_offset {
                    context.polygon_offset
                } else {
                    None
                };
                batches.push(LegacyDrawBatch {
                    fog: Some(BatchFog::Exp2 {
                        effect: Some(FogEffect::Overlay),
                        color: fog_color(q1_fog.color),
                        density: q1_fog.density,
                    }),
                    indices: geometry.indices.iter().map(|index| *index as u32).collect(),
                    texture: Rc::new(q1_fog.texture.clone()),
                    state: fog_state,
                    lighting: BatchLighting::Vertex,
                    texturing: LegacyBatchTexturing::Single {
                        vertices: geometry
                            .vertices
                            .iter()
                            .map(|vertex| crate::materials::legacy::LegacyRenderVertex {
                                position: (context.project)(vertex.position),
                                tex_coord: Vec2f64::default(),
                                color: Vec4f64 {
                                    x: 1.0,
                                    y: 1.0,
                                    z: 1.0,
                                    w: 1.0,
                                },
                            })
                            .collect(),
                    },
                });
            }
        }
    }
    batches
}

fn at<T: Clone>(items: &[T], index: usize) -> T {
    match items.get(index) {
        Some(value) => value.clone(),
        None => panic!("evaluate index {index} outside {}", items.len()),
    }
}
