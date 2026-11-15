// SPDX-License-Identifier: GPL-2.0-or-later
//! Native save layouts.
//! Pure core of `src/settings/native-saves.ts`: where stock games
//! keep saves, how a slot is laid out below a folder, and the
//! containment test. Filesystem scanning stays host-side.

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
}

impl NativeSavePaths {
    /// Evaluates the table at a given root.
    pub fn at(&self, root: &str, name: &str) -> Option<String> {
        match self {
            NativeSavePaths::FilesSav => Some(format!("{root}/{}", with_extension(name))),
            NativeSavePaths::Q2Files(suffix) => Some(format!("{root}/{}{suffix}", slot_name(name))),
            NativeSavePaths::Q2Folders(file) => Some(format!("{root}/{}/{}", slot_name(name), file)),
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
