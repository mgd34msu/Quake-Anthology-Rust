// SPDX-License-Identifier: GPL-2.0-or-later
//! Native save layouts.
//! Port of `nativeSaveLayout`/`insideNativeSaves` from
//! `src/settings/native-saves.ts`: where a stock game keeps saves the
//! way the original does, and which format the engine can write there.
//! `NativeConfigLayout` is narrowed to the fields the save layout
//! consumes (`directory` + `fallbacks`).

use quake_contracts::content::GameFamily;
use quake_persistence::q2_slot_name::q2_save_slot_name;
use std::path::{Component, Path, PathBuf};

/// Original save format (`NativeSaveOriginal`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeSaveOriginal {
    V5,
    V6,
    Q2Folder,
    Q2Pak,
}

/// Narrow `NativeConfigLayout` view for save layout resolution.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeSaveConfig {
    pub directory: String,
    pub fallbacks: Vec<String>,
}

/// Product identity passed to the layout builders.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeSaveProduct {
    pub family: GameFamily,
    pub edition: String,
    pub content_directory: String,
}

/// How a save slot is laid out below a scanned folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeSaveArrangement {
    Files,
    Folders,
}

/// Native save layout with slot path methods.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeSaveLayout {
    pub root: String,
    pub scan: Vec<String>,
    pub depth: usize,
    pub arrangement: NativeSaveArrangement,
    pub original: Option<NativeSaveOriginal>,
    game_directory: String,
}

pub fn native_save_layout(config: &NativeSaveConfig, product: &NativeSaveProduct) -> NativeSaveLayout {
    let folders: Vec<String> = std::iter::once(config.directory.clone())
        .chain(config.fallbacks.iter().cloned())
        .collect();
    let game_directory = PathBuf::from(&product.content_directory)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let family = product.family;
    let edition = product.edition.as_str();
    if family == GameFamily::Q1 && edition != "quakeworld" {
        let original = if edition == "rerelease" {
            Some(NativeSaveOriginal::V6)
        } else {
            Some(NativeSaveOriginal::V5)
        };
        return NativeSaveLayout {
            root: config.directory.clone(),
            scan: folders,
            depth: 0,
            arrangement: NativeSaveArrangement::Files,
            original,
            game_directory,
        };
    }
    if family == GameFamily::Q2 && edition == "rerelease" {
        return NativeSaveLayout {
            root: join3(&config.directory, &game_directory, "save"),
            scan: folders.iter().map(|folder| join3(folder, &game_directory, "save")).collect(),
            depth: 0,
            arrangement: NativeSaveArrangement::Files,
            original: Some(NativeSaveOriginal::Q2Pak),
            game_directory,
        };
    }
    let save_folders: Vec<String> = folders.iter().map(|folder| join2(folder, "save")).collect();
    if family == GameFamily::Q2 {
        return NativeSaveLayout {
            root: join2(&config.directory, "save"),
            scan: save_folders,
            depth: 1,
            arrangement: NativeSaveArrangement::Folders,
            original: Some(NativeSaveOriginal::Q2Folder),
            game_directory,
        };
    }
    NativeSaveLayout {
        root: join2(&config.directory, "save"),
        scan: save_folders,
        depth: 0,
        arrangement: NativeSaveArrangement::Files,
        original: None,
        game_directory,
    }
}

fn join2(left: &str, right: &str) -> String {
    format!("{}/{}", left.trim_end_matches('/'), right)
}

fn join3(left: &str, middle: &str, right: &str) -> String {
    format!("{}/{}/{}", left.trim_end_matches('/'), middle, right)
}

fn with_extension(name: &str) -> String {
    if name.to_lowercase().ends_with(".sav") {
        name.to_string()
    } else {
        format!("{name}.sav")
    }
}

impl NativeSaveLayout {
    fn slot_paths(&self, root: &str, name: &str) -> (String, Option<String>) {
        match self.original {
            Some(NativeSaveOriginal::Q2Pak) => {
                let slot = q2_save_slot_name(name).unwrap_or_else(|_| name.to_string());
                (join2(root, &with_extension(&slot)), Some(format!("{}.pak.gz", join2(root, &slot))))
            }
            Some(NativeSaveOriginal::Q2Folder) => {
                let slot = q2_save_slot_name(name).unwrap_or_else(|_| name.to_string());
                (format!("{root}/{slot}/qts.sav"), Some(format!("{root}/{slot}/server.ssv")))
            }
            _ => {
                let file = with_extension(name);
                (join2(root, &file), Some(join2(root, &file)))
            }
        }
    }

    /// The engine-format file of a slot (`locate`).
    pub fn locate(&self, name: &str) -> String {
        self.slot_paths(&self.root, name).0
    }

    /// The original-format identifying file (`originalPath`).
    pub fn original_path(&self, name: &str) -> Option<String> {
        if self.original.is_none() {
            return None;
        }
        let (_, original) = self.slot_paths(&self.root, name);
        Some(original.unwrap_or_else(|| self.locate(name)))
    }

    /// Every file that could hold a slot, original format first.
    pub fn candidates(&self, name: &str) -> Vec<String> {
        let mut out = Vec::new();
        for folder in &self.scan {
            let (locate, original) = self.slot_paths(folder, name);
            if let Some(original) = original {
                out.push(original);
            }
            out.push(locate);
        }
        out
    }

    /// The slot a save file below `root` belongs to (`slot`).
    pub fn slot(&self, path: &str) -> Option<String> {
        let root = self.root.trim_end_matches('/');
        match self.original {
            Some(NativeSaveOriginal::Q2Folder) => {
                let location = Path::new(path);
                let parent = location.parent()?;
                if parent.parent()?.to_string_lossy().trim_end_matches('/') != root {
                    return None;
                }
                let base = location.file_name()?.to_string_lossy().into_owned();
                if base.eq_ignore_ascii_case("qts.sav") || base.eq_ignore_ascii_case("server.ssv") {
                    Some(parent.file_name()?.to_string_lossy().into_owned())
                } else {
                    None
                }
            }
            _ => {
                if Path::new(path).parent()?.to_string_lossy().trim_end_matches('/') != root {
                    return None;
                }
                let base = Path::new(path).file_name()?.to_string_lossy().into_owned();
                let lower = base.to_lowercase();
                let stripped = if matches!(self.original, Some(NativeSaveOriginal::Q2Pak))
                    && lower.ends_with(".pak.gz")
                {
                    &base[..base.len() - 7]
                } else if lower.ends_with(".sav") {
                    &base[..base.len() - 4]
                } else {
                    &base[..]
                };
                Some(stripped.to_string())
            }
        }
    }
}

/// Lexical `path.resolve` normalization (no filesystem access).
fn resolve_lexical(path: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for component in Path::new(path).components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// `insideNativeSaves`: true when `path` is inside the native save root.
pub fn inside_native_saves(layout: &NativeSaveLayout, path: &str) -> bool {
    let root = resolve_lexical(&layout.root);
    let child = resolve_lexical(path);
    child != root && child.starts_with(&root)
}

#[cfg(test)]
mod native_saves_tests {
    use super::*;

    fn config() -> NativeSaveConfig {
        NativeSaveConfig {
            directory: "/cfg".to_string(),
            fallbacks: vec!["/fb".to_string()],
        }
    }

    fn product(family: GameFamily, edition: &str) -> NativeSaveProduct {
        NativeSaveProduct {
            family,
            edition: edition.to_string(),
            content_directory: "/games/quake2".to_string(),
        }
    }

    #[test]
    fn layouts() {
        let q1 = native_save_layout(&config(), &product(GameFamily::Q1, "classic"));
        assert_eq!(q1.original, Some(NativeSaveOriginal::V5));
        assert_eq!(q1.locate("qsave1"), "/cfg/qsave1.sav");
        assert_eq!(q1.slot("/cfg/qsave1.sav").as_deref(), Some("qsave1"));
        let q2 = native_save_layout(&config(), &product(GameFamily::Q2, "classic"));
        assert_eq!(q2.original, Some(NativeSaveOriginal::Q2Folder));
        assert_eq!(q2.root, "/cfg/save");
        assert_eq!(q2.locate("slot1"), "/cfg/save/slot1/qts.sav");
        assert_eq!(q2.original_path("slot1").unwrap(), "/cfg/save/slot1/server.ssv");
        assert_eq!(q2.slot("/cfg/save/slot1/qts.sav").as_deref(), Some("slot1"));
        assert_eq!(q2.slot("/cfg/save/slot1/other.txt"), None);
        let rerelease = native_save_layout(&config(), &product(GameFamily::Q2, "rerelease"));
        assert_eq!(rerelease.original, Some(NativeSaveOriginal::Q2Pak));
        assert_eq!(rerelease.root, "/cfg/quake2/save");
        assert_eq!(rerelease.original_path("slot1").unwrap(), "/cfg/quake2/save/slot1.pak.gz");
        assert_eq!(rerelease.slot("/cfg/quake2/save/slot1.pak.gz").as_deref(), Some("slot1"));
        assert!(inside_native_saves(&q2, "/cfg/save/slot1/qts.sav"));
        assert!(!inside_native_saves(&q2, "/cfg/other"));
    }
}
