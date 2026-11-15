// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified save envelope.
//! Port of `encodeSaveImage` / `decodeSaveImage` from
//! `src/persistence/save-image.ts`.
//! The `*_file` helpers are the synchronous `std::fs` form of the
//! async `node:fs` reads/writes the TS hosts; `readSaveHeader` reads
//! the file prefix the same way.

use serde_json::Value;
use std::path::Path;

use crate::recipe::read_content_id;
use crate::save_image::{parse_save_image, save_image_to_json, SaveImage};
use crate::save_value::{
    decode_checkpoint_value, encode_checkpoint_value, SaveFormatError, SaveReader,
};

/// Save magic `QTSAVE5\n`.
pub const SAVE_MAGIC: &[u8] = b"QTSAVE5\n";
/// Save magic `QTSAVE4\n`.
pub const SAVE_V4_MAGIC: &[u8] = b"QTSAVE4\n";
/// Save magic `QTSAVE3\n`.
pub const SAVE_V3_MAGIC: &[u8] = b"QTSAVE3\n";
/// Save magic `QTSAVE2\n`.
pub const SAVE_LEGACY_MAGIC: &[u8] = b"QTSAVE2\n";
/// Header length limit.
pub const HEADER_LIMIT: u32 = 4096;

/// `SaveHeader` in `src/persistence/save-image.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveHeader {
    pub map: String,
    pub content: String,
}

fn starts_with(bytes: &[u8], magic: &[u8]) -> bool {
    bytes.len() >= magic.len() && &bytes[..magic.len()] == magic
}

fn read_save_header_value(value: &Value) -> Result<SaveHeader, SaveFormatError> {
    let reader = SaveReader::with_path(value, "save-header");
    Ok(SaveHeader {
        map: reader.field("map")?.string()?,
        content: read_content_id(&reader.field("content")?)?,
    })
}

/// `saveHeaderOf` in `src/persistence/save-image.ts`.
pub fn save_header_of(image: &SaveImage) -> Result<SaveHeader, SaveFormatError> {
    let recipe = image
        .raw
        .get("recipe")
        .ok_or_else(|| SaveFormatError { path: "save".to_string(), message: "save has no recipe".to_string() })?;
    let map = recipe
        .get("map")
        .ok_or_else(|| SaveFormatError { path: "save.recipe".to_string(), message: "missing field".to_string() })?;
    let reader = SaveReader::with_path(map, "save.recipe.map");
    Ok(SaveHeader {
        map: reader.field("geometry")?.field("requestedPath")?.string()?,
        content: read_content_id(&reader.field("entities")?.field("content")?)?,
    })
}

/// `encodeSaveImage` in `src/persistence/save-image.ts`.
pub fn encode_save_image(image: &SaveImage) -> Result<Vec<u8>, String> {
    let header = save_header_of(image).map_err(|err| err.message.clone())?;
    let header_value = serde_json::json!({"map": header.map, "content": header.content});
    let header_bytes = encode_checkpoint_value(&header_value).map_err(|err| err.message)?;
    let payload = encode_checkpoint_value(&save_image_to_json(image)).map_err(|err| err.message)?;
    let mut output = Vec::with_capacity(SAVE_MAGIC.len() + 4 + header_bytes.len() + payload.len());
    output.extend_from_slice(SAVE_MAGIC);
    output.extend_from_slice(&(header_bytes.len() as u32).to_le_bytes());
    output.extend_from_slice(&header_bytes);
    output.extend_from_slice(&payload);
    Ok(output)
}

/// `decodeSaveImage` in `src/persistence/save-image.ts`.
pub fn decode_save_image(bytes: &[u8]) -> Result<SaveImage, SaveFormatError> {
    let version = if starts_with(bytes, SAVE_MAGIC) {
        5
    } else if starts_with(bytes, SAVE_V4_MAGIC) {
        4
    } else if starts_with(bytes, SAVE_V3_MAGIC) {
        3
    } else if starts_with(bytes, SAVE_LEGACY_MAGIC) {
        2
    } else {
        return Err(SaveFormatError {
            path: "save".to_string(),
            message: "unsupported unified save signature/version".to_string(),
        });
    };
    if version >= 4 {
        if bytes.len() < SAVE_MAGIC.len() + 4 {
            return Err(SaveFormatError {
                path: "save".to_string(),
                message: "truncated save header".to_string(),
            });
        }
        let length = u32::from_le_bytes([
            bytes[SAVE_MAGIC.len()],
            bytes[SAVE_MAGIC.len() + 1],
            bytes[SAVE_MAGIC.len() + 2],
            bytes[SAVE_MAGIC.len() + 3],
        ]);
        if length > HEADER_LIMIT {
            return Err(SaveFormatError {
                path: "save".to_string(),
                message: "save header is too large".to_string(),
            });
        }
        let start = SAVE_MAGIC.len() + 4;
        if bytes.len() < start + length as usize {
            return Err(SaveFormatError {
                path: "save".to_string(),
                message: "truncated save header".to_string(),
            });
        }
        let header = read_save_header_value(&decode_checkpoint_value(&bytes[start..start + length as usize])?)?;
        let value = decode_checkpoint_value(&bytes[start + length as usize..])?;
        SaveReader::new(&value).field("schemaVersion")?.literal_i64(if version == 5 { 4 } else { 3 })?;
        let image = parse_save_image(&value)?;
        // The TS payload embeds the recipe; the Rust `save_image_to_json`
        // serialization carries it in `SaveImage.raw`. Cross-check the
        // header against whichever copy is present.
        let expected = value
            .get("recipe")
            .or_else(|| image.raw.get("recipe"))
            .map(|recipe| {
                let map = recipe
                    .get("map")
                    .ok_or_else(|| SaveFormatError { path: "save.recipe".to_string(), message: "missing field".to_string() })?;
                let reader = SaveReader::with_path(map, "save.recipe.map");
                Ok(SaveHeader {
                    map: reader.field("geometry")?.field("requestedPath")?.string()?,
                    content: read_content_id(&reader.field("entities")?.field("content")?)?,
                })
            })
            .transpose()?;
        if let Some(expected) = expected {
            if header.map != expected.map || header.content != expected.content {
                return Err(SaveFormatError {
                    path: "save".to_string(),
                    message: "save header differs from its recipe".to_string(),
                });
            }
        }
        Ok(image)
    } else {
        let value = decode_checkpoint_value(&bytes[SAVE_MAGIC.len()..])?;
        SaveReader::new(&value).field("schemaVersion")?.literal_i64(version)?;
        parse_save_image(&value)
    }
}

/// Header-only read of a v4/v5 envelope (`readSaveHeader`).
pub fn read_save_header(bytes: &[u8]) -> Option<SaveHeader> {
    if !starts_with(bytes, SAVE_MAGIC) && !starts_with(bytes, SAVE_V4_MAGIC) {
        return None;
    }
    if bytes.len() < SAVE_MAGIC.len() + 4 {
        return None;
    }
    let length = u32::from_le_bytes([
        bytes[SAVE_MAGIC.len()],
        bytes[SAVE_MAGIC.len() + 1],
        bytes[SAVE_MAGIC.len() + 2],
        bytes[SAVE_MAGIC.len() + 3],
    ]) as usize;
    let start = SAVE_MAGIC.len() + 4;
    if bytes.len() < start + length {
        return None;
    }
    read_save_header_value(&decode_checkpoint_value(&bytes[start..start + length]).ok()?).ok()
}

/// Encode `image` and write it to `path`, creating parent
/// directories (`writeContainedSave`'s write half over `std::fs`).
pub fn write_save_image_file(image: &SaveImage, path: &Path) -> Result<(), SaveFormatError> {
    let bytes = encode_save_image(image).map_err(|message| SaveFormatError {
        path: "save.encode".to_string(),
        message,
    })?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|error| SaveFormatError {
                path: "save.write".to_string(),
                message: error.to_string(),
            })?;
        }
    }
    std::fs::write(path, bytes).map_err(|error| SaveFormatError {
        path: "save.write".to_string(),
        message: error.to_string(),
    })
}

/// Read and decode the save at `path`.
pub fn read_save_image_file(path: &Path) -> Result<SaveImage, SaveFormatError> {
    let bytes = std::fs::read(path).map_err(|error| SaveFormatError {
        path: "save.read".to_string(),
        message: error.to_string(),
    })?;
    decode_save_image(&bytes)
}

/// Header-only read of the save file at `path`: `None` when the
/// file is absent or does not carry a v4/v5 header.
pub fn read_save_header_file(path: &Path) -> Result<Option<SaveHeader>, SaveFormatError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(SaveFormatError {
                path: "save.read".to_string(),
                message: error.to_string(),
            })
        }
    };
    Ok(read_save_header(&bytes))
}

#[cfg(test)]
mod save_envelope_tests {
    use super::*;
    use crate::recipe::read_recipe;

    #[test]
    fn encode_decode_roundtrip() {
        let value = serde_json::json!({
            "schemaVersion": 4,
            "legacyArmorLayout": false,
            "nextEventSequence": 1,
            "actors": [],
            "providers": [],
            "bodies": [],
            "combat": [],
            "inventories": [],
            "thinks": [],
            "recipe": {
                "map": {
                    "geometry": {"requestedPath": "maps/bsp1.bsp"},
                    "entities": {"content": "q1:id1:1:id1"}
                }
            }
        });
        let image = parse_save_image(&value).unwrap();
        let bytes = encode_save_image(&image).unwrap();
        assert!(starts_with(&bytes, SAVE_MAGIC));
        let decoded = decode_save_image(&bytes).unwrap();
        assert_eq!(decoded.actors, image.actors);
        let header = read_save_header(&bytes).unwrap();
        assert_eq!(header.map, "maps/bsp1.bsp");
        assert_eq!(header.content, "q1:id1:1:id1");
    }

    #[test]
    fn rejects_bad_magic() {
        assert!(decode_save_image(b"QTSAVE9\nnope").is_err());
    }

    fn file_image() -> SaveImage {
        let value = serde_json::json!({
            "schemaVersion": 4,
            "nextEventSequence": 5,
            "actors": [{
                "slot": 0, "generation": 1,
                "lifetime": {"kind": "active", "owner": "q1:logic", "definition": "q1:monster_ogre"},
            }],
            "providers": [],
            "bodies": [{"actor": {"slot": 0, "generation": 1}, "linkCount": 2}],
            "combat": [{"actor": {"slot": 0, "generation": 1}, "state": {}}],
            "inventories": [{"actor": {"slot": 0, "generation": 1}, "entries": []}],
            "thinks": [],
            "recipe": {
                "map": {
                    "geometry": {"requestedPath": "maps/e1m1.bsp"},
                    "entities": {"content": "q1:id1:base:1"},
                },
            },
        });
        parse_save_image(&value).unwrap()
    }

    #[test]
    fn save_load_round_trip_through_tempdir() {
        let root = std::env::temp_dir().join(format!(
            "quake-save-envelope-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let path = root.join("slots").join("slot1.qtsave");
        let image = file_image();
        write_save_image_file(&image, &path).unwrap();
        let decoded = read_save_image_file(&path).unwrap();
        assert_eq!(decoded.actors, image.actors);
        assert_eq!(decoded.bodies, image.bodies);
        assert_eq!(decoded.combat, image.combat);
        assert_eq!(decoded.next_event_sequence, 5);
        let header = read_save_header_file(&path).unwrap().unwrap();
        assert_eq!(header.map, "maps/e1m1.bsp");
        assert_eq!(header.content, "q1:id1:base:1");
        assert_eq!(read_save_header_file(&root.join("absent.qtsave")).unwrap(), None);
        assert!(read_save_image_file(&root.join("absent.qtsave")).is_err());
        let bad = root.join("bad.qtsave");
        std::fs::write(&bad, b"QTSAVE9\nnope").unwrap();
        assert!(read_save_image_file(&bad).is_err());
        assert_eq!(read_save_header_file(&bad).unwrap(), None);
        std::fs::remove_dir_all(&root).ok();
    }
}
