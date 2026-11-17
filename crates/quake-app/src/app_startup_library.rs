// NEEDS-LIB-REGISTRATION: pub mod app_startup_library; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Library menu live layer.
//! Port of `src/ui/library/menu.ts` (`registerLibraryMenu`,
//! `LibraryEntry`): query filtering, scope view save/restore,
//! selection normalization, open/refresh/stop/create wiring, and
//! status text. `NativeUiController` stays host-bound; this module
//! owns the pure menu model over `ui_controller` kernels.
//!
//! Also ports the startup library services from
//! `src/app/bootstrap/startup.ts` (`serverProfileLibrary`,
//! `movieLibraryMenu`, `demoLibraryMenu`, `configurationLibrary`,
//! and the `playerProgressLibrary` loader wrapper) plus the
//! library-page table from `src/app/bootstrap/startup-menu.ts`.
//! Async catalog reads, command appends, and model selection stay
//! host-bound; each service owns its entries/status/generation
//! state and reports command text for the host to append.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use quake_core::game_numeric::game_atoi;
use quake_core::info_string::info_value_for_key;
use quake_core::settings_store::settings_file_path;

use crate::demo_library::DemoLibraryEntry;
use crate::demo_playback::DemoFamily;
use crate::server_library::ServerProfileEntry;
use crate::startup_admin::read_startup_command;

/// Library entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryEntry {
    pub id: String,
    pub label: String,
    pub detail: Option<String>,
    pub unavailable: Option<String>,
}

impl LibraryEntry {
    /// Is the entry activatable (no `unavailable` reason)?
    pub fn available(&self) -> bool {
        self.unavailable.is_none()
    }

    /// Search haystack: label plus detail.
    pub fn haystack(&self) -> String {
        format!("{} {}", self.label, self.detail.clone().unwrap_or_default())
    }
}

/// Library service shape (`LibraryMenuService`).
#[derive(Clone, Debug, Default)]
pub struct LibraryService {
    pub scope: String,
    pub entries: Vec<LibraryEntry>,
    pub status: String,
    pub has_stop: bool,
    pub has_create: bool,
}

/// Control ids and geometry used by `registerLibraryMenu`.
pub const SEARCH_ID: &str = "ui:library:search";
pub const ENTRIES_ID: &str = "ui:library:entries";
pub const SEARCH_MAX_LENGTH: usize = 80;
pub const NAME_MAX_LENGTH: usize = 128;
pub const LIST_ROW_HEIGHT: i32 = 33;

/// Filter entries by case-insensitive query substring.
pub fn filter_entries(entries: &[LibraryEntry], query: &str) -> Vec<LibraryEntry> {
    if query.is_empty() {
        return entries.to_vec();
    }
    let needle = query.to_ascii_lowercase();
    entries
        .iter()
        .filter(|entry| entry.haystack().to_ascii_lowercase().contains(&needle))
        .cloned()
        .collect()
}

/// Normalize selection: keep if still present, else first entry.
pub fn normalize_selection(selected: Option<&str>, entries: &[LibraryEntry]) -> Option<String> {
    if let Some(current) = selected {
        if entries.iter().any(|entry| entry.id == current) {
            return Some(current.to_string());
        }
    }
    entries.first().map(|entry| entry.id.clone())
}

/// Per-scope saved view (`views` map in TS).
#[derive(Clone, Debug, Default)]
pub struct ScopeViews {
    views: HashMap<String, (String, Option<String>)>,
}

impl ScopeViews {
    pub fn new() -> Self {
        Self::default()
    }

    /// Save the current scope view before switching.
    pub fn save(&mut self, scope: &str, query: &str, selected: Option<&str>) {
        self.views.insert(
            scope.to_string(),
            (query.to_string(), selected.map(str::to_string)),
        );
    }

    /// Restore the next scope view (empty defaults on first visit).
    pub fn restore(&self, scope: &str) -> (String, Option<String>) {
        self.views.get(scope).cloned().unwrap_or_default()
    }

    /// Swap scopes: save old, restore new.
    pub fn swap(
        &mut self,
        old_scope: &str,
        next_scope: &str,
        query: &str,
        selected: Option<&str>,
    ) -> (String, Option<String>) {
        if old_scope != next_scope {
            self.save(old_scope, query, selected);
            let restored = self.restore(next_scope);
            return restored;
        }
        (query.to_string(), selected.map(str::to_string))
    }
}

/// Activate an entry id if available.
pub fn activate_entry(entries: &[LibraryEntry], id: &str) -> Option<String> {
    entries
        .iter()
        .find(|entry| entry.id == id && entry.available())
        .map(|entry| entry.id.clone())
}

/// Open-button enabled fact.
pub fn open_enabled(selected: Option<&str>, entries: &[LibraryEntry]) -> bool {
    match selected {
        None => false,
        Some(id) => entries
            .iter()
            .any(|entry| entry.id == id && entry.available()),
    }
}

/// Status text when not provided by the service.
pub fn status_text(service_status: &str, entry_count: usize) -> String {
    if !service_status.is_empty() {
        return service_status.to_string();
    }
    if entry_count == 0 {
        return "No matching entries".to_string();
    }
    String::new()
}

/// List row for one entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryRow {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub enabled: bool,
}

pub fn library_row(entry: &LibraryEntry) -> LibraryRow {
    LibraryRow {
        id: entry.id.clone(),
        label: entry.label.clone(),
        detail: entry
            .unavailable
            .clone()
            .unwrap_or_else(|| entry.detail.clone().unwrap_or_default()),
        enabled: entry.available(),
    }
}

/// Create-name submit gate (non-blank name).
pub fn can_submit_create(name: &str) -> bool {
    !name.trim().is_empty()
}

// ---------------------------------------------------------------------------
// Library pages (`libraryPages` in `src/app/bootstrap/startup-menu.ts`):
// the six optional `registerLibraryMenu` pages under the startup
// library menu, in button order. Pages whose service is absent are
// skipped entirely (no registration, no button).
// ---------------------------------------------------------------------------

/// Startup library hub menu (`menu:startup:library`).
pub const STARTUP_LIBRARY_MENU: &str = "menu:startup:library";

/// One startup library page (`{ name, label, service }`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LibraryPage {
    pub name: &'static str,
    pub label: &'static str,
}

/// Every library page the startup menu may register, in order.
pub const LIBRARY_PAGES: [LibraryPage; 6] = [
    LibraryPage { name: "addons", label: "Add-ons — Quaddicted" },
    LibraryPage { name: "demos", label: "Demos" },
    LibraryPage { name: "movies", label: "Movies" },
    LibraryPage { name: "configurations", label: "Configurations" },
    LibraryPage { name: "server-profiles", label: "Server profiles" },
    LibraryPage { name: "player-progress", label: "Achievements and progress" },
];

/// Menu id one library page registers under (`menu:library:${name}`).
pub fn library_page_menu_id(name: &str) -> String {
    format!("menu:library:{name}")
}

/// Hub button id for one library page (`library:${name}` in the
/// startup-menu `button` helper).
pub fn library_page_button_id(name: &str) -> String {
    format!("library:{name}")
}

/// The present library pages: `available` reports whether the named
/// service exists, as the `service === undefined` skip in TS.
pub fn present_library_pages(available: impl Fn(&str) -> bool) -> Vec<LibraryPage> {
    LIBRARY_PAGES
        .into_iter()
        .filter(|page| available(page.name))
        .collect()
}

/// Command text for one library `invoke(name, args)` in `startup.ts`:
/// the `readStartupCommand([\`+${name}\`, ...args], 0).text` plus the
/// appended newline. The host appends it with the seat context;
/// `has_seat == false` carries each factory's no-seat throw.
fn invoke_text(name: &str, args: &[&str], has_seat: bool, no_seat_error: &str) -> Result<String, String> {
    if !has_seat {
        return Err(no_seat_error.to_string());
    }
    let mut argv = vec![format!("+{name}")];
    argv.extend(args.iter().map(|arg| arg.to_string()));
    Ok(format!("{}\n", read_startup_command(&argv, 0)?.text))
}

// ---------------------------------------------------------------------------
// Server profile library (`serverProfileLibrary` in `startup.ts`):
// lists `servers/<name>.json` profiles from the settings store next
// to the saves directory; activation selects the profile in the
// startup model (host-bound, reported as the resolved path).
// ---------------------------------------------------------------------------

/// Settings root for server profiles:
/// `join(saves.directory, "..", "settings")`.
pub fn server_profile_settings_root(saves_directory: &Path) -> PathBuf {
    saves_directory.join("..").join("settings")
}

/// Server profile library state (the `entries`/`status`/`generation`
/// closures in `serverProfileLibrary`).
#[derive(Clone, Debug, Default)]
pub struct ServerProfileLibrary {
    pub entries: Vec<LibraryEntry>,
    pub status: String,
    generation: u64,
}

impl ServerProfileLibrary {
    pub fn new() -> Self {
        Self::default()
    }

    /// Begin a refresh; returns the revision the completion must
    /// match (`const revision = ++generation`).
    pub fn begin_refresh(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }

    /// Complete a refresh with the listed profiles. Stale revisions
    /// and completions after close are dropped.
    pub fn finish_refresh(&mut self, revision: u64, profiles: &[ServerProfileEntry], closed: bool) {
        if revision != self.generation || closed {
            return;
        }
        self.entries = profiles
            .iter()
            .map(|profile| LibraryEntry {
                id: profile.path.clone(),
                label: profile.name.clone(),
                detail: None,
                unavailable: None,
            })
            .collect();
        self.status = format!("{} server profiles", self.entries.len());
    }

    /// Fail a refresh. TS checks only the revision here (no closed
    /// check), unlike the success leg.
    pub fn fail_refresh(&mut self, revision: u64, error: &str) {
        if revision == self.generation {
            self.status = error.to_string();
        }
    }

    /// Activate one profile path: `Some` carries the resolved
    /// settings path for `model.selectServerProfile`; an unlisted
    /// path only updates the status. A path escaping the settings
    /// root is the TS `settingsPath` throw.
    pub fn activate(&mut self, path: &str, settings_root: &Path) -> Result<Option<PathBuf>, String> {
        if !self.entries.iter().any(|entry| entry.id == path) {
            self.status = "Server profile is no longer listed".to_string();
            return Ok(None);
        }
        let resolved = settings_file_path(settings_root, path)?;
        let label = self
            .entries
            .iter()
            .find(|entry| entry.id == path)
            .map(|entry| entry.label.clone())
            .unwrap_or_else(|| path.to_string());
        self.status = format!("Selected {label}");
        Ok(Some(resolved))
    }
}

// ---------------------------------------------------------------------------
// Movie library (`movieLibraryMenu` in `startup.ts`): lists mounted
// `video` files and locks Q3 tier movies behind `g_spVideos`
// progress. The mounted listing and command append stay host-bound.
// ---------------------------------------------------------------------------

/// Mounted directory the movie refresh lists (`listMounted("video", ...)`).
pub const MOVIE_DIRECTORY: &str = "video";
/// Extensions the movie refresh lists, in request order.
pub const MOVIE_EXTENSIONS: [&str; 3] = [".roq", ".cin", ".ogv"];
/// Stop button label (`stop.label`).
pub const MOVIE_STOP_LABEL: &str = "Stop movie";
/// Unavailable reason for a locked Q3 tier movie.
pub const MOVIE_TIER_LOCKED: &str = "Complete the single-player tier to unlock";

/// Q3 single-player tier for one movie entry id (`tier${tier}` key in
/// `g_spVideos`): `tier1`..=`tier7` roqs, with `end.roq`/`demoend.roq`
/// as tier 8. The basename match is case-insensitive.
pub fn movie_tier(id: &str) -> Option<u8> {
    let name = id
        .rsplit_once('/')
        .map(|(_, base)| base)
        .unwrap_or(id)
        .to_lowercase();
    if name == "end.roq" || name == "demoend.roq" {
        return Some(8);
    }
    let digit = name.strip_prefix("tier")?.strip_suffix(".roq")?;
    match digit.as_bytes() {
        [d] if (b'1'..=b'7').contains(d) => Some(d - b'0'),
        _ => None,
    }
}

/// Movie library state (the `entries`/`status`/`generation` closures
/// in `movieLibraryMenu`).
#[derive(Clone, Debug, Default)]
pub struct MovieLibrary {
    pub entries: Vec<LibraryEntry>,
    pub status: String,
    generation: u64,
}

impl MovieLibrary {
    pub fn new() -> Self {
        Self::default()
    }

    /// Begin a refresh. TS increments the generation before the
    /// no-seat throw, so a failed begin still stale-dates earlier
    /// completions.
    pub fn begin_refresh(&mut self, has_seat: bool) -> Result<u64, String> {
        self.generation += 1;
        if !has_seat {
            return Err("Movie library has no local seat".to_string());
        }
        self.status = "Reading movies...".to_string();
        Ok(self.generation)
    }

    /// Complete a refresh with the per-extension mounted lists:
    /// flattened, deduplicated, sorted, mapped to `video/<name>`.
    pub fn finish_refresh(&mut self, request: u64, lists: &[Vec<String>], closed: bool, scripts_changed: bool) {
        if request != self.generation || closed || scripts_changed {
            return;
        }
        let mut names: Vec<String> = lists.iter().flatten().cloned().collect();
        names.sort();
        names.dedup();
        self.entries = names
            .into_iter()
            .map(|name| LibraryEntry {
                id: format!("video/{name}"),
                label: name,
                detail: None,
                unavailable: None,
            })
            .collect();
        self.status = format!("{} movies", self.entries.len());
    }

    /// Fail a refresh.
    pub fn fail_refresh(&mut self, request: u64, error: &str, closed: bool) {
        if request == self.generation && !closed {
            self.status = error.to_string();
        }
    }

    /// Entries as the menu shows them (`visibleEntries`): with a Q3
    /// client (`Some` carries its `g_spVideos` info string), tier
    /// movies whose tier value reads 0 are marked unavailable.
    /// Without a client or for other dialects entries pass through.
    pub fn visible_entries(&self, q3_sp_videos: Option<&str>) -> Vec<LibraryEntry> {
        let Some(videos) = q3_sp_videos else {
            return self.entries.clone();
        };
        self.entries
            .iter()
            .map(|entry| {
                let locked = movie_tier(&entry.id)
                    .is_some_and(|tier| game_atoi(&info_value_for_key(videos, &format!("tier{tier}"), 8192)) == 0);
                if locked {
                    LibraryEntry {
                        unavailable: Some(MOVIE_TIER_LOCKED.to_string()),
                        ..entry.clone()
                    }
                } else {
                    entry.clone()
                }
            })
            .collect()
    }

    /// Activate one movie: the `cinematic` command text when the
    /// visible entry exists and is available.
    pub fn activate_command(&self, id: &str, q3_sp_videos: Option<&str>, has_seat: bool) -> Result<Option<String>, String> {
        if !self
            .visible_entries(q3_sp_videos)
            .iter()
            .any(|entry| entry.id == id && entry.available())
        {
            return Ok(None);
        }
        invoke_text("cinematic", &[id], has_seat, "Movie command has no local seat").map(Some)
    }

    /// Stop button command text (`stopcinematic`).
    pub fn stop_command(&self, has_seat: bool) -> Result<String, String> {
        invoke_text("stopcinematic", &[], has_seat, "Movie command has no local seat")
    }
}

// ---------------------------------------------------------------------------
// Demo library menu (`demoLibraryMenu` in `startup.ts`): lists demos
// from `DemoLibrary` (host scan in `demo_library`), plays with
// `playdemo`, records with `record`, stops with `stop`. While a
// recording has a path it replaces the status line.
// ---------------------------------------------------------------------------

/// Create button label (`create.label`).
pub const DEMO_CREATE_LABEL: &str = "Record";
/// Stop button label (`stop.label`).
pub const DEMO_STOP_LABEL: &str = "Stop recording";

/// TS `family` string for one demo family (the detail uppercases it).
fn demo_family_name(family: DemoFamily) -> &'static str {
    match family {
        DemoFamily::Q1 => "q1",
        DemoFamily::Qw => "qw",
        DemoFamily::Q2 => "q2",
        DemoFamily::Q3 => "q3",
    }
}

/// Demo library menu state (the `entries`/`status`/`generation`
/// closures in `demoLibraryMenu`).
#[derive(Clone, Debug, Default)]
pub struct DemoLibraryMenu {
    pub entries: Vec<LibraryEntry>,
    pub status: String,
    generation: u64,
}

impl DemoLibraryMenu {
    pub fn new() -> Self {
        Self::default()
    }

    /// Status as the menu shows it: an active recording path
    /// (`recording.path`) replaces the library status; no recording
    /// or a pathless recording shows the library status.
    pub fn display_status(&self, recording_path: Option<&str>) -> String {
        recording_path
            .map(str::to_string)
            .unwrap_or_else(|| self.status.clone())
    }

    /// Begin a refresh (`status = "Reading demos..."` runs before
    /// the host builds the demo library, whose no-seat throw stays
    /// host-side).
    pub fn begin_refresh(&mut self) -> u64 {
        self.generation += 1;
        self.status = "Reading demos...".to_string();
        self.generation
    }

    /// Complete a refresh with the demo list; the detail is the
    /// uppercased family.
    pub fn finish_refresh(&mut self, request: u64, list: &[DemoLibraryEntry], closed: bool, descriptor_changed: bool) {
        if request != self.generation || closed || descriptor_changed {
            return;
        }
        self.entries = list
            .iter()
            .map(|entry| LibraryEntry {
                id: entry.id.clone(),
                label: entry.label.clone(),
                detail: Some(demo_family_name(entry.family).to_uppercase()),
                unavailable: None,
            })
            .collect();
        self.status = format!("{} demos", self.entries.len());
    }

    /// Fail a refresh.
    pub fn fail_refresh(&mut self, request: u64, error: &str, closed: bool) {
        if request == self.generation && !closed {
            self.status = error.to_string();
        }
    }

    /// Activate one demo: the `playdemo` command text when listed.
    /// Unlike movies, TS does not check availability here.
    pub fn activate_command(&self, id: &str, has_seat: bool) -> Result<Option<String>, String> {
        if !self.entries.iter().any(|entry| entry.id == id) {
            return Ok(None);
        }
        invoke_text("playdemo", &[id], has_seat, "Demo library requires a local seat").map(Some)
    }

    /// Create submit command text (`record <name>`; the raw name,
    /// the menu's non-blank gate is [`can_submit_create`]).
    pub fn create_command(&self, name: &str, has_seat: bool) -> Result<String, String> {
        invoke_text("record", &[name], has_seat, "Demo library requires a local seat")
    }

    /// Stop button command text (`stop`).
    pub fn stop_command(&self, has_seat: bool) -> Result<String, String> {
        invoke_text("stop", &[], has_seat, "Demo library requires a local seat")
    }
}

// ---------------------------------------------------------------------------
// Configuration library (`configurationLibrary` in `startup.ts`):
// lists script files, `exec`s on activate (watching for the script
// completion of the same seat/client), and `writeconfig`s on create
// (watching the configuration-write result). The command append and
// completion binding stay host-bound; `submit` reports both.
// ---------------------------------------------------------------------------

/// Create button label (`create.label`).
pub const CONFIGURATION_CREATE_LABEL: &str = "Save config";
/// Detail for a seat-owned configuration file (`kind === "seat"`).
pub const CONFIGURATION_SEAT_DETAIL: &str = "Current player";
/// Detail for a game-owned configuration file.
pub const CONFIGURATION_GAME_DETAIL: &str = "Selected game";

/// One listed configuration file (`scripts.list` row: `name`, and
/// `kind === "seat"` carried as `seat`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigurationFile {
    pub name: String,
    pub seat: bool,
}

/// Configuration command name (`"exec" | "writeconfig"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigurationCommand {
    Exec,
    WriteConfig,
}

impl ConfigurationCommand {
    pub fn name(self) -> &'static str {
        match self {
            ConfigurationCommand::Exec => "exec",
            ConfigurationCommand::WriteConfig => "writeconfig",
        }
    }
}

/// What one accepted `submit` asks the host to do: append `text`,
/// after releasing any previous completion binding, and for `exec`
/// bind a completion watch for `bind_expected`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigurationSubmit {
    pub text: String,
    pub released_previous: bool,
    pub bind_expected: Option<String>,
}

/// Script completion result (`event.result.kind`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptCompletion {
    Completed,
    Missing,
    Failed(String),
}

/// Script name an `exec` completion is expected under: Q3 appends
/// `.cfg` when the basename carries no dot.
pub fn expected_script_name(dialect_is_q3: bool, path: &str) -> String {
    let basename = path.rsplit_once('/').map(|(_, base)| base).unwrap_or(path);
    if dialect_is_q3 && !basename.contains('.') {
        format!("{path}.cfg")
    } else {
        path.to_string()
    }
}

/// Configuration library state (the `entries`/`status`/`generation`
/// closures plus the bound `releaseCompletion` watch in
/// `configurationLibrary`).
#[derive(Clone, Debug, Default)]
pub struct ConfigurationLibrary {
    pub entries: Vec<LibraryEntry>,
    pub status: String,
    generation: u64,
    bound_expected: Option<String>,
}

impl ConfigurationLibrary {
    pub fn new() -> Self {
        Self::default()
    }

    /// Is a script-completion watch currently bound?
    pub fn completion_bound(&self) -> bool {
        self.bound_expected.is_some()
    }

    /// Release the completion watch (`releaseCompletion?.()`; the
    /// host also runs this from its release-source-commands list).
    /// Returns whether a watch was bound.
    pub fn release_completion(&mut self) -> bool {
        self.bound_expected.take().is_some()
    }

    /// Submit one configuration command. Failures land in the status
    /// (the TS `try/catch` around the whole body) and return `Err`;
    /// the previous watch is released before the command text is
    /// read, and the generation advances only after it parses.
    pub fn submit(
        &mut self,
        command: ConfigurationCommand,
        path: &str,
        has_seat: bool,
        dialect_is_q3: bool,
    ) -> Result<ConfigurationSubmit, String> {
        let result = self.submit_inner(command, path, has_seat, dialect_is_q3);
        if let Err(error) = &result {
            self.status = error.clone();
        }
        result
    }

    fn submit_inner(
        &mut self,
        command: ConfigurationCommand,
        path: &str,
        has_seat: bool,
        dialect_is_q3: bool,
    ) -> Result<ConfigurationSubmit, String> {
        if !has_seat {
            return Err("Configuration command has no local seat".to_string());
        }
        let released_previous = self.release_completion();
        let text = invoke_text(command.name(), &[path], true, "")?;
        self.generation += 1;
        let bind_expected = match command {
            ConfigurationCommand::Exec => {
                let expected = expected_script_name(dialect_is_q3, path);
                self.bound_expected = Some(expected.clone());
                Some(expected)
            }
            ConfigurationCommand::WriteConfig => None,
        };
        self.status = format!(
            "{} {path}",
            match command {
                ConfigurationCommand::Exec => "Queued",
                ConfigurationCommand::WriteConfig => "Saving",
            }
        );
        Ok(ConfigurationSubmit {
            text,
            released_previous,
            bind_expected,
        })
    }

    /// Activate one file (`exec`).
    pub fn activate(&mut self, path: &str, has_seat: bool, dialect_is_q3: bool) -> Result<ConfigurationSubmit, String> {
        self.submit(ConfigurationCommand::Exec, path, has_seat, dialect_is_q3)
    }

    /// Create submit (`writeconfig`).
    pub fn create_submit(&mut self, path: &str, has_seat: bool, dialect_is_q3: bool) -> Result<ConfigurationSubmit, String> {
        self.submit(ConfigurationCommand::WriteConfig, path, has_seat, dialect_is_q3)
    }

    /// One script-completion event for the bound watch.
    /// `caller_matches` is the host's local-seat origin equality
    /// (script caller with the same seat and client). A closed or
    /// descriptor-changed frontend releases the watch and drops the
    /// event; a non-matching event leaves the watch bound.
    pub fn on_script_completion(
        &mut self,
        event_name: &str,
        result: &ScriptCompletion,
        caller_matches: bool,
        closed: bool,
        descriptor_changed: bool,
    ) {
        if closed || descriptor_changed {
            self.release_completion();
            return;
        }
        if self.bound_expected.as_deref() != Some(event_name) || !caller_matches {
            return;
        }
        self.release_completion();
        self.generation += 1;
        self.status = match result {
            ScriptCompletion::Completed => format!("Finished {event_name}"),
            ScriptCompletion::Missing => format!("Not found: {event_name}"),
            ScriptCompletion::Failed(error) => format!("Could not read {event_name}: {error}"),
        };
    }

    /// Begin a refresh; returns the revision the completion must
    /// match. The host's in-try no-seat throw
    /// ("Configuration library has no local seat") lands through
    /// [`ConfigurationLibrary::fail_refresh`].
    pub fn begin_refresh(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }

    /// Complete a refresh with the listed script files. `message`
    /// overrides the counted status (the write-saved refresh passes
    /// its `Saved <path>` status through).
    pub fn finish_refresh(
        &mut self,
        revision: u64,
        files: &[ConfigurationFile],
        message: Option<&str>,
        closed: bool,
        scripts_changed: bool,
    ) {
        if revision != self.generation || closed || scripts_changed {
            return;
        }
        self.entries = files
            .iter()
            .map(|file| LibraryEntry {
                id: file.name.clone(),
                label: file.name.clone(),
                detail: Some(
                    if file.seat {
                        CONFIGURATION_SEAT_DETAIL
                    } else {
                        CONFIGURATION_GAME_DETAIL
                    }
                    .to_string(),
                ),
                unavailable: None,
            })
            .collect();
        self.status = message
            .map(str::to_string)
            .unwrap_or_else(|| format!("{} configuration files", self.entries.len()));
    }

    /// Fail a refresh; TS additionally requires the configuration
    /// descriptor captured at begin to still be current.
    pub fn fail_refresh(&mut self, revision: u64, error: &str, closed: bool, descriptor_changed: bool) {
        if revision == self.generation && !closed && !descriptor_changed {
            self.status = error.to_string();
        }
    }

    /// The `configurationWriteStarted` hook head: `origin_matches`
    /// is the host's check that the write's origin chain ends at the
    /// local seat with the same seat and client. A match advances
    /// the generation and returns the revision the write result
    /// must carry; no match registers no watch.
    pub fn configuration_write_started(&mut self, origin_matches: bool) -> Option<u64> {
        if !origin_matches {
            return None;
        }
        self.generation += 1;
        Some(self.generation)
    }

    /// One configuration-write result. A written file sets the
    /// `Saved <path>` status and returns it as the message the host
    /// passes to its follow-up refresh; a failure advances the
    /// generation and reports the error instead.
    pub fn on_write_result(
        &mut self,
        revision: u64,
        path: &str,
        result: Result<(), String>,
        closed: bool,
        descriptor_changed: bool,
    ) -> Option<String> {
        if revision != self.generation || closed || descriptor_changed {
            return None;
        }
        match result {
            Ok(()) => {
                self.status = format!("Saved {path}");
                Some(self.status.clone())
            }
            Err(error) => {
                self.generation += 1;
                self.status = format!("Could not save {path}: {error}");
                None
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Player progress loader wrapper (`playerProgressLibrary` in
// `startup.ts`): the descriptor-keyed store cache and the local-seat
// participant naming around `PlayerProgressLibrary` (the library
// itself lives in `player_progress_library`). The async store open
// stays host-bound; the descriptor is an opaque host identity token.
// ---------------------------------------------------------------------------

/// Store file under the scripts root (`player-progress.json`).
pub const PLAYER_PROGRESS_STORE_FILE: &str = "player-progress.json";
/// Error when the profile changes while the store loads.
pub const PLAYER_PROGRESS_CHANGED_ERROR: &str = "Player progress profile changed during loading";

/// Store path for one scripts root.
pub fn player_progress_store_path(scripts_root: &Path) -> PathBuf {
    scripts_root.join(PLAYER_PROGRESS_STORE_FILE)
}

/// Participant id for the first local seat (`local-seat:<index>`);
/// no local seat is the TS throw.
pub fn player_progress_participant(local_seat_index: Option<usize>) -> Result<String, String> {
    local_seat_index
        .map(|index| format!("local-seat:{index}"))
        .ok_or_else(|| "Player progress requires a local seat".to_string())
}

/// Descriptor-keyed store cache (the `cached` closure).
#[derive(Clone, Copy, Debug, Default)]
pub struct PlayerProgressStoreCache {
    descriptor: Option<u64>,
}

impl PlayerProgressStoreCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Does this descriptor need a fresh store open?
    pub fn needs_open(&self, descriptor: u64) -> bool {
        self.descriptor != Some(descriptor)
    }

    /// Record the descriptor a store open was started for.
    pub fn opened(&mut self, descriptor: u64) {
        self.descriptor = Some(descriptor);
    }

    /// Drop the cache after a failed load, only when it still holds
    /// the failed open (`if (cached === selected) cached = null`).
    pub fn evict_if(&mut self, descriptor: u64) {
        if self.descriptor == Some(descriptor) {
            self.descriptor = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries() -> Vec<LibraryEntry> {
        vec![
            LibraryEntry {
                id: "a".to_string(),
                label: "Alpha".to_string(),
                detail: Some("one".to_string()),
                unavailable: None,
            },
            LibraryEntry {
                id: "b".to_string(),
                label: "Beta".to_string(),
                detail: None,
                unavailable: Some("locked".to_string()),
            },
            LibraryEntry {
                id: "c".to_string(),
                label: "Alphabet".to_string(),
                detail: Some("two".to_string()),
                unavailable: None,
            },
        ]
    }

    #[test]
    fn filter_case_insensitive() {
        assert_eq!(filter_entries(&entries(), "ALPHA").len(), 2);
        assert_eq!(filter_entries(&entries(), "nope").len(), 0);
        assert_eq!(filter_entries(&entries(), "").len(), 3);
        assert_eq!(filter_entries(&entries(), "one").len(), 1);
    }

    #[test]
    fn selection_normalization() {
        let filtered = filter_entries(&entries(), "alpha");
        assert_eq!(
            normalize_selection(Some("b"), &filtered).as_deref(),
            Some("a")
        );
        assert_eq!(
            normalize_selection(Some("a"), &filtered).as_deref(),
            Some("a")
        );
        assert_eq!(normalize_selection(None, &filtered).as_deref(), Some("a"));
        assert_eq!(normalize_selection(Some("a"), &[]), None);
    }

    #[test]
    fn scope_view_swap() {
        let mut views = ScopeViews::new();
        let (query, selected) = views.swap("s1", "s2", "hi", Some("a"));
        assert_eq!(query, "");
        assert_eq!(selected, None);
        let (query, selected) = views.swap("s2", "s1", "yo", Some("b"));
        assert_eq!(query, "hi");
        assert_eq!(selected.as_deref(), Some("a"));
        let (query, selected) = views.swap("s1", "s1", "keep", Some("c"));
        assert_eq!(query, "keep");
        assert_eq!(selected.as_deref(), Some("c"));
    }

    #[test]
    fn activation_and_status() {
        let list = entries();
        assert_eq!(activate_entry(&list, "a").as_deref(), Some("a"));
        assert_eq!(activate_entry(&list, "b"), None);
        assert!(open_enabled(Some("a"), &list));
        assert!(!open_enabled(Some("b"), &list));
        assert_eq!(status_text("", 0), "No matching entries");
        assert_eq!(status_text("", 2), "");
        assert_eq!(status_text("busy", 0), "busy");
        assert!(can_submit_create("  my lib  "));
        assert!(!can_submit_create("   "));
        assert_eq!(library_row(&list[1]).detail, "locked");
    }
}
