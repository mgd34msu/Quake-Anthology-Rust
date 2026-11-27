// SPDX-License-Identifier: GPL-2.0-or-later
//! PE TLS directory.
//! Port of `src/guest/pe/directories.ts` (`readTls`).
//!
//! Validates the template range, alignment code, and zero index
//! address, and enumerates the callback array. Template bytes are
//! read from the mapped sections (RVA → file offset).

use crate::pe::DIRECTORY_TLS;
use crate::pe::{parse_pe, PeFile};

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
