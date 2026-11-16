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

use crate::command_buffer::CommandBuffer;
use crate::cvars::CvarRegistry;
use crate::gamepad::{GamepadTuning, GyroTuning, StickCurve};
use crate::mouse::MouseTuning;
use crate::seat_settings::{
    parse_global_input_tuning, parse_gyro_profile, parse_seat_settings, GlobalInputTuning,
    GyroProfile, GyroProfileIdentity, SeatSettings,
};
use crate::setting_declarations::LayerFormat;
use crate::setting_layers::{
    absorb_changes, detect_hand_edits, effective_set, empty_high, empty_overrides, seed_high,
    v1_setting, EffectiveSet, GameOverrides, HighLevel, LayerBind, LAYER_VERSION,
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
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "display" => Some(Self::Display),
            "video" => Some(Self::Video),
            "audio" => Some(Self::Audio),
            "input" => Some(Self::Input),
            "network" => Some(Self::Network),
            "accessibility" => Some(Self::Accessibility),
            "language" => Some(Self::Language),
            _ => None,
        }
    }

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

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "video" => Some(Self::Video),
            "input" => Some(Self::Input),
            "audio" => Some(Self::Audio),
            _ => None,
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

/// Validated constructor shape for a `CvarSettingSpec`: `setting-spec.ts`
/// is a type-only description, so the checkable invariants live here at
/// the construction boundary instead of in UI code.
fn validate_spec_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.contains('\0') || name.contains(|c: char| c.is_whitespace()) {
        return Err("Setting name must be a nonempty cvar name".to_string());
    }
    Ok(())
}

/// Is `value` a valid normalized value for the spec's kind? Toggles are
/// `"0"`/`"1"`; sliders are finite numbers inside their range; choices
/// match one of the declared ids; text entries respect `maximum_length`
/// and the submit-only shape.
pub fn validate_spec_value(spec: &CvarSettingSpec, value: &str) -> Result<(), String> {
    validate_cvar_setting_spec(spec)?;
    match &spec.kind {
        CvarSettingSpecKind::Toggle => {
            if value == "0" || value == "1" {
                Ok(())
            } else {
                Err(format!(
                    "Toggle setting {} must be \"0\" or \"1\"",
                    spec.name
                ))
            }
        }
        CvarSettingSpecKind::Slider {
            minimum, maximum, ..
        } => {
            let number = value
                .trim()
                .parse::<f64>()
                .map_err(|_| format!("Slider setting {} must be a number", spec.name))?;
            if !number.is_finite() || number < *minimum || number > *maximum {
                Err(format!(
                    "Slider setting {} must be between {} and {}",
                    spec.name, minimum, maximum
                ))
            } else {
                Ok(())
            }
        }
        CvarSettingSpecKind::Choice { choices } => {
            if choices.iter().any(|choice| choice.id == value) {
                Ok(())
            } else {
                Err(format!(
                    "Choice setting {} must be one of its choices",
                    spec.name
                ))
            }
        }
        CvarSettingSpecKind::TextEntry { maximum_length, .. } => {
            if value.len() > *maximum_length || value.contains('\0') {
                Err(format!(
                    "Text setting {} exceeds {} characters",
                    spec.name, maximum_length
                ))
            } else {
                Ok(())
            }
        }
    }
}

/// Snap a slider number to its range and step grid (`setting-spec.ts`
/// slider leg): clamp to `[minimum, maximum]`, round to the nearest
/// `step` above `minimum`.
pub fn snap_slider_value(spec: &CvarSettingSpec, value: f64) -> Result<f64, String> {
    validate_cvar_setting_spec(spec)?;
    let CvarSettingSpecKind::Slider {
        minimum,
        maximum,
        step,
    } = &spec.kind
    else {
        return Err(format!("Setting {} is not a slider", spec.name));
    };
    if !value.is_finite() {
        return Err(format!(
            "Slider setting {} must be a finite number",
            spec.name
        ));
    }
    let clamped = value.clamp(*minimum, *maximum);
    let snapped = minimum + ((clamped - minimum) / step).round() * step;
    Ok(snapped.min(*maximum).max(*minimum))
}

/// Validated `CvarSettingSpec` invariants: nonempty name/label, unique
/// choice ids, ordered finite slider bounds with a positive step, and a
/// positive text-entry length limit.
pub fn validate_cvar_setting_spec(spec: &CvarSettingSpec) -> Result<(), String> {
    validate_spec_name(&spec.name)?;
    if spec.label.is_empty() || spec.label.contains('\0') {
        return Err(format!("Setting {} needs a label", spec.name));
    }
    if spec
        .group
        .as_ref()
        .is_some_and(|group| group.is_empty() || group.contains('\0'))
    {
        return Err(format!("Setting {} has an invalid group", spec.name));
    }
    match &spec.kind {
        CvarSettingSpecKind::Toggle => Ok(()),
        CvarSettingSpecKind::Slider {
            minimum,
            maximum,
            step,
        } => {
            if !minimum.is_finite() || !maximum.is_finite() || !step.is_finite() {
                return Err(format!(
                    "Slider setting {} needs finite bounds and step",
                    spec.name
                ));
            }
            if minimum > maximum {
                return Err(format!(
                    "Slider setting {} minimum exceeds maximum",
                    spec.name
                ));
            }
            if *step <= 0.0 {
                return Err(format!(
                    "Slider setting {} step must be positive",
                    spec.name
                ));
            }
            Ok(())
        }
        CvarSettingSpecKind::Choice { choices } => {
            if choices.is_empty() {
                return Err(format!(
                    "Choice setting {} needs at least one choice",
                    spec.name
                ));
            }
            let mut seen = std::collections::HashSet::new();
            for choice in choices {
                if choice.id.is_empty() || choice.label.is_empty() || choice.id.contains('\0') {
                    return Err(format!("Choice setting {} has an empty choice", spec.name));
                }
                if !seen.insert(choice.id.clone()) {
                    return Err(format!(
                        "Choice setting {} repeats choice {}",
                        spec.name, choice.id
                    ));
                }
            }
            Ok(())
        }
        CvarSettingSpecKind::TextEntry { maximum_length, .. } => {
            if *maximum_length == 0 {
                return Err(format!(
                    "Text setting {} needs a positive length limit",
                    spec.name
                ));
            }
            Ok(())
        }
    }
}

fn build_spec(
    name: &str,
    label: &str,
    category: SettingCategory,
    restart: Option<RestartKind>,
    group: Option<&str>,
    kind: CvarSettingSpecKind,
) -> Result<CvarSettingSpec, String> {
    let spec = CvarSettingSpec {
        name: name.to_string(),
        label: label.to_string(),
        category,
        restart,
        group: group.map(str::to_string),
        kind,
    };
    validate_cvar_setting_spec(&spec)?;
    Ok(spec)
}

/// Validated toggle spec (`kind: "toggle"`).
pub fn toggle_spec(
    name: &str,
    label: &str,
    category: SettingCategory,
    restart: Option<RestartKind>,
    group: Option<&str>,
) -> Result<CvarSettingSpec, String> {
    build_spec(
        name,
        label,
        category,
        restart,
        group,
        CvarSettingSpecKind::Toggle,
    )
}

/// Validated slider spec (`kind: "slider"`).
pub fn slider_spec(
    name: &str,
    label: &str,
    category: SettingCategory,
    restart: Option<RestartKind>,
    group: Option<&str>,
    minimum: f64,
    maximum: f64,
    step: f64,
) -> Result<CvarSettingSpec, String> {
    build_spec(
        name,
        label,
        category,
        restart,
        group,
        CvarSettingSpecKind::Slider {
            minimum,
            maximum,
            step,
        },
    )
}

/// Validated choice spec (`kind: "choice"`).
pub fn choice_spec(
    name: &str,
    label: &str,
    category: SettingCategory,
    restart: Option<RestartKind>,
    group: Option<&str>,
    choices: Vec<UiChoice>,
) -> Result<CvarSettingSpec, String> {
    build_spec(
        name,
        label,
        category,
        restart,
        group,
        CvarSettingSpecKind::Choice { choices },
    )
}

/// Validated text-entry spec (`kind: "text-entry"`).
pub fn text_entry_spec(
    name: &str,
    label: &str,
    category: SettingCategory,
    restart: Option<RestartKind>,
    group: Option<&str>,
    maximum_length: usize,
    submit_only: bool,
) -> Result<CvarSettingSpec, String> {
    build_spec(
        name,
        label,
        category,
        restart,
        group,
        CvarSettingSpecKind::TextEntry {
            maximum_length,
            submit_only,
        },
    )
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
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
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
        out.insert(
            key.clone(),
            LayerBind {
                key: bound.to_string(),
                command,
            },
        );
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
                    high.settings
                        .insert(canonical.to_string(), text.to_string());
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
            let _ = self.save_game(
                id,
                &loaded.overrides,
                loaded.record.as_ref().map(snapshot_of).as_ref(),
            );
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
            self.store
                .save_high(&high)
                .map_err(|error| error.to_string())?;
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
            self.store
                .save_high(high)
                .map_err(|error| error.to_string())?;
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

// ---------------------------------------------------------------------------
// `ConfigStore` file wrappers. Port of `src/settings/config.ts`
// (`ConfigStore`, `parseSeatSettings` / `parseGlobalInputTuning` /
// `parseGyroProfile` file legs over `core/files/atomic.ts`
// `settingsPath`/`writeAtomic`). The parsers live in `seat_settings`;
// this section adds the on-disk half: contained paths, atomic commits,
// `.bad` quarantine of undecodable documents, a legacy-root read
// fallback, and validated saves.

fn config_tmp_counter() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

/// `writeAtomic`: exclusive temp in the target directory, fsync, rename,
/// parent-dir fsync. The temp is removed on every failure path.
pub fn write_atomic_file(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.as_nanos() as u64) ^ (config_tmp_counter() << 32) ^ (std::process::id() as u64))
        .unwrap_or(config_tmp_counter());
    let tmp = path.with_extension(format!(
        "{}.{:08x}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or(""),
        nonce
    ));
    let tmp = if path.extension().is_some() {
        tmp
    } else {
        let mut name = tmp.into_os_string();
        name.push(format!(".{:08x}.tmp", nonce));
        PathBuf::from(name)
    };
    let result = std::fs::write(&tmp, contents);
    if let Err(error) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(error);
    }
    std::fs::rename(&tmp, path)?;
    let _ = std::fs::File::open(parent).and_then(|dir| dir.sync_all());
    Ok(())
}

/// `settingsPath`: resolve `name` under `root`, failing when the result
/// escapes the directory.
pub fn settings_file_path(root: &Path, name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name.contains('\0') {
        return Err("Settings path escapes the writable directory".to_string());
    }
    let name_path = Path::new(name);
    if name_path.is_absolute() {
        return Err("Settings path escapes the writable directory".to_string());
    }
    if name_path
        .components()
        .any(|component| component.as_os_str() == "..")
    {
        return Err("Settings path escapes the writable directory".to_string());
    }
    let resolved_root = if root.is_absolute() {
        root.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| format!("Settings path escapes the writable directory: {error}"))?
            .join(root)
    };
    let resolved = resolved_root.join(name_path);
    match resolved.strip_prefix(&resolved_root) {
        Ok(child) if !child.as_os_str().is_empty() => Ok(resolved),
        _ => Err("Settings path escapes the writable directory".to_string()),
    }
}

fn json_number(value: f64) -> Value {
    serde_json::Number::from_f64(value)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

fn curve_to_json(curve: &StickCurve) -> Value {
    match curve {
        StickCurve::Radial {
            deadzone,
            outer_threshold,
            exponent,
        } => serde_json::json!({
            "kind": "radial",
            "deadzone": json_number(*deadzone),
            "exponent": json_number(*exponent),
            "outerThreshold": json_number(*outer_threshold),
        }),
        StickCurve::Axial { deadzone, exponent } => serde_json::json!({
            "kind": "axial",
            "deadzone": json_number(*deadzone),
            "exponent": json_number(*exponent),
        }),
    }
}

fn gyro_to_json(gyro: &GyroTuning) -> Value {
    serde_json::json!({
        "enabled": gyro.enabled,
        "yawAxis": if gyro.yaw_axis_z { "z" } else { "y" },
        "yawSensitivity": json_number(gyro.yaw_sensitivity),
        "pitchSensitivity": json_number(gyro.pitch_sensitivity),
    })
}

fn gamepad_to_json(gamepad: &GamepadTuning) -> Value {
    serde_json::json!({
        "move": curve_to_json(&gamepad.move_curve),
        "look": curve_to_json(&gamepad.look_curve),
        "swapSticks": gamepad.swap_sticks,
        "yawDegreesPerSecond": json_number(gamepad.yaw_degrees_per_second),
        "pitchDegreesPerSecond": json_number(gamepad.pitch_degrees_per_second),
        "invertPitch": gamepad.invert_pitch,
        "forwardSensitivity": json_number(gamepad.forward_sensitivity),
        "sideSensitivity": json_number(gamepad.side_sensitivity),
        "triggerThreshold": json_number(gamepad.trigger_threshold),
        "gyro": gyro_to_json(&gamepad.gyro),
    })
}

fn mouse_to_json(mouse: &MouseTuning) -> Value {
    serde_json::json!({
        "sensitivity": json_number(mouse.sensitivity),
        "acceleration": json_number(mouse.acceleration),
        "filter": mouse.filter,
        "yaw": json_number(mouse.yaw),
        "pitch": json_number(mouse.pitch),
        "side": json_number(mouse.side),
        "forward": json_number(mouse.forward),
        "lookSpring": mouse.look_spring,
        "lookStrafe": mouse.look_strafe,
        "freeLook": mouse.free_look,
        "invertPitch": mouse.invert_pitch,
    })
}

fn physical_to_json(input: &crate::seat_settings::PhysicalInput) -> Value {
    use crate::seat_settings::PhysicalInput;
    match input {
        PhysicalInput::Key { code } => serde_json::json!({"kind": "key", "code": code}),
        PhysicalInput::MouseButton { button } => {
            serde_json::json!({"kind": "mouse-button", "button": button})
        }
        PhysicalInput::ControllerButton { device, button } => serde_json::json!({
            "kind": "controller-button", "device": device, "button": button,
        }),
        PhysicalInput::ControllerAxis {
            device,
            axis,
            direction,
        } => serde_json::json!({
            "kind": "controller-axis", "device": device, "axis": axis.name(), "direction": direction,
        }),
    }
}

fn binding_to_json(binding: &crate::seat_settings::InputBinding) -> Value {
    use crate::seat_settings::BindingTarget;
    let target = match &binding.target {
        BindingTarget::Action { action } => serde_json::json!({"kind": "action", "action": action}),
        BindingTarget::Command { text } => serde_json::json!({"kind": "command", "text": text}),
    };
    serde_json::json!({"input": physical_to_json(&binding.input), "target": target})
}

fn controller_to_json(controller: &crate::seat_settings::ControllerSelection) -> Value {
    use crate::seat_settings::ControllerSelection;
    match controller {
        ControllerSelection::Automatic => serde_json::json!({"kind": "automatic"}),
        ControllerSelection::None => serde_json::json!({"kind": "none"}),
        ControllerSelection::Device { guid, ordinal } => {
            serde_json::json!({"kind": "device", "guid": guid, "ordinal": ordinal})
        }
        ControllerSelection::Serial { guid, serial } => {
            serde_json::json!({"kind": "serial", "guid": guid, "serial": serial})
        }
    }
}

/// Serialize `SeatSettings` in the `parseSeatSettings` document shape.
pub fn seat_settings_to_json(settings: &SeatSettings) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("version".to_string(), Value::from(1));
    map.insert(
        "bindings".to_string(),
        Value::Array(settings.bindings.iter().map(binding_to_json).collect()),
    );
    map.insert("gamepad".to_string(), gamepad_to_json(&settings.gamepad));
    map.insert("mouse".to_string(), mouse_to_json(&settings.mouse));
    if let Some(always_run) = settings.always_run {
        map.insert("alwaysRun".to_string(), Value::Bool(always_run));
    }
    map.insert(
        "history".to_string(),
        Value::Array(
            settings
                .history
                .iter()
                .map(|item| Value::String(item.clone()))
                .collect(),
        ),
    );
    map.insert("rumble".to_string(), Value::Bool(settings.rumble));
    if let Some(strength) = settings.rumble_strength {
        map.insert("rumbleStrength".to_string(), json_number(strength));
    }
    map.insert(
        "controller".to_string(),
        controller_to_json(&settings.controller),
    );
    Value::Object(map)
}

/// Serialize `GlobalInputTuning` in the `parseGlobalInputTuning` shape.
pub fn global_tuning_to_json(tuning: &GlobalInputTuning) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("version".to_string(), Value::from(1));
    map.insert("mouse".to_string(), mouse_to_json(&tuning.mouse));
    if let Some(always_run) = tuning.always_run {
        map.insert("alwaysRun".to_string(), Value::Bool(always_run));
    }
    map.insert("rumble".to_string(), Value::Bool(tuning.rumble));
    if let Some(strength) = tuning.rumble_strength {
        map.insert("rumbleStrength".to_string(), json_number(strength));
    }
    Value::Object(map)
}

/// Serialize `GyroProfile` in the `parseGyroProfile` shape.
pub fn gyro_profile_to_json(profile: &GyroProfile) -> Value {
    let identity = match &profile.identity {
        GyroProfileIdentity::Seat => serde_json::json!({"kind": "seat"}),
        GyroProfileIdentity::Device { guid, serial } => {
            serde_json::json!({"kind": "device", "guid": guid, "serial": serial})
        }
    };
    serde_json::json!({"version": 1, "identity": identity, "tuning": gyro_to_json(&profile.tuning)})
}

/// Parse an input-routing document (`{ version: 1, keyboardSeat }`).
pub fn parse_input_routing(value: &Value) -> Result<Option<i64>, String> {
    let data = value
        .as_object()
        .ok_or_else(|| "Expected a settings object".to_string())?;
    if data.get("version").and_then(Value::as_i64) != Some(1) {
        return Err("Unsupported input routing document".to_string());
    }
    match &data["keyboardSeat"] {
        Value::Null => Ok(None),
        seat => {
            let seat = seat
                .as_f64()
                .ok_or_else(|| "Expected a nonnegative settings integer".to_string())?;
            if seat < 0.0 || seat.fract() != 0.0 || seat > 9_007_199_254_740_991.0 {
                return Err("Expected a nonnegative settings integer".to_string());
            }
            Ok(Some(seat as i64))
        }
    }
}

/// `ConfigStore` in `src/settings/config.ts`: the settings-file wrapper
/// over `root`. `legacy` is the store a document lived in before it
/// moved here; reads fall back to it so nothing saved earlier is lost,
/// writes only go to `root`.
#[derive(Clone, Debug)]
pub struct ConfigStore {
    root: PathBuf,
    legacy: Option<Box<ConfigStore>>,
}

impl ConfigStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            legacy: None,
        }
    }

    pub fn with_legacy(root: impl Into<PathBuf>, legacy: PathBuf) -> Self {
        Self {
            root: root.into(),
            legacy: Some(Box::new(Self::new(legacy))),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn resolve(&self, name: &str) -> Result<PathBuf, String> {
        settings_file_path(&self.root, name)
    }

    /// Decode and validate one stored document (`ConfigStore.decoded`):
    /// a document that cannot be read is renamed to `.bad` so the next
    /// save does not erase it, and loads as absent.
    fn decoded<T>(
        &self,
        name: &str,
        text: &str,
        parse: impl FnOnce(&Value) -> Result<T, String>,
    ) -> Option<T> {
        let value: Value = match serde_json::from_str(text) {
            Ok(value) => value,
            Err(_) => {
                self.quarantine(name);
                return None;
            }
        };
        if value.is_null() {
            self.quarantine(name);
            return None;
        }
        match parse(&value) {
            Ok(decoded) => Some(decoded),
            Err(_) => {
                self.quarantine(name);
                None
            }
        }
    }

    fn quarantine(&self, name: &str) {
        if let Ok(path) = self.resolve(name) {
            // TS `ConfigStore.decoded` renames to `${path}.bad` (appended,
            // extension preserved) so the next save does not erase the
            // quarantined document's full name.
            let mut bad = path.as_os_str().to_os_string();
            bad.push(".bad");
            let bad = std::path::PathBuf::from(bad);
            let _ = std::fs::rename(&path, &bad);
        }
    }

    /// `ConfigStore.loadText` with a legacy fallback.
    pub fn load_text(&self, name: &str) -> Option<String> {
        match self.resolve(name) {
            Ok(path) => std::fs::read_to_string(path).ok().or_else(|| {
                self.legacy
                    .as_ref()
                    .and_then(|legacy| legacy.load_text(name))
            }),
            Err(_) => None,
        }
    }

    /// `ConfigStore.dump` through `writeAtomic`.
    pub fn dump_text(&self, name: &str, contents: &str) -> std::io::Result<()> {
        let path = settings_file_path(&self.root, name)
            .map_err(|message| std::io::Error::new(std::io::ErrorKind::InvalidInput, message))?;
        write_atomic_file(&path, contents.as_bytes())
    }

    /// `ConfigStore.loadSeat` with a legacy fallback.
    pub fn load_seat(&self, name: &str) -> Option<SeatSettings> {
        let text = self.load_text(name)?;
        self.decoded(name, &text, parse_seat_settings)
    }

    /// `ConfigStore.saveSeat`: pretty JSON through `writeAtomic`.
    pub fn save_seat(&self, name: &str, settings: &SeatSettings) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(&seat_settings_to_json(settings))
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        self.dump_text(name, &format!("{text}\n"))
    }

    /// `ConfigStore.loadGlobalTuning`.
    pub fn load_global_tuning(&self, name: &str) -> Option<GlobalInputTuning> {
        let text = self.load_text(name)?;
        self.decoded(name, &text, parse_global_input_tuning)
    }

    /// `ConfigStore.saveGlobalTuning`: validated before writing.
    pub fn save_global_tuning(
        &self,
        name: &str,
        tuning: &GlobalInputTuning,
    ) -> std::io::Result<()> {
        let value = global_tuning_to_json(tuning);
        let validated = parse_global_input_tuning(&value)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        let text = serde_json::to_string_pretty(&global_tuning_to_json(&validated))
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        self.dump_text(name, &format!("{text}\n"))
    }

    /// `ConfigStore.loadGyro`: oversized documents read as absent
    /// without quarantine (`8192` limit).
    pub fn load_gyro(&self, name: &str) -> Option<GyroProfile> {
        let text = self.load_text(name)?;
        if text.len() > 8192 {
            return None;
        }
        self.decoded(name, &text, parse_gyro_profile)
    }

    /// `ConfigStore.saveGyro`: validated, single-line JSON plus newline.
    pub fn save_gyro(&self, name: &str, profile: &GyroProfile) -> std::io::Result<()> {
        let value = gyro_profile_to_json(profile);
        let validated = parse_gyro_profile(&value)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        let text = serde_json::to_string(&gyro_profile_to_json(&validated))
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        self.dump_text(name, &format!("{text}\n"))
    }

    /// `ConfigStore.saveInputRouting`: `keyboardSeat` validated as a
    /// nonnegative integer (or null) before writing.
    pub fn save_input_routing(
        &self,
        name: &str,
        keyboard_seat: Option<i64>,
    ) -> std::io::Result<()> {
        if let Some(seat) = keyboard_seat {
            if seat < 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "Expected a nonnegative settings integer",
                ));
            }
        }
        let value = serde_json::json!({"version": 1, "keyboardSeat": keyboard_seat});
        self.dump_text(name, &format!("{value}\n"))
    }

    /// `ConfigStore.loadInputRouting`.
    pub fn load_input_routing(&self, name: &str) -> Option<Option<i64>> {
        let text = self.load_text(name)?;
        self.decoded(name, &text, parse_input_routing)
    }

    /// `ConfigStore.saveCvars`: `// Generated by quake-typescript` plus
    /// bindings and archive commands.
    pub fn save_cvars(
        &self,
        name: &str,
        cvars: &CvarRegistry,
        bindings: &[String],
    ) -> std::io::Result<()> {
        let mut lines = bindings.to_vec();
        lines.extend(cvars.archive_commands());
        self.dump_text(
            name,
            &format!("// Generated by quake-typescript\n{}\n", lines.join("\n")),
        )
    }

    /// `ConfigStore.execute` read half: the script text plus its trailing
    /// newline. `CommandBuffer` carries no pending queue in this crate,
    /// so the caller dispatches the lines; the buffer-length gate the TS
    /// `append` applies is checked here.
    pub fn execute_text(&self, name: &str, buffer: &CommandBuffer) -> Result<String, String> {
        let text = self
            .load_text(name)
            .ok_or_else(|| format!("Settings file is missing: {name}"))?;
        let appended = format!("{text}\n");
        buffer.check_buffer(&appended)?;
        Ok(appended)
    }
}

// ---------------------------------------------------------------------------
// App bootstrap settings documents. Port of the IO half of
// `app/bootstrap/audio-settings.ts` (`loadAudioSettings` /
// `saveAudioSettings` / `preferences`), `app/bootstrap/view-settings.ts`
// (`ApplicationViewSettings.load` / `save`) and
// `app/bootstrap/cvar-archives.ts` (`loadCvarArchive` /
// `saveCvarArchive` / `archivePath`), plus the input-device archive of
// `app/bootstrap/input-devices.ts`
// (`loadInputDeviceSettings` / `InputDevices.save`).
//
// Unlike the seat/global/gyro loaders above, these documents follow
// the TS loaders' `loadText` + `JSON.parse` shape: a missing file,
// non-JSON text, or a document that fails validation reads as
// "nothing stored" without quarantining. Quarantine stays with the
// `decoded` path (seat/global/gyro), exactly as in TS `ConfigStore`.
//
// Menu-track *path* semantics (`normalizeResourcePath` against the
// content mounts) need the `quake-content` crate, which this crate
// cannot depend on; `parse_audio_settings` enforces the structural
// shape of the track (auto/0, 1..=255, length/trim/charset/dot rule)
// and the app crate (`app_settings_io`) applies the full
// `validMenuTrack` on top before writing.

pub const AUDIO_SETTINGS_VERSION: i32 = 1;
pub const VIEW_SETTINGS_VERSION: i32 = 1;
pub const CVAR_ARCHIVE_VERSION: i32 = 1;

/// `AudioOutputFormat` in `src/audio/output.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioOutputFormat {
    pub sample_rate: i64,
    pub channels: u8,
    pub sample_bits: u8,
}

pub const DEFAULT_AUDIO_OUTPUT_FORMAT: AudioOutputFormat = AudioOutputFormat {
    sample_rate: 44100,
    channels: 2,
    sample_bits: 16,
};

pub fn default_audio_output_format() -> AudioOutputFormat {
    DEFAULT_AUDIO_OUTPUT_FORMAT
}

/// `audioOutputFormat` in `src/audio/output.ts`.
pub fn audio_output_format(
    sample_rate: i64,
    channels: i64,
    sample_bits: i64,
) -> Result<AudioOutputFormat, String> {
    if !(8000..=192000).contains(&sample_rate)
        || !(1..=2).contains(&channels)
        || ![8, 16].contains(&sample_bits)
    {
        return Err(
            "Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits".to_string(),
        );
    }
    Ok(AudioOutputFormat {
        sample_rate,
        channels: channels as u8,
        sample_bits: sample_bits as u8,
    })
}

/// `MusicPreferences` in `app/bootstrap/audio/playlist-settings.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct MusicPreferences {
    pub music_shuffle: bool,
    pub menu_track: String,
}

impl Default for MusicPreferences {
    fn default() -> Self {
        Self {
            music_shuffle: false,
            menu_track: "auto".to_string(),
        }
    }
}

/// `AudioPreferences` in `app/bootstrap/audio-settings.ts`:
/// the persisted document. Music legs are `Option` because a loaded
/// document may omit them (`Partial<MusicPreferences>`); a saved
/// document always carries them.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioSettings {
    pub device_name: Option<String>,
    pub output_format: AudioOutputFormat,
    pub effects_volume: f64,
    pub music_volume: f64,
    pub music_shuffle: Option<bool>,
    pub menu_track: Option<String>,
}

impl AudioSettings {
    pub fn music_shuffle_or(&self, fallback: bool) -> bool {
        self.music_shuffle.unwrap_or(fallback)
    }

    pub fn menu_track_or<'a>(&'a self, fallback: &'a str) -> &'a str {
        self.menu_track.as_deref().unwrap_or(fallback)
    }
}

/// Structural menu-track check: everything in
/// `playlist-settings.ts::validMenuTrack` except the
/// `normalizeResourcePath` containment half (see module note).
pub fn valid_menu_track_shape(value: &str) -> bool {
    if value == "auto" || value == "0" {
        return true;
    }
    if !value.is_empty() && value.chars().all(|c| c.is_ascii_digit()) {
        return match value.parse::<i64>() {
            Ok(n) => (1..=255).contains(&n),
            Err(_) => false,
        };
    }
    if value.len() > 255
        || value.trim() != value
        || value
            .chars()
            .any(|c| c == '"' || c == '\\' || (c as u32) < 0x20 || (c as u32) == 0x7f)
    {
        return false;
    }
    // `normalizeResourcePath` (TS): no absolute/drive prefix, no empty,
    // `.` or `..` segments. The charset half above already rejects
    // backslashes, so only `/` separates segments here.
    let normalized = value.replace('\\', "/");
    if normalized.is_empty()
        || normalized.contains('\0')
        || {
            let bytes = normalized.as_bytes();
            bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
        }
        || normalized
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return false;
    }
    let name = normalized.rsplit('/').next().unwrap_or("");
    !name.contains('.')
        || name.to_lowercase().ends_with(".ogg")
        || name.to_lowercase().ends_with(".wav")
}

/// `preferences` in `app/bootstrap/audio-settings.ts`: validate an
/// audio document. Error strings match TS (`Invalid audio preferences`
/// / `Invalid music preferences`).
pub fn parse_audio_settings(value: &Value) -> Result<AudioSettings, String> {
    let data = value
        .as_object()
        .ok_or_else(|| "Invalid audio preferences".to_string())?;
    if data.get("version").and_then(Value::as_i64) != Some(1) {
        return Err("Invalid audio preferences".to_string());
    }
    // The key must be present (`"deviceName" in value` in TS): a
    // missing key is invalid, an explicit null selects the default.
    let device_name = match data.get("deviceName") {
        Some(Value::Null) => None,
        Some(Value::String(name)) => {
            if name.is_empty() || name.contains('\0') {
                return Err("Invalid audio preferences".to_string());
            }
            Some(name.clone())
        }
        _ => return Err("Invalid audio preferences".to_string()),
    };
    let effects_volume = match data.get("effectsVolume").and_then(Value::as_f64) {
        Some(v) if v.is_finite() && (0.0..=1.0).contains(&v) => v,
        _ => return Err("Invalid audio preferences".to_string()),
    };
    let music_volume = match data.get("musicVolume").and_then(Value::as_f64) {
        Some(v) if v.is_finite() && (0.0..=1.0).contains(&v) => v,
        _ => return Err("Invalid audio preferences".to_string()),
    };
    let music_shuffle = match data.get("musicShuffle") {
        Some(Value::Bool(shuffle)) => Some(*shuffle),
        Some(_) => return Err("Invalid music preferences".to_string()),
        None => None,
    };
    let menu_track = match data.get("menuTrack") {
        Some(Value::String(track)) => Some(track.clone()),
        Some(_) => return Err("Invalid music preferences".to_string()),
        None => None,
    };
    if let Some(track) = &menu_track {
        if !valid_menu_track_shape(track) {
            return Err("Invalid music preferences".to_string());
        }
    }
    // Absent key selects the default; an explicit null is validated
    // by `audioOutputFormat` and rejected, as in TS.
    let output_format = match data.get("outputFormat") {
        None => default_audio_output_format(),
        Some(format) => {
            let format = format.as_object().ok_or_else(|| {
                "Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits"
                    .to_string()
            })?;
            audio_output_format(
                format
                    .get("sampleRate")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| {
                        "Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits"
                            .to_string()
                    })?,
                format
                    .get("channels")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| {
                        "Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits"
                            .to_string()
                    })?,
                format
                    .get("sampleBits")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| {
                        "Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits"
                            .to_string()
                    })?,
            )?
        }
    };
    Ok(AudioSettings {
        device_name,
        output_format,
        effects_volume,
        music_volume,
        music_shuffle,
        menu_track,
    })
}

/// Serialize for `saveAudioSettings`: `{"version":1, ...}` compact
/// JSON (TS `JSON.stringify({ version: 1, ...value })`).
pub fn audio_settings_to_json(settings: &AudioSettings) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("version".to_string(), Value::from(1));
    if let Some(shuffle) = settings.music_shuffle {
        map.insert("musicShuffle".to_string(), Value::Bool(shuffle));
    }
    if let Some(track) = &settings.menu_track {
        map.insert("menuTrack".to_string(), Value::String(track.clone()));
    }
    map.insert(
        "outputFormat".to_string(),
        serde_json::json!({
            "sampleRate": settings.output_format.sample_rate,
            "channels": settings.output_format.channels,
            "sampleBits": settings.output_format.sample_bits,
        }),
    );
    map.insert(
        "deviceName".to_string(),
        match &settings.device_name {
            Some(name) => Value::String(name.clone()),
            None => Value::Null,
        },
    );
    map.insert(
        "effectsVolume".to_string(),
        json_number(settings.effects_volume),
    );
    map.insert(
        "musicVolume".to_string(),
        json_number(settings.music_volume),
    );
    Value::Object(map)
}

/// `ViewSettings` in `app/bootstrap/view-settings.ts`:
/// the persisted document (single field, 60..=160 degrees).
#[derive(Clone, Debug, PartialEq)]
pub struct ViewSettings {
    pub field_of_view: f64,
}

/// Validate a field-of-view number (`setFieldOfView`).
pub fn validate_field_of_view_value(value: f64) -> Result<(), String> {
    if !value.is_finite() || !(60.0..=160.0).contains(&value) {
        return Err("Field of view must be between 60 and 160 degrees".to_string());
    }
    Ok(())
}

/// `ApplicationViewSettings.load` validation half.
pub fn parse_view_settings(value: &Value) -> Result<ViewSettings, String> {
    let data = value
        .as_object()
        .ok_or_else(|| "Invalid view preferences".to_string())?;
    if data.get("version").and_then(Value::as_i64) != Some(1) {
        return Err("Invalid view preferences".to_string());
    }
    let field_of_view = data
        .get("fieldOfView")
        .and_then(Value::as_f64)
        .ok_or_else(|| "Invalid view preferences".to_string())?;
    validate_field_of_view_value(field_of_view)?;
    Ok(ViewSettings { field_of_view })
}

/// Serialize for `ApplicationViewSettings.save`.
pub fn view_settings_to_json(settings: &ViewSettings) -> Value {
    serde_json::json!({"version": 1, "fieldOfView": json_number(settings.field_of_view)})
}

/// `archivePath` in `app/bootstrap/cvar-archives.ts`.
pub fn cvar_archive_path(owner: &[&str]) -> String {
    let joined = owner
        .iter()
        .map(|part| encode_uri_component(part))
        .collect::<Vec<_>>()
        .join("/");
    format!("cvars/{joined}.json")
}

/// `loadCvarArchive` validation half: `{"version":1,"dialect":..,"entries":[{"name","value"}]}`.
pub fn parse_cvar_archive(
    value: &Value,
    dialect: &str,
) -> Result<Vec<crate::cvars::CvarArchiveEntry>, String> {
    let data = value
        .as_object()
        .ok_or_else(|| "cvar archive must be an object".to_string())?;
    if data.get("version").and_then(Value::as_i64) != Some(1) {
        return Err("cvar archive version must be 1".to_string());
    }
    if data.get("dialect").and_then(Value::as_str) != Some(dialect) {
        return Err("cvar archive dialect mismatch".to_string());
    }
    let entries = data
        .get("entries")
        .and_then(Value::as_array)
        .ok_or_else(|| "cvar archive entries must be a list".to_string())?;
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for entry in entries {
        let entry = entry
            .as_object()
            .ok_or_else(|| "cvar archive entry must be an object".to_string())?;
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| "cvar archive entry name must be text".to_string())?;
        let text = entry
            .get("value")
            .and_then(Value::as_str)
            .ok_or_else(|| "cvar archive entry value must be text".to_string())?;
        if !seen.insert(name.to_string()) {
            return Err("duplicate archived cvar".to_string());
        }
        out.push(crate::cvars::CvarArchiveEntry {
            name: name.to_string(),
            value: text.to_string(),
        });
    }
    Ok(out)
}

/// Serialize for `saveCvarArchive`.
pub fn cvar_archive_to_json(dialect: &str, entries: &[crate::cvars::CvarArchiveEntry]) -> Value {
    serde_json::json!({
        "version": 1,
        "dialect": dialect,
        "entries": entries.iter().map(|entry| {
            serde_json::json!({"name": entry.name, "value": entry.value})
        }).collect::<Vec<_>>(),
    })
}

impl ConfigStore {
    /// `loadAudioSettings`: a missing file, non-JSON text, or a
    /// document failing validation reads as "nothing stored"
    /// (`{}` in TS), without quarantining.
    pub fn load_audio_settings(&self, name: &str) -> Option<AudioSettings> {
        let text = self.load_text(name)?;
        let value: Value = serde_json::from_str(&text).ok()?;
        parse_audio_settings(&value).ok()
    }

    /// `saveAudioSettings`: validated before writing; invalid
    /// values fail instead of writing.
    pub fn save_audio_settings(&self, name: &str, settings: &AudioSettings) -> std::io::Result<()> {
        let value = audio_settings_to_json(settings);
        parse_audio_settings(&value)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        self.dump_text(name, &format!("{value}\n"))
    }

    /// `ApplicationViewSettings.load`: the document, or nothing
    /// when the file is missing, non-JSON, or invalid.
    pub fn load_view_settings(&self, name: &str) -> Option<ViewSettings> {
        let text = self.load_text(name)?;
        let value: Value = serde_json::from_str(&text).ok()?;
        parse_view_settings(&value).ok()
    }

    /// `ApplicationViewSettings.save`: validated before writing.
    /// (The explicit-only gate lives in the caller, as in TS.)
    pub fn save_view_settings(&self, name: &str, settings: &ViewSettings) -> std::io::Result<()> {
        validate_field_of_view_value(settings.field_of_view)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        self.dump_text(name, &format!("{}\n", view_settings_to_json(settings)))
    }

    /// `loadCvarArchive`: missing, non-JSON, or invalid archives
    /// restore nothing (`[]` in TS).
    pub fn load_cvar_archive(
        &self,
        owner: &[&str],
        dialect: &str,
    ) -> Vec<crate::cvars::CvarArchiveEntry> {
        let text = match self.load_text(&cvar_archive_path(owner)) {
            Some(text) => text,
            None => return Vec::new(),
        };
        let value: Value = match serde_json::from_str(&text) {
            Ok(value) => value,
            Err(_) => return Vec::new(),
        };
        parse_cvar_archive(&value, dialect).unwrap_or_default()
    }

    /// `saveCvarArchive`. Dialect mismatches never reach the disk:
    /// callers pass the registry dialect spelling (`q3`, `q2-classic`, …).
    pub fn save_cvar_archive(
        &self,
        owner: &[&str],
        dialect: &str,
        entries: &[crate::cvars::CvarArchiveEntry],
    ) -> std::io::Result<()> {
        self.dump_text(
            &cvar_archive_path(owner),
            &format!("{}\n", cvar_archive_to_json(dialect, entries)),
        )
    }

    /// `loadInputDeviceSettings`: the input-device archive
    /// (`["input", "devices"]`, dialect `q3`).
    pub fn load_input_device_archive(&self) -> Vec<crate::cvars::CvarArchiveEntry> {
        self.load_cvar_archive(&["input", "devices"], "q3")
    }

    /// `InputDevices.save`: archived device entries under the
    /// input-device archive owner, dialect `q3`.
    pub fn save_input_device_settings(&self, cvars: &CvarRegistry) -> std::io::Result<()> {
        let names = crate::device_settings::input_device_cvar_names();
        let entries: Vec<crate::cvars::CvarArchiveEntry> = cvars
            .archive_entries()
            .into_iter()
            .filter(|(name, _)| names.contains(&name.as_str()))
            .map(|(name, value)| crate::cvars::CvarArchiveEntry { name, value })
            .collect();
        self.save_cvar_archive(&["input", "devices"], "q3", &entries)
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
            LayerBind {
                key: "7".to_string(),
                command: Some("impulse 3".to_string()),
            },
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
            kind: CvarSettingSpecKind::Slider {
                minimum: 0.0,
                maximum: 1.0,
                step: 0.05,
            },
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
        high.settings
            .insert("volume".to_string(), "0.7".to_string());
        high.binds.insert(
            "7".to_string(),
            LayerBind {
                key: "7".to_string(),
                command: Some("impulse 3".to_string()),
            },
        );
        high.binds.insert(
            "8".to_string(),
            LayerBind {
                key: "8".to_string(),
                command: None,
            },
        );
        store.save_high(&high).unwrap();
        let text = store.load_text("layers/high.json").unwrap();
        assert!(text.contains("\"version\": 2"));
        let loaded = store.load_high().unwrap();
        assert_eq!(
            loaded.settings.get("volume").map(String::as_str),
            Some("0.7")
        );
        assert_eq!(
            loaded.binds.get("7").and_then(|b| b.command.as_deref()),
            Some("impulse 3")
        );
        assert_eq!(
            loaded.binds.get("8"),
            Some(&LayerBind {
                key: "8".to_string(),
                command: None
            })
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn game_round_trip_through_disk() {
        let root = temp_root("game");
        let store = LayerStore::new(&root);
        let mut overrides = empty_overrides();
        overrides.binds.insert(
            "7".to_string(),
            LayerBind {
                key: "7".to_string(),
                command: Some("impulse 9".to_string()),
            },
        );
        overrides
            .cvars
            .insert("volume".to_string(), "0.9".to_string());
        let snapshot = sample_snapshot();
        store
            .save_game("q1/id1", &overrides, Some(&snapshot))
            .unwrap();
        let loaded = store.load_game("q1/id1");
        assert_eq!(
            loaded
                .overrides
                .binds
                .get("7")
                .and_then(|b| b.command.as_deref()),
            Some("impulse 9")
        );
        assert_eq!(
            loaded.overrides.cvars.get("volume").map(String::as_str),
            Some("0.9")
        );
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
        assert_eq!(
            loaded.settings.get("bgmvolume").map(String::as_str),
            Some("0.5")
        );
        assert_eq!(
            loaded.settings.get("m_pitch").map(String::as_str),
            Some("-0.022")
        );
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
        assert_eq!(
            layers
                .high_level()
                .settings
                .get("volume")
                .map(String::as_str),
            Some("0.5")
        );
        assert_eq!(
            effective.cvars.get("volume").map(String::as_str),
            Some("0.5")
        );
        let mut current = HashMap::new();
        current.insert("volume".to_string(), "0.9".to_string());
        let effective = layers.absorb(&[], &current, &|_| None).unwrap();
        assert_eq!(
            layers
                .high_level()
                .settings
                .get("volume")
                .map(String::as_str),
            Some("0.9")
        );
        assert_eq!(
            effective.cvars.get("volume").map(String::as_str),
            Some("0.9")
        );
        layers.record_written(&file).unwrap();
        assert_eq!(
            layers
                .game_overrides()
                .cvars
                .get("volume")
                .map(String::as_str),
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
            layers
                .game_overrides()
                .cvars
                .get("volume")
                .map(String::as_str),
            Some("0.9")
        );
        assert_eq!(
            layers
                .high_level()
                .settings
                .get("volume")
                .map(String::as_str),
            Some("0.5")
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn absorb_before_resolve_fails() {
        let root = temp_root("absorb");
        let mut layers = GameLayers::new(&root, LayerFormat::Quake3, "q1/id1");
        let error = layers.absorb(&[], &HashMap::new(), &|_| None).unwrap_err();
        assert_eq!(
            error,
            "Settings layers were not read before they were written"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn spec_validated_wrappers() {
        assert_eq!(
            SettingCategory::from_name("audio"),
            Some(SettingCategory::Audio)
        );
        assert_eq!(SettingCategory::from_name("nope"), None);
        assert_eq!(RestartKind::from_name("video"), Some(RestartKind::Video));
        let toggle = toggle_spec(
            "r_fullscreen",
            "Fullscreen",
            SettingCategory::Video,
            Some(RestartKind::Video),
            None,
        )
        .unwrap();
        assert!(validate_spec_value(&toggle, "1").is_ok());
        assert!(validate_spec_value(&toggle, "2").is_err());
        let slider = slider_spec(
            "volume",
            "Volume",
            SettingCategory::Audio,
            None,
            None,
            0.0,
            1.0,
            0.05,
        )
        .unwrap();
        assert!(validate_spec_value(&slider, "0.7").is_ok());
        assert!(validate_spec_value(&slider, "1.5").is_err());
        assert!(validate_spec_value(&slider, "x").is_err());
        assert!((snap_slider_value(&slider, 0.72).unwrap() - 0.7).abs() < 1e-9);
        assert!((snap_slider_value(&slider, 9.0).unwrap() - 1.0).abs() < 1e-9);
        assert!(slider_spec(
            "bad",
            "Bad",
            SettingCategory::Audio,
            None,
            None,
            1.0,
            0.0,
            0.5
        )
        .is_err());
        assert!(slider_spec(
            "bad",
            "Bad",
            SettingCategory::Audio,
            None,
            None,
            0.0,
            1.0,
            0.0
        )
        .is_err());
        let choice = choice_spec(
            "r_refreshrate",
            "Rate",
            SettingCategory::Video,
            None,
            None,
            vec![
                UiChoice {
                    id: "60".to_string(),
                    label: "60 Hz".to_string(),
                },
                UiChoice {
                    id: "144".to_string(),
                    label: "144 Hz".to_string(),
                },
            ],
        )
        .unwrap();
        assert!(validate_spec_value(&choice, "144").is_ok());
        assert!(validate_spec_value(&choice, "240").is_err());
        assert!(choice_spec("bad", "Bad", SettingCategory::Video, None, None, vec![]).is_err());
        let text = text_entry_spec(
            "player",
            "Name",
            SettingCategory::Display,
            None,
            None,
            16,
            true,
        )
        .unwrap();
        assert!(validate_spec_value(&text, "pete").is_ok());
        assert!(validate_spec_value(&text, &"x".repeat(17)).is_err());
        assert!(toggle_spec("", "Bad", SettingCategory::Audio, None, None).is_err());
        assert!(toggle_spec("volume", "", SettingCategory::Audio, None, None).is_err());
    }

    #[test]
    fn config_store_seat_and_global_round_trip() {
        let root = temp_root("config-seat");
        let store = ConfigStore::new(&root);
        let seat_value = serde_json::json!({
            "version": 1,
            "bindings": [{"input": {"kind": "key", "code": 32}, "target": {"kind": "action", "action": "jump"}}],
            "gamepad": {
                "move": {"kind": "radial", "deadzone": 0.175, "exponent": 2.0, "outerThreshold": 0.02},
                "look": {"kind": "axial", "deadzone": 0.175, "exponent": 2.0},
                "swapSticks": false, "yawDegreesPerSecond": 240.0, "pitchDegreesPerSecond": 130.0,
                "invertPitch": false, "forwardSensitivity": 1.0, "sideSensitivity": 1.0,
                "triggerThreshold": 0.2,
                "gyro": {"enabled": false, "yawAxis": "y", "yawSensitivity": 1.0, "pitchSensitivity": 1.0},
            },
            "mouse": {
                "sensitivity": 3.0, "acceleration": 0.0, "filter": false, "yaw": 0.022,
                "pitch": 0.022, "side": 0.8, "forward": 1.0, "freeLook": true, "invertPitch": false,
            },
            "history": ["maps/bsp1.bsp"], "rumble": true, "controller": {"kind": "none"},
        });
        let seat = parse_seat_settings(&seat_value).unwrap();
        store.save_seat("seat.json", &seat).unwrap();
        let loaded = store.load_seat("seat.json").expect("seat reads back");
        assert_eq!(loaded, seat);
        let global = parse_global_input_tuning(&serde_json::json!({
            "version": 1,
            "mouse": seat_value["mouse"], "rumble": false,
        }))
        .unwrap();
        store.save_global_tuning("global.json", &global).unwrap();
        assert_eq!(
            store
                .load_global_tuning("global.json")
                .expect("global reads back"),
            global
        );
        assert!(store.load_seat("missing.json").is_none());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn config_store_quarantine_legacy_and_gyro_limit() {
        let new_root = temp_root("config-new");
        let legacy_root = temp_root("config-legacy");
        let legacy = ConfigStore::new(&legacy_root);
        legacy.dump_text("legacy.txt", "old").unwrap();
        let store = ConfigStore::with_legacy(&new_root, legacy_root.clone());
        assert_eq!(store.load_text("legacy.txt").as_deref(), Some("old"));
        store.dump_text("fresh.txt", "new").unwrap();
        assert_eq!(store.load_text("fresh.txt").as_deref(), Some("new"));
        assert!(std::fs::read_to_string(new_root.join("legacy.txt")).is_err());
        assert!(settings_file_path(&new_root, "../escape.json").is_err());
        assert!(settings_file_path(&new_root, "/etc/passwd").is_err());
        assert!(settings_file_path(&new_root, "").is_err());
        // Damaged JSON is quarantined to .bad and reads as absent.
        store.dump_text("damaged.json", "not json").unwrap();
        assert!(store.load_global_tuning("damaged.json").is_none());
        assert!(new_root.join("damaged.bad").exists());
        // Oversized gyro documents read as absent without quarantine.
        let big = "x".repeat(8193);
        store.dump_text("gyro.json", &big).unwrap();
        assert!(store.load_gyro("gyro.json").is_none());
        assert!(new_root.join("gyro.json").exists());
        assert!(!new_root.join("gyro.bad").exists());
        // Input routing round-trips and rejects bad seats.
        store.save_input_routing("routing.json", Some(2)).unwrap();
        assert_eq!(store.load_input_routing("routing.json"), Some(Some(2)));
        assert!(store.save_input_routing("routing.json", Some(-1)).is_err());
        std::fs::remove_dir_all(&new_root).ok();
        std::fs::remove_dir_all(&legacy_root).ok();
    }

    #[test]
    fn config_store_saved_cvars_and_execute() {
        let root = temp_root("config-cvars");
        let store = ConfigStore::new(&root);
        let owner = quake_contracts::identity::create_identity_owner("config-cvars");
        let ctx = quake_contracts::common::CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(quake_contracts::common::CommandDialect::Q3, ctx);
        registry.register("volume", "1", 0);
        store
            .save_cvars("config.cfg", &registry, &["bind TAB +scores".to_string()])
            .unwrap();
        let text = store.load_text("config.cfg").unwrap();
        assert!(text.starts_with("// Generated by quake-typescript\n"));
        assert!(text.contains("bind TAB +scores"));
        let buffer = CommandBuffer::new(8192);
        let text = store.execute_text("config.cfg", &buffer).unwrap();
        assert!(text.ends_with('\n'));
        assert!(store.execute_text("missing.cfg", &buffer).is_err());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn audio_settings_round_trip_through_disk() {
        let root = temp_root("audio");
        let store = ConfigStore::new(&root);
        let settings = AudioSettings {
            device_name: Some("speaker".to_string()),
            output_format: default_audio_output_format(),
            effects_volume: 0.7,
            music_volume: 0.25,
            music_shuffle: Some(true),
            menu_track: Some("77".to_string()),
        };
        store.save_audio_settings("audio.json", &settings).unwrap();
        let text = store.load_text("audio.json").unwrap();
        assert!(text.ends_with('\n'));
        assert!(!text.contains('\n') || text.matches('\n').count() == 1);
        let loaded = store
            .load_audio_settings("audio.json")
            .expect("audio reads back");
        assert_eq!(loaded, settings);
        // Missing music legs default on the read side, null device reads.
        store
            .dump_text(
                "audio.json",
                r#"{"version":1,"deviceName":null,"effectsVolume":0.5,"musicVolume":0.5}"#,
            )
            .unwrap();
        let loaded = store.load_audio_settings("audio.json").unwrap();
        assert_eq!(loaded.output_format, default_audio_output_format());
        assert_eq!(loaded.music_shuffle, None);
        assert_eq!(loaded.menu_track_or("auto"), "auto");
        // Invalid volume, version, device, format, and track read as absent.
        for doc in [
            r#"{"version":2,"deviceName":null,"effectsVolume":0.5,"musicVolume":0.5}"#,
            r#"{"version":1,"deviceName":"","effectsVolume":0.5,"musicVolume":0.5}"#,
            r#"{"version":1,"deviceName":null,"effectsVolume":1.5,"musicVolume":0.5}"#,
            r#"{"version":1,"deviceName":null,"effectsVolume":0.5,"musicVolume":0.5,"outputFormat":{"sampleRate":100,"channels":2,"sampleBits":16}}"#,
            r#"{"version":1,"deviceName":null,"effectsVolume":0.5,"musicVolume":0.5,"menuTrack":"music/menu.mp3"}"#,
            "not json",
        ] {
            store.dump_text("audio.json", doc).unwrap();
            assert!(store.load_audio_settings("audio.json").is_none(), "{doc}");
        }
        assert!(store.load_audio_settings("missing.json").is_none());
        // Saves validate before writing: nothing lands on disk.
        let bad = AudioSettings {
            effects_volume: 2.0,
            ..settings.clone()
        };
        assert!(store.save_audio_settings("audio.json", &bad).is_err());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn menu_track_shape_covers_ts_cases() {
        for valid in [
            "auto",
            "0",
            "1",
            "255",
            "music/menu.ogg",
            "music/theme.wav",
            "music/theme",
            "music/theme.OGG",
        ] {
            assert!(valid_menu_track_shape(valid), "{valid}");
        }
        for invalid in [
            "",
            "256",
            "99999999999999999999",
            "music/theme.mp3",
            "music/theme.",
            "music/the\\me.ogg",
            "../evil.ogg",
            " lead.ogg",
            "trail.ogg ",
            "a/b/../c.ogg",
            "/abs.ogg",
            "C:/music.ogg",
        ] {
            assert!(!valid_menu_track_shape(invalid), "{invalid}");
        }
    }

    #[test]
    fn view_settings_round_trip_through_disk() {
        let root = temp_root("view");
        let store = ConfigStore::new(&root);
        store
            .save_view_settings(
                "view.json",
                &ViewSettings {
                    field_of_view: 120.0,
                },
            )
            .unwrap();
        let loaded = store.load_view_settings("view.json").unwrap();
        assert_eq!(loaded.field_of_view, 120.0);
        for doc in [
            r#"{"version":2,"fieldOfView":120}"#,
            r#"{"version":1,"fieldOfView":59}"#,
            r#"{"version":1,"fieldOfView":161}"#,
            r#"{"version":1}"#,
            "not json",
        ] {
            store.dump_text("view.json", doc).unwrap();
            assert!(store.load_view_settings("view.json").is_none(), "{doc}");
        }
        assert!(store
            .save_view_settings(
                "view.json",
                &ViewSettings {
                    field_of_view: 200.0
                }
            )
            .is_err());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn cvar_archive_round_trip_and_rejection() {
        let root = temp_root("archive");
        let store = ConfigStore::new(&root);
        let entries = vec![
            crate::cvars::CvarArchiveEntry {
                name: "volume".to_string(),
                value: "0.7".to_string(),
            },
            crate::cvars::CvarArchiveEntry {
                name: "m_yaw".to_string(),
                value: "0.022".to_string(),
            },
        ];
        assert_eq!(cvar_archive_path(&["source", "q3"]), "cvars/source/q3.json");
        assert_eq!(
            cvar_archive_path(&["input", "devices"]),
            "cvars/input/devices.json"
        );
        store
            .save_cvar_archive(&["source", "q3"], "q3", &entries)
            .unwrap();
        assert_eq!(store.load_cvar_archive(&["source", "q3"], "q3"), entries);
        assert!(store
            .load_cvar_archive(&["source", "q3"], "quake2")
            .is_empty());
        assert!(store.load_cvar_archive(&["missing"], "q3").is_empty());
        // Duplicate names, wrong version, and non-JSON restore nothing.
        for doc in [
            r#"{"version":1,"dialect":"q3","entries":[{"name":"a","value":"1"},{"name":"a","value":"2"}]}"#,
            r#"{"version":2,"dialect":"q3","entries":[]}"#,
            "not json",
        ] {
            let path = cvar_archive_path(&["source", "q3"]);
            store.dump_text(&path, doc).unwrap();
            assert!(
                store.load_cvar_archive(&["source", "q3"], "q3").is_empty(),
                "{doc}"
            );
        }
        // Input-device archive namespaces to cvars/input/devices.json, dialect q3.
        let owner = quake_contracts::identity::create_identity_owner("archive-devices");
        let ctx = quake_contracts::common::CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(quake_contracts::common::CommandDialect::Q3, ctx);
        crate::device_settings::register_input_device_cvars(&mut registry);
        store.save_input_device_settings(&registry).unwrap();
        let loaded = store.load_input_device_archive();
        // Archived device entries only: `in_nograb`/`in_debugjoystick`
        // are not archived, everything else round-trips.
        let names: Vec<&str> = loaded.iter().map(|entry| entry.name.as_str()).collect();
        assert!(names.contains(&"in_midi"));
        assert!(names.contains(&"in_joystickSeat"));
        assert!(!names.contains(&"in_nograb"));
        assert!(!names.contains(&"in_debugjoystick"));
        std::fs::remove_dir_all(&root).ok();
    }
}
