// SPDX-License-Identifier: GPL-2.0-or-later
//! WAD2/WAD3 image archives (port of `src/formats/images/wad.ts`).

use crate::indexed::{decode_q1_mip_texture, decode_qpic, IndexedImage, Q1MipTexture};
use quake_foundation::reader::{BinaryError, BinaryReader};

/// `WadLump` in `formats/images/wad.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct WadLump {
    pub name: String,
    pub kind: i32,
    pub compression: i32,
    pub offset: i32,
    pub disk_size: i32,
    pub byte_length: i32,
    pub bytes: Vec<u8>,
}

/// `WadImageArchive` in `formats/images/wad.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct WadImageArchive {
    pub kind: String,
    pub lumps: Vec<WadLump>,
}

/// `WadImage` in `formats/images/wad.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum WadImage {
    Qpic {
        image: IndexedImage,
    },
    Miptex {
        texture: Q1MipTexture,
        palette: Option<Vec<u8>>,
    },
    Palette {
        colors: Vec<u8>,
    },
    Raw {
        lump: WadLump,
    },
}

/// `decodeWad` in `formats/images/wad.ts`.
pub fn decode_wad(bytes: &[u8], source: &str) -> Result<WadImageArchive, BinaryError> {
    let mut reader = BinaryReader::with_source(bytes, source);
    let kind = reader.fixed_byte_string(4)?;
    if kind != "WAD2" && kind != "WAD3" {
        return Err(BinaryError::new(source, 0, "Expected WAD2 or WAD3"));
    }
    let count = reader.i32()?;
    let offset = reader.i32()?;
    if count < 0 {
        return Err(BinaryError::new(source, 4, "Negative WAD lump count"));
    }
    let dir_bytes = (count as usize)
        .checked_mul(32)
        .ok_or_else(|| BinaryError::new(source, 4, "WAD directory size overflow"))?;
    if offset < 0 {
        // `BinaryError` offsets are unsigned; the negative directory
        // offsets the original prints cannot be represented.
        return Err(BinaryError::new(
            source,
            0,
            format!(
                "range of {} bytes exceeds {}-byte input",
                dir_bytes,
                bytes.len()
            ),
        ));
    }
    let mut directory = reader.section(offset as usize, dir_bytes)?;
    let mut lumps = Vec::new();
    for index in 0..count {
        let start = directory.i32()?;
        let disk_size = directory.i32()?;
        let byte_length = directory.i32()?;
        let kind = directory.u8()? as i32;
        let compression = directory.u8()? as i32;
        directory.skip(2)?;
        let name = directory.fixed_byte_string(16)?.to_ascii_lowercase();
        if byte_length < 0 {
            let err_off = (offset as usize)
                .saturating_add((index as usize).saturating_mul(32))
                .saturating_add(8);
            return Err(BinaryError::new(
                source,
                err_off,
                "Negative WAD decoded size",
            ));
        }
        if start < 0 || disk_size < 0 {
            // A negative lump start reports a range error at the lump.
            return Err(BinaryError::new(
                source,
                0,
                format!(
                    "range of {disk_size} bytes exceeds {}-byte input",
                    bytes.len()
                ),
            ));
        }
        let lump_bytes = reader
            .section(start as usize, disk_size as usize)?
            .bytes(disk_size as usize)?
            .to_vec();
        lumps.push(WadLump {
            name,
            kind,
            compression,
            offset: start,
            disk_size,
            byte_length,
            bytes: lump_bytes,
        });
    }
    Ok(WadImageArchive { kind, lumps })
}

/// `decodeWadImage` in `formats/images/wad.ts`.
pub fn decode_wad_image(
    archive: &WadImageArchive,
    lump: &WadLump,
    source: &str,
) -> Result<WadImage, BinaryError> {
    if lump.compression != 0 {
        return Err(BinaryError::new(
            source,
            lump.offset as usize,
            format!("WAD compression {} is unsupported", lump.compression),
        ));
    }
    if lump.disk_size != lump.byte_length {
        return Err(BinaryError::new(
            source,
            lump.offset as usize,
            "Uncompressed WAD lump size mismatch",
        ));
    }
    if lump.kind == 66 {
        return Ok(WadImage::Qpic {
            image: decode_qpic(&lump.bytes, &format!("{source}:{}", lump.name))?,
        });
    }
    if lump.kind == 68 || (archive.kind == "WAD3" && lump.kind == 67) {
        let texture = decode_q1_mip_texture(&lump.bytes, &format!("{source}:{}", lump.name))?;
        let mut palette = None;
        if archive.kind == "WAD3" {
            if let Q1MipTexture::Embedded { levels, .. } = &texture {
                let mut reader = BinaryReader::with_source(&lump.bytes, source);
                reader.seek(36)?;
                let end = (reader.u32()? as usize)
                    .checked_add(levels[3].pixels.len())
                    .ok_or_else(|| BinaryError::new(source, 36, "WAD3 palette offset overflow"))?;
                reader.seek(end)?;
                let count = reader.u16()?;
                if count != 256 {
                    return Err(BinaryError::new(
                        source,
                        end,
                        "WAD3 miptex requires 256 palette colors",
                    ));
                }
                palette = Some(reader.bytes(count as usize * 3)?.to_vec());
            }
        }
        return Ok(WadImage::Miptex { texture, palette });
    }
    if lump.kind == 64 && lump.bytes.len() == 768 {
        return Ok(WadImage::Palette {
            colors: lump.bytes.clone(),
        });
    }
    Ok(WadImage::Raw { lump: lump.clone() })
}
