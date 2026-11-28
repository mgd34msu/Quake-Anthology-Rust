// SPDX-License-Identifier: GPL-2.0-or-later
//! Settings live registrations behind [`crate::settings_hosts::SettingsHost`].
//! Port of the `register*` wiring the TS bootstrap performs in
//! `src/app/bootstrap/ui.ts` and `src/app/bootstrap/startup-menu.ts` over
//! `src/ui/settings/index.ts` (`registerSettingsMenus`), `local-lobby.ts`,
//! `ranking-account.ts`, `rotation.ts`, `server.ts`, `llm.ts`, `gyro.ts`,
//! `services.ts`, and `input-routing.ts`, on the live
//! [`crate::ui_controller::NativeUiController`].
//!
//! Menu definitions stay with [`crate::settings_hosts`] and the settings
//! page planner stays with [`crate::app_ui_settings`]; this module is the
//! registration layer the bootstrap call sites map to: each sub-menu, the
//! `Options` hub, the conditional presence rules (`options.lobby`,
//! `options.rankings`, `hostSettings`, `options.llm` in TS), and the
//! network/input link bindings that open the sub-menus from the hub.
//!
//! Host-bound remainders, named rather than stubbed: TS registrations
//! return `{ root, dispose }` and bootstrap disposes them in reverse
//! order on close, but [`crate::ui_controller::NativeUiController`] has
//! no unregister (re-registering an id errors), so disposal and live
//! factory refresh await that API; Rust menus are registration-time
//! snapshots. Binding `read`/`write`/`enabled`/`activate` closures and
//! text-entry cancel-on-close are applied host-side by control id, as
//! with [`crate::app_ui_settings::SettingBinding`] descriptors elsewhere.
//! The startup options menu and its `ui:startup:*` bindings belong to the
//! startup-menu owner, not here.

use quake_core::cvars::CvarRegistry;

use crate::app_ui_settings::{self, SettingBinding, SettingCategory, SettingsRegistrationOptions};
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

/// Register the gyro settings menu with the TS default title
/// (`gyro.ts` `registerGyroSettingsMenu`; `ui.ts` seat registration and
/// `startup-menu.ts` `bindGyro`).
pub fn register_gyro_settings_menu(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
) -> Result<String, String> {
    register_gyro_settings_menu_with_title(controller, host, app_ui_settings::GYRO_MENU_TITLE)
}

/// Register the gyro settings menu with a custom title (the optional
/// `title` parameter of TS `registerGyroSettingsMenu`).
pub fn register_gyro_settings_menu_with_title(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
    title: &str,
) -> Result<String, String> {
    settings_hosts::register_gyro_settings_menu(controller, host, title)
}

/// Input-routing binding ids (`input-routing.ts`).
pub fn input_routing_binding_ids() -> Vec<String> {
    settings_hosts::input_routing_binding_ids()
}

/// Services binding ids (`services.ts`).
pub fn service_binding_ids() -> Vec<String> {
    settings_hosts::service_binding_ids()
}

/// Input-routing bindings (`input-routing.ts` `bindInputRoutingSettings`):
/// the `Player assignment` choices the hub pages. Live router/device
/// state (seat list, selections, the disconnected-controller choice)
/// stays behind the host seam.
pub fn input_routing_bindings() -> Vec<SettingBinding> {
    app_ui_settings::input_routing_bindings()
}

/// Services bindings in [`service_binding_ids`] order (`services.ts`
/// `bindEffectsVolume`, `bindRendererSettings`,
/// `bindNativeVideoSettings`). The render-worker toggle (TS: only when
/// a worker is supplied) and the brightness pair (TS: only with a cvar
/// registry) are included unconditionally, like the id list; hosts that
/// lack the backing service filter them out before registering the hub.
pub fn service_bindings() -> Vec<SettingBinding> {
    vec![
        app_ui_settings::effects_volume_binding(),
        SettingBinding::toggle(
            "ui:video:render-worker",
            "Render worker",
            SettingCategory::Display,
            None,
        ),
        app_ui_settings::renderer_choice_binding(),
        app_ui_settings::renderer_apply_binding(),
        app_ui_settings::brightness_binding(),
        app_ui_settings::brightness_reset_binding(),
        SettingBinding::toggle(
            "ui:video:fullscreen",
            "Borderless fullscreen",
            SettingCategory::Display,
            None,
        ),
        app_ui_settings::resolution_binding(),
        app_ui_settings::custom_width_binding(),
        app_ui_settings::custom_height_binding(),
        SettingBinding::button(
            "ui:video:custom-apply",
            "Apply custom window size",
            SettingCategory::Display,
            None,
        ),
        app_ui_settings::vsync_binding(),
    ]
}

/// Gyro hub-link binding (`ui:settings:gyro` in `ui.ts`): opens the gyro
/// menu root. Always present; TS enables it unconditionally.
pub fn gyro_settings_binding() -> SettingBinding {
    SettingBinding::button(
        "ui:settings:gyro",
        "Gyro controls",
        SettingCategory::Input,
        None,
    )
}

/// Server-settings hub-link binding (`ui:network:server-settings` in
/// `ui.ts`): opens the server settings root. TS enables it only while
/// the host exposes bindings (see [`server_settings_binding_enabled`]).
pub fn server_settings_binding() -> SettingBinding {
    SettingBinding::button(
        "ui:network:server-settings",
        "Server settings",
        SettingCategory::Network,
        None,
    )
}

/// Ranking-account hub-link binding (`ui:network:rankings` in `ui.ts`):
/// opens the ranking account root. TS enables it only while a rankings
/// service is current (`rankings.current() !== null`); the host applies
/// that gate, as [`SettingBinding`] carries no `enabled` closure.
pub fn ranking_settings_binding() -> SettingBinding {
    SettingBinding::button(
        "ui:network:rankings",
        "Ranking account",
        SettingCategory::Network,
        None,
    )
}

/// `ui:network:server-settings` enabled gate (`ui.ts`):
/// `hostSettings.bindings().length > 0`.
pub fn server_settings_binding_enabled(host: &dyn SettingsHost) -> bool {
    !host.server_bindings().is_empty()
}

/// Which optional settings services the bootstrap was given (TS
/// `options.lobby` in `startup-menu.ts`, `options.rankings` and
/// `hostSettings` in `ui.ts`, `options.llm` in `startup-menu.ts`).
/// Absent services register no menu and contribute no hub-link binding;
/// gyro is not optional here (`ui.ts` always registers it for the seat;
/// `startup-menu.ts` defers it to `bindGyro`, i.e.
/// [`register_gyro_settings_menu`] called directly).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SettingsRegistrationPresence {
    pub lobby: bool,
    pub ranking: bool,
    pub server: bool,
    pub llm: bool,
}

/// Hub-link bindings for the present sub-menus, in `ui.ts` array order:
/// gyro always, then server, then ranking, each only when its service
/// is present (TS spreads `[]` for a null menu). Splice the result into
/// the binding list passed to [`register_settings_menus`].
pub fn settings_link_bindings(presence: SettingsRegistrationPresence) -> Vec<SettingBinding> {
    let mut bindings = vec![gyro_settings_binding()];
    if presence.server {
        bindings.push(server_settings_binding());
    }
    if presence.ranking {
        bindings.push(ranking_settings_binding());
    }
    bindings
}

/// Register the sub-menus whose services are present, plus gyro, in
/// bootstrap order: lobby, ranking, server (+rotation), llm, gyro.
/// This is the conditional form of [`register_all`]; TS has no
/// unconditional batch call.
pub fn register_present(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
    presence: SettingsRegistrationPresence,
) -> Result<Vec<String>, String> {
    let mut ids = Vec::new();
    if presence.lobby {
        ids.push(register_local_lobby_menu(controller, host)?);
    }
    if presence.ranking {
        ids.push(register_ranking_account_menu(controller, host)?);
    }
    if presence.server {
        ids.extend(register_server_settings_menus(controller, host)?);
    }
    if presence.llm {
        ids.extend(register_llm_settings_menus(controller, host)?);
    }
    ids.push(register_gyro_settings_menu(controller, host)?);
    Ok(ids)
}

/// Register the `Options` hub (`registerSettingsMenus` in
/// `settings/index.ts`, as called by `startup-menu.ts` without the
/// `llm`/`reset` arguments): category/group pages plus the
/// `menu:settings:root` menu. Returns the registered ids, root last.
pub fn register_settings_menus(
    controller: &mut NativeUiController,
    bindings: &[SettingBinding],
) -> Result<Vec<String>, String> {
    app_ui_settings::register_settings_pages_on_controller(controller, bindings)
}

/// Register the `Options` hub with the LLM/reset root entries
/// ([`SettingsRegistrationOptions`] mirrors the TS `llm`/`reset`
/// arguments once the LLM menus exist). Returns the registered ids:
/// pages, reset-confirm when a label is given, root last.
pub fn register_settings_menus_with_options(
    controller: &mut NativeUiController,
    bindings: &[SettingBinding],
    options: &SettingsRegistrationOptions<'_>,
) -> Result<Vec<String>, String> {
    app_ui_settings::register_settings_pages_with_options(controller, bindings, options)
}

/// Register the `Options` hub in its `ui.ts` form: the LLM menus are
/// registered first (TS `registerSettingsMenus` calls
/// `registerLlmSettingsMenu` internally when given an `llm` service),
/// then the hub gains the `LLM options` root entry, plus the
/// reset-confirm pair when `reset_label` is given (TS
/// `"Reset player preferences..."`; the apply itself is host-side via
/// `settings:reset-apply`). Returns the LLM ids first, then the hub ids
/// with the root last. Do not combine with a separate
/// [`register_llm_settings_menus`] on the same controller: duplicate
/// menu ids error, as in TS.
pub fn register_settings_menus_with_llm(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
    bindings: &[SettingBinding],
    reset_label: Option<&str>,
    cvars: Option<&CvarRegistry>,
) -> Result<Vec<String>, String> {
    let mut ids = register_llm_settings_menus(controller, host)?;
    let llm_root = ids.first().cloned().unwrap_or_default();
    let options = SettingsRegistrationOptions {
        llm_root: Some(llm_root.as_str()),
        reset_label,
        cvars,
    };
    ids.extend(register_settings_menus_with_options(
        controller, bindings, &options,
    )?);
    Ok(ids)
}

/// Register all sub-menus unconditionally: lobby, ranking, server
/// (+rotation), llm, gyro. Convenience batch with no single TS call
/// site; bootstrap wiring uses [`register_present`] plus the hub.
pub fn register_all(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
) -> Result<Vec<String>, String> {
    crate::app_ui_settings::register_all_settings_menus(controller, host)
}
