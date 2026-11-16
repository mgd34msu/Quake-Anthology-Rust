// NEEDS-LIB-REGISTRATION: pub mod app_q2_native_saves_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 native-save live layer.
//! Port of `src/app/bootstrap/q2-native-saves.ts`
//! (`writeQ2NativeSave`, `clearQ2OriginalFiles`, `SIDECAR_NAME`):
//! which layout a slot uses, which files are original-format, and
//! which paths the engine sidecar and pak occupy. File bytes,
//! `Q2SaveStore` folder writes, `q2ClassicFolder` / rerelease-pak
//! encoding, and sidecar encoding stay in `quake-persistence` /
//! `native_q2_rerelease_pak`; this module owns the app facts.

use crate::scores;

/// Engine sidecar file name beside a save folder (`qts.qtsave`).
pub const SIDECAR_NAME: &str = "qts.qtsave";

/// Original save layout below a native root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2NativeLayout {
    Folder,
    Pak,
}

impl Q2NativeLayout {
    pub fn from_original(original: Option<&crate::native_saves::NativeSaveOriginal>) -> Option<Self> {
        match original {
            Some(crate::native_saves::NativeSaveOriginal::Q2Folder) => Some(Self::Folder),
            Some(crate::native_saves::NativeSaveOriginal::Q2Pak) => Some(Self::Pak),
            _ => None,
        }
    }
}

/// `SIDECAR_NAME` in TS (`qts<SIDECAR_EXTENSION>`).
pub fn sidecar_name() -> String {
    scores::sidecar_name()
}

/// Original-format file (`server.ssv` / `game.ssv` / `*.sv2`, or
/// `*.sav` except `qts.sav`); the sidecar is never original.
pub fn is_original_file(name: &str) -> bool {
    scores::original_file(name)
}

/// `{slot}.pak.gz` (`pak_name` in TS).
pub fn pak_name(slot: &str) -> String {
    scores::pak_name(slot)
}

/// `{slot}{SIDECAR_EXTENSION}` beside the pak.
pub fn pak_sidecar_name(slot: &str) -> String {
    format!("{slot}{}", scores::SIDECAR_EXTENSION)
}

/// Folder sidecar path below the slot folder.
pub fn folder_sidecar_path(root: &str, slot: &str) -> String {
    format!("{}/{}/{}", root.trim_end_matches('/'), slot, sidecar_name())
}

/// Pak path below the native root.
pub fn pak_path(root: &str, slot: &str) -> String {
    format!("{}/{}", root.trim_end_matches('/'), pak_name(slot))
}

/// Pak sidecar path below the native root.
pub fn pak_sidecar_path(root: &str, slot: &str) -> String {
    format!("{}/{}", root.trim_end_matches('/'), pak_sidecar_name(slot))
}

/// Files an engine-format save wipes from a folder slot: every
/// original file plus the sidecar (`clearQ2OriginalFiles` folder arm).
pub fn folder_clear_targets(names: &[String]) -> Vec<String> {
    names
        .iter()
        .filter(|name| is_original_file(name) || name.as_str() == sidecar_name())
        .cloned()
        .collect()
}

/// Host seam for the write arms: the caller supplies the prepared
/// classic-folder map or the rerelease-pak entries plus sidecar
/// bytes; the store/pak writers stay in persistence.
pub trait Q2NativeSaveHost {
    /// Effective spawn point recorded in the save image.
    fn initial_spawn_point(&self) -> String;
    /// Portal count for the map (rerelease level files record it).
    fn portal_count(&self, map: &str) -> Result<usize, String>;
}

/// `writeQ2NativeSave` layout decision: `false` when the image holds
/// no original state for the layout (engine game logic ran).
pub fn should_write_native_save(layout: Option<Q2NativeLayout>, has_original_state: bool) -> bool {
    layout.is_some() && has_original_state
}
