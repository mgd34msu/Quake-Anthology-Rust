// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 font data (`fontInfo_t`) binary parser.
//! Pure core of `src/text/q3-font.ts` (`readFontData`, `parseFontData`):
//! 256 glyph records at stride 80 plus a scale and fixed name.
//! The async registry and FreeType generation stay host-side.

use quake_foundation::reader::{BinaryError, BinaryReader};

/// Exact `fontInfo_t` size.
pub const FONT_DATA_BYTES: usize = 20548;
/// Glyph records.
pub const GLYPH_COUNT: usize = 256;
/// Bytes per glyph record.
pub const GLYPH_STRIDE: usize = 80;

/// One glyph record (`GlyphMetrics` in `q3-font.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphMetrics {
    pub height: i32,
    pub top: i32,
    pub bottom: i32,
    pub pitch: i32,
    pub x_skip: i32,
    pub image_width: i32,
    pub image_height: i32,
    pub s: f32,
    pub t: f32,
    pub s2: f32,
    pub t2: f32,
    pub shader_name: String,
}

/// Font data (`FontData` in `q3-font.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct FontData {
    pub name: String,
    pub glyph_scale: f32,
    pub glyphs: Vec<GlyphMetrics>,
}

/// `readFontData`: exact-size parse with no semantic validation.
pub fn read_font_data(bytes: &[u8], source: &str) -> Result<FontData, BinaryError> {
    if bytes.len() != FONT_DATA_BYTES {
        return Err(BinaryError::new(source, 0, "fontInfo_t must contain exactly 20548 bytes"));
    }
    let mut reader = BinaryReader::with_source(bytes, source);
    let mut glyphs = Vec::with_capacity(GLYPH_COUNT);
    for _ in 0..GLYPH_COUNT {
        let height = reader.i32()?;
        let top = reader.i32()?;
        let bottom = reader.i32()?;
        let pitch = reader.i32()?;
        let x_skip = reader.i32()?;
        let image_width = reader.i32()?;
        let image_height = reader.i32()?;
        let s = reader.f32()?;
        let t = reader.f32()?;
        let s2 = reader.f32()?;
        let t2 = reader.f32()?;
        reader.i32()?;
        let shader_name = reader.fixed_byte_string(32)?;
        glyphs.push(GlyphMetrics {
            height,
            top,
            bottom,
            pitch,
            x_skip,
            image_width,
            image_height,
            s,
            t,
            s2,
            t2,
            shader_name,
        });
    }
    let glyph_scale = reader.f32()?;
    let name = reader.fixed_byte_string(64)?;
    Ok(FontData { name, glyph_scale, glyphs })
}

/// `parseFontData`: `readFontData` plus finite-float and dimension checks.
pub fn parse_font_data(bytes: &[u8], source: &str) -> Result<FontData, BinaryError> {
    let data = read_font_data(bytes, source)?;
    for (index, glyph) in data.glyphs.iter().enumerate() {
        for (component, value) in [glyph.s, glyph.t, glyph.s2, glyph.t2].iter().enumerate() {
            if !value.is_finite() {
                let offset = index * GLYPH_STRIDE + 28 + component * 4;
                return Err(BinaryError::new(source, offset, "non-finite float"));
            }
        }
        if glyph.height < 0 || glyph.pitch < 0 || glyph.image_width < 0 || glyph.image_height < 0 {
            return Err(BinaryError::new(source, index * GLYPH_STRIDE, "Negative glyph bitmap dimension"));
        }
    }
    if !data.glyph_scale.is_finite() {
        return Err(BinaryError::new(source, 20480, "non-finite float"));
    }
    if data.glyph_scale <= 0.0 {
        return Err(BinaryError::new(source, 20480, "Font scale must be positive"));
    }
    Ok(data)
}

#[cfg(test)]
mod q3_font_dat_tests {
    use super::*;

    fn make_font() -> Vec<u8> {
        let mut bytes = vec![0u8; FONT_DATA_BYTES];
        // Glyph 0: s = 0.25 at offset 28.
        bytes[28..32].copy_from_slice(&0.25f32.to_le_bytes());
        // Scale at 20480, name at 20484.
        bytes[20480..20484].copy_from_slice(&1.5f32.to_le_bytes());
        bytes[20484..20484 + b"fonts/fontImage_12.dat".len()].copy_from_slice(b"fonts/fontImage_12.dat");
        bytes
    }

    #[test]
    fn read_roundtrip() {
        let data = read_font_data(&make_font(), "<font>").unwrap();
        assert_eq!(data.glyphs.len(), 256);
        assert_eq!(data.glyphs[0].s, 0.25);
        assert_eq!(data.glyph_scale, 1.5);
        assert_eq!(data.name, "fonts/fontImage_12.dat");
    }

    #[test]
    fn rejects_size_and_dims() {
        assert!(read_font_data(&[0u8; 100], "<font>").is_err());
        let mut bad = make_font();
        bad[0..4].copy_from_slice(&(-1i32).to_le_bytes());
        assert!(parse_font_data(&bad, "<font>").is_err());
        let mut zero_scale = make_font();
        zero_scale[20480..20484].copy_from_slice(&0.0f32.to_le_bytes());
        assert!(parse_font_data(&zero_scale, "<font>").is_err());
        assert!(parse_font_data(&make_font(), "<font>").is_ok());
    }

    #[test]
    fn rejects_nonfinite() {
        let mut bad = make_font();
        bad[28..32].copy_from_slice(&f32::INFINITY.to_le_bytes());
        assert!(parse_font_data(&bad, "<font>").is_err());
    }
}
