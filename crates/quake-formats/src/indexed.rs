// SPDX-License-Identifier: GPL-2.0-or-later
//! Indexed (Quake) image decoders (port of
//! `src/formats/images/indexed.ts`, from Q1 model.c/wad.c and Q2
//! gl_image.c/qfiles.h).

use quake_foundation::reader::{BinaryError, BinaryReader, BinaryWriter};

/// `IndexedImage` in `formats/images/indexed.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexedImage {
    pub width: usize,
    pub height: usize,
    pub indices: Vec<u8>,
}

/// `PcxImage` in `formats/images/indexed.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PcxImage {
    pub width: usize,
    pub height: usize,
    pub indices: Vec<u8>,
    pub palette: Option<Vec<u8>>,
}

/// `MipLevels` payload in `formats/images/indexed.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct MipLevel {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// `Q1MipTexture` in `formats/images/indexed.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1MipTexture {
    Embedded {
        name: String,
        width: usize,
        height: usize,
        levels: [MipLevel; 4],
    },
    External {
        name: String,
        width: usize,
        height: usize,
    },
}

/// `WalImage` in `formats/images/indexed.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct WalImage {
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub levels: [MipLevel; 4],
    pub animation: String,
    pub flags: i32,
    pub contents: i32,
    pub value: i32,
}

fn dimensions(width: i64, height: i64, source: &str) -> Result<usize, BinaryError> {
    let count = width * height;
    if width <= 0 || height <= 0 || count > 0x7fff_ffff {
        return Err(BinaryError::new(
            source,
            0,
            format!("Invalid image dimensions {width}x{height}"),
        ));
    }
    Ok(count as usize)
}

fn mip_level(
    reader: &BinaryReader,
    width: i64,
    height: i64,
    offset: u32,
    minimum: u32,
) -> Result<MipLevel, BinaryError> {
    if offset < minimum {
        return Err(BinaryError::new(
            reader.source(),
            offset as usize,
            "Mip data overlaps the header",
        ));
    }
    let count = dimensions(width, height, reader.source())?;
    let mut section = reader.section(offset as usize, count)?;
    let pixels = section.bytes(count)?.to_vec();
    Ok(MipLevel {
        width: width as usize,
        height: height as usize,
        pixels,
    })
}

/// `decodeQ1MipTexture` in `formats/images/indexed.ts`.
pub fn decode_q1_mip_texture(bytes: &[u8], source: &str) -> Result<Q1MipTexture, BinaryError> {
    let mut reader = BinaryReader::with_source(bytes, source);
    let name = reader.fixed_byte_string(16)?;
    let width = reader.u32()? as i64;
    let height = reader.u32()? as i64;
    dimensions(width, height, source)?;
    if width % 16 != 0 || height % 16 != 0 {
        return Err(BinaryError::new(
            source,
            16,
            "Q1 mip dimensions must be multiples of 16",
        ));
    }
    let a = reader.u32()?;
    let b = reader.u32()?;
    let c = reader.u32()?;
    let d = reader.u32()?;
    if a == 0 && b == 0 && c == 0 && d == 0 {
        return Ok(Q1MipTexture::External {
            name,
            width: width as usize,
            height: height as usize,
        });
    }
    Ok(Q1MipTexture::Embedded {
        name,
        width: width as usize,
        height: height as usize,
        levels: [
            mip_level(&reader, width, height, a, 40)?,
            mip_level(&reader, width / 2, height / 2, b, 40)?,
            mip_level(&reader, width / 4, height / 4, c, 40)?,
            mip_level(&reader, width / 8, height / 8, d, 40)?,
        ],
    })
}

/// `decodeWal` in `formats/images/indexed.ts`.
pub fn decode_wal(bytes: &[u8], source: &str) -> Result<WalImage, BinaryError> {
    let mut reader = BinaryReader::with_source(bytes, source);
    let name = reader.fixed_byte_string(32)?;
    let width = reader.u32()? as i64;
    let height = reader.u32()? as i64;
    dimensions(width, height, source)?;
    let a = reader.u32()?;
    let b = reader.u32()?;
    let c = reader.u32()?;
    let d = reader.u32()?;
    let animation = reader.fixed_byte_string(32)?;
    let flags = reader.i32()?;
    let contents = reader.i32()?;
    let value = reader.i32()?;
    Ok(WalImage {
        name,
        width: width as usize,
        height: height as usize,
        animation,
        flags,
        contents,
        value,
        levels: [
            mip_level(&reader, width, height, a, 100)?,
            mip_level(&reader, (width >> 1).max(1), (height >> 1).max(1), b, 100)?,
            mip_level(&reader, (width >> 2).max(1), (height >> 2).max(1), c, 100)?,
            mip_level(&reader, (width >> 3).max(1), (height >> 3).max(1), d, 100)?,
        ],
    })
}

/// `decodeQpic` in `formats/images/indexed.ts`.
pub fn decode_qpic(bytes: &[u8], source: &str) -> Result<IndexedImage, BinaryError> {
    let mut reader = BinaryReader::with_source(bytes, source);
    let width = reader.i32()? as i64;
    let height = reader.i32()? as i64;
    let count = dimensions(width, height, source)?;
    Ok(IndexedImage {
        width: width as usize,
        height: height as usize,
        indices: reader.bytes(count)?.to_vec(),
    })
}

/// `decodePcx` in `formats/images/indexed.ts`.
pub fn decode_pcx(bytes: &[u8], source: &str) -> Result<PcxImage, BinaryError> {
    let mut reader = BinaryReader::with_source(bytes, source);
    if reader.u8()? != 10 || reader.u8()? != 5 || reader.u8()? != 1 || reader.u8()? != 8 {
        return Err(BinaryError::new(
            source,
            0,
            "Expected version 5, RLE, 8-bit PCX",
        ));
    }
    let xmin = reader.u16()? as i64;
    let ymin = reader.u16()? as i64;
    let xmax = reader.u16()? as i64;
    let ymax = reader.u16()? as i64;
    let width = xmax - xmin + 1;
    let height = ymax - ymin + 1;
    let count = dimensions(width, height, source)?;
    reader.seek(65)?;
    let planes = reader.u8()?;
    let bytes_per_line = reader.u16()? as usize;
    if planes != 1 || bytes_per_line < width as usize {
        return Err(BinaryError::new(
            source,
            65,
            "Expected single-plane PCX with a complete scanline",
        ));
    }
    let palette_offset = bytes.len() as i64 - 769;
    let has_palette = palette_offset >= 128 && bytes[palette_offset as usize] == 12;
    let mut encoded = reader.section(
        128,
        (if has_palette {
            palette_offset
        } else {
            bytes.len() as i64
        } - 128) as usize,
    )?;
    let mut indices = vec![0u8; count];
    let width_usize = width as usize;
    let height_usize = height as usize;
    for y in 0..height_usize {
        let mut x = 0usize;
        while x < bytes_per_line {
            let mut value = encoded.u8()?;
            let mut count = 1usize;
            if (value & 192) == 192 {
                count = (value & 63) as usize;
                value = encoded.u8()?;
            }
            if count == 0 || count > bytes_per_line - x {
                return Err(BinaryError::new(
                    source,
                    encoded.offset() + 128,
                    "PCX run exceeds its scanline",
                ));
            }
            if x < width_usize {
                let end = y * width_usize + width_usize.min(x + count);
                indices[y * width_usize + x..end].fill(value);
            }
            x += count;
        }
    }
    Ok(PcxImage {
        width: width_usize,
        height: height_usize,
        indices,
        palette: if has_palette {
            Some(bytes[palette_offset as usize + 1..palette_offset as usize + 769].to_vec())
        } else {
            None
        },
    })
}

/// `encodePcx` in `formats/images/indexed.ts`. Error kinds: RangeError.
pub fn encode_pcx(image: &IndexedImage, palette: &[u8]) -> Result<Vec<u8>, String> {
    dimensions(image.width as i64, image.height as i64, "PCX output")
        .map_err(|error| error.to_string())?;
    if image.width > 65534
        || image.height > 65536
        || image.indices.len() != image.width * image.height
        || palette.len() != 768
    {
        return Err("Invalid PCX output dimensions or palette".to_string());
    }
    let stride = (image.width + 1) & !1;
    let mut writer = BinaryWriter::new(128 + stride * image.height * 2 + 769);
    writer.bytes(&[10, 5, 1, 8]).map_err(|error| error)?;
    writer.u16(0).map_err(|error| error)?;
    writer.u16(0).map_err(|error| error)?;
    writer
        .u16((image.width - 1) as u16)
        .map_err(|error| error)?;
    writer
        .u16((image.height - 1) as u16)
        .map_err(|error| error)?;
    writer.u16(image.width as u16).map_err(|error| error)?;
    writer
        .u16(image.height.min(65535) as u16)
        .map_err(|error| error)?;
    writer.bytes(&[0u8; 49]).map_err(|error| error)?;
    writer.u8(1).map_err(|error| error)?;
    writer.u16(stride as u16).map_err(|error| error)?;
    writer.u16(1).map_err(|error| error)?;
    writer.bytes(&[0u8; 58]).map_err(|error| error)?;
    for y in 0..image.height {
        for x in 0..stride {
            let value = if x < image.width {
                image.indices[y * image.width + x]
            } else {
                0
            };
            if (value & 192) == 192 {
                writer.u8(193).map_err(|error| error)?;
            }
            writer.u8(value).map_err(|error| error)?;
        }
    }
    writer.u8(12).map_err(|error| error)?;
    writer.bytes(palette).map_err(|error| error)?;
    Ok(writer.finish().to_vec())
}

/// `decodeLit` in `formats/images/indexed.ts`.
pub fn decode_lit(
    bytes: &[u8],
    expected_samples: Option<usize>,
    source: &str,
) -> Result<Vec<u8>, BinaryError> {
    let mut reader = BinaryReader::with_source(bytes, source);
    reader.expect_magic("QLIT")?;
    if reader.i32()? != 1 {
        return Err(BinaryError::new(
            source,
            4,
            "Only QLIT version 1 is supported",
        ));
    }
    if reader.remaining() % 3 != 0
        || expected_samples.is_some_and(|samples| reader.remaining() != samples * 3)
    {
        return Err(BinaryError::new(
            source,
            8,
            "QLIT sample count does not match lighting",
        ));
    }
    Ok(reader.bytes(reader.remaining())?.to_vec())
}

#[cfg(test)]
mod tests;
