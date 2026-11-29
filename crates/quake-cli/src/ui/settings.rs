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
    pub music_playback_mode: String, // "map" | "shuffle" | "loop" | "off"
    pub music_soundtrack_source: String, // "auto" | "strict" | product id
    pub music_selected_track: String, // "auto" | "<product>|<path>"
    pub menu_music_track: String,    // "auto" | "anthology" | "0" | "<product>|<path>"
    pub pause_music_on_menu: bool,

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
            music_volume: 0.25,
            geometry_acoustics: false,
            music_shuffle: false,
            music_playback_mode: "map".to_string(),
            music_soundtrack_source: "auto".to_string(),
            music_selected_track: "auto".to_string(),
            menu_music_track: "auto".to_string(),
            pause_music_on_menu: false,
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
            replacement_images: "0".to_string(),
            texture_formats: "source".to_string(),
            replace_model_skins: true,
            replace_sprites: true,
            replace_wall_textures: true,
            replace_pictures: true,
            replace_sky: true,
            q1_enhanced_models: false,
            q2_md5_load: true,
            q2_md5_use: false,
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
        let get_bool = |k: &str| val.get(k).and_then(|v| v.as_bool());
        let get_str = |k: &str| val.get(k).and_then(|v| v.as_str()).map(str::to_string);
        let get_f64 = |k: &str| {
            val.get(k)
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite())
        };
        let get_i64 = |k: &str| val.get(k).and_then(|v| v.as_i64());

        // Accessibility & UI Appearance
        if let Some(v) = get_bool("crosshair") {
            s.appearance.crosshair = v;
        }
        if let Some(v) = get_f64("crosshair_size") {
            s.appearance.crosshair_size = (v as f32).clamp(2.0, 32.0);
        }
        if let Some(v) = get_f64("hud_scale") {
            s.appearance.hud_scale = (v as f32).clamp(0.5, 1.5);
        }
        if let Some(v) = get_f64("text_scale") {
            s.appearance.text_scale = (v as f32).clamp(0.75, 2.0);
        }
        if let Some(v) = get_f64("menu_scale") {
            s.appearance.menu_scale = (v as f32).clamp(0.75, 1.0);
        }
        if let Some(v) = get_bool("high_contrast") {
            s.appearance.high_contrast = v;
        }
        if let Some(v) = get_bool("reduced_flashes") {
            s.appearance.reduced_flashes = v;
        }
        if let Some(v) = get_bool("captions") {
            s.appearance.captions = v;
        }
        if let Some(v) = val.get("typeface").and_then(|v| v.as_str()) {
            s.appearance.typeface = TypefaceMode::from_id(v);
        }
        if let Some(v) = val.get("color_mode").and_then(|v| v.as_str()) {
            s.appearance.color_mode = ColorMode::from_id(v);
        }
        if let Some(v) = get_str("console_scale") {
            s.console_scale = v;
        }

        // Display
        if let Some(v) = get_f64("gamma") {
            s.gamma = v.clamp(0.5, 3.0);
        }
        if let Some(v) = get_bool("borderless_fullscreen") {
            s.borderless_fullscreen = v;
        }
        if let Some(v) = get_str("custom_width") {
            s.custom_width = v;
        }
        if let Some(v) = get_str("custom_height") {
            s.custom_height = v;
        }
        if let Some(v) = get_bool("vsync") {
            s.vsync = v;
        }
        if let Some(v) = get_bool("render_worker") {
            s.render_worker = v;
        }
        if let Some(v) = get_str("renderer_draft") {
            s.renderer_draft = v;
        }

        // Sound
        if let Some(v) = get_str("audio_environment") {
            s.audio_environment = v;
        }
        if let Some(v) = get_str("audio_doppler") {
            s.audio_doppler = v;
        }
        if let Some(v) = get_str("audio_device") {
            s.audio_device = v;
        }
        if let Some(v) = get_i64("audio_sample_rate") {
            s.audio_sample_rate = v.clamp(8000, 192000);
        }
        if let Some(v) = get_i64("audio_sample_bits") {
            s.audio_sample_bits = if v <= 8 { 8 } else { 16 };
        }
        if let Some(v) = get_i64("audio_channels") {
            s.audio_channels = if v <= 1 { 1 } else { 2 };
        }
        if let Some(v) = get_f64("volume").or_else(|| get_f64("effects_volume")) {
            s.effects_volume = v.clamp(0.0, 1.0);
        }
        if let Some(v) = get_f64("music_volume") {
            s.music_volume = v.clamp(0.0, 1.0);
        }
        if let Some(v) = get_bool("geometry_acoustics") {
            s.geometry_acoustics = v;
        }
        if let Some(v) = get_str("music_playback_mode") {
            s.music_playback_mode = v;
        }
        if let Some(v) = get_bool("music_shuffle") {
            s.music_shuffle = v;
            if v && s.music_playback_mode == "map" {
                s.music_playback_mode = "shuffle".to_string();
            }
        } else {
            s.music_shuffle = s.music_playback_mode == "shuffle";
        }
        if let Some(v) = get_str("music_soundtrack_source") {
            s.music_soundtrack_source = v;
        }
        if let Some(v) = get_str("music_selected_track") {
            s.music_selected_track = v;
        }
        if let Some(v) = get_str("menu_music_track") {
            s.menu_music_track = v;
        }
        if let Some(v) = get_bool("pause_music_on_menu") {
            s.pause_music_on_menu = v;
        }

        // Controls -> Mouse
        if let Some(v) = get_f64("sensitivity_ts") {
            s.sensitivity = v.clamp(0.1, 20.0);
        } else if let Some(v) = get_f64("sensitivity") {
            // Backwards-compatible migration from old 0.08 scale.
            s.sensitivity = if v <= 0.5 {
                ((v / 0.08) * 3.0).clamp(0.1, 20.0)
            } else {
                v.clamp(0.1, 20.0)
            };
        }
        if let Some(v) = get_f64("yaw_percent") {
            s.yaw_percent = v.clamp(0.0, 200.0);
        }
        if let Some(v) = get_f64("pitch_percent") {
            s.pitch_percent = v.clamp(0.0, 200.0);
        }
        if let Some(v) = get_bool("invert_mouse") {
            s.invert_mouse = v;
        }
        if let Some(v) = get_f64("mouse_acceleration") {
            s.mouse_acceleration = v.clamp(0.0, 2.0);
        }
        if let Some(v) = get_bool("mouse_smoothing") {
            s.mouse_smoothing = v;
        }

        // Controls -> Movement
        if let Some(v) = get_bool("always_run") {
            s.always_run = v;
        }
        if let Some(v) = get_bool("look_spring") {
            s.look_spring = v;
        }
        if let Some(v) = get_bool("look_strafe") {
            s.look_strafe = v;
        }
        if let Some(v) = get_bool("free_look") {
            s.free_look = v;
        }

        // Controls -> Gamepad
        if let Some(v) = get_bool("controller_vibration") {
            s.controller_vibration = v;
        }
        if let Some(v) = get_f64("controller_vibration_strength") {
            s.controller_vibration_strength = v.clamp(0.0, 2.0);
        }
        if let Some(v) = get_bool("invert_controller") {
            s.invert_controller = v;
        }
        if let Some(v) = get_bool("swap_sticks") {
            s.swap_sticks = v;
        }
        if let Some(v) = get_f64("controller_turn_speed") {
            s.controller_turn_speed = v.clamp(10.0, 1000.0);
        }
        if let Some(v) = get_f64("controller_look_speed") {
            s.controller_look_speed = v.clamp(10.0, 1000.0);
        }
        if let Some(v) = get_f64("move_deadzone") {
            s.move_deadzone = v.clamp(0.0, 0.9);
        }
        if let Some(v) = get_f64("look_deadzone") {
            s.look_deadzone = v.clamp(0.0, 0.9);
        }
        if let Some(v) = get_f64("look_curve") {
            s.look_curve = v.clamp(0.5, 5.0);
        }
        if let Some(v) = get_f64("trigger_threshold") {
            s.trigger_threshold = v.clamp(0.0, 1.0);
        }
        if let Some(v) = get_f64("move_curve") {
            s.move_curve = v.clamp(0.5, 5.0);
        }
        if let Some(v) = get_f64("forward_sensitivity") {
            s.forward_sensitivity = v.clamp(0.1, 4.0);
        }
        if let Some(v) = get_f64("side_sensitivity") {
            s.side_sensitivity = v.clamp(0.1, 4.0);
        }
        if let Some(v) = get_str("move_deadzone_shape") {
            s.move_deadzone_shape = v;
        }
        if let Some(v) = get_f64("move_outer_threshold") {
            s.move_outer_threshold = v.clamp(0.0, 0.5);
        }
        if let Some(v) = get_str("look_deadzone_shape") {
            s.look_deadzone_shape = v;
        }
        if let Some(v) = get_f64("look_outer_threshold") {
            s.look_outer_threshold = v.clamp(0.0, 0.5);
        }

        // Controls -> Joystick & MIDI
        if let Some(v) = get_bool("joystick_enabled") {
            s.joystick_enabled = v;
        }
        if let Some(v) = get_str("joystick_seat") {
            s.joystick_seat = v;
        }
        if let Some(v) = get_str("joystick_profile") {
            s.joystick_profile = v;
        }
        if let Some(v) = get_f64("joystick_threshold") {
            s.joystick_threshold = v.clamp(0.0, 1.0);
        }
        if let Some(v) = get_bool("midi_enabled") {
            s.midi_enabled = v;
        }
        if let Some(v) = get_str("midi_seat") {
            s.midi_seat = v;
        }
        if let Some(v) = get_str("midi_device") {
            s.midi_device = v;
        }
        if let Some(v) = get_f64("midi_channel") {
            s.midi_channel = v.clamp(1.0, 16.0);
        }

        // Controls -> Player Assignment
        if let Some(v) = get_str("keyboard_player") {
            s.keyboard_player = v;
        }
        if let Some(v) = get_str("controller_player") {
            s.controller_player = v;
        }
        if let Some(v) = get_str("controller_device") {
            s.controller_device = v;
        }

        // Controls -> Gyro
        if let Some(v) = get_bool("gyro_enabled") {
            s.gyro_enabled = v;
        }
        if let Some(v) = get_f64("gyro_yaw_sensitivity") {
            s.gyro_yaw_sensitivity = v.clamp(0.0, 10.0);
        }
        if let Some(v) = get_f64("gyro_pitch_sensitivity") {
            s.gyro_pitch_sensitivity = v.clamp(0.0, 10.0);
        }

        // Graphics
        if let Some(v) = get_f64("fov") {
            s.fov = v.clamp(1.0, 160.0);
        }
        if let Some(v) = get_str("replacement_images") {
            s.replacement_images = v;
        }
        if let Some(v) = get_str("texture_formats") {
            s.texture_formats = v;
        }
        if let Some(v) = get_bool("replace_model_skins") {
            s.replace_model_skins = v;
        }
        if let Some(v) = get_bool("replace_sprites") {
            s.replace_sprites = v;
        }
        if let Some(v) = get_bool("replace_wall_textures") {
            s.replace_wall_textures = v;
        }
        if let Some(v) = get_bool("replace_pictures") {
            s.replace_pictures = v;
        }
        if let Some(v) = get_bool("replace_sky") {
            s.replace_sky = v;
        }
        if let Some(v) = get_bool("q1_enhanced_models") {
            s.q1_enhanced_models = v;
        }
        if let Some(v) = get_bool("q2_md5_load") {
            s.q2_md5_load = v;
        }
        if let Some(v) = get_bool("q2_md5_use") {
            s.q2_md5_use = v;
        }
        if let Some(v) = get_str("model_distance") {
            s.model_distance = v;
        }

        // Gameplay & Identity
        if let Some(v) = get_bool("autosave_on_load") {
            s.autosave_on_load = v;
        }
        if let Some(v) = get_bool("draw_gun") {
            s.draw_gun = v;
        }
        if let Some(v) = get_bool("simple_items") {
            s.simple_items = v;
        }
        if let Some(v) = get_bool("wall_marks") {
            s.wall_marks = v;
        }
        if let Some(v) = get_bool("target_names") {
            s.target_names = v;
        }
        if let Some(v) = get_str("weapon_autoswitch") {
            s.weapon_autoswitch = v;
        }
        if let Some(v) = get_str("player_name") {
            s.player_name = v;
        }
        if let Some(v) = get_str("player_shirt_color") {
            s.player_shirt_color = v;
        }
        if let Some(v) = get_str("player_pants_color") {
            s.player_pants_color = v;
        }
        if let Some(v) = get_str("weapon_hand") {
            s.weapon_hand = v;
        }
        if let Some(v) = get_str("language") {
            s.language = v;
        }

        // LLM Options
        if let Some(v) = get_str("llm_provider") {
            s.llm_provider = v;
        }
        if let Some(v) = get_str("llm_model") {
            s.llm_model = v;
        }
        if let Some(v) = get_str("llm_reasoning_effort") {
            s.llm_reasoning_effort = v;
        }
        if let Some(v) = get_str("llm_api_key") {
            s.llm_api_key = v;
        }
        if let Some(v) = get_str("llm_base_url") {
            s.llm_base_url = v;
        }
        if let Some(v) = get_bool("llm_configured") {
            s.llm_configured = v;
        }
        if let Some(v) = get_str("llm_status") {
            s.llm_status = v;
        }

        // Enhanced / Opt-in Presets
        if let Some(v) = get_str("balance_preset") {
            s.balance_preset = v;
        }
        if let Some(v) = get_str("visual_preset") {
            s.visual_preset = v;
        }
        if let Some(v) = get_f64("anisotropy") {
            s.anisotropy = v.clamp(1.0, 16.0);
        }
        if let Some(v) = get_bool("msaa") {
            s.msaa = v;
        }
        if let Some(v) = get_bool("bloom") {
            s.bloom = v;
        }
        if let Some(v) = get_bool("smooth_anim") {
            s.smooth_anim = v;
        }
        if let Some(v) = get_bool("dynamic_shadows") {
            s.dynamic_shadows = v;
        }
        if let Some(v) = get_str("hud_style") {
            s.hud_style = v;
        }
        if let Some(v) = get_bool("spatial_hrtf") {
            s.spatial_hrtf = v;
        }
        if let Some(v) = get_bool("efx_reverb") {
            s.efx_reverb = v;
        }
        if let Some(v) = get_str("crosshair_style") {
            s.crosshair_style = v;
        }
        if let Some(v) = get_str("crosshair_color") {
            s.crosshair_color = v;
        }
        if let Some(v) = get_f64("view_bob") {
            s.view_bob = v.clamp(0.0, 1.5);
        }
        if let Some(v) = get_f64("screen_shake") {
            s.screen_shake = v.clamp(0.0, 1.5);
        }
        if let Some(v) = get_bool("profiler_overlay") {
            s.profiler_overlay = v;
        }

        // Bindings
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
        let mut map = serde_json::Map::new();
        map.insert("version".into(), serde_json::json!(3));
        // Accessibility & UI Appearance
        map.insert(
            "crosshair".into(),
            serde_json::json!(self.appearance.crosshair),
        );
        map.insert(
            "crosshair_size".into(),
            serde_json::json!(self.appearance.crosshair_size),
        );
        map.insert(
            "hud_scale".into(),
            serde_json::json!(self.appearance.hud_scale),
        );
        map.insert(
            "text_scale".into(),
            serde_json::json!(self.appearance.text_scale),
        );
        map.insert(
            "menu_scale".into(),
            serde_json::json!(self.appearance.menu_scale),
        );
        map.insert(
            "high_contrast".into(),
            serde_json::json!(self.appearance.high_contrast),
        );
        map.insert(
            "reduced_flashes".into(),
            serde_json::json!(self.appearance.reduced_flashes),
        );
        map.insert(
            "captions".into(),
            serde_json::json!(self.appearance.captions),
        );
        map.insert(
            "typeface".into(),
            serde_json::json!(self.appearance.typeface.as_id()),
        );
        map.insert(
            "color_mode".into(),
            serde_json::json!(self.appearance.color_mode.as_id()),
        );
        map.insert(
            "console_scale".into(),
            serde_json::json!(self.console_scale),
        );
        // Display
        map.insert("gamma".into(), serde_json::json!(self.gamma));
        map.insert(
            "borderless_fullscreen".into(),
            serde_json::json!(self.borderless_fullscreen),
        );
        map.insert("custom_width".into(), serde_json::json!(self.custom_width));
        map.insert(
            "custom_height".into(),
            serde_json::json!(self.custom_height),
        );
        map.insert("vsync".into(), serde_json::json!(self.vsync));
        map.insert(
            "render_worker".into(),
            serde_json::json!(self.render_worker),
        );
        map.insert(
            "renderer_draft".into(),
            serde_json::json!(self.renderer_draft),
        );
        // Sound
        map.insert(
            "audio_environment".into(),
            serde_json::json!(self.audio_environment),
        );
        map.insert(
            "audio_doppler".into(),
            serde_json::json!(self.audio_doppler),
        );
        map.insert("audio_device".into(), serde_json::json!(self.audio_device));
        map.insert(
            "audio_sample_rate".into(),
            serde_json::json!(self.audio_sample_rate),
        );
        map.insert(
            "audio_sample_bits".into(),
            serde_json::json!(self.audio_sample_bits),
        );
        map.insert(
            "audio_channels".into(),
            serde_json::json!(self.audio_channels),
        );
        map.insert("volume".into(), serde_json::json!(self.effects_volume));
        map.insert("music_volume".into(), serde_json::json!(self.music_volume));
        map.insert(
            "geometry_acoustics".into(),
            serde_json::json!(self.geometry_acoustics),
        );
        map.insert(
            "music_shuffle".into(),
            serde_json::json!(self.music_shuffle),
        );
        map.insert(
            "music_playback_mode".into(),
            serde_json::json!(self.music_playback_mode),
        );
        map.insert(
            "music_soundtrack_source".into(),
            serde_json::json!(self.music_soundtrack_source),
        );
        map.insert(
            "music_selected_track".into(),
            serde_json::json!(self.music_selected_track),
        );
        map.insert(
            "menu_music_track".into(),
            serde_json::json!(self.menu_music_track),
        );
        map.insert(
            "pause_music_on_menu".into(),
            serde_json::json!(self.pause_music_on_menu),
        );
        // Mouse
        map.insert("sensitivity_ts".into(), serde_json::json!(self.sensitivity));
        map.insert("yaw_percent".into(), serde_json::json!(self.yaw_percent));
        map.insert(
            "pitch_percent".into(),
            serde_json::json!(self.pitch_percent),
        );
        map.insert("invert_mouse".into(), serde_json::json!(self.invert_mouse));
        map.insert(
            "mouse_acceleration".into(),
            serde_json::json!(self.mouse_acceleration),
        );
        map.insert(
            "mouse_smoothing".into(),
            serde_json::json!(self.mouse_smoothing),
        );
        // Movement
        map.insert("always_run".into(), serde_json::json!(self.always_run));
        map.insert("look_spring".into(), serde_json::json!(self.look_spring));
        map.insert("look_strafe".into(), serde_json::json!(self.look_strafe));
        map.insert("free_look".into(), serde_json::json!(self.free_look));
        // Gamepad
        map.insert(
            "controller_vibration".into(),
            serde_json::json!(self.controller_vibration),
        );
        map.insert(
            "controller_vibration_strength".into(),
            serde_json::json!(self.controller_vibration_strength),
        );
        map.insert(
            "invert_controller".into(),
            serde_json::json!(self.invert_controller),
        );
        map.insert("swap_sticks".into(), serde_json::json!(self.swap_sticks));
        map.insert(
            "controller_turn_speed".into(),
            serde_json::json!(self.controller_turn_speed),
        );
        map.insert(
            "controller_look_speed".into(),
            serde_json::json!(self.controller_look_speed),
        );
        map.insert(
            "move_deadzone".into(),
            serde_json::json!(self.move_deadzone),
        );
        map.insert(
            "look_deadzone".into(),
            serde_json::json!(self.look_deadzone),
        );
        map.insert("look_curve".into(), serde_json::json!(self.look_curve));
        map.insert(
            "trigger_threshold".into(),
            serde_json::json!(self.trigger_threshold),
        );
        map.insert("move_curve".into(), serde_json::json!(self.move_curve));
        map.insert(
            "forward_sensitivity".into(),
            serde_json::json!(self.forward_sensitivity),
        );
        map.insert(
            "side_sensitivity".into(),
            serde_json::json!(self.side_sensitivity),
        );
        map.insert(
            "move_deadzone_shape".into(),
            serde_json::json!(self.move_deadzone_shape),
        );
        map.insert(
            "move_outer_threshold".into(),
            serde_json::json!(self.move_outer_threshold),
        );
        map.insert(
            "look_deadzone_shape".into(),
            serde_json::json!(self.look_deadzone_shape),
        );
        map.insert(
            "look_outer_threshold".into(),
            serde_json::json!(self.look_outer_threshold),
        );
        // Joystick & MIDI
        map.insert(
            "joystick_enabled".into(),
            serde_json::json!(self.joystick_enabled),
        );
        map.insert(
            "joystick_seat".into(),
            serde_json::json!(self.joystick_seat),
        );
        map.insert(
            "joystick_profile".into(),
            serde_json::json!(self.joystick_profile),
        );
        map.insert(
            "joystick_threshold".into(),
            serde_json::json!(self.joystick_threshold),
        );
        map.insert("midi_enabled".into(), serde_json::json!(self.midi_enabled));
        map.insert("midi_seat".into(), serde_json::json!(self.midi_seat));
        map.insert("midi_device".into(), serde_json::json!(self.midi_device));
        map.insert("midi_channel".into(), serde_json::json!(self.midi_channel));
        // Player Assignment
        map.insert(
            "keyboard_player".into(),
            serde_json::json!(self.keyboard_player),
        );
        map.insert(
            "controller_player".into(),
            serde_json::json!(self.controller_player),
        );
        map.insert(
            "controller_device".into(),
            serde_json::json!(self.controller_device),
        );
        // Gyro
        map.insert("gyro_enabled".into(), serde_json::json!(self.gyro_enabled));
        map.insert(
            "gyro_yaw_sensitivity".into(),
            serde_json::json!(self.gyro_yaw_sensitivity),
        );
        map.insert(
            "gyro_pitch_sensitivity".into(),
            serde_json::json!(self.gyro_pitch_sensitivity),
        );
        // Graphics
        map.insert("fov".into(), serde_json::json!(self.fov));
        map.insert(
            "replacement_images".into(),
            serde_json::json!(self.replacement_images),
        );
        map.insert(
            "texture_formats".into(),
            serde_json::json!(self.texture_formats),
        );
        map.insert(
            "replace_model_skins".into(),
            serde_json::json!(self.replace_model_skins),
        );
        map.insert(
            "replace_sprites".into(),
            serde_json::json!(self.replace_sprites),
        );
        map.insert(
            "replace_wall_textures".into(),
            serde_json::json!(self.replace_wall_textures),
        );
        map.insert(
            "replace_pictures".into(),
            serde_json::json!(self.replace_pictures),
        );
        map.insert("replace_sky".into(), serde_json::json!(self.replace_sky));
        map.insert(
            "q1_enhanced_models".into(),
            serde_json::json!(self.q1_enhanced_models),
        );
        map.insert("q2_md5_load".into(), serde_json::json!(self.q2_md5_load));
        map.insert("q2_md5_use".into(), serde_json::json!(self.q2_md5_use));
        map.insert(
            "model_distance".into(),
            serde_json::json!(self.model_distance),
        );
        // Gameplay & Identity
        map.insert(
            "autosave_on_load".into(),
            serde_json::json!(self.autosave_on_load),
        );
        map.insert("draw_gun".into(), serde_json::json!(self.draw_gun));
        map.insert("simple_items".into(), serde_json::json!(self.simple_items));
        map.insert("wall_marks".into(), serde_json::json!(self.wall_marks));
        map.insert("target_names".into(), serde_json::json!(self.target_names));
        map.insert(
            "weapon_autoswitch".into(),
            serde_json::json!(self.weapon_autoswitch),
        );
        map.insert("player_name".into(), serde_json::json!(self.player_name));
        map.insert(
            "player_shirt_color".into(),
            serde_json::json!(self.player_shirt_color),
        );
        map.insert(
            "player_pants_color".into(),
            serde_json::json!(self.player_pants_color),
        );
        map.insert("weapon_hand".into(), serde_json::json!(self.weapon_hand));
        map.insert("language".into(), serde_json::json!(self.language));
        // LLM Options
        map.insert("llm_provider".into(), serde_json::json!(self.llm_provider));
        map.insert("llm_model".into(), serde_json::json!(self.llm_model));
        map.insert(
            "llm_reasoning_effort".into(),
            serde_json::json!(self.llm_reasoning_effort),
        );
        map.insert("llm_api_key".into(), serde_json::json!(self.llm_api_key));
        map.insert("llm_base_url".into(), serde_json::json!(self.llm_base_url));
        map.insert(
            "llm_configured".into(),
            serde_json::json!(self.llm_configured),
        );
        map.insert("llm_status".into(), serde_json::json!(self.llm_status));
        // Opt-in Presets
        map.insert(
            "balance_preset".into(),
            serde_json::json!(self.balance_preset),
        );
        map.insert(
            "visual_preset".into(),
            serde_json::json!(self.visual_preset),
        );
        map.insert("anisotropy".into(), serde_json::json!(self.anisotropy));
        map.insert("msaa".into(), serde_json::json!(self.msaa));
        map.insert("bloom".into(), serde_json::json!(self.bloom));
        map.insert("smooth_anim".into(), serde_json::json!(self.smooth_anim));
        map.insert(
            "dynamic_shadows".into(),
            serde_json::json!(self.dynamic_shadows),
        );
        map.insert("hud_style".into(), serde_json::json!(self.hud_style));
        map.insert("spatial_hrtf".into(), serde_json::json!(self.spatial_hrtf));
        map.insert("efx_reverb".into(), serde_json::json!(self.efx_reverb));
        map.insert(
            "crosshair_style".into(),
            serde_json::json!(self.crosshair_style),
        );
        map.insert(
            "crosshair_color".into(),
            serde_json::json!(self.crosshair_color),
        );
        map.insert("view_bob".into(), serde_json::json!(self.view_bob));
        map.insert("screen_shake".into(), serde_json::json!(self.screen_shake));
        map.insert(
            "profiler_overlay".into(),
            serde_json::json!(self.profiler_overlay),
        );
        // Bindings
        map.insert("bindings".into(), serde_json::Value::Array(bindings_json));

        let payload = serde_json::Value::Object(map);
        if let Ok(bytes) = serde_json::to_vec_pretty(&payload) {
            let _ = std::fs::create_dir_all(&dir);
            let _ = quake_platform::fs_atomic::write_atomic(&dir.join("preferences.json"), &bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_defaults_have_zero_modern_or_rerelease_bleed() {
        let s = AllSettings::default();
        assert_eq!(s.visual_preset, "classic");
        assert!(!s.geometry_acoustics);
        assert!(!s.q1_enhanced_models);
        assert!(!s.q2_md5_use);
        assert_eq!(s.replacement_images, "0");
        assert_eq!(s.anisotropy, 1.0);
        assert!(!s.msaa);
        assert!(!s.bloom);
        assert!(!s.smooth_anim);
        assert!(!s.dynamic_shadows);
        assert!(!s.spatial_hrtf);
        assert!(!s.efx_reverb);
        assert_eq!(s.hud_style, "native");
        assert_eq!(s.balance_preset, "authentic");
    }

    #[test]
    fn all_settings_full_roundtrip_persistence() {
        let mut s = AllSettings::default();
        s.appearance.crosshair = false;
        s.appearance.crosshair_size = 14.0;
        s.appearance.hud_scale = 1.25;
        s.appearance.text_scale = 1.5;
        s.appearance.menu_scale = 0.85;
        s.appearance.high_contrast = true;
        s.appearance.reduced_flashes = true;
        s.appearance.captions = true;
        s.appearance.typeface = TypefaceMode::from_id("clear");
        s.appearance.color_mode = ColorMode::from_id("deuteranopia");
        s.console_scale = "2".into();
        s.gamma = 1.35;
        s.borderless_fullscreen = true;
        s.custom_width = "1920".into();
        s.custom_height = "1080".into();
        s.vsync = false;
        s.render_worker = true;
        s.renderer_draft = "cpu".into();
        s.audio_environment = "disabled".into();
        s.audio_doppler = "disabled".into();
        s.audio_device = "device:HDMI".into();
        s.audio_sample_rate = 48000;
        s.audio_sample_bits = 8;
        s.audio_channels = 1;
        s.effects_volume = 0.42;
        s.music_volume = 0.33;
        s.geometry_acoustics = true;
        s.music_shuffle = true;
        s.menu_music_track = "music/track05".into();
        s.sensitivity = 6.5;
        s.yaw_percent = 120.0;
        s.pitch_percent = 85.0;
        s.invert_mouse = true;
        s.mouse_acceleration = 0.75;
        s.mouse_smoothing = true;
        s.always_run = false;
        s.look_spring = true;
        s.look_strafe = true;
        s.free_look = false;
        s.controller_vibration = false;
        s.controller_vibration_strength = 0.5;
        s.invert_controller = true;
        s.swap_sticks = true;
        s.controller_turn_speed = 310.0;
        s.controller_look_speed = 180.0;
        s.move_deadzone = 0.25;
        s.look_deadzone = 0.22;
        s.look_curve = 2.5;
        s.trigger_threshold = 0.35;
        s.move_curve = 1.75;
        s.forward_sensitivity = 1.2;
        s.side_sensitivity = 0.9;
        s.move_deadzone_shape = "axial".into();
        s.move_outer_threshold = 0.08;
        s.look_deadzone_shape = "axial".into();
        s.look_outer_threshold = 0.06;
        s.joystick_enabled = true;
        s.joystick_seat = "2".into();
        s.joystick_profile = "windows".into();
        s.joystick_threshold = 0.28;
        s.midi_enabled = true;
        s.midi_seat = "3".into();
        s.midi_device = "2".into();
        s.midi_channel = 5.0;
        s.keyboard_player = "none".into();
        s.controller_player = "1".into();
        s.controller_device = "none".into();
        s.gyro_enabled = true;
        s.gyro_yaw_sensitivity = 2.2;
        s.gyro_pitch_sensitivity = 1.8;
        s.fov = 105.0;
        s.replacement_images = "2".into();
        s.texture_formats = "png".into();
        s.replace_model_skins = false;
        s.replace_sprites = false;
        s.replace_wall_textures = false;
        s.replace_pictures = false;
        s.replace_sky = false;
        s.q1_enhanced_models = true;
        s.q2_md5_load = false;
        s.q2_md5_use = true;
        s.model_distance = "1024".into();
        s.autosave_on_load = false;
        s.draw_gun = false;
        s.simple_items = true;
        s.wall_marks = false;
        s.target_names = false;
        s.weapon_autoswitch = "never".into();
        s.player_name = "Ranger".into();
        s.player_shirt_color = "4".into();
        s.player_pants_color = "11".into();
        s.weapon_hand = "1".into();
        s.language = "french".into();
        s.llm_provider = "other-api".into();
        s.llm_model = "test-model".into();
        s.llm_reasoning_effort = "high".into();
        s.llm_api_key = "sk-test".into();
        s.llm_base_url = "https://example.invalid/v1".into();
        s.llm_configured = true;
        s.llm_status = "ready".into();
        s.balance_preset = "normalized".into();
        s.visual_preset = "modern".into();
        s.anisotropy = 16.0;
        s.msaa = true;
        s.bloom = true;
        s.smooth_anim = true;
        s.dynamic_shadows = true;
        s.hud_style = "minimal".into();
        s.spatial_hrtf = true;
        s.efx_reverb = true;
        s.crosshair_style = "dot".into();
        s.crosshair_color = "cyan".into();
        s.view_bob = 0.5;
        s.screen_shake = 0.25;
        s.profiler_overlay = true;
        s.bind_key("jump", "MOUSE2");

        let tmp =
            std::env::temp_dir().join(format!("quake_settings_roundtrip_{}", std::process::id()));
        let root_str = tmp.to_string_lossy().to_string();
        s.save_to_disk(Some(&root_str));
        let loaded = AllSettings::load_from_disk(Some(&root_str));
        let _ = std::fs::remove_dir_all(&tmp);

        assert_eq!(loaded.appearance.crosshair, s.appearance.crosshair);
        assert_eq!(
            loaded.appearance.crosshair_size,
            s.appearance.crosshair_size
        );
        assert_eq!(loaded.appearance.hud_scale, s.appearance.hud_scale);
        assert_eq!(loaded.appearance.text_scale, s.appearance.text_scale);
        assert_eq!(loaded.appearance.menu_scale, s.appearance.menu_scale);
        assert_eq!(loaded.appearance.high_contrast, s.appearance.high_contrast);
        assert_eq!(
            loaded.appearance.reduced_flashes,
            s.appearance.reduced_flashes
        );
        assert_eq!(loaded.appearance.captions, s.appearance.captions);
        assert_eq!(
            loaded.appearance.typeface.as_id(),
            s.appearance.typeface.as_id()
        );
        assert_eq!(
            loaded.appearance.color_mode.as_id(),
            s.appearance.color_mode.as_id()
        );
        assert_eq!(loaded.console_scale, s.console_scale);
        assert_eq!(loaded.gamma, s.gamma);
        assert_eq!(loaded.borderless_fullscreen, s.borderless_fullscreen);
        assert_eq!(loaded.custom_width, s.custom_width);
        assert_eq!(loaded.custom_height, s.custom_height);
        assert_eq!(loaded.vsync, s.vsync);
        assert_eq!(loaded.render_worker, s.render_worker);
        assert_eq!(loaded.renderer_draft, s.renderer_draft);
        assert_eq!(loaded.audio_environment, s.audio_environment);
        assert_eq!(loaded.audio_doppler, s.audio_doppler);
        assert_eq!(loaded.audio_device, s.audio_device);
        assert_eq!(loaded.audio_sample_rate, s.audio_sample_rate);
        assert_eq!(loaded.audio_sample_bits, s.audio_sample_bits);
        assert_eq!(loaded.audio_channels, s.audio_channels);
        assert_eq!(loaded.effects_volume, s.effects_volume);
        assert_eq!(loaded.music_volume, s.music_volume);
        assert_eq!(loaded.geometry_acoustics, s.geometry_acoustics);
        assert_eq!(loaded.music_shuffle, s.music_shuffle);
        assert_eq!(loaded.menu_music_track, s.menu_music_track);
        assert_eq!(loaded.sensitivity, s.sensitivity);
        assert_eq!(loaded.yaw_percent, s.yaw_percent);
        assert_eq!(loaded.pitch_percent, s.pitch_percent);
        assert_eq!(loaded.invert_mouse, s.invert_mouse);
        assert_eq!(loaded.mouse_acceleration, s.mouse_acceleration);
        assert_eq!(loaded.mouse_smoothing, s.mouse_smoothing);
        assert_eq!(loaded.always_run, s.always_run);
        assert_eq!(loaded.look_spring, s.look_spring);
        assert_eq!(loaded.look_strafe, s.look_strafe);
        assert_eq!(loaded.free_look, s.free_look);
        assert_eq!(loaded.controller_vibration, s.controller_vibration);
        assert_eq!(
            loaded.controller_vibration_strength,
            s.controller_vibration_strength
        );
        assert_eq!(loaded.invert_controller, s.invert_controller);
        assert_eq!(loaded.swap_sticks, s.swap_sticks);
        assert_eq!(loaded.controller_turn_speed, s.controller_turn_speed);
        assert_eq!(loaded.controller_look_speed, s.controller_look_speed);
        assert_eq!(loaded.move_deadzone, s.move_deadzone);
        assert_eq!(loaded.look_deadzone, s.look_deadzone);
        assert_eq!(loaded.look_curve, s.look_curve);
        assert_eq!(loaded.trigger_threshold, s.trigger_threshold);
        assert_eq!(loaded.move_curve, s.move_curve);
        assert_eq!(loaded.forward_sensitivity, s.forward_sensitivity);
        assert_eq!(loaded.side_sensitivity, s.side_sensitivity);
        assert_eq!(loaded.move_deadzone_shape, s.move_deadzone_shape);
        assert_eq!(loaded.move_outer_threshold, s.move_outer_threshold);
        assert_eq!(loaded.look_deadzone_shape, s.look_deadzone_shape);
        assert_eq!(loaded.look_outer_threshold, s.look_outer_threshold);
        assert_eq!(loaded.joystick_enabled, s.joystick_enabled);
        assert_eq!(loaded.joystick_seat, s.joystick_seat);
        assert_eq!(loaded.joystick_profile, s.joystick_profile);
        assert_eq!(loaded.joystick_threshold, s.joystick_threshold);
        assert_eq!(loaded.midi_enabled, s.midi_enabled);
        assert_eq!(loaded.midi_seat, s.midi_seat);
        assert_eq!(loaded.midi_device, s.midi_device);
        assert_eq!(loaded.midi_channel, s.midi_channel);
        assert_eq!(loaded.keyboard_player, s.keyboard_player);
        assert_eq!(loaded.controller_player, s.controller_player);
        assert_eq!(loaded.controller_device, s.controller_device);
        assert_eq!(loaded.gyro_enabled, s.gyro_enabled);
        assert_eq!(loaded.gyro_yaw_sensitivity, s.gyro_yaw_sensitivity);
        assert_eq!(loaded.gyro_pitch_sensitivity, s.gyro_pitch_sensitivity);
        assert_eq!(loaded.fov, s.fov);
        assert_eq!(loaded.replacement_images, s.replacement_images);
        assert_eq!(loaded.texture_formats, s.texture_formats);
        assert_eq!(loaded.replace_model_skins, s.replace_model_skins);
        assert_eq!(loaded.replace_sprites, s.replace_sprites);
        assert_eq!(loaded.replace_wall_textures, s.replace_wall_textures);
        assert_eq!(loaded.replace_pictures, s.replace_pictures);
        assert_eq!(loaded.replace_sky, s.replace_sky);
        assert_eq!(loaded.q1_enhanced_models, s.q1_enhanced_models);
        assert_eq!(loaded.q2_md5_load, s.q2_md5_load);
        assert_eq!(loaded.q2_md5_use, s.q2_md5_use);
        assert_eq!(loaded.model_distance, s.model_distance);
        assert_eq!(loaded.autosave_on_load, s.autosave_on_load);
        assert_eq!(loaded.draw_gun, s.draw_gun);
        assert_eq!(loaded.simple_items, s.simple_items);
        assert_eq!(loaded.wall_marks, s.wall_marks);
        assert_eq!(loaded.target_names, s.target_names);
        assert_eq!(loaded.weapon_autoswitch, s.weapon_autoswitch);
        assert_eq!(loaded.player_name, s.player_name);
        assert_eq!(loaded.player_shirt_color, s.player_shirt_color);
        assert_eq!(loaded.player_pants_color, s.player_pants_color);
        assert_eq!(loaded.weapon_hand, s.weapon_hand);
        assert_eq!(loaded.language, s.language);
        assert_eq!(loaded.llm_provider, s.llm_provider);
        assert_eq!(loaded.llm_model, s.llm_model);
        assert_eq!(loaded.llm_reasoning_effort, s.llm_reasoning_effort);
        assert_eq!(loaded.llm_api_key, s.llm_api_key);
        assert_eq!(loaded.llm_base_url, s.llm_base_url);
        assert_eq!(loaded.llm_configured, s.llm_configured);
        assert_eq!(loaded.llm_status, s.llm_status);
        assert_eq!(loaded.balance_preset, s.balance_preset);
        assert_eq!(loaded.visual_preset, s.visual_preset);
        assert_eq!(loaded.anisotropy, s.anisotropy);
        assert_eq!(loaded.msaa, s.msaa);
        assert_eq!(loaded.bloom, s.bloom);
        assert_eq!(loaded.smooth_anim, s.smooth_anim);
        assert_eq!(loaded.dynamic_shadows, s.dynamic_shadows);
        assert_eq!(loaded.hud_style, s.hud_style);
        assert_eq!(loaded.spatial_hrtf, s.spatial_hrtf);
        assert_eq!(loaded.efx_reverb, s.efx_reverb);
        assert_eq!(loaded.crosshair_style, s.crosshair_style);
        assert_eq!(loaded.crosshair_color, s.crosshair_color);
        assert_eq!(loaded.view_bob, s.view_bob);
        assert_eq!(loaded.screen_shake, s.screen_shake);
        assert_eq!(loaded.profiler_overlay, s.profiler_overlay);
        assert_eq!(loaded.action_for_key("MOUSE2"), Some("jump"));
    }
}
