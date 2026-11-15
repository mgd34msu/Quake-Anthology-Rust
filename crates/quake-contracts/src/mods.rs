// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod selection contracts.
//! Port of `src/contracts/mods.ts` (selection core).

use crate::identity::ProviderId;

/// The selected package and its authored component remain independent of the destination game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModSelection {
    pub product: String,
    pub id: String,
}

pub fn mod_selection_key(selection: &ModSelection) -> Result<String, String> {
    if !product_valid(&selection.product) || !id_valid(&selection.id) {
        return Err("Mod selection requires a package and an authored component ID".to_string());
    }
    Ok(format!("{}/{}", selection.product, selection.id))
}

fn product_valid(product: &str) -> bool {
    // /^[a-zA-Z0-9][a-zA-Z0-9._+-]*$/
    let mut chars = product.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
}

fn id_valid(id: &str) -> bool {
    // /^[a-zA-Z0-9][a-zA-Z0-9._+:/-]*$/
    let mut chars = id.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | ':' | '/' | '-'))
}

pub fn read_mod_selection(value: &str) -> Result<ModSelection, String> {
    let Some(slash) = value.find('/') else {
        return Err("Mod selection must be PRODUCT/COMPONENT_ID".to_string());
    };
    let selection = ModSelection {
        product: value[..slash].to_string(),
        id: value[slash + 1..].to_string(),
    };
    if slash < 1 {
        return Err("Mod selection must be PRODUCT/COMPONENT_ID".to_string());
    }
    if mod_selection_key(&selection)? != value {
        return Err("Mod selection must be PRODUCT/COMPONENT_ID".to_string());
    }
    Ok(selection)
}

/// Instance ownership includes the complete selection; source provenance remains separate.
pub fn mod_instance_provider(selection: &ModSelection) -> Result<ProviderId, String> {
    Ok(format!(
        "mod:{}",
        encode_uri_component(&mod_selection_key(selection)?)
    ))
}

/// `encodeURIComponent` in JS: unescaped `A-Z a-z 0-9 - _ . ~ ! * ' ( )`,
/// everything else percent-encoded UTF-8 bytes with uppercase hex.
pub fn encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        let unescaped = matches!(
            byte,
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9'
                | b'-' | b'_' | b'.' | b'~' | b'!' | b'*' | b'\'' | b'(' | b')'
        );
        if unescaped {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Mod identity. Port of `src/contracts/mods.ts` (`ModIdentity`,
// `sameModIdentity`).

/// A module within a mod identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleIdentity {
    pub id: String,
    pub artifact_path: String,
    pub digest: String,
    pub revision: String,
}

/// A checkpoint provider row without its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderCheckpointRow {
    pub provider: String,
    pub schema: String,
    pub version: i64,
}

/// A resolved gameplay mod identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModIdentity {
    pub selection: ModSelection,
    pub source_provider: String,
    pub source_content: String,
    pub declaration_digest: String,
    pub modules: Vec<ModuleIdentity>,
    pub providers: Vec<ProviderCheckpointRow>,
}

/// `sameModIdentity`.
pub fn same_mod_identity(left: &ModIdentity, right: &ModIdentity) -> bool {
    let same_selection = mod_selection_key(&left.selection)
        .map(|left_key| mod_selection_key(&right.selection).map(|right_key| left_key == right_key).unwrap_or(false))
        .unwrap_or(false);
    same_selection
        && left.source_provider == right.source_provider
        && left.source_content == right.source_content
        && left.declaration_digest == right.declaration_digest
        && left.modules.len() == right.modules.len()
        && left.modules.iter().zip(right.modules.iter()).all(|(module, other)| {
            module.id == other.id
                && module.artifact_path == other.artifact_path
                && module.digest == other.digest
                && module.revision == other.revision
        })
        && left.providers.len() == right.providers.len()
        && left.providers.iter().zip(right.providers.iter()).all(|(provider, other)| {
            provider.provider == other.provider
                && provider.schema == other.schema
                && provider.version == other.version
        })
}

#[cfg(test)]
mod identity_tests {
    use super::*;

    fn identity() -> ModIdentity {
        ModIdentity {
            selection: ModSelection {
                product: "id1".to_string(),
                id: "mod-1".to_string(),
            },
            source_provider: "provider-a".to_string(),
            source_content: "content-a".to_string(),
            declaration_digest: "sha256:abc".to_string(),
            modules: vec![ModuleIdentity {
                id: "game".to_string(),
                artifact_path: "game.qvm".to_string(),
                digest: "sha256:def".to_string(),
                revision: "1".to_string(),
            }],
            providers: vec![ProviderCheckpointRow {
                provider: "provider-a".to_string(),
                schema: "world:state".to_string(),
                version: 1,
            }],
        }
    }

    #[test]
    fn identical_identities_match() {
        assert!(same_mod_identity(&identity(), &identity()));
    }

    #[test]
    fn differing_fields_break_identity() {
        let base = identity();
        let mut other = identity();
        other.source_content = "content-b".to_string();
        assert!(!same_mod_identity(&base, &other));
        let mut other = identity();
        other.declaration_digest = "sha256:xyz".to_string();
        assert!(!same_mod_identity(&base, &other));
        let mut other = identity();
        other.modules[0].revision = "2".to_string();
        assert!(!same_mod_identity(&base, &other));
        let mut other = identity();
        other.providers[0].version = 2;
        assert!(!same_mod_identity(&base, &other));
        let mut other = identity();
        other.selection.id = "mod-2".to_string();
        assert!(!same_mod_identity(&base, &other));
    }
}
