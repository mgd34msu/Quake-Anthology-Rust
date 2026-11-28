// SPDX-License-Identifier: GPL-2.0-or-later
//! Gyro settings menu registration.
//! Port of `src/ui/settings/gyro.ts` (`registerGyroSettingsMenu`) over
//! `quake_core::router::InputRouter` (gyro leg) and
//! `crate::settings_hosts::SettingsHost`.
//!
//! The TS menu is a live factory: every invocation rereads the device,
//! busy/message state, seat tuning, and calibration, and the control
//! closures mutate router state plus a shared `error` string. The Rust
//! [`NativeUiController`] registers a snapshot [`UiMenuDefinition`], so the
//! factory body is [`gyro_menu_definition`] / [`gyro_menu_snapshot`] (the
//! host rebuilds it to refresh), button closures become `gyro:*` action
//! scripts dispatched through [`apply_gyro_action`], and toggle/slider
//! `change` and menu `close` closures are methods on
//! [`GyroSettingsMenuState`], which owns the TS `error` variable. The menu
//! `open` closure is a no-op in TS and has no counterpart here.

use quake_contracts::identity::SeatId;

use crate::settings_hosts::{GyroCalibration, SettingsHost};
use crate::ui_controller::{menu_row, NativeUiController};
use crate::ui_legacy::{
    UiEditFieldDefinition, UiItemDefinition, UiItemTypeCode, UiMenuDefinition, UiRect, UiWindowFlag,
};

/// Gyro menu root (`menu:settings:gyro` in `gyro.ts`).
pub const GYRO_MENU: &str = "menu:settings:gyro";
/// Default title (`title = "Gyro controls"` in `gyro.ts`).
pub const GYRO_MENU_TITLE: &str = "Gyro controls";
/// Gyro sensitivity bounds (`yawSensitivity`/`pitchSensitivity` in `gyro.ts`).
pub const YAW_MIN: f64 = 0.0;
pub const YAW_MAX: f64 = 10.0;
pub const PITCH_MIN: f64 = 0.0;
pub const PITCH_MAX: f64 = 10.0;
pub const SENSITIVITY_STEP: f64 = 0.1;
/// Slider value when the seat has no input (`?? 1` in `gyro.ts`).
pub const DEFAULT_SENSITIVITY: f64 = 1.0;

/// Control ids (`ui:gyro:*` in `gyro.ts`).
pub const GYRO_DEVICE_CONTROL: &str = "ui:gyro:device";
pub const GYRO_ENABLED_CONTROL: &str = "ui:gyro:enabled";
pub const GYRO_CALIBRATE_CONTROL: &str = "ui:gyro:calibrate";
pub const GYRO_CANCEL_CONTROL: &str = "ui:gyro:cancel";
pub const GYRO_STATUS_CONTROL: &str = "ui:gyro:status";
pub const GYRO_RESET_CONTROL: &str = "ui:gyro:reset";
pub const GYRO_RECONNECT_CONTROL: &str = "ui:gyro:reconnect";
pub const GYRO_SAVED_CONTROL: &str = "ui:gyro:saved";
pub const GYRO_YAW_CONTROL: &str = "ui:gyro:yawSensitivity";
pub const GYRO_PITCH_CONTROL: &str = "ui:gyro:pitchSensitivity";
pub const GYRO_BACK_CONTROL: &str = "ui:gyro:back";

/// Button action scripts drained as `UiControllerEvent::Script` and routed
/// through [`apply_gyro_action`] (the TS `activate` closures).
pub const GYRO_CALIBRATE_ACTION: &str = "gyro:calibrate";
pub const GYRO_CANCEL_ACTION: &str = "gyro:cancel";
pub const GYRO_RESET_ACTION: &str = "gyro:reset";
/// `Back` action: host-side, closes via [`close_gyro_settings_menu`]
/// (`controller.closeMenu()` in `gyro.ts`).
pub const GYRO_BACK_ACTION: &str = "gyro:back";

/// `GyroSettingsUi` in `gyro.ts`, with the `InputRouter` gyro leg folded in:
/// `setGyroEnabled`/`beginGyroCalibration` report `accepted` as `Ok(())`
/// and any other `ControllerOperationResult` as `Err(reason)`; `save`
/// failures surface as `Err(message)` (the TS `.catch` leg). Implementors
/// are seat-bound, like the object `controllerSettings.ui(seat)` returns.
pub trait GyroSettingsUi {
    fn seat(&self) -> SeatId;
    /// Connected device as `(name, has gyro sensor)` (`device()` plus the
    /// `capabilities.sensors.some(kind === "gyro")` check).
    fn device(&self) -> Option<(String, bool)>;
    fn busy(&self) -> bool;
    fn message(&self) -> String;
    /// Whether `router.seat(seat)` exists (`input !== null` in `gyro.ts`):
    /// gates the toggle `checked`, the slider values, and slider changes.
    fn input_present(&self) -> bool {
        true
    }
    /// Live gyro tuning (`input.gamepad.tuning.gyro`).
    fn enabled(&self) -> bool;
    fn yaw_sensitivity(&self) -> f64;
    fn pitch_sensitivity(&self) -> f64;
    fn calibration(&self) -> GyroCalibration;
    fn set_enabled(&mut self, enabled: bool) -> Result<(), String>;
    fn begin_calibration(&mut self) -> Result<(), String>;
    fn cancel_calibration(&mut self);
    fn reset_calibration(&mut self);
    fn save(&mut self) -> Result<(), String>;
    fn set_yaw(&mut self, value: f64);
    fn set_pitch(&mut self, value: f64);
}

/// The shared `let error = ""` in `registerGyroSettingsMenu`: handler
/// methods below are the TS control `change`/`activate` and menu `close`
/// closures, including which ones clear, set, or leave `error` untouched.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GyroSettingsMenuState {
    pub error: String,
}

impl GyroSettingsMenuState {
    pub fn new() -> Self {
        Self::default()
    }

    /// The local `save` closure: a failed save replaces `error`; a
    /// successful one leaves it untouched.
    fn save<T: GyroSettingsUi>(&mut self, settings: &mut T) {
        if let Err(cause) = settings.save() {
            self.error = cause;
        }
    }

    /// Toggle `change`: rejected sets `error` to the reason; accepted
    /// clears it and saves.
    pub fn change_enabled<T: GyroSettingsUi>(&mut self, settings: &mut T, value: bool) {
        match settings.set_enabled(value) {
            Ok(()) => {
                self.error.clear();
                self.save(settings);
            }
            Err(reason) => self.error = reason,
        }
    }

    /// `Calibrate`/`Recalibrate` `activate`: accepted clears `error`,
    /// otherwise it becomes the reason. No save.
    pub fn activate_calibrate<T: GyroSettingsUi>(&mut self, settings: &mut T) {
        match settings.begin_calibration() {
            Ok(()) => self.error.clear(),
            Err(reason) => self.error = reason,
        }
    }

    /// `Cancel calibration` `activate`: `error` untouched.
    pub fn activate_cancel<T: GyroSettingsUi>(&mut self, settings: &mut T) {
        settings.cancel_calibration();
    }

    /// `Reset calibration` `activate`: resets and clears `error`.
    pub fn activate_reset<T: GyroSettingsUi>(&mut self, settings: &mut T) {
        settings.reset_calibration();
        self.error.clear();
    }

    /// Yaw slider `change`: with no seat input it is a no-op; otherwise the
    /// tuning is updated and saved (a save failure sets `error`).
    pub fn change_yaw_sensitivity<T: GyroSettingsUi>(&mut self, settings: &mut T, value: f64) {
        if settings.input_present() {
            settings.set_yaw(value);
            self.save(settings);
        }
    }

    /// Pitch slider `change`: see [`GyroSettingsMenuState::change_yaw_sensitivity`].
    pub fn change_pitch_sensitivity<T: GyroSettingsUi>(&mut self, settings: &mut T, value: f64) {
        if settings.input_present() {
            settings.set_pitch(value);
            self.save(settings);
        }
    }

    /// Menu `close` closure: cancels any running calibration.
    pub fn close<T: GyroSettingsUi>(&mut self, settings: &mut T) {
        settings.cancel_calibration();
    }
}

/// Apply one button action script (`gyro:*`): `calibrate`/`cancel`/`reset`
/// route to the state handlers. The disabled device/status/reconnect/saved
/// rows are no-ops in TS, and `gyro:back` is host-side
/// ([`close_gyro_settings_menu`]).
pub fn apply_gyro_action<T: GyroSettingsUi>(
    state: &mut GyroSettingsMenuState,
    settings: &mut T,
    action: &str,
) {
    match action {
        GYRO_CALIBRATE_ACTION => state.activate_calibrate(settings),
        GYRO_CANCEL_ACTION => state.activate_cancel(settings),
        GYRO_RESET_ACTION => state.activate_reset(settings),
        _ => {}
    }
}

/// Apply one sensitivity slider `change` by control id
/// (`ui:gyro:yawSensitivity` / `ui:gyro:pitchSensitivity`).
pub fn apply_gyro_slider_change<T: GyroSettingsUi>(
    state: &mut GyroSettingsMenuState,
    settings: &mut T,
    control_id: &str,
    value: f64,
) {
    match control_id {
        GYRO_YAW_CONTROL => state.change_yaw_sensitivity(settings, value),
        GYRO_PITCH_CONTROL => state.change_pitch_sensitivity(settings, value),
        _ => {}
    }
}

/// Close the gyro menu (`Back` activate and the menu `close` closure):
/// pops the controller menu and cancels calibration. When no menu is open
/// this is a no-op, matching TS `closeMenu` returning before `close`.
pub fn close_gyro_settings_menu<T: GyroSettingsUi>(
    controller: &mut NativeUiController,
    state: &mut GyroSettingsMenuState,
    settings: &mut T,
) -> bool {
    let closed = controller.close_menu();
    if closed {
        state.close(settings);
    }
    closed
}

/// Status line (`status` in `gyro.ts`); a non-empty `error` wins, as the
/// status row renders `error || status`.
pub fn gyro_status(
    device_present: bool,
    capable: bool,
    calibration: &GyroCalibration,
    error: &str,
) -> String {
    if !error.is_empty() {
        return error.to_string();
    }
    if !device_present {
        return "No controller connected.".to_string();
    }
    if !capable {
        return "This controller has no gyroscope.".to_string();
    }
    match calibration {
        GyroCalibration::Calibrating { progress, .. } => {
            format!("Keep still: {}%", (progress * 100.0).round() as i64)
        }
        GyroCalibration::Ready => "Calibration complete.".to_string(),
        GyroCalibration::Idle => "Place the controller on a steady surface.".to_string(),
    }
}

/// Device row label (`(device?.name ?? "Controller").slice(0, 50)`; the
/// Rust cut counts characters where TS counts UTF-16 code units).
pub fn gyro_device_label(device_name: Option<&str>) -> String {
    device_name
        .unwrap_or("Controller")
        .chars()
        .take(50)
        .collect()
}

/// One factory invocation's locals in `registerGyroSettingsMenu`: the
/// values the 11 controls render. `checked` and the slider step have no
/// field on [`UiItemDefinition`], so hosts that render toggle/slider state
/// read them from here.
#[derive(Clone, Debug, PartialEq)]
pub struct GyroMenuSnapshot {
    pub device_label: String,
    pub device_present: bool,
    pub capable: bool,
    /// The TS `enabled` gate (`capable && !busy`) shared by the toggle,
    /// calibrate, reset, and slider controls.
    pub controls_enabled: bool,
    /// Toggle `checked` (`input?.gamepad.tuning.gyro.enabled ?? false`).
    pub checked: bool,
    pub yaw_sensitivity: f64,
    pub pitch_sensitivity: f64,
    pub calibration: GyroCalibration,
    /// Status row label (`error || status`).
    pub status: String,
    pub calibrate_label: &'static str,
    /// Saved row label (`settings.message()`).
    pub message: String,
}

/// Compute the factory locals from live settings (`error` is
/// [`GyroSettingsMenuState::error`]).
pub fn gyro_menu_snapshot<T: GyroSettingsUi>(settings: &T, error: &str) -> GyroMenuSnapshot {
    let device = settings.device();
    let capable = device.as_ref().map(|d| d.1).unwrap_or(false);
    let input_present = settings.input_present();
    let calibration = settings.calibration();
    GyroMenuSnapshot {
        device_label: gyro_device_label(device.as_ref().map(|d| d.0.as_str())),
        device_present: device.is_some(),
        capable,
        controls_enabled: capable && !settings.busy(),
        checked: input_present && settings.enabled(),
        yaw_sensitivity: if input_present {
            settings.yaw_sensitivity()
        } else {
            DEFAULT_SENSITIVITY
        },
        pitch_sensitivity: if input_present {
            settings.pitch_sensitivity()
        } else {
            DEFAULT_SENSITIVITY
        },
        status: gyro_status(device.is_some(), capable, &calibration, error),
        calibrate_label: if matches!(calibration, GyroCalibration::Ready) {
            "Recalibrate"
        } else {
            "Calibrate"
        },
        message: settings.message(),
        calibration,
    }
}

fn gyro_item(
    id: &str,
    label: &str,
    row: usize,
    item_type: UiItemTypeCode,
    enabled: bool,
    action: Option<&str>,
    edit: Option<UiEditFieldDefinition>,
) -> UiItemDefinition {
    UiItemDefinition {
        name: Some(id.to_string()),
        text: Some(label.to_string()),
        item_type: item_type as i32,
        rect: menu_row(row),
        flags: UiWindowFlag::Visible.value(),
        not_selectable: !enabled,
        action: action.map(str::to_string),
        edit,
        ..UiItemDefinition::default()
    }
}

fn slider_edit(minimum: f64, maximum: f64, value: f64) -> UiEditFieldDefinition {
    UiEditFieldDefinition {
        minimum,
        maximum,
        default_value: value,
        range: maximum - minimum,
        ..UiEditFieldDefinition::default()
    }
}

/// Build the `menu:settings:gyro` definition (the TS factory body): device
/// row, `Gyro aiming` toggle (checkbox item), calibrate/cancel/status/
/// reset/reconnect/saved buttons, yaw/pitch sliders (0..10, step 0.1,
/// current tuning or 1 with no input), and `Back` at row 11.
pub fn gyro_menu_definition<T: GyroSettingsUi>(
    settings: &T,
    state: &GyroSettingsMenuState,
    title: &str,
) -> UiMenuDefinition {
    let snap = gyro_menu_snapshot(settings, &state.error);
    let enabled = snap.controls_enabled;
    let calibrating = matches!(snap.calibration, GyroCalibration::Calibrating { .. });
    let button = |id: &str, label: &str, row: usize, on: bool, action: Option<&str>| {
        gyro_item(id, label, row, UiItemTypeCode::Button, on, action, None)
    };
    let items = vec![
        button(GYRO_DEVICE_CONTROL, &snap.device_label, 0, false, None),
        gyro_item(
            GYRO_ENABLED_CONTROL,
            "Gyro aiming",
            1,
            UiItemTypeCode::CheckBox,
            enabled,
            None,
            None,
        ),
        button(
            GYRO_CALIBRATE_CONTROL,
            snap.calibrate_label,
            2,
            enabled && !calibrating,
            Some(GYRO_CALIBRATE_ACTION),
        ),
        button(
            GYRO_CANCEL_CONTROL,
            "Cancel calibration",
            3,
            calibrating,
            Some(GYRO_CANCEL_ACTION),
        ),
        button(GYRO_STATUS_CONTROL, &snap.status, 4, false, None),
        button(
            GYRO_RESET_CONTROL,
            "Reset calibration",
            5,
            enabled,
            Some(GYRO_RESET_ACTION),
        ),
        button(
            GYRO_RECONNECT_CONTROL,
            "Recalibrate after reconnecting.",
            6,
            false,
            None,
        ),
        button(GYRO_SAVED_CONTROL, &snap.message, 7, false, None),
        gyro_item(
            GYRO_YAW_CONTROL,
            "Gyro yaw sensitivity",
            8,
            UiItemTypeCode::Slider,
            enabled,
            None,
            Some(slider_edit(YAW_MIN, YAW_MAX, snap.yaw_sensitivity)),
        ),
        gyro_item(
            GYRO_PITCH_CONTROL,
            "Gyro pitch sensitivity",
            9,
            UiItemTypeCode::Slider,
            enabled,
            None,
            Some(slider_edit(PITCH_MIN, PITCH_MAX, snap.pitch_sensitivity)),
        ),
        button(GYRO_BACK_CONTROL, "Back", 11, true, Some(GYRO_BACK_ACTION)),
    ];
    UiMenuDefinition {
        name: Some(title.to_string()),
        full_screen: false,
        rect: UiRect {
            x: 64.0,
            y: 92.0,
            width: 512.0,
            height: 308.0,
        },
        items,
        ..UiMenuDefinition::default()
    }
}

/// `registerGyroSettingsMenu` over a live `NativeUiController`, rendering
/// the current [`GyroSettingsMenuState::error`] in the status row. Returns
/// the registered root id (TS returns `{ root, dispose }`; the `dispose`
/// leg is [`NativeUiController::unregister_menu`], so no separate disposer
/// is returned here).
pub fn register_gyro_settings_menu_with_state<T: GyroSettingsUi>(
    controller: &mut NativeUiController,
    settings: &T,
    state: &GyroSettingsMenuState,
    title: &str,
) -> Result<String, String> {
    controller.register_menu(GYRO_MENU, gyro_menu_definition(settings, state, title))?;
    Ok(GYRO_MENU.to_string())
}

/// `registerGyroSettingsMenu` with a fresh (empty) error state.
pub fn register_gyro_settings_menu<T: GyroSettingsUi>(
    controller: &mut NativeUiController,
    settings: &mut T,
    title: &str,
) -> Result<String, String> {
    register_gyro_settings_menu_with_state(
        controller,
        settings,
        &GyroSettingsMenuState::new(),
        title,
    )
}

/// [`SettingsHost`] adapter for [`GyroSettingsUi`] (`app/bootstrap/ui.ts`
/// `input.controllerSettings.ui(seat)`): forwards to the host's `gyro_*`
/// seam for `seat`.
pub struct SettingsHostGyroSettingsUi<'a> {
    host: &'a mut dyn SettingsHost,
    seat: SeatId,
}

impl<'a> SettingsHostGyroSettingsUi<'a> {
    pub fn new(host: &'a mut dyn SettingsHost, seat: SeatId) -> Self {
        Self { host, seat }
    }
}

impl GyroSettingsUi for SettingsHostGyroSettingsUi<'_> {
    fn seat(&self) -> SeatId {
        self.seat.clone()
    }
    fn device(&self) -> Option<(String, bool)> {
        self.host
            .gyro_device()
            .map(|device| (device.name, device.capable))
    }
    fn busy(&self) -> bool {
        self.host.gyro_busy()
    }
    fn message(&self) -> String {
        self.host.gyro_message()
    }
    fn enabled(&self) -> bool {
        self.host.gyro_enabled()
    }
    fn yaw_sensitivity(&self) -> f64 {
        self.host.gyro_yaw_sensitivity()
    }
    fn pitch_sensitivity(&self) -> f64 {
        self.host.gyro_pitch_sensitivity()
    }
    fn calibration(&self) -> GyroCalibration {
        self.host.gyro_calibration()
    }
    fn set_enabled(&mut self, enabled: bool) -> Result<(), String> {
        self.host.gyro_set_enabled(enabled)
    }
    fn begin_calibration(&mut self) -> Result<(), String> {
        self.host.gyro_begin_calibration()
    }
    fn cancel_calibration(&mut self) {
        self.host.gyro_cancel_calibration();
    }
    fn reset_calibration(&mut self) {
        self.host.gyro_reset_calibration();
    }
    fn save(&mut self) -> Result<(), String> {
        self.host.gyro_save()
    }
    fn set_yaw(&mut self, value: f64) {
        self.host.gyro_set_yaw(value);
    }
    fn set_pitch(&mut self, value: f64) {
        self.host.gyro_set_pitch(value);
    }
}

/// Host-agnostic registration over [`SettingsHost`] for the controller's
/// seat, rendering `state`'s error.
pub fn register_via_settings_host_with_state(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
    state: &GyroSettingsMenuState,
    title: &str,
) -> Result<String, String> {
    let seat = controller.seat();
    let settings = SettingsHostGyroSettingsUi::new(host, seat);
    register_gyro_settings_menu_with_state(controller, &settings, state, title)
}

/// Host-agnostic registration over [`SettingsHost`] with a fresh error state.
pub fn register_via_settings_host(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
    title: &str,
) -> Result<String, String> {
    register_via_settings_host_with_state(controller, host, &GyroSettingsMenuState::new(), title)
}
