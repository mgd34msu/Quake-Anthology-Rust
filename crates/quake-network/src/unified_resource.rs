// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified resource identity.
//! Pure core of `unifiedResourceId` in
//! `src/app/bootstrap/network/unified-content.ts`:
//! `resource:unified:` prefixed SHA-256 of the JSON
//! `[content, path, digest, byteLength]` key.

use quake_foundation::sha256_hex;

use quake_contracts::content::create_content_digest;

/// Key validation (`path` must already be forward-slash normalized).
fn valid_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\0')
        && !path.contains('\\')
        && !path.starts_with('/')
        && !path.contains(':')
        && path.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
}

/// `unifiedResourceId`.
pub fn unified_resource_id(content: &str, path: &str, digest: &str, byte_length: i64) -> Result<String, String> {
    if !valid_path(path) {
        return Err(format!("Unified paths must use forward slashes: {path}"));
    }
    let hex = if digest.starts_with("sha256:") {
        &digest[7..]
    } else {
        digest
    };
    if hex.len() != 64 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Expected a valid lowercase SHA-256 digest".to_string());
    }
    let full_digest = create_content_digest(hex);
    if byte_length < 0 {
        return Err("Invalid unified resource length".to_string());
    }
    let key = format!("[\"{content}\",\"{path}\",\"{full_digest}\",{byte_length}]");
    Ok(format!("resource:unified:{}", sha256_hex(key.as_bytes())))
}

#[cfg(test)]
mod unified_resource_tests {
    use super::*;

    #[test]
    fn id() {
        let id = unified_resource_id("deadbeef", "maps/q2dm1.bsp", "sha256:10cecfe08d312ff17c63529e280b976c50018f683f541cb03b2048c7a681ebf9", 0).unwrap();
        assert!(id.starts_with("resource:unified:"));
        assert_eq!(id.len(), "resource:unified:".len() + 64);
        let same = unified_resource_id("deadbeef", "maps/q2dm1.bsp", "sha256:10cecfe08d312ff17c63529e280b976c50018f683f541cb03b2048c7a681ebf9", 0).unwrap();
        assert_eq!(id, same);
        let other = unified_resource_id("deadbeef", "maps/q2dm2.bsp", "sha256:10cecfe08d312ff17c63529e280b976c50018f683f541cb03b2048c7a681ebf9", 0).unwrap();
        assert_ne!(id, other);
    }

    #[test]
    fn rejects() {
        assert!(unified_resource_id("c", "/abs", "d", 0).is_err());
        assert!(unified_resource_id("c", "a\\b", "d", 0).is_err());
        assert!(unified_resource_id("c", "a/b", "d", -1).is_err());
    }
}
