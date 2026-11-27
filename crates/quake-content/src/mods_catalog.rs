// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod mods_catalog;` to lib.rs (orchestrator step).
//! Mod discovery catalog.
//! Port of `src/content/mods/catalog.ts` (`discoverGameplayMods`):
//! packages explicitly declare independent features in
//! `gameplay-mods.json`; filenames do not establish behavior. The
//! document is read only from a mount whose identity content is the
//! product; entries with purpose `game-type` are skipped; each
//! remaining entry's callback declaration must match the program
//! bytes or the entry reports as unavailable (with the failure
//! reason), never silently dropped. Document-level failures
//! (malformed JSON, wrong version, duplicate component) abort the
//! discovery, matching the TS throws.

use quake_contracts::content::ProviderReference;
use quake_contracts::mods::{mod_selection_key, read_mod_selection, ModSelection};

use crate::catalog_products::{CatalogProduct, EXPECTED_PRODUCTS};
use crate::mount_gate::MountedContent;
use crate::paths::normalize_resource_path;
use quake_contracts::content::ResourceProvenance;

/// Program reference carried by a callback declaration
/// (`declaration.program`): the executable path and the digest the
/// mounted program bytes must match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModProgram {
    pub runtime: String,
    pub program_path: String,
    pub program_digest: String,
}

/// A resolved gameplay mod (the `ResolvedGameplayMod` fields
/// `discoverGameplayMods` produces).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedGameplayMod {
    pub selection: ModSelection,
    pub source: ProviderReference,
    pub title: String,
    pub source_title: String,
    pub requires: Vec<ModSelection>,
    pub conflicts: Vec<ModSelection>,
    pub declaration: ModProgram,
    pub declaration_digest: String,
}

/// An unavailable mod description (purpose is always `addition`
/// here: `game-type` entries are skipped entirely).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnavailableMod {
    pub selection: ModSelection,
    pub source: ProviderReference,
    pub title: String,
    pub source_title: String,
    pub reason: String,
}

/// A discovered mod: available with its resolved declaration, or
/// unavailable with the failure reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscoveredGameplayMod {
    Available(ResolvedGameplayMod),
    Unavailable(UnavailableMod),
}

/// `sourceTitle`: `{title} ({FAMILY}{ rerelease?})` from the
/// product expectation.
pub fn source_title(product: &CatalogProduct) -> String {
    let title = EXPECTED_PRODUCTS
        .iter()
        .find(|expectation| expectation.id == product.id)
        .map(|expectation| expectation.title)
        .unwrap_or(product.id.as_str());
    let rerelease = if product.edition == "rerelease" {
        " rerelease"
    } else {
        ""
    };
    format!("{} ({}{})", title, product.family.to_uppercase(), rerelease)
}

/// Whether an opened resource came from a mount owned by the product
/// (`mounted.open("gameplay-mods.json", mount =>
/// mount.identity.content === product.id)` in the TS). The lookup is
/// by resource id so identical-content files cannot confuse it.
fn opened_from_product(content: &MountedContent, resource_id: &str, product_id: &str) -> bool {
    content
        .opened_resources()
        .iter()
        .find(|resource| resource.id == resource_id)
        .map(|resource| {
            let mount = match &resource.provenance {
                ResourceProvenance::Archive { mount, .. } => mount,
                ResourceProvenance::Loose { mount, .. } => mount,
            };
            mount.content == product_id
        })
        .unwrap_or(false)
}

struct DeclaredComponent {
    id: String,
    title: String,
    purpose: String,
    callbacks: String,
    requires: Vec<String>,
    conflicts: Vec<String>,
}

fn read_document(bytes: &[u8]) -> Result<Vec<DeclaredComponent>, String> {
    let text = String::from_utf8(bytes.to_vec())
        .map_err(|_| "gameplay-mods.json is not valid UTF-8".to_string())?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("gameplay-mods.json is not valid JSON: {error}"))?;
    let version = value.get("version").and_then(|version| version.as_i64());
    if version != Some(1) {
        return Err("gameplay-mods.json version must be 1".to_string());
    }
    let components = value
        .get("components")
        .and_then(|components| components.as_array());
    let Some(components) = components else {
        return Err("gameplay-mods.json components must be a list".to_string());
    };
    components
        .iter()
        .map(|entry| {
            let id = entry
                .get("id")
                .and_then(|id| id.as_str())
                .ok_or_else(|| "component id must be a string".to_string())?;
            let title = entry
                .get("title")
                .and_then(|title| title.as_str())
                .ok_or_else(|| "component title must be a string".to_string())?;
            let purpose = entry
                .get("purpose")
                .and_then(|purpose| purpose.as_str())
                .ok_or_else(|| "component purpose must be a string".to_string())?;
            if purpose != "addition" && purpose != "game-type" {
                return Err(format!("Unsupported mod purpose: {purpose}"));
            }
            let callbacks = entry
                .get("callbacks")
                .and_then(|callbacks| callbacks.as_str())
                .unwrap_or("")
                .to_string();
            let list = |key: &str| -> Result<Vec<String>, String> {
                match entry.get(key) {
                    None => Ok(Vec::new()),
                    Some(serde_json::Value::Array(items)) => items
                        .iter()
                        .map(|item| {
                            item.as_str()
                                .map(|item| item.to_string())
                                .ok_or_else(|| format!("{key} entries must be strings"))
                        })
                        .collect(),
                    Some(_) => Err(format!("{key} must be a list")),
                }
            };
            Ok(DeclaredComponent {
                id: id.to_string(),
                title: title.to_string(),
                purpose: purpose.to_string(),
                callbacks,
                requires: list("requires")?,
                conflicts: list("conflicts")?,
            })
        })
        .collect()
}

/// `parseGameplayModDeclaration` view consumed by discovery: the
/// declared runtime plus the program path/digest. Full
/// per-runtime declaration validation lives in quake-persistence
/// (not a quake-content dependency); discovery only consumes the
/// program reference, so this extracts exactly that surface and
/// rejects any other shape as unavailable.
fn parse_mod_program(bytes: &[u8]) -> Result<ModProgram, String> {
    let text = String::from_utf8(bytes.to_vec())
        .map_err(|_| "callback declaration is not valid UTF-8".to_string())?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("callback declaration is not valid JSON: {error}"))?;
    let runtime = value
        .get("runtime")
        .and_then(|runtime| runtime.as_str())
        .ok_or_else(|| "callback declaration is missing its runtime".to_string())?;
    if !["quakec", "qvm", "native"].contains(&runtime) {
        return Err(format!("Unsupported mod runtime: {runtime}"));
    }
    let program = value.get("program");
    let program_path = program
        .and_then(|program| program.get("path"))
        .and_then(|path| path.as_str())
        .ok_or_else(|| "callback declaration is missing its program path".to_string())?;
    let program_digest = program
        .and_then(|program| program.get("digest"))
        .and_then(|digest| digest.as_str())
        .ok_or_else(|| "callback declaration is missing its program digest".to_string())?;
    Ok(ModProgram {
        runtime: runtime.to_string(),
        program_path: program_path.to_string(),
        program_digest: program_digest.to_string(),
    })
}

/// `discoverGameplayMods`: discover the product's gameplay mods
/// from its mounted `gameplay-mods.json`.
pub fn discover_gameplay_mods(
    product: &CatalogProduct,
    mounted: &mut MountedContent,
) -> Result<Vec<DiscoveredGameplayMod>, String> {
    let document = mounted.open("gameplay-mods.json")?;
    let Some(document) = document else {
        return Ok(Vec::new());
    };
    if !opened_from_product(mounted, &document.reference.id, &product.id) {
        return Ok(Vec::new());
    }
    let declared = read_document(&document.bytes)?;
    let source = ProviderReference {
        provider: format!("{}:official", product.family),
        content: product.id.clone(),
    };
    let title = source_title(product);
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for entry in declared {
        let selection = ModSelection {
            product: product.id.clone(),
            id: entry.id.clone(),
        };
        let key = mod_selection_key(&selection)?;
        if !seen.insert(key.clone()) {
            return Err(format!("Duplicate mod component: {key}"));
        }
        if entry.purpose == "game-type" {
            continue;
        }
        let attempt: Result<ResolvedGameplayMod, String> = (|| {
            let path = normalize_resource_path(&entry.callbacks)?;
            let requires = entry
                .requires
                .iter()
                .map(|item| read_mod_selection(item))
                .collect::<Result<Vec<_>, _>>()?;
            let conflicts = entry
                .conflicts
                .iter()
                .map(|item| read_mod_selection(item))
                .collect::<Result<Vec<_>, _>>()?;
            let file = mounted
                .open(&path)?
                .ok_or_else(|| format!("Missing callback declaration {path}"))?;
            let declaration = parse_mod_program(&file.bytes)?;
            let program = mounted.open(&declaration.program_path)?;
            match program {
                Some(opened) if opened.reference.digest == declaration.program_digest => {}
                _ => return Err("Executable differs from its callback declaration".to_string()),
            }
            Ok(ResolvedGameplayMod {
                selection: selection.clone(),
                source: source.clone(),
                title: entry.title.clone(),
                source_title: title.clone(),
                requires,
                conflicts,
                declaration,
                declaration_digest: file.reference.digest.clone(),
            })
        })();
        match attempt {
            Ok(mod_) => result.push(DiscoveredGameplayMod::Available(mod_)),
            Err(reason) => result.push(DiscoveredGameplayMod::Unavailable(UnavailableMod {
                selection,
                source: source.clone(),
                title: entry.title.clone(),
                source_title: title.clone(),
                reason,
            })),
        }
    }
    Ok(result)
}
