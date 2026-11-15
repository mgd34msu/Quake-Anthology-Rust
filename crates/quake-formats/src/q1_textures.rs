// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 mip texture reading.
//! Port of `src/formats/q1-map/textures.ts` (`readTextures`,
//! `q1TextureRgba`).
//!
//! Adapted from the reference port miptex reading and FTE external mip
//! textures.

use quake_foundation::reader::BinaryReader;

/// One mip texture: external (name only) or embedded pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Q1MipTexture {
    External {
        name: String,
        width: u32,
        height: u32,
    },
    Embedded {
        name: String,
        width: u32,
        height: u32,
        quake64_shift: Option<u32>,
        levels: [Vec<u8>; 4],
    },
}

/// The texture lump: textures, header offsets, and mip offsets.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1TextureLump {
    pub textures: Vec<Option<Q1MipTexture>>,
    pub offsets: Vec<Option<i32>>,
    pub mip_offsets: Vec<Option<[u32; 4]>>,
}

/// `readTextures`: parse a miptex lump.
pub fn read_textures(reader: &mut BinaryReader<'_>, quake64: bool) -> Result<Q1TextureLump, String> {
    if reader.length() == 0 {
        return Ok(Q1TextureLump {
            textures: Vec::new(),
            offsets: Vec::new(),
            mip_offsets: Vec::new(),
        });
    }
    let count = reader.i32().map_err(|e| e.to_string())?;
    if count < 0 || count as usize > reader.remaining() / 4 {
        return Err(format!("invalid miptex count {count}"));
    }
    let mut offsets: Vec<Option<i32>> = Vec::new();
    for _ in 0..count {
        let offset = reader.i32().map_err(|e| e.to_string())?;
        if offset != -1 && offset < 4 + count * 4 {
            return Err("miptex overlaps offset table".to_string());
        }
        offsets.push(if offset == -1 { None } else { Some(offset) });
    }
    let mut textures: Vec<Option<Q1MipTexture>> = Vec::new();
    let mut mip_offsets: Vec<Option<[u32; 4]>> = Vec::new();
    for offset in offsets.iter().copied() {
        let Some(offset) = offset else {
            textures.push(None);
            mip_offsets.push(None);
            continue;
        };
        let offset = offset as usize;
        let header_size = if quake64 { 44 } else { 40 };
        let mut header = reader.section(offset, header_size).map_err(|e| e.to_string())?;
        let name = header.fixed_byte_string(16).map_err(|e| e.to_string())?;
        let width = header.u32().map_err(|e| e.to_string())?;
        let height = header.u32().map_err(|e| e.to_string())?;
        let quake64_shift = if quake64 {
            Some(header.u32().map_err(|e| e.to_string())?)
        } else {
            None
        };
        let mips = [
            header.u32().map_err(|e| e.to_string())?,
            header.u32().map_err(|e| e.to_string())?,
            header.u32().map_err(|e| e.to_string())?,
            header.u32().map_err(|e| e.to_string())?,
        ];
        mip_offsets.push(Some(mips));
        if width == 0 || height == 0 {
            return Err("zero-sized mip texture".to_string());
        }
        if !quake64 && mips.iter().all(|value| *value == 0) {
            textures.push(Some(Q1MipTexture::External { name, width, height }));
            continue;
        }
        let level = |mip_offset: u32, scale: u32| -> Result<Vec<u8>, String> {
            if quake64 && mip_offset == 0 {
                return Ok(Vec::new());
            }
            if (mip_offset as usize) < header_size {
                return Err("mip pixels overlap texture header".to_string());
            }
            let length = ((width / scale) * (height / scale)) as usize;
            let mut section = reader
                .section(offset + mip_offset as usize, length)
                .map_err(|e| e.to_string())?;
            Ok(section.bytes(length).map_err(|e| e.to_string())?.to_vec())
        };
        let levels = [
            level(if quake64 { header_size as u32 } else { mips[0] }, 1)?,
            level(mips[1], 2)?,
            level(mips[2], 4)?,
            level(mips[3], 8)?,
        ];
        textures.push(Some(Q1MipTexture::Embedded {
            name,
            width,
            height,
            quake64_shift,
            levels,
        }));
    }
    Ok(Q1TextureLump {
        textures,
        offsets,
        mip_offsets,
    })
}

/// `q1TextureRgba`: palette indices to RGBA without changing pixels.
pub fn q1_texture_rgba(pixels: &[u8], palette: &[u8], transparent_index: Option<u8>) -> Result<Vec<u8>, String> {
    if palette.len() != 768 {
        return Err(format!("Quake palette must contain 768 bytes, got {}", palette.len()));
    }
    let mut output = vec![0u8; pixels.len() * 4];
    let mut offset = 0;
    for pixel in pixels {
        let index = *pixel as usize * 3;
        output[offset] = palette[index];
        output[offset + 1] = palette[index + 1];
        output[offset + 2] = palette[index + 2];
        output[offset + 3] = if Some(*pixel) == transparent_index { 0 } else { 255 };
        offset += 4;
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn miptex(count: i32, offsets: &[i32], mut bodies: Vec<(usize, Vec<u8>)>) -> Vec<u8> {
        let mut bytes = vec![0u8; count as usize * 4 + 4];
        bytes[0..4].copy_from_slice(&count.to_le_bytes());
        for (index, offset) in offsets.iter().enumerate() {
            bytes[4 + index * 4..4 + index * 4 + 4].copy_from_slice(&offset.to_le_bytes());
        }
        for (offset, body) in bodies.drain(..) {
            if bytes.len() < offset + body.len() {
                bytes.resize(offset + body.len(), 0);
            }
            bytes[offset..offset + body.len()].copy_from_slice(&body);
        }
        bytes
    }

    fn header(name: &str, width: u32, height: u32, mips: [u32; 4]) -> Vec<u8> {
        let mut header = vec![0u8; 40];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[16..20].copy_from_slice(&width.to_le_bytes());
        header[20..24].copy_from_slice(&height.to_le_bytes());
        for (index, mip) in mips.iter().enumerate() {
            header[24 + index * 4..24 + index * 4 + 4].copy_from_slice(&mip.to_le_bytes());
        }
        header
    }

    #[test]
    fn empty_lump() {
        let empty: Vec<u8> = vec![];
        let mut reader = BinaryReader::new(&empty);
        let lump = read_textures(&mut reader, false).unwrap();
        assert!(lump.textures.is_empty());
    }

    #[test]
    fn rejects_overlapping_offsets() {
        let bytes = miptex(1, &[2], vec![]);
        let mut reader = BinaryReader::new(&bytes);
        assert_eq!(read_textures(&mut reader, false).unwrap_err(), "miptex overlaps offset table");
    }

    #[test]
    fn reads_external_texture() {
        let mut head = header("newclip", 16, 16, [0, 0, 0, 0]);
        let offset = 8;
        let bytes = miptex(1, &[offset as i32], vec![(offset, std::mem::take(&mut head))]);
        let mut reader = BinaryReader::new(&bytes);
        let lump = read_textures(&mut reader, false).unwrap();
        match &lump.textures[0] {
            Some(Q1MipTexture::External { name, width, height }) => {
                assert_eq!(name, "newclip");
                assert_eq!((*width, *height), (16, 16));
            }
            other => panic!("expected external, got {other:?}"),
        }
    }

    #[test]
    fn reads_embedded_levels() {
        let mut head = header("full", 2, 2, [40, 44, 45, 46]);
        let offset = 8;
        let pixels = vec![1u8, 2, 3, 4, 5, 6, 7, 8];
        let bytes = miptex(1, &[offset as i32], vec![(offset, std::mem::take(&mut head)), (offset + 40, pixels)]);
        let mut reader = BinaryReader::new(&bytes);
        let lump = read_textures(&mut reader, false).unwrap();
        match &lump.textures[0] {
            Some(Q1MipTexture::Embedded { levels, .. }) => {
                assert_eq!(levels[0], vec![1, 2, 3, 4]);
                assert_eq!(levels[1], vec![5]);
                assert_eq!(levels[2].len(), 0);
            }
            other => panic!("expected embedded, got {other:?}"),
        }
    }

    #[test]
    fn rgba_converts_palette() {
        let palette = vec![10u8; 768];
        let rgba = q1_texture_rgba(&[3, 4], &palette, Some(4)).unwrap();
        assert_eq!(rgba, vec![10, 10, 10, 255, 10, 10, 10, 0]);
        assert!(q1_texture_rgba(&[], &[0; 100], None).is_err());
    }
}
