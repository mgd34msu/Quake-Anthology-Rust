// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot asset file keys. Port of `bots/behavior/assets.ts` (pure subset;
//! loaders/digests remain staged).

use std::collections::HashSet;

pub fn asset_key(path: &str) -> String {
    let slash = path.replace('\\', "/");
    let stripped = slash.strip_prefix("./").unwrap_or(&slash);
    stripped.to_lowercase()
}

pub fn asset_list(
    paths: &[String],
    unread: &HashSet<String>,
    directory: &str,
    extension: &str,
) -> Vec<String> {
    let prefix = format!("{}/", asset_key(directory).trim_end_matches('/'));
    let suffix = extension.to_lowercase();
    let mut result = Vec::new();
    let mut bytes = 0usize;
    for path in paths {
        let normalized = asset_key(path);
        if unread.contains(&normalized)
            || !normalized.starts_with(&prefix)
            || !normalized.ends_with(suffix.as_str())
        {
            continue;
        }
        let name = &path[prefix.len()..];
        if name.contains('/') {
            continue;
        }
        if bytes + name.len() + 1 >= 1024 {
            break;
        }
        result.push(name.to_string());
        bytes += name.len() + 1;
    }
    result
}

pub fn asset_hash_entry(path: &str, bytes: &[u8]) -> Vec<u8> {
    let name = path.as_bytes();
    let mut out = Vec::with_capacity(8 + name.len() + bytes.len());
    out.extend_from_slice(&(name.len() as u32).to_le_bytes());
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(name);
    out.extend_from_slice(bytes);
    out
}

#[cfg(test)]
mod tests;
