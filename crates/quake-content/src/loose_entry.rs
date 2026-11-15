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
    let root = Path::new(root);
    let target = root.join(member);
    target.starts_with(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_files() {
        assert_eq!(
            loose_entry_path("progs/grenade.qc").unwrap(),
            "progs/grenade.qc"
        );
        assert_eq!(
            loose_entry_path("progs\\grenade.qc").unwrap(),
            "progs/grenade.qc"
        );
    }

    #[test]
    fn rejects_escapes() {
        assert!(loose_entry_path("../escape").is_err());
        assert!(loose_entry_path("progs/../../escape").is_err());
        assert!(loose_entry_path("/abs/path").is_err());
        assert!(loose_entry_path("").is_err());
        assert!(loose_entry_path("dir/").is_err());
        assert!(loose_entry_path("C:/win").is_err());
        assert!(loose_entry_path("with\0nul").is_err());
    }

    #[test]
    fn within_root_checks() {
        assert!(path_within_root("/data/game", "progs/a.qc"));
        // `..` lexically still prefixes, so validate first (as openLooseEntry does).
        assert!(loose_entry_path("../other").is_err());
        assert!(path_within_root(
            "/data/game",
            loose_entry_path("progs/a.qc").unwrap().as_str()
        ));
    }
}
