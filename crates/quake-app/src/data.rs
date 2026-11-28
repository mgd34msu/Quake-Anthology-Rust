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
