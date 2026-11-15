// SPDX-License-Identifier: GPL-2.0-or-later
//! ELF inspection.
//! Port of `src/guest/elf/parse.ts` (`checkedNumber`, `elfFileOffset`,
//! `inspectElf`) and the `symbolImport` / `elfAddress` /
//! `definedSymbolAddress` helpers in `src/guest/elf/relocate.ts`.

/// `ElfSegment` in `guest/elf/parse.ts` (virtual-address view).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ElfSegment {
    pub typ: u32,
    pub flags: u32,
    pub offset: u64,
    pub address: u64,
    pub file_size: u64,
    pub memory_size: u64,
    pub alignment: u64,
}

/// `ElfSection` in `guest/elf/parse.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElfSection {
    pub name: String,
    pub typ: u32,
    pub flags: u64,
    pub address: u64,
    pub offset: u64,
    pub size: u64,
    pub link: u32,
    pub info: u32,
    pub entry_size: u64,
}

/// `ElfVersion` in `guest/elf/parse.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElfVersion {
    pub name: String,
    pub library: String,
    pub hidden: bool,
    pub weak: bool,
}

/// `ElfRelocation` in `guest/elf/parse.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ElfRelocation {
    pub address: u64,
    pub typ: u32,
    pub symbol_index: u32,
    pub addend: Option<i64>,
    pub table: ElfRelocationTable,
}

/// Relocation source table (`ElfRelocation.table`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElfRelocationTable {
    Rel,
    Rela,
    PltRel,
    PltRela,
    Relr,
}

/// ELF object type (`ElfInspection.type`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElfType {
    Shared,
    Executable,
}

/// `ElfInspection` in `guest/elf/parse.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ElfInspection {
    pub abi: quake_contracts::execution::NativeAbi,
    pub image_type: ElfType,
    pub entry_point: u64,
    pub segments: Vec<ElfSegment>,
    pub sections: Vec<ElfSection>,
    pub dynamic: Vec<(u64, Vec<u64>)>,
    pub needed_libraries: Vec<String>,
    pub soname: Option<String>,
    pub interpreter: Option<String>,
    pub runpath: Option<String>,
    pub rpath: Option<String>,
    pub symbols: Vec<ParsedElfSymbol>,
    pub relocations: Vec<ElfRelocation>,
}

/// One parsed ELF symbol (`ElfSymbol` in `guest/elf/parse.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedElfSymbol {
    pub index: usize,
    pub name: String,
    pub value: u64,
    pub size: u64,
    pub binding: u32,
    pub typ: u32,
    pub visibility: u32,
    pub section: u32,
    pub version: Option<ElfVersion>,
}

/// `checkedNumber`: bigint to checked host index.
pub fn checked_number(value: u64, description: &str) -> Result<u64, String> {
    if value > (1u64 << 53) - 1 {
        return Err(format!("ELF: {description} exceeds checked host indexing"));
    }
    Ok(value)
}

/// `elfFileOffset`: program-header virtual addresses, never section
/// offsets, locate dynamic data.
pub fn elf_file_offset(segments: &[ElfSegment], address: u64, size: usize) -> Result<u64, String> {
    for segment in segments {
        if segment.typ != 1 || address < segment.address {
            continue;
        }
        let displacement = address - segment.address;
        if displacement.checked_add(size as u64).is_some_and(|end| end <= segment.file_size) {
            return checked_number(segment.offset + displacement, "segment displacement");
        }
    }
    Err(format!(
        "ELF: virtual file range 0x{address:x}+{size} has no PT_LOAD backing"
    ))
}

/// `dynamicValue` in `guest/elf/parse.ts`: the first value for a
/// `DT_*` tag, if present.
pub fn dynamic_value(dynamic: &[(u64, Vec<u64>)], tag: u64) -> Option<u64> {
    dynamic
        .iter()
        .find(|(entry_tag, _)| *entry_tag == tag)
        .and_then(|(_, values)| values.first().copied())
}

/// `symbolImport` in `guest/elf/relocate.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestSymbolImport {
    pub library: String,
    pub name: String,
    pub version: Option<String>,
    pub slot: u64,
    pub weak: bool,
}

/// `symbolImport` in `guest/elf/relocate.ts` (binding 2 is weak).
#[allow(clippy::too_many_arguments)]
pub fn symbol_import(
    library: String,
    name: String,
    version: Option<String>,
    slot: u64,
    binding: u8,
) -> GuestSymbolImport {
    GuestSymbolImport {
        library,
        name,
        version,
        slot,
        weak: binding == 2,
    }
}

/// `elfAddress` in `guest/elf/relocate.ts`: an image-relative
/// value backing an absolute `GuestAddress`.
pub fn elf_address(value: u64) -> u64 {
    value
}

/// One ELF symbol (`ElfSymbol`, staged).
#[derive(Clone, Debug, PartialEq)]
pub struct ElfSymbol {
    pub name: String,
    pub value: u64,
    pub section: u16,
    pub kind: u8,
}

/// `definedSymbolAddress` in `guest/elf/relocate.ts` (without the
/// GNU IFUNC resolver; IFUNC symbols name the missing host).
pub fn defined_symbol_address(load_bias: u64, symbol: &ElfSymbol) -> Result<u64, String> {
    if symbol.section == 0xfff2 {
        return Err(format!("ELF: unallocated COMMON symbol {}", symbol.name));
    }
    if (0xff00..0xffff).contains(&symbol.section) && symbol.section != 0xfff1 {
        return Err(format!(
            "ELF: unsupported reserved symbol section for {}",
            symbol.name
        ));
    }
    if symbol.kind == 6 {
        return Err(format!(
            "ELF: TLS symbol {} is an offset, not an image address",
            symbol.name
        ));
    }
    let raw = if symbol.section == 0xfff1 {
        symbol.value
    } else {
        load_bias + symbol.value
    };
    if symbol.kind == 10 {
        return Err(format!(
            "ELF: GNU IFUNC {} requires guest resolver execution",
            symbol.name
        ));
    }
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_bounds() {
        assert_eq!(checked_number(42, "x").unwrap(), 42);
        assert_eq!(checked_number((1u64 << 53) - 1, "x").unwrap(), (1u64 << 53) - 1);
        assert!(checked_number(1u64 << 53, "x").is_err());
    }

    #[test]
    fn dynamic_and_import() {
        let dynamic = [(1u64, vec![0x1000]), (1, vec![0x2000]), (2, vec![])];
        assert_eq!(dynamic_value(&dynamic, 1), Some(0x1000));
        assert_eq!(dynamic_value(&dynamic, 2), None);
        assert_eq!(dynamic_value(&dynamic, 9), None);
        let import = symbol_import(
            "lib.so".to_owned(),
            "sym".to_owned(),
            Some("v1".to_owned()),
            0x40,
            2,
        );
        assert_eq!(import.slot, 0x40);
        assert!(import.weak);
        let strong = symbol_import("lib.so".to_owned(), "sym".to_owned(), None, 0x40, 1);
        assert!(!strong.weak);
    }

    #[test]
    fn symbol_addresses() {
        let symbol = ElfSymbol {
            name: "sym".to_owned(),
            value: 0x1000,
            section: 1,
            kind: 2,
        };
        assert_eq!(defined_symbol_address(0x8000, &symbol), Ok(0x9000));
        let absolute = ElfSymbol {
            section: 0xfff1,
            ..symbol.clone()
        };
        assert_eq!(defined_symbol_address(0x8000, &absolute), Ok(0x1000));
        let common = ElfSymbol {
            section: 0xfff2,
            ..symbol.clone()
        };
        assert!(defined_symbol_address(0, &common).is_err());
        let ifunc = ElfSymbol {
            kind: 10,
            ..symbol.clone()
        };
        assert!(defined_symbol_address(0, &ifunc).is_err());
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn range(&self, offset: u64, size: u64) -> Result<(), String> {
        let len = self.bytes.len() as u64;
        if offset.checked_add(size).is_some_and(|end| end <= len) {
            Ok(())
        } else {
            Err(format!("ELF: file range {offset}+{size} exceeds {len} bytes"))
        }
    }

    fn u8(&self, offset: u64) -> Result<u8, String> {
        self.range(offset, 1)?;
        Ok(self.bytes[offset as usize])
    }

    fn u16(&self, offset: u64) -> Result<u16, String> {
        self.range(offset, 2)?;
        let index = offset as usize;
        Ok(u16::from_le_bytes([self.bytes[index], self.bytes[index + 1]]))
    }

    fn u32(&self, offset: u64) -> Result<u32, String> {
        self.range(offset, 4)?;
        let index = offset as usize;
        Ok(u32::from_le_bytes([
            self.bytes[index],
            self.bytes[index + 1],
            self.bytes[index + 2],
            self.bytes[index + 3],
        ]))
    }

    fn word(&self, offset: u64, wide: bool) -> Result<u64, String> {
        self.range(offset, if wide { 8 } else { 4 })?;
        let index = offset as usize;
        if wide {
            Ok(u64::from_le_bytes([
                self.bytes[index],
                self.bytes[index + 1],
                self.bytes[index + 2],
                self.bytes[index + 3],
                self.bytes[index + 4],
                self.bytes[index + 5],
                self.bytes[index + 6],
                self.bytes[index + 7],
            ]))
        } else {
            Ok(self.u32(offset)? as u64)
        }
    }

    fn signed(&self, offset: u64, wide: bool) -> Result<i64, String> {
        self.range(offset, if wide { 8 } else { 4 })?;
        let index = offset as usize;
        if wide {
            Ok(i64::from_le_bytes([
                self.bytes[index],
                self.bytes[index + 1],
                self.bytes[index + 2],
                self.bytes[index + 3],
                self.bytes[index + 4],
                self.bytes[index + 5],
                self.bytes[index + 6],
                self.bytes[index + 7],
            ]))
        } else {
            Ok(self.u32(offset)? as i32 as i64)
        }
    }

    fn string(&self, offset: u64, maximum: u64) -> Result<String, String> {
        self.range(offset, maximum)?;
        let start = offset as usize;
        let limit = start + maximum as usize;
        let mut end = start;
        while end < limit && self.bytes[end] != 0 {
            end += 1;
        }
        if end == limit {
            return Err(format!("ELF: unterminated string at {offset}"));
        }
        Ok(String::from_utf8_lossy(&self.bytes[start..end]).into_owned())
    }
}

struct VersionInfo {
    name: String,
    library: String,
    weak: bool,
}

/// `inspectElf` in `guest/elf/parse.ts`.
pub fn inspect_elf(bytes: &[u8]) -> Result<ElfInspection, String> {
    use quake_contracts::execution::{NativeAbi, NativeAbiKind, NativeCallKind};
    let r = Reader { bytes };
    if r.u32(0)? != 0x464c_457f {
        return Err("ELF: invalid magic".to_string());
    }
    let elf_class = r.u8(4)?;
    if elf_class != 1 && elf_class != 2 {
        return Err(format!("ELF: unsupported class {elf_class}"));
    }
    let wide = elf_class == 2;
    if r.u8(5)? != 1 || r.u8(6)? != 1 || r.u32(20)? != 1 {
        return Err("ELF: only little-endian ELF version 1 is supported".to_string());
    }
    if (r.u8(7)? != 0 && r.u8(7)? != 3) || r.u8(8)? != 0 {
        return Err("ELF: unsupported OS ABI or ABI version".to_string());
    }
    let object_type = r.u16(16)?;
    if object_type != 2 && object_type != 3 {
        return Err(format!("ELF: expected ET_EXEC or ET_DYN, found {object_type}"));
    }
    let machine = r.u16(18)?;
    if machine != (if wide { 62 } else { 3 }) {
        return Err(format!("ELF: unsupported class/machine combination {elf_class}/{machine}"));
    }
    if r.u32(if wide { 48 } else { 36 })? != 0 {
        return Err("ELF: unsupported machine flags".to_string());
    }
    if r.u16(if wide { 52 } else { 40 })? != (if wide { 64 } else { 52 }) {
        return Err("ELF: incorrect ELF header size".to_string());
    }
    let phoff = checked_number(r.word(if wide { 32 } else { 28 }, wide)?, "program table offset")?;
    let shoff = checked_number(r.word(if wide { 40 } else { 32 }, wide)?, "section table offset")?;
    let phsize = r.u16(if wide { 54 } else { 42 })? as u64;
    let shsize = r.u16(if wide { 58 } else { 46 })? as u64;
    let mut phnum = r.u16(if wide { 56 } else { 44 })? as u64;
    let mut shnum = r.u16(if wide { 60 } else { 48 })? as u64;
    let mut names_index = r.u16(if wide { 62 } else { 50 })? as u64;
    if shoff != 0 {
        if shsize != (if wide { 64 } else { 40 }) {
            return Err("ELF: incorrect section header size".to_string());
        }
        r.range(shoff, shsize)?;
        if shnum == 0 {
            shnum = checked_number(r.word(shoff + (if wide { 32 } else { 20 }), wide)?, "extended section count")?;
        }
        if phnum == 0xffff {
            phnum = r.u32(shoff + (if wide { 44 } else { 28 }))? as u64;
        }
        if names_index == 0xffff {
            names_index = r.u32(shoff + (if wide { 40 } else { 24 }))? as u64;
        }
    } else if shnum != 0 || names_index != 0 || phnum == 0xffff {
        return Err("ELF: missing extended section header".to_string());
    }
    if phsize != (if wide { 56 } else { 32 }) || phnum == 0 {
        return Err("ELF: missing or invalid program table".to_string());
    }
    let ph_range = phnum.checked_mul(phsize).ok_or_else(|| "ELF: program table range overflows".to_string())?;
    let sh_range = shnum.checked_mul(shsize).ok_or_else(|| "ELF: section table range overflows".to_string())?;
    r.range(phoff, ph_range)?;
    r.range(shoff, sh_range)?;
    let mut segments = Vec::new();
    for i in 0..phnum {
        let p = phoff + i * phsize;
        let segment = ElfSegment {
            typ: r.u32(p)?,
            flags: r.u32(p + (if wide { 4 } else { 24 }))?,
            offset: checked_number(r.word(p + (if wide { 8 } else { 4 }), wide)?, "segment offset")?,
            address: r.word(p + (if wide { 16 } else { 8 }), wide)?,
            file_size: checked_number(r.word(p + (if wide { 32 } else { 16 }), wide)?, "segment file size")?,
            memory_size: checked_number(r.word(p + (if wide { 40 } else { 20 }), wide)?, "segment memory size")?,
            alignment: r.word(p + (if wide { 48 } else { 28 }), wide)?,
        };
        if segment.typ != 0 {
            r.range(segment.offset, segment.file_size)?;
        }
        if segment.typ == 1 || segment.typ == 7 {
            if segment.file_size > segment.memory_size {
                return Err("ELF: segment file size exceeds memory size".to_string());
            }
            let alignment = segment.alignment as i128;
            if alignment > 1
                && ((alignment & (alignment - 1)) != 0
                    || (segment.address as i128 - segment.offset as i128) % alignment != 0)
            {
                return Err("ELF: invalid segment alignment or file/address congruence".to_string());
            }
            let limit: u128 = if wide { 1u128 << 64 } else { 1u128 << 32 };
            if segment.address as u128 + segment.memory_size as u128 > limit {
                return Err("ELF: segment exceeds ELF address width".to_string());
            }
        }
        segments.push(segment);
    }
    if !segments.iter().any(|segment| segment.typ == 1 && segment.memory_size != 0) {
        return Err("ELF: no loadable image".to_string());
    }
    let mut raw_sections: Vec<(ElfSection, u32)> = Vec::new();
    for i in 0..shnum {
        let p = shoff + i * shsize;
        let name_offset = r.u32(p)?;
        let section = ElfSection {
            name: String::new(),
            typ: r.u32(p + 4)?,
            flags: r.word(p + 8, wide)?,
            address: r.word(p + (if wide { 16 } else { 12 }), wide)?,
            offset: checked_number(r.word(p + (if wide { 24 } else { 16 }), wide)?, "section offset")?,
            size: checked_number(r.word(p + (if wide { 32 } else { 20 }), wide)?, "section size")?,
            link: r.u32(p + (if wide { 40 } else { 24 }))?,
            info: r.u32(p + (if wide { 44 } else { 28 }))?,
            entry_size: checked_number(r.word(p + (if wide { 56 } else { 36 }), wide)?, "section entry size")?,
        };
        if section.typ != 8 && section.typ != 0 {
            r.range(section.offset, section.size)?;
        }
        raw_sections.push((section, name_offset));
    }
    let names = if names_index == 0 { None } else { Some(&raw_sections[names_index as usize]) };
    let sections: Vec<ElfSection> = match names {
        None => raw_sections.into_iter().map(|(section, _)| section).collect(),
        Some((names, _)) => {
            if names.typ != 3 {
                return Err("ELF: invalid section name table".to_string());
            }
            let mut sections = Vec::new();
            for (section, name_offset) in &raw_sections {
                if *name_offset as u64 >= names.size {
                    return Err("ELF: section name exceeds string table".to_string());
                }
                let mut named = section.clone();
                named.name = r.string(names.offset + *name_offset as u64, names.size - *name_offset as u64)?;
                sections.push(named);
            }
            sections
        }
    };
    let dynamic = read_dynamic(&r, &segments, wide)?;
    let strtab = dynamic_value(&dynamic, 5);
    let strsize = checked_number(dynamic_value(&dynamic, 10).unwrap_or(0), "dynamic string size")?;
    let string_at = |index: u64| -> Result<String, String> {
        let offset = checked_number(index, "string index")?;
        let Some(strtab) = strtab else {
            return Err("ELF: dynamic string exceeds DT_STRTAB/DT_STRSZ".to_string());
        };
        if offset >= strsize {
            return Err("ELF: dynamic string exceeds DT_STRTAB/DT_STRSZ".to_string());
        }
        let address = strtab.checked_add(index).ok_or_else(|| "ELF: dynamic string exceeds DT_STRTAB/DT_STRSZ".to_string())?;
        r.string(elf_file_offset(&segments, address, (strsize - offset) as usize)?, strsize - offset)
    };
    let relocations = read_relocations(&r, &segments, &dynamic, wide)?;
    let versions = read_versions(&r, &segments, &dynamic, &string_at)?;
    let symbols = read_symbols(&r, &segments, &sections, &dynamic, wide, &versions, &string_at)?;
    for relocation in &relocations {
        if relocation.symbol_index as usize >= symbols.len() && relocation.symbol_index != 0 {
            return Err("ELF: relocation symbol index exceeds symbol table".to_string());
        }
    }
    let interpreter_segments: Vec<&ElfSegment> = segments.iter().filter(|segment| segment.typ == 3).collect();
    if interpreter_segments.len() > 1 || segments.iter().filter(|segment| segment.typ == 7).count() > 1 {
        return Err("ELF: multiple interpreter or TLS segments".to_string());
    }
    let optional_string = |tag: u64| -> Result<Option<String>, String> {
        match dynamic_value(&dynamic, tag) {
            None => Ok(None),
            Some(value) => string_at(value).map(Some),
        }
    };
    let needed_libraries: Vec<String> = dynamic
        .iter()
        .find(|(tag, _)| *tag == 1)
        .map(|(_, values)| values.iter().map(|value| string_at(*value)).collect::<Result<Vec<_>, _>>())
        .transpose()?
        .unwrap_or_default();
    let soname = optional_string(14)?;
    let interpreter = match interpreter_segments.first() {
        None => None,
        Some(segment) => Some(r.string(segment.offset, segment.file_size)?),
    };
    let runpath = optional_string(29)?;
    let rpath = optional_string(15)?;
    Ok(ElfInspection {
        abi: if wide {
            NativeAbi { kind: NativeAbiKind::LinuxX8664, pointer_bytes: 8, call: NativeCallKind::SystemVX8664 }
        } else {
            NativeAbi { kind: NativeAbiKind::LinuxI386, pointer_bytes: 4, call: NativeCallKind::SystemVI386 }
        },
        image_type: if object_type == 3 { ElfType::Shared } else { ElfType::Executable },
        entry_point: r.word(24, wide)?,
        segments,
        sections,
        dynamic,
        needed_libraries,
        soname,
        interpreter,
        runpath,
        rpath,
        symbols,
        relocations,
    })
}

fn read_dynamic(r: &Reader, segments: &[ElfSegment], wide: bool) -> Result<Vec<(u64, Vec<u64>)>, String> {
    let mut entries: Vec<(u64, Vec<u64>)> = Vec::new();
    let tables: Vec<&ElfSegment> = segments.iter().filter(|segment| segment.typ == 2).collect();
    if tables.len() > 1 {
        return Err("ELF: multiple dynamic segments".to_string());
    }
    for segment in tables {
        let stride = if wide { 16 } else { 8 };
        let mut terminated = false;
        let mut offset = 0u64;
        while offset + stride <= segment.file_size {
            let p = segment.offset + offset;
            let tag = checked_number(r.word(p, wide)?, "dynamic tag")?;
            if tag == 0 {
                terminated = true;
                break;
            }
            let slot = match entries.iter().position(|(entry, _)| *entry == tag) {
                Some(index) => {
                    if !entries[index].1.is_empty() && tag != 1 {
                        return Err(format!("ELF: duplicate dynamic tag 0x{tag:x}"));
                    }
                    index
                }
                None => {
                    entries.push((tag, Vec::new()));
                    entries.len() - 1
                }
            };
            let value = r.word(p + (if wide { 8 } else { 4 }), wide)?;
            entries[slot].1.push(value);
            offset += stride;
        }
        if !terminated {
            return Err("ELF: dynamic table lacks DT_NULL".to_string());
        }
    }
    Ok(entries)
}

fn read_relocation_table(
    r: &Reader,
    segments: &[ElfSegment],
    seen: &mut Vec<(u64, u64, bool)>,
    relocations: &mut Vec<ElfRelocation>,
    address: u64,
    size: u64,
    rela: bool,
    table: ElfRelocationTable,
    wide: bool,
) -> Result<(), String> {
    let stride = (if wide { 8 } else { 4 }) * (if rela { 3 } else { 2 });
    let length = checked_number(size, "relocation table size")?;
    if length % stride != 0 {
        return Err("ELF: partial relocation entry".to_string());
    }
    if seen.contains(&(address, length, rela)) {
        return Ok(());
    }
    seen.push((address, length, rela));
    let start = elf_file_offset(segments, address, length as usize)?;
    let mut offset = 0u64;
    while offset < length {
        let p = start + offset;
        let info = r.word(p + (if wide { 8 } else { 4 }), wide)?;
        let (mask, shift) = if wide { (0xffff_ffffu64, 32) } else { (0xff, 8) };
        relocations.push(ElfRelocation {
            address: r.word(p, wide)?,
            typ: (info & mask) as u32,
            symbol_index: (info >> shift) as u32,
            addend: if rela { Some(r.signed(p + (if wide { 16 } else { 8 }), wide)?) } else { None },
            table,
        });
        offset += stride;
    }
    Ok(())
}

fn read_relocations(
    r: &Reader,
    segments: &[ElfSegment],
    dynamic: &[(u64, Vec<u64>)],
    wide: bool,
) -> Result<Vec<ElfRelocation>, String> {
    let mut relocations = Vec::new();
    let mut seen: Vec<(u64, u64, bool)> = Vec::new();
    for rela in [false, true] {
        let address = dynamic_value(dynamic, if rela { 7 } else { 17 });
        let size = dynamic_value(dynamic, if rela { 8 } else { 18 });
        let entry = dynamic_value(dynamic, if rela { 9 } else { 19 });
        if address.is_none() && size.is_none() {
            continue;
        }
        let (address, size) = match (address, size, entry) {
            (Some(address), Some(size), Some(entry))
                if entry == (if wide { 8 } else { 4 }) * (if rela { 3 } else { 2 }) =>
            {
                (address, size)
            }
            _ => return Err("ELF: incomplete REL/RELA dynamic tags".to_string()),
        };
        let table = if rela { ElfRelocationTable::Rela } else { ElfRelocationTable::Rel };
        read_relocation_table(r, segments, &mut seen, &mut relocations, address, size, rela, table, wide)?;
    }
    if let Some(plt) = dynamic_value(dynamic, 23) {
        let size = dynamic_value(dynamic, 2);
        match (dynamic_value(dynamic, 20), size) {
            (Some(7), Some(size)) => {
                read_relocation_table(r, segments, &mut seen, &mut relocations, plt, size, true, ElfRelocationTable::PltRela, wide)?
            }
            (Some(17), Some(size)) => {
                read_relocation_table(r, segments, &mut seen, &mut relocations, plt, size, false, ElfRelocationTable::PltRel, wide)?
            }
            _ => return Err("ELF: incomplete PLT relocation tags".to_string()),
        }
    }
    if let Some(relr) = dynamic_value(dynamic, 36) {
        let width = if wide { 8 } else { 4 };
        let size = dynamic_value(dynamic, 35);
        let valid = size.is_some_and(|size| size % width == 0) && dynamic_value(dynamic, 37) == Some(width);
        if !valid {
            return Err("ELF: invalid RELR table".to_string());
        }
        let length = checked_number(size.unwrap_or(0), "RELR table size")?;
        let offset = elf_file_offset(segments, relr, length as usize)?;
        let mut cursor: Option<u64> = None;
        let mut i = 0u64;
        while i < length {
            let entry = r.word(offset + i, wide)?;
            if entry & 1 == 0 {
                relocations.push(ElfRelocation { address: entry, typ: 8, symbol_index: 0, addend: None, table: ElfRelocationTable::Relr });
                cursor = Some(entry + width);
            } else {
                let Some(base) = cursor else {
                    return Err("ELF: RELR bitmap precedes address".to_string());
                };
                for bit in 1..width * 8 {
                    if entry & (1u64 << bit) != 0 {
                        relocations.push(ElfRelocation {
                            address: base + (bit - 1) * width,
                            typ: 8,
                            symbol_index: 0,
                            addend: None,
                            table: ElfRelocationTable::Relr,
                        });
                    }
                }
                cursor = Some(base + (width * 8 - 1) * width);
            }
            i += width;
        }
    }
    Ok(relocations)
}

#[allow(clippy::too_many_arguments)]
fn read_versions(
    r: &Reader,
    segments: &[ElfSegment],
    dynamic: &[(u64, Vec<u64>)],
    string_at: &dyn Fn(u64) -> Result<String, String>,
) -> Result<Vec<(u16, VersionInfo)>, String> {
    let mut versions: Vec<(u16, VersionInfo)> = Vec::new();
    for needed in [true, false] {
        let address = dynamic_value(dynamic, if needed { 0x6ffffffe } else { 0x6ffffffc });
        let count = match dynamic_value(dynamic, if needed { 0x6fffffff } else { 0x6ffffffd }) {
            None => 0,
            Some(value) => checked_number(value, "version count")?,
        };
        let Some(address) = address else {
            if count != 0 {
                return Err("ELF: missing version table".to_string());
            }
            continue;
        };
        if count == 0 {
            return Err("ELF: version table has no count".to_string());
        }
        let mut current = address;
        for i in 0..count {
            let p = elf_file_offset(segments, current, if needed { 16 } else { 20 })?;
            if r.u16(p)? != 1 {
                return Err("ELF: unsupported symbol version record".to_string());
            }
            let aux_count = r.u16(p + (if needed { 2 } else { 6 }))? as u64;
            let mut auxiliary = current + r.u32(p + (if needed { 8 } else { 12 }))? as u64;
            if aux_count == 0 {
                return Err("ELF: version record has no name".to_string());
            }
            for j in 0..aux_count {
                let a = elf_file_offset(segments, auxiliary, if needed { 16 } else { 8 })?;
                if needed || j == 0 {
                    let index = (if needed { r.u16(a + 6)? & 0x7fff } else { r.u16(p + 4)? & 0x7fff }) as u16;
                    let flags = if needed { r.u16(a + 4)? } else { r.u16(p + 2)? };
                    let info = VersionInfo {
                        name: string_at(r.u32(a + (if needed { 8 } else { 0 }))? as u64)?,
                        library: if needed { string_at(r.u32(p + 4)? as u64)? } else { String::new() },
                        weak: flags & 2 != 0,
                    };
                    if versions.iter().any(|(existing, _)| *existing == index) {
                        return Err(format!("ELF: duplicate version index {index}"));
                    }
                    versions.push((index, info));
                }
                let next = r.u32(a + (if needed { 12 } else { 4 }))? as u64;
                if j + 1 < aux_count && next == 0 {
                    return Err("ELF: truncated version auxiliary chain".to_string());
                }
                auxiliary += next;
            }
            let next = r.u32(p + (if needed { 12 } else { 16 }))? as u64;
            if i + 1 < count && next == 0 {
                return Err("ELF: truncated version chain".to_string());
            }
            current += next;
        }
    }
    Ok(versions)
}

#[allow(clippy::too_many_arguments)]
fn read_symbols(
    r: &Reader,
    segments: &[ElfSegment],
    sections: &[ElfSection],
    dynamic: &[(u64, Vec<u64>)],
    wide: bool,
    versions: &[(u16, VersionInfo)],
    dynamic_string: &dyn Fn(u64) -> Result<String, String>,
) -> Result<Vec<ParsedElfSymbol>, String> {
    let symtab = dynamic_value(dynamic, 6);
    let symbol_section: Option<&ElfSection> = match symtab {
        None => sections.iter().find(|section| section.typ == 2),
        Some(symtab) => sections.iter().find(|section| section.typ == 11 && section.address == symtab),
    };
    let stride: u64 = if wide { 24 } else { 16 };
    let count: u64;
    let offset: u64;
    let string_at;
    if symtab.is_none() {
        let Some(symbol_section) = symbol_section else { return Ok(Vec::new()) };
        let strings = sections.get(symbol_section.link as usize).ok_or_else(|| "ELF: symbol table lacks string section".to_string())?;
        if strings.typ != 3 {
            return Err("ELF: symbol table lacks string section".to_string());
        }
        string_at = Box::new(move |index: u64| -> Result<String, String> {
            let i = checked_number(index, "symbol name")?;
            if i >= strings.size {
                return Err("ELF: symbol name exceeds string table".to_string());
            }
            r.string(strings.offset + i, strings.size - i)
        }) as Box<dyn Fn(u64) -> Result<String, String> + '_>;
        count = symbol_section.size / stride;
        offset = symbol_section.offset;
    } else {
        if dynamic_value(dynamic, 11) != Some(stride) {
            return Err("ELF: incorrect DT_SYMENT".to_string());
        }
        let hash = dynamic_value(dynamic, 4);
        let gnu_hash = dynamic_value(dynamic, 0x6ffffef5);
        let symtab = symtab.unwrap_or(0);
        if let Some(hash) = hash {
            count = r.u32(elf_file_offset(segments, hash, 8)? + 4)? as u64;
        } else if let Some(gnu_hash) = gnu_hash {
            count = gnu_symbol_count(r, segments, gnu_hash, wide)? as u64;
        } else if let Some(symbol_section) = symbol_section {
            count = symbol_section.size / stride;
        } else {
            return Err("ELF: cannot bound dynamic symbols without hash or section metadata".to_string());
        }
        string_at = Box::new(|index: u64| dynamic_string(index)) as Box<dyn Fn(u64) -> Result<String, String> + '_>;
        offset = elf_file_offset(segments, symtab, (count * stride) as usize)?;
    }
    let count_ok = symbol_section.is_none_or(|section| {
        section.entry_size == stride && section.size % stride == 0 && section.size / stride == count
    });
    if !count_ok {
        return Err("ELF: symbol count or entry size disagrees with section metadata".to_string());
    }
    r.range(offset, count * stride)?;
    let version_offset = dynamic_value(dynamic, 0x6ffffff0).map(|versym| elf_file_offset(segments, versym, (count * 2) as usize)).transpose()?;
    let mut symbols = Vec::new();
    for index in 0..count {
        let p = offset + index * stride;
        let info = r.u8(p + (if wide { 4 } else { 12 }))?;
        let version_word = match version_offset {
            None => 1,
            Some(version_offset) => r.u16(version_offset + index * 2)?,
        };
        let version_index = version_word & 0x7fff;
        let version = if version_index > 1 {
            versions.iter().find(|(existing, _)| *existing == version_index)
        } else {
            None
        };
        if version_index > 1 && version.is_none() {
            return Err(format!("ELF: undefined version index {version_index}"));
        }
        let section = r.u16(p + (if wide { 6 } else { 14 }))? as u32;
        if section == 0xffff {
            return Err("ELF: extended symbol section indices are unsupported".to_string());
        }
        symbols.push(ParsedElfSymbol {
            index: index as usize,
            name: string_at(r.u32(p)? as u64)?,
            value: r.word(p + (if wide { 8 } else { 4 }), wide)?,
            size: checked_number(r.word(p + (if wide { 16 } else { 8 }), wide)?, "symbol size")?,
            binding: if version_index == 0 && section != 0 { 0 } else { (info >> 4) as u32 },
            typ: (info & 15) as u32,
            visibility: (r.u8(p + (if wide { 5 } else { 13 }))? & 3) as u32,
            section,
            version: version.map(|(_, info)| ElfVersion {
                name: info.name.clone(),
                library: info.library.clone(),
                hidden: version_word & 0x8000 != 0,
                weak: info.weak,
            }),
        });
    }
    Ok(symbols)
}

fn gnu_symbol_count(r: &Reader, segments: &[ElfSegment], address: u64, wide: bool) -> Result<u64, String> {
    let header = elf_file_offset(segments, address, 16)?;
    let buckets = r.u32(header)? as u64;
    let first = r.u32(header + 4)? as u64;
    let bloom = r.u32(header + 8)? as u64;
    if buckets == 0 || bloom == 0 {
        return Err("ELF: invalid GNU hash table".to_string());
    }
    let bucket_address = address + 16 + bloom * (if wide { 8 } else { 4 });
    let bucket_offset = elf_file_offset(segments, bucket_address, (buckets * 4) as usize)?;
    let chains = bucket_address + buckets * 4;
    let mut count = first;
    for bucket in 0..buckets {
        let mut symbol = r.u32(bucket_offset + bucket * 4)? as u64;
        if symbol == 0 {
            continue;
        }
        if symbol < first {
            return Err("ELF: GNU hash bucket precedes symbol offset".to_string());
        }
        // Chains of a well-formed table are disjoint and ascending; a start inside the counted range only repeats a walk.
        if symbol < count {
            continue;
        }
        loop {
            let hash = r.u32(elf_file_offset(segments, chains + (symbol - first) * 4, 4)?)?;
            count = count.max(symbol + 1);
            symbol += 1;
            if hash & 1 != 0 {
                break;
            }
        }
    }
    Ok(count)
}

#[cfg(test)]
mod fixture_tests {
    use super::*;

    fn put16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn put64(bytes: &mut [u8], offset: usize, value: u64) {
        bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    }

    fn elf64_fixture() -> Vec<u8> {
        // Header (64) + 2 phdrs (112) = 176; strtab at 176 (11 bytes);
        // dynamic at 187 (4 * 16 = 64 bytes); total 251.
        let mut bytes = vec![0u8; 251];
        bytes[0..4].copy_from_slice(&[0x7f, b'E', b'L', b'F']);
        bytes[4] = 2; // ELFCLASS64
        bytes[5] = 1; // little-endian
        bytes[6] = 1; // version
        put16(&mut bytes, 16, 3); // ET_DYN
        put16(&mut bytes, 18, 62); // EM_X86_64
        put32(&mut bytes, 20, 1);
        put64(&mut bytes, 24, 0x1000); // entry
        put64(&mut bytes, 32, 64); // phoff
        put16(&mut bytes, 52, 64); // ehsize
        put16(&mut bytes, 54, 56); // phentsize
        put16(&mut bytes, 56, 2); // phnum
        // PT_LOAD covering the whole file.
        put32(&mut bytes, 64, 1);
        put32(&mut bytes, 68, 5);
        put64(&mut bytes, 72, 0);
        put64(&mut bytes, 80, 0);
        put64(&mut bytes, 96, 251);
        put64(&mut bytes, 104, 251);
        put64(&mut bytes, 112, 0x1000);
        // PT_DYNAMIC at 187.
        put32(&mut bytes, 120, 2);
        put32(&mut bytes, 124, 3);
        put64(&mut bytes, 128, 187);
        put64(&mut bytes, 136, 187);
        put64(&mut bytes, 152, 64);
        put64(&mut bytes, 160, 64);
        put64(&mut bytes, 168, 8);
        // String table: "\0libfoo.so\0".
        bytes[176..187].copy_from_slice(b"\0libfoo.so\0");
        // Dynamic: DT_STRTAB, DT_STRSZ, DT_NEEDED, DT_NULL.
        for (index, (tag, value)) in [(5u64, 176u64), (10, 11), (1, 1), (0, 0)].iter().enumerate() {
            let p = 187 + index * 16;
            put64(&mut bytes, p, *tag);
            put64(&mut bytes, p + 8, *value);
        }
        bytes
    }

    fn elf32_fixture() -> Vec<u8> {
        // Header (52) + 1 phdr (32) = 84; PT_LOAD covers the file.
        let mut bytes = vec![0u8; 84];
        bytes[0..4].copy_from_slice(&[0x7f, b'E', b'L', b'F']);
        bytes[4] = 1; // ELFCLASS32
        bytes[5] = 1;
        bytes[6] = 1;
        put16(&mut bytes, 16, 2); // ET_EXEC
        put16(&mut bytes, 18, 3); // EM_386
        put32(&mut bytes, 20, 1);
        put32(&mut bytes, 24, 0x8048000);
        put32(&mut bytes, 28, 52); // phoff
        put16(&mut bytes, 40, 52); // ehsize
        put16(&mut bytes, 42, 32); // phentsize
        put16(&mut bytes, 44, 1); // phnum
        put32(&mut bytes, 52, 1);
        put32(&mut bytes, 56, 0);
        put32(&mut bytes, 60, 0x8048000);
        put32(&mut bytes, 68, 84);
        put32(&mut bytes, 72, 84);
        bytes
    }

    #[test]
    fn inspects_elf64() {
        let inspection = inspect_elf(&elf64_fixture()).unwrap();
        assert_eq!(inspection.abi.pointer_bytes, 8);
        assert_eq!(inspection.image_type, ElfType::Shared);
        assert_eq!(inspection.entry_point, 0x1000);
        assert_eq!(inspection.segments.len(), 2);
        assert_eq!(inspection.sections.len(), 0);
        assert_eq!(inspection.needed_libraries, vec!["libfoo.so".to_string()]);
        assert!(inspection.symbols.is_empty());
        assert!(inspection.relocations.is_empty());
        assert_eq!(inspection.soname, None);
        let mut bad = elf64_fixture();
        bad[0] = 0;
        assert!(inspect_elf(&bad).unwrap_err().starts_with("ELF: "));
        let mut bad_class = elf64_fixture();
        bad_class[4] = 9;
        assert!(inspect_elf(&bad_class).is_err());
    }

    #[test]
    fn inspects_elf32() {
        let inspection = inspect_elf(&elf32_fixture()).unwrap();
        assert_eq!(inspection.abi.pointer_bytes, 4);
        assert_eq!(inspection.image_type, ElfType::Executable);
        assert_eq!(inspection.entry_point, 0x8048000);
        assert_eq!(inspection.segments.len(), 1);
        assert!(inspection.needed_libraries.is_empty());
        assert!(inspection.dynamic.is_empty());
    }

    #[test]
    fn locates_pt_load() {
        let segments = [
            ElfSegment {
                typ: 2,
                flags: 0,
                address: 0x1000,
                offset: 0,
                file_size: 0x100,
                memory_size: 0x100,
                alignment: 0,
            },
            ElfSegment {
                typ: 1,
                flags: 5,
                address: 0x400000,
                offset: 0x100,
                file_size: 0x200,
                memory_size: 0x200,
                alignment: 0,
            },
        ];
        assert_eq!(elf_file_offset(&segments, 0x400010, 8).unwrap(), 0x110);
        assert_eq!(elf_file_offset(&segments, 0x4001F8, 8).unwrap(), 0x2F8);
        assert!(elf_file_offset(&segments, 0x4001F8, 16).is_err());
        assert!(elf_file_offset(&segments, 0x500000, 8).is_err());
    }
}
