// SPDX-License-Identifier: GPL-2.0-or-later
//! Item icon declarations.
//! Port of `src/content/item-icon.ts` (`readItemIconDeclaration`,
//! `readSourceItemIcon`, `resolveItemIcon`).

use quake_content::paths::normalize_resource_path;
use crate::save_value::{SaveFormatError, SaveReader};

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
    Image { content: String, path: String },
    WadPicture { content: String, path: String, lump: String },
    Shader { content: String, name: String },
}

fn normalize(reader: &SaveReader<'_>, path: &str) -> Result<String, SaveFormatError> {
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
pub fn read_item_icon_declaration(reader: &SaveReader<'_>) -> Result<SourceItemIcon, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["image", "wad-picture", "shader"])?;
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
pub fn read_source_item_icon(reader: &SaveReader<'_>, content: &str) -> Result<WeaponHudIcon, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["image", "wad-picture", "shader"])?;
    let shader_reader = reader.clone();
    let resource_reader = reader.field("resource")?;
    let resource = if kind == "shader" {
        &shader_reader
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
    let path = normalize(&resource, &resource.field("path")?.string()?)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn declarations() {
        let shader = json!({"kind": "shader", "name": "sprites\\icon.wad"});
        assert_eq!(
            read_item_icon_declaration(&SaveReader::with_path(&shader, "i")).unwrap(),
            SourceItemIcon::Shader {
                name: "sprites/icon.wad".to_string()
            }
        );
        let lump = json!({"kind": "wad-picture", "path": "icons.wad", "lump": "NAIL"});
        assert!(matches!(
            read_item_icon_declaration(&SaveReader::with_path(&lump, "i")).unwrap(),
            SourceItemIcon::WadPicture { .. }
        ));
        let bad = json!({"kind": "wad-picture", "path": "icons.wad", "lump": "toolongname1234567"});
        assert!(read_item_icon_declaration(&SaveReader::with_path(&bad, "i")).is_err());
    }

    #[test]
    fn source_icons() {
        let icon = json!({
            "kind": "image",
            "resource": {"content": "q1:classic:id1:1", "path": "sprites/shells.png"},
        });
        let parsed = read_source_item_icon(&SaveReader::with_path(&icon, "i"), "q1:classic:id1:1").unwrap();
        assert_eq!(
            parsed,
            WeaponHudIcon::Image {
                content: "q1:classic:id1:1".to_string(),
                path: "sprites/shells.png".to_string(),
            }
        );
        assert!(read_source_item_icon(&SaveReader::with_path(&icon, "i"), "q2:classic:baseq2:1").is_err());
        assert_eq!(
            resolve_item_icon(
                &SourceItemIcon::Shader {
                    name: "x".to_string()
                },
                "q1:classic:id1:1",
            ),
            WeaponHudIcon::Shader {
                content: "q1:classic:id1:1".to_string(),
                name: "x".to_string(),
            }
        );
    }
}
