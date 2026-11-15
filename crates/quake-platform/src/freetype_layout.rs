// SPDX-License-Identifier: GPL-2.0-or-later
//! FreeType 2 freetype.h / ftimage.h layout and bitmap views.
//! Port of `src/platform/freetype-layout.ts`.

/// `FreeTypeLayout` in `platform/freetype-layout.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FreeTypeLayout {
    pub long_bytes: u32,
    pub signed_long: LongKind,
    pub unsigned_long: LongKind,
    pub face_glyph: usize,
    pub slot_format: usize,
    pub slot_bitmap: usize,
    pub slot_outline: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LongKind {
    I32,
    I64,
}

const LP64: FreeTypeLayout = FreeTypeLayout {
    long_bytes: 8,
    signed_long: LongKind::I64,
    unsigned_long: LongKind::I64,
    face_glyph: 152,
    slot_format: 144,
    slot_bitmap: 152,
    slot_outline: 200,
};

const LLP64: FreeTypeLayout = FreeTypeLayout {
    long_bytes: 4,
    signed_long: LongKind::I32,
    unsigned_long: LongKind::I32,
    face_glyph: 120,
    slot_format: 96,
    slot_bitmap: 104,
    slot_outline: 152,
};

/// `freeTypeLayout` in `platform/freetype-layout.ts`.
/// Unsupported ABIs fail before loading or reading native memory.
pub fn free_type_layout(platform: &str, arch: &str, byte_order: &str) -> Option<FreeTypeLayout> {
    if byte_order != "LE" {
        return None;
    }
    if platform == "win32" && arch == "x64" {
        return Some(LLP64);
    }
    if (platform == "linux" || platform == "darwin") && (arch == "x64" || arch == "arm64") {
        return Some(LP64);
    }
    None
}

/// `freeTypeMetric` in `platform/freetype-layout.ts`.
/// Errors carry the TS RangeError messages.
pub fn free_type_metric(
    bytes: &[u8],
    offset: usize,
    layout: &FreeTypeLayout,
) -> Result<i32, String> {
    if layout.long_bytes == 4 {
        let end = offset
            .checked_add(4)
            .filter(|&end| end <= bytes.len())
            .ok_or("Out of bounds access")?;
        Ok(i32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[end - 1],
        ]))
    } else {
        let end = offset
            .checked_add(8)
            .filter(|&end| end <= bytes.len())
            .ok_or("Out of bounds access")?;
        let value = i64::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[end - 1],
        ]);
        if value < i32::MIN as i64 || value > i32::MAX as i64 {
            return Err("FreeType metric exceeds source int32".to_string());
        }
        Ok(value as i32)
    }
}

/// `freeTypeBitmapLength` in `platform/freetype-layout.ts`.
/// Reject malformed native row lengths before allocating or copying.
pub fn free_type_bitmap_length(
    width: i64,
    height: i64,
    pitch: i64,
    pixel_mode: i64,
) -> Result<usize, String> {
    if width < 0 || height < 0 || !(-0x7fffffff..=0x7fffffff).contains(&pitch) {
        return Err("Invalid FreeType bitmap dimensions".to_string());
    }
    let row_bytes = match pixel_mode {
        0 => {
            if width != 0 && height != 0 {
                return Err("Nonempty FreeType bitmap has no pixel mode".to_string());
            }
            0
        }
        1 => (width as f64 / 8.0).ceil() as i64,
        2 | 5 | 6 => width,
        3 => (width as f64 / 4.0).ceil() as i64,
        4 => (width as f64 / 2.0).ceil() as i64,
        7 => width * 4,
        _ => return Err("Unsupported FreeType pixel mode".to_string()),
    };
    let length = pitch.abs() * height;
    if (height > 0 && pitch.abs() < row_bytes) || length > 64 * 1024 * 1024 {
        return Err("FreeType bitmap exceeds row or 64 MiB allocation bounds".to_string());
    }
    Ok(length as usize)
}

/// A native allocation copied from its lowest address must reverse negative-pitch rows.
pub fn normalize_free_type_bitmap_rows(
    bytes: &mut [u8],
    height: i64,
    pitch: i64,
) -> Result<(), String> {
    if !(-0x7fffffff..=0x7fffffff).contains(&pitch)
        || height < 0
        || bytes.len() as i64 != height * pitch.abs()
    {
        return Err("FreeType bitmap storage does not match its rows".to_string());
    }
    if pitch >= 0 || height < 2 {
        return Ok(());
    }
    let stride = -pitch as usize;
    let mut temporary = vec![0u8; stride];
    let (mut top, mut bottom) = (0usize, height as usize - 1);
    while top < bottom {
        temporary.copy_from_slice(&bytes[top * stride..(top + 1) * stride]);
        bytes.copy_within(bottom * stride..(bottom + 1) * stride, top * stride);
        bytes[bottom * stride..(bottom + 1) * stride].copy_from_slice(&temporary);
        top += 1;
        bottom -= 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
