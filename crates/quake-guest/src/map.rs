// SPDX-License-Identifier: GPL-2.0-or-later
//! PE image mapping.
//! Port of `ImageReader` in `guest/pe/image.ts` and `mapPeImage` in
//! `guest/pe/loader.ts`.

use crate::pe::{parse_pe, parse_pe_full, PeFile};
use crate::sparse_memory::{GuestMapOptions, GuestPermissions, SparseGuestMemory};
use crate::tls::TlsTemplate;

/// Upper bound on contiguous PE virtual image size (256 MiB, matching `map_pe_image_full`).
pub const MAX_PE_IMAGE_BYTES: usize = 256 * 1024 * 1024;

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
        let section_end = virtual_address
            .checked_add(size_of_raw_data)
            .ok_or_else(|| PeError::Truncated("section range overflow".to_string()))?;
        if section_end > MAX_PE_IMAGE_BYTES {
            return Err(PeError::Truncated(
                "PE image exceeds the explicit allocation limit".to_string(),
            ));
        }
        max_end = max_end.max(section_end);
        total = total.max(section_end);
    }
    total = total.max(bytes.len().min(1024 * 1024));
    if total > MAX_PE_IMAGE_BYTES {
        return Err(PeError::Truncated(
            "PE image exceeds the explicit allocation limit".to_string(),
        ));
    }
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

/// One mapped region (`GuestMapping` in `guest/core/contracts.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageMapping {
    pub address: u64,
    pub byte_length: u32,
    pub permissions: &'static str,
    pub label: String,
}

/// Load configuration with its relocated bytes (`PeLoadConfiguration`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappedLoadConfig {
    pub address: u64,
    pub bytes: Vec<u8>,
    pub security_cookie_rva: Option<u32>,
    pub guard_check_rva: Option<u32>,
    pub guard_dispatch_rva: Option<u32>,
    pub guard_flags: u32,
}

/// Mapped PE image (`PeImage` in `guest/pe/image.ts`). `image` holds
/// the relocated bytes with `RVA == byte index`; `base` is the
/// absolute image base the RVAs were relocated for.
#[derive(Clone, Debug)]
pub struct MappedPeImage {
    pub file: PeFile,
    pub base: u64,
    pub image: Vec<u8>,
    pub entry_point: Option<u64>,
    pub mappings: Vec<ImageMapping>,
    pub imports: Vec<crate::imports::MappedImport>,
    pub exports: Vec<crate::exports::PeExport>,
    pub tls: Option<TlsTemplate>,
    pub tls_index_rva: Option<u32>,
    pub unwind: Vec<crate::pe::PeUnwindRecord>,
    pub load_configuration: Option<MappedLoadConfig>,
}

/// `ImageReader` in `guest/pe/image.ts`.
#[derive(Clone, Debug)]
pub struct ImageReader<'a> {
    pub image: &'a [u8],
    pub file: &'a PeFile,
    pub base: u64,
    pub stage: &'a str,
}

impl<'a> ImageReader<'a> {
    pub fn new(image: &'a [u8], file: &'a PeFile, base: u64, stage: &'a str) -> Self {
        Self {
            image,
            file,
            base,
            stage,
        }
    }

    pub fn range(&self, rva: u32, size: u32) -> Result<(), String> {
        let at = rva as usize;
        let len = size as usize;
        if at > self.image.len() || len > self.image.len() - at {
            return Err(format!(
                "PE {}: range {rva}+{size} exceeds {}",
                self.stage,
                self.image.len()
            ));
        }
        if size == 0 {
            return Ok(());
        }
        let mut cursor = rva;
        let end = rva + size;
        if cursor < self.file.header_size {
            cursor = end.min(self.file.header_size);
        }
        for section in &self.file.sections {
            if cursor >= section.rva && cursor < section.rva + section.mapped_size {
                cursor = end.min(section.rva + section.mapped_size);
            }
            if cursor == end {
                return Ok(());
            }
        }
        if cursor != end {
            return Err(format!(
                "PE {}: RVA 0x{rva:x} crosses an unmapped image gap",
                self.stage
            ));
        }
        Ok(())
    }

    pub fn address(&self, rva: u32) -> Result<u64, String> {
        self.range(rva, 1)?;
        Ok(self.base + rva as u64)
    }

    pub fn rva(&self, va: u64, size: u32) -> Result<u32, String> {
        if va < self.base || va - self.base > self.file.image_size as u64 {
            return Err(format!(
                "PE {}: VA 0x{va:x} is outside the image",
                self.stage
            ));
        }
        let rva = (va - self.base) as u32;
        self.range(rva, size)?;
        Ok(rva)
    }

    pub fn executable(&self, rva: u32) -> Result<u64, String> {
        let executable = self.file.sections.iter().any(|section| {
            rva >= section.rva
                && rva < section.rva + section.mapped_size
                && section.permissions.contains("execute")
        });
        if !executable {
            return Err(format!(
                "PE {}: RVA 0x{rva:x} is not executable",
                self.stage
            ));
        }
        self.address(rva)
    }

    pub fn u16(&self, rva: u32) -> Result<u16, String> {
        self.range(rva, 2)?;
        let at = rva as usize;
        Ok(u16::from_le_bytes([self.image[at], self.image[at + 1]]))
    }

    pub fn u32(&self, rva: u32) -> Result<u32, String> {
        self.range(rva, 4)?;
        let at = rva as usize;
        Ok(u32::from_le_bytes(
            self.image[at..at + 4].try_into().unwrap(),
        ))
    }

    pub fn pointer(&self, rva: u32) -> Result<u64, String> {
        self.range(rva, self.file.pointer_bytes as u32)?;
        let at = rva as usize;
        if self.file.pointer_bytes == 4 {
            Ok(u32::from_le_bytes(self.image[at..at + 4].try_into().unwrap()) as u64)
        } else {
            Ok(u64::from_le_bytes(
                self.image[at..at + 8].try_into().unwrap(),
            ))
        }
    }

    pub fn copy(&self, rva: u32, size: u32) -> Result<Vec<u8>, String> {
        self.range(rva, size)?;
        let at = rva as usize;
        Ok(self.image[at..at + size as usize].to_vec())
    }
}

fn read_tls_mapped(reader: &ImageReader<'_>) -> Result<(Option<TlsTemplate>, Option<u32>), String> {
    let table = &reader.file.directories[crate::pe::DIRECTORY_TLS];
    if table.rva == 0 {
        return Ok((None, None));
    }
    let width = reader.file.pointer_bytes as u32;
    if table.byte_length < width * 4 + 8 {
        return Err("PE tls: truncated TLS directory".to_string());
    }
    let start = reader.pointer(table.rva)?;
    let end = reader.pointer(table.rva + width)?;
    let index = reader.pointer(table.rva + width * 2)?;
    let callback_array = reader.pointer(table.rva + width * 3)?;
    let zero_fill_bytes = reader.u32(table.rva + width * 4)?;
    let flags = reader.u32(table.rva + width * 4 + 4)?;
    let alignment_code = (flags >> 20) & 15;
    if end < start
        || end - start > reader.file.image_size as u64
        || alignment_code == 15
        || index == 0
    {
        return Err("PE tls: invalid TLS range, alignment or index address".to_string());
    }
    let size = (end - start) as u32;
    let initialized = if start == 0 && end == 0 {
        Vec::new()
    } else {
        reader.copy(reader.rva(start, size)?, size)?
    };
    let alignment = if alignment_code == 0 {
        1
    } else {
        1u64 << (alignment_code - 1)
    };
    let mut callbacks = Vec::new();
    if callback_array != 0 {
        let mut at = reader.rva(callback_array, width)?;
        loop {
            let callback = reader.pointer(at)?;
            if callback == 0 {
                break;
            }
            callbacks.push(reader.executable(reader.rva(callback, 1)?)?);
            at += width;
        }
    }
    let index_rva = reader.rva(index, 4)?;
    Ok((
        Some(TlsTemplate {
            initialized,
            zero_fill_bytes,
            alignment,
            callbacks,
        }),
        Some(index_rva),
    ))
}

fn read_load_config_mapped(reader: &ImageReader<'_>) -> Result<Option<MappedLoadConfig>, String> {
    let table = &reader.file.directories[crate::pe::DIRECTORY_LOAD_CONFIG];
    if table.rva == 0 {
        return Ok(None);
    }
    let size = reader.u32(table.rva)?;
    if size < 4 {
        return Err("PE load-config: invalid load configuration size".to_string());
    }
    reader.range(table.rva, size)?;
    let width = reader.file.pointer_bytes as u32;
    let field = |offset: u32| -> Result<Option<u32>, String> {
        if offset + width > size {
            return Ok(None);
        }
        let value = reader.pointer(table.rva + offset)?;
        if value == 0 {
            return Ok(None);
        }
        Ok(Some(reader.rva(value, width)?))
    };
    let (cookie, check, dispatch, guard_offset) = if width == 4 {
        (60, 72, 76, 88)
    } else {
        (88, 112, 120, 144)
    };
    let guard_flags = if guard_offset + 4 <= size {
        reader.u32(table.rva + guard_offset)?
    } else {
        0
    };
    Ok(Some(MappedLoadConfig {
        address: reader.address(table.rva)?,
        bytes: reader.copy(table.rva, size)?,
        security_cookie_rva: field(cookie)?,
        guard_check_rva: field(check)?,
        guard_dispatch_rva: field(dispatch)?,
        guard_flags,
    }))
}

/// `mapPeImage` in `guest/pe/loader.ts`: parses, maps, relocates, and
/// reads lifecycle metadata. Import binding and TLS/runtime services
/// are prepared by the caller before execution.
pub fn map_pe_image_full(
    bytes: &[u8],
    base: Option<u64>,
    maximum_image_bytes: Option<u32>,
) -> Result<MappedPeImage, String> {
    let file = parse_pe_full(bytes)?;
    let base = base.unwrap_or(file.preferred_base);
    let maximum = maximum_image_bytes.unwrap_or(256 * 1024 * 1024);
    if maximum == 0 || file.image_size > maximum {
        return Err("PE mapping: image exceeds the explicit allocation limit".to_string());
    }
    if base == 0
        || !base.is_multiple_of(65536)
        || base as u128 + file.image_size as u128 > (1u128 << (file.pointer_bytes as u32 * 8))
    {
        return Err("PE mapping: incompatible guest pointer width or image base".to_string());
    }
    if file.directories[14].rva != 0 {
        return Err("PE mapping: managed CLR images require an unsupported runtime".to_string());
    }
    let mut image = vec![0u8; file.image_size as usize];
    let header = (file.header_size as usize).min(bytes.len());
    image[..header].copy_from_slice(&bytes[..header]);
    for section in &file.sections {
        let start = section.raw_offset as usize;
        let len = section.raw_size as usize;
        image[section.rva as usize..section.rva as usize + len]
            .copy_from_slice(&bytes[start..start + len]);
    }
    let reader = ImageReader::new(&image, &file, base, "mapping");
    for (index, entry) in file.directories.iter().enumerate() {
        if index != 4 && entry.rva != 0 {
            reader.range(entry.rva, entry.byte_length)?;
        }
    }
    crate::relocate::apply_relocations_full(&mut image, &file, base)?;
    let reader = ImageReader::new(&image, &file, base, "mapping");
    let imports = crate::imports::read_imports_mapped(&image, &file)?;
    let exports = crate::exports::read_exports(&image, &file)?;
    let (tls, tls_index_rva) = read_tls_mapped(&reader)?;
    let unwind = crate::pe::parse_unwind_full(&image, &file)?;
    let load_configuration = read_load_config_mapped(&reader)?;
    let entry_point = if file.entry_point_rva == 0 {
        None
    } else {
        Some(reader.executable(file.entry_point_rva)?)
    };
    let header_mapped = file.header_size.div_ceil(file.section_alignment) * file.section_alignment;
    let mut mappings = vec![ImageMapping {
        address: base,
        byte_length: header_mapped,
        permissions: "read",
        label: "pe:PE headers".to_string(),
    }];
    for section in &file.sections {
        if section.mapped_size > 0 {
            mappings.push(ImageMapping {
                address: base + section.rva as u64,
                byte_length: section.mapped_size,
                permissions: section.permissions,
                label: format!("pe:{}", section.name),
            });
        }
    }
    Ok(MappedPeImage {
        file,
        base,
        image,
        entry_point,
        mappings,
        imports,
        exports,
        tls,
        tls_index_rva,
        unwind,
        load_configuration,
    })
}

fn parse_guest_permissions(name: &str) -> GuestPermissions {
    match name {
        "read" => GuestPermissions::Read,
        "read-write" => GuestPermissions::ReadWrite,
        "read-execute" => GuestPermissions::ReadExecute,
        "read-write-execute" => GuestPermissions::ReadWriteExecute,
        "execute" => GuestPermissions::Execute,
        _ => GuestPermissions::None,
    }
}

/// Map a PE32 / PE32+ image sparsely into [`SparseGuestMemory`] at its
/// preferred base (e.g. `0x1_8000_0000` on PE64) or at an explicit rebased
/// `base` (applying base relocations). Never allocates `0..image_base`.
pub fn map_pe_into_sparse_memory(
    bytes: &[u8],
    memory: &mut SparseGuestMemory,
    base: Option<u64>,
    maximum_image_bytes: Option<u32>,
) -> Result<MappedPeImage, String> {
    let mapped = map_pe_image_full(bytes, base, maximum_image_bytes)?;
    for region in &mapped.mappings {
        let rva = region
            .address
            .checked_sub(mapped.base)
            .ok_or_else(|| "PE sparse map: mapping precedes image base".to_string())?
            as usize;
        let len = region.byte_length as usize;
        if rva > mapped.image.len() || len > mapped.image.len() - rva {
            return Err(format!(
                "PE sparse map: region {} ({rva:#x}+{len:#x}) exceeds image length",
                region.label
            ));
        }
        memory
            .map(GuestMapOptions {
                base: region.address,
                byte_length: len,
                permissions: parse_guest_permissions(region.permissions),
                label: region.label.clone(),
                bytes: Some(mapped.image[rva..rva + len].to_vec()),
            })
            .map_err(|e| format!("PE sparse map failed for {}: {e}", region.label))?;
    }
    Ok(mapped)
}
