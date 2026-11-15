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
    std::fs::read(&resolved).map_err(|error| format!("Loose entry unreadable: {member_path}: {error}"))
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

    fn scratch(name: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "quake-loose-{name}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn confined_reads() {
        let root = scratch("read");
        std::fs::create_dir_all(root.join("progs")).unwrap();
        std::fs::write(root.join("progs/a.qc"), b"qc-bytes").unwrap();
        let root_str = root.to_str().unwrap().to_string();
        assert_eq!(read_loose_entry(&root_str, "progs/a.qc").unwrap(), b"qc-bytes");
        assert!(read_loose_entry(&root_str, "../secret").is_err());
        assert!(read_loose_entry(&root_str, "progs/missing.qc").is_err());
        assert!(open_loose_entry(&root_str, "dir/").is_err());
        let opened = open_loose_entry(&root_str, "progs/a.qc").unwrap();
        assert!(opened.ends_with("a.qc"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_escape_rejected() {
        let root = scratch("link-root");
        let outside = scratch("link-outside");
        std::fs::write(outside.join("secret.txt"), b"secret").unwrap();
        std::os::unix::fs::symlink(outside.join("secret.txt"), root.join("link.txt")).unwrap();
        assert!(read_loose_entry(root.to_str().unwrap(), "link.txt").is_err());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }
}
