// NEEDS-LIB-REGISTRATION: pub mod app_settings_registration; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Settings sub-menu live registrations behind [`crate::settings_hosts::SettingsHost`].
//! Ports of `src/ui/settings/local-lobby.ts`, `ranking-account.ts`,
//! `rotation.ts`, `server.ts`, `services.ts`, `input-routing.ts`, and
//! `llm.ts` over the live [`crate::ui_controller::NativeUiController`].
//!
//! `services.ts` and `input-routing.ts` export `SettingBinding` vectors
//! rather than menus; the live registration for those is the settings
//! page planner in [`crate::app_ui_settings`]. This module registers the
//! menu-shaped sub-screens on the controller and delegates the binding
//! tables to the existing planner.

use crate::settings_hosts::{self, SettingsHost};
use crate::ui_controller::NativeUiController;

/// Register the local-lobby menu (`local-lobby.ts`).
pub fn register_local_lobby_menu(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
) -> Result<String, String> {
    settings_hosts::register_local_lobby_menu(controller, host)
}

/// Register the ranking-account menu (`ranking-account.ts`).
pub fn register_ranking_account_menu(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
) -> Result<String, String> {
    settings_hosts::register_ranking_account_menu(controller, host)
}

/// Register the map-rotation menu (`rotation.ts`).
pub fn register_map_rotation_menu(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
) -> Result<String, String> {
    settings_hosts::register_map_rotation_menu(controller, host)
}

/// Register the server settings menus (`server.ts` 3 menus + rotation).
pub fn register_server_settings_menus(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
) -> Result<Vec<String>, String> {
    settings_hosts::register_server_settings_menus(controller, host)
}

/// Register the LLM settings menus (`llm.ts`).
pub fn register_llm_settings_menus(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
) -> Result<Vec<String>, String> {
    settings_hosts::register_llm_settings_menus(controller, host)
}

/// Input-routing binding ids (`input-routing.ts`).
pub fn input_routing_binding_ids() -> Vec<String> {
    settings_hosts::input_routing_binding_ids()
}

/// Services binding ids (`services.ts`).
pub fn service_binding_ids() -> Vec<String> {
    settings_hosts::service_binding_ids()
}

/// Register all sub-menus in TS startup order (`startup-menu.ts`/`ui.ts`):
/// lobby, ranking, server (+rotation), llm, gyro.
pub fn register_all(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
) -> Result<Vec<String>, String> {
    crate::app_ui_settings::register_all_settings_menus(controller, host)
}
