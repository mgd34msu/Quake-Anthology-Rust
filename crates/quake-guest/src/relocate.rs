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
pub fn apply_relocations_full(image: &mut [u8], file: &PeFile, base: u64) -> Result<(), String> {
    let delta = base as i128 - file.preferred_base as i128;
    let table = &file.directories[crate::pe::DIRECTORY_RELOC];
    if delta == 0 || table.rva == 0 {
        if delta != 0 && (file.characteristics & 1) != 0 {
            return Err(
                "PE relocation: image cannot be relocated away from its preferred base".to_string(),
            );
        }
        if delta != 0 && table.rva == 0 {
            return Err(
                "PE relocation: image cannot be relocated away from its preferred base".to_string(),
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
                    return Err("PE relocation: HIGHADJ lacks its signed low word".to_string());
                }
                at += 2;
                let low = reloc_u16(image, (table.rva + at) as usize)? as i16 as i64;
                range_check(image, file, rva, 2)?;
                let value =
                    ((read_u16(image, rva)? as i128) << 16) + low as i128 + delta as i128 + 0x8000;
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
