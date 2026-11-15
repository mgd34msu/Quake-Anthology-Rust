// SPDX-License-Identifier: GPL-2.0-or-later
//! Game-root discovery. Port of `src/content/roots.ts`.

use std::path::{Path, PathBuf};

use quake_contracts::content::GameFamily;

fn anchor(family: GameFamily) -> &'static str {
    match family {
        GameFamily::Q1 => "id1",
        GameFamily::Q2 => "baseq2",
        GameFamily::Q3 => "baseq3",
    }
}

fn canonical(family: GameFamily) -> &'static str {
    match family {
        GameFamily::Q1 => "q1",
        GameFamily::Q2 => "q2",
        GameFamily::Q3 => "q3a",
    }
}

pub fn game_family_directory(family: GameFamily) -> &'static str {
    canonical(family)
}

pub fn game_family_for_directory(name: &str) -> Option<GameFamily> {
    let lowered = name.to_lowercase();
    for family in [GameFamily::Q1, GameFamily::Q2, GameFamily::Q3] {
        if canonical(family) == lowered {
            return Some(family);
        }
    }
    None
}

/// Path below the family segment of a canonical content path.
pub fn game_relative_path(canonical_path: &str, family: GameFamily) -> String {
    let parts: Vec<&str> = canonical_path.split('/').collect();
    if parts
        .first()
        .is_some_and(|p| p.to_lowercase() == canonical(family))
    {
        parts[1..].join("/")
    } else {
        canonical_path.to_string()
    }
}

fn child_directories(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = match std::fs::read_dir(directory) {
        Ok(entries) => entries
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_type().map(|t| t.is_dir()).unwrap_or(false) || {
                    e.path()
                        .symlink_metadata()
                        .map(|m| m.file_type().is_symlink())
                        .unwrap_or(false)
                        && e.path().is_dir()
                }
            })
            .filter_map(|e| e.file_name().into_string().ok())
            .collect(),
        Err(_) => Vec::new(),
    };
    names.sort_by(|a, b| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b))
    });
    names
}

fn child_directory(directory: &Path, lowered_name: &str) -> Option<String> {
    let matches: Vec<String> = child_directories(directory)
        .into_iter()
        .filter(|n| n.to_lowercase() == lowered_name)
        .collect();
    matches
        .iter()
        .find(|n| *n == lowered_name)
        .cloned()
        .or_else(|| matches.first().cloned())
}

fn anchored_game_root(root: &Path, family: GameFamily) -> Option<PathBuf> {
    let anchor_name = anchor(family);
    if let Some(canonical_name) = child_directory(root, canonical(family)) {
        let canonical_path = root.join(&canonical_name);
        if child_directory(&canonical_path, anchor_name).is_some() {
            return Some(canonical_path);
        }
    }
    if child_directory(root, anchor_name).is_some() {
        return Some(root.to_path_buf());
    }
    for child in child_directories(root) {
        if child.to_lowercase() == canonical(family) {
            continue;
        }
        if child_directory(&root.join(&child), anchor_name).is_some() {
            return Some(root.join(child));
        }
    }
    None
}

pub fn game_root_in(root: &Path, family: GameFamily) -> Option<PathBuf> {
    if let Some(anchored) = anchored_game_root(root, family) {
        return Some(anchored);
    }
    child_directory(root, canonical(family)).map(|name| root.join(name))
}

pub fn resolve_game_roots(root: &Path) -> Vec<(GameFamily, Option<PathBuf>)> {
    [GameFamily::Q1, GameFamily::Q2, GameFamily::Q3]
        .into_iter()
        .map(|family| (family, game_root_in(root, family)))
        .collect()
}

pub fn has_game_anchor(root: &Path) -> bool {
    [GameFamily::Q1, GameFamily::Q2, GameFamily::Q3]
        .iter()
        .any(|&family| anchored_game_root(root, family).is_some())
}

pub fn is_install_root(path: &Path, content_root: &Path) -> bool {
    if path == content_root {
        return true;
    }
    [GameFamily::Q1, GameFamily::Q2, GameFamily::Q3]
        .iter()
        .any(|&family| child_directory(path, anchor(family)).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn family_directories() {
        assert_eq!(game_family_directory(GameFamily::Q1), "q1");
        assert_eq!(game_family_for_directory("Q3A"), Some(GameFamily::Q3));
        assert_eq!(
            game_relative_path("q1/id1/pak0.pak", GameFamily::Q1),
            "id1/pak0.pak"
        );
    }
}
