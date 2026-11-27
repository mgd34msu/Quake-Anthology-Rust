// NEEDS-LIB-REGISTRATION: pub mod app_startup_saves; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Startup save listing live layer.
//! Port of `src/app/bootstrap/startup-saves.ts` (`StartupSaves`,
//! `resolveExternalSavePath`, `StartupSaveRow`/`StartupSaveList`).
//!
//! The host supplies the installed-product catalog and native save
//! layouts. This module owns directory scans, slot-folder detection,
//! row inspection (KEX archives, Q2 folders, save headers, sidecar-shared
//! and Q1 source saves with simulation-settings validation), mtime/size
//! row caching, sorting and named-path validation over `quake_persistence`
//! decode/selection kernels plus `crate::native_saves`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use quake_persistence::kex_q2_save::parse_kex_q2_save_archive;
use quake_persistence::q2_save_folder::q2_classic_folder_header;
use quake_persistence::save_envelope;
use quake_persistence::save_select::{
    select_q1_save_product, CatalogExpectation, CatalogProduct as SelectCatalogProduct,
    InstalledCatalog as SelectCatalog,
};
use quake_persistence::save_sidecar::read_saved_game_file;
use quake_persistence::simulation_save::saved_simulation_settings;

/// Scan error (`Some saved games could not be read...`).
pub const SCAN_ERROR: &str = "Some saved games could not be read. Check access and refresh.";
/// Unavailable note (`Required game content is not installed.`).
pub const NOT_INSTALLED: &str = "Required game content is not installed.";
/// Unreadable note (TS `cause.message ??` fallback).
pub const UNREADABLE: &str = "This saved game is unreadable or uses an unsupported save version.";
/// KEX timestamp bound (`253402300800n` seconds).
pub const KEX_TIMESTAMP_MAX: u64 = 253402300800;

/// Native save folder (`nativeFolders` entry).
#[derive(Clone, Debug, PartialEq)]
pub struct SaveNativeFolder {
    pub root: String,
    pub depth: usize,
    pub folders: bool,
}

/// Installed-catalog product view (TS `expectation` + availability).
#[derive(Clone, Debug, PartialEq)]
pub struct SaveCatalogProduct {
    pub id: String,
    pub family: String,
    pub edition: String,
    pub title: String,
    pub content_directory: String,
    pub installed: bool,
    pub map_paths: Vec<String>,
}

impl SaveCatalogProduct {
    pub fn display(&self) -> String {
        format!("{} ({})", self.title, self.edition)
    }
}

/// Installed catalog view (`InstalledCatalog` subset).
#[derive(Clone, Debug, Default)]
pub struct SaveCatalog {
    pub products: Vec<SaveCatalogProduct>,
}

impl SaveCatalog {
    pub fn product(&self, id: &str) -> Option<&SaveCatalogProduct> {
        self.products.iter().find(|product| product.id == id)
    }

    fn find_q2(&self, edition: &str, game_directory: &str) -> Option<&SaveCatalogProduct> {
        self.products.iter().find(|product| {
            product.family == "q2"
                && product.edition == edition
                && basename(&product.content_directory).to_lowercase()
                    == game_directory.to_lowercase()
        })
    }
}

/// One saved-game row (`StartupSaveRow`).
#[derive(Clone, Debug, PartialEq)]
pub struct StartupSaveRow {
    pub id: String,
    pub label: String,
    pub map: String,
    pub game: String,
    pub saved_at_ms: f64,
    pub unavailable: Option<String>,
}

/// Save list snapshot (`StartupSaveList`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartupSaveList {
    pub rows: Vec<StartupSaveRow>,
    pub error: Option<String>,
}

/// Cached row (`rowCache` entry: mtime + size + row).
#[derive(Clone, Debug)]
struct CachedRow {
    mtime_ms: f64,
    size: u64,
    row: StartupSaveRow,
}

/// `resolveExternalSavePath` (`name.sav` under root or one subdir).
pub fn resolve_external_save_path(directories: &[String], name: &str) -> Option<PathBuf> {
    let filename = if name.to_lowercase().ends_with(".sav") {
        name.to_string()
    } else {
        format!("{name}.sav")
    };
    if filename.contains('/') || filename.contains('\\') || filename == ".sav" {
        return None;
    }
    for directory in directories {
        let direct = Path::new(directory).join(&filename);
        if direct.is_file() {
            return Some(direct);
        }
        let entries = std::fs::read_dir(directory)
            .map(|read| read.filter_map(|entry| entry.ok()).collect::<Vec<_>>())
            .unwrap_or_default();
        for entry in entries {
            if entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                let nested = entry.path().join(&filename);
                if nested.is_file() {
                    return Some(nested);
                }
            }
        }
    }
    None
}

fn basename(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

fn dirname(path: &str) -> String {
    Path::new(path)
        .parent()
        .map(|parent| parent.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `InstalledCatalog.product` miss (`Unknown requested content or mod: ...`).
fn unknown_product(content: &str) -> String {
    format!("Unknown requested content or mod: {content}")
}

/// Strip `maps/` + `.bsp` (`map.replace(/^maps\//, "").replace(/\.bsp$/, "")`).
pub fn strip_map_prefix(map: &str) -> String {
    let stripped = map.strip_prefix("maps/").unwrap_or(map);
    stripped
        .strip_suffix(".bsp")
        .unwrap_or(stripped)
        .to_string()
}

/// Slot label (`autosave`/`quicksave`/underscores in TS).
pub fn save_label(name: &str) -> String {
    let lower = name.to_lowercase();
    if lower == "autosave" {
        "Autosave".to_string()
    } else if lower == "quicksave" {
        "Quicksave".to_string()
    } else {
        name.replace('_', " ")
    }
}

/// Slot-name validation (`/^[\p{L}\p{N} _-]{1,48}$/u`).
pub fn valid_slot_name(label: &str) -> bool {
    let count = label.chars().count();
    (1..=48).contains(&count)
        && label
            .chars()
            .all(|ch| ch.is_alphanumeric() || ch == ' ' || ch == '_' || ch == '-')
}

fn stat_identity(path: &Path) -> Option<(f64, u64)> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata.modified().ok()?;
    let duration = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((duration.as_secs_f64() * 1000.0, metadata.len()))
}

/// Depth-limited save scan (`scan` in TS `refresh`).
///
/// `directory` + recursion depth (`usize::MAX` is TS `Infinity`); the
/// caller decides `.pak.gz` filtering. Missing roots are silent,
/// unreadable ones set `error` (TS `catch` branch).
fn scan_saves(
    directory: &Path,
    relative: &Path,
    depth: usize,
    files: &mut Vec<(PathBuf, String)>,
    seen: &mut HashSet<PathBuf>,
    error: &mut Option<String>,
    skip_pak: bool,
) {
    let entries = match std::fs::read_dir(directory) {
        Ok(read) => read.filter_map(|entry| entry.ok()).collect::<Vec<_>>(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
        Err(_) => {
            *error = Some(SCAN_ERROR.to_string());
            return;
        }
    };
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = relative.join(&name);
        let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
        if is_dir {
            if depth > 0 {
                scan_saves(&path, &rel, depth - 1, files, seen, error, skip_pak);
            }
            continue;
        }
        let is_file = entry
            .file_type()
            .map(|kind| kind.is_file())
            .unwrap_or(false);
        if !is_file {
            continue;
        }
        let lower = name.to_lowercase();
        if !(lower.ends_with(".sav") || lower.ends_with(".pak.gz")) {
            continue;
        }
        if skip_pak && lower.ends_with(".pak.gz") {
            continue;
        }
        if seen.contains(&path) {
            continue;
        }
        seen.insert(path.clone());
        files.push((path, rel.to_string_lossy().replace('\\', "/")));
    }
}

/// Q2 slot-folder scan (`scanSlotFolders` in TS).
///
/// Skips `current`, lists each folder once via `server.ssv` else
/// `qts.sav` (case-insensitive); missing roots are silent. The TS
/// whole-loop try/catch also covers the per-folder listing: an
/// unreadable slot folder aborts the scan and reports `SCAN_ERROR`
/// (`ENOENT` stays silent), mirroring that behavior here.
fn scan_slot_folders(
    root: &Path,
    files: &mut Vec<(PathBuf, String)>,
    seen: &mut HashSet<PathBuf>,
    error: &mut Option<String>,
) {
    let entries = match std::fs::read_dir(root) {
        Ok(read) => read.filter_map(|entry| entry.ok()).collect::<Vec<_>>(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
        Err(_) => {
            *error = Some(SCAN_ERROR.to_string());
            return;
        }
    };
    for entry in entries {
        if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.to_lowercase() == "current" {
            continue;
        }
        let folder = entry.path();
        let names: Vec<String> = match std::fs::read_dir(&folder) {
            Ok(read) => read
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect(),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => {
                *error = Some(SCAN_ERROR.to_string());
                return;
            }
        };
        let found = names
            .iter()
            .find(|name| name.to_lowercase() == "server.ssv")
            .or_else(|| names.iter().find(|name| name.to_lowercase() == "qts.sav"));
        if let Some(handle) = found {
            let path = folder.join(handle);
            if !seen.contains(&path) {
                seen.insert(path.clone());
                let rel = path
                    .strip_prefix(root)
                    .map(|rel| rel.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| path.to_string_lossy().into_owned());
                files.push((path, rel));
            }
        }
    }
}

/// `StartupSaves` in TS.
pub struct StartupSaves {
    catalog: SaveCatalog,
    directory: PathBuf,
    external_directories: Vec<String>,
    native_folders: Vec<SaveNativeFolder>,
    current: StartupSaveList,
    paths: HashMap<String, PathBuf>,
    row_cache: HashMap<PathBuf, CachedRow>,
}

impl StartupSaves {
    pub fn new(
        catalog: SaveCatalog,
        directory: String,
        external_directories: Vec<String>,
        native_folders: Vec<SaveNativeFolder>,
    ) -> Self {
        Self {
            catalog,
            directory: PathBuf::from(directory),
            external_directories,
            native_folders,
            current: StartupSaveList::default(),
            paths: HashMap::new(),
            row_cache: HashMap::new(),
        }
    }

    pub fn list(&self) -> &StartupSaveList {
        &self.current
    }

    /// `path(id)` (`This saved game is no longer listed...`).
    pub fn path(&self, id: &str) -> Result<PathBuf, String> {
        let row = self.current.rows.iter().find(|row| row.id == id);
        let path = self.paths.get(id);
        let (row, path) = match (row, path) {
            (Some(row), Some(path)) => (row, path),
            _ => {
                return Err(
                    "This saved game is no longer listed. Refresh the saved games.".to_string(),
                )
            }
        };
        if let Some(unavailable) = &row.unavailable {
            return Err(unavailable.clone());
        }
        Ok(path.clone())
    }

    /// `namedPath(name, native?)` (slot validation + collision check).
    pub fn named_path(
        &self,
        name: &str,
        native: Option<&crate::native_saves::NativeSaveLayout>,
    ) -> Result<PathBuf, String> {
        let label = name.trim();
        if !valid_slot_name(label) {
            return Err("Use 1-48 letters, numbers, spaces, - or _.".to_string());
        }
        let path = match native {
            None => PathBuf::from(format!("{}.sav", self.directory.join(label).display())),
            Some(layout) => PathBuf::from(layout.locate(label)),
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        let candidates: Vec<Option<PathBuf>> = match native {
            None => vec![Some(path.clone())],
            Some(layout) => vec![
                Some(path.clone()),
                layout.original_path(label).map(PathBuf::from),
            ],
        };
        for taken in candidates.into_iter().flatten() {
            if taken.is_file() {
                return Err("Name exists. Select its slot to overwrite.".to_string());
            }
        }
        Ok(path)
    }

    /// `refresh` (scan + inspect + sort).
    pub fn refresh(&mut self) {
        let mut files: Vec<(PathBuf, String)> = Vec::new();
        let mut seen: HashSet<PathBuf> = HashSet::new();
        let mut error: Option<String> = None;
        // Engine directory: `.sav` only (TS skips `.pak.gz` here).
        scan_saves(
            &self.directory,
            Path::new(""),
            usize::MAX,
            &mut files,
            &mut seen,
            &mut error,
            true,
        );
        // Read-only external roots: listed and loadable, never written.
        for (index, root) in self.external_directories.iter().enumerate() {
            let mut part: Vec<(PathBuf, String)> = Vec::new();
            scan_saves(
                Path::new(root),
                Path::new(""),
                usize::MAX,
                &mut part,
                &mut seen,
                &mut error,
                false,
            );
            for (path, rel) in part {
                files.push((path, format!("external/{index}/{rel}")));
            }
        }
        for (index, folder) in self.native_folders.iter().enumerate() {
            if folder.folders {
                let mut part: Vec<(PathBuf, String)> = Vec::new();
                scan_slot_folders(Path::new(&folder.root), &mut part, &mut seen, &mut error);
                for (path, rel) in part {
                    files.push((path, format!("native/{index}/{rel}")));
                }
            } else {
                let mut part: Vec<(PathBuf, String)> = Vec::new();
                scan_saves(
                    Path::new(&folder.root),
                    Path::new(""),
                    folder.depth,
                    &mut part,
                    &mut seen,
                    &mut error,
                    false,
                );
                for (path, rel) in part {
                    files.push((path, format!("native/{index}/{rel}")));
                }
            }
        }
        let mut rows: Vec<StartupSaveRow> = Vec::new();
        let mut paths: HashMap<String, PathBuf> = HashMap::new();
        for (path, id) in files {
            let identity = std::fs::metadata(&path).ok().and_then(|metadata| {
                let modified = metadata.modified().ok()?;
                let duration = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
                Some((duration.as_secs_f64() * 1000.0, metadata.len()))
            });
            if let Some((mtime_ms, size)) = identity {
                if let Some(cached) = self.row_cache.get(&path) {
                    if cached.mtime_ms == mtime_ms && cached.size == size {
                        paths.insert(id.clone(), path.clone());
                        let mut row = cached.row.clone();
                        row.id = id.clone();
                        rows.push(row);
                        continue;
                    }
                }
            }
            let row = self.inspect_row(&path, &id, identity);
            if let Some((mtime_ms, size)) = identity {
                self.row_cache.insert(
                    path.clone(),
                    CachedRow {
                        mtime_ms,
                        size,
                        row: row.clone(),
                    },
                );
            }
            paths.insert(id, path);
            rows.push(row);
        }
        rows.sort_by(|left, right| {
            right
                .saved_at_ms
                .partial_cmp(&left.saved_at_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.id.cmp(&right.id))
        });
        self.paths = paths;
        self.current = StartupSaveList { rows, error };
    }

    fn inspect_row(&self, path: &Path, id: &str, identity: Option<(f64, u64)>) -> StartupSaveRow {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let lower = name.to_lowercase();
        if lower.ends_with(".pak.gz") {
            return self.inspect_kex(path, id, identity);
        }
        if lower == "server.ssv" {
            return self.inspect_q2_folder(path, id, identity);
        }
        let stem = if lower.ends_with(".sav") {
            &name[..name.len() - 4]
        } else {
            name.as_str()
        };
        let label = save_label(stem);
        let mut row = StartupSaveRow {
            id: id.to_string(),
            label,
            map: "Unknown map".to_string(),
            game: "Unknown game".to_string(),
            saved_at_ms: identity.map(|(mtime, _)| mtime).unwrap_or(0.0),
            unavailable: None,
        };
        match self.inspect_engine_save(path, &mut row) {
            Ok(()) => row,
            Err(message) => {
                row.unavailable = Some(message);
                row
            }
        }
    }

    fn inspect_kex(&self, path: &Path, id: &str, identity: Option<(f64, u64)>) -> StartupSaveRow {
        let base = basename(&path.to_string_lossy());
        let mut label = if base.to_lowercase().ends_with(".pak.gz") {
            base[..base.len() - ".pak.gz".len()].to_string()
        } else {
            base
        };
        let mut map = "Unknown map".to_string();
        let mut game = "Quake II (rerelease)".to_string();
        let mut saved_at = identity.map(|(mtime, _)| mtime).unwrap_or(0.0);
        let mut unavailable: Option<String> = None;
        match std::fs::read(path)
            .map_err(|err| err.to_string())
            .and_then(|bytes| parse_kex_q2_save_archive(&bytes).map_err(|err| err.message.clone()))
        {
            Ok(archive) => {
                let info = archive.info;
                if !info.comment.is_empty() {
                    label = info.comment;
                }
                map = info.map_command;
                if info.timestamp > 0 && info.timestamp < KEX_TIMESTAMP_MAX {
                    saved_at = info.timestamp as f64 * 1000.0;
                }
                let product = info
                    .game_directory
                    .as_deref()
                    .and_then(|dir| self.catalog.find_q2("rerelease", dir));
                if let Some(product) = product {
                    game = product.display();
                }
                if product.is_none_or(|product| !product.installed) {
                    unavailable = Some(NOT_INSTALLED.to_string());
                }
            }
            Err(message) => {
                unavailable = Some(if message.is_empty() {
                    UNREADABLE.to_string()
                } else {
                    message
                })
            }
        }
        StartupSaveRow {
            id: id.to_string(),
            label,
            map,
            game,
            saved_at_ms: saved_at,
            unavailable,
        }
    }

    fn inspect_q2_folder(
        &self,
        path: &Path,
        id: &str,
        identity: Option<(f64, u64)>,
    ) -> StartupSaveRow {
        let slot = basename(&dirname(&path.to_string_lossy()));
        // `<game>/save/<slot>/server.ssv` -> `<game>` (TS triple `dirname`).
        let game_directory = basename(&dirname(&dirname(&dirname(&path.to_string_lossy()))));
        let mut label = slot.clone();
        let mut map = "Unknown map".to_string();
        let mut unavailable: Option<String> = None;
        let mut game = "Quake II".to_string();
        match std::fs::read(path)
            .map_err(|err| err.to_string())
            .and_then(|bytes| q2_classic_folder_header(&bytes).map_err(|err| err.message.clone()))
        {
            Ok(header) => {
                let comment = header.comment.trim();
                label = if comment.is_empty() {
                    slot
                } else {
                    comment.to_string()
                };
                map = strip_map_prefix(&header.map);
                if let Some(product) = self.catalog.find_q2("classic", &game_directory) {
                    game = product.display();
                    if !product.installed {
                        unavailable = Some(NOT_INSTALLED.to_string());
                    }
                } else {
                    unavailable = Some(NOT_INSTALLED.to_string());
                }
            }
            Err(message) => {
                unavailable = Some(if message.is_empty() {
                    UNREADABLE.to_string()
                } else {
                    message
                })
            }
        }
        StartupSaveRow {
            id: id.to_string(),
            label,
            map,
            game,
            saved_at_ms: identity.map(|(mtime, _)| mtime).unwrap_or(0.0),
            unavailable,
        }
    }

    fn inspect_engine_save(&self, path: &Path, row: &mut StartupSaveRow) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|err| err.to_string())?;
        // Fast path: unified header (`readSaveHeader`).
        if let Some(header) = save_envelope::read_save_header(&bytes) {
            let product = self
                .catalog
                .product(&header.content)
                .ok_or_else(|| unknown_product(&header.content))?;
            row.map = strip_map_prefix(&header.map);
            row.game = product.display();
            if !product.installed {
                row.unavailable = Some(NOT_INSTALLED.to_string());
            }
            return Ok(());
        }
        // Full decode (`readSavedGame`): the sidecar-shared image while the
        // engine sidecar still matches the original file, else the shared
        // image or Q1 source save in the file itself.
        let save = read_saved_game_file(path).map_err(|err| err.message.clone())?;
        match save {
            quake_persistence::q1_save::SavedGame::Shared { image } => {
                let map = image
                    .raw
                    .pointer("/recipe/map/geometry/requestedPath")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let content = image
                    .raw
                    .pointer("/recipe/map/entities/content")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let product = self
                    .catalog
                    .product(content)
                    .ok_or_else(|| unknown_product(content))?;
                row.map = strip_map_prefix(map);
                row.game = product.display();
                // `savedSimulationSettings` gate: an unreadable settings
                // checkpoint lists the row unavailable with its message.
                let _ = saved_simulation_settings(&image)?;
                if !product.installed {
                    row.unavailable = Some(NOT_INSTALLED.to_string());
                }
                Ok(())
            }
            quake_persistence::q1_save::SavedGame::Q1Source { data } => {
                // `selectQ1SaveProduct` kernel over this catalog view (the
                // kernel `expectation.id` is this view's single `id`).
                let catalog = SelectCatalog {
                    products: self
                        .catalog
                        .products
                        .iter()
                        .map(|product| SelectCatalogProduct {
                            id: product.id.clone(),
                            expectation: CatalogExpectation {
                                id: product.id.clone(),
                                family: product.family.clone(),
                                edition: product.edition.clone(),
                                content_directory: product.content_directory.clone(),
                            },
                            installed: product.installed,
                            map_paths: product.map_paths.clone(),
                        })
                        .collect(),
                };
                let selected =
                    select_q1_save_product(&catalog, &data, &path.to_string_lossy(), None)?;
                let product = self
                    .catalog
                    .product(&selected.id)
                    .ok_or_else(|| unknown_product(&selected.id))?;
                // TS lists the source save's own map name (no `maps/` strip).
                row.map = data.map.clone();
                row.game = product.display();
                if !product.installed {
                    row.unavailable = Some(NOT_INSTALLED.to_string());
                }
                Ok(())
            }
        }
    }
}

/// File-identity helper for tests/hosts (`stat(path).mtimeMs/size`).
pub fn file_identity(path: &Path) -> Option<(f64, u64)> {
    stat_identity(path)
}
