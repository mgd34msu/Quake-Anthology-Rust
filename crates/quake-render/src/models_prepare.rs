// SPDX-License-Identifier: GPL-2.0-or-later
//! Scene model preparation (`render/scene/models/prepare.ts`): model assembly
//! from Q1 r_alias.c/r_sprite.c, Q2 gl_mesh.c and Q3 tr_mesh.c/tr_surface.c.
//! Copyright (C) 1996-2005 Id Software, Inc. GPL-2.0-or-later.
//!
//! The `SceneEntity` / `DecodedModel` / `ModelPreparationContext` contracts
//! are staged here (the scene contracts slice); prepared geometry is staged
//! f64 (`PreparedVertex`/`PreparedGeometry`) because the MD3/MD4/MD5 paths
//! run in full doubles while Q1/Q2 paths fround per operation — f64 stores
//! are exact for both. Pose/geometry caches are recomputed (behaviorally
//! identical).

use std::rc::Rc;

use crate::models_lighting::q2_shell_color;
use crate::models_pose::{repair_frames, DecodedModelLite, EntityFlags, Md5SkinKind, ScenePose};
use crate::models_replacements::{
    select_model_entity, ModelReplacementPolicy, ReplacementKind, SceneEntityModel,
};
use crate::models_types::{DefaultImageReason, ModelImageSelection};
use crate::particles_legacy::q2_beam_geometry;
use crate::resources::{ResolvedResourceReference, ResourceProvenance, ResourceResolution};
use crate::sprites::{q1_sprite_geometry, sprite_quad};
use crate::transform::{at, model_world_bounds, ModelTransform};
use crate::vmath::{Vec2f64, Vec3f64, Vec4f64};
use quake_contracts::math::{Axis, Bounds, Plane, Vec3, Vec4};
use quake_core::game_numeric::GameRandom;
use quake_core::math::{angles_to_axis, dot3, length3, vec3, vector_to_angles};
use quake_formats::animation::{
    build_mdl_geometry, interpolate_alias_frames, map_md2_geometry, sample_timed_frame, AliasFrame,
};
use quake_formats::iqm::{sample_iqm_skin_matrices, skin_iqm_mesh, DecodedIqmModel};
use quake_formats::md2::Q2AliasModel;
use quake_formats::md3::{interpolate_md3_frames, DecodedMd3Model};
use quake_formats::md4::{skin_md4_surface, DecodedMd4Model};
use quake_formats::md5::{
    sample_md5_pose_slice, skin_md5_mesh, DecodedMd5Model, Md5Joint, Md5Mesh, SkeletonJointPose,
};
use quake_formats::mdl::{ModelVertex, Q1AliasModel};
use quake_formats::q12_common::TimedFrames;
use quake_formats::sprite::{Q1SpriteModel, Q2SpriteModel};

fn fr(value: f64) -> f64 {
    value as f32 as f64
}

fn vec3f(x: f64, y: f64, z: f64) -> Vec3f64 {
    Vec3f64 {
        x: fr(x),
        y: fr(y),
        z: fr(z),
    }
}

fn add3f(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    vec3f(a.x + b.x, a.y + b.y, a.z + b.z)
}

fn scale3f(value: Vec3f64, scale: f64) -> Vec3f64 {
    vec3f(value.x * scale, value.y * scale, value.z * scale)
}

fn dot3f(a: Vec3f64, b: Vec3f64) -> f64 {
    fr(fr(fr(a.x * b.x) + fr(a.y * b.y)) + fr(a.z * b.z))
}

/// `emptyBounds` in `core/math.ts`.
fn empty_bounds() -> Bounds {
    Bounds {
        min: vec3(99999.0, 99999.0, 99999.0),
        max: vec3(-99999.0, -99999.0, -99999.0),
    }
}

/// `addPointToBounds` in `core/math.ts`.
fn add_point_to_bounds(bounds: &Bounds, point: Vec3) -> Bounds {
    Bounds {
        min: vec3(
            if point.x < bounds.min.x {
                point.x
            } else {
                bounds.min.x
            },
            if point.y < bounds.min.y {
                point.y
            } else {
                bounds.min.y
            },
            if point.z < bounds.min.z {
                point.z
            } else {
                bounds.min.z
            },
        ),
        max: vec3(
            if point.x > bounds.max.x {
                point.x
            } else {
                bounds.max.x
            },
            if point.y > bounds.max.y {
                point.y
            } else {
                bounds.max.y
            },
            if point.z > bounds.max.z {
                point.z
            } else {
                bounds.max.z
            },
        ),
    }
}

/// `radiusFromBounds` in `core/math.ts`.
fn radius_from_bounds(bounds: &Bounds) -> f32 {
    let corner = |min: f32, max: f32| {
        let a = min.abs();
        let b = max.abs();
        a.max(b)
    };
    let corner_x = fr(f64::from(corner(bounds.min.x, bounds.max.x)));
    let corner_y = fr(f64::from(corner(bounds.min.y, bounds.max.y)));
    let corner_z = fr(f64::from(corner(bounds.min.z, bounds.max.z)));
    fr((corner_x * corner_x + corner_y * corner_y + corner_z * corner_z).sqrt()) as f32
}

/// MD5 skin selection (subset of `Md5Model.skinSelection` in
/// `contracts/scene.ts`; identity groups/images are out of the prepare
/// surface).
#[derive(Clone, Debug, PartialEq)]
pub enum Md5SkinSelection {
    MeshShaders,
    Q1MdlReplacement {
        mesh_skin_groups: Vec<Vec<TimedFrames<String>>>,
        flags: i64,
        timing: Md5SkinTiming,
    },
    Q2Md2Replacement {
        skins: Vec<String>,
        source_frame_count: i64,
    },
}

/// `skinSelection.timing` in `contracts/scene.ts` (`Md5Model`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Md5SkinTiming {
    EntityFrame,
    ElapsedTime { frame_rate: f64 },
}

/// `Md5Model` lift: formats types behind one view (see module note).
/// Generic over frame storage `F` (`Vec<Vec<SkeletonJointPose>>` default for legacy callers,
/// or `&'a [Vec<SkeletonJointPose>]` via [`Md5DecodedBorrowed`] for zero-clone frame borrowing).
#[derive(Clone, Debug)]
pub struct Md5Decoded<'a, F = Vec<Vec<SkeletonJointPose>>> {
    pub joints: &'a [Md5Joint],
    pub frame_rate: i64,
    pub frames: F,
    pub meshes: &'a [Md5Mesh],
    pub skin_selection: Md5SkinSelection,
}

/// Zero-clone borrowed MD5 view referencing cached skeleton frames directly.
pub type Md5DecodedBorrowed<'a> = Md5Decoded<'a, &'a [Vec<SkeletonJointPose>]>;

impl<'a> Md5DecodedBorrowed<'a> {
    pub fn borrowed(
        joints: &'a [Md5Joint],
        frame_rate: i64,
        frames: &'a [Vec<SkeletonJointPose>],
        meshes: &'a [Md5Mesh],
        skin_selection: Md5SkinSelection,
    ) -> Self {
        Self {
            joints,
            frame_rate,
            frames,
            meshes,
            skin_selection,
        }
    }
}

impl<'a, F: AsRef<[Vec<SkeletonJointPose>]>> Md5Decoded<'a, F> {
    pub fn frame_slice(&self) -> &[Vec<SkeletonJointPose>] {
        self.frames.as_ref()
    }
}

/// Replacement alias attachment: the owning entity's replacement resource
/// plus its decoded model. (TS `ModelReplacement.model` is an `Md5Model`;
/// staging carries the same view struct the renderer decoded.)
#[derive(Clone, Debug)]
pub struct AliasReplacement<'a> {
    pub resource: String,
    pub model: DecodedModel<'a>,
}

/// `DecodedModel` in `contracts/scene.ts` (staged; brush worlds are staged
/// out).
#[derive(Clone, Debug)]
pub enum DecodedModel<'a> {
    Q1Mdl {
        model: &'a Q1AliasModel,
        replacement: Option<Box<AliasReplacement<'a>>>,
    },
    Q2Md2 {
        model: &'a Q2AliasModel,
        replacement: Option<Box<AliasReplacement<'a>>>,
    },
    Q3Md3(&'a DecodedMd3Model),
    Q3Md4(&'a DecodedMd4Model),
    Md5(&'a Md5Decoded<'a>),
    Md5Borrowed(&'a Md5DecodedBorrowed<'a>),
    Iqm(&'a DecodedIqmModel),
    Q1Spr(&'a Q1SpriteModel),
    Q2Sp2(&'a Q2SpriteModel),
    BrushModel,
}

/// `SceneEntity` in `contracts/scene.ts` (staged: everything the model
/// prepare pipeline reads; `shaderTime`/attachments opacity are carried
/// for fidelity).
#[derive(Clone, Debug)]
pub struct SceneEntity<'a> {
    pub opacity: f64,
    pub actor_slot: Option<i64>,
    pub resource_id: String,
    pub model: DecodedModel<'a>,
    pub transform: ModelTransform,
    pub previous_origin: Vec3,
    pub pose: EntityPose,
    pub skin: i64,
    pub color: Vec4,
    pub shader_time: f64,
    pub flags: EntityFlags,
    pub lighting_origin: Vec3,
    pub attachments: Vec<SceneAttachment<'a>>,
}

#[derive(Clone, Debug)]
pub struct SceneAttachment<'a> {
    pub tag: String,
    pub entity: SceneEntity<'a>,
}

impl<'a> SceneEntity<'a> {
    fn lite_model(&self) -> DecodedModelLite {
        match &self.model {
            DecodedModel::Q1Mdl { model, .. } => DecodedModelLite::Q1Mdl {
                frames: model.frames.len(),
            },
            DecodedModel::Q2Md2 { model, .. } => DecodedModelLite::Q2Md2 {
                frames: model.frames.len(),
            },
            DecodedModel::Q3Md3(model) => DecodedModelLite::Other {
                frames: model.frames.len(),
            },
            DecodedModel::Q3Md4(model) => DecodedModelLite::Other {
                frames: model.model.frames.len(),
            },
            DecodedModel::Md5(model) => DecodedModelLite::Md5 {
                frames: model.frames.len(),
                skin: match &model.skin_selection {
                    Md5SkinSelection::MeshShaders => Md5SkinKind::MeshShaders,
                    Md5SkinSelection::Q1MdlReplacement { .. } => Md5SkinKind::Q1MdlReplacement,
                    Md5SkinSelection::Q2Md2Replacement {
                        source_frame_count, ..
                    } => Md5SkinKind::Q2Md2Replacement {
                        source_frame_count: *source_frame_count,
                    },
                },
            },
            DecodedModel::Md5Borrowed(model) => DecodedModelLite::Md5 {
                frames: model.frames.len(),
                skin: match &model.skin_selection {
                    Md5SkinSelection::MeshShaders => Md5SkinKind::MeshShaders,
                    Md5SkinSelection::Q1MdlReplacement { .. } => Md5SkinKind::Q1MdlReplacement,
                    Md5SkinSelection::Q2Md2Replacement {
                        source_frame_count, ..
                    } => Md5SkinKind::Q2Md2Replacement {
                        source_frame_count: *source_frame_count,
                    },
                },
            },
            DecodedModel::Iqm(model) => DecodedModelLite::Other {
                frames: model.frame_poses.len().max(1),
            },
            DecodedModel::Q1Spr(model) => DecodedModelLite::Other {
                frames: model.frames.len(),
            },
            DecodedModel::Q2Sp2(model) => DecodedModelLite::Q2Sp2 {
                frames: model.frames.len(),
            },
            DecodedModel::BrushModel => DecodedModelLite::BrushModel,
        }
    }
}

/// `ModelSourceOptions` in `render/scene/models/types.ts` (staged; the
/// context fetches these once per entity instead of through a callback).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelSourceOptions {
    pub indexed_skin: Option<(String, usize, usize, Vec<u8>)>,
    pub model_beam: Option<f64>,
    pub sync_base: f64,
    pub sprite_roll: f64,
    pub custom_shader: Option<String>,
    pub custom_skin: Option<Vec<(String, String)>>,
    pub q3_lods: Option<Vec<Option<DecodedMd3Model>>>,
    pub lod_scale: Option<f64>,
    pub lod_bias: i64,
    pub non_normalized_axes: bool,
    pub no_world_model: bool,
    pub shader_tex_coord: Option<Vec2f64>,
    pub left_hand: i64,
    pub infrared: bool,
    pub view_model: bool,
    pub planar_shadow: bool,
    pub player: bool,
    pub overbright_models: Option<bool>,
    /// GLQuake `gl_doubleeyes` (default `true` when `None`): applies `z - 30.0` and `2.0x` scale
    /// on `progs/eyes.mdl` (`WinQuake/gl_rmain.c:541-545`).
    pub double_eyes: Option<bool>,
    pub player_colors: Option<(f64, f64)>,
}

/// Preparation purpose (`context.purpose`): `None` is non-shadow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PreparePurpose {
    View,
    Shadow,
}

/// Camera slice used by preparation (`SceneCamera` staged).
#[derive(Clone, Debug)]
pub struct PrepareCamera {
    pub origin: Vec3,
    pub axis: [Vec3; 3],
    pub projection: [f64; 16],
    pub clip_portal: bool,
    pub clip_mirror: bool,
}

/// `ModelPreparationContext` in `render/scene/models/types.ts` (staged:
/// callbacks the renderer supplies per entity are pre-fetched — options is
/// the entity's `ModelSourceOptions`, palette colors are the entity's Q2
/// beam palette bytes; per-vertex lighting is folded by the renderer,
/// which is `PreparedVertexLighting.shade` in the TS companion).
#[derive(Clone, Debug)]
pub struct ModelPreparationContext {
    // policy is first (see impl Default below)
    pub model_policy: ModelReplacementPolicy,
    pub purpose: PreparePurpose,
    pub camera: PrepareCamera,
    pub time_seconds: f64,
    pub frustum: Option<Vec<Plane>>,
    pub no_cull: bool,
    pub options: ModelSourceOptions,
    pub palette_colors: Option<Vec<Vec3>>,
}

impl Default for ModelPreparationContext {
    fn default() -> Self {
        ModelPreparationContext {
            model_policy: crate::models_replacements::DEFAULT_MODEL_REPLACEMENT_POLICY,
            purpose: PreparePurpose::View,
            camera: PrepareCamera {
                origin: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                axis: [
                    Vec3 {
                        x: 1.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    Vec3 {
                        x: 0.0,
                        y: 1.0,
                        z: 0.0,
                    },
                    Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 1.0,
                    },
                ],
                projection: [
                    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
                ],
                clip_portal: false,
                clip_mirror: false,
            },
            time_seconds: 0.0,
            frustum: None,
            no_cull: false,
            options: ModelSourceOptions::default(),
            palette_colors: None,
        }
    }
}

/// Staged `MaterialVertex` (see module note on f64 staging).
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedVertex {
    pub position: Vec3f64,
    pub normal: Vec3f64,
    pub tex_coord: Vec2f64,
    pub lightmap_coord: Vec2f64,
    pub color: Vec4f64,
}

/// Staged `MaterialGeometry`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PreparedGeometry {
    pub vertices: Vec<PreparedVertex>,
    pub indices: Vec<i64>,
}

/// `PreparedModelSurface` in `render/scene/models/types.ts`.
#[derive(Clone, Debug)]
pub struct PreparedModelSurface<'a> {
    pub surface_index: usize,
    pub fog_sphere: Option<(Vec3f64, f64)>,
    pub options: ModelSourceOptions,
    pub name: String,
    pub entity: Rc<SceneEntity<'a>>,
    pub transform: ModelTransform,
    pub image: ModelImageSelection,
    pub local_geometry: PreparedGeometry,
    pub geometry: PreparedGeometry,
    pub depth_hack: bool,
    pub cull: CullKind,
    pub alpha_test: AlphaTest,
    pub translucent: bool,
    pub unlit: bool,
    pub mirror_weapon: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CullKind {
    None,
    Front,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaTest {
    None,
    GtZero,
    Ge128,
}

/// `PreparedModelEntity` in `render/scene/models/types.ts`.
#[derive(Debug)]
pub struct PreparedModelEntity<'a> {
    pub entity: Rc<SceneEntity<'a>>,
    pub frame: i64,
    pub previous_frame: i64,
    pub frame_fallback: bool,
    pub lod: i64,
    pub bounds: Option<Bounds>,
    pub cull: CullState,
    pub personal_model: bool,
    pub surfaces: Vec<PreparedModelSurface<'a>>,
    pub attachments: Vec<PreparedModelEntity<'a>>,
    pub missing_attachments: Vec<String>,
    pub model_effect_flags: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CullState {
    In,
    Clip,
    Out,
}

/// `selectedShader` in `render/scene/models/prepare.ts`.
fn selected_shader(
    name: &str,
    shaders: &[String],
    is_q3_md3: bool,
    skin: i64,
    options: &ModelSourceOptions,
) -> Result<ModelImageSelection, String> {
    if let Some(custom) = &options.custom_shader {
        return Ok(ModelImageSelection::External {
            name: custom.clone(),
        });
    }
    if let Some(custom_skin) = &options.custom_skin {
        let selected = custom_skin.iter().find(|(surface, _)| surface == name);
        return Ok(match selected {
            Some((_, shader)) => ModelImageSelection::External {
                name: shader.clone(),
            },
            None => ModelImageSelection::Default {
                reason: DefaultImageReason::MissingSkinSurface,
            },
        });
    }
    if shaders.is_empty() {
        return Ok(ModelImageSelection::Default {
            reason: DefaultImageReason::NoSkin,
        });
    }
    let index = if is_q3_md3 {
        skin % shaders.len() as i64
    } else if (0..shaders.len() as i64).contains(&skin) {
        skin
    } else {
        0
    };
    // `at(shaders, index, "model skin")` (throws RangeError when the
    // modulo skin goes negative).
    if index < 0 {
        return Err(format!("Missing model skin {index}"));
    }
    Ok(ModelImageSelection::External {
        name: shaders[index as usize].clone(),
    })
}

/// `lodIndex` in `render/scene/models/prepare.ts`.
fn lod_index(
    entity: &SceneEntity,
    count: i64,
    radius: f64,
    context: &ModelPreparationContext,
) -> i64 {
    let mut lod = 0;
    if count > 1 {
        let distance = fr(dot3f(
            f64_vec(context.camera.axis[0]),
            f64_vec(entity.transform.origin),
        ) - dot3f(
            f64_vec(context.camera.axis[0]),
            f64_vec(context.camera.origin),
        ));
        let matrix = context.camera.projection;
        let projected = if distance > 0.0 {
            fr(fr(radius * matrix[5] - distance * matrix[9] + matrix[13])
                / fr(radius * matrix[7] - distance * matrix[11] + matrix[15]))
            .min(1.0)
        } else {
            0.0
        };
        let fraction = if projected != 0.0 {
            fr(1.0 - fr(projected * (context.options.lod_scale.unwrap_or(5.0).min(20.0))))
        } else {
            0.0
        };
        lod = (fr(fraction * count as f64) as i64).max(0).min(count - 1);
    }
    (lod + context.options.lod_bias).min(count - 1).max(0)
}

fn f64_vec(value: Vec3) -> Vec3f64 {
    Vec3f64 {
        x: f64::from(value.x),
        y: f64::from(value.y),
        z: f64::from(value.z),
    }
}

/// `cullGeometry` in `render/scene/models/prepare.ts`.
fn cull_geometry(bounds: Option<&Bounds>, context: &ModelPreparationContext) -> CullState {
    let Some(bounds) = bounds else {
        return CullState::Clip;
    };
    let Some(frustum) = &context.frustum else {
        return CullState::Clip;
    };
    if context.no_cull {
        return CullState::Clip;
    }
    let mut clipped = false;
    for plane in frustum {
        let near = Vec3 {
            x: if plane.normal.x >= 0.0 {
                bounds.min.x
            } else {
                bounds.max.x
            },
            y: if plane.normal.y >= 0.0 {
                bounds.min.y
            } else {
                bounds.max.y
            },
            z: if plane.normal.z >= 0.0 {
                bounds.min.z
            } else {
                bounds.max.z
            },
        };
        let far = Vec3 {
            x: if plane.normal.x >= 0.0 {
                bounds.max.x
            } else {
                bounds.min.x
            },
            y: if plane.normal.y >= 0.0 {
                bounds.max.y
            } else {
                bounds.min.y
            },
            z: if plane.normal.z >= 0.0 {
                bounds.max.z
            } else {
                bounds.min.z
            },
        };
        if dot3(far, plane.normal) <= plane.distance {
            return CullState::Out;
        }
        if dot3(near, plane.normal) <= plane.distance {
            clipped = true;
        }
    }
    if clipped {
        CullState::Clip
    } else {
        CullState::In
    }
}

/// Bounds of the replacement-selection check in `prepareEntityAtTransform`.
struct SelectedView<'a> {
    resource_id: &'a str,
    model: &'a DecodedModel<'a>,
}

fn dummy_reference(id: &str) -> ResolvedResourceReference {
    ResolvedResourceReference {
        id: id.to_string(),
        requested_path: id.to_string(),
        provenance: ResourceProvenance::Loose {
            mount: "staged".to_string(),
            member_path: id.to_string(),
        },
        digest: format!("sha256:{id}"),
        byte_length: 0,
        resolution: ResourceResolution::DefaultOrder {
            plan: "staged".to_string(),
            rank: 0,
        },
    }
}

fn replacement_kind(replacement: &AliasReplacement<'_>) -> ReplacementKind {
    // Policy evaluation only reads the alias kind and distance, both of
    // which live on the owning entity; the nested kind object is a stub.
    let _ = replacement;
    ReplacementKind::Other { kind: "md5" }
}

/// The replacement-selection step of `prepareEntityAtTransform`
/// (`if (entity.model.kind !== "q1-mdl" || options.indexedSkin === undefined)`).
fn selected_entity_view<'a>(
    entity: &'a SceneEntity<'a>,
    context: &ModelPreparationContext,
) -> SelectedView<'a> {
    let (alias_replacement, skip) = match &entity.model {
        DecodedModel::Q1Mdl { replacement, .. } => {
            (replacement.as_ref(), context.options.indexed_skin.is_some())
        }
        DecodedModel::Q2Md2 { replacement, .. } => (replacement.as_ref(), false),
        _ => (None, false),
    };
    if skip || alias_replacement.is_none() {
        return SelectedView {
            resource_id: &entity.resource_id,
            model: &entity.model,
        };
    }
    let replacement = alias_replacement.unwrap();
    let policy = context_model_policy(context);
    let staged = SceneEntityModel {
        resource: dummy_reference("original"),
        model: match &entity.model {
            DecodedModel::Q1Mdl { .. } => ReplacementKind::Q1Mdl {
                replacement: Some(Box::new(crate::models_replacements::ModelReplacement {
                    resource: dummy_reference("replacement"),
                    model: replacement_kind(replacement),
                })),
            },
            _ => ReplacementKind::Q2Md2 {
                replacement: Some(Box::new(crate::models_replacements::ModelReplacement {
                    resource: dummy_reference("replacement"),
                    model: replacement_kind(replacement),
                })),
            },
        },
        transform: entity.transform.clone(),
    };
    let selected = select_model_entity(
        &staged,
        context.camera.origin,
        policy,
        context.purpose == PreparePurpose::Shadow,
    );
    if selected.resource.id == "replacement" {
        SelectedView {
            resource_id: &replacement.resource,
            model: &replacement.model,
        }
    } else {
        SelectedView {
            resource_id: &entity.resource_id,
            model: &entity.model,
        }
    }
}

fn context_model_policy(context: &ModelPreparationContext) -> &ModelReplacementPolicy {
    &context.model_policy
}

/// `attachSceneEntity` in `render/scene/models/transform.ts` (it was
/// staged out of `transform.rs` with `modelAttachmentTag`; it joins the
/// prepare pipeline here).
pub fn attach_scene_entity<'a>(
    parent: &SceneEntity<'a>,
    child: &SceneEntity<'a>,
    tag_origin: Vec3,
    tag_axis: Axis,
    tag_scale: f64,
) -> SceneEntity<'a> {
    let tag_transform = crate::transform::compose_model_transform(
        &parent.transform,
        &ModelTransform {
            origin: tag_origin,
            axis: tag_axis,
            scale: vec3(tag_scale as f32, tag_scale as f32, tag_scale as f32),
        },
    );
    let transform = crate::transform::compose_model_transform(&tag_transform, &child.transform);
    let delta = crate::transform::model_world_direction(
        &tag_transform,
        quake_core::math::sub3(child.previous_origin, child.transform.origin),
    );
    SceneEntity {
        previous_origin: quake_core::math::add3(transform.origin, delta),
        lighting_origin: parent.lighting_origin,
        transform,
        ..child.clone()
    }
}

/// Input vertex to `append` (TS `ModelVertex & { texCoord, color? }`);
/// positions are staged f64 so the MD3/MD4/MD5 paths keep full double
/// precision (see the module note).
pub struct VertexInput {
    pub position: Vec3f64,
    pub normal: Vec3f64,
    pub tex_coord: Vec2f64,
    pub color: Option<Vec4f64>,
}

impl VertexInput {}

/// Entity pose (TS `ModelPose`): the staged `models_pose::ScenePose`
/// carries no skeleton joints because its only consumer (frame repair)
/// never reads them; MD5 prepare does, so `EntityPose` keeps them.
#[derive(Clone, Debug, PartialEq)]
pub enum EntityPose {
    Frame {
        frame: i64,
        previous_frame: i64,
        back_lerp: f64,
    },
    Skeleton(Vec<SkeletonJointPose>),
}

impl EntityPose {
    fn staged(&self) -> ScenePose {
        match self {
            EntityPose::Frame {
                frame,
                previous_frame,
                back_lerp,
            } => ScenePose::Frame {
                frame: *frame,
                previous_frame: *previous_frame,
                back_lerp: *back_lerp,
            },
            EntityPose::Skeleton(_) => ScenePose::Skeleton,
        }
    }
}

struct Preparer<'e, 'c> {
    entity: Rc<SceneEntity<'e>>,
    context: &'c ModelPreparationContext,
    #[allow(dead_code)]
    flags: EntityFlags,
    shell: Option<Vec3f64>,
    color: Vec4f64,
    surfaces: Vec<PreparedModelSurface<'e>>,
    fog_sphere: Option<(Vec3f64, f64)>,
}

impl<'e, 'c> Preparer<'e, 'c> {
    /// `localVertex` in `render/scene/models/prepare.ts` (no staged
    /// light-vertex callback: `sampled` is always None here, matching the
    /// TS defaults when the renderer supplies none; Q2 still runs
    /// `q2AliasLight` over the default (1, 1, 1) sample).
    fn local_vertex(&self, vertex: &VertexInput, _corner: i64, _unlit: bool) -> PreparedVertex {
        let zero = Vec2f64 { x: 0.0, y: 0.0 };
        let base = vertex.color.unwrap_or(self.color);
        if self.context.purpose == PreparePurpose::Shadow {
            return PreparedVertex {
                position: vertex.position,
                normal: vertex.normal,
                tex_coord: vertex.tex_coord,
                lightmap_coord: zero,
                color: base,
            };
        }
        // Illumination (including Q2 `q2_alias_light`) is applied once in `SceneModelRenderer::prepare`
        // against local-space normals, matching TS `models/prepare.ts` + `models/renderer.ts`.
        let lit = base;
        PreparedVertex {
            position: vertex.position,
            normal: vertex.normal,
            tex_coord: vertex.tex_coord,
            lightmap_coord: zero,
            color: lit,
        }
    }

    fn world_transform(
        &self,
        transform: &ModelTransform,
        vertices: &[PreparedVertex],
    ) -> Vec<PreparedVertex> {
        let (forward, left, up) = (
            transform.axis.forward,
            transform.axis.left,
            transform.axis.up,
        );
        let origin = f64_vec(transform.origin);
        let sx = f64::from(transform.scale.x);
        let sy = f64::from(transform.scale.y);
        let sz = f64::from(transform.scale.z);
        let (fx, lx, ux) = (f64::from(forward.x), f64::from(left.x), f64::from(up.x));
        let (fy, ly, uy) = (f64::from(forward.y), f64::from(left.y), f64::from(up.y));
        let (fz, lz, uz) = (f64::from(forward.z), f64::from(left.z), f64::from(up.z));
        vertices
            .iter()
            .map(|vertex| {
                let px = vertex.position.x * sx;
                let py = vertex.position.y * sy;
                let pz = vertex.position.z * sz;
                let nx = vertex.normal.x * sx;
                let ny = vertex.normal.y * sy;
                let nz = vertex.normal.z * sz;
                PreparedVertex {
                    position: Vec3f64 {
                        x: fr(origin.x + fr(fr(fr(fx * px) + fr(lx * py)) + fr(ux * pz))),
                        y: fr(origin.y + fr(fr(fr(fy * px) + fr(ly * py)) + fr(uy * pz))),
                        z: fr(origin.z + fr(fr(fr(fz * px) + fr(lz * py)) + fr(uz * pz))),
                    },
                    normal: Vec3f64 {
                        x: fr(fr(fr(fx * nx) + fr(lx * ny)) + fr(ux * nz)),
                        y: fr(fr(fr(fy * nx) + fr(ly * ny)) + fr(uy * nz)),
                        z: fr(fr(fr(fz * nx) + fr(lz * ny)) + fr(uz * nz)),
                    },
                    ..vertex.clone()
                }
            })
            .collect()
    }

    fn push_surface(
        &mut self,
        name: &str,
        image: ModelImageSelection,
        local_geometry: PreparedGeometry,
        geometry: PreparedGeometry,
        unlit: bool,
        depth_hack: bool,
        cull: CullKind,
        alpha_test: AlphaTest,
        translucent: bool,
        mirror_weapon: bool,
    ) {
        self.surfaces.push(PreparedModelSurface {
            surface_index: self.surfaces.len(),
            fog_sphere: self.fog_sphere,
            options: self.context.options.clone(),
            name: name.to_string(),
            entity: self.entity.clone(),
            transform: self.entity.transform.clone(),
            image,
            local_geometry,
            geometry,
            depth_hack,
            cull,
            alpha_test,
            translucent,
            unlit: unlit || self.shell.is_some(),
            mirror_weapon,
        });
    }

    /// `append` in `render/scene/models/prepare.ts` (pose/lit caches are
    /// recomputed, behaviorally identical).
    #[allow(clippy::too_many_arguments)]
    fn append(
        &mut self,
        name: &str,
        image: ModelImageSelection,
        vertices: &[VertexInput],
        indices: &[i64],
        unlit: bool,
        world: bool,
        depth_hack: bool,
        cull: CullKind,
        alpha_test: AlphaTest,
        translucent: bool,
        mirror_weapon: bool,
    ) {
        let local_vertices: Vec<PreparedVertex> = vertices
            .iter()
            .enumerate()
            .map(|(corner, vertex)| self.local_vertex(vertex, corner as i64, unlit))
            .collect();
        let local_geometry = PreparedGeometry {
            vertices: local_vertices.clone(),
            indices: indices.to_vec(),
        };
        if world {
            self.push_surface(
                name,
                image,
                local_geometry.clone(),
                local_geometry,
                unlit,
                depth_hack,
                cull,
                alpha_test,
                translucent,
                mirror_weapon,
            );
            return;
        }
        let world_vertices = self.world_transform(&self.entity.transform, &local_vertices);
        let geometry = PreparedGeometry {
            vertices: world_vertices,
            indices: indices.to_vec(),
        };
        self.push_surface(
            name,
            image,
            local_geometry,
            geometry,
            unlit,
            depth_hack,
            cull,
            alpha_test,
            translucent,
            mirror_weapon,
        );
    }

    /// `appendGeometry` in `render/scene/models/prepare.ts`.
    #[allow(clippy::too_many_arguments)]
    fn append_geometry(
        &mut self,
        name: &str,
        image: ModelImageSelection,
        local_geometry: PreparedGeometry,
        unlit: bool,
        world: bool,
        depth_hack: bool,
        cull: CullKind,
        alpha_test: AlphaTest,
        translucent: bool,
        mirror_weapon: bool,
    ) {
        if world {
            self.push_surface(
                name,
                image,
                local_geometry.clone(),
                local_geometry,
                unlit,
                depth_hack,
                cull,
                alpha_test,
                translucent,
                mirror_weapon,
            );
            return;
        }
        let world_vertices = self.world_transform(&self.entity.transform, &local_geometry.vertices);
        let geometry = PreparedGeometry {
            vertices: world_vertices,
            indices: local_geometry.indices.clone(),
        };
        self.push_surface(
            name,
            image,
            local_geometry,
            geometry,
            unlit,
            depth_hack,
            cull,
            alpha_test,
            translucent,
            mirror_weapon,
        );
    }
}

/// `prepareEntityAtTransform` in `render/scene/models/prepare.ts`.
pub fn prepare_entity_at_transform<'e>(
    entity: &Rc<SceneEntity<'e>>,
    context: &ModelPreparationContext,
) -> Result<PreparedModelEntity<'e>, String> {
    let pose = repair_frames(&crate::models_pose::StagedEntity {
        pose: entity.pose.staged(),
        flags: entity.flags,
        model: entity.lite_model(),
        transform: entity.transform.clone(),
        previous_origin: entity.previous_origin,
    })?;
    let frame = pose.frame;
    let previous_frame = pose.previous_frame;
    let back_lerp = pose.back_lerp;
    let view = selected_entity_view(entity, context);
    let resource_id = view.resource_id;
    let model = view.model;
    let selected_entity: Rc<SceneEntity<'e>> = if view.resource_id != entity.resource_id.as_str() {
        let rep_opt: Option<(&str, DecodedModel<'e>)> = match &entity.model {
            DecodedModel::Q1Mdl {
                replacement: Some(rep),
                ..
            }
            | DecodedModel::Q2Md2 {
                replacement: Some(rep),
                ..
            } => Some((rep.resource.as_str(), rep.model.clone())),
            _ => None,
        };
        if let Some((rep_res, rep_model)) = rep_opt {
            let mut swapped = (**entity).clone();
            swapped.resource_id = rep_res.to_string();
            swapped.model = rep_model;
            Rc::new(swapped)
        } else {
            entity.clone()
        }
    } else {
        entity.clone()
    };
    let bits = match entity.flags {
        EntityFlags::Q1 { bits } => bits,
        EntityFlags::Q2 { bits } => bits,
        EntityFlags::Q3 { bits } => bits,
    };
    let shell = match entity.flags {
        EntityFlags::Q2 { .. } => q2_shell_color(bits as u64),
        _ => None,
    };
    let portal = context.camera.clip_portal;
    let personal_model =
        matches!(entity.flags, EntityFlags::Q3 { bits } if bits & 2 != 0) && !portal;
    let invisible_weapon = (matches!(entity.flags, EntityFlags::Q3 { bits } if bits & 4 != 0)
        && portal)
        || (matches!(entity.flags, EntityFlags::Q2 { bits } if bits & 4 != 0)
            && context.options.left_hand == 2);
    let translucent = entity.color.w < 1.0
        || (matches!(entity.flags, EntityFlags::Q2 { .. }) && (bits & (32 | 128)) != 0);
    let alpha = if translucent {
        f64::from(entity.color.w)
    } else {
        1.0
    };
    let color = Vec4f64 {
        x: f64::from(entity.color.x) * 255.0,
        y: f64::from(entity.color.y) * 255.0,
        z: f64::from(entity.color.z) * 255.0,
        w: alpha * 255.0,
    };
    // `pushSurface`'s `mirrorWeapon` in `render/scene/models/prepare.ts`.
    let mirror_weapon = matches!(entity.flags, EntityFlags::Q2 { bits } if bits & 4 != 0)
        && context.options.left_hand == 1;
    let mut preparer = Preparer {
        entity: selected_entity,
        context,
        flags: entity.flags,
        shell,
        color,
        surfaces: Vec::new(),
        fog_sphere: None,
    };
    let mut lod = 0i64;
    let mut bounds: Option<Bounds> = None;
    // Bounds come from the native (pre-replacement) model in TS.
    match &entity.model {
        DecodedModel::Q1Mdl { model, .. } => {
            bounds = Some(model_world_bounds(
                &entity.transform,
                &narrow_bounds(&model.bounds),
            ));
        }
        DecodedModel::Q2Md2 { model, .. } if bits & 128 == 0 => {
            let mut local = empty_bounds();
            for index in [frame, previous_frame] {
                let source_frame = at(&model.frames, index as usize, "MD2 bounds frame")?;
                local = add_point_to_bounds(&local, source_frame.translation);
                local = add_point_to_bounds(
                    &local,
                    quake_core::math::add3(
                        source_frame.translation,
                        quake_core::math::scale3(source_frame.scale, 255.0),
                    ),
                );
            }
            bounds = Some(model_world_bounds(&entity.transform, &local));
        }
        _ => {}
    }
    let weapon = (matches!(entity.flags, EntityFlags::Q2 { .. })
        && (context.options.view_model || bits & 4 != 0))
        || (matches!(entity.flags, EntityFlags::Q3 { bits } if bits & 4 != 0) && !portal);
    let source_cull = if invisible_weapon {
        Some(CullState::Out)
    } else if weapon {
        Some(CullState::In)
    } else {
        bounds
            .as_ref()
            .map(|bounds| cull_geometry(Some(bounds), context))
    };
    if source_cull != Some(CullState::Out)
        && matches!(entity.flags, EntityFlags::Q2 { .. })
        && bits & 128 != 0
    {
        let palette = context
            .palette_colors
            .as_ref()
            .and_then(|colors| colors.get((entity.skin & 255) as usize).copied())
            .ok_or_else(|| "Q2 beam preparation requires its source palette".to_string())?;
        let geometry = q2_beam_geometry(
            entity.transform.origin,
            entity.previous_origin,
            frame as f64,
            Vec4 {
                x: palette.x,
                y: palette.y,
                z: palette.z,
                w: (entity.color.w * 255.0),
            },
        );
        let vertices: Vec<VertexInput> = geometry
            .vertices
            .iter()
            .map(|vertex| VertexInput {
                position: f64_vec_vertex(vertex.position),
                normal: f64_vec_vertex(vertex.normal),
                tex_coord: Vec2f64 {
                    x: f64::from(vertex.tex_coord.x),
                    y: f64::from(vertex.tex_coord.y),
                },
                color: Some(Vec4f64 {
                    x: f64::from(vertex.color.x),
                    y: f64::from(vertex.color.y),
                    z: f64::from(vertex.color.z),
                    w: f64::from(vertex.color.w),
                }),
            })
            .collect();
        preparer.append(
            "beam",
            ModelImageSelection::White,
            &vertices,
            &geometry
                .indices
                .iter()
                .map(|index| *index as i64)
                .collect::<Vec<_>>(),
            true,
            true,
            surface_depth_hack(context, entity),
            CullKind::None,
            AlphaTest::None,
            translucent,
            mirror_weapon,
        );
    } else if source_cull != Some(CullState::Out) {
        match model {
            DecodedModel::Q1Mdl { model, .. } => {
                // `sampleTimedFrame` rejects non-finite times.
                if !context.time_seconds.is_finite() || !context.options.sync_base.is_finite() {
                    return Err("Animation time must be finite".to_string());
                }
                let current = sample_alias_set(
                    at(&model.frames, frame as usize, "MDL frame")?,
                    context.time_seconds,
                    context.options.sync_base,
                )
                .ok_or_else(|| "Missing group frame 0".to_string())?;
                let previous = sample_alias_set(
                    at(&model.frames, previous_frame as usize, "MDL old frame")?,
                    context.time_seconds,
                    context.options.sync_base,
                )
                .ok_or_else(|| "Missing group frame 0".to_string())?;
                let pose = interpolate_alias_frames(
                    &AliasFrame {
                        vertices: current.vertices.clone(),
                    },
                    &AliasFrame {
                        vertices: previous.vertices.clone(),
                    },
                    back_lerp,
                    Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                )?;
                let geometry = build_mdl_geometry(model, &pose)?;
                let skin = if (0..model.skins.len() as i64).contains(&entity.skin) {
                    entity.skin as usize
                } else {
                    0
                };
                let skin_frames = at(&model.skins, skin, "MDL skin")?;
                let pixels = sample_timed_frame(
                    skin_frames,
                    context.time_seconds,
                    context.options.sync_base,
                )?;
                let skin_frame: i64 = match skin_frames {
                    TimedFrames::Single { .. } => 0,
                    TimedFrames::Group { frames } => frames
                        .iter()
                        .position(|item| std::ptr::eq(&item.frame, pixels))
                        .map(|position| position as i64)
                        .unwrap_or(-1),
                };
                let image = match &context.options.indexed_skin {
                    None => ModelImageSelection::Indexed {
                        name: format!("{resource_id}:skin:{skin}:{skin_frame}"),
                        width: model.skin_width as usize,
                        height: model.skin_height as usize,
                        pixels: pixels.clone(),
                        transparent_index: None,
                        fullbright: true,
                    },
                    Some((name, width, height, indexed_pixels)) => ModelImageSelection::Indexed {
                        name: name.clone(),
                        width: *width,
                        height: *height,
                        pixels: indexed_pixels.clone(),
                        transparent_index: None,
                        fullbright: true,
                    },
                };
                let apply_double_eyes = context.options.double_eyes.unwrap_or(true)
                    && resource_id.eq_ignore_ascii_case("progs/eyes.mdl");
                let so_x = f64::from(model.scale_origin.x);
                let so_y = f64::from(model.scale_origin.y);
                let so_z = f64::from(model.scale_origin.z);
                let vertices: Vec<VertexInput> = geometry
                    .vertices
                    .iter()
                    .map(|vertex| {
                        let base_pos = f64_vec(vertex.position);
                        let position = if apply_double_eyes {
                            // `WinQuake/gl_rmain.c:541-545`: translate by `scale_origin - (0,0,30)`
                            // and double `scale` (`p' = so + (0,0,-30) + 2*(p - so)`).
                            vec3f(
                                2.0 * base_pos.x - so_x,
                                2.0 * base_pos.y - so_y,
                                2.0 * base_pos.z - so_z - 30.0,
                            )
                        } else {
                            base_pos
                        };
                        VertexInput {
                            position,
                            normal: f64_vec(vertex.normal),
                            tex_coord: Vec2f64 {
                                x: f64::from(vertex.tex_coord.x),
                                y: f64::from(vertex.tex_coord.y),
                            },
                            color: None,
                        }
                    })
                    .collect();
                let (cull, alpha_test) = alias_surface_state();
                preparer.append(
                    "alias",
                    image,
                    &vertices,
                    &geometry.indices,
                    false,
                    false,
                    surface_depth_hack(context, entity),
                    cull,
                    alpha_test,
                    translucent,
                    mirror_weapon,
                );
            }
            DecodedModel::Q2Md2 { model, .. } => {
                let vertices = crate::models_pose::interpolate_scene_md2(
                    model,
                    &entity.transform,
                    entity.previous_origin,
                    frame,
                    previous_frame,
                    back_lerp,
                    shell.is_some(),
                )?;
                let image = match shell {
                    None => selected_shader(
                        "alias",
                        &model.skins,
                        false,
                        entity.skin,
                        &context.options,
                    )?,
                    Some(_) => ModelImageSelection::White,
                };
                let (mapped, indices): (Vec<PreparedVertex>, Vec<i64>) = map_md2_geometry(
                    model,
                    &vertices,
                    &|vertex: ModelVertex, tex_coord: quake_core::math::Vec2Out, corner: i64| {
                        let input = VertexInput {
                            position: f64_vec(vertex.position),
                            normal: f64_vec(vertex.normal),
                            tex_coord: Vec2f64 {
                                x: f64::from(tex_coord.x),
                                y: f64::from(tex_coord.y),
                            },
                            color: None,
                        };
                        preparer.local_vertex(&input, corner, shell.is_some())
                    },
                )?;
                let local = PreparedGeometry {
                    vertices: mapped,
                    indices: indices.clone(),
                };
                let (cull, alpha_test) = alias_surface_state();
                preparer.append_geometry(
                    "alias",
                    image,
                    local,
                    shell.is_some(),
                    false,
                    surface_depth_hack(context, entity),
                    cull,
                    alpha_test,
                    translucent,
                    mirror_weapon,
                );
            }
            DecodedModel::Q3Md3(base) => {
                let choices: Vec<DecodedMd3Model> = match &context.options.q3_lods {
                    None => vec![(*base).clone()],
                    Some(lods) => lods
                        .iter()
                        .map(|lod| {
                            lod.clone().unwrap_or_else(|| DecodedMd3Model {
                                source: String::new(),
                                byte_length: 0,
                                name: String::new(),
                                flags: 0,
                                skin_count: 0,
                                frames: Vec::new(),
                                tags: Vec::new(),
                                surfaces: Vec::new(),
                            })
                        })
                        .collect(),
                };
                let base_frame = at(&base.frames, frame as usize, "MD3 frame")?;
                lod = lod_index(
                    entity,
                    choices.len() as i64,
                    f64::from(radius_from_bounds(&base_frame.bounds)),
                    context,
                );
                let selected = choices
                    .get(lod as usize)
                    .ok_or_else(|| format!("Missing source MD3 LOD slot {lod}"))?;
                let fog_frame = at(&selected.frames, frame as usize, "MD3 fog frame")?;
                preparer.fog_sphere = Some((
                    Vec3f64 {
                        x: f64::from(fog_frame.origin.x),
                        y: f64::from(fog_frame.origin.y),
                        z: f64::from(fog_frame.origin.z),
                    },
                    fog_frame.radius,
                ));
                // TS `break`s out of the `switch` here (bounds is kept
                // and cull/attachments are still resolved below).
                let mut md3_culled_out = false;
                if !context.no_cull
                    && context.frustum.is_some()
                    && source_cull != Some(CullState::In)
                    && entity.skin >= 0
                {
                    if let Some(envelope) = md3_world_envelope_adapted(
                        selected,
                        frame,
                        previous_frame,
                        back_lerp,
                        &entity.transform,
                    ) {
                        if cull_geometry(Some(&envelope), context) == CullState::Out {
                            bounds = Some(envelope);
                            md3_culled_out = true;
                        }
                    }
                }
                for surface in selected.surfaces.iter().filter(|_| !md3_culled_out) {
                    let current = at(&surface.frames, frame as usize, "MD3 frame")?;
                    let vertices = if back_lerp != 0.0 {
                        interpolate_md3_frames(
                            current,
                            at(&surface.frames, previous_frame as usize, "MD3 old frame")?,
                            back_lerp,
                        )?
                    } else {
                        current.clone()
                    };
                    let shader_names: Vec<String> = surface
                        .shaders
                        .iter()
                        .map(|shader| shader.name.clone())
                        .collect();
                    let image = selected_shader(
                        &surface.name,
                        &shader_names,
                        true,
                        entity.skin,
                        &context.options,
                    )?;
                    let inputs: Vec<VertexInput> = vertices
                        .iter()
                        .enumerate()
                        .map(|(index, vertex)| {
                            let coord = at(&surface.tex_coords, index, "MD3 UV")?;
                            Ok(VertexInput {
                                position: f64_vec(vertex.position),
                                normal: f64_vec(vertex.normal),
                                tex_coord: Vec2f64 {
                                    x: f64::from(coord.x),
                                    y: f64::from(coord.y),
                                },
                                color: None,
                            })
                        })
                        .collect::<Result<Vec<_>, String>>()?;
                    let indices: Vec<i64> = surface
                        .triangles
                        .iter()
                        .flat_map(|triangle| triangle.indices)
                        .collect();
                    preparer.append(
                        &surface.name,
                        image,
                        &inputs,
                        &indices,
                        false,
                        false,
                        surface_depth_hack(context, entity),
                        CullKind::Back,
                        AlphaTest::None,
                        translucent,
                        mirror_weapon,
                    );
                }
            }
            DecodedModel::Q3Md4(model) => {
                let frame_bounds = at(&model.model.frames, frame as usize, "MD4 frame")?;
                lod = lod_index(
                    entity,
                    model.model.lods.len() as i64,
                    frame_bounds.radius,
                    context,
                );
                let lod_surfaces = at(&model.model.lods, lod as usize, "MD4 LOD")?;
                for surface in &lod_surfaces.surfaces {
                    let skinned =
                        skin_md4_surface(&model.model, surface, frame, previous_frame, back_lerp)?;
                    let image = selected_shader(
                        &surface.name,
                        std::slice::from_ref(&surface.shader),
                        false,
                        entity.skin,
                        &context.options,
                    )?;
                    let inputs: Vec<VertexInput> = skinned
                        .iter()
                        .enumerate()
                        .map(|(index, vertex)| {
                            let tex = at(&surface.vertices, index, "MD4 UV")?.tex_coords;
                            Ok(VertexInput {
                                position: Vec3f64 {
                                    x: vertex.position.x,
                                    y: vertex.position.y,
                                    z: vertex.position.z,
                                },
                                normal: Vec3f64 {
                                    x: vertex.normal.x,
                                    y: vertex.normal.y,
                                    z: vertex.normal.z,
                                },
                                tex_coord: Vec2f64 {
                                    x: f64::from(tex.x),
                                    y: f64::from(tex.y),
                                },
                                color: None,
                            })
                        })
                        .collect::<Result<Vec<_>, String>>()?;
                    let indices: Vec<i64> = surface
                        .triangles
                        .iter()
                        .flat_map(|triangle| triangle.indices)
                        .collect();
                    preparer.append(
                        &surface.name,
                        image,
                        &inputs,
                        &indices,
                        false,
                        false,
                        surface_depth_hack(context, entity),
                        CullKind::Back,
                        AlphaTest::None,
                        translucent,
                        mirror_weapon,
                    );
                }
            }
            DecodedModel::Md5(view) => {
                prepare_md5_model_surfaces(
                    view.frame_slice(),
                    view.meshes,
                    &view.skin_selection,
                    entity,
                    frame,
                    previous_frame,
                    back_lerp,
                    shell.is_some(),
                    translucent,
                    mirror_weapon,
                    context,
                    &mut preparer,
                )?;
            }
            DecodedModel::Md5Borrowed(view) => {
                prepare_md5_model_surfaces(
                    view.frame_slice(),
                    view.meshes,
                    &view.skin_selection,
                    entity,
                    frame,
                    previous_frame,
                    back_lerp,
                    shell.is_some(),
                    translucent,
                    mirror_weapon,
                    context,
                    &mut preparer,
                )?;
            }
            DecodedModel::Iqm(model) => {
                let skin_matrices =
                    sample_iqm_skin_matrices(model, frame, previous_frame, back_lerp)?;
                for (index, mesh) in model.meshes.iter().enumerate() {
                    let fallback_name = format!("mesh{index}");
                    let mesh_name = if mesh.name.is_empty() {
                        fallback_name.as_str()
                    } else {
                        mesh.name.as_str()
                    };
                    let skinned = skin_iqm_mesh(model, mesh, &skin_matrices);
                    let image = match shell {
                        None => selected_shader(
                            mesh_name,
                            std::slice::from_ref(&mesh.material),
                            false,
                            entity.skin,
                            &context.options,
                        )?,
                        Some(_) => ModelImageSelection::White,
                    };
                    let inputs: Vec<VertexInput> = skinned
                        .iter()
                        .enumerate()
                        .map(|(local_idx, (position, normal))| {
                            let global_idx = mesh.first_vertex + local_idx;
                            let uv = model
                                .tex_coords
                                .get(global_idx)
                                .copied()
                                .unwrap_or([0.0, 0.0]);
                            let vert_color = model.colors.get(global_idx).map(|c| Vec4f64 {
                                x: c.x * 255.0,
                                y: c.y * 255.0,
                                z: c.z * 255.0,
                                w: c.w * 255.0,
                            });
                            let position = Vec3f64 {
                                x: position.x,
                                y: position.y,
                                z: position.z,
                            };
                            let normal = Vec3f64 {
                                x: normal.x,
                                y: normal.y,
                                z: normal.z,
                            };
                            let pos = if shell.is_some() {
                                add3f(position, scale3f(normal, 4.0))
                            } else {
                                position
                            };
                            VertexInput {
                                position: pos,
                                normal,
                                tex_coord: Vec2f64 { x: uv[0], y: uv[1] },
                                color: vert_color,
                            }
                        })
                        .collect();
                    let tri_start = mesh.first_triangle;
                    let tri_end = tri_start + mesh.num_triangles;
                    let base = mesh.first_vertex as u32;
                    let indices: Vec<i64> = model.triangles[tri_start..tri_end]
                        .iter()
                        .flat_map(|tri| {
                            [
                                i64::from(tri[0].saturating_sub(base)),
                                i64::from(tri[1].saturating_sub(base)),
                                i64::from(tri[2].saturating_sub(base)),
                            ]
                        })
                        .collect();
                    preparer.append(
                        mesh_name,
                        image,
                        &inputs,
                        &indices,
                        shell.is_some(),
                        false,
                        surface_depth_hack(context, entity),
                        CullKind::Back,
                        AlphaTest::None,
                        translucent,
                        mirror_weapon,
                    );
                }
            }
            DecodedModel::Q1Spr(base) => {
                let frames = at(&base.frames, frame as usize, "SPR frame")?;
                let selected =
                    sample_timed_frame(frames, context.time_seconds, context.options.sync_base)?;
                let subframe: i64 = match frames {
                    TimedFrames::Single { .. } => 0,
                    TimedFrames::Group { frames } => frames
                        .iter()
                        .position(|item| std::ptr::eq(&item.frame, selected))
                        .map(|position| position as i64)
                        .unwrap_or(-1),
                };
                let geometry = q1_sprite_geometry(
                    &crate::sprites::Q1SpriteModel {
                        orientation: base.orientation,
                        beam_length: base.beam_length as f32,
                    },
                    &crate::sprites::SpriteFrame {
                        width: selected.width as f32,
                        height: selected.height as f32,
                        origin_x: selected.origin_x as f32,
                        origin_y: selected.origin_y as f32,
                    },
                    entity.transform.origin,
                    &entity.transform.axis,
                    entity.transform.scale,
                    context.camera.origin,
                    &camera_axis(context),
                    sprite_color(&color),
                    context.options.sprite_roll,
                    portal && context.camera.clip_mirror,
                );
                let image = ModelImageSelection::Indexed {
                    name: format!("{resource_id}:frame:{frame}:{subframe}"),
                    width: selected.width as usize,
                    height: selected.height as usize,
                    pixels: selected.pixels.clone(),
                    transparent_index: Some(255),
                    fullbright: true,
                };
                let sprite_indices: Vec<i64> =
                    geometry.indices.iter().map(|index| *index as i64).collect();
                preparer.append(
                    "sprite",
                    image,
                    &wide_vertices(&geometry),
                    &sprite_indices,
                    true,
                    true,
                    surface_depth_hack(context, entity),
                    CullKind::None,
                    AlphaTest::GtZero,
                    translucent,
                    mirror_weapon,
                );
            }
            DecodedModel::Q2Sp2(base) => {
                let selected = at(&base.frames, frame as usize, "SP2 frame")?;
                let geometry = sprite_quad(
                    entity.transform.origin,
                    &camera_axis(context),
                    (-selected.origin_x as f32) * entity.transform.scale.x,
                    ((selected.width - selected.origin_x) as f32) * entity.transform.scale.x,
                    ((selected.height - selected.origin_y) as f32) * entity.transform.scale.z,
                    (-selected.origin_y as f32) * entity.transform.scale.z,
                    sprite_color(&color),
                    portal && context.camera.clip_mirror,
                );
                let image = ModelImageSelection::External {
                    name: selected.image.clone(),
                };
                let alpha_test = if translucent {
                    AlphaTest::None
                } else {
                    AlphaTest::Ge128
                };
                let sp2_indices: Vec<i64> =
                    geometry.indices.iter().map(|index| *index as i64).collect();
                preparer.append(
                    "sprite",
                    image,
                    &wide_vertices(&geometry),
                    &sp2_indices,
                    true,
                    true,
                    surface_depth_hack(context, entity),
                    CullKind::None,
                    alpha_test,
                    translucent,
                    mirror_weapon,
                );
            }
            DecodedModel::BrushModel => {}
        }
    }
    if bounds.is_none() {
        let mut acc: Option<Bounds> = None;
        for surface in &preparer.surfaces {
            for vertex in &surface.geometry.vertices {
                acc = Some(add_point_to_bounds(
                    acc.as_ref().unwrap_or(&empty_bounds()),
                    Vec3 {
                        x: vertex.position.x as f32,
                        y: vertex.position.y as f32,
                        z: vertex.position.z as f32,
                    },
                ));
            }
        }
        bounds = acc;
    }
    let cull = source_cull.unwrap_or_else(|| cull_geometry(bounds.as_ref(), context));
    let mut attachments = Vec::new();
    let mut missing_attachments = Vec::new();
    for attachment in &entity.attachments {
        let tag_model = match model {
            DecodedModel::Q3Md3(m) => crate::models_grip::TagModel::Q3Md3(m),
            DecodedModel::Md5(view) => crate::models_grip::TagModel::Md5(&md5_adapter_ref(view)),
            DecodedModel::Md5Borrowed(view) => {
                crate::models_grip::TagModel::Md5(&md5_adapter_borrowed(view))
            }
            _ => crate::models_grip::TagModel::Other,
        };
        let tag_pose = match &entity.pose {
            EntityPose::Skeleton(joints) => crate::models_grip::TagPose::Skeleton(joints),
            EntityPose::Frame { .. } => crate::models_grip::TagPose::Frame {
                frame,
                previous_frame,
                back_lerp,
            },
        };
        let tag = crate::models_grip::model_attachment_tag(tag_model, &tag_pose, &attachment.tag)?;
        match tag {
            None => missing_attachments.push(attachment.tag.clone()),
            Some(tag) => {
                let mut attached = attach_scene_entity(
                    entity,
                    &attachment.entity,
                    tag.origin,
                    tag.axis,
                    tag.scale,
                );
                attached.attachments = Vec::new();
                let attached_entity = attached;
                attachments.push(prepare_entity_at_transform(
                    &Rc::new(attached_entity.clone()),
                    context,
                )?);
            }
        }
    }
    Ok(PreparedModelEntity {
        entity: entity.clone(),
        frame,
        previous_frame,
        frame_fallback: pose.fallback,
        lod,
        bounds,
        cull,
        personal_model,
        surfaces: preparer.surfaces,
        attachments,
        missing_attachments,
        model_effect_flags: model_effect_flags(model),
    })
}

fn f64_vec_vertex(value: Vec3) -> Vec3f64 {
    Vec3f64 {
        x: f64::from(value.x),
        y: f64::from(value.y),
        z: f64::from(value.z),
    }
}

fn narrow_bounds(bounds: &quake_formats::q12_common::BoundsF64) -> Bounds {
    Bounds {
        min: Vec3 {
            x: bounds.min.x as f32,
            y: bounds.min.y as f32,
            z: bounds.min.z as f32,
        },
        max: Vec3 {
            x: bounds.max.x as f32,
            y: bounds.max.y as f32,
            z: bounds.max.z as f32,
        },
    }
}

/// `pushSurface`'s `depthHack` in `render/scene/models/prepare.ts`.
fn surface_depth_hack(context: &ModelPreparationContext, entity: &SceneEntity) -> bool {
    match entity.flags {
        EntityFlags::Q1 { .. } => context.options.view_model,
        EntityFlags::Q2 { bits } => bits & 16 != 0,
        EntityFlags::Q3 { bits } => bits & 8 != 0,
    }
}

/// `pushSurface`'s cull/alpha-test for alias models.
fn alias_surface_state() -> (CullKind, AlphaTest) {
    (CullKind::Front, AlphaTest::None)
}

/// `sampleTimedFrame` over a `Q1AliasFrameSet` (same group timing as
/// `TimedFrames`: target = t - trunc(t/last)*last, first item whose
/// interval exceeds the target).
pub(crate) fn sample_alias_set(
    set: &quake_formats::mdl::Q1AliasFrameSet,
    time_seconds: f64,
    sync_base: f64,
) -> Option<&quake_formats::mdl::Q1AliasFrame> {
    match set {
        quake_formats::mdl::Q1AliasFrameSet::Single { frame } => Some(frame),
        quake_formats::mdl::Q1AliasFrameSet::Group { frames, .. } => {
            let last = frames.last()?;
            let time = time_seconds + sync_base;
            let target = time - (time / last.interval_seconds).trunc() * last.interval_seconds;
            for item in frames {
                if item.interval_seconds > target {
                    return Some(&item.frame);
                }
            }
            Some(&last.frame)
        }
    }
}

/// `pushSurface`'s blend-state arm for alias kinds folds into
/// `push_surface` call sites; alias models use front-cull + no alpha test
/// (see `alias_surface_state`).
fn md3_world_envelope_adapted(
    model: &DecodedMd3Model,
    frame: i64,
    previous_frame: i64,
    back_lerp: f64,
    transform: &ModelTransform,
) -> Option<Bounds> {
    let staged = crate::md3_bounds::Md3Model {
        surfaces: model
            .surfaces
            .iter()
            .map(|surface| {
                surface
                    .frames
                    .iter()
                    .map(|frame| crate::md3_bounds::Md3SurfaceFrame {
                        positions: frame.iter().map(|vertex| vertex.position).collect(),
                        texcoord_count: surface.tex_coords.len(),
                    })
                    .collect::<Vec<_>>()
            })
            .collect(),
    };
    crate::md3_bounds::md3_world_envelope(
        &staged,
        frame as usize,
        previous_frame as usize,
        back_lerp as f32,
        transform,
    )
}

pub(crate) fn md5_adapter<F: AsRef<[Vec<SkeletonJointPose>]>>(
    view: &Md5Decoded<'_, F>,
) -> DecodedMd5Model {
    DecodedMd5Model {
        mesh_source: String::new(),
        mesh_command_line: String::new(),
        mesh_joints: view.joints.to_vec(),
        bind_pose: Vec::new(),
        animation: quake_formats::md5::Md5Animation {
            source: String::new(),
            command_line: String::new(),
            frame_rate: view.frame_rate,
            hierarchy: Vec::new(),
            base_frame: Vec::new(),
            frames: view
                .frames
                .as_ref()
                .iter()
                .map(|joints| quake_formats::md5::Md5AnimationFrame {
                    bounds: quake_core::math::BoundsOut {
                        min: Vec3::default(),
                        max: Vec3::default(),
                    },
                    components: Vec::new(),
                    local_joints: joints.clone(),
                    joints: joints.clone(),
                })
                .collect(),
            scale_source: None,
            diagnostics: Vec::new(),
        },
    }
}

fn md5_adapter_ref(view: &Md5Decoded) -> DecodedMd5Model {
    md5_adapter(view)
}

fn md5_adapter_borrowed(view: &Md5DecodedBorrowed) -> DecodedMd5Model {
    md5_adapter(view)
}

#[allow(clippy::too_many_arguments)]
fn prepare_md5_model_surfaces<'e, 'c>(
    frames: &[Vec<SkeletonJointPose>],
    meshes: &[Md5Mesh],
    skin_selection: &Md5SkinSelection,
    entity: &SceneEntity<'e>,
    frame: i64,
    previous_frame: i64,
    back_lerp: f64,
    shell: bool,
    translucent: bool,
    mirror_weapon: bool,
    context: &'c ModelPreparationContext,
    preparer: &mut Preparer<'e, 'c>,
) -> Result<(), String> {
    let (pose_frame, pose_previous, pose_lerp) = md5_pose_frames_slice(
        frames.len(),
        skin_selection,
        frame,
        previous_frame,
        back_lerp,
        context,
    );
    let joints = match &entity.pose {
        EntityPose::Skeleton(joints) => joints.clone(),
        EntityPose::Frame { .. } => {
            sample_md5_pose_slice(frames, pose_frame, pose_previous, pose_lerp)?
        }
    };
    let images = md5_images_parts(meshes, skin_selection, entity, shell, context)?;
    for (index, mesh) in meshes.iter().enumerate() {
        let skinned = skin_md5_mesh(mesh, &joints);
        let inputs: Vec<VertexInput> = skinned
            .iter()
            .enumerate()
            .map(|(vertex_index, (position, normal))| {
                let uv_vertex = at(&mesh.vertices, vertex_index, "MD5 UV")?;
                let tex_coord = Vec2f64 {
                    x: uv_vertex.tex_coord.x,
                    y: uv_vertex.tex_coord.y,
                };
                let (position, normal) = (
                    Vec3f64 {
                        x: position.x,
                        y: position.y,
                        z: position.z,
                    },
                    Vec3f64 {
                        x: normal.x,
                        y: normal.y,
                        z: normal.z,
                    },
                );
                let (position, normal) = if shell {
                    (add3f(position, scale3f(normal, 4.0)), normal)
                } else {
                    (position, normal)
                };
                Ok(VertexInput {
                    position,
                    normal,
                    tex_coord,
                    color: None,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let image = at(&images, index, "MD5 material")?.clone();
        let cull = if matches!(
            skin_selection,
            Md5SkinSelection::Q1MdlReplacement { .. } | Md5SkinSelection::Q2Md2Replacement { .. }
        ) {
            CullKind::Front
        } else {
            CullKind::Back
        };
        preparer.append(
            &format!("mesh{index}"),
            image,
            &inputs,
            &mesh.indices,
            shell,
            false,
            surface_depth_hack(context, entity),
            cull,
            AlphaTest::None,
            translucent,
            mirror_weapon,
        );
    }
    Ok(())
}

fn md5_pose_frames_slice(
    frame_count: usize,
    skin_selection: &Md5SkinSelection,
    frame: i64,
    previous_frame: i64,
    back_lerp: f64,
    context: &ModelPreparationContext,
) -> (i64, i64, f64) {
    let elapsed = match skin_selection {
        Md5SkinSelection::Q1MdlReplacement {
            timing: Md5SkinTiming::ElapsedTime { frame_rate },
            ..
        } => Some(((context.time_seconds + context.options.sync_base) * frame_rate).floor() as i64),
        _ => None,
    };
    let count = (frame_count as i64).max(1);
    let elapsed_frame = elapsed.map(|value| ((value % count) + count) % count);
    match elapsed_frame {
        Some(frame) => (frame, frame, 0.0),
        None => (frame, previous_frame, back_lerp),
    }
}

fn md5_images_parts(
    meshes: &[Md5Mesh],
    skin_selection: &Md5SkinSelection,
    entity: &SceneEntity,
    shell: bool,
    context: &ModelPreparationContext,
) -> Result<Vec<ModelImageSelection>, String> {
    let mut images = Vec::with_capacity(meshes.len());
    for (index, _mesh) in meshes.iter().enumerate() {
        let shaders: Vec<String> = match skin_selection {
            Md5SkinSelection::Q2Md2Replacement { skins, .. } => skins.clone(),
            Md5SkinSelection::Q1MdlReplacement {
                mesh_skin_groups, ..
            } => {
                let groups = at(mesh_skin_groups, index, "Q1 replacement mesh skin")?;
                let mut names = Vec::new();
                for group in groups {
                    names.push(format!(
                        "{}.lmp",
                        sample_timed_frame(group, context.time_seconds, context.options.sync_base)?
                    ));
                }
                names
            }
            Md5SkinSelection::MeshShaders => vec![meshes[index].shader.clone()],
        };
        let image = match shell {
            false => selected_shader(
                &format!("mesh{index}"),
                &shaders,
                false,
                entity.skin,
                &context.options,
            )?,
            true => ModelImageSelection::White,
        };
        images.push(image);
    }
    Ok(images)
}

fn wide_vertices(geometry: &crate::sprites::MaterialGeometry) -> Vec<VertexInput> {
    geometry
        .vertices
        .iter()
        .map(|vertex| VertexInput {
            position: Vec3f64 {
                x: f64::from(vertex.position.x),
                y: f64::from(vertex.position.y),
                z: f64::from(vertex.position.z),
            },
            normal: Vec3f64 {
                x: f64::from(vertex.normal.x),
                y: f64::from(vertex.normal.y),
                z: f64::from(vertex.normal.z),
            },
            tex_coord: Vec2f64 {
                x: f64::from(vertex.tex_coord.x),
                y: f64::from(vertex.tex_coord.y),
            },
            color: None,
        })
        .collect()
}

fn sprite_color(color: &Vec4f64) -> Vec4 {
    Vec4 {
        x: color.x as f32 / 255.0,
        y: color.y as f32 / 255.0,
        z: color.z as f32 / 255.0,
        w: color.w as f32 / 255.0,
    }
}

fn camera_axis(context: &ModelPreparationContext) -> Axis {
    Axis {
        forward: context.camera.axis[0],
        left: context.camera.axis[1],
        up: context.camera.axis[2],
    }
}

fn model_effect_flags(model: &DecodedModel) -> i64 {
    match model {
        DecodedModel::Q1Mdl { model, .. } => model.flags,
        DecodedModel::Md5(view) => match &view.skin_selection {
            Md5SkinSelection::Q1MdlReplacement { flags, .. } => *flags,
            _ => 0,
        },
        DecodedModel::Md5Borrowed(view) => match &view.skin_selection {
            Md5SkinSelection::Q1MdlReplacement { flags, .. } => *flags,
            _ => 0,
        },
        _ => 0,
    }
}

/// `prepareSceneEntity` in `render/scene/models/prepare.ts` (beam path
/// included; the `modelBeam` option carries the segment length).
pub fn prepare_scene_entity<'a>(
    entity: &SceneEntity<'a>,
    context: &ModelPreparationContext,
) -> Result<PreparedModelEntity<'a>, String> {
    if context.options.model_beam.is_some() {
        return prepare_beam(&Rc::new(entity.clone()), context);
    }
    prepare_entity_at_transform(&Rc::new(entity.clone()), context)
}

fn entity_count_frames(entity: &SceneEntity) -> i64 {
    match &entity.model {
        DecodedModel::BrushModel => 1,
        DecodedModel::Q1Mdl { model, .. } => model.frames.len() as i64,
        DecodedModel::Q2Md2 { model, .. } => model.frames.len() as i64,
        DecodedModel::Q3Md3(model) => model.frames.len() as i64,
        DecodedModel::Q3Md4(model) => model.model.frames.len() as i64,
        DecodedModel::Md5(model) => model.frames.len() as i64,
        DecodedModel::Md5Borrowed(model) => model.frames.len() as i64,
        DecodedModel::Iqm(model) => model.frame_poses.len().max(1) as i64,
        DecodedModel::Q1Spr(model) => model.frames.len() as i64,
        DecodedModel::Q2Sp2(model) => model.frames.len() as i64,
    }
}

fn prepare_beam<'a>(
    entity: &Rc<SceneEntity<'a>>,
    context: &ModelPreparationContext,
) -> Result<PreparedModelEntity<'a>, String> {
    let delta = quake_core::math::sub3(entity.previous_origin, entity.transform.origin);
    let distance = length3(delta);
    // `beam.segmentLength === 0 ? 30 : beam.segmentLength` in TS.
    let segment_length = match context.options.model_beam.unwrap_or(30.0) {
        0.0 => 30.0,
        other => other,
    };
    if !segment_length.is_finite() || segment_length <= 0.0 {
        return Err("Invalid model beam segment length".to_string());
    }
    let direction = if distance == 0.0 {
        delta
    } else {
        quake_core::math::scale3(delta, 1.0 / distance)
    };
    let angles = vector_to_angles(direction);
    let mut random = GameRandom::new(
        (context.time_seconds * 1000.0).trunc() as i64 + entity.actor_slot.unwrap_or(0),
    );
    let mut segments: Vec<PreparedModelEntity<'a>> = Vec::new();
    let mut offset = 0.0f32;
    let mut count = 0i64;
    let frame_count = entity_count_frames(entity);
    loop {
        if offset >= distance || count >= 512 {
            break;
        }
        if frame_count == 0 {
            return Err("Scene model has no animation frames".to_string());
        }
        let length = (distance - offset).min(segment_length as f32);
        let frame = (random.rand() as i64) % frame_count;
        let seg_angles = Vec3 {
            x: angles.x,
            y: angles.y,
            z: (random.rand() % 360) as f32,
        };
        let center = offset + length * 0.5;
        offset += length;
        count += 1;
        let mut segment = (**entity).clone();
        segment.transform = ModelTransform {
            origin: quake_core::math::add3(
                entity.transform.origin,
                quake_core::math::scale3(direction, center),
            ),
            axis: angles_to_axis(seg_angles),
            scale: vec3(length / segment_length as f32, 1.0, 1.0),
        };
        segment.pose = EntityPose::Frame {
            frame,
            previous_frame: frame,
            back_lerp: 0.0,
        };
        segment.flags = match entity.flags {
            EntityFlags::Q1 { .. } => EntityFlags::Q1 { bits: 8192 },
            EntityFlags::Q2 { .. } => EntityFlags::Q2 { bits: 8192 },
            EntityFlags::Q3 { .. } => EntityFlags::Q3 { bits: 8192 },
        };
        segment.attachments = Vec::new();
        segments.push(prepare_entity_at_transform(
            &Rc::new(segment.clone()),
            context,
        )?);
    }
    Ok(PreparedModelEntity {
        entity: entity.clone(),
        frame: 0,
        previous_frame: 0,
        frame_fallback: false,
        lod: 0,
        bounds: None,
        cull: CullState::In,
        personal_model: false,
        surfaces: Vec::new(),
        attachments: segments,
        missing_attachments: Vec::new(),
        model_effect_flags: 0,
    })
}

/// `modelProjectedRadius` in `render/scene/models/prepare.ts`.
pub fn model_projected_radius(
    entity: &SceneEntity,
    radius: f64,
    context: &ModelPreparationContext,
) -> f64 {
    let distance = length3(quake_core::math::sub3(
        entity.transform.origin,
        context.camera.origin,
    ));
    if distance == 0.0 {
        1.0
    } else {
        radius / f64::from(distance)
    }
}

/// `prepareSceneEntityGroups` in `render/scene/models/prepare.ts`.
pub fn prepare_scene_entity_groups<'a, G>(
    entity: &SceneEntity<'a>,
    context: &ModelPreparationContext,
    draw: &dyn Fn(&PreparedModelSurface, bool) -> Vec<G>,
) -> Result<Vec<G>, String> {
    let prepared = prepare_scene_entity(entity, context)?;
    Ok(prepared_model_groups(&prepared, draw))
}

/// `preparedModelGroups` in `render/scene/models/prepare.ts` (the
/// `draw` callback is the renderer's surface-to-groups mapping;
/// group types are staged by submissions).
pub fn prepared_model_groups<G>(
    model: &PreparedModelEntity,
    draw: &dyn Fn(&PreparedModelSurface, bool) -> Vec<G>,
) -> Vec<G> {
    let mut groups = Vec::new();
    if model.cull != CullState::Out {
        for surface in &model.surfaces {
            groups.extend(draw(surface, model.personal_model));
        }
    }
    for attachment in &model.attachments {
        groups.extend(prepared_model_groups(attachment, draw));
    }
    groups
}
