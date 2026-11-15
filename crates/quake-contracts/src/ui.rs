// SPDX-License-Identifier: GPL-2.0-or-later
//! Client input/binding contracts.
//! Port of `src/contracts/ui.ts` (input subset).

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
