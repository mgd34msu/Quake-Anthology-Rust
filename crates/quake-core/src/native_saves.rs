// SPDX-License-Identifier: GPL-2.0-or-later
//! Native save layouts + filesystem scanning.
//! Port of `src/settings/native-saves.ts`: `nativeSaveLayout`
//! (stock-game save locations), `slotOf`, `withExtension`,
//! `insideNativeSaves` (`candidates`), plus synchronous
//! filesystem scanning (`scanNativeSaves`) over the layout's
//! `scan` folders to `depth` levels.

/// Stock-game save layout (pure values + closures replaced by fns).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeSaveLayout {
    pub root: String,
    pub scan: Vec<String>,
    pub depth: i64,
    pub arrangement: String,
    pub original: Option<String>,
    pub locate: NativeSavePaths,
    pub original_path: NativeSavePaths,
}

/// Slot path table.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeSavePaths {
    /// `NAME.sav` beside the root.
    FilesSav,
    /// `q2SaveSlotName(NAME)` + suffix under the root.
    Q2Files(&'static str),
    /// `q2SaveSlotName(NAME)/file` under the root.
    Q2Folders(&'static str),
    /// No original-format file (Q3: engine format only).
    None,
}

impl NativeSavePaths {
    /// Evaluates the table at a given root.
    pub fn at(&self, root: &str, name: &str) -> Option<String> {
        match self {
            NativeSavePaths::FilesSav => Some(format!("{root}/{}", with_extension(name))),
            NativeSavePaths::Q2Files(suffix) => Some(format!("{root}/{}{suffix}", slot_name(name))),
            NativeSavePaths::Q2Folders(file) => Some(format!("{root}/{}/{}", slot_name(name), file)),
            NativeSavePaths::None => None,
        }
    }
}

fn join(base: &str, part: &str) -> String {
    if part.is_empty() {
        base.to_owned()
    } else {
        format!("{}/{}", base.trim_end_matches('/'), part)
    }
}

fn basename(path: &str) -> String {
    match path.rfind('/') {
        Some(index) => path[index + 1..].to_owned(),
        None => path.to_owned(),
    }
}

/// `nativeSaveLayout` in `settings/native-saves.ts`.
/// `directory`/`fallbacks` are the native config layout's folders
/// (the `NativeConfigLayout` view the save layout consumes).
pub fn native_save_layout(
    family: &str,
    edition: &str,
    content_directory: &str,
    directory: &str,
    fallbacks: &[String],
) -> NativeSaveLayout {
    let game_directory = basename(content_directory);
    let mut folders = vec![directory.to_owned()];
    folders.extend(fallbacks.iter().cloned());
    if family == "q1" && edition != "quakeworld" {
        return NativeSaveLayout {
            root: directory.to_owned(),
            scan: folders,
            depth: 0,
            arrangement: "files".to_owned(),
            original: Some(if edition == "rerelease" { "v6".to_owned() } else { "v5".to_owned() }),
            locate: NativeSavePaths::FilesSav,
            original_path: NativeSavePaths::FilesSav,
        };
    }
    if family == "q2" && edition == "rerelease" {
        let scan: Vec<String> = folders
            .iter()
            .map(|folder| join(&join(folder, &game_directory), "save"))
            .collect();
        return NativeSaveLayout {
            root: join(&join(directory, &game_directory), "save"),
            scan,
            depth: 0,
            arrangement: "files".to_owned(),
            original: Some("q2-pak".to_owned()),
            locate: NativeSavePaths::Q2Files(".sav"),
            original_path: NativeSavePaths::Q2Files(".pak.gz"),
        };
    }
    let save_folders: Vec<String> = folders.iter().map(|folder| join(folder, "save")).collect();
    if family == "q2" {
        return NativeSaveLayout {
            root: join(directory, "save"),
            scan: save_folders,
            depth: 1,
            arrangement: "folders".to_owned(),
            original: Some("q2-folder".to_owned()),
            locate: NativeSavePaths::Q2Folders("qts.sav"),
            original_path: NativeSavePaths::Q2Folders("server.ssv"),
        };
    }
    NativeSaveLayout {
        root: join(directory, "save"),
        scan: save_folders,
        depth: 0,
        arrangement: "files".to_owned(),
        original: None,
        locate: NativeSavePaths::FilesSav,
        original_path: NativeSavePaths::None,
    }
}

/// `candidates(name)` in `settings/native-saves.ts`: every file
/// that could hold a slot, original format first, across the
/// folders a stock game reads.
pub fn candidates(layout: &NativeSaveLayout, name: &str) -> Vec<String> {
    let mut out = Vec::new();
    for folder in &layout.scan {
        if let Some(original) = layout.original_path.at(folder, name) {
            out.push(original);
        }
        if let Some(locate) = layout.locate.at(folder, name) {
            out.push(locate);
        }
    }
    out
}

/// `slotOf` in `settings/native-saves.ts`: the slot a save file
/// below `root` belongs to, whichever of its files the path names.
pub fn slot_of(layout: &NativeSaveLayout, path: &str) -> Option<String> {
    if layout.arrangement == "folders" {
        // `q2-folder`: `server.ssv`/`qts.sav` directly below the root.
        let parent = path.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");
        let slot_dir = parent.rsplit_once('/').map(|(dir, _)| dir).unwrap_or(parent);
        if slot_dir != layout.root.trim_end_matches('/') {
            return None;
        }
        let base = path.rsplit_once('/').map(|(_, base)| base).unwrap_or(path);
        if base.eq_ignore_ascii_case("qts.sav") || base.eq_ignore_ascii_case("server.ssv") {
            Some(basename(parent))
        } else {
            None
        }
    } else {
        slot_of_files(layout.original.as_deref(), &layout.root, path)
    }
}

impl NativeSaveLayout {
    /// `locate` at an arbitrary scan folder.
    pub fn locate_at(&self, root: &str, name: &str) -> Option<String> {
        self.locate.at(root, name)
    }
    /// `originalPath` at an arbitrary scan folder.
    pub fn original_path_at(&self, root: &str, name: &str) -> Option<String> {
        self.original_path.at(root, name)
    }
    /// `candidates(name)`.
    pub fn candidates(&self, name: &str) -> Vec<String> {
        candidates(self, name)
    }
    /// `slot(path)`.
    pub fn slot(&self, path: &str) -> Option<String> {
        slot_of(self, path)
    }
}

/// Filesystem scanning (`scanNativeSaves`): files below each
/// `scan` folder to `depth` levels whose [`slot_of`] is non-null.
/// Missing folders scan as empty; results are sorted.
pub fn scan_native_saves(layout: &NativeSaveLayout) -> Vec<String> {
    let mut out = Vec::new();
    for folder in &layout.scan {
        scan_folder(layout, folder, layout.depth, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

fn scan_folder(layout: &NativeSaveLayout, folder: &str, depth: i64, out: &mut Vec<String>) {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 0 {
                let name = path.to_string_lossy().into_owned();
                scan_folder(layout, &name, depth - 1, out);
            }
            continue;
        }
        if !path.is_file() {
            continue;
        }
        let text = path.to_string_lossy().into_owned();
        if slot_of(layout, &text).is_some() {
            out.push(text);
        }
    }
}

/// Q2 slot name normalization.
fn slot_name(name: &str) -> String {
    let slot = name.replace(".sav", "");
    slot.replace(".SAV", "")
}

/// `withExtension`: append `.sav` when missing.
pub fn with_extension(name: &str) -> String {
    if name.to_lowercase().ends_with(".sav") {
        name.to_string()
    } else {
        format!("{name}.sav")
    }
}

/// `slotOf` for files arrangements.
pub fn slot_of_files(original: Option<&str>, root: &str, path: &str) -> Option<String> {
    let directory = path.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");
    if directory != root {
        return None;
    }
    let base = path.rsplit_once('/').map(|(_, base)| base).unwrap_or(path);
    if original == Some("q2-pak") {
        for suffix in [".pak.gz", ".sav"] {
            let lower = base.to_lowercase();
            if lower.ends_with(suffix) {
                return Some(base[..base.len() - suffix.len()].to_string());
            }
        }
        Some(base.to_string())
    } else {
        let lower = base.to_lowercase();
        if lower.ends_with(".sav") {
            Some(base[..base.len() - 4].to_string())
        } else {
            Some(base.to_string())
        }
    }
}

/// `insideNativeSaves`.
pub fn inside_native_saves(root: &str, path: &str) -> bool {
    let root = root.trim_matches('/');
    let path = path.trim_start_matches('/');
    !path.is_empty() && path != root && path.starts_with(root) && !path.contains("/../")
}

#[cfg(test)]
mod native_saves_tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(with_extension("slot1"), "slot1.sav");
        assert_eq!(with_extension("slot1.SAV"), "slot1.SAV");
        assert_eq!(NativeSavePaths::FilesSav.at("/q1", "slot1").as_deref(), Some("/q1/slot1.sav"));
        assert_eq!(
            NativeSavePaths::Q2Folders("server.ssv").at("/save", "slot1").as_deref(),
            Some("/save/slot1/server.ssv")
        );
    }

    #[test]
    fn slots() {
        assert_eq!(slot_of_files(Some("v5"), "/q1", "/q1/slot1.sav"), Some("slot1".to_string()));
        assert_eq!(slot_of_files(Some("q2-pak"), "/save", "/save/slot1.pak.gz"), Some("slot1".to_string()));
        assert_eq!(slot_of_files(Some("v5"), "/q1", "/other/slot1.sav"), None);
        assert!(inside_native_saves("/save", "/save/slot1/qts.sav"));
        assert!(!inside_native_saves("/save", "/elsewhere/slot1.sav"));
    }
}
