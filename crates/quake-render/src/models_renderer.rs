// SPDX-License-Identifier: GPL-2.0-or-later
//! Model submission renderer (`render/scene/models/renderer.ts`).
//! Copyright (C) 1996-2005 Id Software, Inc. GPL-2.0-or-later.
//!
//! Provider/world registries (textures, shaders, the destination world)
//! are staged behind small interfaces: the TS `SceneTextureLoader`,
//! `SceneShaderRegistry` and `WorldScene` contracts land with their own
//! ports. Vertex-identity caches are recomputed (behaviorally
//! identical).

use crate::materials::legacy::{
    prepare_legacy_material_batches, LegacyBatchTexturing, LegacyDrawBatch,
    LegacyMaterialDrawContext, LegacyMultitextureVertex, LegacyRenderVertex,
};
use crate::materials::lighting::BuiltLightmapEncoding;
use crate::models_lighting::{
    alias_shadow_light_fractions, alias_shadow_point, q1_alias_shadow_direction,
    q1_alias_shadow_point, q2_alias_light, q2_shell_color, Q2_SHELL_MASK,
};
use crate::models_pose::EntityFlags;
use crate::models_prepare::{
    ModelSourceOptions, PreparedModelEntity, PreparedModelSurface, SceneEntity,
};
use crate::models_types::{DefaultImageReason, ModelImageSelection};
use crate::shadows::{shadow_caster, ShadowCaster};
use crate::skin::flood_skin;
use crate::submissions::{
    compiled_draw_group, sequence_draw_group, shadow_volume_group, BatchLighting, BatchPrimitive,
    BatchTexturing, BlendFactor, DepthTest, DrawBatch, MultitextureVertex, Q2FragmentLight,
    Q2ShadowAtlas, RenderState, RenderVertex, RendererImage, SceneGroup, SequencePhase,
    TextureBinding, TextureBundle,
};
use crate::submissions::{AlphaTest, CullMode};
use crate::transform::model_world_point;
use crate::view::{create_view_projector, SceneCamera};
use crate::vmath::{Vec2f64, Vec3f64, Vec4f64};
use quake_contracts::content::GameFamily;
use quake_contracts::math::{Vec3, Vec4};
use quake_formats::q12_common::TimedFrames;
use std::collections::HashMap;
use std::rc::Rc;

/// Staged `SceneTexture` (alias of the ported texture loader's type).
pub type StagedTexture = crate::textures::SceneTexture;

// The real `crate::textures::SceneTextureLoader` is used directly.

/// Staged compiled-material handle (the registry contract slice).
#[derive(Clone, Debug, PartialEq)]
pub struct StagedCompiled {
    pub id: u64,
}

/// Staged `SceneShaderRegistry` interface (subset the renderer calls).
pub trait ShaderRegistry {
    fn register(&mut self, name: &str) -> Result<StagedCompiled, String>;
    fn has_cinematic(&self, name: &str) -> bool;
    fn source_material(&self, role: &str) -> Option<StagedCompiled>;

    /// Compiled material data for Q3 draws (`CompiledMaterial` from the
    /// shader-registration port).
    fn compiled_material(&self, _id: u64) -> Option<crate::materials::compile::CompiledMaterial> {
        None
    }
}

/// Render provider (`ModelRenderProvider`).
pub struct ModelRenderProvider {
    pub family: GameFamily,
    pub model_policy: Option<crate::models_replacements::ModelReplacementPolicy>,
    pub palette: Option<Rc<crate::resources::Palette>>,
    pub textures: Rc<crate::textures::SceneTextureLoader>,
    pub shaders: Box<dyn ShaderRegistry>,
}

/// Staged view input (TS `WorldViewInput` slice the renderer reads).
pub struct ModelViewInput<'a> {
    pub camera: SceneCamera,
    pub time: f64,
    pub q1_styles: Option<&'a [f64]>,
    pub q2_styles: Option<&'a [crate::materials::lighting::Q2LightStyle]>,
    pub lights: &'a [crate::materials::lighting::SurfaceDynamicLight],
    pub q3_lights: &'a [crate::materials::q3_lighting::DynamicLight],
    pub q2_fragment_lights: Option<&'a [Q2FragmentLight]>,
    pub q2_shadow_atlas: Option<Q2ShadowAtlas>,
    pub world_space_batches: bool,
    pub identity_light: Option<f64>,
    pub model_shadows: Option<i64>,
    pub no_world_model: bool,
}

/// Staged destination world (`WorldScene` slice the renderer reads).
pub struct RendererWorld {
    pub sampler: crate::models_light_sampler::ModelLightSampler,
    pub map_kind: u8,
    pub fog_entries: Vec<FogEntry>,
    pub white_image: RendererImage,
    pub fog_image: RendererImage,
}

#[derive(Clone, Debug)]
pub struct FogEntry {
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    pub color: Vec4,
    pub surface: Option<crate::materials::fog::FogPlane>,
    pub tc_scale: f64,
}

impl FogEntry {
    pub fn from_volume(volume: &crate::materials::fog::FogVolume) -> Self {
        Self {
            bounds_min: Vec3 {
                x: volume.bounds_min.x as f32,
                y: volume.bounds_min.y as f32,
                z: volume.bounds_min.z as f32,
            },
            bounds_max: Vec3 {
                x: volume.bounds_max.x as f32,
                y: volume.bounds_max.y as f32,
                z: volume.bounds_max.z as f32,
            },
            color: Vec4 {
                x: volume.color.x as f32,
                y: volume.color.y as f32,
                z: volume.color.z as f32,
                w: volume.color.w as f32,
            },
            surface: volume.surface,
            tc_scale: volume.tc_scale,
        }
    }

    pub fn to_fog_volume(&self) -> crate::materials::fog::FogVolume {
        crate::materials::fog::FogVolume {
            bounds_min: Vec3f64 {
                x: f64::from(self.bounds_min.x),
                y: f64::from(self.bounds_min.y),
                z: f64::from(self.bounds_min.z),
            },
            bounds_max: Vec3f64 {
                x: f64::from(self.bounds_max.x),
                y: f64::from(self.bounds_max.y),
                z: f64::from(self.bounds_max.z),
            },
            surface: self.surface,
            color: Vec4f64 {
                x: f64::from(self.color.x),
                y: f64::from(self.color.y),
                z: f64::from(self.color.z),
                w: f64::from(self.color.w),
            },
            tc_scale: self.tc_scale,
        }
    }
}

/// `selections` in `render/scene/models/renderer.ts` (pure).
fn selections(entity: &SceneEntity, options: &ModelSourceOptions) -> Vec<ModelImageSelection> {
    let mut result = vec![
        ModelImageSelection::White,
        ModelImageSelection::Default {
            reason: DefaultImageReason::MissingSkinSurface,
        },
        ModelImageSelection::Default {
            reason: DefaultImageReason::NoSkin,
        },
    ];
    if let Some(custom) = &options.custom_shader {
        result.push(ModelImageSelection::External {
            name: custom.clone(),
        });
    }
    if let Some(custom_skin) = &options.custom_skin {
        for (_, shader) in custom_skin {
            result.push(ModelImageSelection::External {
                name: shader.clone(),
            });
        }
    }
    match &entity.model {
        crate::models_prepare::DecodedModel::Q1Mdl { model, .. } => {
            if let Some((name, width, height, pixels)) = &options.indexed_skin {
                result.push(ModelImageSelection::Indexed {
                    name: name.clone(),
                    width: *width,
                    height: *height,
                    pixels: pixels.clone(),
                    transparent_index: None,
                    fullbright: true,
                });
            } else {
                for (skin, group) in model.skins.iter().enumerate() {
                    for (frame, pixels) in enumerate_timed(group) {
                        result.push(ModelImageSelection::Indexed {
                            name: format!("{}:skin:{skin}:{frame}", entity.resource_id),
                            width: model.skin_width as usize,
                            height: model.skin_height as usize,
                            pixels: pixels.clone(),
                            transparent_index: None,
                            fullbright: true,
                        });
                    }
                }
            }
        }
        crate::models_prepare::DecodedModel::Q1Spr(model) => {
            for (frame, group) in model.frames.iter().enumerate() {
                for (subframe, sprite) in enumerate_sprite_frames(group) {
                    result.push(ModelImageSelection::Indexed {
                        name: format!("{}:frame:{frame}:{subframe}", entity.resource_id),
                        width: sprite.width as usize,
                        height: sprite.height as usize,
                        pixels: sprite.pixels.clone(),
                        transparent_index: Some(255),
                        fullbright: true,
                    });
                }
            }
        }
        crate::models_prepare::DecodedModel::Q2Md2 { model, .. } => {
            for skin in &model.skins {
                result.push(ModelImageSelection::External { name: skin.clone() });
            }
        }
        crate::models_prepare::DecodedModel::Q2Sp2(model) => {
            for frame in &model.frames {
                result.push(ModelImageSelection::External {
                    name: frame.image.clone(),
                });
            }
        }
        crate::models_prepare::DecodedModel::Q3Md3(model) => {
            let choices: &[quake_formats::md3::DecodedMd3Model] = &[];
            let _ = choices;
            for lod in options
                .q3_lods
                .clone()
                .unwrap_or_else(|| vec![Some((*model).clone())])
                .into_iter()
                .flatten()
            {
                for surface in &lod.surfaces {
                    for shader in &surface.shaders {
                        result.push(ModelImageSelection::External {
                            name: shader.name.clone(),
                        });
                    }
                }
            }
        }
        crate::models_prepare::DecodedModel::Q3Md4(model) => {
            for lod in &model.model.lods {
                for surface in &lod.surfaces {
                    result.push(ModelImageSelection::External {
                        name: surface.shader.clone(),
                    });
                }
            }
        }
        crate::models_prepare::DecodedModel::Md5(view) => {
            collect_md5_selections(&view.skin_selection, view.meshes, &mut result);
        }
        crate::models_prepare::DecodedModel::Md5Borrowed(view) => {
            collect_md5_selections(&view.skin_selection, view.meshes, &mut result);
        }
        crate::models_prepare::DecodedModel::Iqm(model) => {
            for mesh in &model.meshes {
                if !mesh.material.is_empty() {
                    result.push(ModelImageSelection::External {
                        name: mesh.material.clone(),
                    });
                }
            }
        }
        crate::models_prepare::DecodedModel::BrushModel => {}
    }
    result
}

fn collect_md5_selections(
    skin_selection: &crate::models_prepare::Md5SkinSelection,
    meshes: &[quake_formats::md5::Md5Mesh],
    result: &mut Vec<ModelImageSelection>,
) {
    match skin_selection {
        crate::models_prepare::Md5SkinSelection::Q1MdlReplacement {
            mesh_skin_groups, ..
        } => {
            for mesh in mesh_skin_groups {
                for group in mesh {
                    for name in enumerate_named(group) {
                        result.push(ModelImageSelection::External {
                            name: format!("{name}.lmp"),
                        });
                    }
                }
            }
        }
        crate::models_prepare::Md5SkinSelection::Q2Md2Replacement { skins, .. } => {
            for name in skins {
                result.push(ModelImageSelection::External { name: name.clone() });
            }
        }
        crate::models_prepare::Md5SkinSelection::MeshShaders => {
            for mesh in meshes {
                result.push(ModelImageSelection::External {
                    name: mesh.shader.clone(),
                });
            }
        }
    }
}

fn enumerate_timed(group: &TimedFrames<Vec<u8>>) -> Vec<(usize, &Vec<u8>)> {
    match group {
        TimedFrames::Single { frame } => vec![(0, frame)],
        TimedFrames::Group { frames } => frames
            .iter()
            .enumerate()
            .map(|(index, item)| (index, &item.frame))
            .collect(),
    }
}

fn enumerate_sprite_frames(
    group: &TimedFrames<quake_formats::sprite::SpriteFrame>,
) -> Vec<(usize, &quake_formats::sprite::SpriteFrame)> {
    match group {
        TimedFrames::Single { frame } => vec![(0, frame)],
        TimedFrames::Group { frames } => frames
            .iter()
            .enumerate()
            .map(|(index, item)| (index, &item.frame))
            .collect(),
    }
}

fn enumerate_named(group: &TimedFrames<String>) -> Vec<&String> {
    match group {
        TimedFrames::Single { frame } => vec![frame],
        TimedFrames::Group { frames } => frames.iter().map(|item| &item.frame).collect(),
    }
}

/// `materialKey` in `render/scene/models/renderer.ts` (pure).
pub fn material_key(
    entity: &SceneEntity,
    image: &ModelImageSelection,
    options: &ModelSourceOptions,
) -> String {
    let translated = matches!(image, ModelImageSelection::Indexed { .. })
        || matches!(&entity.model, crate::models_prepare::DecodedModel::Md5(view) if matches!(view.skin_selection, crate::models_prepare::Md5SkinSelection::Q1MdlReplacement { .. }))
        || matches!(&entity.model, crate::models_prepare::DecodedModel::Md5Borrowed(view) if matches!(view.skin_selection, crate::models_prepare::Md5SkinSelection::Q1MdlReplacement { .. }));
    let translation = match (translated, options.player_colors) {
        (true, Some((top, bottom))) => format!("{top}:{bottom}"),
        _ => String::new(),
    };
    let image_name = match image {
        ModelImageSelection::External { name } => name.clone(),
        ModelImageSelection::Indexed { name, .. } => name.clone(),
        ModelImageSelection::White => "white".to_string(),
        ModelImageSelection::Default { reason } => match reason {
            DefaultImageReason::MissingSkinSurface => "missing-skin-surface".to_string(),
            DefaultImageReason::NoSkin => "no-skin".to_string(),
        },
    };
    format!(
        "{}\0{}\0{}\0{}",
        entity.resource_id,
        image_kind(image),
        image_name,
        translation
    )
}

fn image_kind(image: &ModelImageSelection) -> &'static str {
    match image {
        ModelImageSelection::External { .. } => "external",
        ModelImageSelection::Indexed { .. } => "indexed",
        ModelImageSelection::White => "white",
        ModelImageSelection::Default { .. } => "default",
    }
}

/// Cached material (TS `Material` union staged: compiled q3 handles
/// come from the shader registry port).
enum CachedMaterial {
    Q3 { id: u64 },
    Legacy(Rc<crate::textures::SceneTexture>),
}

/// `SceneModelRenderer` in `render/scene/models/renderer.ts`.
pub struct SceneModelRenderer {
    pub provider: ModelRenderProvider,
    pub world: RendererWorld,
    materials: HashMap<String, CachedMaterial>,
}

impl SceneModelRenderer {
    pub fn new(provider: ModelRenderProvider, world: RendererWorld) -> SceneModelRenderer {
        SceneModelRenderer {
            provider,
            world,
            materials: HashMap::new(),
        }
    }

    /// `preload` in `render/scene/models/renderer.ts` (synchronous:
    /// staged registries resolve eagerly).
    pub fn preload(
        &mut self,
        entities: &[SceneEntity],
        options: &ModelSourceOptions,
    ) -> Result<(), String> {
        for entity in entities {
            let entity_selections = selections(entity, options);
            for selection in &entity_selections {
                if let Err(err) = self.load(entity, selection, options) {
                    // Do not let one malformed/missing model skin abort preloading all other enemies!
                    let key = material_key(entity, selection, options);
                    if !self.materials.contains_key(&key) {
                        self.materials.insert(
                            key,
                            CachedMaterial::Legacy(self.provider.textures.missing.clone()),
                        );
                    }
                    let _ = err;
                }
            }
            // Exact TS parity (`render/scene/models/renderer.ts:138-143`): also preload any
            // attached Q1/Q2 MD5 replacement model under its own `resource_id` and `DecodedModel::Md5`
            // so `draw()` always finds preloaded `.lmp` / `md5/*` textures!
            let replacement_pair = match &entity.model {
                crate::models_prepare::DecodedModel::Q1Mdl {
                    replacement: Some(rep),
                    ..
                } if options.indexed_skin.is_none() => Some(rep.as_ref()),
                crate::models_prepare::DecodedModel::Q2Md2 {
                    replacement: Some(rep),
                    ..
                } => Some(rep.as_ref()),
                _ => None,
            };
            if let Some(rep) = replacement_pair {
                let mut rep_entity = entity.clone();
                rep_entity.resource_id = rep.resource.clone();
                rep_entity.model = rep.model.clone();
                rep_entity.attachments = Vec::new();
                let rep_selections = selections(&rep_entity, options);
                for selection in &rep_selections {
                    if let Err(err) = self.load(&rep_entity, selection, options) {
                        let key = material_key(&rep_entity, selection, options);
                        if !self.materials.contains_key(&key) {
                            self.materials.insert(
                                key,
                                CachedMaterial::Legacy(self.provider.textures.missing.clone()),
                            );
                        }
                        let _ = err;
                    }
                }
            }
            for attachment in &entity.attachments {
                let _ = self.preload(std::slice::from_ref(&attachment.entity), options);
            }
        }
        Ok(())
    }

    fn load(
        &mut self,
        entity: &SceneEntity,
        selection: &ModelImageSelection,
        options: &ModelSourceOptions,
    ) -> Result<(), String> {
        let key = material_key(entity, selection, options);
        if self.materials.contains_key(&key) {
            return Ok(());
        }
        if self.provider.family == GameFamily::Q3
            && matches!(
                selection,
                ModelImageSelection::External { .. } | ModelImageSelection::Default { .. }
            )
        {
            let name = match selection {
                ModelImageSelection::External { name } => name.clone(),
                ModelImageSelection::Default { .. } => "*default".to_string(),
                _ => unreachable!(),
            };
            let compiled = self.provider.shaders.register(&name)?;
            self.materials
                .insert(key, CachedMaterial::Q3 { id: compiled.id });
            return Ok(());
        }
        let _sprite = matches!(entity.model, crate::models_prepare::DecodedModel::Q2Sp2(_));
        let texture: Rc<crate::textures::SceneTexture> = match selection {
            ModelImageSelection::White => self.provider.textures.white.clone(),
            ModelImageSelection::Default { .. } => self.provider.textures.missing.clone(),
            ModelImageSelection::Indexed {
                name,
                width,
                height,
                pixels,
                ..
            } => {
                let palette = self
                    .provider
                    .palette
                    .as_ref()
                    .ok_or_else(|| format!("Indexed model {name} has no content palette"))?;
                let mut pixels = pixels.clone();
                if matches!(
                    entity.model,
                    crate::models_prepare::DecodedModel::Q1Mdl { .. }
                ) {
                    pixels = flood_skin(&pixels, *width, *height, &palette.colors);
                }
                let mut registration_name = name.clone();
                let translation =
                    player_translation_entity(entity, options, &mut registration_name);
                let image = ModelImageSelection::Indexed {
                    name: registration_name.clone(),
                    width: *width,
                    height: *height,
                    pixels,
                    transparent_index: None,
                    fullbright: true,
                };
                let resolved =
                    crate::models_types::model_image(&image, (**palette).clone(), translation)
                        .ok_or_else(|| format!("Indexed model {name} has no content palette"))?;
                self.provider.textures.register(
                    &registration_name,
                    resolved,
                    crate::resources::TextureSampling {
                        wrap_repeat: true,
                        filter: crate::resources::TextureFilter::Linear,
                    },
                    None,
                    (*width, *height),
                )
            }
            ModelImageSelection::External { name } => {
                self.external_texture(entity, name, options)?
            }
        };
        self.materials.insert(key, CachedMaterial::Legacy(texture));
        Ok(())
    }

    fn external_texture(
        &mut self,
        entity: &SceneEntity,
        name: &str,
        _options: &ModelSourceOptions,
    ) -> Result<Rc<crate::textures::SceneTexture>, String> {
        let path = crate::models_types::model_image_path(name)?;
        let sprite = matches!(entity.model, crate::models_prepare::DecodedModel::Q2Sp2(_));
        let family = match self.provider.family {
            GameFamily::Q1 => crate::textures::TextureFamily::Q1,
            GameFamily::Q2 => crate::textures::TextureFamily::Q2,
            GameFamily::Q3 => crate::textures::TextureFamily::Q3,
        };
        let options = crate::textures::SceneTextureLoadOptions {
            mipmap: Some(true),
            wrap: Some("repeat".to_string()),
            family: Some(family),
            usage: Some(if sprite { "sprite" } else { "skin" }.to_string()),
        };
        Ok(self
            .provider
            .textures
            .load(&path, options)
            .unwrap_or(None)
            .unwrap_or_else(|| self.provider.textures.missing.clone()))
    }
}

impl SceneModelRenderer {}

fn player_translation_entity(
    entity: &SceneEntity,
    options: &ModelSourceOptions,
    registration_name: &mut String,
) -> Option<Vec<u8>> {
    let translated = matches!(
        &entity.model,
        crate::models_prepare::DecodedModel::Q1Mdl { .. }
    ) || matches!(&entity.model, crate::models_prepare::DecodedModel::Md5(view)
        if matches!(view.skin_selection, crate::models_prepare::Md5SkinSelection::Q1MdlReplacement { .. }))
        || matches!(&entity.model, crate::models_prepare::DecodedModel::Md5Borrowed(view)
        if matches!(view.skin_selection, crate::models_prepare::Md5SkinSelection::Q1MdlReplacement { .. }));
    if !translated {
        return None;
    }
    match options.player_colors {
        None => None,
        Some((top, bottom)) => {
            *registration_name = format!("{}:{top}:{bottom}", registration_name);
            quake_formats::palette::q1_player_translation(top as i64, bottom as i64).ok()
        }
    }
}

/// Illuminate output (TS `PreparedLighting`).
pub struct PreparedVerbLighting {
    pub light: Vec3f64,
    pub shade: Vec3f64,
}

fn fr(value: f64) -> f64 {
    value as f32 as f64
}

impl SceneModelRenderer {
    /// `prepare` in `render/scene/models/renderer.ts`: the geometry is
    /// grouped, then per-vertex colors are folded through the same
    /// `PreparedVertexLighting.shade` resolution the TS companion passes
    /// into `prepareSceneEntity` (unit light here makes the prepared
    /// vertex color exactly the base color, so the fold is identical).
    pub fn prepare<'b>(
        &self,
        entity: &SceneEntity<'b>,
        input: &ModelViewInput,
        options: &ModelSourceOptions,
    ) -> Result<PreparedModelEntity<'b>, String> {
        let ctx = crate::models_prepare::ModelPreparationContext {
            purpose: crate::models_prepare::PreparePurpose::View,
            camera: crate::models_prepare::PrepareCamera {
                origin: input.camera.origin,
                axis: [
                    input.camera.axis.forward,
                    input.camera.axis.left,
                    input.camera.axis.up,
                ],
                projection: input.camera.projection.map(f64::from),
                clip_portal: matches!(input.camera.clip, crate::view::ClipKind::Portal { .. }),
                clip_mirror: matches!(
                    input.camera.clip,
                    crate::view::ClipKind::Portal { mirror: true, .. }
                ),
            },
            time_seconds: input.time,
            frustum: None,
            no_cull: false,
            options: options.clone(),
            palette_colors: None,
            model_policy: self
                .provider
                .model_policy
                .unwrap_or(crate::models_replacements::DEFAULT_MODEL_REPLACEMENT_POLICY),
        };
        let mut prepared = crate::models_prepare::prepare_scene_entity(entity, &ctx)?;
        let family = self.provider.family;
        let q2_lighting =
            family == GameFamily::Q2 || (family == GameFamily::Q1 && self.world.map_kind == 1);
        let mut illuminator = Illuminator::new(
            entity,
            options,
            input,
            &self.world.sampler,
            family,
            q2_lighting,
            self.world.map_kind,
        );
        let shell = match entity.flags {
            crate::models_pose::EntityFlags::Q2 { bits } => q2_shell_color(bits as u64),
            _ => None,
        };
        for surface in prepared.surfaces.iter_mut() {
            if surface.unlit && shell.is_none() {
                // `localVertex` passes `base` through unchanged here.
                continue;
            }
            // Exact TS `models/prepare.ts:309`: illuminate using LOCAL-space normals so
            // rotated entities receive identical shading in both world and local geometries.
            let local_normals: Vec<Vec3f64> = surface
                .local_geometry
                .vertices
                .iter()
                .map(|v| v.normal)
                .collect();
            for (corner, vertex) in surface.geometry.vertices.iter_mut().enumerate() {
                let n = local_normals.get(corner).copied().unwrap_or(vertex.normal);
                let light = illuminator.illuminate(n, corner as i64);
                vertex.color = Vec4f64 {
                    x: vertex.color.x * light.x,
                    y: vertex.color.y * light.y,
                    z: vertex.color.z * light.z,
                    w: vertex.color.w,
                };
            }
            for (corner, vertex) in surface.local_geometry.vertices.iter_mut().enumerate() {
                let light = illuminator.illuminate(vertex.normal, corner as i64);
                vertex.color = Vec4f64 {
                    x: vertex.color.x * light.x,
                    y: vertex.color.y * light.y,
                    z: vertex.color.z * light.z,
                    w: vertex.color.w,
                };
            }
        }
        Ok(prepared)
    }
}

/// `normalIndices` map + `normalIndex(normal)` from
/// `render/scene/models/renderer.ts`: the first ALIAS_NORMALS index whose
/// packed axis equals `normal`, or -1 when nothing matches.
fn alias_normal_index(normal: Vec3f64) -> i64 {
    for (index, entry) in quake_formats::normals::ALIAS_NORMALS.iter().enumerate() {
        if f64::from(entry.x) == normal.x
            && f64::from(entry.y) == normal.y
            && f64::from(entry.z) == normal.z
        {
            return index as i64;
        }
    }
    -1
}

/// Per-entity illumination resolution (the `prepareVertexLighting` body of
/// `SceneModelRenderer.prepare`). The TS `lightCache` / `lastNormal` /
/// `lastLight` / `indexedLights` / `vertexLights` maps are behavior-neutral
/// memoizations of pure resolution; computing the resolution directly is
/// exactly equivalent, so the caches are not reproduced.
struct Illuminator<'a> {
    entity: &'a SceneEntity<'a>,
    options: &'a ModelSourceOptions,
    input: &'a ModelViewInput<'a>,
    sampler: &'a crate::models_light_sampler::ModelLightSampler,
    q2_lighting: bool,
    family: GameFamily,
    /// World map kind: 1 = q2-bsp, 2 = q3-bsp, 3 = q1-bsp.
    map_kind: u8,
    /// Resolved per-entity `light` (TS `lightCache` value, cache-free).
    light: Option<Vec3f64>,
    /// Shade-dots basis (`yaw` + `row` + cached fallback direction).
    basis_row: Option<i64>,
    basis_yaw: f64,
    basis_direction: Option<Vec3f64>,
    /// Per-entity `sampled` (TS `sampled` local).
    sampled: Option<Vec3f64>,
    /// Per-entity `entityLighting` (q1-on-q3-bsp leg).
    entity_lighting: Option<crate::materials::q3_lighting::EntityLighting>,
}

impl<'a> Illuminator<'a> {
    fn new(
        entity: &'a SceneEntity<'a>,
        options: &'a ModelSourceOptions,
        input: &'a ModelViewInput<'a>,
        sampler: &'a crate::models_light_sampler::ModelLightSampler,
        family: GameFamily,
        q2_lighting: bool,
        map_kind: u8,
    ) -> Illuminator<'a> {
        Illuminator {
            entity,
            options,
            input,
            sampler,
            q2_lighting,
            family,
            map_kind,
            light: None,
            basis_row: None,
            basis_yaw: 0.0,
            basis_direction: None,
            sampled: None,
            entity_lighting: None,
        }
    }

    /// The `illuminate` closure body.
    fn illuminate(&mut self, normal: Vec3f64, corner: i64) -> Vec3f64 {
        if self.family == GameFamily::Q3 {
            return Vec3f64 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            };
        }
        let mut previous_normal_index: Option<i64> = None;
        if self.family == GameFamily::Q1 {
            if let crate::models_prepare::DecodedModel::Q1Mdl { model, .. } = &self.entity.model {
                if let crate::models_prepare::EntityPose::Frame { previous_frame, .. } =
                    &self.entity.pose
                {
                    let triangle = model.triangles.get((corner / 3) as usize);
                    let vertex = triangle.map(|triangle| triangle.vertices[(corner % 3) as usize]);
                    if let (Some(vertex), Some(old_frame)) =
                        (vertex, model.frames.get(*previous_frame as usize))
                    {
                        if let Some(frame) = crate::models_prepare::sample_alias_set(
                            old_frame,
                            self.input.time,
                            self.options.sync_base,
                        ) {
                            previous_normal_index = frame
                                .compressed_vertices
                                .get(vertex as usize)
                                .map(|value| value.normal_index as i64);
                        }
                    }
                }
            }
        }
        if self.family == GameFamily::Q1 && self.map_kind == 2 {
            let lighting = match self.entity_lighting() {
                Ok(lighting) => lighting,
                Err(_) => {
                    return Vec3f64 {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0,
                    }
                }
            };
            let current = crate::materials::color::diffuse_color(normal, &lighting);
            let color = match (previous_normal_index, &self.entity.pose) {
                (Some(index), crate::models_prepare::EntityPose::Frame { back_lerp, .. }) => {
                    let previous = quake_formats::normals::ALIAS_NORMALS[(index as usize).min(161)];
                    let previous = Vec3f64 {
                        x: f64::from(previous.x),
                        y: f64::from(previous.y),
                        z: f64::from(previous.z),
                    };
                    let previous_color =
                        crate::materials::color::diffuse_color(previous, &lighting);
                    add3f(
                        scale3f(current, 1.0 - back_lerp),
                        scale3f(previous_color, *back_lerp),
                    )
                }
                _ => current,
            };
            return scale3f(color, 1.0 / 255.0);
        }
        let normal_index = alias_normal_index(normal);
        let light = match self.light {
            Some(light) => light,
            None => {
                let resolved = self.resolve_light();
                self.light = Some(resolved);
                resolved
            }
        };
        if let crate::models_pose::EntityFlags::Q2 { bits } = self.entity.flags {
            if q2_shell_color(bits as u64).is_some() {
                return light;
            }
        }
        if self.basis_row.is_none() {
            let forward = self.entity.transform.axis.forward;
            let yaw = f64::from(forward.y).atan2(f64::from(forward.x));
            let row = ((yaw * 16.0) / (2.0 * std::f64::consts::PI)).trunc() as i64 & 15;
            self.basis_row = Some(row);
            self.basis_yaw = yaw;
        }
        let row = self.basis_row.unwrap();
        let mut shade = if normal_index < 0 {
            None
        } else {
            crate::shadedots::R_AVERTEXNORMAL_DOTS
                .get((row * 256 + normal_index) as usize)
                .map(|value| f64::from(*value))
        };
        if let (Some(previous_index), crate::models_prepare::EntityPose::Frame { back_lerp, .. }) =
            (previous_normal_index, &self.entity.pose)
        {
            if let Some(current) = shade {
                let old_shade = crate::shadedots::R_AVERTEXNORMAL_DOTS
                    .get((row * 256 + previous_index) as usize)
                    .map(|value| f64::from(*value))
                    .unwrap_or(current);
                shade = Some(current * (1.0 - back_lerp) + old_shade * back_lerp);
            }
        }
        let shade = match shade {
            Some(shade) => shade,
            None => {
                let direction = match self.basis_direction {
                    Some(direction) => direction,
                    None => {
                        let direction = normalize3f(Vec3f64 {
                            x: (-self.basis_yaw).cos(),
                            y: (-self.basis_yaw).sin(),
                            z: 1.0,
                        });
                        self.basis_direction = Some(direction);
                        direction
                    }
                };
                let d = dot3f(normal, direction);
                1.0 + if d < 0.0 { d * 0.3 } else { d }
            }
        };
        scale3f(light, shade)
    }

    fn entity_lighting(&mut self) -> Result<crate::materials::q3_lighting::EntityLighting, String> {
        if let Some(lighting) = self.entity_lighting {
            return Ok(lighting);
        }
        let sampler_entity = self.sampler_entity();
        let sampler_input = self.sampler_input();
        let lighting = self.sampler.entity_lighting(
            &sampler_entity,
            &sampler_input,
            self.input.no_world_model,
        )?;
        self.entity_lighting = Some(lighting);
        Ok(lighting)
    }

    fn sampler_entity(&self) -> crate::models_light_sampler::SamplerEntity {
        let origin = self.entity.transform.origin;
        let forward = self.entity.transform.axis.forward;
        let side = self.entity.transform.axis.left;
        let up = self.entity.transform.axis.up;
        crate::models_light_sampler::SamplerEntity {
            transform: crate::models_light_sampler::SamplerEntityTransform {
                origin: Vec3f64 {
                    x: f64::from(origin.x),
                    y: f64::from(origin.y),
                    z: f64::from(origin.z),
                },
                axis: [
                    Vec3f64 {
                        x: f64::from(forward.x),
                        y: f64::from(forward.y),
                        z: f64::from(forward.z),
                    },
                    Vec3f64 {
                        x: f64::from(side.x),
                        y: f64::from(side.y),
                        z: f64::from(side.z),
                    },
                    Vec3f64 {
                        x: f64::from(up.x),
                        y: f64::from(up.y),
                        z: f64::from(up.z),
                    },
                ],
                scale: Vec3f64 {
                    x: f64::from(self.entity.transform.scale.x),
                    y: f64::from(self.entity.transform.scale.y),
                    z: f64::from(self.entity.transform.scale.z),
                },
            },
            lighting_origin: Vec3f64 {
                x: f64::from(self.entity.lighting_origin.x),
                y: f64::from(self.entity.lighting_origin.y),
                z: f64::from(self.entity.lighting_origin.z),
            },
            flags: self.entity.flags,
        }
    }

    fn sampler_input(&self) -> crate::models_light_sampler::SamplerInput<'a> {
        crate::models_light_sampler::SamplerInput {
            q1_styles: self.input.q1_styles,
            q2_styles: self.input.q2_styles,
            lights: self.input.lights,
            q3_lights: self.input.q3_lights,
            identity_light: self.input.identity_light,
            no_world_model: self.input.no_world_model,
        }
    }

    fn sample_origin(&self) -> Vec3f64 {
        let origin = self.entity.lighting_origin;
        Vec3f64 {
            x: f64::from(origin.x),
            y: f64::from(origin.y),
            z: f64::from(origin.z),
        }
    }

    /// The `lightCache.set(entity, light)` resolution.
    fn resolve_light(&mut self) -> Vec3f64 {
        let sampled = match self.sampled {
            Some(sampled) => sampled,
            None => {
                let sampler_input = self.sampler_input();
                let include_dynamic = self.q2_lighting;
                let sampled = self
                    .sampler
                    .sample(self.sample_origin(), &sampler_input, include_dynamic)
                    .map(|sample| sample.color)
                    .unwrap_or(Vec3f64 {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0,
                    });
                self.sampled = Some(sampled);
                sampled
            }
        };
        if self.family == GameFamily::Q2 {
            return q2_alias_light(
                match self.entity.flags {
                    crate::models_pose::EntityFlags::Q2 { bits } => bits as u64,
                    _ => 0,
                },
                sampled,
                self.input.time,
                false,
                self.options.infrared,
            );
        }
        if self.map_kind == 1 && !self.options.view_model {
            return sampled;
        }
        let static_light = if self.map_kind == 1 {
            let sampler_input = self.sampler_input();
            self.sampler
                .sample(self.sample_origin(), &sampler_input, false)
                .map(|sample| sample.color)
                .unwrap_or(sampled)
        } else {
            sampled
        };
        let channel = |value: f64, total: f64| -> f64 {
            let mut ambient = value * 255.0;
            let mut shade = ambient;
            if self.options.view_model && ambient < 24.0 {
                ambient = 24.0;
                shade = ambient;
            }
            if self.map_kind == 1 {
                let amount = (total - value) * 255.0;
                ambient += amount;
                shade += amount;
            }
            if self.map_kind != 1 {
                for dynamic in self.input.lights {
                    let difference = Vec3f64 {
                        x: f64::from(self.entity.transform.origin.x) - dynamic.origin.x,
                        y: f64::from(self.entity.transform.origin.y) - dynamic.origin.y,
                        z: f64::from(self.entity.transform.origin.z) - dynamic.origin.z,
                    };
                    let amount = dynamic.radius - length3f_fr(difference);
                    if amount > 0.0 {
                        ambient += amount;
                        shade += amount;
                    }
                }
            }
            let ambient_capped = ambient.min(128.0);
            let shade = shade.min(192.0 - ambient_capped);
            // Classic GLQuake (`WinQuake/gl_rmain.c:517`): `shadelight = shadelight / 200.0` (1.0x).
            // When opt-in `overbright_models == Some(true)`, 2.0x is applied post-texture in fragment
            // shading (`BatchLighting::VertexOverbright`) so vertex color is never clamped flat to 1.0.
            self.channel_force(ambient_capped, shade) / 200.0
        };
        Vec3f64 {
            x: channel(static_light.x, sampled.x),
            y: channel(static_light.y, sampled.y),
            z: channel(static_light.z, sampled.z),
        }
    }

    fn channel_force(&self, ambient: f64, mut shade: f64) -> f64 {
        let path = self.entity.resource_id.as_str();
        if (self.options.player || path == "progs/player.mdl") && ambient < 8.0 {
            shade = 8.0;
        }
        if path == "progs/flame.mdl" || path == "progs/flame2.mdl" {
            shade = 256.0;
        }
        shade
    }
}

fn add3f(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: fr(a.x + b.x),
        y: fr(a.y + b.y),
        z: fr(a.z + b.z),
    }
}

fn scale3f(value: Vec3f64, factor: f64) -> Vec3f64 {
    Vec3f64 {
        x: fr(value.x * factor),
        y: fr(value.y * factor),
        z: fr(value.z * factor),
    }
}

fn dot3f(a: Vec3f64, b: Vec3f64) -> f64 {
    fr(fr(fr(a.x * b.x) + fr(a.y * b.y)) + fr(a.z * b.z))
}

fn length3f_fr(value: Vec3f64) -> f64 {
    fr(dot3f(value, value).sqrt())
}

fn normalize3f(value: Vec3f64) -> Vec3f64 {
    let length = length3f_fr(value);
    if length == 0.0 {
        Vec3f64 {
            x: fr(value.x),
            y: fr(value.y),
            z: fr(value.z),
        }
    } else {
        scale3f(value, fr(1.0 / length))
    }
}

impl SceneModelRenderer {
    /// `prepare` in `render/scene/models/renderer.ts`: TS returns
    /// prepared groups (preparedModelGroups of prepareSceneEntity).
    pub fn draw_groups(
        &self,
        prepared: &PreparedModelEntity,
        input: &ModelViewInput,
        options: &ModelSourceOptions,
    ) -> Result<Vec<SceneGroup>, String> {
        let draw = |surface: &PreparedModelSurface, _personal: bool| -> Vec<SceneGroup> {
            self.draw(surface, input, options)
                .unwrap_or_else(|_| Vec::new())
        };
        Ok(crate::models_prepare::prepared_model_groups(
            prepared, &draw,
        ))
    }

    /// `draw` in `render/scene/models/renderer.ts`: bakes a prepared
    /// surface into draw batches — compiled Q3 materials go through
    /// `draw_compiled` (with shadow groups), legacy Q1/Q2 materials
    /// through the legacy material path below.
    pub fn draw(
        &self,
        surface: &PreparedModelSurface,
        input: &ModelViewInput,
        options: &ModelSourceOptions,
    ) -> Result<Vec<SceneGroup>, String> {
        let key = material_key(&surface.entity, &surface.image, options);
        let material = self.materials.get(&key).ok_or_else(|| {
            format!(
                "Model material was not preloaded: {}/{}",
                surface.entity.resource_id, surface.name
            )
        })?;
        if let CachedMaterial::Q3 { id } = material {
            return self.draw_compiled(surface, input, options, *id);
        }
        let CachedMaterial::Legacy(texture) = material else {
            unreachable!()
        };
        let alpha: f64 = if surface.translucent {
            f64::from(surface.entity.color.w)
        } else {
            1.0
        };
        let lighting = crate::materials::legacy::SurfaceLighting::Vertex;
        let definition = if self.provider.family == GameFamily::Q1 {
            crate::materials::legacy::LegacyMaterial::Q1(
                crate::materials::legacy::create_q1_material(
                    &texture.name,
                    RendererImage {
                        ordinal: texture.image.ordinal as u32,
                    },
                    lighting,
                    Some(alpha),
                    Vec::new(),
                    Vec::new(),
                ),
            )
        } else {
            let mut material = crate::materials::legacy::create_q2_material(
                &texture.name,
                vec![RendererImage {
                    ordinal: texture.image.ordinal as u32,
                }],
                lighting,
                0.0,
                "",
            );
            material.alpha = alpha;
            crate::materials::legacy::LegacyMaterial::Q2(material)
        };
        let liquid = match &definition {
            crate::materials::legacy::LegacyMaterial::Q1(material) => matches!(
                material.surface,
                crate::materials::legacy::Q1SurfaceKind::Water
                    | crate::materials::legacy::Q1SurfaceKind::Slime
                    | crate::materials::legacy::Q1SurfaceKind::Lava
                    | crate::materials::legacy::Q1SurfaceKind::Teleport
            ),
            crate::materials::legacy::LegacyMaterial::Q2(material) => {
                material.warp || material.flowing
            }
        };
        let projector = create_view_projector(&input.camera, None)?;
        let world_space = input.world_space_batches
            && matches!(input.camera.clip, crate::view::ClipKind::None)
            && !surface.mirror_weapon
            && !liquid;
        let prepared = &surface.geometry;
        let geometry = crate::materials::geometry::MaterialGeometry {
            vertices: prepared
                .vertices
                .iter()
                .map(|vertex| crate::materials::geometry::MaterialVertex {
                    position: vertex.position,
                    tex_coord: vertex.tex_coord,
                    lightmap_coord: vertex.lightmap_coord,
                    normal: vertex.normal,
                    color: vertex.color,
                })
                .collect(),
            indices: prepared.indices.clone(),
        };
        let project = |point: Vec3f64| -> Vec4f64 {
            if world_space {
                return Vec4f64 {
                    x: point.x,
                    y: point.y,
                    z: point.z,
                    w: 1.0,
                };
            }
            let projected = projector.point(f32_vec_of(point));
            let projected = if surface.mirror_weapon {
                Vec4 {
                    x: -projected.x,
                    y: projected.y,
                    z: projected.z,
                    w: projected.w,
                }
            } else {
                projected
            };
            Vec4f64 {
                x: f64::from(projected.x),
                y: f64::from(projected.y),
                z: f64::from(projected.z),
                w: f64::from(projected.w),
            }
        };
        let context = LegacyMaterialDrawContext {
            entity_rgba: None,
            time: input.time,
            animation_frame: 0.0,
            alternate_animation: false,
            fullbright: if surface.unlit {
                None
            } else {
                texture.fullbright.as_deref().map(|image| RendererImage {
                    ordinal: image.ordinal as u32,
                })
            },
            q1_fog_active: false,
            q1_lightmap_encoding: BuiltLightmapEncoding::Rgb,
            translucent_lightmap: None,
            single_pass_lightmaps: false,
            fragment_lighting: None,
            cull: match surface.cull {
                crate::models_prepare::CullKind::None => crate::submissions::CullMode::None,
                crate::models_prepare::CullKind::Front => crate::submissions::CullMode::Front,
                crate::models_prepare::CullKind::Back => crate::submissions::CullMode::Back,
            },
            depth_range: if surface.depth_hack {
                [0.0, 0.3]
            } else {
                [0.0, 1.0]
            },
            project: &project,
        };
        let mut batches: Vec<crate::materials::legacy::LegacyDrawBatch> =
            prepare_legacy_material_batches(&definition, &geometry, &context);
        let flags: i64 = match surface.entity.flags {
            crate::models_pose::EntityFlags::Q2 { bits } => bits,
            _ => 0,
        };
        let shadows = input.q2_fragment_lights;
        let q2_shadow_eligible = matches!(surface.entity.flags, EntityFlags::Q2 { .. })
            || matches!(
                surface.entity.model,
                crate::models_prepare::DecodedModel::Q2Md2 { .. }
                    | crate::models_prepare::DecodedModel::Md5(_)
                    | crate::models_prepare::DecodedModel::Md5Borrowed(_)
                    | crate::models_prepare::DecodedModel::Iqm(_)
            );
        let receives = q2_shadow_eligible
            && shadows.is_some()
            && input.q2_shadow_atlas.is_some()
            && !surface.unlit
            && !options.view_model
            && (flags & ((Q2_SHELL_MASK | 8 | 4 | 16) as i64)) == 0
            && !(options.infrared && (flags & 32768) != 0);
        if receives {
            let lights = shadows.expect("checked above");
            let atlas = input.q2_shadow_atlas.expect("checked above");
            let sampler_input = crate::models_light_sampler::SamplerInput {
                q1_styles: input.q1_styles,
                q2_styles: input.q2_styles,
                lights: input.lights,
                q3_lights: input.q3_lights,
                identity_light: input.identity_light,
                no_world_model: input.no_world_model,
            };
            let sampled = self
                .world
                .sampler
                .sample(
                    f64_vec_of(surface.entity.lighting_origin),
                    &sampler_input,
                    true,
                )
                .map(|sample| sample.color)
                .unwrap_or(Vec3f64 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                });
            let resolved_shade =
                q2_alias_light(flags as u64, sampled, input.time, false, options.infrared);
            let affecting = alias_shadow_light_fractions(
                f64_vec_of(surface.entity.transform.origin),
                resolved_shade,
                lights,
                1.0,
                false,
            );
            if !affecting.is_empty() {
                let shade_scale = crate::models_lighting::alias_shade_divisor(resolved_shade);
                let inv_scale = 1.0 / shade_scale;
                let world_positions: Vec<Vec3> = prepared
                    .vertices
                    .iter()
                    .map(|vertex| f32_vec_of(vertex.position))
                    .collect();
                let shared_lights = Rc::new(affecting);
                let shared_atlas = Rc::new(atlas);
                if let Some(primary) = batches.first_mut() {
                    match &mut primary.texturing {
                        LegacyBatchTexturing::Single { vertices } => {
                            for vertex in vertices.iter_mut() {
                                vertex.color.x *= inv_scale;
                                vertex.color.y *= inv_scale;
                                vertex.color.z *= inv_scale;
                            }
                        }
                        LegacyBatchTexturing::Pair { vertices, .. } => {
                            for vertex in vertices.iter_mut() {
                                vertex.base.color.x *= inv_scale;
                                vertex.base.color.y *= inv_scale;
                                vertex.base.color.z *= inv_scale;
                            }
                        }
                    }
                    primary.lighting = BatchLighting::Q2ModelShadow {
                        world_positions,
                        lights: shared_lights,
                        shade_scale,
                        atlas: shared_atlas,
                    };
                }
            }
        } else if options.overbright_models == Some(true) && !surface.unlit {
            // Opt-in post-texture 2.0x overbright (`texel.rgb * vertexColor.rgb * 2.0`).
            if let Some(primary) = batches.first_mut() {
                if matches!(primary.lighting, BatchLighting::Vertex) {
                    primary.lighting = BatchLighting::VertexOverbright { scale: 2.0 };
                }
            }
        }
        self.apply_surface_state(&mut batches, surface);
        if options.planar_shadow
            && !options.view_model
            && matches!(
                surface.entity.model,
                crate::models_prepare::DecodedModel::Q1Mdl { .. }
                    | crate::models_prepare::DecodedModel::Q2Md2 { .. }
                    | crate::models_prepare::DecodedModel::Md5(_)
                    | crate::models_prepare::DecodedModel::Md5Borrowed(_)
                    | crate::models_prepare::DecodedModel::Iqm(_)
            )
        {
            self.planar_shadow_batch(surface, input, &definition, &project, alpha, &mut batches);
        }
        let shape = if alpha < 1.0 {
            SequencePhase::Translucent
        } else {
            SequencePhase::Opaque
        };
        let batches = batches
            .into_iter()
            .map(|batch| legacy_batch_to_draw_batch(batch, world_space))
            .collect::<Vec<_>>();
        Ok(vec![sequence_draw_group(shape, batches)])
    }

    /// Batch `state` merge for a prepared surface (`draw` body).
    fn apply_surface_state(&self, batches: &mut [LegacyDrawBatch], surface: &PreparedModelSurface) {
        let alpha_test = match surface.alpha_test {
            crate::models_prepare::AlphaTest::None => None,
            other => Some(other),
        };
        for batch in batches.iter_mut() {
            if let Some(alpha_test) = alpha_test {
                batch.state.alpha_test = match alpha_test {
                    crate::models_prepare::AlphaTest::GtZero => AlphaTest::Gt0,
                    crate::models_prepare::AlphaTest::Ge128 => AlphaTest::Ge128,
                    crate::models_prepare::AlphaTest::None => AlphaTest::None,
                };
            }
            if surface.mirror_weapon {
                batch.state.cull = match batch.state.cull {
                    CullMode::Front => CullMode::Back,
                    CullMode::Back => CullMode::Front,
                    CullMode::None => CullMode::None,
                };
            }
        }
    }

    /// Planar alias shadow batch (`WinQuake/gl_rmain.c:347-405, 579-591` &
    /// `quake-2/ref_gl/gl_mesh.c:544-592, 740-752`).
    fn planar_shadow_batch(
        &self,
        surface: &PreparedModelSurface,
        input: &ModelViewInput,
        definition: &crate::materials::legacy::LegacyMaterial,
        project: &dyn Fn(Vec3f64) -> Vec4f64,
        alpha: f64,
        batches: &mut Vec<LegacyDrawBatch>,
    ) {
        let origin = f64_vec_of(surface.transform.origin);
        let floor = match self.sample_floor(origin, input) {
            Some(floor) => floor,
            None => return,
        };
        let yaw = surface
            .transform
            .axis
            .forward
            .y
            .atan2(surface.transform.axis.forward.x);
        let direction = q1_alias_shadow_direction(f64::from(yaw));
        let is_q1 = matches!(definition, crate::materials::legacy::LegacyMaterial::Q1(_));
        let shadow_alpha = (0.5 * alpha.clamp(0.0, 1.0)).clamp(0.0, 0.5);
        let shadow_color = Vec4f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: shadow_alpha,
        };
        let zero_uv = Vec2f64 { x: 0.0, y: 0.0 };
        let shadow_transform = crate::transform::ModelTransform {
            origin: surface.transform.origin,
            axis: surface.transform.axis.clone(),
            scale: Vec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        };
        let vertices: Vec<LegacyRenderVertex> = surface
            .local_geometry
            .vertices
            .iter()
            .map(|vertex| {
                let local = Vec3f64 {
                    x: (vertex.position.x * f64::from(surface.transform.scale.x)) as f32 as f64,
                    y: (vertex.position.y * f64::from(surface.transform.scale.y)) as f32 as f64,
                    z: (vertex.position.z * f64::from(surface.transform.scale.z)) as f32 as f64,
                };
                let shaded = if is_q1 {
                    q1_alias_shadow_point(
                        local,
                        direction,
                        f64::from(surface.transform.origin.z),
                        floor,
                    )
                } else {
                    alias_shadow_point(
                        local,
                        direction,
                        f64::from(surface.transform.origin.z),
                        floor,
                    )
                };
                let world = model_world_point(&shadow_transform, f32_vec_of(shaded));
                LegacyRenderVertex {
                    position: project(f64_vec_of(world)),
                    tex_coord: zero_uv,
                    color: shadow_color,
                }
            })
            .collect();
        if vertices.is_empty() || surface.geometry.indices.is_empty() {
            return;
        }
        let indices: Vec<u32> = surface
            .geometry
            .indices
            .iter()
            .map(|index| *index as u32)
            .collect();
        batches.push(LegacyDrawBatch {
            fog: None,
            indices,
            texture: Rc::new(TextureBinding::BindImage {
                image: Rc::new(self.world.white_image),
            }),
            state: RenderState {
                blend_source: BlendFactor::SrcAlpha,
                blend_destination: BlendFactor::OneMinusSrcAlpha,
                depth_test: DepthTest::LessEqual,
                depth_write: false,
                alpha_test: AlphaTest::None,
                cull: CullMode::Front,
                depth_range: [0.0, 1.0],
                polygon_offset: Some((-1.0, -2.0)),
            },
            lighting: BatchLighting::Vertex,
            texturing: LegacyBatchTexturing::Single { vertices },
        });
    }

    fn sample_floor(&self, origin: Vec3f64, input: &ModelViewInput) -> Option<f64> {
        let sampler_input = crate::models_light_sampler::SamplerInput {
            q1_styles: input.q1_styles,
            q2_styles: input.q2_styles,
            lights: input.lights,
            q3_lights: input.q3_lights,
            identity_light: input.identity_light,
            no_world_model: input.no_world_model,
        };
        self.world
            .sampler
            .sample(origin, &sampler_input, false)
            .ok()
            .and_then(|sample| sample.floor)
            .map(|floor| floor.point.z)
    }
}

fn legacy_render_vertex_to(vertex: LegacyRenderVertex) -> RenderVertex {
    RenderVertex {
        position: Vec4 {
            x: vertex.position.x as f32,
            y: vertex.position.y as f32,
            z: vertex.position.z as f32,
            w: vertex.position.w as f32,
        },
        tex_coord: quake_contracts::math::Vec2 {
            x: vertex.tex_coord.x as f32,
            y: vertex.tex_coord.y as f32,
        },
        color: Vec4 {
            x: vertex.color.x as f32,
            y: vertex.color.y as f32,
            z: vertex.color.z as f32,
            w: vertex.color.w as f32,
        },
    }
}

fn legacy_multi_vertex_to(vertex: LegacyMultitextureVertex) -> MultitextureVertex {
    MultitextureVertex {
        base: legacy_render_vertex_to(vertex.base),
        tex_coord2: quake_contracts::math::Vec2 {
            x: vertex.tex_coord2.x as f32,
            y: vertex.tex_coord2.y as f32,
        },
    }
}

/// `LegacyDrawBatch` (f64 staged) to `DrawBatch` (submission contract).
fn legacy_batch_to_draw_batch(batch: LegacyDrawBatch, world_space: bool) -> DrawBatch {
    let texturing = match batch.texturing {
        LegacyBatchTexturing::Single { vertices } => BatchTexturing::Single {
            vertices: vertices.into_iter().map(legacy_render_vertex_to).collect(),
        },
        LegacyBatchTexturing::Pair { vertices, second } => BatchTexturing::Pair {
            vertices: vertices.into_iter().map(legacy_multi_vertex_to).collect(),
            second: TextureBundle {
                binding: second.binding.clone(),
                environment: second.environment,
            },
        },
    };
    DrawBatch {
        fog: batch.fog,
        texture_effect: None,
        space: if world_space {
            crate::submissions::BatchSpace::World
        } else {
            crate::submissions::BatchSpace::Clip
        },
        primitive: std::rc::Rc::new(BatchPrimitive::Triangles),
        indices: batch.indices,
        texture: batch.texture,
        state: batch.state,
        lighting: batch.lighting,
        texturing,
    }
}

fn scale3f_f64(value: crate::vmath::Vec3f64, factor: f64) -> crate::vmath::Vec3f64 {
    crate::vmath::Vec3f64 {
        x: fr(value.x * factor),
        y: fr(value.y * factor),
        z: fr(value.z * factor),
    }
}

fn f64_vec_of(point: Vec3) -> Vec3f64 {
    Vec3f64 {
        x: f64::from(point.x),
        y: f64::from(point.y),
        z: f64::from(point.z),
    }
}

fn f32_vec_of(point: Vec3f64) -> Vec3 {
    Vec3 {
        x: point.x as f32,
        y: point.y as f32,
        z: point.z as f32,
    }
}

impl SceneModelRenderer {
    /// `prepareShadowCasters` in `render/scene/models/renderer.ts`.
    pub fn prepare_shadow_casters(
        &self,
        entities: &[SceneEntity],
        input: &ModelViewInput,
        options: &ModelSourceOptions,
    ) -> Result<Vec<ShadowCaster>, String> {
        let mut result = Vec::new();
        for entity in entities {
            self.visit_shadow(entity, input, options, &mut result)?;
        }
        Ok(result)
    }

    fn visit_shadow(
        &self,
        entity: &SceneEntity,
        input: &ModelViewInput,
        options: &ModelSourceOptions,
        result: &mut Vec<ShadowCaster>,
    ) -> Result<(), String> {
        let model_kind = match &entity.model {
            crate::models_prepare::DecodedModel::Q1Spr(_) => {
                crate::shadow_geometry::EntityModelKind::Q1Sprite
            }
            crate::models_prepare::DecodedModel::Q2Sp2(_) => {
                crate::shadow_geometry::EntityModelKind::Q2Sprite
            }
            _ => crate::shadow_geometry::EntityModelKind::Other,
        };
        let flags = match entity.flags {
            EntityFlags::Q1 { bits } => crate::shadow_geometry::EntityFlags {
                kind: crate::shadow_geometry::EntityFlagKind::Q1,
                bits,
            },
            EntityFlags::Q2 { bits } => crate::shadow_geometry::EntityFlags {
                kind: crate::shadow_geometry::EntityFlagKind::Q2,
                bits,
            },
            EntityFlags::Q3 { bits } => crate::shadow_geometry::EntityFlags {
                kind: crate::shadow_geometry::EntityFlagKind::Q3,
                bits,
            },
        };
        if !crate::shadow_geometry::entity_casts_shadow(
            model_kind,
            flags,
            entity.opacity,
            options.view_model,
        ) {
            return Ok(());
        }
        let mut body = entity.clone();
        body.attachments = Vec::new();
        if let EntityFlags::Q2 { bits } = body.flags {
            body.flags = EntityFlags::Q2 {
                bits: bits & !(Q2_SHELL_MASK as i64),
            };
        }
        if let crate::models_prepare::EntityPose::Frame { back_lerp, .. } = &body.pose {
            let clamped = back_lerp.clamp(0.0, 1.0);
            if let crate::models_prepare::EntityPose::Frame { back_lerp, .. } = &mut body.pose {
                *back_lerp = clamped;
            }
        }
        let ctx = crate::models_prepare::ModelPreparationContext {
            purpose: crate::models_prepare::PreparePurpose::Shadow,
            camera: crate::models_prepare::PrepareCamera {
                origin: input.camera.origin,
                axis: [
                    input.camera.axis.forward,
                    input.camera.axis.left,
                    input.camera.axis.up,
                ],
                projection: input.camera.projection.map(f64::from),
                clip_portal: matches!(input.camera.clip, crate::view::ClipKind::Portal { .. }),
                clip_mirror: matches!(
                    input.camera.clip,
                    crate::view::ClipKind::Portal { mirror: true, .. }
                ),
            },
            time_seconds: input.time,
            frustum: None,
            no_cull: true,
            options: options.clone(),
            palette_colors: None,
            model_policy: self
                .provider
                .model_policy
                .unwrap_or(crate::models_replacements::DEFAULT_MODEL_REPLACEMENT_POLICY),
        };
        let prepared = crate::models_prepare::prepare_scene_entity(&body, &ctx)?;
        let mut meshes = Vec::new();
        for surface in &prepared.surfaces {
            let key = material_key(&surface.entity, &surface.image, options);
            let material = self.materials.get(&key).ok_or_else(|| {
                format!(
                    "Shadow material was not preloaded: {}/{}",
                    entity.resource_id, surface.name
                )
            })?;
            if let CachedMaterial::Q3 { id } = material {
                let compiled = self
                    .provider
                    .shaders
                    .compiled_material(*id)
                    .ok_or_else(|| {
                        format!(
                            "Compiled Q3 shadow material missing: {}/{}",
                            entity.resource_id, surface.name
                        )
                    })?;
                let local_geometry = crate::materials::geometry::MaterialGeometry {
                    vertices: surface
                        .local_geometry
                        .vertices
                        .iter()
                        .map(|vertex| crate::materials::geometry::MaterialVertex {
                            position: vertex.position,
                            tex_coord: vertex.tex_coord,
                            lightmap_coord: vertex.lightmap_coord,
                            normal: vertex.normal,
                            color: vertex.color,
                        })
                        .collect(),
                    indices: surface.local_geometry.indices.clone(),
                };
                let deform_view = crate::materials::deform::DeformView {
                    axis: crate::materials::deform::Axis {
                        forward: f64_vec_of(input.camera.axis.forward),
                        left: f64_vec_of(input.camera.axis.left),
                        up: f64_vec_of(input.camera.axis.up),
                    },
                    mirror: matches!(
                        input.camera.clip,
                        crate::view::ClipKind::Portal { mirror: true, .. }
                    ),
                    entity_axis: None,
                    non_normalized_axis: if options.non_normalized_axes {
                        Some(f64_vec_of(surface.transform.axis.forward))
                    } else {
                        None
                    },
                };
                let noise = crate::materials::deform::RendererNoise::new();
                let Some(deformed) = crate::shadow_geometry::shadow_material_geometry(
                    &compiled,
                    &local_geometry,
                    &deform_view,
                    input.time,
                    surface.entity.shader_time,
                    input.time * 1000.0,
                    &[],
                    &noise,
                    None,
                )?
                else {
                    continue;
                };
                let world_geometry = crate::sprites::MaterialGeometry {
                    vertices: deformed
                        .vertices
                        .iter()
                        .map(|vertex| crate::sprites::MaterialVertex {
                            position: model_world_point(
                                &surface.transform,
                                f32_vec_of(vertex.position),
                            ),
                            normal: f32_vec_of(vertex.normal),
                            tex_coord: quake_contracts::math::Vec2 {
                                x: vertex.tex_coord.x as f32,
                                y: vertex.tex_coord.y as f32,
                            },
                            lightmap_coord: quake_contracts::math::Vec2 {
                                x: vertex.lightmap_coord.x as f32,
                                y: vertex.lightmap_coord.y as f32,
                            },
                            color: Vec4 {
                                x: vertex.color.x as f32,
                                y: vertex.color.y as f32,
                                z: vertex.color.z as f32,
                                w: vertex.color.w as f32,
                            },
                        })
                        .collect(),
                    indices: deformed.indices.iter().map(|index| *index as u32).collect(),
                };
                meshes.push(crate::shadows::shadow_mesh(&world_geometry));
                continue;
            }
            let geometry = sprite_geometry(&surface.geometry);
            meshes.push(crate::shadows::shadow_mesh(&geometry));
        }
        if !meshes.is_empty() {
            result.push(shadow_caster(entity.transform.origin, meshes));
        }
        let mut parent = (*prepared.entity).clone();
        if let crate::models_prepare::EntityPose::Frame {
            frame,
            previous_frame,
            ..
        } = &body.pose
        {
            parent.pose = crate::models_prepare::EntityPose::Frame {
                frame: prepared.frame,
                previous_frame: prepared.previous_frame,
                back_lerp: match body.pose {
                    crate::models_prepare::EntityPose::Frame { back_lerp, .. } => back_lerp,
                    _ => 0.0,
                },
            };
            let _ = (frame, previous_frame);
        }
        for attachment in &entity.attachments {
            let tag = attachment_tag(&parent, &attachment.tag)?;
            if let Some(tag) = tag {
                let child = crate::models_prepare::attach_scene_entity(
                    &parent,
                    &attachment.entity,
                    tag.origin,
                    tag.axis,
                    tag.scale,
                );
                self.visit_shadow(&child, input, options, result)?;
            }
        }
        Ok(())
    }
}

/// `modelAttachmentTag` in `render/scene/models/transform.ts` over the staged grip types.
fn attachment_tag(
    parent: &SceneEntity,
    name: &str,
) -> Result<Option<crate::models_grip::ModelAttachmentTag>, String> {
    let md5_model = match &parent.model {
        crate::models_prepare::DecodedModel::Md5(md5) => {
            Some(crate::models_prepare::md5_adapter(md5))
        }
        crate::models_prepare::DecodedModel::Md5Borrowed(md5) => {
            Some(crate::models_prepare::md5_adapter(md5))
        }
        _ => None,
    };
    let model = match &parent.model {
        crate::models_prepare::DecodedModel::Q3Md3(md3) => crate::models_grip::TagModel::Q3Md3(md3),
        crate::models_prepare::DecodedModel::Md5(_)
        | crate::models_prepare::DecodedModel::Md5Borrowed(_) => match &md5_model {
            Some(adapter) => crate::models_grip::TagModel::Md5(adapter),
            None => crate::models_grip::TagModel::Other,
        },
        _ => crate::models_grip::TagModel::Other,
    };
    let pose = match &parent.pose {
        crate::models_prepare::EntityPose::Frame {
            frame,
            previous_frame,
            back_lerp,
        } => crate::models_grip::TagPose::Frame {
            frame: *frame,
            previous_frame: *previous_frame,
            back_lerp: *back_lerp,
        },
        crate::models_prepare::EntityPose::Skeleton(poses) => {
            crate::models_grip::TagPose::Skeleton(poses)
        }
    };
    crate::models_grip::model_attachment_tag(model, &pose, name)
}

fn sprite_geometry(
    geometry: &crate::models_prepare::PreparedGeometry,
) -> crate::sprites::MaterialGeometry {
    crate::sprites::MaterialGeometry {
        vertices: geometry
            .vertices
            .iter()
            .map(|vertex| crate::sprites::MaterialVertex {
                position: Vec3 {
                    x: vertex.position.x as f32,
                    y: vertex.position.y as f32,
                    z: vertex.position.z as f32,
                },
                normal: Vec3 {
                    x: vertex.normal.x as f32,
                    y: vertex.normal.y as f32,
                    z: vertex.normal.z as f32,
                },
                tex_coord: quake_contracts::math::Vec2 {
                    x: vertex.tex_coord.x as f32,
                    y: vertex.tex_coord.y as f32,
                },
                lightmap_coord: quake_contracts::math::Vec2 {
                    x: vertex.lightmap_coord.x as f32,
                    y: vertex.lightmap_coord.y as f32,
                },
                color: Vec4 {
                    x: vertex.color.x as f32,
                    y: vertex.color.y as f32,
                    z: vertex.color.z as f32,
                    w: vertex.color.w as f32,
                },
            })
            .collect(),
        indices: geometry.indices.iter().map(|index| *index as u32).collect(),
    }
}

impl SceneModelRenderer {
    /// `draw` compiled-q3 arm (`render/scene/models/renderer.ts`).
    fn draw_compiled(
        &self,
        surface: &PreparedModelSurface,
        input: &ModelViewInput,
        options: &ModelSourceOptions,
        _id: u64,
    ) -> Result<Vec<SceneGroup>, String> {
        let material_id =
            match self
                .materials
                .get(&material_key(&surface.entity, &surface.image, options))
            {
                Some(CachedMaterial::Q3 { id }) => *id,
                _ => return Err("Compiled q3 material missing from the registry".to_string()),
            };
        let compiled = self
            .provider
            .shaders
            .compiled_material(material_id)
            .ok_or_else(|| "Compiled q3 material was not produced by the registry".to_string())?;
        let projector = create_view_projector(&input.camera, None)?;
        let noise = crate::materials::deform::RendererNoise::new();
        let __project = |point: Vec3| -> Vec4f64 {
            let projected = projector.point(point);
            Vec4f64 {
                x: f64::from(projected.x),
                y: f64::from(projected.y),
                z: f64::from(projected.z),
                w: f64::from(projected.w),
            }
        };
        let entity_rgba = Vec4f64 {
            x: f64::from(surface.entity.color.x) * 255.0,
            y: f64::from(surface.entity.color.y) * 255.0,
            z: f64::from(surface.entity.color.z) * 255.0,
            w: f64::from(surface.entity.color.w) * 255.0,
        };
        let lighting_entity = {
            let sampler_input = crate::models_light_sampler::SamplerInput {
                q1_styles: input.q1_styles,
                q2_styles: input.q2_styles,
                lights: input.lights,
                q3_lights: input.q3_lights,
                identity_light: input.identity_light,
                no_world_model: input.no_world_model,
            };
            let sampler_entity = crate::models_light_sampler::SamplerEntity {
                transform: crate::models_light_sampler::SamplerEntityTransform {
                    origin: f64_vec_of(surface.transform.origin),
                    axis: [
                        f64_vec_of(surface.transform.axis.forward),
                        f64_vec_of(surface.transform.axis.left),
                        f64_vec_of(surface.transform.axis.up),
                    ],
                    scale: f64_vec_of(surface.transform.scale),
                },
                lighting_origin: f64_vec_of(surface.entity.lighting_origin),
                flags: surface.entity.flags,
            };
            self.world
                .sampler
                .entity_lighting(&sampler_entity, &sampler_input, input.no_world_model)
                .ok()
        };
        let context = crate::materials::evaluate::MaterialDrawContext {
            time: input.time,
            time_offset: surface.entity.shader_time,
            refdef_time: input.time * 1000.0,
            shader_tex_coord: options
                .shader_tex_coord
                .map(|coord| crate::vmath::Vec2f64 {
                    x: coord.x,
                    y: coord.y,
                })
                .unwrap_or(crate::vmath::Vec2f64 { x: 0.0, y: 0.0 }),
            deform_view: crate::materials::deform::DeformView {
                axis: crate::materials::deform::Axis {
                    forward: Vec3f64 {
                        x: f64::from(input.camera.axis.forward.x),
                        y: f64::from(input.camera.axis.forward.y),
                        z: f64::from(input.camera.axis.forward.z),
                    },
                    left: Vec3f64 {
                        x: f64::from(input.camera.axis.left.x),
                        y: f64::from(input.camera.axis.left.y),
                        z: f64::from(input.camera.axis.left.z),
                    },
                    up: Vec3f64 {
                        x: f64::from(input.camera.axis.up.x),
                        y: f64::from(input.camera.axis.up.y),
                        z: f64::from(input.camera.axis.up.z),
                    },
                },
                mirror: false,
                entity_axis: None,
                non_normalized_axis: if options.non_normalized_axes {
                    Some(f64_vec_of(surface.transform.axis.forward))
                } else {
                    None
                },
            },
            projection_shadow: None,
            render_text: Vec::new(),
            noise: &noise,
            identity_light: input.identity_light.unwrap_or(1.0),
            entity_rgba,
            lighting: lighting_entity,
            view_origin: f64_vec_of(input.camera.origin),
            local_view_origin: f64_vec_of(crate::transform::q3_model_view_origin(
                surface.transform.origin,
                &surface.transform.axis,
                input.camera.origin,
                options.non_normalized_axes,
            )),
            dynamic_lights: None,
            dynamic_light_batches: None,
            model_lighting: None,
            lightmap_lighting: None,
            depth_range: if surface.depth_hack {
                [0.0, 0.3]
            } else {
                [0.0, 1.0]
            },
            polygon_offset: None,
            q1_fog: None,
            fog: self.model_fog_stage(surface, input),
            project: &|point: Vec3f64| {
                let world = model_world_point(&surface.transform, f32_vec_of(point));
                __project(world)
            },
        };
        let geometry = crate::materials::geometry::MaterialGeometry {
            vertices: surface
                .local_geometry
                .vertices
                .iter()
                .map(|vertex| crate::materials::geometry::MaterialVertex {
                    position: vertex.position,
                    tex_coord: vertex.tex_coord,
                    lightmap_coord: vertex.lightmap_coord,
                    normal: vertex.normal,
                    color: vertex.color,
                })
                .collect(),
            indices: surface.local_geometry.indices.clone(),
        };
        let batches =
            crate::materials::evaluate::prepare_material_batches(&compiled, &geometry, &context);
        let batches = batches
            .into_iter()
            .map(|batch| legacy_batch_to_draw_batch(batch, false))
            .collect::<Vec<_>>();
        let mut groups = vec![compiled_draw_group(
            crate::submissions::CompiledMaterial {
                finished_sort: compiled.finished.sort as f64,
            },
            batches,
        )];
        groups.extend(self.model_shadow_groups(surface, input, options, &compiled));
        Ok(groups)
    }

    /// `R_ComputeFogNum` + `RB_CalcFogTexCoords` for Q3 model surfaces.
    fn model_fog_stage(
        &self,
        surface: &PreparedModelSurface,
        input: &ModelViewInput,
    ) -> Option<crate::materials::evaluate::FogVolumeStage> {
        if input.no_world_model || self.world.fog_entries.is_empty() {
            return None;
        }
        let (local_origin, radius) = surface.fog_sphere.unwrap_or((Vec3f64::default(), 0.0));
        let world_origin = Vec3f64 {
            x: f64::from(surface.transform.origin.x) + local_origin.x,
            y: f64::from(surface.transform.origin.y) + local_origin.y,
            z: f64::from(surface.transform.origin.z) + local_origin.z,
        };
        let entry = self.world.fog_entries.iter().find(|fog| {
            world_origin.x - radius < f64::from(fog.bounds_max.x)
                && world_origin.x + radius > f64::from(fog.bounds_min.x)
                && world_origin.y - radius < f64::from(fog.bounds_max.y)
                && world_origin.y + radius > f64::from(fog.bounds_min.y)
                && world_origin.z - radius < f64::from(fog.bounds_max.z)
                && world_origin.z + radius > f64::from(fog.bounds_min.z)
        })?;
        let volume = entry.to_fog_volume();
        let world_coords = crate::materials::fog::fog_coordinates(
            &volume,
            f64_vec_of(input.camera.origin),
            f64_vec_of(input.camera.axis.forward),
        );
        let transform = surface.transform.clone();
        let identity = input.identity_light.unwrap_or(1.0);
        Some(crate::materials::evaluate::FogVolumeStage {
            coordinates: Box::new(move |local_point: Vec3f64| {
                let world_point = model_world_point(&transform, f32_vec_of(local_point));
                world_coords(f64_vec_of(world_point))
            }),
            texture: crate::submissions::TextureBinding::BindImage {
                image: Rc::new(self.world.fog_image),
            },
            color: Vec4f64 {
                x: (volume.color.x * identity).clamp(0.0, 1.0),
                y: (volume.color.y * identity).clamp(0.0, 1.0),
                z: (volume.color.z * identity).clamp(0.0, 1.0),
                w: 1.0,
            },
        })
    }

    /// `modelShadowGroups` in `render/scene/models/renderer.ts`:
    /// opaque, unfogged surfaces (r_shadows 2 stencil shadows for
    /// casters, r_shadows 3 projection shadows for shadow-plane
    /// entities).
    fn model_shadow_groups(
        &self,
        surface: &PreparedModelSurface,
        input: &ModelViewInput,
        options: &ModelSourceOptions,
        compiled: &crate::materials::compile::CompiledMaterial,
    ) -> Vec<SceneGroup> {
        let mode = input.model_shadows.unwrap_or(0);
        if mode != 2 && mode != 3 {
            return Vec::new();
        }
        if compiled.finished.sort != 3 {
            return Vec::new();
        }
        let lighting = {
            let sampler_input = crate::models_light_sampler::SamplerInput {
                q1_styles: input.q1_styles,
                q2_styles: input.q2_styles,
                lights: input.lights,
                q3_lights: input.q3_lights,
                identity_light: input.identity_light,
                no_world_model: input.no_world_model,
            };
            let sampler_entity = crate::models_light_sampler::SamplerEntity {
                transform: crate::models_light_sampler::SamplerEntityTransform {
                    origin: f64_vec_of(surface.transform.origin),
                    axis: [
                        f64_vec_of(surface.transform.axis.forward),
                        f64_vec_of(surface.transform.axis.left),
                        f64_vec_of(surface.transform.axis.up),
                    ],
                    scale: f64_vec_of(surface.transform.scale),
                },
                lighting_origin: f64_vec_of(surface.entity.lighting_origin),
                flags: surface.entity.flags,
            };
            match self.world.sampler.entity_lighting(
                &sampler_entity,
                &sampler_input,
                input.no_world_model,
            ) {
                Ok(ent_lighting) => ent_lighting,
                Err(_) => return Vec::new(),
            }
        };
        let projector = match create_view_projector(&input.camera, None) {
            Ok(projector) => projector,
            Err(_) => return Vec::new(),
        };
        if mode == 2 {
            if !crate::shadow_geometry::entity_casts_shadow(
                crate::shadow_geometry::EntityModelKind::Other,
                crate::shadow_geometry::EntityFlags {
                    kind: match surface.entity.flags {
                        EntityFlags::Q1 { .. } => crate::shadow_geometry::EntityFlagKind::Q1,
                        EntityFlags::Q2 { .. } => crate::shadow_geometry::EntityFlagKind::Q2,
                        EntityFlags::Q3 { .. } => crate::shadow_geometry::EntityFlagKind::Q3,
                    },
                    bits: match surface.entity.flags {
                        EntityFlags::Q1 { bits }
                        | EntityFlags::Q2 { bits }
                        | EntityFlags::Q3 { bits } => bits,
                    },
                },
                f64::from(surface.entity.color.w),
                options.view_model,
            ) {
                return Vec::new();
            }
            let positions = surface
                .local_geometry
                .vertices
                .iter()
                .map(|vertex| Vec3 {
                    x: vertex.position.x as f32,
                    y: vertex.position.y as f32,
                    z: vertex.position.z as f32,
                })
                .collect::<Vec<_>>();
            let indices = surface
                .local_geometry
                .indices
                .iter()
                .map(|index| *index as usize)
                .collect::<Vec<_>>();
            let volume = match crate::stencil_shadow::stencil_shadow_volume(
                &positions,
                &indices,
                f32_vec_of(lighting.light_dir),
            ) {
                Some(volume) => volume,
                None => return Vec::new(),
            };
            // Transform local-space shadow volume vertices to world space before camera projection.
            let positions = volume
                .positions
                .into_iter()
                .map(|point| projector.point(model_world_point(&surface.transform, point)))
                .collect();
            let stencil = self.provider.shaders.source_material("stencilShadow");
            let material =
                match stencil.and_then(|id| self.provider.shaders.compiled_material(id.id)) {
                    Some(compiled) => compiled,
                    None => return Vec::new(),
                };
            return vec![match shadow_volume_group(
                crate::submissions::RegisteredSceneMaterial {
                    registration: crate::submissions::ShaderRegistration {
                        id: 0,
                        provider: std::rc::Rc::new(crate::submissions::ProviderIdentity {
                            owner: 0,
                        }),
                    },
                    finished_sort: material.finished.sort as f64,
                },
                None,
                crate::submissions::ShadowVolume {
                    positions,
                    indices: volume.indices.iter().map(|index| *index as u32).collect(),
                    mirror: matches!(
                        input.camera.clip,
                        crate::view::ClipKind::Portal { mirror: true, .. }
                    ),
                    white_image: self.world.white_image,
                },
            ) {
                Ok(group) => group,
                Err(_) => return Vec::new(),
            }];
        }
        if let EntityFlags::Q3 { bits } = surface.entity.flags {
            if (bits & 256) == 0 {
                return Vec::new();
            }
        } else {
            return Vec::new();
        }
        let material = self
            .provider
            .shaders
            .source_material("projectionShadow")
            .and_then(|id| self.provider.shaders.compiled_material(id.id));
        let material = match material {
            Some(material) => material,
            None => return Vec::new(),
        };
        let shadow_plane = self
            .sample_floor(f64_vec_of(surface.transform.origin), input)
            .map(|floor_z| floor_z - 1.0)
            .unwrap_or(f64::from(surface.transform.origin.z) - 24.0);
        let projection_shadow = crate::materials::deform::ProjectionShadowContext {
            axis: crate::materials::deform::Axis {
                forward: scale3f_f64(
                    f64_vec_of(surface.entity.transform.axis.forward),
                    f64::from(surface.entity.transform.scale.x),
                ),
                left: scale3f_f64(
                    f64_vec_of(surface.entity.transform.axis.left),
                    f64::from(surface.entity.transform.scale.y),
                ),
                up: scale3f_f64(
                    f64_vec_of(surface.entity.transform.axis.up),
                    f64::from(surface.entity.transform.scale.z),
                ),
            },
            origin: f64_vec_of(surface.transform.origin),
            shadow_plane,
            light_dir: lighting.light_dir,
        };
        let noise = crate::materials::deform::RendererNoise::new();
        let context = crate::materials::evaluate::MaterialDrawContext {
            time: input.time,
            time_offset: surface.entity.shader_time,
            refdef_time: input.time,
            shader_tex_coord: options
                .shader_tex_coord
                .map(|coord| crate::vmath::Vec2f64 {
                    x: coord.x,
                    y: coord.y,
                })
                .unwrap_or(crate::vmath::Vec2f64 { x: 0.0, y: 0.0 }),
            deform_view: crate::materials::deform::DeformView {
                axis: crate::materials::deform::Axis {
                    forward: f64_vec_of(surface.entity.transform.axis.forward),
                    left: f64_vec_of(surface.entity.transform.axis.left),
                    up: f64_vec_of(surface.entity.transform.axis.up),
                },
                mirror: false,
                entity_axis: None,
                non_normalized_axis: if options.non_normalized_axes {
                    Some(f64_vec_of(surface.entity.transform.axis.forward))
                } else {
                    None
                },
            },
            projection_shadow: Some(projection_shadow),
            render_text: Vec::new(),
            noise: &noise,
            identity_light: input.identity_light.unwrap_or(1.0),
            entity_rgba: Vec4f64 {
                x: f64::from(surface.entity.color.x) * 255.0,
                y: f64::from(surface.entity.color.y) * 255.0,
                z: f64::from(surface.entity.color.z) * 255.0,
                w: f64::from(surface.entity.color.w) * 255.0,
            },
            lighting: Some(lighting),
            view_origin: f64_vec_of(input.camera.origin),
            local_view_origin: f64_vec_of(crate::transform::q3_model_view_origin(
                surface.transform.origin,
                &surface.transform.axis,
                input.camera.origin,
                options.non_normalized_axes,
            )),
            dynamic_lights: None,
            dynamic_light_batches: None,
            model_lighting: None,
            lightmap_lighting: None,
            depth_range: if surface.depth_hack {
                [0.0, 0.3]
            } else {
                [0.0, 1.0]
            },
            polygon_offset: None,
            q1_fog: None,
            fog: None,
            project: &|point: Vec3f64| {
                let world = model_world_point(&surface.transform, f32_vec_of(point));
                let projected = projector.point(world);
                Vec4f64 {
                    x: f64::from(projected.x),
                    y: f64::from(projected.y),
                    z: f64::from(projected.z),
                    w: f64::from(projected.w),
                }
            },
        };
        let geometry = crate::materials::geometry::MaterialGeometry {
            vertices: surface
                .local_geometry
                .vertices
                .iter()
                .map(|vertex| crate::materials::geometry::MaterialVertex {
                    position: vertex.position,
                    tex_coord: vertex.tex_coord,
                    lightmap_coord: vertex.lightmap_coord,
                    normal: vertex.normal,
                    color: vertex.color,
                })
                .collect(),
            indices: surface.local_geometry.indices.clone(),
        };
        let batches =
            crate::materials::evaluate::prepare_material_batches(&material, &geometry, &context);
        let batches = batches
            .into_iter()
            .map(|batch| legacy_batch_to_draw_batch(batch, false))
            .collect::<Vec<_>>();
        vec![compiled_draw_group(
            crate::submissions::CompiledMaterial {
                finished_sort: material.finished.sort as f64,
            },
            batches,
        )]
    }
}
