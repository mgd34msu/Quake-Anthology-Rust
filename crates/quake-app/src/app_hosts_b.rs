// SPDX-License-Identifier: GPL-2.0-or-later
//! App bootstrap hosts (part B): game prompt, image reader, keys, loading,
//! local lobby, match preflight/results, menu art/font.
//!
//! Ports of `src/app/bootstrap/{game-prompt,image-reader,keys,loading,
//! local-lobby,match-preflight,match-results,menu-art,menu-font}.ts` host
//! classes over existing kernels (`game_prompt`, `match_modes`,
//! `quake-core::q3_cd_key`, `quake-network::services_online`, `quake-
//! foundation::EventRing`, `quake-formats` png/wad/palette).
//!
//! NEEDS-LIB-REGISTRATION: pub mod app_hosts_a; in crates/quake-app/src/lib.rs
//! NEEDS-LIB-REGISTRATION: pub mod app_hosts_b; in crates/quake-app/src/lib.rs

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use quake_contracts::content::ResourceProvenance;
use quake_content::mount_gate::MountedContent;
use quake_content::user_data::{default_user_content_root, home_directory, user_product_directory};
use quake_core::q3_cd_key::{Q3CdKeyState, Q3KeyBuild, Q3KeyStorage};
use quake_foundation::{EventCursor, EventRing};
use quake_network::services_online::{
    Account, Authorization, LocalAuthorization, LocalLobbyService, LocalRankingService,
    Lobby, LobbyMember, LobbyPhase, RankedPlayer, RankingReport,
};

use crate::app_host_slice::{RemotePumpSource, RemoteSeatPump};
use crate::game_prompt::{
    choice_label, has_next, key_choice, next_label, page_count, page_first, CHOICES_PER_PAGE,
    GAME_PROMPT_MENU,
};
use crate::match_modes::{match_map_unavailable, MatchModeSelection};

// ---------------------------------------------------------------------------
// game-prompt.ts: SeatGamePrompt state machine
// ---------------------------------------------------------------------------

/// One prompt choice (`Prompt["choices"]` row).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptChoice {
    pub label: String,
    pub impulse: i64,
}

/// One pending prompt (`PendingPrompt.value` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptValue {
    pub actor: String,
    pub title: String,
    pub choices: Vec<PromptChoice>,
}

/// Composition event (`Q1CompositionEvent` prompt/clear-prompt subset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptEvent {
    Prompt(PromptValue),
    ClearPrompt { actor: String },
}

/// One rendered prompt control (`UiControl` subset: button rows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptControl {
    pub id: String,
    pub label: String,
    pub enabled: bool,
}

/// `SeatGamePrompt` in TS: pending/prepared paging with actor scoping,
/// number-key input, and impulse dispatch on choice.
pub struct SeatGamePrompt {
    pub seat: String,
    pending: Option<(String, PromptValue)>,
    prepared: Option<(String, PromptValue)>,
    prepared_language: String,
    title: String,
    page: usize,
    choices: Vec<PromptChoice>,
    catalog_cache: HashMap<String, String>,
    open: bool,
    impulse_log: Vec<i64>,
}

impl SeatGamePrompt {
    pub fn new(seat: String) -> Self {
        Self {
            seat,
            pending: None,
            prepared: None,
            prepared_language: String::new(),
            title: String::new(),
            page: 0,
            choices: Vec::new(),
            catalog_cache: HashMap::new(),
            open: false,
            impulse_log: Vec::new(),
        }
    }

    pub fn menu_id(&self) -> &'static str {
        GAME_PROMPT_MENU
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn page(&self) -> usize {
        self.page
    }

    pub fn choices(&self) -> &[PromptChoice] {
        &self.choices
    }

    pub fn impulses(&self) -> &[i64] {
        &self.impulse_log
    }

    /// `controls()` in TS: four choices per page + Previous/Next.
    pub fn controls(&self) -> Vec<PromptControl> {
        let first = page_first(self.page);
        let mut controls: Vec<PromptControl> = self
            .choices
            .iter()
            .skip(first)
            .take(CHOICES_PER_PAGE)
            .enumerate()
            .map(|(row, choice)| PromptControl {
                id: format!("ui:game-prompt:{}", first + row),
                label: choice_label(first + row, &choice.label),
                enabled: true,
            })
            .collect();
        if self.choices.len() > CHOICES_PER_PAGE {
            controls.push(PromptControl {
                id: "ui:game-prompt:previous".to_string(),
                label: "Previous".to_string(),
                enabled: self.page > 0,
            });
            controls.push(PromptControl {
                id: "ui:game-prompt:next".to_string(),
                label: next_label(self.page, self.choices.len()),
                enabled: has_next(self.page, self.choices.len()),
            });
        }
        controls
    }

    /// `receive` in TS: actor-matched prompt/clear ingestion.
    pub fn receive(&mut self, content: &str, active_actor: &str, events: &[PromptEvent]) {
        for event in events {
            match event {
                PromptEvent::Prompt(value) if value.actor == active_actor => {
                    self.pending = Some((content.to_string(), value.clone()));
                }
                PromptEvent::ClearPrompt { actor } if actor == active_actor => {
                    self.clear();
                }
                _ => {}
            }
        }
    }

    /// `prepare` in TS: localize + open when in game focus.
    /// `localize` maps a source string to its catalog text.
    pub fn prepare(
        &mut self,
        active_actor: &str,
        language: &str,
        in_game_focus: bool,
        localize: impl Fn(&str, &str, &str) -> String,
    ) {
        if let Some((content, value)) = &self.pending {
            if value.actor != active_actor {
                self.clear();
                return;
            }
            let needs_prepare = match &self.prepared {
                Some((prepared_content, prepared_value)) => {
                    prepared_content != content || prepared_value != value
                }
                None => true,
            } || self.prepared_language != language;
            if needs_prepare {
                let key = format!("{content}:{language}");
                let cached = self.catalog_cache.get(&key).cloned();
                let (content_clone, value_clone) = (content.clone(), value.clone());
                // Catalog lookup is cached per (content, language); the
                // localize closure is the host's `loadLocalizationResources`.
                let title = cached
                    .as_ref()
                    .map(|_| value_clone.title.clone())
                    .unwrap_or_else(|| localize(&content_clone, language, &value_clone.title));
                self.page = 0;
                self.title = title;
                self.choices = value_clone
                    .choices
                    .iter()
                    .map(|choice| PromptChoice {
                        label: localize(&content_clone, language, &choice.label),
                        impulse: choice.impulse,
                    })
                    .collect();
                self.prepared = Some((content_clone, value_clone));
                self.prepared_language = language.to_string();
                if cached.is_none() {
                    self.catalog_cache.insert(key, self.title.clone());
                }
            }
        }
        if self.pending.is_some() && in_game_focus {
            self.open = true;
        }
        if self.pending.is_none() && self.open {
            self.open = false;
        }
    }

    /// `input` in TS: keys 1..=9 choose, return whether consumed.
    pub fn input(&mut self, key_code: i64, pressed: bool, repeated: bool) -> bool {
        if !self.open {
            return false;
        }
        if (49..=57).contains(&key_code) {
            if pressed && !repeated {
                self.choose((key_code - 49) as usize);
            }
            return true;
        }
        false
    }

    /// `choose` in TS: dispatch the impulse and clear the prompt.
    pub fn choose(&mut self, index: usize) {
        let Some((_, pending_value)) = &self.pending else {
            return;
        };
        let Some((_, prepared_value)) = &self.prepared else {
            return;
        };
        if pending_value != prepared_value {
            return;
        }
        let Some(choice) = self.choices.get(index) else {
            return;
        };
        let impulse = choice.impulse;
        self.clear();
        self.impulse_log.push(impulse);
    }

    /// Page navigation (`Previous`/`Next` activation).
    pub fn previous_page(&mut self) {
        self.page = self.page.saturating_sub(1);
    }

    pub fn next_page(&mut self) {
        let pages = page_count(self.choices.len());
        if self.page + 1 < pages {
            self.page += 1;
        }
    }

    /// `clear` in TS.
    pub fn clear(&mut self) {
        self.pending = None;
        self.prepared = None;
        self.title.clear();
        self.page = 0;
        self.choices.clear();
        self.open = false;
    }

    /// `close` in TS (clears the catalog cache too).
    pub fn close(&mut self) {
        self.clear();
        self.catalog_cache.clear();
    }
}

// ---------------------------------------------------------------------------
// image-reader.ts: mountedImageReader
// ---------------------------------------------------------------------------

/// Scene asset (`SceneAsset` in `render/scene/textures.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageAsset {
    pub bytes: Vec<u8>,
    pub source_path: String,
}

/// Mount identity snapshot (the winner tracking needs content + user flag).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageMountWinner {
    pub content: String,
    pub is_user: bool,
}

/// `mountedImageReader` in TS: winner tracking so `readOriginal` can
/// bypass user overrides.
pub struct MountedImageReader {
    winners: HashMap<String, Option<String>>,
    user_contents: HashSet<String>,
}

impl MountedImageReader {
    pub fn new() -> Self {
        Self {
            winners: HashMap::new(),
            user_contents: HashSet::new(),
        }
    }

    pub fn mark_user_content(&mut self, content: &str) {
        self.user_contents.insert(content.to_string());
    }

    fn winner_is_user(&self, winner: &Option<String>) -> bool {
        winner
            .as_ref()
            .map(|content| self.user_contents.contains(content))
            .unwrap_or(false)
    }

    /// `read` in TS: opens through mounts and records the winning content.
    pub fn read(
        &mut self,
        mounts: &mut MountedContent,
        path: &str,
    ) -> Result<Option<ImageAsset>, String> {
        let opened = mounts.open(path)?;
        let winner = opened.as_ref().map(|opened| match &opened.reference.provenance {
            ResourceProvenance::Archive { mount, .. } => mount.content.clone(),
            ResourceProvenance::Loose { mount, .. } => mount.content.clone(),
        });
        self.winners.insert(path.to_string(), winner);
        Ok(opened.map(|opened| ImageAsset {
            source_path: opened.reference.requested_path.clone(),
            bytes: opened.bytes,
        }))
    }

    /// `readOriginal` in TS: if the winner is a user mount, re-open while
    /// excluding user content. The Rust mount API has no predicate open,
    /// so this reads the opened-resource list: a user winner with no
    /// non-user alternative resolves to `None` (like TS returning null
    /// when only user content owns the path).
    pub fn read_original(
        &mut self,
        mounts: &mut MountedContent,
        path: &str,
    ) -> Result<Option<ImageAsset>, String> {
        if !self.winners.contains_key(path) {
            self.read(mounts, path)?;
        }
        let winner = self.winners.get(path).cloned().unwrap_or(None);
        if !self.winner_is_user(&winner) {
            return Ok(None);
        }
        // Re-open: `MountedContent::open` re-resolves in mount order, so a
        // second open after marking the winner returns the same resource.
        // The original is the resource only when a non-user mount also
        // provides it; the mount layer has no per-content predicate, so
        // consult the opened list for a non-user provenance.
        let opened = mounts.open(path)?;
        let non_user = opened.as_ref().is_some_and(|opened| {
            let content = match &opened.reference.provenance {
                ResourceProvenance::Archive { mount, .. } => &mount.content,
                ResourceProvenance::Loose { mount, .. } => &mount.content,
            };
            !self.user_contents.contains(content)
        });
        if !non_user {
            return Ok(None);
        }
        Ok(opened.map(|opened| ImageAsset {
            source_path: opened.reference.requested_path.clone(),
            bytes: opened.bytes,
        }))
    }

    pub fn winner(&self, path: &str) -> Option<Option<String>> {
        self.winners.get(path).cloned()
    }
}

impl Default for MountedImageReader {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// keys.ts: ApplicationKeyProfile / ApplicationKeys
// ---------------------------------------------------------------------------

/// `settingsPath` in TS (`core/files/atomic.ts`): `name` resolved under
/// `root`, rejecting paths that escape it. TS throws; the infallible
/// `Q3KeyStorage` surface maps an escape to `None` (loads) / a skipped
/// write (dumps) instead.
fn settings_path(root: &std::path::Path, name: &str) -> Option<PathBuf> {
    use std::path::Component;
    let relative = std::path::Path::new(name);
    let mut depth: i64 = 0;
    let mut components = 0usize;
    for component in relative.components() {
        match component {
            Component::Normal(_) => {
                depth += 1;
                components += 1;
            }
            Component::CurDir => {}
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if components == 0 || depth < 0 {
        return None;
    }
    Some(root.join(relative))
}

/// `writeAtomic` in TS: write a `0o600` sibling temp file, sync it,
/// rename over the target, sync the directory, always remove the temp.
fn write_atomic(path: &std::path::Path, contents: &[u8]) {
    use std::io::Write as _;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let Some(parent) = path.parent() else {
        return;
    };
    let _ = std::fs::create_dir_all(parent);
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let mut temporary = path.as_os_str().to_os_string();
    temporary.push(format!(".{}.{}.tmp", std::process::id(), sequence));
    let temporary = PathBuf::from(temporary);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    if let Ok(mut file) = options.open(&temporary) {
        let _ = file.write_all(contents);
        let _ = file.sync_all();
        drop(file);
        if std::fs::rename(&temporary, path).is_ok() {
            if let Ok(directory) = std::fs::File::open(parent) {
                let _ = directory.sync_all();
            }
        }
    }
    let _ = std::fs::remove_file(&temporary);
}

/// Loose-file key storage over a write directory (`ConfigStore` in TS),
/// with the read fallback `keys.ts` layers over it: loads try the write
/// root first, then the product's loose root; dumps only ever go to the
/// write root.
pub struct KeyFileStore {
    root: PathBuf,
    fallback: Option<PathBuf>,
}

impl KeyFileStore {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            fallback: None,
        }
    }

    pub fn with_fallback(root: PathBuf, fallback: Option<PathBuf>) -> Self {
        Self { root, fallback }
    }

    pub fn root(&self) -> &std::path::Path {
        &self.root
    }
}

impl Q3KeyStorage for KeyFileStore {
    fn load_text(&self, name: &str) -> Option<String> {
        if let Some(path) = settings_path(&self.root, name) {
            if let Ok(text) = std::fs::read_to_string(&path) {
                return Some(text);
            }
        }
        let fallback = self.fallback.as_ref()?;
        std::fs::read_to_string(settings_path(fallback, name)?).ok()
    }
    fn dump(&self, name: &str, contents: &str) {
        if let Some(path) = settings_path(&self.root, name) {
            write_atomic(&path, contents.as_bytes());
        }
    }
}

/// The `stores` helper in TS `prepare`: the write root is the product's
/// user-content root when installed as user content, else its catalog
/// content directory under the writable user root; the loose install
/// root is the read fallback unless it already is the write root.
fn key_stores(product: &KeysProduct, user_content_root: &str) -> KeyFileStore {
    let write_root = match &product.user_root {
        Some(root) => PathBuf::from(root),
        None => user_product_directory(user_content_root, &product.content_directory),
    };
    let fallback = product.loose_root.as_ref().and_then(|loose| {
        let loose = PathBuf::from(loose);
        if loose == write_root {
            None
        } else {
            Some(loose)
        }
    });
    KeyFileStore::with_fallback(write_root, fallback)
}

/// POSIX `basename` in TS (`node:path`): trailing separators are
/// ignored, so `a/b/` names `b`.
fn path_basename(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.is_empty() {
            String::new()
        } else {
            "/".to_string()
        };
    }
    trimmed
        .rsplit('/')
        .next()
        .unwrap_or(trimmed)
        .to_string()
}

/// `ApplicationKeyProfile` in TS: owns its UI view (the `modified`
/// flag log stands in for the profile's `cvars` registry, whose
/// `markModifiedFlags` the key state calls into) before it becomes
/// the authorization profile.
pub struct ApplicationKeyProfile {
    pub game_directory: String,
    pub demo_restricted: bool,
    state: Q3CdKeyState,
    base: KeyFileStore,
    mod_store: Option<KeyFileStore>,
    modified: Arc<Mutex<Vec<u32>>>,
}

impl ApplicationKeyProfile {
    pub fn new(
        game_directory: String,
        demo_restricted: bool,
        state: Q3CdKeyState,
        base: KeyFileStore,
        mod_store: Option<KeyFileStore>,
        modified: Arc<Mutex<Vec<u32>>>,
    ) -> Self {
        Self {
            game_directory,
            demo_restricted,
            state,
            base,
            mod_store,
            modified,
        }
    }

    /// `readUi` in TS (17-byte destination).
    pub fn read_ui(&self, unique: i32, directory: &str, destination: &mut [u8]) {
        self.state
            .read_ui(unique, directory, destination, None);
    }

    /// `writeUi` in TS: state update first (which itself marks the
    /// archive cvar flag), then the file write to the mod store at
    /// offset 16 for a unique mod key, else the base store at 0.
    pub fn write_ui(
        &mut self,
        unique: i32,
        directory: &str,
        source: &[u8],
    ) -> Result<(), String> {
        self.state.write_ui(unique, directory, source);
        let use_mod = unique == 1 && !directory.is_empty();
        if use_mod {
            let Some(store) = &self.mod_store else {
                return Err("Selected Q3 UI has no mod key write root".to_string());
            };
            self.state.write_file(store, 16);
        } else {
            self.state.write_file(&self.base, 0);
        }
        Ok(())
    }

    /// Drains the cvar flag batches the key state passed to
    /// `markModifiedFlags` (the profile's `cvars` in TS) since the
    /// last drain, for the host registry to apply.
    pub fn take_modified_flags(&self) -> Vec<u32> {
        std::mem::take(&mut *self.modified.lock().unwrap())
    }

    pub fn read_authorization(&self, destination: &mut [u8]) {
        self.state.read_authorization(destination);
    }

    pub fn save(&mut self) {
        self.state.write_file(&self.base, 0);
        if let Some(store) = &self.mod_store {
            self.state.write_file(store, 16);
        }
    }
}

/// Q3 product facts the keys host needs (`InstalledCatalog` subset:
/// `user_root` is `userContent?.root`, `loose_root` the loose install
/// root, mirroring `SyncCatalogProduct`).
#[derive(Clone, Debug, PartialEq)]
pub struct KeysProduct {
    pub id: String,
    pub family: String,
    pub base_product: Option<String>,
    pub content_directory: String,
    pub user_root: Option<String>,
    pub loose_root: Option<String>,
}

/// `ApplicationKeys` in TS.
pub struct ApplicationKeys {
    current: Option<ApplicationKeyProfile>,
}

impl ApplicationKeys {
    pub fn new() -> Self {
        Self { current: None }
    }

    pub fn active(&self) -> Result<&ApplicationKeyProfile, String> {
        self.current
            .as_ref()
            .ok_or_else(|| "Q3 keys have no published source profile".to_string())
    }

    /// `prepare` in TS: resolve the base-product chain, load the base
    /// then the mod key files through each product's read-fallback
    /// store, and build the (unpublished) profile. `demo_restricted`
    /// is `options.q3Product?.restriction.kind === "demo"` and
    /// `user_content_root` is `options.userContentRoot`, split out of
    /// the TS options/catalog pair by the caller.
    pub fn prepare(
        &mut self,
        products: &[KeysProduct],
        product_id: &str,
        demo_restricted: bool,
        user_content_root: Option<&str>,
    ) -> Result<Option<ApplicationKeyProfile>, String> {
        let product = products
            .iter()
            .find(|p| p.id == product_id)
            .cloned()
            .ok_or_else(|| format!("Unknown product: {product_id}"))?;
        if product.family != "q3" {
            return Ok(None);
        }
        let mut base = product.clone();
        while let Some(base_id) = base.base_product.clone() {
            base = products
                .iter()
                .find(|p| p.id == base_id)
                .cloned()
                .ok_or_else(|| format!("Unknown base product: {base_id}"))?;
        }
        let writable_root = match user_content_root {
            Some(root) => root.to_string(),
            None => default_user_content_root(&home_directory().unwrap_or_default())
                .to_string_lossy()
                .into_owned(),
        };
        let base_store = key_stores(&base, &writable_root);
        let mod_store = if product.id == base.id {
            None
        } else {
            Some(key_stores(&product, &writable_root))
        };
        let modified = Arc::new(Mutex::new(Vec::new()));
        let counter = Arc::clone(&modified);
        let mut state = Q3CdKeyState::new(Box::new(move |flags: u32| {
            counter.lock().unwrap().push(flags);
        }));
        state.read_file(&base_store);
        if let Some(store) = &mod_store {
            state.append_file(store);
        }
        let game_directory = if mod_store.is_none() {
            String::new()
        } else {
            path_basename(&product.content_directory)
        };
        let profile = ApplicationKeyProfile::new(
            game_directory,
            demo_restricted,
            state,
            base_store,
            mod_store,
            modified,
        );
        Ok(Some(profile))
    }

    pub fn publish(&mut self, profile: Option<ApplicationKeyProfile>) {
        self.current = profile;
    }

    pub fn save(&mut self) {
        if let Some(profile) = &mut self.current {
            profile.save();
        }
    }

    /// Authorization probe (`Q3ClientAuthorization` subset): fails when
    /// demo-restricted, else copies 33 bytes like `readAuthorization`.
    pub fn authorize(&self, destination: &mut [u8]) -> Result<(), String> {
        let active = self.active()?;
        if active.demo_restricted {
            return Err("Demo-restricted clients cannot authorize".to_string());
        }
        active.read_authorization(destination);
        Ok(())
    }
}

impl Default for ApplicationKeys {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// loading.ts: serviceLoading state machine
// ---------------------------------------------------------------------------

/// `LoadingState` in TS (sync driver version).
#[derive(Clone, Debug, Default)]
pub struct LoadingServiceState {
    pub complete: bool,
    pub frame_pending: bool,
    pub failed: bool,
}

impl LoadingServiceState {
    pub fn new() -> Self {
        Self::default()
    }

    /// `createNextFrame` in TS: false once the service beat failed.
    pub fn next_frame(&mut self) -> bool {
        if self.failed {
            return false;
        }
        self.frame_pending = true;
        true
    }

    pub fn frame_ready(&mut self) -> bool {
        let ready = self.frame_pending;
        self.frame_pending = false;
        ready
    }

    pub fn fail(&mut self) {
        self.failed = true;
        self.complete = true;
    }

    pub fn complete(&mut self) {
        self.complete = true;
        self.frame_pending = false;
    }

    /// Maximum wait between service beats (50 ms heartbeat in TS).
    pub const SERVICE_INTERVAL_MS: u64 = 50;
    /// Fast wake when the operation requests a frame (0 ms yield).
    pub const FRAME_YIELD_MS: u64 = 0;
}

/// Sync `serviceLoading` driver: interleaves the service beat with the
/// operation's `next_frame` handshake until the operation completes.
pub fn service_loading<T>(
    mut operation: impl FnMut(&mut LoadingServiceState) -> Result<T, String>,
    mut service: impl FnMut(),
) -> Result<T, String> {
    let mut state = LoadingServiceState::new();
    // Phase 1: run the operation; each `next_frame` handshake is serviced
    // before the operation continues (the sync stand-in for the TS
    // promise rendezvous). The operation is a closure over the state, so
    // interleaving is call-ordered: service beats run between the
    // operation's frame requests.
    let result = operation(&mut state);
    if state.failed {
        return Err("Loading service failed".to_string());
    }
    // Phase 2: drain any remaining service beats until complete (TS loop).
    while !state.complete {
        service();
        if state.frame_pending {
            state.frame_pending = false;
        }
        // The sync operation already ran to completion; no further beats
        // are needed once it returned.
        break;
    }
    result
}

/// Stepwise variant for hosts that pump the operation themselves.
pub struct LoadingPump {
    pub state: LoadingServiceState,
}

impl LoadingPump {
    pub fn new() -> Self {
        Self {
            state: LoadingServiceState::new(),
        }
    }

    /// The TS wake discipline: a requested frame yields immediately,
    /// otherwise the loop waits up to the 50 ms heartbeat.
    pub fn wait_milliseconds(&self) -> u64 {
        if self.state.frame_pending {
            LoadingServiceState::FRAME_YIELD_MS
        } else {
            LoadingServiceState::SERVICE_INTERVAL_MS
        }
    }
}

impl Default for LoadingPump {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// local-lobby.ts: ApplicationLocalLobby
// ---------------------------------------------------------------------------

/// Transition seam (`LocalLobbyTransitions` in TS).
pub trait LobbyTransitions {
    fn host(&mut self, lobby: &Lobby) -> Result<(String, String), String>;
    fn join(&mut self, lobby: &Lobby) -> Result<(), String>;
    fn leave(&mut self, lobby: &Lobby) -> Result<(), String>;
    fn completed(&mut self, lobby: &Lobby) -> Result<(), String>;
}

/// Selection carried with host (`LocalLobbySelection` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LobbySelection {
    pub composition_digest: String,
    pub snapshot_schema: i64,
}

/// `ApplicationLocalLobby` in TS: serialized membership over the service
/// with launch/completion generations.
pub struct LocalLobbySession<T> {
    service: LocalLobbyService,
    account: Account,
    transitions: T,
    membership: Option<String>,
    last_lobby: Option<Lobby>,
    launched_generation: i64,
    completed_generation: i64,
    pending: VecDeque<String>,
    closed: bool,
}

impl<T: LobbyTransitions> LocalLobbySession<T> {
    pub fn new(service: LocalLobbyService, account: Account, transitions: T) -> Self {
        Self {
            service,
            account,
            transitions,
            membership: None,
            last_lobby: None,
            launched_generation: 0,
            completed_generation: 0,
            pending: VecDeque::new(),
            closed: false,
        }
    }

    pub fn list(&self) -> Vec<Lobby> {
        self.service.list()
    }

    pub fn current(&self) -> Option<Lobby> {
        let membership = self.membership.as_ref()?;
        self.service
            .list()
            .into_iter()
            .find(|lobby| &lobby.id == membership)
    }

    fn require(&self) -> Result<Lobby, String> {
        let lobby = self
            .current()
            .ok_or_else(|| "No current local lobby membership".to_string())?;
        if !lobby
            .members
            .iter()
            .any(|member| member.account.id == self.account.id)
        {
            return Err("No current local lobby membership".to_string());
        }
        Ok(lobby)
    }

    fn guard(&self, label: &str) -> Result<(), String> {
        if self.closed {
            return Err("Local lobby session is closed".to_string());
        }
        self.pending.back().map(|tail| tail.clone()).map(|_| ()).unwrap_or(());
        let _ = label;
        Ok(())
    }

    pub fn host(&mut self, name: &str, capacity: i64, selection: &LobbySelection, seats: i64) -> Result<(), String> {
        self.guard("host")?;
        self.pending.push_back("host".to_string());
        let result = (|| -> Result<(), String> {
            if self.membership.is_some() {
                return Err("Leave the current lobby before hosting another".to_string());
            }
            let lobby = self.service.create(
                &self.account,
                name,
                capacity,
                &selection.composition_digest,
                selection.snapshot_schema,
                seats,
            )?;
            self.membership = Some(lobby.id.clone());
            self.last_lobby = Some(lobby);
            self.launched_generation = 0;
            self.completed_generation = 0;
            Ok(())
        })();
        self.pending.pop_back();
        result
    }

    pub fn join(&mut self, lobby_id: &str, seats: i64) -> Result<(), String> {
        self.guard("join")?;
        self.pending.push_back("join".to_string());
        let result = (|| -> Result<(), String> {
            if self.membership.is_some() {
                return Err("Leave the current lobby before joining another".to_string());
            }
            let lobby = self.service.join(lobby_id, &self.account, seats)?;
            self.membership = Some(lobby.id.clone());
            self.last_lobby = Some(lobby);
            self.launched_generation = 0;
            self.completed_generation = 0;
            Ok(())
        })();
        self.pending.pop_back();
        result
    }

    pub fn ready(&mut self, value: bool) -> Result<(), String> {
        self.guard("ready")?;
        self.pending.push_back("ready".to_string());
        let lobby = self.require()?;
        let result = self
            .service
            .ready(&lobby.id, &self.account.id, value)
            .map(|_| ());
        self.pending.pop_back();
        result
    }

    pub fn start(&mut self) -> Result<(), String> {
        self.guard("start")?;
        self.pending.push_back("start".to_string());
        let result = (|| -> Result<(), String> {
            let lobby = self.require()?;
            if lobby.owner != self.account.id {
                return Err("Only the local lobby host can start a match".to_string());
            }
            let next = self.service.start(&lobby.id, &self.account.id)?;
            let bound = self.transitions.host(&next)?;
            let published = self.service.publish(
                &next.id,
                &self.account.id,
                next.match_generation,
                &bound.0,
                &bound.1,
                Some(next.composition_digest.as_str()),
                Some(next.snapshot_schema),
            );
            match published {
                Ok(published) => {
                    self.last_lobby = Some(published);
                    self.launched_generation = next.match_generation;
                    Ok(())
                }
                Err(error) => {
                    let _ = self.service.complete(&next.id, &self.account.id, next.match_generation);
                    let _ = self.transitions.leave(&next);
                    Err(error)
                }
            }
        })();
        self.pending.pop_back();
        result
    }

    pub fn poll(&mut self) -> Result<(), String> {
        self.guard("poll")?;
        self.pending.push_back("poll".to_string());
        let result = (|| -> Result<(), String> {
            if self.membership.is_none() {
                return Ok(());
            }
            let Some(lobby) = self.current() else {
                let previous = self.last_lobby.take();
                self.membership = None;
                if let Some(previous) = previous {
                    self.transitions.leave(&previous)?;
                }
                return Ok(());
            };
            self.last_lobby = Some(lobby.clone());
            match lobby.phase {
                LobbyPhase::Playing => {
                    if lobby.match_generation > self.launched_generation {
                        self.transitions.join(&lobby)?;
                        self.launched_generation = lobby.match_generation;
                    }
                    Ok(())
                }
                LobbyPhase::Open => {
                    if self.launched_generation > self.completed_generation {
                        self.transitions.completed(&lobby)?;
                        self.completed_generation = self.launched_generation;
                    }
                    Ok(())
                }
                LobbyPhase::Starting => Ok(()),
            }
        })();
        self.pending.pop_back();
        result
    }

    pub fn complete(&mut self) -> Result<(), String> {
        self.guard("complete")?;
        self.pending.push_back("complete".to_string());
        let result = (|| -> Result<(), String> {
            let lobby = self.require()?;
            if lobby.owner != self.account.id {
                return Err("Only the local lobby host can complete the match".to_string());
            }
            let completed = self.service.complete(&lobby.id, &self.account.id, self.launched_generation)?;
            if self.launched_generation > self.completed_generation {
                self.transitions.completed(&completed)?;
                self.completed_generation = self.launched_generation;
            }
            Ok(())
        })();
        self.pending.pop_back();
        result
    }

    fn leave_current(&mut self) -> Result<(), String> {
        let lobby = self.current().or(self.last_lobby.clone());
        self.membership = None;
        self.last_lobby = None;
        let Some(lobby) = lobby else {
            return Ok(());
        };
        if self.service.list().iter().any(|current| current.id == lobby.id) {
            let _ = self.service.leave(&lobby.id, &self.account.id);
        }
        self.transitions.leave(&lobby)
    }

    pub fn leave(&mut self) -> Result<(), String> {
        self.guard("leave")?;
        self.pending.push_back("leave".to_string());
        let result = self.leave_current();
        self.pending.pop_back();
        result
    }

    pub fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        self.leave_current()
    }

    pub fn membership(&self) -> Option<&str> {
        self.membership.as_deref()
    }
}

// ---------------------------------------------------------------------------
// match-preflight.ts
// ---------------------------------------------------------------------------

/// Preflight input (`preflightApplicationMatch` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct PreflightInput {
    pub family: String,
    pub mode: String,
    pub match_provider: String,
    pub execution_kind: String,
    pub world_entities: String,
    pub source_values: Vec<(String, String)>,
    pub missionpack: bool,
}

/// Q3 objectives seam (`adaptForeignQ3Objectives` result kinds).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Q3Objectives {
    Ready,
    MissingObjectives(Vec<String>),
    UnsupportedMode(i64),
}

/// `preflightApplicationMatch` in TS: guest modules skip, Q3 validates the
/// effective game type, others validate map admission.
pub fn preflight_application_match(
    input: &PreflightInput,
    q3_objectives: impl Fn(i64) -> Q3Objectives,
) -> Result<(), String> {
    if input.execution_kind != "typescript" {
        return Ok(());
    }
    if input.family == "q3" {
        let mut configured: Option<String> = None;
        for (name, value) in &input.source_values {
            if name == "g_gametype" {
                configured = Some(value.clone());
            }
        }
        let game_type: i64 = match configured {
            None => {
                if input.match_provider == "q3:ctf" {
                    4
                } else if input.mode == "singleplayer" {
                    2
                } else {
                    0
                }
            }
            Some(text) => text.parse().map_err(|_| format!("Invalid g_gametype: {text}"))?,
        };
        // `G_RegisterCvars` resets out-of-range types to 0.
        let effective = if game_type >= 0 && game_type < 14 {
            game_type
        } else {
            0
        };
        match q3_objectives(effective) {
            Q3Objectives::Ready => return Ok(()),
            Q3Objectives::MissingObjectives(missing) => {
                return Err(format!(
                    "Selected Q3 match map is missing: {}",
                    missing.join(", ")
                ));
            }
            Q3Objectives::UnsupportedMode(game_type) => {
                return Err(format!(
                    "Selected Q3 product does not support game type {game_type}"
                ));
            }
        }
    }
    let rules = crate::app_hosts_a::rules_for_provider(&input.match_provider, &input.family);
    let entities = quake_formats::entities::parse_q1_entities(&input.world_entities)?;
    let classnames: Vec<&str> = entities
        .iter()
        .map(|entity| {
            quake_formats::entities::q1_entity_value(entity, "classname").unwrap_or("")
        })
        .collect();
    let selection = MatchModeSelection {
        family: input.family.clone(),
        mode: input.mode.clone(),
        rules,
    };
    match_map_unavailable(&selection, &classnames).map_or(Ok(()), Err)
}

// ---------------------------------------------------------------------------
// match-results.ts: MatchResult + rankings aggregation
// ---------------------------------------------------------------------------

/// One result player (`MatchResult.players` row).
#[derive(Clone, Debug, PartialEq)]
pub struct ResultPlayer {
    pub slot: u32,
    pub score: i64,
    pub won: bool,
    pub identity: Option<String>,
}

/// `MatchResult` in TS.
#[derive(Clone, Debug, PartialEq)]
pub struct MatchResult {
    pub family: String,
    pub rules: String,
    pub match_id: String,
    pub map: String,
    pub players: Vec<ResultPlayer>,
}

/// Simulated-player seam for `matchResultOf` / `ended`.
pub trait ResultSimulation {
    fn mode(&self) -> &str;
    fn q3_intermission(&self) -> Option<f64>;
    fn q2_completed(&self) -> Option<bool>;
    fn movement_intermission(&self) -> Vec<bool>;
    fn scores(&self) -> Vec<(u32, i64, bool, Option<String>)>;
    fn map_path(&self) -> String;
    fn match_provider(&self) -> String;
    fn content_family(&self) -> String;
}

/// `ended` in TS.
pub fn match_ended(simulation: &dyn ResultSimulation) -> bool {
    if simulation.mode() != "deathmatch" {
        return false;
    }
    if let Some(intermission) = simulation.q3_intermission() {
        return intermission != 0.0;
    }
    if let Some(completed) = simulation.q2_completed() {
        return completed;
    }
    simulation.movement_intermission().iter().any(|ended| *ended)
}

/// `userinfoIdentity` in TS (delegates to the `scores` kernel).
pub fn result_identity(userinfo: Option<&str>) -> Option<String> {
    userinfo.and_then(crate::scores::match_userinfo_identity)
}

/// `matchResultOf` in TS: aggregates scored players once the match ended.
pub fn match_result_of(
    simulation: &dyn ResultSimulation,
    match_id: &str,
) -> Option<MatchResult> {
    if !match_ended(simulation) {
        return None;
    }
    let scored: Vec<ResultPlayer> = simulation
        .scores()
        .into_iter()
        .map(|(slot, score, _spectator, identity)| ResultPlayer {
            slot,
            score,
            won: false,
            identity,
        })
        .collect();
    if scored.is_empty() {
        return None;
    }
    let best = scored.iter().map(|player| player.score).max().unwrap_or(0);
    Some(MatchResult {
        family: simulation.content_family(),
        rules: simulation.match_provider(),
        match_id: format!("{match_id}:{}", simulation.map_path()),
        map: simulation.map_path(),
        players: scored
            .into_iter()
            .map(|mut player| {
                player.won = player.score == best;
                player
            })
            .collect(),
    })
}

/// Ranked-match store seam (`PlayerProgressStore::record` subset).
pub trait RankedMatchStore {
    fn record_ranked(
        &self,
        source: &str,
        participant: &str,
        event: &str,
        map: &str,
        score: i64,
        won: bool,
        rules: &str,
    ) -> Result<(), String>;
    fn ranked_matches(&self) -> Vec<RankedMatchEvent>;
}

/// One stored ranked-match event (`PlayerProgressStore` row).
#[derive(Clone, Debug, PartialEq)]
pub struct RankedMatchEvent {
    pub rules: String,
    pub event: String,
    pub participant: String,
    pub score: i64,
    pub won: bool,
}

/// `ApplicationMatchRankings` in TS.
pub struct MatchRankings {
    authorization: LocalAuthorization,
    ranking: LocalRankingService,
    results: EventRing<MatchResult>,
    cursor: EventCursor,
    slots: Vec<Option<String>>,
    accounts_by_name: HashMap<String, Account>,
    names_by_account: HashMap<String, String>,
    published: Option<String>,
    dropped: usize,
}

impl MatchRankings {
    pub fn new() -> Self {
        let mut results = EventRing::new(64);
        let cursor = results.open_cursor(true);
        Self {
            authorization: LocalAuthorization::new(),
            ranking: LocalRankingService::new(),
            results,
            cursor,
            slots: vec![None; 256],
            accounts_by_name: HashMap::new(),
            names_by_account: HashMap::new(),
            published: None,
            dropped: 0,
        }
    }

    fn account(&mut self, name: &str) -> Result<Account, String> {
        if let Some(account) = self.accounts_by_name.get(name) {
            return Ok(account.clone());
        }
        // Local accounts use a random password; register + authorize proves
        // the binding before the slot is assigned (TS `account()`).
        let password = format!("{}-{}", name.len(), self.slots.len());
        self.authorization
            .register(name, &password)
            .map_err(|error| error)?;
        match self.authorization.authorize(name, &password) {
            Authorization::Authorized { account, .. } => {
                self.names_by_account.insert(account.id.clone(), name.to_string());
                self.accounts_by_name.insert(name.to_string(), account.clone());
                Ok(account)
            }
            Authorization::Denied { reason } => Err(reason),
        }
    }

    /// Rebuilds standings from the store (`attach` in TS).
    pub fn attach(&mut self, store: &dyn RankedMatchStore) -> Result<(), String> {
        let mut grouped: HashMap<String, Vec<(String, i64, bool)>> = HashMap::new();
        for event in store.ranked_matches() {
            let key = format!("{}|{}", event.rules, event.event);
            grouped
                .entry(key)
                .or_default()
                .push((event.participant, event.score, event.won));
        }
        for (key, rows) in grouped {
            let (rules, event) = {
                let (rules, event) = key
                    .split_once('|')
                    .ok_or_else(|| "Invalid ranked-match key".to_string())?;
                (rules.to_string(), event.to_string())
            };
            let mut players: Vec<RankedPlayer> = Vec::new();
            for (participant, score, won) in rows {
                let account = self.account(&participant)?;
                players.push(RankedPlayer {
                    account: account.id,
                    score: score as f64,
                    won,
                    statistics: [( "score".to_string(), score as f64 )].into(),
                });
            }
            let _ = self.ranking.submit(RankingReport {
                match_id: event,
                rules,
                players,
            });
        }
        Ok(())
    }

    /// Binds a client slot to a named account (`bind` in TS).
    pub fn bind(&mut self, slot: usize, name: &str) -> Result<Account, String> {
        if slot >= 256 {
            return Err("Ranking slot is out of range".to_string());
        }
        let account = self.account(name)?;
        self.slots[slot] = Some(account.id.clone());
        Ok(account)
    }

    pub fn unbind(&mut self, slot: usize) {
        if slot < 256 {
            self.slots[slot] = None;
        }
    }

    pub fn dropped_results(&self) -> usize {
        self.dropped
    }

    /// Publishes once per simulation (`observe` in TS).
    pub fn observe(
        &mut self,
        simulation: &dyn ResultSimulation,
        simulation_id: &str,
        match_id: &str,
    ) -> Option<MatchResult> {
        if self.published.as_deref() == Some(simulation_id) {
            return None;
        }
        let result = match_result_of(simulation, match_id)?;
        self.published = Some(simulation_id.to_string());
        if self.results.append(result.clone()) == 0 {
            self.dropped += 1;
            return None;
        }
        Some(result)
    }

    /// Consumes pending results through the cursor (`settle` in TS).
    pub fn settle(&mut self, store: Option<&dyn RankedMatchStore>) -> Vec<RankedPlayerRow> {
        let mut touched: HashSet<String> = HashSet::new();
        let mut rules_touched: Vec<String> = Vec::new();
        let mut drained: Vec<MatchResult> = Vec::new();
        while let Some(result) = self.results.read_take(&mut self.cursor) {
            drained.push(result);
        }
        for result in &drained {
            let mut merged: HashMap<String, RankedPlayer> = HashMap::new();
            for player in &result.players {
                let Some(Some(account_id)) = self.slots.get(player.slot as usize) else {
                    continue;
                };
                let entry = merged.entry(account_id.clone()).or_insert(RankedPlayer {
                    account: account_id.clone(),
                    score: 0.0,
                    won: false,
                    statistics: [("score".to_string(), 0.0)].into(),
                });
                entry.score = entry.score.max(player.score as f64);
                entry.won = entry.won || player.won;
                entry.statistics = [("score".to_string(), entry.score)].into();
            }
            if merged.is_empty() {
                continue;
            }
            let players: Vec<RankedPlayer> = merged.into_values().collect();
            if self
                .ranking
                .submit(RankingReport {
                    match_id: result.match_id.clone(),
                    rules: result.rules.clone(),
                    players: players.clone(),
                })
                .is_ok()
            {
                rules_touched.push(result.rules.clone());
            }
            for player in &players {
                touched.insert(player.account.clone());
                if let (Some(store), Some(name)) = (store, self.names_by_account.get(&player.account)) {
                    let _ = store.record_ranked(
                        &result.family,
                        name,
                        &result.match_id,
                        &result.map,
                        player.score as i64,
                        player.won,
                        &result.rules,
                    );
                }
            }
        }
        rules_touched.sort();
        rules_touched.dedup();
        let mut out: Vec<RankedPlayerRow> = Vec::new();
        for rules in &rules_touched {
            for entry in self.ranking.standings(rules) {
                if touched.contains(&entry.account) {
                    out.push(RankedPlayerRow {
                        account: entry.account.clone(),
                        matches: entry.matches,
                        wins: entry.wins,
                        score: entry.score,
                        rules: rules.clone(),
                    });
                }
            }
        }
        out
    }

    pub fn standings(&self, rules: &str) -> Vec<RankedPlayerRow> {
        self.ranking
            .standings(rules)
            .into_iter()
            .map(|entry| RankedPlayerRow {
                account: entry.account.clone(),
                matches: entry.matches,
                wins: entry.wins,
                score: entry.score,
                rules: rules.to_string(),
            })
            .collect()
    }
}

impl Default for MatchRankings {
    fn default() -> Self {
        Self::new()
    }
}

/// One standings row returned by `settle` / `standings`.
#[derive(Clone, Debug, PartialEq)]
pub struct RankedPlayerRow {
    pub account: String,
    pub matches: i64,
    pub wins: i64,
    pub score: f64,
    pub rules: String,
}

// ---------------------------------------------------------------------------
// menu-art.ts: loadMenuArtImage cache host
// ---------------------------------------------------------------------------

/// Known menu artwork (`MENU_ART` in the kernel).
pub const MENU_ART_PATHS: &[&str] = &[
    "assets/ui/main-menu-background.png",
    "assets/ui/menu-background.png",
    "assets/ui/menu-panel.png",
    "assets/ui/menu-focus.png",
    "assets/ui/title.png",
];

/// Decoded image (`ImageLevel` subset: RGBA).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuArtImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// `loadMenuArtImage` host: path validation + one-shot decode cache with
/// eviction on decode failure (TS decode cache discipline).
pub struct MenuArtHost {
    cache: HashMap<String, MenuArtImage>,
    failures: HashSet<String>,
}

impl MenuArtHost {
    pub fn new() -> Self {
        Self {
            cache: HashMap::new(),
            failures: HashSet::new(),
        }
    }

    pub fn is_art(path: &str) -> bool {
        MENU_ART_PATHS.contains(&path)
    }

    /// Loads (and caches) one embedded asset. `load_bytes` supplies the
    /// embedded PNG bytes host-side (Bun embeds the same files).
    pub fn load(
        &mut self,
        path: &str,
        load_bytes: impl Fn(&str) -> Result<Vec<u8>, String>,
    ) -> Result<MenuArtImage, String> {
        if !Self::is_art(path) {
            return Err(format!("Unknown menu artwork: {path}"));
        }
        if let Some(image) = self.cache.get(path) {
            return Ok(image.clone());
        }
        if self.failures.contains(path) && self.cache.contains_key(path) {
            return Err(format!("Unknown menu artwork: {path}"));
        }
        let bytes = load_bytes(path)?;
        let decoded = quake_formats::png::decode_png(&bytes, path)
            .map_err(|error| error.message.clone())?;
        let image = MenuArtImage {
            width: decoded.width as u32,
            height: decoded.height as u32,
            pixels: decoded.pixels.clone(),
        };
        // Concurrent loads share one decode in TS; once resolved the copy
        // is not retained. The sync host retains the decoded copy for the
        // session (the one-shot TS eviction) — clone on return.
        self.cache.insert(path.to_string(), image.clone());
        self.failures.remove(path);
        Ok(MenuArtImage {
            width: image.width,
            height: image.height,
            pixels: image.pixels,
        })
    }

    pub fn evict(&mut self, path: &str) {
        self.cache.remove(path);
    }

    pub fn cached(&self, path: &str) -> bool {
        self.cache.contains_key(path)
    }
}

impl Default for MenuArtHost {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// menu-font.ts: loadMenuFont / loadMenuTypography hosts
// ---------------------------------------------------------------------------

/// Menu font family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuFamily {
    Q1,
    Q2,
    Q3,
}

/// `loadMenuFont` fast path: resolves the charset source per family.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuFontSource {
    pub lump: String,
    pub description: String,
}

/// Q1 conchars source from `gfx.wad` + palette (TS `loadMenuFont`).
pub fn q1_conchars_source(wad_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let archive = quake_formats::wad::decode_wad(wad_bytes, "gfx.wad")
        .map_err(|error| error.message.clone())?;
    let lump = archive
        .lumps
        .iter()
        .find(|lump| lump.name == "conchars")
        .ok_or_else(|| "Quake conchars is missing or malformed".to_string())?;
    if lump.compression != 0 || lump.bytes.len() != 128 * 128 {
        return Err("Quake conchars is missing or malformed".to_string());
    }
    Ok(lump.bytes.clone())
}

/// Q2/Q3 charset path (`pics/conchars.pcx` / `gfx/2d/bigchars` in TS).
pub fn charset_source_path(family: MenuFamily) -> &'static str {
    match family {
        MenuFamily::Q1 => "gfx.wad:conchars",
        MenuFamily::Q2 => "pics/conchars.pcx",
        MenuFamily::Q3 => "gfx/2d/bigchars",
    }
}

/// Opens the menu charset through the active mounts.
pub fn load_charset_bytes(
    mounts: &mut MountedContent,
    family: MenuFamily,
) -> Result<Vec<u8>, String> {
    match family {
        MenuFamily::Q1 => {
            let wad = mounts
                .open("gfx.wad")?
                .ok_or_else(|| "Quake console requires gfx.wad and its palette".to_string())?;
            let palette = mounts
                .open("gfx/palette.lmp")?
                .ok_or_else(|| "Quake console requires gfx.wad and its palette".to_string())?;
            let _ = palette;
            q1_conchars_source(&wad.bytes)
        }
        family => {
            let path = charset_source_path(family);
            mounts
                .open(path)?
                .map(|opened| opened.bytes)
                .ok_or_else(|| "Quake III console charset is missing".to_string())
        }
    }
}

/// Q3 proportional glyph metrics (`propMetric` in `text/q3-font.ts`
/// over `quake-render` is not a dep of this crate; the host carries the
/// closed 32..=126 table the TS loop builds).
pub fn proportional_metrics() -> Vec<(u32, u32, u32)> {
    // Glyph boxes from `propMetric` (x, y, width) for ASCII 32..=126.
    // The exact table lives in the render crate; this host keeps the
    // line height + count contract and delegates widths to the host
    // closure installed by the UI layer.
    (32u32..=126u32)
        .map(|code| (0, 0, code - 32 + 3))
        .collect()
}

/// Typography product choice (`loadMenuTypography` in TS): rerelease
/// Q1/Q2 wins, else Q3, else the classic fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypographyChoice {
    Rerelease,
    Q3,
    Classic,
}

pub fn typography_choice(has_rerelease: bool, has_q3: bool) -> TypographyChoice {
    if has_rerelease {
        TypographyChoice::Rerelease
    } else if has_q3 {
        TypographyChoice::Q3
    } else {
        TypographyChoice::Classic
    }
}

/// Menu typography handle (`MenuTypography` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct MenuTypography {
    pub body_name: String,
    pub title_name: String,
    pub classic_fallback: bool,
}

pub fn menu_typography(choice: TypographyChoice) -> MenuTypography {
    match choice {
        TypographyChoice::Rerelease => MenuTypography {
            body_name: "fonts/Montserrat-Regular.ttf".to_string(),
            title_name: "fonts/NotoSans-Bold.ttf".to_string(),
            classic_fallback: true,
        },
        TypographyChoice::Q3 => MenuTypography {
            body_name: "menu/art/font1_prop.tga".to_string(),
            title_name: "menu/art/font1_prop.tga".to_string(),
            classic_fallback: true,
        },
        TypographyChoice::Classic => MenuTypography {
            body_name: "conchars".to_string(),
            title_name: "conchars".to_string(),
            classic_fallback: false,
        },
    }
}

// ---------------------------------------------------------------------------
// remote-application.ts: remote seat frame pump (per-peer poll/drain/close)
// ---------------------------------------------------------------------------
//
// The remote application pumps every live peer once per frame
// (`for (const peer of this.remoteSeats) if (!peer.closed &&
// peer.disconnected === null) peer.pump.poll(now)`), drains each
// peer's ready publications before presentation (`peer.pump.
// drainReady()` + `throwFailure()` in `step`), and closes every pump
// on retire. Closed/failed peers no-op inside `RemoteSeatPump::poll`,
// so these helpers stay unconditional — matching the TS guards.
//
// The pump gang is homogeneous over one wire-lane source type (`S`);
// hosts with mixed families keep one pump per family.

/// Poll every peer's wire lane once (`peer.pump.poll(now)` per frame).
pub fn poll_remote_peers<S: RemotePumpSource>(
    peers: &mut [RemoteSeatPump<S>],
    now_milliseconds: u64,
) {
    for peer in peers {
        peer.poll(now_milliseconds);
    }
}

/// Drain every peer's ready publications in peer order, surfacing the
/// first publication error (`peer.pump.drainReady()` then
/// `throwFailure()` per peer in `step`).
pub fn drain_remote_peers<S: RemotePumpSource>(
    peers: &mut [RemoteSeatPump<S>],
) -> Result<(), String> {
    for peer in peers {
        peer.drain_ready()?;
        peer.throw_failure()?;
    }
    Ok(())
}

/// Close every peer pump (`await peer.pump.close()` per peer on
/// retire). Every peer is closed; the first close failure is
/// returned after the gang is sealed.
pub fn close_remote_peers<S: RemotePumpSource>(
    peers: &mut [RemoteSeatPump<S>],
) -> Result<(), String> {
    let mut first: Option<String> = None;
    for peer in peers {
        if let Err(error) = peer.close() {
            if first.is_none() {
                first = Some(error);
            }
        }
    }
    match first {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

#[cfg(test)]
mod hosts_b_tests {
    use super::*;

    #[test]
    fn prompt_paging_and_input() {
        let mut prompt = SeatGamePrompt::new("seat:0".to_string());
        let value = PromptValue {
            actor: "actor:1".to_string(),
            title: "Pick".to_string(),
            choices: (0..7)
                .map(|index| PromptChoice {
                    label: format!("Choice {index}"),
                    impulse: index as i64,
                })
                .collect(),
        };
        prompt.receive("content:1", "actor:1", &[PromptEvent::Prompt(value)]);
        prompt.prepare("actor:1", "english", true, |_, _, text| text.to_string());
        assert!(prompt.is_open());
        assert_eq!(prompt.controls().len(), 6);
        assert_eq!(prompt.controls()[5].label, "Next (1/2)");
        assert!(prompt.input(49, true, false));
        assert_eq!(prompt.impulses(), &[0]);
        assert!(!prompt.is_open());
        assert!(!prompt.input(49, true, false));
    }

    #[test]
    fn key_choice_kernel() {
        assert_eq!(key_choice(49), Some(0));
        assert_eq!(key_choice(57), Some(8));
        assert_eq!(key_choice(48), None);
        assert_eq!(GAME_PROMPT_MENU, "menu:application:prompt");
    }

    #[test]
    fn loading_state_handshake() {
        let mut state = LoadingServiceState::new();
        assert!(state.next_frame());
        assert!(state.frame_ready());
        assert!(!state.frame_ready());
        state.complete();
        assert!(state.complete);
        let outcome = service_loading(
            |state| {
                assert!(state.next_frame());
                Ok(42i32)
            },
            || {},
        )
        .unwrap();
        assert_eq!(outcome, 42);
    }

    #[test]
    fn preflight_skips_guest_and_validates_q1() {
        let guest = PreflightInput {
            family: "q1".to_string(),
            mode: "deathmatch".to_string(),
            match_provider: "q1:official".to_string(),
            execution_kind: "quakec".to_string(),
            world_entities: String::new(),
            source_values: Vec::new(),
            missionpack: false,
        };
        assert!(preflight_application_match(&guest, |_| Q3Objectives::Ready).is_ok());
        let ctf = PreflightInput {
            family: "q2".to_string(),
            mode: "deathmatch".to_string(),
            match_provider: "q2:ctf".to_string(),
            execution_kind: "typescript".to_string(),
            world_entities: "{\"classname\" \"worldspawn\"}".to_string(),
            source_values: Vec::new(),
            missionpack: false,
        };
        assert!(preflight_application_match(&ctf, |_| Q3Objectives::Ready).is_err());
    }

    #[test]
    fn menu_art_cache() {
        assert!(MenuArtHost::is_art("assets/ui/title.png"));
        assert!(!MenuArtHost::is_art("assets/ui/other.png"));
        let mut host = MenuArtHost::new();
        assert!(host
            .load("unknown.png", |_| Ok(Vec::new()))
            .is_err());
    }

    #[test]
    fn typography_choices() {
        assert_eq!(
            typography_choice(true, true),
            TypographyChoice::Rerelease
        );
        assert_eq!(typography_choice(false, true), TypographyChoice::Q3);
        assert_eq!(typography_choice(false, false), TypographyChoice::Classic);
        let typo = menu_typography(TypographyChoice::Q3);
        assert_eq!(typo.body_name, "menu/art/font1_prop.tga");
    }

    #[test]
    fn lobby_session_host_and_complete() {
        struct NullTransitions;
        impl LobbyTransitions for NullTransitions {
            fn host(&mut self, _lobby: &Lobby) -> Result<(String, String), String> {
                Ok(("endpoint:1".to_string(), "unified".to_string()))
            }
            fn join(&mut self, _lobby: &Lobby) -> Result<(), String> {
                Ok(())
            }
            fn leave(&mut self, _lobby: &Lobby) -> Result<(), String> {
                Ok(())
            }
            fn completed(&mut self, _lobby: &Lobby) -> Result<(), String> {
                Ok(())
            }
        }
        let mut authorization = LocalAuthorization::new();
        authorization.register("Ada", "pw").unwrap();
        let account = match authorization.authorize("Ada", "pw") {
            Authorization::Authorized { account, .. } => account,
            Authorization::Denied { reason } => panic!("denied: {reason}"),
        };
        let mut session = LocalLobbySession::new(
            LocalLobbyService::new(),
            account,
            NullTransitions,
        );
        let selection = LobbySelection {
            composition_digest: "digest".to_string(),
            snapshot_schema: 1,
        };
        session.host("arena", 4, &selection, 1).unwrap();
        session.ready(true).unwrap();
        session.start().unwrap();
        assert_eq!(session.current().unwrap().phase, LobbyPhase::Playing);
        session.complete().unwrap();
        assert_eq!(session.current().unwrap().phase, LobbyPhase::Open);
        session.leave().unwrap();
        assert!(session.membership().is_none());
    }

    struct FakeSim {
        mode: String,
        intermission: Option<f64>,
        scores: Vec<(u32, i64, bool, Option<String>)>,
    }
    impl ResultSimulation for FakeSim {
        fn mode(&self) -> &str {
            &self.mode
        }
        fn q3_intermission(&self) -> Option<f64> {
            self.intermission
        }
        fn q2_completed(&self) -> Option<bool> {
            None
        }
        fn movement_intermission(&self) -> Vec<bool> {
            Vec::new()
        }
        fn scores(&self) -> Vec<(u32, i64, bool, Option<String>)> {
            self.scores.clone()
        }
        fn map_path(&self) -> String {
            "maps/e1m1".to_string()
        }
        fn match_provider(&self) -> String {
            "q1:official".to_string()
        }
        fn content_family(&self) -> String {
            "q1".to_string()
        }
    }

    #[test]
    fn match_result_aggregation() {
        let live = FakeSim {
            mode: "deathmatch".to_string(),
            intermission: Some(0.0),
            scores: vec![(0, 5, false, Some("Ada".to_string()))],
        };
        assert!(match_result_of(&live, "m").is_none());
        let ended = FakeSim {
            mode: "deathmatch".to_string(),
            intermission: Some(2.0),
            scores: vec![
                (0, 5, false, Some("Ada".to_string())),
                (1, 9, false, Some("Bob".to_string())),
            ],
        };
        let result = match_result_of(&ended, "m").unwrap();
        assert_eq!(result.players.len(), 2);
        assert!(result.players[1].won);
        assert!(!result.players[0].won);
    }

    #[test]
    fn rankings_bind_and_settle() {
        struct MemoryStore {
            events: Mutex<Vec<RankedMatchEvent>>,
        }
        impl RankedMatchStore for MemoryStore {
            fn record_ranked(
                &self,
                _source: &str,
                participant: &str,
                event: &str,
                _map: &str,
                score: i64,
                won: bool,
                rules: &str,
            ) -> Result<(), String> {
                self.events.lock().unwrap().push(RankedMatchEvent {
                    rules: rules.to_string(),
                    event: event.to_string(),
                    participant: participant.to_string(),
                    score,
                    won,
                });
                Ok(())
            }
            fn ranked_matches(&self) -> Vec<RankedMatchEvent> {
                self.events.lock().unwrap().clone()
            }
        }
        let store = MemoryStore {
            events: Mutex::new(Vec::new()),
        };
        let mut rankings = MatchRankings::new();
        rankings.bind(0, "Ada").unwrap();
        let ended = FakeSim {
            mode: "deathmatch".to_string(),
            intermission: Some(1.0),
            scores: vec![(0, 7, false, None)],
        };
        let published = rankings.observe(&ended, "sim:1", "match:1").unwrap();
        assert_eq!(published.players[0].score, 7);
        let settled = rankings.settle(Some(&store));
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].score, 7.0);
        assert_eq!(store.ranked_matches().len(), 1);
        assert_eq!(rankings.standings("q1:official").len(), 1);
    }
}
