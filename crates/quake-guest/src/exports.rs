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
        return Err(format!(
            "PE exports: range {rva}+{size} exceeds {}",
            image.len()
        ));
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
        return Err(format!(
            "PE exports: RVA 0x{rva:x} crosses an unmapped image gap"
        ));
    }
    Ok(())
}

fn mapped_text_bounded(image: &[u8], file: &PeFile, rva: u32, end: u32) -> Result<String, String> {
    mapped_range(image, file, rva, 1)?;
    if rva >= file.header_size {
        let in_section = file
            .sections
            .iter()
            .any(|section| rva >= section.rva && rva < section.rva + section.mapped_size);
        if !in_section {
            return Err(format!(
                "PE exports: RVA 0x{rva:x} crosses an unmapped image gap"
            ));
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
    String::from_utf8(text.to_vec()).map_err(|_| "PE exports: invalid ASCII string".to_string())
}

fn forwarded(text: &str) -> Result<ExportTarget, String> {
    let separator = text
        .rfind('.')
        .ok_or_else(|| format!("PE exports: invalid export forwarder {text}"))?;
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
        if !(1..=65535).contains(&ordinal) {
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
            let text = mapped_text_bounded(image, file, rva, table.rva + table.byte_length)?;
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
        let name = mapped_text_bounded(image, file, rva, file.image_size)?;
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
