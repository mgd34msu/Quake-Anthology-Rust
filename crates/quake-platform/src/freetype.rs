// SPDX-License-Identifier: GPL-2.0-or-later
//! FreeType glyph validation + outline geometry (pure core of
//! `src/platform/freetype.ts`; the native `libfreetype` FFI calls stay
//! host-side). Outline raster metrics follow id Software's
//! `code/renderer/tr_font.c`.

use crate::freetype_layout::FreeTypeLayout;

/// `FreeTypeError` in `platform/freetype.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct FreeTypeError {
    pub operation: String,
    pub code: i32,
}

impl std::fmt::Display for FreeTypeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} failed with FreeType error {}",
            self.operation, self.code
        )
    }
}

impl std::error::Error for FreeTypeError {}

/// `FontGlyphBitmap` geometry fields (pixels are native output).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutlineGeometry {
    pub left: i64,
    pub right: i64,
    pub top: i64,
    pub bottom: i64,
    pub width: i64,
    pub height: i64,
    pub pitch: i64,
    pub result_top: i64,
    pub result_bottom: i64,
    pub x_skip: i64,
}

/// `createFace` size validation in `platform/freetype.ts`.
pub fn validate_face_size(size: i64) -> Result<(), String> {
    if !(1..=0x1ff_ffff).contains(&size) {
        return Err("FreeType size must be a positive int32 26.6 pixel size".to_string());
    }
    Ok(())
}

/// `createFace` byte-length validation in `platform/freetype.ts`.
pub fn validate_face_length(byte_len: i64) -> Result<(), String> {
    if byte_len > 0x7fff_ffff {
        return Err("FreeType font exceeds signed long length".to_string());
    }
    Ok(())
}

/// `glyphIndex` code-point validation in `platform/freetype.ts`: a Unicode
/// scalar value (surrogates excluded).
pub fn validate_code_point(code: i64) -> Result<(), String> {
    if !(0..=0x10_ffff).contains(&code) || (0xd800..=0xdfff).contains(&code) {
        return Err("FreeType code point must be a Unicode scalar value".to_string());
    }
    Ok(())
}

/// `copy` native-memory range check in `platform/freetype.ts`.
pub fn validate_native_range(address: u64, length: usize) -> Result<(), String> {
    if address == 0 || address.checked_add(length as u64).is_none() {
        return Err("Invalid FreeType native memory range".to_string());
    }
    Ok(())
}

fn ceil_div(value: i128, divisor: i128) -> i128 {
    // Math.ceil(value / divisor) for positive divisor: i128 `/` truncates
    // toward zero, which is already ceil for negatives.
    if value >= 0 {
        (value + divisor - 1) / divisor
    } else {
        value / divisor
    }
}

fn floor_div(value: i128, divisor: i128) -> i128 {
    value.div_euclid(divisor)
}

/// Outline raster geometry from `renderGlyph` in `platform/freetype.ts`:
/// the padded pitch and the source `top`/`xSkip` of tr_font.c. Inputs are
/// 26.6 fixed-point metrics; `result_top`/`result_bottom`/`x_skip` are the
/// emitted bitmap fields (note `bottom` is the raw 26.6 value).
pub fn outline_geometry(
    width26: i64,
    height26: i64,
    bearing_x: i64,
    bearing_y: i64,
    advance_x26: i64,
) -> Result<OutlineGeometry, String> {
    let exceeds = || "FreeType outline translation exceeds source int32".to_string();
    // i128 intermediates: TS doubles never overflow here; i64 could.
    let bearing_x = i128::from(bearing_x);
    let bearing_y = i128::from(bearing_y);
    let left = floor_div(bearing_x, 64) * 64;
    let right = ceil_div(bearing_x + i128::from(width26), 64) * 64;
    let top = ceil_div(bearing_y, 64) * 64;
    let bottom = floor_div(bearing_y - i128::from(height26), 64) * 64;
    if width26 < 0
        || height26 < 0
        || !(-0x8000_0000..=0x7fff_ffff).contains(&(-left))
        || !(-0x8000_0000..=0x7fff_ffff).contains(&(-bottom))
    {
        return Err(exceeds());
    }
    let width = (right - left) / 64;
    let height = (top - bottom) / 64;
    let pitch = ceil_div(width, 4) * 4;
    let to_i64 = |value: i128| i64::try_from(value).map_err(|_| exceeds());
    Ok(OutlineGeometry {
        left: to_i64(left)?,
        right: to_i64(right)?,
        top: to_i64(top)?,
        bottom: to_i64(bottom)?,
        width: to_i64(width)?,
        height: to_i64(height)?,
        pitch: to_i64(pitch)?,
        result_top: to_i64(floor_div(bearing_y, 64) + 1)?,
        result_bottom: to_i64(bottom)?,
        x_skip: to_i64(floor_div(i128::from(advance_x26), 64) + 1)?,
    })
}

/// Advance-metric offsets from `renderBitmap`'s slot reads.
pub fn bitmap_advance_offset(layout: &FreeTypeLayout) -> usize {
    layout.slot_format - 2 * layout.long_bytes as usize
}

/// Bitmap field offsets from `renderBitmap`.
pub fn bitmap_field_offset(layout: &FreeTypeLayout) -> usize {
    layout.slot_bitmap
}

#[cfg(test)]
mod tests;
