// SPDX-License-Identifier: GPL-2.0-or-later
//! Model preparation helper functions from `render/scene/models/types.ts`.
//! The wide preparation interfaces (`ModelPreparationContext`,
//! `PreparedModelSurface`, `PreparedModelEntity`) carry `SceneEntity` and
//! stay staged until the entity facet lands; the pure constructors here
//! are ported exactly.
use std::collections::HashMap;

use crate::models_prepare::PreparedModelSurface;
use crate::resources::{ImageLevel, Palette, PaletteTransparency, RenderImage};
use crate::submissions::SceneGroup;
use crate::vmath::Vec2f64;
use quake_contracts::math::{Vec3, Vec4};
use quake_formats::md5::{DecodedMd5Model, Md5Mesh, SkeletonJointPose};
use quake_formats::quaternion::Vec3f64;

/// `ModelImageSelection` in `render/scene/models/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelImageSelection {
    External {
        name: String,
    },
    Indexed {
        name: String,
        width: usize,
        height: usize,
        pixels: Vec<u8>,
        transparent_index: Option<usize>,
        fullbright: bool,
    },
    White,
    Default {
        reason: DefaultImageReason,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DefaultImageReason {
    MissingSkinSurface,
    NoSkin,
}

/// `modelImage` in `render/scene/models/types.ts`.
pub fn model_image(
    selection: &ModelImageSelection,
    palette: Palette,
    translation: Option<Vec<u8>>,
) -> Option<RenderImage> {
    let ModelImageSelection::Indexed {
        width,
        height,
        pixels,
        transparent_index,
        fullbright,
        ..
    } = selection
    else {
        return None;
    };
    Some(RenderImage::Indexed8 {
        levels: vec![ImageLevel {
            width: *width,
            height: *height,
            pixels: pixels.clone(),
        }],
        palette,
        transparency: match transparent_index {
            None => PaletteTransparency::Opaque,
            Some(index) => PaletteTransparency::Index { index: *index },
        },
        fullbright: if *fullbright {
            Some((
                224,
                if *transparent_index == Some(255) {
                    254
                } else {
                    255
                },
            ))
        } else {
            None
        },
        translation,
    })
}

/// `byteColor` in `render/scene/models/types.ts`.
pub fn byte_color(color: Vec4) -> Vec4 {
    Vec4 {
        x: color.x * 255.0,
        y: color.y * 255.0,
        z: color.z * 255.0,
        w: color.w * 255.0,
    }
}

/// `modelImagePath` in `render/scene/models/image-path.ts`.
/// Also staged in quake-content (content/mounts/paths.ts port); both
/// copies reconcile at the scene contract merge.
pub fn model_image_path(name: &str) -> Result<String, String> {
    let path = name.replace('\\', "/");
    if path.contains('\0') || has_drive_prefix(&path) {
        return Err(format!("Invalid model image path: {name}"));
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        if part.is_empty() {
            return Err(format!("Invalid model image path: {name}"));
        }
        if part == "." {
            continue;
        }
        if part == ".." {
            if parts.pop().is_none() {
                return Err(format!("Model image escapes content root: {name}"));
            }
        } else {
            parts.push(part);
        }
    }
    if parts.join("/").is_empty() {
        return Err(format!("Invalid model image path: {name}"));
    }
    // normalizeResourcePath over the joined result (it cannot fail here:
    // parts are non-empty and not `.`/`..`).
    Ok(parts.join("/"))
}

fn has_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// `ModelVertexLighting` in `render/scene/models/types.ts`: shades one
/// vertex from its normal, world position and triangle-corner index.
/// The corner selects the previous-frame normal on the Q1 alias path.
pub type ModelVertexLighting = dyn Fn(Vec3, Vec3, usize) -> Vec3;

/// `ModelGroupContext` in `render/scene/models/types.ts`: the
/// surface-to-groups mapping `preparedModelGroups` folds over a prepared
/// entity and its attachments. `SceneModelGroup` and `SceneShadowGroup`
/// both alias `SceneGroup`, so the union returns `Vec<SceneGroup>`.
pub trait ModelGroupContext {
    fn draw(&self, surface: &PreparedModelSurface<'_>, personal_model: bool) -> Vec<SceneGroup>;
}

/// One skinned MD5 vertex held by `ModelSkinningFrame`:
/// `ReturnType<typeof skinMd5Mesh>[number]` with the `texCoord` the cache
/// entry adds (staged f64 `Vec2f64`, matching `PreparedVertex.tex_coord`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SkinnedMd5Vertex {
    pub position: Vec3f64,
    pub normal: Vec3f64,
    pub tex_coord: Vec2f64,
}

/// `ModelSkinningFrame` in `render/scene/models/types.ts`: the per-frame
/// MD5 skinning caches. The TS `WeakMap`s are identity-keyed caches that
/// do not own their keys; the port keys `HashMap`s by identity (`*const`),
/// the same scheme as the shadow-caster cache. Frame keys are `i64` (the
/// frame numbers `sampleMd5Pose` validates); the back-lerp key is the
/// f64's bits so `-0.0` stays distinct from `0.0`, as the TS
/// `number | "-0"` key requires.
#[derive(Clone, Debug, Default)]
pub struct ModelSkinningFrame {
    pub meshes: HashMap<*const Md5Mesh, HashMap<*const [SkeletonJointPose], Vec<SkinnedMd5Vertex>>>,
    pub poses: HashMap<
        *const DecodedMd5Model,
        HashMap<i64, HashMap<i64, HashMap<u64, Vec<SkeletonJointPose>>>>,
    >,
}
