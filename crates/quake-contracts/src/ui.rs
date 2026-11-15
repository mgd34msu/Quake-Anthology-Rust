// SPDX-License-Identifier: GPL-2.0-or-later
//! Client input/binding contracts.
//! Port of `src/contracts/ui.ts`.
//!
//! `UiControl`/`UiMenu` callable fields (activate/change/select
//! callbacks, `open`/`close`, owner-draw `draw`/`key`) are host
//! behavior; the data half is carried in [`UiControl`]/[`UiMenu`]
//! and the behavior half in [`SeatUiController`].

use crate::identity::{ClientId, ProviderId, SeatId};
use crate::math::{Vec2, Vec4};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InputAction {
    Attack,
    Jump,
    Forward,
    Back,
    MoveLeft,
    MoveRight,
    MoveUp,
    MoveDown,
    Use,
    Crouch,
    Walk,
    Scores,
    NextWeapon,
    PreviousWeapon,
    Menu,
}

impl InputAction {
    pub fn name(self) -> &'static str {
        match self {
            InputAction::Attack => "attack",
            InputAction::Jump => "jump",
            InputAction::Forward => "forward",
            InputAction::Back => "back",
            InputAction::MoveLeft => "move-left",
            InputAction::MoveRight => "move-right",
            InputAction::MoveUp => "move-up",
            InputAction::MoveDown => "move-down",
            InputAction::Use => "use",
            InputAction::Crouch => "crouch",
            InputAction::Walk => "walk",
            InputAction::Scores => "scores",
            InputAction::NextWeapon => "next-weapon",
            InputAction::PreviousWeapon => "previous-weapon",
            InputAction::Menu => "menu",
        }
    }
    pub fn from_name(name: &str) -> Option<InputAction> {
        Some(match name {
            "attack" => InputAction::Attack,
            "jump" => InputAction::Jump,
            "forward" => InputAction::Forward,
            "back" => InputAction::Back,
            "move-left" => InputAction::MoveLeft,
            "move-right" => InputAction::MoveRight,
            "move-up" => InputAction::MoveUp,
            "move-down" => InputAction::MoveDown,
            "use" => InputAction::Use,
            "crouch" => InputAction::Crouch,
            "walk" => InputAction::Walk,
            "scores" => InputAction::Scores,
            "next-weapon" => InputAction::NextWeapon,
            "previous-weapon" => InputAction::PreviousWeapon,
            "menu" => InputAction::Menu,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControllerAxis {
    LeftX,
    LeftY,
    RightX,
    RightY,
    LeftTrigger,
    RightTrigger,
}

impl ControllerAxis {
    pub fn name(self) -> &'static str {
        match self {
            ControllerAxis::LeftX => "left-x",
            ControllerAxis::LeftY => "left-y",
            ControllerAxis::RightX => "right-x",
            ControllerAxis::RightY => "right-y",
            ControllerAxis::LeftTrigger => "left-trigger",
            ControllerAxis::RightTrigger => "right-trigger",
        }
    }
    pub fn from_name(name: &str) -> Option<ControllerAxis> {
        Some(match name {
            "left-x" => ControllerAxis::LeftX,
            "left-y" => ControllerAxis::LeftY,
            "right-x" => ControllerAxis::RightX,
            "right-y" => ControllerAxis::RightY,
            "left-trigger" => ControllerAxis::LeftTrigger,
            "right-trigger" => ControllerAxis::RightTrigger,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisDirection {
    Positive,
    Negative,
}

impl AxisDirection {
    pub fn name(self) -> &'static str {
        match self {
            AxisDirection::Positive => "positive",
            AxisDirection::Negative => "negative",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhysicalInput {
    Key { code: u32 },
    MouseButton { button: u32 },
    ControllerButton { device: u32, button: u32 },
    ControllerAxis { device: u32, axis: ControllerAxis, direction: AxisDirection },
}

#[derive(Clone, Debug, PartialEq)]
pub enum InputBindingTarget {
    Action { action: InputAction },
    Command { text: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct InputBinding {
    pub input: PhysicalInput,
    pub target: InputBindingTarget,
}

/// `Rect` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn contains(&self, point: Vec2) -> bool {
        f64::from(point.x) >= self.x && f64::from(point.x) <= self.x + self.width && f64::from(point.y) >= self.y && f64::from(point.y) <= self.y + self.height
    }
    pub fn is_empty(&self) -> bool { self.width <= 0.0 || self.height <= 0.0 }
}

/// `UiDrawCommand` image variant in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct UiImageDrawCommand {
    pub resource: String,
    pub rect: Rect,
    pub tex_coords: [crate::math::Vec2; 2],
    pub color: crate::math::Vec4,
}

/// `UiControlId` creator: `ui:<namespace>:<name>`
pub fn create_ui_control_id(namespace: &str, name: &str) -> String {
    format!("ui:{namespace}:{name}")
}
pub fn is_ui_control_id(value: &str) -> bool { value.starts_with("ui:") && value.split(':').count() == 3 }
pub fn create_ui_menu_id(namespace: &str, name: &str) -> String { format!("menu:{namespace}:{name}") }
pub fn is_ui_menu_id(value: &str) -> bool { value.starts_with("menu:") && value.split(':').count() == 3 }

// --- Completion: input subset gap ---

/// `SeatInputEvent` in `src/contracts/ui.ts` (seat + time + discriminated payload).
#[derive(Clone, Debug, PartialEq)]
pub enum SeatInputEventKind {
    Key { code: u32, down: bool, repeat: bool },
    Text { text: String },
    MouseMotion { position: Vec2, delta: Vec2 },
    MouseButton { button: u32, down: bool },
    MouseWheel { delta: Vec2 },
    ControllerButton { device: u32, button: u32, down: bool },
    ControllerAxis { device: u32, axis: ControllerAxis, value: f64 },
    Focus { focused: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SeatInputEvent {
    pub seat: SeatId,
    pub time_milliseconds: f64,
    pub kind: SeatInputEventKind,
}

/// `SeatInputFocus` in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SeatInputFocus {
    Game,
    Menu { menu: String, control: Option<String> },
    Console,
    Chat { team: bool, text: String },
}

/// `UiNotification` in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct UiNotification {
    pub sequence: u64,
    pub text: String,
    pub chat: bool,
    pub starts: crate::time::SourceTime,
    pub duration: crate::time::SourceTime,
}

/// `CenterPrintState` in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CenterPrintState {
    pub text: String,
    pub starts: crate::time::SourceTime,
    pub duration: crate::time::SourceTime,
    pub instant: bool,
    pub character_milliseconds: Option<f64>,
}

/// `SeatUiState` in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SeatUiState {
    pub seat: SeatId,
    pub focus: SeatInputFocus,
    pub cursor: Vec2,
    pub bindings: Vec<InputBinding>,
    pub notifications: Vec<UiNotification>,
    pub center_print: Option<CenterPrintState>,
    pub show_scores: bool,
}

impl SeatUiState {
    pub fn is_menu_focus(&self) -> bool { matches!(self.focus, SeatInputFocus::Menu { .. }) }
    pub fn is_chat_focus(&self) -> bool { matches!(self.focus, SeatInputFocus::Chat { .. }) }
}

/// `SeatPresentationBinding` in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SeatPresentationBinding {
    pub seat: SeatId,
    pub client: ClientId,
    pub viewport: Rect,
    pub safe_area: Rect,
    pub hud_scale: f64,
    pub presentation: crate::content::PresentationSelection,
}

/// `UiDrawCommand` in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum UiDrawCommand {
    Fill { rect: Rect, color: Vec4 },
    Image { rect: Rect, resource: String, tex_coords: [Vec2; 2], color: Vec4 },
    Text { origin: Vec2, text: String, font: String, scale: f64, color: Vec4, align: String, shadow: bool },
    Clip { rect: Option<Rect> },
}

/// `UiDrawContext` in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct UiDrawContext {
    pub binding: SeatPresentationBinding,
    pub time_milliseconds: f64,
}

/// `UiChoice` in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct UiChoice { pub id: String, pub label: String }

/// `UiListRow` in `src/contracts/ui.ts` (data-only; activation is host-bound).
#[derive(Clone, Debug, PartialEq)]
pub struct UiListRow {
    pub id: String,
    pub cells: Vec<String>,
    pub image: Option<String>,
    pub enabled: bool,
    pub action_label: Option<String>,
}

/// `WeaponHudStatus` in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponHudStatus {
    pub source: crate::content::ProviderReference,
    pub item: crate::gameplay::ItemId,
    pub label: String,
    pub ammo: WeaponAmmoStatus,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WeaponAmmoStatus {
    Unmetered,
    Finite { item: crate::gameplay::ItemId, count: i32, has_ammo_to_start: bool, low: bool },
}

/// `WeaponHudIcon` in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum WeaponHudIcon {
    WadPicture { resource: crate::content::ResourceRequest, lump: String },
    Image { resource: crate::content::ResourceRequest },
    Shader { content: String, name: String },
}

/// Helpers proving TS input behavior.
pub fn input_action_from_name(name: &str) -> Option<InputAction> { InputAction::from_name(name) }
pub fn controller_axis_from_name(name: &str) -> Option<ControllerAxis> { ControllerAxis::from_name(name) }

pub fn is_valid_seat_input_event(event: &SeatInputEvent) -> bool {
    match &event.kind {
        SeatInputEventKind::Text { text } => !text.is_empty() || event.time_milliseconds.is_finite(),
        SeatInputEventKind::Key { code, .. } => *code < 10000,
        SeatInputEventKind::MouseMotion { .. } => true,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::create_identity_owner;
    use crate::time::SourceTime;

    fn seat() -> SeatId {
        let owner = create_identity_owner("test");
        owner.seat(0)
    }

    #[test]
    fn input_action_roundtrip() {
        for name in ["attack","jump","forward","back","move-left","move-right","move-up","move-down","use","crouch","walk","scores","next-weapon","previous-weapon","menu"] {
            let action = InputAction::from_name(name).unwrap();
            assert_eq!(action.name(), name);
        }
        assert_eq!(InputAction::from_name("unknown"), None);
    }

    #[test]
    fn controller_axis_roundtrip() {
        for name in ["left-x","left-y","right-x","right-y","left-trigger","right-trigger"] {
            assert_eq!(ControllerAxis::from_name(name).unwrap().name(), name);
        }
        assert_eq!(ControllerAxis::from_name("bad"), None);
    }

    #[test]
    fn ui_id_validation() {
        assert_eq!(create_ui_control_id("ns","ctrl"), "ui:ns:ctrl");
        assert!(is_ui_control_id("ui:ns:ctrl"));
        assert!(!is_ui_control_id("ui:ns"));
        assert_eq!(create_ui_menu_id("ns","m"), "menu:ns:m");
        assert!(is_ui_menu_id("menu:ns:m"));
    }

    #[test]
    fn seat_input_event_shapes() {
        let s = seat();
        let ev = SeatInputEvent { seat: s.clone(), time_milliseconds: 100.0, kind: SeatInputEventKind::Key { code: 32, down: true, repeat: false } };
        assert!(is_valid_seat_input_event(&ev));
        let text = SeatInputEvent { seat: s.clone(), time_milliseconds: 0.0, kind: SeatInputEventKind::Text { text: "hi".to_string() } };
        assert!(is_valid_seat_input_event(&text));
        let motion = SeatInputEvent { seat: s, time_milliseconds: 0.0, kind: SeatInputEventKind::MouseMotion { position: Vec2 { x: 1.0, y: 2.0 }, delta: Vec2 { x: 0.5, y: 0.5 } } };
        assert!(matches!(motion.kind, SeatInputEventKind::MouseMotion { .. }));
    }

    #[test]
    fn seat_input_focus_variants() {
        assert_eq!(SeatInputFocus::Game, SeatInputFocus::Game);
        let menu = SeatInputFocus::Menu { menu: "menu:ns:m".to_string(), control: None };
        assert!(matches!(menu, SeatInputFocus::Menu { .. }));
        let chat = SeatInputFocus::Chat { team: true, text: "hi".to_string() };
        assert!(matches!(chat, SeatInputFocus::Chat { team: true, .. }));
    }

    #[test]
    fn seat_ui_state_helpers() {
        let s = seat();
        let state = SeatUiState { seat: s.clone(), focus: SeatInputFocus::Game, cursor: Vec2 { x: 0.0, y: 0.0 }, bindings: vec![], notifications: vec![], center_print: None, show_scores: false };
        assert!(!state.is_menu_focus());
        assert!(!state.is_chat_focus());
        let menu = SeatUiState { seat: s.clone(), focus: SeatInputFocus::Menu { menu: "menu:a:b".to_string(), control: Some("ui:a:b".to_string()) }, cursor: Vec2 { x: 0.0, y: 0.0 }, bindings: vec![], notifications: vec![], center_print: None, show_scores: false };
        assert!(menu.is_menu_focus());
    }

    #[test]
    fn ui_notification_and_center_print() {
        let n = UiNotification { sequence: 1, text: "hi".to_string(), chat: false, starts: SourceTime::Milliseconds(0.0), duration: SourceTime::Milliseconds(1000.0) };
        assert_eq!(n.text, "hi");
        let c = CenterPrintState { text: "big".to_string(), starts: SourceTime::Milliseconds(0.0), duration: SourceTime::Milliseconds(2000.0), instant: false, character_milliseconds: Some(5.0) };
        assert_eq!(c.instant, false);
    }

    #[test]
    fn ui_draw_command_variants() {
        let rect = Rect { x: 0.0, y: 0.0, width: 100.0, height: 100.0 };
        let fill = UiDrawCommand::Fill { rect: rect.clone(), color: Vec4 { x: 1.0, y: 0.0, z: 0.0, w: 1.0 } };
        assert!(matches!(fill, UiDrawCommand::Fill { .. }));
        let clip = UiDrawCommand::Clip { rect: Some(rect.clone()) };
        assert!(rect.contains(Vec2 { x: 50.0, y: 50.0 }));
    }

    #[test]
    fn weapon_hud_status() {
        let status = WeaponHudStatus {
            source: crate::content::ProviderReference { provider: "prov".to_string(), content: "q1:classic:id1:1".to_string() },
            item: crate::gameplay::ItemId::from("q1:weapon"),
            label: "Shotgun".to_string(),
            ammo: WeaponAmmoStatus::Finite { item: "q1:ammo".to_string(), count: 5, has_ammo_to_start: true, low: false },
        };
        assert_eq!(status.label, "Shotgun");
        assert!(matches!(status.ammo, WeaponAmmoStatus::Finite { count: 5, .. }));
    }
}

// ---------------------------------------------------------------------------
// Menus, controls, and Q3 client exports from `src/contracts/ui.ts`.

/// `UiControl` data half in `src/contracts/ui.ts` ("Original owner
/// draws and feeders retain callable behavior alongside native
/// controls."). The callable fields are dispatcher behavior on
/// [`SeatUiController`].
#[derive(Clone, Debug, PartialEq)]
pub struct UiControl {
    pub id: String,
    pub label: String,
    pub rect: Rect,
    pub enabled: bool,
    pub visible: bool,
    pub kind: UiControlKind,
}

/// `UiControl` kind payload in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum UiControlKind {
    Button,
    Toggle { checked: bool },
    Slider {
        minimum: f64,
        maximum: f64,
        step: f64,
        value: f64,
        value_label: Option<String>,
    },
    TextEntry {
        masked: Option<bool>,
        text: String,
        maximum_length: i32,
    },
    Choice {
        choices: Vec<UiChoice>,
        selected: Option<String>,
    },
    List {
        row_height: Option<f64>,
        column_widths: Vec<f64>,
        rows: Vec<UiListRow>,
        selected: Option<String>,
    },
    OwnerDraw {
        owner: ProviderId,
        source_id: i64,
    },
}

impl UiControl {
    pub fn is_selectable(&self) -> bool {
        self.enabled && self.visible
    }

    pub fn kind_name(&self) -> &'static str {
        match &self.kind {
            UiControlKind::Button => "button",
            UiControlKind::Toggle { .. } => "toggle",
            UiControlKind::Slider { .. } => "slider",
            UiControlKind::TextEntry { .. } => "text-entry",
            UiControlKind::Choice { .. } => "choice",
            UiControlKind::List { .. } => "list",
            UiControlKind::OwnerDraw { .. } => "owner-draw",
        }
    }
}

/// `UiMenu.scroll` in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct UiMenuScroll {
    pub rect: Rect,
    pub content_height: f64,
    pub controls: Vec<String>,
}

/// `UiMenu` data half in `src/contracts/ui.ts` (`open`/`close` are
/// dispatcher behavior, see [`SeatUiController`]).
#[derive(Clone, Debug, PartialEq)]
pub struct UiMenu {
    pub id: String,
    pub title: String,
    pub full_screen: bool,
    pub controls: Vec<UiControl>,
    pub scroll: Option<UiMenuScroll>,
}

impl UiMenu {
    pub fn visible_controls(&self) -> Vec<&UiControl> {
        self.controls.iter().filter(|control| control.visible).collect()
    }
}

/// `LegacyUiScript` in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyUiScript {
    pub module: ProviderId,
    pub source: String,
}

/// `SeatUiController` in `src/contracts/ui.ts` (host-bound UI
/// controller).
pub trait SeatUiController {
    fn seat(&self) -> &SeatId;
    fn state(&self) -> SeatUiState;
    fn input(&mut self, event: &SeatInputEvent) -> bool;
    fn open_menu(&mut self, menu: &str);
    fn close_menu(&mut self);
    fn execute_script(&mut self, script: &LegacyUiScript);
    fn draw(&self, context: &UiDrawContext) -> Vec<UiDrawCommand>;
}

/// `HudFrame` in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct HudFrame {
    pub binding: SeatPresentationBinding,
    pub time: crate::time::SourceTime,
    pub snapshot: crate::protocol::NetworkSnapshot,
    pub ui: SeatUiState,
}

/// `StereoView` in `src/contracts/ui.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StereoView {
    Center,
    Left,
    Right,
}

impl StereoView {
    pub fn name(self) -> &'static str {
        match self {
            StereoView::Center => "center",
            StereoView::Left => "left",
            StereoView::Right => "right",
        }
    }

    pub fn from_name(name: &str) -> Option<StereoView> {
        match name {
            "center" => Some(StereoView::Center),
            "left" => Some(StereoView::Left),
            "right" => Some(StereoView::Right),
            _ => None,
        }
    }
}

/// `Q3CgameEventHandling` in `src/contracts/ui.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3CgameEventHandling {
    None,
    TeamMenu,
    Scoreboard,
    EditHud,
}

impl Q3CgameEventHandling {
    pub fn name(self) -> &'static str {
        match self {
            Q3CgameEventHandling::None => "none",
            Q3CgameEventHandling::TeamMenu => "team-menu",
            Q3CgameEventHandling::Scoreboard => "scoreboard",
            Q3CgameEventHandling::EditHud => "edit-hud",
        }
    }

    pub fn from_name(name: &str) -> Option<Q3CgameEventHandling> {
        match name {
            "none" => Some(Q3CgameEventHandling::None),
            "team-menu" => Some(Q3CgameEventHandling::TeamMenu),
            "scoreboard" => Some(Q3CgameEventHandling::Scoreboard),
            "edit-hud" => Some(Q3CgameEventHandling::EditHud),
            _ => None,
        }
    }
}

/// `Q3CgameExports` in `src/contracts/ui.ts` (host-bound Q3 cgame).
pub trait Q3CgameExports {
    fn seat(&self) -> &SeatId;
    fn init(&mut self, server_message_number: i32, server_command_sequence: i32, client_number: i32);
    fn shutdown(&mut self);
    fn console_command(&mut self, arguments: &[String]) -> bool;
    fn draw_active_frame(&mut self, server_time_milliseconds: i32, stereo_view: StereoView, demo_playback: bool);
    fn crosshair_player(&self) -> Option<i32>;
    fn last_attacker(&self) -> Option<i32>;
    fn key_event(&mut self, key: i32, down: bool);
    fn mouse_event(&mut self, dx: f64, dy: f64);
    fn event_handling(&mut self, mode: Q3CgameEventHandling);
}

/// `Q3MenuCommand` in `src/contracts/ui.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3MenuCommand {
    None,
    Main,
    Ingame,
    NeedCd,
    BadCdKey,
    Team,
    Postgame,
}

impl Q3MenuCommand {
    pub fn name(self) -> &'static str {
        match self {
            Q3MenuCommand::None => "none",
            Q3MenuCommand::Main => "main",
            Q3MenuCommand::Ingame => "ingame",
            Q3MenuCommand::NeedCd => "need-cd",
            Q3MenuCommand::BadCdKey => "bad-cd-key",
            Q3MenuCommand::Team => "team",
            Q3MenuCommand::Postgame => "postgame",
        }
    }

    pub fn from_name(name: &str) -> Option<Q3MenuCommand> {
        match name {
            "none" => Some(Q3MenuCommand::None),
            "main" => Some(Q3MenuCommand::Main),
            "ingame" => Some(Q3MenuCommand::Ingame),
            "need-cd" => Some(Q3MenuCommand::NeedCd),
            "bad-cd-key" => Some(Q3MenuCommand::BadCdKey),
            "team" => Some(Q3MenuCommand::Team),
            "postgame" => Some(Q3MenuCommand::Postgame),
            _ => None,
        }
    }
}

/// `Q3UiExports` in `src/contracts/ui.ts` (host-bound Q3 UI).
pub trait Q3UiExports {
    fn seat(&self) -> &SeatId;
    fn init(&mut self, connecting: bool);
    fn shutdown(&mut self);
    fn key_event(&mut self, key: i32, down: bool);
    fn mouse_event(&mut self, dx: f64, dy: f64);
    fn refresh(&mut self, real_time_milliseconds: i32);
    fn is_fullscreen(&self) -> bool;
    fn set_active_menu(&mut self, menu: Q3MenuCommand);
    fn console_command(&mut self, real_time_milliseconds: i32, arguments: &[String]) -> bool;
    fn draw_connect_screen(&mut self, overlay: bool);
    fn has_unique_cd_key(&self) -> bool;
}

/// `ArsenalAmmoWarning` in `src/contracts/ui.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArsenalAmmoWarning {
    NoneWarning,
    Low,
    Empty,
}

impl ArsenalAmmoWarning {
    pub fn name(self) -> &'static str {
        match self {
            ArsenalAmmoWarning::NoneWarning => "none",
            ArsenalAmmoWarning::Low => "low",
            ArsenalAmmoWarning::Empty => "empty",
        }
    }

    pub fn from_name(name: &str) -> Option<ArsenalAmmoWarning> {
        match name {
            "none" => Some(ArsenalAmmoWarning::NoneWarning),
            "low" => Some(ArsenalAmmoWarning::Low),
            "empty" => Some(ArsenalAmmoWarning::Empty),
            _ => None,
        }
    }
}

#[cfg(test)]
mod menu_tests {
    use super::*;

    #[test]
    fn control_kinds() {
        let control = UiControl {
            id: "ui:a:b".to_string(),
            label: "Back".to_string(),
            rect: Rect { x: 0.0, y: 0.0, width: 10.0, height: 10.0 },
            enabled: true,
            visible: true,
            kind: UiControlKind::Button,
        };
        assert_eq!(control.kind_name(), "button");
        assert!(control.is_selectable());
        let hidden = UiControl { visible: false, ..control.clone() };
        assert!(!hidden.is_selectable());
    }

    #[test]
    fn menu_visible_controls() {
        let menu = UiMenu {
            id: "menu:a:b".to_string(),
            title: "Main".to_string(),
            full_screen: true,
            controls: vec![],
            scroll: Some(UiMenuScroll {
                rect: Rect { x: 0.0, y: 0.0, width: 100.0, height: 100.0 },
                content_height: 200.0,
                controls: vec!["ui:a:b".to_string()],
            }),
        };
        assert!(menu.visible_controls().is_empty());
        assert_eq!(menu.title, "Main");
    }

    #[test]
    fn q3_names_roundtrip() {
        for name in ["center", "left", "right"] {
            assert_eq!(StereoView::from_name(name).unwrap().name(), name);
        }
        for name in ["none", "team-menu", "scoreboard", "edit-hud"] {
            assert_eq!(Q3CgameEventHandling::from_name(name).unwrap().name(), name);
        }
        for name in ["none", "main", "ingame", "need-cd", "bad-cd-key", "team", "postgame"] {
            assert_eq!(Q3MenuCommand::from_name(name).unwrap().name(), name);
        }
        for name in ["none", "low", "empty"] {
            assert_eq!(ArsenalAmmoWarning::from_name(name).unwrap().name(), name);
        }
        assert_eq!(StereoView::from_name("bad"), None);
        assert_eq!(Q3MenuCommand::from_name("bad"), None);
    }

    #[test]
    fn legacy_script_shape() {
        let script = LegacyUiScript { module: "prov".to_string(), source: "{ }".to_string() };
        assert_eq!(script.source, "{ }");
    }
}
