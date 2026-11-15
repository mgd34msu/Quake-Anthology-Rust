// SPDX-License-Identifier: GPL-2.0-or-later
//! PE import reading.
//! Port of `src/guest/pe/directories.ts` `readImports` (subset).

use crate::pe::parse_pe;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestImport {
    pub library: String,
    pub symbol: String,
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes([
        *bytes.get(offset)?,
        *bytes.get(offset + 1)?,
        *bytes.get(offset + 2)?,
        *bytes.get(offset + 3)?,
    ]))
}

fn cstring_at(bytes: &[u8], offset: usize) -> Option<String> {
    let end = bytes[offset..]
        .iter()
        .position(|&b| b == 0)
        .map(|i| offset + i)?;
    Some(String::from_utf8_lossy(&bytes[offset..end]).to_string())
}

fn rva_to_offset(
    headers: &crate::pe::PeHeaders,
    sections: &[(u32, u32, u32, u32)],
    rva: u32,
) -> Option<usize> {
    let _ = headers;
    // sections: (virtual_address, virtual_size, size_of_raw_data, pointer_to_raw_data)
    for &(virtual_address, virtual_size, size_of_raw_data, pointer_to_raw_data) in sections {
        let span = virtual_size.max(size_of_raw_data);
        if rva >= virtual_address && rva < virtual_address + span {
            return Some((pointer_to_raw_data + (rva - virtual_address)) as usize);
        }
    }
    Some(rva as usize)
}

/// Reads import descriptors at the import directory RVA.
/// Returns an empty vec when the image has no imports.
pub fn read_imports(bytes: &[u8]) -> Result<Vec<GuestImport>, String> {
    let headers = parse_pe(bytes).map_err(|e| e.to_string())?;
    if headers.import_rva == 0 {
        return Ok(Vec::new());
    }
    // Sections: (VA, VS, raw size, raw ptr) from the section table.
    let pe_offset =
        u32::from_le_bytes([bytes[0x3c], bytes[0x3d], bytes[0x3e], bytes[0x3f]]) as usize;
    let coff = pe_offset + 4;
    let count = u16::from_le_bytes([bytes[coff + 2], bytes[coff + 3]]) as usize;
    let optional_size = u16::from_le_bytes([bytes[coff + 16], bytes[coff + 17]]) as usize;
    let section_table = coff + 20 + optional_size;
    let mut sections = Vec::new();
    for i in 0..count {
        let entry = section_table + i * 40;
        if entry + 40 > bytes.len() {
            break;
        }
        let va = u32_at(bytes, entry + 12).unwrap_or(0);
        let vs = u32_at(bytes, entry + 8).unwrap_or(0);
        let raw_size = u32_at(bytes, entry + 16).unwrap_or(0);
        let raw_ptr = u32_at(bytes, entry + 20).unwrap_or(0);
        sections.push((va, vs, raw_size, raw_ptr));
    }
    let table =
        rva_to_offset(&headers, &sections, headers.import_rva).ok_or("Import RVA outside image")?;
    let mut imports = Vec::new();
    let mut cursor = table;
    // Descriptor: 20 bytes. All-zero terminates.
    loop {
        if cursor + 20 > bytes.len() {
            return Err("Unterminated import descriptor table".to_string());
        }
        let original_first_thunk = u32_at(bytes, cursor).unwrap_or(0);
        let timestamp = u32_at(bytes, cursor + 4).unwrap_or(0);
        let forward = u32_at(bytes, cursor + 8).unwrap_or(0);
        let name_rva = u32_at(bytes, cursor + 12).unwrap_or(0);
        let first_thunk = u32_at(bytes, cursor + 16).unwrap_or(0);
        if original_first_thunk == 0
            && timestamp == 0
            && forward == 0
            && name_rva == 0
            && first_thunk == 0
        {
            break;
        }
        let name_offset =
            rva_to_offset(&headers, &sections, name_rva).ok_or("Import name RVA outside image")?;
        let library = cstring_at(bytes, name_offset).ok_or("Invalid import library")?;
        if library.is_empty() {
            return Err("Empty import library".to_string());
        }
        let lookup_rva = if original_first_thunk != 0 {
            original_first_thunk
        } else {
            first_thunk
        };
        let lookup = rva_to_offset(&headers, &sections, lookup_rva)
            .ok_or("Import lookup RVA outside image")?;
        let is_64 = headers.is_64bit;
        let thunk_size = if is_64 { 8 } else { 4 };
        let mut thunk_offset = lookup;
        loop {
            if thunk_offset + thunk_size > bytes.len() {
                return Err("Import lookup truncated".to_string());
            }
            let thunk = if is_64 {
                u64::from_le_bytes([
                    bytes[thunk_offset],
                    bytes[thunk_offset + 1],
                    bytes[thunk_offset + 2],
                    bytes[thunk_offset + 3],
                    bytes[thunk_offset + 4],
                    bytes[thunk_offset + 5],
                    bytes[thunk_offset + 6],
                    bytes[thunk_offset + 7],
                ])
            } else {
                u32_at(bytes, thunk_offset).unwrap_or(0) as u64
            };
            if thunk == 0 {
                break;
            }
            let ordinal_bit = if is_64 {
                0x8000_0000_0000_0000
            } else {
                0x8000_0000
            };
            if (thunk & ordinal_bit) != 0 {
                imports.push(GuestImport {
                    library: library.clone(),
                    symbol: format!("#{}", thunk & 0xFFFF),
                });
            } else {
                let hint_rva = thunk as u32;
                let hint_offset = rva_to_offset(&headers, &sections, hint_rva)
                    .ok_or("Import name thunk outside image")?;
                // Skip the 2-byte hint.
                let symbol = cstring_at(bytes, hint_offset + 2).ok_or("Invalid import name")?;
                if symbol.is_empty() {
                    return Err("Empty import name".to_string());
                }
                imports.push(GuestImport {
                    library: library.clone(),
                    symbol,
                });
            }
            thunk_offset += thunk_size;
        }
        cursor += 20;
    }
    Ok(imports)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_dll_imports_when_present() {
        let path = "/home/buzzkill/qfiles/Quake 2/baseq2/gamex86.dll";
        let Ok(bytes) = std::fs::read(path) else {
            return;
        };
        let imports = read_imports(&bytes).unwrap();
        assert!(!imports.is_empty());
    }

    #[test]
    fn no_imports_returns_empty() {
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
        // import directory at optional+96+8 is zero (no imports).
        assert_eq!(read_imports(&bytes).unwrap(), Vec::new());
    }
}
