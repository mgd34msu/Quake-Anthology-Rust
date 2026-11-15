// SPDX-License-Identifier: GPL-2.0-or-later
//! PE import reading.
//! Port of `readImports` / `bindPeImports` in `guest/pe/directories.ts`
//! and `guest/pe/loader.ts`.

use std::collections::HashSet;

use crate::pe::{parse_pe, PeFile};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestImport {
    pub library: String,
    pub symbol: String,
}

/// `GuestSymbolName` in `guest/core/contracts.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportSymbol {
    Name { name: String, version: Option<String> },
    Ordinal(u16),
}

/// One mapped import (`GuestImport` in `guest/core/contracts.ts`).
/// `slot_rva` is the IAT address in mapped-image coordinates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappedImport {
    pub library: String,
    pub symbol: ImportSymbol,
    pub slot_rva: u32,
    pub weak: bool,
}

fn mapped_u32(image: &[u8], rva: u32) -> Result<u32, String> {
    let at = rva as usize;
    image
        .get(at..at + 4)
        .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
        .ok_or_else(|| "PE imports: truncated".to_string())
}

fn mapped_u16(image: &[u8], rva: u32) -> Result<u16, String> {
    let at = rva as usize;
    image
        .get(at..at + 2)
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        .ok_or_else(|| "PE imports: truncated".to_string())
}

fn mapped_pointer(image: &[u8], rva: u32, pointer_bytes: u8) -> Result<u64, String> {
    let at = rva as usize;
    if pointer_bytes == 4 {
        Ok(mapped_u32(image, rva)? as u64)
    } else {
        image
            .get(at..at + 8)
            .map(|bytes| u64::from_le_bytes(bytes.try_into().unwrap()))
            .ok_or_else(|| "PE imports: truncated".to_string())
    }
}

fn mapped_range(image: &[u8], file: &PeFile, rva: u32, size: u32) -> Result<(), String> {
    let at = rva as usize;
    if at > image.len() || size as usize > image.len() - at {
        return Err(format!("PE imports: range {rva}+{size} exceeds {}", image.len()));
    }
    if size == 0 {
        return Ok(());
    }
    let mut cursor = rva;
    let end = rva + size;
    if cursor < file.header_size {
        cursor = end.min(file.header_size);
    }
    for section in &file.sections {
        if cursor >= section.rva && cursor < section.rva + section.mapped_size {
            cursor = end.min(section.rva + section.mapped_size);
        }
        if cursor == end {
            return Ok(());
        }
    }
    if cursor != end {
        return Err(format!("PE imports: RVA 0x{rva:x} crosses an unmapped image gap"));
    }
    Ok(())
}

fn mapped_text(image: &[u8], file: &PeFile, rva: u32) -> Result<String, String> {
    mapped_range(image, file, rva, 1)?;
    if rva >= file.header_size {
        let in_section = file.sections.iter().any(|section| {
            rva >= section.rva && rva < section.rva + section.mapped_size
        });
        if !in_section {
            return Err(format!("PE imports: RVA 0x{rva:x} crosses an unmapped image gap"));
        }
    }
    let at = rva as usize;
    let bytes = &image[at..];
    let end = bytes.iter().position(|&b| b == 0).ok_or("PE imports: unterminated ASCII string")?;
    let text = &bytes[..end];
    if text.iter().any(|&b| b > 127) {
        return Err("PE imports: invalid ASCII string".to_string());
    }
    Ok(String::from_utf8(text.to_vec()).map_err(|_| "PE imports: invalid ASCII string".to_string())?)
}

/// `readImports` in `guest/pe/directories.ts`. `image` is the mapped
/// image (`RVA == byte index`); slots are returned as image RVAs.
pub fn read_imports_mapped(image: &[u8], file: &PeFile) -> Result<Vec<MappedImport>, String> {
    if file.directories[13].rva != 0 {
        return Err("PE imports: delay-load imports require a guest delay-loader; unsupported".to_string());
    }
    let table = &file.directories[1];
    if table.rva == 0 {
        return Ok(Vec::new());
    }
    mapped_range(image, file, table.rva, table.byte_length)?;
    let width = file.pointer_bytes as u32;
    let ordinal_bit: u64 = 1u64 << (file.pointer_bytes as u64 * 8 - 1);
    let mut slots = HashSet::new();
    let mut imports = Vec::new();
    let mut at = table.rva;
    while at + 20 <= table.rva + table.byte_length {
        let lookup = mapped_u32(image, at)?;
        let timestamp = mapped_u32(image, at + 4)?;
        let forward = mapped_u32(image, at + 8)?;
        let name_rva = mapped_u32(image, at + 12)?;
        let iat = mapped_u32(image, at + 16)?;
        if lookup == 0 && timestamp == 0 && forward == 0 && name_rva == 0 && iat == 0 {
            return Ok(imports);
        }
        if name_rva == 0
            || iat == 0
            || iat % width != 0
            || lookup % width != 0
            || (lookup == 0 && timestamp != 0)
        {
            return Err("PE imports: invalid descriptor/alignment or bound IAT without original lookup table".to_string());
        }
        let library = mapped_text(image, file, name_rva)?;
        if library.is_empty() {
            return Err("PE imports: empty import library".to_string());
        }
        for index in 0.. {
            let thunk_at = lookup_or(iat, lookup) + index * width;
            let thunk = mapped_pointer(image, thunk_at, file.pointer_bytes)?;
            let slot = iat + index * width;
            mapped_range(image, file, slot, width)?;
            if thunk == 0 {
                break;
            }
            let symbol = if (thunk & ordinal_bit) != 0 {
                if (thunk & !(ordinal_bit | 0xffff)) != 0 {
                    return Err("PE imports: ordinal thunk has reserved bits".to_string());
                }
                ImportSymbol::Ordinal((thunk & 0xffff) as u16)
            } else {
                if thunk > 0x7fff_ffff {
                    return Err("PE imports: name thunk is not a valid RVA".to_string());
                }
                let hint_rva = thunk as u32;
                mapped_u16(image, hint_rva)?;
                let name = mapped_text(image, file, hint_rva + 2)?;
                if name.is_empty() {
                    return Err("PE imports: empty import name".to_string());
                }
                ImportSymbol::Name { name, version: None }
            };
            if !slots.insert(slot) {
                return Err("PE imports: overlapping import address slots".to_string());
            }
            imports.push(MappedImport {
                library: library.clone(),
                symbol,
                slot_rva: slot,
                weak: false,
            });
        }
        at += 20;
    }
    Err("PE imports: unterminated import descriptor table".to_string())
}

fn lookup_or(iat: u32, lookup: u32) -> u32 {
    if lookup != 0 {
        lookup
    } else {
        iat
    }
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

/// One resolved import (`GuestImportResolution` host/guest arm).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedImport {
    pub library: String,
    pub symbol: ImportSymbol,
    pub slot_rva: u32,
    pub address: u64,
}

/// `bindPeImports` in `guest/pe/loader.ts`. The resolver maps each
/// mapped import to its guest byte offset (trap address). Resolver
/// failures leave all IAT bytes untouched: writes are staged and
/// rolled back on error. The live `MappedGuestMemory` permission
/// tightening/reset belongs to the memory owner; here slots are
/// validated against the mapped image itself.
pub fn bind_imports_mapped(
    image: &mut [u8],
    file: &PeFile,
    imports: &[MappedImport],
    resolve: &dyn Fn(&MappedImport) -> Result<u64, String>,
) -> Result<Vec<ResolvedImport>, String> {
    let width = file.pointer_bytes as usize;
    // Resolve and validate every import before writing any slot, so a
    // resolver failure leaves all IAT bytes untouched (TS stages the
    // writes and rolls back).
    let mut addresses = Vec::with_capacity(imports.len());
    for import in imports {
        let address = resolve(import)
            .map_err(|detail| format!("PE imports: {}: {detail}", import.library))?;
        if address == 0 || (address as u128) >= (1u128 << (file.pointer_bytes as u32 * 8)) {
            return Err(
                "PE imports: resolved symbol is not a mapped address in this guest space"
                    .to_string(),
            );
        }
        mapped_range(image, file, import.slot_rva, width as u32)?;
        addresses.push(address);
    }
    let mut resolved = Vec::with_capacity(imports.len());
    for (import, address) in imports.iter().zip(addresses) {
        let slot = import.slot_rva as usize;
        let bytes = if width == 4 {
            ((address & 0xffff_ffff) as u32).to_le_bytes().to_vec()
        } else {
            address.to_le_bytes().to_vec()
        };
        image[slot..slot + width].copy_from_slice(&bytes);
        resolved.push(ResolvedImport {
            library: import.library.clone(),
            symbol: import.symbol.clone(),
            slot_rva: import.slot_rva,
            address,
        });
    }
    Ok(resolved)
}

/// Convenience wrapper: bind imports against a plain address table
/// (library + symbol → byte offset). Missing entries are unresolved.
pub fn bind_imports_table(
    image: &mut [u8],
    file: &PeFile,
    imports: &[MappedImport],
    table: &std::collections::HashMap<(String, String), u64>,
) -> Result<Vec<ResolvedImport>, String> {
    bind_imports_mapped(image, file, imports, &|import| {
        let key = match &import.symbol {
            ImportSymbol::Name { name, .. } => name.clone(),
            ImportSymbol::Ordinal(ordinal) => format!("#{ordinal}"),
        };
        table
            .get(&(import.library.clone(), key))
            .copied()
            .ok_or_else(|| format!("unresolved import {}::{}", import.library, key_for(import)))
    })
}

fn key_for(import: &MappedImport) -> String {
    match &import.symbol {
        ImportSymbol::Name { name, .. } => name.clone(),
        ImportSymbol::Ordinal(ordinal) => format!("#{ordinal}"),
    }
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

    /// PE32 with one import of `host.dll::HostAdd`; raw data lives in
    /// `.rdata` at RVA 0x2000 (file offset 0x400).
    fn pe32_with_import() -> Vec<u8> {
        let mut bytes = vec![0u8; 0x1000];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x40;
        bytes[64] = b'P';
        bytes[65] = b'E';
        bytes[68] = 0x4c;
        bytes[69] = 0x01;
        bytes[70] = 2;
        bytes[84] = 224;
        bytes[86] = 0x02;
        let optional = 64 + 24;
        bytes[optional] = 0x0b;
        bytes[optional + 1] = 0x01;
        bytes[optional + 30] = 0x40; // image base 0x400000 at +28
        bytes[optional + 32] = 0x00;
        bytes[optional + 33] = 0x10;
        bytes[optional + 36] = 0x00;
        bytes[optional + 37] = 0x02;
        bytes[optional + 56] = 0x00;
        bytes[optional + 57] = 0x30; // image size 0x3000
        bytes[optional + 60] = 0x00;
        bytes[optional + 61] = 0x02; // header size 0x200
        bytes[optional + 92] = 16;
        // Import directory (1): rva 0x2000, size 40 (one + terminator).
        bytes[optional + 96 + 8 + 1] = 0x20;
        bytes[optional + 96 + 8 + 4] = 40;
        // Sections: .text at 0x1000 (file 0x200), .rdata at 0x2000 (file 0x400).
        let table = optional + 224;
        bytes[table] = b'.';
        bytes[table + 1] = b't';
        bytes[table + 9] = 0x01;
        bytes[table + 13] = 0x10;
        bytes[table + 17] = 0x02; // raw size 512
        bytes[table + 21] = 0x02; // raw offset 512
        bytes[table + 39] = 0x60;
        let rdata = table + 40;
        bytes[rdata] = b'.';
        bytes[rdata + 1] = b'r';
        bytes[rdata + 9] = 0x01;
        bytes[rdata + 13] = 0x20; // RVA 0x2000
        bytes[rdata + 17] = 0x02;
        bytes[rdata + 21] = 0x04; // raw offset 1024
        bytes[rdata + 39] = 0x40;
        // .rdata file offset 1024 == RVA 0x2000: descriptor. Descriptors
        // occupy 0x2000..0x2028 (one + terminator); tables follow.
        let d = 1024usize;
        bytes[d..d + 4].copy_from_slice(&0x2030u32.to_le_bytes()); // lookup
        bytes[d + 12..d + 16].copy_from_slice(&0x2060u32.to_le_bytes()); // name
        bytes[d + 16..d + 20].copy_from_slice(&0x2040u32.to_le_bytes()); // iat
        // Lookup at 0x2030: hint RVA 0x2080, then null.
        bytes[1024 + 0x30..1024 + 0x34].copy_from_slice(&0x2080u32.to_le_bytes());
        // Name at 0x2060: "host.dll".
        bytes[1024 + 0x60..1024 + 0x60 + b"host.dll".len()].copy_from_slice(b"host.dll");
        // Hint/name at 0x2080: hint u16 + "HostAdd".
        bytes[1024 + 0x80] = 0;
        bytes[1024 + 0x81] = 0;
        bytes[1024 + 0x82..1024 + 0x82 + b"HostAdd".len()].copy_from_slice(b"HostAdd");
        // IAT at 0x2040 starts zeroed (unbound).
        bytes
    }

    fn mapped_image(bytes: &[u8]) -> (Vec<u8>, crate::pe::PeFile) {
        let file = crate::pe::parse_pe_full(bytes).unwrap();
        let mut image = vec![0u8; file.image_size as usize];
        let header = (file.header_size as usize).min(bytes.len());
        image[..header].copy_from_slice(&bytes[..header]);
        for section in &file.sections {
            let start = section.raw_offset as usize;
            let len = section.raw_size as usize;
            image[section.rva as usize..section.rva as usize + len]
                .copy_from_slice(&bytes[start..start + len]);
        }
        (image, file)
    }

    #[test]
    fn reads_mapped_import_and_binds_slot() {
        let bytes = pe32_with_import();
        let (mut image, file) = mapped_image(&bytes);
        let imports = read_imports_mapped(&image, &file).unwrap();
        assert_eq!(imports.len(), 1);
        assert_eq!(imports[0].library, "host.dll");
        assert_eq!(
            imports[0].symbol,
            ImportSymbol::Name {
                name: "HostAdd".to_string(),
                version: None
            }
        );
        assert_eq!(imports[0].slot_rva, 0x2040);
        let resolved = bind_imports_mapped(&mut image, &file, &imports, &|_| {
            Ok(0x3000)
        })
        .unwrap();
        assert_eq!(resolved[0].address, 0x3000);
        assert_eq!(
            u32::from_le_bytes(image[0x2040..0x2044].try_into().unwrap()),
            0x3000
        );
        // A resolver failure leaves the IAT untouched.
        let mut image2 = image.clone();
        let err = bind_imports_mapped(&mut image2, &file, &imports, &|_| Err("nope".to_string()));
        assert!(err.is_err());
        assert_eq!(
            u32::from_le_bytes(image2[0x2040..0x2044].try_into().unwrap()),
            0x3000,
            "staged binds do not write on resolver failure"
        );
    }
}
