// SPDX-License-Identifier: GPL-2.0-or-later
//! PE image headers.
//! Port of `src/guest/pe/format.ts` (subset).

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeHeaders {
    pub machine: u16,
    pub number_of_sections: u16,
    pub image_base: u32,
    pub is_64bit: bool,
    pub import_rva: u32,
    pub import_size: u32,
    pub export_rva: u32,
    pub export_size: u32,
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, String> {
    if offset + 2 > bytes.len() {
        return Err("PE truncated".to_string());
    }
    Ok(u16::from_le_bytes([bytes[offset], bytes[offset + 1]]))
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, String> {
    if offset + 4 > bytes.len() {
        return Err("PE truncated".to_string());
    }
    Ok(u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ]))
}

/// Parses DOS + COFF + optional headers.
pub fn parse_pe(bytes: &[u8]) -> Result<PeHeaders, String> {
    if bytes.len() < 64 || bytes[0] != 0x4d || bytes[1] != 0x5a {
        return Err("Missing DOS signature (MZ)".to_string());
    }
    let pe_offset = u32_at(bytes, 0x3c)? as usize;
    if bytes.get(pe_offset..pe_offset + 4) != Some(b"PE\0\0".as_slice()) {
        return Err("Missing PE signature".to_string());
    }
    let machine = u16_at(bytes, pe_offset + 4)?;
    let number_of_sections = u16_at(bytes, pe_offset + 6)?;
    let optional_size = u16_at(bytes, pe_offset + 20)? as usize;
    let optional = pe_offset + 24;
    let magic = u16_at(bytes, optional)?;
    let is_64bit = magic == 0x20b;
    if magic != 0x10b && !is_64bit {
        return Err(format!("Unknown optional magic {:x}", magic));
    }
    let image_base = if is_64bit {
        u32_at(bytes, optional + 24)? as u32
    } else {
        u32_at(bytes, optional + 28)?
    };
    let _ = optional_size;
    // Data directories start at optional+96 (32-bit) or +112 (64-bit).
    let dir_base = optional + if is_64bit { 112 } else { 96 };
    let export_rva = u32_at(bytes, dir_base)?;
    let export_size = u32_at(bytes, dir_base + 4)?;
    let import_rva = u32_at(bytes, dir_base + 8)?;
    let import_size = u32_at(bytes, dir_base + 12)?;
    Ok(PeHeaders {
        machine,
        number_of_sections,
        image_base,
        is_64bit,
        import_rva,
        import_size,
        export_rva,
        export_size,
    })
}

/// Data directory indices (PE format, Microsoft Learn).
pub const DIRECTORY_EXPORT: usize = 0;
pub const DIRECTORY_IMPORT: usize = 1;
pub const DIRECTORY_EXCEPTION: usize = 3;
pub const DIRECTORY_RELOC: usize = 5;
pub const DIRECTORY_TLS: usize = 9;
pub const DIRECTORY_LOAD_CONFIG: usize = 10;

fn u64_at(bytes: &[u8], offset: usize) -> Result<u64, String> {
    if offset + 8 > bytes.len() {
        return Err("PE truncated".to_string());
    }
    Ok(u64::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
        bytes[offset + 4],
        bytes[offset + 5],
        bytes[offset + 6],
        bytes[offset + 7],
    ]))
}

fn power_of_two(value: u32) -> bool {
    value > 0 && (value & (value - 1)) == 0
}

fn align(value: u32, alignment: u32) -> u32 {
    (value + alignment - 1) / alignment * alignment
}

fn checked_range(offset: usize, length: usize, limit: usize, stage: &str) -> Result<(), String> {
    if offset > limit || length > limit - offset {
        return Err(format!(
            "PE {stage}: range {offset}+{length} exceeds {limit}"
        ));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeDirectory {
    pub rva: u32,
    pub byte_length: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeSection {
    pub name: String,
    pub rva: u32,
    pub virtual_size: u32,
    pub mapped_size: u32,
    pub raw_offset: u32,
    pub raw_size: u32,
    pub characteristics: u32,
    /// `read`, `read-write`, `read-execute`, `read-write-execute`,
    /// `execute`, or `none` (from section characteristics).
    pub permissions: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeFile {
    pub is_64bit: bool,
    pub pointer_bytes: u8,
    pub preferred_base: u64,
    pub entry_point_rva: u32,
    pub image_size: u32,
    pub header_size: u32,
    pub section_alignment: u32,
    pub file_alignment: u32,
    pub characteristics: u16,
    pub dll_characteristics: u16,
    pub sections: Vec<PeSection>,
    pub directories: Vec<PeDirectory>,
}

/// Full PE parse with validation (headers stage of `pe/format.ts`).
pub fn parse_pe_full(bytes: &[u8]) -> Result<PeFile, String> {
    let stage = "headers";
    if bytes.len() < 64 || u16_at(bytes, 0)? != 0x5a4d {
        return Err(format!("PE {stage}: missing MZ signature"));
    }
    let pe = u32_at(bytes, 0x3c)? as usize;
    if pe < 64 || u32_at(bytes, pe)? != 0x4550 {
        return Err(format!("PE {stage}: invalid PE signature offset"));
    }
    let machine = u16_at(bytes, pe + 4)?;
    let section_count = u16_at(bytes, pe + 6)?;
    let optional_size = u16_at(bytes, pe + 20)? as usize;
    let characteristics = u16_at(bytes, pe + 22)?;
    if section_count < 1 || section_count > 96 || (characteristics & 2) == 0 {
        return Err(format!("PE {stage}: invalid section count/characteristics"));
    }
    let optional = pe + 24;
    checked_range(optional, optional_size, bytes.len(), stage)?;
    let magic = u16_at(bytes, optional)?;
    let (is_64bit, pointer_bytes, directory_offset) = if machine == 0x14c && magic == 0x10b {
        (false, 4u8, 96usize)
    } else if machine == 0x8664 && magic == 0x20b {
        (true, 8u8, 112usize)
    } else {
        return Err(format!(
            "PE {stage}: unsupported machine/magic 0x{machine:x}/0x{magic:x}"
        ));
    };
    if optional_size < directory_offset {
        return Err(format!("PE {stage}: truncated optional header"));
    }
    let preferred_base = if is_64bit {
        u64_at(bytes, optional + 24)?
    } else {
        u64_at(bytes, optional + 28)? as u64
    };
    let entry_point_rva = u32_at(bytes, optional + 16)?;
    let section_alignment = u32_at(bytes, optional + 32)?;
    let file_alignment = u32_at(bytes, optional + 36)?;
    let image_size = u32_at(bytes, optional + 56)?;
    let header_size = u32_at(bytes, optional + 60)?;
    if !power_of_two(section_alignment)
        || !power_of_two(file_alignment)
        || file_alignment > 65536
        || section_alignment < file_alignment
        || (section_alignment < 4096 && file_alignment != section_alignment)
        || (section_alignment >= 4096 && file_alignment < 512)
    {
        return Err(format!("PE {stage}: invalid section/file alignment"));
    }
    if preferred_base == 0
        || preferred_base % 65536 != 0
        || image_size == 0
        || image_size % section_alignment != 0
        || header_size == 0
        || header_size % file_alignment != 0
        || header_size > image_size
        || preferred_base as u128 + image_size as u128 > 1u128 << (pointer_bytes as u32 * 8)
    {
        return Err(format!(
            "PE {stage}: invalid image base/size or header size"
        ));
    }
    checked_range(0, header_size as usize, bytes.len(), stage)?;
    let directory_count = u32_at(bytes, optional + directory_offset - 4)? as usize;
    if directory_count > 16 || directory_offset + directory_count * 8 > optional_size {
        return Err(format!("PE {stage}: unsupported data directory array"));
    }
    let mut directories = Vec::with_capacity(16);
    for index in 0..16 {
        let (rva, byte_length) = if index < directory_count {
            (
                u32_at(bytes, optional + directory_offset + index * 8)?,
                u32_at(bytes, optional + directory_offset + index * 8 + 4)?,
            )
        } else {
            (0, 0)
        };
        if (rva == 0) != (byte_length == 0) && index != 8 {
            return Err(format!("PE {stage}: inconsistent data directory {index}"));
        }
        let limit = if index == 4 {
            bytes.len()
        } else {
            image_size as usize
        };
        checked_range(rva as usize, byte_length as usize, limit, stage)?;
        directories.push(PeDirectory { rva, byte_length });
    }
    let table = optional + optional_size;
    checked_range(
        table,
        section_count as usize * 40,
        header_size as usize,
        stage,
    )?;
    let mut sections = Vec::with_capacity(section_count as usize);
    let mut end = align(header_size, section_alignment);
    for index in 0..section_count as usize {
        let at = table + index * 40;
        let mut name_end = at;
        while name_end < at + 8 && bytes[name_end] != 0 {
            name_end += 1;
        }
        let name = String::from_utf8_lossy(&bytes[at..name_end.min(at + 8)]).to_string();
        let virtual_size = u32_at(bytes, at + 8)?;
        let rva = u32_at(bytes, at + 12)?;
        let raw_size = u32_at(bytes, at + 16)?;
        let raw_offset = u32_at(bytes, at + 20)?;
        let flags = u32_at(bytes, at + 36)?;
        let mapped_size = align(virtual_size.max(raw_size), section_alignment);
        if rva % section_alignment != 0
            || rva < end
            || (raw_size > 0
                && (raw_offset < header_size
                    || raw_offset % file_alignment != 0
                    || raw_size % file_alignment != 0))
        {
            return Err(format!("PE {stage}: overlapping section {name}"));
        }
        checked_range(raw_offset as usize, raw_size as usize, bytes.len(), stage)?;
        checked_range(
            rva as usize,
            mapped_size as usize,
            image_size as usize,
            stage,
        )?;
        end = rva + mapped_size;
        let read = (flags & 0x4000_0000) != 0;
        let write = (flags & 0x8000_0000) != 0;
        let execute = (flags & 0x2000_0000) != 0;
        let permissions = match (read, write, execute) {
            (true, true, true) => "read-write-execute",
            (true, true, false) => "read-write",
            (true, false, true) => "read-execute",
            (true, false, false) => "read",
            (false, false, true) => "execute",
            (false, true, false) => "read-write",
            (false, true, true) => "read-write-execute",
            (false, false, false) => "none",
        };
        sections.push(PeSection {
            name,
            rva,
            virtual_size,
            mapped_size,
            raw_offset,
            raw_size,
            characteristics: flags,
            permissions,
        });
    }
    Ok(PeFile {
        is_64bit,
        pointer_bytes,
        preferred_base,
        entry_point_rva,
        image_size,
        header_size,
        section_alignment,
        file_alignment,
        characteristics,
        dll_characteristics: u16_at(bytes, optional + 70)?,
        sections,
        directories,
    })
}

/// Exception/unwind directory for PE32+ images (stage `unwind`).
/// 32-bit images return a present-but-empty/zero entry as-is.
pub fn unwind_directory(file: &PeFile) -> &PeDirectory {
    &file.directories[DIRECTORY_EXCEPTION]
}

/// One `RUNTIME_FUNCTION` entry (12 bytes: begin, end, unwind info).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnwindRecord {
    pub begin_rva: u32,
    pub end_rva: u32,
    pub unwind_info_rva: u32,
}

/// Parses exception directory records (`readUnwind`, layout subset).
/// Chained entries and handler data are not followed.
pub fn parse_unwind(bytes: &[u8], file: &PeFile) -> Result<Vec<UnwindRecord>, String> {
    let table = &file.directories[DIRECTORY_EXCEPTION];
    if table.rva == 0 {
        return Ok(Vec::new());
    }
    if file.pointer_bytes != 8 || table.byte_length % 12 != 0 {
        return Err("PE unwind: unsupported exception directory layout".to_string());
    }
    let mut records = Vec::new();
    for index in 0..(table.byte_length / 12) {
        let at = table.rva as usize + index as usize * 12;
        let record = UnwindRecord {
            begin_rva: crate::tls::peek_u32(bytes, file, at as u32)
                .ok_or("PE unwind: truncated")?,
            end_rva: crate::tls::peek_u32(bytes, file, at as u32 + 4)
                .ok_or("PE unwind: truncated")?,
            unwind_info_rva: crate::tls::peek_u32(bytes, file, at as u32 + 8)
                .ok_or("PE unwind: truncated")?,
        };
        if record.begin_rva >= record.end_rva {
            return Err("PE unwind: invalid function range".to_string());
        }
        records.push(record);
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pe_bytes(magic: u16) -> Vec<u8> {
        let mut bytes = vec![0u8; 256];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x40; // pe_offset = 64
        bytes[64] = b'P';
        bytes[65] = b'E';
        bytes[66] = 0;
        bytes[67] = 0;
        bytes[68] = 0x4c;
        bytes[69] = 0x01; // IMAGE_FILE_MACHINE_I386
        bytes[70] = 1;
        bytes[71] = 0; // sections = 1
        bytes[84] = if magic == 0x20b { 240 } else { 224 };
        bytes[85] = 0;
        bytes[88] = magic as u8;
        bytes[89] = (magic >> 8) as u8;
        bytes
    }

    #[test]
    fn parses_32bit() {
        let headers = parse_pe(&pe_bytes(0x10b)).unwrap();
        assert_eq!(headers.machine, 0x014c);
        assert!(!headers.is_64bit);
    }

    #[test]
    fn rejects_bad_signatures() {
        assert!(parse_pe(b"junk").is_err());
    }

    /// Minimal valid PE32+ image: 1 section, alignments 4096/512.
    fn valid_pe64() -> Vec<u8> {
        let mut bytes = vec![0u8; 4096];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x40;
        bytes[64] = b'P';
        bytes[65] = b'E';
        bytes[68] = 0x64;
        bytes[69] = 0x86; // IMAGE_FILE_MACHINE_AMD64
        bytes[70] = 1; // 1 section
        bytes[84] = 240; // optional size (PE32+)
        bytes[86] = 0x02; // IMAGE_FILE_EXECUTABLE_IMAGE
        let optional = 64 + 24;
        bytes[optional] = 0x0b;
        bytes[optional + 1] = 0x02; // magic 0x20b
                                    // image base 0x140000000 at optional+24
        bytes[optional + 24] = 0x00;
        bytes[optional + 25] = 0x00;
        bytes[optional + 26] = 0x00;
        bytes[optional + 27] = 0x40;
        bytes[optional + 28] = 0x01;
        // entry RVA at +16
        bytes[optional + 16] = 0x00;
        bytes[optional + 17] = 0x10;
        // section alignment 4096 at +32, file alignment 512 at +36
        bytes[optional + 32] = 0x00;
        bytes[optional + 33] = 0x10;
        bytes[optional + 36] = 0x00;
        bytes[optional + 37] = 0x02;
        // image size 8192 at +56, header size 512 at +60
        bytes[optional + 56] = 0x00;
        bytes[optional + 57] = 0x20;
        bytes[optional + 60] = 0x00;
        bytes[optional + 61] = 0x02;
        // number of directories = 16 at directory_offset-4 = +108
        bytes[optional + 108] = 16;
        // exception directory (index 3): rva 0x1000, size 12 (one record)
        bytes[optional + 112 + 3 * 8] = 0x00;
        bytes[optional + 113 + 3 * 8] = 0x10;
        bytes[optional + 116 + 3 * 8] = 12;
        // RUNTIME_FUNCTION at raw offset 512: begin 0x1000, end 0x1100.
        bytes[512] = 0x00;
        bytes[513] = 0x10;
        bytes[516] = 0x00;
        bytes[517] = 0x11;
        // section table at optional+240: ".text", rva 0x1000, vsize 0x100, raw 0x200/0x200
        let table = optional + 240;
        bytes[table] = b'.';
        bytes[table + 1] = b't';
        bytes[table + 2] = b'e';
        bytes[table + 3] = b'x';
        bytes[table + 4] = b't';
        bytes[table + 8] = 0x00;
        bytes[table + 9] = 0x01; // virtual size 256
        bytes[table + 12] = 0x00;
        bytes[table + 13] = 0x10; // RVA 0x1000
        bytes[table + 16] = 0x00;
        bytes[table + 17] = 0x02; // raw size 512
        bytes[table + 20] = 0x00;
        bytes[table + 21] = 0x02; // raw offset 512
        bytes[table + 36] = 0x00;
        bytes[table + 37] = 0x00;
        bytes[table + 38] = 0x00;
        bytes[table + 39] = 0x60; // read+execute
        bytes
    }

    #[test]
    fn full_parse_validates_and_unwinds() {
        let file = parse_pe_full(&valid_pe64()).unwrap();
        assert!(file.is_64bit);
        assert_eq!(file.pointer_bytes, 8);
        assert_eq!(file.preferred_base, 0x1_4000_0000);
        assert_eq!(file.sections.len(), 1);
        assert_eq!(file.sections[0].name, ".text");
        assert_eq!(file.sections[0].permissions, "read-execute");
        assert_eq!(file.directories.len(), 16);
        let unwind = unwind_directory(&file);
        assert_eq!(unwind.rva, 0x1000);
        assert_eq!(unwind.byte_length, 12);
        let records = parse_unwind(&valid_pe64(), &file).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].begin_rva, 0x1000);
        assert_eq!(records[0].end_rva, 0x1100);
    }

    #[test]
    fn full_parse_rejects_bad_machine() {
        let mut bytes = valid_pe64();
        bytes[68] = 0x00;
        bytes[69] = 0x00;
        assert!(parse_pe_full(&bytes).is_err());
    }
}
