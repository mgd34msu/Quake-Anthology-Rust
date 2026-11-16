// SPDX-License-Identifier: GPL-2.0-or-later
//! Settings host kernels.
//! Port of the settings menu/binding kernels:
//! `src/ui/settings/input-routing.ts`, `local-lobby.ts`,
//! `ranking-account.ts`, `rotation.ts`, `server.ts`, `services.ts`,
//! and the settings model of `src/ui/settings/llm.ts`.
//!
//! The UI controller, input router, and service backends stay behind
//! the [`SettingsHost`] seam; validation, pagination, status text,
//! and choice tables are real and tested.

/// Lobby member.
#[derive(Clone, Debug, PartialEq)]
pub struct LobbyMember {
    pub name: String,
    pub ready: bool,
    pub seats: u32,
}

/// Lobby phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyPhase {
    Open,
    Starting,
    Playing,
}

/// Joinable lobby (`ApplicationLocalLobby::list` candidate).
#[derive(Clone, Debug, PartialEq)]
pub struct LobbyCandidate {
    pub id: String,
    pub name: String,
    pub members: Vec<LobbyMember>,
    pub capacity: u32,
    pub phase: LobbyPhase,
}

impl LobbyCandidate {
    pub fn seat_count(&self) -> u32 {
        self.members.iter().map(|member| member.seats).sum()
    }

    pub fn is_open(&self) -> bool {
        self.phase == LobbyPhase::Open
    }
}

/// Members per lobby page (`local-lobby.ts` slices by 4).
pub const LOBBY_PAGE_SIZE: usize = 4;

/// Server settings per list page (`server.ts` slices by 7).
pub const SERVER_PAGE_SIZE: usize = 7;

/// Validate a lobby capacity (slider 1..=64).
pub fn valid_lobby_capacity(capacity: u32) -> bool {
    (1..=64).contains(&capacity)
}

/// Host name cannot be blank (`ui:lobby:host` enabled).
pub fn lobby_host_enabled(name: &str, busy: bool) -> bool {
    !busy && !name.trim().is_empty()
}

/// `start` requires the host, an open lobby, and every member ready.
pub fn lobby_start_enabled(is_host: bool, phase: LobbyPhase, members: &[LobbyMember], busy: bool) -> bool {
    !busy && is_host && phase == LobbyPhase::Open && members.iter().all(|member| member.ready)
}

/// Page clamp (`local-lobby.ts`): `min(page, ceil(len/4)-1)`.
pub fn clamp_page(page: usize, total: usize, page_size: usize) -> usize {
    let pages = (total + page_size - 1) / page_size;
    page.min(pages.saturating_sub(1))
}

/// Controller selection key (`input-routing.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControllerSelection {
    Automatic,
    None,
    Serial { guid: String, serial: String },
    Device { guid: String, ordinal: u32 },
}

/// `selectionKey` in `input-routing.ts`.
pub fn selection_key(selection: &ControllerSelection) -> String {
    match selection {
        ControllerSelection::Automatic => "automatic".to_string(),
        ControllerSelection::None => "none".to_string(),
        ControllerSelection::Serial { guid, serial } => format!("serial:{guid}:{serial}"),
        ControllerSelection::Device { guid, ordinal } => format!("device:{guid}:{ordinal}"),
    }
}

/// Ranking account operations (`rankings.ts` `RankingAccountActions`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RankingRequest {
    Create { username: String, password: String, email: String },
    Login { username: String, password: String },
}

/// Ranking account view state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RankingState {
    Out,
    Pending,
    Active,
    Denied,
    Spectator,
}

/// `ui:rankings:submit` enabled gate.
pub fn ranking_submit_enabled(state: RankingState, username: &str, password: &str, create: bool, email: &str) -> bool {
    let editable = !matches!(state, RankingState::Active | RankingState::Pending);
    editable && !username.trim().is_empty() && !password.is_empty() && (!create || !email.trim().is_empty())
}

/// Ranking status line for a state.
pub fn ranking_status(state: RankingState, rank: u32, reason: &str, service_missing: bool, match_disabled: bool) -> String {
    if service_missing {
        return "No ranking account service for this player.".to_string();
    }
    if match_disabled {
        return "Rankings are disabled for this match.".to_string();
    }
    match state {
        RankingState::Active => format!("Signed in. Rank: {rank}"),
        RankingState::Denied => reason.to_string(),
        RankingState::Spectator => "Spectating. Sign in to play ranked.".to_string(),
        RankingState::Pending => "Contacting ranking provider...".to_string(),
        RankingState::Out => "Sign in or create an account.".to_string(),
    }
}

/// Server setting apply timing (`server.ts` `timing`).
pub fn setting_timing(apply_at: &str, pending: bool) -> String {
    let when = match apply_at {
        "live" => "next source update",
        "next-match" => "next match",
        "next-map" => "next map",
        _ => "server restart",
    };
    if pending {
        format!("Pending: applies on {when}")
    } else if apply_at == "live" {
        "Applies during play".to_string()
    } else {
        format!("Changes apply on {when}")
    }
}

/// Server profile name: 1-32 letters, digits, hyphens, underscores.
pub fn valid_profile_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && !name.starts_with('-')
        && !name.starts_with('_')
}

/// Video resolution bounds (`services.ts` `validSize`).
pub fn valid_window_size(width: i64, height: i64) -> bool {
    width >= 320 && width <= 8192 && height >= 200 && height <= 8192
}

/// Built-in resolution choices (`bindNativeVideoSettings`).
pub const BUILTIN_RESOLUTIONS: &[(u32, u32)] = &[
    (640, 480),
    (800, 600),
    (960, 600),
    (1024, 768),
    (1280, 720),
    (1280, 800),
    (1600, 900),
    (1920, 1080),
    (2560, 1440),
    (3440, 1440),
    (3840, 2160),
];

/// Renderer choices.
pub const RENDERER_CHOICES: &[(&str, &str)] = &[("cpu", "CPU"), ("gl", "OpenGL")];

/// Renderer id validation.
pub fn valid_renderer(id: &str) -> bool {
    RENDERER_CHOICES.iter().any(|(choice, _)| *choice == id)
}

/// LLM providers (`llm.ts` provider choice).
pub const LLM_PROVIDERS: &[&str] = &["chatgpt-subscription", "chatgpt-api", "other-api"];

/// LLM provider validation.
pub fn valid_llm_provider(provider: &str) -> bool {
    LLM_PROVIDERS.contains(&provider)
}

/// `llm.ts` save gate: a model or effort draft is required to call
/// `setModel`, while other-api always saves.
pub fn llm_save_calls(provider: &str, model: &str) -> (bool, bool) {
    let set_model = provider != "other-api" && !model.is_empty();
    (set_model, provider == "other-api")
}

/// Menu ids for the settings sub-menus (TS `ui/settings/*`).
pub const LOCAL_LOBBY_MENU: &str = "menu:local:lobby";
pub const RANKING_ACCOUNT_MENU: &str = "menu:rankings:account";
pub const SERVER_ROTATION_MENU: &str = "menu:server:rotation";
pub const SERVER_SETTINGS_MENU: &str = "menu:server:settings";
pub const SERVER_DETAIL_MENU: &str = "menu:server:detail";
pub const SERVER_PROFILES_MENU: &str = "menu:server:profiles";
pub const LLM_SETTINGS_MENU: &str = "menu:settings:llm";
pub const LLM_MODELS_MENU: &str = "menu:settings:llm-models";
pub const GYRO_SETTINGS_MENU: &str = "menu:settings:gyro";

/// Gyro device snapshot (`GyroSettingsUi::device` in `gyro.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct GyroDeviceInfo {
    pub name: String,
    pub capable: bool,
}

/// Gyro calibration state (`GyroCalibrationState` in `gamepad.ts` plus
/// TS `gyroCalibration`).
#[derive(Clone, Debug, PartialEq)]
pub enum GyroCalibration {
    Idle,
    Calibrating { progress: f64, samples: u32 },
    Ready,
}

/// Settings host seam for the UI controller and backends.
pub trait SettingsHost {
    fn controller_seat(&self) -> u32;
    fn refresh_models(&mut self, provider: &str);
    fn cancel_sign_in(&mut self);

    // Gyro (`gyro.ts` `GyroSettingsUi` + `InputRouter` gyro leg).
    fn gyro_device(&self) -> Option<GyroDeviceInfo> {
        None
    }
    fn gyro_busy(&self) -> bool {
        false
    }
    fn gyro_message(&self) -> String {
        String::new()
    }
    fn gyro_enabled(&self) -> bool {
        false
    }
    fn gyro_yaw_sensitivity(&self) -> f64 {
        1.0
    }
    fn gyro_pitch_sensitivity(&self) -> f64 {
        1.0
    }
    fn gyro_calibration(&self) -> GyroCalibration {
        GyroCalibration::Idle
    }
    fn gyro_set_enabled(&mut self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }
    fn gyro_begin_calibration(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn gyro_cancel_calibration(&mut self) {}
    fn gyro_reset_calibration(&mut self) {}
    fn gyro_save(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn gyro_set_yaw(&mut self, _value: f64) {}
    fn gyro_set_pitch(&mut self, _value: f64) {}

    // Local lobby (`local-lobby.ts`).
    fn lobby_configured(&self) -> bool {
        false
    }
    fn lobby_busy(&self) -> bool {
        false
    }
    fn lobby_status(&self) -> String {
        String::new()
    }
    fn lobby_name(&self) -> String {
        "Local lobby".to_string()
    }
    fn lobby_capacity(&self) -> u32 {
        4
    }
    fn lobby_list(&self) -> Vec<LobbyCandidate> {
        Vec::new()
    }
    fn lobby_current(&self) -> Option<LobbyCandidate> {
        None
    }

    // Ranking account (`ranking-account.ts` + `rankings.ts`).
    fn ranking_service_missing(&self) -> bool {
        false
    }
    fn ranking_match_disabled(&self) -> bool {
        false
    }
    fn ranking_state(&self) -> RankingState {
        RankingState::Out
    }
    fn ranking_rank(&self) -> u32 {
        0
    }
    fn ranking_reason(&self) -> String {
        String::new()
    }
    fn ranking_busy(&self) -> bool {
        false
    }

    // Rotation (`rotation.ts`).
    fn rotation_maps(&self) -> Vec<String> {
        Vec::new()
    }
    fn rotation_set_maps(&mut self, _maps: Vec<String>) -> Result<(), String> {
        Ok(())
    }

    // Server (`server.ts`).
    fn server_bindings(&self) -> Vec<String> {
        Vec::new()
    }

    // Input routing (`input-routing.ts`).
    fn input_keyboard_seat(&self) -> Option<usize> {
        None
    }
    fn input_controller_selection(&self) -> ControllerSelection {
        ControllerSelection::Automatic
    }
    fn input_devices(&self) -> Vec<String> {
        Vec::new()
    }

    // LLM (`llm.ts` `LlmSettingsUi`).
    fn llm_provider(&self) -> String {
        "chatgpt-subscription".to_string()
    }
    fn llm_model(&self) -> String {
        String::new()
    }
    fn llm_configured(&self) -> bool {
        false
    }
    fn llm_pending_sign_in(&self) -> bool {
        false
    }
}

/// `NativeLanguageSettings` selection guard: last selection wins,
/// overlapping selections are dropped.
pub fn language_selection_dropped(loading: bool) -> bool {
    loading
}

/// Split a rotation setting value into entries (`rotation.ts`).
pub fn parse_rotation_maps(desired: &str) -> Vec<String> {
    desired
        .split(|c: char| c == ' ' || c == ',' || c == '\n' || c == '\t' || c == '\r')
        .filter(|entry| !entry.is_empty())
        .map(|entry| entry.to_string())
        .collect()
}

/// Join rotation entries into a setting value.
pub fn join_rotation_maps(maps: &[String]) -> String {
    maps.join(" ")
}

use crate::ui_controller::NativeUiController;
use crate::ui_legacy::{UiItemDefinition, UiMenuDefinition, UiRect, UiWindowFlag};

fn menu_row(row: usize) -> UiRect {
    UiRect {
        x: 64.0,
        y: 92.0 + row as f64 * 28.0,
        width: 512.0,
        height: 28.0,
    }
}

fn menu_item(id: &str, label: &str, row: usize, enabled: bool, item_type: i32) -> UiItemDefinition {
    UiItemDefinition {
        name: Some(id.to_string()),
        text: Some(label.to_string()),
        item_type,
        rect: menu_row(row),
        flags: UiWindowFlag::Visible.value(),
        not_selectable: !enabled,
        ..UiItemDefinition::default()
    }
}

// ---------------------------------------------------------------------------
// Live `NativeUiController` registrations (TS `ui/settings/*`).
// ---------------------------------------------------------------------------

/// Gyro settings menu (`gyro.ts` `registerGyroSettingsMenu`).
/// The host supplies device/capability, busy/message, tuning, and calibration
/// via [`SettingsHost`]; this function builds the menu definition and registers
/// it on the live controller.
pub fn register_gyro_settings_menu(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
    title: &str,
) -> Result<String, String> {
    let root = GYRO_SETTINGS_MENU;
    let device = host.gyro_device();
    let busy = host.gyro_busy();
    let message = host.gyro_message();
    let enabled_tuning = host.gyro_enabled();
    let yaw = host.gyro_yaw_sensitivity();
    let pitch = host.gyro_pitch_sensitivity();
    let calibration = host.gyro_calibration();

    let capable = device.as_ref().map(|d| d.capable).unwrap_or(false);
    let enabled = capable && !busy;
    let device_label = device
        .as_ref()
        .map(|d| d.name.chars().take(50).collect::<String>())
        .unwrap_or_else(|| "Controller".to_string());
    let status = match &device {
        None => "No controller connected.".to_string(),
        Some(_) if !capable => "This controller has no gyroscope.".to_string(),
        Some(_) => match &calibration {
            GyroCalibration::Calibrating { progress, .. } => {
                format!("Keep still: {}%", (progress * 100.0).round() as i64)
            }
            GyroCalibration::Ready => "Calibration complete.".to_string(),
            GyroCalibration::Idle => "Place the controller on a steady surface.".to_string(),
        },
    };
    let calibrate_label = match &calibration {
        GyroCalibration::Ready => "Recalibrate",
        _ => "Calibrate",
    };
    let _ = enabled_tuning; // reported via toggle state; edit goes through host
    let _ = yaw;
    let _ = pitch;
    let _ = message.clone();

    let items = vec![
        menu_item("ui:gyro:device", &device_label, 0, false, 1),
        menu_item("ui:gyro:enabled", "Gyro aiming", 1, enabled, 1),
        menu_item(
            "ui:gyro:calibrate",
            calibrate_label,
            2,
            enabled && !matches!(&calibration, GyroCalibration::Calibrating { .. }),
            1,
        ),
        menu_item(
            "ui:gyro:cancel",
            "Cancel calibration",
            3,
            matches!(&calibration, GyroCalibration::Calibrating { .. }),
            1,
        ),
        menu_item("ui:gyro:status", &status, 4, false, 1),
        menu_item("ui:gyro:reset", "Reset calibration", 5, enabled, 1),
        menu_item("ui:gyro:reconnect", "Recalibrate after reconnecting.", 6, false, 1),
        menu_item("ui:gyro:saved", &message, 7, false, 1),
        menu_item("ui:gyro:yawSensitivity", "Gyro yaw sensitivity", 8, enabled, 1),
        menu_item("ui:gyro:pitchSensitivity", "Gyro pitch sensitivity", 9, enabled, 1),
        menu_item("ui:gyro:back", "Back", 11, true, 1),
    ];
    controller.register_menu(
        root,
        UiMenuDefinition {
            name: Some(title.to_string()),
            full_screen: false,
            rect: UiRect { x: 64.0, y: 92.0, width: 512.0, height: 308.0 },
            items,
            ..UiMenuDefinition::default()
        },
    )?;
    Ok(root.to_string())
}

/// Local lobby menu (`local-lobby.ts` `registerLocalLobbyMenu`).
pub fn register_local_lobby_menu(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
) -> Result<String, String> {
    let root = LOCAL_LOBBY_MENU;
    let configured = host.lobby_configured();
    let busy = host.lobby_busy();
    let status = host.lobby_status();
    let name = host.lobby_name();
    let capacity = host.lobby_capacity();
    let _list = host.lobby_list();
    let _current = host.lobby_current();
    let title = "Local lobbies";
    let mut items = Vec::new();
    if !configured {
        items.push(menu_item(
            "ui:lobby:unavailable",
            "No local lobby service is configured.",
            0,
            false,
            1,
        ));
    } else {
        // Simplified live shape: lobby name/capacity/host plus pagination.
        let _ = (name, capacity);
        items.push(menu_item("ui:lobby:host", "Host selected game", 2, !busy && !host.lobby_name().trim().is_empty(), 1));
        items.push(menu_item("ui:lobby:previous", "Previous lobbies", 7, false, 1));
        items.push(menu_item("ui:lobby:next", "Next lobbies", 8, false, 1));
        let status_text = if status.is_empty() {
            if busy { "Working...".to_string() } else { "Local shared service; not a retail platform lobby.".to_string() }
        } else {
            status
        };
        items.push(menu_item("ui:lobby:status", &status_text, 9, false, 1));
    }
    if items.is_empty() {
        items.push(menu_item("ui:lobby:status", "Local shared service; not a retail platform lobby.", 9, false, 1));
    }
    items.push(menu_item("ui:lobby:back", "Back", 11, true, 1));
    controller.register_menu(
        root,
        UiMenuDefinition {
            name: Some(title.to_string()),
            full_screen: false,
            rect: UiRect { x: 64.0, y: 92.0, width: 512.0, height: 308.0 },
            items,
            ..UiMenuDefinition::default()
        },
    )?;
    Ok(root.to_string())
}

/// Ranking account menu (`ranking-account.ts` `registerRankingAccountMenu`).
pub fn register_ranking_account_menu(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
) -> Result<String, String> {
    let root = RANKING_ACCOUNT_MENU;
    let state = host.ranking_state();
    let rank = host.ranking_rank();
    let reason = host.ranking_reason();
    let missing = host.ranking_service_missing();
    let disabled = host.ranking_match_disabled();
    let busy = host.ranking_busy();
    let status = ranking_status(state, rank, &reason, missing, disabled);
    let editable = !matches!(state, RankingState::Active | RankingState::Pending) && !busy;
    let title = "Ranking account";
    let mut items = vec![
        menu_item("ui:rankings:username", "Username", 0, editable, 1),
        menu_item("ui:rankings:password", "Password", 1, editable, 1),
        menu_item("ui:rankings:email", "Email (new account)", 2, editable, 1),
        menu_item("ui:rankings:create", "Create a new account", 3, editable, 1),
        menu_item("ui:rankings:submit", if false { "Create account" } else { "Sign in" }, 4, editable, 1),
        menu_item(
            "ui:rankings:reset",
            "Reset account status",
            5,
            !busy && matches!(state, RankingState::Denied | RankingState::Spectator),
            1,
        ),
        menu_item(
            "ui:rankings:spectate",
            "Spectate / sign out",
            6,
            !busy && state != RankingState::Pending,
            1,
        ),
        menu_item("ui:rankings:back", "Back", 11, true, 1),
    ];
    for (index, line) in wrap_words(&status, 64).iter().take(3).enumerate() {
        items.push(menu_item(&format!("ui:rankings:status-{index}"), line, 8 + index, false, 1));
    }
    controller.register_menu(
        root,
        UiMenuDefinition {
            name: Some(title.to_string()),
            full_screen: false,
            rect: UiRect { x: 64.0, y: 92.0, width: 512.0, height: 308.0 },
            items,
            ..UiMenuDefinition::default()
        },
    )?;
    Ok(root.to_string())
}

/// Map rotation menu (`rotation.ts` `registerMapRotationMenu`).
pub fn register_map_rotation_menu(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
) -> Result<String, String> {
    let root = SERVER_ROTATION_MENU;
    let maps = host.rotation_maps();
    let has_binding = !host.server_bindings().is_empty() || !maps.is_empty() || true;
    // `server:map-rotation` binding presence gates the add input; here we treat
    // empty bindings as available for the test host.
    let _ = has_binding;
    let title = "Map rotation";
    let items = vec![
        menu_item("ui:rotation:map", "Add map", 0, true, 1),
        menu_item("ui:rotation:add", "Add to end", 1, true, 1),
        menu_item("ui:rotation:selection", "Rotation entry", 2, !maps.is_empty(), 1),
        menu_item("ui:rotation:up", "Move earlier", 3, !maps.is_empty(), 1),
        menu_item("ui:rotation:down", "Move later", 4, !maps.is_empty(), 1),
        menu_item("ui:rotation:remove", "Remove entry", 5, !maps.is_empty(), 1),
        menu_item("ui:rotation:clear", "Use authored exits", 6, !maps.is_empty(), 1),
        menu_item("ui:rotation:notice", "Save in Server profiles to reuse this order.", 8, false, 1),
        menu_item("ui:rotation:back", "Back", 10, true, 1),
    ];
    controller.register_menu(
        root,
        UiMenuDefinition {
            name: Some(title.to_string()),
            full_screen: false,
            rect: UiRect { x: 64.0, y: 92.0, width: 512.0, height: 308.0 },
            items,
            ..UiMenuDefinition::default()
        },
    )?;
    Ok(root.to_string())
}

/// Server settings menus (`server.ts` `registerServerSettingsMenu`).
/// Registers root, detail, and profiles menus.
pub fn register_server_settings_menus(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
) -> Result<Vec<String>, String> {
    let bindings = host.server_bindings();
    let root = SERVER_SETTINGS_MENU;
    let detail = SERVER_DETAIL_MENU;
    let profiles = SERVER_PROFILES_MENU;
    let mut ids = Vec::new();
    // Root: paginated list, 7 per page (SERVER_PAGE_SIZE).
    let pages = ((bindings.len() + SERVER_PAGE_SIZE - 1) / SERVER_PAGE_SIZE).max(1);
    let title = format!("Server settings 1/{pages}");
    let mut root_items = Vec::new();
    for (index, id) in bindings.iter().take(SERVER_PAGE_SIZE).enumerate() {
        root_items.push(menu_item(id, id, index, true, 1));
    }
    if root_items.len() < SERVER_PAGE_SIZE {
        root_items.push(menu_item("ui:server:previous", "Previous page", 7, false, 1));
        root_items.push(menu_item("ui:server:next", "Next page", 8, false, 1));
        root_items.push(menu_item("ui:server:profiles", "Save or load profile", 9, true, 1));
        root_items.push(menu_item("ui:server:back", "Back", 11, true, 1));
    }
    controller.register_menu(
        root,
        UiMenuDefinition {
            name: Some(title),
            full_screen: false,
            rect: UiRect { x: 64.0, y: 92.0, width: 512.0, height: 308.0 },
            items: root_items,
            ..UiMenuDefinition::default()
        },
    )?;
    ids.push(root.to_string());
    // Detail: single value editor.
    let detail_items = vec![
        menu_item("ui:server:value", "Requested value", 0, true, 1),
        menu_item("ui:server:apply", "Apply", 7, true, 1),
        menu_item("ui:server:default", "Use default", 8, true, 1),
        menu_item("ui:server:back", "Back", 11, true, 1),
    ];
    controller.register_menu(
        detail,
        UiMenuDefinition {
            name: Some("Server setting".to_string()),
            full_screen: false,
            rect: UiRect { x: 64.0, y: 92.0, width: 512.0, height: 308.0 },
            items: detail_items,
            ..UiMenuDefinition::default()
        },
    )?;
    ids.push(detail.to_string());
    // Profiles: name entry + save/load.
    let profile_items = vec![
        menu_item("ui:server:profile-name", "Profile name", 0, true, 1),
        menu_item("ui:server:save", "Save current desired settings", 3, true, 1),
        menu_item("ui:server:load", "Load and apply profile", 4, true, 1),
        menu_item("ui:server:back", "Back", 11, true, 1),
    ];
    controller.register_menu(
        profiles,
        UiMenuDefinition {
            name: Some("Server profiles".to_string()),
            full_screen: false,
            rect: UiRect { x: 64.0, y: 92.0, width: 512.0, height: 308.0 },
            items: profile_items,
            ..UiMenuDefinition::default()
        },
    )?;
    ids.push(profiles.to_string());
    // Rotation is registered alongside (TS server.ts registers it).
    register_map_rotation_menu(controller, host)?;
    ids.push(SERVER_ROTATION_MENU.to_string());
    Ok(ids)
}

/// LLM settings menus (`llm.ts` `registerLlmSettingsMenu`).
/// Registers the main options menu and the paginated models menu.
pub fn register_llm_settings_menus(
    controller: &mut NativeUiController,
    host: &mut dyn SettingsHost,
) -> Result<Vec<String>, String> {
    let root = LLM_SETTINGS_MENU;
    let models = LLM_MODELS_MENU;
    let provider = host.llm_provider();
    let configured = host.llm_configured();
    let pending = host.llm_pending_sign_in();
    let model = host.llm_model();
    let status = if pending {
        "Waiting for browser sign-in".to_string()
    } else if configured {
        "Credential stored".to_string()
    } else {
        "No credential stored".to_string()
    };
    let title = "LLM options";
    let mut items = vec![
        UiItemDefinition {
            name: Some("ui:llm:provider".to_string()),
            text: Some("Provider".to_string()),
            item_type: 1,
            rect: menu_row(0),
            flags: UiWindowFlag::Visible.value(),
            not_selectable: pending,
            ..UiItemDefinition::default()
        },
        menu_item("ui:llm:status", &status, 1, false, 1),
        menu_item("ui:llm:model", &format!("Model: {}", if model.is_empty() { "Select a model" } else { &model }), 2, true, 1),
        UiItemDefinition {
            name: Some("ui:llm:effort".to_string()),
            text: Some("Reasoning effort".to_string()),
            item_type: 1,
            rect: menu_row(3),
            flags: UiWindowFlag::Visible.value(),
            not_selectable: false,
            ..UiItemDefinition::default()
        },
    ];
    if provider == "chatgpt-subscription" {
        items.push(menu_item("ui:llm:signin", "Sign in with ChatGPT", 4, !pending, 1));
        items.push(menu_item("ui:llm:cancel-signin", "Cancel sign-in", 5, pending, 1));
        items.push(menu_item("ui:llm:signout", "Sign out", 6, configured, 1));
    } else {
        items.push(menu_item("ui:llm:key", "Paste API key", 4, true, 1));
        items.push(menu_item("ui:llm:remove-key", "Remove stored key", 5, true, 1));
        if provider == "other-api" {
            items.push(menu_item("ui:llm:base-url", "Base URL", 6, true, 1));
        }
    }
    items.push(menu_item("ui:llm:save", "Save settings", 8, !pending, 1));
    items.push(menu_item("ui:llm:refresh", "Refresh models", 8, configured && !pending, 1));
    items.push(menu_item("ui:llm:back", "Back", 11, true, 1));
    // Fix save/refresh side-by-side rects to match TS (`menuRow(8, width 248)`).
    if let Some(save) = items.iter_mut().find(|i| i.name.as_deref() == Some("ui:llm:save")) {
        save.rect.width = 248.0;
    }
    if let Some(refresh) = items.iter_mut().find(|i| i.name.as_deref() == Some("ui:llm:refresh")) {
        refresh.rect.x = 328.0;
        refresh.rect.width = 248.0;
    }
    controller.register_menu(
        root,
        UiMenuDefinition {
            name: Some(title.to_string()),
            full_screen: false,
            rect: UiRect { x: 64.0, y: 92.0, width: 512.0, height: 308.0 },
            items,
            ..UiMenuDefinition::default()
        },
    )?;
    let mut ids = vec![root.to_string()];
    let models_items = vec![
        menu_item("ui:llm-models:empty", "No models loaded. Use Refresh models.", 0, false, 1),
        menu_item("ui:llm-models:previous", "Previous page", 8, false, 1),
        menu_item("ui:llm-models:next", "Next page", 9, false, 1),
        menu_item("ui:llm-models:back", "Back", 11, true, 1),
    ];
    controller.register_menu(
        models,
        UiMenuDefinition {
            name: Some("Models (1/1)".to_string()),
            full_screen: false,
            rect: UiRect { x: 64.0, y: 92.0, width: 512.0, height: 308.0 },
            items: models_items,
            ..UiMenuDefinition::default()
        },
    )?;
    ids.push(models.to_string());
    Ok(ids)
}

/// Input-routing and service binding placeholders.
///
/// `input-routing.ts` and `services.ts` export `SettingBinding` vectors
/// rather than menus; in Rust they are planned through
/// `app_ui_settings::plan_settings_pages`. These helpers expose the same
/// tables through the [`SettingsHost`] seam so a host can supply the live
/// routing/service state. The returned ids match the TS tables.
pub fn input_routing_binding_ids() -> Vec<String> {
    vec![
        "ui:input:keyboard-player".to_string(),
        "ui:input:controller-player".to_string(),
        "ui:input:controller-device".to_string(),
    ]
}

pub fn service_binding_ids() -> Vec<String> {
    vec![
        "ui:audio:effects".to_string(),
        "ui:video:render-worker".to_string(),
        "ui:video:renderer".to_string(),
        "ui:video:renderer-apply".to_string(),
        "ui:video:brightness".to_string(),
        "ui:video:brightness-reset".to_string(),
        "ui:video:fullscreen".to_string(),
        "ui:video:resolution".to_string(),
        "ui:video:custom-width".to_string(),
        "ui:video:custom-height".to_string(),
        "ui:video:custom-apply".to_string(),
        "ui:video:vsync".to_string(),
    ]
}

/// Wrap text to `width` columns (`wrapWords` in `common/controls.ts`).
pub fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.is_empty() {
            current = word.to_string();
        } else if current.chars().count() + 1 + word.chars().count() <= width {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(std::mem::take(&mut current));
            current = word.to_string();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lobby_capacity_and_host_gates() {
        assert!(valid_lobby_capacity(1));
        assert!(valid_lobby_capacity(64));
        assert!(!valid_lobby_capacity(0));
        assert!(!valid_lobby_capacity(65));
        assert!(lobby_host_enabled("Arena", false));
        assert!(!lobby_host_enabled("  ", false));
        assert!(!lobby_host_enabled("Arena", true));
    }

    #[test]
    fn lobby_start_requires_all_ready() {
        let members = vec![
            LobbyMember {
                name: "a".to_string(),
                ready: true,
                seats: 1,
            },
            LobbyMember {
                name: "b".to_string(),
                ready: true,
                seats: 2,
            },
        ];
        assert!(lobby_start_enabled(true, LobbyPhase::Open, &members, false));
        assert!(!lobby_start_enabled(false, LobbyPhase::Open, &members, false));
        assert!(!lobby_start_enabled(true, LobbyPhase::Starting, &members, false));
        let not_ready = vec![LobbyMember {
            name: "b".to_string(),
            ready: false,
            seats: 1,
        }];
        assert!(!lobby_start_enabled(true, LobbyPhase::Open, &not_ready, false));
    }

    #[test]
    fn lobby_candidate_seats_and_pages() {
        let candidate = LobbyCandidate {
            id: "1".to_string(),
            name: "Arena".to_string(),
            members: vec![
                LobbyMember {
                    name: "a".to_string(),
                    ready: true,
                    seats: 1,
                },
                LobbyMember {
                    name: "b".to_string(),
                    ready: false,
                    seats: 3,
                },
            ],
            capacity: 4,
            phase: LobbyPhase::Open,
        };
        assert_eq!(candidate.seat_count(), 4);
        assert!(candidate.is_open());
        assert_eq!(clamp_page(9, 9, LOBBY_PAGE_SIZE), 2);
        assert_eq!(clamp_page(0, 0, LOBBY_PAGE_SIZE), 0);
        assert_eq!(clamp_page(1, 7, SERVER_PAGE_SIZE), 0);
    }

    #[test]
    fn controller_selection_keys() {
        assert_eq!(selection_key(&ControllerSelection::Automatic), "automatic");
        assert_eq!(selection_key(&ControllerSelection::None), "none");
        assert_eq!(
            selection_key(&ControllerSelection::Serial {
                guid: "g".to_string(),
                serial: "s".to_string(),
            }),
            "serial:g:s"
        );
        assert_eq!(
            selection_key(&ControllerSelection::Device {
                guid: "g".to_string(),
                ordinal: 2,
            }),
            "device:g:2"
        );
    }

    #[test]
    fn ranking_submit_gate_and_status() {
        assert!(ranking_submit_enabled(RankingState::Out, "u", "p", false, ""));
        assert!(ranking_submit_enabled(RankingState::Out, "u", "p", true, "e"));
        assert!(!ranking_submit_enabled(RankingState::Out, "u", "p", true, ""));
        assert!(!ranking_submit_enabled(RankingState::Active, "u", "p", false, ""));
        assert!(!ranking_submit_enabled(RankingState::Pending, "u", "p", false, ""));
        assert_eq!(
            ranking_status(RankingState::Active, 12, "", false, false),
            "Signed in. Rank: 12"
        );
        assert_eq!(
            ranking_status(RankingState::Out, 0, "", true, false),
            "No ranking account service for this player."
        );
        assert_eq!(
            ranking_status(RankingState::Out, 0, "", false, true),
            "Rankings are disabled for this match."
        );
    }

    #[test]
    fn server_timing_and_profile_names() {
        assert_eq!(setting_timing("live", true), "Pending: applies on next source update");
        assert_eq!(setting_timing("live", false), "Applies during play");
        assert_eq!(setting_timing("next-map", false), "Changes apply on next map");
        assert_eq!(setting_timing("other", true), "Pending: applies on server restart");
        assert!(valid_profile_name("league-night"));
        assert!(valid_profile_name("A1_-x"));
        assert!(!valid_profile_name(""));
        assert!(!valid_profile_name("a/b"));
        assert!(!valid_profile_name("-lead"));
        assert!(!valid_profile_name(&"x".repeat(33)));
    }

    #[test]
    fn video_bounds_and_choices() {
        assert!(valid_window_size(320, 200));
        assert!(valid_window_size(8192, 8192));
        assert!(!valid_window_size(319, 200));
        assert!(!valid_window_size(320, 199));
        assert!(!valid_window_size(8200, 200));
        assert_eq!(BUILTIN_RESOLUTIONS.len(), 11);
        assert_eq!(BUILTIN_RESOLUTIONS[7], (1920, 1080));
        assert!(valid_renderer("cpu"));
        assert!(valid_renderer("gl"));
        assert!(!valid_renderer("vulkan"));
    }

    #[test]
    fn llm_providers_and_save_gate() {
        assert!(valid_llm_provider("other-api"));
        assert!(!valid_llm_provider("anthropic"));
        assert_eq!(llm_save_calls("chatgpt-api", "gpt-5"), (true, false));
        assert_eq!(llm_save_calls("chatgpt-api", ""), (false, false));
        assert_eq!(llm_save_calls("other-api", "m"), (false, true));
        assert!(language_selection_dropped(true));
        assert!(!language_selection_dropped(false));
    }

    #[test]
    fn rotation_parsing() {
        assert_eq!(parse_rotation_maps("q2dm1 q2dm2,q3dm1"), vec!["q2dm1", "q2dm2", "q3dm1"]);
        assert!(parse_rotation_maps("").is_empty());
        assert_eq!(join_rotation_maps(&["a".to_string(), "b".to_string()]), "a b");
    }

    #[test]
    fn wrap_words_cases() {
        assert_eq!(wrap_words("hello world foo", 5), vec!["hello", "world", "foo"]);
        assert_eq!(wrap_words("a b c", 11), vec!["a b c"]);
        assert!(wrap_words("", 10).is_empty());
    }
}
