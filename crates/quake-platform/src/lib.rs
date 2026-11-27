// SPDX-License-Identifier: GPL-2.0-or-later
//! Host platform: paths and native library names.
//! Port of `src/platform/` (paths + `native-libraries.ts` subset).

pub mod freetype;
pub mod freetype_layout;
pub mod fs_atomic;
pub mod input;
pub mod sdl;
pub mod sdl_keys;
pub mod signal_hint;
pub mod theora;

use std::path::{Path, PathBuf};

/// Expands `~` and joins a relative path under `root`.
pub fn expand_path(root: &Path, input: &str) -> PathBuf {
    if let Some(rest) = input.strip_prefix("~/") {
        if let Some(home) = std::env::home_dir() {
            return home.join(rest);
        }
    }
    let path = Path::new(input);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

/// `settingsPath` in `core/files/atomic.ts`: resolve a name under a
/// writable root, failing when the result escapes the directory.
pub fn settings_path(root: &Path, name: &str) -> Result<PathBuf, String> {
    let resolved_root = if root.is_absolute() {
        root.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| format!("Settings path escapes the writable directory: {error}"))?
            .join(root)
    };
    let name_path = Path::new(name);
    let resolved = if name_path.is_absolute() {
        name_path.to_path_buf()
    } else {
        resolved_root.join(name_path)
    };
    let child = match resolved.strip_prefix(&resolved_root) {
        Ok(child) => child,
        Err(_) => return Err("Settings path escapes the writable directory".to_string()),
    };
    if child.as_os_str().is_empty()
        || child
            .components()
            .any(|component| component.as_os_str() == "..")
    {
        return Err("Settings path escapes the writable directory".to_string());
    }
    Ok(resolved)
}

pub fn path_separator_extension(path: &str) -> String {
    match path.rfind('.') {
        Some(index) => path[index + 1..].to_string(),
        None => String::new(),
    }
}

/// Maps a base name to a native library file name.
pub fn native_library_name(base: &str) -> String {
    #[cfg(unix)]
    {
        format!("lib{}.so", base)
    }
    #[cfg(windows)]
    {
        format!("{}.dll", base)
    }
    #[cfg(not(any(unix, windows)))]
    {
        base.to_string()
    }
}

pub use input::{key_for_scancode, KeyCode};
pub use sdl::{SdlStub, SdlSurface};

// ---------------------------------------------------------------------------
// Source input device cvars. Port of `src/input/device-settings.ts`
// (`joystickDefaults`, `inputDeviceCvarNames`).
pub const JOYSTICK_CVAR_DEFAULTS: &[(&str, &str)] = &[
    ("in_mouse", "1"),
    ("in_dgamouse", "1"),
    ("in_subframe", "1"),
    ("in_nograb", "0"),
    ("in_joystick", "0"),
    ("in_debugjoystick", "0"),
    ("joy_threshold", "0.15"),
    ("in_joystickProfile", "linux"),
    ("in_joyBallScale", "0.02"),
    ("in_joystickSeat", "1"),
];

pub const SOURCE_INPUT_CVAR_NAMES: [&str; 10] = [
    "in_mouse",
    "in_dgamouse",
    "in_subframe",
    "in_nograb",
    "in_joystick",
    "in_debugjoystick",
    "joy_threshold",
    "in_joystickProfile",
    "in_joyBallScale",
    "in_joystickSeat",
];

/// `in_joystickProfile` validity (linux or windows).
pub fn joystick_profile_valid(profile: &str) -> bool {
    profile == "linux" || profile == "windows"
}

// ---------------------------------------------------------------------------
// Seat button samples. Port of `src/input/seat.ts` (`ButtonSample`).
#[derive(Clone, Debug, PartialEq)]
pub struct ButtonSample {
    pub action: String,
    pub fraction: f64,
    pub active: bool,
    pub pressed: bool,
}

/// `ButtonSample` constructor (fraction clamped to [0,1]).
pub fn button_sample(action: &str, fraction: f64, pressed: bool) -> ButtonSample {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let clamped = f(fraction).clamp(0.0, 1.0);
    ButtonSample {
        action: action.to_string(),
        fraction: clamped,
        active: clamped > 0.0,
        pressed,
    }
}

/// `SeatInputFocus` kind (game/ui kind set).
pub const SEAT_FOCUS_KINDS: [&str; 2] = ["game", "ui"];

// ---------------------------------------------------------------------------
// Gamepad stick curves. Port of `src/input/gamepad.ts` (`applyStickCurve`,
// `normalizedControllerAxis`, `controllerAxisName`).
pub const CONTROLLER_AXIS_NAMES: [&str; 6] = [
    "left-x",
    "left-y",
    "right-x",
    "right-y",
    "left-trigger",
    "right-trigger",
];

/// `controllerAxisName`.
pub fn controller_axis_name(axis: i64) -> Option<&'static str> {
    if axis < 0 {
        return None;
    }
    CONTROLLER_AXIS_NAMES.get(axis as usize).copied()
}

/// `normalizedControllerAxis`.
pub fn normalized_controller_axis(axis: &str, raw: f64) -> f64 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let min: f64 = if axis.ends_with("trigger") { 0.0 } else { -1.0 };
    min.max(f(raw / 32767.0).min(1.0))
}

/// `applyStickCurve` (axial).
pub fn apply_stick_curve_axial(x: f64, y: f64, deadzone: f64, exponent: f64) -> [f64; 2] {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let apply = |value: f64| {
        let t = (f(value.abs()) - deadzone) / (1.0_f64 - deadzone);
        let span = f(t.clamp(0.0, 1.0));
        value.signum() * span.powf(f(exponent))
    };
    [apply(x), apply(y)]
}

/// `applyStickCurve` (radial).
pub fn apply_stick_curve_radial(
    x: f64,
    y: f64,
    deadzone: f64,
    outer_threshold: f64,
    exponent: f64,
) -> [f64; 2] {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let magnitude = (f(x) * f(x) + f(y) * f(y)).sqrt();
    if f(magnitude) <= f(deadzone) {
        return [0.0, 0.0];
    }
    let denom = 1.0 - deadzone - outer_threshold;
    let scaled = ((magnitude - deadzone) / denom).clamp(0.0, 1.0);
    let scale = f(scaled).powf(f(exponent)) / magnitude;
    [x * scale, y * scale]
}

// ---------------------------------------------------------------------------
// Gyro calibration + BNVIB haptics. Port of `src/input/gamepad.ts`
// (`gyroCalibrationDuration/Samples`) and `src/input/haptics.ts`
// (`bnvibFrequency`, `tactilePathForSound`).
pub const GYRO_CALIBRATION_DURATION_MS: f64 = 2000.0;
pub const GYRO_CALIBRATION_SAMPLES: usize = 64;

/// `bnvibFrequency` (byte -> Hz).
pub fn bnvib_frequency(byte: u8) -> f64 {
    10.0 * 2f64.powf((byte as f64) / 32.0)
}

/// `tactilePathForSound`.
pub fn tactile_path_for_sound(sound: &str) -> Option<String> {
    let path = sound.strip_prefix('#').unwrap_or(sound);
    if !path.ends_with(".wav") || path.len() <= 4 {
        return None;
    }
    Some(format!("tactile/{}.bnvib", &path[..path.len() - 4]))
}

/// Gyro calibration progress (`min(1, elapsed/D, samples/N)`).
pub fn gyro_calibration_progress(elapsed_ms: f64, samples: usize) -> f64 {
    (elapsed_ms / GYRO_CALIBRATION_DURATION_MS)
        .min(samples as f64 / GYRO_CALIBRATION_SAMPLES as f64)
        .min(1.0)
}

// ---------------------------------------------------------------------------
// Mouse tuning/sample. Port of `src/input/mouse.ts` (`defaultMouseTuning`,
// `MouseInput.sample`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouseTuning {
    pub sensitivity: f64,
    pub acceleration: f64,
    pub filter: bool,
    pub yaw: f64,
    pub pitch: f64,
    pub side: f64,
    pub forward: f64,
    pub free_look: bool,
    pub look_spring: bool,
    pub look_strafe: bool,
    pub invert_pitch: bool,
}

pub fn default_mouse_tuning() -> MouseTuning {
    MouseTuning {
        sensitivity: 3.0,
        acceleration: 0.0,
        filter: false,
        yaw: 0.022,
        pitch: 0.022,
        side: 0.8,
        forward: 1.0,
        free_look: true,
        look_spring: false,
        look_strafe: false,
        invert_pitch: false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouseMove {
    pub yaw: f64,
    pub pitch: f64,
    pub side: f64,
    pub forward: f64,
}

/// `MouseInput.sample` (previous must already be captured by caller).
#[allow(clippy::too_many_arguments)]
pub fn mouse_sample(
    raw_x: f64,
    raw_y: f64,
    prev_x: f64,
    prev_y: f64,
    frame_ms: f64,
    strafe: bool,
    mouse_look: bool,
    zoom: f64,
    tuning: &MouseTuning,
    binary32: bool,
) -> MouseMove {
    fn f(v: f64, b: bool) -> f64 {
        if b {
            (v as f32) as f64
        } else {
            v
        }
    }
    let mut x = if tuning.filter {
        f((f(raw_x, binary32) + f(prev_x, binary32)) * 0.5, binary32)
    } else {
        f(raw_x, binary32)
    };
    let mut y = if tuning.filter {
        f((f(raw_y, binary32) + f(prev_y, binary32)) * 0.5, binary32)
    } else {
        f(raw_y, binary32)
    };
    let rate = {
        let xx = f(x * x, binary32);
        let yy = f(y * y, binary32);
        f(xx + yy, binary32).sqrt() / f(frame_ms, binary32)
    };
    let gain = f(
        f(
            tuning.sensitivity + f(rate * tuning.acceleration, binary32),
            binary32,
        ) * zoom,
        binary32,
    );
    x = f(x * gain, binary32);
    y = f(y * gain, binary32);
    let h_strafe = strafe || (tuning.look_strafe && mouse_look);
    let look = mouse_look || tuning.free_look;
    MouseMove {
        yaw: if h_strafe {
            0.0
        } else {
            f(-tuning.yaw * x, binary32)
        },
        side: if h_strafe {
            f(tuning.side * x, binary32)
        } else {
            0.0
        },
        pitch: if !strafe && look {
            f(
                tuning.pitch * y * if tuning.invert_pitch { -1.0 } else { 1.0 },
                binary32,
            )
        } else {
            0.0
        },
        forward: if strafe || !look {
            f(-tuning.forward * y, binary32)
        } else {
            0.0
        },
    }
}

// ---------------------------------------------------------------------------
// Impulse parsing. Port of `src/input/impulse.ts` (`quakeInteger`,
// `parseImpulse`).
fn quake_integer(text: &str) -> i64 {
    let bytes = text.as_bytes();
    let mut offset = if bytes.first() == Some(&b'-') { 1 } else { 0 };
    let sign: i64 = if offset == 1 { -1 } else { 1 };
    let mut value: i64 = 0;
    if bytes.get(offset) == Some(&b'0') && matches!(bytes.get(offset + 1), Some(b'x') | Some(b'X'))
    {
        offset += 2;
        while let Some(&code) = bytes.get(offset) {
            if (48..=57).contains(&code) {
                value = (value << 4) | (code as i64 - 48);
            } else if (97..=102).contains(&code) {
                value = (value << 4) | (code as i64 - 97 + 10);
            } else if (65..=70).contains(&code) {
                value = (value << 4) | (code as i64 - 65 + 10);
            } else {
                break;
            }
            offset += 1;
        }
    } else if bytes.get(offset) == Some(&b'\'') {
        value = bytes.get(offset + 1).map(|c| *c as i64).unwrap_or(0);
    } else {
        while let Some(&code) = bytes.get(offset) {
            if !(48..=57).contains(&code) {
                break;
            }
            value = value * 10 + (code as i64 - 48);
            offset += 1;
        }
    }
    sign * value
}

/// `parseImpulse`.
pub fn parse_impulse(text: &str, dialect: &str) -> f64 {
    match dialect {
        "q1-netquake" | "q1-quakeworld" => (quake_integer(text) & 255) as f64,
        "q2-classic" => {
            let trimmed = text.trim();
            let parsed: f64 = trimmed.parse().unwrap_or(f64::NAN);
            if parsed.is_nan() {
                0.0
            } else {
                (parsed as i64 & 255) as f64
            }
        }
        _ => text.trim().parse::<f64>().unwrap_or(f64::NAN),
    }
}

// ---------------------------------------------------------------------------
// MIDI + mouse setting declarations. Port of `src/input/device-settings.ts`
// (`midiDefaults`) and `src/input/mouse-settings.ts` (setting names).
pub const MIDI_CVAR_DEFAULTS: &[(&str, &str)] = &[
    ("in_midi", "0"),
    ("in_midiport", "1"),
    ("in_midichannel", "1"),
    ("in_mididevice", "0"),
    ("in_midiseat", "1"),
];

/// All input device cvar names (midi + joystick).
pub const INPUT_DEVICE_CVAR_NAMES: usize = 15;

/// Mouse setting declaration names (in declaration order).
pub const MOUSE_SETTING_NAMES: [&str; 10] = [
    "sensitivity",
    "cl_mouseAccel",
    "m_filter",
    "m_yaw",
    "m_pitch",
    "m_side",
    "m_forward",
    "lookspring",
    "lookstrafe",
    "freelook",
];

/// Center-view cvar defaults (`v_centerspeed`, `v_centermove`).
pub const CENTER_VIEW_DEFAULTS: &[(&str, &str)] =
    &[("v_centerspeed", "500"), ("v_centermove", "0.15")];

// ---------------------------------------------------------------------------
// Key names. Port of `src/core/key-codes.ts` + `src/input/keys.ts`.
/// Named key lookup (`stringToKeynum` name table).
pub fn named_key_num(lower_name: &str) -> Option<i64> {
    let named: &[(&str, i64)] = &[
        ("tab", 9),
        ("enter", 13),
        ("escape", 27),
        ("space", 32),
        ("backspace", 127),
        ("uparrow", 132),
        ("downarrow", 133),
        ("leftarrow", 134),
        ("rightarrow", 135),
        ("alt", 136),
        ("ctrl", 137),
        ("shift", 138),
        ("command", 128),
        ("capslock", 129),
        ("ins", 139),
        ("del", 140),
        ("pgdn", 141),
        ("pgup", 142),
        ("home", 143),
        ("end", 144),
        ("mwheelup", 184),
        ("mwheeldown", 183),
        ("kp_home", 160),
        ("kp_uparrow", 161),
        ("kp_pgup", 162),
        ("kp_leftarrow", 163),
        ("kp_5", 164),
        ("kp_rightarrow", 165),
        ("kp_end", 166),
        ("kp_downarrow", 167),
        ("kp_pgdn", 168),
        ("kp_enter", 169),
        ("kp_ins", 170),
        ("kp_del", 171),
        ("kp_slash", 172),
        ("kp_minus", 173),
        ("kp_plus", 174),
        ("kp_numlock", 175),
        ("kp_star", 176),
        ("kp_equals", 177),
        ("pause", 131),
        ("semicolon", 59),
    ];
    if let Some((_, n)) = named.iter().find(|(name, _)| *name == lower_name) {
        return Some(*n);
    }
    // F1..F12 / MOUSE1-5 / JOY1-32 / AUX1-32.
    if let Some(rest) = lower_name.strip_prefix('f') {
        if let Ok(n) = rest.parse::<i64>() {
            if (1..=12).contains(&n) {
                return Some(144 + n);
            }
        }
    }
    if let Some(rest) = lower_name.strip_prefix("mouse") {
        if let Ok(n) = rest.parse::<i64>() {
            if (1..=5).contains(&n) {
                return Some(177 + n);
            }
        }
    }
    if let Some(rest) = lower_name.strip_prefix("joy") {
        if let Ok(n) = rest.parse::<i64>() {
            if (1..=32).contains(&n) {
                return Some(184 + n);
            }
        }
    }
    if let Some(rest) = lower_name.strip_prefix("aux") {
        if let Ok(n) = rest.parse::<i64>() {
            if (1..=16).contains(&n) {
                return Some(216 + n);
            }
            if (17..=32).contains(&n) {
                return Some(256 + n - 17);
            }
        }
    }
    None
}

/// `stringToKeynum` (no `sourceCommandText` push; caller trims case).
pub fn string_to_keynum(value: &str) -> i64 {
    let text = value;
    if text.is_empty() {
        return -1;
    }
    if text.len() == 1 {
        let byte = text.as_bytes()[0] as i64;
        return if byte < 128 { byte } else { byte - 256 };
    }
    if text.starts_with("0x") && text.len() == 4 {
        let nibble = |code: u8| -> i64 {
            if (48..=57).contains(&code) {
                (code - 48) as i64
            } else if (97..=102).contains(&code) {
                (code - 87) as i64
            } else {
                0
            }
        };
        let bytes = text.as_bytes();
        return nibble(bytes[2]) * 16 + nibble(bytes[3]);
    }
    named_key_num(&text.to_lowercase()).unwrap_or(-1)
}

/// `keynumToString`.
pub fn keynum_to_string(key: i64) -> String {
    if key == -1 {
        return "<KEY NOT FOUND>".to_string();
    }
    if !(0..=271).contains(&key) {
        return "<OUT OF RANGE>".to_string();
    }
    if key > 32 && key < 127 && key != 34 && key != 59 {
        return char::from_u32(key as u32)
            .map(|c| c.to_string())
            .unwrap_or_default();
    }
    // Reverse lookup against the name table.
    let table: &[(&str, i64)] = &[
        ("TAB", 9),
        ("ENTER", 13),
        ("ESCAPE", 27),
        ("SPACE", 32),
        ("BACKSPACE", 127),
        ("UPARROW", 132),
        ("DOWNARROW", 133),
        ("LEFTARROW", 134),
        ("RIGHTARROW", 135),
        ("ALT", 136),
        ("CTRL", 137),
        ("SHIFT", 138),
        ("COMMAND", 128),
        ("CAPSLOCK", 129),
        ("INS", 139),
        ("DEL", 140),
        ("PGDN", 141),
        ("PGUP", 142),
        ("HOME", 143),
        ("END", 144),
        ("MWHEELUP", 184),
        ("MWHEELDOWN", 183),
        ("KP_HOME", 160),
        ("KP_UPARROW", 161),
        ("KP_PGUP", 162),
        ("KP_LEFTARROW", 163),
        ("KP_5", 164),
        ("KP_RIGHTARROW", 165),
        ("KP_END", 166),
        ("KP_DOWNARROW", 167),
        ("KP_PGDN", 168),
        ("KP_ENTER", 169),
        ("KP_INS", 170),
        ("KP_DEL", 171),
        ("KP_SLASH", 172),
        ("KP_MINUS", 173),
        ("KP_PLUS", 174),
        ("KP_NUMLOCK", 175),
        ("KP_STAR", 176),
        ("KP_EQUALS", 177),
        ("PAUSE", 131),
        ("SEMICOLON", 59),
    ];
    if let Some((name, _)) = table.iter().find(|(_, n)| *n == key) {
        return name.to_string();
    }
    if (145..=156).contains(&key) {
        return format!("F{}", key - 144);
    }
    if (178..=182).contains(&key) {
        return format!("MOUSE{}", key - 177);
    }
    if (185..=216).contains(&key) {
        return format!("JOY{}", key - 184);
    }
    if (217..=232).contains(&key) {
        return format!("AUX{}", key - 216);
    }
    if (256..=271).contains(&key) {
        return format!("AUX{}", key - 256 + 17);
    }
    format!("0x{key:02x}")
}

/// `quakeMouseButton` / `physicalMouseButton` (swap 2/3).
pub fn quake_mouse_button(physical: i64) -> i64 {
    match physical {
        2 => 3,
        3 => 2,
        other => other,
    }
}

/// `physicalMouseButton` (identical to quakeMouseButton).
pub fn physical_mouse_button(quake: i64) -> i64 {
    quake_mouse_button(quake)
}

// ---------------------------------------------------------------------------
// Source key numbers + wheel commands. Port of `src/input/bindings.ts`
// (`sourceKeyNumber`, `canonicalWheelCommand`, `defaultBindings`).
pub fn source_key_number(key: i64, family: &str) -> Option<i64> {
    if family == "q3" {
        return if (0..=255).contains(&key) {
            Some(key)
        } else {
            None
        };
    }
    if key < 128 {
        return Some(key);
    }
    if (132..=138).contains(&key) {
        return Some(key - 4);
    }
    if (139..=144).contains(&key) {
        return Some(key + 8);
    }
    if (145..=156).contains(&key) {
        return Some(key - 10);
    }
    if key == 131 {
        return Some(255);
    }
    if (178..=180).contains(&key) {
        return Some(key - 178 + 200);
    }
    if (185..=188).contains(&key) {
        return Some(key - 185 + 203);
    }
    if (217..=232).contains(&key) {
        return Some(key - 217 + 207);
    }
    if (256..=271).contains(&key) {
        return Some(key - 256 + 223);
    }
    if key == 184 {
        return Some(if family == "q2" { 240 } else { 239 });
    }
    if key == 183 {
        return Some(if family == "q2" { 239 } else { 240 });
    }
    if family == "q2" && (160..=174).contains(&key) {
        return Some(key);
    }
    None
}

/// `canonicalWheelCommand`.
pub fn canonical_wheel_command(text: &str) -> String {
    const WHEEL: &[(&str, &str)] = &[
        ("weaponwheel", "weapons"),
        ("wheel", "weapons"),
        ("powerupwheel", "powerups"),
        ("wheel2", "powerups"),
    ];
    let command = text.trim().to_lowercase();
    let prefix = command.chars().next().unwrap_or(' ');
    if prefix != '+' && prefix != '-' {
        return text.to_string();
    }
    match WHEEL.iter().find(|(name, _)| *name == &command[1..]) {
        Some((_, m)) if *m == "weapons" => format!("{prefix}weaponwheel"),
        Some(_) => format!("{prefix}powerupwheel"),
        None => text.to_string(),
    }
}

/// `defaultBindings` name/command pairs (weapon bindings appended by caller).
pub fn default_binding_pairs(dialect: &str) -> Vec<(&'static str, &'static str)> {
    let q1 = dialect.starts_with("q1");
    vec![
        ("w", "+forward"),
        ("s", "+back"),
        ("a", "+moveleft"),
        ("d", "+moveright"),
        ("SPACE", if q1 { "+jump" } else { "+moveup" }),
        ("CTRL", "+movedown"),
        ("SHIFT", "+speed"),
        ("MOUSE1", "+attack"),
        ("TAB", "+scores"),
        ("MWHEELUP", "weapprev"),
        ("MWHEELDOWN", "weapnext"),
        ("q", "+weaponwheel"),
        ("GAMEPAD_RIGHT_TRIGGER", "+attack"),
        ("GAMEPAD_A_BUTTON", if q1 { "+jump" } else { "+moveup" }),
        ("GAMEPAD_B_BUTTON", "+movedown"),
        ("GAMEPAD_X_BUTTON", "+use"),
        ("GAMEPAD_LEFT_SHOULDER", "weapprev"),
        ("GAMEPAD_RIGHT_SHOULDER", "weapnext"),
        ("GAMEPAD_BACK", "+scores"),
    ]
}

// ---------------------------------------------------------------------------
// Input router validation. Port of `src/input/router.ts` (duplicate seat +
// keyboard-seat publish gates).
/// Duplicate seat ids are rejected (O(n^2) pairwise check).
pub fn router_duplicates(routes: &[i64]) -> bool {
    for i in 0..routes.len() {
        for j in 0..i {
            if routes[j] == routes[i] {
                return true;
            }
        }
    }
    false
}

/// Keyboard seat must be one of the published routes.
pub fn keyboard_seat_published(keyboard: Option<i64>, routes: &[i64]) -> bool {
    keyboard.map(|key| routes.contains(&key)).unwrap_or(true)
}

/// Retained seats must be distinct current seats.
pub fn retain_seats_valid(retained: &[i64], current: &[i64]) -> bool {
    if retained.iter().any(|seat| !current.contains(seat)) {
        return false;
    }
    for i in 0..retained.len() {
        for j in 0..i {
            if retained[j] == retained[i] {
                return false;
            }
        }
    }
    true
}

// ---------------------------------------------------------------------------
// Input buttons. Port of `src/input/buttons.ts` (`InputButton.sample`).
/// Q1 press fraction: both impulses -> 0.75 (active) / 0.25 (up);
/// down only -> 0.5 / 0; active only -> 1.
pub fn q1_button_fraction(impulse_down: bool, impulse_up: bool, active: bool) -> f64 {
    if impulse_down && impulse_up {
        if active {
            0.75
        } else {
            0.25
        }
    } else if impulse_down {
        if active {
            0.5
        } else {
            0.0
        }
    } else if active {
        1.0
    } else {
        0.0
    }
}

/// Q2/Q3 sampled value clamp (Q3 fround before division).
pub fn input_button_value(milliseconds: f64, frame_ms: f64, q3: bool) -> f64 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    if frame_ms == 0.0 {
        return 0.0;
    }
    let value = if q3 {
        f(f(milliseconds) / f(frame_ms))
    } else {
        milliseconds / frame_ms
    };
    value.clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------
// Source joystick. Port of `src/input/source-joystick.ts`
// (`sdlJoystickAxes`).
/// Axis bitmask for up to 16 axes (bit 2*i = negative, 2*i+1 = positive).
pub fn sdl_joystick_axes(values: &[i16], threshold: f64) -> i64 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let mut axes: i64 = 0;
    for (index, value) in values.iter().take(16).enumerate() {
        let fraction = f((*value as f64) / 32767.0);
        if fraction < -threshold {
            axes |= 1 << (index * 2);
        } else if fraction > threshold {
            axes |= 1 << (index * 2 + 1);
        }
    }
    axes
}

// ---------------------------------------------------------------------------
// Source MIDI. Port of `src/input/source-midi.ts` (note->key mapping).
/// Note key: `note - 60 + Aux1 (217)`, valid in [217, 255].
pub fn midi_note_key(note: i64) -> Option<i64> {
    let key = note - 60 + 217;
    if (217..=255).contains(&key) {
        Some(key)
    } else {
        None
    }
}

/// Channel check: `(status & 0x0f) + 1 == channel`.
pub fn midi_channel_match(status: u8, channel: i64) -> bool {
    ((status & 0x0f) as i64) + 1 == channel
}

// ---------------------------------------------------------------------------
// QVM input mapping. Port of `src/app/bootstrap/q3-client/qvm-scalars.ts`
// (`actionCommands`, `physical`).
pub const KEY_MOUSE1: i64 = 178;
pub const KEY_MOUSE5: i64 = 182;
pub const PHYS_MOUSE_BUTTON: u8 = 1;
pub const PHYS_KEY: u8 = 2;

/// Action -> console command table.
pub fn action_command(action: &str) -> Option<&'static str> {
    match action {
        "attack" => Some("+attack"),
        "jump" | "move-up" => Some("+moveup"),
        "forward" => Some("+forward"),
        "back" => Some("+back"),
        "move-left" => Some("+moveleft"),
        "move-right" => Some("+moveright"),
        "move-down" | "crouch" => Some("+movedown"),
        "use" => Some("+use"),
        "walk" => Some("+speed"),
        "scores" => Some("+scores"),
        "next-weapon" => Some("weapnext"),
        "previous-weapon" => Some("weapprev"),
        "menu" => Some("togglemenu"),
        _ => None,
    }
}

/// Physical kind for keycode: (kind, mouse-button-or-key).
pub fn physical_for_key(key: i64) -> (u8, i64) {
    if (KEY_MOUSE1..=KEY_MOUSE5).contains(&key) {
        (
            PHYS_MOUSE_BUTTON,
            physical_mouse_button(key - KEY_MOUSE1 + 1),
        )
    } else {
        (PHYS_KEY, key)
    }
}

/// Keycode for physical input.
pub fn key_for_physical(kind: u8, button_or_key: i64) -> i64 {
    if kind == PHYS_MOUSE_BUTTON {
        KEY_MOUSE1 + quake_mouse_button(button_or_key) - 1
    } else {
        button_or_key
    }
}

pub mod controller;
pub mod controller_native;
pub mod gl;
pub mod gl_framebuffers;
pub mod ipx_host;
pub mod sdl_audio_device;
pub mod sdl_audio_native;
pub mod sdl_native;
pub mod sdl_render_context;
pub mod vorbis_native;
