// SPDX-License-Identifier: GPL-2.0-or-later
//! App data kernels. Pure core of
//! `src/content/roots.ts`, `user-data.ts`, `held-weapon.ts`.

/// Install anchors by family.
pub const ANCHORS: [(&str, &str); 3] = [("q1", "id1"), ("q2", "baseq2"), ("q3", "baseq3")];
/// Canonical content directories.
pub const CANONICAL: [(&str, &str); 3] = [("q1", "q1"), ("q2", "q2"), ("q3", "q3a")];
/// Held weapon version.
pub const HELD_VERSION: i32 = 1;
/// Default user content suffix.
pub const USER_CONTENT_SUFFIX: &str = ".local/share/quake-typescript/content";

/// Canonical directory for a family.
pub fn canonical_dir(family: &str) -> Option<&'static str> {
    CANONICAL
        .iter()
        .find(|entry| entry.0 == family)
        .map(|entry| entry.1)
}
/// Anchor for a family.
pub fn anchor_dir(family: &str) -> Option<&'static str> {
    ANCHORS
        .iter()
        .find(|entry| entry.0 == family)
        .map(|entry| entry.1)
}
/// Family for a directory name (case-insensitive).
pub fn family_for_dir(name: &str) -> Option<&'static str> {
    let lowered = name.to_lowercase();
    CANONICAL
        .iter()
        .find(|entry| entry.1 == lowered)
        .map(|entry| entry.0)
}
/// Game-relative path: strip canonical first segment.
pub fn game_relative(canonical_path: &str, family: &str) -> String {
    let canonical = canonical_dir(family).unwrap_or("");
    let parts: Vec<&str> = canonical_path.split('/').collect();
    if parts
        .first()
        .map(|part| part.to_lowercase() == canonical)
        .unwrap_or(false)
    {
        parts[1..].join("/")
    } else {
        canonical_path.to_string()
    }
}
/// Held declaration kinds.
pub fn held_kind_valid(kind: &str) -> bool {
    kind == "none" || kind == "model"
}
/// Held subset valid: non-empty digests + vertices, vertices distinct.
pub fn held_subset_valid(digests: usize, vertices: &[i32]) -> bool {
    digests > 0 && !vertices.is_empty() && {
        let mut seen = vertices.to_vec();
        seen.sort_unstable();
        seen.dedup();
        seen.len() == vertices.len()
    }
}
/// User content relative suffix.
pub fn user_suffix(kind: &str) -> String {
    format!(".local/share/quake-typescript/{kind}")
}

#[cfg(test)]
mod data_tests {
    use super::*;

    #[test]
    fn roots() {
        assert_eq!(canonical_dir("q3"), Some("q3a"));
        assert_eq!(anchor_dir("q1"), Some("id1"));
        assert_eq!(anchor_dir("q2"), Some("baseq2"));
        assert_eq!(family_for_dir("Q2"), Some("q2"));
        assert_eq!(family_for_dir("q3a"), Some("q3"));
        assert_eq!(family_for_dir("x"), None);
        assert_eq!(game_relative("q1/id1/pak0.pak", "q1"), "id1/pak0.pak");
        assert_eq!(game_relative("id1/pak0.pak", "q1"), "id1/pak0.pak");
    }

    #[test]
    fn held() {
        assert_eq!(HELD_VERSION, 1);
        assert!(held_kind_valid("none"));
        assert!(held_kind_valid("model"));
        assert!(!held_kind_valid("x"));
        assert!(held_subset_valid(1, &[1, 2, 3]));
        assert!(!held_subset_valid(0, &[1]));
        assert!(!held_subset_valid(1, &[]));
        assert!(!held_subset_valid(1, &[1, 1]));
        assert_eq!(user_suffix("saves"), ".local/share/quake-typescript/saves");
        assert_eq!(USER_CONTENT_SUFFIX, ".local/share/quake-typescript/content");
    }
}
