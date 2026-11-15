// SPDX-License-Identifier: GPL-2.0-or-later
//! PE export resolution with forwarder chains.
//! Port of `src/guest/pe/exports.ts` (`resolvePeExport`).
//!
//! Forwarders never load native code: the caller supplies a library
//! lookup, and cyclic chains fault instead of looping.

use std::collections::HashMap;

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
}
