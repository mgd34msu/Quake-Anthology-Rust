// SPDX-License-Identifier: GPL-2.0-or-later
//! BMP image codec (port of `src/formats/images/bmp.ts`).

use crate::tga::image_size_allowed;
use quake_foundation::reader::{BinaryError, BinaryReader};

/// `BmpImage` in `formats/images/bmp.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct BmpImage {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    pub indexed: Option<IndexedBmp>,
}

/// Indexed detail in `formats/images/bmp.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexedBmp {
    pub indices: Vec<u8>,
    pub palette: Vec<u8>,
}

/// `decodeBmp` in `formats/images/bmp.ts`.
pub fn decode_bmp(bytes: &[u8], source: &str) -> Result<BmpImage, BinaryError> {
    let mut reader = BinaryReader::with_source(bytes, source);
    reader.expect_magic("BM")?;
    reader.skip(8)?;
    let offset = reader.u32()? as usize;
    let header = reader.u32()?;
    let width = reader.i32()?;
    let signed_height = reader.i32()?;
    let planes = reader.u16()?;
    let depth = reader.u16()?;
    let compression = reader.u32()?;
    reader.skip(12)?;
    let mut color_count = reader.u32()? as usize;
    reader.skip(4)?;
    let height = (signed_height as i64).abs() as usize;
    if header != 40 || planes != 1 || compression != 0 || ![8u16, 24, 32].contains(&depth) {
        return Err(BinaryError::new(
            source,
            14,
            "BMP requires BITMAPINFOHEADER, BI_RGB and 8/24/32-bit pixels",
        ));
    }
    if !image_size_allowed(width as i64, height as i64) {
        return Err(BinaryError::new(source, 18, "Invalid BMP dimensions"));
    }
    let width = width as usize;
    let mut palette: Option<Vec<u8>> = None;
    if depth == 8 {
        if color_count == 0 {
            color_count = 256;
        }
        if color_count > 256 {
            return Err(BinaryError::new(
                source,
                46,
                "BMP palette has too many entries",
            ));
        }
        let mut colors = vec![0u8; color_count * 3];
        for entry in 0..color_count {
            let b = reader.u8()?;
            let g = reader.u8()?;
            let r = reader.u8()?;
            reader.skip(1)?;
            colors[entry * 3] = r;
            colors[entry * 3 + 1] = g;
            colors[entry * 3 + 2] = b;
        }
        palette = Some(colors);
    }
    if offset < reader.offset() {
        return Err(BinaryError::new(
            source,
            offset,
            "BMP pixels overlap the header or palette",
        ));
    }
    let stride = (width * depth as usize + 31) / 32 * 4;
    let data = reader.section(offset, stride * height)?.data().to_vec();
    let mut pixels = vec![0u8; width * height * 4];
    let mut indices: Option<Vec<u8>> = palette.as_ref().map(|_| vec![0u8; width * height]);
    for row in 0..height {
        for x in 0..width {
            let index = if signed_height < 0 {
                row * width + x
            } else {
                (height - row - 1) * width + x
            };
            let at = row * stride + x * (depth as usize) / 8;
            if let (Some(colors), Some(indices)) = (&palette, indices.as_mut()) {
                let color = data[at];
                if color as usize >= color_count {
                    return Err(BinaryError::new(
                        source,
                        offset + at,
                        "BMP palette index out of range",
                    ));
                }
                indices[index] = color;
                let color = color as usize * 3;
                pixels[index * 4] = colors[color];
                pixels[index * 4 + 1] = colors[color + 1];
                pixels[index * 4 + 2] = colors[color + 2];
                pixels[index * 4 + 3] = 255;
            } else {
                pixels[index * 4] = data[at + 2];
                pixels[index * 4 + 1] = data[at + 1];
                pixels[index * 4 + 2] = data[at];
                pixels[index * 4 + 3] = if depth == 32 { data[at + 3] } else { 255 };
            }
        }
    }
    Ok(BmpImage {
        width,
        height,
        pixels,
        indexed: match (indices, palette) {
            (Some(indices), Some(palette)) => Some(IndexedBmp { indices, palette }),
            _ => None,
        },
    })
}

#[cfg(test)]
mod tests;
