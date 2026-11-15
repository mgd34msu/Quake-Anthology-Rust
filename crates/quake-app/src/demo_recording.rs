// SPDX-License-Identifier: GPL-2.0-or-later
//! Demo recording paths.
//! Port of `src/app/bootstrap/demo-recording.ts` (`recordingPath`).

use quake_content::paths::normalize_resource_path;

/// A demo recording identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DemoRecordingIdentity {
    pub kind: &'static str,
}

/// Extension for a recording identity kind.
pub fn recording_extension(kind: &str) -> &'static str {
    match kind {
        "mvd" => ".mvd",
        "q1" => ".dem",
        "qw" => ".qwd",
        "q2" | "q2-server" => ".dm2",
        _ => ".dm_68",
    }
}

/// Whether the kind records under `demos/`.
pub fn recording_needs_demos_prefix(kind: &str) -> bool {
    matches!(kind, "mvd" | "q2-server" | "q2" | "q3")
}

/// `recordingPath`: the recording file path for a name and identity.
pub fn recording_path(root: &str, name: &str, identity: &DemoRecordingIdentity) -> Result<String, String> {
    let normalized = normalize_resource_path(name)?;
    let extension = recording_extension(identity.kind);
    let filename = if normalized.to_lowercase().ends_with(extension) {
        normalized
    } else {
        format!("{normalized}{extension}")
    };
    let prefix = if recording_needs_demos_prefix(identity.kind) && !filename.to_lowercase().starts_with("demos/") {
        "demos"
    } else {
        ""
    };
    Ok(if prefix.is_empty() {
        join_path(root, &filename)
    } else {
        join_path(&join_path(root, prefix), &filename)
    })
}

fn join_path(root: &str, name: &str) -> String {
    if root.is_empty() {
        name.to_string()
    } else if root.ends_with('/') {
        format!("{root}{name}")
    } else {
        format!("{root}/{name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(kind: &'static str) -> DemoRecordingIdentity {
        DemoRecordingIdentity { kind }
    }

    #[test]
    fn extensions_by_kind() {
        assert_eq!(recording_extension("mvd"), ".mvd");
        assert_eq!(recording_extension("q1"), ".dem");
        assert_eq!(recording_extension("qw"), ".qwd");
        assert_eq!(recording_extension("q2"), ".dm2");
        assert_eq!(recording_extension("q2-server"), ".dm2");
        assert_eq!(recording_extension("q3"), ".dm_68");
    }

    #[test]
    fn appends_extension_and_prefix() {
        assert_eq!(recording_path("/root", "mymatch", &identity("q3")).unwrap(), "/root/demos/mymatch.dm_68");
        assert_eq!(recording_path("/root", "mymatch.dm2", &identity("q2")).unwrap(), "/root/demos/mymatch.dm2");
        assert_eq!(recording_path("/root", "demos/mymatch.mvd", &identity("mvd")).unwrap(), "/root/demos/mymatch.mvd");
        assert_eq!(recording_path("/root", "mymatch", &identity("q1")).unwrap(), "/root/mymatch.dem");
        assert_eq!(recording_path("/root", "mymatch", &identity("qw")).unwrap(), "/root/mymatch.qwd");
    }

    #[test]
    fn extension_match_is_case_insensitive() {
        assert_eq!(recording_path("/root", "match.DM_68", &identity("q3")).unwrap(), "/root/demos/match.DM_68");
    }

    #[test]
    fn rejects_escaping_names() {
        assert!(recording_path("/root", "../evil", &identity("q3")).is_err());
    }
}
