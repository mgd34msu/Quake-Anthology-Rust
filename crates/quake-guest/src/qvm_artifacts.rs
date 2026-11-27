// SPDX-License-Identifier: GPL-2.0-or-later
//! Known QVM artifact identities.
//! Pure data of `src/compat/qvm/artifacts.ts`: donor-observed
//! artifact identities (not claims of parity with every source
//! revision) plus the identity/role/replacement resolution guards.

use quake_foundation::sha256_hex;
use std::collections::HashMap;

/// Known QVM artifact identity.
#[derive(Clone, Debug, PartialEq)]
pub struct KnownQvmArtifact {
    pub role: &'static str,
    pub product: &'static str,
    pub reference_package: &'static str,
    pub related_build_date: &'static str,
    pub byte_length: usize,
    pub digest: &'static str,
}

/// Donor-observed artifact identities.
pub fn known_qvm_artifacts() -> Vec<KnownQvmArtifact> {
    vec![
        KnownQvmArtifact {
            role: "ui",
            product: "baseq3",
            reference_package: "baseq3/pak8",
            related_build_date: "2002-09-30",
            byte_length: 278308,
            digest: "sha256:3a6fd12b889f5d35df20a09b51bf8eca46966d014be55ffad38ddc2ffb38c807",
        },
        KnownQvmArtifact {
            role: "cgame",
            product: "baseq3",
            reference_package: "baseq3/pak8",
            related_build_date: "2002-09-30",
            byte_length: 325220,
            digest: "sha256:4ea18569bf56a282d26dc89eb9efcc5eedbe0b69c10182fc38446174c1e55b49",
        },
        KnownQvmArtifact {
            role: "qagame",
            product: "baseq3",
            reference_package: "baseq3/pak8",
            related_build_date: "2002-09-30",
            byte_length: 469796,
            digest: "sha256:57c52bf22e4f528c064f8af1553a7103723bab0a02276bb11eed944bf829b219",
        },
        KnownQvmArtifact {
            role: "ui",
            product: "missionpack",
            reference_package: "missionpack/pak0",
            related_build_date: "2000-12-04",
            byte_length: 272040,
            digest: "sha256:7b157f32acdb21a3904d078296672ed2d32195c5b7a206922f6f7d33c6c40e40",
        },
        KnownQvmArtifact {
            role: "cgame",
            product: "missionpack",
            reference_package: "missionpack/pak0",
            related_build_date: "2000-12-04",
            byte_length: 442304,
            digest: "sha256:09d0b6eb41ea623d67031d2d7a73058ccb3bc6556ec044ead529d48b58d15f4c",
        },
        KnownQvmArtifact {
            role: "qagame",
            product: "missionpack",
            reference_package: "missionpack/pak0",
            related_build_date: "2000-12-04",
            byte_length: 547700,
            digest: "sha256:da041f17f296feeaf8269eabc9062cefdecddfd24ff4d84eb291902e527d1d8a",
        },
    ]
}

/// Replacement artifact.
#[derive(Clone, Debug, PartialEq)]
pub struct Replacement {
    pub artifact: KnownQvmArtifact,
    pub implementation: String,
}

/// Resolution outcome kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolutionKind {
    Bytecode,
    TypeScript,
}

/// Resolution result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolution {
    pub kind: ResolutionKind,
    pub known_index: Option<usize>,
}

/// Digest of artifact bytes in `sha256:<hex>` form.
pub fn artifact_digest(bytes: &[u8]) -> String {
    format!("sha256:{}", sha256_hex(bytes))
}

/// Guards from `resolveQvmArtifact` without module parsing:
/// module digest must match the bytes, the known role must match the
/// requested role, and a replacement with matching digest and role wins.
pub fn resolve_qvm_artifact(
    module_digest: &str,
    role: &str,
    bytes: &[u8],
    replacements: &[Replacement],
) -> Result<Resolution, String> {
    let digest = artifact_digest(bytes);
    if module_digest != digest {
        return Err("QVM artifact bytes do not match their module identity".to_string());
    }
    let known = known_qvm_artifacts();
    let known_index = known
        .iter()
        .position(|entry| entry.digest == digest && entry.byte_length == bytes.len());
    if let Some(index) = known_index {
        if known[index].role != role {
            return Err(format!(
                "QVM artifact is {}, requested {role}",
                known[index].role
            ));
        }
    }
    let replacement = replacements.iter().any(|entry| {
        entry.artifact.digest == digest
            && entry.artifact.role == role
            && entry.artifact.byte_length == bytes.len()
    });
    Ok(Resolution {
        kind: if replacement {
            ResolutionKind::TypeScript
        } else {
            ResolutionKind::Bytecode
        },
        known_index,
    })
}

/// Indexes the known table by digest for quick lookup.
pub fn known_by_digest() -> HashMap<&'static str, KnownQvmArtifact> {
    known_qvm_artifacts()
        .into_iter()
        .map(|artifact| (artifact.digest, artifact))
        .collect()
}
