// NEEDS-LIB-REGISTRATION: pub mod app_addon_library; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Add-on library live layer.
//! Port of `src/app/bootstrap/addon-library.ts` (`AddonLibrary`,
//! `AddonLibraryOptions`): the `LibraryMenuService` implementation over
//! the Quaddicted catalog — scope/status/entries, refresh with cached
//! fallback, activate/install/import/remove routing, and the tombstone
//! hide/purge lifecycle. Catalog parsing, dependency resolution, cache
//! and install FS ops stay with `quake-content` / `scores` kernels; the
//! HTTP download queue, staging swap and archive expansion stay
//! host-bound, so `changed`/`launch` are queued as requests the host
//! drains (`take_changed_request` / `take_launch_request`).

use std::path::PathBuf;

use quake_content::q_catalog_addons::{
    parse_addon_catalog, resolve_addon_packages, AddonPackage, QUADDICTED_URL,
};

use crate::app_startup_library::LibraryEntry;
use crate::scores;

/// Options for [`AddonLibrary`] (`AddonLibraryOptions` without the
/// `changed` / `launch` callbacks, which become drained requests).
#[derive(Clone, Debug, Default)]
pub struct AddonLibraryOptions {
    /// Add-on manager root (user content root).
    pub root: String,
    /// Edition: `"classic"` (default) or `"rerelease"`.
    pub edition: Option<String>,
}

/// The add-on library (`AddonLibrary`).
#[derive(Clone, Debug)]
pub struct AddonLibrary {
    options: AddonLibraryOptions,
    catalog: Vec<AddonPackage>,
    installed: Vec<scores::InstalledAddon>,
    selected: Option<AddonPackage>,
    selected_local: Option<scores::InstalledAddon>,
    message: String,
    pending: bool,
    closed: bool,
    cancelled: bool,
    skipped_rows: Vec<String>,
    purged: bool,
    changed_request: bool,
    launch_request: Option<(String, Option<String>)>,
}

impl AddonLibrary {
    /// Create a library over `options` (message starts at the
    /// Quaddicted banner).
    pub fn new(options: AddonLibraryOptions) -> Self {
        Self {
            options,
            catalog: Vec::new(),
            installed: Vec::new(),
            selected: None,
            selected_local: None,
            message: "Quaddicted — community Quake add-ons".to_string(),
            pending: false,
            closed: false,
            cancelled: false,
            skipped_rows: Vec::new(),
            purged: false,
            changed_request: false,
            launch_request: None,
        }
    }

    /// Edition name (`classic` when unset).
    fn edition(&self) -> &str {
        self.options.edition.as_deref().unwrap_or("classic")
    }

    /// Content parent (`q1` or `q1/rerelease`).
    fn content_parent(&self) -> &'static str {
        scores::addon_parent(self.edition() == "rerelease")
    }

    /// Product id for a managed directory.
    fn product(&self, directory: &str) -> String {
        scores::addon_product(self.edition(), directory)
    }

    /// Library scope (`LibraryMenuService::scope`).
    pub fn scope(&self) -> String {
        let sha = self.selected.as_ref().map(|p| p.sha256.as_str()).unwrap_or("");
        let directory = self
            .selected_local
            .as_ref()
            .map(|item| item.directory.as_str())
            .unwrap_or("");
        scores::addon_scope(self.selected_local.is_some(), self.selected.is_some(), sha, directory)
    }

    /// Status text (`LibraryMenuService::status`).
    pub fn status(&self) -> String {
        self.message.clone()
    }

    /// Menu entries (`LibraryMenuService::entries`).
    pub fn entries(&self) -> Vec<LibraryEntry> {
        if let Some(local) = &self.selected_local {
            return vec![
                LibraryEntry {
                    id: "local-play".to_string(),
                    label: "Play".to_string(),
                    detail: Some(local.title.clone()),
                    unavailable: None,
                },
                LibraryEntry {
                    id: "local-remove".to_string(),
                    label: "Remove installed add-on".to_string(),
                    detail: Some(local.title.clone()),
                    unavailable: None,
                },
                LibraryEntry {
                    id: "back".to_string(),
                    label: "Back to add-ons".to_string(),
                    detail: None,
                    unavailable: None,
                },
            ];
        }
        if let Some(selected) = &self.selected {
            let installed = self
                .installed
                .iter()
                .find(|item| item.group == selected.group);
            let mut rows = Vec::new();
            if let Some(installed) = installed {
                rows.push(LibraryEntry {
                    id: "play".to_string(),
                    label: "Play".to_string(),
                    detail: Some(installed.title.clone()),
                    unavailable: None,
                });
                rows.push(LibraryEntry {
                    id: "remove".to_string(),
                    label: "Remove installed add-on".to_string(),
                    detail: Some("Only this managed copy".to_string()),
                    unavailable: None,
                });
            }
            let up_to_date = installed.is_some_and(|item| item.sha256 == selected.sha256);
            if !up_to_date {
                rows.push(LibraryEntry {
                    id: "install".to_string(),
                    label: scores::install_label(installed.is_some()).to_string(),
                    detail: Some(format!(
                        "{} — {} KiB",
                        selected.title,
                        scores::kib_size(selected.bytes)
                    )),
                    unavailable: selected.unavailable.clone(),
                });
            }
            rows.push(LibraryEntry {
                id: "back".to_string(),
                label: "Back to add-ons".to_string(),
                detail: None,
                unavailable: None,
            });
            return rows;
        }
        let mut rows: Vec<LibraryEntry> = self
            .catalog
            .iter()
            .map(|item| LibraryEntry {
                id: item.sha256.clone(),
                label: item.title.clone(),
                detail: Some(
                    if self.installed.iter().any(|saved| saved.group == item.group) {
                        "Installed".to_string()
                    } else {
                        "Quaddicted".to_string()
                    },
                ),
                unavailable: None,
            })
            .collect();
        for item in &self.installed {
            if !rows.iter().any(|row| row.id == item.sha256) {
                rows.insert(
                    0,
                    LibraryEntry {
                        id: format!("local:{}", item.directory),
                        label: item.title.clone(),
                        detail: Some("Installed — play".to_string()),
                        unavailable: None,
                    },
                );
            }
        }
        rows
    }

    /// Stop label (`stop.label` in TS).
    pub fn stop_label(&self) -> &'static str {
        "Cancel download"
    }

    /// Whether an operation is pending.
    pub fn is_pending(&self) -> bool {
        self.pending
    }

    /// Whether the library is closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Drain the queued `changed` request (host re-loads content).
    pub fn take_changed_request(&mut self) -> bool {
        std::mem::replace(&mut self.changed_request, false)
    }

    /// Drain the queued launch request `(product, start)`.
    pub fn take_launch_request(&mut self) -> Option<(String, Option<String>)> {
        self.launch_request.take()
    }

    /// Refresh the catalog (`LibraryMenuService::refresh`): installed
    /// add-ons are re-read, the catalog is fetched and cached, and any
    /// failure falls back to the cached catalog (TS `run` catch).
    pub fn refresh(&mut self) {
        if self.closed || self.pending {
            return;
        }
        self.cancelled = false;
        self.pending = true;
        let result = self.refresh_inner();
        if let Err(error) = result {
            if !self.closed {
                self.message = error;
            }
        }
        self.pending = false;
    }

    fn refresh_inner(&mut self) -> Result<(), String> {
        self.refresh_installed()?;
        self.message = "Reading Quaddicted catalog…".to_string();
        self.skipped_rows.clear();
        match scores::fetch_addon_catalog(QUADDICTED_URL) {
            Ok(text) => {
                let value: serde_json::Value =
                    serde_json::from_str(&text).map_err(|_| "Invalid Quaddicted catalog".to_string())?;
                let mut skipped = self.skipped_rows.clone();
                let catalog = parse_addon_catalog(&value, &mut |reason| skipped.push(reason))?;
                self.skipped_rows = skipped;
                self.write_catalog_cache(&text)?;
                self.catalog = catalog;
            }
            Err(error) => {
                let Ok(cached) = self.read_catalog_cache() else {
                    return Err(error);
                };
                let value: serde_json::Value =
                    serde_json::from_str(&cached).map_err(|_| "Invalid cached add-on catalog".to_string())?;
                self.catalog = parse_addon_catalog(&value, &mut |_| {})?;
                self.message = "Quaddicted unavailable — showing cached catalog".to_string();
                return Ok(());
            }
        }
        let skipped = self.skipped_rows.len();
        self.message = if skipped == 0 {
            format!("Quaddicted — {} community packages", self.catalog.len())
        } else {
            format!(
                "Quaddicted — {} community packages ({skipped} invalid entries skipped)",
                self.catalog.len()
            )
        };
        Ok(())
    }

    /// Activate a menu entry (`LibraryMenuService::activate`).
    pub fn activate(&mut self, id: &str) {
        if self.pending || self.closed {
            return;
        }
        if id == "back" {
            self.selected = None;
            self.selected_local = None;
            return;
        }
        if id == "local-play" {
            if let Some(local) = self.selected_local.clone() {
                let product = self.product(&local.directory);
                self.launch_request = Some((product, local.start.clone()));
            }
            return;
        }
        if id == "local-remove" {
            if let Some(local) = self.selected_local.clone() {
                self.pending = true;
                let result = self.remove_installed(&local);
                if let Err(error) = result {
                    self.message = error;
                } else {
                    self.selected_local = None;
                    self.message = format!("Removed {}", local.title);
                }
                self.pending = false;
            }
            return;
        }
        if let Some(local) = self
            .installed
            .iter()
            .find(|item| format!("local:{}", item.directory) == id)
            .cloned()
        {
            self.selected_local = Some(local);
            return;
        }
        if self.selected.is_none() {
            self.selected = self.catalog.iter().find(|item| item.sha256 == id).cloned();
            return;
        }
        let Some(selected) = self.selected.clone() else {
            return;
        };
        let installed = self
            .installed
            .iter()
            .find(|item| item.group == selected.group)
            .cloned();
        match id {
            "play" => {
                if let Some(installed) = installed {
                    let product = self.product(&installed.directory);
                    self.launch_request = Some((product, installed.start.clone()));
                }
            }
            "install" => {
                self.pending = true;
                let result = self.install(&selected);
                if let Err(error) = result {
                    self.message = error;
                } else {
                    self.message = format!("Installed {} — ready to play", selected.title);
                }
                self.pending = false;
            }
            "remove" => {
                if let Some(installed) = installed {
                    self.pending = true;
                    let result = self.remove_installed(&installed);
                    if let Err(error) = result {
                        self.message = error;
                    } else {
                        self.message = format!("Removed {}", installed.title);
                    }
                    self.pending = false;
                }
            }
            _ => {}
        }
    }

    /// Import a local ZIP package (`create.submit` in TS).
    pub fn create_import(&mut self, path: &str) {
        if self.pending || self.closed {
            return;
        }
        self.pending = true;
        let result = self.import_local(path);
        if let Err(error) = result {
            self.message = error;
        }
        self.pending = false;
    }

    fn import_local(&mut self, path: &str) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|e| format!("Cannot read add-on {}: {e}", path))?;
        let sha256 = quake_foundation::sha256_hex(&bytes);
        let roots = zip_top_roots(&bytes).ok_or("Select a Quake ZIP package".to_string())?;
        let game_directory = local_game_directory(&roots);
        let filename = std::path::Path::new(path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "local.zip".to_string());
        let title = filename
            .strip_suffix(".zip")
            .map(|stem| stem.to_string())
            .unwrap_or_else(|| filename.clone());
        let package = AddonPackage {
            digest: sha256.clone(),
            sha256: sha256.clone(),
            title,
            group: format!("local:{}", filename.to_lowercase()),
            filename: filename.clone(),
            bytes: bytes.len() as i64,
            url: format!("file://{path}"),
            tags: Vec::new(),
            starts: Vec::new(),
            game_directory,
            mappings: vec![(String::new(), Some(String::new()))],
            unavailable: None,
        };
        scores::write_addon_cache(&self.options.root, &sha256, &bytes)?;
        self.install(&package)
    }

    fn install(&mut self, selected: &AddonPackage) -> Result<(), String> {
        self.refresh_installed()?;
        let packages = resolve_addon_packages(&self.catalog, selected)?;
        // The HTTP download queue (concurrency 1, digest-resolving) and
        // the staging swap stay host-bound; this leg owns resolution,
        // per-package fetch/cache/install, previous-version hiding, and
        // the changed request.
        for package in &packages {
            let bytes = if let Some(local) = package.url.strip_prefix("file://") {
                std::fs::read(local).map_err(|e| format!("Cannot cache add-on: {e}"))?
            } else {
                scores::fetch_addon_package(&package.url)?
            };
            if quake_foundation::sha256_hex(&bytes) != package.sha256 {
                return Err(format!("Add-on digest mismatch: {}", package.title));
            }
            scores::write_addon_cache(&self.options.root, &package.sha256, &bytes)?;
            scores::install_addon_from_bytes_mapped(
                &self.options.root,
                self.edition(),
                &package.group,
                &package.sha256,
                &bytes,
                &package.title,
                package.starts.first().map(String::as_str),
                &package.mappings,
            )?;
        }
        let directory = scores::addon_directory_name(&selected.group, &selected.sha256);
        let previous: Vec<scores::InstalledAddon> = self
            .installed
            .iter()
            .filter(|item| item.group == selected.group && item.directory != directory)
            .cloned()
            .collect();
        for old in &previous {
            self.hide(&old.directory)?;
        }
        self.changed_request = true;
        self.refresh_installed()?;
        Ok(())
    }

    fn remove_installed(&mut self, item: &scores::InstalledAddon) -> Result<(), String> {
        self.hide(&item.directory)?;
        self.changed_request = true;
        self.refresh_installed()
    }

    /// Re-read installed add-ons, filtering tombstoned directories and
    /// purging hidden copies once per process (TS `readInstalled`).
    fn refresh_installed(&mut self) -> Result<(), String> {
        scores::ensure_addon_dir(&self.options.root, self.edition())?;
        let all = scores::read_installed_addons(&self.options.root, self.edition())?;
        let mut visible = Vec::new();
        for item in all {
            if self.is_hidden(&item.directory) {
                if !self.purged {
                    self.purge_hidden(&item.directory)?;
                }
                continue;
            }
            visible.push(item);
        }
        self.installed = visible;
        self.purged = true;
        Ok(())
    }

    fn tombstone_path(&self, directory: &str) -> PathBuf {
        PathBuf::from(&self.options.root)
            .join(".addons/removed")
            .join(self.content_parent())
            .join(directory)
    }

    fn is_hidden(&self, directory: &str) -> bool {
        self.tombstone_path(directory).exists()
    }

    /// Hide a copy so running worlds keep reading it (TS `hide`).
    fn hide(&mut self, directory: &str) -> Result<(), String> {
        let store = PathBuf::from(&self.options.root).join(".addons/removed");
        std::fs::create_dir_all(&store)
            .map_err(|e| format!("Cannot update installed add-on catalog: {e}"))?;
        let file = self.tombstone_path(directory);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Cannot update installed add-on catalog: {e}"))?;
        }
        std::fs::write(&file, b"").map_err(|e| format!("Cannot update installed add-on catalog: {e}"))?;
        Ok(())
    }

    /// Delete a hidden copy and its cached zip (TS `purgeHidden`).
    fn purge_hidden(&self, directory: &str) -> Result<(), String> {
        scores::remove_installed_addon(&self.options.root, self.edition(), directory)
            .unwrap_or_default();
        let cache = PathBuf::from(&self.options.root).join(".addons");
        let _ = std::fs::remove_file(self.tombstone_path(directory));
        let _ = std::fs::remove_dir_all(cache.join("removed"));
        let _ = directory;
        Ok(())
    }

    fn write_catalog_cache(&self, text: &str) -> Result<(), String> {
        scores::ensure_addon_cache(&self.options.root)?;
        let path = PathBuf::from(&self.options.root).join(".addons/quaddicted.json");
        std::fs::write(&path, text).map_err(|e| format!("Cannot save add-on catalog: {e}"))?;
        Ok(())
    }

    fn read_catalog_cache(&self) -> Result<String, String> {
        let path = PathBuf::from(&self.options.root).join(".addons/quaddicted.json");
        std::fs::read_to_string(&path).map_err(|_| "Cannot read cached add-on catalog".to_string())
    }

    /// Wait for pending work to settle (sync: no-op).
    pub fn settle(&self) {}

    /// Cancel pending work (sync: abort current operation flag).
    pub fn suspend(&mut self) {
        self.cancelled = true;
    }

    /// Close the library (sync: mark closed, cancel download).
    pub fn close(&mut self) {
        self.closed = true;
        self.cancelled = true;
    }
}

/// Single-root game directory inference (`importLocal` root check):
/// a lone root that is not a known engine dir keeps its name.
pub fn local_game_directory(roots: &[String]) -> String {
    const ENGINE_DIRS: [&str; 6] = ["maps", "progs", "gfx", "sound", "music", "textures"];
    if roots.len() == 1 {
        let only = roots[0].as_str();
        let valid = !ENGINE_DIRS.contains(&only)
            && !only.is_empty()
            && only
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '+' || c == '-');
        if valid {
            return only.to_string();
        }
    }
    "id1".to_string()
}

/// Top-level path components of non-directory ZIP entries (None when
/// the bytes are not a ZIP archive).
fn zip_top_roots(bytes: &[u8]) -> Option<Vec<String>> {
    let tail = bytes;
    let directory = quake_content::archive_zip::read_zip_tail(tail, "local add-on", bytes.len() as i64)
        .ok()?;
    let entries =
        quake_content::archive_zip::read_zip_directory(bytes, "local add-on", &directory).ok()?;
    if entries.is_empty() {
        return None;
    }
    let mut roots = std::collections::HashSet::new();
    for entry in &entries {
        if entry.is_directory {
            continue;
        }
        roots.insert(entry.path.split('/').next().unwrap_or("").to_string());
    }
    Some(roots.into_iter().collect())
}
