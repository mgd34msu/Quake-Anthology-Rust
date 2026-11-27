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
    Path::new(home).join(".local/share/quake-typescript/content")
}

/// Data directory for a kind (`saves` or `settings`).
///
/// Saves and settings sit beside the content root by default and inside a
/// custom `--user-content-root`.
pub fn user_data_directory(kind: &str, home: &str, user_content_root: Option<&str>) -> PathBuf {
    match user_content_root {
        None => Path::new(home)
            .join(".local/share/quake-typescript")
            .join(kind),
        Some(root) => Path::new(root).join(kind),
    }
}

/// Every family uses its catalog contentDirectory beneath the common
/// writable root (`userProductDirectory` in `content/user-data.ts`).
///
/// Delegates to [`crate::paths::path_within_root`] (the port of
/// `pathWithinRoot` in `content/mounts/paths.ts`): `content_directory`
/// is normalized and confined to `user_content_root`, and an invalid or
/// escaping directory panics with the TS `RangeError` message.
/// Catalog `content_directory` values (`q1/id1`, `q2/baseq2`, …) are
/// always valid plain relative paths, so for real inputs this returns
/// exactly `user_content_root` joined with `content_directory`.
pub fn user_product_directory(user_content_root: &str, content_directory: &str) -> PathBuf {
    crate::paths::path_within_root(user_content_root, content_directory)
        .unwrap_or_else(|message| panic!("{message}"))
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
pub fn steam_apps_directories(
    home: &str,
    steam_roots: &[&str],
    libraryfolders_vdf: Option<&str>,
) -> Vec<String> {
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

/// Default Steam roots under a home directory (`steamRootDirectories` in
/// `content/roots.ts`).
pub fn default_steam_root_directories(home: &str) -> Vec<String> {
    [
        ".local/share/Steam",
        ".steam/steam",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    ]
    .iter()
    .map(|suffix| Path::new(home).join(suffix).to_string_lossy().into_owned())
    .collect()
}

/// `nightdiveAddonDirectories`: addon roots layered below corpus and user
/// content, filtered to existing directories.
pub fn nightdive_addon_directories(
    home: &str,
    steam_roots: &[&str],
    vdf: Option<&str>,
    is_directory: &dyn Fn(&str) -> bool,
) -> Vec<NightdiveAddonRoot> {
    let mut found: Vec<NightdiveAddonRoot> = Vec::new();
    let mut add = |family: &str, root: String| {
        if is_directory(&root)
            && !found
                .iter()
                .any(|existing: &NightdiveAddonRoot| existing.root == root)
        {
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
    add(
        "q1",
        Path::new(home)
            .join("Saved Games/Nightdive Studios/Quake")
            .to_string_lossy()
            .to_string(),
    );
    add(
        "q2",
        Path::new(home)
            .join("Saved Games/Nightdive Studios/Quake II")
            .to_string_lossy()
            .to_string(),
    );
    found
}

/// Read-only Nightdive/Steam add-on roots, layered below corpus and user
/// content (`defaultAddonContentRoots` in `content/user-data.ts`).
///
/// Resolves the default Steam roots under `home`, feeds every readable
/// `steamapps/libraryfolders.vdf` to [`nightdive_addon_directories`], and
/// keeps only directories that exist.
pub fn default_addon_content_roots(home: &str) -> Vec<NightdiveAddonRoot> {
    let steam_roots = default_steam_root_directories(home);
    let mut libraryfolders_vdf = String::new();
    for root in &steam_roots {
        if let Ok(contents) =
            std::fs::read_to_string(Path::new(root).join("steamapps/libraryfolders.vdf"))
        {
            if !libraryfolders_vdf.is_empty() {
                libraryfolders_vdf.push('\n');
            }
            libraryfolders_vdf.push_str(&contents);
        }
    }
    let root_refs: Vec<&str> = steam_roots.iter().map(String::as_str).collect();
    nightdive_addon_directories(
        home,
        &root_refs,
        if libraryfolders_vdf.is_empty() {
            None
        } else {
            Some(libraryfolders_vdf.as_str())
        },
        &|path| Path::new(path).is_dir(),
    )
}
