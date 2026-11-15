// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake II save store filename rules.
//! Port of the pure half of `src/persistence/q2-save-store.ts`
//! (`Q2_CURRENT_SAVE`, the `WIPED`/`COPIED` name classes, and the
//! `MAX_SAVE_FILE_BYTES` bound). The async folder workflow
//! (`Q2SaveStore`) is host IO and lands with the app shell.

/// The working folder the game module writes level files into.
pub const Q2_CURRENT_SAVE: &str = "current";

/// A bound on one save file; a retail Quake II level file is a few MB.
pub const MAX_SAVE_FILE_BYTES: usize = 256 * 1024 * 1024;

/// The files `SV_WipeSavegame` removes: `server.ssv`, `game.ssv`,
/// every `*.sav` and every `*.sv2` (case-insensitive).
pub fn is_wiped_save_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == "server.ssv"
        || lower == "game.ssv"
        || lower.ends_with(".sav")
        || lower.ends_with(".sv2")
}

/// The files `SV_CopySaveGame` carries: `server.ssv`, `game.ssv`,
/// and each `*.sav` with its `*.sv2` (case-insensitive).
pub fn is_copied_save_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == "server.ssv"
        || lower == "game.ssv"
        || (lower.ends_with(".sav") && lower.len() > 4)
        || (lower.ends_with(".sv2") && lower.len() > 4)
}

/// A slot folder below the store root (`save/<name>`).
pub fn slot_folder(root: &str, name: &str) -> String {
    format!("{}/{}", root.trim_end_matches('/'), name)
}

/// The subset of a slot's files that survive a wipe.
pub fn wiped_subset(names: &[String]) -> Vec<String> {
    names
        .iter()
        .filter(|name| is_wiped_save_file(name))
        .cloned()
        .collect()
}

/// The subset of a slot's files carried by a copy.
pub fn copied_subset(names: &[String]) -> Vec<String> {
    names
        .iter()
        .filter(|name| is_copied_save_file(name))
        .cloned()
        .collect()
}

/// A save file is implausibly large when it exceeds the bound.
pub fn is_implausibly_large(bytes: usize) -> bool {
    bytes > MAX_SAVE_FILE_BYTES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_save_names() {
        assert!(is_wiped_save_file("server.ssv"));
        assert!(is_wiped_save_file("game.ssv"));
        assert!(is_wiped_save_file("level.sav"));
        assert!(is_wiped_save_file("level.sv2"));
        assert!(is_wiped_save_file("LEVEL.SAV"));
        assert!(!is_wiped_save_file("config.cfg"));
        assert!(!is_wiped_save_file("savegame.savx"));
        assert!(is_copied_save_file("server.ssv"));
        assert!(is_copied_save_file("game.ssv"));
        assert!(is_copied_save_file("level.sav"));
        assert!(is_copied_save_file("level.sv2"));
        assert!(!is_copied_save_file(".sav"));
        assert!(!is_copied_save_file(".sv2"));
        assert!(!is_copied_save_file("config.cfg"));
    }

    #[test]
    fn plans_slot_folders() {
        assert_eq!(slot_folder("save", "slot1"), "save/slot1");
        assert_eq!(slot_folder("save/", "slot1"), "save/slot1");
        let names = vec![
            "server.ssv".to_string(),
            "config.cfg".to_string(),
            "level.sav".to_string(),
            "notes.txt".to_string(),
        ];
        assert_eq!(
            wiped_subset(&names),
            vec!["server.ssv".to_string(), "level.sav".to_string()]
        );
        assert_eq!(
            copied_subset(&names),
            vec!["server.ssv".to_string(), "level.sav".to_string()]
        );
        assert!(!is_implausibly_large(MAX_SAVE_FILE_BYTES));
        assert!(is_implausibly_large(MAX_SAVE_FILE_BYTES + 1));
        assert_eq!(Q2_CURRENT_SAVE, "current");
    }
}
