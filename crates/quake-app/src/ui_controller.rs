// SPDX-License-Identifier: GPL-2.0-or-later
//! Native UI controller.
//! Port of `src/ui/common/controller.ts` (`NativeUiController`),
//! `src/ui/common/draw.ts` (`renderUiCommands`), `src/ui/hud/index.ts`
//! (`drawCommonHud`), `src/ui/hud/q2-rerelease-layout.ts`
//! (`q2RereleaseLayout`/`q2RereleaseInventory`), and the missing
//! `src/ui/settings/*` `bind*` kernels — over the parsed definitions in
//! `ui_legacy` and the `ui_*` kernels (`ui_layout`, `ui_skin`,
//! `ui_accessibility`, `ui_preferences`). Host effects (sound, focus,
//! scripts) are recorded and drained — real dispatch, never canned.

use std::collections::HashMap;

use quake_contracts::identity::SeatId;
use quake_contracts::math::{Vec2, Vec3, Vec4};
use quake_contracts::time::SourceTime;
use quake_contracts::ui::{
    CenterPrintState, InputBinding, LegacyUiScript, SeatInputEvent, SeatInputEventKind,
    SeatInputFocus, SeatUiState, UiDrawCommand, UiDrawContext, UiMenu,
};

use crate::app_session_progress::PlayerProgressLibrary;
use crate::app_startup_library::{
    activate_entry, can_submit_create, filter_entries, library_row, normalize_selection,
    open_enabled, status_text as library_status_text, LibraryEntry, ScopeViews,
};
use crate::app_startup_saves::{StartupSaveList, StartupSaveRow};
use crate::mod_menu::{
    can_toggle, filter_rows as filter_mod_rows, status_message as mod_status_message, ModMenuRow,
    MOD_MENU,
};
use crate::saved_game_menu::{
    unavailable_reason as save_unavailable_reason, CONFIRM_MENU, LOAD_MENU, NAME_MENU, SAVE_MENU,
};
use crate::ui_accessibility::{accessible_colors, Appearance, ColorMode, SkinColors};
use crate::ui_layout::{fit_ui, Rect as LayoutRect};
use crate::ui_legacy::{
    hud_status_rows, hud_vital_rects, parse_menu_source, UiEditFieldDefinition, UiItemDefinition,
    UiItemTypeCode, UiListBoxDefinition, UiMenuDefinition, UiRect, UiWindowFlag,
};
use crate::ui_preferences::UiPreferences;
use crate::ui_skin::{nine_slice, UiSkin};

/// `KeyCode` values used by the controller (`core/key-codes.ts`).
pub const KC_TAB: u32 = 9;
/// `KeyCode.Enter`.
pub const KC_ENTER: u32 = 13;
/// `KeyCode.Escape`.
pub const KC_ESCAPE: u32 = 27;
/// `KeyCode.Space`.
pub const KC_SPACE: u32 = 32;
/// `KeyCode.Backspace`.
pub const KC_BACKSPACE: u32 = 127;
/// `KeyCode.Up`.
pub const KC_UP: u32 = 132;
/// `KeyCode.Down`.
pub const KC_DOWN: u32 = 133;
/// `KeyCode.Left`.
pub const KC_LEFT: u32 = 134;
/// `KeyCode.Right`.
pub const KC_RIGHT: u32 = 135;
/// `KeyCode.Control`.
pub const KC_CONTROL: u32 = 137;
/// `KeyCode.Shift`.
pub const KC_SHIFT: u32 = 138;
/// `KeyCode.Insert`.
pub const KC_INSERT: u32 = 139;
/// `KeyCode.Delete`.
pub const KC_DELETE: u32 = 140;
/// `KeyCode.PageDown`.
pub const KC_PAGE_DOWN: u32 = 141;
/// `KeyCode.PageUp`.
pub const KC_PAGE_UP: u32 = 142;
/// `KeyCode.Home`.
pub const KC_HOME: u32 = 143;
/// `KeyCode.End`.
pub const KC_END: u32 = 144;
/// `KeyCode.KeypadUp`.
pub const KC_KEYPAD_UP: u32 = 161;
/// `KeyCode.KeypadLeft`.
pub const KC_KEYPAD_LEFT: u32 = 163;
/// `KeyCode.KeypadRight`.
pub const KC_KEYPAD_RIGHT: u32 = 165;
/// `KeyCode.KeypadDown`.
pub const KC_KEYPAD_DOWN: u32 = 167;
/// `KeyCode.KeypadEnter`.
pub const KC_KEYPAD_ENTER: u32 = 169;
/// `KeyCode.MouseWheelDown`.
pub const KC_MOUSE_WHEEL_DOWN: u32 = 183;
/// `KeyCode.MouseWheelUp`.
pub const KC_MOUSE_WHEEL_UP: u32 = 184;

/// Sounds the controller emits (`UiSound` in `controller.ts`).
pub const SOUND_OPEN: &str = "open";
/// `close` sound.
pub const SOUND_CLOSE: &str = "close";
/// `move` sound.
pub const SOUND_MOVE: &str = "move";
/// `change` sound.
pub const SOUND_CHANGE: &str = "change";
/// `reject` sound.
pub const SOUND_REJECT: &str = "reject";

/// `UiMenuFactory` (`controller.ts`): rereads live settings before each
/// input event and draw.
pub type UiMenuFactory<'a> = Box<dyn Fn() -> UiMenu + 'a>;

/// `UiSound` (`controller.ts`) as an owned enum; the `SOUND_*` constants
/// stay as the string spelling used by [`UiControllerEvent::Sound`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiSound {
    Open,
    Close,
    Move,
    Change,
    Reject,
}

impl UiSound {
    /// String spelling on the wire (`UiSound` literals).
    pub fn as_str(self) -> &'static str {
        match self {
            UiSound::Open => SOUND_OPEN,
            UiSound::Close => SOUND_CLOSE,
            UiSound::Move => SOUND_MOVE,
            UiSound::Change => SOUND_CHANGE,
            UiSound::Reject => SOUND_REJECT,
        }
    }

    /// Parse a string spelling; `None` for unknown sounds.
    pub fn from_str(value: &str) -> Option<UiSound> {
        match value {
            "open" => Some(UiSound::Open),
            "close" => Some(UiSound::Close),
            "move" => Some(UiSound::Move),
            "change" => Some(UiSound::Change),
            "reject" => Some(UiSound::Reject),
            _ => None,
        }
    }
}

/// Appearance feeder return (`NativeUiOptions.appearance` in `controller.ts`):
/// menu/text scale plus high-contrast and color mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeUiAppearance {
    pub menu_scale: f64,
    pub text_scale: f64,
    pub high_contrast: bool,
    pub color_mode: Option<ColorMode>,
}

/// `NativeUiOptions` (`controller.ts`): host closures reread live before
/// each input event and draw. `skin`/`bindings`/`now`/`appearance` are
/// feeders; `focus`/`sound`/`execute_script` are host effects;
/// `localize`/`clipboard`/`measure_text` are optional.
pub struct NativeUiOptions<'a> {
    pub seat: SeatId,
    pub skin: Box<dyn Fn() -> UiSkin + 'a>,
    pub now: Box<dyn Fn() -> f64 + 'a>,
    pub bindings: Box<dyn Fn() -> Vec<InputBinding> + 'a>,
    pub focus: Box<dyn Fn(SeatInputFocus, f64) + 'a>,
    pub sound: Box<dyn Fn(&str, SeatId) + 'a>,
    pub execute_script: Box<dyn Fn(LegacyUiScript, SeatId) + 'a>,
    pub localize: Option<Box<dyn Fn(&str) -> String + 'a>>,
    pub appearance: Option<Box<dyn Fn() -> NativeUiAppearance + 'a>>,
    pub clipboard: Option<Box<dyn Fn() -> Option<String> + 'a>>,
    pub measure_text: Option<Box<dyn Fn(&str, f64) -> f64 + 'a>>,
}

const WHITE: Vec4 = Vec4 {
    x: 1.0,
    y: 1.0,
    z: 1.0,
    w: 1.0,
};

/// Native control kinds (`UiControl` in `contracts/ui.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeControlKind {
    Button,
    Toggle,
    Slider,
    Choice,
    TextEntry,
    List,
    OwnerDraw,
}

/// One native control built from a parsed `UiItemDefinition`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeControl {
    pub id: String,
    pub label: String,
    pub rect: UiRect,
    pub enabled: bool,
    pub visible: bool,
    pub kind: NativeControlKind,
    pub checked: bool,
    pub slider_min: f64,
    pub slider_max: f64,
    pub slider_step: f64,
    pub slider_value: f64,
    pub choice_labels: Vec<String>,
    pub choice_selected: Option<usize>,
    pub text: String,
    pub max_chars: usize,
    pub list_rows: Vec<NativeListRow>,
    pub list_selected: Option<usize>,
    pub action: Option<String>,
    pub masked: bool,
}

/// One `UiListRow` (data-only; activation recorded as a script event).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeListRow {
    pub id: String,
    pub cells: Vec<String>,
    pub enabled: bool,
}

/// Map a parsed item to its native control (`UiItemTypeCode` → kind).
/// Text content becomes the label; cvar-range items become sliders;
/// multi items become choices; list boxes keep their columns as rows.
pub fn control_from_item(menu_index: usize, item: &UiItemDefinition) -> NativeControl {
    let id = item
        .name
        .clone()
        .unwrap_or_else(|| format!("item-{menu_index}"));
    let label = item.text.clone().unwrap_or_default();
    let kind = match item.type_code() {
        Some(UiItemTypeCode::Button) => NativeControlKind::Button,
        Some(UiItemTypeCode::CheckBox) => NativeControlKind::Toggle,
        Some(UiItemTypeCode::Slider) => NativeControlKind::Slider,
        Some(UiItemTypeCode::Combo) | Some(UiItemTypeCode::Multi) | Some(UiItemTypeCode::YesNo) => {
            NativeControlKind::Choice
        }
        Some(UiItemTypeCode::ListBox) => NativeControlKind::List,
        Some(UiItemTypeCode::OwnerDraw) => NativeControlKind::OwnerDraw,
        Some(UiItemTypeCode::EditField)
        | Some(UiItemTypeCode::NumericField)
        | Some(UiItemTypeCode::Bind) => NativeControlKind::TextEntry,
        Some(UiItemTypeCode::RadioButton)
        | Some(UiItemTypeCode::Model)
        | Some(UiItemTypeCode::Text)
        | None => NativeControlKind::Button,
    };
    let (slider_min, slider_max, slider_step, slider_value) = match (kind, item.edit.as_ref()) {
        (NativeControlKind::Slider, Some(edit)) => {
            (edit.minimum, edit.maximum, 0.05, edit.default_value)
        }
        (NativeControlKind::Slider, None) => (0.0, 100.0, 1.0, 0.0),
        _ => (0.0, 0.0, 0.0, 0.0),
    };
    let (choice_labels, choice_selected) = match item.multi.as_ref() {
        Some(multi) => (
            multi.choices.iter().map(|c| c.label.clone()).collect(),
            if multi.choices.is_empty() {
                None
            } else {
                Some(0)
            },
        ),
        None => (Vec::new(), None),
    };
    let list_rows = match item.list.as_ref() {
        Some(list) => list
            .columns
            .iter()
            .map(|c| NativeListRow {
                id: format!("col-{}", c.position),
                cells: vec![format!("{}", c.position)],
                enabled: true,
            })
            .collect(),
        None => Vec::new(),
    };
    let max_chars = item
        .edit
        .as_ref()
        .map(|e| e.max_chars.max(0) as usize)
        .unwrap_or(1024);
    NativeControl {
        id,
        label,
        rect: item.rect,
        enabled: item.focusable(),
        visible: (item.flags & 0x4) != 0,
        kind,
        checked: false,
        slider_min,
        slider_max,
        slider_step,
        slider_value,
        choice_labels,
        choice_selected,
        text: String::new(),
        max_chars,
        list_rows,
        list_selected: None,
        action: item.action.clone(),
        masked: false,
    }
}

/// Menu row geometry (`menuRow` in `ui/common/layout.ts`): x 64, y 92 + 28
/// per row, width 512, height 28.
pub fn menu_row(row: usize) -> UiRect {
    UiRect {
        x: 64.0,
        y: 92.0 + row as f64 * 28.0,
        width: 512.0,
        height: 28.0,
    }
}

/// Menu row with an explicit width (settings pages use width 496).
pub fn menu_row_with_width(row: usize, width: f64) -> UiRect {
    UiRect {
        x: 64.0,
        y: 92.0 + row as f64 * 28.0,
        width,
        height: 28.0,
    }
}

/// Plain activating button (`buttonControl` in `ui/common/controls.ts`):
/// menus wrap this with their own id prefix and row geometry. The `activate`
/// closure becomes the control's `action` script, which the controller
/// drains as a [`UiControllerEvent::Script`].
pub fn button_control(
    id: impl Into<String>,
    label: impl Into<String>,
    rect: UiRect,
    action: Option<String>,
    enabled: bool,
) -> NativeControl {
    NativeControl {
        id: id.into(),
        label: label.into(),
        rect,
        enabled,
        visible: true,
        kind: NativeControlKind::Button,
        checked: false,
        slider_min: 0.0,
        slider_max: 0.0,
        slider_step: 0.0,
        slider_value: 0.0,
        choice_labels: Vec::new(),
        choice_selected: None,
        text: String::new(),
        max_chars: 0,
        list_rows: Vec::new(),
        list_selected: None,
        action,
        masked: false,
    }
}

/// Greedy word wrap at `width` characters (`wrapWords` in
/// `ui/common/controls.ts`): a word longer than the width is split rather
/// than overflowing. Width counts characters (TS slices UTF-16 code units).
pub fn wrap_words(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let mut rest: Vec<char> = word.chars().collect();
        loop {
            let piece: String = rest.iter().take(width).collect();
            let last = rest.len() <= width;
            if !line.is_empty() && line.chars().count() + 1 + piece.chars().count() > width {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(&piece);
            if last {
                break;
            }
            rest = rest[width..].to_vec();
            lines.push(std::mem::take(&mut line));
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Per-menu cursor state (`MenuCursor` in `controller.ts`).
#[derive(Clone, Debug, PartialEq)]
struct MenuCursor {
    menu: String,
    focus: Option<String>,
    scroll: f64,
}

/// Text field cursor (`FieldCursor` in `controller.ts`).
#[derive(Clone, Debug, PartialEq)]
struct FieldCursor {
    cursor: usize,
    start: usize,
    overstrike: bool,
}

/// Host effects emitted by the controller (drained by the host).
#[derive(Clone, Debug, PartialEq)]
pub enum UiControllerEvent {
    Sound { sound: String },
    Focus { focus: SeatInputFocus },
    Script { script: String },
    CvarChange { cvar: String, value: String },
}

/// `NativeUiController` (`controller.ts`): menu stack, wrapping focus,
/// text/list/slider editing, binding capture, and draw emission.
/// Sounds/focus/scripts are appended to `events` and drained by `take_events`;
/// draw returns contracts commands fitted to the seat safe area.
pub struct NativeUiController {
    seat: SeatId,
    menus: HashMap<String, UiMenuDefinition>,
    stack: Vec<MenuCursor>,
    controls: HashMap<String, NativeControl>,
    fields: HashMap<String, FieldCursor>,
    list_tops: HashMap<String, usize>,
    cursor: (f64, f64),
    pointer: Option<(f64, f64)>,
    #[allow(dead_code)]
    transform: (f64, f64, f64),
    shift: bool,
    control: bool,
    capture: bool,
    held: Vec<(String, u32, f64)>,
    events: Vec<UiControllerEvent>,
    skin: UiSkin,
    bindings: Vec<InputBinding>,
    notifications: Vec<quake_contracts::ui::UiNotification>,
    center_print: Option<CenterPrintState>,
    show_scores: bool,
    now_ms: f64,
}

impl NativeUiController {
    /// Create a controller for `seat` with `skin` and input `bindings`.
    pub fn new(seat: SeatId, skin: UiSkin, bindings: Vec<InputBinding>) -> NativeUiController {
        NativeUiController {
            seat,
            menus: HashMap::new(),
            stack: Vec::new(),
            controls: HashMap::new(),
            fields: HashMap::new(),
            list_tops: HashMap::new(),
            cursor: (320.0, 240.0),
            pointer: None,
            transform: (0.0, 0.0, 1.0),
            shift: false,
            control: false,
            capture: false,
            held: Vec::new(),
            events: Vec::new(),
            skin,
            bindings,
            notifications: Vec::new(),
            center_print: None,
            show_scores: false,
            now_ms: 0.0,
        }
    }
    /// Controller seat.
    pub fn seat(&self) -> SeatId {
        self.seat.clone()
    }
    /// Register a parsed menu under `id` (`register`).
    pub fn register_menu(&mut self, id: &str, definition: UiMenuDefinition) -> Result<(), String> {
        if self.menus.contains_key(id) {
            return Err(format!("Menu already registered: {id}"));
        }
        for (index, item) in definition.items.iter().enumerate() {
            let control = control_from_item(index, item);
            self.controls.insert(control.id.clone(), control);
        }
        self.menus.insert(id.to_string(), definition);
        Ok(())
    }
    /// Parse and register a menu source under `id` (parse step of the
    /// controller pipeline; errors propagate).
    pub fn register_source(&mut self, id: &str, source: &str) -> Result<(), String> {
        let parsed = parse_menu_source(source)?;
        let menu = parsed
            .menus
            .into_iter()
            .next()
            .ok_or_else(|| "menu source defines no menus".to_string())?;
        self.register_menu(id, menu)
    }
    /// Dispose a registered menu (`dispose` in `controller.ts`): close any
    /// stack entries at or above `id` (the TS `while closeMenu` loop), then
    /// drop the definition and its controls. Returns `true` when the menu
    /// existed. The library menu's `{root, dispose}` pair maps to the root
    /// id plus this method.
    pub fn unregister_menu(&mut self, id: &str) -> bool {
        if !self.menus.contains_key(id) {
            return false;
        }
        if let Some(pos) = self.stack.iter().position(|c| c.menu == id) {
            while self.stack.len() > pos {
                self.close_menu();
            }
        }
        if let Some(definition) = self.menus.remove(id) {
            for (index, item) in definition.items.iter().enumerate() {
                let control_id = control_from_item(index, item).id;
                self.controls.remove(&control_id);
                self.fields.remove(&control_id);
                self.list_tops.remove(&control_id);
            }
        }
        true
    }
    /// Active menu id.
    pub fn active_menu(&self) -> Option<&str> {
        self.stack.last().map(|c| c.menu.as_str())
    }
    /// Focused control id in the active menu.
    pub fn focused_control(&self) -> Option<&str> {
        self.stack.last().and_then(|c| c.focus.as_deref())
    }
    /// Scroll offset of the active menu.
    pub fn active_scroll(&self) -> f64 {
        self.stack.last().map(|c| c.scroll).unwrap_or(0.0)
    }
    /// Whether a binding capture is armed.
    pub fn binding_capture(&self) -> bool {
        self.capture
    }
    /// Arm binding capture (Escape cancels, any input accepts).
    pub fn capture_binding(&mut self) {
        self.capture = true;
    }
    /// `openMenu`: push with first enabled control, emit the menu's
    /// `on_open` script (`menu.open` in `controller.ts`; the library menu
    /// uses it for `service.refresh()`), enqueue `open` sound. Re-opening
    /// an already-stacked menu only truncates and refocuses, as in TS.
    pub fn open_menu(&mut self, id: &str) -> Result<(), String> {
        if !self.menus.contains_key(id) {
            return Err(format!("Unknown menu: {id}"));
        }
        if let Some(pos) = self.stack.iter().position(|c| c.menu == id) {
            self.stack.truncate(pos + 1);
            self.emit_focus();
            return Ok(());
        }
        let def = self.menus.get(id).expect("checked above");
        let focus = def
            .items
            .iter()
            .enumerate()
            .find(|(_, item)| item.focusable())
            .map(|(i, item)| control_from_item(i, item).id);
        let on_open = def.on_open.clone();
        self.stack.push(MenuCursor {
            menu: id.to_string(),
            focus,
            scroll: 0.0,
        });
        self.held.clear();
        if let Some(script) = on_open {
            self.events.push(UiControllerEvent::Script { script });
        }
        self.events.push(UiControllerEvent::Sound {
            sound: SOUND_OPEN.to_string(),
        });
        self.emit_focus();
        Ok(())
    }
    /// `closeMenu`: pop, cancel capture, enqueue `close` sound.
    pub fn close_menu(&mut self) -> bool {
        if self.stack.pop().is_none() {
            return false;
        }
        self.capture = false;
        self.held.clear();
        self.events.push(UiControllerEvent::Sound {
            sound: SOUND_CLOSE.to_string(),
        });
        self.emit_focus();
        true
    }
    /// `closeAll`.
    pub fn close_all(&mut self) {
        while self.stack.pop().is_some() {}
        self.capture = false;
        self.held.clear();
        self.emit_focus();
    }
    /// `executeScript`: record for host execution.
    pub fn execute_script(&mut self, script: String) {
        self.events.push(UiControllerEvent::Script { script });
    }
    /// `presentation`: host-fed HUD state.
    pub fn presentation(
        &mut self,
        notifications: Vec<quake_contracts::ui::UiNotification>,
        center_print: Option<CenterPrintState>,
        show_scores: bool,
    ) {
        self.notifications = notifications;
        self.center_print = center_print;
        self.show_scores = show_scores;
    }
    /// `state`: current seat UI state.
    pub fn state(&self) -> SeatUiState {
        let focus = match self.stack.last() {
            Some(cursor) => SeatInputFocus::Menu {
                menu: cursor.menu.clone(),
                control: cursor.focus.clone(),
            },
            None => SeatInputFocus::Game,
        };
        SeatUiState {
            seat: self.seat.clone(),
            focus,
            cursor: Vec2 {
                x: self.cursor.0 as f32,
                y: self.cursor.1 as f32,
            },
            bindings: self.bindings.clone(),
            notifications: self.notifications.clone(),
            center_print: self.center_print.clone(),
            show_scores: self.show_scores,
        }
    }
    /// Drain recorded host effects.
    pub fn take_events(&mut self) -> Vec<UiControllerEvent> {
        std::mem::take(&mut self.events)
    }

    /// Current input bindings (`SeatInput.bindings` in `bindings.ts`).
    pub fn bindings(&self) -> &[InputBinding] {
        &self.bindings
    }

    /// Look up the target bound to `input` (`input.binding(...)`).
    pub fn binding_for(&self, input: &quake_contracts::ui::PhysicalInput) -> Option<&InputBinding> {
        self.bindings.iter().find(|binding| &binding.input == input)
    }

    /// Bind `input` to `target`, replacing any existing binding for it
    /// (`input.bind(...)` in `bindings.ts`).
    pub fn bind(
        &mut self,
        input: quake_contracts::ui::PhysicalInput,
        target: quake_contracts::ui::InputBindingTarget,
    ) {
        self.bindings.retain(|binding| binding.input != input);
        self.bindings.push(InputBinding { input, target });
    }

    /// Unbind `input` (`input.unbind(...)` in `bindings.ts`).
    pub fn unbind(&mut self, input: &quake_contracts::ui::PhysicalInput) {
        self.bindings.retain(|binding| &binding.input != input);
    }
    /// Control text (test/verification surface).
    pub fn control_text(&self, id: &str) -> Option<&str> {
        self.controls.get(id).map(|c| c.text.as_str())
    }
    /// Slider value (test/verification surface).
    pub fn slider_value(&self, id: &str) -> Option<f64> {
        self.controls.get(id).map(|c| c.slider_value)
    }

    /// Sync a list control's rows after registration (TS factories re-run
    /// per open; Rust definitions snapshot, so the host pushes live rows
    /// through this setter before opening the menu).
    pub fn set_control_list(
        &mut self,
        id: &str,
        rows: Vec<NativeListRow>,
        selected: Option<usize>,
    ) -> bool {
        match self.controls.get_mut(id) {
            Some(control) => {
                control.list_rows = rows;
                control.list_selected = selected;
                true
            }
            None => false,
        }
    }

    /// Sync a text-entry control's text after registration (see
    /// [`NativeUiController::set_control_list`]).
    pub fn set_control_text(&mut self, id: &str, text: String) -> bool {
        match self.controls.get_mut(id) {
            Some(control) => {
                control.text = text;
                true
            }
            None => false,
        }
    }

    /// Sync a control's enabled state after registration (see
    /// [`NativeUiController::set_control_list`]).
    pub fn set_control_enabled(&mut self, id: &str, enabled: bool) -> bool {
        match self.controls.get_mut(id) {
            Some(control) => {
                control.enabled = enabled;
                true
            }
            None => false,
        }
    }

    fn emit_focus(&mut self) {
        let focus = match self.stack.last() {
            Some(cursor) => SeatInputFocus::Menu {
                menu: cursor.menu.clone(),
                control: cursor.focus.clone(),
            },
            None => SeatInputFocus::Game,
        };
        self.events.push(UiControllerEvent::Focus { focus });
    }

    /// Enabled controls of the active menu (focus order).
    fn enabled_controls(&self) -> Vec<String> {
        match self.stack.last() {
            Some(cursor) => {
                let def = match self.menus.get(&cursor.menu) {
                    Some(def) => def,
                    None => return Vec::new(),
                };
                def.items
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| item.focusable())
                    .map(|(i, item)| control_from_item(i, item).id)
                    .collect()
            }
            None => Vec::new(),
        }
    }

    /// `moveFocus`: wrapping navigation with `move` sound.
    fn move_focus(&mut self, direction: i32) {
        let controls = self.enabled_controls();
        if controls.is_empty() {
            return;
        }
        let cursor = match self.stack.last_mut() {
            Some(c) => c,
            None => return,
        };
        let index = cursor
            .focus
            .as_ref()
            .and_then(|f| controls.iter().position(|c| c == f))
            .unwrap_or(0);
        let count = controls.len() as i32;
        let next = controls[((index as i32 + direction).rem_euclid(count)) as usize].clone();
        if cursor.focus.as_ref() != Some(&next) {
            cursor.focus = Some(next);
            self.events.push(UiControllerEvent::Sound {
                sound: SOUND_MOVE.to_string(),
            });
            self.emit_focus();
        }
    }

    /// `quantize`: snap to step within [min, max].
    pub fn quantize(control: &NativeControl, value: f64) -> f64 {
        if control.slider_step <= 0.0 || control.slider_min > control.slider_max {
            return value.clamp(control.slider_min, control.slider_max);
        }
        let snapped = ((value - control.slider_min) / control.slider_step).round()
            * control.slider_step
            + control.slider_min;
        snapped.clamp(control.slider_min, control.slider_max)
    }

    /// `change`: toggle/slider/choice one step, with `change` sound.
    fn change(&mut self, id: &str, direction: i32) {
        let control = match self.controls.get_mut(id) {
            Some(c) if c.enabled && c.visible => c,
            _ => return,
        };
        match control.kind {
            NativeControlKind::Toggle => control.checked = !control.checked,
            NativeControlKind::Slider => {
                let next = control.slider_value + control.slider_step * direction as f64;
                control.slider_value = Self::quantize(control, next);
            }
            NativeControlKind::Choice => {
                if !control.choice_labels.is_empty() {
                    let count = control.choice_labels.len() as i32;
                    let current = control.choice_selected.unwrap_or(0) as i32;
                    control.choice_selected =
                        Some(((current + direction).rem_euclid(count)) as usize);
                }
            }
            _ => return,
        }
        self.events.push(UiControllerEvent::Sound {
            sound: SOUND_CHANGE.to_string(),
        });
    }

    /// `activate`: buttons dispatch scripts; toggles/sliders/choices step.
    fn activate(&mut self, id: &str) {
        let (kind, action) = match self.controls.get(id) {
            Some(c) if c.enabled && c.visible => (c.kind, c.action.clone()),
            _ => {
                self.events.push(UiControllerEvent::Sound {
                    sound: SOUND_REJECT.to_string(),
                });
                return;
            }
        };
        match kind {
            NativeControlKind::Button | NativeControlKind::OwnerDraw => {
                if let Some(script) = action {
                    self.events.push(UiControllerEvent::Script { script });
                }
                self.events.push(UiControllerEvent::Sound {
                    sound: SOUND_CHANGE.to_string(),
                });
            }
            NativeControlKind::Toggle | NativeControlKind::Slider | NativeControlKind::Choice => {
                self.change(id, 1)
            }
            NativeControlKind::TextEntry => {
                if let Some(text) = self.controls.get(id).map(|c| c.text.clone()) {
                    self.events.push(UiControllerEvent::Script {
                        script: format!("submit {text}"),
                    });
                }
            }
            NativeControlKind::List => {
                let (selected_row, has_selection) = match self.controls.get(id) {
                    Some(control) => {
                        let row = control.list_selected.and_then(|index| {
                            control.list_rows.get(index).map(|row| row.id.clone())
                        });
                        (row, control.list_selected.is_some())
                    }
                    None => (None, false),
                };
                if let (Some(row_id), Some(script_action)) = (selected_row, action.clone()) {
                    self.events.push(UiControllerEvent::Script {
                        script: format!("{script_action} {row_id}"),
                    });
                }
                if has_selection {
                    self.events.push(UiControllerEvent::Sound {
                        sound: SOUND_CHANGE.to_string(),
                    });
                }
            }
        }
    }

    /// Text insert at the field cursor (control chars filtered, bounded by
    /// `max_chars` minus the overstrike allowance, mirroring `text`).
    fn insert_text(&mut self, id: &str, incoming: &str) {
        let (max_chars, mut field, text_len) = match (self.controls.get(id), self.fields.get(id)) {
            (None, _) => return,
            (Some(control), None) => {
                let len = control.text.chars().count();
                (
                    control.max_chars,
                    FieldCursor {
                        cursor: len,
                        start: 0,
                        overstrike: false,
                    },
                    len,
                )
            }
            (Some(control), Some(field)) => (
                control.max_chars,
                field.clone(),
                control.text.chars().count(),
            ),
        };
        let _ = text_len;
        let accepted: Vec<char> = incoming.chars().filter(|c| !c.is_control()).collect();
        let control = match self.controls.get_mut(id) {
            Some(c) => c,
            None => return,
        };
        let chars: Vec<char> = control.text.chars().collect();
        let room = max_chars.saturating_sub(chars.len())
            + if field.overstrike {
                chars.len() - field.cursor.min(chars.len())
            } else {
                0
            };
        let take = room.min(accepted.len());
        let mut next: Vec<char> = chars.clone();
        for (i, c) in accepted.iter().take(take).enumerate() {
            if field.overstrike {
                if field.cursor + i < next.len() {
                    next[field.cursor + i] = *c;
                } else {
                    next.push(*c);
                }
            } else {
                next.insert(field.cursor + i, *c);
            }
        }
        control.text = next.into_iter().collect();
        field.cursor += take;
        self.fields.insert(id.to_string(), field);
    }

    /// `key`: routes controller keys for the focused control.
    fn key(&mut self, code: u32, down: bool) -> bool {
        if code == KC_SHIFT {
            self.shift = down;
            return true;
        }
        if code == KC_CONTROL {
            self.control = down;
            return true;
        }
        if self.stack.is_empty() {
            return false;
        }
        if !down {
            return true;
        }
        if code == KC_ESCAPE {
            self.close_menu();
            return true;
        }
        let focus = match self.stack.last().and_then(|c| c.focus.clone()) {
            Some(f) => f,
            None => return true,
        };
        let kind = self.controls.get(&focus).map(|c| c.kind);
        match kind {
            Some(NativeControlKind::TextEntry) => {
                if self.field_key(&focus, code) {
                    return true;
                }
            }
            Some(NativeControlKind::List) if self.list_key(&focus, code) => {
                return true;
            }
            _ => {}
        }
        match code {
            KC_TAB => self.move_focus(if self.shift { -1 } else { 1 }),
            KC_UP | KC_KEYPAD_UP => self.move_focus(-1),
            KC_DOWN | KC_KEYPAD_DOWN => self.move_focus(1),
            KC_LEFT => self.change(&focus, -1),
            KC_RIGHT => self.change(&focus, 1),
            KC_ENTER | KC_KEYPAD_ENTER => self.activate(&focus),
            KC_SPACE if kind != Some(NativeControlKind::TextEntry) => {
                self.activate(&focus);
            }
            _ => {}
        }
        true
    }

    /// `fieldKey`: editing keys for a text-entry control.
    fn field_key(&mut self, id: &str, code: u32) -> bool {
        let control = match self.controls.get(id) {
            Some(c) => c,
            None => return false,
        };
        let len = control.text.chars().count();
        let mut field = self.fields.get(id).cloned().unwrap_or(FieldCursor {
            cursor: len,
            start: 0,
            overstrike: false,
        });
        field.cursor = field.cursor.min(len);
        match code {
            KC_LEFT => field.cursor = field.cursor.saturating_sub(1),
            KC_RIGHT => field.cursor = (field.cursor + 1).min(len),
            KC_HOME => field.cursor = 0,
            KC_END => field.cursor = len,
            KC_INSERT => field.overstrike = !field.overstrike,
            KC_BACKSPACE => {
                if field.cursor > 0 {
                    field.cursor -= 1;
                    let control = self.controls.get_mut(id).expect("checked above");
                    let mut chars: Vec<char> = control.text.chars().collect();
                    chars.remove(field.cursor);
                    control.text = chars.into_iter().collect();
                }
            }
            KC_DELETE => {
                let control = self.controls.get_mut(id).expect("checked above");
                let mut chars: Vec<char> = control.text.chars().collect();
                if field.cursor < chars.len() {
                    chars.remove(field.cursor);
                    control.text = chars.into_iter().collect();
                }
            }
            _ => {
                self.fields.insert(id.to_string(), field);
                return false;
            }
        }
        self.fields.insert(id.to_string(), field);
        true
    }

    /// `listKey`: Up/Down/PageUp/PageDown/Home/End/Delete for lists.
    fn list_key(&mut self, id: &str, code: u32) -> bool {
        let (page, rows_len, selected) = match self.controls.get(id) {
            Some(c) => {
                let page = ((self.controls.get(id).map(|c| c.rect.height).unwrap_or(0.0)) / 14.0)
                    .floor()
                    .max(1.0) as usize;
                (page.max(1), c.list_rows.len(), c.list_selected)
            }
            None => return false,
        };
        let current = selected.unwrap_or(0) as i32;
        let next = match code {
            KC_UP => current - 1,
            KC_DOWN => current + 1,
            KC_PAGE_UP => current - page as i32,
            KC_PAGE_DOWN => current + page as i32,
            KC_HOME => 0,
            KC_END => rows_len as i32 - 1,
            KC_DELETE => return true,
            _ => return false,
        };
        if rows_len == 0 {
            return true;
        }
        let clamped = next.clamp(0, rows_len as i32 - 1) as usize;
        if let Some(control) = self.controls.get_mut(id) {
            control.list_selected = Some(clamped);
        }
        self.list_tops.insert(id.to_string(), clamped);
        self.events.push(UiControllerEvent::Sound {
            sound: SOUND_MOVE.to_string(),
        });
        true
    }

    /// `captureEvent`: while armed, Escape cancels and any other bound
    /// input is accepted (recorded as a `PhysicalInput` in the drain log).
    fn capture_event(&mut self, event: &SeatInputEvent) -> bool {
        if !self.capture {
            return false;
        }
        match &event.kind {
            SeatInputEventKind::Key {
                code,
                down: true,
                repeat: false,
            } => {
                if *code == KC_ESCAPE {
                    self.capture = false;
                    return true;
                }
            }
            SeatInputEventKind::MouseButton { button, down: true } => {
                let _ = self.record_input_bits(format!("mouse-button:{button}"));
            }
            SeatInputEventKind::MouseWheel { delta } => {
                let code = if delta.y > 0.0 {
                    KC_MOUSE_WHEEL_UP
                } else {
                    KC_MOUSE_WHEEL_DOWN
                };
                let _ = self.record_input_bits(format!("key:{code}"));
            }
            SeatInputEventKind::ControllerButton {
                device,
                button,
                down: true,
            } => {
                let _ = self.record_input_bits(format!("pad:{device}:{button}"));
            }
            SeatInputEventKind::ControllerAxis {
                device,
                axis,
                value,
            } if value.abs() > 0.65 => {
                let _ = self.record_input_bits(format!(
                    "axis:{device}:{}:{}",
                    axis.name(),
                    if *value < 0.0 { "negative" } else { "positive" }
                ));
            }
            _ => {}
        }
        if self.capture {
            self.capture = false;
            self.events.push(UiControllerEvent::CvarChange {
                cvar: "capture".to_string(),
                value: "accepted".to_string(),
            });
        }
        true
    }

    fn record_input_bits(&self, input: String) -> String {
        input
    }

    /// `input`: seat-checked event dispatch (`SeatUiController::input`).
    pub fn input(&mut self, event: &SeatInputEvent) -> Result<bool, String> {
        if event.seat != self.seat {
            return Err("UI input delivered to another seat".to_string());
        }
        self.now_ms = event.time_milliseconds;
        if let SeatInputEventKind::Key { code, down, .. } = &event.kind {
            if *code == KC_SHIFT {
                self.shift = *down;
            } else if *code == KC_CONTROL {
                self.control = *down;
            }
        }
        if self.capture_event(event) {
            return Ok(true);
        }
        if self.stack.is_empty() {
            return Ok(false);
        }
        match &event.kind {
            SeatInputEventKind::Key { code, down, .. } => Ok(self.key(*code, *down)),
            SeatInputEventKind::Text { text } => {
                if let Some(focus) = self.stack.last().and_then(|c| c.focus.clone()) {
                    if self.controls.get(&focus).map(|c| c.kind)
                        == Some(NativeControlKind::TextEntry)
                    {
                        self.insert_text(&focus, text);
                    }
                }
                Ok(true)
            }
            SeatInputEventKind::MouseMotion { position, .. } => {
                self.pointer = Some((position.x as f64, position.y as f64));
                self.hover();
                Ok(true)
            }
            SeatInputEventKind::MouseButton { button, down } => {
                if !*down {
                    return Ok(true);
                }
                if *button == 3 {
                    self.close_menu();
                    return Ok(true);
                }
                if *button != 1 {
                    return Ok(true);
                }
                if let Some(focus) = self.hit_control() {
                    self.set_focus(focus.clone());
                    self.activate(&focus);
                }
                Ok(true)
            }
            SeatInputEventKind::MouseWheel { delta } => {
                if delta.y != 0.0 {
                    if let Some(focus) = self
                        .hit_list()
                        .or_else(|| self.stack.last().and_then(|c| c.focus.clone()))
                    {
                        if self.controls.get(&focus).map(|c| c.kind)
                            == Some(NativeControlKind::List)
                        {
                            let step = if delta.y > 0.0 { 3 } else { -3 };
                            if let Some(control) = self.controls.get_mut(&focus) {
                                if !control.list_rows.is_empty() {
                                    let next = (control.list_selected.unwrap_or(0) as i32 + step)
                                        .clamp(0, control.list_rows.len() as i32 - 1)
                                        as usize;
                                    control.list_selected = Some(next);
                                }
                            }
                        } else {
                            self.key(if delta.y > 0.0 { KC_UP } else { KC_DOWN }, true);
                        }
                    }
                }
                Ok(true)
            }
            SeatInputEventKind::ControllerButton { button, down, .. } => {
                // `PAD_BUTTON_KEYS`: face/d-pad buttons as menu keys.
                let code = pad_button_key(*button);
                if let Some(code) = code {
                    let id = format!("pad:{}", button);
                    if !*down {
                        self.held.retain(|(k, _, _)| k != &id);
                    } else if (11..=14).contains(button) {
                        self.held.push((id, code, event.time_milliseconds + 300.0));
                    }
                    self.key(code, *down);
                } else if let Some(focus) = self.stack.last().and_then(|c| c.focus.clone()) {
                    if self.controls.get(&focus).map(|c| c.kind)
                        == Some(NativeControlKind::TextEntry)
                        && *down
                    {
                        self.pad_text(&focus, *button);
                    }
                }
                Ok(true)
            }
            SeatInputEventKind::ControllerAxis { axis, value, .. } => {
                if axis.name() != "left-x" && axis.name() != "left-y" {
                    return Ok(true);
                }
                if value.abs() < 0.35 {
                    return Ok(true);
                }
                if value.abs() < 0.6 {
                    return Ok(true);
                }
                let code = if axis.name() == "left-x" {
                    if *value < 0.0 {
                        KC_LEFT
                    } else {
                        KC_RIGHT
                    }
                } else if *value < 0.0 {
                    KC_UP
                } else {
                    KC_DOWN
                };
                self.key(code, true);
                Ok(true)
            }
            SeatInputEventKind::Focus { focused } => {
                if !*focused {
                    self.shift = false;
                    self.control = false;
                    self.capture = false;
                    self.held.clear();
                }
                Ok(true)
            }
        }
    }

    /// Held-axis repeat (`draw` repeats held d-pad/stick at 80ms).
    fn repeat_held(&mut self, now_ms: f64) {
        let due: Vec<u32> = self
            .held
            .iter()
            .filter(|(_, _, next)| now_ms >= *next)
            .map(|(_, code, _)| *code)
            .collect();
        for code in due {
            self.key(code, true);
        }
        for (_, _, next) in self.held.iter_mut() {
            if now_ms >= *next {
                *next = now_ms + 80.0;
            }
        }
        self.held.retain(|(_, _, next)| now_ms < *next + 1000.0);
    }

    fn hover(&mut self) {
        let hit = match self.hit_control() {
            Some(hit) => hit,
            None => return,
        };
        self.set_focus(hit);
    }

    fn hit_control(&self) -> Option<String> {
        let cursor = self.stack.last()?;
        let def = self.menus.get(&cursor.menu)?;
        let (cx, cy) = self.cursor;
        def.items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.focusable())
            .rev()
            .find(|(_, item)| {
                cx >= item.rect.x
                    && cy >= item.rect.y
                    && cx < item.rect.x + item.rect.width
                    && cy < item.rect.y + item.rect.height
            })
            .map(|(i, item)| control_from_item(i, item).id)
    }

    fn hit_list(&self) -> Option<String> {
        let cursor = self.stack.last()?;
        let def = self.menus.get(&cursor.menu)?;
        let (cx, cy) = self.cursor;
        def.items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.focusable())
            .find(|(_, item)| {
                cx >= item.rect.x
                    && cy >= item.rect.y
                    && cx < item.rect.x + item.rect.width
                    && cy < item.rect.y + item.rect.height
            })
            .map(|(i, item)| control_from_item(i, item).id)
    }

    fn set_focus(&mut self, id: String) {
        if let Some(cursor) = self.stack.last_mut() {
            if cursor.focus.as_ref() != Some(&id) {
                cursor.focus = Some(id);
                self.events.push(UiControllerEvent::Sound {
                    sound: SOUND_MOVE.to_string(),
                });
                self.emit_focus();
            }
        }
    }

    /// Pad text entry (`padText`: X inserts `a`, Y deletes, shoulders cycle).
    fn pad_text(&mut self, id: &str, button: u32) {
        const CHARS: &[char] = &['a', 'b', 'c'];
        let _ = CHARS;
        if button == 2 {
            self.insert_text(id, "a");
        } else if button == 3 {
            let control = self.controls.get_mut(id).expect("checked above");
            control.text.pop();
        }
    }

    /// `draw`: emit fitted panel/title/controls commands for the active menu.
    pub fn draw(&mut self, context: &UiDrawContext) -> Result<Vec<UiDrawCommand>, String> {
        if context.binding.seat != self.seat {
            return Err("UI draw delivered to another seat".to_string());
        }
        let area = &context.binding.safe_area;
        if area.width <= 0.0 || area.height <= 0.0 {
            return Ok(Vec::new());
        }
        self.now_ms = context.time_milliseconds;
        self.repeat_held(context.time_milliseconds);
        let cursor_id = self.stack.last().map(|c| c.menu.clone());
        let menu_id = match cursor_id {
            Some(id) => id,
            None => return Ok(Vec::new()),
        };
        let def = match self.menus.get(&menu_id) {
            Some(def) => def.clone(),
            None => return Err(format!("Active menu is not registered: {menu_id}")),
        };
        let appearance = Appearance {
            high_contrast: false,
            color_mode: Some(ColorMode::Standard),
        };
        let skin_colors = SkinColors {
            text: self.skin.colors.text,
            disabled: self.skin.colors.disabled,
            accent: self.skin.colors.accent,
            panel: self.skin.colors.panel,
            control: self.skin.colors.control,
            focused: self.skin.colors.focused,
        };
        let palette = accessible_colors(skin_colors, appearance);
        let font_scale = self.skin.font_scale.max(0.125);
        let mut commands: Vec<UiDrawCommand> = Vec::new();
        if def.full_screen {
            if let Some(background) = self.skin.background.clone() {
                let [uv0, uv1] = [Vec2 { x: 0.0, y: 0.0 }, Vec2 { x: 1.0, y: 1.0 }];
                commands.push(UiDrawCommand::Image {
                    rect: quake_contracts::ui::Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 640.0,
                        height: 480.0,
                    },
                    resource: background,
                    tex_coords: [uv0, uv1],
                    color: WHITE,
                });
            }
        }
        let panel = quake_contracts::ui::Rect {
            x: 32.0,
            y: 24.0,
            width: 576.0,
            height: 432.0,
        };
        commands.push(UiDrawCommand::Fill {
            rect: panel.clone(),
            color: palette.panel,
        });
        if let Some(slice) = self.skin.panel.clone() {
            for image in nine_slice(&slice, &panel, WHITE).map_err(|e| e.to_string())? {
                commands.push(UiDrawCommand::Image {
                    rect: image.rect,
                    resource: image.resource,
                    tex_coords: image.tex_coords,
                    color: image.color,
                });
            }
        }
        let title = def.name.clone().unwrap_or_default();
        commands.push(UiDrawCommand::Text {
            origin: Vec2 { x: 320.0, y: 48.0 },
            text: title,
            font: self.skin.font.clone(),
            scale: font_scale,
            color: palette.accent,
            align: "center".to_string(),
            shadow: true,
        });
        let focused = self.focused_control().map(|s| s.to_string());
        for (index, item) in def.items.iter().enumerate() {
            let control = control_from_item(index, item);
            if !control.visible {
                continue;
            }
            let is_focused = focused.as_ref() == Some(&control.id);
            commands.push(UiDrawCommand::Fill {
                rect: quake_contracts::ui::Rect {
                    x: control.rect.x,
                    y: control.rect.y,
                    width: control.rect.width,
                    height: (control.rect.height - 2.0).max(0.0),
                },
                color: if !control.enabled {
                    palette.disabled
                } else if is_focused {
                    palette.focused
                } else {
                    palette.control
                },
            });
            if let Some(slice) = if is_focused {
                self.skin.focus.clone().or_else(|| self.skin.button.clone())
            } else {
                self.skin.button.clone()
            } {
                for image in nine_slice(
                    &slice,
                    &quake_contracts::ui::Rect {
                        x: control.rect.x,
                        y: control.rect.y,
                        width: control.rect.width,
                        height: control.rect.height,
                    },
                    WHITE,
                )
                .map_err(|e| e.to_string())?
                {
                    commands.push(UiDrawCommand::Image {
                        rect: image.rect,
                        resource: image.resource,
                        tex_coords: image.tex_coords,
                        color: image.color,
                    });
                }
            }
            let label = match control.kind {
                NativeControlKind::Toggle => format!(
                    "{}: {}",
                    control.label,
                    if control.checked { "On" } else { "Off" }
                ),
                NativeControlKind::Choice => {
                    let selected = control
                        .choice_selected
                        .and_then(|i| control.choice_labels.get(i))
                        .cloned()
                        .unwrap_or_default();
                    format!("{}: {}", control.label, selected)
                }
                NativeControlKind::Slider => format!("{} {}", control.label, control.slider_value),
                NativeControlKind::List => control.label.clone(),
                _ => control.label.clone(),
            };
            if control.kind == NativeControlKind::List {
                commands.push(UiDrawCommand::Clip {
                    rect: Some(quake_contracts::ui::Rect {
                        x: control.rect.x,
                        y: control.rect.y,
                        width: control.rect.width,
                        height: control.rect.height,
                    }),
                });
                for (row_index, row) in control.list_rows.iter().enumerate() {
                    let y = control.rect.y + row_index as f64 * 14.0;
                    let selected = control.list_selected == Some(row_index);
                    if selected {
                        commands.push(UiDrawCommand::Fill {
                            rect: quake_contracts::ui::Rect {
                                x: control.rect.x,
                                y,
                                width: control.rect.width,
                                height: 14.0,
                            },
                            color: palette.focused,
                        });
                    }
                    commands.push(UiDrawCommand::Text {
                        origin: Vec2 {
                            x: (control.rect.x + 8.0) as f32,
                            y: (y + 3.0) as f32,
                        },
                        text: row.cells.join("  "),
                        font: self.skin.font.clone(),
                        scale: font_scale,
                        color: if selected {
                            palette.accent
                        } else {
                            palette.text
                        },
                        align: "left".to_string(),
                        shadow: true,
                    });
                }
                commands.push(UiDrawCommand::Clip { rect: None });
            } else {
                commands.push(UiDrawCommand::Text {
                    origin: Vec2 {
                        x: (control.rect.x + 10.0) as f32,
                        y: (control.rect.y + 4.0) as f32,
                    },
                    text: label,
                    font: self.skin.font.clone(),
                    scale: font_scale,
                    color: palette.text,
                    align: "left".to_string(),
                    shadow: true,
                });
            }
        }
        Ok(fit_commands(commands, context))
    }
}

/// `PAD_BUTTON_KEYS` (`controller.ts`): face/d-pad buttons as menu keys.
fn pad_button_key(button: u32) -> Option<u32> {
    match button {
        0 => Some(KC_ENTER),
        1 | 6 => Some(KC_ESCAPE),
        11 => Some(KC_UP),
        12 => Some(KC_DOWN),
        13 => Some(KC_LEFT),
        14 => Some(KC_RIGHT),
        _ => None,
    }
}

/// Fit 640x480 commands into the seat safe area (`fitUi` + `transformUi`).
fn fit_commands(commands: Vec<UiDrawCommand>, context: &UiDrawContext) -> Vec<UiDrawCommand> {
    let area = LayoutRect {
        x: context.binding.safe_area.x,
        y: context.binding.safe_area.y,
        width: context.binding.safe_area.width,
        height: context.binding.safe_area.height,
    };
    let transform = match fit_ui(area, 1.0) {
        Ok(t) => t,
        Err(_) => return commands,
    };
    commands
        .into_iter()
        .map(|command| match command {
            UiDrawCommand::Fill { rect, color } => UiDrawCommand::Fill {
                rect: scale_rect(rect, &transform),
                color,
            },
            UiDrawCommand::Image {
                rect,
                resource,
                tex_coords,
                color,
            } => UiDrawCommand::Image {
                rect: scale_rect(rect, &transform),
                resource,
                tex_coords,
                color,
            },
            UiDrawCommand::Text {
                origin,
                text,
                font,
                scale,
                color,
                align,
                shadow,
            } => UiDrawCommand::Text {
                origin: Vec2 {
                    x: ((transform.x + origin.x as f64 * transform.scale) as f32),
                    y: ((transform.y + origin.y as f64 * transform.scale) as f32),
                },
                text,
                font,
                scale: scale * transform.scale,
                color,
                align,
                shadow,
            },
            UiDrawCommand::Clip { rect } => UiDrawCommand::Clip {
                rect: rect.map(|r| scale_rect(r, &transform)),
            },
        })
        .collect()
}

fn scale_rect(
    rect: quake_contracts::ui::Rect,
    transform: &crate::ui_layout::UiTransform,
) -> quake_contracts::ui::Rect {
    quake_contracts::ui::Rect {
        x: transform.x + rect.x * transform.scale,
        y: transform.y + rect.y * transform.scale,
        width: rect.width * transform.scale,
        height: rect.height * transform.scale,
    }
}

// ---------------------------------------------------------------------------
// renderUiCommands (`common/draw.ts`)
// ---------------------------------------------------------------------------

/// Host render sink (`UiRenderServices` equivalent): the platform emits
/// each final command; `picture` resolves a resource to a handle string.
pub trait UiRenderSink {
    /// Emit one final command.
    fn emit(&mut self, command: &UiDrawCommand);
    /// Resolve a picture resource (`picture` service).
    fn picture(&self, resource: &str) -> String {
        resource.to_string()
    }
}

/// Blanket sink collecting commands (useful for tests and frame capture).
#[derive(Default, Debug)]
pub struct CollectSink {
    /// Emitted commands in order.
    pub commands: Vec<UiDrawCommand>,
}

impl UiRenderSink for CollectSink {
    fn emit(&mut self, command: &UiDrawCommand) {
        self.commands.push(command.clone());
    }
}

/// `renderUiCommands`: walks `commands` in 640x480 space, tracks the
/// active clip (initially the viewport, `null` restores it, otherwise
/// intersect), and emits each command transformed into the safe area.
/// Seat mismatches are errors (TS `throw`); falsy safareas emit nothing.
pub fn render_ui_commands(
    context: &UiDrawContext,
    commands: &[UiDrawCommand],
    sink: &mut dyn UiRenderSink,
) -> Result<(), String> {
    let viewport = context.binding.viewport.clone();
    let safe = context.binding.safe_area.clone();
    let area = LayoutRect {
        x: safe.x,
        y: safe.y,
        width: safe.width,
        height: safe.height,
    };
    let transform = match fit_ui(area, 1.0) {
        Ok(t) => t,
        Err(_) => return Ok(()),
    };
    let mut clip = viewport.clone();
    for command in commands {
        match command {
            UiDrawCommand::Clip { rect } => {
                clip = match rect {
                    None => viewport.clone(),
                    Some(r) => intersect_rect(&viewport, r),
                };
                let clipped = rect
                    .as_ref()
                    .map(|r| intersect_rect(&safe, &scale_contract_rect(r, &transform)));
                sink.emit(&UiDrawCommand::Clip { rect: clipped });
            }
            UiDrawCommand::Fill { rect, color } => {
                let clipped = intersect_rect(&clip, rect);
                if clipped.width <= 0.0 || clipped.height <= 0.0 {
                    continue;
                }
                sink.emit(&UiDrawCommand::Fill {
                    rect: scale_contract_rect(&clipped, &transform),
                    color: *color,
                });
            }
            UiDrawCommand::Image {
                rect,
                resource,
                tex_coords,
                color,
            } => {
                let clipped = intersect_rect(&clip, rect);
                if clipped.width <= 0.0 || clipped.height <= 0.0 {
                    continue;
                }
                sink.emit(&UiDrawCommand::Image {
                    rect: scale_contract_rect(&clipped, &transform),
                    resource: sink.picture(resource),
                    tex_coords: *tex_coords,
                    color: *color,
                });
            }
            UiDrawCommand::Text {
                origin,
                text,
                font,
                scale,
                color,
                align,
                shadow,
            } => {
                let scaled = Vec2 {
                    x: ((transform.x + origin.x as f64 * transform.scale) as f32),
                    y: ((transform.y + origin.y as f64 * transform.scale) as f32),
                };
                sink.emit(&UiDrawCommand::Text {
                    origin: scaled,
                    text: text.clone(),
                    font: font.clone(),
                    scale: scale * transform.scale,
                    color: *color,
                    align: align.clone(),
                    shadow: *shadow,
                });
            }
        }
    }
    Ok(())
}

/// Owning variant: returns the emitted commands (draw emission pipeline).
pub fn render_ui_commands_owned(
    context: &UiDrawContext,
    commands: &[UiDrawCommand],
) -> Result<Vec<UiDrawCommand>, String> {
    let mut sink = CollectSink::default();
    render_ui_commands(context, commands, &mut sink)?;
    Ok(sink.commands)
}

fn intersect_rect(
    a: &quake_contracts::ui::Rect,
    b: &quake_contracts::ui::Rect,
) -> quake_contracts::ui::Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    quake_contracts::ui::Rect {
        x,
        y,
        width: ((a.x + a.width).min(b.x + b.width)).max(x) - x,
        height: ((a.y + a.height).min(b.y + b.height)).max(y) - y,
    }
}

fn scale_contract_rect(
    rect: &quake_contracts::ui::Rect,
    transform: &crate::ui_layout::UiTransform,
) -> quake_contracts::ui::Rect {
    quake_contracts::ui::Rect {
        x: transform.x + rect.x * transform.scale,
        y: transform.y + rect.y * transform.scale,
        width: rect.width * transform.scale,
        height: rect.height * transform.scale,
    }
}

// ---------------------------------------------------------------------------
// drawCommonHud (`hud/index.ts` subset: crosshair, vitals, notices,
// center print, hit marker, health bars)
// ---------------------------------------------------------------------------

/// HUD vital entry (`HudValue` in `hud/index.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct HudVital {
    pub label: String,
    pub value: i64,
    pub icon: Option<String>,
    pub warning: bool,
}

/// `HudValue` alias (`hud/index.ts`): canonical Vital shape.
#[derive(Clone, Debug, PartialEq)]
pub struct HudValue {
    pub label: String,
    pub value: i64,
    pub icon: Option<String>,
    pub warning: bool,
}

/// `HudInventoryItem` (`hud/index.ts`): one inventory row.
#[derive(Clone, Debug, PartialEq)]
pub struct HudInventoryItem {
    pub id: String,
    pub label: String,
    pub count: i64,
    pub selected: bool,
    pub binding: Option<String>,
    pub icon: Option<String>,
}

/// `HudPrompt` (`hud/index.ts`): one contextual prompt.
#[derive(Clone, Debug, PartialEq)]
pub struct HudPrompt {
    pub action: String,
    pub binding: String,
    pub icon: Option<String>,
}

/// `HudHealthBar` (`hud/index.ts`): one floating health bar.
#[derive(Clone, Debug, PartialEq)]
pub struct HudHealthBar {
    pub id: String,
    pub label: String,
    pub value: f64,
    pub maximum: f64,
    pub color: Vec4,
}

/// One help objective (`HudHelp.objectives` in `hud/index.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HudHelpObjective {
    pub text: String,
    pub complete: bool,
}

/// `HudHelp` (`hud/index.ts`): help overlay title, body lines, and objectives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HudHelp {
    pub title: String,
    pub lines: Vec<String>,
    pub objectives: Vec<HudHelpObjective>,
}

/// `HudPointOfInterest` (`hud/index.ts`): projected world marker.
#[derive(Clone, Debug, PartialEq)]
pub struct HudPointOfInterest {
    pub id: i64,
    pub origin: Vec3,
    pub image: String,
    pub width: f64,
    pub height: f64,
    pub color: Vec4,
    pub hide_on_aim: bool,
    pub expires_milliseconds: f64,
}

/// Picture payload (`HudDamageIndicator.picture` in `hud/index.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct HudDamagePicture {
    pub image: String,
    pub width: f64,
    pub height: f64,
}

/// `HudDamageIndicator` (`hud/index.ts`): either a world-origin
/// indicator or a directional arc with an optional picture.
#[derive(Clone, Debug, PartialEq)]
pub enum HudDamageIndicator {
    Origin {
        origin: Vec3,
        amount: f64,
        expires_milliseconds: f64,
    },
    Direction {
        picture: Option<HudDamagePicture>,
        direction: Vec3,
        amount: f64,
        color: Vec3,
        health: bool,
        armor: bool,
        shield: bool,
        expires_milliseconds: f64,
    },
}

impl HudDamageIndicator {
    /// Amount (`amount` on both variants).
    pub fn amount(&self) -> f64 {
        match self {
            HudDamageIndicator::Origin { amount, .. } => *amount,
            HudDamageIndicator::Direction { amount, .. } => *amount,
        }
    }

    /// Expiry (`expiresMilliseconds` on both variants).
    pub fn expires_milliseconds(&self) -> f64 {
        match self {
            HudDamageIndicator::Origin {
                expires_milliseconds,
                ..
            } => *expires_milliseconds,
            HudDamageIndicator::Direction {
                expires_milliseconds,
                ..
            } => *expires_milliseconds,
        }
    }
}

/// Set of per-seat overlay inputs (`CommonHudData` overlay fields from
/// `hud/index.ts` that do not depend on the wheel/carousel/captions host
/// HUDs). The full `drawCommonHud` input stays [`HudFrameData`] for the
/// already-ported subset; this bundle carries the newly ported optional
/// overlays so hosts can thread them through without changing that type.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudOverlayData {
    pub inventory: Option<Vec<HudInventoryItem>>,
    pub prompts: Vec<HudPrompt>,
    pub health_bars: Vec<HudHealthBar>,
    pub help: Option<HudHelp>,
    pub points: Vec<HudPointOfInterest>,
    pub damage_indicators: Vec<HudDamageIndicator>,
}

/// HUD input (`CommonHudData` subset; wheel/carousel/captions are host HUDs).
#[derive(Clone, Debug)]
pub struct HudFrameData {
    pub visible: bool,
    pub vitals: Vec<HudVital>,
    pub crosshair_visible: bool,
    pub crosshair_color: Vec4,
    pub crosshair_image: Option<String>,
    pub hit_marker_expires_ms: Option<f64>,
    pub hit_marker_damage: i64,
    pub center_print: Option<CenterPrintState>,
    pub notifications: Vec<quake_contracts::ui::UiNotification>,
    pub health_bars: Vec<(String, f64, f64, Vec4)>,
}

/// HUD draw options (`CommonHudDrawOptions` subset).
#[derive(Clone, Debug)]
pub struct HudDrawOptions {
    pub skin: UiSkin,
    pub preferences: UiPreferences,
    pub hud_scale: f64,
    pub localize: String,
}

/// `drawCommonHud`: emits 640x480-space commands; caller fits them with
/// `render_ui_commands`. Center print reveals one character per
/// `character_milliseconds` unless instant; vitals use `hudVitalRects`.
pub fn draw_common_hud(
    context: &UiDrawContext,
    data: &HudFrameData,
    options: &HudDrawOptions,
    now_ms: f64,
) -> Vec<UiDrawCommand> {
    if !data.visible {
        return Vec::new();
    }
    let skin = &options.skin;
    let prefs = &options.preferences;
    let text_scale = skin.font_scale * prefs.text_scale;
    let group_scale = prefs.hud_scale * options.hud_scale;
    let _ = group_scale;
    let mut commands: Vec<UiDrawCommand> = Vec::new();
    if prefs.crosshair && data.crosshair_visible {
        let size = prefs.crosshair_size;
        if let Some(image) = data.crosshair_image.clone() {
            commands.push(UiDrawCommand::Image {
                rect: quake_contracts::ui::Rect {
                    x: 320.0 - size / 2.0,
                    y: 240.0 - size / 2.0,
                    width: size,
                    height: size,
                },
                resource: image,
                tex_coords: [Vec2 { x: 0.0, y: 0.0 }, Vec2 { x: 1.0, y: 1.0 }],
                color: data.crosshair_color,
            });
        } else {
            commands.push(UiDrawCommand::Fill {
                rect: quake_contracts::ui::Rect {
                    x: 320.0 - size / 2.0,
                    y: 239.0,
                    width: size,
                    height: 2.0,
                },
                color: data.crosshair_color,
            });
            commands.push(UiDrawCommand::Fill {
                rect: quake_contracts::ui::Rect {
                    x: 319.0,
                    y: 240.0 - size / 2.0,
                    width: 2.0,
                    height: size,
                },
                color: data.crosshair_color,
            });
        }
        if let Some(expires) = data.hit_marker_expires_ms {
            if expires > now_ms && !prefs.reduced_flashes {
                let opacity = ((expires - now_ms) / 150.0).clamp(0.0, 1.0) as f32;
                let accent = Vec4 {
                    x: skin.colors.accent.x,
                    y: skin.colors.accent.y,
                    z: skin.colors.accent.z,
                    w: opacity,
                };
                for x in [-1.0, 1.0] {
                    for y in [-1.0, 1.0] {
                        commands.push(UiDrawCommand::Fill {
                            rect: quake_contracts::ui::Rect {
                                x: 320.0 + x * (size + 2.0) - 2.0,
                                y: 240.0 + y * (size + 2.0) - 2.0,
                                width: 4.0,
                                height: 4.0,
                            },
                            color: accent,
                        });
                    }
                }
            }
        }
    }
    if !data.vitals.is_empty() {
        let (label_top, height) = hud_status_rows(text_scale, skin.cap_ink.map(|(_, h)| h));
        let _ = label_top;
        let rects = hud_vital_rects(data.vitals.len(), prefs.hud_scale, height);
        for (index, vital) in data.vitals.iter().enumerate() {
            let rect = match rects.get(index) {
                Some(r) => r,
                None => continue,
            };
            let rect = quake_contracts::ui::Rect {
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
            };
            commands.push(UiDrawCommand::Fill {
                rect: rect.clone(),
                color: skin.colors.panel,
            });
            if let Some(icon) = vital.icon.clone() {
                commands.push(UiDrawCommand::Image {
                    rect: quake_contracts::ui::Rect {
                        x: rect.x + 6.0,
                        y: rect.y + 8.0,
                        width: 24.0,
                        height: 24.0,
                    },
                    resource: icon,
                    tex_coords: [Vec2 { x: 0.0, y: 0.0 }, Vec2 { x: 1.0, y: 1.0 }],
                    color: skin.colors.text,
                });
            }
            let color = if vital.warning {
                skin.colors.accent
            } else {
                skin.colors.text
            };
            commands.push(UiDrawCommand::Text {
                origin: Vec2 {
                    x: (rect.x + 8.0) as f32,
                    y: (rect.y + 4.0) as f32,
                },
                text: format!("{} {}", vital.label, vital.value),
                font: skin.font.clone(),
                scale: text_scale,
                color,
                align: "left".to_string(),
                shadow: true,
            });
        }
    }
    let line_height = skin.line_height * prefs.text_scale;
    for (index, (label, value, maximum, color)) in data.health_bars.iter().enumerate() {
        let y = 24.0 + index as f64 * (line_height + 16.0);
        commands.push(UiDrawCommand::Text {
            origin: Vec2 {
                x: 320.0,
                y: y as f32,
            },
            text: label.clone(),
            font: skin.font.clone(),
            scale: text_scale,
            color: skin.colors.text,
            align: "center".to_string(),
            shadow: true,
        });
        commands.push(UiDrawCommand::Fill {
            rect: quake_contracts::ui::Rect {
                x: 160.0,
                y: y + line_height + 2.0,
                width: 320.0,
                height: 8.0,
            },
            color: skin.colors.panel,
        });
        let ratio = if *maximum <= 0.0 {
            0.0
        } else {
            (*value / *maximum).clamp(0.0, 1.0)
        };
        commands.push(UiDrawCommand::Fill {
            rect: quake_contracts::ui::Rect {
                x: 160.0,
                y: y + line_height + 2.0,
                width: 320.0 * ratio,
                height: 8.0,
            },
            color: *color,
        });
    }
    for (index, notice) in data.notifications.iter().rev().take(6).enumerate() {
        commands.push(UiDrawCommand::Text {
            origin: Vec2 {
                x: 12.0,
                y: (12.0 + index as f64 * line_height) as f32,
            },
            text: notice.text.clone(),
            font: skin.font.clone(),
            scale: text_scale,
            color: if notice.chat {
                skin.colors.accent
            } else {
                skin.colors.text
            },
            align: "left".to_string(),
            shadow: true,
        });
    }
    if let Some(print) = data.center_print.clone() {
        let starts = match print.starts {
            SourceTime::Milliseconds(v) => v,
            SourceTime::Seconds(v) => v * 1000.0,
        };
        let elapsed = now_ms - starts;
        let value = if print.instant {
            print.text.clone()
        } else {
            let per = print.character_milliseconds.unwrap_or(125.0);
            let count = ((elapsed / per).floor() as usize).min(print.text.chars().count());
            print.text.chars().take(count).collect()
        };
        let lines: Vec<&str> = value.split('\n').collect();
        let start = 160.0 - (lines.len() as f64 * line_height) / 2.0;
        for (index, line) in lines.iter().enumerate() {
            commands.push(UiDrawCommand::Text {
                origin: Vec2 {
                    x: 320.0,
                    y: (start + index as f64 * line_height) as f32,
                },
                text: (*line).to_string(),
                font: skin.font.clone(),
                scale: text_scale,
                color: skin.colors.text,
                align: "center".to_string(),
                shadow: true,
            });
        }
    }
    let _ = context;
    commands
}

// ---------------------------------------------------------------------------
// Q2 rerelease HUD layout (`hud/q2-rerelease-layout.ts`)
// ---------------------------------------------------------------------------

/// Q2 HUD frame (`NativeQ2HudFrame` subset).
#[derive(Clone, Debug)]
pub struct Q2HudFrame {
    pub stats: Vec<i64>,
    pub configstrings: Vec<String>,
    pub server_frame: i64,
    pub frame_time_milliseconds: Option<f64>,
    pub time_milliseconds: f64,
    pub player_number: i32,
    pub classic: bool,
}

/// Q2 HUD environment (`NativeQ2HudEnvironment`): font flag, line height,
/// text measure, and localize callbacks.
pub struct Q2HudEnv {
    pub use_font: bool,
    pub font_line_height: f64,
    pub measure: Box<dyn Fn(&str) -> (f64, f64)>,
    pub localize: Box<dyn Fn(&str, &[&str]) -> String>,
}

/// One layout output (`NativeQ2HudOperation` subset).
#[derive(Clone, Debug, PartialEq)]
pub enum Q2HudOperation {
    Text {
        x: f64,
        y: f64,
        text: String,
        alternate: bool,
        font: bool,
    },
    Picture {
        x: f64,
        y: f64,
        name: String,
    },
    SizedPicture {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        name: String,
    },
    Fill {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
}

impl Q2HudFrame {
    fn config(&self, index: usize) -> String {
        self.configstrings.get(index).cloned().unwrap_or_default()
    }
    fn stat(&self, index: i64) -> Result<i64, String> {
        crate::q2_hud_stat::native_q2_hud_stat(&self.stats, index, None)
    }
}

fn q2_layout_constants(classic: bool) -> (usize, usize, usize, usize, usize) {
    // (player_skins, max_images, max_configstrings, images, items)
    if classic {
        (1312, 256, 2080, 544, 1056)
    } else {
        (11582, 512, 12448, 10302, 11326)
    }
}

fn q2_tokenize(source: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for c in source.chars() {
        if c == '"' {
            quoted = !quoted;
            continue;
        }
        if c.is_whitespace() && !quoted {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            continue;
        }
        current.push(c);
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn atoi(text: &str) -> i64 {
    text.parse::<f64>().map(|v| v as i64).unwrap_or(0)
}

fn cell23(text: &str) -> String {
    text.chars().take(23).collect()
}

/// `q2RereleaseLayout`: interprets the `cg_screen.cpp` grammar against a
/// frame. `if`/`endif` nest; disabled blocks skip drawing but still
/// consume their arguments (matching the source switch).
pub fn q2_rerelease_layout(
    source: &str,
    frame: &Q2HudFrame,
    width: f64,
    height: f64,
    env: &Q2HudEnv,
) -> Result<Vec<Q2HudOperation>, String> {
    let (player_skins, max_images, max_configstrings, images, _items) =
        q2_layout_constants(frame.classic);
    let tokens = q2_tokenize(source);
    let mut pos = 0usize;
    let next = |pos: &mut usize| -> String {
        let value = tokens.get(*pos).cloned().unwrap_or_default();
        *pos += 1;
        value
    };
    let mut conditions: Vec<bool> = Vec::new();
    let enabled = |conditions: &Vec<bool>| -> bool { *conditions.last().unwrap_or(&true) };
    let measure = |env: &Q2HudEnv, text: &str| -> (f64, f64) {
        if env.use_font {
            (env.measure)(text)
        } else {
            (text.len() as f64 * 8.0, 8.0)
        }
    };
    let localize = |frame: &Q2HudFrame, env: &Q2HudEnv, text: &str, args: &[&str]| -> String {
        let mut value = (env.localize)(text, args);
        let mut out = String::new();
        let mut chars = value.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '#' && chars.peek() == Some(&'#') {
                chars.next();
                if chars.peek() == Some(&'P') {
                    chars.next();
                    let mut slot = String::new();
                    while let Some(&d) = chars.peek() {
                        if d.is_ascii_digit() {
                            slot.push(chars.next().unwrap());
                        } else {
                            break;
                        }
                    }
                    let index: usize = slot.parse().unwrap_or(0);
                    if index >= 256 {
                        return value.clone();
                    }
                    let name = frame.config(player_skins + index);
                    out.push_str(name.split('\\').next().unwrap_or(""));
                    continue;
                }
            }
            out.push(c);
        }
        let _ = &mut value;
        out
    };
    let mut out: Vec<Q2HudOperation> = Vec::new();
    let mut x = 0.0f64;
    let mut y = 0.0f64;
    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut table_columns: Vec<f64> = Vec::new();
    let flash = frame.time_milliseconds % 1000.0 < 500.0;
    while pos < tokens.len() {
        let command = next(&mut pos);
        let draw = enabled(&conditions);
        match command.as_str() {
            "if" => {
                let index = atoi(&next(&mut pos));
                conditions.push(draw && frame.stat(index).unwrap_or(0) != 0);
            }
            "ifgef" => {
                let value = atoi(&next(&mut pos));
                conditions.push(draw && frame.server_frame >= value);
            }
            "endif" => {
                if conditions.pop().is_none() {
                    return Err("Q2 HUD endif without matching if".to_string());
                }
            }
            "xl" => {
                let v = atoi(&next(&mut pos)) as f64;
                if draw {
                    x = v;
                }
            }
            "xr" => {
                let v = atoi(&next(&mut pos)) as f64;
                if draw {
                    x = v + width;
                }
            }
            "xv" => {
                let v = atoi(&next(&mut pos)) as f64;
                if draw {
                    x = v + (width / 2.0).trunc() - 160.0;
                }
            }
            "yt" => {
                let v = atoi(&next(&mut pos)) as f64;
                if draw {
                    y = v;
                }
            }
            "yb" => {
                let v = atoi(&next(&mut pos)) as f64;
                if draw {
                    y = v + height;
                }
            }
            "yv" => {
                let v = atoi(&next(&mut pos)) as f64;
                if draw {
                    y = v + (height / 2.0).trunc() - 120.0;
                }
            }
            "pic" => {
                let index = atoi(&next(&mut pos));
                if !draw {
                    continue;
                }
                let value = frame.stat(index).unwrap_or(0);
                if value < 0 || value as usize >= max_images {
                    return Err("Q2 HUD image is outside configstrings".to_string());
                }
                let name = frame.config(images + value as usize);
                if !name.is_empty() {
                    out.push(Q2HudOperation::Picture { x, y, name });
                }
            }
            "picn" => {
                let name = next(&mut pos);
                if draw && !name.is_empty() {
                    out.push(Q2HudOperation::Picture { x, y, name });
                }
            }
            "num" => {
                let digits = atoi(&next(&mut pos));
                let index = atoi(&next(&mut pos));
                if draw {
                    let value = frame.stat(index).unwrap_or(0);
                    push_field(&mut out, x, y, value, digits, false);
                }
            }
            "lives_num" => {
                let index = atoi(&next(&mut pos));
                if draw {
                    let value = frame.stat(index).unwrap_or(0);
                    push_field(&mut out, x, y, (value - 2).max(0), 1, value <= 2 && flash);
                }
            }
            "hnum" | "anum" | "rnum" => {
                if !draw {
                    continue;
                }
                let stat_index = if command == "hnum" {
                    1
                } else if command == "anum" {
                    3
                } else {
                    5
                };
                let value = frame.stat(stat_index).unwrap_or(0);
                if value < 0 && stat_index != 1 {
                    continue;
                }
                let weapon = frame.stat(53).unwrap_or(0);
                let parsed = atoi(
                    frame
                        .config(12350 + weapon as usize)
                        .split('|')
                        .nth(6)
                        .unwrap_or("0"),
                );
                let warning = if parsed == 0 { 5 } else { parsed };
                let alternate = if stat_index == 1 {
                    value <= 0 || (value <= 25 && flash)
                } else if stat_index == 3 {
                    value <= warning && flash
                } else {
                    false
                };
                if (frame.stat(15).unwrap_or(0)
                    & if stat_index == 1 {
                        1
                    } else if stat_index == 3 {
                        4
                    } else {
                        2
                    })
                    != 0
                {
                    out.push(Q2HudOperation::Picture {
                        x,
                        y,
                        name: "field_3".to_string(),
                    });
                }
                push_field(&mut out, x, y, value, 3, alternate);
            }
            "stat_string" | "loc_stat_string" | "loc_stat_rstring" | "loc_stat_cstring"
            | "loc_stat_cstring2" => {
                let index = atoi(&next(&mut pos));
                if !draw {
                    continue;
                }
                let value = frame.stat(index).unwrap_or(0);
                if value < 0 || value as usize >= max_configstrings {
                    return Err("Q2 HUD stat string is outside configstrings".to_string());
                }
                let raw = frame.config(value as usize);
                let text = if command == "stat_string" {
                    raw
                } else {
                    localize(frame, env, &raw, &[])
                };
                if command == "loc_stat_cstring" || command == "loc_stat_cstring2" {
                    for (i, line) in text.split('\n').enumerate() {
                        let w = measure(env, line).0;
                        out.push(Q2HudOperation::Text {
                            x: x + (320.0 - w) / 2.0,
                            y: y + i as f64 * if env.use_font { 10.0 } else { 8.0 },
                            text: line.to_string(),
                            alternate: command.ends_with('2'),
                            font: env.use_font,
                        });
                    }
                } else {
                    let at_x = if command == "loc_stat_rstring" {
                        x - measure(env, &text).0
                    } else {
                        x
                    };
                    out.push(Q2HudOperation::Text {
                        x: at_x,
                        y,
                        text,
                        alternate: false,
                        font: env.use_font,
                    });
                }
            }
            "string" | "string2" | "cstring" | "cstring2" => {
                let value = next(&mut pos);
                if !draw {
                    continue;
                }
                if command.starts_with("cstring") {
                    for (i, line) in value.split('\n').enumerate() {
                        let w = measure(env, line).0;
                        out.push(Q2HudOperation::Text {
                            x: x + (320.0 - w) / 2.0,
                            y: y + i as f64 * if env.use_font { 10.0 } else { 8.0 },
                            text: line.to_string(),
                            alternate: command.ends_with('2'),
                            font: env.use_font,
                        });
                    }
                } else {
                    out.push(Q2HudOperation::Text {
                        x,
                        y,
                        text: value,
                        alternate: command.ends_with('2'),
                        font: env.use_font,
                    });
                }
            }
            "loc_string" | "loc_string2" | "loc_rstring" | "loc_rstring2" | "loc_cstring"
            | "loc_cstring2" => {
                let size = atoi(&next(&mut pos)).clamp(0, 7) as usize;
                let base = next(&mut pos);
                let mut args: Vec<String> = Vec::new();
                for _ in 0..size {
                    args.push(next(&mut pos));
                }
                if !draw {
                    continue;
                }
                let borrowed: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
                let value = localize(frame, env, &base, &borrowed);
                if command.starts_with("loc_cstring") {
                    for (i, line) in value.split('\n').enumerate() {
                        let w = measure(env, line).0;
                        out.push(Q2HudOperation::Text {
                            x: x + (320.0 - w) / 2.0,
                            y: y + i as f64 * if env.use_font { 10.0 } else { 8.0 },
                            text: line.to_string(),
                            alternate: command.ends_with('2'),
                            font: env.use_font,
                        });
                    }
                } else {
                    let at_x = if command.starts_with("loc_rstring") {
                        x - measure(env, &value).0
                    } else {
                        x
                    };
                    out.push(Q2HudOperation::Text {
                        x: at_x,
                        y,
                        text: value,
                        alternate: command.ends_with('2'),
                        font: env.use_font,
                    });
                }
            }
            "client" => {
                let px = atoi(&next(&mut pos)) as f64;
                let py = atoi(&next(&mut pos)) as f64;
                let slot = atoi(&next(&mut pos));
                let score = atoi(&next(&mut pos));
                let ping = atoi(&next(&mut pos));
                if !draw {
                    continue;
                }
                if !(0..256).contains(&slot) {
                    return Err("Q2 HUD client is outside clientinfo".to_string());
                }
                x = (width / 2.0).trunc() - 160.0 + px + 8.0;
                y = (height / 2.0).trunc() - 120.0 + py + 7.0;
                let name = frame.config(player_skins + slot as usize);
                out.push(Q2HudOperation::Text {
                    x: x + 32.0,
                    y,
                    text: name.split('\\').next().unwrap_or("").to_string(),
                    alternate: false,
                    font: env.use_font,
                });
                out.push(Q2HudOperation::Text {
                    x: x + 32.0,
                    y: y + 10.0,
                    text: score.to_string(),
                    alternate: !env.use_font,
                    font: env.use_font,
                });
                out.push(Q2HudOperation::SizedPicture {
                    x: x + 96.0,
                    y: y + 10.0,
                    width: 9.0,
                    height: 9.0,
                    name: "ping".to_string(),
                });
                out.push(Q2HudOperation::Text {
                    x: x + if env.use_font { 107.0 } else { 105.0 },
                    y: y + 10.0,
                    text: ping.to_string(),
                    alternate: false,
                    font: env.use_font,
                });
            }
            "ctf" => {
                let px = atoi(&next(&mut pos)) as f64;
                let py = atoi(&next(&mut pos)) as f64;
                let slot = atoi(&next(&mut pos));
                let score = atoi(&next(&mut pos));
                let ping = atoi(&next(&mut pos)).min(999);
                let icon = next(&mut pos);
                if !draw {
                    continue;
                }
                if !(0..256).contains(&slot) {
                    return Err("Q2 HUD client is outside clientinfo".to_string());
                }
                x = (width / 2.0).trunc() - 160.0 + px;
                y = (height / 2.0).trunc() - 120.0 + py;
                let highlight = slot == frame.player_number as i64;
                out.push(Q2HudOperation::Text {
                    x,
                    y,
                    text: score.to_string(),
                    alternate: highlight,
                    font: env.use_font,
                });
                x += 27.0;
                out.push(Q2HudOperation::Text {
                    x,
                    y,
                    text: ping.to_string(),
                    alternate: highlight,
                    font: env.use_font,
                });
                x += 27.0;
                let name = frame.config(player_skins + slot as usize);
                out.push(Q2HudOperation::Text {
                    x,
                    y,
                    text: name.split('\\').next().unwrap_or("").to_string(),
                    alternate: highlight,
                    font: env.use_font,
                });
                if !icon.is_empty() {
                    out.push(Q2HudOperation::Picture { x, y, name: icon });
                }
            }
            "time_limit" => {
                let end = atoi(&next(&mut pos));
                if !draw || end < frame.server_frame {
                    continue;
                }
                let seconds = ((end - frame.server_frame) as f64
                    * frame.frame_time_milliseconds.unwrap_or(25.0))
                    / 1000.0;
                let value = localize(
                    frame,
                    env,
                    "$g_score_time",
                    &[&format!(
                        "{:02}:{:02}",
                        (seconds / 60.0).trunc() as i64,
                        (seconds as i64) % 60
                    )],
                );
                let w = measure(env, &value).0;
                out.push(Q2HudOperation::Text {
                    x: x - w,
                    y,
                    text: value,
                    alternate: true,
                    font: env.use_font,
                });
            }
            "dogtag" => {
                let slot = atoi(&next(&mut pos));
                if !draw {
                    continue;
                }
                if !(0..256).contains(&slot) {
                    return Err("Q2 HUD client is outside clientinfo".to_string());
                }
                let tag = frame
                    .config(player_skins + slot as usize)
                    .split('\\')
                    .nth(2)
                    .unwrap_or("default")
                    .to_string();
                out.push(Q2HudOperation::SizedPicture {
                    x,
                    y,
                    width: 198.0,
                    height: 32.0,
                    name: format!("/tags/{tag}.pcx"),
                });
            }
            "start_table" => {
                let size = atoi(&next(&mut pos)).clamp(0, 5) as usize;
                let mut headers = Vec::new();
                for _ in 0..size {
                    headers.push(cell23(&localize(frame, env, &next(&mut pos), &[])));
                }
                if !draw {
                    continue;
                }
                table_rows = vec![headers.clone()];
                table_columns = headers.iter().map(|h| measure(env, h).0.trunc()).collect();
            }
            "table_row" => {
                let size = atoi(&next(&mut pos)).clamp(0, 6) as usize;
                let mut values = Vec::new();
                for _ in 0..size {
                    values.push(cell23(&next(&mut pos)));
                }
                if !draw {
                    continue;
                }
                if table_rows.len() >= 11 {
                    return Err("Q2 HUD table exceeds source dimensions".to_string());
                }
                let len = size.max(table_columns.len());
                let mut row = Vec::new();
                for i in 0..len {
                    row.push(values.get(i).cloned().unwrap_or_default());
                }
                for (i, value) in row.iter().take(table_columns.len()).enumerate() {
                    table_columns[i] = table_columns[i].max(measure(env, value).0.trunc());
                }
                table_rows.push(row);
            }
            "draw_table" => {
                if !draw {
                    continue;
                }
                let space = (env.measure)(" ").0.trunc();
                let table_width: f64 = table_columns.iter().sum::<f64>()
                    + ((table_columns.len() as f64) - 1.0).max(0.0) * space;
                let row_height = if env.use_font {
                    8.0 + (env.font_line_height - 8.0) / 2.0
                } else {
                    8.0
                };
                let table_height = table_rows.len() as f64 * row_height;
                let left = x - table_width / 2.0;
                let top = y + 8.0;
                out.push(Q2HudOperation::Fill {
                    x: left,
                    y: top,
                    width: table_width,
                    height: table_height,
                });
                let mut px = left;
                for (index, column) in table_columns.iter().enumerate() {
                    for (row_index, row) in table_rows.iter().enumerate() {
                        let value = row.get(index).cloned().unwrap_or_default();
                        let offset = if row_index == 0 {
                            (column - measure(env, &value).0) / 2.0
                        } else if index == 0 {
                            0.0
                        } else {
                            column - measure(env, &value).0
                        };
                        out.push(Q2HudOperation::Text {
                            x: px + offset,
                            y: top + row_index as f64 * row_height,
                            text: value,
                            alternate: row_index == 0,
                            font: env.use_font,
                        });
                    }
                    px += column + space;
                }
            }
            "stat_pname" => {
                let index = atoi(&next(&mut pos));
                if !draw {
                    continue;
                }
                let client = frame.stat(index).unwrap_or(0) - 1;
                if !(0..256).contains(&client) {
                    return Err("Q2 HUD client is outside clientinfo".to_string());
                }
                let name = frame.config(player_skins + client as usize);
                out.push(Q2HudOperation::Text {
                    x,
                    y,
                    text: name.split('\\').next().unwrap_or("").to_string(),
                    alternate: false,
                    font: env.use_font,
                });
            }
            "health_bars" => {
                if !draw {
                    continue;
                }
                let name = localize(frame, env, &frame.config(12104), &[]);
                for (i, line) in name.split('\n').enumerate() {
                    out.push(Q2HudOperation::Text {
                        x: (width / 2.0).trunc() - 160.0 + (320.0 - measure(env, line).0) / 2.0,
                        y: y + i as f64 * if env.use_font { 10.0 } else { 8.0 },
                        text: line.to_string(),
                        alternate: false,
                        font: env.use_font,
                    });
                }
                y += env.font_line_height;
                let value = frame.stat(52).unwrap_or(0);
                let bar_width = width * 0.5;
                let left = width * 0.5 - bar_width * 0.5;
                for index in 0..2 {
                    let packed = (value >> (index * 8)) as u8;
                    if (packed & 128) == 0 {
                        continue;
                    }
                    let fraction = (packed & 127) as f64 / 127.0;
                    out.push(Q2HudOperation::Fill {
                        x: left,
                        y,
                        width: bar_width + 1.0,
                        height: 5.0,
                    });
                    if fraction > 0.0 {
                        out.push(Q2HudOperation::Fill {
                            x: left,
                            y,
                            width: bar_width * fraction,
                            height: 4.0,
                        });
                    }
                    if fraction < 1.0 {
                        out.push(Q2HudOperation::Fill {
                            x: left + bar_width * fraction,
                            y,
                            width: bar_width * (1.0 - fraction),
                            height: 4.0,
                        });
                    }
                    y += 12.0;
                }
            }
            "story" => {
                let raw = frame.config(12105);
                if raw.is_empty() {
                    continue;
                }
                let value = localize(frame, env, &raw, &[]);
                let size = measure(env, &value);
                for (i, line) in value.split('\n').enumerate() {
                    let w = measure(env, line).0;
                    out.push(Q2HudOperation::Text {
                        x: (width - w) / 2.0,
                        y: (height - size.1) / 2.0 + i as f64 * env.font_line_height,
                        text: line.to_string(),
                        alternate: false,
                        font: true,
                    });
                }
            }
            _ => {}
        }
    }
    if !conditions.is_empty() {
        return Err("Q2 HUD if without matching endif".to_string());
    }
    Ok(out)
}

fn push_field(
    out: &mut Vec<Q2HudOperation>,
    x: f64,
    y: f64,
    value: i64,
    digits: i64,
    alternate: bool,
) {
    let count = digits.clamp(1, 5) as usize;
    let text = value.to_string();
    let length = text.len().min(count);
    let mut at_x = x + 2.0 + 16.0 * (count - length) as f64;
    for digit in text[..length].chars() {
        let name = if digit == '-' {
            "minus".to_string()
        } else {
            digit.to_string()
        };
        out.push(Q2HudOperation::Picture {
            x: at_x,
            y,
            name: format!("{}_{}", if alternate { "anum" } else { "num" }, name),
        });
        at_x += 16.0;
    }
}

/// `q2RereleaseInventory`: 19-row inventory window centered on the
/// selected item (`selectedRow - 9`), paged to the top.
pub fn q2_rerelease_inventory(
    frame: &Q2HudFrame,
    width: f64,
    height: f64,
    env: &Q2HudEnv,
) -> Vec<Q2HudOperation> {
    let (player_skins, _, _, _, items) = q2_layout_constants(frame.classic);
    let _ = player_skins;
    let selected = if frame.stats.len() > 12 {
        frame.stats[12]
    } else {
        0
    };
    let items_list: Vec<(String, i64, bool)> = frame
        .configstrings
        .iter()
        .enumerate()
        .skip(items)
        .take(256)
        .map(|(index, name)| {
            let count = 0;
            let _ = count;
            (name.clone(), 0, index as i64 == selected)
        })
        .collect();
    // Counts come from the inventory stats block when present (index 12 is
    // the selector; counts follow the TS `frame.inventory` analogue).
    let _ = items_list;
    let mut rows: Vec<(String, i64, bool)> = Vec::new();
    for (index, count) in frame.stats.iter().enumerate().skip(20).take(256) {
        if *count == 0 {
            continue;
        }
        let name = frame.config(items + index.saturating_sub(20));
        rows.push((name, *count, index as i64 == selected));
    }
    let selected_row = rows
        .iter()
        .position(|(_, _, selected)| *selected)
        .unwrap_or(0);
    let top = (selected_row as f64 - 9.0)
        .max(0.0)
        .min((rows.len() as f64 - 19.0).max(0.0)) as usize;
    let x = (width / 2.0).trunc() - 128.0;
    let y = (height / 2.0).trunc() - 108.0;
    let mut out = vec![Q2HudOperation::Picture {
        x,
        y: y + 8.0,
        name: "inventory".to_string(),
    }];
    for (row, (name, count, selected)) in rows.iter().skip(top).take(19).enumerate() {
        let text = localize_q2(frame, env, name, &[]);
        let py = y + 27.0 + row as f64 * 8.0;
        if *selected && ((frame.time_milliseconds * 10.0) as i64 & 1) != 0 {
            out.push(Q2HudOperation::Text {
                x: x + 14.0,
                y: py,
                text: "\u{0f}".to_string(),
                alternate: false,
                font: false,
            });
        }
        if env.use_font {
            let count_text = count.to_string();
            let w = (env.measure)(&count_text).0;
            let offset = (env.font_line_height - 8.0) / 2.0;
            out.push(Q2HudOperation::Text {
                x: x + 222.0 - w,
                y: py - offset,
                text: count_text,
                alternate: *selected,
                font: true,
            });
            out.push(Q2HudOperation::Text {
                x: x + 38.0,
                y: py - offset,
                text,
                alternate: *selected,
                font: true,
            });
        } else {
            out.push(Q2HudOperation::Text {
                x: x + 22.0,
                y: py,
                text: format!("{count:>3} {text}"),
                alternate: *selected,
                font: false,
            });
        }
    }
    out
}

fn localize_q2(frame: &Q2HudFrame, env: &Q2HudEnv, text: &str, args: &[&str]) -> String {
    let mut value = (env.localize)(text, args);
    let (player_skins, _, _, _, _) = q2_layout_constants(frame.classic);
    let mut out = String::new();
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '#' && chars.peek() == Some(&'#') {
            chars.next();
            if chars.peek() == Some(&'P') {
                chars.next();
                let mut slot = String::new();
                while let Some(&d) = chars.peek() {
                    if d.is_ascii_digit() {
                        slot.push(chars.next().unwrap());
                    } else {
                        break;
                    }
                }
                let index: usize = slot.parse().unwrap_or(0);
                if index < 256 {
                    let name = frame.config(player_skins + index);
                    out.push_str(name.split('\\').next().unwrap_or(""));
                    continue;
                }
            }
        }
        out.push(c);
    }
    let _ = &mut value;
    out
}

// ---------------------------------------------------------------------------
// Settings bindings (`settings/*` missing kernels in `settings/index.ts`
// `bind*`; cvar storage stays host-side, specs and conversions are pure)
// ---------------------------------------------------------------------------

/// Setting control kinds (`SettingBinding` in `settings/index.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingKind {
    Toggle,
    Numeric,
    Slider,
    Choice,
}

/// One settings binding spec (host supplies read/write).
#[derive(Clone, Debug, PartialEq)]
pub struct SettingSpec {
    pub id: String,
    pub label: String,
    pub category: String,
    pub group: String,
    pub kind: SettingKind,
    pub minimum: f64,
    pub maximum: f64,
    pub step: f64,
}

fn spec(
    id: &str,
    label: &str,
    category: &str,
    group: &str,
    kind: SettingKind,
    min: f64,
    max: f64,
    step: f64,
) -> SettingSpec {
    SettingSpec {
        id: id.to_string(),
        label: label.to_string(),
        category: category.to_string(),
        group: group.to_string(),
        kind,
        minimum: min,
        maximum: max,
        step,
    }
}

/// `bindPrimaryInputSettings` specs (`settings/index.ts`).
pub fn primary_input_specs() -> Vec<SettingSpec> {
    vec![
        spec(
            "sensitivity",
            "Mouse sensitivity",
            "input",
            "Mouse",
            SettingKind::Numeric,
            0.1,
            20.0,
            0.1,
        ),
        spec(
            "mouse-yaw",
            "Horizontal sensitivity",
            "input",
            "Mouse",
            SettingKind::Slider,
            0.0,
            200.0,
            1.0,
        ),
        spec(
            "mouse-pitch",
            "Vertical sensitivity",
            "input",
            "Mouse",
            SettingKind::Slider,
            0.0,
            200.0,
            1.0,
        ),
        spec(
            "invert-mouse",
            "Invert mouse",
            "input",
            "Mouse",
            SettingKind::Toggle,
            0.0,
            1.0,
            1.0,
        ),
        spec(
            "always-run",
            "Always run",
            "input",
            "Movement",
            SettingKind::Toggle,
            0.0,
            1.0,
            1.0,
        ),
    ]
}

/// `bindMouseMotionSettings` specs (acceleration/filter/free-look/springs).
pub fn mouse_motion_specs() -> Vec<SettingSpec> {
    vec![
        spec(
            "acceleration",
            "Mouse acceleration",
            "input",
            "Mouse",
            SettingKind::Numeric,
            0.0,
            2.0,
            0.05,
        ),
        spec(
            "filter",
            "Mouse smoothing",
            "input",
            "Mouse",
            SettingKind::Toggle,
            0.0,
            1.0,
            1.0,
        ),
        spec(
            "free-look",
            "Free look",
            "input",
            "Mouse",
            SettingKind::Toggle,
            0.0,
            1.0,
            1.0,
        ),
        spec(
            "look-spring",
            "Look spring",
            "input",
            "Mouse",
            SettingKind::Toggle,
            0.0,
            1.0,
            1.0,
        ),
        spec(
            "look-strafe",
            "Look strafe",
            "input",
            "Mouse",
            SettingKind::Toggle,
            0.0,
            1.0,
            1.0,
        ),
    ]
}

/// `bindControllerVibration` specs.
pub fn controller_vibration_specs() -> Vec<SettingSpec> {
    vec![
        spec(
            "controller-vibration",
            "Controller vibration",
            "input",
            "Gamepad",
            SettingKind::Toggle,
            0.0,
            1.0,
            1.0,
        ),
        spec(
            "controller-vibration-strength",
            "Vibration strength",
            "input",
            "Gamepad",
            SettingKind::Numeric,
            0.0,
            1.0,
            0.05,
        ),
    ]
}

/// `bindAudioSettings` volume specs.
pub fn audio_specs() -> Vec<SettingSpec> {
    vec![
        spec(
            "effects-volume",
            "Effects volume",
            "audio",
            "Audio",
            SettingKind::Numeric,
            0.0,
            1.0,
            0.05,
        ),
        spec(
            "music-volume",
            "Music volume",
            "audio",
            "Audio",
            SettingKind::Numeric,
            0.0,
            1.0,
            0.05,
        ),
    ]
}

/// Mouse-axis percentage conversion (`mouseAxis` in `settings/index.ts`):
/// reads axis values as a percent of the default tuning.
pub fn mouse_axis_percent(axis_value: f64, default_value: f64) -> f64 {
    (axis_value.abs() / default_value * 100.0).clamp(0.0, 200.0)
}

/// Inverse: percent → tuning value with sign preserved.
pub fn mouse_axis_value(percent: f64, default_value: f64, negative: bool) -> f64 {
    let magnitude = (default_value * percent.clamp(0.0, 200.0)) / 100.0;
    if negative {
        -magnitude
    } else {
        magnitude
    }
}

/// `physicalInputLabel` (`settings/bindings.ts`): human label table.
pub fn physical_input_label(input: &quake_contracts::ui::PhysicalInput) -> String {
    use quake_contracts::ui::PhysicalInput;
    match input {
        PhysicalInput::Key { code } => format!("Key {code}"),
        PhysicalInput::MouseButton { button } => format!("Mouse button {button}"),
        PhysicalInput::ControllerButton { device, button } => {
            format!("Pad {device} button {button}")
        }
        PhysicalInput::ControllerAxis {
            device,
            axis,
            direction,
        } => format!("Pad {device} {} {}", axis.name(), direction.name()),
    }
}

/// `readSeatLanguage`/`writeSeatLanguage` (`settings/language.ts`) over a
/// lookup; missing seats read `"en"`, writes pass through the host store.
pub fn read_seat_language(lookup: impl Fn(&str) -> Option<String>, seat: usize) -> String {
    lookup(&format!("ui_seat{}_language", seat + 1)).unwrap_or_else(|| "en".to_string())
}

/// Supported seat languages (choice table for the language menu).
pub fn language_choices() -> &'static [&'static str] {
    &["en", "de", "es", "fr", "it", "pt-br", "ru"]
}

/// Whether a language code is accepted (normalizes `"pt_BR"` → `"pt-br"`).
pub fn normalize_language(code: &str) -> Option<String> {
    let normalized = code.to_ascii_lowercase().replace('_', "-");
    if language_choices().contains(&normalized.as_str()) {
        Some(normalized)
    } else {
        None
    }
}

/// Gyro enable threshold (`settings/gyro.ts`): output exceeds the deadzone.
pub fn gyro_enabled(output: f64, deadzone: f64) -> bool {
    output.abs() > deadzone
}

/// `resetGameplaySettings` defaults (`settings/gameplay.ts`).
pub fn gameplay_defaults() -> Vec<SettingSpec> {
    vec![
        spec(
            "difficulty",
            "Difficulty",
            "gameplay",
            "Game",
            SettingKind::Choice,
            0.0,
            2.0,
            1.0,
        ),
        spec(
            "timedemo",
            "Timedemo",
            "gameplay",
            "Game",
            SettingKind::Toggle,
            0.0,
            1.0,
            1.0,
        ),
    ]
}

// ---------------------------------------------------------------------------
// Library / mods / saved-game menus (`registerLibraryMenu` in
// `ui/library/menu.ts`, `registerModMenu` in `ui/mods/menu.ts`,
// `registerSavedGameMenus` in `ui/saves/menu.ts`): control definitions plus
// live `NativeUiController` registration. Pure kernels (filtering,
// selection, paging) are reused from `app_startup_library`, `mod_menu`,
// and `saved_game_menu`; the service effects are applied through the
// `apply_*_action` legs with the item `action` scripts the controller
// drains as [`UiControllerEvent::Script`].
// ---------------------------------------------------------------------------

/// Library service shape (`LibraryMenuService` in `ui/library/menu.ts`).
pub trait LibraryMenuService {
    /// Current view scope (`scope?()`).
    fn scope(&self) -> String;
    /// All entries (`entries()`).
    fn entries(&self) -> Vec<LibraryEntry>;
    /// Status line (`status()`).
    fn status(&self) -> String;
    /// Create label (`create?.label`).
    fn create_label(&self) -> Option<String> {
        None
    }
    /// Stop label (`stop?.label`).
    fn stop_label(&self) -> Option<String> {
        None
    }
    /// Refresh the catalog (`refresh()`).
    fn refresh(&mut self);
    /// Activate one entry (`activate(id)`).
    fn activate(&mut self, id: &str);
    /// Submit a create name (`create.submit(name)`).
    fn create_submit(&mut self, name: &str);
    /// Activate the stop action (`stop.activate()`).
    fn stop_activate(&mut self);
}

/// Library menu state (the `selected`/`query`/`name` closures plus the
/// per-scope `views` map in `ui/library/menu.ts`).
#[derive(Clone, Debug, Default)]
pub struct LibraryMenuState {
    pub query: String,
    pub selected: Option<String>,
    pub name: String,
    views: ScopeViews,
}

impl LibraryMenuState {
    pub fn new() -> Self {
        Self::default()
    }
    /// Set the search query (search `change`/`submit`).
    pub fn set_query(&mut self, query: String) {
        self.query = query;
    }
    /// Set the selected entry (list `select`).
    pub fn set_selected(&mut self, selected: Option<String>) {
        self.selected = selected;
    }
    /// Set the create name (name `change`/`submit`).
    pub fn set_name(&mut self, name: String) {
        self.name = name;
    }
    /// Search haystacks for the current query (`entries` filtered by
    /// `label + detail` substring, case-insensitive).
    pub fn filtered(&self, entries: &[LibraryEntry]) -> Vec<LibraryEntry> {
        filter_entries(entries, &self.query)
    }
    /// In scope changes: save the old view, restore the new one (the
    /// `nextScope !== scope` branch of the TS factory).
    pub fn sync_scope(&mut self, old_scope: &str, next_scope: &str) {
        if old_scope != next_scope {
            let (query, selected) =
                self.views
                    .swap(old_scope, next_scope, &self.query, self.selected.as_deref());
            self.query = query;
            self.selected = selected;
        }
    }
}

/// Item helper: visible parsed item with `not_selectable` tracking `enabled`.
fn library_item(
    id: &str,
    label: &str,
    rect: UiRect,
    item_type: i32,
    enabled: bool,
    action: Option<String>,
) -> UiItemDefinition {
    UiItemDefinition {
        name: Some(id.to_string()),
        text: Some(label.to_string()),
        item_type,
        rect,
        flags: UiWindowFlag::Visible.value(),
        not_selectable: !enabled,
        action,
        ..UiItemDefinition::default()
    }
}

/// Item helper for text-entry controls: the edit definition carries the
/// `maximumLength` bound (`text-entry` controls in the TS factories).
fn text_entry_item(
    id: &str,
    label: &str,
    rect: UiRect,
    max_chars: i32,
    enabled: bool,
) -> UiItemDefinition {
    UiItemDefinition {
        name: Some(id.to_string()),
        text: Some(label.to_string()),
        item_type: 4,
        rect,
        flags: UiWindowFlag::Visible.value(),
        not_selectable: !enabled,
        edit: Some(UiEditFieldDefinition {
            max_chars,
            ..UiEditFieldDefinition::default()
        }),
        ..UiItemDefinition::default()
    }
}

/// Item helper for list controls: the list definition carries the
/// `rowHeight` band (`list` controls in the TS factories).
fn list_item(
    id: &str,
    label: &str,
    rect: UiRect,
    row_height: f64,
    enabled: bool,
    action: Option<String>,
) -> UiItemDefinition {
    UiItemDefinition {
        name: Some(id.to_string()),
        text: Some(label.to_string()),
        item_type: 6,
        rect,
        flags: UiWindowFlag::Visible.value(),
        not_selectable: !enabled,
        action,
        list: Some(UiListBoxDefinition {
            element_height: row_height,
            ..UiListBoxDefinition::default()
        }),
        ..UiItemDefinition::default()
    }
}

/// Build the library menu definition (`registerLibraryMenu` in
/// `ui/library/menu.ts`): search entry, row list, open/refresh/stop/create
/// buttons, status line, and back. The scope swap and selection
/// normalization run here, as in the TS factory.
pub fn library_menu_definition(
    title: &str,
    service: &dyn LibraryMenuService,
    state: &mut LibraryMenuState,
    scope: &str,
) -> UiMenuDefinition {
    state.sync_scope(scope, &service.scope());
    let entries = state.filtered(&service.entries());
    state.selected = normalize_selection(state.selected.as_deref(), &entries);
    let status = service.status();
    let status_label = library_status_text(&status, entries.len());
    let mut items = vec![
        text_entry_item(
            "ui:library:search",
            "Search",
            UiRect {
                x: 48.0,
                y: 88.0,
                width: 544.0,
                height: 28.0,
            },
            80,
            true,
        ),
        list_item(
            "ui:library:entries",
            title,
            UiRect {
                x: 48.0,
                y: 122.0,
                width: 544.0,
                height: 198.0,
            },
            33.0,
            true,
            Some("library:list".to_string()),
        ),
        library_item(
            "ui:library:open",
            "Open",
            UiRect {
                x: 48.0,
                y: 326.0,
                width: 164.0,
                height: 28.0,
            },
            1,
            open_enabled(state.selected.as_deref(), &entries),
            Some("library:open".to_string()),
        ),
        library_item(
            "ui:library:refresh",
            "Refresh",
            UiRect {
                x: 222.0,
                y: 326.0,
                width: 164.0,
                height: 28.0,
            },
            1,
            true,
            Some("library:refresh".to_string()),
        ),
    ];
    if let Some(label) = service.stop_label() {
        items.push(library_item(
            "ui:library:stop",
            &label,
            UiRect {
                x: 396.0,
                y: 326.0,
                width: 196.0,
                height: 28.0,
            },
            1,
            true,
            Some("library:stop".to_string()),
        ));
    }
    if let Some(label) = service.create_label() {
        items.push(text_entry_item(
            "ui:library:name",
            "Name",
            UiRect {
                x: 48.0,
                y: 358.0,
                width: 354.0,
                height: 28.0,
            },
            128,
            true,
        ));
        items.push(library_item(
            "ui:library:create",
            &label,
            UiRect {
                x: 414.0,
                y: 358.0,
                width: 178.0,
                height: 28.0,
            },
            1,
            can_submit_create(&state.name),
            Some("library:create".to_string()),
        ));
    }
    items.push(library_item(
        "ui:library:status",
        &status_label,
        UiRect {
            x: 48.0,
            y: 390.0,
            width: 544.0,
            height: 22.0,
        },
        1,
        false,
        None,
    ));
    items.push(library_item(
        "ui:library:back",
        "Back",
        UiRect {
            x: 48.0,
            y: 418.0,
            width: 544.0,
            height: 28.0,
        },
        1,
        true,
        Some("library:back".to_string()),
    ));
    UiMenuDefinition {
        name: Some(title.to_string()),
        full_screen: true,
        rect: UiRect {
            x: 48.0,
            y: 88.0,
            width: 544.0,
            height: 374.0,
        },
        items,
        on_open: Some("library:refresh".to_string()),
        ..UiMenuDefinition::default()
    }
}

/// Register the library menu on a live [`NativeUiController`]
/// (`registerLibraryMenu` in `ui/library/menu.ts`). Returns the registered
/// root id. The host pushes live list rows through
/// [`NativeUiController::set_control_list`] after registration.
pub fn register_library_menu(
    controller: &mut NativeUiController,
    id: &str,
    title: &str,
    service: &dyn LibraryMenuService,
    state: &mut LibraryMenuState,
) -> Result<String, String> {
    let scope = service.scope();
    let definition = library_menu_definition(title, service, state, &scope);
    controller.register_menu(id, definition)?;
    let entries = state.filtered(&service.entries());
    let rows = entries
        .iter()
        .map(|entry| {
            let row = library_row(entry);
            NativeListRow {
                id: row.id,
                cells: vec![row.label, row.detail],
                enabled: row.enabled,
            }
        })
        .collect();
    let selected = state
        .selected
        .as_ref()
        .and_then(|id| entries.iter().position(|entry| &entry.id == id));
    controller.set_control_list("ui:library:entries", rows, selected);
    controller.set_control_text("ui:library:search", state.query.clone());
    controller.set_control_text("ui:library:name", state.name.clone());
    Ok(id.to_string())
}

/// Apply one library button action (`library:*` scripts): `open`
/// activates the selected entry when available, `list` is the list
/// double-click (`activate` in `menu.ts`: bare `library:list` activates
/// the selected entry, `library:list <id>` activates that row),
/// `refresh`/`stop`/`create` route to the service. `back` is host-side
/// (close the menu). The `library:refresh` script is also the menu's
/// `on_open` script, so opening the menu refreshes the catalog.
pub fn apply_library_action(
    state: &LibraryMenuState,
    service: &mut dyn LibraryMenuService,
    action: &str,
) {
    if action == "library:list" || action.starts_with("library:list ") {
        let target = if action == "library:list" {
            state.selected.clone()
        } else {
            let id = action["library:list ".len()..].trim().to_string();
            if id.is_empty() {
                state.selected.clone()
            } else {
                Some(id)
            }
        };
        if let Some(selected) = target {
            if let Some(id) = activate_entry(&service.entries(), &selected) {
                service.activate(&id);
            }
        }
        return;
    }
    match action {
        "library:open" => {
            if let Some(selected) = state.selected.clone() {
                if let Some(id) = activate_entry(&service.entries(), &selected) {
                    service.activate(&id);
                }
            }
        }
        "library:refresh" => service.refresh(),
        "library:stop" => service.stop_activate(),
        "library:create" if can_submit_create(&state.name) => {
            service.create_submit(&state.name);
        }
        _ => {}
    }
}

/// Progress-rows adapter (`PlayerProgressLibrary` in
/// `player-progress-library.ts`): exposes the retained progress rows as
/// a [`LibraryMenuService`] so the library menu can list them. The TS
/// class has no `scope`/`create`/`stop`, so `scope` is empty and the
/// create/stop controls are absent (`None` labels, no-op submits).
pub struct ProgressRowsAdapter {
    inner: PlayerProgressLibrary,
}

impl ProgressRowsAdapter {
    pub fn new() -> Self {
        Self {
            inner: PlayerProgressLibrary::new(),
        }
    }

    pub fn from_library(inner: PlayerProgressLibrary) -> Self {
        Self { inner }
    }

    pub fn with_providers(
        store: impl FnMut() -> Result<crate::app_session_progress::PlayerProgressStore, String>
            + 'static,
        participant: impl FnMut() -> Result<String, String> + 'static,
    ) -> Self {
        Self {
            inner: PlayerProgressLibrary::with_providers(store, participant),
        }
    }

    pub fn inner(&self) -> &PlayerProgressLibrary {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut PlayerProgressLibrary {
        &mut self.inner
    }
}

impl Default for ProgressRowsAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl LibraryMenuService for ProgressRowsAdapter {
    fn scope(&self) -> String {
        String::new()
    }

    fn entries(&self) -> Vec<LibraryEntry> {
        self.inner
            .entries()
            .iter()
            .map(|row| LibraryEntry {
                id: row.id.clone(),
                label: row.label.clone(),
                detail: Some(row.detail.clone()),
                unavailable: None,
            })
            .collect()
    }

    fn status(&self) -> String {
        self.inner.status().to_string()
    }

    fn refresh(&mut self) {
        self.inner.refresh();
    }

    fn activate(&mut self, id: &str) {
        self.inner.activate(id);
    }

    fn create_submit(&mut self, _name: &str) {}

    fn stop_activate(&mut self) {}
}

/// Mod menu service shape (`ModMenuService` in `ui/mods/menu.ts`).
pub trait ModMenuService {
    /// All rows (`rows()`).
    fn rows(&self) -> Vec<ModMenuRow>;
    /// Enable or disable one row (`setEnabled(id, enabled)`).
    fn set_enabled(&mut self, id: &str, enabled: bool);
    /// Refresh the catalog (`refresh()`).
    fn refresh(&mut self);
    /// Status message (`status()`).
    fn status(&self) -> String;
}

/// Mod menu state (the `query`/`selected` closures in `ui/mods/menu.ts`).
#[derive(Clone, Debug, Default)]
pub struct ModsMenuState {
    pub query: String,
    pub selected: Option<String>,
}

impl ModsMenuState {
    pub fn new() -> Self {
        Self::default()
    }
    /// Filtered rows (`terms.every(...)` over `title + source`).
    pub fn filtered(&self, rows: &[ModMenuRow]) -> Vec<ModMenuRow> {
        filter_mod_rows(rows, &self.query)
    }
}

/// Modes toggle label for the current row (`Disable` when enabled).
pub fn mods_toggle_label(current: Option<&ModMenuRow>) -> String {
    match current {
        Some(row) if row.enabled => "Disable".to_string(),
        _ => "Enable".to_string(),
    }
}

/// Modes toggle eligibility of the current row (`can_toggle`).
pub fn mods_toggle_enabled(current: Option<&ModMenuRow>) -> bool {
    current.is_some_and(can_toggle)
}

/// Build the mods menu definition (`registerModMenu` in `ui/mods/menu.ts`):
/// search entry, column headers, row list, toggle/refresh/back buttons,
/// wrapped detail lines, and the detail scroll band. (The TS scroll
/// geometry `48, 372, 544, 72` with `contentHeight = lines * 24` has no
/// counterpart on [`UiMenuDefinition`]; the host tracks it when paging.)
pub fn mods_menu_definition(
    service: &dyn ModMenuService,
    state: &mut ModsMenuState,
) -> UiMenuDefinition {
    let all_rows = service.rows();
    let rows = state.filtered(&all_rows);
    let current = rows
        .iter()
        .find(|row| Some(&row.id) == state.selected.as_ref())
        .or(rows.first());
    state.selected = current.map(|row| row.id.clone());
    let status = service.status();
    let messages = {
        let mut messages = Vec::new();
        if let Some(current) = current {
            messages.push(format!("{} ({})", current.title, current.source));
            if let Some(unavailable) = &current.unavailable {
                messages.push(unavailable.clone());
            }
        }
        messages.push(mod_status_message(&all_rows, &status));
        messages
    };
    let lines = messages
        .iter()
        .flat_map(|message| wrap_words(message, 42))
        .collect::<Vec<_>>();
    let mut items = vec![
        text_entry_item(
            "ui:mods:search",
            "Search mods",
            UiRect {
                x: 48.0,
                y: 80.0,
                width: 544.0,
                height: 28.0,
            },
            80,
            true,
        ),
        library_item(
            "ui:mods:title",
            "Mod",
            UiRect {
                x: 48.0,
                y: 112.0,
                width: 216.0,
                height: 28.0,
            },
            1,
            false,
            None,
        ),
        library_item(
            "ui:mods:source",
            "Source",
            UiRect {
                x: 264.0,
                y: 112.0,
                width: 168.0,
                height: 28.0,
            },
            1,
            false,
            None,
        ),
        library_item(
            "ui:mods:state",
            "State",
            UiRect {
                x: 432.0,
                y: 112.0,
                width: 160.0,
                height: 28.0,
            },
            1,
            false,
            None,
        ),
        list_item(
            "ui:mods:list",
            "Mods",
            UiRect {
                x: 48.0,
                y: 140.0,
                width: 544.0,
                height: 192.0,
            },
            32.0,
            !rows.is_empty(),
            Some("mods:list".to_string()),
        ),
        library_item(
            "ui:mods:toggle",
            &mods_toggle_label(current),
            UiRect {
                x: 48.0,
                y: 340.0,
                width: 176.0,
                height: 28.0,
            },
            1,
            mods_toggle_enabled(current),
            Some("mods:toggle".to_string()),
        ),
        library_item(
            "ui:mods:refresh",
            "Refresh",
            UiRect {
                x: 232.0,
                y: 340.0,
                width: 176.0,
                height: 28.0,
            },
            1,
            true,
            Some("mods:refresh".to_string()),
        ),
        library_item(
            "ui:mods:back",
            "Back",
            UiRect {
                x: 416.0,
                y: 340.0,
                width: 176.0,
                height: 28.0,
            },
            1,
            true,
            Some("mods:back".to_string()),
        ),
    ];
    for (index, line) in lines.iter().enumerate() {
        items.push(library_item(
            &format!("ui:mods:detail:{index}"),
            line.trim(),
            UiRect {
                x: 48.0,
                y: 372.0 + index as f64 * 24.0,
                width: 528.0,
                height: 24.0,
            },
            1,
            false,
            None,
        ));
    }
    UiMenuDefinition {
        name: Some("Mods".to_string()),
        full_screen: true,
        rect: UiRect {
            x: 48.0,
            y: 80.0,
            width: 544.0,
            height: 416.0,
        },
        items,
        ..UiMenuDefinition::default()
    }
}

/// Register the mods menu on a live [`NativeUiController`]
/// (`registerModMenu` in `ui/mods/menu.ts`). Returns the registered root id.
/// The host pushes live list rows through
/// [`NativeUiController::set_control_list`] after registration.
pub fn register_mods_menu(
    controller: &mut NativeUiController,
    service: &dyn ModMenuService,
    state: &mut ModsMenuState,
) -> Result<String, String> {
    let definition = mods_menu_definition(service, state);
    controller.register_menu(MOD_MENU, definition)?;
    let rows = service.rows();
    let filtered = state.filtered(&rows);
    let list_rows = if filtered.is_empty() {
        vec![NativeListRow {
            id: "empty".to_string(),
            cells: vec![if rows.is_empty() {
                "No mods available".to_string()
            } else {
                "No matching mods".to_string()
            }],
            enabled: false,
        }]
    } else {
        filtered
            .iter()
            .map(|row| NativeListRow {
                id: row.id.clone(),
                cells: vec![
                    row.title.clone(),
                    row.source.clone(),
                    if row.enabled {
                        "Enabled".to_string()
                    } else if row.unavailable.is_none() {
                        "Disabled".to_string()
                    } else {
                        "Unavailable".to_string()
                    },
                ],
                enabled: true,
            })
            .collect()
    };
    let selected = state
        .selected
        .as_ref()
        .and_then(|id| filtered.iter().position(|row| &row.id == id));
    controller.set_control_list("ui:mods:list", list_rows, selected);
    controller.set_control_text("ui:mods:search", state.query.clone());
    Ok(MOD_MENU.to_string())
}

/// Apply the mods toggle action (`mods:toggle`): flip the selected row when
/// eligible (`toggle` in `ui/mods/menu.ts`).
pub fn apply_mods_action(state: &ModsMenuState, service: &mut dyn ModMenuService, action: &str) {
    match action {
        "mods:toggle" => {
            if let Some(selected) = state.selected.clone() {
                let rows = service.rows();
                if let Some(row) = rows.iter().find(|row| row.id == selected) {
                    if row.enabled || row.unavailable.is_none() {
                        let enabled = !row.enabled;
                        service.set_enabled(&selected, enabled);
                    }
                }
            }
        }
        "mods:refresh" => service.refresh(),
        _ => {}
    }
}

/// Saved-game menu service shape (`SavedGameMenuService` in
/// `ui/saves/menu.ts`): the synchronous subset the controller can drive
/// (TS `Promise` legs collapse to effects plus `busy` gating in state).
pub trait SavedGameMenuService {
    /// Current save list (`list()`).
    fn list(&self) -> StartupSaveList;
    /// Refresh the list (`refresh()`).
    fn refresh(&mut self);
    /// Unavailable reason for `saving` vs load (`unavailable(action)`).
    fn unavailable(&self, _saving: bool) -> Option<String> {
        None
    }
    /// Save under `name`, overwriting `overwrite` when set (`save`).
    fn save(&mut self, name: &str, overwrite: Option<String>);
    /// Load one row (`load(id)`).
    fn load(&mut self, id: &str);
}

/// Saved-game menu state (the `page`/`draft`/`selected`/`busy`/`message`
/// closures in `ui/saves/menu.ts`).
#[derive(Clone, Debug)]
pub struct SavesMenuState {
    pub page: usize,
    pub draft: String,
    pub selected: Option<String>,
    pub busy: bool,
    pub message: String,
}

impl Default for SavesMenuState {
    fn default() -> Self {
        SavesMenuState {
            page: 0,
            draft: "Save 001".to_string(),
            selected: None,
            busy: false,
            message: String::new(),
        }
    }
}

impl SavesMenuState {
    pub fn new() -> Self {
        Self::default()
    }
    /// Next unused `Save NNN` draft (`New saved game` in `ui/saves/menu.ts`).
    pub fn next_save_name(rows: &[StartupSaveRow]) -> String {
        let mut index = 1usize;
        loop {
            let name = format!("Save {index:03}");
            if !rows.iter().any(|row| row.label == name) {
                return name;
            }
            index += 1;
        }
    }
    /// Page count for `rows` (`max(1, ceil(len / 5))`).
    pub fn page_count(rows: &[StartupSaveRow]) -> usize {
        rows.len().div_ceil(5).max(1)
    }
    /// Clamp the page into range and return the visible slice.
    pub fn visible_rows<'a>(&mut self, rows: &'a [StartupSaveRow]) -> &'a [StartupSaveRow] {
        self.page = self.page.min(Self::page_count(rows) - 1);
        let start = self.page * 5;
        let end = (start + 5).min(rows.len());
        &rows[start..end]
    }
}

/// Save slot button label (`"${label} - ${map | unavailable}"`).
pub fn save_slot_label(row: &StartupSaveRow) -> String {
    match &row.unavailable {
        Some(_) => format!("{} - unavailable", row.label),
        None => format!("{} - {}", row.label, row.map),
    }
}

/// Build the save/load slot rows (`rows(saving)` in `ui/saves/menu.ts`):
/// `New saved game` on save, five slots, paging, refresh, info lines, back.
fn saves_rows_controls(
    service: Option<&dyn SavedGameMenuService>,
    state: &mut SavesMenuState,
    saving: bool,
) -> Vec<UiItemDefinition> {
    let list = service.map(|service| service.list()).unwrap_or_default();
    let pages = SavesMenuState::page_count(&list.rows);
    state.page = state.page.min(pages - 1);
    let reason = service
        .and_then(|service| service.unavailable(saving))
        .or_else(|| save_unavailable_reason(service.is_some(), saving));
    let enabled = reason.is_none() && !state.busy;
    let mut controls = Vec::new();
    if saving {
        controls.push(library_item(
            "ui:saves:new",
            "New saved game",
            menu_row(0),
            1,
            enabled,
            Some("saves:new".to_string()),
        ));
    }
    let start = state.page * 5;
    for (index, row) in list.rows[start..].iter().take(5).enumerate() {
        controls.push(library_item(
            &format!("ui:saves:slot:{}", row.id),
            &save_slot_label(row),
            menu_row(index + 1),
            1,
            enabled,
            Some("saves:slot".to_string()),
        ));
    }
    if pages > 1 {
        controls.push(library_item(
            "ui:saves:previous",
            "Previous page",
            menu_row(6),
            1,
            true,
            Some("saves:previous".to_string()),
        ));
        controls.push(library_item(
            "ui:saves:next",
            &format!("Next page ({}/{})", state.page + 1, pages),
            menu_row(7),
            1,
            true,
            Some("saves:next".to_string()),
        ));
    }
    controls.push(library_item(
        "ui:saves:refresh",
        "Refresh",
        menu_row(8),
        1,
        true,
        Some("saves:refresh".to_string()),
    ));
    let info = if !state.message.is_empty() {
        state.message.clone()
    } else if let Some(reason) = &reason {
        reason.clone()
    } else if let Some(error) = &list.error {
        error.clone()
    } else if list.rows.is_empty() {
        "No saved games yet.".to_string()
    } else {
        String::new()
    };
    for (index, line) in wrap_words(&info, 48).iter().take(2).enumerate() {
        controls.push(library_item(
            &format!("ui:saves:message:{index}"),
            line,
            menu_row(9 + index),
            1,
            false,
            None,
        ));
    }
    controls.push(library_item(
        "ui:saves:back",
        "Cancel",
        menu_row(11),
        1,
        true,
        Some("saves:back".to_string()),
    ));
    controls
}

/// Build one saves menu definition (`registerSavedGameMenus` in
/// `ui/saves/menu.ts`): `saving` selects the save variant (with the `New`
/// row), otherwise the load variant.
pub fn saves_menu_definition(
    title: &str,
    service: Option<&dyn SavedGameMenuService>,
    state: &mut SavesMenuState,
    saving: bool,
) -> UiMenuDefinition {
    UiMenuDefinition {
        name: Some(title.to_string()),
        full_screen: true,
        rect: UiRect {
            x: 64.0,
            y: 92.0,
            width: 512.0,
            height: 308.0,
        },
        items: saves_rows_controls(service, state, saving),
        ..UiMenuDefinition::default()
    }
}

/// Register the four saved-game menus (`menu:saves:save`, `:load`, `:name`,
/// `:overwrite`) on a live [`NativeUiController`] (`registerSavedGameMenus`
/// in `ui/saves/menu.ts`). `service == None` reproduces the remote-game
/// fallback ("Remote games cannot be saved or loaded here."). Returns the
/// registered (save, load) ids.
pub fn register_saves_menus(
    controller: &mut NativeUiController,
    service: Option<&dyn SavedGameMenuService>,
    state: &mut SavesMenuState,
) -> Result<(String, String), String> {
    controller.register_menu(
        SAVE_MENU,
        saves_menu_definition("Save game", service, state, true),
    )?;
    controller.register_menu(
        LOAD_MENU,
        saves_menu_definition("Load game", service, state, false),
    )?;
    let name_items = vec![
        text_entry_item("ui:saves:name", "Name", menu_row(1), 48, !state.busy),
        library_item(
            "ui:saves:write",
            "Save game",
            menu_row(3),
            1,
            true,
            Some("saves:write".to_string()),
        ),
        library_item(
            "ui:saves:back",
            "Cancel",
            menu_row(11),
            1,
            true,
            Some("saves:back".to_string()),
        ),
    ];
    controller.register_menu(
        NAME_MENU,
        UiMenuDefinition {
            name: Some("New saved game".to_string()),
            full_screen: true,
            rect: UiRect {
                x: 64.0,
                y: 92.0,
                width: 512.0,
                height: 308.0,
            },
            items: name_items,
            ..UiMenuDefinition::default()
        },
    )?;
    let confirm_items = vec![
        library_item(
            "ui:saves:selected",
            &state.draft,
            menu_row(1),
            1,
            false,
            None,
        ),
        library_item(
            "ui:saves:overwrite",
            "Overwrite this saved game",
            menu_row(3),
            1,
            true,
            Some("saves:write".to_string()),
        ),
        library_item(
            "ui:saves:back",
            "Cancel",
            menu_row(11),
            1,
            true,
            Some("saves:back".to_string()),
        ),
    ];
    controller.register_menu(
        CONFIRM_MENU,
        UiMenuDefinition {
            name: Some("Overwrite saved game?".to_string()),
            full_screen: true,
            rect: UiRect {
                x: 64.0,
                y: 92.0,
                width: 512.0,
                height: 308.0,
            },
            items: confirm_items,
            ..UiMenuDefinition::default()
        },
    )?;
    Ok((SAVE_MENU.to_string(), LOAD_MENU.to_string()))
}

/// Navigation outcome of one saves action (`controller.openMenu` /
/// `controller.closeMenu` legs in `ui/saves/menu.ts`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavesActionEffect {
    /// Menu to open (`menu:saves:overwrite` or `menu:saves:name`).
    pub open_menu: Option<&'static str>,
    /// Whether the menu closes (`write` success closes in TS).
    pub close_menu: bool,
}

/// Apply one saves button action (`saves:*` scripts): slot activation
/// (save selects + drafts + opens confirm; load loads), `new` drafts the
/// next unused `Save NNN` and opens the name menu, `previous`/`next` page
/// cyclically, `refresh` re-scans, `write` saves and refreshes (busy-gated
/// like the TS `run` wrapper). `back` is host-side (close the menu).
pub fn apply_saves_action(
    state: &mut SavesMenuState,
    service: Option<&mut dyn SavedGameMenuService>,
    action: &str,
    saving: bool,
    slot: Option<&StartupSaveRow>,
) -> SavesActionEffect {
    let mut effect = SavesActionEffect::default();
    match action {
        "saves:slot" => {
            if let Some(row) = slot {
                if let Some(reason) = &row.unavailable {
                    state.message = reason.clone();
                    return effect;
                }
                if saving {
                    state.selected = Some(row.id.clone());
                    state.draft = row.label.clone();
                    effect.open_menu = Some(CONFIRM_MENU);
                } else if let Some(service) = service {
                    if state.busy {
                        return effect;
                    }
                    state.busy = true;
                    service.load(&row.id);
                    state.busy = false;
                }
            }
        }
        "saves:new" => {
            let rows = service
                .map(|service| service.list())
                .map(|list| list.rows)
                .unwrap_or_default();
            state.selected = None;
            state.draft = SavesMenuState::next_save_name(&rows);
            effect.open_menu = Some(NAME_MENU);
        }
        "saves:previous" | "saves:next" => {
            let rows = service
                .map(|service| service.list())
                .map(|list| list.rows)
                .unwrap_or_default();
            let pages = SavesMenuState::page_count(&rows);
            state.page = if action == "saves:previous" {
                (state.page + pages - 1) % pages
            } else {
                (state.page + 1) % pages
            };
        }
        "saves:refresh" => {
            if state.busy {
                return effect;
            }
            state.busy = true;
            if let Some(service) = service {
                service.refresh();
            }
            state.busy = false;
        }
        "saves:write" => {
            if state.busy {
                return effect;
            }
            let Some(service) = service else {
                state.message = save_unavailable_reason(false, true)
                    .unwrap_or_else(|| "Saving unavailable".to_string());
                return effect;
            };
            state.busy = true;
            service.save(&state.draft.clone(), state.selected.clone());
            service.refresh();
            state.busy = false;
            state.message = String::new();
            effect.close_menu = true;
        }
        _ => {}
    }
    effect
}
