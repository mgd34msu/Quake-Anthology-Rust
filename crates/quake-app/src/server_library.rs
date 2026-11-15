// SPDX-License-Identifier: GPL-2.0-or-later
//! Server profile library listing.
//! Port of `src/settings/server/library.ts`
//! (`listServerProfiles`): named `servers/<name>.json` files,
//! sorted by name.

use std::path::Path;

/// Server profile entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerProfileEntry {
    pub name: String,
    pub path: String,
}

/// Is `name` a valid profile file name (`<name>.json`)?
pub fn is_profile_filename(name: &str) -> bool {
    if !name.ends_with(".json") || name.len() < 6 {
        return false;
    }
    let stem = &name[..name.len() - 5];
    if stem.is_empty() || stem.len() > 32 {
        return false;
    }
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    stem.chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

/// `listServerProfiles`: list profile entries, sorted by name.
pub fn list_server_profiles(root: &Path) -> Vec<ServerProfileEntry> {
    let directory = root.join("servers");
    let Ok(entries) = std::fs::read_dir(&directory) else {
        return Vec::new();
    };
    let mut profiles: Vec<ServerProfileEntry> = entries
        .flatten()
        .filter(|entry| entry.file_type().map_or(false, |kind| kind.is_file()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| is_profile_filename(name))
        .map(|name| ServerProfileEntry {
            path: format!("servers/{name}"),
            name: name[..name.len() - 5].to_string(),
        })
        .collect();
    profiles.sort_by(|left, right| left.name.cmp(&right.name));
    profiles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filenames() {
        assert!(is_profile_filename("alpha.json"));
        assert!(is_profile_filename("a-1_b.json"));
        assert!(!is_profile_filename(".json"));
        assert!(!is_profile_filename("-a.json"));
        assert!(!is_profile_filename("a.json5"));
        assert!(!is_profile_filename("a b.json"));
        assert!(!is_profile_filename(&format!("{}.json", "a".repeat(33))));
    }
}
