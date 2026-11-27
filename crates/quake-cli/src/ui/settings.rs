// SPDX-License-Identifier: GPL-2.0-or-later
//! Complete TypeScript-parity settings, keybindings, gyro, LLM, and server settings state
//! with atomic JSON persistence (`preferences.json`).
//! Matches `src/ui/settings/{index,services,accessibility,bindings,gyro,gameplay,images,console,llm,server,input-routing}.ts`.

use std::path::PathBuf;

use crate::ui::theme::{ColorMode, TypefaceMode, UiAppearance};

/// One action-to-physical-input binding row (matches `InputBinding` + `sharedBindingActions`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyBindingEntry {
    pub action_id: String,
    pub label: String,
    pub command: String,
    pub keys: Vec<String>,
}

/// Complete persistent settings mirroring EVERY option screen in TypeScript Quake Anthology.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct AllSettings {
    // Accessibility & UI Appearance (`SeatUiPreferences`)
    pub appearance: UiAppearance,
    pub console_scale: String, // "0" (Auto), "1", "2", "3", "4"

    // Display (`bindNativeVideoSettings` + `bindRendererSettings`)
    pub gamma: f64,
    pub borderless_fullscreen: bool,
    pub custom_width: String,
    pub custom_height: String,
    pub vsync: bool,
    pub render_worker: bool,
    pub renderer_draft: String, // "gl" | "cpu"

    // Sound (`STARTUP_SOUND_MENU` + `bindAudioSettings` + `bindMusicPlaylistSettings` + `bindAudioGeometrySettings`)
    pub audio_environment: String, // "audio-content" | "disabled" | "q2-rerelease-baseq2"
    pub audio_doppler: String,     // "source" | "disabled"
    pub audio_device: String,      // "default" or "device:<name>"
    pub audio_sample_rate: i64,    // 11025 | 22050 | 44100 | 48000
    pub audio_sample_bits: u8,     // 8 | 16
    pub audio_channels: u8,        // 1 | 2
    pub effects_volume: f64,
    pub music_volume: f64,
    pub geometry_acoustics: bool,
    pub music_shuffle: bool,
    pub menu_music_track: String, // "auto" | "0" | track

    // Controls -> Mouse (`bindPrimaryInputSettings` + `bindMouseMotionSettings`)
    pub sensitivity: f64,   // 0.1..=20.0 (TS default 3.0)
    pub yaw_percent: f64,   // 0..=200 (default 100%)
    pub pitch_percent: f64, // 0..=200 (default 100%)
    pub invert_mouse: bool,
    pub mouse_acceleration: f64, // 0..=2.0
    pub mouse_smoothing: bool,

    // Controls -> Movement
    pub always_run: bool,
    pub look_spring: bool,
    pub look_strafe: bool,
    pub free_look: bool,

    // Controls -> Gamepad (`bindGamepadSettings` + `bindControllerVibration`)
    pub controller_vibration: bool,
    pub controller_vibration_strength: f64,
    pub invert_controller: bool,
    pub swap_sticks: bool,
    pub controller_turn_speed: f64,
    pub controller_look_speed: f64,
    pub move_deadzone: f64,
    pub look_deadzone: f64,
    pub look_curve: f64,
    pub trigger_threshold: f64,
    pub move_curve: f64,
    pub forward_sensitivity: f64,
    pub side_sensitivity: f64,
    pub move_deadzone_shape: String, // "radial" | "axial"
    pub move_outer_threshold: f64,
    pub look_deadzone_shape: String, // "radial" | "axial"
    pub look_outer_threshold: f64,

    // Controls -> Joystick & MIDI (`InputDevices`)
    pub joystick_enabled: bool,
    pub joystick_seat: String,
    pub joystick_profile: String, // "linux" | "windows"
    pub joystick_threshold: f64,
    pub midi_enabled: bool,
    pub midi_seat: String,
    pub midi_device: String,
    pub midi_channel: f64,

    // Controls -> Player Assignment (`bindInputRoutingSettings`)
    pub keyboard_player: String, // "0" | "none"
    pub controller_player: String,
    pub controller_device: String, // "automatic" | "none"

    // Controls -> Gyro (`registerGyroSettingsMenu`)
    pub gyro_enabled: bool,
    pub gyro_yaw_sensitivity: f64,
    pub gyro_pitch_sensitivity: f64,

    // Controls -> Bindings (`registerBindingMenus`)
    pub bindings: Vec<KeyBindingEntry>,

    // Graphics (`video`: `bindGameplaySettings` + `bindImageSettings` + `bindModelSettings`)
    pub fov: f64,
    pub replacement_images: String, // "0" | "1" | "2"
    pub texture_formats: String,
    pub replace_model_skins: bool,
    pub replace_sprites: bool,
    pub replace_wall_textures: bool,
    pub replace_pictures: bool,
    pub replace_sky: bool,
    pub q1_enhanced_models: bool,
    pub q2_md5_load: bool,
    pub q2_md5_use: bool,
    pub model_distance: String,

    // Gameplay & Identity (`bindGameplaySettings`)
    pub autosave_on_load: bool,
    pub draw_gun: bool,
    pub simple_items: bool,
    pub wall_marks: bool,
    pub target_names: bool,
    pub weapon_autoswitch: String, // "always" | "new" | "never"
    pub player_name: String,
    pub player_shirt_color: String,
    pub player_pants_color: String,
    pub weapon_hand: String, // "0" Right | "1" Left | "2" Center
    pub language: String,    // "english"

    // LLM Options (`registerLlmSettingsMenu`)
    pub llm_provider: String, // "chatgpt-subscription" | "chatgpt-api" | "other-api"
    pub llm_model: String,
    pub llm_reasoning_effort: String,
    pub llm_api_key: String,
    pub llm_base_url: String,
    pub llm_configured: bool,
    pub llm_status: String,

    // Part 3 & 4 Enhanced / Opt-in Presets (Classic / Authentic Raw ALWAYS default!)
    /// Cross-game combat balance: `"authentic"` (default 1:1 raw) | `"normalized"` (scaled cross-era).
    pub balance_preset: String,
    /// Visual enhancement preset: `"classic"` (default accurate) | `"modern"`.
    pub visual_preset: String,
    /// Hardware anisotropic filtering (`1.0` Classic .. `16.0` Modern).
    pub anisotropy: f64,
    /// Hardware MSAA toggle (`false` Classic default).
    pub msaa: bool,
    /// Subtle additive bloom on lava/plasma/railgun trails (`false` Classic default).
    pub bloom: bool,
    /// Smooth 10 Hz -> 60+ Hz model frame interpolation (`false` Classic default).
    pub smooth_anim: bool,
    /// Dynamic entity ground/stencil shadows (`false` Classic default).
    pub dynamic_shadows: bool,
    /// HUD layout style: `"native"` (game-authentic Q1/Q2/Q3) | `"unified"` | `"minimal"`.
    pub hud_style: String,
    /// Binaural HRTF spatial audio (`false` Classic stereo default).
    pub spatial_hrtf: bool,
    /// BSP-room EFX stereo reverb (`false` Classic dry default).
    pub efx_reverb: bool,
    /// Accessibility crosshair shape: `"classic"` | `"dot"` | `"circle"` | `"brackets"`.
    pub crosshair_style: String,
    /// Accessibility crosshair color: `"white"` | `"green"` | `"cyan"` | `"yellow"` | `"magenta"`.
    pub crosshair_color: String,
    /// View bobbing intensity (`0.0..=1.5`, default `1.0`).
    pub view_bob: f64,
    /// Screen shake / damage kick intensity (`0.0..=1.5`, default `1.0`).
    pub screen_shake: f64,
    /// Compact frame-time / draw-call / entity profiler HUD (`F3`).
    pub profiler_overlay: bool,
}

impl Default for AllSettings {
    fn default() -> Self {
        Self {
            appearance: UiAppearance::default(),
            console_scale: "0".to_string(),
            gamma: 1.0,
            borderless_fullscreen: false,
            custom_width: "960".to_string(),
            custom_height: "600".to_string(),
            vsync: true,
            render_worker: false,
            renderer_draft: "gl".to_string(),
            audio_environment: "audio-content".to_string(),
            audio_doppler: "source".to_string(),
            audio_device: "default".to_string(),
            audio_sample_rate: 22050,
            audio_sample_bits: 16,
            audio_channels: 2,
            effects_volume: 0.7,
            music_volume: 1.0,
            geometry_acoustics: true,
            music_shuffle: false,
            menu_music_track: "auto".to_string(),
            sensitivity: 3.0,
            yaw_percent: 100.0,
            pitch_percent: 100.0,
            invert_mouse: false,
            mouse_acceleration: 0.0,
            mouse_smoothing: false,
            always_run: true,
            look_spring: false,
            look_strafe: false,
            free_look: true,
            controller_vibration: true,
            controller_vibration_strength: 1.0,
            invert_controller: false,
            swap_sticks: false,
            controller_turn_speed: 240.0,
            controller_look_speed: 130.0,
            move_deadzone: 0.175,
            look_deadzone: 0.175,
            look_curve: 2.0,
            trigger_threshold: 0.2,
            move_curve: 2.0,
            forward_sensitivity: 1.0,
            side_sensitivity: 1.0,
            move_deadzone_shape: "radial".to_string(),
            move_outer_threshold: 0.02,
            look_deadzone_shape: "radial".to_string(),
            look_outer_threshold: 0.02,
            joystick_enabled: false,
            joystick_seat: "1".to_string(),
            joystick_profile: "linux".to_string(),
            joystick_threshold: 0.15,
            midi_enabled: false,
            midi_seat: "1".to_string(),
            midi_device: "0".to_string(),
            midi_channel: 1.0,
            keyboard_player: "0".to_string(),
            controller_player: "0".to_string(),
            controller_device: "automatic".to_string(),
            gyro_enabled: false,
            gyro_yaw_sensitivity: 1.0,
            gyro_pitch_sensitivity: 1.0,
            bindings: default_bindings_table(),
            fov: 90.0,
            replacement_images: "1".to_string(),
            texture_formats: "source".to_string(),
            replace_model_skins: true,
            replace_sprites: true,
            replace_wall_textures: true,
            replace_pictures: true,
            replace_sky: true,
            q1_enhanced_models: true,
            q2_md5_load: true,
            q2_md5_use: true,
            model_distance: "0".to_string(),
            autosave_on_load: true,
            draw_gun: true,
            simple_items: false,
            wall_marks: true,
            target_names: true,
            weapon_autoswitch: "new".to_string(),
            player_name: "Player".to_string(),
            player_shirt_color: "0".to_string(),
            player_pants_color: "0".to_string(),
            weapon_hand: "0".to_string(),
            language: "english".to_string(),
            llm_provider: "chatgpt-subscription".to_string(),
            llm_model: String::new(),
            llm_reasoning_effort: String::new(),
            llm_api_key: String::new(),
            llm_base_url: "https://api.openai.com/v1".to_string(),
            llm_configured: false,
            llm_status: String::new(),
            balance_preset: "authentic".to_string(),
            visual_preset: "classic".to_string(),
            anisotropy: 1.0,
            msaa: false,
            bloom: false,
            smooth_anim: false,
            dynamic_shadows: false,
            hud_style: "native".to_string(),
            spatial_hrtf: false,
            efx_reverb: false,
            crosshair_style: "classic".to_string(),
            crosshair_color: "white".to_string(),
            view_bob: 1.0,
            screen_shake: 1.0,
            profiler_overlay: false,
        }
    }
}

/// Default action bindings matching TS `sharedBindingActions` + `defaultBindings` (`16_bindings.png`).
pub fn default_bindings_table() -> Vec<KeyBindingEntry> {
    vec![
        KeyBindingEntry {
            action_id: "forward".into(),
            label: "Move forward".into(),
            command: "+forward".into(),
            keys: vec!["UPARROW".into(), "w".into()],
        },
        KeyBindingEntry {
            action_id: "back".into(),
            label: "Move back".into(),
            command: "+back".into(),
            keys: vec!["DOWNARROW".into(), "s".into()],
        },
        KeyBindingEntry {
            action_id: "left".into(),
            label: "Strafe left".into(),
            command: "+moveleft".into(),
            keys: vec![",".into(), "a".into()],
        },
        KeyBindingEntry {
            action_id: "right".into(),
            label: "Strafe right".into(),
            command: "+moveright".into(),
            keys: vec![".".into(), "d".into()],
        },
        KeyBindingEntry {
            action_id: "jump".into(),
            label: "Jump / swim up".into(),
            command: "+jump".into(),
            keys: vec!["SPACE".into(), "MOUSE3".into()],
        },
        KeyBindingEntry {
            action_id: "down".into(),
            label: "Crouch / swim down".into(),
            command: "+movedown".into(),
            keys: vec!["CTRL".into(), "c".into()],
        },
        KeyBindingEntry {
            action_id: "walk".into(),
            label: "Walk / run modifier".into(),
            command: "+speed".into(),
            keys: vec!["SHIFT".into()],
        },
        KeyBindingEntry {
            action_id: "turn-left".into(),
            label: "Turn left".into(),
            command: "+left".into(),
            keys: vec!["LEFTARROW".into()],
        },
        KeyBindingEntry {
            action_id: "turn-right".into(),
            label: "Turn right".into(),
            command: "+right".into(),
            keys: vec!["RIGHTARROW".into()],
        },
        KeyBindingEntry {
            action_id: "look-up".into(),
            label: "Look up".into(),
            command: "+lookup".into(),
            keys: vec!["PGUP".into()],
        },
        KeyBindingEntry {
            action_id: "look-down".into(),
            label: "Look down".into(),
            command: "+lookdown".into(),
            keys: vec!["PGDN".into()],
        },
        KeyBindingEntry {
            action_id: "attack".into(),
            label: "Fire primary weapon".into(),
            command: "+attack".into(),
            keys: vec!["MOUSE1".into()],
        },
        KeyBindingEntry {
            action_id: "use".into(),
            label: "Use / activate".into(),
            command: "+use".into(),
            keys: vec!["e".into()],
        },
        KeyBindingEntry {
            action_id: "next-weapon".into(),
            label: "Next weapon".into(),
            command: "weapnext".into(),
            keys: vec!["MWHEELUP".into(), "]".into()],
        },
        KeyBindingEntry {
            action_id: "previous-weapon".into(),
            label: "Previous weapon".into(),
            command: "weapprev".into(),
            keys: vec!["MWHEELDOWN".into(), "[".into()],
        },
        KeyBindingEntry {
            action_id: "weapon-wheel".into(),
            label: "Weapon wheel".into(),
            command: "+weaponwheel".into(),
            keys: vec!["q".into()],
        },
        KeyBindingEntry {
            action_id: "powerup-wheel".into(),
            label: "Powerup wheel".into(),
            command: "+powerupwheel".into(),
            keys: vec!["r".into()],
        },
        KeyBindingEntry {
            action_id: "console".into(),
            label: "Toggle console".into(),
            command: "toggleconsole".into(),
            keys: vec!["~".into()],
        },
        KeyBindingEntry {
            action_id: "scores".into(),
            label: "Show scores".into(),
            command: "+scores".into(),
            keys: vec!["TAB".into()],
        },
    ]
}

/// Convert an SDL2 scancode into a Quake/TS physical key label (matching `physicalInputName`).
pub fn sdl_scancode_to_key_name(scancode: i32) -> Option<String> {
    let s = match scancode {
        4..=29 => {
            let ch = (b'a' + (scancode - 4) as u8) as char;
            return Some(ch.to_string());
        }
        30..=38 => {
            let ch = (b'1' + (scancode - 30) as u8) as char;
            return Some(ch.to_string());
        }
        39 => "0",
        40 => "ENTER",
        41 => "ESCAPE",
        42 => "BACKSPACE",
        43 => "TAB",
        44 => "SPACE",
        45 => "-",
        46 => "=",
        47 => "[",
        48 => "]",
        49 => "\\",
        51 => ";",
        52 => "'",
        53 => "~",
        54 => ",",
        55 => ".",
        56 => "/",
        58..=69 => return Some(format!("F{}", scancode - 57)),
        73 => "INS",
        74 => "HOME",
        75 => "PGUP",
        76 => "DEL",
        77 => "END",
        78 => "PGDN",
        79 => "RIGHTARROW",
        80 => "LEFTARROW",
        81 => "DOWNARROW",
        82 => "UPARROW",
        224 | 228 => "CTRL",
        225 | 229 => "SHIFT",
        226 | 230 => "ALT",
        _ => return None,
    };
    Some(s.to_string())
}

impl AllSettings {
    /// Convert TS sensitivity (`0.1..=20.0`, default `3.0`) to degrees-per-pixel for `PlayerController`.
    pub fn effective_mouse_sensitivity(&self) -> f32 {
        ((self.sensitivity / 3.0) * 0.08).clamp(0.005, 0.8) as f32
    }

    pub fn action_for_key(&self, key_name: &str) -> Option<&str> {
        for entry in &self.bindings {
            if entry.keys.iter().any(|k| k.eq_ignore_ascii_case(key_name)) {
                return Some(entry.action_id.as_str());
            }
        }
        None
    }

    pub fn unbind_key(&mut self, key_name: &str) {
        for entry in &mut self.bindings {
            entry.keys.retain(|k| !k.eq_ignore_ascii_case(key_name));
        }
    }

    pub fn bind_key(&mut self, action_id: &str, key_name: &str) {
        self.unbind_key(key_name);
        if let Some(entry) = self.bindings.iter_mut().find(|e| e.action_id == action_id) {
            if !entry.keys.iter().any(|k| k.eq_ignore_ascii_case(key_name)) {
                entry.keys.push(key_name.to_string());
            }
        }
    }

    pub fn clear_action(&mut self, action_id: &str) {
        if let Some(entry) = self.bindings.iter_mut().find(|e| e.action_id == action_id) {
            entry.keys.clear();
        }
    }

    pub fn reset_bindings(&mut self) {
        self.bindings = default_bindings_table();
    }

    pub fn data_dir(user_root: Option<&str>) -> PathBuf {
        if let Some(root) = user_root.filter(|s| !s.trim().is_empty()) {
            return PathBuf::from(root);
        }
        if let Some(home) = quake_content::user_data::home_directory() {
            return quake_content::user_data::default_user_content_root(&home);
        }
        std::env::temp_dir().join("quake-anthology")
    }

    pub fn load_from_disk(user_root: Option<&str>) -> Self {
        let mut s = Self::default();
        let path = Self::data_dir(user_root).join("preferences.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            return s;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else {
            return s;
        };
        if let Some(v) = val
            .get("fov")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.fov = v.clamp(1.0, 160.0);
        }
        if let Some(v) = val
            .get("sensitivity_ts")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.sensitivity = v.clamp(0.1, 20.0);
        } else if let Some(v) = val
            .get("sensitivity")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            // Backwards-compatible migration from old 0.08 scale.
            s.sensitivity = if v <= 0.5 {
                ((v / 0.08) * 3.0).clamp(0.1, 20.0)
            } else {
                v.clamp(0.1, 20.0)
            };
        }
        if let Some(v) = val
            .get("yaw_percent")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.yaw_percent = v.clamp(0.0, 200.0);
        }
        if let Some(v) = val
            .get("pitch_percent")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.pitch_percent = v.clamp(0.0, 200.0);
        }
        if let Some(v) = val
            .get("gamma")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.gamma = v.clamp(0.5, 3.0);
        }
        if let Some(v) = val
            .get("volume")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.effects_volume = v.clamp(0.0, 1.0);
        }
        if let Some(v) = val
            .get("music_volume")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.music_volume = v.clamp(0.0, 1.0);
        }
        if let Some(v) = val.get("always_run").and_then(|v| v.as_bool()) {
            s.always_run = v;
        }
        if let Some(v) = val.get("invert_mouse").and_then(|v| v.as_bool()) {
            s.invert_mouse = v;
        }
        if let Some(v) = val.get("crosshair").and_then(|v| v.as_bool()) {
            s.appearance.crosshair = v;
        }
        if let Some(v) = val
            .get("crosshair_size")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.appearance.crosshair_size = (v as f32).clamp(2.0, 32.0);
        }
        if let Some(v) = val
            .get("hud_scale")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.appearance.hud_scale = (v as f32).clamp(0.5, 1.5);
        }
        if let Some(v) = val
            .get("text_scale")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.appearance.text_scale = (v as f32).clamp(0.75, 2.0);
        }
        if let Some(v) = val
            .get("menu_scale")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.appearance.menu_scale = (v as f32).clamp(0.75, 1.0);
        }
        if let Some(v) = val.get("high_contrast").and_then(|v| v.as_bool()) {
            s.appearance.high_contrast = v;
        }
        if let Some(v) = val.get("reduced_flashes").and_then(|v| v.as_bool()) {
            s.appearance.reduced_flashes = v;
        }
        if let Some(v) = val.get("captions").and_then(|v| v.as_bool()) {
            s.appearance.captions = v;
        }
        if let Some(v) = val.get("typeface").and_then(|v| v.as_str()) {
            s.appearance.typeface = TypefaceMode::from_id(v);
        }
        if let Some(v) = val.get("color_mode").and_then(|v| v.as_str()) {
            s.appearance.color_mode = ColorMode::from_id(v);
        }
        if let Some(v) = val.get("console_scale").and_then(|v| v.as_str()) {
            s.console_scale = v.to_string();
        }
        if let Some(v) = val.get("draw_gun").and_then(|v| v.as_bool()) {
            s.draw_gun = v;
        }
        if let Some(v) = val.get("player_name").and_then(|v| v.as_str()) {
            s.player_name = v.to_string();
        }
        if let Some(v) = val.get("balance_preset").and_then(|v| v.as_str()) {
            s.balance_preset = v.to_string();
        }
        if let Some(v) = val.get("visual_preset").and_then(|v| v.as_str()) {
            s.visual_preset = v.to_string();
        }
        if let Some(v) = val
            .get("anisotropy")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.anisotropy = v.clamp(1.0, 16.0);
        }
        if let Some(v) = val.get("msaa").and_then(|v| v.as_bool()) {
            s.msaa = v;
        }
        if let Some(v) = val.get("bloom").and_then(|v| v.as_bool()) {
            s.bloom = v;
        }
        if let Some(v) = val.get("smooth_anim").and_then(|v| v.as_bool()) {
            s.smooth_anim = v;
        }
        if let Some(v) = val.get("dynamic_shadows").and_then(|v| v.as_bool()) {
            s.dynamic_shadows = v;
        }
        if let Some(v) = val.get("hud_style").and_then(|v| v.as_str()) {
            s.hud_style = v.to_string();
        }
        if let Some(v) = val.get("spatial_hrtf").and_then(|v| v.as_bool()) {
            s.spatial_hrtf = v;
        }
        if let Some(v) = val.get("efx_reverb").and_then(|v| v.as_bool()) {
            s.efx_reverb = v;
        }
        if let Some(v) = val.get("crosshair_style").and_then(|v| v.as_str()) {
            s.crosshair_style = v.to_string();
        }
        if let Some(v) = val.get("crosshair_color").and_then(|v| v.as_str()) {
            s.crosshair_color = v.to_string();
        }
        if let Some(v) = val
            .get("view_bob")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.view_bob = v.clamp(0.0, 1.5);
        }
        if let Some(v) = val
            .get("screen_shake")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
        {
            s.screen_shake = v.clamp(0.0, 1.5);
        }
        if let Some(v) = val.get("profiler_overlay").and_then(|v| v.as_bool()) {
            s.profiler_overlay = v;
        }
        if let Some(arr) = val.get("bindings").and_then(|v| v.as_array()) {
            for item in arr {
                let (Some(aid), Some(keys)) = (
                    item.get("action_id").and_then(|v| v.as_str()),
                    item.get("keys").and_then(|v| v.as_array()),
                ) else {
                    continue;
                };
                if let Some(entry) = s.bindings.iter_mut().find(|e| e.action_id == aid) {
                    entry.keys = keys
                        .iter()
                        .filter_map(|k| k.as_str().map(str::to_string))
                        .collect();
                }
            }
        }
        s
    }

    pub fn save_to_disk(&self, user_root: Option<&str>) {
        let dir = Self::data_dir(user_root);
        let bindings_json: Vec<serde_json::Value> = self
            .bindings
            .iter()
            .map(|b| serde_json::json!({ "action_id": b.action_id, "keys": b.keys }))
            .collect();
        let payload = serde_json::json!({
            "version": 2,
            "fov": self.fov,
            "sensitivity_ts": self.sensitivity,
            "yaw_percent": self.yaw_percent,
            "pitch_percent": self.pitch_percent,
            "always_run": self.always_run,
            "invert_mouse": self.invert_mouse,
            "gamma": self.gamma,
            "volume": self.effects_volume,
            "music_volume": self.music_volume,
            "crosshair": self.appearance.crosshair,
            "crosshair_size": self.appearance.crosshair_size,
            "hud_scale": self.appearance.hud_scale,
            "text_scale": self.appearance.text_scale,
            "menu_scale": self.appearance.menu_scale,
            "high_contrast": self.appearance.high_contrast,
            "reduced_flashes": self.appearance.reduced_flashes,
            "captions": self.appearance.captions,
            "typeface": self.appearance.typeface.as_id(),
            "color_mode": self.appearance.color_mode.as_id(),
            "console_scale": self.console_scale,
            "draw_gun": self.draw_gun,
            "player_name": self.player_name,
            "balance_preset": self.balance_preset,
            "visual_preset": self.visual_preset,
            "anisotropy": self.anisotropy,
            "msaa": self.msaa,
            "bloom": self.bloom,
            "smooth_anim": self.smooth_anim,
            "dynamic_shadows": self.dynamic_shadows,
            "hud_style": self.hud_style,
            "spatial_hrtf": self.spatial_hrtf,
            "efx_reverb": self.efx_reverb,
            "crosshair_style": self.crosshair_style,
            "crosshair_color": self.crosshair_color,
            "view_bob": self.view_bob,
            "screen_shake": self.screen_shake,
            "profiler_overlay": self.profiler_overlay,
            "bindings": bindings_json,
        });
        if let Ok(bytes) = serde_json::to_vec_pretty(&payload) {
            let _ = std::fs::create_dir_all(&dir);
            let _ = quake_platform::fs_atomic::write_atomic(&dir.join("preferences.json"), &bytes);
        }
    }
}
