// NEEDS-LIB-REGISTRATION: pub mod app_startup_ui; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Application seat UI live layer.
//! Port of `src/app/bootstrap/ui.ts` (`ApplicationSeatUi`):
//! pause-menu ownership, input routing (console/chat bypass, menu
//! capture, wheel fallback), `sample` holster/consume facts,
//! `cycleWeapon` dialect gate, `weaponOcclusion` policy, and
//! presentation-event classification. Simulation/HUD owners stay
//! host-bound; this module owns the dispatch facts.
//!
//! Live remainder: pause-menu control table and constructor
//! wiring facts (settings ids, language/skin/focus rules),
//! detailed input discrimination (prompt escape, death keys,
//! number choices), faithful `sample` button mapping and
//! wheel/switch/cycle effects, per-kind `receive` filtering
//! with timing fallbacks, `prepare` step order, `draw`
//! inclusion rules, native Q2 arsenal/HUD facts, caption
//! geometry, and the `close` disposal order. The controller,
//! asset loads, text layout, and render emission stay
//! host-bound; each function owns one pure decision the host
//! executes.

use std::collections::HashSet;

/// Pause-menu id.
pub const GAME_MENU: &str = "menu:application:game";

/// Player-death menu id (pause held while active).
pub const DEATH_MENU: &str = "menu:application:death";

/// Primary menu key.
pub const KEY_ESCAPE: u32 = 27;

/// Console/chat focus bypasses UI input.
pub fn input_bypassed(focus_kind: &str) -> bool {
    focus_kind == "console" || focus_kind == "chat"
}

/// `pauseMenuOpen`: manual pause, team arena, or death outside its menu.
pub fn pause_menu_open(
    manual_pause: bool,
    team_arena_active: bool,
    death_active: bool,
    death_menu_active: bool,
) -> bool {
    manual_pause || team_arena_active || (death_active && !death_menu_active)
}

/// Menu-open key/button gesture (Escape key or controller button 6).
pub fn menu_gesture_is_down(key_escape_down: bool, controller_button6_down: bool) -> bool {
    key_escape_down || controller_button6_down
}

/// Input routing outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputRoute {
    DeathHandled,
    PromptHandled,
    MenuHandled,
    WheelHandled,
    Unhandled,
}

/// Route one input event.
pub fn route_input(
    death_handles: bool,
    prompt_handles: bool,
    menu_active: bool,
    menu_handles: bool,
    wheel_handles: bool,
    bypassed: bool,
) -> InputRoute {
    if death_handles {
        return InputRoute::DeathHandled;
    }
    if bypassed {
        return InputRoute::Unhandled;
    }
    if prompt_handles {
        return InputRoute::PromptHandled;
    }
    if menu_active {
        return if menu_handles {
            InputRoute::MenuHandled
        } else {
            InputRoute::Unhandled
        };
    }
    if wheel_handles {
        InputRoute::WheelHandled
    } else {
        InputRoute::Unhandled
    }
}

/// Attack holster outcome (`sample` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SampleHolster {
    pub holster: bool,
    pub consume_attack: bool,
}

/// `sample`: attack is suppressed while the wheel holds or locks.
pub fn sample_holster(
    holster: bool,
    consume_attack: bool,
    attack_active: bool,
    now_ms: f64,
    lock_until: f64,
) -> SampleHolster {
    if !holster && !consume_attack && now_ms >= lock_until {
        return SampleHolster {
            holster: false,
            consume_attack: false,
        };
    }
    if attack_active {
        return SampleHolster {
            holster: true,
            consume_attack,
        };
    }
    SampleHolster {
        holster,
        consume_attack,
    }
}

/// `cycleWeapon` gate: non-guest, Q2 rerelease only.
pub fn cycle_weapon_allowed(guest_ui: bool, dialect_q2_rerelease: bool) -> bool {
    !guest_ui && dialect_q2_rerelease
}

/// `switchWeapon` gate: non-guest, Q1 weapon only.
pub fn switch_weapon_allowed(guest_ui: bool, active_weapon_q1: bool) -> bool {
    !guest_ui && active_weapon_q1
}

/// Weapon occlusion rect count (2 vitals, 3 with weapon status).
pub fn occlusion_rect_count(
    guest_ui: bool,
    game_visible: bool,
    focus_game: bool,
    has_weapon_status: bool,
) -> usize {
    if guest_ui || !game_visible || !focus_game {
        return 0;
    }
    if has_weapon_status {
        3
    } else {
        2
    }
}

/// Presentation event classification (`receive` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentationClass {
    InventoryOpen,
    InventoryClose,
    Q2Userinfo,
    CtfComposition,
    CenterPrint,
    Notify,
    Ignore,
}

/// Classify a presentation event by kind.
pub fn classify_presentation(
    kind: &str,
    visible: Option<bool>,
    chat_level: bool,
    argument: Option<&str>,
) -> PresentationClass {
    match kind {
        "inventory" => {
            if visible == Some(true) {
                PresentationClass::InventoryOpen
            } else if visible == Some(false) {
                PresentationClass::InventoryClose
            } else {
                PresentationClass::Ignore
            }
        }
        "userinfo" => PresentationClass::Q2Userinfo,
        "ctf" | "lmctf" => PresentationClass::CtfComposition,
        "server-command" => match argument {
            Some("cp") => PresentationClass::CenterPrint,
            Some("chat") | Some("tchat") => PresentationClass::Notify,
            _ => PresentationClass::Ignore,
        },
        _ if chat_level => PresentationClass::Notify,
        _ => PresentationClass::Ignore,
    }
}

/// Inventory menu visibility edge.
pub fn inventory_edge(visible: bool, inventory_menu_active: bool) -> Option<PresentationClass> {
    if visible && !inventory_menu_active {
        Some(PresentationClass::InventoryOpen)
    } else if !visible && inventory_menu_active {
        Some(PresentationClass::InventoryClose)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Pause-menu control facts (`register("menu:application:game")`
// in `ui.ts`): `button` geometry over `menuRow`, the control
// table in registration order, and the `manualPause` open/close
// edges. The controller and activation callbacks stay host-bound;
// `action` names the effect each activation performs.
// ---------------------------------------------------------------------------

/// Game-prompt menu id (`gamePromptMenu`).
pub const PROMPT_MENU: &str = "menu:application:prompt";
/// Inventory menu root (`registerInventoryMenu`).
pub const INVENTORY_MENU: &str = "menu:application:inventory";
/// Q3 match menu root (`registerMatchMenu`).
pub const MATCH_MENU: &str = "menu:application:match";
/// Base-arena progress menu opened from the pause menu.
pub const ARENA_PROGRESS_MENU: &str = "menu:application:arena-progress";
/// Saved-game save/load menu ids (`registerSavedGameMenus`).
pub const SAVES_SAVE_MENU: &str = "menu:saves:save";
/// Saved-game load menu id.
pub const SAVES_LOAD_MENU: &str = "menu:saves:load";
/// Settings root opened by the pause-menu Options button.
pub const SETTINGS_ROOT_MENU: &str = "menu:settings:root";
/// Gyro settings menu root (`registerGyroSettingsMenu`).
pub const GYRO_SETTINGS_MENU: &str = "menu:settings:gyro";
/// Server settings menu root (`registerServerSettingsMenu`).
pub const SERVER_SETTINGS_MENU: &str = "menu:server:settings";

/// Pause-menu title (`Paused`). The menu is `fullScreen`.
pub const PAUSE_MENU_TITLE: &str = "Paused";

/// Menu-row rect (`menuRow` defaults: x 64, y 92 + 28/row,
/// 512x28). Mirrors [`crate::ui_layout::menu_row`] with no
/// options, kept local so pause facts need no layout import.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeatRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `menuRow(index)` with default options.
pub fn seat_menu_row(index: i64) -> SeatRect {
    SeatRect {
        x: 64.0,
        y: 92.0 + index as f64 * 28.0,
        width: 512.0,
        height: 28.0,
    }
}

/// Effect of one pause-menu button activation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseAction {
    /// `closeAll()` (resume).
    CloseAll,
    /// `openMenu(target)` with the literal menu id.
    OpenMenu(&'static str),
    /// `closeAll()` then toggle the seat console.
    CloseAllToggleConsole,
    /// `returnToLobby()` callback.
    ReturnToLobby,
    /// `quit` callback.
    Quit,
}

/// One pause-menu button (`button` in `ui.ts`): always enabled
/// and visible, id `ui:application:{id}`.
#[derive(Clone, Debug, PartialEq)]
pub struct PauseButton {
    pub id: String,
    pub label: String,
    pub rect: SeatRect,
    pub action: PauseAction,
}

/// `button` in `ui.ts`.
pub fn seat_button(id: &str, label: &str, row: i64, action: PauseAction) -> PauseButton {
    PauseButton {
        id: format!("ui:application:{id}"),
        label: label.to_string(),
        rect: seat_menu_row(row),
        action,
    }
}

/// Pause-menu buttons in TS order. Arena progress (row 6),
/// match controls (row 7, Q3 only), and lobby (row 8) appear
/// only when their services exist; quit sits at row 8 without
/// a lobby and row 9 with one. Rows never renumber.
pub fn pause_menu_buttons(has_base_arena: bool, has_match_menu: bool, has_lobby: bool) -> Vec<PauseButton> {
    let mut buttons = vec![
        seat_button("resume", "Resume game", 1, PauseAction::CloseAll),
        seat_button("save", "Save game", 2, PauseAction::OpenMenu(SAVES_SAVE_MENU)),
        seat_button("load", "Load game", 3, PauseAction::OpenMenu(SAVES_LOAD_MENU)),
        seat_button("settings", "Options", 4, PauseAction::OpenMenu(SETTINGS_ROOT_MENU)),
        seat_button("console", "Console", 5, PauseAction::CloseAllToggleConsole),
    ];
    if has_base_arena {
        buttons.push(seat_button(
            "progress",
            "Arena progress",
            6,
            PauseAction::OpenMenu(ARENA_PROGRESS_MENU),
        ));
    }
    if has_match_menu {
        buttons.push(seat_button(
            "match",
            "Match controls",
            7,
            PauseAction::OpenMenu(MATCH_MENU),
        ));
    }
    if has_lobby {
        buttons.push(seat_button("lobby", "Return to lobby", 8, PauseAction::ReturnToLobby));
    }
    buttons.push(seat_button(
        "quit",
        "End game",
        if has_lobby { 9 } else { 8 },
        PauseAction::Quit,
    ));
    buttons
}

/// The match menu exists only for the Q3 dialect
/// (`local.builder.dialect === "q3"`).
pub fn match_menu_present(dialect: &str) -> bool {
    dialect == "q3"
}

/// Pause ownership (`manualPause` + `pauseMenuOpen`): the game
/// menu's `open`/`close` callbacks are the only writers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PauseOwnership {
    pub manual_pause: bool,
}

impl PauseOwnership {
    /// Game-menu `open` callback.
    pub fn on_game_menu_open(&mut self) {
        self.manual_pause = true;
    }
    /// Game-menu `close` callback.
    pub fn on_game_menu_close(&mut self) {
        self.manual_pause = false;
    }
    /// `pauseMenuOpen` over host-supplied arena/death facts;
    /// `active_menu` is compared to [`DEATH_MENU`].
    pub fn is_open(&self, team_arena_active: bool, death_active: bool, active_menu: Option<&str>) -> bool {
        self.manual_pause
            || team_arena_active
            || (death_active && active_menu != Some(DEATH_MENU))
    }
}

// ---------------------------------------------------------------------------
// Constructor wiring facts (`ApplicationSeatUi` constructor):
// language/skin/focus rules, settings-entry ids and enable
// gates, display cvar mapping, and the settings assembly
// order. Binding construction stays with the `ui/settings`
// kernels; this section owns the seat-level decisions.
// ---------------------------------------------------------------------------

/// Default seat language when shared settings are absent.
pub const DEFAULT_LANGUAGE: &str = "english";
/// Prompt-menu title scale override (skin title font/scale).
pub const PROMPT_TITLE_SCALE: f64 = 2.6;
/// Renderer worker cvar (`r_smp`).
pub const RENDERER_WORKER_CVAR: &str = "r_smp";

/// `readLanguage`: shared settings absent reads `english`.
pub fn read_language(has_shared: bool, seat_language: &str) -> String {
    if has_shared {
        seat_language.to_string()
    } else {
        DEFAULT_LANGUAGE.to_string()
    }
}

/// Controller skin pick: the prompt menu swaps the title font
/// to the skin font at scale [`PROMPT_TITLE_SCALE`]; every
/// other menu uses the plain `menuSkin`.
pub fn prompt_skin_active(active_menu: Option<&str>) -> bool {
    active_menu == Some(PROMPT_MENU)
}

/// Focus callback haptics gate: active only while the seat is
/// focused in game focus (`focused && focus.kind === "game"`).
pub fn haptics_active(focused: bool, focus_kind: &str) -> bool {
    focused && focus_kind == "game"
}

/// `executeScript` failure for legacy UI modules.
pub fn legacy_script_error(module: &str) -> String {
    format!("Legacy UI module {module} is not attached to this native menu")
}

/// Clipboard fact: SDL bytes decode as UTF-8 text; no bytes
/// reads as no clipboard. Decoding stays host-bound.
pub fn clipboard_present(has_bytes: bool) -> bool {
    has_bytes
}

/// Settings-entry ids created inline by the constructor.
pub const BINDINGS_SETTING_ID: &str = "ui:input:bindings";
/// Gyro settings entry id.
pub const GYRO_SETTING_ID: &str = "ui:settings:gyro";
/// Ranking account entry id.
pub const RANKING_SETTING_ID: &str = "ui:network:rankings";
/// Server settings entry id.
pub const SERVER_SETTING_ID: &str = "ui:network:server-settings";
/// Add-local-player entry id.
pub const LOCAL_JOIN_SETTING_ID: &str = "ui:input:local-join";
/// Remove-local-player entry id.
pub const LOCAL_DROP_SETTING_ID: &str = "ui:input:local-drop";

/// Settings-entry labels created inline by the constructor.
pub const BINDINGS_SETTING_LABEL: &str = "Key and controller bindings";
/// Gyro settings entry label.
pub const GYRO_SETTING_LABEL: &str = "Gyro controls";
/// Ranking account entry label.
pub const RANKING_SETTING_LABEL: &str = "Ranking account";
/// Server settings entry label.
pub const SERVER_SETTING_LABEL: &str = "Server settings";
/// Add-local-player entry label.
pub const LOCAL_JOIN_LABEL: &str = "Add local player";
/// Remove-local-player entry label.
pub const LOCAL_DROP_LABEL: &str = "Remove this player";
/// Gameplay reset entry label (only with a gameplay source).
pub const RESET_PREFERENCES_LABEL: &str = "Reset player preferences...";

/// `local_join` enable gate: `locals < min(4, capacity)`.
pub fn local_join_enabled(locals_len: usize, local_player_capacity: usize) -> bool {
    locals_len < local_player_capacity.min(4)
}

/// Commands issued by the local-player entries: join takes no
/// args; drop takes the 1-based seat number.
pub fn local_join_command() -> (&'static str, Vec<String>) {
    ("local_join", Vec::new())
}

/// `local_drop` command for a 0-based seat index.
pub fn local_drop_command(seat_index: usize) -> (&'static str, Vec<String>) {
    ("local_drop", vec![(seat_index + 1).to_string()])
}

/// Server-settings entry gate: at least one host binding.
pub fn server_setting_enabled(host_bindings_len: usize) -> bool {
    host_bindings_len > 0
}

/// Ranking entry gate: a current ranking account exists. The
/// entry itself exists only when a rankings service was given.
pub fn ranking_setting_enabled(has_current: bool) -> bool {
    has_current
}

/// Display worker read: `r_smp` variable value is not zero.
pub fn renderer_worker_enabled(variable_value: f64) -> bool {
    variable_value != 0.0
}

/// Display worker write text (`"1"` / `"0"`).
pub fn renderer_worker_text(enabled: bool) -> &'static str {
    if enabled { "1" } else { "0" }
}

/// Backend apply command text (`vid_restart {backend}\n`).
pub fn vid_restart_command(backend: &str) -> String {
    format!("vid_restart {backend}\n")
}

/// Console report text: message plus a trailing newline
/// (`reportDisplay` / audio device report).
pub fn console_report(message: &str) -> String {
    format!("{message}\n")
}

/// One section of the `registerSettingsMenus` binding list, in
/// constructor order. Optional sections appear only when their
/// source was supplied; images collapse when shared settings
/// are absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsSection {
    Display,
    View,
    Images,
    Language,
    BindingsMenu,
    Gyro,
    ServerMenu,
    Rankings,
    InputDevices,
    InputRouting,
    LocalPlayers,
    InputSettings,
    Volumes,
    AudioGeometry,
    MusicPlaylist,
    Preferences,
    Gameplay,
}

/// Settings assembly order in the constructor: display, view?,
/// images, language?, bindings, gyro, server?, rankings?,
/// input devices, input routing, local join/drop, input
/// settings, volumes, audio geometry, music playlist,
/// preferences, gameplay?. Images, audio geometry, and the
/// music playlist bind nothing without shared settings.
pub fn settings_sections(
    has_view: bool,
    has_shared: bool,
    has_language: bool,
    has_server: bool,
    has_rankings: bool,
    has_gameplay: bool,
) -> Vec<SettingsSection> {
    let mut sections = vec![SettingsSection::Display];
    if has_view {
        sections.push(SettingsSection::View);
    }
    if has_shared {
        sections.push(SettingsSection::Images);
    }
    if has_language {
        sections.push(SettingsSection::Language);
    }
    sections.push(SettingsSection::BindingsMenu);
    sections.push(SettingsSection::Gyro);
    if has_server {
        sections.push(SettingsSection::ServerMenu);
    }
    if has_rankings {
        sections.push(SettingsSection::Rankings);
    }
    sections.extend([
        SettingsSection::InputDevices,
        SettingsSection::InputRouting,
        SettingsSection::LocalPlayers,
        SettingsSection::InputSettings,
        SettingsSection::Volumes,
    ]);
    if has_shared {
        sections.extend([SettingsSection::AudioGeometry, SettingsSection::MusicPlaylist]);
    }
    sections.push(SettingsSection::Preferences);
    if has_gameplay {
        sections.push(SettingsSection::Gameplay);
    }
    sections
}

// ---------------------------------------------------------------------------
// Detailed input discrimination (`input` in `ui.ts`, plus the
// death/prompt `input` methods it delegates to): event-kind
// facts, the prompt-escape-to-pause gesture, death-menu key
// consumption, prompt number choices, and the full routing
// order with wheel/menu side effects named as data.
// ---------------------------------------------------------------------------

/// Seat input event kind (`SeatInputEvent.kind` subset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatEventKind {
    Key,
    ControllerButton,
    MouseButton,
    Other,
}

/// One seat input event fact. `code` serves key events,
/// `button` serves controller/mouse events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeatEvent {
    pub kind: SeatEventKind,
    pub code: u32,
    pub button: u32,
    pub down: bool,
    pub repeat: bool,
}

impl SeatEvent {
    /// Key event fact.
    pub fn key(code: u32, down: bool, repeat: bool) -> Self {
        SeatEvent { kind: SeatEventKind::Key, code, button: 0, down, repeat }
    }
    /// Controller-button event fact.
    pub fn controller(button: u32, down: bool) -> Self {
        SeatEvent { kind: SeatEventKind::ControllerButton, code: 0, button, down, repeat: false }
    }
    /// Mouse-button event fact.
    pub fn mouse(button: u32, down: bool) -> Self {
        SeatEvent { kind: SeatEventKind::MouseButton, code: 0, button, down, repeat: false }
    }
}

/// Menu-open gesture with repeat suppression: Escape key-down
/// (not a repeat) or controller button 6 down. Finer-grained
/// than [`menu_gesture_is_down`], which samples held state.
pub fn is_menu_open_event(event: &SeatEvent) -> bool {
    (event.kind == SeatEventKind::Key && event.code == KEY_ESCAPE && event.down && !event.repeat)
        || (event.kind == SeatEventKind::ControllerButton && event.button == 6 && event.down)
}

/// Prompt-escape gesture: while the prompt menu is active,
/// Escape (not a repeat), controller 1/6 down, or mouse 3
/// down opens the pause menu instead of reaching the prompt.
pub fn is_prompt_escape_event(active_menu: Option<&str>, event: &SeatEvent) -> bool {
    if active_menu != Some(PROMPT_MENU) {
        return false;
    }
    (event.kind == SeatEventKind::Key && event.code == KEY_ESCAPE && event.down && !event.repeat)
        || (event.kind == SeatEventKind::ControllerButton && (event.button == 1 || event.button == 6) && event.down)
        || (event.kind == SeatEventKind::MouseButton && event.button == 3 && event.down)
}

/// Death-menu consumption (`SeatPlayerDeath.input`): while
/// death is active on its menu, Escape, controller 1/6, or
/// mouse 3 is swallowed. Unlike the prompt gesture this does
/// not check `down`/`repeat` — releases are consumed too.
pub fn death_consumes_event(death_active: bool, active_menu: Option<&str>, event: &SeatEvent) -> bool {
    if !death_active || active_menu != Some(DEATH_MENU) {
        return false;
    }
    (event.kind == SeatEventKind::Key && event.code == KEY_ESCAPE)
        || (event.kind == SeatEventKind::ControllerButton && (event.button == 1 || event.button == 6))
        || (event.kind == SeatEventKind::MouseButton && event.button == 3)
}

/// Prompt number choice (`SeatGamePrompt.input`): digit keys
/// 49..=57 (`1`..=`9`) are handled on the prompt menu; a choice
/// fires only on key-down without repeat. Other seats and other
/// menus never handle the event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PromptKey {
    pub handled: bool,
    pub choice: Option<usize>,
}

/// Prompt digit discrimination. `same_seat` is the event-seat
/// equality the host checks before delegating.
pub fn prompt_digit(same_seat: bool, active_menu: Option<&str>, event: &SeatEvent) -> PromptKey {
    if !same_seat || active_menu != Some(PROMPT_MENU) {
        return PromptKey { handled: false, choice: None };
    }
    if event.kind == SeatEventKind::Key && (49..=57).contains(&event.code) {
        let choice = if event.down && !event.repeat {
            Some((event.code - 49) as usize)
        } else {
            None
        };
        return PromptKey { handled: true, choice };
    }
    PromptKey { handled: false, choice: None }
}

/// Full `input` outcome with side effects spelled out. The
/// host performs the named controller/wheel calls in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatInputOutcome {
    /// `death.input` consumed the event.
    DeathHandled,
    /// Console/chat focus: not handled by the seat UI.
    Bypassed,
    /// `prompt.input` consumed the event.
    PromptHandled,
    /// Prompt escape: open the pause menu.
    OpenPauseFromPrompt,
    /// A menu is active: delegate to `controller.input`,
    /// whose verdict becomes the result.
    DelegateToController,
    /// Menu gesture: close the wheel (no commit), then open
    /// the pause menu.
    OpenPauseCloseWheel,
    /// Delegate to `weaponWheel.input`.
    DelegateToWheel,
}

/// `input` routing order: death, focus bypass, prompt,
/// prompt-escape, active-menu capture, menu gesture, wheel.
/// `death_handles`/`prompt_handles` are the delegate verdicts
/// (see [`death_consumes_event`] / [`prompt_digit`]); keeping
/// them as inputs preserves the TS short-circuit order.
pub fn route_seat_input(
    death_handles: bool,
    focus_kind: &str,
    prompt_handles: bool,
    active_menu: Option<&str>,
    event: &SeatEvent,
) -> SeatInputOutcome {
    if death_handles {
        return SeatInputOutcome::DeathHandled;
    }
    if input_bypassed(focus_kind) {
        return SeatInputOutcome::Bypassed;
    }
    if prompt_handles {
        return SeatInputOutcome::PromptHandled;
    }
    if is_prompt_escape_event(active_menu, event) {
        return SeatInputOutcome::OpenPauseFromPrompt;
    }
    if active_menu.is_some() {
        return SeatInputOutcome::DelegateToController;
    }
    if is_menu_open_event(event) {
        return SeatInputOutcome::OpenPauseCloseWheel;
    }
    SeatInputOutcome::DelegateToWheel
}

// ---------------------------------------------------------------------------
// `sample`, wheel, and weapon-switch effects: the faithful
// button mapping behind [`sample_holster`], `wheel` open/close
// commit rules, item-source selection, and the exact dialect
// gates behind [`cycle_weapon_allowed`]/[`switch_weapon_allowed`].
// ---------------------------------------------------------------------------

/// One sampled button (`SeatInputSample.buttons` entry).
#[derive(Clone, Debug, PartialEq)]
pub struct SampleButton {
    pub action: String,
    pub active: bool,
    pub pressed: bool,
    pub fraction: f64,
}

/// `sample` result: the (possibly rewritten) buttons plus the
/// two delegate inputs the TS computes before the lock check.
#[derive(Clone, Debug, PartialEq)]
pub struct SampledButtons {
    pub buttons: Vec<SampleButton>,
    /// Any `scores` button active (`sourceHud.scores` input).
    pub scores_active: bool,
    /// Any `attack` button active or pressed (wheel `command`
    /// attack input, read before suppression).
    pub attack_triggered: bool,
    /// True when suppression rewrote the sample.
    pub suppressed: bool,
}

/// Faithful `sample`: scores/attack are read first; the sample
/// passes through untouched only when the wheel neither
/// holsters nor consumes and `now >= weaponLockUntil`.
/// Otherwise every `attack` button is zeroed
/// (`active`/`pressed` false, `fraction` 0) and all other
/// buttons pass through unchanged.
pub fn sample_buttons(
    buttons: &[SampleButton],
    holster: bool,
    consume_attack: bool,
    now_ms: f64,
    weapon_lock_until: f64,
) -> SampledButtons {
    let scores_active = buttons.iter().any(|b| b.action == "scores" && b.active);
    let attack_triggered = buttons
        .iter()
        .any(|b| b.action == "attack" && (b.active || b.pressed));
    if !holster && !consume_attack && now_ms >= weapon_lock_until {
        return SampledButtons {
            buttons: buttons.to_vec(),
            scores_active,
            attack_triggered,
            suppressed: false,
        };
    }
    let rewritten = buttons
        .iter()
        .map(|b| {
            if b.action == "attack" {
                SampleButton { action: b.action.clone(), active: false, pressed: false, fraction: 0.0 }
            } else {
                b.clone()
            }
        })
        .collect();
    SampledButtons { buttons: rewritten, scores_active, attack_triggered, suppressed: true }
}

/// Wheel mode (`"weapons" | "powerups"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelMode {
    Weapons,
    Powerups,
}

impl WheelMode {
    /// Item kind each mode lists (`weapon`/`powerup`).
    pub fn item_kind(&self) -> &'static str {
        match self {
            WheelMode::Weapons => "weapon",
            WheelMode::Powerups => "powerup",
        }
    }
}

/// `wheel(mode, down)` effect: down opens, up closes with
/// commit (`close(true)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelEffect {
    Open(WheelMode),
    CloseCommit,
    CloseNoCommit,
}

/// `wheel` in `ui.ts`.
pub fn wheel_effect(mode: WheelMode, down: bool) -> WheelEffect {
    if down {
        WheelEffect::Open(mode)
    } else {
        WheelEffect::CloseCommit
    }
}

/// `closeMenus` steps in order: wheel close (no commit),
/// then `closeAll`.
pub fn close_menus_steps() -> [&'static str; 2] {
    ["wheel-close-nocommit", "close-all"]
}

/// Wheel item source (`items` closure): authored Q1 items win
/// for weapons on a non-guest seat; guests list nothing;
/// otherwise player items filter by kind with `sortOrder`
/// taken from `sourceOrdinal`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelItemSource {
    Authored,
    PlayerItems,
    Empty,
}

/// Item-source pick. `has_authored` is whether the authored
/// wheel returned items (the `??` fallback in TS).
pub fn wheel_item_source(guest_ui: bool, mode: WheelMode, has_authored: bool) -> WheelItemSource {
    if mode == WheelMode::Weapons && !guest_ui && has_authored {
        return WheelItemSource::Authored;
    }
    if guest_ui {
        WheelItemSource::Empty
    } else {
        WheelItemSource::PlayerItems
    }
}

/// Wheel `activeItem`: guests have none.
pub fn wheel_active_item<'a>(guest_ui: bool, active_weapon: Option<&'a str>) -> Option<&'a str> {
    if guest_ui { None } else { active_weapon }
}

/// Wheel selection command (`command("use", [id])`).
pub fn use_command(item_id: &str) -> (&'static str, Vec<String>) {
    ("use", vec![item_id.to_string()])
}

/// Exact `switchWeapon` gate: non-guest and the active weapon
/// starts with `q1:`. A missing active weapon never switches.
pub fn switch_weapon_gate(guest_ui: bool, active_weapon: Option<&str>) -> bool {
    !guest_ui && active_weapon.is_some_and(|weapon| weapon.starts_with("q1:"))
}

/// `switchWeapon` command: `use` fires only when the authored
/// wheel picked a weapon; the call still reports handled.
pub fn switch_weapon_command(selected: Option<&str>) -> Option<(&'static str, Vec<String>)> {
    selected.map(use_command)
}

/// Exact `cycleWeapon` gate: non-guest, dialect `q2-rerelease`.
pub fn cycle_weapon_gate(guest_ui: bool, dialect: &str) -> bool {
    !guest_ui && dialect == "q2-rerelease"
}

/// `centerPrint` wrapper call: millisecond start/duration with
/// `SeatHudMessages` defaults (instant, 125 ms/char).
#[derive(Clone, Debug, PartialEq)]
pub struct CenterPrintCall {
    pub text: String,
    pub starts_ms: f64,
    pub duration_ms: f64,
}

/// `centerPrint(text, timeMilliseconds, durationMilliseconds)`.
pub fn center_print_call(text: &str, time_ms: f64, duration_ms: f64) -> CenterPrintCall {
    CenterPrintCall { text: text.to_string(), starts_ms: time_ms, duration_ms: duration_ms }
}

// ---------------------------------------------------------------------------
// `receive` per-kind filtering with timing fallbacks. The
// coarse [`classify_presentation`] stays for kind-only callers;
// this section owns the actor/client filters and the
// center/notify timing the TS attaches to each branch.
// Tokenizing (`tokenizeCommand`) stays host-bound: Q3 facts
// carry the argv pair the host produced.
// ---------------------------------------------------------------------------

/// Default message duration in `receive` (seconds).
pub const RECEIVE_DURATION_SECONDS: f64 = 3.0;
/// Q2 centerprint duration fallback (`?? 5`, seconds).
pub const Q2_CENTERPRINT_FALLBACK_SECONDS: f64 = 5.0;
/// Q2/objective centerprint per-character delay (ms).
pub const CENTERPRINT_CHAR_MS: f64 = 40.0;
/// Objective-print duration in `prepare` (seconds).
pub const OBJECTIVE_DURATION_SECONDS: f64 = 5.0;

/// Time fact in seconds (TS `{kind:"seconds", value}`).
pub fn seconds_value(source_seconds: f64) -> f64 {
    source_seconds
}

/// Q2 centerprint duration: event value or the 5 s fallback.
pub fn q2_centerprint_duration(duration_seconds: Option<f64>) -> f64 {
    duration_seconds.unwrap_or(Q2_CENTERPRINT_FALLBACK_SECONDS)
}

/// Q2 centerprint instant flag: event value or `true`.
pub fn q2_centerprint_instant(instant: Option<bool>) -> bool {
    instant.unwrap_or(true)
}

/// One presentation-event fact for `receive`. Actor/target
/// equalities are precomputed by the host (`equals` checks).
#[derive(Clone, Debug, PartialEq)]
pub enum ReceiveFact {
    /// `q2-player` inventory for the local actor.
    Inventory { is_local_actor: bool, visible: Option<bool> },
    /// `q2-player` userinfo (no actor filter in TS).
    Userinfo,
    /// `q2-composition` event kind (`ctf`/`lmctf`/other).
    Composition { event_kind: String },
    /// `q1` message; `center` picks center-print vs notify.
    Q1Message { is_local_player: bool, center: bool, text: String },
    /// `q2` centerprint for an actor.
    Q2Centerprint {
        is_local_actor: bool,
        text: String,
        duration_seconds: Option<f64>,
        instant: Option<bool>,
    },
    /// `q3-source` server command with host-tokenized argv.
    Q3ServerCommand { client: i64, argv: Vec<String> },
    /// `q2-player` print (`target` null or local).
    Q2PlayerPrint { level: String, target_is_local_or_null: bool, text: String },
    /// `q2` print (`actor` null or local).
    Q2Print { level: String, actor_is_local_or_null: bool, text: String },
    /// Any other event: source-HUD delegation only.
    Other,
}

/// Message effect from the `receive` else-if chain (at most
/// one per event; inventory/userinfo/composition are separate).
#[derive(Clone, Debug, PartialEq)]
pub enum MessageEffect {
    CenterPrint { text: String, starts_seconds: f64, duration_seconds: f64, instant: bool, char_ms: Option<f64> },
    Notify { text: String, chat: bool, starts_seconds: f64, duration_seconds: f64 },
    None,
}

/// Inventory-menu effect (`openMenu`/`closeMenu` edges).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InventoryEffect {
    Open,
    Close,
    None,
}

/// Full `receive` effects for one event. `source_hud` is
/// always true: every event reaches `sourceHud.receive` (and
/// the batch reaches `prompt.receive` once, host-side).
#[derive(Clone, Debug, PartialEq)]
pub struct ReceiveEffects {
    pub source_hud: bool,
    pub inventory: InventoryEffect,
    pub match_name: bool,
    pub match_receive: bool,
    pub message: MessageEffect,
}

/// Inventory edge with the actor filter [`inventory_edge`]
/// lacks: other actors' inventory events never touch the menu.
pub fn inventory_effect(is_local_actor: bool, visible: Option<bool>, active_menu: Option<&str>) -> InventoryEffect {
    if !is_local_actor {
        return InventoryEffect::None;
    }
    match visible {
        Some(true) if active_menu != Some(INVENTORY_MENU) => InventoryEffect::Open,
        Some(false) if active_menu == Some(INVENTORY_MENU) => InventoryEffect::Close,
        _ => InventoryEffect::None,
    }
}

/// Q3 server-command addressing: broadcast (`client < 0`) or
/// this seat's client slot.
pub fn q3_command_addressed(client: i64, local_slot: i64) -> bool {
    client < 0 || client == local_slot
}

/// `receive` for one event at `source_seconds`. The message
/// branches form the TS else-if chain, so at most one
/// center/notify fires; a Q3 command without text yields no
/// message (the TS `continue`).
pub fn receive_effects(
    fact: &ReceiveFact,
    source_seconds: f64,
    active_menu: Option<&str>,
    local_slot: i64,
) -> ReceiveEffects {
    let starts = seconds_value(source_seconds);
    let duration = RECEIVE_DURATION_SECONDS;
    let mut effects = ReceiveEffects {
        source_hud: true,
        inventory: InventoryEffect::None,
        match_name: false,
        match_receive: false,
        message: MessageEffect::None,
    };
    match fact {
        ReceiveFact::Inventory { is_local_actor, visible } => {
            effects.inventory = inventory_effect(*is_local_actor, *visible, active_menu);
        }
        ReceiveFact::Userinfo => effects.match_name = true,
        ReceiveFact::Composition { event_kind } => {
            effects.match_receive = event_kind == "ctf" || event_kind == "lmctf";
        }
        ReceiveFact::Q1Message { is_local_player, center, text } => {
            if *is_local_player {
                effects.message = if *center {
                    MessageEffect::CenterPrint {
                        text: text.clone(),
                        starts_seconds: starts,
                        duration_seconds: duration,
                        instant: true,
                        char_ms: None,
                    }
                } else {
                    MessageEffect::Notify { text: text.clone(), chat: false, starts_seconds: starts, duration_seconds: duration }
                };
            }
        }
        ReceiveFact::Q2Centerprint { is_local_actor, text, duration_seconds, instant } => {
            if *is_local_actor {
                effects.message = MessageEffect::CenterPrint {
                    text: text.clone(),
                    starts_seconds: starts,
                    duration_seconds: q2_centerprint_duration(*duration_seconds),
                    instant: q2_centerprint_instant(*instant),
                    char_ms: Some(CENTERPRINT_CHAR_MS),
                };
            }
        }
        ReceiveFact::Q3ServerCommand { client, argv } => {
            if q3_command_addressed(*client, local_slot) {
                if let (Some(command), Some(text)) = (argv.first(), argv.get(1)) {
                    if command == "cp" {
                        effects.message = MessageEffect::CenterPrint {
                            text: text.clone(),
                            starts_seconds: starts,
                            duration_seconds: duration,
                            instant: true,
                            char_ms: None,
                        };
                    } else if command == "chat" || command == "tchat" {
                        effects.message = MessageEffect::Notify {
                            text: text.clone(),
                            chat: true,
                            starts_seconds: starts,
                            duration_seconds: duration,
                        };
                    }
                }
            }
        }
        ReceiveFact::Q2PlayerPrint { level, target_is_local_or_null, text } => {
            if level == "chat" && *target_is_local_or_null {
                effects.message = MessageEffect::Notify {
                    text: text.clone(),
                    chat: true,
                    starts_seconds: starts,
                    duration_seconds: duration,
                };
            }
        }
        ReceiveFact::Q2Print { level, actor_is_local_or_null, text } => {
            if level == "chat" && *actor_is_local_or_null {
                effects.message = MessageEffect::Notify {
                    text: text.clone(),
                    chat: true,
                    starts_seconds: starts,
                    duration_seconds: duration,
                };
            }
        }
        ReceiveFact::Other => {}
    }
    effects
}

/// Objective-print center-print from `prepare`: starts at the
/// message's seconds, 5 s duration, typed (instant false) at
/// 40 ms/char.
pub fn objective_center_print(text: &str, message_seconds: f64) -> MessageEffect {
    MessageEffect::CenterPrint {
        text: text.to_string(),
        starts_seconds: message_seconds,
        duration_seconds: OBJECTIVE_DURATION_SECONDS,
        instant: false,
        char_ms: Some(CENTERPRINT_CHAR_MS),
    }
}

// ---------------------------------------------------------------------------
// `prepare` / image-refresh order and `draw` inclusion rules.
// Asset loads and render emission stay host-bound; the step
// order and the branch gates are the live facts here.
// ---------------------------------------------------------------------------

/// One `prepare` step, in TS execution order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrepareStep {
    /// Guest: lazily create weapon assets, prepare icons, return.
    GuestWeaponIcons,
    /// Open the ranking menu when requested and present.
    OpenRankingMenu,
    /// `teamArena.update()`.
    UpdateTeamArena,
    /// `baseArena.update()`.
    UpdateBaseArena,
    /// `death.observe(health)` (skipped with team arena).
    ObserveDeath,
    /// Close the wheel (no commit) while death is active.
    CloseWheelOnDeath,
    /// `prompt.prepare` against the seat focus.
    PreparePrompt,
    /// Weapon icons for the current status.
    PrepareWeaponIcons,
    /// Authored Q1 wheel preparation.
    PrepareAuthoredWheel,
    /// Source-HUD preparation.
    PrepareSourceHud,
    /// Drain objective prints into center-prints.
    DrainObjectives,
    /// Sound-caption preparation.
    PrepareCaptions,
    /// Per-weapon wheel icons (needs a weapon status).
    PrepareWheelIcons,
}

/// `prepare` step order. Guests short-circuit after their
/// weapon icons; death observation is skipped when a team
/// arena owns the seat; wheel icons need a weapon status.
pub fn prepare_steps(
    guest_ui: bool,
    ranking_requested: bool,
    has_ranking_menu: bool,
    has_team_arena: bool,
    has_base_arena: bool,
    death_active: bool,
    has_weapon_status: bool,
) -> Vec<PrepareStep> {
    if guest_ui {
        return vec![PrepareStep::GuestWeaponIcons];
    }
    let mut steps = Vec::new();
    if ranking_requested && has_ranking_menu {
        steps.push(PrepareStep::OpenRankingMenu);
    }
    if has_team_arena {
        steps.push(PrepareStep::UpdateTeamArena);
    }
    if has_base_arena {
        steps.push(PrepareStep::UpdateBaseArena);
    }
    if !has_team_arena {
        steps.push(PrepareStep::ObserveDeath);
    }
    if death_active {
        steps.push(PrepareStep::CloseWheelOnDeath);
    }
    steps.extend([
        PrepareStep::PreparePrompt,
        PrepareStep::PrepareWeaponIcons,
        PrepareStep::PrepareAuthoredWheel,
        PrepareStep::PrepareSourceHud,
        PrepareStep::DrainObjectives,
        PrepareStep::PrepareCaptions,
    ]);
    if has_weapon_status {
        steps.push(PrepareStep::PrepareWheelIcons);
    }
    steps
}

/// Only `weapon` items earn wheel icons in `prepare`.
pub fn earns_wheel_icon(item_kind: &str) -> bool {
    item_kind == "weapon"
}

/// Font pick for HUD/menu text (`hudFont`/`menuFont` getters):
/// the `bold` typeface uses the title font in both roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontPick {
    Title,
    Hud,
    Body,
}

/// `hudFont`: bold reads the title font, else the HUD font.
pub fn hud_font_pick(typeface: &str) -> FontPick {
    if typeface == "bold" { FontPick::Title } else { FontPick::Hud }
}

/// `menuFont`: bold reads the title font, else the body font.
pub fn menu_font_pick(typeface: &str) -> FontPick {
    if typeface == "bold" { FontPick::Title } else { FontPick::Body }
}

/// `refreshImages` binds in order: HUD text to the new font,
/// menu text to the body font, then title font to typography.
/// `prepareImageRefresh` commits weapon assets first, then
/// clears the native Q2 HUD. Returned as step names the host
/// executes; a missing weapon-assets owner skips the commit.
pub fn image_refresh_steps(has_weapon_assets: bool) -> Vec<&'static str> {
    let mut steps = Vec::new();
    if has_weapon_assets {
        steps.push("commit-weapon-assets");
    }
    steps.push("clear-native-q2-hud");
    steps
}

/// Guest HUD branch in `draw`: guest, non-native source,
/// game visible in game focus, with a weapon status. Its
/// crosshair is always hidden and status draws natively.
pub fn guest_hud_drawn(guest_ui: bool, source_is_native: bool, game_visible: bool, focus_kind: &str, has_weapon_status: bool) -> bool {
    guest_ui && !source_is_native && game_visible && focus_kind == "game" && has_weapon_status
}

/// Main HUD branch in `draw`: non-guests always, guests only
/// with source vitals (`!guest || sourceVitals !== undefined`).
pub fn main_hud_drawn(guest_ui: bool, has_source_vitals: bool) -> bool {
    !guest_ui || has_source_vitals
}

/// HUD visibility: game visible in game focus.
pub fn hud_visible(game_visible: bool, focus_kind: &str) -> bool {
    game_visible && focus_kind == "game"
}

/// Weapon-block inclusion: dropped with no status, a native
/// source, a guest seat, or native status over a selected
/// arsenal (the native HUD draws it instead).
pub fn weapon_block_included(
    has_weapon_status: bool,
    source_is_native: bool,
    guest_ui: bool,
    native_status: bool,
    selected_arsenal: bool,
) -> bool {
    has_weapon_status && !source_is_native && !guest_ui && !(native_status && selected_arsenal)
}

/// Weapon warning text: the aggregate arsenal warning shows
/// only when `showAggregateWarning` allows it.
pub fn weapon_warning<'a>(show_aggregate: bool, arsenal_warning: &'a str) -> &'a str {
    if show_aggregate { arsenal_warning } else { "none" }
}

/// Crosshair visibility in the main branch:
/// `crosshairVisible && !nativeCrosshair` (native crosshair
/// defaults to `nativeStatus`).
pub fn crosshair_visible(crosshair_visible: bool, native_crosshair: bool) -> bool {
    crosshair_visible && !native_crosshair
}

/// Icon aspect fallback (`?? 1`): the weapon icon wins over
/// ammo for the shared aspect; ammo keeps its own in `draw`.
pub fn aspect_or_one(aspect: Option<f64>) -> f64 {
    aspect.unwrap_or(1.0)
}

/// Armor points for vitals: `none` armor reads 0.
pub fn armor_points(kind_is_none: bool, points: f64) -> f64 {
    if kind_is_none { 0.0 } else { points }
}

/// Powered-armor prompt (`Power {kind} {cells}`), absent for
/// unpowered armor. Binding/icon are empty/null in TS.
pub fn powered_armor_prompt(kind_is_none: bool, kind: &str, cells: f64) -> Option<String> {
    if kind_is_none {
        None
    } else {
        Some(format!("Power {kind} {cells}"))
    }
}

/// Health-warning threshold: at or below 25 warns.
pub const HEALTH_WARNING_MAX: f64 = 25.0;

/// One HUD vital (`HudValue` subset; icon is always null here).
#[derive(Clone, Debug, PartialEq)]
pub struct VitalFact {
    pub label: &'static str,
    pub value: f64,
    pub warning: bool,
}

/// Vitals in `draw`: empty under native status without source
/// vitals; otherwise Health (warning at <= 25) then Armor.
/// Source vitals arrive as one `{health, armor}` pair and
/// override the player values together.
pub fn build_vitals(
    native_status: bool,
    source_vitals: Option<(f64, f64)>,
    player_health: f64,
    player_armor: f64,
) -> Vec<VitalFact> {
    if native_status && source_vitals.is_none() {
        return Vec::new();
    }
    let (health, armor) = source_vitals.unwrap_or((player_health, player_armor));
    vec![
        VitalFact { label: "Health", value: health, warning: health <= HEALTH_WARNING_MAX },
        VitalFact { label: "Armor", value: armor, warning: false },
    ]
}

/// Death-menu backdrop alpha: a fill panel behind the death
/// menu lightens to 0.45; the wide panel default is 0.96.
pub const DEATH_BACKDROP_ALPHA: f64 = 0.45;
/// Wide menu-panel alpha (`menuPanel`, narrow false).
pub const PANEL_ALPHA: f64 = 0.96;

/// Backdrop alpha pick (`menuPanel` + death override). A
/// non-fill panel keeps its own color, reported here as the
/// panel default the host already holds.
pub fn backdrop_alpha(active_menu: Option<&str>, panel_is_fill: bool) -> f64 {
    if active_menu == Some(DEATH_MENU) && panel_is_fill {
        DEATH_BACKDROP_ALPHA
    } else {
        PANEL_ALPHA
    }
}

/// Menu draw commands exist only with an active menu, and
/// draw at `now()` rather than the frame time.
pub fn menu_drawn(active_menu: Option<&str>) -> bool {
    active_menu.is_some()
}

// ---------------------------------------------------------------------------
// Native Q2 arsenal/HUD, captions, and `close`. Catalog loads,
// font measurement, and command rendering stay host-bound;
// matching, gating, geometry, and disposal order live here.
// ---------------------------------------------------------------------------

/// Rerelease HUD font cvar and registration default.
pub const SCR_USEKFONT_CVAR: &str = "scr_usekfont";
/// `scr_usekfont` registration default (`"1"`).
pub const SCR_USEKFONT_DEFAULT: &str = "1";
/// Failure when the font cvar cannot be registered.
pub const SCR_USEKFONT_ERROR: &str = "Could not register rerelease HUD font setting";
/// Native rerelease HUD font scale.
pub const NATIVE_FONT_SCALE: f64 = 1.25;
/// Native font line height (`8 * fontScale`).
pub const NATIVE_FONT_LINE_HEIGHT: f64 = 10.0;
/// Caption material-draw failure.
pub const CAPTION_MATERIAL_ERROR: &str = "Caption text requested a material draw";

/// Native arsenal presence (`nativeQ2Arsenal` guard): a
/// selected arsenal or a native inventory.
pub fn native_arsenal_present(selected_arsenal: bool, has_native_inventory: bool) -> bool {
    selected_arsenal || has_native_inventory
}

/// Prepared-item match: item plus provider source
/// (content/provider) must all agree, else no selected item.
pub fn selected_item_matches(
    prepared_item: Option<&str>,
    prepared_content: Option<&str>,
    prepared_provider: Option<&str>,
    selected: Option<&str>,
    presentation_content: Option<&str>,
    presentation_provider: Option<&str>,
) -> bool {
    prepared_item.is_some()
        && prepared_item == selected
        && prepared_content == presentation_content
        && prepared_provider == presentation_provider
}

/// Native-inventory icon pick (`prepareNativeInventory`):
/// item presentations use their icon, weapons prefer the
/// selected-weapon icon over the plain weapon icon, and any
/// other kind uses the ammo icon.
pub fn native_inventory_icon<'a>(
    presentation_kind: &str,
    item_icon: Option<&'a str>,
    selected_weapon: Option<&'a str>,
    weapon: Option<&'a str>,
    ammo: Option<&'a str>,
) -> Option<&'a str> {
    match presentation_kind {
        "item" => item_icon,
        "weapon" => selected_weapon.or(weapon),
        _ => ammo,
    }
}

/// HUD catalog icons load only for non-item presentations.
pub fn loads_hud_icons(presentation_kind: &str) -> bool {
    presentation_kind != "item"
}

/// Labels localize only for rerelease products; classic
/// products keep the authored label as its own localization.
pub fn localizes_label(edition: &str) -> bool {
    edition == "rerelease"
}

/// Rerelease environment gate in `prepareNativeQ2Hud`: only
/// `q2-rerelease`/`q2-kex`/`q2-kex-demo` frames build one.
pub fn native_env_present(protocol_kind: &str) -> bool {
    matches!(protocol_kind, "q2-rerelease" | "q2-kex" | "q2-kex-demo")
}

/// `scr_usekfont` read: integer value is not zero.
pub fn use_kfont(integer_value: i64) -> bool {
    integer_value != 0
}

/// Native HUD draw scale: preference scale times binding scale.
pub fn native_hud_scale(preference_hud_scale: f64, binding_hud_scale: f64) -> f64 {
    preference_hud_scale * binding_hud_scale
}

/// Component delegation: an explicit component renderer skips
/// both the seat's inventory preparation and its arsenal (the
/// component supplies its own); the seat renderer keeps both.
pub fn prepares_seat_inventory(has_component: bool) -> bool {
    !has_component
}

/// Arsenal argument mirrors the same component split.
pub fn passes_seat_arsenal(has_component: bool) -> bool {
    !has_component
}

/// Caption gate: no commands while captions are disabled.
pub fn captions_drawn(captions_enabled: bool) -> bool {
    captions_enabled
}

/// Caption area inside the safe area: inset 8 px, starting at
/// 65% height, spanning 30% height.
pub fn caption_area(safe: SeatRect) -> SeatRect {
    SeatRect {
        x: safe.x + 8.0,
        y: safe.y + safe.height * 0.65,
        width: safe.width - 16.0,
        height: safe.height * 0.3,
    }
}

/// Caption text scale: seat text scale times the 640x480 fit.
pub fn caption_scale(text_scale: f64, safe_width: f64, safe_height: f64) -> f64 {
    text_scale * (safe_width / 640.0).min(safe_height / 480.0)
}

/// Sound-caption query in `draw`: subtitles/speakers always
/// on, sound captions follow the seat preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptionQuery {
    pub subtitles: bool,
    pub sound_captions: bool,
    pub speakers: bool,
}

/// `soundCaptions.active` arguments.
pub fn caption_query(preference_captions: bool) -> CaptionQuery {
    CaptionQuery { subtitles: true, sound_captions: preference_captions, speakers: true }
}

/// `close` disposal steps in TS order. Optional owners appear
/// only when constructed; input detach precedes `closeAll`,
/// and text/message clears run last.
pub fn close_steps(
    has_match_menu: bool,
    has_base_arena: bool,
    has_team_arena: bool,
    has_server_settings: bool,
    has_ranking_menu: bool,
) -> Vec<&'static str> {
    let mut steps = vec!["inventory-menu", "sound-captions"];
    if has_match_menu {
        steps.push("match-menu");
    }
    if has_base_arena {
        steps.push("base-arena");
    }
    if has_team_arena {
        steps.push("team-arena");
    }
    steps.extend(["death", "prompt", "match", "dispose-input", "close-all", "dispose-menu", "saves", "settings", "gyro-settings"]);
    if has_server_settings {
        steps.push("server-settings");
    }
    if has_ranking_menu {
        steps.push("ranking-menu");
    }
    steps.extend(["bindings", "clear-text", "clear-menu-text", "clear-messages"]);
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_and_bypass() {
        assert!(pause_menu_open(true, false, false, false));
        assert!(pause_menu_open(false, true, false, false));
        assert!(pause_menu_open(false, false, true, false));
        assert!(!pause_menu_open(false, false, true, true));
        assert!(!pause_menu_open(false, false, false, false));
        assert!(input_bypassed("console"));
        assert!(input_bypassed("chat"));
        assert!(!input_bypassed("game"));
        assert!(menu_gesture_is_down(true, false));
        assert!(menu_gesture_is_down(false, true));
        assert!(!menu_gesture_is_down(false, false));
    }

    #[test]
    fn routing_priority() {
        assert_eq!(
            route_input(true, true, true, true, true, false),
            InputRoute::DeathHandled
        );
        assert_eq!(
            route_input(false, false, false, false, false, true),
            InputRoute::Unhandled
        );
        assert_eq!(
            route_input(false, true, false, false, false, false),
            InputRoute::PromptHandled
        );
        assert_eq!(
            route_input(false, false, true, true, true, false),
            InputRoute::MenuHandled
        );
        assert_eq!(
            route_input(false, false, false, false, true, false),
            InputRoute::WheelHandled
        );
        assert_eq!(
            route_input(false, false, false, false, false, false),
            InputRoute::Unhandled
        );
    }

    #[test]
    fn holster_and_gates() {
        let free = sample_holster(false, false, true, 100.0, 0.0);
        assert!(!free.holster);
        let held = sample_holster(true, false, true, 100.0, 0.0);
        assert!(held.holster);
        let locked = sample_holster(false, false, true, 100.0, 200.0);
        assert!(locked.holster);
        assert!(cycle_weapon_allowed(false, true));
        assert!(!cycle_weapon_allowed(true, true));
        assert!(!cycle_weapon_allowed(false, false));
        assert!(switch_weapon_allowed(false, true));
        assert!(!switch_weapon_allowed(true, true));
        assert_eq!(occlusion_rect_count(true, true, true, true), 0);
        assert_eq!(occlusion_rect_count(false, true, true, true), 3);
        assert_eq!(occlusion_rect_count(false, true, true, false), 2);
        assert_eq!(occlusion_rect_count(false, false, true, true), 0);
    }

    #[test]
    fn presentation_classes() {
        assert_eq!(
            classify_presentation("inventory", Some(true), false, None),
            PresentationClass::InventoryOpen
        );
        assert_eq!(
            classify_presentation("inventory", Some(false), false, None),
            PresentationClass::InventoryClose
        );
        assert_eq!(
            classify_presentation("server-command", None, false, Some("cp")),
            PresentationClass::CenterPrint
        );
        assert_eq!(
            classify_presentation("server-command", None, false, Some("chat")),
            PresentationClass::Notify
        );
        assert_eq!(
            classify_presentation("print", None, true, None),
            PresentationClass::Notify
        );
        assert_eq!(
            classify_presentation("print", None, false, None),
            PresentationClass::Ignore
        );
        assert_eq!(
            inventory_edge(true, false),
            Some(PresentationClass::InventoryOpen)
        );
        assert_eq!(
            inventory_edge(false, true),
            Some(PresentationClass::InventoryClose)
        );
        assert_eq!(inventory_edge(true, true), None);
        let mut set = HashSet::new();
        set.insert("game".to_string());
        assert!(set.contains("game"));
    }
}
