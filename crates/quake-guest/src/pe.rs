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
        u32_at(bytes, optional + 24)?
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
    value.div_ceil(alignment) * alignment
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
    if !(1..=96).contains(&section_count) || (characteristics & 2) == 0 {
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
        u32_at(bytes, optional + 28)? as u64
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
    if file.pointer_bytes != 8 || !table.byte_length.is_multiple_of(12) {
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

/// Full `PeUnwindRecord` (`guest/pe/image.ts`): exact `UNWIND_INFO`
/// header/codes, optional handler RVA, and chained `RUNTIME_FUNCTION`.
#[derive(Clone, Debug, PartialEq)]
pub struct PeUnwindRecord {
    pub begin_rva: u32,
    pub end_rva: u32,
    pub unwind_info_rva: u32,
    pub version: u32,
    pub flags: u32,
    pub handler_rva: Option<u32>,
    pub handler_data_rva: Option<u32>,
    pub chained: Option<Box<PeUnwindRecord>>,
    pub metadata: Vec<u8>,
}

fn unwind_u32(image: &[u8], rva: u32) -> Result<u32, String> {
    let at = rva as usize;
    image
        .get(at..at + 4)
        .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
        .ok_or_else(|| "PE unwind: truncated".to_string())
}

fn unwind_executable(file: &PeFile, rva: u32) -> Result<(), String> {
    let executable = file.sections.iter().any(|section| {
        rva >= section.rva
            && rva < section.rva + section.mapped_size
            && section.permissions.contains("execute")
    });
    if executable {
        Ok(())
    } else {
        Err(format!("PE unwind: RVA 0x{rva:x} is not executable"))
    }
}

fn unwind_entry(
    image: &[u8],
    file: &PeFile,
    begin_rva: u32,
    end_rva: u32,
    unwind_info_rva: u32,
    ancestors: &mut std::collections::HashSet<u32>,
) -> Result<PeUnwindRecord, String> {
    if begin_rva >= end_rva || ancestors.contains(&unwind_info_rva) || ancestors.len() > 64 {
        return Err("PE unwind: invalid function range or cyclic unwind chain".to_string());
    }
    unwind_executable(file, begin_rva)?;
    unwind_executable(file, end_rva - 1)?;
    if !unwind_info_rva.is_multiple_of(4) {
        return Err("PE unwind: unaligned unwind metadata".to_string());
    }
    let header = unwind_u32(image, unwind_info_rva)?;
    let version = header & 7;
    let flags = (header >> 3) & 31;
    let count = (header >> 16) & 255;
    if (version != 1 && version != 2) || (flags & !7) != 0 || ((flags & 4) != 0 && (flags & 3) != 0)
    {
        return Err(format!(
            "PE unwind: unsupported version/flags {version}/{flags}"
        ));
    }
    let tail = unwind_info_rva + 4 + count.div_ceil(2) * 4;
    let mut chained = None;
    let mut handler_rva = None;
    let mut handler_data_rva = None;
    let mut size = tail - unwind_info_rva;
    if (flags & 4) != 0 {
        let mut next = ancestors.clone();
        next.insert(unwind_info_rva);
        let entry = unwind_entry(
            image,
            file,
            unwind_u32(image, tail)?,
            unwind_u32(image, tail + 4)?,
            unwind_u32(image, tail + 8)?,
            &mut next,
        )?;
        chained = Some(Box::new(entry));
        size += 12;
    } else if (flags & 3) != 0 {
        let handler = unwind_u32(image, tail)?;
        unwind_executable(file, handler)?;
        handler_rva = Some(handler);
        handler_data_rva = Some(tail + 4);
        size += 4;
    }
    let at = unwind_info_rva as usize;
    let metadata = image
        .get(at..at + size as usize)
        .ok_or_else(|| "PE unwind: truncated".to_string())?
        .to_vec();
    Ok(PeUnwindRecord {
        begin_rva,
        end_rva,
        unwind_info_rva,
        version,
        flags,
        handler_rva,
        handler_data_rva,
        chained,
        metadata,
    })
}

/// `readUnwind` in `guest/pe/directories.ts`. `image` is the mapped
/// image (`RVA == byte index`); the table must be sorted by start RVA.
pub fn parse_unwind_full(image: &[u8], file: &PeFile) -> Result<Vec<PeUnwindRecord>, String> {
    let table = &file.directories[DIRECTORY_EXCEPTION];
    if table.rva == 0 {
        return Ok(Vec::new());
    }
    if file.pointer_bytes != 8 || !table.byte_length.is_multiple_of(12) {
        return Err("PE unwind: unsupported exception directory layout".to_string());
    }
    let mut result = Vec::new();
    let mut previous: Option<u32> = None;
    for index in 0..(table.byte_length / 12) {
        let at = table.rva + index * 12;
        let begin = unwind_u32(image, at)?;
        if previous.is_some_and(|last| begin <= last) {
            return Err("PE unwind: unsorted runtime function table".to_string());
        }
        previous = Some(begin);
        let mut ancestors = std::collections::HashSet::new();
        result.push(unwind_entry(
            image,
            file,
            begin,
            unwind_u32(image, at + 4)?,
            unwind_u32(image, at + 8)?,
            &mut ancestors,
        )?);
    }
    Ok(result)
}
