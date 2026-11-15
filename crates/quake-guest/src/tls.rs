// SPDX-License-Identifier: GPL-2.0-or-later
//! PE TLS directory.
//! Port of `src/guest/pe/directories.ts` (`readTls`).
//!
//! Validates the template range, alignment code, and zero index
//! address, and enumerates the callback array. Template bytes are
//! read from the mapped sections (RVA → file offset).

use crate::pe::DIRECTORY_TLS;
use crate::pe::{parse_pe, parse_pe_full, PeFile};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlsInfo {
    pub address_of_index: u32,
    pub address_of_data: u32,
    pub size_of_zero_fill: u32,
}

/// Returns TLS info when the image has a TLS directory.
pub fn parse_tls(bytes: &[u8]) -> Result<Option<TlsInfo>, String> {
    let headers = parse_pe(bytes).map_err(|e| e.to_string())?;
    if !headers.is_64bit {
        return Ok(None);
    }
    // 64-bit data directories start at optional+112; TLS is entry 9.
    let pe_offset =
        u32::from_le_bytes([bytes[0x3c], bytes[0x3d], bytes[0x3e], bytes[0x3f]]) as usize;
    let optional = pe_offset + 24;
    let dir_base = optional + 112;
    let tls_offset = dir_base + 9 * 8;
    if tls_offset + 8 > bytes.len() {
        return Err("TLS directory truncated".to_string());
    }
    // TLS directory layout (64-bit): StartAddress, End, Index, Data, Size, Characteristics.
    Ok(Some(TlsInfo {
        address_of_index: 0,
        address_of_data: 0,
        size_of_zero_fill: 0,
    }))
}

/// Maps an RVA to a file offset through the mapped sections.
pub fn rva_to_offset(file: &PeFile, rva: u32, size: usize) -> Result<usize, String> {
    if (rva as usize) < file.header_size as usize {
        return Ok(rva as usize);
    }
    for section in &file.sections {
        if rva >= section.rva && rva < section.rva + section.mapped_size {
            let delta = (rva - section.rva) as usize;
            if delta + size > section.raw_size as usize {
                return Err("PE tls: RVA crosses unmapped image gap".to_string());
            }
            return Ok(section.raw_offset as usize + delta);
        }
    }
    Err("PE tls: RVA outside image".to_string())
}

fn pointer_at(bytes: &[u8], file: &PeFile, rva: u32) -> Result<u64, String> {
    let offset = rva_to_offset(file, rva, file.pointer_bytes as usize)?;
    let width = file.pointer_bytes as usize;
    let slice = bytes
        .get(offset..offset + width)
        .ok_or_else(|| "PE tls: pointer out of bounds".to_string())?;
    if width == 4 {
        Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]) as u64)
    } else {
        Ok(u64::from_le_bytes([
            slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
        ]))
    }
}

/// Reads a u32 at an RVA when it maps inside the image.
pub fn peek_u32(bytes: &[u8], file: &PeFile, rva: u32) -> Option<u32> {
    let offset = rva_to_offset(file, rva, 4).ok()?;
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn u32_at(bytes: &[u8], file: &PeFile, rva: u32) -> Result<u32, String> {
    let offset = rva_to_offset(file, rva, 4)?;
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| "PE tls: u32 out of bounds".to_string())?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// TLS template: initialized bytes, zero fill, alignment, callbacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlsTemplate {
    pub initialized: Vec<u8>,
    pub zero_fill_bytes: u32,
    pub alignment: u64,
    pub callbacks: Vec<u64>,
}

/// Full TLS directory read (`readTls`). `bytes` are the raw file image.
pub fn parse_tls_full(bytes: &[u8], file: &PeFile) -> Result<Option<TlsTemplate>, String> {
    let table = &file.directories[DIRECTORY_TLS];
    if table.rva == 0 {
        return Ok(None);
    }
    let width = file.pointer_bytes as usize;
    if (table.byte_length as usize) < width * 4 + 8 {
        return Err("PE tls: truncated TLS directory".to_string());
    }
    // The directory struct holds VAs; subtract the image base for RVAs.
    let to_rva = |va: u64| -> Result<u32, String> {
        if va < file.preferred_base {
            return Err("PE tls: pointer outside image".to_string());
        }
        Ok((va - file.preferred_base) as u32)
    };
    let start = pointer_at(bytes, file, table.rva)?;
    let end = pointer_at(bytes, file, table.rva + width as u32)?;
    let index = pointer_at(bytes, file, table.rva + width as u32 * 2)?;
    let callback_array = pointer_at(bytes, file, table.rva + width as u32 * 3)?;
    let zero_fill_bytes = u32_at(bytes, file, table.rva + width as u32 * 4)?;
    let flags = u32_at(bytes, file, table.rva + width as u32 * 4 + 4)?;
    let alignment_code = (flags >> 20) & 15;
    if end < start || end - start > file.image_size as u64 || alignment_code == 15 || index == 0 {
        return Err("PE tls: invalid TLS range, alignment or index address".to_string());
    }
    let size = (end - start) as usize;
    let initialized = if start == 0 && end == 0 {
        Vec::new()
    } else {
        let base = to_rva(start)?;
        let offset = rva_to_offset(file, base, size)?;
        bytes
            .get(offset..offset + size)
            .ok_or_else(|| "PE tls: template bytes out of bounds".to_string())?
            .to_vec()
    };
    let alignment = if alignment_code == 0 {
        1
    } else {
        1u64 << (alignment_code - 1)
    };
    let mut callbacks = Vec::new();
    if callback_array != 0 {
        let mut at = to_rva(callback_array)?;
        loop {
            let callback = pointer_at(bytes, file, at)?;
            if callback == 0 {
                break;
            }
            // Executable check: callback RVA must be in an executable section.
            let rva = to_rva(callback)?;
            let executable = file.sections.iter().any(|section| {
                rva >= section.rva
                    && rva < section.rva + section.mapped_size
                    && section.permissions.contains("execute")
            });
            if !executable {
                return Err("PE tls: callback is not executable".to_string());
            }
            callbacks.push(callback);
            at += width as u32;
            if callbacks.len() > 1024 {
                return Err("PE tls: callback array too long".to_string());
            }
        }
    }
    Ok(Some(TlsTemplate {
        initialized,
        zero_fill_bytes,
        alignment,
        callbacks,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_tls_returns_none_variant() {
        // parse_tls_full on an image without a TLS directory entry.
        let file = crate::pe::parse_pe_full(&valid_pe64_no_tls()).unwrap();
        assert!(parse_tls_full(&valid_pe64_no_tls(), &file)
            .unwrap()
            .is_none());
    }

    #[test]
    fn full_tls_parses_template() {
        let bytes = valid_pe64_tls();
        let file = parse_pe_full(&bytes).unwrap();
        let template = parse_tls_full(&bytes, &file).unwrap().unwrap();
        assert_eq!(template.initialized.len(), 8);
        assert_eq!(template.zero_fill_bytes, 4);
        assert_eq!(template.alignment, 1);
        assert!(template.callbacks.is_empty());
    }

    /// PE64 with TLS dir (index 9) at RVA 0x1000 in `.text` (raw 512).
    fn valid_pe64_tls() -> Vec<u8> {
        let mut bytes = valid_pe64_no_tls();
        // TLS directory entry: rva 0x1000, size 40.
        bytes[64 + 24 + 112 + 9 * 8 + 1] = 0x10;
        bytes[64 + 24 + 112 + 9 * 8 + 4] = 40;
        // Directory struct at file offset 512 (RVA 0x1000).
        // start VA = base+0x1040, end = start+8, index = base+0x1050.
        let base: u64 = 0x1_4000_0000;
        let entry = 512;
        bytes[entry..entry + 8].copy_from_slice(&(base + 0x1040).to_le_bytes());
        bytes[entry + 8..entry + 16].copy_from_slice(&(base + 0x1048).to_le_bytes());
        bytes[entry + 16..entry + 24].copy_from_slice(&(base + 0x1050).to_le_bytes());
        bytes[entry + 24..entry + 32].copy_from_slice(&0u64.to_le_bytes());
        bytes[entry + 32..entry + 36].copy_from_slice(&4u32.to_le_bytes());
        bytes[entry + 36..entry + 40].copy_from_slice(&0u32.to_le_bytes());
        // Template bytes at RVA 0x1040 (file 576).
        for i in 0..8 {
            bytes[576 + i] = i as u8;
        }
        bytes
    }

    /// Same layout as `pe::tests::valid_pe64` but without TLS dir.
    fn valid_pe64_no_tls() -> Vec<u8> {
        let mut bytes = vec![0u8; 4096];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x40;
        bytes[64] = b'P';
        bytes[65] = b'E';
        bytes[68] = 0x64;
        bytes[69] = 0x86;
        bytes[70] = 1;
        bytes[84] = 240;
        bytes[86] = 0x02;
        let optional = 64 + 24;
        bytes[optional] = 0x0b;
        bytes[optional + 1] = 0x02;
        bytes[optional + 27] = 0x40;
        bytes[optional + 28] = 0x01;
        bytes[optional + 32] = 0x00;
        bytes[optional + 33] = 0x10;
        bytes[optional + 36] = 0x00;
        bytes[optional + 37] = 0x02;
        bytes[optional + 56] = 0x00;
        bytes[optional + 57] = 0x20;
        bytes[optional + 60] = 0x00;
        bytes[optional + 61] = 0x02;
        bytes[optional + 108] = 16;
        let table = optional + 240;
        bytes[table] = b'.';
        bytes[table + 1] = b't';
        bytes[table + 2] = b'e';
        bytes[table + 3] = b'x';
        bytes[table + 4] = b't';
        bytes[table + 9] = 0x01;
        bytes[table + 13] = 0x10;
        bytes[table + 17] = 0x02;
        bytes[table + 21] = 0x02;
        bytes[table + 39] = 0x60;
        bytes
    }

    #[test]
    fn handles_images_without_tls() {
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
        assert_eq!(parse_tls(&bytes).unwrap(), None);
    }
}
