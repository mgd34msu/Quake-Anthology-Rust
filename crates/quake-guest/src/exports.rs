// SPDX-License-Identifier: GPL-2.0-or-later
//! PE export parsing and resolution with forwarder chains.
//! Port of `readExports` in `guest/pe/directories.ts` and
//! `resolvePeExport` in `guest/pe/exports.ts`.
//!
//! Forwarders never load native code: the caller supplies a library
//! lookup, and cyclic chains fault instead of looping.

use std::collections::{HashMap, HashSet};

use crate::pe::PeFile;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportSymbol {
    Name {
        name: String,
        version: Option<String>,
    },
    Ordinal(u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportTarget {
    Address(u64),
    Forward {
        library: String,
        symbol: ExportSymbol,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeExport {
    pub symbol: ExportSymbol,
    pub target: ExportTarget,
}

/// Minimal image surface: an id plus its export table.
#[derive(Clone, Debug)]
pub struct PeImageExports {
    pub id: String,
    pub pointer_bytes: u8,
    pub exports: Vec<PeExport>,
}

fn mapped_u32(image: &[u8], rva: u32) -> Result<u32, String> {
    let at = rva as usize;
    image
        .get(at..at + 4)
        .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
        .ok_or_else(|| "PE exports: truncated".to_string())
}

fn mapped_u16(image: &[u8], rva: u32) -> Result<u16, String> {
    let at = rva as usize;
    image
        .get(at..at + 2)
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        .ok_or_else(|| "PE exports: truncated".to_string())
}

fn mapped_range(image: &[u8], file: &PeFile, rva: u32, size: u32) -> Result<(), String> {
    let at = rva as usize;
    if at > image.len() || size as usize > image.len() - at {
        return Err(format!("PE exports: range {rva}+{size} exceeds {}", image.len()));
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
        return Err(format!("PE exports: RVA 0x{rva:x} crosses an unmapped image gap"));
    }
    Ok(())
}

fn mapped_text_bounded(
    image: &[u8],
    file: &PeFile,
    rva: u32,
    end: u32,
) -> Result<String, String> {
    mapped_range(image, file, rva, 1)?;
    if rva >= file.header_size {
        let in_section = file.sections.iter().any(|section| {
            rva >= section.rva && rva < section.rva + section.mapped_size
        });
        if !in_section {
            return Err(format!("PE exports: RVA 0x{rva:x} crosses an unmapped image gap"));
        }
    }
    let at = rva as usize;
    let bound = (end as usize).min(image.len());
    if at > bound {
        return Err("PE exports: invalid ASCII string".to_string());
    }
    let bytes = &image[at..bound];
    let nul = bytes
        .iter()
        .position(|&b| b == 0)
        .ok_or_else(|| "PE exports: unterminated ASCII string".to_string())?;
    let text = &bytes[..nul];
    if text.iter().any(|&b| b > 127) {
        return Err("PE exports: invalid ASCII string".to_string());
    }
    String::from_utf8(text.to_vec())
        .map_err(|_| "PE exports: invalid ASCII string".to_string())
}

fn forwarded(text: &str) -> Result<ExportTarget, String> {
    let separator = text.rfind('.').ok_or_else(|| {
        format!("PE exports: invalid export forwarder {text}")
    })?;
    if separator == 0 || separator == text.len() - 1 {
        return Err(format!("PE exports: invalid export forwarder {text}"));
    }
    let library = text[..separator].to_string();
    let name = &text[separator + 1..];
    if let Some(digits) = name.strip_prefix('#') {
        if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
            return Err("PE exports: invalid forwarded ordinal".to_string());
        }
        let ordinal: u32 = digits
            .parse()
            .map_err(|_| "PE exports: invalid forwarded ordinal".to_string())?;
        if ordinal < 1 || ordinal > 65535 {
            return Err("PE exports: forwarded ordinal out of range".to_string());
        }
        return Ok(ExportTarget::Forward {
            library,
            symbol: ExportSymbol::Ordinal(ordinal as u16),
        });
    }
    Ok(ExportTarget::Forward {
        library,
        symbol: ExportSymbol::Name {
            name: name.to_string(),
            version: None,
        },
    })
}

/// `readExports` in `guest/pe/directories.ts`. `image` is the mapped
/// image (`RVA == byte index`). Address targets are image RVAs.
pub fn read_exports(image: &[u8], file: &PeFile) -> Result<Vec<PeExport>, String> {
    let table = &file.directories[0];
    if table.rva == 0 {
        return Ok(Vec::new());
    }
    if table.byte_length < 40 {
        return Err("PE exports: truncated export directory".to_string());
    }
    mapped_range(image, file, table.rva, table.byte_length)?;
    let ordinal_base = mapped_u32(image, table.rva + 16)?;
    let count = mapped_u32(image, table.rva + 20)?;
    let name_count = mapped_u32(image, table.rva + 24)?;
    let addresses = mapped_u32(image, table.rva + 28)?;
    let names = mapped_u32(image, table.rva + 32)?;
    let ordinals = mapped_u32(image, table.rva + 36)?;
    mapped_range(image, file, addresses, count * 4)?;
    mapped_range(image, file, names, name_count * 4)?;
    mapped_range(image, file, ordinals, name_count * 2)?;
    if (ordinal_base as u64) + (count as u64) > 0x1_0000_0000 {
        return Err("PE exports: export ordinal overflow".to_string());
    }
    let mut targets: HashMap<u32, ExportTarget> = HashMap::new();
    let mut exports = Vec::new();
    for index in 0..count {
        let rva = mapped_u32(image, addresses + index * 4)?;
        if rva == 0 {
            continue;
        }
        let target = if rva >= table.rva && rva < table.rva + table.byte_length {
            let text = mapped_text_bounded(
                image,
                file,
                rva,
                table.rva + table.byte_length,
            )?;
            forwarded(&text)?
        } else {
            ExportTarget::Address(rva as u64)
        };
        let ordinal = ordinal_base + index;
        if ordinal > 0xffff {
            return Err("PE exports: export ordinal overflow".to_string());
        }
        targets.insert(index, target.clone());
        exports.push(PeExport {
            symbol: ExportSymbol::Ordinal(ordinal as u16),
            target,
        });
    }
    let mut seen = HashSet::new();
    for index in 0..name_count {
        let rva = mapped_u32(image, names + index * 4)?;
        let ordinal = mapped_u16(image, ordinals + index * 2)? as u32;
        let name = mapped_text_bounded(
            image,
            file,
            rva,
            file.image_size,
        )?;
        let Some(target) = targets.get(&ordinal) else {
            return Err("PE exports: duplicate name or invalid export ordinal target".to_string());
        };
        if name.is_empty() || !seen.insert(name.clone()) {
            return Err("PE exports: duplicate name or invalid export ordinal target".to_string());
        }
        exports.push(PeExport {
            symbol: ExportSymbol::Name {
                name,
                version: None,
            },
            target: target.clone(),
        });
    }
    Ok(exports)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedExport {
    pub image_id: String,
    pub address: u64,
}

fn symbol_key(symbol: &ExportSymbol) -> String {
    match symbol {
        ExportSymbol::Name { name, version } => {
            format!("name:{name}:{}", version.as_deref().unwrap_or(""))
        }
        ExportSymbol::Ordinal(ordinal) => format!("ordinal:{ordinal}"),
    }
}

/// Resolves `symbol` in `image`, following forwarder chains (max 128).
/// `lookup` maps a library name to its image, or None when unresolved.
pub fn resolve_pe_export(
    image: &PeImageExports,
    symbol: ExportSymbol,
    lookup: &dyn Fn(&str) -> Option<PeImageExports>,
) -> Result<ResolvedExport, String> {
    let mut seen: HashMap<String, std::collections::HashSet<String>> = HashMap::new();
    let mut current = image.clone();
    let mut name = symbol;
    for _depth in 0..128 {
        let key = symbol_key(&name);
        let names = seen.entry(current.id.clone()).or_default();
        if names.contains(&key) {
            return Err("PE exports: cyclic export forwarder".to_string());
        }
        names.insert(key.clone());
        let requested = name.clone();
        let exported = current.exports.iter().find(|entry| match &entry.symbol {
            ExportSymbol::Ordinal(ordinal) => {
                matches!(requested, ExportSymbol::Ordinal(found) if found == *ordinal)
            }
            ExportSymbol::Name {
                name: exported_name,
                version: exported_version,
            } => {
                matches!(
                    &requested,
                    ExportSymbol::Name { name: requested_name, version: requested_version }
                    if requested_name == exported_name
                        && requested_version == exported_version
                )
            }
        });
        let Some(exported) = exported.cloned() else {
            return Err(format!("PE exports: unresolved {} {}", current.id, key));
        };
        match exported.target {
            ExportTarget::Address(address) => {
                return Ok(ResolvedExport {
                    image_id: current.id.clone(),
                    address,
                })
            }
            ExportTarget::Forward {
                library,
                symbol: forwarded,
            } => {
                let Some(dependency) = lookup(&library) else {
                    return Err(format!(
                        "PE exports: unresolved forwarded library {library}"
                    ));
                };
                if dependency.pointer_bytes != image.pointer_bytes {
                    return Err(
                        "PE exports: forwarded export belongs to another ABI width".to_string()
                    );
                }
                current = dependency;
                name = forwarded;
            }
        }
    }
    Err("PE exports: export forwarder chain exceeds 128 entries".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_image(id: &str, exports: Vec<PeExport>) -> PeImageExports {
        PeImageExports {
            id: id.to_string(),
            pointer_bytes: 8,
            exports,
        }
    }

    fn name(symbol: &str) -> ExportSymbol {
        ExportSymbol::Name {
            name: symbol.to_string(),
            version: None,
        }
    }

    #[test]
    fn resolves_direct_address() {
        let image = make_image(
            "kernel32",
            vec![PeExport {
                symbol: name("ExitProcess"),
                target: ExportTarget::Address(0x1234),
            }],
        );
        let resolved = resolve_pe_export(&image, name("ExitProcess"), &|_| None).unwrap();
        assert_eq!(resolved.address, 0x1234);
        assert_eq!(resolved.image_id, "kernel32");
    }

    #[test]
    fn follows_forwarder_chain() {
        let lib = make_image(
            "other",
            vec![PeExport {
                symbol: name("Target"),
                target: ExportTarget::Address(0x5678),
            }],
        );
        let image = make_image(
            "main",
            vec![PeExport {
                symbol: name("Fwd"),
                target: ExportTarget::Forward {
                    library: "other".to_string(),
                    symbol: name("Target"),
                },
            }],
        );
        let lookup = |library: &str| {
            if library == "other" {
                Some(lib.clone())
            } else {
                None
            }
        };
        let resolved = resolve_pe_export(&image, name("Fwd"), &lookup).unwrap();
        assert_eq!(resolved.address, 0x5678);
        assert_eq!(resolved.image_id, "other");
    }

    #[test]
    fn rejects_cycles_and_missing() {
        let cyclic = make_image(
            "main",
            vec![PeExport {
                symbol: name("Loop"),
                target: ExportTarget::Forward {
                    library: "main".to_string(),
                    symbol: name("Loop"),
                },
            }],
        );
        let lookup = |_: &str| Some(cyclic.clone());
        assert!(resolve_pe_export(&cyclic, name("Loop"), &lookup).is_err());
        let empty = make_image("main", vec![]);
        assert!(resolve_pe_export(&empty, name("Missing"), &|_| None).is_err());
    }

    #[test]
    fn matches_ordinals() {
        let image = make_image(
            "mod",
            vec![PeExport {
                symbol: ExportSymbol::Ordinal(7),
                target: ExportTarget::Address(0x99),
            }],
        );
        let resolved = resolve_pe_export(&image, ExportSymbol::Ordinal(7), &|_| None).unwrap();
        assert_eq!(resolved.address, 0x99);
    }

    /// PE64 with one named export `AddOne` at RVA 0x1010; export data
    /// lives in `.rdata` at RVA 0x2000 (file offset 0x400).
    fn pe64_with_export() -> Vec<u8> {
        let mut bytes = vec![0u8; 0x1000];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x40;
        bytes[64] = b'P';
        bytes[65] = b'E';
        bytes[68] = 0x64;
        bytes[69] = 0x86;
        bytes[70] = 2;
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
        bytes[optional + 57] = 0x30;
        bytes[optional + 60] = 0x00;
        bytes[optional + 61] = 0x02;
        bytes[optional + 108] = 16;
        // Export directory (0): rva 0x2000, size 80.
        bytes[optional + 112 + 1] = 0x20;
        bytes[optional + 112 + 4] = 80;
        let table = optional + 240;
        bytes[table] = b'.';
        bytes[table + 1] = b't';
        bytes[table + 9] = 0x01;
        bytes[table + 13] = 0x10;
        bytes[table + 17] = 0x02;
        bytes[table + 21] = 0x02;
        bytes[table + 39] = 0x60;
        let rdata = table + 40;
        bytes[rdata] = b'.';
        bytes[rdata + 1] = b'r';
        bytes[rdata + 9] = 0x01;
        bytes[rdata + 13] = 0x20;
        bytes[rdata + 17] = 0x02;
        bytes[rdata + 21] = 0x04;
        bytes[rdata + 39] = 0x40;
        // Export dir at 1024: base 1, count 1, nameCount 1.
        let d = 1024usize;
        bytes[d + 16..d + 20].copy_from_slice(&1u32.to_le_bytes());
        bytes[d + 20..d + 24].copy_from_slice(&1u32.to_le_bytes());
        bytes[d + 24..d + 28].copy_from_slice(&1u32.to_le_bytes());
        bytes[d + 28..d + 32].copy_from_slice(&0x2050u32.to_le_bytes()); // addresses
        bytes[d + 32..d + 36].copy_from_slice(&0x2060u32.to_le_bytes()); // names
        bytes[d + 36..d + 40].copy_from_slice(&0x2070u32.to_le_bytes()); // ordinals
        // addresses[0] = 0x1010 (code, outside the table: address target).
        bytes[1024 + 0x50..1024 + 0x54].copy_from_slice(&0x1010u32.to_le_bytes());
        // names[0] = 0x2080 ("AddOne"), ordinals[0] = 0.
        bytes[1024 + 0x60..1024 + 0x64].copy_from_slice(&0x2080u32.to_le_bytes());
        bytes[1024 + 0x80..1024 + 0x80 + b"AddOne".len()].copy_from_slice(b"AddOne");
        bytes
    }

    #[test]
    fn reads_mapped_export_directory() {
        let bytes = pe64_with_export();
        let file = crate::pe::parse_pe_full(&bytes).unwrap();
        let mut image = vec![0u8; file.image_size as usize];
        image[..file.header_size as usize].copy_from_slice(&bytes[..file.header_size as usize]);
        for section in &file.sections {
            let start = section.raw_offset as usize;
            let len = section.raw_size as usize;
            image[section.rva as usize..section.rva as usize + len]
                .copy_from_slice(&bytes[start..start + len]);
        }
        let exports = read_exports(&image, &file).unwrap();
        assert_eq!(exports.len(), 2, "ordinal + name entries");
        assert!(exports.contains(&PeExport {
            symbol: ExportSymbol::Ordinal(1),
            target: ExportTarget::Address(0x1010),
        }));
        assert!(exports.contains(&PeExport {
            symbol: name("AddOne"),
            target: ExportTarget::Address(0x1010),
        }));
    }
}
