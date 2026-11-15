// SPDX-License-Identifier: GPL-2.0-or-later
//! Scene reshape of parsed MD3 v15 data.
//! Port of `src/formats/q3-model/scene.ts`.
//!
//! The decoded scene `q3-md3` shape is wide (renderer and world bridges);
//! only the reshape exactness is ported here.

use crate::md3::{Md3Model, Md3Vertex};
use crate::quaternion::{rotate_quaternion_axis, Vec3f64, Vec4f64};

/// `Md3Frame` with `localOrigin` in `formats/q3-model/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneMd3Frame {
    pub bounds: quake_core::math::BoundsOut,
    pub origin: Vec3f64,
    pub local_origin: Vec3f64,
    pub radius: f64,
    pub name: String,
}

impl From<&crate::md3::Md3Frame> for SceneMd3Frame {
    fn from(frame: &crate::md3::Md3Frame) -> SceneMd3Frame {
        let origin = Vec3f64 {
            x: f64::from(frame.origin.x),
            y: f64::from(frame.origin.y),
            z: f64::from(frame.origin.z),
        };
        SceneMd3Frame {
            bounds: frame.bounds.clone(),
            origin,
            local_origin: origin,
            radius: frame.radius,
            name: frame.name.clone(),
        }
    }
}

/// Scene tag (name/origin/axis-order preserved from the parsed tags).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneMd3Tag {
    pub name: String,
    pub origin: Vec3f64,
    pub axis: [Vec3f64; 3],
}

/// Scene surface: names only, like the renderer-only listing.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneMd3Surface {
    pub name: String,
    pub shaders: Vec<String>,
    pub texture_coordinates: Vec<quake_core::math::Vec2Out>,
    pub indices: Vec<i64>,
    pub frames: Vec<Vec<Md3Vertex>>,
}

/// `DecodedSceneMd3` in `formats/q3-model/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedSceneMd3 {
    pub name: String,
    pub source_model: Md3Model,
    pub frames: Vec<SceneMd3Frame>,
    pub tags: Vec<Vec<SceneMd3Tag>>,
    pub surfaces: Vec<SceneMd3Surface>,
}

/// `toSceneMd3` in `formats/q3-model/scene.ts`.
pub fn to_scene_md3(model: &Md3Model) -> DecodedSceneMd3 {
    DecodedSceneMd3 {
        name: model.name.clone(),
        source_model: model.clone(),
        frames: model.frames.iter().map(SceneMd3Frame::from).collect(),
        tags: model
            .tags
            .iter()
            .map(|tags| {
                tags.iter()
                    .map(|tag| SceneMd3Tag {
                        name: tag.name.clone(),
                        origin: Vec3f64 {
                            x: f64::from(tag.origin.x),
                            y: f64::from(tag.origin.y),
                            z: f64::from(tag.origin.z),
                        },
                        axis: [
                            Vec3f64 {
                                x: f64::from(tag.axes.forward.x),
                                y: f64::from(tag.axes.forward.y),
                                z: f64::from(tag.axes.forward.z),
                            },
                            Vec3f64 {
                                x: f64::from(tag.axes.left.x),
                                y: f64::from(tag.axes.left.y),
                                z: f64::from(tag.axes.left.z),
                            },
                            Vec3f64 {
                                x: f64::from(tag.axes.up.x),
                                y: f64::from(tag.axes.up.y),
                                z: f64::from(tag.axes.up.z),
                            },
                        ],
                    })
                    .collect()
            })
            .collect(),
        surfaces: model
            .surfaces
            .iter()
            .map(|surface| SceneMd3Surface {
                name: surface.name.clone(),
                shaders: surface
                    .shaders
                    .iter()
                    .map(|shader| shader.name.clone())
                    .collect(),
                texture_coordinates: surface.tex_coords.clone(),
                indices: surface
                    .triangles
                    .iter()
                    .flat_map(|triangle| triangle.indices)
                    .collect(),
                frames: surface.frames.clone(),
            })
            .collect(),
    }
}

/// `JointAttachmentPose` in `formats/q3-model/scene.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct JointAttachmentPose {
    pub name: String,
    pub origin: Vec3f64,
    pub axis: [Vec3f64; 3],
    pub scale: f64,
}

/// `jointAttachmentTag` in `formats/q3-model/scene.ts`.
pub fn joint_attachment_tag(
    name: &str,
    orientation: Vec4f64,
    position: Vec3f64,
    scale: f64,
) -> JointAttachmentPose {
    JointAttachmentPose {
        name: name.to_string(),
        origin: position,
        axis: [
            rotate_quaternion_axis(
                &orientation,
                Vec3f64 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
            ),
            rotate_quaternion_axis(
                &orientation,
                Vec3f64 {
                    x: 0.0,
                    y: 1.0,
                    z: 0.0,
                },
            ),
            rotate_quaternion_axis(
                &orientation,
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            ),
        ],
        scale,
    }
}

/// `jointAttachmentTag(name, pose)` for the whole pose record.
pub fn joint_attachment_from_pose(
    name: &str,
    pose: &crate::md5::SkeletonJointPose,
) -> JointAttachmentPose {
    joint_attachment_tag(name, pose.orientation, pose.position, pose.scale)
}

#[cfg(test)]
mod tests;
