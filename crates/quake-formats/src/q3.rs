// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 LoadPCX/LoadPCX32/LoadBMP (port of
//! `src/formats/images/q3-pcx.ts` and `q3-bmp.ts`, from id Software
//! tr_image.c).

use crate::tga::TgaData;
use quake_foundation::reader::{BinaryError, BinaryReader};

/// Header rejection (`PcxRejection` in `formats/images/q3-pcx.ts`): the
/// source PRINT_ALL/null outcome, not an error.
#[derive(Clone, Debug, PartialEq)]
pub struct PcxRejection {
    pub message: String,
}

/// `IndexedPcxImage` in `formats/images/q3-pcx.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexedPcxImage {
    pub width: usize,
    pub height: usize,
    pub indices: Vec<u8>,
    pub palette: Vec<u8>,
}

/// Header rejection is the source PRINT_ALL/null outcome. Unsafe source
/// memory accesses throw BinaryError for the caller's malformed-input
/// policy.
pub fn decode_pcx_indexed(
    bytes: &[u8],
    source: &str,
) -> Result<Result<IndexedPcxImage, PcxRejection>, BinaryError> {
    let mut reader = BinaryReader::with_source(bytes, source);
    if reader.length() < 12 {
        return Err(BinaryError::new(source, 0, "truncated PCX header"));
    }
    let manufacturer = reader.u8()?;
    let version = reader.u8()?;
    let encoding = reader.u8()?;
    let bits_per_pixel = reader.u8()?;
    reader.skip(4)?;
    // qfiles.h uses unsigned shorts; Linux !idppc LittleShort is an empty macro.
    let xmax = reader.u16()? as usize;
    let ymax = reader.u16()? as usize;
    let width = xmax + 1;
    let height = ymax + 1;
    if manufacturer != 0x0a
        || version != 5
        || encoding != 1
        || bits_per_pixel != 8
        || xmax >= 1024
        || ymax >= 1024
    {
        return Ok(Err(PcxRejection {
            message: format!("Bad pcx file {source} ({width} x {height}) ({xmax} x {ymax})\n"),
        }));
    }
    if reader.length() < 768 {
        return Err(BinaryError::new(
            source,
            reader.length() - 768,
            "PCX palette precedes input",
        ));
    }
    let mut indices = vec![0u8; width * height];
    let palette = reader
        .section(reader.length() - 768, 768)?
        .bytes(768)?
        .to_vec();
    reader.seek(128)?;
    for y in 0..height {
        let mut x = 0usize;
        while x < width {
            let packet_offset = reader.offset();
            let mut data_byte = reader.u8()?;
            let mut run_length = 1usize;
            if (data_byte & 0xc0) == 0xc0 {
                run_length = (data_byte & 0x3f) as usize;
                data_byte = reader.u8()?;
            }
            let destination = y * width + x;
            if run_length > indices.len() - destination {
                return Err(BinaryError::new(
                    source,
                    packet_offset,
                    "PCX RLE packet overruns image allocation",
                ));
            }
            // The source permits a run to cross a row; the next row restarts at x=0
            // and overwrites those cells. It never skips bytes_per_line padding.
            indices[destination..destination + run_length].fill(data_byte);
            x += run_length;
        }
    }
    Ok(Ok(IndexedPcxImage {
        width,
        height,
        indices,
        palette,
    }))
}

/// `expandPcx` in `formats/images/q3-pcx.ts`.
pub fn expand_pcx(image: &IndexedPcxImage) -> TgaData {
    let mut pixels = vec![0u8; image.indices.len() * 4];
    let mut destination = 0usize;
    for &index in &image.indices {
        let base = index as usize * 3;
        pixels[destination] = image.palette[base];
        pixels[destination + 1] = image.palette[base + 1];
        pixels[destination + 2] = image.palette[base + 2];
        pixels[destination + 3] = 255;
        destination += 4;
    }
    TgaData {
        width: image.width,
        height: image.height,
        pixels,
    }
}

/// `decodePcx` in `formats/images/q3-pcx.ts`.
pub fn decode_pcx(
    bytes: &[u8],
    source: &str,
) -> Result<Result<TgaData, PcxRejection>, BinaryError> {
    match decode_pcx_indexed(bytes, source)? {
        Ok(image) => Ok(Ok(expand_pcx(&image))),
        Err(rejection) => Ok(Err(rejection)),
    }
}

/// The source caller must dispatch this message through ERR_DROP.
#[derive(Clone, Debug, PartialEq)]
pub struct BmpDropError {
    pub source: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BmpError {
    Drop(BmpDropError),
    Binary(BinaryError),
}

/// `decodeBmp` in `formats/images/q3-bmp.ts` (historical 32-bit LoadBMP
/// profile, including its offset and row-order quirks).
pub fn decode_bmp(bytes: &[u8], source: &str) -> Result<TgaData, BmpError> {
    let mut reader = BinaryReader::with_source(bytes, source);
    let binary = |error: BinaryError| BmpError::Binary(error);
    let id0 = reader.u8().map_err(binary)?;
    let id1 = reader.u8().map_err(binary)?;
    let file_size = reader.u32().map_err(binary)?;
    reader.skip(12).map_err(binary)?; // Reserved field, pixel offset and DIB header size are unused.
    let width = reader.i32().map_err(binary)? as i64;
    let signed_height = reader.i32().map_err(binary)? as i64;
    reader.skip(2).map_err(binary)?; // Planes is unused.
    let bits_per_pixel = reader.u16().map_err(binary)?;
    let compression = reader.u32().map_err(binary)?;
    reader.skip(20).map_err(binary)?; // Data size, resolution and color counts are unused.

    // C copies 1024 bytes unconditionally, even beyond short truecolor inputs.
    // Only 8-bit pixels consume that palette; omit the unused unsafe copy.
    let palette: Option<Vec<u8>> = if bits_per_pixel == 8 {
        Some(reader.bytes(1024).map_err(binary)?.to_vec())
    } else {
        None
    };

    if id0 != 66 || id1 != 77 {
        return Err(BmpError::Drop(BmpDropError {
            source: source.to_string(),
            message: format!("LoadBMP: only Windows-style BMP files supported ({source})\n"),
        }));
    }
    if file_size as usize != bytes.len() {
        return Err(BmpError::Drop(BmpDropError {
            source: source.to_string(),
            message: format!(
                "LoadBMP: header size does not match file size ({} vs. {}) ({source})\n",
                file_size as i32,
                bytes.len()
            ),
        }));
    }
    if compression != 0 {
        return Err(BmpError::Drop(BmpDropError {
            source: source.to_string(),
            message: format!("LoadBMP: only uncompressed BMP files supported ({source})\n"),
        }));
    }
    if bits_per_pixel < 8 {
        return Err(BmpError::Drop(BmpDropError {
            source: source.to_string(),
            message: format!("LoadBMP: monochrome and 4-bit BMP files not supported ({source})\n"),
        }));
    }

    // Negative width and negating INT_MIN escape the source's defined allocation profile.
    if width < 0 {
        return Err(binary(BinaryError::new(
            source,
            18,
            format!("negative BMP width {width}"),
        )));
    }
    if signed_height == -0x8000_0000 {
        return Err(binary(BinaryError::new(
            source,
            22,
            "BMP height negation overflows signed 32-bit source arithmetic",
        )));
    }
    let height = signed_height.unsigned_abs() as usize;
    let width = width as usize;
    let output_length: usize = match width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
    {
        Some(length) => length,
        None => {
            return Err(binary(BinaryError::new(
                source,
                18,
                "decoded BMP size overflows signed 32-bit source allocation arithmetic",
            )));
        }
    };
    if output_length > 0x7fff_ffff_usize {
        return Err(binary(BinaryError::new(source, 18, format!("decoded BMP size {output_length} overflows signed 32-bit source allocation arithmetic"))));
    }
    // The source never reaches its pixel-size switch for an empty image.
    if output_length == 0 {
        return Ok(TgaData {
            width,
            height,
            pixels: Vec::new(),
        });
    }
    if bits_per_pixel == 16 {
        return Err(binary(BinaryError::new(
            source,
            28,
            "16-bit LoadBMP source path reads uninitialized output and writes beyond its allocation; unsupported source-indeterminate pixels",
        )));
    }
    if bits_per_pixel != 8 && bits_per_pixel != 24 && bits_per_pixel != 32 {
        return Err(BmpError::Drop(BmpDropError {
            source: source.to_string(),
            message: format!("LoadBMP: illegal pixel_size '{bits_per_pixel}' in file '{source}'\n"),
        }));
    }
    let required_bytes = width * height * (bits_per_pixel as usize / 8);
    if reader.remaining() < required_bytes {
        return Err(binary(BinaryError::new(
            source,
            reader.offset(),
            "truncated BMP pixel data",
        )));
    }

    let mut pixels = vec![0u8; output_length];
    // Negative source heights still use this bottom-up traversal. Rows are packed.
    for row in (0..height).rev() {
        let mut destination = row * width * 4;
        for _ in 0..width {
            if let Some(palette) = &palette {
                let index = reader.u8().map_err(binary)? as usize * 4;
                pixels[destination] = palette[index + 2];
                pixels[destination + 1] = palette[index + 1];
                pixels[destination + 2] = palette[index];
                pixels[destination + 3] = 255;
                destination += 4;
            } else {
                let blue = reader.u8().map_err(binary)?;
                let green = reader.u8().map_err(binary)?;
                let red = reader.u8().map_err(binary)?;
                pixels[destination] = red;
                pixels[destination + 1] = green;
                pixels[destination + 2] = blue;
                pixels[destination + 3] = if bits_per_pixel == 32 {
                    reader.u8().map_err(binary)?
                } else {
                    255
                };
                destination += 4;
            }
        }
    }
    Ok(TgaData {
        width,
        height,
        pixels,
    })
}
