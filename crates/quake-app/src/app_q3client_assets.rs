// NEEDS-LIB-REGISTRATION: pub mod app_q3client_assets; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client assets live layer.
//! Port of `src/app/bootstrap/q3-client/assets.ts`:
//! `registerQ3ModelRequest` / `registerQ3ShaderRequest` path
//! normalization with `DEFAULT_MODEL`/null fallbacks, the
//! `ApplicationQ3Assets` owner (name table, retained synchronous
//! bytes, sound cache, model content/provider records), its
//! `create` name collection and shared synchronous-asset opens,
//! and the `resourceHost` model/skin/shader/world/remap legs with
//! `contentFor` routing. Mount opens, model decoding, shader and
//! font registries, and sound decoding stay behind the
//! [`Q3AssetsHost`] seam, keyed by content id; the caches, error
//! messages, batching, and close state machine are real here.

use std::collections::{HashMap, HashSet};

use quake_content::paths::normalize_resource_path;
use quake_content::q3_ref_entity::{SceneModel, SceneSkin};
use quake_contracts::content::GameFamily;
use quake_contracts::math::Bounds;

/// Default model path (`DEFAULT_MODEL.path` in TS).
pub const DEFAULT_MODEL_PATH: &str = "*default";

/// Synchronous-asset extensions retained at create time.
pub const SYNC_EXTENSIONS: [&str; 7] = [".menu", ".hud", ".txt", ".cfg", ".voice", ".vc", ".h"];

/// Sound prefix for retained sync sounds.
pub const SYNC_SOUND_PREFIX: &str = "sound/";

/// Opens per `Promise.all` batch in `create`.
pub const SYNC_BATCH_SIZE: usize = 32;

/// Player model prefix routed to character content.
pub const PLAYER_MODEL_PREFIX: &str = "models/players/";

/// Weapon model prefixes routed to weapon content.
pub const WEAPON_MODEL_PREFIXES: [&str; 3] =
    ["models/weapons2/", "models/weaphits/", "models/ammo/"];

/// Generated font image edge (`levels: [{ width: 256, height: 256 }]`).
pub const GENERATED_FONT_IMAGE_SIZE: u32 = 256;

/// Generated font image kind (`kind: "rgba8"`).
pub const GENERATED_PICTURE_KIND: &str = "rgba8";

/// Generated font image border color (all zero in TS).
pub const GENERATED_PICTURE_BORDER: [f64; 4] = [0.0, 0.0, 0.0, 0.0];

/// Font export with no content user directory.
pub const FONT_EXPORT_NO_USER_DIR: &str = "Font export requires a content user directory";

/// Stale shader-remap error in `resourceHost`.
pub const REMAP_STALE: &str = "Shader remap belongs to a retired source request";

/// Path validity failure kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathError {
    Invalid,
}

/// Normalize a Q3 resource path (`normalizeResourcePath` in TS):
/// backslashes become slashes; empty, NUL-bearing, drive-prefixed,
/// and empty/`.`/`..` segmented paths are invalid.
pub fn normalize_q3_path(path: &str) -> Result<String, PathError> {
    normalize_resource_path(path).map_err(|_| PathError::Invalid)
}

/// `registerQ3ModelRequest` path leg: `*` paths skip normalization,
/// invalid paths fall back to the default model path.
pub fn register_q3_model_request(path: &str) -> String {
    if path.starts_with('*') {
        return path.to_string();
    }
    match normalize_q3_path(path) {
        Ok(normalized) => normalized,
        Err(_) => DEFAULT_MODEL_PATH.to_string(),
    }
}

/// `registerQ3ShaderRequest` path leg: every path is normalized
/// (no `*` bypass); invalid paths yield no shader.
pub fn register_q3_shader_request(path: &str) -> Option<String> {
    normalize_q3_path(path).ok()
}

/// `registerQ3ModelRequest`: load the normalized (or dynamic `*`)
/// path; an invalid path returns the default model without loading.
/// Load failures propagate.
pub fn register_q3_model_request_load(
    path: &str,
    load: impl FnOnce(&str) -> Result<SceneModel, String>,
) -> Result<SceneModel, String> {
    if path.starts_with('*') {
        return load(path);
    }
    match normalize_resource_path(path) {
        Ok(normalized) => load(&normalized),
        Err(_) => Ok(SceneModel::Default),
    }
}

/// `registerQ3ShaderRequest`: load the normalized path; an invalid
/// path returns `None` without loading. Load failures propagate.
pub fn register_q3_shader_request_load<T>(
    path: &str,
    load: impl FnOnce(&str) -> Result<Option<T>, String>,
) -> Result<Option<T>, String> {
    match normalize_resource_path(path) {
        Ok(normalized) => load(&normalized),
        Err(_) => Ok(None),
    }
}

/// Is a retained path synchronous (menu/hud/txt/cfg/voice/vc/h or sound media)?
pub fn is_sync_asset_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if SYNC_EXTENSIONS.iter().any(|ext| lower.ends_with(ext)) {
        return true;
    }
    lower.starts_with(SYNC_SOUND_PREFIX) && (lower.ends_with(".wav") || lower.ends_with(".ogg"))
}

/// Name table (`has`/`list` over lowercased names, insertion order
/// kept for the synchronous-asset filter, as in a TS `Set`).
#[derive(Clone, Debug, Default)]
pub struct Q3AssetNames {
    names: HashSet<String>,
    order: Vec<String>,
}

impl Q3AssetNames {
    pub fn new() -> Self {
        Self {
            names: HashSet::new(),
            order: Vec::new(),
        }
    }

    pub fn insert(&mut self, path: &str) {
        let lower = path.to_ascii_lowercase();
        if self.names.insert(lower.clone()) {
            self.order.push(lower);
        }
    }

    pub fn has(&self, path: &str) -> bool {
        self.names.contains(&path.to_ascii_lowercase())
    }

    pub fn list(&self, prefix: &str) -> Vec<String> {
        let lower_prefix = prefix.to_ascii_lowercase();
        let mut out: Vec<String> = self
            .names
            .iter()
            .filter(|name| name.starts_with(&lower_prefix))
            .cloned()
            .collect();
        out.sort();
        out
    }

    /// Names in insertion order (`[...names]` spread in TS).
    pub fn in_order(&self) -> &[String] {
        &self.order
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}

/// Redirect class (`contentFor` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3ContentRoute {
    Selected,
    Character,
    Weapon,
}

/// Route a path to its owning content.
pub fn q3_content_route(
    path: &str,
    scope_source: bool,
    character_is_q3: bool,
    has_q3_weapon: bool,
) -> Q3ContentRoute {
    if scope_source {
        return Q3ContentRoute::Selected;
    }
    if path.starts_with(PLAYER_MODEL_PREFIX) && character_is_q3 {
        return Q3ContentRoute::Character;
    }
    if WEAPON_MODEL_PREFIXES
        .iter()
        .any(|prefix| path.starts_with(prefix))
        && has_q3_weapon
    {
        return Q3ContentRoute::Weapon;
    }
    Q3ContentRoute::Selected
}

/// `contentFor` with resolved families: source scope keeps the
/// selected content; player models follow a Q3 character content;
/// weapon models follow the first Q3 weapon content.
pub fn q3_content_for(
    path: &str,
    scope_source: bool,
    selected: &str,
    character: (&str, GameFamily),
    weapons: &[(&str, GameFamily)],
) -> String {
    if scope_source {
        return selected.to_string();
    }
    if path.starts_with(PLAYER_MODEL_PREFIX) && character.1 == GameFamily::Q3 {
        return character.0.to_string();
    }
    if WEAPON_MODEL_PREFIXES
        .iter()
        .any(|prefix| path.starts_with(prefix))
    {
        if let Some((content, _)) = weapons.iter().find(|(_, family)| *family == GameFamily::Q3) {
            return (*content).to_string();
        }
    }
    selected.to_string()
}

/// Sound-name normalization for the sound bank lookup: a leading
/// `#` is stripped without adding the `sound/` prefix, an existing
/// `sound/` prefix is kept, anything else gains it; the result is
/// lowercased. Prefix checks are case-sensitive, as in TS.
pub fn q3_sound_name(name: &str) -> String {
    let path = if let Some(rest) = name.strip_prefix('#') {
        rest.to_string()
    } else if name.starts_with(SYNC_SOUND_PREFIX) {
        name.to_string()
    } else {
        format!("{SYNC_SOUND_PREFIX}{name}")
    };
    path.to_lowercase()
}

/// Retained sync bytes map (`readSync` owner).
pub type RetainedAssets = HashMap<String, Vec<u8>>;

/// Read retained bytes for a path (fail-closed when unretained).
pub fn read_sync(retained: &RetainedAssets, path: &str) -> Result<Vec<u8>, String> {
    let key = path.to_ascii_lowercase();
    retained
        .get(&key)
        .cloned()
        .ok_or_else(|| format!("Q3 source requested an unretained synchronous asset: {path}"))
}

/// `Number.parseFloat`: leading whitespace is skipped, then the
/// longest decimal or `Infinity` prefix is parsed; no prefix is NaN.
pub fn js_parse_float(text: &str) -> f64 {
    let source = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let bytes = source.as_bytes();
    let mut index = 0;
    if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
        index += 1;
    }
    if source[index..].starts_with("Infinity") {
        return if source.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let int_start = index;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    let int_digits = index - int_start;
    let mut fraction_digits = 0;
    if index < bytes.len() && bytes[index] == b'.' {
        index += 1;
        let fraction_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        fraction_digits = index - fraction_start;
    }
    if int_digits == 0 && fraction_digits == 0 {
        return f64::NAN;
    }
    if index < bytes.len() && (bytes[index] == b'e' || bytes[index] == b'E') {
        let mut end = index + 1;
        if end < bytes.len() && (bytes[end] == b'+' || bytes[end] == b'-') {
            end += 1;
        }
        let digits_start = end;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end > digits_start {
            index = end;
        }
    }
    source[..index].parse::<f64>().unwrap_or(f64::NAN)
}

/// Remap time offset: `parseFloat(offset)`, NaN becomes zero.
pub fn remap_time_offset(offset: &str) -> f64 {
    let value = js_parse_float(offset);
    if value.is_nan() {
        0.0
    } else {
        value
    }
}

/// Loose-mount entry path relative to its resolved root (the TS
/// `resolve(...).slice(resolve(root).length + 1)` leg, with
/// backslashes normalized). Lowercasing is the name table's job.
pub fn loose_entry_path(resolved_root: &str, resolved_full: &str) -> String {
    let start = resolved_root.len() + 1;
    let relative = resolved_full.get(start..).unwrap_or("");
    relative.replace('\\', "/")
}

// ---------------------------------------------------------------------------
// ApplicationQ3Assets live owner. TS `ApplicationQ3Assets` over the
// `Q3AssetsHost` seam: `ApplicationAssets` providers/models/world,
// mount plans, shader pictures, font registries, and PCM decoding
// are host objects keyed by content id and opaque tokens here.

/// `create` retention mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Q3AssetsMode {
    /// Retain synchronous script/sound bytes for source guests.
    #[default]
    SourceSync,
    /// Retain nothing at create time for async guests.
    GuestAsync,
}

/// `contentFor` scope.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Q3AssetsScope {
    /// Route player/weapon models through the recipe.
    #[default]
    Selected,
    /// Always serve the owner's own content.
    Source,
}

/// One opened mount resource (`OpenedResource`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3OpenedResource {
    pub reference_id: String,
    pub bytes: Vec<u8>,
}

/// Decoded PCM (`PcmSound` fields; decoding is host-side).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PcmSound {
    pub samples: Vec<i16>,
    pub channels: u16,
    pub sample_rate: u32,
    pub frame_count: usize,
    pub loop_start: Option<usize>,
}

/// A cached sound asset (`SoundAsset` without its reference object).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SoundAsset {
    pub resource: String,
    pub name: String,
    pub pcm: Q3PcmSound,
}

/// One catalog archive with its entry paths, for name collection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3CatalogArchive {
    pub path: String,
    pub entries: Vec<String>,
}

/// One recursive loose-mount listing entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3LooseEntry {
    pub full_path: String,
    pub is_file: bool,
}

/// Loose-mount listing failure: a missing root lists as empty in TS,
/// every other failure aborts `create`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Q3LooseListError {
    Missing,
    Other(String),
}

/// The `assets.model` result facts `resourceHost.model` consumes.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3ModelAssetFact {
    /// `brush-model`: inline index into its world, whose bounds may
    /// be absent (the missing-bounds error leg).
    Brush {
        index: i32,
        bounds: Option<Bounds>,
        resource: String,
    },
    /// Any decoded file model.
    File { resource: String },
}

/// `ShaderRemapResult` in TS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3ShaderRemapResult {
    Committed,
    Unchanged,
    Stale,
}

/// Generated font picture handed to the shader host.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3GeneratedPicture {
    pub name: String,
    pub kind: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub border: [f64; 4],
}

/// Recipe contents `contentFor` routes between, captured when the
/// resource host is built (as the TS closure captures the recipe).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Q3ContentRecipe {
    pub character_content: String,
    pub weapon_contents: Vec<String>,
}

/// `Q3ResourceHost` view: the scene recorder token, the selected
/// provider's zero picture token, and the captured recipe. The
/// model/skin/shader/world/remap legs are owner methods taking
/// this view, mirroring the TS closure captures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3ResourceHostLive {
    pub scene: String,
    pub zero_picture: String,
    pub recipe: Q3ContentRecipe,
}

/// `world()` result: presentation-world model bounds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q3ResourceWorldScene {
    pub models: Vec<Bounds>,
}

/// One `modelContents`/`modelProviders` registration. TS keys both
/// maps by model object; records keep each registration in order
/// and lookups take the most recent equal model.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ModelRecord {
    pub model: SceneModel,
    pub content: String,
    pub provider: String,
}

/// Synchronous paths retained by `create` (empty for async guests).
pub fn synchronous_paths(names_in_order: &[String], mode: Q3AssetsMode) -> Vec<String> {
    if mode == Q3AssetsMode::GuestAsync {
        return Vec::new();
    }
    names_in_order
        .iter()
        .filter(|path| is_sync_asset_path(path))
        .cloned()
        .collect()
}

/// `Cannot export generated font ${name}`.
pub fn font_export_open_error(name: &str) -> String {
    format!("Cannot export generated font {name}")
}

/// `Incomplete generated font export ${name}`.
pub fn font_export_incomplete_error(name: &str) -> String {
    format!("Incomplete generated font export {name}")
}

/// `Missing inline model bounds ${path}`.
pub fn missing_inline_bounds_error(path: &str) -> String {
    format!("Missing inline model bounds {path}")
}

/// Unretained synchronous-asset error (`readSync`).
pub fn unretained_sync_error(path: &str) -> String {
    format!("Q3 source requested an unretained synchronous asset: {path}")
}

/// Console print callback held by the owner.
pub type Q3PrintFn = Box<dyn Fn(&str)>;

/// Live `saveFontData` predicate held by the owner.
pub type Q3SaveFontDataFn = Box<dyn Fn() -> bool>;

/// `create` arguments beyond the host and callbacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3AssetsCreate {
    pub content: String,
    /// Identity of the selected provider's mount-plan object; owners
    /// sharing it share opened synchronous bytes.
    pub mounts_key: String,
    /// Whether the content product has a user directory (the
    /// writable font-export store exists only then).
    pub has_user_content: bool,
    pub mode: Q3AssetsMode,
    pub scope: Q3AssetsScope,
}

impl Q3AssetsCreate {
    pub fn new(content: &str, mounts_key: &str) -> Self {
        Self {
            content: content.to_string(),
            mounts_key: mounts_key.to_string(),
            has_user_content: false,
            mode: Q3AssetsMode::SourceSync,
            scope: Q3AssetsScope::Selected,
        }
    }
}

/// Host seam for providers, mounts, shaders, fonts, and decoding.
/// Picture/scene values are opaque host tokens; `content` selects
/// the provider (`assets.provider(content)`) whose mounts and
/// shaders serve the call, as in TS.
pub trait Q3AssetsHost {
    /// `assets.provider(content)` resolution.
    fn ensure_provider(&mut self, _content: &str) -> Result<(), String> {
        Ok(())
    }
    /// `provider.mounts.open(path)`; `None` is an absent asset.
    fn mounts_open(
        &mut self,
        content: &str,
        path: &str,
    ) -> Result<Option<Q3OpenedResource>, String>;
    /// `provider.mounts.resolve(path) !== null`.
    fn mounts_resolve(&mut self, content: &str, path: &str) -> Result<bool, String>;
    /// `assets.model(content, path)` facts.
    fn model_asset(&mut self, content: &str, path: &str) -> Result<Q3ModelAssetFact, String>;
    /// `provider.shaders.registerSourcePicture(path, mip)` picture
    /// token for a content's provider.
    fn register_source_picture(
        &mut self,
        content: &str,
        path: &str,
        mip: bool,
    ) -> Result<Option<String>, String>;
    /// `catalog.product(content).expectation.family`.
    fn product_family(&mut self, content: &str) -> Result<GameFamily, String>;
    /// `decodeSoundBytes(bytes, path)`.
    fn decode_sound(&mut self, bytes: &[u8], path: &str) -> Result<Q3PcmSound, String>;
    /// `assets.world.remapShader` over the selected provider's
    /// shaders; `current` is the owner's open state at call time.
    fn world_remap_shader(
        &mut self,
        original: &str,
        replacement: &str,
        time_offset: f64,
        source_content: &str,
        current: bool,
    ) -> Result<Q3ShaderRemapResult, String>;
    /// `assets.world.map.models` bounds. The default reports the
    /// not-loaded world, as the TS `world` getter throws.
    fn world_models(&mut self) -> Result<Vec<Bounds>, String> {
        Err(crate::app_assets::WORLD_NOT_LOADED.to_string())
    }
    /// `provider.shaders.registerPicture(path)` picture token.
    fn register_picture(&mut self, _content: &str, path: &str) -> String {
        path.to_string()
    }
    /// `provider.shaders.registerGeneratedPicture` picture token.
    fn register_generated_picture(
        &mut self,
        _content: &str,
        picture: &Q3GeneratedPicture,
    ) -> String {
        picture.name.clone()
    }
    /// `provider.shaders.sourceDefaultPicture` token.
    fn source_default_picture(&mut self, _content: &str) -> String {
        String::new()
    }
    /// Archive paths in the selected provider's mount plan.
    fn mount_archive_paths(&mut self, _content: &str) -> Vec<String> {
        Vec::new()
    }
    /// Every catalog product archive, for name collection.
    fn catalog_archives(&mut self) -> Vec<Q3CatalogArchive> {
        Vec::new()
    }
    /// Resolved loose-mount roots in the selected mount plan.
    fn loose_mount_roots(&mut self, _content: &str) -> Vec<String> {
        Vec::new()
    }
    /// Recursive loose listing with resolved full paths.
    fn list_loose_files(&mut self, _root: &str) -> Result<Vec<Q3LooseEntry>, Q3LooseListError> {
        Ok(Vec::new())
    }
    /// `UserFileStore.open(name, "write", print)` handle token.
    fn open_font_write(&mut self, _name: &str, _print: &dyn Fn(&str)) -> Option<String> {
        None
    }
    /// Font file `write` byte count for an opened handle.
    fn write_font(&mut self, _handle: &str, _bytes: &[u8]) -> Result<usize, String> {
        Ok(0)
    }
    /// Font file `close` (always run, as the TS `finally` leg).
    fn close_font(&mut self, _handle: &str) {}
}

/// Shared synchronous opens (`sharedSynchronousAssets` in TS, a
/// `WeakMap` keyed by mount-plan object): owners of one plan share
/// opened bytes instead of each reading them again. A failed open
/// is evicted so the next owner retries, exactly like the TS
/// rejection handler deleting its pending entry.
#[derive(Clone, Debug, Default)]
pub struct SharedSyncAssets {
    tables: HashMap<String, HashMap<String, Option<Q3OpenedResource>>>,
}

impl SharedSyncAssets {
    pub fn new() -> Self {
        Self::default()
    }

    /// Open through the plan's shared table, caching successes
    /// (including absent results) and propagating failures uncached.
    pub fn open_shared(
        &mut self,
        host: &mut impl Q3AssetsHost,
        mounts_key: &str,
        content: &str,
        path: &str,
    ) -> Result<Option<Q3OpenedResource>, String> {
        if let Some(opened) = self
            .tables
            .get(mounts_key)
            .and_then(|table| table.get(path))
        {
            return Ok(opened.clone());
        }
        let opened = host.mounts_open(content, path)?;
        self.tables
            .entry(mounts_key.to_string())
            .or_default()
            .insert(path.to_string(), opened.clone());
        Ok(opened)
    }

    /// Plans with a shared table (diagnostics).
    pub fn plan_count(&self) -> usize {
        self.tables.len()
    }
}

/// `ApplicationQ3Assets`: retained bytes, sound cache, name table,
/// and model records for one content provider. The sound bank's
/// synchronous loader is [`Self::sound_asset`]; the font registries
/// live host-side behind the picture/generated/font-write legs,
/// with their closed flags tracked here for `close`.
pub struct ApplicationQ3Assets {
    content: String,
    scope: Q3AssetsScope,
    print_fn: Q3PrintFn,
    save_font_data_fn: Q3SaveFontDataFn,
    has_user_content: bool,
    closed: bool,
    fonts_closed: bool,
    font_reader_closed: bool,
    retained: HashMap<String, Q3OpenedResource>,
    sounds: HashMap<String, Q3SoundAsset>,
    names: Q3AssetNames,
    models: Vec<Q3ModelRecord>,
}

impl ApplicationQ3Assets {
    /// `ApplicationQ3Assets.create`: resolve the provider, collect
    /// archive and loose names for the selected mount plan, then
    /// retain synchronous assets in batches of 32 through the
    /// plan-shared open table.
    pub fn create(
        host: &mut impl Q3AssetsHost,
        shared: &mut SharedSyncAssets,
        options: Q3AssetsCreate,
        print_fn: Q3PrintFn,
        save_font_data_fn: Q3SaveFontDataFn,
    ) -> Result<Self, String> {
        host.ensure_provider(&options.content)?;
        let mut result = Self {
            content: options.content.clone(),
            scope: options.scope,
            print_fn,
            save_font_data_fn,
            has_user_content: options.has_user_content,
            closed: false,
            fonts_closed: false,
            font_reader_closed: false,
            retained: HashMap::new(),
            sounds: HashMap::new(),
            names: Q3AssetNames::new(),
            models: Vec::new(),
        };
        let archives: HashSet<String> = host
            .mount_archive_paths(&options.content)
            .into_iter()
            .collect();
        for archive in host.catalog_archives() {
            if archives.contains(&archive.path) {
                for entry in &archive.entries {
                    result.names.insert(entry);
                }
            }
        }
        for root in host.loose_mount_roots(&options.content) {
            let entries = match host.list_loose_files(&root) {
                Ok(entries) => entries,
                Err(Q3LooseListError::Missing) => continue,
                Err(Q3LooseListError::Other(error)) => return Err(error),
            };
            for entry in &entries {
                if entry.is_file {
                    let path = loose_entry_path(&root, &entry.full_path);
                    result.names.insert(&path);
                }
            }
        }
        let synchronous = synchronous_paths(result.names.in_order(), options.mode);
        for batch in synchronous.chunks(SYNC_BATCH_SIZE) {
            for path in batch {
                let opened =
                    shared.open_shared(host, &options.mounts_key, &options.content, path)?;
                if let Some(opened) = opened {
                    result.retained.insert(path.clone(), opened);
                }
            }
        }
        Ok(result)
    }

    /// The owner's selected content (its provider identity).
    pub fn content(&self) -> &str {
        &self.content
    }

    /// The `contentFor` scope this owner was created with.
    pub fn scope(&self) -> Q3AssetsScope {
        self.scope
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn fonts_closed(&self) -> bool {
        self.fonts_closed
    }

    pub fn font_reader_closed(&self) -> bool {
        self.font_reader_closed
    }

    /// Whether font export has a writable user directory.
    pub fn has_user_content(&self) -> bool {
        self.has_user_content
    }

    /// The live `saveFontData` predicate value.
    pub fn save_font_data(&self) -> bool {
        (self.save_font_data_fn)()
    }

    pub fn retained_len(&self) -> usize {
        self.retained.len()
    }

    pub fn sound_len(&self) -> usize {
        self.sounds.len()
    }

    /// Model registrations in registration order.
    pub fn model_records(&self) -> &[Q3ModelRecord] {
        &self.models
    }

    /// `modelContents` lookup (most recent equal model).
    pub fn model_content(&self, model: &SceneModel) -> Option<&str> {
        self.models
            .iter()
            .rev()
            .find(|record| &record.model == model)
            .map(|record| record.content.as_str())
    }

    /// `modelProviders` lookup (most recent equal model).
    pub fn model_provider(&self, model: &SceneModel) -> Option<&str> {
        self.models
            .iter()
            .rev()
            .find(|record| &record.model == model)
            .map(|record| record.provider.as_str())
    }

    /// `has`: lowercased membership in the collected name table.
    pub fn has(&self, path: &str) -> bool {
        self.names.has(path)
    }

    /// `list`: sorted names under a lowercased prefix.
    pub fn list(&self, prefix: &str) -> Vec<String> {
        self.names.list(prefix)
    }

    /// `read`: opened bytes, or empty for an absent asset.
    pub fn read(&mut self, host: &mut impl Q3AssetsHost, path: &str) -> Result<Vec<u8>, String> {
        Ok(self
            .open(host, path)?
            .map(|opened| opened.bytes)
            .unwrap_or_default())
    }

    /// `readFileLength`: byte length, or -1 for an absent asset.
    pub fn read_file_length(
        &mut self,
        host: &mut impl Q3AssetsHost,
        path: &str,
    ) -> Result<i64, String> {
        Ok(self
            .open(host, path)?
            .map(|opened| opened.bytes.len() as i64)
            .unwrap_or(-1))
    }

    /// `readSync`: retained bytes only; unretained paths fail.
    pub fn read_sync(&self, path: &str) -> Result<Vec<u8>, String> {
        let key = path.to_lowercase();
        self.retained
            .get(&key)
            .map(|opened| opened.bytes.clone())
            .ok_or_else(|| unretained_sync_error(path))
    }

    /// Private `open`: retained hits win; misses open through the
    /// selected provider's mounts with the path as given and are
    /// retained under its lowercased key.
    fn open(
        &mut self,
        host: &mut impl Q3AssetsHost,
        path: &str,
    ) -> Result<Option<Q3OpenedResource>, String> {
        let key = path.to_lowercase();
        if let Some(prior) = self.retained.get(&key) {
            return Ok(Some(prior.clone()));
        }
        let content = self.content.clone();
        let opened = host.mounts_open(&content, path)?;
        if let Some(opened) = &opened {
            self.retained.insert(key, opened.clone());
        }
        Ok(opened)
    }

    /// Private `sound` (the presentation bank's synchronous loader):
    /// decode retained bytes once per normalized name; unretained
    /// names yield `None` and stay uncached.
    pub fn sound_asset(
        &mut self,
        host: &mut impl Q3AssetsHost,
        name: &str,
    ) -> Result<Option<Q3SoundAsset>, String> {
        let path = q3_sound_name(name);
        if let Some(prior) = self.sounds.get(&path) {
            return Ok(Some(prior.clone()));
        }
        let Some(opened) = self.retained.get(&path).cloned() else {
            return Ok(None);
        };
        let sound = Q3SoundAsset {
            resource: opened.reference_id.clone(),
            name: path.clone(),
            pcm: host.decode_sound(&opened.bytes, &path)?,
        };
        self.sounds.insert(path, sound.clone());
        Ok(Some(sound))
    }

    /// `contentFor` with live catalog family lookups, consulted
    /// only inside the matching prefix branch, as in TS.
    pub fn content_for(
        &self,
        host: &mut impl Q3AssetsHost,
        recipe: &Q3ContentRecipe,
        path: &str,
    ) -> Result<String, String> {
        if self.scope == Q3AssetsScope::Source {
            return Ok(self.content.clone());
        }
        if path.starts_with(PLAYER_MODEL_PREFIX) {
            let content = recipe.character_content.clone();
            if host.product_family(&content)? == GameFamily::Q3 {
                return Ok(content);
            }
        }
        if WEAPON_MODEL_PREFIXES
            .iter()
            .any(|prefix| path.starts_with(prefix))
        {
            for weapon in &recipe.weapon_contents {
                if host.product_family(weapon)? == GameFamily::Q3 {
                    return Ok(weapon.clone());
                }
            }
        }
        Ok(self.content.clone())
    }

    /// `resourceHost(scene)`: capture the scene token, the selected
    /// provider's zero picture, and the recipe for the host legs.
    pub fn resource_host(
        &mut self,
        host: &mut impl Q3AssetsHost,
        scene: &str,
        recipe: Q3ContentRecipe,
    ) -> Q3ResourceHostLive {
        let content = self.content.clone();
        Q3ResourceHostLive {
            scene: scene.to_string(),
            zero_picture: host.source_default_picture(&content),
            recipe,
        }
    }

    /// Resource-host `model`: normalize-or-default outside, then
    /// route, resolve, and load inside (see [`Self::load_model`]).
    pub fn host_model(
        &mut self,
        host: &mut impl Q3AssetsHost,
        view: &Q3ResourceHostLive,
        path: &str,
    ) -> Result<SceneModel, String> {
        register_q3_model_request_load(path, |valid| self.load_model(host, view, valid))
    }

    fn load_model(
        &mut self,
        host: &mut impl Q3AssetsHost,
        view: &Q3ResourceHostLive,
        path: &str,
    ) -> Result<SceneModel, String> {
        let content = self.content_for(host, &view.recipe, path)?;
        host.ensure_provider(&content)?;
        if !path.starts_with('*') && !host.mounts_resolve(&content, path)? {
            return Ok(SceneModel::Default);
        }
        let model = match host.model_asset(&content, path)? {
            Q3ModelAssetFact::Brush { index, bounds, .. } => {
                let bounds = bounds.ok_or_else(|| missing_inline_bounds_error(path))?;
                SceneModel::Inline {
                    path: path.to_string(),
                    index,
                    bounds: (bounds.min, bounds.max),
                }
            }
            Q3ModelAssetFact::File { resource } => SceneModel::Loaded {
                path: path.to_string(),
                resource,
            },
        };
        self.models.push(Q3ModelRecord {
            model: model.clone(),
            content: content.clone(),
            provider: content,
        });
        Ok(model)
    }

    /// Resource-host `skin`: open through the routed provider with
    /// the path as given (no normalization) and parse its text as
    /// skin surfaces; absent files yield `None`.
    pub fn host_skin(
        &mut self,
        host: &mut impl Q3AssetsHost,
        view: &Q3ResourceHostLive,
        path: &str,
    ) -> Result<Option<SceneSkin>, String> {
        let content = self.content_for(host, &view.recipe, path)?;
        host.ensure_provider(&content)?;
        let Some(opened) = host.mounts_open(&content, path)? else {
            return Ok(None);
        };
        let text = String::from_utf8_lossy(&opened.bytes);
        let surfaces = quake_formats::md3::parse_skin(&text)?
            .into_iter()
            .map(|surface| (surface.name, surface.shader))
            .collect();
        Ok(Some(SceneSkin {
            path: path.to_string(),
            surfaces,
        }))
    }

    /// Resource-host `shader`: normalize-or-null outside, then
    /// register through the selected provider's shaders.
    pub fn host_shader(
        &mut self,
        host: &mut impl Q3AssetsHost,
        path: &str,
        mip: bool,
    ) -> Result<Option<String>, String> {
        let content = self.content.clone();
        register_q3_shader_request_load(path, |valid| {
            host.register_source_picture(&content, valid, mip)
        })
    }

    /// Resource-host `world`: the presentation world's model bounds.
    pub fn host_world(
        &mut self,
        host: &mut impl Q3AssetsHost,
    ) -> Result<Q3ResourceWorldScene, String> {
        Ok(Q3ResourceWorldScene {
            models: host.world_models()?,
        })
    }

    /// Resource-host `remapShader`: parse the offset, remap through
    /// the selected provider, and reject stale generations.
    pub fn host_remap_shader(
        &mut self,
        host: &mut impl Q3AssetsHost,
        original: &str,
        replacement: &str,
        offset: &str,
    ) -> Result<(), String> {
        let time_offset = remap_time_offset(offset);
        let content = self.content.clone();
        let outcome =
            host.world_remap_shader(original, replacement, time_offset, &content, !self.closed)?;
        if outcome == Q3ShaderRemapResult::Stale {
            return Err(REMAP_STALE.to_string());
        }
        Ok(())
    }

    /// Font picture leg shared by both registries:
    /// `provider.shaders.registerPicture(path)`.
    pub fn register_font_picture(&self, host: &mut impl Q3AssetsHost, path: &str) -> String {
        host.register_picture(&self.content, path)
    }

    /// Generated font image leg: a 256x256 `rgba8` picture with a
    /// zero border, registered through the selected provider.
    pub fn register_font_image(
        &self,
        host: &mut impl Q3AssetsHost,
        name: &str,
        rgba: Vec<u8>,
    ) -> String {
        let picture = Q3GeneratedPicture {
            name: name.to_string(),
            kind: GENERATED_PICTURE_KIND.to_string(),
            width: GENERATED_FONT_IMAGE_SIZE,
            height: GENERATED_FONT_IMAGE_SIZE,
            rgba,
            border: GENERATED_PICTURE_BORDER,
        };
        host.register_generated_picture(&self.content, &picture)
    }

    /// Generated font export (`writeFile`): requires a user
    /// directory, writes completely, and always closes the file.
    pub fn export_font(
        &self,
        host: &mut impl Q3AssetsHost,
        name: &str,
        bytes: &[u8],
    ) -> Result<(), String> {
        if !self.has_user_content {
            return Err(FONT_EXPORT_NO_USER_DIR.to_string());
        }
        let handle = host
            .open_font_write(name, &*self.print_fn)
            .ok_or_else(|| font_export_open_error(name))?;
        let written = host.write_font(&handle, bytes);
        host.close_font(&handle);
        let written = written?;
        if written != bytes.len() {
            return Err(font_export_incomplete_error(name));
        }
        Ok(())
    }

    /// `close`: seal the owner, close the font registries, and drop
    /// retained bytes, sounds, and model records. Names remain.
    pub fn close(&mut self) {
        self.closed = true;
        self.fonts_closed = true;
        self.font_reader_closed = true;
        self.retained.clear();
        self.sounds.clear();
        self.models.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_request_fallbacks() {
        assert_eq!(
            register_q3_model_request("models/players/visor.md3"),
            "models/players/visor.md3"
        );
        assert_eq!(register_q3_model_request("*dynamic"), "*dynamic");
        assert_eq!(register_q3_model_request(""), DEFAULT_MODEL_PATH);
        assert_eq!(register_q3_model_request("../escape"), DEFAULT_MODEL_PATH);
        assert_eq!(register_q3_model_request("/abs/path"), DEFAULT_MODEL_PATH);
    }

    #[test]
    fn shader_request_fallbacks() {
        assert_eq!(
            register_q3_shader_request("gfx/foo.tga"),
            Some("gfx/foo.tga".to_string())
        );
        assert_eq!(register_q3_shader_request(""), None);
    }

    #[test]
    fn sync_extension_gate() {
        assert!(is_sync_asset_path("menu.cfg"));
        assert!(is_sync_asset_path("sound/weapons/rocket.wav"));
        assert!(is_sync_asset_path("sound/x.ogg"));
        assert!(!is_sync_asset_path("models/players/visor.md3"));
        // TS filters by extension /\.(menu|hud|txt|cfg|voice|vc|h)$/i so sound/x.txt is sync via .txt
        assert!(is_sync_asset_path("sound/x.txt"));
    }

    #[test]
    fn names_has_and_list() {
        let mut names = Q3AssetNames::new();
        names.insert("Sound/WeapShot.wav");
        names.insert("menu.cfg");
        assert!(names.has("sound/weapshot.wav"));
        assert!(!names.has("other"));
        assert_eq!(names.list("sound/").len(), 1);
        assert_eq!(names.list("").len(), 2);
    }

    #[test]
    fn content_route_matrix() {
        assert_eq!(
            q3_content_route("models/players/a.md3", true, true, true),
            Q3ContentRoute::Selected
        );
        assert_eq!(
            q3_content_route("models/players/a.md3", false, true, true),
            Q3ContentRoute::Character
        );
        assert_eq!(
            q3_content_route("models/weapons2/a.md3", false, false, true),
            Q3ContentRoute::Weapon
        );
        assert_eq!(
            q3_content_route("models/weapons2/a.md3", false, false, false),
            Q3ContentRoute::Selected
        );
        assert_eq!(
            q3_content_route("gfx/x.tga", false, true, true),
            Q3ContentRoute::Selected
        );
        // TS `#` strips without adding the sound/ prefix.
        assert_eq!(q3_sound_name("#weapons/rocket.wav"), "weapons/rocket.wav");
        assert_eq!(q3_sound_name("sound/x.wav"), "sound/x.wav");
        assert_eq!(q3_sound_name("x.wav"), "sound/x.wav");
    }
}
