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
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// `unifiedResourceId`.
pub fn unified_resource_id(
    content: &str,
    path: &str,
    digest: &str,
    byte_length: i64,
) -> Result<String, String> {
    if !valid_path(path) {
        return Err(format!("Unified paths must use forward slashes: {path}"));
    }
    let hex = digest.strip_prefix("sha256:").unwrap_or(digest);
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
