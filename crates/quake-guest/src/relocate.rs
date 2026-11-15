// SPDX-License-Identifier: GPL-2.0-or-later
//! PE base relocation.
//! Port of `relocate` in `src/guest/pe/loader.ts`.

use crate::map::MappedImage;
use crate::pe::PeFile;

pub const IMAGE_REL_BASED_HIGH: u16 = 1;
pub const IMAGE_REL_BASED_LOW: u16 = 2;
pub const IMAGE_REL_BASED_HIGHLOW: u16 = 3;
pub const IMAGE_REL_BASED_HIGHADJ: u16 = 4;
pub const IMAGE_REL_BASED_DIR64: u16 = 10;

struct Patch {
    rva: usize,
    width: usize,
    value: u64,
}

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

fn reloc_u16(image: &[u8], at: usize) -> Result<u16, String> {
    image
        .get(at..at + 2)
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        .ok_or_else(|| "PE relocation: truncated".to_string())
}

fn reloc_u32(image: &[u8], at: usize) -> Result<u32, String> {
    image
        .get(at..at + 4)
        .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
        .ok_or_else(|| "PE relocation: truncated".to_string())
}

/// `ImageReader.range` coverage: the range must lie in the headers or
/// in one mapped section, not across an unmapped gap.
fn range_check(image: &[u8], file: &PeFile, rva: usize, size: usize) -> Result<(), String> {
    if rva > image.len() || size > image.len() - rva {
        return Err(format!(
            "PE relocation: range {rva}+{size} exceeds {}",
            image.len()
        ));
    }
    if size == 0 {
        return Ok(());
    }
    let mut at = rva as u32;
    let end = (rva + size) as u32;
    if at < file.header_size {
        at = (rva + size).min(file.header_size as usize) as u32;
    }
    for section in &file.sections {
        if at >= section.rva && at < section.rva + section.mapped_size {
            at = (rva + size).min(section.rva as usize + section.mapped_size as usize) as u32;
        }
        if at == end {
            return Ok(());
        }
    }
    if at != end {
        return Err(format!(
            "PE relocation: RVA 0x{rva:x} crosses an unmapped image gap"
        ));
    }
    Ok(())
}

fn read_u64(image: &[u8], rva: usize) -> Result<u64, String> {
    let bytes = image
        .get(rva..rva + 8)
        .ok_or_else(|| "PE relocation: truncated".to_string())?;
    Ok(u64::from_le_bytes(bytes.try_into().unwrap()))
}

fn read_u32(image: &[u8], rva: usize) -> Result<u32, String> {
    let bytes = image
        .get(rva..rva + 4)
        .ok_or_else(|| "PE relocation: truncated".to_string())?;
    Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
}

fn read_u16(image: &[u8], rva: usize) -> Result<u16, String> {
    let bytes = image
        .get(rva..rva + 2)
        .ok_or_else(|| "PE relocation: truncated".to_string())?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

/// `relocate` in `guest/pe/loader.ts`. `image` is the mapped image
/// (`RVA == byte index`); all base-relocation types are gathered first,
/// overlap-checked, and only then written.
pub fn apply_relocations_full(
    image: &mut [u8],
    file: &PeFile,
    base: u64,
) -> Result<(), String> {
    let delta = base as i128 - file.preferred_base as i128;
    let table = &file.directories[crate::pe::DIRECTORY_RELOC];
    if delta == 0 || table.rva == 0 {
        if delta != 0 && (file.characteristics & 1) != 0 {
            return Err(
                "PE relocation: image cannot be relocated away from its preferred base"
                    .to_string(),
            );
        }
        if delta != 0 && table.rva == 0 {
            return Err(
                "PE relocation: image cannot be relocated away from its preferred base"
                    .to_string(),
            );
        }
        return Ok(());
    }
    let delta = delta as i64;
    let mut patches: Vec<Patch> = Vec::new();
    let mut block = 0u32;
    while block < table.byte_length {
        let page = reloc_u32(image, (table.rva + block) as usize)?;
        let size = reloc_u32(image, (table.rva + block + 4) as usize)?;
        if page % 4096 != 0 || size < 8 || size % 2 != 0 || size > table.byte_length - block {
            return Err("PE relocation: invalid relocation block size/page".to_string());
        }
        let mut at = block + 8;
        while at < block + size {
            let entry = reloc_u16(image, (table.rva + at) as usize)?;
            let kind = entry >> 12;
            if kind == 0 {
                at += 2;
                continue;
            }
            let rva = page as usize + (entry & 0xfff) as usize;
            if kind == 10 && file.pointer_bytes == 8 {
                range_check(image, file, rva, 8)?;
                let value = read_u64(image, rva)? as i128 + delta as i128;
                patches.push(Patch {
                    rva,
                    width: 8,
                    value: (value as u64),
                });
            } else if file.pointer_bytes == 4 && kind == 3 {
                range_check(image, file, rva, 4)?;
                let value = read_u32(image, rva)? as i128 + delta as i128;
                patches.push(Patch {
                    rva,
                    width: 4,
                    value: value as u64,
                });
            } else if file.pointer_bytes == 4 && (kind == 1 || kind == 2) {
                range_check(image, file, rva, 2)?;
                let add = if kind == 1 { delta >> 16 } else { delta };
                let value = read_u16(image, rva)? as i128 + add as i128;
                patches.push(Patch {
                    rva,
                    width: 2,
                    value: value as u64,
                });
            } else if file.pointer_bytes == 4 && kind == 4 {
                if at + 2 >= block + size {
                    return Err(
                        "PE relocation: HIGHADJ lacks its signed low word".to_string()
                    );
                }
                at += 2;
                let low = reloc_u16(image, (table.rva + at) as usize)? as i16 as i64;
                range_check(image, file, rva, 2)?;
                let value = ((read_u16(image, rva)? as i128) << 16) + low as i128
                    + delta as i128 + 0x8000;
                patches.push(Patch {
                    rva,
                    width: 2,
                    value: (value >> 16) as u64,
                });
            } else {
                return Err(format!(
                    "PE relocation: unsupported base relocation type {kind} for {}",
                    if file.is_64bit { "pe32+" } else { "pe32" }
                ));
            }
            at += 2;
        }
        block += size;
    }
    patches.sort_by_key(|patch| patch.rva);
    let mut end: Option<usize> = None;
    for patch in &patches {
        if end.is_some_and(|last| patch.rva < last) {
            return Err("PE relocation: overlapping relocation targets".to_string());
        }
        end = Some(patch.rva + patch.width);
        let value = match patch.width {
            2 => (patch.value as u16).to_le_bytes().to_vec(),
            4 => (patch.value as u32).to_le_bytes().to_vec(),
            _ => patch.value.to_le_bytes().to_vec(),
        };
        image[patch.rva..patch.rva + patch.width].copy_from_slice(&value);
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

    fn file_with_reloc(is_64bit: bool) -> crate::pe::PeFile {
        // Minimal mapped layout: header 0x200, one section at 0x1000.
        let mut bytes = vec![0u8; 0x2000];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x40;
        bytes[64] = b'P';
        bytes[65] = b'E';
        bytes[68] = if is_64bit { 0x64 } else { 0x4c };
        bytes[69] = if is_64bit { 0x86 } else { 0x01 };
        bytes[70] = 1;
        let optional_size: u16 = if is_64bit { 240 } else { 224 };
        bytes[84] = optional_size as u8;
        bytes[85] = (optional_size >> 8) as u8;
        bytes[86] = 0x02; // IMAGE_FILE_EXECUTABLE_IMAGE, no IMAGE_FILE_RELOCS_STRIPPED
        let optional = 64 + 24;
        if is_64bit {
            bytes[optional] = 0x0b;
            bytes[optional + 1] = 0x02;
            bytes[optional + 27] = 0x40;
            bytes[optional + 28] = 0x01;
            bytes[optional + 108] = 16;
            // reloc dir (5): rva 0x1000, size 12
            bytes[optional + 112 + 5 * 8 + 1] = 0x10;
            bytes[optional + 112 + 5 * 8 + 4] = 12;
        } else {
            bytes[optional] = 0x0b;
            bytes[optional + 1] = 0x01;
            bytes[optional + 30] = 0x40; // image base 0x00400000 at +28
            bytes[optional + 92] = 16;
            bytes[optional + 96 + 5 * 8 + 1] = 0x10;
            bytes[optional + 96 + 5 * 8 + 4] = 12;
        }
        bytes[optional + 32] = 0x00;
        bytes[optional + 33] = 0x10;
        bytes[optional + 36] = 0x00;
        bytes[optional + 37] = 0x02;
        bytes[optional + 56] = 0x00;
        bytes[optional + 57] = 0x20;
        bytes[optional + 60] = 0x00;
        bytes[optional + 61] = 0x02;
        let table = optional + optional_size as usize;
        bytes[table] = b'.';
        bytes[table + 1] = b'R';
        bytes[table + 9] = 0x01;
        bytes[table + 13] = 0x10; // RVA 0x1000
        bytes[table + 17] = 0x02; // raw size 512
        bytes[table + 21] = 0x02; // raw offset 512
        bytes[table + 39] = 0x40;
        crate::pe::parse_pe_full(&bytes).unwrap()
    }

    #[test]
    fn dir64_relocates_with_delta() {
        let file = file_with_reloc(true);
        let preferred = file.preferred_base;
        let mut image = vec![0u8; file.image_size as usize];
        // Pointer at RVA 0x1010 holds preferred_base + 0x10.
        let at = 0x1010usize;
        image[at..at + 8].copy_from_slice(&(preferred + 0x10).to_le_bytes());
        // Block at RVA 0x1000: page 0x1000, size 12, one DIR64 at +0x10.
        let block = 0x1000usize;
        image[block..block + 4].copy_from_slice(&0x1000u32.to_le_bytes());
        image[block + 4..block + 8].copy_from_slice(&12u32.to_le_bytes());
        let entry = (10u16 << 12) | 0x10;
        image[block + 8..block + 10].copy_from_slice(&entry.to_le_bytes());
        apply_relocations_full(&mut image, &file, preferred + 0x5000).unwrap();
        let moved = u64::from_le_bytes(image[at..at + 8].try_into().unwrap());
        assert_eq!(moved, preferred + 0x5010);
    }

    #[test]
    fn highlow_relocates_and_overlaps_fail() {
        let file = file_with_reloc(false);
        let preferred = file.preferred_base;
        let mut image = vec![0u8; file.image_size as usize];
        let at = 0x1010usize;
        image[at..at + 4].copy_from_slice(&((preferred as u32) + 0x10).to_le_bytes());
        let block = 0x1000usize;
        image[block..block + 4].copy_from_slice(&0x1000u32.to_le_bytes());
        image[block + 4..block + 8].copy_from_slice(&12u32.to_le_bytes());
        let entry = (3u16 << 12) | 0x10;
        image[block + 8..block + 10].copy_from_slice(&entry.to_le_bytes());
        apply_relocations_full(&mut image, &file, preferred + 0x1000).unwrap();
        let moved = u32::from_le_bytes(image[at..at + 4].try_into().unwrap());
        assert_eq!(moved, (preferred as u32) + 0x1010);
        // Zero delta leaves the bytes alone.
        let mut again = image.clone();
        apply_relocations_full(&mut again, &file, preferred).unwrap();
        assert_eq!(again, image);
        // Two overlapping patches are rejected (usable target at 0x1011
        // overlaps the 4-byte patch at 0x1010).
        image[block + 4..block + 8].copy_from_slice(&14u32.to_le_bytes());
        let second = (3u16 << 12) | 0x11;
        image[block + 10..block + 12].copy_from_slice(&second.to_le_bytes());
        assert!(apply_relocations_full(&mut image, &file, preferred + 0x1000).is_err());
    }

    #[test]
    fn highadj_consumes_low_word() {
        let file = file_with_reloc(false);
        let preferred = file.preferred_base;
        let mut image = vec![0u8; file.image_size as usize];
        let block = 0x1000usize;
        image[block..block + 4].copy_from_slice(&0x1000u32.to_le_bytes());
        // HIGHADJ entry + low word: block size 8 + 4 = 12.
        image[block + 4..block + 8].copy_from_slice(&12u32.to_le_bytes());
        let entry = (4u16 << 12) | 0x20;
        image[block + 8..block + 10].copy_from_slice(&entry.to_le_bytes());
        image[block + 10..block + 12].copy_from_slice(&0u16.to_le_bytes());
        // High word at 0x1020: 0x4000 (preferred high half).
        image[0x1020..0x1022].copy_from_slice(&0x4000u16.to_le_bytes());
        apply_relocations_full(&mut image, &file, preferred + 0x1_0000).unwrap();
        // ((0x4000<<16) + 0 + 0x10000 + 0x8000) >> 16 == 0x4000 + 1 + 0 (0x8000 rounds up).
        let moved = u16::from_le_bytes(image[0x1020..0x1022].try_into().unwrap());
        assert_eq!(moved, 0x4001);
        // A HIGHADJ entry without its low word fails.
        image[block + 4..block + 8].copy_from_slice(&10u32.to_le_bytes());
        assert!(apply_relocations_full(&mut image, &file, preferred + 0x1_0000).is_err());
    }
}
