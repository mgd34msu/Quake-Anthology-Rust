// NEEDS-LIB-REGISTRATION: pub mod app_session_progress; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Session player-progress store and library host.
//!
//! Live ports of `src/app/bootstrap/player-progress.ts`
//! (`PlayerProgressStore`, `PlayerProgressEvent`) and
//! `src/app/bootstrap/player-progress-library.ts` (`PlayerProgressLibrary`:
//! retained store/participant providers, the `load`/`refresh` cycle with
//! its loading, error and stale-participant states, and `entry` mapping)
//! over the existing `player_progress_library` status/activation kernels.
//! Persistence round-trips through one application-owned JSON file; an
//! absent or unreadable file opens as empty progress, exactly like the
//! TS store.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::player_progress_library::{progress_activation, progress_status, LibraryEntry};

/// Player-progress event kinds (`PlayerProgressEvent` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressKind {
    Achievement,
    LevelCompleted,
    MatchCompleted,
    RankedMatch,
}

impl ProgressKind {
    fn name(self) -> &'static str {
        match self {
            ProgressKind::Achievement => "achievement",
            ProgressKind::LevelCompleted => "level-completed",
            ProgressKind::MatchCompleted => "match-completed",
            ProgressKind::RankedMatch => "ranked-match",
        }
    }
}

/// One validated progress event.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerProgressEvent {
    pub kind: ProgressKind,
    pub source: String,
    pub participant: String,
    pub event: String,
    pub award: Option<String>,
    pub map: Option<String>,
    pub score: Option<f64>,
    pub won: Option<bool>,
    pub rules: Option<String>,
}

fn non_empty(value: &Value) -> bool {
    value.as_str().is_some_and(|text| !text.is_empty())
}

/// `decode` in `player-progress.ts`: shape-check one event document.
pub fn decode_progress_event(value: &Value) -> Result<PlayerProgressEvent, String> {
    let record = value
        .as_object()
        .ok_or_else(|| "Invalid player progress identity".to_string())?;
    let source = record
        .get("source")
        .and_then(|field| field.as_str())
        .unwrap_or("");
    let participant = record
        .get("participant")
        .and_then(|field| field.as_str())
        .unwrap_or("");
    let event = record
        .get("event")
        .and_then(|field| field.as_str())
        .unwrap_or("");
    if (source != "q1" && source != "q2" && source != "q3")
        || participant.is_empty()
        || event.is_empty()
    {
        return Err("Invalid player progress identity".to_string());
    }
    let kind = record
        .get("kind")
        .and_then(|field| field.as_str())
        .unwrap_or("");
    let award = record.get("award").map(|field| field.clone());
    if kind == "achievement" && source != "q3" {
        if let Some(value) = &award {
            if non_empty(value) {
                return Ok(PlayerProgressEvent {
                    kind: ProgressKind::Achievement,
                    source: source.to_string(),
                    participant: participant.to_string(),
                    event: event.to_string(),
                    award: Some(value.as_str().unwrap_or("").to_string()),
                    map: None,
                    score: None,
                    won: None,
                    rules: None,
                });
            }
        }
    }
    let map = record.get("map").map(|field| field.clone());
    let map_text = map.as_ref().and_then(|field| field.as_str()).unwrap_or("");
    if map_text.is_empty() {
        return Err("Invalid player progress map".to_string());
    }
    let score = record
        .get("score")
        .and_then(|field| field.as_f64())
        .filter(|number| number.is_finite());
    match kind {
        "level-completed" if source != "q3" => Ok(PlayerProgressEvent {
            kind: ProgressKind::LevelCompleted,
            source: source.to_string(),
            participant: participant.to_string(),
            event: event.to_string(),
            award: None,
            map: Some(map_text.to_string()),
            score: None,
            won: None,
            rules: None,
        }),
        "match-completed" => score
            .map(|number| PlayerProgressEvent {
                kind: ProgressKind::MatchCompleted,
                source: source.to_string(),
                participant: participant.to_string(),
                event: event.to_string(),
                award: None,
                map: Some(map_text.to_string()),
                score: Some(number),
                won: None,
                rules: None,
            })
            .ok_or_else(|| "Invalid player progress event".to_string()),
        "ranked-match" => {
            let won = record.get("won").and_then(|field| field.as_bool());
            let rules = record
                .get("rules")
                .and_then(|field| field.as_str())
                .filter(|text| text.contains(':'));
            match (score, won, rules) {
                (Some(number), Some(won), Some(rules)) => Ok(PlayerProgressEvent {
                    kind: ProgressKind::RankedMatch,
                    source: source.to_string(),
                    participant: participant.to_string(),
                    event: event.to_string(),
                    award: None,
                    map: Some(map_text.to_string()),
                    score: Some(number),
                    won: Some(won),
                    rules: Some(rules.to_string()),
                }),
                _ => Err("Invalid player progress event".to_string()),
            }
        }
        _ => Err("Invalid player progress event".to_string()),
    }
}

fn encode_progress_event(event: &PlayerProgressEvent) -> Value {
    encode_progress_event_impl(event)
}

fn encode_progress_event_impl(event: &PlayerProgressEvent) -> Value {
    let mut record = serde_json::Map::new();
    record.insert(
        "kind".to_string(),
        Value::String(event.kind.name().to_string()),
    );
    record.insert("source".to_string(), Value::String(event.source.clone()));
    record.insert(
        "participant".to_string(),
        Value::String(event.participant.clone()),
    );
    record.insert("event".to_string(), Value::String(event.event.clone()));
    if let Some(award) = &event.award {
        record.insert("award".to_string(), Value::String(award.clone()));
    }
    if let Some(map) = &event.map {
        record.insert("map".to_string(), Value::String(map.clone()));
    }
    if let Some(score) = event.score {
        record.insert("score".to_string(), serde_json::json!(score));
    }
    if let Some(won) = event.won {
        record.insert("won".to_string(), Value::Bool(won));
    }
    if let Some(rules) = &event.rules {
        record.insert("rules".to_string(), Value::String(rules.clone()));
    }
    Value::Object(record)
}

/// Duplicate identity: the `[source, participant, event]` triple.
pub fn progress_identity(event: &PlayerProgressEvent) -> String {
    serde_json::to_string(&[&event.source, &event.participant, &event.event]).unwrap_or_default()
}

/// `PlayerProgressStore` in `player-progress.ts`: one application-owned
/// writer over a JSON file. Duplicate restored events keep their original
/// durable result; unreadable progress opens as empty and is rewritten on
/// the next event.
pub struct PlayerProgressStore {
    file: PathBuf,
    events: Vec<(String, PlayerProgressEvent)>,
}

impl PlayerProgressStore {
    /// `PlayerProgressStore.open` in TS (sync): a missing file opens empty,
    /// torn or foreign text opens as empty, and a parsed document that
    /// fails its shape checks clears the store (like the absent file).
    pub fn open(file: impl Into<PathBuf>) -> Result<Self, String> {
        let file = file.into();
        let mut store = Self {
            file: file.clone(),
            events: Vec::new(),
        };
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(store),
            Err(error) => return Err(format!("player progress {}: {error}", file.display())),
        };
        let value: Value = match serde_json::from_str(&text) {
            Ok(value) => value,
            Err(_) => return Ok(store),
        };
        // JS numbers are all doubles, so `version: 2.0` passes the TS
        // `!== 1 && !== 2` check; compare as f64 to match.
        let version = value.get("version").and_then(|field| field.as_f64());
        let items = value.get("events").and_then(|field| field.as_array());
        let (Some(version), Some(items)) = (version, items) else {
            store.events.clear();
            return Ok(store);
        };
        if version != 1.0 && version != 2.0 {
            store.events.clear();
            return Ok(store);
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut decoded: Vec<(String, PlayerProgressEvent)> = Vec::new();
        for item in items {
            let event = match decode_progress_event(item) {
                Ok(event) => event,
                Err(_) => {
                    store.events.clear();
                    return Ok(store);
                }
            };
            let key = progress_identity(&event);
            if !seen.insert(key.clone()) {
                store.events.clear();
                return Ok(store);
            }
            decoded.push((key, event));
        }
        store.events = decoded;
        Ok(store)
    }

    /// All stored events, in durable order.
    pub fn all(&self) -> Vec<&PlayerProgressEvent> {
        self.events.iter().map(|(_, event)| event).collect()
    }

    /// Events for one participant.
    pub fn list(&self, participant: &str) -> Vec<&PlayerProgressEvent> {
        self.events
            .iter()
            .filter(|(_, event)| event.participant == participant)
            .map(|(_, event)| event)
            .collect()
    }

    /// `record` in TS: decode the input (invalid input is rejected),
    /// dedup by identity triple, and persist version 2 atomically.
    /// Returns `true` when the event was durable the first time.
    pub fn record(&mut self, input: PlayerProgressEvent) -> Result<bool, String> {
        let event = decode_progress_event(&encode_progress_event_impl(&input))?;
        let key = progress_identity(&event);
        if self.events.iter().any(|(known, _)| *known == key) {
            return Ok(false);
        }
        let mut pending: Vec<PlayerProgressEvent> =
            self.events.iter().map(|(_, e)| e.clone()).collect();
        pending.push(event.clone());
        let document = serde_json::json!({
            "version": 2,
            "events": pending.iter().map(encode_progress_event_impl).collect::<Vec<_>>(),
        });
        let text = serde_json::to_string(&document)
            .map_err(|error| format!("player progress encode: {error}"))?;
        if let Some(parent) = self.file.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| format!("player progress directory: {error}"))?;
            }
        }
        let temporary = {
            let mut name = self.file.as_os_str().to_os_string();
            name.push(".pending");
            PathBuf::from(name)
        };
        std::fs::write(&temporary, format!("{text}\n"))
            .map_err(|error| format!("player progress write: {error}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&temporary, &self.file)
            .map_err(|error| format!("player progress rename: {error}"))?;
        self.events.push((key, event));
        Ok(true)
    }

    /// Writes are synchronous in this port; kept so `flush` call sites
    /// (the TS tail chain) port unchanged.
    pub fn flush(&self) -> Result<(), String> {
        Ok(())
    }
}

/// `entry` in `player-progress-library.ts`: map one event to its library
/// row. The id is the JSON identity triple (no spaces, as
/// `JSON.stringify` emits) and the score keeps JS number formatting
/// (`12`, not `12.0`; fractions preserved) — the `i64` kernel in
/// `player_progress_library` truncates both, so the live host maps here.
fn library_entry(event: &PlayerProgressEvent) -> LibraryEntry {
    let id = progress_identity(event);
    let family = event.source.to_uppercase();
    match event.kind {
        ProgressKind::Achievement => LibraryEntry {
            id,
            label: event.award.clone().unwrap_or_default(),
            detail: format!("{family} · Achievement earned"),
        },
        ProgressKind::LevelCompleted => LibraryEntry {
            id,
            label: event.map.clone().unwrap_or_default(),
            detail: format!("{family} · Level completed"),
        },
        ProgressKind::MatchCompleted | ProgressKind::RankedMatch => LibraryEntry {
            id,
            label: event.map.clone().unwrap_or_default(),
            detail: format!(
                "{family} · Match completed · Score {}",
                event.score.unwrap_or(0.0)
            ),
        },
    }
}

/// The retained store seam (`store: () => Promise<PlayerProgressStore>`
/// in TS). The provider hands over the one retained store per load; this
/// host only reads (`list`), so it never becomes a second writer.
pub type ProgressStoreProvider = Box<dyn FnMut() -> Result<PlayerProgressStore, String>>;

/// The retained participant seam (`participant: () => string` in TS,
/// which the startup host implements by throwing when no local seat is
/// bound; `Err` carries that throw).
pub type ProgressParticipantProvider = Box<dyn FnMut() -> Result<String, String>>;

/// `PlayerProgressLibrary` in `player-progress-library.ts`: the library
/// menu host over one retained store. Never creates a second writer; rows
/// are the store's events for the current participant.
pub struct PlayerProgressLibrary {
    rows: Vec<LibraryEntry>,
    message: String,
    generation: u64,
    store_provider: Option<ProgressStoreProvider>,
    participant_provider: Option<ProgressParticipantProvider>,
}

impl PlayerProgressLibrary {
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            message: String::new(),
            generation: 0,
            store_provider: None,
            participant_provider: None,
        }
    }

    /// The TS constructor: retain the store and participant providers
    /// that `load`/`refresh` consult on every cycle.
    pub fn with_providers(
        store: impl FnMut() -> Result<PlayerProgressStore, String> + 'static,
        participant: impl FnMut() -> Result<String, String> + 'static,
    ) -> Self {
        Self {
            rows: Vec::new(),
            message: String::new(),
            generation: 0,
            store_provider: Some(Box::new(store)),
            participant_provider: Some(Box::new(participant)),
        }
    }

    pub fn entries(&self) -> &[LibraryEntry] {
        &self.rows
    }

    pub fn status(&self) -> &str {
        &self.message
    }

    /// `refresh` in TS (`void this.load()`): run one load cycle and
    /// discard its rejection, exactly like the fire-and-forget call.
    pub fn refresh(&mut self) {
        let _ = self.load_live();
    }

    /// `load` in TS (sync): refresh the rows for `participant`.
    pub fn load(&mut self, store: &PlayerProgressStore, participant: &str) -> Result<(), String> {
        let generation = {
            self.generation += 1;
            self.generation
        };
        self.rows.clear();
        self.message = "Loading progress...".to_string();
        let rows: Vec<LibraryEntry> = store
            .list(participant)
            .iter()
            .map(|event| library_entry(event))
            .collect();
        if generation != self.generation {
            return Ok(());
        }
        self.rows = rows;
        self.message = progress_status(&self.rows);
        Ok(())
    }

    /// The provider-driven `load` in TS: bump the generation, read the
    /// participant (a throw here propagates before any state changes,
    /// as in TS where it precedes the `try`), publish the loading
    /// state, then consult the store provider. A participant that
    /// changed across the store leg aborts silently with the loading
    /// state retained, on both the success and the error path; a store
    /// failure with the participant unchanged clears the rows and
    /// reports `Cannot read progress: …`.
    pub fn load_live(&mut self) -> Result<(), String> {
        let (mut store_provider, mut participant_provider) =
            match (self.store_provider.take(), self.participant_provider.take()) {
                (Some(store), Some(participant)) => (store, participant),
                (store, participant) => {
                    self.store_provider = store;
                    self.participant_provider = participant;
                    return Err("Player progress library has no live providers".to_string());
                }
            };
        let result = self.load_live_inner(&mut *store_provider, &mut *participant_provider);
        self.store_provider = Some(store_provider);
        self.participant_provider = Some(participant_provider);
        result
    }

    fn load_live_inner(
        &mut self,
        store_provider: &mut dyn FnMut() -> Result<PlayerProgressStore, String>,
        participant_provider: &mut dyn FnMut() -> Result<String, String>,
    ) -> Result<(), String> {
        self.generation += 1;
        let generation = self.generation;
        let participant = participant_provider()?;
        self.rows.clear();
        self.message = "Loading progress...".to_string();
        // The TS stale guard, shared by the `try` and `catch` legs:
        // `generation !== this.generation || participant !==
        // this.participant()` short-circuits, so the participant is
        // only re-read when the generation still matches; a throw
        // from that re-read propagates (in TS it re-throws out of the
        // `catch` guard), leaving the loading state in place.
        let stale = |library: &Self,
                     participant_provider: &mut dyn FnMut() -> Result<String, String>|
         -> Result<bool, String> {
            if generation != library.generation {
                return Ok(true);
            }
            Ok(participant_provider()? != participant)
        };
        match store_provider() {
            Ok(store) => {
                if stale(self, participant_provider)? {
                    return Ok(());
                }
                self.rows = store
                    .list(&participant)
                    .iter()
                    .map(|event| library_entry(event))
                    .collect();
                self.message = progress_status(&self.rows);
                Ok(())
            }
            Err(error) => {
                if stale(self, participant_provider)? {
                    return Ok(());
                }
                self.rows.clear();
                self.message = format!("Cannot read progress: {error}");
                Ok(())
            }
        }
    }

    /// `activate` in TS: show the chosen row as the status message.
    pub fn activate(&mut self, id: &str) {
        if let Some(text) = progress_activation(&self.rows, id) {
            self.message = text;
        }
    }

    /// The store path behind this library (for persistence tests).
    pub fn store_path(store: &PlayerProgressStore) -> &Path {
        &store.file
    }
}

impl Default for PlayerProgressLibrary {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests_progress {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_file(tag: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "qa-progress-{}-{}-{}.json",
            std::process::id(),
            tag,
            id
        ))
    }

    fn achievement() -> PlayerProgressEvent {
        PlayerProgressEvent {
            kind: ProgressKind::Achievement,
            source: "q2".to_string(),
            participant: "alice".to_string(),
            event: "evt-1".to_string(),
            award: Some("Gold Star".to_string()),
            map: None,
            score: None,
            won: None,
            rules: None,
        }
    }

    fn match_event(participant: &str, event: &str) -> PlayerProgressEvent {
        PlayerProgressEvent {
            kind: ProgressKind::MatchCompleted,
            source: "q3".to_string(),
            participant: participant.to_string(),
            event: event.to_string(),
            award: None,
            map: Some("q3dm1".to_string()),
            score: Some(12.0),
            won: None,
            rules: None,
        }
    }

    #[test]
    fn record_dedups_and_lists() {
        let file = temp_file("dedup");
        let mut store = PlayerProgressStore::open(&file).unwrap();
        assert!(store.all().is_empty());
        assert!(store.record(achievement()).unwrap());
        assert!(!store.record(achievement()).unwrap());
        store.record(match_event("bob", "evt-2")).unwrap();
        assert_eq!(store.all().len(), 2);
        assert_eq!(store.list("alice").len(), 1);
        assert_eq!(store.list("bob").len(), 1);
        assert!(store.list("carol").is_empty());
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn persistence_round_trip_is_version_two() {
        let file = temp_file("roundtrip");
        let mut store = PlayerProgressStore::open(&file).unwrap();
        store.record(achievement()).unwrap();
        store.record(match_event("alice", "evt-9")).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("\"version\":2") || text.contains("\"version\": 2"));
        let reopened = PlayerProgressStore::open(&file).unwrap();
        assert_eq!(reopened.all().len(), 2);
        let mut dup = reopened;
        assert!(!dup.record(achievement()).unwrap());
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn torn_and_invalid_open_empty() {
        let file = temp_file("torn");
        std::fs::write(&file, "{not json").unwrap();
        let store = PlayerProgressStore::open(&file).unwrap();
        assert!(store.all().is_empty());
        std::fs::write(&file, r#"{"version": 99, "events": []}"#).unwrap();
        let store = PlayerProgressStore::open(&file).unwrap();
        assert!(store.all().is_empty());
        let dup = serde_json::json!({
            "version": 2,
            "events": [encode_progress_event_impl(&achievement()), encode_progress_event_impl(&achievement())],
        });
        std::fs::write(&file, serde_json::to_string(&dup).unwrap()).unwrap();
        let store = PlayerProgressStore::open(&file).unwrap();
        assert!(store.all().is_empty());
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn decode_rejects_invalid_shapes() {
        let bad = serde_json::json!({"kind": "achievement", "source": "q3", "participant": "a", "event": "e", "award": "x"});
        assert_eq!(
            decode_progress_event(&bad).unwrap_err(),
            "Invalid player progress map"
        );
        let bad = serde_json::json!({"kind": "level-completed", "source": "q2", "participant": "", "event": "e", "map": "m"});
        assert_eq!(
            decode_progress_event(&bad).unwrap_err(),
            "Invalid player progress identity"
        );
        let bad = serde_json::json!({"kind": "ranked-match", "source": "q1", "participant": "a", "event": "e", "map": "m", "score": 1.0, "won": true, "rules": "norules"});
        assert_eq!(
            decode_progress_event(&bad).unwrap_err(),
            "Invalid player progress event"
        );
        let good = serde_json::json!({"kind": "ranked-match", "source": "q1", "participant": "a", "event": "e", "map": "m", "score": 1.0, "won": true, "rules": "q1:ctf"});
        assert_eq!(
            decode_progress_event(&good).unwrap().kind,
            ProgressKind::RankedMatch
        );
    }

    #[test]
    fn library_load_activate_status() {
        let file = temp_file("library");
        let mut store = PlayerProgressStore::open(&file).unwrap();
        store.record(achievement()).unwrap();
        let mut library = PlayerProgressLibrary::new();
        library.load(&store, "alice").unwrap();
        assert_eq!(library.entries().len(), 1);
        assert_eq!(library.entries()[0].label, "Gold Star");
        assert_eq!(library.status(), "1 progress records");
        let id = library.entries()[0].id.clone();
        library.activate(&id);
        assert_eq!(library.status(), "Gold Star: Q2 · Achievement earned");
        library.load(&store, "nobody").unwrap();
        assert_eq!(
            library.status(),
            "No recorded achievements or completed levels for this player."
        );
        let _ = std::fs::remove_file(&file);
    }
}
