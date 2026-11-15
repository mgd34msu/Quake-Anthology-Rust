// SPDX-License-Identifier: GPL-2.0-or-later
//! Seat document validation.
//! Pure core of the seat validators in `src/settings/config.ts`:
//! input-action vocabulary, controller GUID, gyro device identity,
//! and rumble strength. Full document parsing stays host-side
//! (it needs the gamepad/mouse tuning types).

/// Input action vocabulary.
pub const INPUT_ACTIONS: &[&str] = &[
    "attack",
    "jump",
    "forward",
    "back",
    "move-left",
    "move-right",
    "move-up",
    "move-down",
    "use",
    "crouch",
    "walk",
    "scores",
    "next-weapon",
    "previous-weapon",
    "menu",
];

pub fn valid_input_action(action: &str) -> bool {
    INPUT_ACTIONS.contains(&action)
}

/// Controller GUID: 32 hexadecimal digits (any case).
pub fn valid_controller_guid(guid: &str) -> bool {
    guid.len() == 32 && guid.chars().all(|c| c.is_ascii_hexdigit())
}

/// Gyro device identity: lowercase-hex GUID plus a 1..=256 serial
/// without NUL.
pub fn valid_gyro_identity(guid: &str, serial: &str) -> bool {
    guid.len() == 32
        && guid.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        && !serial.is_empty()
        && serial.len() <= 256
        && !serial.contains('\0')
}

/// Vibration strength 0..=1 (default 1 when absent).
pub fn validate_rumble_strength(value: Option<f64>) -> Result<f64, String> {
    let result = value.unwrap_or(1.0);
    if !(0.0..=1.0).contains(&result) || !result.is_finite() {
        return Err("Vibration strength must be between zero and one".to_string());
    }
    Ok(result)
}

use quake_contracts::ui::ControllerAxis;
use serde_json::Value;

use crate::gamepad::{
    validate_gamepad_tuning, GamepadTuning, GyroTuning, StickCurve,
};
use crate::mouse::MouseTuning;

/// Physical input shape (`PhysicalInput`).
#[derive(Clone, Debug, PartialEq)]
pub enum PhysicalInput {
    Key { code: i64 },
    MouseButton { button: i64 },
    ControllerButton { device: i64, button: i64 },
    ControllerAxis { device: i64, axis: ControllerAxis, direction: String },
}

/// Binding target shape (`InputBindingTarget`).
#[derive(Clone, Debug, PartialEq)]
pub enum BindingTarget {
    Action { action: String },
    Command { text: String },
}

/// One input binding (`InputBinding`).
#[derive(Clone, Debug, PartialEq)]
pub struct InputBinding {
    pub input: PhysicalInput,
    pub target: BindingTarget,
}

/// Controller selection (`ControllerSelection`).
#[derive(Clone, Debug, PartialEq)]
pub enum ControllerSelection {
    Automatic,
    None,
    Device { guid: String, ordinal: i64 },
    Serial { guid: String, serial: String },
}

/// `SeatSettings` in `src/settings/config.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SeatSettings {
    pub bindings: Vec<InputBinding>,
    pub gamepad: GamepadTuning,
    pub mouse: MouseTuning,
    pub always_run: Option<bool>,
    pub history: Vec<String>,
    pub rumble: bool,
    pub rumble_strength: Option<f64>,
    pub controller: ControllerSelection,
}

/// `GlobalInputTuning` in `src/settings/config.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct GlobalInputTuning {
    pub mouse: MouseTuning,
    pub always_run: Option<bool>,
    pub rumble: bool,
    pub rumble_strength: Option<f64>,
}

fn record(value: &Value) -> Result<&serde_json::Map<String, Value>, String> {
    value
        .as_object()
        .ok_or_else(|| "Expected a settings object".to_string())
}

fn number_field(value: &Value) -> Result<f64, String> {
    match value.as_f64() {
        Some(n) if n.is_finite() => Ok(n),
        _ => Err("Expected a finite settings number".to_string()),
    }
}

fn natural_field(value: &Value) -> Result<i64, String> {
    let n = number_field(value)?;
    if n.fract() != 0.0 || n < 0.0 || n > 9_007_199_254_740_991.0 {
        return Err("Expected a nonnegative settings integer".to_string());
    }
    Ok(n as i64)
}

fn boolean_field(value: &Value) -> Result<bool, String> {
    value
        .as_bool()
        .ok_or_else(|| "Expected a settings boolean".to_string())
}

fn string_field(value: &Value) -> Result<String, String> {
    value
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| "Expected settings text".to_string())
}

fn strings_field(value: &Value) -> Result<Vec<String>, String> {
    let Some(items) = value.as_array() else {
        return Err("Expected a settings list".to_string());
    };
    items.iter().map(string_field).collect()
}

fn rumble_strength_field(value: Option<&Value>) -> Result<Option<f64>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let result = number_field(value)?;
    if result < 0.0 || result > 1.0 {
        return Err("Vibration strength must be between zero and one".to_string());
    }
    Ok(Some(result))
}

fn curve_field(value: &Value) -> Result<StickCurve, String> {
    let input = record(value)?;
    let deadzone = number_field(&input["deadzone"])?;
    let exponent = number_field(&input["exponent"])?;
    match input["kind"].as_str() {
        Some("radial") => Ok(StickCurve::Radial {
            deadzone,
            outer_threshold: number_field(&input["outerThreshold"])?,
            exponent,
        }),
        Some("axial") => Ok(StickCurve::Axial { deadzone, exponent }),
        _ => Err("Unknown stick curve".to_string()),
    }
}

fn gamepad_field(value: &Value) -> Result<GamepadTuning, String> {
    let input = record(value)?;
    let gyro = record(&input["gyro"])?;
    let yaw_axis = gyro["yawAxis"].as_str().ok_or_else(|| "Unknown gyro yaw axis".to_string())?;
    if yaw_axis != "y" && yaw_axis != "z" {
        return Err("Unknown gyro yaw axis".to_string());
    }
    let tuning = GamepadTuning {
        move_curve: curve_field(&input["move"])?,
        look_curve: curve_field(&input["look"])?,
        swap_sticks: boolean_field(&input["swapSticks"])?,
        yaw_degrees_per_second: number_field(&input["yawDegreesPerSecond"])?,
        pitch_degrees_per_second: number_field(&input["pitchDegreesPerSecond"])?,
        invert_pitch: boolean_field(&input["invertPitch"])?,
        forward_sensitivity: number_field(&input["forwardSensitivity"])?,
        side_sensitivity: number_field(&input["sideSensitivity"])?,
        trigger_threshold: number_field(&input["triggerThreshold"])?,
        gyro: GyroTuning {
            enabled: boolean_field(&gyro["enabled"])?,
            yaw_sensitivity: number_field(&gyro["yawSensitivity"])?,
            pitch_sensitivity: number_field(&gyro["pitchSensitivity"])?,
            yaw_axis_z: yaw_axis == "z",
        },
    };
    validate_gamepad_tuning(&tuning).map_err(|_| "Invalid gamepad tuning".to_string())?;
    Ok(tuning)
}

fn mouse_field(value: &Value) -> Result<MouseTuning, String> {
    let input = record(value)?;
    let optional_bool = |key: &str| -> Result<bool, String> {
        match input.get(key) {
            None => Ok(false),
            Some(value) => boolean_field(value),
        }
    };
    Ok(MouseTuning {
        sensitivity: number_field(&input["sensitivity"])?,
        acceleration: number_field(&input["acceleration"])?,
        filter: boolean_field(&input["filter"])?,
        yaw: number_field(&input["yaw"])?,
        pitch: number_field(&input["pitch"])?,
        side: number_field(&input["side"])?,
        forward: number_field(&input["forward"])?,
        look_spring: optional_bool("lookSpring")?,
        look_strafe: optional_bool("lookStrafe")?,
        free_look: boolean_field(&input["freeLook"])?,
        invert_pitch: boolean_field(&input["invertPitch"])?,
    })
}

fn axis_field(value: &Value) -> Result<ControllerAxis, String> {
    match value.as_str() {
        Some("left-x") => Ok(ControllerAxis::LeftX),
        Some("left-y") => Ok(ControllerAxis::LeftY),
        Some("right-x") => Ok(ControllerAxis::RightX),
        Some("right-y") => Ok(ControllerAxis::RightY),
        Some("left-trigger") => Ok(ControllerAxis::LeftTrigger),
        Some("right-trigger") => Ok(ControllerAxis::RightTrigger),
        _ => Err("Unknown controller axis".to_string()),
    }
}

fn physical_field(value: &Value) -> Result<PhysicalInput, String> {
    let input = record(value)?;
    match input["kind"].as_str() {
        Some("key") => Ok(PhysicalInput::Key { code: natural_field(&input["code"])? }),
        Some("mouse-button") => Ok(PhysicalInput::MouseButton { button: natural_field(&input["button"])? }),
        Some("controller-button") => Ok(PhysicalInput::ControllerButton {
            device: natural_field(&input["device"])?,
            button: natural_field(&input["button"])?,
        }),
        Some("controller-axis") => {
            let direction = input["direction"].as_str().ok_or_else(|| "Unknown axis direction".to_string())?;
            if direction != "positive" && direction != "negative" {
                return Err("Unknown axis direction".to_string());
            }
            Ok(PhysicalInput::ControllerAxis {
                device: natural_field(&input["device"])?,
                axis: axis_field(&input["axis"])?,
                direction: direction.to_string(),
            })
        }
        _ => Err("Unknown binding input".to_string()),
    }
}

fn target_field(value: &Value) -> Result<BindingTarget, String> {
    let input = record(value)?;
    match input["kind"].as_str() {
        Some("action") => {
            let action = input["action"].as_str().unwrap_or("");
            if !valid_input_action(action) {
                return Err("Unknown input action".to_string());
            }
            Ok(BindingTarget::Action { action: action.to_string() })
        }
        Some("command") => Ok(BindingTarget::Command { text: string_field(&input["text"])? }),
        _ => Err("Unknown binding target".to_string()),
    }
}

fn controller_field(value: &Value) -> Result<ControllerSelection, String> {
    let input = record(value)?;
    match input["kind"].as_str() {
        Some("automatic") => Ok(ControllerSelection::Automatic),
        Some("none") => Ok(ControllerSelection::None),
        Some("device") => {
            let guid = string_field(&input["guid"])?;
            if !valid_controller_guid(&guid) {
                return Err("Controller GUID requires 32 hexadecimal digits".to_string());
            }
            Ok(ControllerSelection::Device { guid, ordinal: natural_field(&input["ordinal"])? })
        }
        Some("serial") => {
            let guid = string_field(&input["guid"])?;
            if !valid_controller_guid(&guid) {
                return Err("Controller GUID requires 32 hexadecimal digits".to_string());
            }
            Ok(ControllerSelection::Serial { guid, serial: string_field(&input["serial"])? })
        }
        _ => Err("Unknown controller selection".to_string()),
    }
}

/// `parseSeatSettings` in `src/settings/config.ts`.
pub fn parse_seat_settings(value: &Value) -> Result<SeatSettings, String> {
    let input = record(value)?;
    if input.get("version").and_then(Value::as_i64) != Some(1) {
        return Err("Unsupported seat settings document".to_string());
    }
    let Some(bindings) = input.get("bindings").and_then(Value::as_array) else {
        return Err("Unsupported seat settings document".to_string());
    };
    let mut parsed_bindings = Vec::with_capacity(bindings.len());
    for item in bindings {
        let binding = record(item)?;
        parsed_bindings.push(InputBinding {
            input: physical_field(&binding["input"])?,
            target: target_field(&binding["target"])?,
        });
    }
    Ok(SeatSettings {
        bindings: parsed_bindings,
        gamepad: gamepad_field(&input["gamepad"])?,
        mouse: mouse_field(&input["mouse"])?,
        always_run: input.get("alwaysRun").map(boolean_field).transpose()?,
        history: strings_field(&input["history"])?,
        rumble: boolean_field(&input["rumble"])?,
        rumble_strength: rumble_strength_field(input.get("rumbleStrength"))?,
        controller: controller_field(&input["controller"])?,
    })
}

/// `GyroProfileIdentity` in `src/settings/config.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum GyroProfileIdentity {
    Seat,
    Device { guid: String, serial: String },
}

/// `GyroProfile` in `src/settings/config.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct GyroProfile {
    pub identity: GyroProfileIdentity,
    pub tuning: GyroTuning,
}

/// `parseGyroProfile` in `src/settings/config.ts`.
pub fn parse_gyro_profile(value: &Value) -> Result<GyroProfile, String> {
    let input = record(value)?;
    if input.get("version").and_then(Value::as_i64) != Some(1) {
        return Err("Unsupported gyro settings version".to_string());
    }
    let identity = record(&input["identity"])?;
    let key = match identity["kind"].as_str() {
        Some("seat") => GyroProfileIdentity::Seat,
        Some("device") => {
            let guid = string_field(&identity["guid"])?;
            let serial = string_field(&identity["serial"])?;
            if !valid_gyro_identity(&guid, &serial) {
                return Err("Invalid gyro device identity".to_string());
            }
            GyroProfileIdentity::Device { guid, serial }
        }
        _ => return Err("Unknown gyro profile identity".to_string()),
    };
    let tuning = record(&input["tuning"])?;
    let yaw_axis = tuning["yawAxis"].as_str().ok_or_else(|| "Unknown gyro yaw axis".to_string())?;
    if yaw_axis != "y" && yaw_axis != "z" {
        return Err("Unknown gyro yaw axis".to_string());
    }
    Ok(GyroProfile {
        identity: key,
        tuning: GyroTuning {
            enabled: boolean_field(&tuning["enabled"])?,
            yaw_sensitivity: number_field(&tuning["yawSensitivity"])?,
            pitch_sensitivity: number_field(&tuning["pitchSensitivity"])?,
            yaw_axis_z: yaw_axis == "z",
        },
    })
}

/// `parseGlobalInputTuning` in `src/settings/config.ts`.
pub fn parse_global_input_tuning(value: &Value) -> Result<GlobalInputTuning, String> {
    let input = record(value)?;
    if input.get("version").and_then(Value::as_i64) != Some(1) {
        return Err("Unsupported global input tuning document".to_string());
    }
    Ok(GlobalInputTuning {
        mouse: mouse_field(&input["mouse"])?,
        always_run: input.get("alwaysRun").map(boolean_field).transpose()?,
        rumble: boolean_field(&input["rumble"])?,
        rumble_strength: rumble_strength_field(input.get("rumbleStrength"))?,
    })
}

/// Gyro yaw axis.
pub fn valid_yaw_axis(axis: &str) -> bool {
    axis == "y" || axis == "z"
}

#[cfg(test)]
mod seat_settings_tests {
    use super::*;

    #[test]
    fn actions() {
        assert!(valid_input_action("jump"));
        assert!(valid_input_action("next-weapon"));
        assert!(!valid_input_action("fly"));
        assert_eq!(INPUT_ACTIONS.len(), 15);
    }

    #[test]
    fn identities() {
        assert!(valid_controller_guid("0123456789abcdef0123456789abcdef"));
        assert!(valid_controller_guid("0123456789ABCDEF0123456789abcdef"));
        assert!(!valid_controller_guid("xyz"));
        assert!(valid_gyro_identity("0123456789abcdef0123456789abcdef", "ser-1"));
        assert!(!valid_gyro_identity("0123456789ABCDEF0123456789abcdef", "ser-1"));
        assert!(!valid_gyro_identity("0123456789abcdef0123456789abcdef", ""));
        assert!(!valid_gyro_identity("0123456789abcdef0123456789abcdef", "a\0b"));
        assert!(!valid_gyro_identity("0123456789abcdef0123456789abcdef", &"x".repeat(257)));
    }

    #[test]
    fn rumble() {
        assert_eq!(validate_rumble_strength(None), Ok(1.0));
        assert_eq!(validate_rumble_strength(Some(0.5)), Ok(0.5));
        assert_eq!(validate_rumble_strength(Some(0.0)), Ok(0.0));
        assert_eq!(validate_rumble_strength(Some(1.0)), Ok(1.0));
        assert!(validate_rumble_strength(Some(1.5)).is_err());
        assert!(validate_rumble_strength(Some(-0.1)).is_err());
        assert!(valid_yaw_axis("y"));
        assert!(!valid_yaw_axis("x"));
    }

    fn fixture_seat() -> serde_json::Value {
        serde_json::json!({
            "version": 1,
            "bindings": [{
                "input": {"kind": "key", "code": 32},
                "target": {"kind": "action", "action": "jump"}
            }],
            "gamepad": {
                "move": {"kind": "radial", "deadzone": 0.175, "exponent": 2.0, "outerThreshold": 0.02},
                "look": {"kind": "axial", "deadzone": 0.175, "exponent": 2.0},
                "swapSticks": false,
                "yawDegreesPerSecond": 240.0,
                "pitchDegreesPerSecond": 130.0,
                "invertPitch": false,
                "forwardSensitivity": 1.0,
                "sideSensitivity": 1.0,
                "triggerThreshold": 0.2,
                "gyro": {"enabled": false, "yawAxis": "y", "yawSensitivity": 1.0, "pitchSensitivity": 1.0}
            },
            "mouse": {
                "sensitivity": 3.0, "acceleration": 0.0, "filter": false,
                "yaw": 0.022, "pitch": 0.022, "side": 0.8, "forward": 1.0,
                "freeLook": true, "invertPitch": false
            },
            "history": ["maps/bsp1.bsp"],
            "rumble": true,
            "controller": {"kind": "none"}
        })
    }

    #[test]
    fn seat_document_roundtrip_shape() {
        let seat = parse_seat_settings(&fixture_seat()).unwrap();
        assert_eq!(seat.bindings.len(), 1);
        assert_eq!(seat.bindings[0].input, PhysicalInput::Key { code: 32 });
        assert_eq!(seat.bindings[0].target, BindingTarget::Action { action: "jump".to_string() });
        assert_eq!(seat.history, vec!["maps/bsp1.bsp".to_string()]);
        assert!(seat.rumble);
        assert_eq!(seat.rumble_strength, None);
    }

    #[test]
    fn seat_rejects_wrong_version() {
        let mut value = fixture_seat();
        value["version"] = serde_json::json!(2);
        assert!(parse_seat_settings(&value).is_err());
    }

    #[test]
    fn gyro_profile_parse() {
        let value = serde_json::json!({
            "version": 1,
            "identity": {"kind": "device", "guid": "0123456789abcdef0123456789abcdef", "serial": "ser-1"},
            "tuning": {"enabled": true, "yawAxis": "z", "yawSensitivity": 1.5, "pitchSensitivity": 0.5}
        });
        let profile = parse_gyro_profile(&value).unwrap();
        match profile.identity {
            GyroProfileIdentity::Device { guid, serial } => {
                assert_eq!(guid, "0123456789abcdef0123456789abcdef");
                assert_eq!(serial, "ser-1");
            }
            other => panic!("unexpected identity {other:?}"),
        }
        assert!(profile.tuning.yaw_axis_z);
        let bad = serde_json::json!({
            "version": 1,
            "identity": {"kind": "device", "guid": "0123456789ABCDEF0123456789abcdef", "serial": "ser-1"},
            "tuning": {"enabled": true, "yawAxis": "z", "yawSensitivity": 1.5, "pitchSensitivity": 0.5}
        });
        assert!(parse_gyro_profile(&bad).is_err());
    }

    #[test]
    fn global_tuning_defaults() {
        let value = serde_json::json!({
            "version": 1,
            "mouse": {
                "sensitivity": 3.0, "acceleration": 0.0, "filter": false,
                "yaw": 0.022, "pitch": 0.022, "side": 0.8, "forward": 1.0,
                "freeLook": true, "invertPitch": false
            },
            "rumble": false
        });
        let tuning = parse_global_input_tuning(&value).unwrap();
        assert_eq!(tuning.mouse.sensitivity, 3.0);
        assert!(!tuning.mouse.look_spring);
        assert_eq!(tuning.rumble_strength, None);
    }
}
