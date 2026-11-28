// Registered in crates/quake-app/src/lib.rs as `pub mod app_config_scripts;`.
// SPDX-License-Identifier: GPL-2.0-or-later
//! Console config-script executor live layer.
//! Port of `src/app/bootstrap/config-scripts.ts` (`sourceScriptReader`,
//! `consoleConfigRoot`, `seatConsoleConfig`, `LegacyConsoleConfigSources`,
//! `ConsoleScriptEntry`, `readConsoleScript`, `ConsoleScriptFiles`):
//! source-chain mount ordering with the borrowed-reader plan identity,
//! script-origin unwrapping, the script read priority chain, mounted
//! listing/opening, native/layers accessors, and the read/write retiring
//! lifecycle. Mounted-content opens and native config reads stay
//! host-bound behind closures; this module owns ordering, priority,
//! listing, and lifecycle facts over `scores` path kernels and
//! `quake-content` path resolution. The TS write queue is asynchronous;
//! writes here execute synchronously in call order, so the TS
//! `await this.writes` gates in reads (and the reads-settled half of
//! `close`) are already satisfied when a call can be made.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use quake_content::catalog_index::SyncInstalledCatalog;
use quake_content::mount_gate::{OpenedResource, PrefixOrder};
use quake_content::paths::{find_content_path, normalize_resource_path};
use quake_content::user_data::{default_user_content_root, home_directory};
use quake_contracts::content::create_mount_plan_id;
use quake_contracts::identity::SeatId;
use quake_core::settings_store::{ConfigStore, GameLayers};
use quake_persistence::native_config_layout::NativeConfig;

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
/// then the remaining mounts in plan order (TS `[...primary,
/// ...defaultOrder.filter(id => !ordered.has(id))]`; unknown or repeated
/// ids are left for the borrowed-reader host to reject, as TS
/// `borrowOrderedReader`/`resolveOrder` does).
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
            return Err(format!("Cyclic configuration source dependency: {source}"));
        }
        owners.push(product.clone());
        match base_of.get(&product) {
            Some(Some(base)) => product = base.clone(),
            _ => break,
        }
    }
    Ok(source_script_order_for_owners(
        &owners,
        mounts,
        default_order,
    ))
}

/// Owner chain over the live catalog (TS `catalog.product` walk in
/// `sourceScriptReader`): owners are canonical product ids, an unknown
/// source or base propagates the catalog lookup error, and a repeated
/// product is the cyclic-dependency error naming the original source.
pub fn source_script_owners(
    catalog: &SyncInstalledCatalog,
    source: &str,
) -> Result<Vec<String>, String> {
    let mut owners: Vec<String> = Vec::new();
    let mut product = catalog.product(source)?;
    loop {
        if owners.contains(&product.id) {
            return Err(format!("Cyclic configuration source dependency: {source}"));
        }
        owners.push(product.id.clone());
        match &product.base_product {
            None => break,
            Some(base) => product = catalog.product(base)?,
        }
    }
    Ok(owners)
}

/// Ordered mount ids for an owner chain (the `primary`/`ordered`
/// computation in TS `sourceScriptReader`).
pub fn source_script_order_for_owners(
    owners: &[String],
    mounts: &[ScriptMount],
    default_order: &[String],
) -> Vec<String> {
    let by_mount: HashMap<&str, &ScriptMount> = mounts
        .iter()
        .map(|mount| (mount.id.as_str(), mount))
        .collect();
    let primary: Vec<String> = owners
        .iter()
        .flat_map(|owner| {
            default_order
                .iter()
                .filter(|id| {
                    by_mount
                        .get(id.as_str())
                        .is_some_and(|m| m.content == *owner)
                })
                .cloned()
        })
        .collect();
    let primary_set: HashSet<&str> = primary.iter().map(String::as_str).collect();
    let tail: Vec<String> = default_order
        .iter()
        .filter(|id| !primary_set.contains(id.as_str()))
        .cloned()
        .collect();
    let mut ordered = primary;
    ordered.extend(tail);
    ordered
}

fn hex_bytes(text: &str) -> String {
    let mut hex = String::with_capacity(text.len() * 2);
    for byte in text.as_bytes() {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// Borrowed-reader plan identity for a configuration source (TS
/// `createMountPlanId("configuration",
/// Buffer.from(`${mounts.plan.id}/${source}`).toString("hex"))`).
pub fn source_script_plan_id(mounts_plan_id: &str, source: &str) -> String {
    create_mount_plan_id(
        "configuration",
        &hex_bytes(&format!("{mounts_plan_id}/{source}")),
    )
}

/// The borrowed-reader plan `sourceScriptReader` builds: plan identity,
/// default order, empty prefix orders, and the allowed owner contents
/// the returned reader passes as its mount filter. Feed `id`,
/// `default_order`, and `prefix_orders` to the host's
/// `borrow_ordered_reader`; filter opens with `allowed`.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceScriptReaderPlan {
    pub id: String,
    pub default_order: Vec<String>,
    pub prefix_orders: Vec<PrefixOrder>,
    pub owners: Vec<String>,
    pub allowed: HashSet<String>,
}

/// Build [`SourceScriptReaderPlan`] over the live catalog (TS
/// `sourceScriptReader` up to the host-bound `borrowOrderedReader`).
pub fn source_script_reader_plan(
    catalog: &SyncInstalledCatalog,
    mounts_plan_id: &str,
    mounts: &[ScriptMount],
    default_order: &[String],
    source: &str,
) -> Result<SourceScriptReaderPlan, String> {
    let owners = source_script_owners(catalog, source)?;
    let allowed: HashSet<String> = owners.iter().cloned().collect();
    Ok(SourceScriptReaderPlan {
        id: source_script_plan_id(mounts_plan_id, source),
        default_order: source_script_order_for_owners(&owners, mounts, default_order),
        prefix_orders: Vec::new(),
        owners,
        allowed,
    })
}

/// Open a script through the ordered mounts (`mounts.borrowOrderedReader`
/// + `allowed.has(mount.identity.content)` in TS). Mount ids with no
/// mount row are skipped; the first allowed mount with bytes wins.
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
        let Some(mount) = by_mount.get(id.as_str()) else {
            continue;
        };
        if !allowed_contents.contains(&mount.content) {
            continue;
        }
        if let Some(bytes) = read(id, name) {
            return Some(bytes);
        }
    }
    None
}

/// Console config root (`join(userContentRoot ?? defaultUserContentRoot(),
/// "console")` in TS; the home directory is read from the environment).
pub fn console_config_root(user_content_root: Option<&str>) -> String {
    let home = home_directory().unwrap_or_default();
    console_config_root_with_home(&home, user_content_root)
}

/// Console config root with an explicit home directory (TS
/// `consoleConfigRoot` over `defaultUserContentRoot`).
pub fn console_config_root_with_home(home: &str, user_content_root: Option<&str>) -> String {
    let user_root = match user_content_root {
        Some(root) => PathBuf::from(root),
        None => default_user_content_root(home),
    };
    user_root.join("console").to_string_lossy().into_owned()
}

/// Seat console settings root (`<console-root>/settings/seat-<index>`).
pub fn seat_console_root(console_root: &str, seat_index: u32) -> String {
    scores::seat_console_path(console_root, seat_index as i32)
}

/// Seat console config store (`seatConsoleConfig` in TS:
/// `new ConfigStore(join(root, "settings", "seat-<index>"))`).
pub fn seat_console_config(root: &str, seat_index: u32) -> ConfigStore {
    ConfigStore::new(seat_console_root(root, seat_index))
}

/// Seat console config store for a seat id (`seatConsoleConfig` in TS).
pub fn seat_console_config_for_seat(root: &str, seat: &SeatId) -> ConfigStore {
    seat_console_config(root, seat.index())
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

/// Origin of a command (`CommandOrigin` facts this module consumes).
/// `Script` carries its caller chain, unwrapped at every entry point
/// exactly as TS `while (origin.kind === "script") origin = origin.caller`;
/// `Other` covers the local-console and server-console kinds. The Rust
/// contracts `CommandOrigin::Script` has no caller edge, so hosts that
/// retain the chain pass it through this type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConsoleOrigin {
    LocalSeat {
        seat_index: u32,
    },
    RemoteClient,
    Script {
        name: String,
        caller: Box<ConsoleOrigin>,
    },
    Other,
}

impl ConsoleOrigin {
    /// Base origin under any script chain (`while (origin.kind ===
    /// "script") origin = origin.caller` in TS).
    pub fn base(&self) -> &ConsoleOrigin {
        let mut origin = self;
        while let ConsoleOrigin::Script { caller, .. } = origin {
            origin = caller;
        }
        origin
    }

    /// Whether the base origin is a remote client.
    pub fn is_remote_client(&self) -> bool {
        matches!(self.base(), ConsoleOrigin::RemoteClient)
    }

    /// Invoking seat index of the base origin, when it is a local seat.
    pub fn seat_index(&self) -> Option<u32> {
        match self.base() {
            ConsoleOrigin::LocalSeat { seat_index } => Some(*seat_index),
            _ => None,
        }
    }
}

/// Unwrap a script origin chain to its base origin (TS
/// `while (origin.kind === "script") origin = origin.caller`).
pub fn base_origin(origin: ConsoleOrigin) -> ConsoleOrigin {
    let mut origin = origin;
    while let ConsoleOrigin::Script { caller, .. } = origin {
        origin = *caller;
    }
    origin
}

/// Find the legacy `config.cfg`: shared root first, otherwise the newest
/// by mtime among game roots. Lookup failures read as a miss; see
/// [`legacy_config_path_checked`] for the propagating TS behavior.
pub fn legacy_config_path(sources: &LegacyConsoleConfigSources) -> Option<PathBuf> {
    legacy_config_path_checked(sources).ok().flatten()
}

/// Find the legacy `config.cfg` (`legacyConfigPath` in TS): the shared
/// root's file wins, otherwise the newest by mtime among game roots
/// (strictly greater replaces, so the first root wins ties). Path
/// resolution and `stat` failures propagate, as in TS.
pub fn legacy_config_path_checked(
    sources: &LegacyConsoleConfigSources,
) -> Result<Option<PathBuf>, String> {
    if let Some(shared) = find_content_path(&sources.shared_root, "config.cfg", true)? {
        let meta = std::fs::metadata(&shared).map_err(|e| e.to_string())?;
        if meta.is_file() {
            return Ok(Some(shared));
        }
    }
    let mut newest: Option<(PathBuf, std::time::SystemTime)> = None;
    for root in &sources.game_roots {
        let Some(path) = find_content_path(root, "config.cfg", true)? else {
            continue;
        };
        let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().map_err(|e| e.to_string())?;
        if newest
            .as_ref()
            .is_none_or(|(_, current)| modified > *current)
        {
            newest = Some((path, modified));
        }
    }
    Ok(newest.map(|(path, _)| path))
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
    let origin = origin.base();
    if matches!(origin, ConsoleOrigin::RemoteClient) {
        return Err("Remote clients cannot read local configuration scripts".to_string());
    }
    // TS compares the lowercased name to `layout.script` as spelled.
    if let (Some(script), Some(read)) = (native_script, native_bytes) {
        if normalized.to_lowercase() == script {
            if let Some(text) = read() {
                return Ok(Some(text));
            }
        }
    }
    if let ConsoleOrigin::LocalSeat { seat_index } = origin {
        let seat_path = format!("settings/seat-{seat_index}/{normalized}");
        if let Some(path) = find_content_path(console_root, &seat_path, true)? {
            return Ok(Some(read_latin1(&path)?));
        }
    }
    if let Some(legacy) = legacy_config {
        if normalized.to_lowercase() == "config.cfg" {
            if let Some(path) = legacy_config_path_checked(legacy)? {
                return Ok(Some(read_latin1(&path)?));
            }
        }
    }
    if let Some(path) = find_content_path(settings_root, &normalized, true)? {
        return Ok(Some(read_latin1(&path)?));
    }
    if let Some(directory) = native_directory {
        if let Some(path) = find_content_path(directory, &normalized, true)? {
            let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
            if meta.is_file() {
                return Ok(Some(read_latin1(&path)?));
            }
        }
    }
    let bytes = (mounted_script.or(mounted)).and_then(|read| read(&normalized));
    Ok(bytes.map(|b| latin1_string(&b)))
}

/// Latin1 text for bytes (`Buffer.toString("latin1")` in TS).
pub fn latin1_string(bytes: &[u8]) -> String {
    bytes.iter().map(|&c| c as char).collect()
}

fn read_latin1(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(latin1_string(&bytes))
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
        // TS treats only ENOENT as an empty listing.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let mut names = Vec::new();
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
            names.extend(config_names_prefix(root, &relative)?);
        } else if file_type.is_file() && scores::is_config_script(&relative) {
            names.push(relative);
        }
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
    mounted_resource: Option<Box<dyn Fn(&str) -> Option<OpenedResource>>>,
    native_script: Option<String>,
    native_bytes: Option<Box<dyn Fn() -> Option<String>>>,
    native_directory: Option<String>,
    native_config: Option<NativeConfig>,
    mixed_layers: Option<GameLayers>,
    legacy_config: Option<LegacyConsoleConfigSources>,
    retire_mounted: Option<Box<dyn FnOnce() -> Result<(), String>>>,
    retirement_error: Option<String>,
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
            mounted_resource: None,
            native_script,
            native_bytes,
            native_directory,
            native_config: None,
            mixed_layers: None,
            legacy_config,
            retire_mounted: None,
            retirement_error: None,
            reads: 0,
            retiring: false,
        }
    }

    /// Mounted-resource opener (`mountedResource` option in TS).
    pub fn with_mounted_resource(
        mut self,
        mounted_resource: Option<Box<dyn Fn(&str) -> Option<OpenedResource>>>,
    ) -> Self {
        self.mounted_resource = mounted_resource;
        self
    }

    /// Native config (`native` option in TS): also names the saved-
    /// configuration script and written-script directory its layout
    /// carries, for hosts that did not pass them separately.
    pub fn with_native_config(mut self, native: Option<NativeConfig>) -> Self {
        if let Some(native) = &native {
            if self.native_script.is_none() {
                self.native_script = Some(native.layout.script.clone());
            }
            if self.native_directory.is_none() {
                self.native_directory = Some(native.layout.directory.clone());
            }
        }
        self.native_config = native;
        self
    }

    /// Mixed-combination layers (`mixedLayers` option in TS).
    pub fn with_mixed_layers(mut self, layers: Option<GameLayers>) -> Self {
        self.mixed_layers = layers;
        self
    }

    /// Mounted-retire hook (`retireMounted` constructor argument in TS),
    /// run once by the first [`ConsoleScriptFiles::close`].
    pub fn with_retire_mounted(
        mut self,
        retire_mounted: Option<Box<dyn FnOnce() -> Result<(), String>>>,
    ) -> Self {
        self.retire_mounted = retire_mounted;
        self
    }

    /// Settings root (`get root` in TS).
    pub fn root(&self) -> &str {
        &self.settings_root
    }

    /// Native config, when present (`get native` in TS; `None` is its
    /// `null`).
    pub fn native(&self) -> Option<&NativeConfig> {
        self.native_config.as_ref()
    }

    /// Native config for stateful reads (`get native` in TS).
    pub fn native_mut(&mut self) -> Option<&mut NativeConfig> {
        self.native_config.as_mut()
    }

    /// Settings layers: the native file's, or a mixed combination's own
    /// (`get layers` in TS: `native?.layers ?? mixedLayers`).
    pub fn layers(&self) -> Option<&GameLayers> {
        self.native_config
            .as_ref()
            .and_then(|native| native.layers.as_ref())
            .or(self.mixed_layers.as_ref())
    }

    /// Settings layers for writes (`get layers` in TS).
    pub fn layers_mut(&mut self) -> Option<&mut GameLayers> {
        if self
            .native_config
            .as_ref()
            .is_some_and(|native| native.layers.is_some())
        {
            self.native_config
                .as_mut()
                .and_then(|native| native.layers.as_mut())
        } else {
            self.mixed_layers.as_mut()
        }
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
        let origin = base_origin(origin);
        if matches!(origin, ConsoleOrigin::RemoteClient) {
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
            let seat_store = seat_console_config(&self.console_root, seat_index);
            let seat_root = seat_store.root().to_string_lossy().into_owned();
            for name in config_names(&seat_root)? {
                entries.insert(
                    name.to_lowercase(),
                    ConsoleScriptEntry { name, kind: "seat" },
                );
            }
        }
        let mut list: Vec<ConsoleScriptEntry> = entries.into_values().collect();
        list.sort_by(|a, b| js_string_order(&a.name, &b.name));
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
        let result =
            (self.mounted_script.as_deref().or(self.mounted.as_deref())).map(|read| read(name));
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
        let result = if origin.is_remote_client() {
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

    /// Open a mounted resource (`openMounted` in TS): `None` when no
    /// opener is configured or the path does not resolve (TS `null`).
    pub fn open_mounted(
        &mut self,
        path: &str,
        origin: ConsoleOrigin,
    ) -> Result<Option<OpenedResource>, String> {
        self.acquire_read()?;
        let result = if origin.is_remote_client() {
            Err("Remote clients cannot open local mounted files".to_string())
        } else {
            Ok(self.mounted_resource.as_deref().and_then(|open| open(path)))
        };
        self.release_read();
        result
    }

    /// Serialized write (`write` in TS): runs in call order; the
    /// synchronous host executes immediately. A failed operation is
    /// reported to its caller and does not block later writes or reads
    /// (TS keeps `pending.catch(() => undefined)` as the queue).
    pub fn write(&mut self, operation: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        if self.retiring {
            return Err("Configuration reader is retired".to_string());
        }
        operation()
    }

    /// Close the host (`close` in TS): the first call retires the reader
    /// and runs the mounted-retire hook once; later calls report the
    /// first call's outcome (TS returns the same retirement promise).
    /// Synchronous reads and writes have already settled when `close`
    /// can be called, as in TS `Promise.all([settled, this.writes])`.
    pub fn close(&mut self) -> Result<(), String> {
        if self.retiring {
            return match &self.retirement_error {
                Some(error) => Err(error.clone()),
                None => Ok(()),
            };
        }
        self.retiring = true;
        let result = match self.retire_mounted.take() {
            Some(retire) => retire(),
            None => Ok(()),
        };
        if let Err(error) = &result {
            self.retirement_error = Some(error.clone());
        }
        result
    }
}

/// JS string ordering (`a.name < b.name ? -1 : ...` in TS `list`):
/// lexicographic by UTF-16 code unit.
fn js_string_order(left: &str, right: &str) -> std::cmp::Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

/// Script-entry kind valid: seat/product.
pub fn script_entry_kind_valid(kind: &str) -> bool {
    scores::script_entry_kind(kind)
}

/// Startup script scope valid.
pub fn startup_script_scope_valid(scope: &str) -> bool {
    scores::startup_script_scope(scope)
}
