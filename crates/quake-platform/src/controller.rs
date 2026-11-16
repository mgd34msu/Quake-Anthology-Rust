// SPDX-License-Identifier: GPL-2.0-or-later
//! SDL GameController provider and virtual controller.
//! Port of `src/platform/controller.ts` (`SdlControllers`,
//! `VirtualSdlController`).
//!
//! The TS file is genuinely host-shaped (SDL2 `SDL_gamecontroller.h`
//! FFI through `bun:ffi`), so the FFI loads stay behind the two host
//! traits below ([`ControllerHost`] / [`VirtualControllerHost`]), the
//! same seam style as [`crate::sdl_render_context`] and
//! [`crate::ipx_host`]. Everything around the calls — the symbol
//! tables, identity/mapping/assignment kernels, the event decode, the
//! buffered device state, and the virtual descriptor layout — is
//! implemented here with real behavior and tested without a display.
//!
//! Differences from TS: the main-thread guards (`mainThread()`) have
//! no Rust analogue in this synchronous port, so they are dropped;
//! event bytes are decoded little-endian (the crate targets LE hosts,
//! as in [`crate::sdl`]); and the process-wide single-owner invariant
//! (`SdlControllers.owner`) is kept behind a static atomic so a
//! second `open` still fails with the same message.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use quake_foundation::BoundedQueue;

use crate::sdl::SdlSymbol;
use crate::signal_hint::require_no_signal_handlers;

/// Process-wide single-owner flag (`SdlControllers.owner` in TS).
static CONTROLLER_OWNER: AtomicBool = AtomicBool::new(false);

const fn csym(name: &'static str, args: &'static [&'static str], returns: &'static str) -> SdlSymbol {
    SdlSymbol { name, args, returns }
}

/// SDL2 controller symbol table (`loadControllers` in `controller.ts`).
pub const SDL2_CONTROLLER_SYMBOLS: &[SdlSymbol] = &[
    csym("SDL_SetMainReady", &[], "void"),
    csym("SDL_SetHint", &["buffer", "buffer"], "i32"),
    csym("SDL_InitSubSystem", &["u32"], "i32"),
    csym("SDL_QuitSubSystem", &["u32"], "void"),
    csym("SDL_GetError", &[], "cstring"),
    csym("SDL_GetVersion", &["buffer"], "void"),
    csym("SDL_GetRevision", &[], "cstring"),
    csym("SDL_GetTicks", &[], "u32"),
    csym("SDL_NumJoysticks", &[], "i32"),
    csym("SDL_JoystickGetDeviceInstanceID", &["i32"], "i32"),
    csym("SDL_JoystickInstanceID", &["ptr"], "i32"),
    csym("SDL_JoystickIsVirtual", &["i32"], "i32"),
    csym("SDL_IsGameController", &["i32"], "i32"),
    csym("SDL_GameControllerOpen", &["i32"], "ptr"),
    csym("SDL_GameControllerClose", &["ptr"], "void"),
    csym("SDL_GameControllerGetJoystick", &["ptr"], "ptr"),
    csym("SDL_GameControllerGetAttached", &["ptr"], "i32"),
    csym("SDL_GameControllerName", &["ptr"], "ptr"),
    csym("SDL_GameControllerGetSerial", &["ptr"], "ptr"),
    csym("SDL_GameControllerMapping", &["ptr"], "ptr"),
    csym("SDL_GameControllerAddMapping", &["buffer"], "i32"),
    csym("SDL_free", &["ptr"], "void"),
    csym("SDL_GameControllerUpdate", &[], "void"),
    csym("SDL_GameControllerEventState", &["i32"], "i32"),
    csym("SDL_GameControllerHasAxis", &["ptr", "i32"], "i32"),
    csym("SDL_GameControllerHasButton", &["ptr", "i32"], "i32"),
    csym("SDL_GameControllerGetAxis", &["ptr", "i32"], "i16"),
    csym("SDL_GameControllerGetButton", &["ptr", "i32"], "u8"),
    csym("SDL_GameControllerHasRumble", &["ptr"], "i32"),
    csym("SDL_GameControllerHasRumbleTriggers", &["ptr"], "i32"),
    csym("SDL_GameControllerHasLED", &["ptr"], "i32"),
    csym("SDL_GameControllerRumble", &["ptr", "u16", "u16", "u32"], "i32"),
    csym("SDL_GameControllerRumbleTriggers", &["ptr", "u16", "u16", "u32"], "i32"),
    csym("SDL_GameControllerSetLED", &["ptr", "u8", "u8", "u8"], "i32"),
    csym("SDL_GameControllerGetNumTouchpads", &["ptr"], "i32"),
    csym("SDL_GameControllerHasSensor", &["ptr", "i32"], "i32"),
    csym("SDL_GameControllerSetSensorEnabled", &["ptr", "i32", "i32"], "i32"),
    csym("SDL_GameControllerIsSensorEnabled", &["ptr", "i32"], "i32"),
    csym("SDL_GameControllerGetSensorDataRate", &["ptr", "i32"], "f32"),
    csym("SDL_GameControllerGetSensorData", &["ptr", "i32", "buffer", "i32"], "i32"),
    csym("SDL_PeepEvents", &["buffer", "i32", "i32", "u32", "u32"], "i32"),
];

/// SDL2 virtual joystick symbol table (`loadVirtualControllers`).
pub const SDL2_VIRTUAL_SYMBOLS: &[SdlSymbol] = &[
    csym("SDL_JoystickAttachVirtualEx", &["buffer"], "i32"),
    csym("SDL_JoystickDetachVirtual", &["i32"], "i32"),
    csym("SDL_JoystickOpen", &["i32"], "ptr"),
    csym("SDL_JoystickClose", &["ptr"], "void"),
    csym("SDL_JoystickSetVirtualAxis", &["ptr", "i32", "i16"], "i32"),
    csym("SDL_JoystickSetVirtualButton", &["ptr", "i32", "u8"], "i32"),
    csym("SDL_JoystickUpdate", &[], "void"),
];

/// `subsystem` in `controller.ts` (`SDL_INIT_GAMECONTROLLER`).
pub const SDL_CONTROLLER_SUBSYSTEM: u32 = 0x2000;
/// `axisCount` in `controller.ts`.
pub const CONTROLLER_AXIS_COUNT: usize = 6;
/// `buttonCount` in `controller.ts`.
pub const CONTROLLER_BUTTON_COUNT: usize = 21;
/// `SDL_Event` byte width read by `collect`.
pub const CONTROLLER_EVENT_BYTES: usize = 56;
/// `SDL_PeepEvents` minimum event type (`0x650`).
pub const CONTROLLER_EVENT_MIN: u32 = 0x650;
/// `SDL_PeepEvents` maximum event type (`0x66f`).
pub const CONTROLLER_EVENT_MAX: u32 = 0x66f;
/// `SDL_CONTROLLERAXISMOTION`.
pub const SDL_CONTROLLER_EVENT_AXIS: u32 = 0x650;
/// `SDL_CONTROLLERBUTTONDOWN`.
pub const SDL_CONTROLLER_EVENT_BUTTON_DOWN: u32 = 0x651;
/// `SDL_CONTROLLERBUTTONUP`.
pub const SDL_CONTROLLER_EVENT_BUTTON_UP: u32 = 0x652;
/// `SDL_CONTROLLERDEVICEADDED`.
pub const SDL_CONTROLLER_EVENT_ADDED: u32 = 0x653;
/// `SDL_CONTROLLERDEVICEREMOVED`.
pub const SDL_CONTROLLER_EVENT_REMOVED: u32 = 0x654;
/// `SDL_CONTROLLERDEVICEREMAPPED`.
pub const SDL_CONTROLLER_EVENT_REMAPPED: u32 = 0x655;
/// `SDL_CONTROLLERTOUCHPADDOWN`.
pub const SDL_CONTROLLER_EVENT_TOUCHPAD_DOWN: u32 = 0x656;
/// `SDL_CONTROLLERTOUCHPADMOTION`.
pub const SDL_CONTROLLER_EVENT_TOUCHPAD_MOTION: u32 = 0x657;
/// `SDL_CONTROLLERTOUCHPADUP`.
pub const SDL_CONTROLLER_EVENT_TOUCHPAD_UP: u32 = 0x658;
/// `SDL_CONTROLLERSENSORUPDATE`.
pub const SDL_CONTROLLER_EVENT_SENSOR: u32 = 0x659;
/// Bounded effect queue capacity (`BoundedQueue(4096)` in TS).
pub const VIRTUAL_CONTROLLER_CAPACITY: usize = 4096;
/// `SDL_VirtualJoystickDesc` bytes written by `VirtualSdlController`.
pub const VIRTUAL_DESCRIPTOR_BYTES: usize = 88;
/// Default virtual name (`options.name ?? ...` in TS).
pub const DEFAULT_VIRTUAL_CONTROLLER_NAME: &str = "Quake SDL virtual controller";
/// Trigger axes parked at the unpressed end after open (`[4, 5]`).
pub const VIRTUAL_TRIGGER_AXES: [i32; 2] = [4, 5];
/// Unpressed trigger value (`-32768`).
pub const VIRTUAL_TRIGGER_UNPRESSED: i16 = -32768;
/// Fallback name (`identity` in TS).
pub const UNNAMED_CONTROLLER: &str = "Unnamed SDL controller";

// ---------------------------------------------------------------------------
// Validation kernels (`cString`, `nativeString`, `checked`, `required`,
// `integer`, `amplitude` in `controller.ts`).

/// `cString` in `controller.ts`: NUL-terminated bytes, NUL rejected.
pub fn c_string_bytes(value: &str) -> Result<Vec<u8>, String> {
    if value.contains('\0') {
        return Err("SDL controller text contains NUL".to_string());
    }
    let mut bytes = value.as_bytes().to_vec();
    bytes.push(0);
    Ok(bytes)
}

/// `nativeString` in `controller.ts`: a null pointer stays null; the
/// bytes are read up to the first NUL.
pub fn native_string(value: Option<&[u8]>) -> Option<String> {
    let bytes = value?;
    let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
    Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
}

/// `checked` in `controller.ts`: negative results fail with the SDL
/// error text for the named operation.
pub fn checked(value: i64, operation: &str, error: &str) -> Result<i64, String> {
    if value < 0 {
        return Err(format!("{operation}: {error}"));
    }
    Ok(value)
}

/// `required` in `controller.ts`: a null pointer fails with the SDL
/// error text for the named operation.
pub fn required<T>(value: Option<T>, operation: &str, error: &str) -> Result<T, String> {
    value.ok_or_else(|| format!("{operation}: {error}"))
}

/// `integer` in `controller.ts`: inclusive range with a `RangeError`
/// message.
pub fn check_integer(value: i64, minimum: i64, maximum: i64, name: &str) -> Result<(), String> {
    if value < minimum || value > maximum {
        return Err(format!("{name} must be an integer in {minimum}..{maximum}"));
    }
    Ok(())
}

/// `amplitude` in `controller.ts`: a finite `0..1` amplitude folds to
/// a `u16` magnitude (`round(value * 65535)`).
pub fn rumble_amplitude(value: f64) -> Result<u16, String> {
    if !value.is_finite() || value < 0.0 || value > 1.0 {
        return Err("Rumble amplitude must be finite and in 0..1".to_string());
    }
    Ok((value * 65535.0).round() as u16)
}

// ---------------------------------------------------------------------------
// GUID kernels (`identity`, `setAssignments`, `addMapping` in
// `controller.ts`).

/// Whether `text` is a 32-hex-digit GUID, lowercased
/// (`normalize_guid` leg of `identity` / `setAssignments` in TS).
pub fn normalize_guid(text: &str) -> Option<String> {
    if text.len() != 32 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(text.to_ascii_lowercase())
}

/// The GUID head of a controller mapping string (`identity` in TS):
/// the first comma field, when it is a 32-hex-digit GUID.
pub fn mapping_guid(mapping: &str) -> Option<String> {
    let head = mapping.split(',').next()?;
    normalize_guid(head)
}

/// `addMapping` validation in `controller.ts`
/// (`/^[0-9a-f]{32},[^,]+,/i`): GUID, name and bindings.
pub fn validate_mapping(mapping: &str) -> Result<(), String> {
    let invalid = || "SDL controller mapping requires a GUID, name and bindings".to_string();
    let first = mapping.find(',').ok_or_else(invalid)?;
    if normalize_guid(&mapping[..first]).is_none() {
        return Err(invalid());
    }
    let rest = &mapping[first + 1..];
    let second = rest.find(',').ok_or_else(invalid)?;
    if second == 0 {
        return Err(invalid());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Sensors (`ControllerSensor`, `sensors`, `sensorNames` in
// `controller.ts`).

/// A controller sensor (`ControllerSensor` in `controller.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControllerSensor {
    Accelerometer,
    Gyro,
    AccelerometerLeft,
    GyroLeft,
    AccelerometerRight,
    GyroRight,
}

impl ControllerSensor {
    /// Numeric `SDL_GameControllerSensor` code (`sensors` in TS).
    pub fn code(self) -> i32 {
        match self {
            Self::Accelerometer => 1,
            Self::Gyro => 2,
            Self::AccelerometerLeft => 3,
            Self::GyroLeft => 4,
            Self::AccelerometerRight => 5,
            Self::GyroRight => 6,
        }
    }

    /// Reverse lookup (`sensorNames.find(...)` in TS).
    pub fn from_code(code: i32) -> Option<Self> {
        match code {
            1 => Some(Self::Accelerometer),
            2 => Some(Self::Gyro),
            3 => Some(Self::AccelerometerLeft),
            4 => Some(Self::GyroLeft),
            5 => Some(Self::AccelerometerRight),
            6 => Some(Self::GyroRight),
            _ => None,
        }
    }

    /// TS string name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Accelerometer => "accelerometer",
            Self::Gyro => "gyro",
            Self::AccelerometerLeft => "accelerometer-left",
            Self::GyroLeft => "gyro-left",
            Self::AccelerometerRight => "accelerometer-right",
            Self::GyroRight => "gyro-right",
        }
    }

    /// Reverse lookup by TS string name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "accelerometer" => Some(Self::Accelerometer),
            "gyro" => Some(Self::Gyro),
            "accelerometer-left" => Some(Self::AccelerometerLeft),
            "gyro-left" => Some(Self::GyroLeft),
            "accelerometer-right" => Some(Self::AccelerometerRight),
            "gyro-right" => Some(Self::GyroRight),
            _ => None,
        }
    }
}

/// `sensorNames` in `controller.ts`, in table order.
pub const CONTROLLER_SENSORS: [ControllerSensor; 6] = [
    ControllerSensor::Accelerometer,
    ControllerSensor::Gyro,
    ControllerSensor::AccelerometerLeft,
    ControllerSensor::GyroLeft,
    ControllerSensor::AccelerometerRight,
    ControllerSensor::GyroRight,
];

// ---------------------------------------------------------------------------
// Data records (`ControllerCapabilities`, `ControllerDevice`,
// `ControllerState`, `ControllerSelection`, `ControllerOperationResult`,
// `ControllerEvent` in `controller.ts`).

/// One sensor entry of `ControllerCapabilities` in `controller.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ControllerSensorInfo {
    pub kind: ControllerSensor,
    pub enabled: bool,
    pub rate_hz: f32,
}

/// `ControllerCapabilities` in `controller.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ControllerCapabilities {
    pub axes: [bool; CONTROLLER_AXIS_COUNT],
    pub buttons: [bool; CONTROLLER_BUTTON_COUNT],
    pub rumble: bool,
    pub trigger_rumble: bool,
    pub led: bool,
    pub touchpads: i64,
    pub sensors: Vec<ControllerSensorInfo>,
}

/// `ControllerDevice` in `controller.ts` (`virtual` is `virtual_device`).
#[derive(Clone, Debug, PartialEq)]
pub struct ControllerDevice {
    pub instance: i32,
    pub name: String,
    pub guid: Option<String>,
    pub serial: Option<String>,
    /// Stable while this provider is open, even when an earlier
    /// identical pad disconnects.
    pub ordinal: i32,
    pub virtual_device: bool,
    pub capabilities: ControllerCapabilities,
}

/// `ControllerState` in `controller.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ControllerState {
    pub axes: [i16; CONTROLLER_AXIS_COUNT],
    pub buttons: [bool; CONTROLLER_BUTTON_COUNT],
}

/// `ControllerSelection` in `controller.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ControllerSelection {
    Automatic,
    None,
    Device { guid: String, ordinal: i64 },
    Serial { guid: String, serial: String },
}

/// `ControllerOperationResult` in `controller.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ControllerOperationResult {
    Accepted,
    Unsupported { reason: String },
    Disconnected { reason: String },
    Failed { reason: String },
}

impl ControllerOperationResult {
    /// The `kind` string of the TS union.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Unsupported { .. } => "unsupported",
            Self::Disconnected { .. } => "disconnected",
            Self::Failed { .. } => "failed",
        }
    }

    /// The `reason` string (empty for `accepted`).
    pub fn reason(&self) -> &str {
        match self {
            Self::Accepted => "",
            Self::Unsupported { reason }
            | Self::Disconnected { reason }
            | Self::Failed { reason } => reason,
        }
    }
}

/// Touchpad phase (`"down" | "motion" | "up"` in `controller.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchpadPhase {
    Down,
    Motion,
    Up,
}

impl TouchpadPhase {
    /// The TS string for this phase.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Motion => "motion",
            Self::Up => "up",
        }
    }
}

/// `ControllerEvent` in `controller.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ControllerEvent {
    Connected { timestamp: u32, device: ControllerDevice },
    Remapped { timestamp: u32, device: ControllerDevice },
    Assignment {
        timestamp: u32,
        slot: usize,
        previous: Option<i32>,
        instance: Option<i32>,
    },
    Disconnected {
        timestamp: u32,
        instance: i32,
        slot: Option<usize>,
    },
    Axis {
        timestamp: u32,
        instance: i32,
        slot: Option<usize>,
        axis: u8,
        value: i16,
    },
    Button {
        timestamp: u32,
        instance: i32,
        slot: Option<usize>,
        button: u8,
        down: bool,
    },
    Touchpad {
        timestamp: u32,
        instance: i32,
        slot: Option<usize>,
        phase: TouchpadPhase,
        touchpad: i32,
        finger: i32,
        x: f32,
        y: f32,
        pressure: f32,
    },
    Sensor {
        timestamp: u32,
        instance: i32,
        slot: Option<usize>,
        sensor: ControllerSensor,
        x: f32,
        y: f32,
        z: f32,
        timestamp_us: u64,
    },
    Unrecognized {
        timestamp: u32,
        instance: i32,
        slot: Option<usize>,
        event_type: u32,
        bytes: Vec<u8>,
    },
}

/// `addMapping` outcome (`"added" | "updated"` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MappingOutcome {
    Added,
    Updated,
}

impl MappingOutcome {
    /// The TS string for this outcome.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Updated => "updated",
        }
    }
}

/// `readSensor` result (`ControllerOperationResult | sample` in TS).
#[derive(Clone, Debug, PartialEq)]
pub enum SensorReadResult {
    Sample { x: f32, y: f32, z: f32 },
    Outcome(ControllerOperationResult),
}

// ---------------------------------------------------------------------------
// Event decode kernel (the `collect` switch in `controller.ts`).
//
// Offsets follow `SDL_Event` little-endian layout: type at 0, timestamp
// at 4, instance at 8. For `ADDED` the field at 8 is the device index.
// Crucially, an event whose sensor code names no sensor (or whose type
// is outside `0x650..0x659`) keeps its full 56 bytes for
// `Unrecognized`, as in TS.

/// One decoded controller event, before device lookup and slot
/// routing (`collect` in `controller.ts` applies the bounds/slot
/// rules; this kernel only parses).
#[derive(Clone, Debug, PartialEq)]
pub enum DecodedControllerEvent {
    Added { timestamp: u32, device_index: i32 },
    Axis {
        timestamp: u32,
        instance: i32,
        axis: u8,
        value: i16,
    },
    Button {
        timestamp: u32,
        instance: i32,
        button: u8,
        down: bool,
    },
    Removed { timestamp: u32, instance: i32 },
    Remapped { timestamp: u32, instance: i32 },
    Touchpad {
        timestamp: u32,
        instance: i32,
        phase: TouchpadPhase,
        touchpad: i32,
        finger: i32,
        x: f32,
        y: f32,
        pressure: f32,
    },
    Sensor {
        timestamp: u32,
        instance: i32,
        sensor: ControllerSensor,
        x: f32,
        y: f32,
        z: f32,
        timestamp_us: u64,
    },
    Unrecognized {
        timestamp: u32,
        instance: i32,
        event_type: u32,
        bytes: Vec<u8>,
    },
}

fn bytes_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn bytes_i32(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn bytes_i16(bytes: &[u8], offset: usize) -> i16 {
    i16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn bytes_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn bytes_u64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

/// `collect` decode in `controller.ts`: parse one 56-byte
/// `SDL_Event` into its controller meaning.
pub fn decode_controller_event(bytes: &[u8]) -> Result<DecodedControllerEvent, String> {
    if bytes.len() < CONTROLLER_EVENT_BYTES {
        return Err("Truncated SDL controller event".to_string());
    }
    let event_type = bytes_u32(bytes, 0);
    let timestamp = bytes_u32(bytes, 4);
    let instance = bytes_i32(bytes, 8);
    Ok(match event_type {
        SDL_CONTROLLER_EVENT_ADDED => DecodedControllerEvent::Added { timestamp, device_index: instance },
        SDL_CONTROLLER_EVENT_AXIS => DecodedControllerEvent::Axis {
            timestamp,
            instance,
            axis: bytes[12],
            value: bytes_i16(bytes, 16),
        },
        SDL_CONTROLLER_EVENT_BUTTON_DOWN | SDL_CONTROLLER_EVENT_BUTTON_UP => {
            DecodedControllerEvent::Button {
                timestamp,
                instance,
                button: bytes[12],
                down: event_type == SDL_CONTROLLER_EVENT_BUTTON_DOWN,
            }
        }
        SDL_CONTROLLER_EVENT_REMOVED => DecodedControllerEvent::Removed { timestamp, instance },
        SDL_CONTROLLER_EVENT_REMAPPED => DecodedControllerEvent::Remapped { timestamp, instance },
        SDL_CONTROLLER_EVENT_TOUCHPAD_DOWN
        | SDL_CONTROLLER_EVENT_TOUCHPAD_MOTION
        | SDL_CONTROLLER_EVENT_TOUCHPAD_UP => DecodedControllerEvent::Touchpad {
            timestamp,
            instance,
            phase: match event_type {
                SDL_CONTROLLER_EVENT_TOUCHPAD_DOWN => TouchpadPhase::Down,
                SDL_CONTROLLER_EVENT_TOUCHPAD_MOTION => TouchpadPhase::Motion,
                _ => TouchpadPhase::Up,
            },
            touchpad: bytes_i32(bytes, 12),
            finger: bytes_i32(bytes, 16),
            x: bytes_f32(bytes, 20),
            y: bytes_f32(bytes, 24),
            pressure: bytes_f32(bytes, 28),
        },
        SDL_CONTROLLER_EVENT_SENSOR => match ControllerSensor::from_code(bytes_i32(bytes, 12)) {
            Some(sensor) => DecodedControllerEvent::Sensor {
                timestamp,
                instance,
                sensor,
                x: bytes_f32(bytes, 16),
                y: bytes_f32(bytes, 20),
                z: bytes_f32(bytes, 24),
                timestamp_us: bytes_u64(bytes, 32),
            },
            None => DecodedControllerEvent::Unrecognized {
                timestamp,
                instance,
                event_type,
                bytes: bytes.to_vec(),
            },
        },
        _ => DecodedControllerEvent::Unrecognized {
            timestamp,
            instance,
            event_type,
            bytes: bytes.to_vec(),
        },
    })
}

// ---------------------------------------------------------------------------
// Assignment kernels (`resolve`, ordinal allocation, selection
// validation in `controller.ts`).

/// One attachable device for assignment resolution, in insertion
/// order (`opened.values()` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct AssignmentDevice {
    pub instance: i32,
    pub guid: Option<String>,
    pub ordinal: i32,
    pub serial: Option<String>,
}

/// One slot whose route changed (`pending.push({kind: "assignment"...})`
/// in TS `resolve`).
#[derive(Clone, Debug, PartialEq)]
pub struct AssignmentChange {
    pub slot: usize,
    pub previous: Option<i32>,
    pub instance: Option<i32>,
}

/// `resolve` in `controller.ts`: explicit device/serial slots claim a
/// unique match first; automatic slots then take the first unclaimed
/// device in insertion order. Returns the new routes.
pub fn resolve_assignments(
    devices: &[AssignmentDevice],
    selections: &[ControllerSelection],
) -> Vec<Option<i32>> {
    let mut routes = vec![None; selections.len()];
    let mut claimed = vec![false; devices.len()];
    for (slot, selection) in selections.iter().enumerate() {
        let (guid, ordinal, serial) = match selection {
            ControllerSelection::Device { guid, ordinal } => (guid, Some(*ordinal), None),
            ControllerSelection::Serial { guid, serial } => (guid, None, Some(serial)),
            ControllerSelection::Automatic | ControllerSelection::None => continue,
        };
        let mut matches = Vec::new();
        for (index, device) in devices.iter().enumerate() {
            if claimed[index] || device.guid.as_deref() != Some(guid.as_str()) {
                continue;
            }
            let hit = match (ordinal, serial) {
                (Some(want_ordinal), _) => device.ordinal as i64 == want_ordinal,
                (_, Some(want_serial)) => device.serial.as_deref() == Some(want_serial.as_str()),
                (None, None) => false,
            };
            if hit {
                matches.push(index);
            }
        }
        if matches.len() == 1 {
            let index = matches[0];
            routes[slot] = Some(devices[index].instance);
            claimed[index] = true;
        }
    }
    for (slot, selection) in selections.iter().enumerate() {
        if *selection != ControllerSelection::Automatic {
            continue;
        }
        if let Some(index) = claimed.iter().position(|is_claimed| !is_claimed) {
            routes[slot] = Some(devices[index].instance);
            claimed[index] = true;
        }
    }
    routes
}

/// The assignment diff `resolve` reports (`previous !== instance`
/// per slot, in slot order).
pub fn assignment_changes(
    previous: &[Option<i32>],
    routes: &[Option<i32>],
) -> Vec<AssignmentChange> {
    let mut changes = Vec::new();
    for slot in 0..previous.len().max(routes.len()) {
        let old = previous.get(slot).copied().flatten();
        let new = routes.get(slot).copied().flatten();
        if old != new {
            changes.push(AssignmentChange {
                slot,
                previous: old,
                instance: new,
            });
        }
    }
    changes
}

/// Smallest `0..` ordinal free for a GUID (`discover` in TS iterates
/// the same-GUID ordinals upward from zero).
pub fn smallest_free_ordinal(used: &[i32]) -> i32 {
    let mut ordinal = 0;
    while used.contains(&ordinal) {
        ordinal += 1;
    }
    ordinal
}

/// `setAssignments` validation in `controller.ts`.
pub fn validate_selection(selection: &ControllerSelection) -> Result<(), String> {
    match selection {
        ControllerSelection::Automatic | ControllerSelection::None => Ok(()),
        ControllerSelection::Device { guid, ordinal } => {
            if normalize_guid(guid).is_none() {
                return Err("Controller assignment GUID requires 32 hexadecimal digits".to_string());
            }
            check_integer(*ordinal, 0, 0x7fff_ffff, "Controller ordinal")
        }
        ControllerSelection::Serial { guid, serial } => {
            if normalize_guid(guid).is_none() {
                return Err("Controller assignment GUID requires 32 hexadecimal digits".to_string());
            }
            if serial.is_empty() || serial.contains('\0') {
                return Err("Controller serial must be nonempty and contain no NUL".to_string());
            }
            Ok(())
        }
    }
}

/// `setAssignments` normalization in `controller.ts`: GUIDs fold to
/// lowercase.
pub fn normalize_selection(selection: &ControllerSelection) -> ControllerSelection {
    match selection {
        ControllerSelection::Device { guid, ordinal } => ControllerSelection::Device {
            guid: normalize_guid(guid).unwrap_or_else(|| guid.to_ascii_lowercase()),
            ordinal: *ordinal,
        },
        ControllerSelection::Serial { guid, serial } => ControllerSelection::Serial {
            guid: normalize_guid(guid).unwrap_or_else(|| guid.to_ascii_lowercase()),
            serial: serial.clone(),
        },
        ControllerSelection::Automatic => ControllerSelection::Automatic,
        ControllerSelection::None => ControllerSelection::None,
    }
}

// ---------------------------------------------------------------------------
// Virtual descriptor kernel (`VirtualSdlController.attach` in
// `controller.ts`).

/// The 88-byte `SDL_VirtualJoystickDesc`: version/type `1`,
/// six axes, 21 buttons, the name pointer at 24, and the rumble /
/// trigger-rumble callback pointers at 56 / 64 when present.
pub fn build_virtual_descriptor(
    name_ptr: u64,
    rumble_callbacks: Option<(u64, u64)>,
) -> [u8; VIRTUAL_DESCRIPTOR_BYTES] {
    let mut out = [0u8; VIRTUAL_DESCRIPTOR_BYTES];
    let write_u16 = |offset: usize, value: u16, out: &mut [u8; VIRTUAL_DESCRIPTOR_BYTES]| {
        out[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    };
    let write_u32 = |offset: usize, value: u32, out: &mut [u8; VIRTUAL_DESCRIPTOR_BYTES]| {
        out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    };
    let write_u64 = |offset: usize, value: u64, out: &mut [u8; VIRTUAL_DESCRIPTOR_BYTES]| {
        out[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    };
    write_u16(0, 1, &mut out);
    write_u16(2, 1, &mut out);
    write_u16(4, CONTROLLER_AXIS_COUNT as u16, &mut out);
    write_u16(6, CONTROLLER_BUTTON_COUNT as u16, &mut out);
    write_u32(16, (1u32 << CONTROLLER_BUTTON_COUNT) - 1, &mut out);
    write_u32(20, (1u32 << CONTROLLER_AXIS_COUNT) - 1, &mut out);
    write_u64(24, name_ptr, &mut out);
    if let Some((rumble, trigger_rumble)) = rumble_callbacks {
        write_u64(56, rumble, &mut out);
        write_u64(64, trigger_rumble, &mut out);
    }
    out
}

/// Whether `arch` (a TS `process.arch` spelling, or its Rust
/// `std::env::consts::ARCH` spelling) is a 64-bit host
/// (`VirtualSdlController.attach` in TS).
pub fn is_64bit_host(arch: &str) -> bool {
    matches!(arch, "x64" | "x86_64" | "arm64" | "aarch64")
}

// ---------------------------------------------------------------------------
// Host seams: the SDL2 FFI surface of `controller.ts`.
//
// The TS module loads SDL2 twice (`loadControllers` and
// `loadVirtualControllers`); the real `dlopen` binding is the named
// remainder behind these traits. A real loader implements each method
// as the `bun:ffi` call of the same name in the symbol tables above
// (pointer arguments become the `usize` handles returned by
// `game_controller_open` / `joystick_open`, and NUL-terminated buffers
// become `&str` / `&[u8]` arguments). Text hints and mapping strings
// are NUL-terminated by the real binding; the kernels validate the
// text first via [`c_string_bytes`].
//
// Return shapes mirror the FFI so the provider logic keeps the TS
// error discipline: raw `i32` where TS compares against zero (`< 0`
// only fails through [`checked`] at call sites), `Option<usize>` for
// nullable pointers, and owned bytes for strings TS frees after
// reading (`SDL_GameControllerMapping`).

/// SDL version + revision (`SdlControllers.runtime` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControllerRuntime {
    pub version: String,
    pub revision: String,
}

/// `SdlControllers.runtime` in `controller.ts`.
pub fn controller_runtime<H: ControllerHost>(host: &mut H) -> ControllerRuntime {
    let bytes = host.get_version();
    ControllerRuntime {
        version: format!("{}.{}.{}", bytes[0], bytes[1], bytes[2]),
        revision: host.get_revision(),
    }
}

/// Host seam for the FFI calls of `SdlControllers` in `controller.ts`.
pub trait ControllerHost {
    /// `SDL_SetMainReady`.
    fn set_main_ready(&mut self);
    /// `SDL_SetHint` (the binding NUL-terminates).
    fn set_hint(&mut self, name: &str, value: &str) -> i32;
    /// `SDL_GetError` text for the last failing call.
    fn get_error(&mut self) -> String;
    /// `SDL_InitSubSystem`.
    fn init_subsystem(&mut self, subsystem: u32) -> i32;
    /// `SDL_QuitSubSystem`.
    fn quit_subsystem(&mut self, subsystem: u32);
    /// `SDL_GetVersion` three bytes.
    fn get_version(&mut self) -> [u8; 3];
    /// `SDL_GetRevision` text.
    fn get_revision(&mut self) -> String;
    /// `SDL_GetTicks`.
    fn get_ticks(&mut self) -> u32;
    /// `SDL_NumJoysticks`.
    fn num_joysticks(&mut self) -> i32;
    /// `SDL_JoystickGetDeviceInstanceID`.
    fn joystick_device_instance_id(&mut self, index: i32) -> i32;
    /// `SDL_JoystickInstanceID`.
    fn joystick_instance_id(&mut self, handle: usize) -> i32;
    /// `SDL_JoystickIsVirtual`.
    fn joystick_is_virtual(&mut self, index: i32) -> i32;
    /// `SDL_IsGameController`.
    fn is_game_controller(&mut self, index: i32) -> i32;
    /// `SDL_GameControllerOpen` (`None` for a null pointer).
    fn game_controller_open(&mut self, index: i32) -> Option<usize>;
    /// `SDL_GameControllerClose`.
    fn game_controller_close(&mut self, handle: usize);
    /// `SDL_GameControllerGetJoystick` (`None` for a null pointer).
    fn game_controller_get_joystick(&mut self, handle: usize) -> Option<usize>;
    /// `SDL_GameControllerGetAttached`.
    fn game_controller_get_attached(&mut self, handle: usize) -> i32;
    /// `SDL_GameControllerName` bytes (`None` for a null pointer).
    fn game_controller_name(&mut self, handle: usize) -> Option<Vec<u8>>;
    /// `SDL_GameControllerGetSerial` bytes (`None` for a null pointer).
    fn game_controller_serial(&mut self, handle: usize) -> Option<Vec<u8>>;
    /// `SDL_GameControllerMapping` bytes (`None` for a null pointer;
    /// the binding frees the native copy after reading it).
    fn game_controller_mapping(&mut self, handle: usize) -> Option<Vec<u8>>;
    /// `SDL_GameControllerAddMapping` (NUL-terminated bytes).
    fn game_controller_add_mapping(&mut self, mapping: &[u8]) -> i32;
    /// `SDL_GameControllerUpdate`.
    fn game_controller_update(&mut self);
    /// `SDL_GameControllerEventState` (returns the previous state;
    /// `-1` reads the current state).
    fn game_controller_event_state(&mut self, state: i32) -> i32;
    /// `SDL_GameControllerHasAxis`.
    fn game_controller_has_axis(&mut self, handle: usize, axis: i32) -> i32;
    /// `SDL_GameControllerHasButton`.
    fn game_controller_has_button(&mut self, handle: usize, button: i32) -> i32;
    /// `SDL_GameControllerGetAxis`.
    fn game_controller_get_axis(&mut self, handle: usize, axis: i32) -> i16;
    /// `SDL_GameControllerGetButton`.
    fn game_controller_get_button(&mut self, handle: usize, button: i32) -> u8;
    /// `SDL_GameControllerHasRumble`.
    fn game_controller_has_rumble(&mut self, handle: usize) -> i32;
    /// `SDL_GameControllerHasRumbleTriggers`.
    fn game_controller_has_rumble_triggers(&mut self, handle: usize) -> i32;
    /// `SDL_GameControllerHasLED`.
    fn game_controller_has_led(&mut self, handle: usize) -> i32;
    /// `SDL_GameControllerRumble`.
    fn game_controller_rumble(&mut self, handle: usize, low: u16, high: u16, duration_ms: u32) -> i32;
    /// `SDL_GameControllerRumbleTriggers`.
    fn game_controller_rumble_triggers(
        &mut self,
        handle: usize,
        left: u16,
        right: u16,
        duration_ms: u32,
    ) -> i32;
    /// `SDL_GameControllerSetLED`.
    fn game_controller_set_led(&mut self, handle: usize, red: u8, green: u8, blue: u8) -> i32;
    /// `SDL_GameControllerGetNumTouchpads`.
    fn game_controller_get_num_touchpads(&mut self, handle: usize) -> i32;
    /// `SDL_GameControllerHasSensor`.
    fn game_controller_has_sensor(&mut self, handle: usize, sensor: i32) -> i32;
    /// `SDL_GameControllerSetSensorEnabled`.
    fn game_controller_set_sensor_enabled(&mut self, handle: usize, sensor: i32, enabled: bool) -> i32;
    /// `SDL_GameControllerIsSensorEnabled`.
    fn game_controller_is_sensor_enabled(&mut self, handle: usize, sensor: i32) -> i32;
    /// `SDL_GameControllerGetSensorDataRate`.
    fn game_controller_get_sensor_data_rate(&mut self, handle: usize, sensor: i32) -> f32;
    /// `SDL_GameControllerGetSensorData` (three floats).
    fn game_controller_get_sensor_data(&mut self, handle: usize, sensor: i32, values: &mut [f32; 3]) -> i32;
    /// `SDL_PeepEvents` with `SDL_GETEVENT` (one event per call).
    /// Returns the peeked count (0 or 1) or a negative SDL error.
    fn peep_events(&mut self, bytes: &mut [u8; CONTROLLER_EVENT_BYTES], min_type: u32, max_type: u32) -> i32;
    /// `process.env["SDL_NO_SIGNAL_HANDLERS"]` (`signal-hint.ts`).
    fn no_signal_handlers_env(&self) -> Option<String>;
}

/// Host seam for the FFI calls of `VirtualSdlController` in
/// `controller.ts` (`loadVirtualControllers` plus the `sdl()` calls it
/// makes for lifecycle and identity).
pub trait VirtualControllerHost {
    /// `SDL_SetMainReady`.
    fn set_main_ready(&mut self);
    /// `SDL_SetHint` (the binding NUL-terminates).
    fn set_hint(&mut self, name: &str, value: &str) -> i32;
    /// `SDL_GetError` text for the last failing call.
    fn get_error(&mut self) -> String;
    /// `SDL_InitSubSystem`.
    fn init_subsystem(&mut self, subsystem: u32) -> i32;
    /// `SDL_QuitSubSystem`.
    fn quit_subsystem(&mut self, subsystem: u32);
    /// `SDL_JoystickAttachVirtualEx` (the binding may rewrite the
    /// name/callback pointer fields of the descriptor with live
    /// pointers before the call; `name` is the NUL-free text).
    fn attach_virtual_ex(&mut self, descriptor: &[u8; VIRTUAL_DESCRIPTOR_BYTES], name: &str) -> i32;
    /// `SDL_JoystickDetachVirtual`.
    fn detach_virtual(&mut self, index: i32) -> i32;
    /// `SDL_JoystickOpen` (`None` for a null pointer).
    fn joystick_open(&mut self, index: i32) -> Option<usize>;
    /// `SDL_JoystickClose`.
    fn joystick_close(&mut self, handle: usize);
    /// `SDL_JoystickInstanceID`.
    fn joystick_instance_id(&mut self, handle: usize) -> i32;
    /// `SDL_JoystickSetVirtualAxis`.
    fn set_virtual_axis(&mut self, handle: usize, axis: i32, value: i16) -> i32;
    /// `SDL_JoystickSetVirtualButton`.
    fn set_virtual_button(&mut self, handle: usize, button: i32, down: bool) -> i32;
    /// `SDL_JoystickUpdate`.
    fn joystick_update(&mut self);
    /// `SDL_NumJoysticks`.
    fn num_joysticks(&mut self) -> i32;
    /// `SDL_JoystickGetDeviceInstanceID` (raw `i32`).
    fn device_instance_id(&mut self, index: i32) -> i32;
    /// `process.env["SDL_NO_SIGNAL_HANDLERS"]` (`signal-hint.ts`).
    fn no_signal_handlers_env(&self) -> Option<String>;
    /// Rumble effects the host recorded since the last take
    /// (`VirtualControllerRumble` callbacks in TS). The host buffers
    /// them unbounded; the provider drains through its bounded queue
    /// so the drop-oldest cap is enforced at the provider boundary.
    fn take_rumble_effects(&mut self) -> Vec<VirtualControllerRumble>;
}

// ---------------------------------------------------------------------------
// `SdlControllers` in `controller.ts`: one event owner, with
// independently routed native handles. No gameplay or key bindings.

/// An opened controller (`OwnedController` in TS, internal there).
#[derive(Clone, Debug, PartialEq)]
struct OwnedController {
    handle: usize,
    instance: i32,
    ordinal: i32,
    virtual_device: bool,
    axes: [i16; CONTROLLER_AXIS_COUNT],
    buttons: [bool; CONTROLLER_BUTTON_COUNT],
    guid: Option<String>,
    name: String,
    serial: Option<String>,
}

/// Identity fields (`identity` in `controller.ts`).
#[derive(Clone, Debug, PartialEq)]
struct IdentityFields {
    guid: Option<String>,
    name: String,
    serial: Option<String>,
}

/// Which capability `operate` checks (`operate` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Capability {
    Rumble,
    TriggerRumble,
    Led,
    Sensor(ControllerSensor),
}

impl Capability {
    fn label(self) -> &'static str {
        match self {
            Self::Rumble => "rumble",
            Self::TriggerRumble => "triggerRumble",
            Self::Led => "led",
            Self::Sensor(sensor) => sensor.name(),
        }
    }
}

/// The controller event owner (`SdlControllers` in `controller.ts`).
/// The host is owned (like [`crate::ipx_host::NativeIpxTransport`]);
/// [`close`](Self::close) releases it, and dropping closes best-effort
/// (`[Symbol.dispose]` in TS).
pub struct SdlControllers<H: ControllerHost> {
    host: H,
    previous_event_state: i32,
    /// Opened devices by instance (TS `opened` map).
    opened: HashMap<i32, OwnedController>,
    /// Insertion order of `opened` (TS map iteration order).
    order: Vec<i32>,
    pending: Vec<ControllerEvent>,
    selections: Vec<ControllerSelection>,
    routes: Vec<Option<i32>>,
    /// Controllers skipped because SDL could not open them
    /// (`openFailures` in TS).
    pub open_failures: usize,
    closed: bool,
}

impl<H: ControllerHost> SdlControllers<H> {
    /// `SdlControllers.open` in `controller.ts`: fails while another
    /// provider owns the controller events. If [`discover`](#discover)
    /// fails, the provider closes itself before the error propagates,
    /// as in TS.
    pub fn open(host: H) -> Result<Self, String> {
        if CONTROLLER_OWNER
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("SDL controller events already have an owner".to_string());
        }
        let mut owner = Self {
            previous_event_state: 0,
            opened: HashMap::new(),
            order: Vec::new(),
            pending: Vec::new(),
            selections: Vec::new(),
            routes: Vec::new(),
            open_failures: 0,
            closed: false,
            host,
        };
        // `initialize()` in TS runs before the owner exists, so an
        // init failure releases the owner flag without shutdown.
        if let Err(error) = owner.initialize() {
            CONTROLLER_OWNER.store(false, Ordering::Release);
            return Err(error);
        }
        owner.previous_event_state = owner.host.game_controller_event_state(-1);
        owner.host.game_controller_event_state(1);
        let timestamp = owner.host.get_ticks();
        if let Err(error) = owner.discover(timestamp, None) {
            owner.close();
            return Err(error);
        }
        Ok(owner)
    }

    /// `closed` in `controller.ts` (`owner !== this` there).
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// `requireOpen` in `controller.ts`.
    fn require_open(&self) -> Result<(), String> {
        if self.closed {
            Err("SDL controller provider is closed".to_string())
        } else {
            Ok(())
        }
    }

    /// `checked` against this host's `SDL_GetError` text.
    fn host_checked(&mut self, value: i64, operation: &str) -> Result<i64, String> {
        let error = self.host.get_error();
        checked(value, operation, &error)
    }

    /// `initialize` in `controller.ts`.
    fn initialize(&mut self) -> Result<(), String> {
        self.host.set_main_ready();
        let hint = self.host.set_hint("SDL_NO_SIGNAL_HANDLERS", "1");
        let env = self.host.no_signal_handlers_env();
        require_no_signal_handlers(hint as i64, env.as_deref())?;
        let init = self.host.init_subsystem(SDL_CONTROLLER_SUBSYSTEM);
        self.host_checked(init as i64, "SDL_InitSubSystem controller")?;
        Ok(())
    }

    /// `identity` in `controller.ts`.
    fn identity(&mut self, handle: usize) -> IdentityFields {
        let mapping_text = native_string(self.host.game_controller_mapping(handle).as_deref());
        let guid = mapping_text.as_deref().and_then(mapping_guid);
        let name = native_string(self.host.game_controller_name(handle).as_deref())
            .unwrap_or_else(|| UNNAMED_CONTROLLER.to_string());
        let serial = native_string(self.host.game_controller_serial(handle).as_deref());
        IdentityFields { guid, name, serial }
    }

    /// `capabilities` in `controller.ts`.
    fn capabilities(&mut self, handle: usize) -> Result<ControllerCapabilities, String> {
        let mut axes = [false; CONTROLLER_AXIS_COUNT];
        for axis in 0..CONTROLLER_AXIS_COUNT {
            axes[axis] = self.host.game_controller_has_axis(handle, axis as i32) != 0;
        }
        let mut buttons = [false; CONTROLLER_BUTTON_COUNT];
        for button in 0..CONTROLLER_BUTTON_COUNT {
            buttons[button] = self.host.game_controller_has_button(handle, button as i32) != 0;
        }
        let rumble = self.host.game_controller_has_rumble(handle) != 0;
        let trigger_rumble = self.host.game_controller_has_rumble_triggers(handle) != 0;
        let led = self.host.game_controller_has_led(handle) != 0;
        let touchpads_value = self.host.game_controller_get_num_touchpads(handle);
        let touchpads = self.host_checked(
            touchpads_value as i64,
            "SDL_GameControllerGetNumTouchpads",
        )?;
        let mut sensors = Vec::new();
        for sensor in CONTROLLER_SENSORS {
            if self.host.game_controller_has_sensor(handle, sensor.code()) == 0 {
                continue;
            }
            sensors.push(ControllerSensorInfo {
                kind: sensor,
                enabled: self.host.game_controller_is_sensor_enabled(handle, sensor.code()) != 0,
                rate_hz: self.host.game_controller_get_sensor_data_rate(handle, sensor.code()),
            });
        }
        Ok(ControllerCapabilities {
            axes,
            buttons,
            rumble,
            trigger_rumble,
            led,
            touchpads,
            sensors,
        })
    }

    /// `describe` in `controller.ts`.
    fn describe_owned(&mut self, snapshot: &OwnedController) -> Result<ControllerDevice, String> {
        Ok(ControllerDevice {
            instance: snapshot.instance,
            name: snapshot.name.clone(),
            guid: snapshot.guid.clone(),
            serial: snapshot.serial.clone(),
            ordinal: snapshot.ordinal,
            virtual_device: snapshot.virtual_device,
            capabilities: self.capabilities(snapshot.handle)?,
        })
    }

    /// The owned host.
    pub fn host(&self) -> &H {
        &self.host
    }

    /// Mutable access to the owned host.
    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }
}

impl<H: ControllerHost> Drop for SdlControllers<H> {
    fn drop(&mut self) {
        self.close();
    }
}

impl<H: ControllerHost> SdlControllers<H> {
    /// `slot` in `controller.ts`.
    fn slot(&self, instance: i32) -> Option<usize> {
        self.routes
            .iter()
            .position(|route| *route == Some(instance))
    }

    /// `discover` in `controller.ts` (whole list, or one device index).
    fn discover(&mut self, timestamp: u32, device_index: Option<i32>) -> Result<(), String> {
        let count_value = self.host.num_joysticks();
        let count = self.host_checked(count_value as i64, "SDL_NumJoysticks")? as i32;
        let end = match device_index {
            None => count,
            Some(index) => count.min(index + 1),
        };
        let mut index = device_index.unwrap_or(0);
        while index >= 0 && index < end {
            self.open_device(timestamp, index);
            index += 1;
        }
        self.resolve(timestamp);
        Ok(())
    }

    /// One `discover` iteration in `controller.ts`: failed opens are
    /// counted and skipped (a later hotplug event retries).
    fn open_device(&mut self, timestamp: u32, index: i32) {
        let instance = self.host.joystick_device_instance_id(index);
        if instance < 0 || self.opened.contains_key(&instance) || self.host.is_game_controller(index) == 0 {
            return;
        }
        let Some(handle) = self.host.game_controller_open(index) else {
            self.open_failures += 1;
            return;
        };
        if self.finish_open(handle, instance, index, timestamp).is_err() {
            self.host.game_controller_close(handle);
            self.open_failures += 1;
        }
    }

    /// The fallible half of `discover` in `controller.ts` (every
    /// failure here becomes an `openFailures` increment).
    fn finish_open(
        &mut self,
        handle: usize,
        instance: i32,
        index: i32,
        timestamp: u32,
    ) -> Result<(), String> {
        let joystick_value = self.host.game_controller_get_joystick(handle);
        let error = self.host.get_error();
        let joystick = required(joystick_value, "SDL_GameControllerGetJoystick", &error)?;
        let id_value = self.host.joystick_instance_id(joystick);
        let observed = self.host_checked(id_value as i64, "SDL_JoystickInstanceID")? as i32;
        if observed != instance {
            return Err("SDL controller instance changed while opening".to_string());
        }
        let fields = self.identity(handle);
        let used: Vec<i32> = self
            .opened
            .values()
            .filter(|device| device.guid == fields.guid)
            .map(|device| device.ordinal)
            .collect();
        let ordinal = smallest_free_ordinal(&used);
        let mut axes = [0i16; CONTROLLER_AXIS_COUNT];
        for axis in 0..CONTROLLER_AXIS_COUNT {
            axes[axis] = self.host.game_controller_get_axis(handle, axis as i32);
        }
        let mut buttons = [false; CONTROLLER_BUTTON_COUNT];
        for button in 0..CONTROLLER_BUTTON_COUNT {
            buttons[button] = self.host.game_controller_get_button(handle, button as i32) != 0;
        }
        let device = OwnedController {
            handle,
            instance,
            ordinal,
            virtual_device: self.host.joystick_is_virtual(index) != 0,
            axes,
            buttons,
            guid: fields.guid,
            name: fields.name,
            serial: fields.serial,
        };
        let description = self.describe_owned(&device)?;
        self.opened.insert(instance, device);
        self.order.push(instance);
        self.pending.push(ControllerEvent::Connected {
            timestamp,
            device: description,
        });
        Ok(())
    }

    /// `remove` in `controller.ts`.
    fn remove(&mut self, instance: i32, timestamp: u32) {
        let slot = self.slot(instance);
        self.stop(instance);
        if let Some(device) = self.opened.remove(&instance) {
            self.host.game_controller_close(device.handle);
        }
        self.order.retain(|other| *other != instance);
        self.pending.push(ControllerEvent::Disconnected {
            timestamp,
            instance,
            slot,
        });
        self.resolve(timestamp);
    }

    /// `resolve` in `controller.ts` (stops vacated routes, then queues
    /// the assignment events).
    fn resolve(&mut self, timestamp: u32) {
        let devices: Vec<AssignmentDevice> = self
            .order
            .iter()
            .filter_map(|instance| self.opened.get(instance))
            .map(|device| AssignmentDevice {
                instance: device.instance,
                guid: device.guid.clone(),
                ordinal: device.ordinal,
                serial: device.serial.clone(),
            })
            .collect();
        let routes = resolve_assignments(&devices, &self.selections);
        let changes = assignment_changes(&self.routes, &routes);
        for change in changes {
            if let Some(previous) = change.previous {
                self.stop(previous);
            }
            self.pending.push(ControllerEvent::Assignment {
                timestamp,
                slot: change.slot,
                previous: change.previous,
                instance: change.instance,
            });
        }
        self.routes = routes;
    }

    /// `collect` in `controller.ts`.
    fn collect(&mut self) -> Result<(), String> {
        self.host.game_controller_update();
        loop {
            let mut bytes = [0u8; CONTROLLER_EVENT_BYTES];
            let count_value = self.host.peep_events(
                &mut bytes,
                CONTROLLER_EVENT_MIN,
                CONTROLLER_EVENT_MAX,
            );
            let count = self.host_checked(count_value as i64, "SDL_PeepEvents controller")?;
            if count == 0 {
                break;
            }
            let decoded = decode_controller_event(&bytes)?;
            match decoded {
                // ADDED carries a device index. Opening the whole final
                // device list here would open later arrivals before queued
                // removals release their ordinals.
                DecodedControllerEvent::Added { timestamp, device_index } => {
                    self.discover(timestamp, Some(device_index))?;
                }
                DecodedControllerEvent::Axis { timestamp, instance, axis, value } => {
                    if (axis as usize) < CONTROLLER_AXIS_COUNT
                        && self.opened.contains_key(&instance)
                    {
                        if let Some(device) = self.opened.get_mut(&instance) {
                            device.axes[axis as usize] = value;
                        }
                        self.pending.push(ControllerEvent::Axis {
                            timestamp,
                            slot: self.slot(instance),
                            instance,
                            axis,
                            value,
                        });
                    }
                }
                DecodedControllerEvent::Button { timestamp, instance, button, down } => {
                    if (button as usize) < CONTROLLER_BUTTON_COUNT
                        && self.opened.contains_key(&instance)
                    {
                        if let Some(device) = self.opened.get_mut(&instance) {
                            device.buttons[button as usize] = down;
                        }
                        self.pending.push(ControllerEvent::Button {
                            timestamp,
                            slot: self.slot(instance),
                            instance,
                            button,
                            down,
                        });
                    }
                }
                DecodedControllerEvent::Removed { timestamp, instance } => {
                    if self.opened.contains_key(&instance) {
                        self.remove(instance, timestamp);
                    }
                }
                DecodedControllerEvent::Remapped { timestamp, instance } => {
                    let Some(handle) = self.opened.get(&instance).map(|device| device.handle)
                    else {
                        continue;
                    };
                    let fields = self.identity(handle);
                    let mut axes = [0i16; CONTROLLER_AXIS_COUNT];
                    for axis in 0..CONTROLLER_AXIS_COUNT {
                        axes[axis] = self.host.game_controller_get_axis(handle, axis as i32);
                    }
                    let mut buttons = [false; CONTROLLER_BUTTON_COUNT];
                    for button in 0..CONTROLLER_BUTTON_COUNT {
                        buttons[button] =
                            self.host.game_controller_get_button(handle, button as i32) != 0;
                    }
                    if let Some(device) = self.opened.get_mut(&instance) {
                        device.guid = fields.guid;
                        device.name = fields.name;
                        device.serial = fields.serial;
                        device.axes = axes;
                        device.buttons = buttons;
                    }
                    let snapshot = self.opened.get(&instance).cloned();
                    let description = match snapshot {
                        Some(snapshot) => self.describe_owned(&snapshot)?,
                        None => continue,
                    };
                    self.pending.push(ControllerEvent::Remapped { timestamp, device: description });
                    self.resolve(timestamp);
                }
                DecodedControllerEvent::Touchpad { timestamp, instance, phase, touchpad, finger, x, y, pressure } => {
                    if self.opened.contains_key(&instance) {
                        self.pending.push(ControllerEvent::Touchpad {
                            timestamp,
                            slot: self.slot(instance),
                            instance,
                            phase,
                            touchpad,
                            finger,
                            x,
                            y,
                            pressure,
                        });
                    }
                }
                DecodedControllerEvent::Sensor { timestamp, instance, sensor, x, y, z, timestamp_us } => {
                    if self.opened.contains_key(&instance) {
                        self.pending.push(ControllerEvent::Sensor {
                            timestamp,
                            slot: self.slot(instance),
                            instance,
                            sensor,
                            x,
                            y,
                            z,
                            timestamp_us,
                        });
                    }
                }
                DecodedControllerEvent::Unrecognized { timestamp, instance, event_type, bytes } => {
                    if self.opened.contains_key(&instance) {
                        self.pending.push(ControllerEvent::Unrecognized {
                            timestamp,
                            slot: self.slot(instance),
                            instance,
                            event_type,
                            bytes,
                        });
                    }
                }
            }
        }
        // A device can disappear while SDL events are disabled by another
        // subsystem (`collect` tail in TS).
        let handles: Vec<(i32, usize)> = self
            .order
            .iter()
            .filter_map(|instance| self.opened.get(instance).map(|device| (*instance, device.handle)))
            .collect();
        let mut detached = Vec::new();
        for (instance, handle) in handles {
            if self.host.game_controller_get_attached(handle) == 0 {
                detached.push(instance);
            }
        }
        for instance in detached {
            let timestamp = self.host.get_ticks();
            self.remove(instance, timestamp);
        }
        Ok(())
    }

    /// `devices` in `controller.ts`.
    pub fn devices(&mut self) -> Result<Vec<ControllerDevice>, String> {
        self.require_open()?;
        let mut out = Vec::new();
        for instance in self.order.clone() {
            let Some(snapshot) = self.opened.get(&instance).cloned() else {
                continue;
            };
            out.push(self.describe_owned(&snapshot)?);
        }
        Ok(out)
    }

    /// `assignments` in `controller.ts`.
    pub fn assignments(&self) -> Result<Vec<Option<i32>>, String> {
        self.require_open()?;
        Ok(self.routes.clone())
    }

    /// `version` in `controller.ts`.
    pub fn version(&mut self) -> Result<String, String> {
        self.require_open()?;
        Ok(controller_runtime(&mut self.host).version)
    }

    /// `snapshot` in `controller.ts` (`null` for unknown or detached
    /// devices).
    pub fn snapshot(&mut self, instance: i32) -> Result<Option<ControllerState>, String> {
        self.require_open()?;
        let Some(handle) = self.opened.get(&instance).map(|device| device.handle) else {
            return Ok(None);
        };
        if self.host.game_controller_get_attached(handle) == 0 {
            return Ok(None);
        }
        let device = self.opened.get(&instance).unwrap();
        Ok(Some(ControllerState {
            axes: device.axes,
            buttons: device.buttons,
        }))
    }

    /// `setAssignments` in `controller.ts`.
    pub fn set_assignments(&mut self, selections: &[ControllerSelection]) -> Result<(), String> {
        self.require_open()?;
        for selection in selections {
            validate_selection(selection)?;
        }
        self.collect()?;
        self.selections = selections.iter().map(normalize_selection).collect();
        let timestamp = self.host.get_ticks();
        self.resolve(timestamp);
        Ok(())
    }

    /// `pollEvents` in `controller.ts`.
    pub fn poll_events(&mut self) -> Result<Vec<ControllerEvent>, String> {
        self.require_open()?;
        self.collect()?;
        Ok(std::mem::take(&mut self.pending))
    }

    /// Live polling loop over the host trait (`pollEvents` driven to idle).
    ///
    /// TS `InputRouter::pump` calls `pollEvents` once per frame; the
    /// `collect` step already drains the `SDL_PeepEvents` queue for
    /// `0x650..=0x66f` in one pass. This loop repeats that `collect`
    /// step until the queue is idle so a `discover` (hotplug) that
    /// enqueues further events within the same frame is fully drained
    /// without the caller having to invoke `poll_events` again.
    /// Behavior is bounded by the host: each `collect` round consumes
    /// the host's current event batch, so the loop terminates when
    /// the host has no more events.
    pub fn poll_live(&mut self) -> Result<Vec<ControllerEvent>, String> {
        self.require_open()?;
        let mut all = Vec::new();
        loop {
            self.collect()?;
            if self.pending.is_empty() {
                break;
            }
            all.extend(std::mem::take(&mut self.pending));
        }
        Ok(all)
    }

    /// Bounded variant of [`poll_live`]: at most `max_rounds`
    /// `collect` rounds, for callers that need a frame-budget cap.
    pub fn poll_live_bounded(&mut self, max_rounds: usize) -> Result<Vec<ControllerEvent>, String> {
        self.require_open()?;
        let mut all = Vec::new();
        for _ in 0..max_rounds {
            self.collect()?;
            if self.pending.is_empty() {
                break;
            }
            all.extend(std::mem::take(&mut self.pending));
        }
        Ok(all)
    }

    /// `addMapping` in `controller.ts`.
    pub fn add_mapping(&mut self, mapping: &str) -> Result<MappingOutcome, String> {
        self.require_open()?;
        validate_mapping(mapping)?;
        let mapping_bytes = c_string_bytes(mapping)?;
        let result_value = self.host.game_controller_add_mapping(&mapping_bytes);
        let result = self.host_checked(result_value as i64, "SDL_GameControllerAddMapping")?;
        let timestamp = self.host.get_ticks();
        self.discover(timestamp, None)?;
        Ok(if result == 0 {
            MappingOutcome::Updated
        } else {
            MappingOutcome::Added
        })
    }

    /// `operate` in `controller.ts`: disconnected and unsupported
    /// outcomes are reported, never thrown.
    fn operate(
        &mut self,
        instance: i32,
        capability: Capability,
        operation: &mut dyn FnMut(&mut H, usize) -> i32,
    ) -> Result<ControllerOperationResult, String> {
        self.require_open()?;
        let handle = self.opened.get(&instance).map(|device| device.handle);
        let handle = match handle {
            Some(handle) if self.host.game_controller_get_attached(handle) != 0 => handle,
            _ => {
                return Ok(ControllerOperationResult::Disconnected {
                    reason: format!("SDL controller {instance} is not connected"),
                });
            }
        };
        let name = self.opened.get(&instance).map(|device| device.name.clone()).unwrap_or_default();
        let support = self.capabilities(handle)?;
        let supported = match capability {
            Capability::Rumble => support.rumble,
            Capability::TriggerRumble => support.trigger_rumble,
            Capability::Led => support.led,
            Capability::Sensor(sensor) => support.sensors.iter().any(|entry| entry.kind == sensor),
        };
        if !supported {
            return Ok(ControllerOperationResult::Unsupported {
                reason: format!("{name} does not support {}", capability.label()),
            });
        }
        let result = operation(&mut self.host, handle);
        if result >= 0 {
            return Ok(ControllerOperationResult::Accepted);
        }
        let error = self.host.get_error();
        Ok(ControllerOperationResult::Failed {
            reason: if error.is_empty() {
                format!("SDL controller {} failed without an SDL error message", capability.label())
            } else {
                error
            },
        })
    }

    /// `rumble` in `controller.ts`.
    pub fn rumble(
        &mut self,
        instance: i32,
        low: f64,
        high: f64,
        duration_ms: u32,
    ) -> Result<ControllerOperationResult, String> {
        let low_magnitude = rumble_amplitude(low)?;
        let high_magnitude = rumble_amplitude(high)?;
        self.operate(instance, Capability::Rumble, &mut |host, handle| {
            host.game_controller_rumble(handle, low_magnitude, high_magnitude, duration_ms)
        })
    }

    /// `rumbleTriggers` in `controller.ts`.
    pub fn rumble_triggers(
        &mut self,
        instance: i32,
        left: f64,
        right: f64,
        duration_ms: u32,
    ) -> Result<ControllerOperationResult, String> {
        let left_magnitude = rumble_amplitude(left)?;
        let right_magnitude = rumble_amplitude(right)?;
        self.operate(instance, Capability::TriggerRumble, &mut |host, handle| {
            host.game_controller_rumble_triggers(handle, left_magnitude, right_magnitude, duration_ms)
        })
    }

    /// `setLed` in `controller.ts` (the `u8` arguments cover the full
    /// TS `0..255` range).
    pub fn set_led(
        &mut self,
        instance: i32,
        red: u8,
        green: u8,
        blue: u8,
    ) -> Result<ControllerOperationResult, String> {
        self.operate(instance, Capability::Led, &mut |host, handle| {
            host.game_controller_set_led(handle, red, green, blue)
        })
    }

    /// `setSensorEnabled` in `controller.ts`.
    pub fn set_sensor_enabled(
        &mut self,
        instance: i32,
        sensor: ControllerSensor,
        enabled: bool,
    ) -> Result<ControllerOperationResult, String> {
        self.operate(instance, Capability::Sensor(sensor), &mut |host, handle| {
            host.game_controller_set_sensor_enabled(handle, sensor.code(), enabled)
        })
    }

    /// `readSensor` in `controller.ts`.
    pub fn read_sensor(
        &mut self,
        instance: i32,
        sensor: ControllerSensor,
    ) -> Result<SensorReadResult, String> {
        let mut values = [0f32; 3];
        let outcome = self.operate(instance, Capability::Sensor(sensor), &mut |host, handle| {
            host.game_controller_get_sensor_data(handle, sensor.code(), &mut values)
        })?;
        Ok(match outcome {
            ControllerOperationResult::Accepted => SensorReadResult::Sample {
                x: values[0],
                y: values[1],
                z: values[2],
            },
            other => SensorReadResult::Outcome(other),
        })
    }

    /// `stop` in `controller.ts`: silence rumble on exit.
    fn stop(&mut self, instance: i32) {
        let Some(handle) = self.opened.get(&instance).map(|device| device.handle) else {
            return;
        };
        if self.host.game_controller_get_attached(handle) == 0 {
            return;
        }
        if self.host.game_controller_has_rumble(handle) != 0 {
            self.host.game_controller_rumble(handle, 0, 0, 0);
        }
        if self.host.game_controller_has_rumble_triggers(handle) != 0 {
            self.host.game_controller_rumble_triggers(handle, 0, 0, 0);
        }
    }

    /// `close` in `controller.ts` (idempotent; `Drop` calls it).
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        for instance in self.order.clone() {
            self.stop(instance);
            if let Some(device) = self.opened.remove(&instance) {
                self.host.game_controller_close(device.handle);
            }
        }
        self.order.clear();
        self.opened.clear();
        self.pending.clear();
        self.routes.clear();
        self.selections.clear();
        self.host.game_controller_event_state(self.previous_event_state);
        self.host.quit_subsystem(SDL_CONTROLLER_SUBSYSTEM);
        self.closed = true;
        CONTROLLER_OWNER.store(false, Ordering::Release);
    }
}

// ---------------------------------------------------------------------------
// `VirtualSdlController` in `controller.ts`: a real SDL virtual
// joystick, for platform diagnostics without fabricated input records.

/// Rumble callback kind (`VirtualControllerRumble.kind` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VirtualRumbleKind {
    Rumble,
    TriggerRumble,
}

impl VirtualRumbleKind {
    /// The TS string for this kind.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rumble => "rumble",
            Self::TriggerRumble => "trigger-rumble",
        }
    }
}

/// One rumble effect (`VirtualControllerRumble` in `controller.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VirtualControllerRumble {
    pub kind: VirtualRumbleKind,
    pub low: u16,
    pub high: u16,
}

/// `VirtualSdlController.attach` options in `controller.ts`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VirtualAttachOptions {
    pub name: Option<String>,
    pub rumble: bool,
}

/// The virtual controller (`VirtualSdlController` in `controller.ts`).
/// Dropping closes best-effort (`[Symbol.dispose]` in TS).
pub struct VirtualSdlController<H: VirtualControllerHost> {
    host: H,
    handle: Option<usize>,
    /// SDL instance id of the virtual joystick.
    pub instance: i32,
    effects: BoundedQueue<VirtualControllerRumble>,
}

impl<H: VirtualControllerHost> VirtualSdlController<H> {
    /// `VirtualSdlController.attach` in `controller.ts`.
    pub fn attach(mut host: H, options: VirtualAttachOptions) -> Result<Self, String> {
        host.set_main_ready();
        let hint = host.set_hint("SDL_NO_SIGNAL_HANDLERS", "1");
        let env = host.no_signal_handlers_env();
        require_no_signal_handlers(hint as i64, env.as_deref())?;
        let init = host.init_subsystem(SDL_CONTROLLER_SUBSYSTEM);
        let error = host.get_error();
        checked(init as i64, "SDL_InitSubSystem controller", &error)?;
        let mut index: i64 = -1;
        let mut pointer: Option<usize> = None;
        let mut attach = || -> Result<i32, String> {
            if !is_64bit_host(std::env::consts::ARCH) {
                return Err("SDL virtual descriptor requires a 64-bit host".to_string());
            }
            let name = options
                .name
                .clone()
                .unwrap_or_else(|| DEFAULT_VIRTUAL_CONTROLLER_NAME.to_string());
            c_string_bytes(&name)?;
            let descriptor = build_virtual_descriptor(name.as_ptr() as u64, None);
            let attached = host.attach_virtual_ex(&descriptor, &name);
            let error = host.get_error();
            index = checked(attached as i64, "SDL_JoystickAttachVirtualEx", &error)?;
            let opened = host.joystick_open(index as i32);
            let error = host.get_error();
            pointer = Some(required(opened, "SDL_JoystickOpen virtual", &error)?);
            let handle = pointer.unwrap();
            let instance_value = host.joystick_instance_id(handle);
            let error = host.get_error();
            let instance = checked(
                instance_value as i64,
                "SDL_JoystickInstanceID virtual",
                &error,
            )? as i32;
            // Virtual trigger joysticks use -32768 for the unpressed
            // end of their mapping.
            for axis in VIRTUAL_TRIGGER_AXES {
                let set = host.set_virtual_axis(handle, axis, VIRTUAL_TRIGGER_UNPRESSED);
                let error = host.get_error();
                checked(set as i64, "SDL_JoystickSetVirtualAxis trigger", &error)?;
            }
            host.joystick_update();
            Ok(instance)
        };
        match attach() {
            Ok(instance) => Ok(Self {
                host,
                handle: pointer,
                instance,
                effects: BoundedQueue::new(VIRTUAL_CONTROLLER_CAPACITY),
            }),
            Err(error) => {
                if index >= 0 {
                    host.detach_virtual(index as i32);
                }
                if let Some(handle) = pointer {
                    host.joystick_close(handle);
                }
                host.quit_subsystem(SDL_CONTROLLER_SUBSYSTEM);
                Err(error)
            }
        }
    }

    /// `closed` in `controller.ts` (`pointer === null` there).
    pub fn is_closed(&self) -> bool {
        self.handle.is_none()
    }

    /// `opened` in `controller.ts`.
    fn opened(&self) -> Result<usize, String> {
        match self.handle {
            Some(handle) => Ok(handle),
            None => Err("SDL virtual controller is closed".to_string()),
        }
    }

    /// `checked` against this host's `SDL_GetError` text.
    fn host_checked(&mut self, value: i32, operation: &str) -> Result<i32, String> {
        let error = self.host.get_error();
        Ok(checked(value as i64, operation, &error)? as i32)
    }

    /// `setAxis` in `controller.ts`.
    pub fn set_axis(&mut self, axis: i32, value: i16) -> Result<(), String> {
        let handle = self.opened()?;
        check_integer(axis as i64, 0, (CONTROLLER_AXIS_COUNT - 1) as i64, "Controller axis")?;
        check_integer(value as i64, -32768, 32767, "Controller axis value")?;
        let set = self.host.set_virtual_axis(handle, axis, value);
        self.host_checked(set, "SDL_JoystickSetVirtualAxis")?;
        self.host.joystick_update();
        Ok(())
    }

    /// `setButton` in `controller.ts`.
    pub fn set_button(&mut self, button: i32, down: bool) -> Result<(), String> {
        let handle = self.opened()?;
        check_integer(
            button as i64,
            0,
            (CONTROLLER_BUTTON_COUNT - 1) as i64,
            "Controller button",
        )?;
        let set = self.host.set_virtual_button(handle, button, down);
        self.host_checked(set, "SDL_JoystickSetVirtualButton")?;
        self.host.joystick_update();
        Ok(())
    }

    /// `drainRumble` in `controller.ts`: the host-recorded effects
    /// drain through the bounded queue, so the drop-oldest cap holds.
    pub fn drain_rumble(&mut self) -> Result<Vec<VirtualControllerRumble>, String> {
        self.opened()?;
        for effect in self.host.take_rumble_effects() {
            self.effects.push(effect);
        }
        Ok(self.effects.take_all())
    }

    /// `close` in `controller.ts` (idempotent; `Drop` calls it).
    pub fn close(&mut self) -> Result<(), String> {
        let Some(handle) = self.handle else {
            return Ok(());
        };
        let count_value = self.host.num_joysticks();
        let count = self.host_checked(count_value, "SDL_NumJoysticks virtual detach")?;
        for index in 0..count {
            if self.host.device_instance_id(index) == self.instance {
                let detach_value = self.host.detach_virtual(index);
                self.host_checked(detach_value, "SDL_JoystickDetachVirtual")?;
                break;
            }
        }
        self.handle = None;
        self.host.joystick_close(handle);
        self.host.quit_subsystem(SDL_CONTROLLER_SUBSYSTEM);
        Ok(())
    }

    /// The owned host.
    pub fn host(&self) -> &H {
        &self.host
    }

    /// Mutable access to the owned host.
    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }
}

impl<H: VirtualControllerHost> Drop for VirtualSdlController<H> {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Mutex, MutexGuard};

    // Serialize tests that `open` a provider (process-wide owner).
    static OPEN_LOCK: Mutex<()> = Mutex::new(());
    fn open_lock() -> MutexGuard<'static, ()> {
        OPEN_LOCK.lock().unwrap_or_else(|error| error.into_inner())
    }

    const GUID_A: &str = "03000000000000000000000000000000";
    const GUID_B: &str = "05000000000000000000000000000000";

    #[derive(Clone, Debug)]
    struct FakeSensor {
        code: i32,
        enabled: bool,
        rate: f32,
        data: [f32; 3],
    }

    #[derive(Clone, Debug)]
    struct FakeDevice {
        instance: i32,
        is_controller: bool,
        open_fails: bool,
        virtual_device: bool,
        name: Option<Vec<u8>>,
        serial: Option<Vec<u8>>,
        mapping: Option<Vec<u8>>,
        attached: bool,
        axes_has: Vec<bool>,
        buttons_has: Vec<bool>,
        axes: Vec<i16>,
        buttons: Vec<bool>,
        rumble: bool,
        trigger_rumble: bool,
        led: bool,
        touchpads: i32,
        sensors: Vec<FakeSensor>,
        op_result: i32,
        num_touchpads_fail: bool,
        joystick_id_override: Option<i32>,
    }

    impl FakeDevice {
        fn controller(instance: i32, guid: &str, name: &str, serial: Option<&str>) -> Self {
            Self {
                instance,
                is_controller: true,
                open_fails: false,
                virtual_device: false,
                name: Some(name.as_bytes().to_vec()),
                serial: serial.map(|text| text.as_bytes().to_vec()),
                mapping: Some(format!("{guid},{name},b3,").into_bytes()),
                attached: true,
                axes_has: vec![true; CONTROLLER_AXIS_COUNT],
                buttons_has: vec![true; CONTROLLER_BUTTON_COUNT],
                axes: vec![0; CONTROLLER_AXIS_COUNT],
                buttons: vec![false; CONTROLLER_BUTTON_COUNT],
                rumble: true,
                trigger_rumble: false,
                led: false,
                touchpads: 0,
                sensors: Vec::new(),
                op_result: 0,
                num_touchpads_fail: false,
                joystick_id_override: None,
            }
        }

        fn joystick(instance: i32) -> Self {
            Self {
                instance,
                is_controller: false,
                open_fails: false,
                virtual_device: false,
                name: Some(format!("joystick-{instance}").into_bytes()),
                serial: None,
                mapping: None,
                attached: true,
                axes_has: vec![false; CONTROLLER_AXIS_COUNT],
                buttons_has: vec![false; CONTROLLER_BUTTON_COUNT],
                axes: vec![0; CONTROLLER_AXIS_COUNT],
                buttons: vec![false; CONTROLLER_BUTTON_COUNT],
                rumble: false,
                trigger_rumble: false,
                led: false,
                touchpads: 0,
                sensors: Vec::new(),
                op_result: 0,
                num_touchpads_fail: false,
                joystick_id_override: None,
            }
        }
    }

    struct FakeControllerHost {
        devices: Vec<FakeDevice>,
        handles: HashMap<usize, usize>,
        joystick_handles: HashMap<usize, usize>,
        joystick_by_controller: HashMap<usize, usize>,
        next_handle: usize,
        next_joystick: usize,
        events: VecDeque<[u8; CONTROLLER_EVENT_BYTES]>,
        ticks: u32,
        error: String,
        hint_result: i32,
        init_result: i32,
        env: Option<String>,
        event_state_value: i32,
        version: [u8; 3],
        revision: String,
        rumble_calls: Vec<(i32, u16, u16, u32)>,
        trigger_calls: Vec<(i32, u16, u16, u32)>,
        led_calls: Vec<(i32, u8, u8, u8)>,
        sensor_enabled_calls: Vec<(i32, i32, bool)>,
        sensor_data_calls: Vec<(i32, i32)>,
        added_mappings: Vec<Vec<u8>>,
        add_mapping_result: i32,
        update_calls: usize,
        main_ready_calls: usize,
        quit_calls: usize,
        init_calls: usize,
        last_peep: Option<(u32, u32)>,
    }

    impl FakeControllerHost {
        fn new() -> Self {
            Self {
                devices: Vec::new(),
                handles: HashMap::new(),
                joystick_handles: HashMap::new(),
                joystick_by_controller: HashMap::new(),
                next_handle: 1,
                next_joystick: 100,
                events: VecDeque::new(),
                ticks: 100,
                error: String::new(),
                hint_result: 1,
                init_result: 0,
                env: None,
                event_state_value: 1,
                version: [2, 0, 17],
                revision: "rev-x".to_string(),
                rumble_calls: Vec::new(),
                trigger_calls: Vec::new(),
                led_calls: Vec::new(),
                sensor_enabled_calls: Vec::new(),
                sensor_data_calls: Vec::new(),
                added_mappings: Vec::new(),
                add_mapping_result: 1,
                update_calls: 0,
                main_ready_calls: 0,
                quit_calls: 0,
                init_calls: 0,
                last_peep: None,
            }
        }

        fn device(&self, handle: usize) -> &FakeDevice {
            &self.devices[self.handles[&handle]]
        }

        fn device_mut(&mut self, handle: usize) -> &mut FakeDevice {
            let index = self.handles[&handle];
            &mut self.devices[index]
        }

        fn push_event(&mut self, bytes: [u8; CONTROLLER_EVENT_BYTES]) {
            self.events.push_back(bytes);
        }
    }

    fn raw_event(event_type: u32, timestamp: u32, instance: i32) -> [u8; CONTROLLER_EVENT_BYTES] {
        let mut bytes = [0u8; CONTROLLER_EVENT_BYTES];
        bytes[0..4].copy_from_slice(&event_type.to_le_bytes());
        bytes[4..8].copy_from_slice(&timestamp.to_le_bytes());
        bytes[8..12].copy_from_slice(&instance.to_le_bytes());
        bytes
    }

    fn open_with(devices: Vec<FakeDevice>) -> SdlControllers<FakeControllerHost> {
        let mut host = FakeControllerHost::new();
        host.devices = devices;
        SdlControllers::open(host).unwrap()
    }

    impl ControllerHost for FakeControllerHost {
        fn set_main_ready(&mut self) {
            self.main_ready_calls += 1;
        }

        fn set_hint(&mut self, _name: &str, _value: &str) -> i32 {
            self.hint_result
        }

        fn get_error(&mut self) -> String {
            self.error.clone()
        }

        fn init_subsystem(&mut self, _subsystem: u32) -> i32 {
            self.init_calls += 1;
            self.init_result
        }

        fn quit_subsystem(&mut self, _subsystem: u32) {
            self.quit_calls += 1;
        }

        fn get_version(&mut self) -> [u8; 3] {
            self.version
        }

        fn get_revision(&mut self) -> String {
            self.revision.clone()
        }

        fn get_ticks(&mut self) -> u32 {
            self.ticks
        }

        fn num_joysticks(&mut self) -> i32 {
            self.devices.len() as i32
        }

        fn joystick_device_instance_id(&mut self, index: i32) -> i32 {
            self.devices[index as usize].instance
        }

        fn joystick_instance_id(&mut self, handle: usize) -> i32 {
            let index = self.joystick_handles[&handle];
            self.devices[index]
                .joystick_id_override
                .unwrap_or(self.devices[index].instance)
        }

        fn joystick_is_virtual(&mut self, index: i32) -> i32 {
            i32::from(self.devices[index as usize].virtual_device)
        }

        fn is_game_controller(&mut self, index: i32) -> i32 {
            i32::from(self.devices[index as usize].is_controller)
        }

        fn game_controller_open(&mut self, index: i32) -> Option<usize> {
            if self.devices[index as usize].open_fails {
                return None;
            }
            let handle = self.next_handle;
            self.next_handle += 1;
            let joystick = self.next_joystick;
            self.next_joystick += 1;
            self.handles.insert(handle, index as usize);
            self.joystick_handles.insert(joystick, index as usize);
            self.joystick_by_controller.insert(handle, joystick);
            Some(handle)
        }

        fn game_controller_close(&mut self, handle: usize) {
            self.handles.remove(&handle);
        }

        fn game_controller_get_joystick(&mut self, handle: usize) -> Option<usize> {
            self.joystick_by_controller.get(&handle).copied()
        }

        fn game_controller_get_attached(&mut self, handle: usize) -> i32 {
            i32::from(self.device(handle).attached)
        }

        fn game_controller_name(&mut self, handle: usize) -> Option<Vec<u8>> {
            self.device(handle).name.clone()
        }

        fn game_controller_serial(&mut self, handle: usize) -> Option<Vec<u8>> {
            self.device(handle).serial.clone()
        }

        fn game_controller_mapping(&mut self, handle: usize) -> Option<Vec<u8>> {
            self.device(handle).mapping.clone()
        }

        fn game_controller_add_mapping(&mut self, mapping: &[u8]) -> i32 {
            self.added_mappings.push(mapping.to_vec());
            self.add_mapping_result
        }

        fn game_controller_update(&mut self) {
            self.update_calls += 1;
        }

        fn game_controller_event_state(&mut self, state: i32) -> i32 {
            if state == -1 {
                return self.event_state_value;
            }
            let previous = self.event_state_value;
            self.event_state_value = state;
            previous
        }

        fn game_controller_has_axis(&mut self, handle: usize, axis: i32) -> i32 {
            i32::from(self.device(handle).axes_has[axis as usize])
        }

        fn game_controller_has_button(&mut self, handle: usize, button: i32) -> i32 {
            i32::from(self.device(handle).buttons_has[button as usize])
        }

        fn game_controller_get_axis(&mut self, handle: usize, axis: i32) -> i16 {
            self.device(handle).axes[axis as usize]
        }

        fn game_controller_get_button(&mut self, handle: usize, button: i32) -> u8 {
            self.device(handle).buttons[button as usize] as u8
        }

        fn game_controller_has_rumble(&mut self, handle: usize) -> i32 {
            i32::from(self.device(handle).rumble)
        }

        fn game_controller_has_rumble_triggers(&mut self, handle: usize) -> i32 {
            i32::from(self.device(handle).trigger_rumble)
        }

        fn game_controller_has_led(&mut self, handle: usize) -> i32 {
            i32::from(self.device(handle).led)
        }

        fn game_controller_rumble(
            &mut self,
            handle: usize,
            low: u16,
            high: u16,
            duration_ms: u32,
        ) -> i32 {
            let instance = self.device(handle).instance;
            let result = self.device(handle).op_result;
            self.rumble_calls.push((instance, low, high, duration_ms));
            result
        }

        fn game_controller_rumble_triggers(
            &mut self,
            handle: usize,
            left: u16,
            right: u16,
            duration_ms: u32,
        ) -> i32 {
            let instance = self.device(handle).instance;
            let result = self.device(handle).op_result;
            self.trigger_calls.push((instance, left, right, duration_ms));
            result
        }

        fn game_controller_set_led(&mut self, handle: usize, red: u8, green: u8, blue: u8) -> i32 {
            let instance = self.device(handle).instance;
            let result = self.device(handle).op_result;
            self.led_calls.push((instance, red, green, blue));
            result
        }

        fn game_controller_get_num_touchpads(&mut self, handle: usize) -> i32 {
            let device = self.device(handle);
            if device.num_touchpads_fail {
                -1
            } else {
                device.touchpads
            }
        }

        fn game_controller_has_sensor(&mut self, handle: usize, sensor: i32) -> i32 {
            let found = self
                .device(handle)
                .sensors
                .iter()
                .any(|entry| entry.code == sensor);
            i32::from(found)
        }

        fn game_controller_set_sensor_enabled(&mut self, handle: usize, sensor: i32, enabled: bool) -> i32 {
            let instance = self.device(handle).instance;
            let result = self.device(handle).op_result;
            self.sensor_enabled_calls.push((instance, sensor, enabled));
            result
        }

        fn game_controller_is_sensor_enabled(&mut self, handle: usize, sensor: i32) -> i32 {
            let found = self
                .device(handle)
                .sensors
                .iter()
                .find(|entry| entry.code == sensor);
            i32::from(found.is_some_and(|entry| entry.enabled))
        }

        fn game_controller_get_sensor_data_rate(&mut self, handle: usize, sensor: i32) -> f32 {
            self.device(handle)
                .sensors
                .iter()
                .find(|entry| entry.code == sensor)
                .map(|entry| entry.rate)
                .unwrap_or(0.0)
        }

        fn game_controller_get_sensor_data(
            &mut self,
            handle: usize,
            sensor: i32,
            values: &mut [f32; 3],
        ) -> i32 {
            let instance = self.device(handle).instance;
            self.sensor_data_calls.push((instance, sensor));
            if let Some(entry) = self
                .device(handle)
                .sensors
                .iter()
                .find(|entry| entry.code == sensor)
            {
                *values = entry.data;
            }
            self.device(handle).op_result
        }

        fn peep_events(
            &mut self,
            bytes: &mut [u8; CONTROLLER_EVENT_BYTES],
            min_type: u32,
            max_type: u32,
        ) -> i32 {
            self.last_peep = Some((min_type, max_type));
            match self.events.pop_front() {
                Some(event) => {
                    *bytes = event;
                    1
                }
                None => 0,
            }
        }

        fn no_signal_handlers_env(&self) -> Option<String> {
            self.env.clone()
        }
    }

    #[test]
    fn symbol_tables_match_ts() {
        assert_eq!(SDL2_CONTROLLER_SYMBOLS.len(), 41);
        assert_eq!(SDL2_VIRTUAL_SYMBOLS.len(), 7);
        assert_eq!(SDL_CONTROLLER_SUBSYSTEM, 0x2000);
        assert_eq!(
            SDL2_CONTROLLER_SYMBOLS[13],
            SdlSymbol {
                name: "SDL_GameControllerOpen",
                args: &["i32"],
                returns: "ptr",
            }
        );
        assert_eq!(SDL2_CONTROLLER_SYMBOLS[40].name, "SDL_PeepEvents");
        assert_eq!(SDL2_VIRTUAL_SYMBOLS[0].name, "SDL_JoystickAttachVirtualEx");
        assert_eq!(SDL2_VIRTUAL_SYMBOLS[6].name, "SDL_JoystickUpdate");
    }

    #[test]
    fn validation_kernels() {
        assert_eq!(c_string_bytes("abc").unwrap(), b"abc\0".to_vec());
        assert_eq!(
            c_string_bytes("a\0b").unwrap_err(),
            "SDL controller text contains NUL"
        );
        assert_eq!(native_string(None), None);
        assert_eq!(native_string(Some(b"pad\0rest")).as_deref(), Some("pad"));
        assert_eq!(native_string(Some(b"pad")).as_deref(), Some("pad"));
        assert_eq!(checked(3, "SDL_Op", "err").unwrap(), 3);
        assert_eq!(checked(-1, "SDL_Op", "boom").unwrap_err(), "SDL_Op: boom");
        assert_eq!(required(Some(5u8), "Op", "e").unwrap(), 5);
        assert_eq!(required(None::<u8>, "Op", "e").unwrap_err(), "Op: e");
        assert!(check_integer(0, 0, 0x7fff_ffff, "Controller ordinal").is_ok());
        assert_eq!(
            check_integer(-1, 0, 0x7fff_ffff, "Controller ordinal").unwrap_err(),
            "Controller ordinal must be an integer in 0..2147483647"
        );
        assert_eq!(rumble_amplitude(0.0).unwrap(), 0);
        assert_eq!(rumble_amplitude(1.0).unwrap(), 65535);
        assert_eq!(rumble_amplitude(0.5).unwrap(), 32768);
        assert!(rumble_amplitude(-0.01).is_err());
        assert!(rumble_amplitude(1.01).is_err());
        assert!(rumble_amplitude(f64::NAN).is_err());
        assert!(rumble_amplitude(f64::INFINITY).is_err());
    }

    #[test]
    fn guid_and_mapping_kernels() {
        assert_eq!(
            normalize_guid("03000000000000000000000000000000").as_deref(),
            Some("03000000000000000000000000000000")
        );
        assert_eq!(
            normalize_guid("0123456789ABCDEF0123456789ABCDEF").as_deref(),
            Some("0123456789abcdef0123456789abcdef")
        );
        assert_eq!(normalize_guid("short"), None);
        assert_eq!(normalize_guid("gg000000000000000000000000000000"), None);
        assert_eq!(
            mapping_guid("03000000000000000000000000000000,Pad,b3,").as_deref(),
            Some("03000000000000000000000000000000")
        );
        assert_eq!(mapping_guid("not-a-guid,Pad,b3,"), None);
        assert!(validate_mapping("03000000000000000000000000000000,Pad,b3,").is_ok());
        assert!(validate_mapping("03000000000000000000000000000000,Pad Name,a0,b1").is_ok());
        assert!(validate_mapping("03000000000000000000000000000000,Pad").is_err());
        assert!(validate_mapping("03000000000000000000000000000000,,b0").is_err());
        assert!(validate_mapping("xyz,Pad,b0").is_err());
        assert_eq!(
            validate_mapping("").unwrap_err(),
            "SDL controller mapping requires a GUID, name and bindings"
        );
    }

    #[test]
    fn sensor_table() {
        assert_eq!(ControllerSensor::Gyro.code(), 2);
        assert_eq!(ControllerSensor::GyroRight.code(), 6);
        assert_eq!(ControllerSensor::from_code(6), Some(ControllerSensor::GyroRight));
        assert_eq!(ControllerSensor::from_code(0), None);
        assert_eq!(ControllerSensor::from_code(7), None);
        assert_eq!(ControllerSensor::AccelerometerLeft.name(), "accelerometer-left");
        assert_eq!(
            ControllerSensor::from_name("gyro-left"),
            Some(ControllerSensor::GyroLeft)
        );
        assert_eq!(ControllerSensor::from_name("nope"), None);
        assert_eq!(CONTROLLER_SENSORS.len(), 6);
        for sensor in CONTROLLER_SENSORS {
            assert_eq!(ControllerSensor::from_code(sensor.code()), Some(sensor));
            assert_eq!(ControllerSensor::from_name(sensor.name()), Some(sensor));
        }
    }

    #[test]
    fn selection_validation() {
        assert!(validate_selection(&ControllerSelection::Automatic).is_ok());
        assert!(validate_selection(&ControllerSelection::None).is_ok());
        assert!(validate_selection(&ControllerSelection::Device {
            guid: GUID_A.to_string(),
            ordinal: 0
        })
        .is_ok());
        assert_eq!(
            validate_selection(&ControllerSelection::Device {
                guid: "bad".to_string(),
                ordinal: 0
            })
            .unwrap_err(),
            "Controller assignment GUID requires 32 hexadecimal digits"
        );
        assert_eq!(
            validate_selection(&ControllerSelection::Device {
                guid: GUID_A.to_string(),
                ordinal: -1
            })
            .unwrap_err(),
            "Controller ordinal must be an integer in 0..2147483647"
        );
        assert!(validate_selection(&ControllerSelection::Serial {
            guid: GUID_A.to_string(),
            serial: "S1".to_string()
        })
        .is_ok());
        assert_eq!(
            validate_selection(&ControllerSelection::Serial {
                guid: GUID_A.to_string(),
                serial: String::new()
            })
            .unwrap_err(),
            "Controller serial must be nonempty and contain no NUL"
        );
        assert_eq!(
            normalize_selection(&ControllerSelection::Device {
                guid: "0123456789ABCDEF0123456789ABCDEF".to_string(),
                ordinal: 2
            }),
            ControllerSelection::Device {
                guid: "0123456789abcdef0123456789abcdef".to_string(),
                ordinal: 2
            }
        );
    }

    fn assignment_device(instance: i32, guid: &str, ordinal: i32, serial: Option<&str>) -> AssignmentDevice {
        AssignmentDevice {
            instance,
            guid: Some(guid.to_string()),
            ordinal,
            serial: serial.map(str::to_string),
        }
    }

    #[test]
    fn assignment_resolution() {
        let devices = vec![
            assignment_device(11, GUID_A, 0, Some("s1")),
            assignment_device(12, GUID_A, 1, Some("s2")),
            assignment_device(13, GUID_B, 0, None),
        ];
        assert_eq!(
            resolve_assignments(&devices, &[ControllerSelection::Device {
                guid: GUID_A.to_string(),
                ordinal: 1
            }]),
            vec![Some(12)]
        );
        assert_eq!(
            resolve_assignments(&devices, &[ControllerSelection::Serial {
                guid: GUID_A.to_string(),
                serial: "s2".to_string()
            }]),
            vec![Some(12)]
        );
        assert_eq!(
            resolve_assignments(&devices, &[ControllerSelection::Serial {
                guid: GUID_A.to_string(),
                serial: "s9".to_string()
            }]),
            vec![None]
        );
        assert_eq!(
            resolve_assignments(&devices, &[ControllerSelection::Automatic]),
            vec![Some(11)]
        );
        assert_eq!(
            resolve_assignments(
                &devices,
                &[ControllerSelection::Automatic, ControllerSelection::Automatic]
            ),
            vec![Some(11), Some(12)]
        );
        // Explicit claims win regardless of slot order (TS two loops).
        assert_eq!(
            resolve_assignments(
                &devices,
                &[
                    ControllerSelection::Automatic,
                    ControllerSelection::Device {
                        guid: GUID_A.to_string(),
                        ordinal: 0
                    }
                ]
            ),
            vec![Some(12), Some(11)]
        );
        assert_eq!(
            resolve_assignments(
                &devices,
                &[ControllerSelection::None, ControllerSelection::Automatic]
            ),
            vec![None, Some(11)]
        );
        // Two identical serials are ambiguous: no unique match.
        let dup = vec![
            assignment_device(21, GUID_A, 0, Some("dup")),
            assignment_device(22, GUID_A, 1, Some("dup")),
        ];
        assert_eq!(
            resolve_assignments(&dup, &[ControllerSelection::Serial {
                guid: GUID_A.to_string(),
                serial: "dup".to_string()
            }]),
            vec![None]
        );
        assert_eq!(smallest_free_ordinal(&[]), 0);
        assert_eq!(smallest_free_ordinal(&[1]), 0);
        assert_eq!(smallest_free_ordinal(&[0]), 1);
        assert_eq!(smallest_free_ordinal(&[0, 1, 2]), 3);
        assert_eq!(
            assignment_changes(&[Some(11)], &[Some(12)]),
            vec![AssignmentChange { slot: 0, previous: Some(11), instance: Some(12) }]
        );
        assert_eq!(assignment_changes(&[Some(11)], &[Some(11)]), Vec::<AssignmentChange>::new());
        assert_eq!(
            assignment_changes(&[], &[Some(11)]),
            vec![AssignmentChange { slot: 0, previous: None, instance: Some(11) }]
        );
    }

    #[test]
    fn event_decode_kernel() {
        let axis = raw_event(SDL_CONTROLLER_EVENT_AXIS, 10, 1011);
        let mut bytes = axis;
        bytes[12] = 3;
        bytes[16..18].copy_from_slice(&(-1234i16).to_le_bytes());
        assert_eq!(
            decode_controller_event(&bytes).unwrap(),
            DecodedControllerEvent::Axis { timestamp: 10, instance: 1011, axis: 3, value: -1234 }
        );
        let mut down = raw_event(SDL_CONTROLLER_EVENT_BUTTON_DOWN, 11, 1011);
        down[12] = 7;
        assert_eq!(
            decode_controller_event(&down).unwrap(),
            DecodedControllerEvent::Button { timestamp: 11, instance: 1011, button: 7, down: true }
        );
        let mut up = raw_event(SDL_CONTROLLER_EVENT_BUTTON_UP, 12, 1011);
        up[12] = 7;
        assert_eq!(
            decode_controller_event(&up).unwrap(),
            DecodedControllerEvent::Button { timestamp: 12, instance: 1011, button: 7, down: false }
        );
        assert_eq!(
            decode_controller_event(&raw_event(SDL_CONTROLLER_EVENT_ADDED, 13, 4)).unwrap(),
            DecodedControllerEvent::Added { timestamp: 13, device_index: 4 }
        );
        assert_eq!(
            decode_controller_event(&raw_event(SDL_CONTROLLER_EVENT_REMOVED, 14, 1011)).unwrap(),
            DecodedControllerEvent::Removed { timestamp: 14, instance: 1011 }
        );
        let mut touch = raw_event(SDL_CONTROLLER_EVENT_TOUCHPAD_DOWN, 15, 1011);
        touch[12..16].copy_from_slice(&1i32.to_le_bytes());
        touch[16..20].copy_from_slice(&2i32.to_le_bytes());
        touch[20..24].copy_from_slice(&0.25f32.to_le_bytes());
        touch[24..28].copy_from_slice(&0.5f32.to_le_bytes());
        touch[28..32].copy_from_slice(&0.75f32.to_le_bytes());
        assert_eq!(
            decode_controller_event(&touch).unwrap(),
            DecodedControllerEvent::Touchpad {
                timestamp: 15,
                instance: 1011,
                phase: TouchpadPhase::Down,
                touchpad: 1,
                finger: 2,
                x: 0.25,
                y: 0.5,
                pressure: 0.75,
            }
        );
        let mut sensor = raw_event(SDL_CONTROLLER_EVENT_SENSOR, 16, 1011);
        sensor[12..16].copy_from_slice(&2i32.to_le_bytes());
        sensor[16..20].copy_from_slice(&1.0f32.to_le_bytes());
        sensor[20..24].copy_from_slice(&2.0f32.to_le_bytes());
        sensor[24..28].copy_from_slice(&3.0f32.to_le_bytes());
        sensor[32..40].copy_from_slice(&987_654u64.to_le_bytes());
        assert_eq!(
            decode_controller_event(&sensor).unwrap(),
            DecodedControllerEvent::Sensor {
                timestamp: 16,
                instance: 1011,
                sensor: ControllerSensor::Gyro,
                x: 1.0,
                y: 2.0,
                z: 3.0,
                timestamp_us: 987_654,
            }
        );
        let mut unknown_sensor = raw_event(SDL_CONTROLLER_EVENT_SENSOR, 17, 1011);
        unknown_sensor[12..16].copy_from_slice(&99i32.to_le_bytes());
        match decode_controller_event(&unknown_sensor).unwrap() {
            DecodedControllerEvent::Unrecognized { event_type, bytes, .. } => {
                assert_eq!(event_type, SDL_CONTROLLER_EVENT_SENSOR);
                assert_eq!(bytes.len(), CONTROLLER_EVENT_BYTES);
            }
            other => panic!("unexpected {other:?}"),
        }
        match decode_controller_event(&raw_event(0x777, 18, 1011)).unwrap() {
            DecodedControllerEvent::Unrecognized { event_type, .. } => assert_eq!(event_type, 0x777),
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(
            decode_controller_event(&[0u8; 10]).unwrap_err(),
            "Truncated SDL controller event"
        );
    }

    #[test]
    fn virtual_descriptor_and_arch() {
        let read_u16 = |bytes: &[u8; VIRTUAL_DESCRIPTOR_BYTES], offset: usize| {
            u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
        };
        let read_u32 = |bytes: &[u8; VIRTUAL_DESCRIPTOR_BYTES], offset: usize| {
            u32::from_le_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ])
        };
        let read_u64 = |bytes: &[u8; VIRTUAL_DESCRIPTOR_BYTES], offset: usize| {
            u64::from_le_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
                bytes[offset + 4],
                bytes[offset + 5],
                bytes[offset + 6],
                bytes[offset + 7],
            ])
        };
        let plain = build_virtual_descriptor(0x1122_3344_5566_7788, None);
        assert_eq!(read_u16(&plain, 0), 1);
        assert_eq!(read_u16(&plain, 2), 1);
        assert_eq!(read_u16(&plain, 4), CONTROLLER_AXIS_COUNT as u16);
        assert_eq!(read_u16(&plain, 6), CONTROLLER_BUTTON_COUNT as u16);
        assert_eq!(read_u32(&plain, 16), (1u32 << 21) - 1);
        assert_eq!(read_u32(&plain, 20), (1u32 << 6) - 1);
        assert_eq!(read_u64(&plain, 24), 0x1122_3344_5566_7788);
        assert_eq!(read_u64(&plain, 56), 0);
        assert_eq!(read_u64(&plain, 64), 0);
        let with_callbacks = build_virtual_descriptor(1, Some((0xAAAA, 0xBBBB)));
        assert_eq!(read_u64(&with_callbacks, 56), 0xAAAA);
        assert_eq!(read_u64(&with_callbacks, 64), 0xBBBB);
        assert!(is_64bit_host("x64"));
        assert!(is_64bit_host("arm64"));
        assert!(is_64bit_host("x86_64"));
        assert!(is_64bit_host("aarch64"));
        assert!(!is_64bit_host("arm"));
        assert!(!is_64bit_host("x32"));
        assert_eq!(VIRTUAL_TRIGGER_AXES, [4, 5]);
        assert_eq!(VIRTUAL_TRIGGER_UNPRESSED, -32768);
        assert_eq!(VirtualRumbleKind::Rumble.as_str(), "rumble");
        assert_eq!(VirtualRumbleKind::TriggerRumble.as_str(), "trigger-rumble");
        assert_eq!(TouchpadPhase::Motion.as_str(), "motion");
        assert_eq!(MappingOutcome::Added.as_str(), "added");
        assert_eq!(MappingOutcome::Updated.as_str(), "updated");
        assert_eq!(ControllerOperationResult::Accepted.kind(), "accepted");
        assert_eq!(
            ControllerOperationResult::Failed { reason: "r".to_string() }.reason(),
            "r"
        );
        let mut host = FakeControllerHost::new();
        assert_eq!(
            controller_runtime(&mut host),
            ControllerRuntime { version: "2.0.17".to_string(), revision: "rev-x".to_string() }
        );
    }

    #[test]
    fn open_discovers_with_ordinals_and_defaults() {
        let _guard = open_lock();
        let mut provider = open_with(vec![
            FakeDevice::controller(1011, GUID_A, "Pad A", Some("S1")),
            FakeDevice::joystick(2001),
            FakeDevice::controller(1012, GUID_A, "Pad A", Some("S1")),
        ]);
        assert!(!provider.is_closed());
        assert_eq!(provider.open_failures, 0);
        assert_eq!(provider.version().unwrap(), "2.0.17");
        let devices = provider.devices().unwrap();
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].instance, 1011);
        assert_eq!(devices[0].ordinal, 0);
        assert_eq!(devices[1].instance, 1012);
        assert_eq!(devices[1].ordinal, 1);
        assert_eq!(devices[0].guid.as_deref(), Some(GUID_A));
        assert_eq!(devices[0].name, "Pad A");
        assert!(devices[0].capabilities.rumble);
        assert!(devices[0].capabilities.axes.iter().all(|axis| *axis));
        assert_eq!(devices[0].capabilities.touchpads, 0);
        let events = provider.poll_events().unwrap();
        assert_eq!(events.len(), 2);
        assert!(matches!(
            events[0],
            ControllerEvent::Connected { timestamp: 100, .. }
        ));
        // Queue drains.
        assert!(provider.poll_events().unwrap().is_empty());
        assert_eq!(provider.host().last_peep, Some((0x650, 0x66f)));
        provider.close();
        assert!(provider.is_closed());
    }

    #[test]
    fn snapshot_reflects_buffered_state() {
        let _guard = open_lock();
        let mut provider = open_with(vec![FakeDevice::controller(1011, GUID_A, "Pad A", Some("S1"))]);
        provider.poll_events().unwrap(); // drain Connected
        // `snapshot` returns the buffered state (`device.axes` in TS),
        // so drive it through axis/button events.
        let mut axis = raw_event(SDL_CONTROLLER_EVENT_AXIS, 500, 1011);
        axis[12] = 0;
        axis[16..18].copy_from_slice(&1234i16.to_le_bytes());
        let mut down = raw_event(SDL_CONTROLLER_EVENT_BUTTON_DOWN, 501, 1011);
        down[12] = 3;
        provider.host_mut().push_event(axis);
        provider.host_mut().push_event(down);
        provider.poll_events().unwrap();
        let state = provider.snapshot(1011).unwrap().unwrap();
        assert_eq!(state.axes[0], 1234);
        assert!(state.buttons[3]);
        assert!(provider.snapshot(999).unwrap().is_none());
        // Detached devices snapshot to null.
        let any_handle = provider.host_mut().handles.keys().next().copied().unwrap();
        provider.host_mut().device_mut(any_handle).attached = false;
        assert!(provider.snapshot(1011).unwrap().is_none());
        provider.close();
    }

    #[test]
    fn assignments_route_and_silence_vacated() {
        let _guard = open_lock();
        let mut provider = open_with(vec![
            FakeDevice::controller(1011, GUID_A, "Pad A", Some("S1")),
            FakeDevice::controller(1012, GUID_A, "Pad A", Some("S1")),
        ]);
        // Uppercase GUID folds to lowercase (TS normalization).
        provider
            .set_assignments(&[ControllerSelection::Device {
                guid: "03000000000000000000000000000000".to_string(),
                ordinal: 1,
            }])
            .unwrap();
        assert_eq!(provider.assignments().unwrap(), vec![Some(1012)]);
        let events = provider.poll_events().unwrap();
        assert!(events.iter().any(|event| matches!(
            event,
            ControllerEvent::Assignment {
                slot: 0,
                previous: None,
                instance: Some(1012),
                ..
            }
        )));
        // Automatic reclaims the first unclaimed; the vacated route rumbles to zero.
        provider.set_assignments(&[ControllerSelection::Automatic]).unwrap();
        assert_eq!(provider.assignments().unwrap(), vec![Some(1011)]);
        assert!(provider
            .host()
            .rumble_calls
            .iter()
            .any(|(instance, low, high, duration)| *instance == 1012 && *low == 0 && *high == 0 && *duration == 0));
        provider.close();
    }

    #[test]
    fn serial_selection_and_ambiguity() {
        let _guard = open_lock();
        let mut provider = open_with(vec![
            FakeDevice::controller(1011, GUID_A, "Pad A", Some("S1")),
            FakeDevice::controller(1012, GUID_A, "Pad A", Some("S2")),
        ]);
        provider
            .set_assignments(&[ControllerSelection::Serial {
                guid: GUID_A.to_string(),
                serial: "S2".to_string(),
            }])
            .unwrap();
        assert_eq!(provider.assignments().unwrap(), vec![Some(1012)]);
        // Invalid selection fails before re-resolution.
        assert_eq!(
            provider
                .set_assignments(&[ControllerSelection::Device {
                    guid: "bad".to_string(),
                    ordinal: 0
                }])
                .unwrap_err(),
            "Controller assignment GUID requires 32 hexadecimal digits"
        );
        assert_eq!(provider.assignments().unwrap(), vec![Some(1012)]);
        provider.close();
    }

    #[test]
    fn axis_button_events_update_state() {
        let _guard = open_lock();
        let mut provider = open_with(vec![FakeDevice::controller(1011, GUID_A, "Pad A", Some("S1"))]);
        provider.poll_events().unwrap(); // drain Connected
        let mut axis = raw_event(SDL_CONTROLLER_EVENT_AXIS, 200, 1011);
        axis[12] = 2;
        axis[16..18].copy_from_slice(&(-1000i16).to_le_bytes());
        // Out-of-range axis, unknown instance, and a button pair.
        let mut bad_axis = raw_event(SDL_CONTROLLER_EVENT_AXIS, 201, 1011);
        bad_axis[12] = 9;
        let mut ghost = raw_event(SDL_CONTROLLER_EVENT_AXIS, 202, 9999);
        ghost[12] = 0;
        let mut down = raw_event(SDL_CONTROLLER_EVENT_BUTTON_DOWN, 203, 1011);
        down[12] = 4;
        let mut up = raw_event(SDL_CONTROLLER_EVENT_BUTTON_UP, 204, 1011);
        up[12] = 4;
        provider.host_mut().push_event(axis);
        provider.host_mut().push_event(bad_axis);
        provider.host_mut().push_event(ghost);
        provider.host_mut().push_event(down);
        provider.host_mut().push_event(up);
        let events = provider.poll_events().unwrap();
        assert_eq!(events.len(), 3);
        assert!(matches!(
            events[0],
            ControllerEvent::Axis { axis: 2, value: -1000, instance: 1011, .. }
        ));
        assert!(matches!(
            events[1],
            ControllerEvent::Button { button: 4, down: true, .. }
        ));
        assert!(matches!(
            events[2],
            ControllerEvent::Button { button: 4, down: false, .. }
        ));
        let state = provider.snapshot(1011).unwrap().unwrap();
        assert_eq!(state.axes[2], -1000);
        assert!(!state.buttons[4]);
        provider.close();
    }

    #[test]
    fn touchpad_sensor_and_unrecognized_events() {
        let _guard = open_lock();
        let mut provider = open_with(vec![FakeDevice::controller(1011, GUID_A, "Pad A", Some("S1"))]);
        provider.poll_events().unwrap();
        let mut touch = raw_event(SDL_CONTROLLER_EVENT_TOUCHPAD_MOTION, 300, 1011);
        touch[12..16].copy_from_slice(&0i32.to_le_bytes());
        touch[16..20].copy_from_slice(&5i32.to_le_bytes());
        touch[20..24].copy_from_slice(&0.1f32.to_le_bytes());
        touch[24..28].copy_from_slice(&0.2f32.to_le_bytes());
        touch[28..32].copy_from_slice(&0.9f32.to_le_bytes());
        let mut sensor = raw_event(SDL_CONTROLLER_EVENT_SENSOR, 301, 1011);
        sensor[12..16].copy_from_slice(&1i32.to_le_bytes());
        sensor[16..20].copy_from_slice(&(1.5f32).to_le_bytes());
        sensor[20..24].copy_from_slice(&(2.5f32).to_le_bytes());
        sensor[24..28].copy_from_slice(&(3.5f32).to_le_bytes());
        sensor[32..40].copy_from_slice(&123u64.to_le_bytes());
        let mut unknown_sensor = raw_event(SDL_CONTROLLER_EVENT_SENSOR, 302, 1011);
        unknown_sensor[12..16].copy_from_slice(&99i32.to_le_bytes());
        provider.host_mut().push_event(touch);
        provider.host_mut().push_event(sensor);
        provider.host_mut().push_event(unknown_sensor);
        provider.host_mut().push_event(raw_event(0x777, 303, 1011));
        let events = provider.poll_events().unwrap();
        assert_eq!(events.len(), 4);
        assert!(matches!(
            events[0],
            ControllerEvent::Touchpad { phase: TouchpadPhase::Motion, finger: 5, .. }
        ));
        assert!(matches!(
            events[1],
            ControllerEvent::Sensor { sensor: ControllerSensor::Accelerometer, x: 1.5, z: 3.5, timestamp_us: 123, .. }
        ));
        assert!(matches!(
            &events[2],
            ControllerEvent::Unrecognized { event_type: 0x659, bytes, .. } if bytes.len() == 56
        ));
        assert!(matches!(
            &events[3],
            ControllerEvent::Unrecognized { event_type: 0x777, .. }
        ));
        provider.close();
    }

    #[test]
    fn removed_remapped_and_added_flow() {
        let _guard = open_lock();
        let mut provider = open_with(vec![
            FakeDevice::controller(1011, GUID_A, "Pad A", Some("S1")),
            FakeDevice::controller(1012, GUID_A, "Pad A", Some("S1")),
        ]);
        provider.set_assignments(&[ControllerSelection::Automatic]).unwrap();
        provider.poll_events().unwrap();
        // Remap the first pad: name + live axes resync.
        let target: usize = provider
            .host()
            .handles
            .iter()
            .find_map(|(handle, index)| {
                if provider.host().devices[*index].instance == 1011 {
                    Some(*handle)
                } else {
                    None
                }
            })
            .unwrap();
        provider.host_mut().device_mut(target).name = Some(b"Renamed".to_vec());
        provider.host_mut().device_mut(target).axes[1] = 77;
        provider.host_mut().push_event(raw_event(SDL_CONTROLLER_EVENT_REMAPPED, 400, 1011));
        let events = provider.poll_events().unwrap();
        assert!(events.iter().any(|event| matches!(
            event,
            ControllerEvent::Remapped { device, .. } if device.name == "Renamed"
        )));
        assert_eq!(provider.snapshot(1011).unwrap().unwrap().axes[1], 77);
        // Removal: disconnect plus automatic reclaim by the second pad.
        provider.host_mut().push_event(raw_event(SDL_CONTROLLER_EVENT_REMOVED, 401, 1011));
        let events = provider.poll_events().unwrap();
        assert!(events.iter().any(|event| matches!(
            event,
            ControllerEvent::Disconnected { instance: 1011, slot: Some(0), .. }
        )));
        assert!(events.iter().any(|event| matches!(
            event,
            ControllerEvent::Assignment { previous: Some(1011), instance: Some(1012), .. }
        )));
        assert_eq!(provider.devices().unwrap().len(), 1);
        // Hotplug: new device arrives via ADDED (device index 2).
        provider.host_mut().devices.push(FakeDevice::controller(1013, GUID_B, "Pad B", None));
        provider.host_mut().push_event(raw_event(SDL_CONTROLLER_EVENT_ADDED, 402, 2));
        let events = provider.poll_events().unwrap();
        assert!(events.iter().any(|event| matches!(
            event,
            ControllerEvent::Connected { device, .. } if device.instance == 1013
        )));
        provider.close();
    }

    #[test]
    fn detached_tail_removes_without_event() {
        let _guard = open_lock();
        let mut provider = open_with(vec![FakeDevice::controller(1011, GUID_A, "Pad A", Some("S1"))]);
        provider.poll_events().unwrap();
        let any_handle = provider.host_mut().handles.keys().next().copied().unwrap();
        provider.host_mut().device_mut(any_handle).attached = false;
        let events = provider.poll_events().unwrap();
        assert_eq!(events.len(), 1);
        assert!(matches!(
            events[0],
            ControllerEvent::Disconnected { instance: 1011, timestamp: 100, .. }
        ));
        assert!(provider.devices().unwrap().is_empty());
        provider.close();
    }

    #[test]
    fn add_mapping_outcomes() {
        let _guard = open_lock();
        let mut provider = open_with(vec![FakeDevice::controller(1011, GUID_A, "Pad A", Some("S1"))]);
        let mapping = format!("{GUID_B},Pad B,b3,");
        assert_eq!(provider.add_mapping(&mapping).unwrap(), MappingOutcome::Added);
        assert_eq!(provider.host().added_mappings.len(), 1);
        provider.host_mut().add_mapping_result = 0;
        assert_eq!(provider.add_mapping(&mapping).unwrap(), MappingOutcome::Updated);
        assert_eq!(
            provider.add_mapping("no-guid,Pad,b3,").unwrap_err(),
            "SDL controller mapping requires a GUID, name and bindings"
        );
        assert_eq!(
            provider.add_mapping("03000000000000000000000000000000,Pa\0d,b3,").unwrap_err(),
            "SDL controller text contains NUL"
        );
        provider.close();
    }

    #[test]
    fn rumble_led_and_trigger_operations() {
        let _guard = open_lock();
        let mut provider = open_with(vec![FakeDevice::controller(1011, GUID_A, "Pad A", Some("S1"))]);
        assert_eq!(
            provider.rumble(1011, 0.5, 1.0, 100).unwrap(),
            ControllerOperationResult::Accepted
        );
        assert!(provider
            .host()
            .rumble_calls
            .iter()
            .any(|(instance, low, high, duration)| *instance == 1011 && *low == 32768 && *high == 65535 && *duration == 100));
        // Bad amplitudes are RangeErrors before any host call.
        assert_eq!(
            provider.rumble(1011, 2.0, 0.0, 0).unwrap_err(),
            "Rumble amplitude must be finite and in 0..1"
        );
        // Trigger rumble is unsupported on this device.
        assert_eq!(
            provider.rumble_triggers(1011, 0.5, 0.5, 0).unwrap(),
            ControllerOperationResult::Unsupported {
                reason: "Pad A does not support triggerRumble".to_string()
            }
        );
        // Unknown instance is disconnected.
        assert_eq!(
            provider.rumble(999, 0.5, 0.5, 0).unwrap(),
            ControllerOperationResult::Disconnected {
                reason: "SDL controller 999 is not connected".to_string()
            }
        );
        // Failing host operation with no SDL error text falls back.
        let any_handle = provider.host_mut().handles.keys().next().copied().unwrap();
        provider.host_mut().device_mut(any_handle).op_result = -1;
        assert_eq!(
            provider.rumble(1011, 0.5, 0.5, 0).unwrap(),
            ControllerOperationResult::Failed {
                reason: "SDL controller rumble failed without an SDL error message".to_string()
            }
        );
        // With SDL error text, the text wins.
        provider.host_mut().error = "rumble boom".to_string();
        assert_eq!(
            provider.rumble(1011, 0.5, 0.5, 0).unwrap(),
            ControllerOperationResult::Failed { reason: "rumble boom".to_string() }
        );
        // LED support flip.
        provider.host_mut().device_mut(any_handle).op_result = 0;
        assert!(matches!(
            provider.set_led(1011, 255, 128, 0).unwrap(),
            ControllerOperationResult::Unsupported { .. }
        ));
        provider.host_mut().device_mut(any_handle).led = true;
        assert_eq!(
            provider.set_led(1011, 255, 128, 0).unwrap(),
            ControllerOperationResult::Accepted
        );
        assert_eq!(provider.host().led_calls.last(), Some(&(1011, 255, 128, 0)));
        provider.host_mut().device_mut(any_handle).trigger_rumble = true;
        assert_eq!(
            provider.rumble_triggers(1011, 0.25, 0.75, 50).unwrap(),
            ControllerOperationResult::Accepted
        );
        assert!(provider
            .host()
            .trigger_calls
            .iter()
            .any(|(instance, left, right, duration)| *instance == 1011 && *left == 16384 && *right == 49151 && *duration == 50));
        provider.close();
    }

    #[test]
    fn sensor_operations() {
        let _guard = open_lock();
        let mut device = FakeDevice::controller(1011, GUID_A, "Pad A", Some("S1"));
        device.sensors.push(FakeSensor { code: 2, enabled: false, rate: 100.0, data: [1.0, 2.0, 3.0] });
        let mut provider = open_with(vec![device]);
        // The capability lists the gyro with its rate.
        let devices = provider.devices().unwrap();
        assert_eq!(devices[0].capabilities.sensors.len(), 1);
        assert_eq!(devices[0].capabilities.sensors[0].kind, ControllerSensor::Gyro);
        assert_eq!(devices[0].capabilities.sensors[0].rate_hz, 100.0);
        assert!(!devices[0].capabilities.sensors[0].enabled);
        assert_eq!(
            provider.set_sensor_enabled(1011, ControllerSensor::Gyro, true).unwrap(),
            ControllerOperationResult::Accepted
        );
        assert_eq!(
            provider.read_sensor(1011, ControllerSensor::Gyro).unwrap(),
            SensorReadResult::Sample { x: 1.0, y: 2.0, z: 3.0 }
        );
        assert_eq!(
            provider.set_sensor_enabled(1011, ControllerSensor::Accelerometer, true).unwrap(),
            ControllerOperationResult::Unsupported {
                reason: "Pad A does not support accelerometer".to_string()
            }
        );
        assert_eq!(
            provider.read_sensor(1011, ControllerSensor::Accelerometer).unwrap(),
            SensorReadResult::Outcome(ControllerOperationResult::Unsupported {
                reason: "Pad A does not support accelerometer".to_string()
            })
        );
        provider.close();
    }

    #[test]
    fn open_failures_are_counted() {
        let _guard = open_lock();
        let mut failing = FakeDevice::controller(1011, GUID_A, "Pad A", None);
        failing.open_fails = true;
        let mut mismatched = FakeDevice::controller(1012, GUID_A, "Pad A", None);
        mismatched.joystick_id_override = Some(999);
        let mut touchpad = FakeDevice::controller(1013, GUID_A, "Pad A", None);
        touchpad.num_touchpads_fail = true;
        let mut provider = open_with(vec![failing, mismatched, touchpad, FakeDevice::controller(1014, GUID_B, "Pad B", None)]);
        assert_eq!(provider.open_failures, 3);
        let devices = provider.devices().unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].instance, 1014);
        provider.close();
    }

    #[test]
    fn lifecycle_errors_and_single_owner() {
        let _guard = open_lock();
        // Init failure: error propagates and the owner is released.
        let mut bad_host = FakeControllerHost::new();
        bad_host.init_result = -1;
        bad_host.error = "no init".to_string();
        assert_eq!(
            SdlControllers::open(bad_host).err().unwrap(),
            "SDL_InitSubSystem controller: no init"
        );
        // Hint failure.
        let mut hint_host = FakeControllerHost::new();
        hint_host.hint_result = 0;
        assert_eq!(
            SdlControllers::open(hint_host).err().unwrap(),
            "SDL must leave signal handling to the Unix signal owner"
        );
        // A fresh open still works after both failures.
        let mut provider = open_with(vec![FakeDevice::controller(1011, GUID_A, "Pad A", Some("S1"))]);
        // Second open while owned fails.
        let second = FakeControllerHost::new();
        assert_eq!(
            SdlControllers::open(second).err().unwrap(),
            "SDL controller events already have an owner"
        );
        provider.close();
        assert!(provider.is_closed());
        // Closed provider rejects operations with the TS message.
        assert_eq!(provider.devices().unwrap_err(), "SDL controller provider is closed");
        assert_eq!(provider.poll_events().unwrap_err(), "SDL controller provider is closed");
        assert_eq!(provider.assignments().unwrap_err(), "SDL controller provider is closed");
        assert_eq!(provider.version().unwrap_err(), "SDL controller provider is closed");
        assert_eq!(provider.snapshot(1011).unwrap_err(), "SDL controller provider is closed");
        assert_eq!(
            provider.rumble(1011, 0.5, 0.5, 0).unwrap_err(),
            "SDL controller provider is closed"
        );
        provider.close();
    }

    #[test]
    fn close_restores_event_state_and_quits() {
        let _guard = open_lock();
        let mut host = FakeControllerHost::new();
        host.event_state_value = 0;
        let mut provider = SdlControllers::open(host).unwrap();
        assert_eq!(provider.host().event_state_value, 1);
        provider.close();
        assert_eq!(provider.host().event_state_value, 0);
        assert_eq!(provider.host().quit_calls, 1);
        provider.close();
        assert_eq!(provider.host().quit_calls, 1);
    }

    // --- virtual controller ---

    struct FakeVirtualHost {
        descriptor: Option<[u8; VIRTUAL_DESCRIPTOR_BYTES]>,
        attached_name: Option<String>,
        hint_result: i32,
        init_result: i32,
        env: Option<String>,
        error: String,
        instance: i32,
        handle: usize,
        attach_result: i32,
        open_fails: bool,
        set_axis_result: i32,
        detach_result: i32,
        num_joysticks: i32,
        device_ids: Vec<i32>,
        axis_calls: Vec<(i32, i16)>,
        button_calls: Vec<(i32, bool)>,
        update_calls: usize,
        quit_calls: usize,
        main_ready_calls: usize,
        detach_calls: Vec<i32>,
        close_calls: usize,
        rumble_buffer: Vec<VirtualControllerRumble>,
    }

    impl FakeVirtualHost {
        fn new() -> Self {
            Self {
                descriptor: None,
                attached_name: None,
                hint_result: 1,
                init_result: 0,
                env: None,
                error: String::new(),
                instance: 555,
                handle: 42,
                attach_result: 3,
                open_fails: false,
                set_axis_result: 0,
                detach_result: 0,
                num_joysticks: 3,
                device_ids: vec![100, 555, 200],
                axis_calls: Vec::new(),
                button_calls: Vec::new(),
                update_calls: 0,
                quit_calls: 0,
                main_ready_calls: 0,
                detach_calls: Vec::new(),
                close_calls: 0,
                rumble_buffer: Vec::new(),
            }
        }

        fn simulate_rumble(&mut self, kind: VirtualRumbleKind, low: u16, high: u16) {
            self.rumble_buffer.push(VirtualControllerRumble { kind, low, high });
        }
    }

    impl VirtualControllerHost for FakeVirtualHost {
        fn set_main_ready(&mut self) {
            self.main_ready_calls += 1;
        }

        fn set_hint(&mut self, _name: &str, _value: &str) -> i32 {
            self.hint_result
        }

        fn get_error(&mut self) -> String {
            self.error.clone()
        }

        fn init_subsystem(&mut self, _subsystem: u32) -> i32 {
            self.init_result
        }

        fn quit_subsystem(&mut self, _subsystem: u32) {
            self.quit_calls += 1;
        }

        fn attach_virtual_ex(&mut self, descriptor: &[u8; VIRTUAL_DESCRIPTOR_BYTES], name: &str) -> i32 {
            self.descriptor = Some(*descriptor);
            self.attached_name = Some(name.to_string());
            self.attach_result
        }

        fn detach_virtual(&mut self, index: i32) -> i32 {
            self.detach_calls.push(index);
            self.detach_result
        }

        fn joystick_open(&mut self, _index: i32) -> Option<usize> {
            if self.open_fails {
                None
            } else {
                Some(self.handle)
            }
        }

        fn joystick_close(&mut self, _handle: usize) {
            self.close_calls += 1;
        }

        fn joystick_instance_id(&mut self, _handle: usize) -> i32 {
            self.instance
        }

        fn set_virtual_axis(&mut self, _handle: usize, axis: i32, value: i16) -> i32 {
            self.axis_calls.push((axis, value));
            self.set_axis_result
        }

        fn set_virtual_button(&mut self, _handle: usize, button: i32, down: bool) -> i32 {
            self.button_calls.push((button, down));
            0
        }

        fn joystick_update(&mut self) {
            self.update_calls += 1;
        }

        fn num_joysticks(&mut self) -> i32 {
            self.num_joysticks
        }

        fn device_instance_id(&mut self, index: i32) -> i32 {
            self.device_ids.get(index as usize).copied().unwrap_or(-1)
        }

        fn no_signal_handlers_env(&self) -> Option<String> {
            self.env.clone()
        }

        fn take_rumble_effects(&mut self) -> Vec<VirtualControllerRumble> {
            std::mem::take(&mut self.rumble_buffer)
        }
    }

    #[test]
    fn virtual_attach_parks_triggers() {
        let mut controller = VirtualSdlController::attach(
            FakeVirtualHost::new(),
            VirtualAttachOptions::default(),
        )
        .unwrap();
        assert_eq!(controller.instance, 555);
        assert!(!controller.is_closed());
        assert_eq!(
            controller.host().attached_name.as_deref(),
            Some(DEFAULT_VIRTUAL_CONTROLLER_NAME)
        );
        let descriptor = controller.host().descriptor.unwrap();
        assert_eq!(u16::from_le_bytes([descriptor[4], descriptor[5]]), CONTROLLER_AXIS_COUNT as u16);
        assert_eq!(u16::from_le_bytes([descriptor[6], descriptor[7]]), CONTROLLER_BUTTON_COUNT as u16);
        assert_ne!(u64::from_le_bytes(descriptor[24..32].try_into().unwrap()), 0);
        assert_eq!(
            controller.host().axis_calls,
            vec![(4, VIRTUAL_TRIGGER_UNPRESSED), (5, VIRTUAL_TRIGGER_UNPRESSED)]
        );
        assert_eq!(controller.host().main_ready_calls, 1);
        assert_eq!(controller.host().quit_calls, 0);
        controller.set_axis(0, 1000).unwrap();
        controller.set_axis(5, -1).unwrap();
        controller.set_button(1, true).unwrap();
        controller.set_button(2, false).unwrap();
        assert_eq!(controller.host().update_calls, 1 + 4);
        assert_eq!(
            controller.set_axis(6, 0).unwrap_err(),
            "Controller axis must be an integer in 0..5"
        );
        assert_eq!(
            controller.set_axis(-1, 0).unwrap_err(),
            "Controller axis must be an integer in 0..5"
        );
        assert_eq!(
            controller.set_button(21, true).unwrap_err(),
            "Controller button must be an integer in 0..20"
        );
        controller.close().unwrap();
        assert!(controller.is_closed());
        assert_eq!(controller.host().detach_calls, vec![1]);
        assert_eq!(controller.host().close_calls, 1);
        assert_eq!(controller.host().quit_calls, 1);
        assert_eq!(
            controller.set_axis(0, 0).unwrap_err(),
            "SDL virtual controller is closed"
        );
        assert_eq!(
            controller.drain_rumble().unwrap_err(),
            "SDL virtual controller is closed"
        );
        controller.close().unwrap();
        assert_eq!(controller.host().detach_calls, vec![1]);
    }

    #[test]
    fn virtual_attach_failures_clean_up() {
        // NUL name.
        let error = VirtualSdlController::attach(
            FakeVirtualHost::new(),
            VirtualAttachOptions { name: Some("bad\0name".to_string()), rumble: false },
        )
        .err()
        .unwrap();
        assert_eq!(error, "SDL controller text contains NUL");
        // Attach failure: no detach, subsystem quit.
        let mut host = FakeVirtualHost::new();
        host.attach_result = -1;
        host.error = "no virtual".to_string();
        assert_eq!(
            VirtualSdlController::attach(host, VirtualAttachOptions::default()).err().unwrap(),
            "SDL_JoystickAttachVirtualEx: no virtual"
        );
        // Open failure: detach + quit, no joystick close.
        let mut host = FakeVirtualHost::new();
        host.open_fails = true;
        host.error = "no open".to_string();
        assert_eq!(
            VirtualSdlController::attach(host, VirtualAttachOptions::default()).err().unwrap(),
            "SDL_JoystickOpen virtual: no open"
        );
    }

    #[test]
    fn virtual_rumble_drains_through_bounded_queue() {
        let mut controller = VirtualSdlController::attach(
            FakeVirtualHost::new(),
            VirtualAttachOptions { name: Some("Diag pad".to_string()), rumble: true },
        )
        .unwrap();
        assert_eq!(controller.host().attached_name.as_deref(), Some("Diag pad"));
        for index in 0..4100u16 {
            controller.host_mut().simulate_rumble(VirtualRumbleKind::Rumble, index, 7);
        }
        let drained = controller.drain_rumble().unwrap();
        assert_eq!(drained.len(), VIRTUAL_CONTROLLER_CAPACITY);
        // Drop-oldest: the four earliest effects are gone.
        assert_eq!(drained[0].low, 4);
        assert_eq!(drained[4095].low, 4099);
        assert!(controller.drain_rumble().unwrap().is_empty());
        controller.host_mut().simulate_rumble(VirtualRumbleKind::TriggerRumble, 11, 22);
        assert_eq!(
            controller.drain_rumble().unwrap(),
            vec![VirtualControllerRumble {
                kind: VirtualRumbleKind::TriggerRumble,
                low: 11,
                high: 22,
            }]
        );
        controller.close().unwrap();
    }
}
