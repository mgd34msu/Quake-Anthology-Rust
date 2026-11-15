// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease client profiles.
//! Pure data of `src/compat/q2/rerelease/client-profile.ts`: source and
//! retail authority digests, inventory/ammo counts, and the observed
//! retail client fields.

/// Digest of the 2022 rerelease header.
pub const SOURCE_HEADER_DIGEST: &str = "sha256:3257c79f07d9e8ef333342b9a0be0bde7dd514d9de1b9b36173aad157601aecf";
/// Digest of the retail 2022 build.
pub const RETAIL_DIGEST: &str = "sha256:045d49c53722d9b922caf14f168dd28a97d4c514a6e443a3140560f8668baccd";

/// Authority kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthorityKind {
    Source,
    Artifact,
}

/// Client profile.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientProfile {
    pub authority_kind: AuthorityKind,
    pub authority_digest: &'static str,
    pub inventory_count: i64,
    pub ammo_count: i64,
    pub layout_byte_length: i64,
}

/// Source profile.
pub fn source_rerelease_client_profile() -> ClientProfile {
    ClientProfile {
        authority_kind: AuthorityKind::Source,
        authority_digest: SOURCE_HEADER_DIGEST,
        inventory_count: 82,
        ammo_count: 12,
        layout_byte_length: 7344,
    }
}

/// Retail profile.
pub fn retail_rerelease_client_profile() -> ClientProfile {
    ClientProfile {
        authority_kind: AuthorityKind::Artifact,
        authority_digest: RETAIL_DIGEST,
        inventory_count: 84,
        ammo_count: 12,
        layout_byte_length: 7344,
    }
}

/// Observed retail field: name, byte offset, storage, count.
pub fn retail_observed_fields() -> Vec<(&'static str, i64, &'static str, i64)> {
    vec![
        ("resp.score", 0x17c8, "int32", 1),
        ("resp.ctf_team", 0x17dc, "int32", 1),
        ("pers.selected_item", 2672, "int32", 1),
        ("pers.inventory", 2688, "int32", 84),
        ("pers.max_ammo", 3024, "int16", 12),
        ("pers.weapon", 3048, "pointer", 1),
        ("newweapon", 6296, "pointer", 1),
        ("v_angle", 6552, "float32", 3),
        ("invincible_time", 6672, "int64", 1),
        ("no_weapon_chains", 7016, "uint8", 1),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_and_retail_counts_differ() {
        let source = source_rerelease_client_profile();
        let retail = retail_rerelease_client_profile();
        assert_eq!(source.authority_kind, AuthorityKind::Source);
        assert_eq!(retail.authority_kind, AuthorityKind::Artifact);
        assert_eq!(source.inventory_count, 82);
        assert_eq!(retail.inventory_count, 84);
        assert_eq!(source.ammo_count, 12);
        assert_eq!(retail.ammo_count, 12);
    }

    #[test]
    fn retail_authority_is_the_rerelease_digest() {
        let retail = retail_rerelease_client_profile();
        assert_eq!(retail.authority_digest, "sha256:045d49c53722d9b922caf14f168dd28a97d4c514a6e443a3140560f8668baccd");
    }

    #[test]
    fn observed_fields_fit_the_layout() {
        let fields = retail_observed_fields();
        assert_eq!(fields.len(), 10);
        let layout = retail_rerelease_client_profile().layout_byte_length;
        // storage widths in bytes by tag
        let width = |storage: &str| match storage {
            "int8" | "uint8" => 1,
            "int16" | "uint16" => 2,
            "int32" | "uint32" | "float32" => 4,
            "int64" | "uint64" | "float64" | "pointer" => 8,
            _ => 0,
        };
        for (_, offset, storage, count) in &fields {
            assert!(offset + width(storage) * count <= layout, "field {offset:#x} overflows");
        }
    }
}
