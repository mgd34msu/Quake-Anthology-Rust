// SPDX-License-Identifier: GPL-2.0-or-later
//! Model preparation helper functions from `render/scene/models/types.ts`.
//! The wide preparation interfaces (`ModelPreparationContext`,
//! `PreparedModelSurface`, `PreparedModelEntity`) carry `SceneEntity` and
//! stay staged until the entity facet lands; the pure constructors here
//! are ported exactly.
use crate::resources::{ImageLevel, Palette, PaletteTransparency, RenderImage};
use quake_contracts::math::Vec4;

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

#[cfg(test)]
mod tests;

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
