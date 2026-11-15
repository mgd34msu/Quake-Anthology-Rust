// SPDX-License-Identifier: GPL-2.0-or-later
//! Settings spec and layer store.
//! Port of `src/settings/setting-spec.ts` (`SettingCategory`,
//! `CvarSettingSpec`), `src/settings/restart.ts` (`RestartKind`) and
//! the `LayerStore`/`GameLayers` persistence of
//! `src/settings/layers.ts` (the pure kernels live in
//! `setting_layers`, the spellings in `setting_spellings`).
//! Documents load/save as JSON through `std::fs` under the store
//! root; a damaged file reads as the absent one, the next save
//! replaces it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use quake_contracts::ui::UiChoice;
use serde_json::Value;

use crate::setting_declarations::LayerFormat;
use crate::setting_layers::{
    absorb_changes, detect_hand_edits, effective_set, empty_high, empty_overrides,
    seed_high, v1_setting, EffectiveSet, GameOverrides, HighLevel, LayerBind, LAYER_VERSION,
};
use crate::setting_spellings::{setting_for, to_canonical};

/// `SettingCategory` in `src/settings/setting-spec.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingCategory {
    Display,
    Video,
    Audio,
    Input,
    Network,
    Accessibility,
    Language,
}

impl SettingCategory {
    pub fn name(self) -> &'static str {
        match self {
            Self::Display => "display",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Input => "input",
            Self::Network => "network",
            Self::Accessibility => "accessibility",
            Self::Language => "language",
        }
    }
}

/// `RestartKind` in `src/settings/restart.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestartKind {
    Video,
    Input,
    Audio,
}

impl RestartKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Input => "input",
            Self::Audio => "audio",
        }
    }
}

/// The kind leg of a `CvarSettingSpec`.
#[derive(Clone, Debug, PartialEq)]
pub enum CvarSettingSpecKind {
    Toggle,
    Slider {
        minimum: f64,
        maximum: f64,
        step: f64,
    },
    Choice {
        choices: Vec<UiChoice>,
    },
    TextEntry {
        maximum_length: usize,
        submit_only: bool,
    },
}

/// `CvarSettingSpec` in `src/settings/setting-spec.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CvarSettingSpec {
    pub name: String,
    pub label: String,
    pub category: SettingCategory,
    pub restart: Option<RestartKind>,
    pub group: Option<String>,
    pub kind: CvarSettingSpecKind,
}

/// `LayerSnapshot` in `src/settings/layers.ts`: what the engine knows
/// of a game's native file, in canonical spellings. Cvars are the
/// canonical value map shared with the layer kernels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayerSnapshot {
    pub binds: HashMap<String, LayerBind>,
    pub cvars: HashMap<String, String>,
}

/// `WrittenRecord` in `src/settings/layers.ts`: what the engine last
/// wrote to a game's native file; hand-edits are differences from it.
/// Binds map a key to its command, `""` for an unbind.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WrittenRecord {
    pub binds: HashMap<String, String>,
    pub cvars: HashMap<String, String>,
}

/// `snapshotOf` in `src/settings/layers.ts`.
pub fn snapshot_of(record: &WrittenRecord) -> LayerSnapshot {
    let binds = record
        .binds
        .iter()
        .map(|(key, command)| {
            (
                key.clone(),
                LayerBind {
                    key: key.clone(),
                    command: Some(command.clone()),
                },
            )
        })
        .collect();
    let cvars = record.cvars.clone();
    LayerSnapshot { binds, cvars }
}

/// The record half of `recordWritten` in `src/settings/layers.ts`.
pub fn record_of(snapshot: &LayerSnapshot) -> WrittenRecord {
    let binds = snapshot
        .binds
        .iter()
        .map(|(key, bind)| (key.clone(), bind.command.clone().unwrap_or_default()))
        .collect();
    let cvars = snapshot.cvars.clone();
    WrittenRecord { binds, cvars }
}

/// `encodeURIComponent`: percent-encode every UTF-8 byte outside
/// `A-Z a-z 0-9 - _ . ! ~ * ' ( )`.
pub fn encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        let unreserved = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')');
        if unreserved {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn fold(key: &str) -> String {
    key.to_lowercase()
}

fn is_record(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Object(_)))
}

fn binds_from_value(value: Option<&Value>) -> HashMap<String, LayerBind> {
    let mut out = HashMap::new();
    let Some(Value::Object(entries)) = value else {
        return out;
    };
    for (key, entry) in entries {
        let Value::Object(fields) = entry else {
            continue;
        };
        let Some(bound) = fields.get("key").and_then(Value::as_str) else {
            continue;
        };
        let command = match fields.get("command") {
            Some(Value::String(text)) => Some(text.clone()),
            Some(Value::Null) => None,
            _ => continue,
        };
        out.insert(key.clone(), LayerBind {
            key: bound.to_string(),
            command,
        });
    }
    out
}

fn cvars_from_value(value: Option<&Value>, version: i32) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(Value::Object(entries)) = value else {
        return out;
    };
    for (key, entry) in entries {
        let Value::Object(fields) = entry else {
            continue;
        };
        let Some(name) = fields.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(text) = fields.get("value").and_then(Value::as_str) else {
            continue;
        };
        if version >= LAYER_VERSION {
            out.insert(name.to_string(), text.to_string());
        } else if let Some((canonical, value)) = to_canonical(name, text) {
            out.insert(canonical, value);
        }
        let _ = key;
    }
    out
}

fn binds_to_json(binds: &HashMap<String, LayerBind>) -> Value {
    let mut map = serde_json::Map::new();
    for (key, bind) in binds {
        map.insert(
            key.clone(),
            serde_json::json!({
                "key": bind.key,
                "command": bind.command,
            }),
        );
    }
    Value::Object(map)
}

fn cvars_to_json(cvars: &HashMap<String, String>) -> Value {
    let mut map = serde_json::Map::new();
    for (key, value) in cvars {
        map.insert(
            key.clone(),
            serde_json::json!({"name": key, "value": value}),
        );
    }
    Value::Object(map)
}

fn settings_to_json(settings: &HashMap<String, String>) -> Value {
    let mut map = serde_json::Map::new();
    for (name, value) in settings {
        map.insert(name.clone(), Value::String(value.clone()));
    }
    Value::Object(map)
}

/// A loaded game layer: overrides plus the write record the engine
/// last saved for the game (`LayerStore.loadGame`).
#[derive(Clone, Debug, Default)]
pub struct LoadedGame {
    pub overrides: GameOverrides,
    pub record: Option<WrittenRecord>,
}

/// `LayerStore` in `src/settings/layers.ts`: the high level and each
/// game's layer state persisted as JSON beside the engine's other
/// settings.
#[derive(Clone, Debug)]
pub struct LayerStore {
    root: PathBuf,
}

impl LayerStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn file_path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    /// Stored text for `name`, or `None` when the file is absent or
    /// unreadable (`ConfigStore.loadText`).
    pub fn load_text(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.file_path(name)).ok()
    }

    /// Write `contents` for `name`, creating parent directories
    /// (`ConfigStore.dump` over `std::fs`).
    pub fn dump_text(&self, name: &str, contents: &str) -> std::io::Result<()> {
        let path = self.file_path(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, contents)
    }

    fn read_document(&self, name: &str) -> Option<(i32, serde_json::Map<String, Value>)> {
        let text = self.load_text(name)?;
        let value: Value = serde_json::from_str(&text).ok()?;
        let Value::Object(document) = value else {
            return None;
        };
        let version = if document
            .get("version")
            .and_then(Value::as_i64)
            .is_some_and(|version| version == LAYER_VERSION as i64)
        {
            LAYER_VERSION
        } else {
            1
        };
        Some((version, document))
    }

    /// Null when no game has ever written a high level.
    pub fn load_high(&self) -> Option<HighLevel> {
        let (version, document) = self.read_document("layers/high.json")?;
        let mut high = empty_high();
        if let Some(Value::Object(settings)) = document.get("settings") {
            for (name, value) in settings {
                let Some(text) = value.as_str() else {
                    continue;
                };
                if version >= LAYER_VERSION {
                    high.settings.insert(name.clone(), text.to_string());
                } else if name == "invertPitch" {
                    high.settings.insert(
                        "m_pitch".to_string(),
                        if text == "1" { "-0.022" } else { "0.022" }.to_string(),
                    );
                } else if let Some(canonical) = v1_setting(name) {
                    high.settings.insert(canonical.to_string(), text.to_string());
                }
            }
        }
        high.binds = binds_from_value(document.get("binds"));
        if version < LAYER_VERSION {
            let _ = self.save_high(&high);
        }
        Some(high)
    }

    pub fn save_high(&self, high: &HighLevel) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(&serde_json::json!({
            "version": LAYER_VERSION,
            "settings": settings_to_json(&high.settings),
            "binds": binds_to_json(&high.binds),
        }))
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        self.dump_text("layers/high.json", &format!("{text}\n"))
    }

    pub fn load_game(&self, id: &str) -> LoadedGame {
        let name = format!("layers/games/{}.json", encode_uri_component(id));
        let Some((version, document)) = self.read_document(&name) else {
            return LoadedGame::default();
        };
        let loaded = LoadedGame {
            overrides: {
                let overrides = document.get("overrides");
                let binds = if is_record(overrides.and_then(|value| value.get("binds"))) {
                    binds_from_value(overrides.and_then(|value| value.get("binds")))
                } else {
                    HashMap::new()
                };
                let cvars = if is_record(overrides) {
                    cvars_from_value(overrides.and_then(|value| value.get("cvars")), version)
                } else {
                    HashMap::new()
                };
                GameOverrides { binds, cvars }
            },
            record: match document.get("written") {
                Some(Value::Object(written)) => Some(WrittenRecord {
                    binds: binds_from_value(written.get("binds"))
                        .into_iter()
                        .map(|(key, bind)| (key, bind.command.unwrap_or_default()))
                        .collect(),
                    cvars: cvars_from_value(written.get("cvars"), version),
                }),
                _ => None,
            },
        };
        if version < LAYER_VERSION {
            let _ = self.save_game(id, &loaded.overrides, loaded.record.as_ref().map(snapshot_of).as_ref());
        }
        loaded
    }

    pub fn save_game(
        &self,
        id: &str,
        overrides: &GameOverrides,
        record: Option<&LayerSnapshot>,
    ) -> std::io::Result<()> {
        let name = format!("layers/games/{}.json", encode_uri_component(id));
        let written = record.map(|snapshot| {
            serde_json::json!({
                "binds": binds_to_json(&snapshot.binds),
                "cvars": cvars_to_json(&snapshot.cvars),
            })
        });
        let text = serde_json::to_string_pretty(&serde_json::json!({
            "version": LAYER_VERSION,
            "overrides": {
                "binds": binds_to_json(&overrides.binds),
                "cvars": cvars_to_json(&overrides.cvars),
            },
            "written": written,
        }))
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        self.dump_text(&name, &format!("{text}\n"))
    }
}

/// `GameLayers` in `src/settings/layers.ts`: one game's view of the
/// layers. The game's native file is read and written through it.
pub struct GameLayers {
    store: LayerStore,
    format: LayerFormat,
    game_id: String,
    high: Option<HighLevel>,
    overrides: GameOverrides,
    record: Option<WrittenRecord>,
    loaded: EffectiveSet,
    default_binds: HashMap<String, LayerBind>,
    local_binds: HashSet<String>,
    local_cvars: HashSet<String>,
    ready: bool,
}

impl GameLayers {
    pub fn new(root: impl Into<PathBuf>, format: LayerFormat, game_id: impl Into<String>) -> Self {
        Self {
            store: LayerStore::new(root),
            format,
            game_id: game_id.into(),
            high: None,
            overrides: empty_overrides(),
            record: None,
            loaded: EffectiveSet::default(),
            default_binds: HashMap::new(),
            local_binds: HashSet::new(),
            local_cvars: HashSet::new(),
            ready: false,
        }
    }

    pub fn format(&self) -> LayerFormat {
        self.format
    }

    pub fn game_id(&self) -> &str {
        &self.game_id
    }

    /// The effective set the game started from, which the next absorb
    /// measures changes against.
    pub fn loaded(&self) -> &EffectiveSet {
        &self.loaded
    }

    pub fn high_level(&self) -> HighLevel {
        self.high.clone().unwrap_or_else(empty_high)
    }

    pub fn game_overrides(&self) -> &GameOverrides {
        &self.overrides
    }

    pub fn is_ready(&self) -> bool {
        self.ready
    }

    /// The bindings in force once the game's `default.cfg` ran; they
    /// sit beneath the high level and are not the player's decisions.
    pub fn note_default_binds(&mut self, binds: &[(String, String)]) {
        self.default_binds = binds
            .iter()
            .map(|(key, command)| {
                (
                    fold(key),
                    LayerBind {
                        key: key.clone(),
                        command: Some(command.clone()),
                    },
                )
            })
            .collect();
    }

    /// The player kept this binding to this game with a local form;
    /// the key is in the engine's own spelling.
    pub fn note_local_bind(&mut self, key: &str) {
        self.local_binds.insert(fold(key));
    }

    /// The player kept a cvar, in any of its spellings, to this game.
    pub fn note_local_cvar(&mut self, name: &str) {
        let canonical = setting_for(name)
            .map(|found| found.setting.canonical.to_string())
            .unwrap_or_else(|| name.to_lowercase());
        self.local_cvars.insert(canonical);
    }

    /// Resolve the layers against the game's native file: seed an
    /// empty high level from the first file met, fold hand-edits into
    /// the overrides, and answer the effective set.
    pub fn resolve(&mut self, file: &LayerSnapshot) -> Result<EffectiveSet, String> {
        let game = self.store.load_game(&self.game_id);
        self.overrides = game.overrides;
        self.record = game.record;
        let mut high = self.store.load_high();
        let mut dirty_high = false;
        let mut dirty_game = false;
        if high.is_none() {
            let seeded = match &self.record {
                None => seed_high(self.format, &file.binds, &file.cvars, &self.default_binds),
                Some(_) => empty_high(),
            };
            dirty_high = !seeded.binds.is_empty() || !seeded.settings.is_empty();
            high = Some(seeded);
        } else {
            let existing = high.as_ref().expect("high level is present");
            if self.record.is_none() {
                // A native file the engine has not written yet is
                // the player's own: where it differs from the high
                // level it is this game's override.
                dirty_game = detect_hand_edits(
                    self.format,
                    &file.binds,
                    &file.cvars,
                    &HashMap::new(),
                    &HashMap::new(),
                    existing,
                    &mut self.overrides,
                );
            }
        }
        let high = high.expect("high level is loaded or seeded");
        if self.record.is_some() {
            let record = self.record.as_ref().expect("record is present");
            dirty_game = detect_hand_edits(
                self.format,
                &file.binds,
                &file.cvars,
                &record.binds,
                &record.cvars,
                &high,
                &mut self.overrides,
            );
        }
        if dirty_high {
            self.store.save_high(&high).map_err(|error| error.to_string())?;
        }
        if dirty_game {
            let snapshot = self.record.as_ref().map(snapshot_of);
            self.store
                .save_game(&self.game_id, &self.overrides, snapshot.as_ref())
                .map_err(|error| error.to_string())?;
        }
        self.high = Some(high.clone());
        self.loaded = effective_set(self.format, &high, &self.overrides);
        self.ready = true;
        Ok(self.loaded.clone())
    }

    /// Take the session's changes into the layers and answer the full
    /// effective set to write.
    pub fn absorb(
        &mut self,
        current_binds: &[(String, String)],
        current_cvars: &HashMap<String, String>,
        reset_value: &dyn Fn(&str) -> Option<String>,
    ) -> Result<EffectiveSet, String> {
        if !self.ready || self.high.is_none() {
            return Err("Settings layers were not read before they were written".to_string());
        }
        let high = self.high.as_mut().expect("high level is ready");
        let local_binds: Vec<String> = self.local_binds.iter().cloned().collect();
        let local_cvars: Vec<String> = self.local_cvars.iter().cloned().collect();
        let touched = absorb_changes(
            self.format,
            &self.loaded,
            current_binds,
            current_cvars,
            &self.default_binds,
            reset_value,
            &local_binds,
            &local_cvars,
            high,
            &mut self.overrides,
        );
        if touched.high {
            self.store.save_high(high).map_err(|error| error.to_string())?;
        }
        self.loaded = effective_set(self.format, high, &self.overrides);
        self.local_binds.clear();
        self.local_cvars.clear();
        if touched.overrides {
            let snapshot = self.record.as_ref().map(snapshot_of);
            self.store
                .save_game(&self.game_id, &self.overrides, snapshot.as_ref())
                .map_err(|error| error.to_string())?;
        }
        Ok(self.loaded.clone())
    }

    /// Remember what was just written, so later differences in the
    /// file are the player's hand-edits.
    pub fn record_written(&mut self, file: &LayerSnapshot) -> Result<(), String> {
        self.record = Some(record_of(file));
        self.store
            .save_game(&self.game_id, &self.overrides, Some(file))
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod settings_store_tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "quake-settings-store-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn sample_snapshot() -> LayerSnapshot {
        let mut binds = HashMap::new();
        binds.insert(
            "7".to_string(),
            LayerBind { key: "7".to_string(), command: Some("impulse 3".to_string()) },
        );
        let mut cvars = HashMap::new();
        cvars.insert("volume".to_string(), "0.5".to_string());
        LayerSnapshot { binds, cvars }
    }

    #[test]
    fn spec_names() {
        assert_eq!(SettingCategory::Display.name(), "display");
        assert_eq!(SettingCategory::Language.name(), "language");
        assert_eq!(RestartKind::Audio.name(), "audio");
        let spec = CvarSettingSpec {
            name: "volume".to_string(),
            label: "Volume".to_string(),
            category: SettingCategory::Audio,
            restart: None,
            group: None,
            kind: CvarSettingSpecKind::Slider { minimum: 0.0, maximum: 1.0, step: 0.05 },
        };
        assert_eq!(spec.category, SettingCategory::Audio);
        assert_eq!(encode_uri_component("q1/id1"), "q1%2Fid1");
        assert_eq!(encode_uri_component("plain-1_2"), "plain-1_2");
    }

    #[test]
    fn high_round_trip_through_disk() {
        let root = temp_root("high");
        let store = LayerStore::new(&root);
        let mut high = empty_high();
        high.settings.insert("volume".to_string(), "0.7".to_string());
        high.binds.insert(
            "7".to_string(),
            LayerBind { key: "7".to_string(), command: Some("impulse 3".to_string()) },
        );
        high.binds.insert(
            "8".to_string(),
            LayerBind { key: "8".to_string(), command: None },
        );
        store.save_high(&high).unwrap();
        let text = store.load_text("layers/high.json").unwrap();
        assert!(text.contains("\"version\": 2"));
        let loaded = store.load_high().unwrap();
        assert_eq!(loaded.settings.get("volume").map(String::as_str), Some("0.7"));
        assert_eq!(loaded.binds.get("7").and_then(|b| b.command.as_deref()), Some("impulse 3"));
        assert_eq!(loaded.binds.get("8"), Some(&LayerBind { key: "8".to_string(), command: None }));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn game_round_trip_through_disk() {
        let root = temp_root("game");
        let store = LayerStore::new(&root);
        let mut overrides = empty_overrides();
        overrides.binds.insert(
            "7".to_string(),
            LayerBind { key: "7".to_string(), command: Some("impulse 9".to_string()) },
        );
        overrides.cvars.insert("volume".to_string(), "0.9".to_string());
        let snapshot = sample_snapshot();
        store.save_game("q1/id1", &overrides, Some(&snapshot)).unwrap();
        let loaded = store.load_game("q1/id1");
        assert_eq!(
            loaded.overrides.binds.get("7").and_then(|b| b.command.as_deref()),
            Some("impulse 9")
        );
        assert_eq!(loaded.overrides.cvars.get("volume").map(String::as_str), Some("0.9"));
        let record = loaded.record.expect("record is present");
        assert_eq!(record.binds.get("7").map(String::as_str), Some("impulse 3"));
        assert_eq!(record.cvars.get("volume").map(String::as_str), Some("0.5"));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn v1_high_migrates_and_rewrites() {
        let root = temp_root("v1");
        let store = LayerStore::new(&root);
        store
            .dump_text(
                "layers/high.json",
                r#"{"version":1,"settings":{"musicVolume":"0.5","invertPitch":"1","unknown":"x"},"binds":{}}"#,
            )
            .unwrap();
        let loaded = store.load_high().unwrap();
        assert_eq!(loaded.settings.get("bgmvolume").map(String::as_str), Some("0.5"));
        assert_eq!(loaded.settings.get("m_pitch").map(String::as_str), Some("-0.022"));
        assert!(!loaded.settings.contains_key("unknown"));
        let rewritten = store.load_text("layers/high.json").unwrap();
        assert!(rewritten.contains("\"version\": 2"));
        assert!(rewritten.contains("bgmvolume"));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn damaged_file_reads_as_absent() {
        let root = temp_root("damaged");
        let store = LayerStore::new(&root);
        store.dump_text("layers/high.json", "not json").unwrap();
        assert!(store.load_high().is_none());
        store.dump_text("layers/high.json", r#"["array"]"#).unwrap();
        assert!(store.load_high().is_none());
        assert_eq!(store.load_game("missing").record, None);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn layers_resolve_seeds_and_absorbs() {
        let root = temp_root("layers");
        let file = sample_snapshot();
        let mut layers = GameLayers::new(&root, LayerFormat::Quake3, "q1/id1");
        let effective = layers.resolve(&file).unwrap();
        assert!(layers.is_ready());
        assert_eq!(layers.high_level().settings.get("volume").map(String::as_str), Some("0.5"));
        assert_eq!(effective.cvars.get("volume").map(String::as_str), Some("0.5"));
        let mut current = HashMap::new();
        current.insert("volume".to_string(), "0.9".to_string());
        let effective = layers.absorb(&[], &current, &|_| None).unwrap();
        assert_eq!(layers.high_level().settings.get("volume").map(String::as_str), Some("0.9"));
        assert_eq!(effective.cvars.get("volume").map(String::as_str), Some("0.9"));
        layers.record_written(&file).unwrap();
        assert_eq!(
            layers.game_overrides().cvars.get("volume").map(String::as_str),
            None
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn layers_routes_local_changes() {
        let root = temp_root("local");
        let file = sample_snapshot();
        let mut layers = GameLayers::new(&root, LayerFormat::Quake3, "q1/id1");
        layers.resolve(&file).unwrap();
        layers.note_local_bind("9");
        layers.note_local_cvar("volume");
        let mut current = HashMap::new();
        current.insert("volume".to_string(), "0.9".to_string());
        let binds = vec![("9".to_string(), "impulse 9".to_string())];
        layers.absorb(&binds, &current, &|_| None).unwrap();
        assert!(layers.game_overrides().binds.contains_key("9"));
        assert_eq!(
            layers.game_overrides().cvars.get("volume").map(String::as_str),
            Some("0.9")
        );
        assert_eq!(
            layers.high_level().settings.get("volume").map(String::as_str),
            Some("0.5")
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn absorb_before_resolve_fails() {
        let root = temp_root("absorb");
        let mut layers = GameLayers::new(&root, LayerFormat::Quake3, "q1/id1");
        let error = layers.absorb(&[], &HashMap::new(), &|_| None).unwrap_err();
        assert_eq!(error, "Settings layers were not read before they were written");
        std::fs::remove_dir_all(&root).ok();
    }
}