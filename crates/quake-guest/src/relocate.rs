// SPDX-License-Identifier: GPL-2.0-or-later
//! PE base relocation.
//! Port of `src/guest/pe/loader.ts` relocation subset.

use crate::map::MappedImage;

pub const IMAGE_REL_BASED_HIGHLOW: u16 = 3;
pub const IMAGE_REL_BASED_DIR64: u16 = 10;

/// Applies HIGHLOW/DIR64 relocations to a mapped image.
/// Unsupported types fail closed like the TS loader.
pub fn apply_relocations(
    image: &mut MappedImage,
    reloc_rva: u32,
    reloc_size: u32,
    delta: i64,
) -> Result<(), String> {
    if delta == 0 {
        return Ok(());
    }
    let mut offset = reloc_rva as usize;
    let end = offset + reloc_size as usize;
    while offset + 8 <= end && offset + 8 <= image.bytes.len() {
        let page = u32::from_le_bytes([
            image.bytes[offset],
            image.bytes[offset + 1],
            image.bytes[offset + 2],
            image.bytes[offset + 3],
        ]);
        let block_size = u32::from_le_bytes([
            image.bytes[offset + 4],
            image.bytes[offset + 5],
            image.bytes[offset + 6],
            image.bytes[offset + 7],
        ]) as usize;
        if block_size < 8 || offset + block_size > end {
            return Err("Invalid relocation block".to_string());
        }
        let count = (block_size - 8) / 2;
        for i in 0..count {
            let entry_offset = offset + 8 + i * 2;
            let entry =
                u16::from_le_bytes([image.bytes[entry_offset], image.bytes[entry_offset + 1]]);
            let reloc_type = (entry >> 12) & 0xF;
            let reloc_offset = (entry & 0xFFF) as usize;
            let address = (page as usize) + reloc_offset;
            match reloc_type {
                0 => continue, // ABSOLUTE padding
                IMAGE_REL_BASED_HIGHLOW => {
                    if address + 4 > image.bytes.len() {
                        return Err("Relocation out of bounds".to_string());
                    }
                    let value = i32::from_le_bytes([
                        image.bytes[address],
                        image.bytes[address + 1],
                        image.bytes[address + 2],
                        image.bytes[address + 3],
                    ]);
                    let relocated = (value as i64 + delta) as i32;
                    image.bytes[address..address + 4].copy_from_slice(&relocated.to_le_bytes());
                }
                IMAGE_REL_BASED_DIR64 => {
                    if address + 8 > image.bytes.len() {
                        return Err("Relocation out of bounds".to_string());
                    }
                    let value = i64::from_le_bytes([
                        image.bytes[address],
                        image.bytes[address + 1],
                        image.bytes[address + 2],
                        image.bytes[address + 3],
                        image.bytes[address + 4],
                        image.bytes[address + 5],
                        image.bytes[address + 6],
                        image.bytes[address + 7],
                    ]);
                    let relocated = value + delta;
                    image.bytes[address..address + 8].copy_from_slice(&relocated.to_le_bytes());
                }
                other => return Err(format!("Unsupported relocation type {}", other)),
            }
        }
        offset += block_size;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_delta_is_noop() {
        let mut image = MappedImage {
            image_base: 0x400000,
            bytes: vec![0u8; 16],
        };
        assert!(apply_relocations(&mut image, 0, 0, 0).is_ok());
    }

    #[test]
    fn rejects_truncated_table() {
        let mut image = MappedImage {
            image_base: 0x400000,
            bytes: vec![0u8; 16],
        };
        // block_size < 8 is invalid when delta != 0.
        assert!(apply_relocations(&mut image, 0, 8, 0x1000).is_err());
    }
}
