// NEEDS-LIB-REGISTRATION: pub mod app_q2_native_saves_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 native-save live layer.
//! Port of `src/app/bootstrap/q2-native-saves.ts`
//! (`Q2NativeSaveRequest`, `writeQ2NativeSave`,
//! `clearQ2OriginalFiles`, `SIDECAR_NAME`): which layout a slot
//! uses, which files are original-format, which paths the engine
//! sidecar and pak occupy, and the live write/clear of the
//! original-format save beside the engine image. File bytes,
//! `Q2SaveStore` folder writes, `q2ClassicFolder` / rerelease-pak
//! encoding, and sidecar encoding stay in `quake-persistence` /
//! `native_q2_rerelease_pak`; this module owns the app facts and
//! the `std::fs` sequencing. The TS functions are `async` over
//! `node:fs/promises`; the port is synchronous, with
//! `rm(..., { force: true })` as a missing-file-tolerant remove
//! and the request `now: Date` reduced to the classic-folder
//! clock plus Unix seconds (see [`Q2NativeSaveRequest`]).

use quake_persistence::kex_q2_save::pack_kex_q2_save_archive;
use quake_persistence::q2_save_folder::{
    q2_classic_folder, q2_files_digest, Q2ClassicFolderClock, Q2ClassicFolderContext,
};
use quake_persistence::q2_save_store::{Q2SaveFiles, Q2SaveStore};
use quake_persistence::q2_slot_name::q2_map_command;
use quake_persistence::save_image::SaveImage;
use quake_persistence::save_policy::write_contained_native_file;
use quake_persistence::save_sidecar::encode_save_sidecar;
use quake_persistence::save_value::SaveFormatError;
use quake_persistence::simulation_save::{
    native_q2_original_save, native_q2_rerelease_save, saved_simulation_settings,
};

use crate::native_q2_rerelease_pak::q2_rerelease_pak_entries;
use crate::native_saves::NativeSaveLayout;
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
    pub fn from_original(
        original: Option<&crate::native_saves::NativeSaveOriginal>,
    ) -> Option<Self> {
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

/// Engine-format file of a folder slot (`{slot}/qts.sav`), removed
/// after a folder write takes the slot.
pub fn folder_engine_path(root: &str, slot: &str) -> String {
    format!("{}/{}/qts.sav", root.trim_end_matches('/'), slot)
}

/// Engine-format file of a pak slot (`{slot}.sav` below the
/// root), removed after a pak write takes the slot.
pub fn pak_engine_path(root: &str, slot: &str) -> String {
    format!("{}/{slot}.sav", root.trim_end_matches('/'))
}

/// Paths an engine-format save wipes from a pak slot: the pak
/// plus its sidecar (`clearQ2OriginalFiles` pak arm).
pub fn pak_clear_targets(root: &str, slot: &str) -> Vec<String> {
    vec![pak_path(root, slot), pak_sidecar_path(root, slot)]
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

/// Host facts beside a save image. The live write below derives
/// the spawn point from the image itself
/// (`savedSimulationSettings` in TS) and takes the portal count
/// on [`Q2NativeSaveRequest`]; this trait bundles the same two
/// facts for hosts that hold them together.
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

/// `Q2NativeSaveRequest` in TS. The single `now: Date` is reduced
/// to the two facts the encoders read from it: `clock` (local
/// hour/minute/month/day for the classic save comment) and
/// `now_seconds` (`Math.floor(now.getTime() / 1000)` for the
/// rerelease server timestamp); both reduce the same instant.
/// `portal_count` is the TS `portalCount(map)` method, synchronous
/// here as in [`crate::native_q2_rerelease_pak`].
pub struct Q2NativeSaveRequest<'a> {
    pub native: &'a NativeSaveLayout,
    pub slot: &'a str,
    pub image: &'a SaveImage,
    pub clock: Q2ClassicFolderClock,
    pub now_seconds: i64,
    /// The area portal count of a map; the rerelease level file
    /// records it and the engine checks it on load.
    pub portal_count: &'a dyn Fn(&str) -> Result<usize, SaveFormatError>,
}

/// `rm(path, { force: true })`: a missing file is already clear;
/// any other failure is reported.
fn remove_force(path: &str) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// `writeQ2NativeSave`: write the original-format save for the
/// image's native game module — a `save/SLOT/` folder through
/// id's `current` workflow, or the rerelease's `SLOT.pak.gz` —
/// with the engine sidecar beside it. Returns `false` when the
/// layout is not a Q2 original layout or the image holds no
/// original state to write, which is the case when the engine's
/// own game logic ran the game. Schema/execution mismatches in
/// the image, encoding failures, and write failures are errors,
/// as the TS throws.
pub fn write_q2_native_save(request: &Q2NativeSaveRequest) -> Result<bool, String> {
    let native = request.native;
    let slot = request.slot;
    let image = request.image;
    match Q2NativeLayout::from_original(native.original.as_ref()) {
        Some(Q2NativeLayout::Folder) => {
            let Some(original) = native_q2_original_save(image, None)? else {
                return Ok(false);
            };
            let spawn_point = saved_simulation_settings(image)?.initial_spawn_point;
            let map_command = q2_map_command(&original.map, &spawn_point)?;
            let files = q2_classic_folder(
                &original,
                &Q2ClassicFolderContext {
                    map_command,
                    clock: request.clock,
                },
            )
            .map_err(|error| error.to_string())?;
            let store = Q2SaveStore::new(native.root.clone());
            let store_files: Q2SaveFiles = files.iter().cloned().collect();
            store
                .save(slot, &store_files)
                .map_err(|error| error.to_string())?;
            remove_force(&format!("{}/qts.sav", store.folder(slot)))?;
            // TS digests the `Map` `q2ClassicFolder` returns (exact-name
            // last-wins); digest the same deduped set `store.save`
            // wrote (`store_files`), not the raw `Vec`.
            let digest_files: Vec<(String, Vec<u8>)> = store_files
                .iter()
                .map(|(name, bytes)| (name.clone(), bytes.clone()))
                .collect();
            let sidecar = encode_save_sidecar(&q2_files_digest(&digest_files), image);
            write_contained_native_file(
                &native.root,
                &folder_sidecar_path(&native.root, slot),
                &sidecar,
            )
            .map_err(|error| error.to_string())?;
            Ok(true)
        }
        Some(Q2NativeLayout::Pak) => {
            let Some(original) = native_q2_rerelease_save(image, None)? else {
                return Ok(false);
            };
            let spawn_point = saved_simulation_settings(image)?.initial_spawn_point;
            let entries = q2_rerelease_pak_entries(
                &original,
                &spawn_point,
                request.now_seconds,
                request.portal_count,
            )
            .map_err(|error| error.to_string())?;
            let packed = pack_kex_q2_save_archive(&entries).map_err(|error| error.to_string())?;
            write_contained_native_file(&native.root, &pak_path(&native.root, slot), &packed)
                .map_err(|error| error.to_string())?;
            let sidecar = encode_save_sidecar(&q2_files_digest(&entries), image);
            write_contained_native_file(
                &native.root,
                &pak_sidecar_path(&native.root, slot),
                &sidecar,
            )
            .map_err(|error| error.to_string())?;
            remove_force(&pak_engine_path(&native.root, slot))?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// `clearQ2OriginalFiles`: after an engine-format save takes a
/// slot, remove the original files that were there so they are
/// not loaded in its place. A folder slot loses every original
/// file plus the sidecar; a pak slot loses the pak plus its
/// sidecar. Other layouts hold no Q2 original files and are
/// left alone. Missing files are already clear (`force`).
pub fn clear_q2_original_files(native: &NativeSaveLayout, slot: &str) -> Result<(), String> {
    match Q2NativeLayout::from_original(native.original.as_ref()) {
        Some(Q2NativeLayout::Folder) => {
            let store = Q2SaveStore::new(native.root.clone());
            let folder = store.folder(slot);
            let names: Vec<String> = store
                .read(slot)
                .map_err(|error| error.to_string())?
                .keys()
                .cloned()
                .collect();
            for name in &names {
                if is_original_file(name) {
                    remove_force(&format!("{folder}/{name}"))?;
                }
            }
            remove_force(&format!("{folder}/{SIDECAR_NAME}"))?;
            Ok(())
        }
        Some(Q2NativeLayout::Pak) => {
            for path in pak_clear_targets(&native.root, slot) {
                remove_force(&path)?;
            }
            Ok(())
        }
        None => Ok(()),
    }
}
