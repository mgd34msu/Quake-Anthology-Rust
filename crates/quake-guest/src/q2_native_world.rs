// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 native world ABI selection.
//! Port of the edition decision in
//! `src/app/bootstrap/simulation/q2-native-world.ts`: the PE
//! header decides the edition (i386 classic API versus x86-64
//! rerelease API), so a custom DLL hosted by any product runs
//! under the guest matching its own ABI.

use crate::native_primary::NativePrimaryProfile;
use crate::pe::parse_pe;
use quake_contracts::execution::{NativeAbiKind, Q2GameApiIdentity};
use quake_contracts::native_mod_callbacks::NativeModDeclaration;
use quake_foundation::sha256_hex;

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

/// `prepareQ2Guest` selection: the corrected api/profile for the PE's
/// ABI. The TS dispatcher rewrites `execution.api`/`execution.profile`
/// from the PE header (`q2-rerelease-game` 2023 + `windows-x86-64` for a
/// 64-bit PE, `q2-classic-game` 3 + `windows-i386` otherwise) before
/// delegating to the edition's guest preparation; this is that
/// correction as a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2NativeGuestSelection {
    pub kind: Q2NativeWorldKind,
    pub api: Q2GameApiIdentity,
    pub profile: NativeAbiKind,
}

/// `prepareQ2Guest`: the role check, then the PE header decides the
/// edition and the corrected api/profile (the mounts read is the
/// caller's bytes).
pub fn prepare_q2_guest_selection(
    role: &str,
    bytes: &[u8],
) -> Result<Q2NativeGuestSelection, String> {
    if role != "server-game" {
        return Err("Q2 guest preparation requires a server-game artifact".to_string());
    }
    Ok(match q2_native_world_kind(bytes)? {
        Q2NativeWorldKind::Rerelease => Q2NativeGuestSelection {
            kind: Q2NativeWorldKind::Rerelease,
            api: Q2GameApiIdentity::Q2RereleaseGame { version: 2023 },
            profile: NativeAbiKind::WindowsX8664,
        },
        Q2NativeWorldKind::Classic => Q2NativeGuestSelection {
            kind: Q2NativeWorldKind::Classic,
            api: Q2GameApiIdentity::Q2ClassicGame { version: 3 },
            profile: NativeAbiKind::WindowsI386,
        },
    })
}

/// `PreparedQ2NativeGuest`: a prepared Q2 native guest for one
/// edition (`PreparedClassicGuest | PreparedRereleaseGuest`). The
/// edition decides the ABI; `artifact_digest` is the execution's
/// artifact digest the built-in primary is keyed on, and `primary`
/// is the declared compatibility profile when the mount provided
/// one.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedQ2NativeGuest {
    pub edition: Q2NativeWorldKind,
    pub artifact_digest: String,
    pub primary: Option<NativePrimaryProfile>,
}

/// `preparedNativePrimary`: the declared primary wins; otherwise
/// the built-in profile for the artifact digest and edition. The
/// TS WeakMap memoizes the built-in lookup per prepared guest;
/// the lookup is pure, so recomputation is observably identical
/// (delegates to `builtinNativePrimary` via `native_primary`).
pub fn prepared_native_primary(prepared: &PreparedQ2NativeGuest) -> Option<NativePrimaryProfile> {
    crate::native_primary::prepared_native_primary(
        &prepared.artifact_digest,
        prepared.edition,
        prepared.primary.clone(),
    )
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

fn map_client_presentation(
    presentation: Option<quake_contracts::mod_client_presentation::NativeModClientPresentation>,
) -> Option<NativeModClientPresentation> {
    presentation.map(|value| match value {
        quake_contracts::mod_client_presentation::NativeModClientPresentation::None => {
            NativeModClientPresentation::None
        }
        quake_contracts::mod_client_presentation::NativeModClientPresentation::LayoutOverlay => {
            NativeModClientPresentation::LayoutOverlay
        }
        quake_contracts::mod_client_presentation::NativeModClientPresentation::ReplaceStatus => {
            NativeModClientPresentation::ReplaceStatus
        }
        quake_contracts::mod_client_presentation::NativeModClientPresentation::Playerstate => {
            NativeModClientPresentation::Playerstate
        }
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
    let _kind = validate_native_mod_artifact(declaration, artifact_path, artifact_digest, bytes)?;
    let provider = quake_contracts::mods::mod_instance_provider(selection)?;
    Ok(NativeModExecutionInfo {
        identity: native_module_identity(&provider, artifact_path, artifact_digest, None),
        source: quake_persistence::recipe::ProviderReference {
            provider,
            content: source.content,
        },
        role: "server-game".to_string(),
        target_api: declaration.target_api,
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
