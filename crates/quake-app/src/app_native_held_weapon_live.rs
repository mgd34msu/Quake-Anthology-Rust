// SPDX-License-Identifier: GPL-2.0-or-later
//! Native held-weapon live layer.
//! Port of `NativeHeldWeapons` in
//! `src/app/bootstrap/native-held-weapon.ts`: the per-content grip
//! cache (`grip`), carrier attachment preparation (`attachment`),
//! and the resolved held-entity transform composition
//! (`composeModelTransform` / `alignModelAttachment` over the
//! sampled hand grip).
//!
//! Scores kernels are reused, not re-declared:
//! [`crate::scores::attachment_path`] (sidecar path),
//! [`crate::scores::grip_key`] (cache key) and
//! [`crate::scores::OPACITY_DEFAULT`] (inherited opacity default).
//! Attachment definitions come from the content seams
//! (`read_model_attachment` for the `.attachment.json` sidecar,
//! `q2_weapon_attachment_unified` for the built-in Q2 table) and
//! the hand registration from `Q3_WEAPON_HAND_GRIP`.
//!
//! Grip preparation (`createModelGrip` in
//! `render/scene/models/grip.ts`) is ported live below over the
//! contracts [`SceneEntity`]: joint grips sample
//! `modelAttachmentTag` (MD3 tag lerp / MD5 joint pose, via the
//! `quake-formats` tag and quaternion kernels), mesh grips trim
//! the MD2 source to the declared vertex triple and interpolate
//! it with `interpolateSceneMd2` after `repairFrames`
//! (`render/scene/models/prepare.ts`). Triangle/relative-grip
//! composition reuses the `quake-content` grip kernels
//! (`mesh_relative_grip`, `apply_mesh_grip`, `apply_joint_grip`).
//! [`NativeHeldAssets::create_grip`] defaults to this port and
//! stays overridable so a render-backed grip can be substituted.
//!
//! Divergences: the TS cache holds `Promise`s and `attachment` is
//! `async`; the Rust layer is synchronous and caches the settled
//! `Result` (a failed grip preparation re-raises on every later
//! lookup, like a cached rejected promise). The grip value keeps
//! the TS shape `(entity) => ModelTransform | null` (plus `Err`
//! for the TS throws). The TS MD2 `PoseLru` memo is not kept:
//! interpolation is a pure function of the sampled frame pair,
//! so results are identical, only recomputed. Transform
//! composition is ported here over the contracts
//! [`ModelTransform`], mirroring
//! `render/scene/models/transform.ts` and `attachment.ts`.

use std::collections::HashMap;
use std::rc::Rc;

use quake_content::model_attachment::{
    read_model_attachment, ModelAttachment, ModelGrip as ContentModelGrip,
};
use quake_content::q2_attachments::{apply_joint_grip, apply_mesh_grip, mesh_relative_grip};
use quake_content::q2_weapon_attachments::{
    q2_weapon_attachment_unified, AttachmentAnchor, GripTransform, UnifiedAttachment,
};
use quake_content::q3_held_weapons::{HandGrip, Q3_WEAPON_HAND_GRIP};
use quake_contracts::math::{Axis, Vec3, Vec4};
use quake_contracts::scene::{
    DecodedModel, Md5Model, Md5SkinSelection, ModelPose, ModelTag, ModelTransform, ModelVertex,
    Q2AliasModel, SceneEntity, SceneFlagsKind, SkeletonJointPose, SpriteModel,
};
use quake_core::math::{cross3, dot3, length3, scale3, sub3, vec3};
use quake_formats::md3::{interpolate_md3_tags, Md3Tag};
use quake_formats::md3_scene::joint_attachment_tag;
use quake_formats::quaternion::{slerp_quaternion, Vec3f64, Vec4f64};

use crate::app_settings_io::{ModelDistance, ModelReplacementPolicy};
use crate::scores::{attachment_path, grip_key, OPACITY_DEFAULT};

/// Error when the selected replacement has no prepared grip
/// (`Native attachment replacement changed after preparation`).
pub const NATIVE_ATTACHMENT_CHANGED_MESSAGE: &str =
    "Native attachment replacement changed after preparation";

/// Held-entity resolution purpose (`"view" | "shadow"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldPurpose {
    View,
    Shadow,
}

impl HeldPurpose {
    /// TS purpose string.
    pub fn name(self) -> &'static str {
        match self {
            HeldPurpose::View => "view",
            HeldPurpose::Shadow => "shadow",
        }
    }
}

/// Alias model kinds that may carry a replacement
/// (`"q1-mdl" | "q2-md2"` in `replacements.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldAliasKind {
    Q1Mdl,
    Q2Md2,
}

/// Alias kind of a decoded model, `None` for non-alias models.
pub fn held_alias_kind(model: &DecodedModel) -> Option<HeldAliasKind> {
    match model {
        DecodedModel::Q1Alias { .. } => Some(HeldAliasKind::Q1Mdl),
        DecodedModel::Q2Alias { .. } => Some(HeldAliasKind::Q2Md2),
        _ => None,
    }
}

/// Attachment anchor (`ModelAttachmentDefinition` kind union).
#[derive(Clone, Debug, PartialEq)]
pub enum HeldAttachmentKind {
    Joint {
        name: String,
    },
    Mesh {
        reference_frame: i32,
        vertices: [i32; 3],
    },
}

/// Attachment definition (`ModelAttachmentDefinition` in
/// `contracts/model-attachment.ts`): source digest, model-space
/// grip transform, and joint/mesh anchor.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldAttachmentDefinition {
    pub digest: String,
    pub grip: ModelTransform,
    pub kind: HeldAttachmentKind,
}

/// Content grip (sidecar `readModelAttachment` output) as a
/// contracts transform.
pub fn model_transform_from_content_grip(grip: &ContentModelGrip) -> ModelTransform {
    ModelTransform {
        origin: grip.origin,
        axis: Axis {
            forward: grip.axis[0],
            left: grip.axis[1],
            up: grip.axis[2],
        },
        scale: grip.scale,
    }
}

/// Q2 table grip (`f64` carriers, scale always 1) as a contracts
/// transform; the narrowing matches the TS `fround` storage.
pub fn model_transform_from_grip_transform(grip: &GripTransform) -> ModelTransform {
    let narrow = |value: [f64; 3]| vec3(value[0] as f32, value[1] as f32, value[2] as f32);
    ModelTransform {
        origin: narrow(grip.origin),
        axis: Axis {
            forward: narrow(grip.axis[0]),
            left: narrow(grip.axis[1]),
            up: narrow(grip.axis[2]),
        },
        scale: vec3(1.0, 1.0, 1.0),
    }
}

/// Q3 hand grip (`HandGrip` carriers) as a contracts transform.
pub fn model_transform_from_hand_grip(grip: &HandGrip) -> ModelTransform {
    let narrow = |value: [f64; 3]| vec3(value[0] as f32, value[1] as f32, value[2] as f32);
    ModelTransform {
        origin: narrow(grip.origin),
        axis: Axis {
            forward: narrow(grip.axis[0]),
            left: narrow(grip.axis[1]),
            up: narrow(grip.axis[2]),
        },
        scale: narrow(grip.scale),
    }
}

/// `Q3_WEAPON_HAND_GRIP` in contracts transform form: Q3's native
/// guns share this authored tag registration across player models.
pub fn q3_weapon_hand_grip() -> ModelTransform {
    model_transform_from_hand_grip(&Q3_WEAPON_HAND_GRIP)
}

/// Sidecar definition (`readModelAttachment` output) normalized to
/// [`HeldAttachmentDefinition`].
pub fn definition_from_sidecar(attachment: &ModelAttachment) -> HeldAttachmentDefinition {
    match attachment {
        ModelAttachment::Joint { digest, grip, name } => HeldAttachmentDefinition {
            digest: digest.clone(),
            grip: model_transform_from_content_grip(grip),
            kind: HeldAttachmentKind::Joint { name: name.clone() },
        },
        ModelAttachment::Mesh {
            digest,
            grip,
            reference_frame,
            vertices,
        } => HeldAttachmentDefinition {
            digest: digest.clone(),
            grip: model_transform_from_content_grip(grip),
            kind: HeldAttachmentKind::Mesh {
                reference_frame: *reference_frame,
                vertices: *vertices,
            },
        },
    }
}

/// Built-in Q2 definition (`q2WeaponAttachment` output) normalized
/// to [`HeldAttachmentDefinition`].
pub fn definition_from_q2_attachment(attachment: &UnifiedAttachment) -> HeldAttachmentDefinition {
    HeldAttachmentDefinition {
        digest: attachment.digest.to_string(),
        grip: model_transform_from_grip_transform(&attachment.grip),
        kind: match &attachment.anchor {
            AttachmentAnchor::Joint { joint_name } => HeldAttachmentKind::Joint {
                name: (*joint_name).to_string(),
            },
            AttachmentAnchor::Mesh {
                reference_frame,
                vertices,
            } => HeldAttachmentKind::Mesh {
                reference_frame: *reference_frame as i32,
                vertices: [vertices[0] as i32, vertices[1] as i32, vertices[2] as i32],
            },
        },
    }
}

// ---------------------------------------------------------------------------
// Transform composition (`render/scene/models/transform.ts` +
// `attachment.ts`, over the contracts transform).
// ---------------------------------------------------------------------------

/// `modelWorldDirection`: transform a direction (scale, then axes).
pub fn model_world_direction(transform: &ModelTransform, value: Vec3) -> Vec3 {
    let x = value.x * transform.scale.x;
    let y = value.y * transform.scale.y;
    let z = value.z * transform.scale.z;
    vec3(
        (transform.axis.forward.x * x + transform.axis.left.x * y) + transform.axis.up.x * z,
        (transform.axis.forward.y * x + transform.axis.left.y * y) + transform.axis.up.y * z,
        (transform.axis.forward.z * x + transform.axis.left.z * y) + transform.axis.up.z * z,
    )
}

/// `modelWorldPoint`: transform a point (origin plus direction).
pub fn model_world_point(transform: &ModelTransform, value: Vec3) -> Vec3 {
    let direction = model_world_direction(transform, value);
    vec3(
        transform.origin.x + direction.x,
        transform.origin.y + direction.y,
        transform.origin.z + direction.z,
    )
}

/// `modelLocalDelta`: inverse-transform a delta; singular
/// transforms are an error. Quotients are computed in `f64` like
/// the TS object-literal return, then stored as `f32`.
pub fn model_local_delta(transform: &ModelTransform, value: Vec3) -> Result<Vec3, String> {
    let a = scale3(transform.axis.forward, transform.scale.x);
    let b = scale3(transform.axis.left, transform.scale.y);
    let c = scale3(transform.axis.up, transform.scale.z);
    let bc = cross3(b, c);
    let ca = cross3(c, a);
    let ab = cross3(a, b);
    let determinant = f64::from(dot3(a, bc));
    if determinant == 0.0 {
        return Err("Model transform is singular".to_string());
    }
    Ok(vec3(
        (f64::from(dot3(value, bc)) / determinant) as f32,
        (f64::from(dot3(value, ca)) / determinant) as f32,
        (f64::from(dot3(value, ab)) / determinant) as f32,
    ))
}

/// `composeModelTransform`: compose complete linear transforms
/// into axis columns; this also retains shear.
pub fn compose_model_transform(parent: &ModelTransform, child: &ModelTransform) -> ModelTransform {
    ModelTransform {
        origin: model_world_point(parent, child.origin),
        axis: Axis {
            forward: model_world_direction(parent, scale3(child.axis.forward, child.scale.x)),
            left: model_world_direction(parent, scale3(child.axis.left, child.scale.y)),
            up: model_world_direction(parent, scale3(child.axis.up, child.scale.z)),
        },
        scale: vec3(1.0, 1.0, 1.0),
    }
}

/// `alignModelAttachment`: register a model-space grip against a
/// destination socket without changing its size.
pub fn align_model_attachment(
    source: &ModelTransform,
    destination: &ModelTransform,
) -> Result<ModelTransform, String> {
    let inverse = ModelTransform {
        origin: model_local_delta(source, scale3(source.origin, -1.0))?,
        axis: Axis {
            forward: model_local_delta(source, vec3(1.0, 0.0, 0.0))?,
            left: model_local_delta(source, vec3(0.0, 1.0, 0.0))?,
            up: model_local_delta(source, vec3(0.0, 0.0, 1.0))?,
        },
        scale: vec3(1.0, 1.0, 1.0),
    };
    Ok(compose_model_transform(destination, &inverse))
}

// ---------------------------------------------------------------------------
// Replacement selection (`render/scene/models/replacements.ts`, over
// the contracts scene entity).
// ---------------------------------------------------------------------------

/// `replacementEntity`: the entity re-pointed at its MD5
/// replacement resource/model, or `None` when the model is not an
/// alias model or carries no replacement.
pub fn replacement_entity(entity: &SceneEntity) -> Option<SceneEntity> {
    let replacement = match &entity.model {
        DecodedModel::Q1Alias { replacement, .. } | DecodedModel::Q2Alias { replacement, .. } => {
            replacement.as_ref()?
        }
        _ => return None,
    };
    let mut replaced = entity.clone();
    replaced.resource = replacement.resource.clone();
    replaced.model = DecodedModel::Md5(replacement.model.clone());
    Some(replaced)
}

/// `selectModelEntity`: Q2 shadows use the loaded skeleton
/// independently of the eye-distance LOD (`purpose` gate).
pub fn select_model_entity(
    entity: &SceneEntity,
    camera: Vec3,
    policy: &ModelReplacementPolicy,
    purpose: HeldPurpose,
) -> SceneEntity {
    let Some(alias) = held_alias_kind(&entity.model) else {
        return entity.clone();
    };
    let enabled = match alias {
        HeldAliasKind::Q1Mdl => policy.q1_enhanced,
        HeldAliasKind::Q2Md2 => policy.q2_load && policy.q2_use,
    };
    if !enabled {
        return entity.clone();
    }
    let distance = match &policy.distance {
        ModelDistance::Value(value) => *value,
        ModelDistance::Source => match alias {
            HeldAliasKind::Q2Md2 => policy.q2_distance,
            HeldAliasKind::Q1Mdl => 0.0,
        },
    };
    if purpose == HeldPurpose::View
        && distance > 0.0
        && f64::from(length3(sub3(entity.transform.origin, camera))) > distance
    {
        return entity.clone();
    }
    replacement_entity(entity).unwrap_or_else(|| entity.clone())
}

/// Carrier inheritance (`inherit` in `attachment`): the held tree
/// takes the carrier's flags, opacity (defaulting to
/// [`OPACITY_DEFAULT`]), lighting origin and shadow plane,
/// recursively through attachments.
pub fn inherit_held_entity(carrier: &SceneEntity, entity: &SceneEntity) -> SceneEntity {
    let mut inherited = entity.clone();
    inherited.flags = carrier.flags;
    inherited.opacity = Some(carrier.opacity.unwrap_or(OPACITY_DEFAULT));
    inherited.lighting_origin = carrier.lighting_origin;
    inherited.shadow_plane = carrier.shadow_plane;
    inherited.attachments = entity
        .attachments
        .iter()
        .map(|attachment| {
            let mut nested = attachment.clone();
            nested.entity = Box::new(inherit_held_entity(carrier, &attachment.entity));
            nested
        })
        .collect();
    inherited
}

// ---------------------------------------------------------------------------
// Grip preparation (`render/scene/models/grip.ts` over the pose
// helpers in `prepare.ts` / `transform.ts`, contracts entities).
// ---------------------------------------------------------------------------

/// `at` in `transform.ts`: checked indexing; a missing entry
/// (including a negative TS number index) is an error.
fn at<'a, T>(values: &'a [T], index: i32, label: &str) -> Result<&'a T, String> {
    if index < 0 {
        return Err(format!("Missing {label} {index}"));
    }
    values
        .get(index as usize)
        .ok_or_else(|| format!("Missing {label} {index}"))
}

/// Repaired frame selection (`repairFrames` result in
/// `prepare.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RepairedFrames {
    pub frame: i32,
    pub previous_frame: i32,
    pub back_lerp: f64,
    pub fallback: bool,
}

/// `countFrames`: brush models count as one frame, every other
/// decoded model counts its frame list.
fn count_frames(model: &DecodedModel) -> i32 {
    match model {
        DecodedModel::BrushModel { .. } => 1,
        DecodedModel::Q1Alias { model, .. } => model.frames.len() as i32,
        DecodedModel::Q2Alias { model, .. } => model.frames.len() as i32,
        DecodedModel::Sprite(SpriteModel::Q1(model)) => model.frames.len() as i32,
        DecodedModel::Sprite(SpriteModel::Q2(model)) => model.frames.len() as i32,
        DecodedModel::Q3Mesh(model) => model.frames.len() as i32,
        DecodedModel::Md4(model) => model.frames.len() as i32,
        DecodedModel::Md5(model) => model.frames.len() as i32,
    }
}

/// `repairFrames` in `prepare.ts`: validate the frame pose and
/// repair out-of-range selections per family/model. Skeleton
/// poses report frame zero; the Q2 `128` flag keeps the pose
/// verbatim; Q2 MD5 replacements clamp to the source frame count.
pub fn repair_frames(entity: &SceneEntity) -> Result<RepairedFrames, String> {
    let (mut frame, mut previous_frame, mut back_lerp) = match &entity.pose {
        ModelPose::Skeleton { .. } => {
            return Ok(RepairedFrames {
                frame: 0,
                previous_frame: 0,
                back_lerp: 0.0,
                fallback: false,
            });
        }
        ModelPose::Frame {
            frame,
            previous_frame,
            back_lerp,
        } => (*frame, *previous_frame, *back_lerp),
    };
    // The TS integer checks are vacuous for the contracts `i32`
    // frame fields; only the back-lerp finiteness check remains.
    if !back_lerp.is_finite() {
        return Err("Invalid scene model pose".to_string());
    }
    if entity.flags.kind == SceneFlagsKind::Q2 && entity.flags.bits & 128 != 0 {
        return Ok(RepairedFrames {
            frame,
            previous_frame,
            back_lerp,
            fallback: false,
        });
    }
    if let DecodedModel::Md5(model) = &entity.model {
        if let Md5SkinSelection::Q2Md2Replacement {
            source_frame_count, ..
        } = &model.skin_selection
        {
            let count = *source_frame_count;
            let fallback =
                frame < 0 || frame >= count || previous_frame < 0 || previous_frame >= count;
            if fallback {
                frame = 0;
                previous_frame = 0;
            }
            return Ok(RepairedFrames {
                frame,
                previous_frame,
                back_lerp: if frame == previous_frame {
                    0.0
                } else {
                    back_lerp
                },
                fallback,
            });
        }
    }
    let count = count_frames(&entity.model);
    if count == 0 {
        return Err("Scene model has no animation frames".to_string());
    }
    let modulo = matches!(entity.model, DecodedModel::Sprite(SpriteModel::Q2(_)))
        || matches!(
            &entity.model,
            DecodedModel::Md5(model)
                if !matches!(model.skin_selection, Md5SkinSelection::Q1MdlReplacement { .. })
        )
        || (entity.flags.kind == SceneFlagsKind::Q3 && entity.flags.bits & 512 != 0);
    if modulo {
        // TS `%` on integers truncates toward zero, like Rust.
        frame %= count;
        previous_frame %= count;
    }
    let bad_frame = frame < 0 || frame >= count;
    let bad_old = previous_frame < 0 || previous_frame >= count;
    let is_q2_md2 = matches!(entity.model, DecodedModel::Q2Alias { .. });
    if (entity.flags.kind == SceneFlagsKind::Q3 || is_q2_md2) && (bad_frame || bad_old) {
        frame = 0;
        previous_frame = 0;
    } else {
        if bad_frame {
            frame = 0;
        }
        if bad_old {
            previous_frame = 0;
        }
    }
    if frame == previous_frame && !is_q2_md2 {
        back_lerp = 0.0;
    }
    Ok(RepairedFrames {
        frame,
        previous_frame,
        back_lerp,
        fallback: bad_frame || bad_old,
    })
}

/// `interpolateSceneMd2` in `prepare.ts`: Q2 stores scaled
/// packed coordinates after interpolating translation and
/// origin. `move` and the packed products stay in `f64` like the
/// TS numbers; only the final positions narrow to `f32` (the TS
/// `fround`). The TS `PoseLru` memo is dropped (pure function).
pub fn interpolate_scene_md2(
    model: &Q2AliasModel,
    entity: &SceneEntity,
    frame: i32,
    old_frame: i32,
    back_lerp: f64,
    shell: bool,
) -> Result<Vec<ModelVertex>, String> {
    let current = at(&model.frames, frame, "MD2 frame")?;
    let old = at(&model.frames, old_frame, "MD2 old frame")?;
    let delta = model_local_delta(
        &entity.transform,
        sub3(entity.previous_origin, entity.transform.origin),
    )?;
    let front = 1.0 - back_lerp;
    let move_x = back_lerp * (f64::from(delta.x) + f64::from(old.translation.x))
        + front * f64::from(current.translation.x);
    let move_y = back_lerp * (f64::from(delta.y) + f64::from(old.translation.y))
        + front * f64::from(current.translation.y);
    let move_z = back_lerp * (f64::from(delta.z) + f64::from(old.translation.z))
        + front * f64::from(current.translation.z);
    let compressed = &current.compressed_vertices;
    let previous_compressed = &old.compressed_vertices;
    let normals = &current.vertices;
    if previous_compressed.len() != compressed.len() || normals.len() != compressed.len() {
        return Err("MD2 frame vertex counts differ".to_string());
    }
    let back_x = back_lerp * f64::from(old.scale.x);
    let back_y = back_lerp * f64::from(old.scale.y);
    let back_z = back_lerp * f64::from(old.scale.z);
    let front_x = front * f64::from(current.scale.x);
    let front_y = front * f64::from(current.scale.y);
    let front_z = front * f64::from(current.scale.z);
    let mut result = Vec::with_capacity(compressed.len());
    for index in 0..compressed.len() {
        let vertex = compressed
            .get(index)
            .ok_or_else(|| format!("Missing MD2 vertex {index}"))?;
        let previous = previous_compressed
            .get(index)
            .ok_or_else(|| format!("Missing MD2 vertex {index}"))?;
        let normal = normals
            .get(index)
            .map(|vertex| vertex.normal)
            .ok_or_else(|| format!("Missing MD2 vertex {index}"))?;
        result.push(ModelVertex {
            normal,
            position: vec3(
                (move_x
                    + previous.position[0] * back_x
                    + vertex.position[0] * front_x
                    + if shell {
                        f64::from(normal.x) * 4.0
                    } else {
                        0.0
                    }) as f32,
                (move_y
                    + previous.position[1] * back_y
                    + vertex.position[1] * front_y
                    + if shell {
                        f64::from(normal.y) * 4.0
                    } else {
                        0.0
                    }) as f32,
                (move_z
                    + previous.position[2] * back_z
                    + vertex.position[2] * front_z
                    + if shell {
                        f64::from(normal.z) * 4.0
                    } else {
                        0.0
                    }) as f32,
            ),
        });
    }
    Ok(result)
}

/// `sampleMd5Pose` in `formats/q3-model/md5.ts` over the
/// contracts MD5 model: positions lerp toward the previous
/// frame by `back_lerp`, orientations slerp the same way, and
/// the current frame's joint scale is kept.
pub fn sample_md5_pose(
    model: &Md5Model,
    frame: i32,
    previous_frame: i32,
    back_lerp: f64,
) -> Result<Vec<SkeletonJointPose>, String> {
    if frame < 0 || previous_frame < 0 || !back_lerp.is_finite() {
        return Err("Invalid MD5 frame selection".to_string());
    }
    if model.frames.is_empty() {
        // TS `frame % 0` is `NaN`, which `at` reports verbatim.
        return Err("Missing MD5 frame NaN".to_string());
    }
    let count = model.frames.len() as i32;
    let current = &at(&model.frames, frame % count, "MD5 frame")?.joints;
    if back_lerp == 0.0 || frame == previous_frame {
        return Ok(current.clone());
    }
    let previous = &at(&model.frames, previous_frame % count, "MD5 previous frame")?.joints;
    current
        .iter()
        .enumerate()
        .map(|(index, joint)| {
            let old = at(previous, index as i32, "previous joint")?;
            let widened = |value: Vec4| Vec4f64 {
                x: f64::from(value.x),
                y: f64::from(value.y),
                z: f64::from(value.z),
                w: f64::from(value.w),
            };
            let orientation = slerp_quaternion(
                &widened(old.orientation),
                &widened(joint.orientation),
                back_lerp,
            );
            Ok(SkeletonJointPose {
                position: vec3(
                    (f64::from(old.position.x) * back_lerp
                        + f64::from(joint.position.x) * (1.0 - back_lerp))
                        as f32,
                    (f64::from(old.position.y) * back_lerp
                        + f64::from(joint.position.y) * (1.0 - back_lerp))
                        as f32,
                    (f64::from(old.position.z) * back_lerp
                        + f64::from(joint.position.z) * (1.0 - back_lerp))
                        as f32,
                ),
                orientation: Vec4 {
                    x: orientation.x as f32,
                    y: orientation.y as f32,
                    z: orientation.z as f32,
                    w: orientation.w as f32,
                },
                scale: joint.scale,
            })
        })
        .collect()
}

/// `ModelTag & { scale }` returned by `modelAttachmentTag` in
/// `transform.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldModelTag {
    pub name: String,
    pub origin: Vec3,
    pub axis: Axis,
    pub scale: f64,
}

/// `interpolateMd3Tags` (`R_LerpTag` arithmetic) over contracts
/// tags, via the `quake-formats` MD3 kernel.
pub fn interpolate_held_md3_tags(
    start: &ModelTag,
    end: &ModelTag,
    name: &str,
    fraction: f64,
) -> Result<ModelTag, String> {
    let staged = |tag: &ModelTag| Md3Tag {
        name: tag.name.clone(),
        origin: tag.origin,
        axes: tag.axis.clone(),
    };
    let tag = interpolate_md3_tags(&staged(start), &staged(end), name, fraction)?;
    Ok(ModelTag {
        name: tag.name,
        origin: tag.origin,
        axis: tag.axes,
    })
}

/// `modelAttachmentTag` in `transform.ts`: only named tags or
/// joints present in the decoded source can attach another
/// model. MD3 frame poses lerp the previous/current tag by
/// `1 - backLerp` at unit scale; MD5 poses (skeleton joints
/// verbatim, frame poses sampled) rotate the joint orientation
/// into axes at the joint's scale. Anything else: `None`.
pub fn model_attachment_tag(
    entity: &SceneEntity,
    name: &str,
) -> Result<Option<HeldModelTag>, String> {
    match (&entity.model, &entity.pose) {
        (
            DecodedModel::Q3Mesh(model),
            ModelPose::Frame {
                frame,
                previous_frame,
                back_lerp,
            },
        ) => {
            let find = |wanted: i32| {
                if wanted < 0 || model.frames.is_empty() {
                    return None;
                }
                let index = (wanted as usize).min(model.frames.len() - 1);
                model.tags.get(index)?.iter().find(|tag| tag.name == name)
            };
            let (Some(first), Some(second)) = (find(*previous_frame), find(*frame)) else {
                return Ok(None);
            };
            let tag = interpolate_held_md3_tags(first, second, name, 1.0 - back_lerp)?;
            Ok(Some(HeldModelTag {
                name: name.to_string(),
                origin: tag.origin,
                axis: tag.axis,
                scale: 1.0,
            }))
        }
        (DecodedModel::Md5(model), pose) => {
            let Some(index) = model.joints.iter().position(|joint| joint.name == name) else {
                return Ok(None);
            };
            let joints: Vec<(Vec3f64, Vec4f64, f64)> = match pose {
                ModelPose::Skeleton { joints } => joints
                    .iter()
                    .map(|joint| {
                        (
                            Vec3f64 {
                                x: joint.position.x,
                                y: joint.position.y,
                                z: joint.position.z,
                            },
                            Vec4f64 {
                                x: joint.orientation.x,
                                y: joint.orientation.y,
                                z: joint.orientation.z,
                                w: joint.orientation.w,
                            },
                            joint.scale,
                        )
                    })
                    .collect(),
                ModelPose::Frame {
                    frame,
                    previous_frame,
                    back_lerp,
                } => sample_md5_pose(model, *frame, *previous_frame, *back_lerp)?
                    .iter()
                    .map(|joint| {
                        (
                            Vec3f64 {
                                x: f64::from(joint.position.x),
                                y: f64::from(joint.position.y),
                                z: f64::from(joint.position.z),
                            },
                            Vec4f64 {
                                x: f64::from(joint.orientation.x),
                                y: f64::from(joint.orientation.y),
                                z: f64::from(joint.orientation.z),
                                w: f64::from(joint.orientation.w),
                            },
                            joint.scale,
                        )
                    })
                    .collect(),
            };
            let Some((position, orientation, scale)) = joints.get(index) else {
                return Ok(None);
            };
            let tag = joint_attachment_tag(name, *orientation, *position, *scale);
            let narrow = |value: Vec3f64| vec3(value.x as f32, value.y as f32, value.z as f32);
            Ok(Some(HeldModelTag {
                name: tag.name,
                origin: narrow(tag.origin),
                axis: Axis {
                    forward: narrow(tag.axis[0]),
                    left: narrow(tag.axis[1]),
                    up: narrow(tag.axis[2]),
                },
                scale: tag.scale,
            }))
        }
        _ => Ok(None),
    }
}

/// `createModelGrip` in `render/scene/models/grip.ts`:
/// qualified source geometry supplies the animated socket; no
/// destination weapon pose is simulated. The reference digest
/// must match the definition. Joint grips sample the named tag
/// per entity (frame poses are repaired first); mesh grips
/// require the declared MD2 source, trim every frame to the
/// declared vertex triple, and register the reference-frame
/// triangle against identity once, here.
pub fn create_model_grip(
    reference: &SceneEntity,
    definition: &HeldAttachmentDefinition,
) -> Result<HeldGrip, String> {
    if reference.resource.digest != definition.digest {
        return Err("Model attachment digest differs from its source bytes".to_string());
    }
    match &definition.kind {
        HeldAttachmentKind::Joint { name } => {
            let reference_id = reference.resource.id.clone();
            let name = name.clone();
            let grip = definition.grip.clone();
            Ok(Rc::new(move |entity: &SceneEntity| {
                if entity.resource.id != reference_id {
                    return Err("Model attachment source changed".to_string());
                }
                let mut posed = entity.clone();
                if matches!(entity.pose, ModelPose::Frame { .. }) {
                    let repaired = repair_frames(entity)?;
                    posed.pose = ModelPose::Frame {
                        frame: repaired.frame,
                        previous_frame: repaired.previous_frame,
                        back_lerp: repaired.back_lerp,
                    };
                }
                let tag = model_attachment_tag(&posed, &name)?
                    .ok_or_else(|| format!("Source model has no attachment {name}"))?;
                Ok(Some(apply_joint_grip(
                    tag.origin,
                    &tag.axis,
                    tag.scale as f32,
                    &grip,
                )))
            }))
        }
        HeldAttachmentKind::Mesh {
            reference_frame,
            vertices,
        } => {
            let DecodedModel::Q2Alias { model: source, .. } = &reference.model else {
                return Err("Mesh attachment requires its declared MD2 source".to_string());
            };
            let mut trimmed = source.clone();
            for frame in &mut trimmed.frames {
                frame.vertices = vertices
                    .iter()
                    .map(|index| at(&frame.vertices.clone(), *index, "attachment vertex").cloned())
                    .collect::<Result<_, _>>()?;
                frame.compressed_vertices = vertices
                    .iter()
                    .map(|index| {
                        at(
                            &frame.compressed_vertices.clone(),
                            *index,
                            "attachment packed vertex",
                        )
                        .cloned()
                    })
                    .collect::<Result<_, _>>()?;
            }
            let positions = &at(
                &trimmed.frames,
                *reference_frame,
                "attachment reference frame",
            )?
            .vertices;
            let relative = mesh_relative_grip(
                [
                    at(positions, 0, "attachment vertex")?.position,
                    at(positions, 1, "attachment vertex")?.position,
                    at(positions, 2, "attachment vertex")?.position,
                ],
                &definition.grip,
            )?;
            let reference_id = reference.resource.id.clone();
            Ok(Rc::new(move |entity: &SceneEntity| {
                if entity.resource.id != reference_id
                    || !matches!(entity.pose, ModelPose::Frame { .. })
                {
                    return Err("Mesh attachment lost its original source pose".to_string());
                }
                let repaired = repair_frames(entity)?;
                let vertices = interpolate_scene_md2(
                    &trimmed,
                    entity,
                    repaired.frame,
                    repaired.previous_frame,
                    repaired.back_lerp,
                    false,
                )?;
                Ok(apply_mesh_grip(
                    [
                        at(&vertices, 0, "attachment vertex")?.position,
                        at(&vertices, 1, "attachment vertex")?.position,
                        at(&vertices, 2, "attachment vertex")?.position,
                    ],
                    &relative,
                ))
            }))
        }
    }
}

// ---------------------------------------------------------------------------
// Live class (`NativeHeldWeapons`).
// ---------------------------------------------------------------------------

/// Prepared grip (`Grip` in TS): samples the carrier's hand
/// transform for one posed entity; `Ok(None)` is the TS `null`
/// (degenerate socket at evaluation time).
pub type HeldGrip = Rc<dyn Fn(&SceneEntity) -> Result<Option<ModelTransform>, String>>;

/// Asset seam (`NativeHeldAssets` in TS): the replacement policy
/// and the per-content mount opener. Grip preparation defaults
/// to the live [`create_model_grip`] port; implementers may
/// override it to substitute a render-backed grip.
pub trait NativeHeldAssets {
    /// Replacement policy (`modelPolicy`).
    fn model_policy(&self) -> ModelReplacementPolicy;
    /// Open `path` in `content`'s mounts (`provider(content)`
    /// then `mounts.open`); `None` when absent (TS `null` file).
    fn open(&self, content: &str, path: &str) -> Option<Vec<u8>>;
    /// Prepare a grip for `reference` from `definition`
    /// (`createModelGrip`).
    fn create_grip(
        &self,
        reference: &SceneEntity,
        definition: &HeldAttachmentDefinition,
    ) -> Result<HeldGrip, String> {
        create_model_grip(reference, definition)
    }
}

/// `NativeHeldWeapons`: grip cache plus attachment preparation
/// over the asset seam.
pub struct NativeHeldWeapons<A: NativeHeldAssets> {
    assets: A,
    grips: HashMap<String, Result<Option<HeldGrip>, String>>,
}

impl<A: NativeHeldAssets> NativeHeldWeapons<A> {
    /// Construct with an empty grip cache.
    pub fn new(assets: A) -> Self {
        Self {
            assets,
            grips: HashMap::new(),
        }
    }

    /// Borrow the asset seam.
    pub fn assets(&self) -> &A {
        &self.assets
    }

    /// Cached grip preparations (settled results, failures kept).
    pub fn grip_cache_len(&self) -> usize {
        self.grips.len()
    }

    /// Cached grip preparation (`grip` in TS): keyed by
    /// `{content}/{resource-id}`; the sidecar wins when present
    /// (its parse errors propagate), otherwise the built-in Q2
    /// table by digest, otherwise no grip.
    fn grip(&mut self, content: &str, entity: &SceneEntity) -> Result<Option<HeldGrip>, String> {
        let key = grip_key(content, &entity.resource.id);
        if let Some(existing) = self.grips.get(&key) {
            return existing.clone();
        }
        let prepared = self.prepare_grip(content, entity);
        self.grips.insert(key, prepared.clone());
        prepared
    }

    fn prepare_grip(
        &self,
        content: &str,
        entity: &SceneEntity,
    ) -> Result<Option<HeldGrip>, String> {
        let path = attachment_path(&entity.resource.requested_path);
        let definition = match self.assets.open(content, &path) {
            Some(bytes) => Some(definition_from_sidecar(&read_model_attachment(&bytes)?)),
            None => q2_weapon_attachment_unified(&entity.resource.digest)
                .as_ref()
                .map(definition_from_q2_attachment),
        };
        let Some(definition) = definition else {
            return Ok(None);
        };
        Ok(Some(self.assets.create_grip(entity, &definition)?))
    }

    /// Prepare the carrier's attachment (`attachment` in TS). A
    /// carrier model with no attachment definition (a third-party
    /// player model) holds no weapon: `Ok(None)`, not a fault.
    /// The replacement grip is prepared alongside the original so
    /// resolution can switch with the selected model.
    pub fn attachment(
        &mut self,
        content: &str,
        carrier: &SceneEntity,
    ) -> Result<Option<HeldAttachment>, String> {
        let Some(original) = self.grip(content, carrier)? else {
            return Ok(None);
        };
        let enhanced = match replacement_entity(carrier) {
            None => None,
            Some(replacement) => self.grip(content, &replacement)?,
        };
        Ok(Some(HeldAttachment {
            carrier: carrier.clone(),
            original,
            enhanced,
            policy: self.assets.model_policy(),
        }))
    }
}

/// Prepared carrier attachment (the `child => ResolvedHeldEntity`
/// closure returned by `attachment` in TS).
pub struct HeldAttachment {
    carrier: SceneEntity,
    original: HeldGrip,
    enhanced: Option<HeldGrip>,
    policy: ModelReplacementPolicy,
}

impl HeldAttachment {
    /// Carrier the attachment was prepared for.
    pub fn carrier(&self) -> &SceneEntity {
        &self.carrier
    }

    /// Whether a replacement grip was prepared (the carrier has a
    /// replacement with its own attachment definition).
    pub fn has_enhanced_grip(&self) -> bool {
        self.enhanced.is_some()
    }

    /// Bind one held child (TS returned closure applied to
    /// `child`): carrier facts are inherited once, here.
    pub fn bind(&self, child: &SceneEntity) -> ResolvedHeldEntity {
        ResolvedHeldEntity {
            carrier: self.carrier.clone(),
            held: inherit_held_entity(&self.carrier, child),
            original: Rc::clone(&self.original),
            enhanced: self.enhanced.as_ref().map(Rc::clone),
            policy: self.policy.clone(),
        }
    }
}

/// Resolved held entity (`ResolvedHeldEntity` in TS): callable
/// per camera/purpose via [`ResolvedHeldEntity::resolve`].
pub struct ResolvedHeldEntity {
    carrier: SceneEntity,
    held: SceneEntity,
    original: HeldGrip,
    enhanced: Option<HeldGrip>,
    policy: ModelReplacementPolicy,
}

impl ResolvedHeldEntity {
    /// Held entity with carrier facts inherited (pre-resolution).
    pub fn held(&self) -> &SceneEntity {
        &self.held
    }

    /// Resolve for `camera`/`purpose` (the TS call): select the
    /// carrier model, sample its grip, and compose
    /// `align(hand-grip, hand) * held`. `Ok(None)` when the
    /// sampled grip is degenerate; selecting a replacement whose
    /// grip was not prepared is an error.
    pub fn resolve(
        &self,
        camera: Vec3,
        purpose: HeldPurpose,
    ) -> Result<Option<SceneEntity>, String> {
        let selected = select_model_entity(&self.carrier, camera, &self.policy, purpose);
        let sample = if selected.resource.id == self.carrier.resource.id {
            Some(&self.original)
        } else {
            self.enhanced.as_ref()
        };
        let Some(sample) = sample else {
            return Err(NATIVE_ATTACHMENT_CHANGED_MESSAGE.to_string());
        };
        let Some(grip) = sample(&selected)? else {
            return Ok(None);
        };
        let hand = compose_model_transform(&selected.transform, &grip);
        let aligned = align_model_attachment(&q3_weapon_hand_grip(), &hand)?;
        let transform = compose_model_transform(&aligned, &self.held.transform);
        let mut resolved = self.held.clone();
        resolved.previous_origin = transform.origin;
        resolved.transform = transform;
        Ok(Some(resolved))
    }
}
