// SPDX-License-Identifier: GPL-2.0-or-later
//! Model grip sockets.
//!
//! Port of `src/render/scene/models/grip.ts` and `modelAttachmentTag` in
//! `src/render/scene/models/transform.ts`. The grip closure is staged as
//! an owned `ModelGrip` value with an `apply` step (same behavior).

use crate::models_attachment::align_model_attachment;
use crate::models_pose::{
    interpolate_scene_md2, repair_frames, DecodedModelLite, EntityFlags, Md5SkinKind, ScenePose,
    StagedEntity,
};
use crate::transform::{at, compose_model_transform, ModelTransform};
use quake_contracts::math::{Axis, Vec3};
use quake_core::math::{cross3, length3, scale3, sub3};
use quake_formats::md2::Q2AliasModel;
use quake_formats::md3::{DecodedMd3Model, Md3Tag};
use quake_formats::md3_scene::joint_attachment_tag;
use quake_formats::md5::{sample_md5_pose, DecodedMd5Model, SkeletonJointPose};
use quake_formats::quaternion::{Vec3f64, Vec4f64};

/// `ModelTag` in `contracts/scene.ts` with the `scale` that
/// `modelAttachmentTag` appends.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelAttachmentTag {
    pub name: String,
    pub origin: Vec3,
    pub axis: Axis,
    pub scale: f64,
}

/// Tag-source models staged for `modelAttachmentTag` (subset of
/// `DecodedModel` in `contracts/scene.ts`).
pub enum TagModel<'a> {
    Q3Md3(&'a DecodedMd3Model),
    Md5(&'a DecodedMd5Model),
    Other,
}

/// Pose input to `modelAttachmentTag` (subset of `ModelPose`).
pub enum TagPose<'a> {
    Frame {
        frame: i64,
        previous_frame: i64,
        back_lerp: f64,
    },
    Skeleton(&'a [SkeletonJointPose]),
}

fn md3_tag_at<'a>(model: &'a DecodedMd3Model, frame: i64, name: &str) -> Option<&'a Md3Tag> {
    if frame < 0 || model.frames.is_empty() {
        return None;
    }
    let index = (frame as usize).min(model.frames.len() - 1);
    model.tags.get(index)?.iter().find(|tag| tag.name == name)
}

/// `modelAttachmentTag` in `render/scene/models/transform.ts`.
pub fn model_attachment_tag(
    model: TagModel,
    pose: &TagPose,
    name: &str,
) -> Result<Option<ModelAttachmentTag>, String> {
    match (model, pose) {
        (
            TagModel::Q3Md3(md3),
            TagPose::Frame {
                frame,
                previous_frame,
                back_lerp,
            },
        ) => {
            let first = md3_tag_at(md3, *previous_frame, name);
            let second = md3_tag_at(md3, *frame, name);
            let (first, second) = match (first, second) {
                (Some(first), Some(second)) => (first, second),
                _ => return Ok(None),
            };
            let tag =
                quake_formats::md3::interpolate_md3_tags(first, second, name, 1.0 - back_lerp)?;
            Ok(Some(ModelAttachmentTag {
                name: tag.name,
                origin: tag.origin,
                axis: tag.axes,
                scale: 1.0,
            }))
        }
        (TagModel::Md5(md5), pose) => {
            let index = md5.mesh_joints.iter().position(|joint| joint.name == name);
            let Some(index) = index else { return Ok(None) };
            let joints: Vec<SkeletonJointPose> = match pose {
                TagPose::Skeleton(joints) => joints.to_vec(),
                TagPose::Frame {
                    frame,
                    previous_frame,
                    back_lerp,
                } => sample_md5_pose(md5, *frame, *previous_frame, *back_lerp)?,
            };
            let Some(joint) = joints.get(index) else {
                return Ok(None);
            };
            let tag = joint_attachment_tag(
                name,
                Vec4f64 {
                    x: joint.orientation.x,
                    y: joint.orientation.y,
                    z: joint.orientation.z,
                    w: joint.orientation.w,
                },
                Vec3f64 {
                    x: joint.position.x,
                    y: joint.position.y,
                    z: joint.position.z,
                },
                joint.scale,
            );
            let narrow = |v: Vec3f64| Vec3 {
                x: v.x as f32,
                y: v.y as f32,
                z: v.z as f32,
            };
            Ok(Some(ModelAttachmentTag {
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

/// `ModelAttachmentDefinition` in `contracts/model-attachment.ts`
/// (`ContentDigest` is a `sha256:` template string; compared exactly).
pub enum AttachmentKind {
    Joint {
        name: String,
    },
    Mesh {
        reference_frame: usize,
        vertices: [usize; 3],
    },
}

pub struct AttachmentDefinition {
    pub digest: String,
    pub grip: ModelTransform,
    pub kind: AttachmentKind,
}

/// Model carried by a grip reference/entity (subset of `DecodedModel`).
pub enum GripModel<'a> {
    Q2Md2(&'a Q2AliasModel),
    Q3Md3(&'a DecodedMd3Model),
    Md5(&'a DecodedMd5Model, Option<Md5SkinKind>),
    Other { frames: usize },
}

/// Entity presented to a grip (subset of `SceneEntity`).
pub struct GripEntity<'a> {
    pub resource_id: String,
    pub model: GripModel<'a>,
    pub pose: GripPose,
    pub transform: ModelTransform,
    pub previous_origin: Vec3,
    pub flags: EntityFlags,
}

/// Pose input to a grip (subset of `ModelPose`; skeleton joints are
/// needed by the joint path's tag sampling).
pub enum GripPose {
    Frame {
        frame: i64,
        previous_frame: i64,
        back_lerp: f64,
    },
    Skeleton(Vec<SkeletonJointPose>),
}

/// Staged `createModelGrip` output: the grip closure's result.
pub enum ModelGrip {
    Joint {
        reference_id: String,
        name: String,
        grip: ModelTransform,
    },
    Mesh {
        reference_id: String,
        model: Q2AliasModel,
        relative: ModelTransform,
    },
}

fn triangle(a: Vec3, b: Vec3, c: Vec3) -> Option<ModelTransform> {
    let forward = sub3(b, a);
    let normal = cross3(forward, sub3(c, a));
    let length = length3(forward);
    let area = length3(normal);
    if length == 0.0 || area == 0.0 {
        return None;
    }
    let x = scale3(forward, 1.0 / length);
    let z = scale3(normal, 1.0 / area);
    Some(ModelTransform {
        origin: a,
        axis: Axis {
            forward: x,
            left: cross3(z, x),
            up: z,
        },
        scale: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    })
}

fn identity_transform() -> ModelTransform {
    ModelTransform {
        origin: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        axis: Axis {
            forward: Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            left: Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            up: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        },
        scale: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    }
}

/// `createModelGrip` in `render/scene/models/grip.ts`.
pub fn create_model_grip(
    reference_id: &str,
    reference_digest: &str,
    model: &GripModel,
    definition: &AttachmentDefinition,
) -> Result<ModelGrip, String> {
    if reference_digest != definition.digest {
        return Err("Model attachment digest differs from its source bytes".to_string());
    }
    match &definition.kind {
        AttachmentKind::Joint { name } => Ok(ModelGrip::Joint {
            reference_id: reference_id.to_string(),
            name: name.clone(),
            grip: definition.grip.clone(),
        }),
        AttachmentKind::Mesh {
            reference_frame,
            vertices,
        } => {
            let GripModel::Q2Md2(source) = model else {
                return Err("Mesh attachment requires its declared MD2 source".to_string());
            };
            let mut mapped = (*source).clone();
            for frame in &mut mapped.frames {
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
                        .copied()
                    })
                    .collect::<Result<_, _>>()?;
            }
            let positions = &at(
                &mapped.frames,
                *reference_frame,
                "attachment reference frame",
            )?
            .vertices;
            let initial = triangle(
                at(positions, 0, "attachment vertex")?.position,
                at(positions, 1, "attachment vertex")?.position,
                at(positions, 2, "attachment vertex")?.position,
            )
            .ok_or_else(|| "Model attachment reference is degenerate".to_string())?;
            let inverse = align_model_attachment(&initial, &identity_transform())?;
            let relative = compose_model_transform(&inverse, &definition.grip);
            Ok(ModelGrip::Mesh {
                reference_id: reference_id.to_string(),
                model: mapped,
                relative,
            })
        }
    }
}

fn grip_lite(model: &GripModel) -> DecodedModelLite {
    match model {
        GripModel::Q2Md2(model) => DecodedModelLite::Q2Md2 {
            frames: model.frames.len(),
        },
        GripModel::Q3Md3(model) => DecodedModelLite::Other {
            frames: model.frames.len(),
        },
        GripModel::Md5(model, skin) => DecodedModelLite::Md5 {
            frames: model.animation.frames.len(),
            skin: (*skin).unwrap_or(Md5SkinKind::MeshShaders),
        },
        GripModel::Other { frames } => DecodedModelLite::Other { frames: *frames },
    }
}

fn tag_model<'a>(model: &'a GripModel<'a>) -> TagModel<'a> {
    match model {
        GripModel::Q2Md2(_) => TagModel::Other,
        GripModel::Q3Md3(model) => TagModel::Q3Md3(model),
        GripModel::Md5(model, _) => TagModel::Md5(model),
        GripModel::Other { .. } => TagModel::Other,
    }
}

/// Applying the staged grip closure to an entity. `Ok(None)` is the TS
/// `null` return (degenerate mesh triangle at evaluation time).
pub fn apply_model_grip(
    grip: &ModelGrip,
    entity: &GripEntity,
) -> Result<Option<ModelTransform>, String> {
    match grip {
        ModelGrip::Joint {
            reference_id,
            name,
            grip,
        } => {
            if &entity.resource_id != reference_id {
                return Err("Model attachment source changed".to_string());
            }
            let pose = match &entity.pose {
                GripPose::Frame {
                    frame,
                    previous_frame,
                    back_lerp,
                } => {
                    let repaired = repair_frames(&StagedEntity {
                        pose: ScenePose::Frame {
                            frame: *frame,
                            previous_frame: *previous_frame,
                            back_lerp: *back_lerp,
                        },
                        flags: entity.flags,
                        model: grip_lite(&entity.model),
                        transform: entity.transform.clone(),
                        previous_origin: entity.previous_origin,
                    })?;
                    TagPose::Frame {
                        frame: repaired.frame,
                        previous_frame: repaired.previous_frame,
                        back_lerp: repaired.back_lerp,
                    }
                }
                GripPose::Skeleton(joints) => TagPose::Skeleton(joints),
            };
            let tag = model_attachment_tag(tag_model(&entity.model), &pose, name)?
                .ok_or_else(|| format!("Source model has no attachment {name}"))?;
            Ok(Some(compose_model_transform(
                &ModelTransform {
                    origin: tag.origin,
                    axis: tag.axis,
                    scale: Vec3 {
                        x: tag.scale as f32,
                        y: tag.scale as f32,
                        z: tag.scale as f32,
                    },
                },
                grip,
            )))
        }
        ModelGrip::Mesh {
            reference_id,
            model,
            relative,
        } => {
            let GripPose::Frame {
                frame,
                previous_frame,
                back_lerp,
            } = &entity.pose
            else {
                return Err("Mesh attachment lost its original source pose".to_string());
            };
            if &entity.resource_id != reference_id {
                return Err("Mesh attachment lost its original source pose".to_string());
            }
            let repaired = repair_frames(&StagedEntity {
                pose: ScenePose::Frame {
                    frame: *frame,
                    previous_frame: *previous_frame,
                    back_lerp: *back_lerp,
                },
                flags: entity.flags,
                model: grip_lite(&entity.model),
                transform: entity.transform.clone(),
                previous_origin: entity.previous_origin,
            })?;
            let vertices = interpolate_scene_md2(
                model,
                &entity.transform,
                entity.previous_origin,
                repaired.frame,
                repaired.previous_frame,
                repaired.back_lerp,
                false,
            )?;
            let current = triangle(
                at(&vertices, 0, "attachment vertex")?.position,
                at(&vertices, 1, "attachment vertex")?.position,
                at(&vertices, 2, "attachment vertex")?.position,
            );
            Ok(current.map(|current| compose_model_transform(&current, relative)))
        }
    }
}

#[cfg(test)]
mod tests;
