// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified save envelope.
//! Port of `encodeSaveImage` / `decodeSaveImage` from
//! `src/persistence/save-image.ts`.
//! `readSaveHeader` async file read stays host-bound (node fs).

use serde_json::Value;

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
}
