// SPDX-License-Identifier: GPL-2.0-or-later
//! Item icon declarations.
//! Port of `src/content/item-icon.ts` (`readItemIconDeclaration`,
//! `readSourceItemIcon`, `resolveItemIcon`).

use crate::save_value::{SaveFormatError, SaveReader};
use quake_content::paths::normalize_resource_path;

/// One item icon declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum SourceItemIcon {
    Image { path: String },
    WadPicture { path: String, lump: String },
    Shader { name: String },
}

/// One resolved weapon HUD icon.
#[derive(Clone, Debug, PartialEq)]
pub enum WeaponHudIcon {
    Image {
        content: String,
        path: String,
    },
    WadPicture {
        content: String,
        path: String,
        lump: String,
    },
    Shader {
        content: String,
        name: String,
    },
}

fn normalize(_reader: &SaveReader<'_>, path: &str) -> Result<String, SaveFormatError> {
    normalize_resource_path(path).map_err(|message| SaveFormatError {
        path: "item-icon".to_string(),
        message,
    })
}

fn lump(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    let lump = reader.string()?;
    if lump.is_empty() || lump.len() > 16 || lump.contains('\0') {
        return reader.fail("Item icon requires a valid WAD lump name");
    }
    Ok(lump)
}

/// Read an item icon declaration.
pub fn read_item_icon_declaration(
    reader: &SaveReader<'_>,
) -> Result<SourceItemIcon, SaveFormatError> {
    let kind = reader
        .field("kind")?
        .choice(&["image", "wad-picture", "shader"])?;
    if kind == "shader" {
        return Ok(SourceItemIcon::Shader {
            name: normalize(reader, &reader.field("name")?.string()?)?,
        });
    }
    let path = normalize(reader, &reader.field("path")?.string()?)?;
    if kind == "image" {
        Ok(SourceItemIcon::Image { path })
    } else {
        Ok(SourceItemIcon::WadPicture {
            path,
            lump: lump(&reader.field("lump")?)?,
        })
    }
}

/// Resolve a source item icon against its content id.
pub fn read_source_item_icon(
    reader: &SaveReader<'_>,
    content: &str,
) -> Result<WeaponHudIcon, SaveFormatError> {
    let kind = reader
        .field("kind")?
        .choice(&["image", "wad-picture", "shader"])?;
    let shader_reader = reader;
    let resource_reader = reader.field("resource")?;
    let resource = if kind == "shader" {
        shader_reader
    } else {
        &resource_reader
    };
    if resource.field("content")?.string()? != content {
        return reader.fail("Item icon belongs to another content source");
    }
    if kind == "shader" {
        return Ok(WeaponHudIcon::Shader {
            content: content.to_string(),
            name: normalize(reader, &reader.field("name")?.string()?)?,
        });
    }
    let path = normalize(resource, &resource.field("path")?.string()?)?;
    if kind == "image" {
        Ok(WeaponHudIcon::Image {
            content: content.to_string(),
            path,
        })
    } else {
        Ok(WeaponHudIcon::WadPicture {
            content: content.to_string(),
            path,
            lump: lump(&reader.field("lump")?)?,
        })
    }
}

/// Resolve a declaration against its content id.
pub fn resolve_item_icon(icon: &SourceItemIcon, content: &str) -> WeaponHudIcon {
    match icon {
        SourceItemIcon::Image { path } => WeaponHudIcon::Image {
            content: content.to_string(),
            path: path.clone(),
        },
        SourceItemIcon::WadPicture { path, lump } => WeaponHudIcon::WadPicture {
            content: content.to_string(),
            path: path.clone(),
            lump: lump.clone(),
        },
        SourceItemIcon::Shader { name } => WeaponHudIcon::Shader {
            content: content.to_string(),
            name: name.clone(),
        },
    }
}
