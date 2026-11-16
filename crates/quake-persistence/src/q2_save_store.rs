// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake II save store filename rules + synchronous folder workflow.
//! Port of `src/persistence/q2-save-store.ts` (`Q2_CURRENT_SAVE`,
//! the `WIPED`/`COPIED` name classes, the `MAX_SAVE_FILE_BYTES`
//! bound, and the `Q2SaveStore` folder workflow). The TS workflow
//! is async (`read`/`wipe`/`write`/`copy`/`save`/`load`); the Rust
//! port is synchronous `std::fs` over the same layout, with
//! [`Q2SaveFiles`] standing in for the TS `Map<string, Uint8Array>`
//! (`Q2SaveFiles` in `q2-save-folder.ts`) and contained writes via
//! [`crate::save_policy::write_contained_native_file`].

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

/// A save folder's files by exact name (`Q2SaveFiles` in
/// `persistence/q2-save-folder.ts`).
pub type Q2SaveFiles = std::collections::BTreeMap<String, Vec<u8>>;

/// Synchronous `Q2SaveStore` (`q2-save-store.ts`): `root` is the
/// game directory's `save` folder.
#[derive(Clone, Debug)]
pub struct Q2SaveStore {
    pub root: String,
}

impl Q2SaveStore {
    pub fn new(root: String) -> Self {
        Self { root }
    }

    /// `folder(name)`: the slot folder below the store root.
    pub fn folder(&self, name: &str) -> String {
        slot_folder(&self.root, name)
    }

    /// Every regular file of a slot, by name. A missing slot has no
    /// files; an implausibly large file is refused.
    pub fn read(&self, name: &str) -> std::io::Result<Q2SaveFiles> {
        let folder = self.folder(name);
        let mut files = Q2SaveFiles::new();
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(files),
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            let metadata = entry.metadata()?;
            if !metadata.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_implausibly_large(metadata.len() as usize) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("Save file {name} is implausibly large"),
                ));
            }
            files.insert(name.clone(), std::fs::read(entry.path())?);
        }
        Ok(files)
    }

    /// `SV_WipeSavegame`.
    pub fn wipe(&self, name: &str) -> std::io::Result<()> {
        let folder = self.folder(name);
        let files = self.read(name)?;
        for file in files.keys() {
            if is_wiped_save_file(file) {
                let path = format!("{folder}/{file}");
                match std::fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(())
    }

    /// Writes a slot's files (contained native files).
    pub fn write(&self, name: &str, files: &Q2SaveFiles) -> std::io::Result<()> {
        let folder = self.folder(name);
        for (file, bytes) in files {
            crate::save_policy::write_contained_native_file(
                &self.root,
                &format!("{folder}/{file}"),
                bytes,
            )?;
        }
        Ok(())
    }

    /// `SV_CopySaveGame`: the destination is wiped, then receives
    /// the source's save files.
    pub fn copy(&self, from: &str, to: &str) -> std::io::Result<()> {
        let source = self.read(from)?;
        self.wipe(to)?;
        let carried: Q2SaveFiles = source
            .into_iter()
            .filter(|(file, _)| is_copied_save_file(file))
            .collect();
        self.write(to, &carried)
    }

    /// `save NAME`: the level and server files go to `current/`,
    /// which is then copied to the slot.
    pub fn save(&self, name: &str, files: &Q2SaveFiles) -> std::io::Result<()> {
        self.wipe(Q2_CURRENT_SAVE)?;
        self.write(Q2_CURRENT_SAVE, files)?;
        self.copy(Q2_CURRENT_SAVE, name)
    }

    /// `load NAME`: the slot is copied to `current/` and the files
    /// are read from there.
    pub fn load(&self, name: &str) -> std::io::Result<Q2SaveFiles> {
        self.copy(name, Q2_CURRENT_SAVE)?;
        self.read(Q2_CURRENT_SAVE)
    }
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
