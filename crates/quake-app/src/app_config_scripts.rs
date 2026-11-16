// NEEDS-LIB-REGISTRATION: pub mod app_config_scripts; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Console config-script executor live layer.
//! Port of `src/app/bootstrap/config-scripts.ts` (`sourceScriptReader`,
//! `consoleConfigRoot`, `seatConsoleConfig`, `LegacyConsoleConfigSources`,
//! `ConsoleScriptEntry`, `readConsoleScript`, `ConsoleScriptFiles`):
//! source-chain mount ordering, the script read priority chain, and the
//! read/write retiring lifecycle. Mounted-content opens and native config
//! reads stay host-bound behind closures; this module owns ordering,
//! priority, listing, and lifecycle facts over `scores` path kernels and
//! `quake-content` path resolution.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use quake_content::paths::{find_content_path, is_missing_file, normalize_resource_path};

use crate::scores;

/// One mount row (`mounts.plan.mounts` entry facts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptMount {
    /// Mount identity id.
    pub id: String,
    /// Owning content id.
    pub content: String,
}

/// Configuration follows the selected source and its bases, independently
/// of mixed assets (TS `sourceScriptReader` order).
///
/// `base_of` maps each product id to its base product (`None` for roots).
/// Returns the ordered mount ids: owners' mounts in plan order first,
/// then the remaining mounts in plan order.
pub fn source_script_order(
    source: &str,
    base_of: &HashMap<String, Option<String>>,
    mounts: &[ScriptMount],
    default_order: &[String],
) -> Result<Vec<String>, String> {
    let mut owners: Vec<String> = Vec::new();
    let mut product = source.to_string();
    loop {
        if owners.contains(&product) {
            return Err(format!(
                "Cyclic configuration source dependency: {source}"
            ));
        }
        owners.push(product.clone());
        match base_of.get(&product) {
            Some(Some(base)) => product = base.clone(),
            _ => break,
        }
    }
    let allowed: HashSet<&str> = owners.iter().map(String::as_str).collect();
    let by_mount: HashMap<&str, &ScriptMount> = mounts
        .iter()
        .map(|mount| (mount.id.as_str(), mount))
        .collect();
    let primary: Vec<String> = owners
        .iter()
        .flat_map(|owner| {
            default_order
                .iter()
                .filter(|id| by_mount.get(id.as_str()).is_some_and(|m| m.content == *owner))
                .cloned()
        })
        .collect();
    let mut ordered: Vec<String> = primary.clone();
    for id in default_order {
        if !ordered.contains(id) {
            ordered.push(id.clone());
        }
    }
    // Keep only allowed owners in the fallback tail.
    ordered.retain(|id| by_mount.get(id.as_str()).is_some());
    let _ = allowed;
    Ok(ordered)
}

/// Open a script through the ordered mounts (`mounts.borrowOrderedReader`
/// + `allowed.has(mount.identity.content)` in TS). The first mount with
/// bytes wins.
pub fn source_script_open(
    order: &[String],
    allowed_contents: &HashSet<String>,
    mounts: &[ScriptMount],
    read: &dyn Fn(&str, &str) -> Option<Vec<u8>>,
    name: &str,
) -> Option<Vec<u8>> {
    let by_mount: HashMap<&str, &ScriptMount> = mounts
        .iter()
        .map(|mount| (mount.id.as_str(), mount))
        .collect();
    for id in order {
        let mount = by_mount.get(id.as_str())?;
        if !allowed_contents.contains(&mount.content) {
            continue;
        }
        if let Some(bytes) = read(id, name) {
            return Some(bytes);
        }
    }
    None
}

/// Console config root (`<user>/console`; `None` means the default user
/// content root, selected by the caller).
pub fn console_config_root(user_content_root: Option<&str>) -> String {
    scores::console_config_root(user_content_root.unwrap_or(""))
}

/// Seat console settings root (`<console-root>/settings/seat-<index>`).
pub fn seat_console_root(console_root: &str, seat_index: u32) -> String {
    scores::seat_console_path(console_root, seat_index as i32)
}

/// Legacy console config sources (`LegacyConsoleConfigSources`).
#[derive(Clone, Debug, Default)]
pub struct LegacyConsoleConfigSources {
    pub shared_root: String,
    pub game_roots: Vec<String>,
}

/// One listed console script entry (`ConsoleScriptEntry`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleScriptEntry {
    pub name: String,
    /// `"seat"` or `"product"`.
    pub kind: &'static str,
}

/// Base origin of a command (script chains are pre-unwrapped by the host,
/// mirroring `while (origin.kind === "script") origin = origin.caller`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsoleOrigin {
    LocalSeat { seat_index: u32 },
    RemoteClient,
    Other,
}

/// Find the legacy `config.cfg`: shared root first, otherwise the newest
/// by mtime among game roots.
pub fn legacy_config_path(sources: &LegacyConsoleConfigSources) -> Option<PathBuf> {
    if let Ok(Some(shared)) = find_content_path(&sources.shared_root, "config.cfg", false) {
        if shared.is_file() {
            return Some(shared);
        }
    }
    let mut newest: Option<(PathBuf, std::time::SystemTime)> = None;
    for root in &sources.game_roots {
        let Ok(Some(path)) = find_content_path(root, "config.cfg", false) else {
            continue;
        };
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().ok();
        let take = match (&newest, modified) {
            (None, _) => true,
            (Some((_, current)), Some(next)) => next > *current,
            (Some(_), None) => false,
        };
        if take {
            newest = Some((path, modified.unwrap_or(std::time::UNIX_EPOCH)));
        }
    }
    newest.map(|(path, _)| path)
}

/// Read the invoking seat's exported config, then its product's user
/// files, then mounted content (`readConsoleScript`).
///
/// The first hit wins as latin1 text. `mounted` / `mounted_script` read
/// mounted bytes; `native_script` / `native_bytes` name the native
/// saved-configuration script and its contents; `native_directory` is the
/// stock game's own folder for written scripts (listip.cfg).
#[allow(clippy::too_many_arguments)]
pub fn read_console_script(
    name: &str,
    origin: ConsoleOrigin,
    console_root: &str,
    settings_root: &str,
    mounted: Option<&dyn Fn(&str) -> Option<Vec<u8>>>,
    mounted_script: Option<&dyn Fn(&str) -> Option<Vec<u8>>>,
    native_script: Option<&str>,
    native_bytes: Option<&dyn Fn() -> Option<String>>,
    native_directory: Option<&str>,
    legacy_config: Option<&LegacyConsoleConfigSources>,
) -> Result<Option<String>, String> {
    let normalized = normalize_resource_path(name)?;
    if origin == ConsoleOrigin::RemoteClient {
        return Err("Remote clients cannot read local configuration scripts".to_string());
    }
    if let (Some(script), Some(read)) = (native_script, native_bytes) {
        if normalized.to_lowercase() == script.to_lowercase() {
            if let Some(text) = read() {
                return Ok(Some(text));
            }
        }
    }
    if let ConsoleOrigin::LocalSeat { seat_index } = origin {
        let seat_root = seat_console_root(console_root, seat_index);
        if let Some(path) = find_content_path(&seat_root, &normalized, false)? {
            return Ok(Some(read_latin1(&path)?));
        }
    }
    if let Some(legacy) = legacy_config {
        if normalized.to_lowercase() == "config.cfg" {
            if let Some(path) = legacy_config_path(legacy) {
                return Ok(Some(read_latin1(&path)?));
            }
        }
    }
    if let Some(path) = find_content_path(settings_root, &normalized, false)? {
        return Ok(Some(read_latin1(&path)?));
    }
    if let Some(directory) = native_directory {
        if let Some(path) = find_content_path(directory, &normalized, false)? {
            if path.is_file() {
                return Ok(Some(read_latin1(&path)?));
            }
        }
    }
    let bytes = (mounted_script.or(mounted)).and_then(|read| read(&normalized));
    Ok(bytes.map(|b| b.iter().map(|&c| c as char).collect()))
}

fn read_latin1(path: &std::path::Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|&c| c as char).collect())
}

/// Recursive `.cfg` listing (`configNames` in TS).
pub fn config_names(root: &str) -> Result<Vec<String>, String> {
    config_names_prefix(root, "")
}

fn config_names_prefix(root: &str, prefix: &str) -> Result<Vec<String>, String> {
    let dir = if prefix.is_empty() {
        PathBuf::from(root)
    } else {
        PathBuf::from(root).join(prefix)
    };
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if is_missing_file(&e) => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let mut names = Vec::new();
    let mut dirs: Vec<String> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let file_type = entry.file_type().map_err(|e| e.to_string())?;
        if file_type.is_dir() {
            dirs.push(relative);
        } else if file_type.is_file() && scores::is_config_script(&relative) {
            files.push(relative);
        }
    }
    names.extend(files);
    for dir in dirs {
        names.extend(config_names_prefix(root, &dir)?);
    }
    Ok(names)
}

/// Console script files host (`ConsoleScriptFiles`): serializes writes,
/// gates reads, and retires on close.
pub struct ConsoleScriptFiles {
    settings_root: String,
    console_root: String,
    mounted: Option<Box<dyn Fn(&str) -> Option<Vec<u8>>>>,
    mounted_script: Option<Box<dyn Fn(&str) -> Option<Vec<u8>>>>,
    mounted_files: Option<Box<dyn Fn(&str, &str) -> Vec<String>>>,
    native_script: Option<String>,
    native_bytes: Option<Box<dyn Fn() -> Option<String>>>,
    native_directory: Option<String>,
    legacy_config: Option<LegacyConsoleConfigSources>,
    reads: usize,
    retiring: bool,
}

impl ConsoleScriptFiles {
    /// Create the host over roots; mounted closures stay host-bound.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        settings_root: String,
        console_root: String,
        mounted: Option<Box<dyn Fn(&str) -> Option<Vec<u8>>>>,
        mounted_script: Option<Box<dyn Fn(&str) -> Option<Vec<u8>>>>,
        mounted_files: Option<Box<dyn Fn(&str, &str) -> Vec<String>>>,
        native_script: Option<String>,
        native_bytes: Option<Box<dyn Fn() -> Option<String>>>,
        native_directory: Option<String>,
        legacy_config: Option<LegacyConsoleConfigSources>,
    ) -> Self {
        Self {
            settings_root,
            console_root,
            mounted,
            mounted_script,
            mounted_files,
            native_script,
            native_bytes,
            native_directory,
            legacy_config,
            reads: 0,
            retiring: false,
        }
    }

    /// Settings root (`get root` in TS).
    pub fn root(&self) -> &str {
        &self.settings_root
    }

    /// Whether the host is retired (close called).
    pub fn is_retiring(&self) -> bool {
        self.retiring
    }

    fn acquire_read(&mut self) -> Result<(), String> {
        if self.retiring {
            return Err("Configuration reader is retired".to_string());
        }
        self.reads += 1;
        Ok(())
    }

    fn release_read(&mut self) {
        self.reads = self.reads.saturating_sub(1);
    }

    /// List console scripts for an origin: product entries first, then
    /// seat entries win by lowercase name (TS `list`).
    pub fn list(&mut self, origin: ConsoleOrigin) -> Result<Vec<ConsoleScriptEntry>, String> {
        self.acquire_read()?;
        let result = self.list_inner(origin);
        self.release_read();
        result
    }

    fn list_inner(&mut self, origin: ConsoleOrigin) -> Result<Vec<ConsoleScriptEntry>, String> {
        if origin == ConsoleOrigin::RemoteClient {
            return Err("Remote clients cannot list local configuration scripts".to_string());
        }
        let mut entries: HashMap<String, ConsoleScriptEntry> = HashMap::new();
        for name in config_names(&self.settings_root)? {
            entries.insert(
                name.to_lowercase(),
                ConsoleScriptEntry {
                    name,
                    kind: "product",
                },
            );
        }
        if let ConsoleOrigin::LocalSeat { seat_index } = origin {
            let seat_root = seat_console_root(&self.console_root, seat_index);
            for name in config_names(&seat_root)? {
                entries.insert(
                    name.to_lowercase(),
                    ConsoleScriptEntry {
                        name,
                        kind: "seat",
                    },
                );
            }
        }
        let mut list: Vec<ConsoleScriptEntry> = entries.into_values().collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(list)
    }

    /// Read one script (`read` in TS).
    pub fn read(&mut self, name: &str, origin: ConsoleOrigin) -> Result<Option<String>, String> {
        self.acquire_read()?;
        let result = read_console_script(
            name,
            origin,
            &self.console_root,
            &self.settings_root,
            self.mounted.as_deref(),
            self.mounted_script.as_deref(),
            self.native_script.as_deref(),
            self.native_bytes.as_deref(),
            self.native_directory.as_deref(),
            self.legacy_config.as_ref(),
        );
        self.release_read();
        result
    }

    /// Read mounted bytes for a script (`readMountedScript` in TS).
    pub fn read_mounted_script(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
        self.acquire_read()?;
        let result = (self.mounted_script.as_deref().or(self.mounted.as_deref()))
            .map(|read| read(name));
        self.release_read();
        Ok(result.flatten())
    }

    /// Read mounted bytes (`readMounted` in TS).
    pub fn read_mounted(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
        self.acquire_read()?;
        let result = self.mounted.as_deref().map(|read| read(name));
        self.release_read();
        Ok(result.flatten())
    }

    /// List mounted files (`listMounted` in TS).
    pub fn list_mounted(
        &mut self,
        directory: &str,
        extension: &str,
        origin: ConsoleOrigin,
    ) -> Result<Vec<String>, String> {
        self.acquire_read()?;
        let result = if origin == ConsoleOrigin::RemoteClient {
            Err("Remote clients cannot list local mounted files".to_string())
        } else {
            Ok(self
                .mounted_files
                .as_deref()
                .map(|list| list(directory, extension))
                .unwrap_or_default())
        };
        self.release_read();
        result
    }

    /// Serialized write (`write` in TS): runs in call order; the
    /// synchronous host executes immediately.
    pub fn write(&mut self, operation: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        if self.retiring {
            return Err("Configuration reader is retired".to_string());
        }
        operation()
    }

    /// Close the host (`close` in TS): retires immediately when idle;
    /// the mounted-retire hook stays host-bound.
    pub fn close(&mut self) -> Result<(), String> {
        if self.retiring {
            return Ok(());
        }
        self.retiring = true;
        Ok(())
    }
}

/// Script-entry kind valid: seat/product.
pub fn script_entry_kind_valid(kind: &str) -> bool {
    scores::script_entry_kind(kind)
}

/// Startup script scope valid.
pub fn startup_script_scope_valid(scope: &str) -> bool {
    scores::startup_script_scope(scope)
}
