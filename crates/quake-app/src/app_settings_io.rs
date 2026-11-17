// SPDX-License-Identifier: GPL-2.0-or-later
//! App settings IO over the `ConfigStore`.
//! Port of the persistence halves of
//! `src/app/bootstrap/audio-settings.ts`,
//! `src/app/bootstrap/cvar-archives.ts`,
//! `src/app/bootstrap/input-devices.ts`,
//! `src/app/bootstrap/frontend-preferences.ts`,
//! `src/app/bootstrap/native-settings.ts`,
//! `src/app/bootstrap/image-settings.ts`,
//! `src/app/bootstrap/render-settings.ts`,
//! `src/app/bootstrap/view-settings.ts`, and
//! `src/app/bootstrap/controller-settings.ts`.
//!
//! Registration of the surrounding behavioral modules
//! (`ApplicationImageSettings`, `InputDevices`, `ControllerSettings`,
//! `FrontendPreferences`, `ApplicationViewSettings`) stays with their
//! owners; this module owns the on-disk half: `std::fs` documents
//! through [`ConfigStore`][quake_core::settings_store::ConfigStore],
//! cvar registration tables, archive import/export, and the pure
//! kernels those IO paths need.
//!
//! Host-bound remainders (live `InputRouter` / MIDI / joystick state,
//! renderer window mutation, menu bindings) are named at each
//! function that needs them, not stubbed.

use std::path::{Path, PathBuf};

use quake_contracts::common::CommandDialect;
use quake_core::cvars::{CvarArchiveEntry, CvarFlag, CvarRegistry};
use quake_core::device_settings::{input_device_cvar_names, register_input_device_cvars};
use quake_core::mouse::MouseTuning;
use quake_core::seat_settings::{GlobalInputTuning, GyroProfile, GyroProfileIdentity};
use quake_core::settings_store::{
    audio_output_format, cvar_archive_path, parse_audio_settings, parse_cvar_archive,
    validate_field_of_view_value, AudioOutputFormat, AudioSettings, ConfigStore, GameLayers,
    ViewSettings, DEFAULT_AUDIO_OUTPUT_FORMAT,
};
use serde_json::Value;

use crate::app_options::DisplayOverrides;
use crate::frontend_preferences::{FrontendPreferences, MouseTuning as FrontendMouseTuning};
use crate::music_settings::{valid_menu_track, MusicPreferences};

/// `CommandDialect` spellings stored in cvar archives (`q3` is the
/// only dialect the input-device archive reads).
pub fn dialect_name(dialect: CommandDialect) -> &'static str {
    match dialect {
        CommandDialect::Q1Netquake => "q1-netquake",
        CommandDialect::Q1Quakeworld => "q1-quakeworld",
        CommandDialect::Q2Classic => "q2-classic",
        CommandDialect::Q2Rerelease => "q2-rerelease",
        CommandDialect::Q3 => "q3",
    }
}

pub fn dialect_from_name(name: &str) -> Option<CommandDialect> {
    match name {
        "q1-netquake" => Some(CommandDialect::Q1Netquake),
        "q1-quakeworld" => Some(CommandDialect::Q1Quakeworld),
        "q2-classic" => Some(CommandDialect::Q2Classic),
        "q2-rerelease" => Some(CommandDialect::Q2Rerelease),
        "q3" => Some(CommandDialect::Q3),
        _ => None,
    }
}

fn cvar_string(cvars: &CvarRegistry, name: &str) -> String {
    cvars.get(name).map(|read| read.value).unwrap_or_default()
}

/// ---------------------------------------------------------------------------
// Audio settings (`app/bootstrap/audio-settings.ts`).

/// `audio.json` file, relative to the settings root.
pub const AUDIO_SETTINGS_FILE: &str = "audio.json";

/// Parse a persisted `outputFormat` object (`audioOutputFormat`).
pub fn parse_audio_output_format(value: &Value) -> Result<AudioOutputFormat, String> {
    let format = value.as_object().ok_or_else(|| {
        format!("Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits")
    })?;
    audio_output_format(
        format
            .get("sampleRate")
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                format!("Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits")
            })?,
        format
            .get("channels")
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                format!("Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits")
            })?,
        format
            .get("sampleBits")
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                format!("Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits")
            })?,
    )
}

/// Full `preferences` validation (TS): structural validation through
/// the core port plus the `validMenuTrack` half that needs the content
/// mounts (`normalizeResourcePath`, via `crate::music_settings`).
pub fn validate_audio_settings(settings: &AudioSettings) -> Result<(), String> {
    if settings
        .device_name
        .as_deref()
        .is_some_and(|name| name.is_empty() || name.contains('\0'))
    {
        return Err("Invalid audio preferences".to_string());
    }
    for volume in [settings.effects_volume, settings.music_volume] {
        if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
            return Err("Invalid audio preferences".to_string());
        }
    }
    if let Some(track) = &settings.menu_track {
        if !valid_menu_track(track) {
            return Err("Invalid music preferences".to_string());
        }
    }
    let _ = audio_output_format(
        settings.output_format.sample_rate,
        settings.output_format.channels as i64,
        settings.output_format.sample_bits as i64,
    )?;
    Ok(())
}

/// `loadAudioSettings`: the stored document, or nothing when the file
/// is missing, non-JSON, or fails validation. `warn` receives the
/// TS warning text (`"Ignoring audio.json: ...\n"`) for invalid
/// documents; a missing/non-JSON file is silent, as in TS.
pub fn load_audio_settings(
    store: &ConfigStore,
    warn: &mut dyn FnMut(String),
) -> Option<AudioSettings> {
    let text = store.load_text(AUDIO_SETTINGS_FILE)?;
    let value: Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(_) => return None,
    };
    match parse_audio_settings(&value) {
        Ok(settings) if settings.menu_track.as_deref().is_none_or(valid_menu_track) => {
            Some(settings)
        }
        Ok(_) => {
            warn("Ignoring audio.json: Invalid music preferences\n".to_string());
            None
        }
        Err(error) => {
            warn(format!("Ignoring audio.json: {error}\n"));
            None
        }
    }
}

/// `saveAudioSettings`: the supplied music preferences (or the stored
/// document when omitted) are merged and validated before writing.
pub fn save_audio_settings(
    store: &ConfigStore,
    selected_output: Option<&str>,
    output_format: Option<&AudioOutputFormat>,
    effects_volume: f64,
    music_volume: f64,
    music: Option<&MusicPreferences>,
) -> Result<AudioSettings, String> {
    let saved = match music {
        Some(music) => MusicPreferences {
            music_shuffle: music.music_shuffle,
            menu_track: music.menu_track.clone(),
        },
        None => match load_audio_settings(store, &mut |_| {}) {
            Some(saved) => MusicPreferences {
                music_shuffle: saved.music_shuffle.unwrap_or(false),
                menu_track: saved.menu_track.unwrap_or_else(|| "auto".to_string()),
            },
            None => MusicPreferences {
                music_shuffle: false,
                menu_track: "auto".to_string(),
            },
        },
    };
    let settings = AudioSettings {
        device_name: selected_output.map(str::to_string),
        output_format: output_format
            .copied()
            .unwrap_or(DEFAULT_AUDIO_OUTPUT_FORMAT),
        effects_volume,
        music_volume,
        music_shuffle: Some(saved.music_shuffle),
        menu_track: Some(saved.menu_track),
    };
    validate_audio_settings(&settings)?;
    store
        .save_audio_settings(AUDIO_SETTINGS_FILE, &settings)
        .map_err(|error| error.to_string())?;
    Ok(settings)
}

/// Defaults carried by the audio menu before any document loads
/// (`FrontendPreferences.audioValues` fallbacks).
pub fn audio_defaults() -> (f64, f64) {
    (0.7, 0.25)
}

/// ---------------------------------------------------------------------------
// View settings (`app/bootstrap/view-settings.ts`).

/// `view.json` file, relative to the settings root.
pub const VIEW_SETTINGS_FILE: &str = "view.json";

/// Default field of view in degrees.
pub const DEFAULT_FIELD_OF_VIEW: f64 = 90.0;

/// `ApplicationViewSettings` data half: a stored preference supplies
/// the ordinary view; game cameras retain their own FOV. The live
/// `bound` to a `CvarRegistry` is covered by [`ViewSettingsHandle::adopt`]
/// and [`ViewSettingsHandle::reflect`]; the TS `changed` callback and
/// `bindValue` notification are host-bound (the registry subset has
/// no value bindings).
#[derive(Clone, Debug, PartialEq)]
pub struct ViewSettingsHandle {
    selected: Option<f64>,
    explicit: bool,
}

impl ViewSettingsHandle {
    pub fn new() -> Self {
        Self {
            selected: None,
            explicit: false,
        }
    }

    /// Effective field of view. When bound, the owner passes the live
    /// cvar value; otherwise the stored selection (or default) answers.
    pub fn field_of_view(&self, bound: Option<f64>) -> f64 {
        bound.unwrap_or_else(|| self.selected.unwrap_or(DEFAULT_FIELD_OF_VIEW))
    }

    /// `override`: the explicit value, or nothing.
    pub fn override_value(&self, bound: Option<f64>) -> Option<f64> {
        if self.explicit {
            Some(self.field_of_view(bound))
        } else {
            None
        }
    }

    pub fn is_explicit(&self) -> bool {
        self.explicit
    }

    /// `setFieldOfView`.
    pub fn set_field_of_view(&mut self, value: f64) -> Result<(), String> {
        validate_field_of_view_value(value)?;
        self.explicit = true;
        self.selected = Some(value);
        Ok(())
    }

    /// `bindCvars` data half: ensure `fov` exists (a stored
    /// non-default value counts as explicit, a 90 default applies a
    /// pending selection), validate, and adopt the live value.
    pub fn adopt(&mut self, cvars: &mut CvarRegistry) {
        let existing = cvars.get("fov");
        let stored = existing.as_ref().is_some_and(|read| {
            read.reset_value != "90"
                && crate::view_settings::validate_field_of_view(&read.value).is_none()
        });
        if existing.is_none() {
            cvars.register("fov", "90", CvarFlag::Archive.as_u32());
        }
        let current = cvar_string(cvars, "fov");
        if crate::view_settings::validate_field_of_view(&current).is_some() {
            cvars.set("fov", "90");
        }
        if !stored {
            if let Some(selected) = self.selected {
                cvars.set("fov", &format!("{selected}"));
            }
        }
        self.selected = None;
        if stored && cvars.variable_value("fov") as f64 != DEFAULT_FIELD_OF_VIEW {
            self.explicit = true;
        }
    }

    /// Reflect a cvar-side change: the stored value becomes the
    /// explicit preference.
    pub fn reflect(&mut self, cvars: &CvarRegistry) {
        self.explicit = true;
        self.selected = Some(
            cvar_string(cvars, "fov")
                .parse::<f64>()
                .unwrap_or(DEFAULT_FIELD_OF_VIEW),
        );
    }

    /// `load`.
    pub fn load(&mut self, store: &ConfigStore, warn: &mut dyn FnMut(String)) {
        let Some(text) = store.load_text(VIEW_SETTINGS_FILE) else {
            return;
        };
        let value: Value = match serde_json::from_str(&text) {
            Ok(value) => value,
            Err(_) => return,
        };
        match quake_core::settings_store::parse_view_settings(&value) {
            Ok(doc) => {
                let _ = self.set_field_of_view(doc.field_of_view);
            }
            Err(error) => {
                warn(format!("Ignoring view.json: {error}\n"));
            }
        }
    }

    /// `save`: writes only when explicit.
    pub fn save(&self, store: &ConfigStore) -> Result<bool, String> {
        if !self.explicit {
            return Ok(false);
        }
        let settings = ViewSettings {
            field_of_view: self.selected.unwrap_or(DEFAULT_FIELD_OF_VIEW),
        };
        store
            .save_view_settings(VIEW_SETTINGS_FILE, &settings)
            .map_err(|error| error.to_string())?;
        Ok(true)
    }
}

impl Default for ViewSettingsHandle {
    fn default() -> Self {
        Self::new()
    }
}

/// Slider binding descriptor (`binding()` in `view-settings.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ViewBinding {
    pub id: &'static str,
    pub label: String,
    pub category: &'static str,
    pub minimum: f64,
    pub maximum: f64,
    pub step: f64,
}

pub fn view_binding(field_of_view: f64) -> ViewBinding {
    ViewBinding {
        id: "ui:view:field-of-view",
        label: format!("Field of view ({field_of_view})"),
        category: "display",
        minimum: 60.0,
        maximum: 160.0,
        step: 5.0,
    }
}

/// ---------------------------------------------------------------------------
// Cvar archives (`app/bootstrap/cvar-archives.ts`).
//
// The pure text filter (`archiveDataText`) is ported in
// `crate::cvar_archives` and re-exported here so importers have one
// path; the JSON import/export below sits on the core `ConfigStore`
// methods.
pub use crate::cvar_archives::archive_data_text;

/// Archive owner (`CvarArchiveOwner`): a head segment plus tail
/// segments, encoded beneath `cvars/`.
#[derive(Clone, Debug, PartialEq)]
pub struct CvarArchiveOwner {
    pub head: String,
    pub tail: Vec<String>,
}

impl CvarArchiveOwner {
    pub fn new(head: &str, tail: &[&str]) -> Self {
        Self {
            head: head.to_string(),
            tail: tail.iter().map(|part| part.to_string()).collect(),
        }
    }

    pub fn source(owner: &str) -> Self {
        Self {
            head: "source".to_string(),
            tail: vec![owner.to_string()],
        }
    }

    pub fn input_devices() -> Self {
        Self {
            head: "input".to_string(),
            tail: vec!["devices".to_string()],
        }
    }

    pub fn segments(&self) -> Vec<&str> {
        let mut segments = vec![self.head.as_str()];
        segments.extend(self.tail.iter().map(String::as_str));
        segments
    }

    /// `archivePath`.
    pub fn path(&self) -> String {
        cvar_archive_path(&self.segments())
    }
}

/// `loadCvarArchive`: entries to restore, or nothing.
pub fn load_cvar_archive(
    store: &ConfigStore,
    owner: &CvarArchiveOwner,
    dialect: &str,
) -> Vec<CvarArchiveEntry> {
    let text = match store.load_text(&owner.path()) {
        Some(text) => text,
        None => return Vec::new(),
    };
    let value: Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(_) => return Vec::new(),
    };
    parse_cvar_archive(&value, dialect).unwrap_or_default()
}

/// `saveCvarArchive`.
pub fn save_cvar_archive(
    store: &ConfigStore,
    owner: &CvarArchiveOwner,
    dialect: &str,
    entries: &[CvarArchiveEntry],
) -> std::io::Result<()> {
    store.save_cvar_archive(&owner.segments(), dialect, entries)
}

/// `saveCvarArchive` with registry defaults (`registry.archiveEntries()`).
pub fn save_cvar_archive_from_registry(
    store: &ConfigStore,
    owner: &CvarArchiveOwner,
    dialect: &str,
    cvars: &CvarRegistry,
) -> std::io::Result<()> {
    let entries: Vec<CvarArchiveEntry> = cvars
        .archive_entries()
        .into_iter()
        .map(|(name, value)| CvarArchiveEntry { name, value })
        .collect();
    save_cvar_archive(store, owner, dialect, &entries)
}

/// ---------------------------------------------------------------------------
// Input devices (`app/bootstrap/input-devices.ts`).
//
// The store path, load/save, selection signature and binding table
// are real here; live MIDI/joystick lifecycle stays with the input
// owners (no `InputRouter` singleton exists in this crate).

/// `inputDeviceStore`: a store rooted at the console config root of
/// the user content root.
pub fn input_device_store(root: impl Into<PathBuf>) -> ConfigStore {
    ConfigStore::new(root.into().join("console"))
}

/// `loadInputDeviceSettings`: `["input", "devices"]` under `q3`.
pub fn load_input_device_settings(store: &ConfigStore) -> Vec<CvarArchiveEntry> {
    load_cvar_archive(store, &CvarArchiveOwner::input_devices(), "q3")
}

/// `InputDevices.save`: archived device entries under `q3`.
pub fn save_input_device_settings(
    store: &ConfigStore,
    cvars: &CvarRegistry,
) -> std::io::Result<()> {
    store.save_input_device_settings(cvars)
}

/// Selection cvars whose combined value is the restart signature.
pub const INPUT_DEVICE_SELECTION_CVARS: [&str; 7] = [
    "in_midi",
    "in_mididevice",
    "in_midichannel",
    "in_midiseat",
    "in_joystick",
    "in_joystickProfile",
    "in_joystickSeat",
];

/// `InputDevices.selection`: values joined with `/`.
pub fn input_device_selection(cvars: &CvarRegistry) -> String {
    INPUT_DEVICE_SELECTION_CVARS
        .iter()
        .map(|name| cvar_string(cvars, name))
        .collect::<Vec<_>>()
        .join("/")
}

/// Binding kinds in the device settings table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputDeviceBindingKind {
    Toggle,
    Choice,
    Slider,
}

/// One row of `InputDevices.bindings()`.
#[derive(Clone, Debug, PartialEq)]
pub struct InputDeviceBinding {
    pub id: String,
    pub label: &'static str,
    pub group: &'static str,
    pub kind: InputDeviceBindingKind,
    pub cvar: &'static str,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub step: Option<f64>,
    /// Static choices; `None` means the choices come from the host
    /// (MIDI device list / live seats).
    pub static_choices: Option<Vec<(String, String)>>,
}

pub fn input_device_bindings() -> Vec<InputDeviceBinding> {
    let toggle =
        |name: &'static str, label: &'static str, group: &'static str| InputDeviceBinding {
            id: format!("ui:input:{name}"),
            label,
            group,
            kind: InputDeviceBindingKind::Toggle,
            cvar: name,
            minimum: None,
            maximum: None,
            step: None,
            static_choices: None,
        };
    let seat = |name: &'static str, label: &'static str, group: &'static str| InputDeviceBinding {
        id: format!("ui:input:{name}"),
        label,
        group,
        kind: InputDeviceBindingKind::Choice,
        cvar: name,
        minimum: None,
        maximum: None,
        step: None,
        static_choices: None,
    };
    vec![
        toggle("in_midi", "MIDI input", "MIDI"),
        seat("in_midiseat", "MIDI player", "MIDI"),
        InputDeviceBinding {
            id: "ui:input:midi-device".to_string(),
            label: "MIDI device",
            group: "MIDI",
            kind: InputDeviceBindingKind::Choice,
            cvar: "in_mididevice",
            minimum: None,
            maximum: None,
            step: None,
            static_choices: None,
        },
        InputDeviceBinding {
            id: "ui:input:midi-channel".to_string(),
            label: "MIDI channel",
            group: "MIDI",
            kind: InputDeviceBindingKind::Slider,
            cvar: "in_midichannel",
            minimum: Some(1.0),
            maximum: Some(16.0),
            step: Some(1.0),
            static_choices: None,
        },
        toggle("in_joystick", "Source joystick input", "Joystick"),
        seat("in_joystickSeat", "Joystick player", "Joystick"),
        InputDeviceBinding {
            id: "ui:input:joystick-profile".to_string(),
            label: "Joystick profile",
            group: "Joystick",
            kind: InputDeviceBindingKind::Choice,
            cvar: "in_joystickProfile",
            minimum: None,
            maximum: None,
            step: None,
            static_choices: Some(vec![
                ("linux".to_string(), "Linux axes".to_string()),
                ("windows".to_string(), "Windows POV and ball".to_string()),
            ]),
        },
        InputDeviceBinding {
            id: "ui:input:joystick-threshold".to_string(),
            label: "Joystick axis threshold",
            group: "Joystick",
            kind: InputDeviceBindingKind::Slider,
            cvar: "joy_threshold",
            minimum: Some(0.01),
            maximum: Some(1.0),
            step: Some(0.01),
            static_choices: None,
        },
    ]
}

/// Read one binding from the registry (toggle / choice / slider).
pub fn read_input_device_binding(cvars: &CvarRegistry, binding: &InputDeviceBinding) -> f64 {
    if binding.kind == InputDeviceBindingKind::Choice {
        return f64::NAN;
    }
    if binding.kind == InputDeviceBindingKind::Toggle {
        return if cvars.variable_value(binding.cvar) != 0.0 {
            1.0
        } else {
            0.0
        };
    }
    cvars.variable_value(binding.cvar) as f64
}

/// Read a choice binding's string value.
pub fn read_input_device_choice(cvars: &CvarRegistry, binding: &InputDeviceBinding) -> String {
    cvar_string(cvars, binding.cvar)
}

/// Write one binding to the registry.
pub fn write_input_device_binding(
    cvars: &mut CvarRegistry,
    binding: &InputDeviceBinding,
    value: &str,
) {
    cvars.set(binding.cvar, value);
}

/// ---------------------------------------------------------------------------
// Frontend preferences (`app/bootstrap/frontend-preferences.ts`).
//
// The baseline state machine and its `ConfigStore` persistence are
// real here; live application to `ApplicationInput`/`ApplicationAudio`
// and the `SettingBinding` list stay with their owners.

/// Seat settings file for the frontend seat (`input/seat-1.json`).
pub const FRONTEND_SEAT_FILE: &str = "input/seat-1.json";

/// Shared global tuning file (`input/global-tuning.json`).
pub const GLOBAL_TUNING_FILE: &str = "input/global-tuning.json";

/// `MouseSettings.write` then `MouseSettings.read()` over the seat
/// cvars: identity except a negative-zero pitch re-reads as
/// inverted (the TS `read` computes `invertPitch` from the sign).
fn mouse_through_cvars(mut tuning: MouseTuning) -> MouseTuning {
    if tuning.pitch.is_sign_negative() && tuning.pitch == 0.0 {
        tuning.invert_pitch = true;
    }
    tuning
}

/// `FrontendPreferences` persistence state.
#[derive(Clone, Debug)]
pub struct FrontendPreferencesStore {
    pub values: FrontendPreferences,
    pub audio_baseline: Option<AudioSettings>,
    pub always_run_baseline: Option<bool>,
    pub vibration_baseline: (bool, f64),
    pub mouse_baseline: MouseTuning,
}

impl FrontendPreferencesStore {
    pub fn new() -> Self {
        Self {
            values: FrontendPreferences::default(),
            audio_baseline: None,
            always_run_baseline: None,
            vibration_baseline: (true, 1.0),
            mouse_baseline: quake_core::mouse::DEFAULT_MOUSE_TUNING,
        }
    }

    /// `loadBaseline`.
    pub fn load_baseline(&mut self, settings: &ConfigStore, shared: Option<&ConfigStore>) {
        self.audio_baseline = load_audio_settings(settings, &mut |_| {});
        if let Some(saved) = settings.load_seat(FRONTEND_SEAT_FILE) {
            self.mouse_baseline = mouse_through_cvars(saved.mouse);
            self.always_run_baseline = saved.always_run;
            self.vibration_baseline = (saved.rumble, saved.rumble_strength.unwrap_or(1.0));
        }
        if let Some(shared) = shared {
            if let Some(global) = shared.load_global_tuning(GLOBAL_TUNING_FILE) {
                self.mouse_baseline = mouse_through_cvars(global.mouse);
                if global.always_run.is_some() {
                    self.always_run_baseline = global.always_run;
                }
                self.vibration_baseline = (global.rumble, global.rumble_strength.unwrap_or(1.0));
            }
        }
    }

    /// `effectiveTuning`.
    pub fn effective_tuning(&self) -> GlobalInputTuning {
        let mouse = self.mouse_baseline;
        let always_run = self.values.always_run.or(self.always_run_baseline);
        GlobalInputTuning {
            mouse: quake_core::mouse::MouseTuning {
                sensitivity: self.values.sensitivity.unwrap_or(mouse.sensitivity),
                acceleration: self.values.acceleration.unwrap_or(mouse.acceleration),
                filter: self.values.filter.unwrap_or(mouse.filter),
                yaw: self.values.yaw.unwrap_or(mouse.yaw),
                pitch: self.values.pitch.unwrap_or(mouse.pitch),
                side: mouse.side,
                forward: mouse.forward,
                free_look: self.values.free_look.unwrap_or(mouse.free_look),
                look_spring: self.values.look_spring.unwrap_or(mouse.look_spring),
                look_strafe: self.values.look_strafe.unwrap_or(mouse.look_strafe),
                invert_pitch: self.values.invert_mouse.unwrap_or(mouse.invert_pitch),
            },
            always_run,
            rumble: self
                .values
                .controller_vibration
                .unwrap_or(self.vibration_baseline.0),
            rumble_strength: Some(
                self.values
                    .controller_vibration_strength
                    .unwrap_or(self.vibration_baseline.1),
            ),
        }
    }

    /// `saveGlobal`.
    pub fn save_global(&mut self, shared: &ConfigStore) -> std::io::Result<()> {
        let tuning = self.effective_tuning();
        shared.save_global_tuning(GLOBAL_TUNING_FILE, &tuning)?;
        self.mouse_baseline = tuning.mouse;
        self.always_run_baseline = tuning.always_run;
        self.vibration_baseline = (tuning.rumble, tuning.rumble_strength.unwrap_or(1.0));
        Ok(())
    }

    /// Effective audio volumes with baseline fallbacks.
    pub fn audio_values(&self) -> (f64, f64) {
        let (fallback_effects, fallback_music) = audio_defaults();
        (
            self.values
                .effects_volume
                .or(self.audio_baseline.as_ref().map(|doc| doc.effects_volume))
                .unwrap_or(fallback_effects),
            self.values
                .music_volume
                .or(self.audio_baseline.as_ref().map(|doc| doc.music_volume))
                .unwrap_or(fallback_music),
        )
    }

    /// `saveAudioBaseline`: merge the pending edits with the stored
    /// document and write when anything changed. `device`/`format`
    /// come from the audio output owner when bound; otherwise the
    /// stored values carry over.
    pub fn save_audio_baseline(
        &mut self,
        settings: &ConfigStore,
        device: Option<Option<String>>,
        format: Option<AudioOutputFormat>,
        music: Option<&MusicPreferences>,
    ) -> std::io::Result<bool> {
        let has_audio_edits = device.is_some()
            || format.is_some()
            || music.is_some()
            || self.values.effects_volume.is_some()
            || self.values.music_volume.is_some();
        if !has_audio_edits {
            return Ok(false);
        }
        let saved = load_audio_settings(settings, &mut |_| {});
        let (effects, music_volume) = self.audio_values();
        let volume = (effects, music_volume);
        let device_name = match &device {
            Some(device) => device.clone(),
            None => saved.as_ref().and_then(|doc| doc.device_name.clone()),
        };
        let output_format = format
            .or(saved.as_ref().map(|doc| doc.output_format))
            .unwrap_or(DEFAULT_AUDIO_OUTPUT_FORMAT);
        let resolved_music = match music {
            Some(music) => music.clone(),
            None => MusicPreferences {
                music_shuffle: saved
                    .as_ref()
                    .map(|doc| doc.music_shuffle_or(false))
                    .unwrap_or(false),
                menu_track: saved
                    .as_ref()
                    .map(|doc| doc.menu_track_or("auto").to_string())
                    .unwrap_or_else(|| "auto".to_string()),
            },
        };
        let changed = match &saved {
            None => true,
            Some(saved) => {
                saved.music_shuffle != Some(resolved_music.music_shuffle)
                    || saved.menu_track.as_deref() != Some(&resolved_music.menu_track)
                    || saved.device_name != device_name
                    || saved.effects_volume != volume.0
                    || saved.music_volume != volume.1
                    || saved.output_format != output_format
            }
        };
        if !changed {
            return Ok(false);
        }
        let document = AudioSettings {
            device_name: device_name.clone(),
            output_format,
            effects_volume: volume.0,
            music_volume: volume.1,
            music_shuffle: Some(resolved_music.music_shuffle),
            menu_track: Some(resolved_music.menu_track),
        };
        validate_audio_settings(&document)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        settings.save_audio_settings(AUDIO_SETTINGS_FILE, &document)?;
        self.audio_baseline = Some(document);
        Ok(true)
    }

    /// `effectiveValues`.
    pub fn effective_values(&self) -> FrontendPreferences {
        let mouse = self.mouse_baseline;
        let mut effective = FrontendPreferences {
            effects_volume: Some(self.audio_values().0),
            music_volume: Some(self.audio_values().1),
            controller_vibration: Some(self.vibration_baseline.0),
            controller_vibration_strength: Some(self.vibration_baseline.1),
            sensitivity: Some(mouse.sensitivity),
            pitch: Some(mouse.pitch),
            yaw: Some(mouse.yaw),
            acceleration: Some(mouse.acceleration),
            filter: Some(mouse.filter),
            look_spring: Some(mouse.look_spring),
            look_strafe: Some(mouse.look_strafe),
            free_look: Some(mouse.free_look),
            invert_mouse: Some(mouse.invert_pitch),
            always_run: self.always_run_baseline,
        };
        if let Some(value) = self.values.sensitivity {
            effective.sensitivity = Some(value);
        }
        if let Some(value) = self.values.pitch {
            effective.pitch = Some(value);
        }
        if let Some(value) = self.values.yaw {
            effective.yaw = Some(value);
        }
        if let Some(value) = self.values.invert_mouse {
            effective.invert_mouse = Some(value);
        }
        if let Some(value) = self.values.acceleration {
            effective.acceleration = Some(value);
        }
        if let Some(value) = self.values.filter {
            effective.filter = Some(value);
        }
        if let Some(value) = self.values.look_spring {
            effective.look_spring = Some(value);
        }
        if let Some(value) = self.values.look_strafe {
            effective.look_strafe = Some(value);
        }
        if let Some(value) = self.values.free_look {
            effective.free_look = Some(value);
        }
        if let Some(value) = self.values.controller_vibration {
            effective.controller_vibration = Some(value);
        }
        if let Some(value) = self.values.controller_vibration_strength {
            effective.controller_vibration_strength = Some(value);
        }
        if let Some(value) = self.values.always_run {
            effective.always_run = Some(value);
        }
        if let Some(value) = self.values.effects_volume {
            effective.effects_volume = Some(value);
        }
        if let Some(value) = self.values.music_volume {
            effective.music_volume = Some(value);
        }
        effective
    }
}

impl Default for FrontendPreferencesStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Convert a core `MouseTuning` onto the frontend overlay shape.
pub fn core_mouse_to_frontend(mouse: &MouseTuning) -> FrontendMouseTuning {
    FrontendMouseTuning {
        sensitivity: mouse.sensitivity,
        pitch: mouse.pitch,
        yaw: mouse.yaw,
        acceleration: mouse.acceleration,
        filter: mouse.filter,
        look_spring: mouse.look_spring,
        look_strafe: mouse.look_strafe,
        free_look: mouse.free_look,
        invert_pitch: mouse.invert_pitch,
    }
}

/// ---------------------------------------------------------------------------
// Native settings (`app/bootstrap/native-settings.ts`).
//
// The catalog-bound `stockNativeConfig` / `nativeSaveFolders`
// assembly needs the content catalog's `ProductExpectation` (family,
// edition, contentDirectory, looseRoot), which is split across two
// minimal Rust catalogs; the layers/format IO below is real, the
// stock-game chain walk stays with the catalog owner.

/// Settings layer format for a product (`mixedGameLayers`).
pub fn native_layer_format(
    family: &str,
    edition: &str,
) -> quake_core::setting_declarations::LayerFormat {
    use quake_core::setting_declarations::LayerFormat;
    match family {
        "q3" => LayerFormat::Quake3,
        "q1" => {
            if edition == "rerelease" {
                LayerFormat::KexQuake
            } else {
                LayerFormat::Quake
            }
        }
        _ => {
            if edition == "rerelease" {
                LayerFormat::KexQuake2
            } else {
                LayerFormat::Quake2
            }
        }
    }
}

/// Mixed-combination layer key (`mixedGameLayers`).
pub fn mixed_game_layer_key(reference: &str) -> String {
    format!("mixed/{reference}")
}

/// Layers of a mixed combination, keyed by the engine-behavior
/// product (`mixedGameLayers`).
pub fn mixed_game_layers(
    user_content_root: Option<&Path>,
    family: &str,
    edition: &str,
    reference: &str,
) -> GameLayers {
    let root = match user_content_root {
        Some(root) => root.to_path_buf(),
        None => default_user_content_root_path(),
    };
    GameLayers::new(
        root.join("console"),
        native_layer_format(family, edition),
        mixed_game_layer_key(reference),
    )
}

/// Layers rooted at a store directory (no remapping).
pub fn game_layers_for(
    store_root: &Path,
    family: &str,
    edition: &str,
    game_id: &str,
) -> GameLayers {
    GameLayers::new(store_root, native_layer_format(family, edition), game_id)
}

/// `noteLocalForm`: `set -local` keeps the cvar to this game; every
/// other `bind`/`unbind -local` keeps the binding key to this game.
pub fn note_local_form(layers: &mut GameLayers, form: &quake_core::command_buffer::LocalForm) {
    let Some(name) = form.args.first() else {
        return;
    };
    if form.command == "set" {
        layers.note_local_cvar(name);
        return;
    }
    let key = match quake_core::bindings::named_physical_input(name, 0) {
        Some(input) => quake_core::bindings::physical_input_name(&input),
        None => name.clone(),
    };
    layers.note_local_bind(&key);
}

/// The components a recipe takes from products.
pub fn recipe_components(recipe: &quake_persistence::recipe::ExecutableRecipe) -> [String; 5] {
    quake_persistence::recipe::recipe_components(recipe)
}

/// The folders a stock game's demos and saves are read from
/// (`nativeFolders`): the layout directory plus its fallbacks.
pub fn native_folders(
    layout: &quake_persistence::native_config_layout::NativeConfigLayout,
) -> Vec<String> {
    let mut folders = vec![layout.directory.clone()];
    folders.extend(layout.fallbacks.clone());
    folders
}

/// The native config root, if the layout placed one (`stockGameFolders`
/// leaf): the layout `directory`, or nothing.
pub fn stock_game_directory(
    layout: Option<&quake_persistence::native_config_layout::NativeConfigLayout>,
    fallback: &str,
) -> String {
    layout
        .map(|layout| layout.directory.clone())
        .unwrap_or_else(|| fallback.to_string())
}

fn default_user_content_root_path() -> PathBuf {
    if let Some(home) = std::env::home_dir() {
        home.join(".local/share/quake-typescript/content")
    } else {
        PathBuf::from(".local/share/quake-typescript/content")
    }
}

/// ---------------------------------------------------------------------------
// Render settings (`app/bootstrap/render-settings.ts`).

/// `registerRenderSettings`.
pub fn register_render_settings(cvars: &mut CvarRegistry) {
    cvars.register("r_shadows", "0", CvarFlag::Archive.as_u32());
    register_q3_renderer_cvars(cvars);
}

/// `registerQ3RendererCvars`.
pub fn register_q3_renderer_cvars(cvars: &mut CvarRegistry) {
    cvars.register("r_vertexLight", "0", CvarFlag::Archive.as_u32());
    cvars.register("r_detailTextures", "1", CvarFlag::Archive.as_u32());
    cvars.register("r_railWidth", "16", CvarFlag::Archive.as_u32());
    cvars.register("r_railCoreWidth", "6", CvarFlag::Archive.as_u32());
    cvars.register("r_railSegmentLength", "32", CvarFlag::Archive.as_u32());
    cvars.register("r_lodCurveError", "250", CvarFlag::Archive.as_u32());
}

/// ---------------------------------------------------------------------------
// Image settings (`app/bootstrap/image-settings.ts`).
//
// Cvar registration, the `images.cfg` import/export, the policy
// kernels, and the live `ApplicationImageSettings` IO state
// (`open`, guarded `save`/`close`, `refreshDisplay` debounce,
// `debugLineWidth`, `applyDisplay` size/observe kernels) are real;
// window/renderer mutation and the `refresh` asset prepare/commit
// stay with the renderer/assets owners.

/// `images.cfg` file, relative to the settings root.
pub const IMAGES_CFG_FILE: &str = "images.cfg";

/// Settings root for the image store (`<user>/settings`).
pub fn image_settings_root(user_content_root: &Path) -> PathBuf {
    user_content_root.join("settings")
}

/// `imageSetting`: whether an archived value belongs to the image
/// store. The exclusion list mirrors TS verbatim (including the
/// `gamma` spelling, which never matches the `r_gamma` canonical name).
pub fn is_image_setting(name: &str) -> bool {
    if [
        "gamma",
        "volume",
        "bgmvolume",
        "music_shuffle",
        "music_menu_track",
        "s_outputRate",
        "s_outputBits",
        "s_outputChannels",
    ]
    .contains(&name)
    {
        return false;
    }
    !input_device_cvar_names().contains(&name)
}

/// `registerSharedClientSettings` data half (audio output, music,
/// geometry, volumes, device cvars, render cvars).
pub fn register_shared_client_settings(cvars: &mut CvarRegistry) {
    register_render_settings(cvars);
    register_input_device_cvars(cvars);
    for (name, value) in [
        ("s_outputRate", "44100"),
        ("s_outputBits", "16"),
        ("s_outputChannels", "2"),
    ] {
        cvars.register(name, value, CvarFlag::Archive.as_u32());
    }
    cvars.register("music_shuffle", "0", CvarFlag::Archive.as_u32());
    cvars.register("music_menu_track", "auto", CvarFlag::Archive.as_u32());
    cvars.register("s_geometryAcoustics", "0", CvarFlag::Archive.as_u32());
    cvars.register("r_saveFontData", "0", CvarFlag::None.as_u32());
    let volume = if cvars.dialect == CommandDialect::Q3 {
        "0.8"
    } else {
        "0.7"
    };
    let bgmvolume = if cvars.dialect == CommandDialect::Q3 {
        "0.25"
    } else {
        "1"
    };
    cvars.register("volume", volume, CvarFlag::Archive.as_u32());
    cvars.register("bgmvolume", bgmvolume, CvarFlag::Archive.as_u32());
}

/// `ApplicationImageSettings` cvar registration.
pub fn register_image_settings(cvars: &mut CvarRegistry, gamma: f64) {
    cvars.register("fov", "90", CvarFlag::Archive.as_u32());
    cvars.register("con_scale", "0", CvarFlag::Archive.as_u32());
    cvars.register("r_gamma", &format!("{gamma}"), CvarFlag::Archive.as_u32());
    register_shared_client_settings(cvars);
    cvars.register("r_customwidth", "0", CvarFlag::Archive.as_u32());
    cvars.register("r_customheight", "0", CvarFlag::Archive.as_u32());
    cvars.register("r_fullscreen", "0", CvarFlag::Archive.as_u32());
    cvars.register("r_swapInterval", "1", CvarFlag::Archive.as_u32());
    cvars.register("r_smp", "0", CvarFlag::Archive.as_u32());
    cvars.register("gl_debug_linewidth", "2", CvarFlag::None.as_u32());
    cvars.register("gl_debug_distfrac", "0.004", CvarFlag::None.as_u32());
    cvars.register("r_override_textures", "1", CvarFlag::Archive.as_u32());
    cvars.register("r_texture_overrides", "-1", CvarFlag::Archive.as_u32());
    cvars.register("r_texture_formats", "source", CvarFlag::Archive.as_u32());
    cvars.register("r_enhancedmodels", "1", CvarFlag::Archive.as_u32());
    cvars.register("gl_md5_load", "1", CvarFlag::Archive.as_u32());
    cvars.register("gl_md5_use", "1", CvarFlag::Archive.as_u32());
    cvars.register("gl_md5_distance", "2048", CvarFlag::Archive.as_u32());
    cvars.register("r_model_distance", "source", CvarFlag::Archive.as_u32());
}

/// Validated `r_smp` value (`0` or `1`).
pub fn valid_r_smp(value: &str) -> bool {
    value == "0" || value == "1"
}

/// `r_gamma` range (0.5..3).
pub fn valid_gamma(value: f64) -> bool {
    value.is_finite() && (0.5..=3.0).contains(&value)
}

/// Window size validation (integers 64..=16384).
pub fn valid_window_size(width: f64, height: f64) -> bool {
    [width, height].iter().all(|v| {
        v.fract() == 0.0
            && v.is_finite()
            && (64.0..=16384.0).contains(v)
            && (*v as i64) as f64 == *v
    })
}

/// Shared debug line width: a positive finite number.
pub fn valid_debug_line_width(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

/// `modelPolicy`.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelDistance {
    Source,
    Value(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelReplacementPolicy {
    pub q1_enhanced: bool,
    pub q2_load: bool,
    pub q2_use: bool,
    pub q2_distance: f64,
    pub distance: ModelDistance,
}

pub fn model_policy(cvars: &CvarRegistry) -> Result<ModelReplacementPolicy, String> {
    let selected = cvar_string(cvars, "r_model_distance").trim().to_lowercase();
    let distance = if selected == "source" {
        ModelDistance::Source
    } else {
        let value = selected
            .parse::<f64>()
            .map_err(|_| "r_model_distance requires source or a finite distance".to_string())?;
        if !value.is_finite() {
            return Err("r_model_distance requires source or a finite distance".to_string());
        }
        ModelDistance::Value(value)
    };
    Ok(ModelReplacementPolicy {
        q1_enhanced: cvars.variable_value("r_enhancedmodels") != 0.0,
        q2_load: cvars.variable_value("gl_md5_load") != 0.0,
        q2_use: cvars.variable_value("gl_md5_use") != 0.0,
        q2_distance: cvars.variable_value("gl_md5_distance") as f64,
        distance,
    })
}

/// Image replacement controls (`policy`).
#[derive(Clone, Debug, PartialEq)]
pub struct ImageControls {
    pub override_level: f64,
    pub override_mask: f64,
    pub formats: String,
}

pub fn image_controls(cvars: &CvarRegistry) -> ImageControls {
    ImageControls {
        override_level: cvars.variable_value("r_override_textures") as f64,
        override_mask: cvars.variable_value("r_texture_overrides") as f64,
        formats: cvar_string(cvars, "r_texture_formats"),
    }
}

/// Archived image values in registry order.
pub fn image_archived_values(cvars: &CvarRegistry) -> Vec<(String, String)> {
    cvars
        .archive_entries()
        .into_iter()
        .filter(|(name, _)| is_image_setting(name))
        .collect()
}

/// `signature` / `stableSignature`: JSON of `[name, value]` pairs.
pub fn image_signature(values: &[(String, String)]) -> String {
    serde_json::to_string(values).unwrap_or_default()
}

/// `stableSignature`: window size excluded.
pub fn image_stable_signature(values: &[(String, String)]) -> String {
    image_signature(
        &values
            .iter()
            .filter(|(name, _)| name != "r_customwidth" && name != "r_customheight")
            .cloned()
            .collect::<Vec<_>>(),
    )
}

fn tokenize(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut started = false;
    for ch in line.chars() {
        if ch == '"' {
            in_quotes = !in_quotes;
            current.push(ch);
            started = true;
        } else if ch.is_whitespace() && !in_quotes {
            if started || !current.is_empty() {
                tokens.push(current.clone());
                current.clear();
                started = false;
            }
        } else {
            current.push(ch);
            started = true;
        }
    }
    if started || !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn unquote(token: &str) -> String {
    if token.len() >= 2 && token.starts_with('"') && token.ends_with('"') {
        token[1..token.len() - 1].to_string()
    } else {
        token.to_string()
    }
}

/// One `images.cfg` assignment: the name/value to execute, plus the
/// name `open` records (`set`/`seta` record their argument, every
/// other command records itself, as in TS).
fn images_cfg_assignments(text: &str) -> Vec<(String, String, String)> {
    let mut assignments = Vec::new();
    for raw in text.split(['\n', '\r']) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        // `;` chains run each command in turn (quoted `;` stays data).
        let mut segments: Vec<String> = Vec::new();
        let mut current = String::new();
        let mut in_quotes = false;
        for ch in line.chars() {
            if ch == '"' {
                in_quotes = !in_quotes;
                current.push(ch);
            } else if ch == ';' && !in_quotes {
                segments.push(current.clone());
                current.clear();
            } else {
                current.push(ch);
            }
        }
        segments.push(current);
        for segment in segments {
            let segment = segment.trim();
            if segment.is_empty() {
                continue;
            }
            let tokens = tokenize(segment);
            if tokens.is_empty() {
                continue;
            }
            let first = tokens[0].to_lowercase();
            let (name, value) = if ["seta", "set", "sets", "setu"].contains(&first.as_str()) {
                if tokens.len() < 3 {
                    continue;
                }
                (tokens[1].clone(), unquote(&tokens[2]))
            } else if tokens.len() >= 2 {
                (tokens[0].clone(), unquote(&tokens[1]))
            } else {
                continue;
            };
            let record = if first == "set" || first == "seta" {
                name.clone()
            } else {
                tokens[0].clone()
            };
            assignments.push((name, value, record));
        }
    }
    assignments
}

/// Execute `images.cfg` text into the registry (`ApplicationImageSettings.open`):
/// `set[a]|set|sets|setu <name> <value>` and bare `<name> "<value>"`
/// lines apply when the name resolves to an archived variable.
/// Returns the number of applied lines.
pub fn apply_images_cfg(cvars: &mut CvarRegistry, text: &str) -> usize {
    let mut applied = 0;
    for (name, value, _) in images_cfg_assignments(text) {
        if cvars
            .get(&name)
            .is_some_and(|read| (read.flags & CvarFlag::Archive.as_u32()) != 0)
        {
            cvars.set(&name, &value);
            applied += 1;
        }
    }
    applied
}

/// `open` execution with its `persisted` record: every executed
/// command whose recorded name canonically resolves to an archived
/// variable contributes that variable's post-execution
/// `(name, value)`, deduplicated by name in first-seen order (the TS
/// `loaded` map). Assignments still execute when unrecorded.
pub fn apply_images_cfg_recorded(
    cvars: &mut CvarRegistry,
    text: &str,
) -> Vec<(String, String)> {
    let mut persisted: Vec<(String, String)> = Vec::new();
    for (name, value, record) in images_cfg_assignments(text) {
        if cvars
            .get(&name)
            .is_some_and(|read| (read.flags & CvarFlag::Archive.as_u32()) != 0)
        {
            cvars.set(&name, &value);
        }
        let canonical = cvars.canonical_name(&record);
        if let Some(state) = cvars.get(&canonical) {
            if (state.flags & CvarFlag::Archive.as_u32()) != 0 {
                match persisted.iter_mut().find(|(seen, _)| *seen == state.name) {
                    Some(entry) => entry.1 = state.value.clone(),
                    None => persisted.push((state.name.clone(), state.value.clone())),
                }
            }
        }
    }
    persisted
}

/// Return the stored `images.cfg` document for `store`, applying it
/// to `cvars`. Missing files apply nothing.
pub fn load_images_cfg(store: &ConfigStore, cvars: &mut CvarRegistry) -> usize {
    let Some(text) = store.load_text(IMAGES_CFG_FILE) else {
        return 0;
    };
    apply_images_cfg(cvars, &text)
}

/// `save`: `// Generated by quake-typescript` plus filtered archive
/// commands. Matches TS byte-for-byte, including the empty-list tail.
pub fn render_images_cfg(cvars: &CvarRegistry) -> String {
    let prefix = if cvars.dialect == CommandDialect::Q3 {
        "seta "
    } else if matches!(
        cvars.dialect,
        CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
    ) {
        "set "
    } else {
        ""
    };
    let lines: Vec<String> = image_archived_values(cvars)
        .iter()
        .map(|(name, value)| {
            let sanitized = value.replace(['"', '\r', '\n'], "");
            format!("{prefix}{name} \"{sanitized}\"")
        })
        .collect();
    format!("// Generated by quake-typescript\n{}\n", lines.join("\n"))
}

/// Persist `images.cfg`.
pub fn save_images_cfg(store: &ConfigStore, cvars: &CvarRegistry) -> std::io::Result<()> {
    store.dump_text(IMAGES_CFG_FILE, &render_images_cfg(cvars))
}

/// Display cvars whose combined value gates `applyDisplay`.
pub const IMAGE_DISPLAY_CVARS: [&str; 4] = [
    "r_customwidth",
    "r_customheight",
    "r_fullscreen",
    "r_swapInterval",
];

/// `applyDisplay`'s display signature: values joined with `/`.
pub fn image_display_signature(cvars: &CvarRegistry) -> String {
    IMAGE_DISPLAY_CVARS
        .iter()
        .map(|name| cvar_string(cvars, name))
        .collect::<Vec<_>>()
        .join("/")
}

/// `r_fullscreen` as a validated flag (`"Invalid fullscreen setting"`).
pub fn fullscreen_setting(cvars: &CvarRegistry) -> Result<bool, String> {
    let value = cvars.variable_value("r_fullscreen");
    if value != 0.0 && value != 1.0 {
        return Err("Invalid fullscreen setting".to_string());
    }
    Ok(value == 1.0)
}

/// `r_swapInterval` as a validated flag (`"Vertical sync must be on or off"`).
pub fn swap_interval_setting(cvars: &CvarRegistry) -> Result<f64, String> {
    let value = cvars.variable_value("r_swapInterval") as f64;
    if value != 0.0 && value != 1.0 {
        return Err("Vertical sync must be on or off".to_string());
    }
    Ok(value)
}

/// Live `ApplicationImageSettings` IO state: the applied/saved
/// signature bookkeeping around `images.cfg`. The registry itself
/// (built by [`register_image_settings`]) and window/renderer
/// mutation stay with their owners; `print` sinks receive the TS
/// diagnostic text and window facts arrive as plain values.
#[derive(Clone, Debug)]
pub struct ImageSettingsIo {
    persistence_enabled: bool,
    applied: String,
    saved: String,
    saved_stable: String,
    applied_debug_line_width: f64,
    display_applied: String,
    display_window: u64,
    restored_size: Option<(f64, f64)>,
    persisted: Vec<(String, String)>,
    applied_values: Vec<(String, String)>,
    display_observed: String,
    display_changed_at: f64,
}

impl ImageSettingsIo {
    /// Fresh state before `open` (`deferPersistence` inverts into
    /// `persistenceEnabled`).
    pub fn new(defer_persistence: bool) -> Self {
        Self {
            persistence_enabled: !defer_persistence,
            applied: String::new(),
            saved: String::new(),
            saved_stable: String::new(),
            applied_debug_line_width: 2.0,
            display_applied: String::new(),
            display_window: 0,
            restored_size: None,
            persisted: Vec::new(),
            applied_values: Vec::new(),
            display_observed: String::new(),
            display_changed_at: 0.0,
        }
    }

    /// `ApplicationImageSettings.open` IO half: execute the stored
    /// `images.cfg` (recording `persisted` and the restored window
    /// size), capture the saved signatures, then force the
    /// render-worker and display overrides on top — applied but not
    /// yet saved, exactly as in TS.
    pub fn open(
        store: &ConfigStore,
        cvars: &mut CvarRegistry,
        defer_persistence: bool,
        render_worker: Option<bool>,
        display_overrides: &DisplayOverrides,
    ) -> Self {
        let mut io = Self::new(defer_persistence);
        if let Some(text) = store.load_text(IMAGES_CFG_FILE) {
            io.persisted = apply_images_cfg_recorded(cvars, &text);
            io.restored_size = Some((
                cvars.variable_value("r_customwidth") as f64,
                cvars.variable_value("r_customheight") as f64,
            ));
        }
        let values = image_archived_values(cvars);
        io.saved = image_signature(&values);
        io.saved_stable = image_stable_signature(&values);
        if let Some(worker) = render_worker {
            cvars.set_with_force("r_smp", if worker { "1" } else { "0" }, true);
        }
        if let Some(width) = display_overrides.width {
            cvars.set_with_force("r_customwidth", &format!("{width}"), true);
        }
        if let Some(height) = display_overrides.height {
            cvars.set_with_force("r_customheight", &format!("{height}"), true);
        }
        if let Some(gamma) = display_overrides.gamma {
            cvars.set_with_force("r_gamma", &format!("{gamma}"), true);
        }
        io.applied_values = image_archived_values(cvars);
        io.applied = image_signature(&io.applied_values);
        io
    }

    /// `enablePersistence`.
    pub fn enable_persistence(&mut self) {
        self.persistence_enabled = true;
    }

    pub fn persistence_enabled(&self) -> bool {
        self.persistence_enabled
    }

    /// `persistedEntries`.
    pub fn persisted_entries(&self) -> &[(String, String)] {
        &self.persisted
    }

    /// Window size restored from `images.cfg`, if a document loaded.
    pub fn restored_size(&self) -> Option<(f64, f64)> {
        self.restored_size
    }

    /// `gamma`.
    pub fn gamma(&self, cvars: &CvarRegistry) -> f64 {
        cvars.variable_value("r_gamma") as f64
    }

    /// `debugLineWidth`: a positive finite cvar wins; anything else
    /// restores the last applied width (forced) and reports once
    /// per read.
    pub fn debug_line_width(
        &mut self,
        cvars: &mut CvarRegistry,
        print: &mut dyn FnMut(String),
    ) -> f64 {
        let width = cvars.variable_value("gl_debug_linewidth") as f64;
        if width.is_finite() && width > 0.0 {
            self.applied_debug_line_width = width;
        } else {
            let applied = format!("{}", self.applied_debug_line_width);
            cvars.set_with_force("gl_debug_linewidth", &applied, true);
            print("Debug line width must be a positive finite number.\n".to_string());
        }
        self.applied_debug_line_width
    }

    /// Whether `applyDisplay` must run its mutation block: a new
    /// window (host-supplied identity, `0` before the first) or a
    /// changed display signature.
    pub fn display_needs_apply(&self, cvars: &CvarRegistry, window: u64) -> bool {
        window != self.display_window || image_display_signature(cvars) != self.display_applied
    }

    /// `applyDisplay` size kernel: `r_customwidth/height` or the
    /// window's current logical size (`0`/NaN fall back, as JS `||`),
    /// validated as safe integers in 64..=16384
    /// (`"Invalid saved window size"`). While windowed, a size that
    /// still equals the restored one (and was not overridden) clamps
    /// to the desktop bounds; fullscreen yields no size to set.
    pub fn effective_window_size(
        &self,
        cvars: &CvarRegistry,
        current: (f64, f64),
        desktop: (f64, f64),
        fullscreen: bool,
        width_overridden: bool,
        height_overridden: bool,
    ) -> Result<Option<(f64, f64)>, String> {
        let pick = |value: f64, fallback: f64| {
            if value == 0.0 || value.is_nan() {
                fallback
            } else {
                value
            }
        };
        let width = pick(cvars.variable_value("r_customwidth") as f64, current.0);
        let height = pick(cvars.variable_value("r_customheight") as f64, current.1);
        if ![width, height].iter().all(|value| {
            value.is_finite()
                && value.fract() == 0.0
                && (64.0..=16384.0).contains(value)
                && (*value as i64) as f64 == *value
        }) {
            return Err("Invalid saved window size".to_string());
        }
        if fullscreen {
            return Ok(None);
        }
        let restored = if self.display_applied.is_empty() {
            self.restored_size
        } else {
            None
        };
        let restored_width = !width_overridden && restored.is_some_and(|size| size.0 == width);
        let restored_height =
            !height_overridden && restored.is_some_and(|size| size.1 == height);
        Ok(Some((
            if restored_width {
                width.min(desktop.0)
            } else {
                width
            },
            if restored_height {
                height.min(desktop.1)
            } else {
                height
            },
        )))
    }

    /// `applyDisplay` tail: reflect the observed window back into
    /// the cvars (forced) and remember the resulting signature and
    /// window identity. `swap_interval` is the renderer's live
    /// value, read only for the GL backend.
    pub fn observe_display(
        &mut self,
        cvars: &mut CvarRegistry,
        window: u64,
        logical_size: (f64, f64),
        fullscreen: bool,
        gl_backend: bool,
        swap_interval: f64,
    ) {
        if !fullscreen {
            cvars.set_with_force("r_customwidth", &format!("{}", logical_size.0), true);
            cvars.set_with_force("r_customheight", &format!("{}", logical_size.1), true);
        }
        cvars.set_with_force("r_fullscreen", if fullscreen { "1" } else { "0" }, true);
        if gl_backend {
            cvars.set_with_force(
                "r_swapInterval",
                if swap_interval == 0.0 { "0" } else { "1" },
                true,
            );
        }
        self.display_applied = image_display_signature(cvars);
        self.display_window = window;
    }

    /// `save`: writes only with persistence enabled and a changed
    /// signature, marking saved *before* the write so a failing
    /// disk is reported once rather than on every frame. Returns
    /// whether the document was written.
    pub fn save(
        &mut self,
        store: &ConfigStore,
        cvars: &CvarRegistry,
        print: &mut dyn FnMut(String),
    ) -> bool {
        if !self.persistence_enabled {
            return false;
        }
        let values = image_archived_values(cvars);
        let selected = image_signature(&values);
        if selected == self.saved {
            return false;
        }
        self.saved = selected;
        self.saved_stable = image_stable_signature(&values);
        match store.dump_text(IMAGES_CFG_FILE, &render_images_cfg(cvars)) {
            Ok(()) => true,
            Err(error) => {
                print(format!("Could not save image settings: {error}\n"));
                false
            }
        }
    }

    /// `close`.
    pub fn close(
        &mut self,
        store: &ConfigStore,
        cvars: &CvarRegistry,
        print: &mut dyn FnMut(String),
    ) -> bool {
        self.save(store, cvars, print)
    }

    /// `refreshDisplay` save half (the host runs its `applyDisplay`
    /// first): a changed window size is written once it has stopped
    /// changing for 500 ms (`now_ms` is the host's frame clock);
    /// every other setting saves at once.
    pub fn refresh_display(
        &mut self,
        store: &ConfigStore,
        cvars: &CvarRegistry,
        now_ms: f64,
        print: &mut dyn FnMut(String),
    ) -> bool {
        let values = image_archived_values(cvars);
        let signature = image_signature(&values);
        if signature != self.display_observed {
            self.display_observed = signature.clone();
            self.display_changed_at = now_ms;
        }
        if signature == self.saved {
            return false;
        }
        if image_stable_signature(&values) != self.saved_stable
            || now_ms - self.display_changed_at >= 500.0
        {
            return self.save(store, cvars, print);
        }
        false
    }

    /// Whether the current selection is already the applied one
    /// (`refresh` early-out, per-assets tracking stays host-side).
    pub fn is_applied(&self, cvars: &CvarRegistry) -> bool {
        image_signature(&image_archived_values(cvars)) == self.applied
    }

    /// `refresh` commit tail: the selection becomes applied, its
    /// values become the rollback set, and the document saves.
    pub fn commit_applied(
        &mut self,
        store: &ConfigStore,
        cvars: &CvarRegistry,
        print: &mut dyn FnMut(String),
    ) -> bool {
        self.applied_values = image_archived_values(cvars);
        self.applied = image_signature(&self.applied_values);
        self.save(store, cvars, print)
    }

    /// `refresh` rejection rollback: force every applied value back.
    pub fn rollback_applied(&self, cvars: &mut CvarRegistry) {
        for (name, value) in &self.applied_values {
            cvars.set_with_force(name, value, true);
        }
    }
}

impl Default for ImageSettingsIo {
    fn default() -> Self {
        Self::new(false)
    }
}

/// ---------------------------------------------------------------------------
// Controller settings (`app/bootstrap/controller-settings.ts`).
//
// Disk IO and identity/path kernels are real; active gyro tuning and
// calibration stay in the input router.

/// Gyro profile path (`controllers/seat-<n>/<name>.json`).
pub fn controller_profile_path(
    seat_index: usize,
    guid: Option<&str>,
    serial: Option<&str>,
) -> String {
    let name = match (guid, serial) {
        (Some(guid), Some(serial)) if !serial.is_empty() => {
            format!("{guid}-{}", quake_foundation::sha256_hex(serial.as_bytes()))
        }
        _ => "seat".to_string(),
    };
    format!("controllers/seat-{}/{name}.json", seat_index + 1)
}

/// `GyroProfileIdentity` for a controller: a device identity needs a
/// guid and a non-empty serial, otherwise the seat.
pub fn resolve_gyro_identity(
    guid: Option<&str>,
    serial: Option<&str>,
) -> Result<GyroProfileIdentity, String> {
    match (guid, serial) {
        (Some(guid), Some(serial)) if !serial.is_empty() => Ok(GyroProfileIdentity::Device {
            guid: guid.to_string(),
            serial: serial.to_string(),
        }),
        _ => Ok(GyroProfileIdentity::Seat),
    }
}

/// Load a gyro profile, rejecting one that belongs to another
/// controller (`"Gyro settings belong to another controller"`).
pub fn load_gyro_profile(
    store: &ConfigStore,
    seat_index: usize,
    guid: Option<&str>,
    serial: Option<&str>,
) -> Result<Option<GyroProfile>, String> {
    let path = controller_profile_path(seat_index, guid, serial);
    let Some(profile) = store.load_gyro(&path) else {
        return Ok(None);
    };
    let expected = resolve_gyro_identity(guid, serial)?;
    let matches = match (&profile.identity, &expected) {
        (GyroProfileIdentity::Seat, GyroProfileIdentity::Seat) => true,
        (
            GyroProfileIdentity::Device {
                guid: sg,
                serial: ss,
            },
            GyroProfileIdentity::Device {
                guid: eg,
                serial: es,
            },
        ) => sg == eg && ss == es,
        _ => false,
    };
    if !matches {
        return Err("Gyro settings belong to another controller".to_string());
    }
    Ok(Some(profile))
}

/// Save a gyro profile for a seat.
pub fn save_gyro_profile(
    store: &ConfigStore,
    seat_index: usize,
    profile: &GyroProfile,
) -> std::io::Result<()> {
    let path = controller_profile_path(seat_index, None, None);
    store.save_gyro(&path, profile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;

    fn test_registry(dialect: CommandDialect) -> CvarRegistry {
        let owner = create_identity_owner("app-settings-io");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::LocalConsole,
            producer: None,
        };
        CvarRegistry::new(dialect, ctx)
    }

    fn temp_store(name: &str) -> ConfigStore {
        let root = std::env::temp_dir().join(format!(
            "quake-app-settings-io-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        ConfigStore::new(&root)
    }

    #[test]
    fn dialect_spellings() {
        assert_eq!(dialect_name(CommandDialect::Q3), "q3");
        assert_eq!(dialect_name(CommandDialect::Q1Netquake), "q1-netquake");
        assert_eq!(
            dialect_from_name("q2-rerelease"),
            Some(CommandDialect::Q2Rerelease)
        );
        assert_eq!(dialect_from_name("bogus"), None);
    }

    #[test]
    fn audio_load_save_round_trip() {
        let store = temp_store("audio");
        // Absent and damaged files read as nothing (silent).
        let mut warned: Vec<String> = Vec::new();
        assert!(load_audio_settings(&store, &mut |msg| warned.push(msg)).is_none());
        assert!(warned.is_empty());
        store.dump_text(AUDIO_SETTINGS_FILE, "not json").unwrap();
        assert!(load_audio_settings(&store, &mut |msg| warned.push(msg)).is_none());
        assert!(warned.is_empty());
        store
            .dump_text(
                AUDIO_SETTINGS_FILE,
                r#"{"version":1,"deviceName":null,"effectsVolume":2.0,"musicVolume":0.5}"#,
            )
            .unwrap();
        assert!(load_audio_settings(&store, &mut |msg| warned.push(msg)).is_none());
        assert!(warned
            .iter()
            .any(|w| w.starts_with("Ignoring audio.json: ")));
        // A valid document loads with music defaults and a valid track.
        store
            .dump_text(
                AUDIO_SETTINGS_FILE,
                r#"{"version":1,"musicShuffle":true,"menuTrack":"music/menu.ogg","deviceName":"spk","effectsVolume":0.5,"musicVolume":0.5}"#,
            )
            .unwrap();
        let loaded = load_audio_settings(&store, &mut |_| {}).unwrap();
        assert_eq!(loaded.music_shuffle, Some(true));
        assert_eq!(loaded.menu_track.as_deref(), Some("music/menu.ogg"));
        // Save merges stored music when no override is given.
        let saved = save_audio_settings(&store, None, None, 0.9, 0.1, None).unwrap();
        assert_eq!(saved.music_shuffle, Some(true));
        assert_eq!(saved.menu_track.as_deref(), Some("music/menu.ogg"));
        assert_eq!(saved.effects_volume, 0.9);
        // An invalid track (bad extension) rejects the save.
        let bad = MusicPreferences {
            music_shuffle: false,
            menu_track: "music/menu.mp3".to_string(),
        };
        assert!(save_audio_settings(&store, None, None, 0.5, 0.5, Some(&bad)).is_err());
        // Output format JSON parsing shares the core bounds.
        let format = parse_audio_output_format(
            &serde_json::json!({"sampleRate":48000,"channels":1,"sampleBits":8}),
        )
        .unwrap();
        assert_eq!(format.sample_rate, 48000);
        assert!(parse_audio_output_format(
            &serde_json::json!({"sampleRate":100,"channels":2,"sampleBits":16})
        )
        .is_err());
        let _ = std::fs::remove_dir_all(store.root());
    }

    #[test]
    fn view_handle_lifecycle() {
        let mut handle = ViewSettingsHandle::new();
        assert_eq!(handle.field_of_view(None), 90.0);
        assert!(handle.override_value(None).is_none());
        assert!(handle.set_field_of_view(59.0).is_err());
        handle.set_field_of_view(120.0).unwrap();
        assert_eq!(handle.field_of_view(None), 120.0);
        assert_eq!(handle.override_value(None), Some(120.0));
        // Adopt clears a pending selection onto a fresh registry.
        let mut registry = test_registry(CommandDialect::Q3);
        handle.adopt(&mut registry);
        assert_eq!(cvar_string(&registry, "fov"), "120");
        // Save/load through view.json.
        let store = temp_store("view");
        handle.set_field_of_view(75.0).unwrap();
        assert!(handle.save(&store).unwrap());
        let mut loaded = ViewSettingsHandle::new();
        let mut warned = Vec::new();
        loaded.load(&store, &mut |msg| warned.push(msg));
        assert!(warned.is_empty());
        assert_eq!(loaded.field_of_view(None), 75.0);
        // Non-explicit handles never write.
        let fresh = ViewSettingsHandle::new();
        assert!(!fresh.save(&store).unwrap());
        let _ = std::fs::remove_dir_all(store.root());
    }

    #[test]
    fn archive_and_input_device_store() {
        let store = temp_store("input");
        let device_store = input_device_store(store.root());
        assert_eq!(device_store.root(), store.root().join("console"));
        let mut registry = test_registry(CommandDialect::Q3);
        register_input_device_cvars(&mut registry);
        assert_eq!(
            read_input_device_choice(&registry, &input_device_bindings()[0]),
            "0"
        );
        save_input_device_settings(&device_store, &registry).unwrap();
        let entries = load_input_device_settings(&device_store);
        assert!(!entries.is_empty());
        assert!(entries
            .iter()
            .any(|entry| entry.name == "in_midi" && entry.value == "0"));
        // Archive paths and owners.
        assert_eq!(
            CvarArchiveOwner::input_devices().path(),
            "cvars/input/devices.json"
        );
        assert_eq!(
            CvarArchiveOwner::source("q3").path(),
            "cvars/source/q3.json"
        );
        // Selection signature changes when a selection cvar moves.
        let before = input_device_selection(&registry);
        registry.set("in_midi", "1");
        assert_ne!(input_device_selection(&registry), before);
        // Bindings cover the TS table.
        let bindings = input_device_bindings();
        assert_eq!(bindings.len(), 8);
        assert_eq!(bindings[7].cvar, "joy_threshold");
        assert_eq!(read_input_device_binding(&registry, &bindings[0]), 1.0);
        registry.set("joy_threshold", "0.25");
        assert!((read_input_device_binding(&registry, &bindings[7]) - 0.25).abs() < 1e-6);
        let _ = std::fs::remove_dir_all(store.root());
    }

    #[test]
    fn frontend_store_baseline_and_save() {
        let store = temp_store("frontend");
        let shared = temp_store("frontend-shared");
        let mut prefs = FrontendPreferencesStore::new();
        prefs.load_baseline(&store, Some(&shared));
        assert_eq!(prefs.vibration_baseline, (true, 1.0));
        // Audio baseline merges stored music/device over the edits.
        save_audio_settings(&store, Some("spk"), None, 0.4, 0.3, None).unwrap();
        prefs.values.effects_volume = Some(0.9);
        let music = MusicPreferences {
            music_shuffle: true,
            menu_track: "9".to_string(),
        };
        assert!(prefs
            .save_audio_baseline(&store, None, None, Some(&music))
            .unwrap());
        let loaded = load_audio_settings(&store, &mut |_| {}).unwrap();
        assert_eq!(loaded.effects_volume, 0.9);
        assert_eq!(loaded.menu_track.as_deref(), Some("9"));
        assert_eq!(loaded.device_name.as_deref(), Some("spk"));
        // No edits, no write.
        prefs.values.effects_volume = None;
        assert!(!prefs.save_audio_baseline(&store, None, None, None).unwrap());
        // Effective tuning carries the overlay; global save round-trips.
        prefs.values.sensitivity = Some(2.5);
        let tuning = prefs.effective_tuning();
        assert_eq!(tuning.mouse.sensitivity, 2.5);
        prefs.save_global(&shared).unwrap();
        let global = shared.load_global_tuning(GLOBAL_TUNING_FILE).unwrap();
        assert_eq!(global.mouse.sensitivity, 2.5);
        let effective = prefs.effective_values();
        assert_eq!(effective.sensitivity, Some(2.5));
        assert_eq!(effective.effects_volume, Some(0.9));
        let _ = std::fs::remove_dir_all(store.root());
        let _ = std::fs::remove_dir_all(shared.root());
    }

    #[test]
    fn native_layers_and_local_forms() {
        use quake_core::setting_declarations::LayerFormat;
        assert_eq!(native_layer_format("q3", "classic"), LayerFormat::Quake3);
        assert_eq!(
            native_layer_format("q1", "rerelease"),
            LayerFormat::KexQuake
        );
        assert_eq!(
            native_layer_format("q2", "rerelease"),
            LayerFormat::KexQuake2
        );
        assert_eq!(native_layer_format("q1", "classic"), LayerFormat::Quake);
        assert_eq!(mixed_game_layer_key("q1/id1"), "mixed/q1/id1");
        let mut layers = game_layers_for(
            std::path::Path::new("/tmp/layers"),
            "q3",
            "classic",
            "q3/base3",
        );
        let set = quake_core::command_buffer::LocalForm {
            command: "set".to_string(),
            args: vec!["volume".to_string()],
            source: String::new(),
        };
        note_local_form(&mut layers, &set);
        let bind = quake_core::command_buffer::LocalForm {
            command: "bind".to_string(),
            args: vec!["x".to_string(), "+moveup".to_string()],
            source: String::new(),
        };
        note_local_form(&mut layers, &bind);
        // Both notes are observable only through absorption routing;
        // the setters themselves must not panic on missing args.
        let empty = quake_core::command_buffer::LocalForm {
            command: "bind".to_string(),
            args: Vec::new(),
            source: String::new(),
        };
        note_local_form(&mut layers, &empty);
    }

    #[test]
    fn image_settings_cfg_round_trip() {
        let mut registry = test_registry(CommandDialect::Q3);
        register_image_settings(&mut registry, 1.0);
        assert!(valid_r_smp("1") && !valid_r_smp("2"));
        assert!(valid_gamma(1.3) && !valid_gamma(4.0));
        assert!(valid_window_size(1280.0, 720.0) && !valid_window_size(0.0, 720.0));
        assert!(valid_debug_line_width(2.0) && !valid_debug_line_width(0.0));
        assert!(is_image_setting("r_override_textures"));
        assert!(!is_image_setting("volume"));
        assert!(!is_image_setting("in_midi"));
        let policy = model_policy(&registry).unwrap();
        assert_eq!(policy.distance, ModelDistance::Source);
        registry.set("r_model_distance", "4096");
        assert_eq!(
            model_policy(&registry).unwrap().distance,
            ModelDistance::Value(4096.0)
        );
        registry.set("r_model_distance", "bogus");
        assert!(model_policy(&registry).is_err());
        // Render + reload round-trips through the store.
        registry.set("r_override_textures", "2");
        let store = temp_store("images");
        save_images_cfg(&store, &registry).unwrap();
        let text = store.load_text(IMAGES_CFG_FILE).unwrap();
        assert!(text.starts_with("// Generated by quake-typescript\n"));
        let mut fresh = test_registry(CommandDialect::Q3);
        register_image_settings(&mut fresh, 1.0);
        let applied = load_images_cfg(&store, &mut fresh);
        assert!(applied > 0);
        assert_eq!(cvar_string(&fresh, "r_override_textures"), "2");
        assert_eq!(render_images_cfg(&fresh), text);
        // Signatures exclude display size in the stable form.
        let values = image_archived_values(&fresh);
        assert_ne!(image_signature(&values), image_stable_signature(&values));
        let _ = std::fs::remove_dir_all(store.root());
    }

    #[test]
    fn gyro_profile_paths_and_identity() {
        assert_eq!(
            controller_profile_path(0, Some("abc"), Some("abc")),
            "controllers/seat-1/abc-ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad.json"
        );
        assert_eq!(
            controller_profile_path(1, None, None),
            "controllers/seat-2/seat.json"
        );
        assert_eq!(
            controller_profile_path(0, Some("abc"), Some("")),
            "controllers/seat-1/seat.json"
        );
        assert!(resolve_gyro_identity(Some("g"), Some("s")).is_ok());
        // Profile round-trip rejects a foreign controller.
        let store = temp_store("gyro");
        let profile = GyroProfile {
            identity: GyroProfileIdentity::Device {
                guid: "a".repeat(32),
                serial: "s1".to_string(),
            },
            tuning: quake_core::gamepad::DEFAULT_GAMEPAD_TUNING.gyro,
        };
        let path = controller_profile_path(0, Some(&"a".repeat(32)), Some("s1"));
        store.save_gyro(&path, &profile).unwrap();
        let loaded = load_gyro_profile(&store, 0, Some(&"a".repeat(32)), Some("s1"))
            .unwrap()
            .unwrap();
        assert_eq!(loaded, profile);
        // TS path is guid+sha(serial): different serial looks at a different file
        assert_eq!(load_gyro_profile(&store, 0, Some(&"a".repeat(32)), Some("other")).unwrap(), None);
        // Identity mismatch at the same path does error
        let other_path = controller_profile_path(0, Some(&"a".repeat(32)), Some("other"));
        store.save_gyro(&other_path, &profile).unwrap();
        assert!(load_gyro_profile(&store, 0, Some(&"a".repeat(32)), Some("other")).is_err());
        let known = load_gyro_profile(&store, 0, Some(&"a".repeat(32)), Some("s1"));
        assert!(known.is_ok());
        let _ = std::fs::remove_dir_all(store.root());
    }
}
