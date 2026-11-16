// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod session validation.
//! Port of `src/persistence/mods.ts` (`readModSession` subset).

use serde_json::Value;

use crate::save_value::{SaveFormatError, SaveReader};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModEntry {
    pub product: String,
    pub id: String,
}


/// `ResolvedGameplayMod` in `contracts/mods.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedGameplayMod {
    pub selection: quake_contracts::mods::ModSelection,
    pub source: crate::recipe::ProviderReference,
    pub title: String,
    pub source_title: String,
    pub requires: Vec<quake_contracts::mods::ModSelection>,
    pub conflicts: Vec<quake_contracts::mods::ModSelection>,
    pub declaration: crate::mod_callbacks::GameplayModDeclaration,
    pub declaration_digest: String,
}

/// `readGameplayMod` in `persistence/mods.ts`.
pub fn read_gameplay_mod(
    reader: &SaveReader<'_>,
) -> Result<ResolvedGameplayMod, SaveFormatError> {
    let selection_reader = reader.field("selection")?;
    let selection = quake_contracts::mods::ModSelection {
        product: selection_reader.field("product")?.string()?,
        id: selection_reader.field("id")?.string()?,
    };
    if quake_contracts::mods::mod_selection_key(&selection).is_err() {
        return Err(SaveFormatError {
            path: "selection".to_string(),
            message: "invalid mod selection".to_string(),
        });
    }
    let dependency = |value: SaveReader<'_>| -> Result<quake_contracts::mods::ModSelection, SaveFormatError> {
        let product = value.field("product")?.string()?;
        let id = value.field("id")?.string()?;
        quake_contracts::mods::read_mod_selection(&format!("{product}/{id}"))
            .map_err(|message| SaveFormatError {
                path: "selection".to_string(),
                message,
            })
    };
    Ok(ResolvedGameplayMod {
        selection,
        source: crate::recipe::read_provider(&reader.field("source")?)?,
        title: reader.field("title")?.string()?,
        source_title: reader.field("sourceTitle")?.string()?,
        requires: reader.field("requires")?.list(|item| dependency(item))?,
        conflicts: reader.field("conflicts")?.list(|item| dependency(item))?,
        declaration: crate::mod_callbacks::read_gameplay_mod_declaration(
            &reader.field("declaration")?,
        )?,
        declaration_digest: reader
            .field("declarationDigest")?
            .string()
            .and_then(|digest| {
                if quake_contracts::content::is_content_digest(&digest) {
                    Ok(digest)
                } else {
                    Err(SaveFormatError {
                        path: "declarationDigest".to_string(),
                        message: "expected a SHA-256 content digest".to_string(),
                    })
                }
            })?,
    })
}


/// Session state row (`ModSessionCheckpoint` in `contracts/mods.ts`).
#[derive(Clone, Debug)]
pub struct ModSessionState {
    pub guests: Vec<crate::execution::GuestCheckpoint>,
    pub providers: Vec<crate::save_image::ProviderCheckpoint>,
}

/// One session entry.
#[derive(Clone, Debug)]
pub struct ModSessionEntry {
    pub identity: quake_contracts::mods::ModIdentity,
    pub state: ModSessionState,
}

/// `ModSessionCheckpoint` (version 1).
#[derive(Clone, Debug)]
pub struct ModSession {
    pub mods: Vec<ModSessionEntry>,
}

fn read_provider_row(
    reader: &SaveReader<'_>,
) -> Result<quake_contracts::mods::ProviderCheckpointRow, SaveFormatError> {
    Ok(quake_contracts::mods::ProviderCheckpointRow {
        provider: crate::save_value::namespaced(&reader.field("provider")?)?,
        schema: crate::save_value::namespaced(&reader.field("schema")?)?,
        version: reader.field("version")?.integer(0)?,
    })
}

/// `readModIdentity` in `persistence/mods.ts`.
pub fn read_mod_identity(
    reader: &SaveReader<'_>,
) -> Result<quake_contracts::mods::ModIdentity, SaveFormatError> {
    let selection_reader = reader.field("selection")?;
    let selection = quake_contracts::mods::ModSelection {
        product: selection_reader.field("product")?.string()?,
        id: selection_reader.field("id")?.string()?,
    };
    if quake_contracts::mods::mod_selection_key(&selection).is_err() {
        return Err(SaveFormatError {
            path: "selection".to_string(),
            message: "invalid mod selection".to_string(),
        });
    }
    let source = crate::recipe::read_provider(&reader.field("source")?)?;
    // `readDigest` in `persistence/shared.ts`: SHA-256 content digest.
    let declaration_digest = reader.field("declarationDigest")?.string().and_then(|digest| {
        if quake_contracts::content::is_content_digest(&digest) {
            Ok(digest)
        } else {
            Err(SaveFormatError {
                path: "declarationDigest".to_string(),
                message: "expected a SHA-256 content digest".to_string(),
            })
        }
    })?;
    Ok(quake_contracts::mods::ModIdentity {
        selection,
        source_provider: source.provider,
        source_content: source.content,
        declaration_digest,
        modules: reader.field("modules")?.list(|value| {
            let module = crate::execution::read_module(&value)?;
            Ok(quake_contracts::mods::ModuleIdentity {
                id: module.id,
                artifact_path: module.artifact_path,
                digest: module.digest,
                revision: module.revision,
            })
        })?,
        providers: reader
            .field("providers")?
            .list(|value| read_provider_row(&value))?,
    })
}

/// `readModSession` in `persistence/mods.ts`.
pub fn read_mod_session(reader: &SaveReader<'_>) -> Result<ModSession, SaveFormatError> {
    let version_reader = reader.field("version")?;
    if version_reader.integer(0)? != 1 {
        return Err(SaveFormatError {
            path: "version".to_string(),
            message: "unsupported mod session version".to_string(),
        });
    }
    let mods: Vec<ModSessionEntry> = reader
        .field("mods")?
        .list(|entry| {
            let identity_reader = entry.field("identity")?;
            let state_reader = entry.field("state")?;
            Ok(ModSessionEntry {
                identity: read_mod_identity(&identity_reader)?,
                state: ModSessionState {
                    guests: state_reader
                        .field("guests")?
                        .list(|value| crate::execution::read_guest(&value))?,
                    providers: state_reader.field("providers")?.list(|value| {
                        let row = read_provider_row(&value)?;
                        Ok(crate::save_image::ProviderCheckpoint {
                            provider: row.provider,
                            schema: row.schema,
                            version: row.version,
                            bytes: value.field("bytes")?.bytes()?,
                        })
                    })?,
                },
            })
        })?;
    // Duplicate-selection check runs after the list closes (Fn closures
    // cannot mutate the identity set).
    let mut identities = std::collections::HashSet::new();
    for entry in &mods {
        let key = quake_contracts::mods::mod_selection_key(&entry.identity.selection)
            .map_err(|_| SaveFormatError {
                path: "selection".to_string(),
                message: "invalid mod selection".to_string(),
            })?;
        if !identities.insert(key) {
            return Err(SaveFormatError {
                path: "selection".to_string(),
                message: "duplicate saved mod selection".to_string(),
            });
        }
    }
    Ok(ModSession { mods })
}

pub fn validate_mods(value: &Value, path: &str) -> Result<Vec<ModEntry>, SaveFormatError> {
    let mods = value
        .get("mods")
        .and_then(|v| v.as_array())
        .ok_or_else(|| SaveFormatError {
            path: format!("{}.mods", path),
            message: "expected an array".to_string(),
        })?;
    let version = value.get("version").and_then(|v| v.as_i64()).unwrap_or(0);
    if version != 1 {
        return Err(SaveFormatError {
            path: format!("{}.version", path),
            message: "expected 1".to_string(),
        });
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (i, entry) in mods.iter().enumerate() {
        let selection = entry.get("selection").ok_or_else(|| SaveFormatError {
            path: format!("{}.mods[{}].selection", path, i),
            message: "missing field".to_string(),
        })?;
        let product = selection
            .get("product")
            .and_then(|v| v.as_str())
            .ok_or_else(|| SaveFormatError {
                path: format!("{}.mods[{}].selection.product", path, i),
                message: "expected a string".to_string(),
            })?;
        let id = selection
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| SaveFormatError {
                path: format!("{}.mods[{}].selection.id", path, i),
                message: "expected a string".to_string(),
            })?;
        let key = format!("{}/{}", product, id);
        if !seen.insert(key.clone()) {
            return Err(SaveFormatError {
                path: format!("{}.mods[{}].selection", path, i),
                message: "duplicate saved mod selection".to_string(),
            });
        }
        out.push(ModEntry {
            product: product.to_string(),
            id: id.to_string(),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accepts_unique_mods() {
        let value = json!({
            "version": 1,
            "mods": [{
                "selection": {"product": "q3", "id": "test-mod"},
                "state": {"guests": [], "providers": []},
            }],
        });
        let mods = validate_mods(&value, "modSession").unwrap();
        assert_eq!(mods.len(), 1);
    }

    #[test]
    fn rejects_duplicates() {
        let value = json!({
            "version": 1,
            "mods": [
                {"selection": {"product": "q3", "id": "x"}, "state": {"guests": [], "providers": []}},
                {"selection": {"product": "q3", "id": "x"}, "state": {"guests": [], "providers": []}},
            ],
        });
        assert!(validate_mods(&value, "modSession").is_err());
    }

    #[test]
    fn reads_gameplay_mod() {
        let digest = format!("sha256:{}", "0123456789abcdef".repeat(4));
        let value = json!({
            "selection": {"product": "q3", "id": "test-mod"},
            "source": {"provider": "world:actors", "content": "q3:baseq3:1:baseq3"},
            "title": "Test",
            "sourceTitle": "Test",
            "requires": [{"product": "q3", "id": "dep"}],
            "conflicts": [],
            "declaration": {
                "version": 1,
                "runtime": "quakec",
                "program": {"path": "progs.dat", "digest": digest.clone()},
                "objectives": [],
                "actorFields": [],
                "callbacks": [],
                "clientPresentation": null,
                "clients": null,
                "initialize": [],
                "frame": null,
                "cvars": [],
                "commands": [],
                "protection": [],
                "pickups": [],
                "items": null,
                "combat": null
            },
            "declarationDigest": digest,
        });
        let decoded = read_gameplay_mod(&SaveReader::with_path(&value, "mod")).unwrap();
        assert_eq!(decoded.selection.id, "test-mod");
        assert_eq!(decoded.title, "Test");
        assert_eq!(decoded.requires.len(), 1);
        assert!(decoded.declaration_digest.starts_with("sha256:"));
    }

    #[test]
    fn rejects_invalid_selection() {
        let digest = format!("sha256:{}", "0123456789abcdef".repeat(4));
        let value = json!({
            "selection": {"product": "", "id": ""},
            "source": {"provider": "world:actors", "content": "q3:baseq3:1:baseq3"},
            "title": "Test",
            "sourceTitle": "Test",
            "requires": [],
            "conflicts": [],
            "declaration": {"runtime": "quakec"},
            "declarationDigest": digest,
        });
        assert!(read_gameplay_mod(&SaveReader::with_path(&value, "mod")).is_err());
    }

    #[test]
    fn reads_mod_session() {
        let digest = format!("sha256:{}", "0123456789abcdef".repeat(4));
        let module = json!({
            "id": "mod:q3",
            "artifactPath": "game.qvm",
            "digest": digest.clone(),
            "revision": "1",
        });
        let identity = json!({
            "selection": {"product": "q3", "id": "test-mod"},
            "source": {"provider": "world:actors", "content": "q3:baseq3:1:baseq3"},
            "declarationDigest": digest,
            "modules": [module],
            "providers": [{"provider": "world:actors", "schema": "session:unit", "version": 1}],
        });
        let value = json!({
            "version": 1,
            "mods": [{
                "identity": identity,
                "state": {"guests": [], "providers": []},
            }],
        });
        let decoded = read_mod_session(&SaveReader::with_path(&value, "modSession")).unwrap();
        assert_eq!(decoded.mods.len(), 1);
        assert_eq!(decoded.mods[0].identity.selection.id, "test-mod");
        assert_eq!(decoded.mods[0].identity.modules.len(), 1);
    }

    #[test]
    fn rejects_duplicate_session_mods() {
        let digest = format!("sha256:{}", "0123456789abcdef".repeat(4));
        let identity = json!({
            "selection": {"product": "q3", "id": "test-mod"},
            "source": {"provider": "world:actors", "content": "q3:baseq3:1:baseq3"},
            "declarationDigest": digest,
            "modules": [],
            "providers": [],
        });
        let value = json!({
            "version": 1,
            "mods": [
                {"identity": identity, "state": {"guests": [], "providers": []}},
                {"identity": identity, "state": {"guests": [], "providers": []}},
            ],
        });
        assert!(read_mod_session(&SaveReader::with_path(&value, "modSession")).is_err());
    }
}
