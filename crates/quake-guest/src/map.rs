// SPDX-License-Identifier: GPL-2.0-or-later
//! PE section mapping.
//! Port of `src/guest/pe/loader.ts` map subset (no relocation).

use crate::pe::parse_pe;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeError {
    Truncated(String),
    UnsupportedRelocation,
}

/// Mapped image: headers + section bytes laid out contiguously.
#[derive(Clone, Debug, PartialEq)]
pub struct MappedImage {
    pub image_base: u32,
    pub bytes: Vec<u8>,
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, PeError> {
    if offset + 2 > bytes.len() {
        return Err(PeError::Truncated("section header truncated".to_string()));
    }
    Ok(u16::from_le_bytes([bytes[offset], bytes[offset + 1]]))
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, PeError> {
    if offset + 4 > bytes.len() {
        return Err(PeError::Truncated("section header truncated".to_string()));
    }
    Ok(u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ]))
}

/// Maps PE headers and sections into a contiguous image.
/// Relocations are not applied; callers needing them fail closed.
pub fn map_pe_image(bytes: &[u8]) -> Result<MappedImage, PeError> {
    let headers = parse_pe(bytes).map_err(PeError::Truncated)?;
    let pe_offset =
        u32::from_le_bytes([bytes[0x3c], bytes[0x3d], bytes[0x3e], bytes[0x3f]]) as usize;
    let coff = pe_offset + 4;
    let number_of_sections = u16_at(bytes, coff + 2)? as usize;
    let optional_size = u16_at(bytes, coff + 16)? as usize;
    let optional = coff + 20;
    let section_table = optional + optional_size;
    let mut total = section_table + number_of_sections * 40;
    let mut max_end = total;
    for i in 0..number_of_sections {
        let entry = section_table + i * 40;
        let virtual_size = u32_at(bytes, entry + 8)? as usize;
        let virtual_address = u32_at(bytes, entry + 12)? as usize;
        let size_of_raw_data = u32_at(bytes, entry + 16)? as usize;
        let _ = virtual_size;
        max_end = max_end.max(virtual_address + size_of_raw_data);
        total = total.max(virtual_address + size_of_raw_data);
    }
    total = total.max(bytes.len().min(1024 * 1024));
    let mut image = vec![0u8; total];
    // Copy headers.
    let header_len = section_table + number_of_sections * 40;
    let copy_len = header_len.min(bytes.len());
    image[..copy_len].copy_from_slice(&bytes[..copy_len]);
    // Copy section raw data.
    for i in 0..number_of_sections {
        let entry = section_table + i * 40;
        let virtual_address = u32_at(bytes, entry + 12)? as usize;
        let size_of_raw_data = u32_at(bytes, entry + 16)? as usize;
        let pointer_to_raw_data = u32_at(bytes, entry + 20)? as usize;
        let start = pointer_to_raw_data;
        let end = (start + size_of_raw_data).min(bytes.len());
        if start >= bytes.len() {
            continue;
        }
        let dest_end = (virtual_address + (end - start)).min(image.len());
        image[virtual_address..dest_end]
            .copy_from_slice(&bytes[start..start + (dest_end - virtual_address)]);
    }
    Ok(MappedImage {
        image_base: headers.image_base,
        bytes: image,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_minimal_image() {
        let mut bytes = vec![0u8; 256];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x40;
        bytes[64] = b'P';
        bytes[65] = b'E';
        bytes[68] = 0x4c;
        bytes[69] = 0x01;
        bytes[70] = 0; // sections = 0
        bytes[71] = 0;
        bytes[84] = 224;
        bytes[88] = 0x0b;
        bytes[89] = 0x01;
        let image = map_pe_image(&bytes).unwrap();
        assert!(!image.bytes.is_empty());
        assert_eq!(image.bytes[0], 0x4d);
    }

    #[test]
    fn preserves_image_base() {
        let mut bytes = vec![0u8; 256];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x40;
        bytes[64] = b'P';
        bytes[65] = b'E';
        bytes[68] = 0x4c;
        bytes[69] = 0x01;
        bytes[70] = 0;
        bytes[84] = 224;
        bytes[88] = 0x0b;
        bytes[89] = 0x01;
        bytes[116] = 0x00; // image base low bytes
        bytes[117] = 0x00;
        bytes[118] = 0x40;
        bytes[119] = 0x00;
        let image = map_pe_image(&bytes).unwrap();
        assert_eq!(image.image_base, 0x00400000);
    }
}
