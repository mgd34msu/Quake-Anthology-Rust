// SPDX-License-Identifier: GPL-2.0-or-later
//! Add-on library live layer.
//! Port of `src/app/bootstrap/addon-library.ts` (`AddonLibrary`,
//! `AddonLibraryOptions`): the `LibraryMenuService` implementation over
//! the Quaddicted catalog — scope/status/entries, the `stop`/`create`
//! controls, the `run` operation wrapper (closed/pending guard,
//! cancelled reset, error-to-status), refresh with any-error cached
//! fallback, activate/install/import/remove routing, symlink-checked
//! directory creation (`ensureDirectory`), install cancellation
//! checkpoints with the cached-package resolved leg, and the tombstone
//! hide/unhide/purge lifecycle (purge also drops the cached zip).
//! Catalog parsing, dependency resolution, cache and install FS ops
//! stay with `quake-content` / `scores` kernels. Still host-bound: the
//! `HttpDownloadQueue` (concurrency, progress text, per-entry cancel),
//! the single-tree staging merge/swap, `changed()`-failure rollback,
//! and the TLS catalog fetch (the std transport fails https closed, so
//! refresh serves the cached catalog); `changed`/`launch` therefore
//! stay queued as requests the host drains (`take_changed_request` /
//! `take_launch_request`).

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
        let sha = self
            .selected
            .as_ref()
            .map(|p| p.sha256.as_str())
            .unwrap_or("");
        let directory = self
            .selected_local
            .as_ref()
            .map(|item| item.directory.as_str())
            .unwrap_or("");
        scores::addon_scope(
            self.selected_local.is_some(),
            self.selected.is_some(),
            sha,
            directory,
        )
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

    /// Activate the stop control (`stop.activate` in TS): mark the
    /// current operation cancelled, abort the catalog request and
    /// cancel the download queue. Sync port: the cancelled flag is
    /// what the refresh/install checkpoints observe, and the queue
    /// leg stays host-bound, so this only raises the flag.
    pub fn stop_activate(&mut self) {
        self.cancelled = true;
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

    /// Run one operation under the menu guard (TS `run`): no-op while
    /// closed or already pending, reset the cancelled flag, surface a
    /// failure as the status text unless closed, then clear pending.
    fn run(&mut self, operation: impl FnOnce(&mut Self) -> Result<(), String>) {
        if self.closed || self.pending {
            return;
        }
        self.cancelled = false;
        self.pending = true;
        let result = operation(self);
        if let Err(error) = result {
            if !self.closed {
                self.message = error;
            }
        }
        self.pending = false;
    }

    /// Refresh the catalog (`LibraryMenuService::refresh`): installed
    /// add-ons are re-read, the catalog is fetched and cached, and any
    /// failure in that leg falls back to the cached catalog.
    pub fn refresh(&mut self) {
        self.run(|s| s.refresh_inner());
    }

    fn refresh_inner(&mut self) -> Result<(), String> {
        self.refresh_installed()?;
        self.message = "Reading Quaddicted catalog…".to_string();
        self.skipped_rows.clear();
        if let Err(error) = self.fetch_catalog() {
            if self.closed {
                return Ok(());
            }
            match self.load_cached_catalog() {
                Ok(catalog) => {
                    self.catalog = catalog;
                    self.message = "Quaddicted unavailable — showing cached catalog".to_string();
                    return Ok(());
                }
                Err(_) => return Err(error),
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

    /// Fetch, parse and cache the live catalog (the `try` leg of TS
    /// `refresh`): any failure here triggers the cached fallback.
    fn fetch_catalog(&mut self) -> Result<(), String> {
        let text = scores::fetch_addon_catalog(QUADDICTED_URL)?;
        let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let mut skipped = Vec::new();
        let catalog = parse_addon_catalog(&value, &mut |reason| skipped.push(reason))?;
        self.skipped_rows = skipped;
        self.write_catalog_cache(&text)?;
        self.catalog = catalog;
        Ok(())
    }

    /// Read and parse the cached catalog (the catch leg of TS
    /// `refresh`, without a skipped-row collector).
    fn load_cached_catalog(&self) -> Result<Vec<AddonPackage>, String> {
        let path = PathBuf::from(&self.options.root).join(".addons/quaddicted.json");
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        parse_addon_catalog(&value, &mut |_| {})
    }

    /// Activate a menu entry (`LibraryMenuService::activate`). Only a
    /// pending operation blocks activation outright; navigation still
    /// applies after close, while `run`-dispatched work (launch,
    /// install, remove) is dropped by the `run` guard when closed.
    pub fn activate(&mut self, id: &str) {
        if self.pending {
            return;
        }
        if id == "back" {
            self.selected = None;
            self.selected_local = None;
            return;
        }
        if id == "local-play" {
            if let Some(local) = self.selected_local.clone() {
                self.run(move |s| {
                    let product = s.product(&local.directory);
                    s.launch_request = Some((product, local.start.clone()));
                    Ok(())
                });
            }
            return;
        }
        if id == "local-remove" {
            if let Some(local) = self.selected_local.clone() {
                self.run(move |s| {
                    s.remove_installed(&local)?;
                    s.selected_local = None;
                    s.message = format!("Removed {}", local.title);
                    Ok(())
                });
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
        let Some(selected) = self.selected.clone() else {
            self.selected = self.catalog.iter().find(|item| item.sha256 == id).cloned();
            return;
        };
        let installed = self
            .installed
            .iter()
            .find(|item| item.group == selected.group)
            .cloned();
        if id == "play" {
            if let Some(installed) = installed {
                self.run(move |s| {
                    let product = s.product(&installed.directory);
                    s.launch_request = Some((product, installed.start.clone()));
                    Ok(())
                });
            }
        } else if id == "install" {
            self.run(move |s| s.install(&selected));
        } else if id == "remove" {
            if let Some(installed) = installed {
                self.run(move |s| {
                    s.remove_installed(&installed)?;
                    s.message = format!("Removed {}", installed.title);
                    Ok(())
                });
            }
        }
    }

    /// Create label (`create.label` in TS).
    pub fn create_label(&self) -> &'static str {
        "Import Quake ZIP"
    }

    /// Import a local ZIP package (`create.submit` in TS).
    pub fn create_import(&mut self, path: &str) {
        self.run(|s| s.import_local(path));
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
        // TS `filename.replace(/\.zip$/i, "")`: case-insensitive strip.
        let title = if filename.len() >= 4
            && filename.is_char_boundary(filename.len() - 4)
            && filename[filename.len() - 4..].eq_ignore_ascii_case(".zip")
        {
            filename[..filename.len() - 4].to_string()
        } else {
            filename.clone()
        };
        let package = AddonPackage {
            // TS `createContentDigest(sha256)`: `sha256:<hex>`.
            digest: format!("sha256:{sha256}"),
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
        self.ensure_directory(".addons")?;
        scores::write_addon_cache(&self.options.root, &sha256, &bytes)?;
        self.install(&package)
    }

    /// Cancellation checkpoint (TS closed/cancelled checks around the
    /// download queue and staging swap).
    fn check_install_current(&self) -> Result<(), String> {
        if self.closed || self.cancelled {
            Err("Add-on installation cancelled".to_string())
        } else {
            Ok(())
        }
    }

    fn cached_package_path(&self, sha256: &str) -> PathBuf {
        PathBuf::from(&self.options.root)
            .join(".addons")
            .join(format!("{sha256}.zip"))
    }

    /// Cached package bytes when the cache already holds this digest
    /// (the queue `resolved` leg: content hash equals the `<sha256>`
    /// filename), so no download is needed.
    fn cached_package_bytes(&self, package: &AddonPackage) -> Option<Vec<u8>> {
        let bytes = std::fs::read(self.cached_package_path(&package.sha256)).ok()?;
        (quake_foundation::sha256_hex(&bytes) == package.sha256).then_some(bytes)
    }

    fn install(&mut self, selected: &AddonPackage) -> Result<(), String> {
        self.refresh_installed()?;
        let packages = resolve_addon_packages(&self.catalog, selected)?;
        self.ensure_directory(".addons")?;
        // The HTTP download queue (concurrency 1, progress text,
        // per-entry cancel) and the single-tree staging swap stay
        // host-bound; this leg owns resolution, the cached-resolved
        // check, per-package fetch/cache/install with cancellation
        // checkpoints, tombstone swap, and the changed request.
        for package in &packages {
            self.check_install_current()?;
            let bytes = if package.url.starts_with("file:") {
                // Local imports short-circuit the queue as resolved;
                // the archive is opened from the cache copy that
                // `importLocal` wrote before installing.
                std::fs::read(self.cached_package_path(&package.sha256))
                    .map_err(|e| format!("Cannot open cached add-on {}: {e}", package.title))?
            } else if let Some(cached) = self.cached_package_bytes(package) {
                cached
            } else {
                scores::fetch_addon_package(&package.url)?
            };
            self.check_install_current()?;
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
        self.check_install_current()?;
        let directory = scores::addon_directory_name(&selected.group, &selected.sha256);
        let previous: Vec<scores::InstalledAddon> = self
            .installed
            .iter()
            .filter(|item| item.group == selected.group && item.directory != directory)
            .cloned()
            .collect();
        // A reinstall of the same digest clears its removal tombstone
        // before older copies of the group are hidden.
        self.unhide(&directory);
        for old in &previous {
            self.hide(&old.directory)?;
        }
        self.changed_request = true;
        self.refresh_installed()?;
        self.message = format!("Installed {} — ready to play", selected.title);
        Ok(())
    }

    fn remove_installed(&mut self, item: &scores::InstalledAddon) -> Result<(), String> {
        self.hide(&item.directory)?;
        self.changed_request = true;
        self.refresh_installed()
    }

    /// Raw-manifest field-type gates (TS `readInstalled` `isRecord` +
    /// `typeof` checks): `title`/`group` must be strings and `start`
    /// must be `null` or a string. `scores::read_installed_addons`
    /// cannot express the distinction (non-strings collapse to `""` /
    /// `None`), so the manifest is re-read here.
    fn manifest_types_valid(&self, directory: &str) -> bool {
        let path = PathBuf::from(&self.options.root)
            .join(self.content_parent())
            .join(directory)
            .join(".quaddicted.json");
        let Ok(bytes) = std::fs::read(&path) else {
            return false;
        };
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            return false;
        };
        let Some(record) = value.as_object() else {
            return false;
        };
        record.get("title").is_some_and(|v| v.is_string())
            && record.get("group").is_some_and(|v| v.is_string())
            && record
                .get("start")
                .is_some_and(|v| v.is_null() || v.is_string())
    }

    /// Re-read installed add-ons, filtering tombstoned directories and
    /// purging hidden copies once per process (TS `readInstalled`).
    /// Hidden copies purge from the raw directory scan so one whose
    /// manifest no longer parses is still reclaimed; the visible list
    /// is then read through the `scores` kernel and tightened to the
    /// TS managed-name and lowercase-digest rules.
    fn refresh_installed(&mut self) -> Result<(), String> {
        let root = self.ensure_directory(self.content_parent())?;
        if !self.purged {
            if let Ok(entries) = std::fs::read_dir(&root) {
                for entry in entries.flatten() {
                    let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if is_dir && is_managed_directory(&name) && self.is_hidden(&name) {
                        self.purge_hidden(&name);
                    }
                }
            }
        }
        let all = scores::read_installed_addons(&self.options.root, self.edition())?;
        // `read_installed_addons` only defaults missing/wrong-typed
        // `title`/`group` to `""` and a non-string `start` to `None`; TS
        // `readInstalled` rejects those manifests outright (`isRecord`
        // plus string/`null` gates), so re-validate the raw manifest.
        self.installed = all
            .into_iter()
            .filter(|item| is_managed_directory(&item.directory))
            .filter(|item| {
                item.sha256.len() == 64
                    && item
                        .sha256
                        .chars()
                        .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
            })
            .filter(|item| self.manifest_types_valid(&item.directory))
            .filter(|item| !self.is_hidden(&item.directory))
            .collect();
        self.purged = true;
        Ok(())
    }

    /// Create a storage directory under the root, refusing symlinks
    /// at the root and at every created part (TS `ensureDirectory`
    /// over `containedFileParts`).
    fn ensure_directory(&self, name: &str) -> Result<PathBuf, String> {
        if !scores::addon_path_contained(name) {
            return Err(
                "File path must be relative and stay inside its storage directory".to_string(),
            );
        }
        std::fs::create_dir_all(&self.options.root).map_err(|e| e.to_string())?;
        let mut path = PathBuf::from(&self.options.root);
        let root_meta = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if !root_meta.is_dir() {
            return Err("Add-on root must not be a symlink".to_string());
        }
        for part in name.split('/') {
            path = path.join(part);
            match std::fs::create_dir(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.to_string()),
            }
            let meta = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            if !meta.is_dir() {
                return Err("Add-on storage directory must not be a symlink".to_string());
            }
        }
        Ok(path)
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
        std::fs::write(&file, b"")
            .map_err(|e| format!("Cannot update installed add-on catalog: {e}"))?;
        Ok(())
    }

    /// Clear a removal tombstone (TS `rm(..., { force: true })` on the
    /// `removed/` marker when a copy is installed again).
    fn unhide(&self, directory: &str) {
        let _ = std::fs::remove_file(self.tombstone_path(directory));
    }

    /// Delete a hidden copy, its cached zip and its tombstone (TS
    /// `purgeHidden`). An unreadable manifest only means the cached
    /// package is left alone, and any failure leaves the copy hidden
    /// by its tombstone, so errors are swallowed.
    fn purge_hidden(&self, directory: &str) {
        let root = PathBuf::from(&self.options.root)
            .join(self.content_parent())
            .join(directory);
        let sha256 = std::fs::read(root.join(".quaddicted.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|value| {
                value
                    .get("sha256")
                    .and_then(|sha| sha.as_str())
                    .map(str::to_string)
            })
            .filter(|sha| {
                sha.len() == 64
                    && sha
                        .chars()
                        .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
            });
        let _ = std::fs::remove_dir_all(&root);
        if let Some(sha256) = sha256 {
            let _ = std::fs::remove_file(self.cached_package_path(&sha256));
        }
        let _ = std::fs::remove_file(self.tombstone_path(directory));
    }

    fn write_catalog_cache(&self, text: &str) -> Result<(), String> {
        let dir = self.ensure_directory(".addons")?;
        std::fs::write(dir.join("quaddicted.json"), text)
            .map_err(|e| format!("Cannot save add-on catalog: {e}"))?;
        Ok(())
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

/// `LibraryMenuService` wiring (TS `AddonLibrary implements
/// LibraryMenuService`): the inherent methods already match the
/// interface, so the trait delegates to them (`create.submit` maps to
/// `create_import`; the `&'static str` labels become `Some`).
impl crate::ui_controller::LibraryMenuService for AddonLibrary {
    fn scope(&self) -> String {
        AddonLibrary::scope(self)
    }

    fn entries(&self) -> Vec<LibraryEntry> {
        AddonLibrary::entries(self)
    }

    fn status(&self) -> String {
        AddonLibrary::status(self)
    }

    fn create_label(&self) -> Option<String> {
        Some(AddonLibrary::create_label(self).to_string())
    }

    fn stop_label(&self) -> Option<String> {
        Some(AddonLibrary::stop_label(self).to_string())
    }

    fn refresh(&mut self) {
        AddonLibrary::refresh(self)
    }

    fn activate(&mut self, id: &str) {
        AddonLibrary::activate(self, id)
    }

    fn create_submit(&mut self, name: &str) {
        AddonLibrary::create_import(self, name)
    }

    fn stop_activate(&mut self) {
        AddonLibrary::stop_activate(self)
    }
}

/// Managed directory name check (`readInstalled` entry filter):
/// `qd_<20 lowercase hex>_<20 lowercase hex>`.
fn is_managed_directory(name: &str) -> bool {
    let hex20 = |part: &str| {
        part.len() == 20
            && part
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    };
    name.len() == 44
        && name.starts_with("qd_")
        && name.as_bytes()[23] == b'_'
        && hex20(&name[3..23])
        && hex20(&name[24..44])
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
    let directory =
        quake_content::archive_zip::read_zip_tail(tail, "local add-on", bytes.len() as i64).ok()?;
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
