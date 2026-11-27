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

/// Lexical absolute resolution: `resolve` in `content/roots.ts` (port of
/// Node `path.resolve`), via the shared `resolve_path` in `catalog_index`.
fn resolved(path: &Path) -> PathBuf {
    PathBuf::from(crate::catalog_index::resolve_path(&path.to_string_lossy()))
}

pub fn game_family_directory(family: GameFamily) -> &'static str {
    canonical(family)
}

pub fn game_family_for_directory(name: &str) -> Option<GameFamily> {
    let lowered = name.to_lowercase();
    [GameFamily::Q1, GameFamily::Q2, GameFamily::Q3]
        .into_iter()
        .find(|&family| canonical(family) == lowered)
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
    let root = resolved(root);
    let anchor_name = anchor(family);
    if let Some(canonical_name) = child_directory(&root, canonical(family)) {
        let canonical_path = root.join(&canonical_name);
        if child_directory(&canonical_path, anchor_name).is_some() {
            return Some(canonical_path);
        }
    }
    if child_directory(&root, anchor_name).is_some() {
        return Some(root);
    }
    for child in child_directories(&root) {
        if child.to_lowercase() == canonical(family) {
            continue;
        }
        if child_directory(&root.join(&child), anchor_name).is_some() {
            return Some(resolved(&root.join(child)));
        }
    }
    None
}

pub fn game_root_in(root: &Path, family: GameFamily) -> Option<PathBuf> {
    if let Some(anchored) = anchored_game_root(root, family) {
        return Some(anchored);
    }
    let root = resolved(root);
    child_directory(&root, canonical(family)).map(|name| resolved(&root.join(name)))
}

/// `GameRoots` in `content/roots.ts`: read-only map of each family to its
/// game root (`None` when the family has no root under the search root).
/// Ordered by `Q1`, `Q2`, `Q3`, matching `FAMILIES` in `roots.ts`.
pub type GameRoots = Vec<(GameFamily, Option<PathBuf>)>;

pub fn resolve_game_roots(root: &Path) -> GameRoots {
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
    if resolved(path) == resolved(content_root) {
        return true;
    }
    [GameFamily::Q1, GameFamily::Q2, GameFamily::Q3]
        .iter()
        .any(|&family| child_directory(path, anchor(family)).is_some())
}

/// A Nightdive addon content root (`NightdiveAddonRoot` in `content/roots.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NightdiveAddonRoot {
    pub family: GameFamily,
    /// Directory whose children are add-on game directories (plus `addons.json`).
    pub root: PathBuf,
}

/// Search for a content root (`ContentRootSearch` in `content/roots.ts`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContentRootSearch {
    /// Directory of the executable (or working directory when run from source).
    pub own_directory: Option<PathBuf>,
    pub home_directory: Option<PathBuf>,
}

fn is_directory(path: &Path) -> bool {
    path.is_dir()
}

/// `steamRootDirectories` in `content/roots.ts`.
fn steam_root_directories(home: &Path) -> Vec<PathBuf> {
    let home = home.to_string_lossy().into_owned();
    crate::user_data::default_steam_root_directories(&home)
        .into_iter()
        .map(|root| resolved(&PathBuf::from(root)))
        .collect()
}

/// `steamAppsDirectories` in `content/roots.ts`: every Steam library's
/// `steamapps` directory, main roots first, then extra libraries.
fn steam_apps_directories(home: &Path) -> Vec<PathBuf> {
    let mut apps: Vec<PathBuf> = Vec::new();
    for steam_root in steam_root_directories(home) {
        let apps_dir = resolved(&steam_root.join("steamapps"));
        if !apps.contains(&apps_dir) {
            apps.push(apps_dir.clone());
        }
        if let Ok(contents) = std::fs::read_to_string(apps_dir.join("libraryfolders.vdf")) {
            for library in crate::user_data::vdf_paths(&contents) {
                let candidate = resolved(&Path::new(&library).join("steamapps"));
                if !apps.contains(&candidate) {
                    apps.push(candidate);
                }
            }
        }
    }
    apps
}

/// `steamCommonDirectories` in `content/roots.ts`: default Steam
/// `steamapps/common` directories, including extra libraries.
pub fn steam_common_directories(home: &Path) -> Vec<PathBuf> {
    steam_apps_directories(home)
        .into_iter()
        .map(|apps| resolved(&apps.join("common")))
        .filter(|path| is_directory(path))
        .collect()
}

/// `nightdiveAddonDirectories` in `content/roots.ts`: add-on roots under
/// Steam/Proton compatdata and the native profile's Saved Games.
pub fn nightdive_addon_directories(home: &Path) -> Vec<NightdiveAddonRoot> {
    let mut found: Vec<NightdiveAddonRoot> = Vec::new();
    let mut add = |family: GameFamily, root: PathBuf| {
        let root = resolved(&root);
        if is_directory(&root) && !found.iter().any(|existing| existing.root == root) {
            found.push(NightdiveAddonRoot { family, root });
        }
    };
    for apps in steam_apps_directories(home) {
        add(
            GameFamily::Q1,
            apps.join(
                "compatdata/2310/pfx/drive_c/users/steamuser/Saved Games/Nightdive Studios/Quake",
            ),
        );
        add(
            GameFamily::Q2,
            apps.join("compatdata/2320/pfx/drive_c/users/steamuser/Saved Games/Nightdive Studios/Quake II"),
        );
    }
    add(
        GameFamily::Q1,
        home.join("Saved Games/Nightdive Studios/Quake"),
    );
    add(
        GameFamily::Q2,
        home.join("Saved Games/Nightdive Studios/Quake II"),
    );
    found
}

fn search_home_directory(search: &ContentRootSearch) -> PathBuf {
    search
        .home_directory
        .clone()
        .or_else(|| crate::user_data::home_directory().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// `ownDirectory` in `content/roots.ts`: the working directory when run
/// from source (compiled hosts pass their executable directory through
/// `ContentRootSearch::own_directory`).
fn search_own_directory(search: &ContentRootSearch) -> PathBuf {
    search
        .own_directory
        .clone()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// Search order: own folder, the folder above it, then default Steam
/// libraries (`contentRootCandidates` in `content/roots.ts`).
pub fn content_root_candidates(search: &ContentRootSearch, steam_only: bool) -> Vec<PathBuf> {
    let steam = steam_common_directories(&search_home_directory(search));
    if steam_only {
        return steam;
    }
    let own = resolved(&search_own_directory(search));
    let parent = own
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| own.clone());
    let mut candidates: Vec<PathBuf> = Vec::new();
    for candidate in [own, parent].into_iter().chain(steam) {
        if !candidates.contains(&candidate) {
            candidates.push(candidate);
        }
    }
    candidates
}

/// First candidate holding a game anchor; searching stops there
/// (`resolveDefaultContentRoot` in `content/roots.ts`).
pub fn resolve_default_content_root(search: &ContentRootSearch, steam_only: bool) -> PathBuf {
    let candidates = content_root_candidates(search, steam_only);
    for candidate in &candidates {
        if has_game_anchor(candidate) {
            return candidate.clone();
        }
    }
    match candidates.into_iter().next() {
        Some(first) => first,
        None => {
            resolved(&search_home_directory(search).join(".local/share/Steam/steamapps/common"))
        }
    }
}
