// SPDX-License-Identifier: GPL-2.0-or-later
//! User content/data directory defaults.
//! Port of `src/content/user-data.ts` path helpers.

use std::path::{Path, PathBuf};

/// Home directory from the environment, if any.
pub fn home_directory() -> Option<String> {
    std::env::var("HOME").ok()
}

/// Default user content root: `~/.local/share/quake-typescript/content`.
pub fn default_user_content_root(home: &str) -> PathBuf {
    Path::new(home)
        .join(".local/share/quake-typescript/content")
}

/// Data directory for a kind (`saves` or `settings`).
///
/// Saves and settings sit beside the content root by default and inside a
/// custom `--user-content-root`.
pub fn user_data_directory(kind: &str, home: &str, user_content_root: Option<&str>) -> PathBuf {
    match user_content_root {
        None => Path::new(home).join(".local/share/quake-typescript").join(kind),
        Some(root) => Path::new(root).join(kind),
    }
}

/// Every family uses its catalog contentDirectory beneath the common
/// writable root.
pub fn user_product_directory(user_content_root: &str, content_directory: &str) -> PathBuf {
    Path::new(user_content_root).join(content_directory)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_content_root() {
        assert_eq!(
            default_user_content_root("/home/u"),
            PathBuf::from("/home/u/.local/share/quake-typescript/content")
        );
    }

    #[test]
    fn data_directory_beside_root_by_default() {
        assert_eq!(
            user_data_directory("saves", "/home/u", None),
            PathBuf::from("/home/u/.local/share/quake-typescript/saves")
        );
        assert_eq!(
            user_data_directory("settings", "/home/u", None),
            PathBuf::from("/home/u/.local/share/quake-typescript/settings")
        );
    }

    #[test]
    fn data_directory_inside_custom_root() {
        assert_eq!(
            user_data_directory("saves", "/home/u", Some("/data/root")),
            PathBuf::from("/data/root/saves")
        );
    }

    #[test]
    fn product_directory() {
        assert_eq!(
            user_product_directory("/data/root", "id1"),
            PathBuf::from("/data/root/id1")
        );
    }
}

// ---------------------------------------------------------------------------
// Nightdive addon roots. Port of `src/content/roots.ts`
// `nightdiveAddonDirectories` / `steamAppsDirectories` path rules.

/// A Nightdive addon content root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NightdiveAddonRoot {
    pub family: String,
    pub root: String,
}

/// Steam app directories for a home directory, given the VDF contents of a
/// Steam root (when readable).
pub fn steam_apps_directories(home: &str, steam_roots: &[&str], libraryfolders_vdf: Option<&str>) -> Vec<String> {
    let mut apps: Vec<String> = Vec::new();
    for root in steam_roots {
        let candidate = Path::new(root).join("steamapps");
        let candidate = candidate.to_string_lossy().to_string();
        if !apps.contains(&candidate) {
            apps.push(candidate);
        }
    }
    if let Some(vdf) = libraryfolders_vdf {
        for library in vdf_paths(vdf) {
            let candidate = Path::new(&library).join("steamapps");
            let candidate = candidate.to_string_lossy().to_string();
            if !apps.contains(&candidate) {
                apps.push(candidate);
            }
        }
    }
    let _ = home;
    apps
}

/// `"path" "..."` entries from a libraryfolders.vdf, backslashes normalized.
pub fn vdf_paths(vdf: &str) -> Vec<String> {
    let mut paths = Vec::new();
    let mut rest = vdf;
    while let Some(start) = rest.find("\"path\"") {
        let tail = &rest[start + 6..];
        let Some(open) = tail.find('"') else {
            break;
        };
        let quoted = &tail[open + 1..];
        let Some(end) = quoted.find('"') else {
            break;
        };
        paths.push(quoted[..end].replace("\\\\", "/"));
        rest = &quoted[end + 1..];
    }
    paths
}

/// `nightdiveAddonDirectories`: addon roots layered below corpus and user
/// content, filtered to existing directories.
pub fn nightdive_addon_directories(home: &str, steam_roots: &[&str], vdf: Option<&str>, is_directory: &dyn Fn(&str) -> bool) -> Vec<NightdiveAddonRoot> {
    let mut found: Vec<NightdiveAddonRoot> = Vec::new();
    let mut add = |family: &str, root: String| {
        if is_directory(&root) && !found.iter().any(|existing: &NightdiveAddonRoot| existing.root == root) {
            found.push(NightdiveAddonRoot {
                family: family.to_string(),
                root,
            });
        }
    };
    for apps in steam_apps_directories(home, steam_roots, vdf) {
        add("q1", Path::new(&apps).join("compatdata/2310/pfx/drive_c/users/steamuser/Saved Games/Nightdive Studios/Quake").to_string_lossy().to_string());
        add("q2", Path::new(&apps).join("compatdata/2320/pfx/drive_c/users/steamuser/Saved Games/Nightdive Studios/Quake II").to_string_lossy().to_string());
    }
    add("q1", Path::new(home).join("Saved Games/Nightdive Studios/Quake").to_string_lossy().to_string());
    add("q2", Path::new(home).join("Saved Games/Nightdive Studios/Quake II").to_string_lossy().to_string());
    found
}

#[cfg(test)]
mod addon_tests {
    use super::*;

    #[test]
    fn steam_apps_include_vdf_libraries() {
        let vdf = "\"path\"  \"/lib/a\"\n\"path\"  \"/lib/b\" and more";
        let apps = steam_apps_directories("/home/u", &["/steam"], Some(vdf));
        assert_eq!(apps, vec!["/steam/steamapps", "/lib/a/steamapps", "/lib/b/steamapps"]);
    }

    #[test]
    fn addon_roots_filter_existing() {
        let roots = nightdive_addon_directories("/home/u", &["/steam"], None, &|path| path == "/home/u/Saved Games/Nightdive Studios/Quake");
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].family, "q1");
    }

    #[test]
    fn addon_roots_dedupe() {
        let roots = nightdive_addon_directories("/home/u", &[], None, &|_| true);
        assert_eq!(roots.len(), 2);
        assert_eq!(roots[0].family, "q1");
        assert_eq!(roots[1].family, "q2");
    }
}
