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
    let recipe = image.raw.get("recipe").ok_or_else(|| SaveFormatError {
        path: "save".to_string(),
        message: "save has no recipe".to_string(),
    })?;
    let map = recipe.get("map").ok_or_else(|| SaveFormatError {
        path: "save.recipe".to_string(),
        message: "missing field".to_string(),
    })?;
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
    let payload_value = if image.raw.is_object() && image.raw.get("schemaVersion").is_some() {
        image.raw.clone()
    } else {
        let mut fallback = save_image_to_json(image);
        if let Some(raw_obj) = image.raw.as_object() {
            for key in ["recipe", "frame", "mods", "consumption"] {
                if let Some(value) = raw_obj.get(key) {
                    fallback[key] = value.clone();
                }
            }
        }
        fallback
    };
    let payload = encode_checkpoint_value(&payload_value).map_err(|err| err.message)?;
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
        let header = read_save_header_value(&decode_checkpoint_value(
            &bytes[start..start + length as usize],
        )?)?;
        let value = decode_checkpoint_value(&bytes[start + length as usize..])?;
        SaveReader::new(&value)
            .field("schemaVersion")?
            .literal_i64(if version == 5 { 4 } else { 3 })?;
        let image = parse_save_image(&value)?;
        // The TS payload embeds the recipe; the Rust `save_image_to_json`
        // serialization carries it in `SaveImage.raw`. Cross-check the
        // header against whichever copy is present.
        let expected = value
            .get("recipe")
            .or_else(|| image.raw.get("recipe"))
            .map(|recipe| {
                let map = recipe.get("map").ok_or_else(|| SaveFormatError {
                    path: "save.recipe".to_string(),
                    message: "missing field".to_string(),
                })?;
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
        SaveReader::new(&value)
            .field("schemaVersion")?
            .literal_i64(version)?;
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
    ]);
    if length > HEADER_LIMIT {
        return None;
    }
    let length = length as usize;
    let start = SAVE_MAGIC.len() + 4;
    let end = start.checked_add(length)?;
    if bytes.len() < end {
        return None;
    }
    read_save_header_value(&decode_checkpoint_value(&bytes[start..end]).ok()?).ok()
}

/// Atomically write `bytes` to `path` via a unique temp file in the parent
/// directory, `sync_all`, and `rename`, removing the temp file on error.
pub(crate) fn write_atomic_save_file(path: &Path, bytes: &[u8]) -> Result<(), SaveFormatError> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|error| SaveFormatError {
        path: "save.write".to_string(),
        message: error.to_string(),
    })?;
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("save");
    let pid = std::process::id();
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = parent.join(format!(".{file_name}.{pid}.{seq}.tmp"));
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.mode(0o600);
    }
    let write_res = (|| -> std::io::Result<()> {
        let mut file = open.open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, path)?;
        Ok(())
    })();
    if let Err(error) = write_res {
        let _ = std::fs::remove_file(&temp);
        return Err(SaveFormatError {
            path: "save.write".to_string(),
            message: error.to_string(),
        });
    }
    Ok(())
}

/// Encode `image` and write it to `path`, creating parent
/// directories (`writeContainedSave`'s write half over `std::fs`).
pub fn write_save_image_file(image: &SaveImage, path: &Path) -> Result<(), SaveFormatError> {
    let bytes = encode_save_image(image).map_err(|message| SaveFormatError {
        path: "save.encode".to_string(),
        message,
    })?;
    write_atomic_save_file(path, &bytes)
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
