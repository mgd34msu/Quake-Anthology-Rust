// NEEDS-LIB-REGISTRATION: pub mod app_frontend_preferences; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Frontend preference live session and seat profile.
//!
//! Live ports of `src/app/bootstrap/frontend-preferences.ts`
//! (`FrontendPreferences` including the `bindings()` read sides and
//! the bound `saveAudioBaseline`, `applyFrontendPreferences`,
//! `readFrontendPreferences`, `applyFrontendInput`, `readFrontendInput`,
//! `frontendSeatSettings`, `changedFrontendPreferences`)
//! and `src/app/bootstrap/seat-profile.ts` (`globalTuningStore`,
//! `loadSeatProfile`, `saveSharedTuning`) over the existing
//! `frontend_preferences` kernels and the `app_settings_io`
//! persistence half (`FrontendPreferencesStore`).
//!
//! The TS `onChange` timer (100 ms coalescing) is a virtual-clock
//! `poll` here so dispatch is deterministic and testable; the host
//! fires its persist callback when `poll` returns `true`.

use quake_contracts::common::CommandDialect;
use quake_core::mouse::{
    frontend_mouse_tuning, MouseTuning as CoreMouseTuning, MouseTuningOverrides,
};
use quake_core::seat_settings::{GlobalInputTuning, SeatSettings as CoreSeatSettings};
use quake_core::settings_store::{AudioOutputFormat, ConfigStore};
use quake_core::user_command::default_view_input_tuning;

use crate::app_settings_io::{FrontendPreferencesStore, GLOBAL_TUNING_FILE};
use crate::frontend_preferences::FrontendPreferences;
use crate::music_settings::MusicPreferences;
use crate::ui_controller::{
    audio_specs, controller_vibration_specs, mouse_motion_specs, primary_input_specs, SettingSpec,
};

/// `setTimeout(..., 100)` coalescing window in `FrontendPreferences`.
pub const CHANGE_COALESCE_MS: f64 = 100.0;

/// Binding groups returned by `FrontendPreferences.bindings()`.
/// The mouse-motion group is gated to Q1 dialects, like
/// `bindMouseMotionSettings(..., q1)` in TS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingGroup {
    ControllerVibration,
    Audio,
    PrimaryInput,
    MouseMotion,
}

/// `ControllerVibrationSettings` read side of `bindControllerVibration`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControllerVibrationValues {
    pub controller_vibration: bool,
    pub controller_vibration_strength: f64,
}

/// `PrimaryInputSettings` read side of `bindPrimaryInputSettings`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrimaryInputValues {
    pub sensitivity: f64,
    pub pitch: f64,
    pub yaw: f64,
    pub invert_mouse: bool,
    pub always_run: bool,
}

/// `MouseMotionSettings` read side of `bindMouseMotionSettings`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouseMotionValues {
    pub acceleration: f64,
    pub look_spring: bool,
    pub look_strafe: bool,
    pub filter: bool,
    pub free_look: bool,
}

/// Bound audio-output owner (`AudioOutputSettings` in TS): read at
/// save time as `(selected(), format?.read())`.
pub type AudioOutputRead = Box<dyn Fn() -> (Option<String>, Option<AudioOutputFormat>)>;

/// Bound music-settings owner (`() => MusicPreferences` in TS): read
/// at save time.
pub type MusicSettingsRead = Box<dyn Fn() -> MusicPreferences>;

/// Live frontend-preference session: overrides plus baselines over
/// [`FrontendPreferencesStore`], with coalesced change dispatch.
pub struct FrontendPreferencesSession {
    store: FrontendPreferencesStore,
    dialect: CommandDialect,
    changed_at: Option<f64>,
    pending: bool,
    audio_output: Option<AudioOutputRead>,
    music_settings: Option<MusicSettingsRead>,
}

impl FrontendPreferencesSession {
    pub fn new(dialect: CommandDialect) -> Self {
        Self {
            store: FrontendPreferencesStore::new(),
            dialect,
            changed_at: None,
            pending: false,
            audio_output: None,
            music_settings: None,
        }
    }

    pub fn dialect(&self) -> CommandDialect {
        self.dialect
    }

    pub fn set_dialect(&mut self, dialect: CommandDialect) {
        self.dialect = dialect;
    }

    /// Binding groups active for the current dialect.
    pub fn binding_groups(&self) -> Vec<BindingGroup> {
        let mut groups = vec![
            BindingGroup::ControllerVibration,
            BindingGroup::Audio,
            BindingGroup::PrimaryInput,
        ];
        if self.dialect == CommandDialect::Q1Netquake
            || self.dialect == CommandDialect::Q1Quakeworld
        {
            groups.push(BindingGroup::MouseMotion);
        }
        groups
    }

    /// Setting specs behind `bindings()` (the `bind*` kernels in
    /// `ui_controller`), filtered by the same dialect gate.
    pub fn binding_specs(&self) -> Vec<SettingSpec> {
        let mut specs = controller_vibration_specs();
        specs.extend(audio_specs());
        specs.extend(primary_input_specs());
        if self.dialect == CommandDialect::Q1Netquake
            || self.dialect == CommandDialect::Q1Quakeworld
        {
            specs.extend(mouse_motion_specs());
        }
        specs
    }

    /// `bindings(output, musicSettings)` in TS: store the audio-output
    /// and music owners for `saveAudioBaseline` (`None` clears a bound
    /// owner, like passing `undefined`), then return the binding specs.
    pub fn bindings(
        &mut self,
        output: Option<AudioOutputRead>,
        music_settings: Option<MusicSettingsRead>,
    ) -> Vec<SettingSpec> {
        self.audio_output = output;
        self.music_settings = music_settings;
        self.binding_specs()
    }

    /// `bindControllerVibration` `read` in `bindings()`: stored
    /// overrides over the vibration baseline.
    pub fn controller_vibration_values(&self) -> ControllerVibrationValues {
        ControllerVibrationValues {
            controller_vibration: self
                .store
                .values
                .controller_vibration
                .unwrap_or(self.store.vibration_baseline.0),
            controller_vibration_strength: self
                .store
                .values
                .controller_vibration_strength
                .unwrap_or(self.store.vibration_baseline.1),
        }
    }

    /// `bindPrimaryInputSettings` `read` in `bindings()`: stored
    /// overrides over the mouse baseline; `alwaysRun` additionally
    /// falls back to the dialect's `defaultViewInputTuning`.
    pub fn primary_input_values(&self) -> PrimaryInputValues {
        let values = &self.store.values;
        let mouse = self.store.mouse_baseline;
        PrimaryInputValues {
            sensitivity: values.sensitivity.unwrap_or(mouse.sensitivity),
            pitch: values.pitch.unwrap_or(mouse.pitch),
            yaw: values.yaw.unwrap_or(mouse.yaw),
            invert_mouse: values.invert_mouse.unwrap_or(mouse.invert_pitch),
            always_run: values
                .always_run
                .or(self.store.always_run_baseline)
                .unwrap_or_else(|| default_view_input_tuning(self.dialect).always_run),
        }
    }

    /// `bindMouseMotionSettings` `read` in `bindings()`: stored
    /// overrides over the mouse baseline.
    pub fn mouse_motion_values(&self) -> MouseMotionValues {
        let values = &self.store.values;
        let mouse = self.store.mouse_baseline;
        MouseMotionValues {
            acceleration: values.acceleration.unwrap_or(mouse.acceleration),
            look_spring: values.look_spring.unwrap_or(mouse.look_spring),
            look_strafe: values.look_strafe.unwrap_or(mouse.look_strafe),
            filter: values.filter.unwrap_or(mouse.filter),
            free_look: values.free_look.unwrap_or(mouse.free_look),
        }
    }

    /// `write` in TS (bindings): merge the patch into the overrides and
    /// schedule the coalesced `onChange`. `None` patch fields leave the
    /// stored override alone, matching `{ ...values, ...patch }`.
    pub fn write(&mut self, patch: &FrontendPreferences, now_ms: f64) {
        let values = &mut self.store.values;
        if patch.effects_volume.is_some() {
            values.effects_volume = patch.effects_volume;
        }
        if patch.music_volume.is_some() {
            values.music_volume = patch.music_volume;
        }
        if patch.controller_vibration.is_some() {
            values.controller_vibration = patch.controller_vibration;
        }
        if patch.controller_vibration_strength.is_some() {
            values.controller_vibration_strength = patch.controller_vibration_strength;
        }
        if patch.sensitivity.is_some() {
            values.sensitivity = patch.sensitivity;
        }
        if patch.pitch.is_some() {
            values.pitch = patch.pitch;
        }
        if patch.yaw.is_some() {
            values.yaw = patch.yaw;
        }
        if patch.acceleration.is_some() {
            values.acceleration = patch.acceleration;
        }
        if patch.filter.is_some() {
            values.filter = patch.filter;
        }
        if patch.look_spring.is_some() {
            values.look_spring = patch.look_spring;
        }
        if patch.look_strafe.is_some() {
            values.look_strafe = patch.look_strafe;
        }
        if patch.free_look.is_some() {
            values.free_look = patch.free_look;
        }
        if patch.invert_mouse.is_some() {
            values.invert_mouse = patch.invert_mouse;
        }
        if patch.always_run.is_some() {
            values.always_run = patch.always_run;
        }
        if self.changed_at.is_none() {
            self.changed_at = Some(now_ms);
        }
        self.pending = true;
    }

    /// The coalesced `onChange` tick: `true` once 100 ms have passed
    /// since the first queued change (TS `setTimeout` flush).
    pub fn poll(&mut self, now_ms: f64) -> bool {
        if !self.pending {
            return false;
        }
        let Some(changed_at) = self.changed_at else {
            return false;
        };
        if now_ms - changed_at < CHANGE_COALESCE_MS {
            return false;
        }
        self.pending = false;
        self.changed_at = None;
        true
    }

    /// Fire a pending change immediately (the `onChange` callback).
    pub fn flush_change(&mut self) -> bool {
        if !self.pending {
            return false;
        }
        self.pending = false;
        self.changed_at = None;
        true
    }

    pub fn change_pending(&self) -> bool {
        self.pending
    }

    /// `effectiveValues` in TS (delegates to the store kernels).
    pub fn effective_values(&self) -> FrontendPreferences {
        self.store.effective_values()
    }

    /// `effectiveTuning` in TS.
    pub fn effective_tuning(&self) -> GlobalInputTuning {
        self.store.effective_tuning()
    }

    /// `audioValues` in TS.
    pub fn audio_values(&self) -> (f64, f64) {
        self.store.audio_values()
    }

    /// `loadBaseline` in TS (sync): audio + seat + shared documents.
    pub fn load_baseline(&mut self, settings: &ConfigStore, shared: Option<&ConfigStore>) {
        self.store.load_baseline(settings, shared);
    }

    /// `saveGlobal` in TS.
    pub fn save_global(&mut self, shared: &ConfigStore) -> std::io::Result<()> {
        self.store.save_global(shared)
    }

    /// `saveAudioBaseline` in TS. Wraps the store kernel with the
    /// device/format/music owners as plain values.
    pub fn save_audio_baseline(
        &mut self,
        settings: &ConfigStore,
        device: Option<Option<String>>,
        format: Option<quake_core::settings_store::AudioOutputFormat>,
        music: Option<&crate::music_settings::MusicPreferences>,
    ) -> std::io::Result<bool> {
        self.store
            .save_audio_baseline(settings, device, format, music)
    }

    /// `saveAudioBaseline(settings)` in TS: the device/format/music
    /// owners bound by `bindings()` are read at save time; when no
    /// owner is bound the stored document's values carry over.
    pub fn save_audio_baseline_bound(&mut self, settings: &ConfigStore) -> std::io::Result<bool> {
        let (device, format) = match &self.audio_output {
            Some(read) => {
                let (selected, format) = read();
                (Some(selected), format)
            }
            None => (None, None),
        };
        let music = self.music_settings.as_ref().map(|read| read());
        self.save_audio_baseline(settings, device, format, music.as_ref())
    }

    pub fn store(&self) -> &FrontendPreferencesStore {
        &self.store
    }

    pub fn store_mut(&mut self) -> &mut FrontendPreferencesStore {
        &mut self.store
    }
}

/// Audio owner seam (`ApplicationAudio` in TS).
pub trait FrontendAudioHost {
    fn effects_volume(&self) -> f64;
    fn music_volume(&self) -> f64;
    fn set_effects_volume(&mut self, value: f64);
    fn set_music_volume(&mut self, value: f64);
}

/// Frontend-seat input seam (`ApplicationInput`/`LocalInput` in TS).
/// Only the first local seat receives frontend values.
pub trait FrontendInputHost {
    fn has_local(&self) -> bool;
    fn read_input(&self) -> FrontendPreferences;
    fn apply_overrides(&mut self, values: &FrontendPreferences);
}

/// `applyFrontendPreferences` in TS: volumes go to the audio engine and
/// the frontend seat's input profile; other seats keep their profiles.
pub fn apply_frontend_preferences(
    values: &FrontendPreferences,
    audio: &mut dyn FrontendAudioHost,
    input: &mut dyn FrontendInputHost,
) {
    if let Some(volume) = values.effects_volume {
        audio.set_effects_volume(volume);
    }
    if let Some(volume) = values.music_volume {
        audio.set_music_volume(volume);
    }
    if input.has_local() {
        input.apply_overrides(values);
    }
}

/// `readFrontendPreferences` in TS: `null` when there is no local seat.
pub fn read_frontend_preferences(
    audio: &dyn FrontendAudioHost,
    input: &dyn FrontendInputHost,
) -> Option<FrontendPreferences> {
    if !input.has_local() {
        return None;
    }
    let mut values = input.read_input();
    values.effects_volume = Some(audio.effects_volume());
    values.music_volume = Some(audio.music_volume());
    Some(values)
}

/// `readFrontendInput` over a concrete tuning triple.
pub fn read_frontend_input_from(
    mouse: CoreMouseTuning,
    vibration: bool,
    vibration_strength: f64,
    always_run: Option<bool>,
) -> FrontendPreferences {
    FrontendPreferences {
        effects_volume: None,
        music_volume: None,
        controller_vibration: Some(vibration),
        controller_vibration_strength: Some(vibration_strength),
        sensitivity: Some(mouse.sensitivity),
        pitch: Some(mouse.pitch),
        yaw: Some(mouse.yaw),
        acceleration: Some(mouse.acceleration),
        filter: Some(mouse.filter),
        look_spring: Some(mouse.look_spring),
        look_strafe: Some(mouse.look_strafe),
        free_look: Some(mouse.free_look),
        invert_mouse: Some(mouse.invert_pitch),
        always_run,
    }
}

/// Mouse fields of `frontendMouseTuning(values, mouse)` in TS.
fn mouse_overrides(values: &FrontendPreferences) -> MouseTuningOverrides {
    MouseTuningOverrides {
        sensitivity: values.sensitivity,
        pitch: values.pitch,
        yaw: values.yaw,
        acceleration: values.acceleration,
        filter: values.filter,
        look_spring: values.look_spring,
        look_strafe: values.look_strafe,
        free_look: values.free_look,
        invert_mouse: values.invert_mouse,
    }
}

/// `applyFrontendInput` over a concrete tuning triple: overrides are
/// layered over the incoming tuning and `alwaysRun` is replaced.
pub fn apply_frontend_input_to(
    values: &FrontendPreferences,
    mouse: CoreMouseTuning,
    always_run: Option<bool>,
    vibration: bool,
    vibration_strength: f64,
) -> (CoreMouseTuning, Option<bool>, bool, f64) {
    let tuning = frontend_mouse_tuning(mouse, &mouse_overrides(values));
    let always_run = values.always_run.or(always_run);
    let vibration = values.controller_vibration.unwrap_or(vibration);
    let vibration_strength = values
        .controller_vibration_strength
        .unwrap_or(vibration_strength);
    (tuning, always_run, vibration, vibration_strength)
}

/// `frontendSeatSettings` in TS: the saved seat with the frontend
/// mouse tuning laid over it; `alwaysRun`, `rumble`, and
/// `rumbleStrength` are replaced only when defined, and every other
/// saved field (bindings, gamepad, history, controller) is kept.
pub fn frontend_seat_settings(
    values: &FrontendPreferences,
    saved: &CoreSeatSettings,
) -> CoreSeatSettings {
    let mut seat = saved.clone();
    seat.mouse = frontend_mouse_tuning(saved.mouse, &mouse_overrides(values));
    if values.always_run.is_some() {
        seat.always_run = values.always_run;
    }
    if let Some(rumble) = values.controller_vibration {
        seat.rumble = rumble;
    }
    if values.controller_vibration_strength.is_some() {
        seat.rumble_strength = values.controller_vibration_strength;
    }
    seat
}

/// JS `Object.is` over numbers: `NaN` equals `NaN`, `-0` differs
/// from `0`.
fn object_is(a: f64, b: f64) -> bool {
    if a.is_nan() && b.is_nan() {
        return true;
    }
    a == b && (a != 0.0 || a.is_sign_positive() == b.is_sign_positive())
}

/// `Object.is(after, before)` negated, for `pitch`/`yaw` in
/// `changedFrontendPreferences`.
fn object_changed(before: Option<f64>, after: Option<f64>) -> bool {
    match (before, after) {
        (Some(before), Some(after)) => !object_is(before, after),
        _ => before != after,
    }
}

/// `changedFrontendPreferences` in TS: `selected` with every field
/// that moved `before`→`after` replaced by its `after` value.
/// `pitch`/`yaw` compare with `Object.is`; a changed `lookSpring`/
/// `lookStrafe` is coerced with `=== true`.
pub fn changed_frontend_preferences(
    before: &FrontendPreferences,
    after: &FrontendPreferences,
    selected: &FrontendPreferences,
) -> FrontendPreferences {
    let mut changed = selected.clone();
    if after.controller_vibration_strength != before.controller_vibration_strength {
        changed.controller_vibration_strength = after.controller_vibration_strength;
    }
    if after.controller_vibration != before.controller_vibration {
        changed.controller_vibration = after.controller_vibration;
    }
    if after.effects_volume != before.effects_volume {
        changed.effects_volume = after.effects_volume;
    }
    if after.music_volume != before.music_volume {
        changed.music_volume = after.music_volume;
    }
    if after.sensitivity != before.sensitivity {
        changed.sensitivity = after.sensitivity;
    }
    if object_changed(before.pitch, after.pitch) {
        changed.pitch = after.pitch;
    }
    if object_changed(before.yaw, after.yaw) {
        changed.yaw = after.yaw;
    }
    if after.acceleration != before.acceleration {
        changed.acceleration = after.acceleration;
    }
    if after.filter != before.filter {
        changed.filter = after.filter;
    }
    if after.look_spring != before.look_spring {
        changed.look_spring = Some(after.look_spring == Some(true));
    }
    if after.look_strafe != before.look_strafe {
        changed.look_strafe = Some(after.look_strafe == Some(true));
    }
    if after.free_look != before.free_look {
        changed.free_look = after.free_look;
    }
    if after.invert_mouse != before.invert_mouse {
        changed.invert_mouse = after.invert_mouse;
    }
    if after.always_run != before.always_run {
        changed.always_run = after.always_run;
    }
    changed
}

// ---------------------------------------------------------------------------
// seat-profile.ts: global tuning store and seat profiles
// ---------------------------------------------------------------------------

/// `globalTuningStore` in TS: the settings store under the user-data
/// `settings` directory.
pub fn global_tuning_store(home: &str, user_content_root: Option<&str>) -> ConfigStore {
    let directory =
        quake_content::user_data::user_data_directory("settings", home, user_content_root);
    ConfigStore::new(directory)
}

/// `loadSeatProfile` in TS: the seat's saved profile with the shared
/// global tuning laid over it for the frontend seat (index 0 only).
pub fn load_seat_profile(
    settings: &ConfigStore,
    home: &str,
    user_content_root: Option<&str>,
    index: usize,
) -> Option<CoreSeatSettings> {
    let saved = settings.load_seat(&format!("input/seat-{}.json", index + 1))?;
    if index != 0 {
        return Some(saved);
    }
    let global =
        global_tuning_store(home, user_content_root).load_global_tuning(GLOBAL_TUNING_FILE);
    let Some(global) = global else {
        return Some(saved);
    };
    let mut overlaid = saved.clone();
    overlaid.mouse = global.mouse;
    overlaid.rumble = global.rumble;
    if global.rumble_strength.is_some() {
        overlaid.rumble_strength = global.rumble_strength;
    }
    if global.always_run.is_some() {
        overlaid.always_run = global.always_run;
    }
    Some(overlaid)
}

/// `saveSharedTuning` in TS: the seat's tuning as the global document.
pub fn save_shared_tuning(
    home: &str,
    user_content_root: Option<&str>,
    seat: &CoreSeatSettings,
) -> std::io::Result<()> {
    let tuning = GlobalInputTuning {
        mouse: seat.mouse,
        always_run: seat.always_run,
        rumble: seat.rumble,
        rumble_strength: seat.rumble_strength,
    };
    global_tuning_store(home, user_content_root).save_global_tuning(GLOBAL_TUNING_FILE, &tuning)
}

/// The seat file name for a seat index (`input/seat-N.json`).
pub fn seat_file_name(index: usize) -> String {
    format!("input/seat-{}.json", index + 1)
}

#[cfg(test)]
mod tests_frontend {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_store(tag: &str) -> (ConfigStore, String) {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "qa-frontend-{}-{}-{}.dir",
            std::process::id(),
            tag,
            id
        ));
        (
            ConfigStore::new(dir.to_string_lossy().to_string()),
            dir.to_string_lossy().to_string(),
        )
    }

    fn patch(sensitivity: f64, pitch: f64) -> FrontendPreferences {
        FrontendPreferences {
            sensitivity: Some(sensitivity),
            pitch: Some(pitch),
            ..FrontendPreferences::default()
        }
    }

    #[test]
    fn write_merges_and_coalesces() {
        let mut session = FrontendPreferencesSession::new(CommandDialect::Q1Netquake);
        session.write(&patch(2.5, 0.5), 0.0);
        assert!(session.change_pending());
        assert!(!session.poll(50.0));
        assert!(session.poll(100.0));
        assert!(!session.change_pending());
        session.write(&patch(3.5, 0.75), 100.0);
        assert_eq!(session.effective_values().sensitivity, Some(3.5));
        assert_eq!(session.effective_values().pitch, Some(0.75));
        assert!(session.flush_change());
    }

    #[test]
    fn dialect_gates_motion_bindings() {
        let q1 = FrontendPreferencesSession::new(CommandDialect::Q1Netquake);
        let q2 = FrontendPreferencesSession::new(CommandDialect::Q2Classic);
        assert!(q1.binding_groups().contains(&BindingGroup::MouseMotion));
        assert!(!q2.binding_groups().contains(&BindingGroup::MouseMotion));
        assert!(q1.binding_specs().len() > q2.binding_specs().len());
    }

    #[test]
    fn apply_read_round_trip() {
        struct Audio {
            effects: f64,
            music: f64,
        }
        impl FrontendAudioHost for Audio {
            fn effects_volume(&self) -> f64 {
                self.effects
            }
            fn music_volume(&self) -> f64 {
                self.music
            }
            fn set_effects_volume(&mut self, value: f64) {
                self.effects = value;
            }
            fn set_music_volume(&mut self, value: f64) {
                self.music = value;
            }
        }
        struct Input {
            mouse: CoreMouseTuning,
            vibration: bool,
        }
        impl FrontendInputHost for Input {
            fn has_local(&self) -> bool {
                true
            }
            fn read_input(&self) -> FrontendPreferences {
                read_frontend_input_from(self.mouse, self.vibration, 1.0, Some(true))
            }
            fn apply_overrides(&mut self, values: &FrontendPreferences) {
                let (mouse, _, vibration, _) =
                    apply_frontend_input_to(values, self.mouse, Some(true), self.vibration, 1.0);
                self.mouse = mouse;
                self.vibration = vibration;
            }
        }
        let mut audio = Audio {
            effects: 0.7,
            music: 0.25,
        };
        let mut input = Input {
            mouse: quake_core::mouse::DEFAULT_MOUSE_TUNING,
            vibration: true,
        };
        apply_frontend_preferences(&patch(2.5, 0.5), &mut audio, &mut input);
        assert_eq!(audio.effects, 0.7);
        let read = read_frontend_preferences(&audio, &input).unwrap();
        assert_eq!(read.sensitivity, Some(2.5));
        assert_eq!(read.pitch, Some(0.5));
        assert_eq!(read.controller_vibration, Some(true));
        assert_eq!(read.effects_volume, Some(0.7));
    }

    #[test]
    fn seat_profile_global_overlay() {
        let (store, dir) = temp_store("seat");
        let defaults = CoreSeatSettings {
            bindings: Vec::new(),
            gamepad: quake_core::gamepad::DEFAULT_GAMEPAD_TUNING,
            mouse: quake_core::mouse::DEFAULT_MOUSE_TUNING,
            always_run: None,
            history: Vec::new(),
            rumble: true,
            rumble_strength: None,
            controller: quake_core::seat_settings::ControllerSelection::Automatic,
        };
        store.save_seat("input/seat-1.json", &defaults).unwrap();
        let shared = global_tuning_store(&dir, None);
        let mut overlaid = defaults.clone();
        overlaid.mouse.sensitivity = 9.0;
        overlaid.rumble = false;
        shared
            .save_global_tuning(
                GLOBAL_TUNING_FILE,
                &GlobalInputTuning {
                    mouse: overlaid.mouse,
                    always_run: None,
                    rumble: false,
                    rumble_strength: None,
                },
            )
            .unwrap();
        let loaded = load_seat_profile(&store, &dir, None, 0).unwrap();
        assert_eq!(loaded.mouse.sensitivity, 9.0);
        assert!(!loaded.rumble);
        let second = load_seat_profile(&store, &dir, None, 1);
        assert!(second.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
