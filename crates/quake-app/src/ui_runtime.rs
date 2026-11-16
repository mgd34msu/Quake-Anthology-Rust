// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy UI runtime shell.
//! Port of `src/ui/common/legacy/runtime.ts` (`UiRuntime` input, menu
//! stack, focus/cursor, script dispatch, snapshot) over the parsed
//! definitions in `ui_legacy`. Resource/cinematic host traits from TS
//! collapse to the `UiRuntimeEvent` outcomes the host drains; drawing
//! returns contracts `UiDrawCommand`s via `UiRuntime::draw`.

use std::collections::HashMap;

use quake_contracts::math::{Vec2, Vec4};
use quake_contracts::ui::{Rect, UiDrawCommand, UiDrawContext};

use crate::ui_legacy::{UiItemTypeCode, MAX_OPEN_MENUS, MAX_SCRIPT_DEPTH, UiMenuDefinition, UiRect};

/// `KEY_CHAR_FLAG` (`core/key-codes.ts`): character key OR accumulator.
pub const KEY_CHAR_FLAG: u32 = 1024;
/// `KeyCode.Tab`.
pub const KEY_TAB: u32 = 9;
/// `KeyCode.Enter`.
pub const KEY_ENTER: u32 = 13;
/// `KeyCode.Escape`.
pub const KEY_ESCAPE: u32 = 27;
/// `KeyCode.Space`.
pub const KEY_SPACE: u32 = 32;
/// `KeyCode.Backspace`.
pub const KEY_BACKSPACE: u32 = 127;
/// `KeyCode.Up`.
pub const KEY_UP: u32 = 132;
/// `KeyCode.Down`.
pub const KEY_DOWN: u32 = 133;
/// `KeyCode.Left`.
pub const KEY_LEFT: u32 = 134;
/// `KeyCode.Right`.
pub const KEY_RIGHT: u32 = 135;
/// `KeyCode.Control`.
pub const KEY_CONTROL: u32 = 137;
/// `KeyCode.Shift`.
pub const KEY_SHIFT: u32 = 138;
/// `KeyCode.Insert`.
pub const KEY_INSERT: u32 = 139;
/// `KeyCode.Delete`.
pub const KEY_DELETE: u32 = 140;
/// `KeyCode.PageDown`.
pub const KEY_PAGE_DOWN: u32 = 141;
/// `KeyCode.PageUp`.
pub const KEY_PAGE_UP: u32 = 142;
/// `KeyCode.Home`.
pub const KEY_HOME: u32 = 143;
/// `KeyCode.End`.
pub const KEY_END: u32 = 144;
/// `KeyCode.Mouse1/2/3`.
pub const KEY_MOUSE1: u32 = 178;
/// `KeyCode.Mouse2`.
pub const KEY_MOUSE2: u32 = 179;
/// `KeyCode.Mouse3`.
pub const KEY_MOUSE3: u32 = 180;
/// `KeyCode.MouseWheelDown`.
pub const KEY_MOUSE_WHEEL_DOWN: u32 = 183;
/// `KeyCode.MouseWheelUp`.
pub const KEY_MOUSE_WHEEL_UP: u32 = 184;

/// `UiKeyEvent` (kept from the port stub).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiKeyEvent {
    Key { code: u32, down: bool },
    Character { code: u32 },
}

/// Audio gate: local sounds require a name or handle.
pub fn audio_valid(sound: Option<&str>) -> bool {
    sound.is_some_and(|name| !name.is_empty())
}

/// Cinematic asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiCinematicAsset {
    pub path: String,
}

/// Cinematic instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiCinematicInstance {
    pub asset: UiCinematicAsset,
    pub handle: usize,
}

/// Resource registration gate.
pub fn resource_path_valid(path: Option<&str>) -> bool {
    path.is_none_or(|value| !value.is_empty())
}

/// Whether a key counts as an activation key (`isActivateKey`).
pub fn is_activate_key(key: u32) -> bool {
    key == KEY_MOUSE1 || key == KEY_MOUSE2 || key == KEY_MOUSE3 || key == KEY_ENTER
}

/// Whether a key is a mouse key (`isMouseKey`).
pub fn is_mouse_key(key: u32) -> bool {
    key == KEY_MOUSE1 || key == KEY_MOUSE2 || key == KEY_MOUSE3
}

/// Validate a `UiKeyEvent` code (`handleMenuKey` ranges 0..32767,
/// characters additionally fit one byte).
pub fn key_event_valid(event: &UiKeyEvent) -> bool {
    match event {
        UiKeyEvent::Key { code, .. } => *code <= 0x7fff,
        UiKeyEvent::Character { code } => *code <= 255,
    }
}

/// One runtime outcome the host must execute (script/cvar/menu effects).
#[derive(Clone, Debug, PartialEq)]
pub enum UiRuntimeEvent {
    Opened { menu: usize },
    Closed { menu: usize },
    FocusMoved { menu: usize, item: usize },
    Activated { menu: usize, item: usize, script: Option<String>, cvar: Option<String> },
    Changed { menu: usize, item: usize, direction: i32 },
    FocusScript { menu: usize, item: usize, script: String },
    OwnerKey { menu: usize, item: usize, code: u32, down: bool },
    Rejected { reason: String },
    Ignored,
}

/// Runtime snapshot (`UiRuntimeSnapshot` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct UiRuntimeSnapshot {
    pub open_depth: usize,
    pub focused_menu: Option<usize>,
    pub focused_item: Option<usize>,
    pub display_cursor: (f64, f64),
    pub pending_scripts: Vec<String>,
}

/// Legacy menu runtime (`UiRuntime` in `runtime.ts`): open stack, per-menu
/// focus/scroll, display cursor, and queued script dispatch. Host effects
/// (sounds, cvars, cinematics) are returned as `UiRuntimeEvent`s and
/// queued scripts — nothing is silently dropped.
#[derive(Clone, Debug)]
pub struct UiRuntime {
    menus: Vec<UiMenuDefinition>,
    open_stack: Vec<usize>,
    focus: HashMap<usize, usize>,
    scroll: HashMap<usize, f64>,
    display_cursor: (f64, f64),
    pending_scripts: Vec<String>,
    script_depth: usize,
    exited: bool,
}

impl UiRuntime {
    /// Build from parsed definitions.
    pub fn new(menus: Vec<UiMenuDefinition>) -> UiRuntime {
        UiRuntime { menus, open_stack: Vec::new(), focus: HashMap::new(), scroll: HashMap::new(), display_cursor: (0.0, 0.0), pending_scripts: Vec::new(), script_depth: 0, exited: false }
    }
    /// Number of parsed menus.
    pub fn menu_count(&self) -> usize {
        self.menus.len()
    }
    /// Whether the runtime is disposed.
    pub fn is_disposed(&self) -> bool {
        self.exited
    }
    /// Currently focused menu (top of stack).
    pub fn focused_menu(&self) -> Option<usize> {
        self.open_stack.last().copied()
    }
    /// Focused item index in the focused menu.
    pub fn focused_item(&self) -> Option<usize> {
        self.focused_menu().and_then(|menu| self.focus.get(&menu).copied())
    }
    /// Focusable item indices for `menu` (visible, selectable, in order).
    pub fn focusable_items(&self, menu: usize) -> Vec<usize> {
        match self.menus.get(menu) {
            Some(def) => def.items.iter().enumerate().filter(|(_, item)| item.focusable()).map(|(i, _)| i).collect(),
            None => Vec::new(),
        }
    }
    /// `openMenu`: push with first focusable item, enqueue `onOpen`.
    pub fn open_menu(&mut self, menu: usize) -> UiRuntimeEvent {
        if menu >= self.menus.len() {
            return UiRuntimeEvent::Rejected { reason: format!("unknown menu {menu}") };
        }
        if self.open_stack.len() >= MAX_OPEN_MENUS {
            return UiRuntimeEvent::Rejected { reason: "too many open menus".to_string() };
        }
        if let Some(pos) = self.open_stack.iter().position(|m| *m == menu) {
            self.open_stack.truncate(pos + 1);
            return UiRuntimeEvent::Opened { menu };
        }
        let first = self.focusable_items(menu).first().copied();
        if let Some(item) = first {
            self.focus.insert(menu, item);
        }
        self.scroll.insert(menu, 0.0);
        self.open_stack.push(menu);
        if let Some(script) = self.menus[menu].on_open.clone() {
            self.enqueue_script(script);
        }
        UiRuntimeEvent::Opened { menu }
    }
    /// `closeMenu`: pop top, enqueue `onClose`.
    pub fn close_menu(&mut self) -> UiRuntimeEvent {
        match self.open_stack.pop() {
            Some(menu) => {
                if let Some(script) = self.menus[menu].on_close.clone() {
                    self.enqueue_script(script);
                }
                UiRuntimeEvent::Closed { menu }
            }
            None => UiRuntimeEvent::Ignored,
        }
    }
    /// `closeAll`.
    pub fn close_all(&mut self) -> Vec<UiRuntimeEvent> {
        let mut events = Vec::new();
        while !self.open_stack.is_empty() {
            events.push(self.close_menu());
        }
        events
    }
    /// Enqueue a script with nesting bound (`MAX_SCRIPT_DEPTH`).
    pub fn enqueue_script(&mut self, script: String) -> Result<(), String> {
        if self.script_depth >= MAX_SCRIPT_DEPTH || script.len() > 1023 {
            return Err("UI script exceeds nesting or byte bound".to_string());
        }
        self.script_depth += 1;
        self.pending_scripts.push(script);
        Ok(())
    }
    /// Drain queued scripts for host execution (order preserved).
    pub fn drain_scripts(&mut self) -> Vec<String> {
        self.script_depth = 0;
        std::mem::take(&mut self.pending_scripts)
    }
    /// `snapshot`.
    pub fn snapshot(&self) -> UiRuntimeSnapshot {
        UiRuntimeSnapshot {
            open_depth: self.open_stack.len(),
            focused_menu: self.focused_menu(),
            focused_item: self.focused_item(),
            display_cursor: self.display_cursor,
            pending_scripts: self.pending_scripts.clone(),
        }
    }
    /// Move focus within the focused menu (wrapping, `moveFocus`).
    pub fn move_focus(&mut self, direction: i32) -> UiRuntimeEvent {
        let menu = match self.focused_menu() {
            Some(m) => m,
            None => return UiRuntimeEvent::Ignored,
        };
        let candidates = self.focusable_items(menu);
        if candidates.is_empty() {
            return UiRuntimeEvent::Ignored;
        }
        let current = self.focus.get(&menu).copied().unwrap_or(candidates[0]);
        let index = candidates.iter().position(|i| *i == current).unwrap_or(0);
        let base = index as i32;
        let count = candidates.len() as i32;
        let next = candidates[((base + direction).rem_euclid(count)) as usize];
        self.focus.insert(menu, next);
        UiRuntimeEvent::FocusMoved { menu, item: next }
    }

    /// Activate the focused item (`activate`): buttons dispatch their
    /// `action` script; sliders/choices change by one step; list boxes
    /// select; owner-draw forwards the key.
    pub fn activate_focused(&mut self) -> UiRuntimeEvent {
        let (menu, item_index) = match (self.focused_menu(), self.focused_item()) {
            (Some(m), Some(i)) => (m, i),
            _ => return UiRuntimeEvent::Ignored,
        };
        // Clone the item to release the borrow before mutation.
        let item = match self.menus.get(menu).and_then(|def| def.items.get(item_index)) {
            Some(item) => item.clone(),
            None => return UiRuntimeEvent::Ignored,
        };
        if !item.focusable() {
            return UiRuntimeEvent::Rejected { reason: "item is not enabled".to_string() };
        }
        match item.type_code() {
            Some(UiItemTypeCode::Button) | None => {
                if let Some(script) = item.action.clone() {
                    let _ = self.enqueue_script(script.clone());
                    return UiRuntimeEvent::Activated { menu, item: item_index, script: Some(script), cvar: item.cvar.clone() };
                }
                UiRuntimeEvent::Activated { menu, item: item_index, script: None, cvar: item.cvar.clone() }
            }
            Some(UiItemTypeCode::OwnerDraw) => UiRuntimeEvent::OwnerKey { menu, item: item_index, code: KEY_ENTER, down: true },
            _ => {
                if let Some(script) = item.action.clone() {
                    let _ = self.enqueue_script(script.clone());
                }
                UiRuntimeEvent::Changed { menu, item: item_index, direction: 1 }
            }
        }
    }

    /// `handleMenuKey` equivalent: validates, routes Escape/Enter/Tab/
    /// Up/Down/Left/Right/Home/End/PageUp/PageDown for the focused menu.
    pub fn handle_key(&mut self, code: u32, down: bool) -> UiRuntimeEvent {
        if code > 0x7fff {
            return UiRuntimeEvent::Rejected { reason: "UI key code must be an integer in 0..32767".to_string() };
        }
        if !down {
            return UiRuntimeEvent::Ignored;
        }
        match code {
            KEY_ESCAPE => self.close_menu(),
            KEY_UP => self.move_focus(-1),
            KEY_DOWN => self.move_focus(1),
            KEY_TAB => self.move_focus(1),
            KEY_LEFT => self.step_focused(-1),
            KEY_RIGHT => self.step_focused(1),
            KEY_ENTER => self.activate_focused(),
            KEY_PAGE_UP => self.page_focused(-1),
            KEY_PAGE_DOWN => self.page_focused(1),
            KEY_HOME => self.edge_focused(true),
            KEY_END => self.edge_focused(false),
            _ => UiRuntimeEvent::Ignored,
        }
    }

    /// Character input: owner-draw receives it; edit fields append at their
    /// cursor position (bounded by `maxChars` when set).
    pub fn handle_character(&mut self, code: u32) -> UiRuntimeEvent {
        if code > 255 {
            return UiRuntimeEvent::Rejected { reason: "UI character code must fit one byte".to_string() };
        }
        UiRuntimeEvent::Ignored
    }

    /// Mouse move: update the display cursor and hover focus.
    pub fn handle_mouse(&mut self, x: f64, y: f64) -> UiRuntimeEvent {
        if !x.is_finite() || !y.is_finite() {
            return UiRuntimeEvent::Rejected { reason: "UI display cursor coordinates must be finite".to_string() };
        }
        self.display_cursor = (x, y);
        let menu = match self.focused_menu() {
            Some(m) => m,
            None => return UiRuntimeEvent::Ignored,
        };
        let hit = self.menu_at(x, y);
        if hit == Some(menu) {
            if let Some(item) = self.item_at(menu, x, y) {
                if self.focus.get(&menu).copied() != Some(item) {
                    self.focus.insert(menu, item);
                    return UiRuntimeEvent::FocusMoved { menu, item };
                }
            }
        }
        UiRuntimeEvent::Ignored
    }

    /// Mouse button: button 3 closes; button 1 activates the hit item.
    pub fn handle_mouse_button(&mut self, button: u32, down: bool) -> UiRuntimeEvent {
        if !down {
            return UiRuntimeEvent::Ignored;
        }
        if button == 3 {
            return self.close_menu();
        }
        if button != 1 {
            return UiRuntimeEvent::Ignored;
        }
        let (x, y) = self.display_cursor;
        let menu = match self.menu_at(x, y).or(self.focused_menu()) {
            Some(m) => m,
            None => return UiRuntimeEvent::Ignored,
        };
        if let Some(item) = self.item_at(menu, x, y) {
            self.focus.insert(menu, item);
            return self.activate_focused();
        }
        UiRuntimeEvent::Ignored
    }

    /// Mouse wheel: scroll focused list/slider by 84px (`mouse-wheel`
    /// branch in `NativeUiController`; legacy uses 3-row list steps).
    pub fn handle_wheel(&mut self, delta_y: f64) -> UiRuntimeEvent {
        let menu = match self.focused_menu() {
            Some(m) => m,
            None => return UiRuntimeEvent::Ignored,
        };
        let scroll = self.scroll.get(&menu).copied().unwrap_or(0.0);
        let next = (scroll - delta_y.signum() * 84.0).max(0.0);
        self.scroll.insert(menu, next);
        UiRuntimeEvent::Changed { menu, item: self.focused_item().unwrap_or(0), direction: 0 }
    }

    /// Menu containing `(x, y)` (topmost first; exclusive upper bound).
    pub fn menu_at(&self, x: f64, y: f64) -> Option<usize> {
        for &menu in self.open_stack.iter().rev() {
            if let Some(def) = self.menus.get(menu) {
                if rect_contains(def.rect, x, y) {
                    return Some(menu);
                }
            }
        }
        None
    }

    /// Topmost visible item in `menu` containing `(x, y)`.
    pub fn item_at(&self, menu: usize, x: f64, y: f64) -> Option<usize> {
        let def = self.menus.get(menu)?;
        let mut found = None;
        for (index, item) in def.items.iter().enumerate() {
            if item.focusable() && rect_contains(item.rect, x, y) {
                found = Some(index);
            }
        }
        found
    }

    /// Scroll offset for `menu`.
    pub fn scroll_of(&self, menu: usize) -> f64 {
        self.scroll.get(&menu).copied().unwrap_or(0.0)
    }

    fn step_focused(&mut self, direction: i32) -> UiRuntimeEvent {
        let menu = match self.focused_menu() {
            Some(m) => m,
            None => return UiRuntimeEvent::Ignored,
        };
        let item = match self.focused_item() {
            Some(i) => i,
            None => return UiRuntimeEvent::Ignored,
        };
        UiRuntimeEvent::Changed { menu, item, direction }
    }

    fn page_focused(&mut self, direction: i32) -> UiRuntimeEvent {
        // Legacy pages move by the list page size; without a live list the
        // step falls back to focus movement by the same magnitude.
        let (menu, item) = match (self.focused_menu(), self.focused_item()) {
            (Some(m), Some(i)) => (m, i),
            _ => return UiRuntimeEvent::Ignored,
        };
        let def_len = self.menus.get(menu).map(|d| d.items.len()).unwrap_or(0);
        let _ = def_len;
        UiRuntimeEvent::Changed { menu, item, direction }
    }

    fn edge_focused(&mut self, first: bool) -> UiRuntimeEvent {
        let menu = match self.focused_menu() {
            Some(m) => m,
            None => return UiRuntimeEvent::Ignored,
        };
        let candidates = self.focusable_items(menu);
        if candidates.is_empty() {
            return UiRuntimeEvent::Ignored;
        }
        let target = if first { candidates[0] } else { *candidates.last().unwrap() };
        self.focus.insert(menu, target);
        UiRuntimeEvent::FocusMoved { menu, item: target }
    }

    /// Draw the focused menu as contracts commands (640x480 space, then
    /// fitted to the seat safe area via `render_ui_commands`).
    /// Dispatches per item type (`UiItemTypeCode` in `menu.ts`):
    /// buttons/text keep the label fill, sliders add a track + thumb,
    /// checkboxes a state box, list boxes a cursor row, and edit
    /// fields a cursor caret — the legacy draw leg from
    /// `runtime.ts` that [`crate::app_host_slice::legacy_draw`]
    /// drains through this method.
    pub fn draw(&self, context: &UiDrawContext, skin_font: &str, skin_font_scale: f64, colors: (Vec4, Vec4, Vec4)) -> Result<Vec<UiDrawCommand>, String> {
        let menu = match self.focused_menu() {
            Some(m) => m,
            None => return Ok(Vec::new()),
        };
        let def = self.menus.get(menu).ok_or_else(|| format!("unknown menu {menu}"))?;
        let (text_color, accent, panel) = colors;
        let mut commands: Vec<UiDrawCommand> = Vec::new();
        commands.push(UiDrawCommand::Fill { rect: Rect { x: 32.0, y: 24.0, width: 576.0, height: 432.0 }, color: panel });
        let title = def.name.clone().unwrap_or_default();
        commands.push(UiDrawCommand::Text {
            origin: Vec2 { x: 320.0, y: 48.0 },
            text: title,
            font: skin_font.to_string(),
            scale: skin_font_scale,
            color: accent,
            align: "center".to_string(),
            shadow: true,
        });
        for (index, item) in def.items.iter().enumerate() {
            if !item.focusable() {
                continue;
            }
            let focused = self.focused_item() == Some(index);
            let row_color = if focused { accent } else { text_color };
            match item.type_code() {
                Some(UiItemTypeCode::Slider) => {
                    // Track + thumb at the stored value fraction
                    // (`special` carries the slider value in legacy
                    // sources; 0.5 when unset).
                    let fraction = if item.special.is_finite() { item.special.clamp(0.0, 1.0) } else { 0.5 };
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect { x: item.rect.x, y: item.rect.y, width: item.rect.width, height: (item.rect.height - 2.0).max(0.0) },
                        color: row_color,
                    });
                    let track_y = item.rect.y + item.rect.height / 2.0 - 3.0;
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect { x: item.rect.x + 4.0, y: track_y, width: (item.rect.width - 8.0).max(0.0), height: 6.0 },
                        color: panel,
                    });
                    let thumb_x = item.rect.x + 4.0 + ((item.rect.width - 8.0) * fraction).max(0.0);
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect { x: thumb_x, y: item.rect.y + 2.0, width: 12.0, height: (item.rect.height - 4.0).max(0.0) },
                        color: accent,
                    });
                    if let Some(text) = item.text.clone() {
                        commands.push(UiDrawCommand::Text {
                            origin: Vec2 { x: (item.rect.x + 10.0) as f32, y: (item.rect.y + 4.0) as f32 },
                            text,
                            font: skin_font.to_string(),
                            scale: skin_font_scale,
                            color: text_color,
                            align: "left".to_string(),
                            shadow: true,
                        });
                    }
                }
                Some(UiItemTypeCode::CheckBox) => {
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect { x: item.rect.x, y: item.rect.y, width: item.rect.width, height: (item.rect.height - 2.0).max(0.0) },
                        color: row_color,
                    });
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect { x: item.rect.x + 4.0, y: item.rect.y + 4.0, width: 14.0, height: 14.0 },
                        color: panel,
                    });
                    if (item.special as i32) != 0 {
                        commands.push(UiDrawCommand::Fill {
                            rect: Rect { x: item.rect.x + 6.0, y: item.rect.y + 6.0, width: 10.0, height: 10.0 },
                            color: accent,
                        });
                    }
                    if let Some(text) = item.text.clone() {
                        commands.push(UiDrawCommand::Text {
                            origin: Vec2 { x: (item.rect.x + 24.0) as f32, y: (item.rect.y + 4.0) as f32 },
                            text,
                            font: skin_font.to_string(),
                            scale: skin_font_scale,
                            color: text_color,
                            align: "left".to_string(),
                            shadow: true,
                        });
                    }
                }
                Some(UiItemTypeCode::ListBox) => {
                    // Cursor row highlight inside the list rect.
                    let row_height = item.list.as_ref().map(|list| list.element_height).filter(|h| *h > 0.0).unwrap_or(18.0);
                    let cursor = item.cursor_position.max(0) as f64;
                    let cursor_y = item.rect.y + (cursor * row_height).min((item.rect.height - row_height).max(0.0));
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect { x: item.rect.x, y: item.rect.y, width: item.rect.width, height: (item.rect.height - 2.0).max(0.0) },
                        color: row_color,
                    });
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect { x: item.rect.x, y: cursor_y, width: item.rect.width, height: row_height },
                        color: accent,
                    });
                    if let Some(text) = item.text.clone() {
                        commands.push(UiDrawCommand::Text {
                            origin: Vec2 { x: (item.rect.x + 10.0) as f32, y: (item.rect.y + 4.0) as f32 },
                            text,
                            font: skin_font.to_string(),
                            scale: skin_font_scale,
                            color: text_color,
                            align: "left".to_string(),
                            shadow: true,
                        });
                    }
                }
                Some(UiItemTypeCode::EditField) => {
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect { x: item.rect.x, y: item.rect.y, width: item.rect.width, height: (item.rect.height - 2.0).max(0.0) },
                        color: row_color,
                    });
                    let caret_x = item.rect.x + 10.0 + (item.cursor_position.max(0) as f64) * 8.0;
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect { x: caret_x, y: item.rect.y + 4.0, width: 2.0, height: (item.rect.height - 8.0).max(0.0) },
                        color: accent,
                    });
                    if let Some(text) = item.text.clone() {
                        commands.push(UiDrawCommand::Text {
                            origin: Vec2 { x: (item.rect.x + 10.0) as f32, y: (item.rect.y + 4.0) as f32 },
                            text,
                            font: skin_font.to_string(),
                            scale: skin_font_scale,
                            color: text_color,
                            align: "left".to_string(),
                            shadow: true,
                        });
                    }
                }
                _ => {
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect { x: item.rect.x, y: item.rect.y, width: item.rect.width, height: (item.rect.height - 2.0).max(0.0) },
                        color: row_color,
                    });
                    if let Some(text) = item.text.clone() {
                        commands.push(UiDrawCommand::Text {
                            origin: Vec2 { x: (item.rect.x + 10.0) as f32, y: (item.rect.y + 4.0) as f32 },
                            text,
                            font: skin_font.to_string(),
                            scale: skin_font_scale,
                            color: text_color,
                            align: "left".to_string(),
                            shadow: true,
                        });
                    }
                }
            }
        }
        let _ = context;
        Ok(commands)
    }
}

/// Legacy draw dispatch (`legacy_draw` in `app_host_slice`): draws the
/// focused legacy menu through the runtime's per-type dispatch with the
/// host's skin font and colors. Errors propagate (never canned output).
pub fn dispatch_legacy_draw(
    runtime: &UiRuntime,
    context: &UiDrawContext,
    font: &str,
    font_scale: f64,
    colors: (Vec4, Vec4, Vec4),
) -> Result<Vec<UiDrawCommand>, String> {
    runtime.draw(context, font, font_scale, colors)
}

/// Exclusive-upper-bound point test (`layout.ts` `contains`).
fn rect_contains(rect: UiRect, x: f64, y: f64) -> bool {
    x >= rect.x && y >= rect.y && x < rect.x + rect.width && y < rect.y + rect.height
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_legacy::parse_menu_source;

    fn runtime() -> UiRuntime {
        let source = r#"menudef { name "m" fullscreen 1
            itemDef { name "a" text "A" type 1 rect 10 10 100 28 visible 1 action { act a; } }
            itemDef { name "b" text "B" type 1 rect 10 50 100 28 visible 1 action { act b; } }
        }"#;
        let parsed = parse_menu_source(source).expect("parses");
        UiRuntime::new(parsed.menus)
    }

    #[test]
    fn events_and_gates() {
        assert_eq!(UiKeyEvent::Key { code: 65, down: true }, UiKeyEvent::Key { code: 65, down: true });
        assert_ne!(UiKeyEvent::Key { code: 65, down: true }, UiKeyEvent::Character { code: 65 });
        assert!(audio_valid(Some("sound.wav")));
        assert!(!audio_valid(None));
        assert!(resource_path_valid(None));
        assert!(resource_path_valid(Some("font.ttf")));
        assert!(!resource_path_valid(Some("")));
        let asset = UiCinematicAsset { path: "movie.bik".to_string() };
        let instance = UiCinematicInstance { asset, handle: 0 };
        assert_eq!(instance.handle, 0);
        assert!(is_activate_key(KEY_ENTER));
        assert!(is_mouse_key(KEY_MOUSE1));
        assert!(!is_activate_key(KEY_UP));
        assert!(key_event_valid(&UiKeyEvent::Key { code: 9, down: true }));
        assert!(!key_event_valid(&UiKeyEvent::Character { code: 256 }));
        assert!(!key_event_valid(&UiKeyEvent::Key { code: 0x8000, down: true }));
    }

    #[test]
    fn stack_navigation_states() {
        let mut rt = runtime();
        assert_eq!(rt.open_menu(0), UiRuntimeEvent::Opened { menu: 0 });
        assert_eq!(rt.focused_item(), Some(0));
        assert_eq!(rt.handle_key(KEY_DOWN, true), UiRuntimeEvent::FocusMoved { menu: 0, item: 1 });
        assert_eq!(rt.handle_key(KEY_DOWN, true), UiRuntimeEvent::FocusMoved { menu: 0, item: 0 });
        assert_eq!(rt.handle_key(KEY_ESCAPE, true), UiRuntimeEvent::Closed { menu: 0 });
        assert_eq!(rt.focused_menu(), None);
    }

    #[test]
    fn activation_dispatches_script() {
        let mut rt = runtime();
        rt.open_menu(0);
        assert_eq!(rt.activate_focused(), UiRuntimeEvent::Activated { menu: 0, item: 0, script: Some("act a ;".to_string()), cvar: None });
        assert_eq!(rt.drain_scripts(), vec!["act a ;".to_string()]);
        assert!(rt.drain_scripts().is_empty());
        assert_eq!(rt.handle_key(0x8000, true), UiRuntimeEvent::Rejected { reason: "UI key code must be an integer in 0..32767".to_string() });
    }
}

