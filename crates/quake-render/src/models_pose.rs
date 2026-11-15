// SPDX-License-Identifier: GPL-2.0-or-later
//! Pose repair and MD2 frame interpolation.
//!
//! Port of the `repairFrames` / `interpolateSceneMd2` core of
//! `src/render/scene/models/prepare.ts`. The full prepare pipeline
//! (material assembly, LOD, cull, skinning caches) needs the complete
//! `SceneEntity` / `DecodedModel` contracts and is staged separately.
//! The MD2 interpolation pose cache in TS is behaviorally identical to
//! recompute and is intentionally not replicated.

use crate::transform::{at, model_local_delta, ModelTransform};
use quake_contracts::math::Vec3;
use quake_core::math::sub3;
use quake_formats::md2::Q2AliasModel;
use quake_formats::mdl::ModelVertex;

/// `ModelPose` in `contracts/scene.ts` (staged: only fields the pose
/// repair/interpolation core reads).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScenePose {
    Frame {
        frame: i64,
        previous_frame: i64,
        back_lerp: f64,
    },
    /// Skeleton poses repair to frame 0 (the caller samples joints
    /// separately; `repairFrames` never reads them).
    Skeleton,
}

/// Entity flags (`SceneEntity.flags`): family + render bitfield.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EntityFlags {
    Q1 { bits: i64 },
    Q2 { bits: i64 },
    Q3 { bits: i64 },
}

/// `Md5Model.skinSelection` discriminator (staged: repair only reads the
/// kind, and the Q2 replacement source frame count).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Md5SkinKind {
    MeshShaders,
    Q1MdlReplacement,
    Q2Md2Replacement { source_frame_count: i64 },
}

/// Decoded model dispatch needed by pose repair (staged subset of
/// `DecodedModel` in `contracts/scene.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DecodedModelLite {
    Q1Mdl {
        frames: usize,
    },
    Q2Md2 {
        frames: usize,
    },
    Q2Sp2 {
        frames: usize,
    },
    BrushModel,
    Md5 {
        frames: usize,
        skin: Md5SkinKind,
    },
    /// Any other frame-bearing model (MD3/MD4/sprite/…).
    Other {
        frames: usize,
    },
}

/// Minimal `SceneEntity` projection used by pose repair/interpolation.
#[derive(Clone, Debug, PartialEq)]
pub struct StagedEntity {
    pub pose: ScenePose,
    pub flags: EntityFlags,
    pub model: DecodedModelLite,
    pub transform: ModelTransform,
    pub previous_origin: Vec3,
}

/// Result of `repairFrames` in `render/scene/models/prepare.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RepairedFrames {
    pub frame: i64,
    pub previous_frame: i64,
    pub back_lerp: f64,
    pub fallback: bool,
}

fn count_frames(model: &DecodedModelLite) -> usize {
    match model {
        DecodedModelLite::BrushModel => 1,
        DecodedModelLite::Q1Mdl { frames }
        | DecodedModelLite::Q2Md2 { frames }
        | DecodedModelLite::Q2Sp2 { frames }
        | DecodedModelLite::Md5 { frames, .. }
        | DecodedModelLite::Other { frames } => *frames,
    }
}

/// `repairFrames` in `render/scene/models/prepare.ts`.
pub fn repair_frames(entity: &StagedEntity) -> Result<RepairedFrames, String> {
    let (mut frame, mut previous_frame, mut back_lerp) = match entity.pose {
        ScenePose::Skeleton => {
            return Ok(RepairedFrames {
                frame: 0,
                previous_frame: 0,
                back_lerp: 0.0,
                fallback: false,
            });
        }
        ScenePose::Frame {
            frame,
            previous_frame,
            back_lerp,
        } => (frame, previous_frame, back_lerp),
    };
    if !back_lerp.is_finite() {
        return Err("Invalid scene model pose".to_string());
    }
    if let EntityFlags::Q2 { bits } = entity.flags {
        if bits & 128 != 0 {
            return Ok(RepairedFrames {
                frame,
                previous_frame,
                back_lerp,
                fallback: false,
            });
        }
    }
    if let DecodedModelLite::Md5 {
        skin: Md5SkinKind::Q2Md2Replacement { source_frame_count },
        ..
    } = entity.model
    {
        let fallback = frame < 0
            || frame >= source_frame_count
            || previous_frame < 0
            || previous_frame >= source_frame_count;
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
    let count = count_frames(&entity.model);
    if count == 0 {
        return Err("Scene model has no animation frames".to_string());
    }
    let modulo = matches!(entity.model, DecodedModelLite::Q2Sp2 { .. })
        || matches!(
            entity.model,
            DecodedModelLite::Md5 {
                skin: Md5SkinKind::MeshShaders | Md5SkinKind::Q2Md2Replacement { .. },
                ..
            }
        )
        || matches!(entity.flags, EntityFlags::Q3 { bits } if bits & 512 != 0);
    if modulo {
        // TS `%` on integers is truncating, matching Rust `rem`.
        frame %= count as i64;
        previous_frame %= count as i64;
    }
    let bad_frame = frame < 0 || frame >= count as i64;
    let bad_old = previous_frame < 0 || previous_frame >= count as i64;
    let reset_both = matches!(entity.flags, EntityFlags::Q3 { .. })
        || matches!(entity.model, DecodedModelLite::Q2Md2 { .. });
    if reset_both && (bad_frame || bad_old) {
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
    if frame == previous_frame && !matches!(entity.model, DecodedModelLite::Q2Md2 { .. }) {
        back_lerp = 0.0;
    }
    Ok(RepairedFrames {
        frame,
        previous_frame,
        back_lerp,
        fallback: bad_frame || bad_old,
    })
}

fn frame_at<'a>(
    model: &'a Q2AliasModel,
    frame: i64,
    label: &str,
) -> Result<&'a quake_formats::md2::Q2AliasFrame, String> {
    if frame < 0 {
        return Err(format!("Missing {label} {frame}"));
    }
    at(&model.frames, frame as usize, label)
}

/// `interpolateSceneMd2` in `render/scene/models/prepare.ts`, without the
/// pose cache (a pure recompute, behaviorally identical).
pub fn interpolate_scene_md2(
    model: &Q2AliasModel,
    transform: &ModelTransform,
    previous_origin: Vec3,
    frame: i64,
    old_frame: i64,
    back_lerp: f64,
    shell: bool,
) -> Result<Vec<ModelVertex>, String> {
    let current = frame_at(model, frame, "MD2 frame")?;
    let old = frame_at(model, old_frame, "MD2 old frame")?;
    let delta = model_local_delta(transform, sub3(previous_origin, transform.origin))?;
    let front = 1.0 - back_lerp;
    // TS keeps `move` in double here; only final positions are frounded.
    let move_v = (
        back_lerp * (f64::from(delta.x) + f64::from(old.translation.x))
            + front * f64::from(current.translation.x),
        back_lerp * (f64::from(delta.y) + f64::from(old.translation.y))
            + front * f64::from(current.translation.y),
        back_lerp * (f64::from(delta.z) + f64::from(old.translation.z))
            + front * f64::from(current.translation.z),
    );
    let compressed = &current.compressed_vertices;
    let previous = &old.compressed_vertices;
    let normals = &current.vertices;
    if previous.len() != compressed.len() || normals.len() != compressed.len() {
        return Err("MD2 frame vertex counts differ".to_string());
    }
    let back_x = back_lerp * f64::from(old.scale.x);
    let back_y = back_lerp * f64::from(old.scale.y);
    let back_z = back_lerp * f64::from(old.scale.z);
    let front_x = front * f64::from(current.scale.x);
    let front_y = front * f64::from(current.scale.y);
    let front_z = front * f64::from(current.scale.z);
    let fround = |value: f64| value as f32;
    let mut result = Vec::with_capacity(compressed.len());
    for index in 0..compressed.len() {
        let vertex = compressed
            .get(index)
            .ok_or_else(|| format!("Missing MD2 vertex {index}"))?;
        let prev = previous
            .get(index)
            .ok_or_else(|| format!("Missing MD2 vertex {index}"))?;
        let normal = normals
            .get(index)
            .map(|v| v.normal)
            .ok_or_else(|| format!("Missing MD2 vertex {index}"))?;
        result.push(ModelVertex {
            normal,
            position: Vec3 {
                x: fround(
                    move_v.0
                        + f64::from(prev.position[0]) * back_x
                        + f64::from(vertex.position[0]) * front_x
                        + if shell {
                            f64::from(normal.x) * 4.0
                        } else {
                            0.0
                        },
                ),
                y: fround(
                    move_v.1
                        + f64::from(prev.position[1]) * back_y
                        + f64::from(vertex.position[1]) * front_y
                        + if shell {
                            f64::from(normal.y) * 4.0
                        } else {
                            0.0
                        },
                ),
                z: fround(
                    move_v.2
                        + f64::from(prev.position[2]) * back_z
                        + f64::from(vertex.position[2]) * front_z
                        + if shell {
                            f64::from(normal.z) * 4.0
                        } else {
                            0.0
                        },
                ),
            },
        });
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
