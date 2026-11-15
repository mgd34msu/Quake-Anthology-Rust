// SPDX-License-Identifier: GPL-2.0-or-later
//! DWARF unwind region indexing.
//! Port of `src/guest/elf/unwind.ts` (DwarfReader, `readFrames`,
//! `readElfUnwind`). Memory copies go through `X87Memory`.

use std::collections::BTreeMap;

use crate::elf::{checked_number, elf_file_offset, ElfInspection};
use crate::x87::X87Memory;

/// `GuestUnwindRegion` (`GuestImage` coverage, unwind subset).
#[derive(Clone, Debug, PartialEq)]
pub struct GuestUnwindRegion {
    pub start: u64,
    pub end: u64,
    pub format: String,
    pub metadata: Vec<u8>,
}

struct Cursor {
    position: usize,
}

struct Cie {
    encoding: u8,
    augmentation: bool,
}

struct DwarfReader<'a> {
    bytes: &'a [u8],
    address: u64,
    pointer_bytes: u8,
    data_relative_base: Option<u64>,
}

impl<'a> DwarfReader<'a> {
    fn new(bytes: &'a [u8], address: u64, pointer_bytes: u8, data_relative_base: Option<u64>) -> Self {
        Self { bytes, address, pointer_bytes, data_relative_base }
    }

    fn require(&self, cursor: &mut Cursor, amount: usize, end: usize) -> Result<usize, String> {
        let offset = cursor.position;
        if amount.checked_add(offset).map_or(true, |limit| limit > end) {
            return Err("truncated DWARF unwind record".to_string());
        }
        cursor.position += amount;
        Ok(offset)
    }

    fn byte(&self, cursor: &mut Cursor) -> Result<u8, String> {
        let offset = self.require(cursor, 1, self.bytes.len())?;
        Ok(self.bytes[offset])
    }

    fn u16(&self, cursor: &mut Cursor) -> Result<u16, String> {
        let offset = self.require(cursor, 2, self.bytes.len())?;
        Ok(u16::from_le_bytes(self.bytes[offset..offset + 2].try_into().unwrap()))
    }

    fn i16(&self, cursor: &mut Cursor) -> Result<i16, String> {
        let offset = self.require(cursor, 2, self.bytes.len())?;
        Ok(i16::from_le_bytes(self.bytes[offset..offset + 2].try_into().unwrap()))
    }

    fn u32(&self, cursor: &mut Cursor) -> Result<u32, String> {
        let offset = self.require(cursor, 4, self.bytes.len())?;
        Ok(u32::from_le_bytes(self.bytes[offset..offset + 4].try_into().unwrap()))
    }

    fn i32(&self, cursor: &mut Cursor) -> Result<i32, String> {
        let offset = self.require(cursor, 4, self.bytes.len())?;
        Ok(i32::from_le_bytes(self.bytes[offset..offset + 4].try_into().unwrap()))
    }

    fn u64(&self, cursor: &mut Cursor) -> Result<u64, String> {
        let offset = self.require(cursor, 8, self.bytes.len())?;
        Ok(u64::from_le_bytes(self.bytes[offset..offset + 8].try_into().unwrap()))
    }

    fn i64(&self, cursor: &mut Cursor) -> Result<i64, String> {
        let offset = self.require(cursor, 8, self.bytes.len())?;
        Ok(i64::from_le_bytes(self.bytes[offset..offset + 8].try_into().unwrap()))
    }

    fn leb(&self, cursor: &mut Cursor, signed: bool) -> Result<u64, String> {
        let mut value = 0u64;
        let mut shift = 0u32;
        while shift < 70 {
            let byte = self.byte(cursor)?;
            value |= ((byte & 127) as u64) << shift;
            if byte & 128 == 0 {
                if signed && byte & 64 != 0 {
                    return Ok(value.wrapping_sub(1u64 << (shift + 7)));
                }
                return Ok(value);
            }
            shift += 7;
        }
        Err("oversized DWARF LEB128".to_string())
    }

    fn encoded(&self, cursor: &mut Cursor, encoding: u8, relative: bool) -> Result<u64, String> {
        if encoding == 0xff {
            return Err("omitted DWARF pointer used as an address".to_string());
        }
        if encoding & 0x70 == 0x50 {
            let absolute = self.address.wrapping_add(cursor.position as u64);
            let alignment = (absolute as u128).wrapping_rem(self.pointer_bytes as u128) as u64;
            let padding = (self.pointer_bytes as u64 - alignment) % self.pointer_bytes as u64;
            cursor.position += padding as usize;
        }
        let address = self.address.wrapping_add(cursor.position as u64);
        let mut value = match encoding & 15 {
            0 => {
                if self.pointer_bytes == 8 {
                    self.u64(cursor)?
                } else {
                    self.u32(cursor)? as u64
                }
            }
            1 => self.leb(cursor, false)?,
            2 => self.u16(cursor)? as u64,
            3 => self.u32(cursor)? as u64,
            4 => self.u64(cursor)?,
            9 => self.leb(cursor, true)?,
            10 => self.i16(cursor)? as u64,
            11 => self.i32(cursor)? as u64,
            12 => self.i64(cursor)? as u64,
            _ => return Err(format!("unsupported DWARF pointer encoding 0x{encoding:x}")),
        };
        if relative {
            match encoding & 0x70 {
                0 | 0x50 => {}
                0x10 => value = value.wrapping_add(address),
                0x30 => {
                    let Some(base) = self.data_relative_base else {
                        return Err("DWARF data-relative pointer requires an explicit base".to_string());
                    };
                    value = value.wrapping_add(base);
                }
                other => {
                    return Err(format!("unsupported DWARF relative pointer base 0x{other:x}"));
                }
            }
        }
        Ok(value)
    }
}

fn read_frames(
    bytes: &[u8],
    address: u64,
    elf: &ElfInspection,
    debug: bool,
    load_bias: u64,
) -> Result<Vec<GuestUnwindRegion>, String> {
    let reader = DwarfReader::new(bytes, address, elf.abi.pointer_bytes, None);
    let mut cursor = Cursor { position: 0 };
    let mut cies: BTreeMap<usize, Cie> = BTreeMap::new();
    let mut regions = Vec::new();
    while cursor.position < bytes.len() {
        let start = cursor.position;
        if bytes.len() - start < 4 && bytes[start..].iter().all(|value| *value == 0) {
            break;
        }
        let initial = reader.u32(&mut cursor)?;
        if initial == 0 {
            break;
        }
        let wide_length = initial == 0xffff_ffff;
        let length = if wide_length {
            checked_number(reader.u64(&mut cursor)?, "DWARF record length")? as usize
        } else {
            initial as usize
        };
        let end = cursor.position + length;
        if end > bytes.len() || length < if wide_length { 8 } else { 4 } {
            return Err("invalid DWARF record length".to_string());
        }
        let id_position = cursor.position;
        let id = if wide_length { reader.u64(&mut cursor)? } else { reader.u32(&mut cursor)? as u64 };
        let is_cie = if debug {
            id == if wide_length { u64::MAX } else { 0xffff_ffff }
        } else {
            id == 0
        };
        if is_cie {
            let version = reader.byte(&mut cursor)?;
            if version != 1 && version != 3 && version != 4 {
                return Err(format!("unsupported CIE version {version}"));
            }
            let mut augmentation = String::new();
            loop {
                let byte = reader.byte(&mut cursor)?;
                if byte == 0 {
                    break;
                }
                augmentation.push(byte as char);
            }
            if version == 4 && (reader.byte(&mut cursor)? != elf.abi.pointer_bytes || reader.byte(&mut cursor)? != 0) {
                return Err("unsupported CIE address or segment size".to_string());
            }
            reader.leb(&mut cursor, false)?;
            reader.leb(&mut cursor, true)?;
            if version == 1 {
                reader.byte(&mut cursor)?;
            } else {
                reader.leb(&mut cursor, false)?;
            }
            let mut encoding = 0u8;
            let has_augmentation = augmentation.starts_with('z');
            if has_augmentation {
                let size = checked_number(reader.leb(&mut cursor, false)?, "CIE augmentation size")? as usize;
                let augmentation_end = cursor.position + size;
                if augmentation_end > end {
                    return Err("CIE augmentation exceeds record".to_string());
                }
                for code in augmentation[1..].chars() {
                    match code {
                        'R' => encoding = reader.byte(&mut cursor)?,
                        'L' => {
                            reader.byte(&mut cursor)?;
                        }
                        'P' => {
                            let personality_encoding = reader.byte(&mut cursor)?;
                            reader.encoded(&mut cursor, personality_encoding, false)?;
                        }
                        'S' => {}
                        other => return Err(format!("unsupported CIE augmentation {other}")),
                    }
                }
                if cursor.position > augmentation_end {
                    return Err("CIE fields exceed augmentation size".to_string());
                }
                cursor.position = augmentation_end;
            } else if !augmentation.is_empty() {
                return Err(format!("unsupported CIE augmentation {augmentation}"));
            }
            cies.insert(start, Cie { encoding, augmentation: has_augmentation });
        } else {
            let cie_position = if debug {
                checked_number(id, "debug CIE offset")? as usize
            } else {
                id_position.wrapping_sub(checked_number(id, "CIE displacement")? as usize)
            };
            let Some(cie) = cies.get(&cie_position) else {
                return Err("FDE references an unavailable CIE".to_string());
            };
            let mut pc = reader.encoded(&mut cursor, cie.encoding, true)?;
            if cie.encoding & 0x80 != 0 {
                return Err("indirect FDE pointer requires memory access".to_string());
            }
            let range = reader.encoded(&mut cursor, cie.encoding & 15, false)?;
            if debug {
                pc = pc.wrapping_add(load_bias);
            }
            if cie.augmentation {
                let size = checked_number(reader.leb(&mut cursor, false)?, "FDE augmentation size")? as usize;
                reader.require(&mut cursor, size, end)?;
            }
            if range == 0 {
                // Zero-range FDEs index an empty span and are skipped.
            } else {
                regions.push(GuestUnwindRegion {
                    start: pc,
                    end: pc.wrapping_add(range),
                    format: if debug { "elf-debug-frame".to_string() } else { "elf-eh-frame".to_string() },
                    metadata: bytes.to_vec(),
                });
            }
        }
        if cursor.position > end {
            return Err("unwind fields exceed record".to_string());
        }
        cursor.position = end;
    }
    Ok(regions)
}

/// `readElfUnwind`: section and PT_GNU_EH_FRAME region indexing.
/// Allocated sections and the EH-frame pointer copy through `memory`.
pub fn read_elf_unwind(
    elf: &ElfInspection,
    source: &[u8],
    memory: &dyn X87Memory,
    load_bias: u64,
) -> Result<Vec<GuestUnwindRegion>, String> {
    let mut regions = Vec::new();
    let sections: Vec<_> = elf
        .sections
        .iter()
        .filter(|section| section.name == ".eh_frame" || section.name == ".debug_frame")
        .collect();
    for section in &sections {
        let allocated = section.flags & 2 != 0;
        let (bytes, address) = if allocated {
            let guest_address = load_bias.wrapping_add(section.address);
            let copied = memory
                .copy(guest_address, section.size as usize)
                .map_err(|_| "Cannot read memory".to_string())?;
            (copied, guest_address)
        } else {
            let start = section.offset as usize;
            let end = start + section.size as usize;
            if end > source.len() {
                return Err("section exceeds file".to_string());
            }
            (source[start..end].to_vec(), section.address)
        };
        regions.extend(read_frames(
            &bytes,
            address,
            elf,
            section.name == ".debug_frame",
            load_bias,
        )?);
    }
    if !sections.iter().any(|section| section.name == ".eh_frame") {
        if let Some(header) = elf.segments.iter().find(|segment| segment.typ == 0x6474_e550) {
            let guest_address = load_bias.wrapping_add(header.address);
            let bytes = memory
                .copy(guest_address, header.file_size as usize)
                .map_err(|_| "Cannot read memory".to_string())?;
            let reader = DwarfReader::new(&bytes, guest_address, elf.abi.pointer_bytes, Some(guest_address));
            let mut cursor = Cursor { position: 0 };
            if reader.byte(&mut cursor)? != 1 {
                return Err("unsupported GNU EH frame header version".to_string());
            }
            let encoding = reader.byte(&mut cursor)?;
            reader.byte(&mut cursor)?;
            reader.byte(&mut cursor)?;
            if encoding & 0x80 != 0 {
                return Err("indirect GNU EH frame section pointer is unsupported".to_string());
            }
            let address = reader.encoded(&mut cursor, encoding, true)?;
            let original_address = address.wrapping_sub(load_bias);
            let Some(segment) = elf
                .segments
                .iter()
                .find(|item| item.typ == 1 && original_address >= item.address && original_address < item.address + item.file_size)
            else {
                return Err("GNU EH frame pointer has no load segment".to_string());
            };
            let available = segment.file_size - checked_number(original_address - segment.address, "EH frame displacement")?;
            elf_file_offset(&elf.segments, original_address, available as usize)?;
            let copied = memory.copy(address, available as usize).map_err(|_| "Cannot read memory".to_string())?;
            regions.extend(read_frames(&copied, address, elf, false, load_bias)?);
        }
    }
    Ok(regions)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct EmptyMemory;

    impl X87Memory for EmptyMemory {
        fn copy(&self, _address: u64, _byte_length: usize) -> Result<Vec<u8>, crate::x87::X87Error> {
            Err(crate::x87::X87Error::Unsupported)
        }

        fn copy_into(&self, _address: u64, _destination: &mut [u8]) -> Result<(), crate::x87::X87Error> {
            Err(crate::x87::X87Error::Unsupported)
        }

        fn write(&mut self, _address: u64, _bytes: &[u8]) -> Result<(), crate::x87::X87Error> {
            Err(crate::x87::X87Error::Unsupported)
        }
    }

    fn debug_frame_bytes() -> Vec<u8> {
        // .debug_frame: one CIE (no augmentation, encoding 0) and one
        // FDE covering pc 0x1000..0x1010.
        let mut frame = Vec::new();
        frame.extend_from_slice(&9u32.to_le_bytes());
        frame.extend_from_slice(&0xffff_ffffu32.to_le_bytes());
        frame.push(1); // version
        frame.push(0); // augmentation
        frame.push(1); // code alignment (leb 1)
        frame.push(0x7f); // data alignment -1 (leb)
        frame.push(0); // return address register
        frame.extend_from_slice(&20u32.to_le_bytes());
        frame.extend_from_slice(&0u32.to_le_bytes());
        frame.extend_from_slice(&0x1000u64.to_le_bytes());
        frame.extend_from_slice(&0x10u64.to_le_bytes());
        frame
    }

    fn elf_with_debug_frame() -> ElfInspection {
        let frame = debug_frame_bytes();
        ElfInspection {
            abi: quake_contracts::execution::NativeAbi {
                kind: quake_contracts::execution::NativeAbiKind::LinuxX8664,
                pointer_bytes: 8,
                call: quake_contracts::execution::NativeCallKind::Cdecl,
            },
            image_type: crate::elf::ElfType::Executable,
            entry_point: 0,
            segments: Vec::new(),
            sections: vec![crate::elf::ElfSection {
                name: ".debug_frame".to_string(),
                typ: 1,
                flags: 0,
                address: 0,
                offset: 0,
                size: frame.len() as u64,
                link: 0,
                info: 0,
                entry_size: 0,
            }],
            dynamic: Vec::new(),
            needed_libraries: Vec::new(),
            soname: None,
            interpreter: None,
            runpath: None,
            rpath: None,
            symbols: Vec::new(),
            relocations: Vec::new(),
        }
    }

    #[test]
    fn debug_frame_region_indexed() {
        let mut elf = elf_with_debug_frame();
        let frame = debug_frame_bytes();
        let memory = EmptyMemory;
        let regions = read_elf_unwind(&elf, &frame, &memory, 0).unwrap();
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].start, 0x1000);
        assert_eq!(regions[0].end, 0x1010);
        assert_eq!(regions[0].format, "elf-debug-frame");
        elf.sections.clear();
        assert!(read_elf_unwind(&elf, &frame, &memory, 0).unwrap().is_empty());
    }

    #[test]
    fn leb_sign_extension() {
        let mut reader = DwarfReader::new(&[0xff, 0x7f], 0, 8, None);
        let mut cursor = Cursor { position: 0 };
        // value = 0x7f | 0x7f << 7 = 0x3fff, sign bit set -> -1.
        assert_eq!(reader.leb(&mut cursor, true).unwrap(), u64::MAX);
    }
}