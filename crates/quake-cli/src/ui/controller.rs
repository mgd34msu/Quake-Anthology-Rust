// SPDX-License-Identifier: GPL-2.0-or-later
//! Faithful port of `src/ui/common/controller.ts` (`NativeUiController`).
//! Owns the menu stack, per-menu focus & scroll state, text-field cursors,
//! list scroll offsets, slider/scrollbar dragging, binding capture, and
//! pixel-accurate TS control rendering into `OverlayBuilder`.

use std::collections::HashMap;

use crate::menu_art_assets::ProportionalFont;
use crate::overlay_ui::OverlayBuilder;
use crate::ui::theme::{
    accessible_colors, UiAppearance, UiRect, UiSkinColors, UiTransform, MENU_TEXT_BODY,
    MENU_TEXT_TITLE,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiChoice {
    pub id: String,
    pub label: String,
}

impl UiChoice {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiListRow {
    pub id: String,
    pub cells: Vec<String>,
    pub enabled: bool,
    pub action_label: Option<String>,
}

#[derive(Clone, Debug)]
pub enum UiControlKind {
    Button,
    Toggle {
        checked: bool,
    },
    Slider {
        value: f64,
        min: f64,
        max: f64,
        step: f64,
        value_label: Option<String>,
    },
    Choice {
        selected: String,
        choices: Vec<UiChoice>,
    },
    TextEntry {
        text: String,
        max_len: usize,
        masked: bool,
    },
    List {
        rows: Vec<UiListRow>,
        selected: Option<String>,
        row_height: f32,
        column_widths: Option<Vec<f32>>,
    },
}

#[derive(Clone, Debug)]
pub struct UiControl {
    pub id: String,
    pub label: String,
    pub rect: UiRect,
    pub enabled: bool,
    pub visible: bool,
    pub kind: UiControlKind,
}

impl UiControl {
    pub fn button(id: impl Into<String>, label: impl Into<String>, rect: UiRect) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            rect,
            enabled: true,
            visible: true,
            kind: UiControlKind::Button,
        }
    }

    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn is_interactive(&self) -> bool {
        self.enabled && self.visible
    }
}

#[derive(Clone, Debug)]
pub struct UiScrollRegion {
    pub rect: UiRect,
    pub content_height: f32,
    pub controls: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct UiMenu {
    pub id: String,
    pub title: String,
    pub controls: Vec<UiControl>,
    pub scroll: Option<UiScrollRegion>,
}

/// Event emitted by `UiController` when the user interacts with a control.
#[derive(Clone, Debug, PartialEq)]
pub enum UiControlEvent {
    ActivateButton { id: String },
    ToggleChanged { id: String, checked: bool },
    SliderChanged { id: String, value: f64 },
    ChoiceSelected { id: String, value: String },
    TextChanged { id: String, text: String },
    TextSubmitted { id: String, text: String },
    ListSelected { id: String, row_id: String },
    ListActivated { id: String, row_id: String },
    ListRowAction { id: String, row_id: String },
    MenuClosed { menu_id: String },
    BindingCaptured { input_name: String },
    BindingCaptureCancelled,
}

/// Physical input normalized for controller dispatch (SDL scancode / mouse).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiKey {
    Tab,
    Enter,
    Escape,
    Space,
    Backspace,
    Delete,
    Insert,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Shift,
    Control,
    CharA,
    CharE,
    CharH,
    CharU,
    CharV,
}

#[derive(Clone, Debug)]
struct MenuCursor {
    id: String,
    focus: Option<String>,
    scroll: f32,
}

#[derive(Clone, Debug)]
struct FieldCursor {
    cursor: usize,
    start: usize,
    overstrike: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

pub struct UiController {
    stack: Vec<MenuCursor>,
    fields: HashMap<String, FieldCursor>,
    list_tops: HashMap<String, usize>,
    list_rows_cache: HashMap<String, Vec<String>>,
    list_drag_offset: f32,
    menu_drag_offset: Option<f32>,
    pub cursor_ui: (f32, f32),
    pointer_px: Option<(f32, f32)>,
    pub transform: UiTransform,
    dragging: Option<String>,
    shift: bool,
    control: bool,
    pub capturing_binding: bool,
    pending_sounds: Vec<&'static str>,
}

impl Default for UiController {
    fn default() -> Self {
        Self::new()
    }
}

impl UiController {
    pub fn new() -> Self {
        Self {
            stack: Vec::new(),
            fields: HashMap::new(),
            list_tops: HashMap::new(),
            list_rows_cache: HashMap::new(),
            list_drag_offset: 0.0,
            menu_drag_offset: None,
            cursor_ui: (320.0, 240.0),
            pointer_px: None,
            transform: UiTransform {
                x: 0.0,
                y: 0.0,
                scale: 1.0,
            },
            dragging: None,
            shift: false,
            control: false,
            capturing_binding: false,
            pending_sounds: Vec::new(),
        }
    }

    pub fn queue_sound(&mut self, event: &'static str) {
        if self.pending_sounds.last().copied() != Some(event) {
            self.pending_sounds.push(event);
        }
    }

    pub fn take_pending_sounds(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.pending_sounds)
    }

    pub fn active_menu(&self) -> Option<&str> {
        self.stack.last().map(|c| c.id.as_str())
    }

    pub fn focused_control(&self) -> Option<&str> {
        self.stack.last().and_then(|c| c.focus.as_deref())
    }

    pub fn stack_len(&self) -> usize {
        self.stack.len()
    }

    pub fn open_menu(&mut self, id: impl Into<String>) {
        let id = id.into();
        let had_menus = !self.stack.is_empty();
        if let Some(pos) = self.stack.iter().position(|m| m.id == id) {
            self.stack.truncate(pos + 1);
            return;
        }
        self.stack.push(MenuCursor {
            id,
            focus: None,
            scroll: 0.0,
        });
        self.dragging = None;
        self.menu_drag_offset = None;
        if had_menus {
            self.queue_sound("open");
        }
    }

    pub fn close_menu(&mut self) -> Option<String> {
        let popped = self.stack.pop()?;
        self.capturing_binding = false;
        self.dragging = None;
        self.menu_drag_offset = None;
        self.queue_sound("close");
        Some(popped.id)
    }

    pub fn close_all(&mut self) {
        self.stack.clear();
        self.capturing_binding = false;
        self.dragging = None;
        self.menu_drag_offset = None;
    }

    pub fn begin_binding_capture(&mut self) {
        self.capturing_binding = true;
    }

    /// True if the currently focused control is an enabled TextEntry (so SDL text input should be on).
    pub fn focused_is_text_entry(&self, menu: &UiMenu) -> bool {
        let Some(fid) = self.focused_control() else {
            return false;
        };
        menu.controls.iter().any(|c| {
            c.id == fid && c.is_interactive() && matches!(c.kind, UiControlKind::TextEntry { .. })
        })
    }

    /// Apply current scroll offset to `menu` controls and normalize focus to an enabled control.
    fn materialize(&mut self, mut menu: UiMenu) -> UiMenu {
        let Some(top) = self.stack.last_mut() else {
            return menu;
        };
        if top.id != menu.id && !menu.id.is_empty() {
            top.id = menu.id.clone();
        }
        let valid_focus = top.focus.as_deref().is_some_and(|fid| {
            menu.controls
                .iter()
                .any(|c| c.id == fid && c.is_interactive())
        });
        if !valid_focus {
            top.focus = menu
                .controls
                .iter()
                .find(|c| c.is_interactive())
                .map(|c| c.id.clone());
        }
        if let Some(scroll) = &menu.scroll {
            let max_scroll = (scroll.content_height - scroll.rect.height).max(0.0);
            top.scroll = top.scroll.clamp(0.0, max_scroll);
            let offset = top.scroll;
            for control in &mut menu.controls {
                if scroll.controls.iter().any(|id| id == &control.id) {
                    control.rect.y -= offset;
                }
            }
        }
        menu
    }

    fn reveal(&mut self, menu: &UiMenu, control_id: &str) {
        let Some(scroll) = &menu.scroll else {
            return;
        };
        if !scroll.controls.iter().any(|id| id == control_id) {
            return;
        }
        let Some(control) = menu.controls.iter().find(|c| c.id == control_id) else {
            return;
        };
        let Some(top) = self.stack.last_mut() else {
            return;
        };
        if control.rect.y < scroll.rect.y {
            top.scroll -= scroll.rect.y - control.rect.y;
        } else if control.rect.y + control.rect.height > scroll.rect.y + scroll.rect.height {
            top.scroll +=
                control.rect.y + control.rect.height - (scroll.rect.y + scroll.rect.height);
        }
        let max_scroll = (scroll.content_height - scroll.rect.height).max(0.0);
        top.scroll = top.scroll.clamp(0.0, max_scroll);
    }

    fn hit(&self, menu: &UiMenu, control: &UiControl) -> bool {
        if !control.is_interactive() {
            return false;
        }
        if !control.rect.contains(self.cursor_ui.0, self.cursor_ui.1) {
            return false;
        }
        if let Some(scroll) = &menu.scroll {
            if scroll.controls.iter().any(|id| id == &control.id)
                && !scroll.rect.contains(self.cursor_ui.0, self.cursor_ui.1)
            {
                return false;
            }
        }
        true
    }

    fn menu_thumb(scroll: &UiScrollRegion) -> f32 {
        ((scroll.rect.height * scroll.rect.height) / scroll.content_height.max(1.0))
            .clamp(24.0, scroll.rect.height)
    }

    fn list_layout(
        &mut self,
        id: &str,
        rect: UiRect,
        row_height: f32,
        rows: &[UiListRow],
        selected: Option<&str>,
    ) -> (usize, usize, f32, usize, f32) {
        let h = row_height.max(1.0);
        let page = ((rect.height / h).floor() as usize).max(1);
        let maximum = rows.len().saturating_sub(page);
        let changed = match self.list_rows_cache.get(id) {
            None => true,
            Some(prev) => {
                prev.len() != rows.len() || prev.iter().zip(rows.iter()).any(|(a, b)| a != &b.id)
            }
        };
        if changed {
            self.list_rows_cache
                .insert(id.to_string(), rows.iter().map(|r| r.id.clone()).collect());
            let sel_idx = selected
                .and_then(|s| rows.iter().position(|r| r.id == s))
                .unwrap_or(0);
            let initial_top = sel_idx.saturating_add(1).saturating_sub(page);
            self.list_tops.insert(id.to_string(), initial_top);
        }
        let top = self.list_tops.get(id).copied().unwrap_or(0).min(maximum);
        self.list_tops.insert(id.to_string(), top);
        let thumb =
            ((rect.height * page as f32) / rows.len().max(1) as f32).clamp(24.0, rect.height);
        (top, page, h, maximum, thumb)
    }

    fn quantize(min: f64, max: f64, step: f64, value: f64) -> f64 {
        if step <= 0.0 || min >= max {
            return min;
        }
        let steps = ((value - min) / step).round();
        // Round to 6 decimal places to avoid float drift like 0.30000000000000004
        let raw = (min + steps * step).clamp(min, max);
        (raw * 1_000_000.0).round() / 1_000_000.0
    }

    fn slider_from_cursor(&self, rect: UiRect, min: f64, max: f64, step: f64) -> f64 {
        let left = rect.x + rect.width * 0.6;
        let width = (rect.width * 0.32).max(1.0);
        let ratio = ((self.cursor_ui.0 - left) / width) as f64;
        Self::quantize(min, max, step, min + (max - min) * ratio)
    }

    fn field_cursor(&mut self, id: &str, text: &str) -> &mut FieldCursor {
        let len = text.chars().count();
        let entry = self.fields.entry(id.to_string()).or_insert(FieldCursor {
            cursor: len,
            start: 0,
            overstrike: false,
        });
        entry.cursor = entry.cursor.min(len);
        entry
    }

    fn move_focus(&mut self, menu: &UiMenu, direction: isize) {
        let interactive: Vec<&UiControl> = menu
            .controls
            .iter()
            .filter(|c| c.is_interactive())
            .collect();
        if interactive.is_empty() {
            return;
        }
        let current = self.focused_control().map(str::to_string);
        let idx = current
            .as_deref()
            .and_then(|fid| interactive.iter().position(|c| c.id == fid))
            .unwrap_or(0);
        let next_idx = (idx as isize + direction).rem_euclid(interactive.len() as isize) as usize;
        let next_id = interactive[next_idx].id.clone();
        let changed = current.as_deref() != Some(next_id.as_str());
        if let Some(top) = self.stack.last_mut() {
            top.focus = Some(next_id.clone());
        }
        self.reveal(menu, &next_id);
        if changed {
            self.queue_sound("move");
        }
    }

    fn change_control(&mut self, control: &UiControl, direction: isize) -> Option<UiControlEvent> {
        if !control.is_interactive() {
            self.queue_sound("reject");
            return None;
        }
        let ev = match &control.kind {
            UiControlKind::Toggle { checked } => Some(UiControlEvent::ToggleChanged {
                id: control.id.clone(),
                checked: !checked,
            }),
            UiControlKind::Slider {
                value,
                min,
                max,
                step,
                ..
            } => Some(UiControlEvent::SliderChanged {
                id: control.id.clone(),
                value: Self::quantize(*min, *max, *step, *value + *step * direction as f64),
            }),
            UiControlKind::Choice { selected, choices } => {
                if choices.is_empty() {
                    return None;
                }
                let idx = choices.iter().position(|c| c.id == *selected).unwrap_or(0);
                let next_idx =
                    (idx as isize + direction).rem_euclid(choices.len() as isize) as usize;
                Some(UiControlEvent::ChoiceSelected {
                    id: control.id.clone(),
                    value: choices[next_idx].id.clone(),
                })
            }
            _ => None,
        };
        if ev.is_some() {
            self.queue_sound("change");
        }
        ev
    }

    fn activate_control(&mut self, control: &UiControl) -> Option<UiControlEvent> {
        if !control.is_interactive() {
            self.queue_sound("reject");
            return None;
        }
        match &control.kind {
            UiControlKind::Button => {
                self.queue_sound("change");
                Some(UiControlEvent::ActivateButton {
                    id: control.id.clone(),
                })
            }
            UiControlKind::Toggle { .. }
            | UiControlKind::Slider { .. }
            | UiControlKind::Choice { .. } => self.change_control(control, 1),
            UiControlKind::TextEntry { text, .. } => Some(UiControlEvent::TextSubmitted {
                id: control.id.clone(),
                text: text.clone(),
            }),
            UiControlKind::List { selected, .. } => selected.as_ref().map(|row_id| {
                self.queue_sound("change");
                UiControlEvent::ListActivated {
                    id: control.id.clone(),
                    row_id: row_id.clone(),
                }
            }),
        }
    }

    pub fn handle_key(
        &mut self,
        menu: UiMenu,
        key: UiKey,
        down: bool,
        raw_input_name: Option<&str>,
    ) -> Vec<UiControlEvent> {
        if key == UiKey::Shift {
            self.shift = down;
            return Vec::new();
        }
        if key == UiKey::Control {
            self.control = down;
            return Vec::new();
        }
        if self.capturing_binding {
            if !down {
                return Vec::new();
            }
            if key == UiKey::Escape {
                self.capturing_binding = false;
                return vec![UiControlEvent::BindingCaptureCancelled];
            }
            if let Some(name) = raw_input_name {
                self.capturing_binding = false;
                return vec![UiControlEvent::BindingCaptured {
                    input_name: name.to_string(),
                }];
            }
            return Vec::new();
        }
        if !down {
            return Vec::new();
        }
        let menu = self.materialize(menu);
        if key == UiKey::Escape {
            if let Some(closed) = self.close_menu() {
                return vec![UiControlEvent::MenuClosed { menu_id: closed }];
            }
            return Vec::new();
        }
        let focused = self
            .focused_control()
            .and_then(|fid| menu.controls.iter().find(|c| c.id == fid))
            .cloned();
        if let Some(ctrl) = &focused {
            self.reveal(&menu, &ctrl.id);
        }
        if let Some(ctrl) = &focused {
            if let UiControlKind::TextEntry { text, .. } = &ctrl.kind {
                let mut chars: Vec<char> = text.chars().collect();
                let ctrl_held = self.control;
                let fc = self.field_cursor(&ctrl.id, text);
                let mut mutated = false;
                let handled = match key {
                    UiKey::Left => {
                        fc.cursor = fc.cursor.saturating_sub(1);
                        true
                    }
                    UiKey::Right => {
                        fc.cursor = (fc.cursor + 1).min(chars.len());
                        true
                    }
                    UiKey::Home => {
                        fc.cursor = 0;
                        true
                    }
                    UiKey::End => {
                        fc.cursor = chars.len();
                        true
                    }
                    UiKey::CharA if ctrl_held => {
                        fc.cursor = 0;
                        true
                    }
                    UiKey::CharE if ctrl_held => {
                        fc.cursor = chars.len();
                        true
                    }
                    UiKey::Insert => {
                        fc.overstrike = !fc.overstrike;
                        true
                    }
                    UiKey::Backspace => {
                        if fc.cursor > 0 {
                            fc.cursor -= 1;
                            chars.remove(fc.cursor);
                            mutated = true;
                        }
                        true
                    }
                    UiKey::CharH if ctrl_held => {
                        if fc.cursor > 0 {
                            fc.cursor -= 1;
                            chars.remove(fc.cursor);
                            mutated = true;
                        }
                        true
                    }
                    UiKey::Delete => {
                        if fc.cursor < chars.len() {
                            chars.remove(fc.cursor);
                            mutated = true;
                        }
                        true
                    }
                    UiKey::CharU if ctrl_held => {
                        fc.cursor = 0;
                        chars.clear();
                        mutated = true;
                        true
                    }
                    _ => false,
                };
                if handled {
                    if mutated {
                        return vec![UiControlEvent::TextChanged {
                            id: ctrl.id.clone(),
                            text: chars.into_iter().collect(),
                        }];
                    }
                    return Vec::new();
                }
            }
            if let UiControlKind::List {
                rows,
                selected,
                row_height,
                ..
            } = &ctrl.kind
            {
                if key == UiKey::Delete {
                    if let Some(sel) = selected.as_deref() {
                        if rows
                            .iter()
                            .any(|r| r.id == sel && r.enabled && r.action_label.is_some())
                        {
                            return vec![UiControlEvent::ListRowAction {
                                id: ctrl.id.clone(),
                                row_id: sel.to_string(),
                            }];
                        }
                    }
                    return Vec::new();
                }
                let enabled_rows: Vec<&UiListRow> = rows.iter().filter(|r| r.enabled).collect();
                if !enabled_rows.is_empty() {
                    let (_, page, _, _, _) = self.list_layout(
                        &ctrl.id,
                        ctrl.rect,
                        *row_height,
                        rows,
                        selected.as_deref(),
                    );
                    let cur = selected
                        .as_deref()
                        .and_then(|s| enabled_rows.iter().position(|r| r.id == s))
                        .unwrap_or(0) as isize;
                    let next = match key {
                        UiKey::Up => Some(cur - 1),
                        UiKey::Down => Some(cur + 1),
                        UiKey::PageUp => Some(cur - page as isize),
                        UiKey::PageDown => Some(cur + page as isize),
                        UiKey::Home => Some(0),
                        UiKey::End => Some(enabled_rows.len() as isize - 1),
                        _ => None,
                    };
                    if let Some(n) = next {
                        let clamped = n.clamp(0, enabled_rows.len() as isize - 1) as usize;
                        let target = enabled_rows[clamped].id.clone();
                        if selected.as_deref() != Some(target.as_str()) {
                            self.queue_sound("move");
                        }
                        if let Some(src_idx) = rows.iter().position(|r| r.id == target) {
                            let top = self.list_tops.get(&ctrl.id).copied().unwrap_or(0);
                            let new_top = if src_idx < top {
                                src_idx
                            } else if src_idx >= top + page {
                                src_idx + 1 - page
                            } else {
                                top
                            };
                            self.list_tops.insert(ctrl.id.clone(), new_top);
                        }
                        return vec![UiControlEvent::ListSelected {
                            id: ctrl.id.clone(),
                            row_id: target,
                        }];
                    }
                }
            }
        }

        match key {
            UiKey::Tab => {
                self.move_focus(&menu, if self.shift { -1 } else { 1 });
                Vec::new()
            }
            UiKey::Up => {
                self.move_focus(&menu, -1);
                Vec::new()
            }
            UiKey::Down => {
                self.move_focus(&menu, 1);
                Vec::new()
            }
            UiKey::Left => focused
                .as_ref()
                .and_then(|c| self.change_control(c, -1))
                .into_iter()
                .collect(),
            UiKey::Right => focused
                .as_ref()
                .and_then(|c| self.change_control(c, 1))
                .into_iter()
                .collect(),
            UiKey::Enter => focused
                .as_ref()
                .and_then(|c| self.activate_control(c))
                .into_iter()
                .collect(),
            UiKey::Space => {
                if let Some(c) = &focused {
                    if !matches!(c.kind, UiControlKind::TextEntry { .. }) {
                        return self.activate_control(c).into_iter().collect();
                    }
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    pub fn handle_text(&mut self, menu: UiMenu, incoming: &str) -> Vec<UiControlEvent> {
        if self.capturing_binding {
            return Vec::new();
        }
        let menu = self.materialize(menu);
        let Some(ctrl) = self
            .focused_control()
            .and_then(|fid| menu.controls.iter().find(|c| c.id == fid))
            .cloned()
        else {
            return Vec::new();
        };
        let UiControlKind::TextEntry { text, max_len, .. } = &ctrl.kind else {
            return Vec::new();
        };
        self.reveal(&menu, &ctrl.id);
        let mut chars: Vec<char> = text.chars().collect();
        let fc = self.field_cursor(&ctrl.id, text);
        let clean: Vec<char> = incoming
            .chars()
            .filter(|c| !c.is_control() && *c != '`' && *c != '~')
            .collect();
        let room = max_len.saturating_sub(chars.len())
            + if fc.overstrike {
                chars.len().saturating_sub(fc.cursor)
            } else {
                0
            };
        let accept_len = clean.len().min(room);
        if accept_len == 0 {
            return Vec::new();
        }
        let replace = if fc.overstrike {
            accept_len.min(chars.len().saturating_sub(fc.cursor))
        } else {
            0
        };
        chars.splice(
            fc.cursor..fc.cursor + replace,
            clean[..accept_len].iter().copied(),
        );
        fc.cursor += accept_len;
        vec![UiControlEvent::TextChanged {
            id: ctrl.id,
            text: chars.into_iter().collect(),
        }]
    }

    pub fn handle_mouse_motion(&mut self, menu: UiMenu, px: f32, py: f32) -> Vec<UiControlEvent> {
        self.pointer_px = Some((px, py));
        self.cursor_ui = self.transform.point_to_ui(px, py);
        if self.capturing_binding {
            return Vec::new();
        }
        let menu = self.materialize(menu);
        if let (Some(drag_off), Some(scroll)) = (self.menu_drag_offset, &menu.scroll) {
            let thumb = Self::menu_thumb(scroll);
            let travel = scroll.rect.height - thumb;
            let maximum = (scroll.content_height - scroll.rect.height).max(0.0);
            if let Some(top) = self.stack.last_mut() {
                top.scroll = if travel <= 0.0 {
                    0.0
                } else {
                    (((self.cursor_ui.1 - scroll.rect.y - drag_off) / travel) * maximum)
                        .clamp(0.0, maximum)
                };
            }
            return Vec::new();
        }
        if let Some(drag_id) = self.dragging.clone() {
            if let Some(ctrl) = menu.controls.iter().find(|c| c.id == drag_id) {
                match &ctrl.kind {
                    UiControlKind::Slider {
                        value: cur_val,
                        min,
                        max,
                        step,
                        ..
                    } => {
                        let value = self.slider_from_cursor(ctrl.rect, *min, *max, *step);
                        if (value - *cur_val).abs() > 1e-9 {
                            self.queue_sound("change");
                        }
                        return vec![UiControlEvent::SliderChanged { id: drag_id, value }];
                    }
                    UiControlKind::List {
                        rows,
                        selected,
                        row_height,
                        ..
                    } => {
                        let (_, _, _, maximum, thumb) = self.list_layout(
                            &drag_id,
                            ctrl.rect,
                            *row_height,
                            rows,
                            selected.as_deref(),
                        );
                        let travel = ctrl.rect.height - thumb;
                        let new_top = if travel <= 0.0 {
                            0
                        } else {
                            ((((self.cursor_ui.1 - ctrl.rect.y - self.list_drag_offset) / travel)
                                * maximum as f32)
                                .round() as isize)
                                .clamp(0, maximum as isize) as usize
                        };
                        self.list_tops.insert(drag_id, new_top);
                        return Vec::new();
                    }
                    _ => {}
                }
            }
        }
        let hovered = menu
            .controls
            .iter()
            .rev()
            .find(|c| self.hit(&menu, c))
            .map(|c| c.id.clone());
        let focus_changed = match (&hovered, self.stack.last()) {
            (Some(hid), Some(top)) => top.focus.as_deref() != Some(hid.as_str()),
            _ => false,
        };
        if let (Some(hid), Some(top)) = (hovered, self.stack.last_mut()) {
            top.focus = Some(hid);
        }
        if focus_changed {
            self.queue_sound("move");
        }
        Vec::new()
    }

    pub fn handle_mouse_button(
        &mut self,
        menu: UiMenu,
        button: u8,
        down: bool,
        px: f32,
        py: f32,
    ) -> Vec<UiControlEvent> {
        self.pointer_px = Some((px, py));
        self.cursor_ui = self.transform.point_to_ui(px, py);
        if self.capturing_binding {
            if down {
                self.capturing_binding = false;
                return vec![UiControlEvent::BindingCaptured {
                    input_name: format!("MOUSE{button}"),
                }];
            }
            return Vec::new();
        }
        if !down {
            self.dragging = None;
            self.menu_drag_offset = None;
            return Vec::new();
        }
        if button == 3 {
            if let Some(closed) = self.close_menu() {
                return vec![UiControlEvent::MenuClosed { menu_id: closed }];
            }
            return Vec::new();
        }
        if button != 1 {
            return Vec::new();
        }
        let menu = self.materialize(menu);
        if let Some(scroll) = &menu.scroll {
            if scroll.content_height > scroll.rect.height
                && scroll.rect.contains(self.cursor_ui.0, self.cursor_ui.1)
                && self.cursor_ui.0 >= scroll.rect.x + scroll.rect.width - 16.0
            {
                let thumb = Self::menu_thumb(scroll);
                let cur_scroll = self.stack.last().map(|t| t.scroll).unwrap_or(0.0);
                let y = scroll.rect.y
                    + ((scroll.rect.height - thumb) * cur_scroll)
                        / (scroll.content_height - scroll.rect.height);
                let drag_off = if self.cursor_ui.1 >= y && self.cursor_ui.1 < y + thumb {
                    self.cursor_ui.1 - y
                } else {
                    thumb * 0.5
                };
                self.menu_drag_offset = Some(drag_off);
                let travel = scroll.rect.height - thumb;
                let maximum = (scroll.content_height - scroll.rect.height).max(0.0);
                if let Some(top) = self.stack.last_mut() {
                    top.scroll = if travel <= 0.0 {
                        0.0
                    } else {
                        (((self.cursor_ui.1 - scroll.rect.y - drag_off) / travel) * maximum)
                            .clamp(0.0, maximum)
                    };
                }
                return Vec::new();
            }
        }

        let Some(ctrl) = menu
            .controls
            .iter()
            .rev()
            .find(|c| self.hit(&menu, c))
            .cloned()
        else {
            if menu.controls.iter().rev().any(|c| {
                c.visible && !c.enabled && c.rect.contains(self.cursor_ui.0, self.cursor_ui.1)
            }) {
                self.queue_sound("reject");
            }
            return Vec::new();
        };
        if let Some(top) = self.stack.last_mut() {
            top.focus = Some(ctrl.id.clone());
        }
        match &ctrl.kind {
            UiControlKind::Slider { min, max, step, .. } => {
                self.dragging = Some(ctrl.id.clone());
                let value = self.slider_from_cursor(ctrl.rect, *min, *max, *step);
                self.queue_sound("change");
                vec![UiControlEvent::SliderChanged { id: ctrl.id, value }]
            }
            UiControlKind::TextEntry { text, .. } => {
                let len = text.chars().count();
                let fc = self.field_cursor(&ctrl.id, text);
                fc.cursor = len;
                Vec::new()
            }
            UiControlKind::List {
                rows,
                selected,
                row_height,
                ..
            } => {
                let (top, _, h, maximum, thumb) =
                    self.list_layout(&ctrl.id, ctrl.rect, *row_height, rows, selected.as_deref());
                if maximum > 0 && self.cursor_ui.0 >= ctrl.rect.x + ctrl.rect.width - 16.0 {
                    let thumb_y =
                        ctrl.rect.y + ((ctrl.rect.height - thumb) * top as f32) / maximum as f32;
                    self.list_drag_offset =
                        if self.cursor_ui.1 >= thumb_y && self.cursor_ui.1 < thumb_y + thumb {
                            self.cursor_ui.1 - thumb_y
                        } else {
                            thumb * 0.5
                        };
                    self.dragging = Some(ctrl.id.clone());
                    let travel = ctrl.rect.height - thumb;
                    let new_top = if travel <= 0.0 {
                        0
                    } else {
                        ((((self.cursor_ui.1 - ctrl.rect.y - self.list_drag_offset) / travel)
                            * maximum as f32)
                            .round() as isize)
                            .clamp(0, maximum as isize) as usize
                    };
                    self.list_tops.insert(ctrl.id, new_top);
                    return Vec::new();
                }
                let row_idx =
                    top + ((self.cursor_ui.1 - ctrl.rect.y) / h).floor().max(0.0) as usize;
                if let Some(row) = rows.get(row_idx) {
                    if row.enabled {
                        self.queue_sound("change");
                        let mut out = vec![UiControlEvent::ListSelected {
                            id: ctrl.id.clone(),
                            row_id: row.id.clone(),
                        }];
                        let sb_w = if maximum > 0 { 16.0 } else { 0.0 };
                        if row.action_label.is_some()
                            && self.cursor_ui.0 >= ctrl.rect.x + ctrl.rect.width - sb_w - 28.0
                        {
                            out.push(UiControlEvent::ListRowAction {
                                id: ctrl.id,
                                row_id: row.id.clone(),
                            });
                        } else {
                            out.push(UiControlEvent::ListActivated {
                                id: ctrl.id,
                                row_id: row.id.clone(),
                            });
                        }
                        return out;
                    } else {
                        self.queue_sound("reject");
                    }
                }
                Vec::new()
            }
            _ => self.activate_control(&ctrl).into_iter().collect(),
        }
    }

    pub fn handle_mouse_wheel(&mut self, menu: UiMenu, delta_y: i32) -> Vec<UiControlEvent> {
        if delta_y == 0 {
            return Vec::new();
        }
        if self.capturing_binding {
            self.capturing_binding = false;
            return vec![UiControlEvent::BindingCaptured {
                input_name: if delta_y > 0 {
                    "MWHEELUP".to_string()
                } else {
                    "MWHEELDOWN".to_string()
                },
            }];
        }
        let menu = self.materialize(menu);
        if let Some(scroll) = &menu.scroll {
            if scroll.rect.contains(self.cursor_ui.0, self.cursor_ui.1) {
                let max_scroll = (scroll.content_height - scroll.rect.height).max(0.0);
                if let Some(top) = self.stack.last_mut() {
                    top.scroll =
                        (top.scroll - delta_y.signum() as f32 * 84.0).clamp(0.0, max_scroll);
                }
                return Vec::new();
            }
        }
        let hovered_list = menu
            .controls
            .iter()
            .find(|c| {
                c.is_interactive()
                    && matches!(c.kind, UiControlKind::List { .. })
                    && c.rect.contains(self.cursor_ui.0, self.cursor_ui.1)
            })
            .cloned()
            .or_else(|| {
                self.focused_control()
                    .and_then(|fid| menu.controls.iter().find(|c| c.id == fid))
                    .filter(|c| matches!(c.kind, UiControlKind::List { .. }))
                    .cloned()
            });
        if let Some(ctrl) = hovered_list {
            if let UiControlKind::List {
                rows,
                selected,
                row_height,
                ..
            } = &ctrl.kind
            {
                let (top, _, _, maximum, _) =
                    self.list_layout(&ctrl.id, ctrl.rect, *row_height, rows, selected.as_deref());
                let next = (top as isize - delta_y.signum() as isize * 3).clamp(0, maximum as isize)
                    as usize;
                self.list_tops.insert(ctrl.id, next);
                return Vec::new();
            }
        }
        self.move_focus(&menu, if delta_y > 0 { -1 } else { 1 });
        Vec::new()
    }

    /// Exact port of `NativeUiController.draw` (`src/ui/common/controller.ts` lines 658-955).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut OverlayBuilder,
        menu: UiMenu,
        viewport: UiRect,
        appearance: &UiAppearance,
        body_font: Option<&ProportionalFont>,
        title_font: Option<&ProportionalFont>,
        now_ms: f64,
    ) {
        if viewport.width <= 0.0 || viewport.height <= 0.0 {
            return;
        }
        let transform = UiTransform::fit(viewport, appearance.menu_scale);
        self.transform = transform;
        if let Some((px, py)) = self.pointer_px {
            self.cursor_ui = transform.point_to_ui(px, py);
        }
        let menu = self.materialize(menu);
        let focused_id = self.focused_control().map(str::to_string);
        let colors = accessible_colors(UiSkinColors::menu_default(), appearance);
        let font_scale = (MENU_TEXT_BODY * appearance.text_scale).max(1.0 / transform.scale);

        let measure_ui = |font: Option<&ProportionalFont>, text: &str, scale: f32| -> f32 {
            OverlayBuilder::measure_text_ts(font, scale, text)
        };

        let fit_text = |font: Option<&ProportionalFont>,
                        raw: &str,
                        max_width: f32,
                        base: f32|
         -> (String, f32) {
            let width = measure_ui(font, raw, base);
            if width <= max_width {
                return (raw.to_string(), base);
            }
            let shrunk = (base * max_width.max(0.0)) / width.max(1.0);
            if shrunk >= base * 0.7 {
                return (raw.to_string(), shrunk);
            }
            let scale = base * 0.7;
            let glyphs: Vec<char> = raw.chars().collect();
            let mut low = 0usize;
            let mut high = glyphs.len();
            while low < high {
                let mid = (low + high).div_ceil(2);
                let mut cand: String = glyphs[..mid].iter().collect();
                cand.push('…');
                if measure_ui(font, &cand, scale) <= max_width {
                    low = mid;
                } else {
                    high = mid - 1;
                }
            }
            if measure_ui(font, "…", scale) <= max_width {
                let mut out: String = glyphs[..low].iter().collect();
                out.push('…');
                (out, scale)
            } else {
                (String::new(), scale)
            }
        };

        let draw_text_ui = |ui: &mut OverlayBuilder,
                            font: Option<&ProportionalFont>,
                            text: &str,
                            vx: f32,
                            vy: f32,
                            scale: f32,
                            color: [f32; 4],
                            align: TextAlign| {
            if text.is_empty() {
                return;
            }
            let line_px = 8.0 * scale * transform.scale;
            let w_px = OverlayBuilder::measure_text_ts(font, scale * transform.scale, text);
            let px = match align {
                TextAlign::Left => transform.sx(vx),
                TextAlign::Center => transform.sx(vx) - w_px * 0.5,
                TextAlign::Right => transform.sx(vx) - w_px,
            };
            let py = transform.sy(vy);
            ui.draw_text_ts(font, px, py, line_px, color, true, text);
        };

        let draw_fit = |ui: &mut OverlayBuilder,
                        value: &str,
                        vx: f32,
                        vy: f32,
                        max_width: f32,
                        color: [f32; 4],
                        align: TextAlign,
                        row_height: Option<f32>|
         -> f32 {
            let base = match row_height {
                None => font_scale,
                Some(rh) => font_scale.min(((rh - 4.0) / 8.0).max(0.1)),
            };
            let (fitted, scale) = fit_text(body_font, value, max_width, base);
            let top = match row_height {
                None => vy + (8.0 * font_scale - 8.0 * scale) * 0.5,
                Some(rh) => vy + ((rh - 8.0 * scale) * 0.5).min(6.0),
            };
            draw_text_ui(ui, body_font, &fitted, vx, top, scale, color, align);
            measure_ui(body_font, &fitted, scale)
        };

        ui.set_clip(viewport);

        // Title drawn by controller when non-empty (exact TS `controller.ts` lines 755-767).
        if !menu.title.is_empty() {
            let (fitted, scale) = fit_text(title_font, &menu.title, 512.0, MENU_TEXT_TITLE);
            draw_text_ui(
                ui,
                title_font,
                &fitted,
                64.0,
                44.0,
                scale,
                colors.accent,
                TextAlign::Left,
            );
        }

        for control in &menu.controls {
            if !control.visible {
                continue;
            }
            let scrolled = menu
                .scroll
                .as_ref()
                .is_some_and(|r| r.controls.iter().any(|id| id == &control.id));
            if let (true, Some(region)) = (scrolled, &menu.scroll) {
                if control.rect.y + control.rect.height <= region.rect.y
                    || control.rect.y >= region.rect.y + region.rect.height
                {
                    continue;
                }
                let clip_px = viewport.intersect(transform.rect(region.rect));
                ui.set_clip(clip_px);
            } else {
                ui.set_clip(viewport);
            }

            let focused = focused_id.as_deref() == Some(control.id.as_str());
            let color = if !control.enabled {
                colors.disabled
            } else if focused {
                colors.accent
            } else {
                colors.text
            };
            let focused_control = focused && !matches!(control.kind, UiControlKind::List { .. });
            let bg_rect = transform.rect(UiRect::new(
                control.rect.x,
                control.rect.y,
                control.rect.width,
                (control.rect.height - 2.0).max(1.0),
            ));
            ui.fill_rect(
                bg_rect.x,
                bg_rect.y,
                bg_rect.width,
                bg_rect.height,
                if focused_control {
                    colors.focused
                } else {
                    colors.control
                },
            );

            match &control.kind {
                UiControlKind::List {
                    rows,
                    selected,
                    row_height,
                    column_widths,
                } => {
                    let (top, page, rh, maximum, thumb) = self.list_layout(
                        &control.id,
                        control.rect,
                        *row_height,
                        rows,
                        selected.as_deref(),
                    );
                    let content_w = control.rect.width - if maximum > 0 { 16.0 } else { 0.0 };
                    let list_clip = viewport.intersect(transform.rect(UiRect::new(
                        control.rect.x,
                        control.rect.y,
                        content_w,
                        control.rect.height,
                    )));
                    ui.set_clip(list_clip);
                    for (index, row) in rows.iter().skip(top).take(page).enumerate() {
                        let ry = control.rect.y + index as f32 * rh;
                        let is_sel = selected.as_deref() == Some(row.id.as_str());
                        if is_sel {
                            let rpx =
                                transform.rect(UiRect::new(control.rect.x, ry, content_w, rh));
                            ui.fill_rect(rpx.x, rpx.y, rpx.width, rpx.height, colors.focused);
                        }
                        let row_color = if !row.enabled {
                            colors.disabled
                        } else if is_sel {
                            colors.accent
                        } else {
                            colors.text
                        };
                        let action_w = if row.action_label.is_some() {
                            28.0
                        } else {
                            0.0
                        };
                        if let Some(col_widths) = column_widths {
                            let mut cx = control.rect.x;
                            for (ci, cell) in row.cells.iter().enumerate() {
                                let cw = col_widths
                                    .get(ci)
                                    .copied()
                                    .unwrap_or(content_w)
                                    .min((control.rect.x + content_w - action_w - cx).max(0.0));
                                let avail = (cw - 16.0).max(0.0);
                                let (fitted, scale) = fit_text(body_font, cell, avail, font_scale);
                                draw_text_ui(
                                    ui,
                                    body_font,
                                    &fitted,
                                    cx + 8.0,
                                    ry + (rh - 8.0 * scale) * 0.5,
                                    scale,
                                    row_color,
                                    TextAlign::Left,
                                );
                                cx += cw;
                            }
                        } else {
                            let joined = row.cells.join("  ");
                            draw_fit(
                                ui,
                                &joined,
                                control.rect.x + 8.0,
                                ry + (rh - 8.0 * font_scale) * 0.5,
                                (content_w - 16.0 - action_w).max(0.0),
                                row_color,
                                TextAlign::Left,
                                None,
                            );
                        }
                        if let Some(act_lbl) = &row.action_label {
                            draw_text_ui(
                                ui,
                                body_font,
                                act_lbl,
                                control.rect.x + content_w - 14.0,
                                ry + (rh - 8.0 * font_scale) * 0.5,
                                font_scale,
                                row_color,
                                TextAlign::Center,
                            );
                        }
                    }
                    ui.set_clip(viewport);
                    if maximum > 0 {
                        let sbx = control.rect.x + control.rect.width - 14.0;
                        let track = transform.rect(UiRect::new(
                            sbx,
                            control.rect.y,
                            12.0,
                            control.rect.height,
                        ));
                        ui.fill_rect(track.x, track.y, track.width, track.height, colors.control);
                        let thumb_y = control.rect.y
                            + ((control.rect.height - thumb) * top as f32) / maximum as f32;
                        let thumb_r = transform.rect(UiRect::new(sbx, thumb_y, 12.0, thumb));
                        ui.fill_rect(
                            thumb_r.x,
                            thumb_r.y,
                            thumb_r.width,
                            thumb_r.height,
                            if focused {
                                colors.accent
                            } else {
                                colors.disabled
                            },
                        );
                    }
                }
                UiControlKind::Slider {
                    value,
                    min,
                    max,
                    value_label,
                    ..
                } => {
                    let row_top = control.rect.y;
                    let row_h = control.rect.height;
                    let base = font_scale.min(((row_h - 4.0) / 8.0).max(0.1));
                    let y = row_top + ((row_h - 8.0 * base) * 0.5).min(6.0);
                    let x = control.rect.x + control.rect.width * 0.6;
                    let width = control.rect.width * 0.32;
                    let val_str = value_label
                        .clone()
                        .unwrap_or_else(|| format_slider_number(*value));
                    let value_right = x - 12.0;
                    let val_w = measure_ui(body_font, &val_str, base).max(1.0);
                    let val_scale = base * ((control.rect.width * 0.16) / val_w).min(1.0);
                    let lbl_w_avail =
                        (value_right - val_w * (val_scale / base) - 12.0 - (control.rect.x + 10.0))
                            .max(1.0);
                    let lbl_w = measure_ui(body_font, &control.label, base).max(1.0);
                    let lbl_scale = base * (lbl_w_avail / lbl_w).min(1.0);
                    draw_text_ui(
                        ui,
                        body_font,
                        &control.label,
                        control.rect.x + 10.0,
                        y,
                        lbl_scale,
                        color,
                        TextAlign::Left,
                    );
                    draw_text_ui(
                        ui,
                        body_font,
                        &val_str,
                        value_right,
                        y,
                        val_scale,
                        color,
                        TextAlign::Right,
                    );
                    let ratio = if (*max - *min).abs() < 1e-9 {
                        0.0
                    } else {
                        ((*value - *min) / (*max - *min)).clamp(0.0, 1.0) as f32
                    };
                    let track = transform.rect(UiRect::new(x, y + 7.0, width, 2.0));
                    ui.fill_rect(track.x, track.y, track.width, track.height, colors.disabled);
                    let thumb =
                        transform.rect(UiRect::new(x + width * ratio - 3.0, y + 2.0, 6.0, 12.0));
                    ui.fill_rect(thumb.x, thumb.y, thumb.width, thumb.height, color);
                }
                UiControlKind::TextEntry { text, masked, .. } => {
                    let row_top = control.rect.y;
                    let row_h = control.rect.height;
                    let base = font_scale.min(((row_h - 4.0) / 8.0).max(0.1));
                    let y = row_top + ((row_h - 8.0 * base) * 0.5).min(6.0);
                    draw_fit(
                        ui,
                        &control.label,
                        control.rect.x + 10.0,
                        row_top,
                        control.rect.width * 0.5 - 20.0,
                        color,
                        TextAlign::Left,
                        Some(row_h),
                    );
                    let all: Vec<char> = if *masked {
                        vec!['*'; text.chars().count()]
                    } else {
                        text.chars().collect()
                    };
                    let fc = self.field_cursor(&control.id, text);
                    let cursor_pos = fc.cursor.min(all.len());
                    let mut start = fc.start.min(cursor_pos);
                    let avail = control.rect.width * 0.5 - 12.0;
                    while start < cursor_pos {
                        let slice: String = all[start..cursor_pos].iter().collect();
                        if measure_ui(body_font, &slice, base) <= avail {
                            break;
                        }
                        start += 1;
                    }
                    let mut end = cursor_pos;
                    while end < all.len() {
                        let slice: String = all[start..=end].iter().collect();
                        if measure_ui(body_font, &slice, base) > avail {
                            break;
                        }
                        end += 1;
                    }
                    fc.start = start;
                    let overstrike = fc.overstrike;
                    let shown: String = all[start..end].iter().collect();
                    let tx = control.rect.x + control.rect.width * 0.5;
                    draw_text_ui(ui, body_font, &shown, tx, y, base, color, TextAlign::Left);
                    if focused && ((now_ms / 256.0).floor() as i64) % 2 == 0 {
                        let prefix: String = all[start..cursor_pos].iter().collect();
                        let cx = tx + measure_ui(body_font, &prefix, base);
                        draw_text_ui(
                            ui,
                            body_font,
                            if overstrike { "_" } else { "|" },
                            cx,
                            y,
                            base,
                            color,
                            TextAlign::Left,
                        );
                    }
                }
                UiControlKind::Button
                | UiControlKind::Toggle { .. }
                | UiControlKind::Choice { .. } => {
                    let row_top = control.rect.y;
                    let row_h = control.rect.height;
                    let right = control.rect.x + control.rect.width - 10.0;
                    let val: &str = match &control.kind {
                        UiControlKind::Toggle { checked } => {
                            if *checked {
                                "On"
                            } else {
                                "Off"
                            }
                        }
                        UiControlKind::Choice { selected, choices } => choices
                            .iter()
                            .find(|c| c.id == *selected)
                            .map(|c| c.label.as_str())
                            .unwrap_or(""),
                        _ => "",
                    };
                    let val_w = if val.is_empty() {
                        0.0
                    } else {
                        draw_fit(
                            ui,
                            val,
                            right,
                            row_top,
                            control.rect.width * 0.45,
                            color,
                            TextAlign::Right,
                            Some(row_h),
                        )
                    };
                    let lbl_max =
                        control.rect.width - 20.0 - if val_w > 0.0 { val_w + 10.0 } else { 0.0 };
                    if !control.label.is_empty() {
                        draw_fit(
                            ui,
                            &control.label,
                            control.rect.x + 10.0,
                            row_top,
                            lbl_max.max(0.0),
                            color,
                            TextAlign::Left,
                            Some(row_h),
                        );
                    }
                }
            }
        }

        ui.set_clip(viewport);

        // Scrollbar for scrollable menu pages (exact TS `controller.ts` lines 927-942).
        if let Some(region) = &menu.scroll {
            if region.content_height > region.rect.height {
                let thumb = Self::menu_thumb(region);
                let cur_scroll = self.stack.last().map(|t| t.scroll).unwrap_or(0.0);
                let sbx = region.rect.x + region.rect.width - 14.0;
                let track =
                    transform.rect(UiRect::new(sbx, region.rect.y, 12.0, region.rect.height));
                ui.fill_rect(track.x, track.y, track.width, track.height, colors.control);
                let thumb_y = region.rect.y
                    + ((region.rect.height - thumb) * cur_scroll)
                        / (region.content_height - region.rect.height);
                let thumb_r = transform.rect(UiRect::new(sbx, thumb_y, 12.0, thumb));
                ui.fill_rect(
                    thumb_r.x,
                    thumb_r.y,
                    thumb_r.width,
                    thumb_r.height,
                    colors.accent,
                );
            }
        }

        if self.capturing_binding {
            draw_text_ui(
                ui,
                body_font,
                "Press key/button. Esc cancels.",
                380.0,
                432.0,
                font_scale,
                colors.accent,
                TextAlign::Center,
            );
        }

        ui.clear_clip();
    }
}

pub fn format_slider_number(value: f64) -> String {
    let rounded = (value * 1_000_000.0).round() / 1_000_000.0;
    if (rounded - rounded.round()).abs() < 1e-6 {
        format!("{}", rounded.round() as i64)
    } else {
        let s = format!("{rounded:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}
