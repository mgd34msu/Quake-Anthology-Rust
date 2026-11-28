// SPDX-License-Identifier: GPL-2.0-or-later
//! Loose archive entry resolution.
//! Port of `src/content/archive/loose.ts` (`openLooseEntry`) path
//! confinement: native resolution is confined to the loose root.

use std::path::Path;

/// Confine a member path to a root: rejects directories, escapes, and
/// NUL/drive-prefixed paths.
pub fn loose_entry_path(member_path: &str) -> Result<String, String> {
    let normalized = member_path.replace('\\', "/");
    if normalized.is_empty()
        || normalized.contains('\0')
        || normalized.starts_with('/')
        || normalized
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(format!("Invalid loose entry path: {member_path}"));
    }
    // Drive prefix like "C:/x" is not a relative member path.
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(format!("Invalid loose entry path: {member_path}"));
    }
    if normalized.ends_with('/') {
        return Err("Expected a loose file path".to_string());
    }
    Ok(normalized)
}

/// Is `member` resolved within `root`?
pub fn path_within_root(root: &str, member: &str) -> bool {
    let Ok(clean_member) = loose_entry_path(member) else {
        return false;
    };
    let root = Path::new(root);
    let target = root.join(clean_member);
    target.starts_with(root)
}

// ---------------------------------------------------------------------------
// Confined reads (`openLooseEntry`/`readLooseEntry` in `loose.ts`)
// ---------------------------------------------------------------------------

/// Resolve a loose member to its canonical file inside the root: native
/// path resolution is confined to the selected loose root, so symlinks
/// escaping the root are rejected.
pub fn open_loose_entry(root_path: &str, member_path: &str) -> Result<std::path::PathBuf, String> {
    let member = loose_entry_path(member_path)?;
    let root = Path::new(root_path)
        .canonicalize()
        .map_err(|error| format!("Loose entry root unavailable: {root_path}: {error}"))?;
    let joined = root.join(&member);
    let resolved = joined
        .canonicalize()
        .map_err(|error| format!("Loose entry unavailable: {member_path}: {error}"))?;
    if !resolved.starts_with(&root) {
        return Err(format!("Loose entry escapes root: {member_path}"));
    }
    Ok(resolved)
}

/// `readLooseEntry`: read a confined loose file's bytes.
pub fn read_loose_entry(root_path: &str, member_path: &str) -> Result<Vec<u8>, String> {
    let resolved = open_loose_entry(root_path, member_path)?;
    std::fs::read(&resolved)
        .map_err(|error| format!("Loose entry unreadable: {member_path}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_within_root_rejects_traversal_and_absolute_paths() {
        assert!(path_within_root("/srv/quake/id1", "maps/e1m1.bsp"));
        assert!(!path_within_root("/srv/quake/id1", "../etc/passwd"));
        assert!(!path_within_root("/srv/quake/id1", "maps/../../secret"));
        assert!(!path_within_root("/srv/quake/id1", "/etc/passwd"));
    }
}
