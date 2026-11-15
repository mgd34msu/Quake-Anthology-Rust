// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 scene model access.
//! Port of `modelBounds`/`lerpModelTag` from
//! `src/content/q3/presentation/model-access.ts` over the Rust
//! decoded-model types (`md3`, `md5`, `md4`).
//!
//! Divergences: `SceneModel` keeps only the kind plus the payload
//! `Bounds`/decoded model (path, resource handle, inline geometry,
//! and index stay host-side). `BrushModel` carries the world-model
//! bounds slice directly since there is no Rust `DecodedWorld`.
//! Non-finite fraction/frame input propagates as `Err` instead of
//! TS's thrown `RangeError`.

use quake_contracts::math::{Axis, Bounds, Vec3};
use quake_formats::md3::{interpolate_md3_tags, DecodedMd3Model};
use quake_formats::md3_scene::joint_attachment_tag;
use quake_formats::md4::DecodedMd4Model;
use quake_formats::md5::{sample_md5_pose, DecodedMd5Model};
use quake_formats::quaternion::Vec3f64;

/// Interpolated tag output (`{ origin, axes }` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ModelTag {
    pub origin: Vec3,
    pub axes: Axis,
}

/// `DecodedModel` subset needed by model access: alias bounds, Q3
/// mesh, MD5, MD4, and brush models.
#[derive(Clone, Debug, PartialEq)]
pub enum DecodedModel {
    /// Q1/Q2 alias models (top-level `bounds`).
    AliasBounds(Bounds),
    Q3Md3(DecodedMd3Model),
    Md5(DecodedMd5Model),
    Md4(DecodedMd4Model),
    /// Brush model with the world-model bounds slice.
    BrushModel { world_models: Vec<Bounds>, model: usize },
}

/// `SceneModel` distilled to kind + bounds-carrying payload.
#[derive(Clone, Debug, PartialEq)]
pub enum SceneModel {
    Default,
    Loaded(DecodedModel),
    Inline(Bounds),
}

/// `modelBounds`.
pub fn model_bounds(source: &SceneModel) -> Bounds {
    match source {
        SceneModel::Default => Bounds::default(),
        SceneModel::Inline(bounds) => *bounds,
        SceneModel::Loaded(model) => match model {
            DecodedModel::AliasBounds(bounds) => *bounds,
            DecodedModel::BrushModel { world_models, model } => {
                world_models.get(*model).copied().unwrap_or_default()
            }
            DecodedModel::Q3Md3(model) => model
                .frames
                .first()
                .map(|frame| frame.bounds)
                .unwrap_or_default(),
            DecodedModel::Md5(model) => model
                .animation
                .frames
                .first()
                .map(|frame| frame.bounds)
                .unwrap_or_default(),
            DecodedModel::Md4(model) => model
                .model
                .frames
                .first()
                .map(|frame| frame.bounds)
                .unwrap_or_default(),
        },
    }
}

fn to_vec3(value: Vec3f64) -> Vec3 {
    Vec3 {
        x: value.x as f32,
        y: value.y as f32,
        z: value.z as f32,
    }
}

/// `lerpModelTag`: MD3 tags interpolate, MD5 joints sample the pose,
/// anything else (or a missing tag) yields `None`.
pub fn lerp_model_tag(
    source: &SceneModel,
    name: &str,
    start: i64,
    end: i64,
    fraction: f64,
) -> Result<Option<ModelTag>, String> {
    let SceneModel::Loaded(model) = source else {
        return Ok(None);
    };
    match model {
        DecodedModel::Q3Md3(model) => {
            if model.frames.is_empty() {
                return Ok(None);
            }
            let max_index = model.frames.len() as i64 - 1;
            let first = tag_at(model, start.min(max_index), name);
            let second = tag_at(model, end.min(max_index), name);
            match (first, second) {
                (Some(first), Some(second)) => {
                    let tag = interpolate_md3_tags(first, second, name, fraction)?;
                    Ok(Some(ModelTag {
                        origin: tag.origin,
                        axes: tag.axes,
                    }))
                }
                _ => Ok(None),
            }
        }
        DecodedModel::Md5(model) => {
            let Some(index) = model.mesh_joints.iter().position(|joint| joint.name == name)
            else {
                return Ok(None);
            };
            let poses = sample_md5_pose(model, end, start, 1.0 - fraction)?;
            let Some(pose) = poses.get(index) else {
                return Ok(None);
            };
            let tag = joint_attachment_tag(name, pose.orientation, pose.position, pose.scale);
            Ok(Some(ModelTag {
                origin: to_vec3(tag.origin),
                axes: Axis {
                    forward: to_vec3(tag.axis[0]),
                    left: to_vec3(tag.axis[1]),
                    up: to_vec3(tag.axis[2]),
                },
            }))
        }
        _ => Ok(None),
    }
}

fn tag_at<'a>(model: &'a DecodedMd3Model, index: i64, name: &str) -> Option<&'a quake_formats::md3::Md3Tag> {
    if index < 0 {
        return None;
    }
    model
        .tags
        .get(index as usize)?
        .iter()
        .find(|tag| tag.name == name)
}

#[cfg(test)]
mod q3_model_access_tests {
    use super::*;
    use quake_formats::md3::{Md3Frame, Md3Tag};
    use quake_formats::md5::{DecodedMd5Model, Md5Animation, Md5AnimationFrame, Md5Joint, SkeletonJointPose};

    fn tag(name: &str, x: f32) -> Md3Tag {
        Md3Tag {
            name: name.to_string(),
            origin: Vec3 { x, y: 0.0, z: 0.0 },
            axes: Axis {
                forward: Vec3 { x: 1.0, y: 0.0, z: 0.0 },
                left: Vec3 { x: 0.0, y: 1.0, z: 0.0 },
                up: Vec3 { x: 0.0, y: 0.0, z: 1.0 },
            },
        }
    }

    fn md3() -> DecodedMd3Model {
        let frame = Md3Frame {
            bounds: Bounds {
                min: Vec3 { x: -1.0, y: -2.0, z: -3.0 },
                max: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            },
            origin: Vec3::default(),
            radius: 4.0,
            name: "f0".to_string(),
        };
        DecodedMd3Model {
            source: String::new(),
            byte_length: 0,
            name: "m".to_string(),
            flags: 0,
            skin_count: 0,
            frames: vec![frame.clone(), frame],
            tags: vec![vec![tag("tag_weapon", 0.0)], vec![tag("tag_weapon", 10.0)]],
            surfaces: Vec::new(),
        }
    }

    fn md5() -> DecodedMd5Model {
        let pose = SkeletonJointPose {
            position: Vec3f64 { x: 1.0, y: 2.0, z: 3.0 },
            orientation: quake_formats::quaternion::Vec4f64 { x: 0.0, y: 0.0, z: 0.0, w: 1.0 },
            scale: 1.0,
        };
        DecodedMd5Model {
            mesh_source: String::new(),
            mesh_command_line: String::new(),
            mesh_joints: vec![Md5Joint { name: "tag_flash".to_string(), parent: -1, scale_positions: false }],
            bind_pose: vec![pose.clone()],
            animation: Md5Animation {
                source: String::new(),
                command_line: String::new(),
                frame_rate: 0,
                hierarchy: Vec::new(),
                base_frame: vec![pose.clone()],
                frames: vec![Md5AnimationFrame {
                    bounds: Bounds::default(),
                    components: Vec::new(),
                    local_joints: vec![pose.clone()],
                    joints: vec![pose],
                }],
                scale_source: None,
                diagnostics: Vec::new(),
            },
        }
    }

    #[test]
    fn bounds() {
        assert_eq!(model_bounds(&SceneModel::Default), Bounds::default());
        let inline = Bounds {
            min: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
            max: Vec3 { x: 2.0, y: 2.0, z: 2.0 },
        };
        assert_eq!(model_bounds(&SceneModel::Inline(inline)), inline);
        assert_eq!(
            model_bounds(&SceneModel::Loaded(DecodedModel::Q3Md3(md3()))),
            md3().frames[0].bounds
        );
        assert_eq!(model_bounds(&SceneModel::Loaded(DecodedModel::Md5(md5()))), Bounds::default());
        let brush = DecodedModel::BrushModel { world_models: vec![inline], model: 0 };
        assert_eq!(model_bounds(&SceneModel::Loaded(brush)), inline);
        let miss = DecodedModel::BrushModel { world_models: vec![inline], model: 5 };
        assert_eq!(model_bounds(&SceneModel::Loaded(miss)), Bounds::default());
    }

    #[test]
    fn tags() {
        let scene = SceneModel::Loaded(DecodedModel::Q3Md3(md3()));
        let out = lerp_model_tag(&scene, "tag_weapon", 0, 1, 0.5).unwrap().unwrap();
        assert!((out.origin.x - 5.0).abs() < 0.1);
        assert!(lerp_model_tag(&scene, "tag_missing", 0, 1, 0.5).unwrap().is_none());
        let md5_scene = SceneModel::Loaded(DecodedModel::Md5(md5()));
        let out = lerp_model_tag(&md5_scene, "tag_flash", 0, 0, 0.5).unwrap().unwrap();
        assert_eq!(out.origin, Vec3 { x: 1.0, y: 2.0, z: 3.0 });
        assert!(lerp_model_tag(&SceneModel::Default, "tag_weapon", 0, 1, 0.5).unwrap().is_none());
    }
}
