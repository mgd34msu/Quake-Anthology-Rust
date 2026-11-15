// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 native world ABI selection.
//! Port of the edition decision in
//! `src/app/bootstrap/simulation/q2-native-world.ts`: the PE
//! header decides the edition (i386 classic API versus x86-64
//! rerelease API), so a custom DLL hosted by any product runs
//! under the guest matching its own ABI.

use crate::pe::parse_pe;
use quake_contracts::execution::{NativeAbiKind, Q2GameApiIdentity};
use quake_foundation::sha256_hex;
use quake_persistence::recipe::ProviderReference;
use quake_contracts::native_mod_callbacks::NativeModDeclaration;

/// Q2 guest edition selected by a native server-game artifact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2NativeWorldKind {
    Classic,
    Rerelease,
}

/// `nativeModuleIdentity`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeModuleIdentity {
    pub id: String,
    pub artifact_path: String,
    pub digest: String,
    pub revision: String,
}

pub fn native_module_identity(
    owner_provider: &str,
    artifact_path: &str,
    artifact_digest: &str,
    primary: Option<(&str, &str)>,
) -> NativeModuleIdentity {
    NativeModuleIdentity {
        id: owner_provider.to_string(),
        artifact_path: artifact_path.to_string(),
        digest: artifact_digest.to_string(),
        revision: match primary {
            Some((primary_path, primary_digest)) => {
                format!("{artifact_digest}/{primary_path}/{primary_digest}")
            }
            None => artifact_digest.to_string(),
        },
    }
}

/// `prepareQ2Guest` edition selection.
pub fn q2_native_world_kind(bytes: &[u8]) -> Result<Q2NativeWorldKind, String> {
    let headers = parse_pe(bytes)?;
    Ok(if headers.is_64bit {
        Q2NativeWorldKind::Rerelease
    } else {
        Q2NativeWorldKind::Classic
    })
}

/// `prepareRereleaseGuest` execution and PE ABI guards.
pub fn validate_rerelease_guest_preparation(
    role: &str,
    api: &Q2GameApiIdentity,
    profile: NativeAbiKind,
    bytes: &[u8],
) -> Result<Q2NativeWorldKind, String> {
    if role != "server-game"
        || *api != (Q2GameApiIdentity::Q2RereleaseGame { version: 2023 })
        || profile != NativeAbiKind::WindowsX8664
    {
        return Err("Rerelease guest requires the native Windows x64 game API 2023".to_string());
    }
    if q2_native_world_kind(bytes)? != Q2NativeWorldKind::Rerelease {
        return Err("Native artifact ABI differs from the selected profile".to_string());
    }
    Ok(Q2NativeWorldKind::Rerelease)
}

/// `prepareNativeMod` execution projection.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModExecutionInfo {
    pub identity: NativeModuleIdentity,
    pub source: quake_persistence::recipe::ProviderReference,
    pub role: String,
    pub target_api: Q2GameApiIdentity,
    pub target_abi: NativeAbiKind,
    pub artifact_path: String,
    pub client_presentation: Option<NativeModClientPresentation>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeModClientPresentation {
    None,
    LayoutOverlay,
    ReplaceStatus,
    Playerstate,
}

fn map_client_presentation(presentation: Option<quake_contracts::mod_client_presentation::NativeModClientPresentation>) -> Option<NativeModClientPresentation> {
    presentation.map(|value| match value {
        quake_contracts::mod_client_presentation::NativeModClientPresentation::None => NativeModClientPresentation::None,
        quake_contracts::mod_client_presentation::NativeModClientPresentation::LayoutOverlay => NativeModClientPresentation::LayoutOverlay,
        quake_contracts::mod_client_presentation::NativeModClientPresentation::ReplaceStatus => NativeModClientPresentation::ReplaceStatus,
        quake_contracts::mod_client_presentation::NativeModClientPresentation::Playerstate => NativeModClientPresentation::Playerstate,
    })
}

/// `prepareNativeMod` execution: validated artifact, instance
/// provider, owner, execution kind, and client presentation.
pub fn native_mod_execution(
    selection: &quake_contracts::mods::ModSelection,
    source: quake_persistence::recipe::ProviderReference,
    declaration: &NativeModDeclaration,
    artifact_path: &str,
    artifact_digest: &str,
    bytes: &[u8],
) -> Result<NativeModExecutionInfo, String> {
    let kind = validate_native_mod_artifact(declaration, artifact_path, artifact_digest, bytes)?;
    let provider = quake_contracts::mods::mod_instance_provider(selection)?;
    Ok(NativeModExecutionInfo {
        identity: native_module_identity(&provider, artifact_path, artifact_digest, None),
        source: quake_persistence::recipe::ProviderReference {
            provider,
            content: source.content,
        },
        role: "server-game".to_string(),
        target_api: declaration.target_api.clone(),
        target_abi: declaration.target_abi,
        artifact_path: artifact_path.to_string(),
        client_presentation: map_client_presentation(declaration.client_presentation),
    })
}

/// `prepareNativeMod` artifact declaration validation.
pub fn validate_native_mod_artifact(
    declaration: &NativeModDeclaration,
    artifact_path: &str,
    artifact_digest: &str,
    bytes: &[u8],
) -> Result<Q2NativeWorldKind, String> {
    if artifact_digest != declaration.program_digest
        || artifact_path != declaration.program_path
        || format!("sha256:{}", sha256_hex(bytes)) != declaration.program_digest
    {
        return Err("Native mod artifact or ABI differs from its declaration".to_string());
    }
    let headers = parse_pe(bytes)?;
    let (kind, api) = if headers.is_64bit {
        (
            Q2NativeWorldKind::Rerelease,
            Q2GameApiIdentity::Q2RereleaseGame { version: 2023 },
        )
    } else {
        (
            Q2NativeWorldKind::Classic,
            Q2GameApiIdentity::Q2ClassicGame { version: 3 },
        )
    };
    if declaration.target_api != api {
        return Err("Native mod artifact or ABI differs from its declaration".to_string());
    }
    Ok(kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pe_bytes(is_64bit: bool) -> Vec<u8> {
        let mut bytes = vec![0u8; 320];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x80;
        bytes[0x80] = b'P';
        bytes[0x81] = b'E';
        bytes[0x82] = 0;
        bytes[0x83] = 0;
        let optional = 0x98usize;
        if is_64bit {
            bytes[optional] = 0x0b;
            bytes[optional + 1] = 0x02;
        } else {
            bytes[optional] = 0x0b;
            bytes[optional + 1] = 0x01;
        }
        bytes
    }

    #[test]
    fn pe_abi_selects_edition() {
        assert_eq!(q2_native_world_kind(&pe_bytes(false)).unwrap(), Q2NativeWorldKind::Classic);
        assert_eq!(q2_native_world_kind(&pe_bytes(true)).unwrap(), Q2NativeWorldKind::Rerelease);
    }

    #[test]
    fn native_artifact_validation_matches_pe_abi() {
        use quake_contracts::execution::NativeAbiKind;
        let bytes = pe_bytes(false);
        let digest = format!("sha256:{}", quake_foundation::sha256_hex(&bytes));
        let declaration = NativeModDeclaration {
            version: 1,
            runtime: "native".to_string(),
            program_path: "game.dll".to_string(),
            program_digest: digest.clone(),
            target_api: Q2GameApiIdentity::Q2ClassicGame { version: 3 },
            target_abi: NativeAbiKind::WindowsI386,
            source_actors: None,
            protection: vec![],
            pickups: vec![],
            items: None,
            clients: None,
            cvars: vec![],
            spawn_entities: None,
            actor_records: vec![],
            entity_record: None,
            initialize: vec![],
            project: vec![],
            release: vec![],
            callbacks: vec![],
            client_presentation: None,
            objectives: vec![],
        };
        assert_eq!(
            validate_native_mod_artifact(&declaration, "game.dll", &digest, &bytes).unwrap(),
            Q2NativeWorldKind::Classic
        );
        assert!(validate_native_mod_artifact(&declaration, "other.dll", &digest, &bytes).is_err());
        let mut rerelease = declaration.clone();
        rerelease.program_digest = digest.clone();
        rerelease.target_api = Q2GameApiIdentity::Q2RereleaseGame { version: 2023 };
        assert!(validate_native_mod_artifact(&rerelease, "game.dll", &digest, &bytes).is_err());
    }

    #[test]
    fn native_execution_projection_uses_instance_provider() {
        use quake_contracts::execution::NativeAbiKind;
        let bytes = pe_bytes(false);
        let digest = format!("sha256:{}", quake_foundation::sha256_hex(&bytes));
        let declaration = NativeModDeclaration {
            version: 1,
            runtime: "native".to_string(),
            program_path: "game.dll".to_string(),
            program_digest: digest.clone(),
            target_api: Q2GameApiIdentity::Q2ClassicGame { version: 3 },
            target_abi: NativeAbiKind::WindowsI386,
            source_actors: None,
            protection: vec![],
            pickups: vec![],
            items: None,
            clients: None,
            cvars: vec![],
            spawn_entities: None,
            actor_records: vec![],
            entity_record: None,
            initialize: vec![],
            project: vec![],
            release: vec![],
            callbacks: vec![],
            client_presentation: None,
            objectives: vec![],
        };
        let execution = native_mod_execution(
            &quake_contracts::mods::ModSelection { product: "pack".to_string(), id: "game".to_string() },
            quake_persistence::recipe::ProviderReference { provider: "q2".to_string(), content: "q2:baseq2".to_string() },
            &declaration,
            "game.dll",
            &digest,
            &bytes,
        )
        .unwrap();
        assert_eq!(execution.identity.id, "mod:pack%2Fgame");
        assert_eq!(execution.role, "server-game");
    }

    #[test]
    fn module_identity_revisions_with_primary() {
        assert_eq!(
            native_module_identity("native:one", "game.dll", "sha256:aa", None).revision,
            "sha256:aa"
        );
        assert_eq!(
            native_module_identity(
                "native:one",
                "game.dll",
                "sha256:aa",
                Some(("base.dll", "sha256:bb")),
            )
            .revision,
            "sha256:aa/base.dll/sha256:bb"
        );
    }

    #[test]
    fn rerelease_guards_require_x64_api_2023() {
        let api = Q2GameApiIdentity::Q2RereleaseGame { version: 2023 };
        assert_eq!(
            validate_rerelease_guest_preparation("server-game", &api, NativeAbiKind::WindowsX8664, &pe_bytes(true)).unwrap(),
            Q2NativeWorldKind::Rerelease
        );
        assert!(validate_rerelease_guest_preparation("server-game", &api, NativeAbiKind::WindowsX8664, &pe_bytes(false)).is_err());
        assert!(validate_rerelease_guest_preparation("console", &api, NativeAbiKind::WindowsX8664, &pe_bytes(true)).is_err());
    }
}
