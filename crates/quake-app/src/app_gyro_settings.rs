// NEEDS-LIB-REGISTRATION: pub mod app_gyro_settings; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Gyro settings menu registration.
//! Port of `src/ui/settings/gyro.ts` (`registerGyroSettingsMenu`) and the
//! calibration status helpers, over
//! `quake_core::router::InputRouter` (gyro leg) and
//! `crate::settings_hosts::SettingsHost`.

use quake_contracts::identity::SeatId;

use crate::settings_hosts::{GyroCalibration, SettingsHost};
use crate::ui_controller::NativeUiController;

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

/// `GyroSettingsUi` snapshot used by the menu factory (`gyro.ts`).
/// The host supplies the router, device, busy/message, and
/// the dispose hook is the menu `close` (`cancelGyroCalibration`).
pub trait GyroSettingsUi {
    fn seat(&self) -> SeatId;
    fn device(&self) -> Option<(String, bool)>;
    fn busy(&self) -> bool;
    fn message(&self) -> String;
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

/// Status line (`status` in `gyro.ts`).
pub fn gyro_status(device_present: bool, capable: bool, calibration: &GyroCalibration, error: &str) -> String {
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
        GyroCalibration::Calibrating { progress, .. } => format!("Keep still: {}%", (progress * 100.0).round() as i64),
        GyroCalibration::Ready => "Calibration complete.".to_string(),
        GyroCalibration::Idle => "Place the controller on a steady surface.".to_string(),
    }
}

/// `registerGyroSettingsMenu` over a live `NativeUiController`.
/// Builds the `menu:settings:gyro` definition from the host snapshot and
/// registers it. The `close` leg (`cancelGyroCalibration`) is host-bound and
/// recorded as the controller event; the factory reads the host on each
/// registration call, mirroring TS rereading live router state.
pub fn register_gyro_settings_menu<T: GyroSettingsUi>(
    controller: &mut NativeUiController,
    settings: &mut T,
    title: &str,
) -> Result<String, String> {
    let device = settings.device();
    let busy = settings.busy();
    let message = settings.message();
    let capable = device.as_ref().map(|d| d.1).unwrap_or(false);
    let enabled = capable && !busy;
    let device_label = device
        .as_ref()
        .map(|d| d.0.chars().take(50).collect::<String>())
        .unwrap_or_else(|| "Controller".to_string());
    let calibration = settings.calibration();
    let status = gyro_status(device.is_some(), capable, &calibration, "");
    let calibrate_label = match calibration {
        GyroCalibration::Ready => "Recalibrate",
        _ => "Calibrate",
    };
    // Same row geometry as `menuRow` in `common/layout.ts`.
    let row = |row: usize| crate::ui_legacy::UiRect {
        x: 64.0,
        y: 92.0 + row as f64 * 28.0,
        width: 512.0,
        height: 28.0,
    };
    let item = |id: &str, label: &str, row_idx: usize, enabled: bool| crate::ui_legacy::UiItemDefinition {
        name: Some(id.to_string()),
        text: Some(label.to_string()),
        item_type: 1,
        rect: row(row_idx),
        flags: crate::ui_legacy::UiWindowFlag::Visible.value(),
        not_selectable: !enabled,
        ..crate::ui_legacy::UiItemDefinition::default()
    };
    let _ = (message.clone(), enabled);
    let items = vec![
        item("ui:gyro:device", &device_label, 0, false),
        item("ui:gyro:enabled", "Gyro aiming", 1, enabled),
        item("ui:gyro:calibrate", calibrate_label, 2, enabled && !matches!(calibration, GyroCalibration::Calibrating { .. })),
        item("ui:gyro:cancel", "Cancel calibration", 3, matches!(calibration, GyroCalibration::Calibrating { .. })),
        item("ui:gyro:status", &status, 4, false),
        item("ui:gyro:reset", "Reset calibration", 5, enabled),
        item("ui:gyro:reconnect", "Recalibrate after reconnecting.", 6, false),
        item("ui:gyro:saved", &message, 7, false),
        item("ui:gyro:yawSensitivity", "Gyro yaw sensitivity", 8, enabled),
        item("ui:gyro:pitchSensitivity", "Gyro pitch sensitivity", 9, enabled),
        item("ui:gyro:back", "Back", 11, true),
    ];
    controller.register_menu(
        GYRO_MENU,
        crate::ui_legacy::UiMenuDefinition {
            name: Some(title.to_string()),
            full_screen: false,
            rect: crate::ui_legacy::UiRect { x: 64.0, y: 92.0, width: 512.0, height: 308.0 },
            items,
            ..crate::ui_legacy::UiMenuDefinition::default()
        },
    )?;
    Ok(GYRO_MENU.to_string())
}

/// Host-agnostic wrapper over [`SettingsHost`] (`app/bootstrap/ui.ts`
/// `input.controllerSettings.ui(seat)`).
pub fn register_via_settings_host(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
    title: &str,
) -> Result<String, String> {
    crate::settings_hosts::register_gyro_settings_menu(controller, host, title)
}
