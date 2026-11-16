// SPDX-License-Identifier: GPL-2.0-or-later
//! Demo library.
//! Port of `src/app/bootstrap/demo-library.ts` (`DemoLibrary`
//! list/read over mounts): the scan table, demo-name matching,
//! and list/read over `crate::app_hosts_a::DemoLibraryHost`,
//! which owns the mounts + filesystem scan.

/// Demo file scan table (directory, extension).
pub const DEMO_SCANS: &[(&str, &str)] = &[
    ("", ".dem"),
    ("", ".qwd"),
    ("demos", ".dm2"),
    ("demos", ".mvd"),
    ("demos", ".dm_66"),
    ("demos", ".dm_67"),
    ("demos", ".dm_68"),
];

/// Is `path` a demo file name?
/// (`/\.(dem|qwd|dm2|mvd|dm_\d+)$/i` in TS `DemoLibrary.list`).
pub fn is_demo_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    if lower.ends_with(".dem")
        || lower.ends_with(".qwd")
        || lower.ends_with(".dm2")
        || lower.ends_with(".mvd")
    {
        return true;
    }
    match lower.rsplit_once(".dm_") {
        Some((_, digits)) if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) => {
            true
        }
        _ => false,
    }
}

/// One library entry (`DemoLibraryEntry` in TS, owned by the host
/// seam in `app_hosts_a`).
pub use crate::app_hosts_a::DemoLibraryEntry;

/// `DemoLibrary.list`: mounts scan plus the user and native folder
/// walks, sorted by id. Delegates to
/// [`crate::app_hosts_a::DemoLibraryHost`].
pub fn list_demos<M: crate::app_hosts_a::DemoLibraryMounts>(
    root: &str,
    native_roots: &[String],
    mounts: &M,
) -> Result<Vec<DemoLibraryEntry>, String> {
    let host = crate::app_hosts_a::DemoLibraryHost::new(
        root.to_string(),
        native_roots.to_vec(),
    );
    host.list(mounts)
}

/// `DemoLibrary.read`: native roots, user root, then mounts.
pub fn read_demo<M: crate::app_hosts_a::DemoLibraryMounts>(
    root: &str,
    native_roots: &[String],
    mounts: &M,
    path: &str,
) -> Result<Option<Vec<u8>>, String> {
    let host = crate::app_hosts_a::DemoLibraryHost::new(
        root.to_string(),
        native_roots.to_vec(),
    );
    host.read(mounts, path)
}

/// `localWorldDemoCommands` current family: dialect to demo family.
pub fn demo_family_for_dialect(dialect: &str) -> &'static str {
    match dialect {
        "q1-netquake" => "q1",
        "q1-quakeworld" => "qw",
        "q3" => "q3",
        _ => "q2",
    }
}

/// `takeCompletionCommand`: the cvar holding the next demo/server name.
pub fn demo_completion_cvar(family: &str) -> &'static str {
    if family == "q2" {
        "nextserver"
    } else {
        "nextdemo"
    }
}

/// Split a demo path into directory and file name.
pub fn demo_parts(path: &str) -> (String, String) {
    match path.rfind('/') {
        Some(index) => (path[..index].to_string(), path[index + 1..].to_string()),
        None => (String::new(), path.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_scans() {
        assert_eq!(DEMO_SCANS.len(), 7);
        assert!(is_demo_path("movie.dem"));
        assert!(is_demo_path("demos/map.MVD"));
        assert!(!is_demo_path("readme.txt"));
        assert_eq!(demo_parts("demos/x.dm2"), ("demos".to_string(), "x.dm2".to_string()));
        assert_eq!(demo_parts("x.dem"), ("".to_string(), "x.dem".to_string()));
    }

    #[test]
    fn demo_family_and_completion() {
        assert_eq!(demo_family_for_dialect("q1-netquake"), "q1");
        assert_eq!(demo_family_for_dialect("q1-quakeworld"), "qw");
        assert_eq!(demo_family_for_dialect("q3"), "q3");
        assert_eq!(demo_family_for_dialect("q2-classic"), "q2");
        assert_eq!(demo_completion_cvar("q2"), "nextserver");
        assert_eq!(demo_completion_cvar("q1"), "nextdemo");
    }
}
