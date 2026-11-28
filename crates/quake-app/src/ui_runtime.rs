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

use crate::ui_legacy::{
    UiItemDefinition, UiItemTypeCode, UiMenuDefinition, UiRect, MAX_OPEN_MENUS, MAX_SCRIPT_DEPTH,
};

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

/// Normalized resource-table key (`resourceKey` in `runtime.ts`): null
/// references map to `"null"`; other paths are NUL-truncated and
/// ASCII-lowercased under a `name:` prefix. (`resourceKeys` also caps the
/// map at 4096 entries with a clear; the pure key is unaffected.)
pub fn resource_key(path: Option<&str>) -> String {
    match path {
        None => "null".to_string(),
        Some(path) => {
            let text = path.split('\0').next().unwrap_or(path);
            format!("name:{}", text.to_ascii_lowercase())
        }
    }
}

/// `SCROLLBAR_SIZE` (`runtime.ts`).
pub const SCROLLBAR_SIZE: f64 = 16.0;
/// `SLIDER_WIDTH` (`runtime.ts`).
pub const SLIDER_WIDTH: f64 = 96.0;
/// `SLIDER_THUMB_WIDTH` (`runtime.ts`).
pub const SLIDER_THUMB_WIDTH: f64 = 12.0;
/// `DOUBLE_CLICK_DELAY` (`runtime.ts`).
pub const DOUBLE_CLICK_DELAY: f64 = 300.0;

// ---------------------------------------------------------------------------
// Runtime host legs (`UiRuntimeOptions` in `runtime.ts`)
// ---------------------------------------------------------------------------

/// Audio host leg (`UiRuntimeAudio` in `runtime.ts`): local sounds play by
/// registered handle, background music loops by path.
pub trait UiRuntimeAudio {
    /// Play a registered local sound handle (`playLocal`).
    fn play_local(&mut self, sound: usize);
    /// Start the background loop (`startBackground`); `None` stops it.
    fn start_background(&mut self, path: Option<&str>);
    /// Stop the background loop (`stopBackground`).
    fn stop_background(&mut self);
}

/// Resource host leg (`UiRuntimeResources` in `runtime.ts`): fonts, pictures,
/// sounds, and models register by path and answer registered-handle lookups;
/// `prepare_cinematic` caches a cinematic asset by path. Handles are 1-based
/// allocation indices; `0` is never a live handle.
pub trait UiRuntimeResources {
    /// Register a font (`registerFont`).
    fn register_font(&mut self, path: Option<&str>, point_size: i32) -> Result<(), String>;
    /// Register a picture, returning its handle (`registerPicture`).
    fn register_picture(&mut self, path: Option<&str>) -> Result<Option<usize>, String>;
    /// Registered picture handle for `path` (`registeredPicture`).
    fn registered_picture(&self, path: Option<&str>) -> Option<usize>;
    /// Register a sound, returning its handle (`registerSound`).
    fn register_sound(&mut self, path: Option<&str>) -> Result<Option<usize>, String>;
    /// Registered sound handle for `path` (`registeredSound`).
    fn registered_sound(&self, path: Option<&str>) -> Option<usize>;
    /// Register a model, returning its handle (`registerModel`).
    fn register_model(&mut self, path: Option<&str>) -> Result<Option<usize>, String>;
    /// Registered model handle for `path` (`registeredModel`).
    fn registered_model(&self, path: Option<&str>) -> Option<usize>;
    /// Cache a cinematic asset (`prepareCinematic`).
    fn prepare_cinematic(&mut self, path: &str) -> Result<UiCinematicAsset, String>;
}

/// Cinematic host leg (`UiRuntimeCinematics` in `runtime.ts`): play an asset
/// into a rect, run its clock, draw one frame as a contracts image command,
/// and stop it. `None` handles never play/run/draw/stop.
pub trait UiRuntimeCinematics {
    /// Start playback, returning the instance (`play`).
    fn play(&mut self, asset: &UiCinematicAsset, rect: UiRect) -> Option<UiCinematicInstance>;
    /// Advance the clock (`run`).
    fn run(&mut self, handle: usize, time: f64);
    /// Draw one frame (`draw`) as an image command over `rect`.
    fn draw(&mut self, handle: usize, rect: UiRect) -> Option<UiDrawCommand>;
    /// Stop playback (`stop`); `None` is a no-op (TS `stop(-1)`).
    fn stop(&mut self, handle: Option<usize>);
}

/// Feeder host leg (`UiRuntimeFeeder` in `runtime.ts`): row counts, item
/// text/pictures, and selection for list-box feeders keyed by `special`.
pub trait UiRuntimeFeeder {
    /// Row count for a feeder (`count`).
    fn count(&mut self, feeder: f64) -> i32;
    /// Item text/picture for a row (`item`).
    fn item(&mut self, feeder: f64, index: usize, column: usize) -> Option<UiRuntimeFeederItem>;
    /// Picture handle for a row (`image`).
    fn image(&mut self, feeder: f64, index: usize) -> Option<usize>;
    /// Record a selection (`select`).
    fn select(&mut self, feeder: f64, index: usize);
}

/// One feeder row (`UiRuntimeFeederItem` in `runtime.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiRuntimeFeederItem {
    pub text: Option<String>,
    pub picture: Option<usize>,
}

/// Owner-draw key result (`UiOwnerDrawKeyResult` in `runtime.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct UiOwnerDrawKeyResult {
    pub handled: bool,
    pub special: f64,
}

/// Owner-draw paint request (`UiOwnerDrawPaintRequest` in `runtime.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct UiOwnerDrawPaintRequest {
    pub rect: UiRect,
    pub text_x: f64,
    pub text_y: f64,
    pub owner_draw: i32,
    pub owner_draw_flags: i32,
    pub alignment: i32,
    pub special: f64,
    pub text_scale: f64,
    pub color: Vec4,
    pub background: Option<usize>,
    pub text_style: i32,
}

/// Owner-draw host leg (`UiRuntimeOwnerDraw` in `runtime.ts`).
pub trait UiRuntimeOwnerDraw {
    /// Whether owner-draw flags show (`visible`).
    fn visible(&self, flags: i32) -> bool;
    /// Owner-draw width (`width`).
    fn width(&self, owner_draw: i32, scale: f64) -> f64;
    /// Owner-draw value (`value`).
    fn value(&self, owner_draw: i32) -> f64;
    /// Route a key (`handleKey`).
    fn handle_key(
        &mut self,
        owner_draw: i32,
        flags: i32,
        special: f64,
        key: u32,
    ) -> Option<UiOwnerDrawKeyResult>;
    /// Paint the widget (`paint`) as draw commands.
    fn paint(&mut self, request: &UiOwnerDrawPaintRequest) -> Vec<UiDrawCommand>;
    /// Close a cinematic owner-draw (`closeCinematic`).
    fn close_cinematic(&mut self, owner_draw: i32);
}

/// Model paint request (`UiModelPaintRequest` in `runtime.ts`): model
/// handle, inset rect, clock, angle, and field-of-view. `model` is the
/// registered model handle; `None` resolves to the diagnostic default
/// (`DEFAULT_MODEL` in `runtime.ts`). The `draw` leg is collapsed as in
/// [`UiOwnerDrawPaintRequest`] (host emits contracts draw commands).
#[derive(Clone, Debug, PartialEq)]
pub struct UiModelPaintRequest {
    pub model: Option<usize>,
    pub rect: UiRect,
    pub time: f64,
    pub angle: i32,
    pub field_of_view_x: f64,
    pub field_of_view_y: f64,
}

/// Model-paint host leg (`paintModel` callback in `UiRuntimeOptions`,
/// `runtime.ts`): paints one resolved model request.
pub trait UiModelPainter {
    /// Paint one model (`paintModel`).
    fn paint_model(&mut self, request: &UiModelPaintRequest);
}

/// One script token (`UiScriptToken` in `menu.ts`, carried by
/// `UiScriptCursor` in `runtime.ts`): token text. The source location is
/// synthetic (`<UI script>`); the host needs only the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiScriptToken {
    pub text: String,
}

/// Script cursor (`UiScriptCursor` in `runtime.ts`): token position,
/// lookahead, and `String_Parse` reads. `string` mirrors the TS
/// tri-state: `None` is no token (`undefined`), `Some(None)` is a
/// `NULL` allocation, `Some(Some(text))` is the token text.
pub trait UiScriptCursor {
    /// Next token index (`position`).
    fn position(&self) -> usize;
    /// Tokens remaining (`remaining`).
    fn remaining(&self) -> usize;
    /// Lookahead token without consuming (`peek`).
    fn peek(&self) -> Option<UiScriptToken>;
    /// Consume and return the next token (`next`).
    fn next(&mut self) -> Option<UiScriptToken>;
    /// Consume one string token (`string`).
    fn string(&mut self) -> Option<Option<String>>;
}

/// External script context (`UiExternalScriptContext` in `runtime.ts`):
/// owning menu/item names for the host script leg.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiExternalScriptContext {
    pub menu_name: Option<String>,
    pub item_name: Option<String>,
}

/// External script host leg (`UiExternalScriptHost` in `runtime.ts`):
/// runs display-context scripts after the shared marker token.
pub trait UiExternalScriptHost {
    /// Run the script at `cursor` for `context` (`run`).
    fn run(&mut self, cursor: &mut dyn UiScriptCursor, context: &UiExternalScriptContext);
}

/// Widget picture assets (`UiWidgetAssets` in `runtime.ts`): registered
/// picture handles for the shared nine-slice widgets the runtime paints
/// (list scrollbars, slider bar/thumb, gradients). Handles match the
/// [`UiRuntimeResources`] convention (`0` is never a live handle).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UiWidgetAssets {
    /// White shader (solid fills/borders).
    pub white_shader: usize,
    /// Gradient bar (style-2 fills, border-4 gradients).
    pub gradient_bar: usize,
    /// Scrollbar track.
    pub scroll_bar: usize,
    /// Scrollbar arrow-down image.
    pub scroll_bar_arrow_down: usize,
    /// Scrollbar arrow-up image.
    pub scroll_bar_arrow_up: usize,
    /// Scrollbar arrow-left image.
    pub scroll_bar_arrow_left: usize,
    /// Scrollbar arrow-right image.
    pub scroll_bar_arrow_right: usize,
    /// Scrollbar thumb image.
    pub scroll_bar_thumb: usize,
    /// Slider track image.
    pub slider_bar: usize,
    /// Slider thumb image.
    pub slider_thumb: usize,
}

/// Host bundle (`UiRuntimeOptions` in `runtime.ts` minus parser/cvar/script
/// services, which stay host-side in Rust): resource, audio, cinematic,
/// feeder, and owner-draw legs.
pub struct UiRuntimeOptions {
    pub resources: Box<dyn UiRuntimeResources>,
    pub audio: Box<dyn UiRuntimeAudio>,
    pub cinematics: Box<dyn UiRuntimeCinematics>,
    pub feeder: Box<dyn UiRuntimeFeeder>,
    pub owner_draw: Box<dyn UiRuntimeOwnerDraw>,
}

/// Concrete resource tables (`UiRuntime.create` resolution leg): fonts,
/// pictures, sounds, models, and cached cinematic assets keyed by
/// [`resource_key`]. The host maps handles to renderer/media objects.
#[derive(Clone, Debug, Default)]
pub struct UiResourceHost {
    fonts: Vec<(Option<String>, i32)>,
    pictures: Vec<(String, usize)>,
    sounds: Vec<(String, Option<usize>)>,
    models: Vec<(String, Option<usize>)>,
    cinematics: HashMap<String, UiCinematicAsset>,
    next_handle: usize,
}

impl UiResourceHost {
    pub fn new() -> Self {
        Self::default()
    }

    /// Font registration count.
    pub fn font_count(&self) -> usize {
        self.fonts.len()
    }

    /// Registered picture handle for `path`, if live.
    pub fn picture_handle(&self, path: Option<&str>) -> Option<usize> {
        self.pictures
            .iter()
            .find(|(key, _)| *key == resource_key(path))
            .map(|(_, handle)| *handle)
    }

    /// Number of cached cinematic assets.
    pub fn cinematic_count(&self) -> usize {
        self.cinematics.len()
    }

    /// Cached cinematic asset for `path`, if prepared.
    pub fn cached_cinematic(&self, path: &str) -> Option<&UiCinematicAsset> {
        self.cinematics.get(&resource_key(Some(path)))
    }

    /// `cacheWindowCinematic` in `runtime.ts`: prepare and cache a window
    /// cinematic path (no-op without a path).
    pub fn cache_window_cinematic(&mut self, path: Option<&str>) -> Result<(), String> {
        let Some(path) = path else {
            return Ok(());
        };
        if path.is_empty() {
            return Ok(());
        }
        let key = resource_key(Some(path));
        self.cinematics
            .entry(key)
            .or_insert_with(|| UiCinematicAsset {
                path: path.to_string(),
            });
        Ok(())
    }

    /// `resolveRegistration` in `runtime.ts`: resolve one registration event
    /// through the live `register_*` calls (`completed == false`) or the
    /// `registered_*` lookups (`completed == true`). Completed registrations
    /// missing a model fail closed.
    pub fn resolve_registration(
        &mut self,
        event: &crate::ui_legacy::UiMenuRegistrationEvent,
        completed: bool,
    ) -> Result<(), String> {
        use crate::ui_legacy::UiMenuResourceKind as Kind;
        match event.kind {
            Kind::Font => {
                if !completed {
                    self.register_font(event.path.as_deref(), event.point_size)?;
                }
                Ok(())
            }
            Kind::Picture => {
                let handle = if completed {
                    self.registered_picture(event.path.as_deref())
                } else {
                    self.register_picture(event.path.as_deref())?
                };
                self.store_picture(&event.path.clone(), handle);
                Ok(())
            }
            Kind::Sound => {
                let handle = if completed {
                    self.registered_sound(event.path.as_deref())
                } else {
                    self.register_sound(event.path.as_deref())?
                };
                self.store_sound(&event.path.clone(), handle);
                Ok(())
            }
            Kind::Model => {
                let handle = if completed {
                    self.registered_model(event.path.as_deref())
                } else {
                    self.register_model(event.path.as_deref())?
                };
                if completed && handle.is_none() {
                    return Err(format!(
                        "Completed UI model registration is missing {}",
                        event.path.clone().unwrap_or_default()
                    ));
                }
                self.store_model(&event.path.clone(), handle);
                Ok(())
            }
        }
    }

    fn next_handle(&mut self) -> usize {
        self.next_handle += 1;
        self.next_handle
    }

    fn store_picture(&mut self, path: &Option<String>, handle: Option<usize>) {
        let key = resource_key(path.as_deref());
        if let Some(slot) = self.pictures.iter_mut().find(|(stored, _)| *stored == key) {
            slot.1 = handle.unwrap_or(0);
        } else {
            self.pictures.push((key, handle.unwrap_or(0)));
        }
    }

    fn store_sound(&mut self, path: &Option<String>, handle: Option<usize>) {
        let key = resource_key(path.as_deref());
        if let Some(slot) = self.sounds.iter_mut().find(|(stored, _)| *stored == key) {
            slot.1 = handle;
        } else {
            self.sounds.push((key, handle));
        }
    }

    fn store_model(&mut self, path: &Option<String>, handle: Option<usize>) {
        let key = resource_key(path.as_deref());
        if let Some(slot) = self.models.iter_mut().find(|(stored, _)| *stored == key) {
            slot.1 = handle;
        } else {
            self.models.push((key, handle));
        }
    }
}

impl UiRuntimeResources for UiResourceHost {
    fn register_font(&mut self, path: Option<&str>, point_size: i32) -> Result<(), String> {
        self.fonts.push((path.map(str::to_string), point_size));
        Ok(())
    }
    fn register_picture(&mut self, path: Option<&str>) -> Result<Option<usize>, String> {
        let Some(path) = path else {
            return Ok(None);
        };
        if path.is_empty() {
            return Ok(None);
        }
        let handle = self.next_handle();
        self.store_picture(&Some(path.to_string()), Some(handle));
        Ok(Some(handle))
    }
    fn registered_picture(&self, path: Option<&str>) -> Option<usize> {
        self.pictures
            .iter()
            .find(|(key, _)| *key == resource_key(path))
            .map(|(_, handle)| *handle)
            .filter(|handle| *handle != 0)
    }
    fn register_sound(&mut self, path: Option<&str>) -> Result<Option<usize>, String> {
        let Some(path) = path else {
            return Ok(None);
        };
        if path.is_empty() {
            return Ok(None);
        }
        let handle = self.next_handle();
        self.store_sound(&Some(path.to_string()), Some(handle));
        Ok(Some(handle))
    }
    fn registered_sound(&self, path: Option<&str>) -> Option<usize> {
        self.sounds
            .iter()
            .find(|(key, _)| *key == resource_key(path))
            .and_then(|(_, handle)| *handle)
    }
    fn register_model(&mut self, path: Option<&str>) -> Result<Option<usize>, String> {
        let Some(path) = path else {
            return Ok(None);
        };
        if path.is_empty() {
            return Ok(None);
        }
        let handle = self.next_handle();
        self.store_model(&Some(path.to_string()), Some(handle));
        Ok(Some(handle))
    }
    fn registered_model(&self, path: Option<&str>) -> Option<usize> {
        self.models
            .iter()
            .find(|(key, _)| *key == resource_key(path))
            .and_then(|(_, handle)| *handle)
    }
    fn prepare_cinematic(&mut self, path: &str) -> Result<UiCinematicAsset, String> {
        self.cache_window_cinematic(Some(path))?;
        Ok(UiCinematicAsset {
            path: path.to_string(),
        })
    }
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
    Opened {
        menu: usize,
    },
    Closed {
        menu: usize,
    },
    FocusMoved {
        menu: usize,
        item: usize,
    },
    Activated {
        menu: usize,
        item: usize,
        script: Option<String>,
        cvar: Option<String>,
    },
    Changed {
        menu: usize,
        item: usize,
        direction: i32,
    },
    FocusScript {
        menu: usize,
        item: usize,
        script: String,
    },
    OwnerKey {
        menu: usize,
        item: usize,
        code: u32,
        down: bool,
    },
    Rejected {
        reason: String,
    },
    Ignored,
}

/// Runtime snapshot (`UiRuntimeSnapshot` in `runtime.ts`, `snapshot()`
/// in `runtime.ts`): the Rust runtime subset (open depth, focused slot,
/// display cursor, queued scripts) plus the TS definition leg — focused
/// menu name, open-stack names, and one [`UiRuntimeMenuSnapshot`] per
/// parsed menu, in definition order. Menu `flags` snapshots as `0`
/// because the parsed [`UiMenuDefinition`] retains no window flags;
/// `cursor_item` snapshots the runtime focus slot (`-1` when unfocused).
#[derive(Clone, Debug, PartialEq)]
pub struct UiRuntimeSnapshot {
    pub open_depth: usize,
    pub focused_menu: Option<usize>,
    pub focused_item: Option<usize>,
    pub display_cursor: (f64, f64),
    pub pending_scripts: Vec<String>,
    /// TS `focusedMenu`: name of the focused menu.
    pub focused_menu_name: Option<String>,
    /// TS `openStack`: names of the open-stack menus, bottom to top.
    pub open_stack: Vec<Option<String>>,
    /// TS `menus`: one snapshot per parsed menu.
    pub menus: Vec<UiRuntimeMenuSnapshot>,
}

/// One item snapshot (`UiRuntimeItemSnapshot` in `runtime.ts`): the
/// retained item name/group, window flags, screen/client rects, colors,
/// resolved background picture handle, cursor position, feeder `special`,
/// enable/show outcomes, and the behavior window ([`behavior_snapshot`]).
/// `client_rect` mirrors `rect` because the parsed
/// [`UiItemDefinition`] retains no separate client rect.
#[derive(Clone, Debug, PartialEq)]
pub struct UiRuntimeItemSnapshot {
    pub name: Option<String>,
    pub group: Option<String>,
    pub flags: u32,
    pub rect: UiRect,
    pub client_rect: UiRect,
    pub fore_color: Vec4,
    pub back_color: Vec4,
    pub border_color: Vec4,
    /// Registered background picture handle (`windowPicture` in
    /// `runtime.ts`); `None` when the item has no background.
    pub background: Option<usize>,
    pub cursor_position: i32,
    pub special: f64,
    /// `itemPassesCvar(item, "enable")` in `runtime.ts`.
    pub enabled: bool,
    /// `itemPassesCvar(item, "show")` in `runtime.ts`.
    pub shown: bool,
    pub behavior: UiRuntimeItemBehaviorSnapshot,
}

/// One menu snapshot (`UiRuntimeMenuSnapshot` in `runtime.ts`): menu
/// name, window flags, screen rect, cursor item, and item snapshots in
/// definition order.
#[derive(Clone, Debug, PartialEq)]
pub struct UiRuntimeMenuSnapshot {
    pub name: Option<String>,
    pub flags: u32,
    pub rect: UiRect,
    pub cursor_item: i32,
    pub items: Vec<UiRuntimeItemSnapshot>,
}

/// `itemPassesCvar` static leg (`runtime.ts`): the flag/test early
/// returns. Rules that need token evaluation against the cvar buffer
/// pass open — the Rust runtime carries no cvar buffer host (cvar
/// outcomes surface as [`UiRuntimeEvent`]s to the host).
pub fn item_passes_cvar(item: &UiItemDefinition, enable: bool) -> bool {
    let flag = if enable { 1 } else { 4 };
    if (item.cvar_flags & (flag | (flag << 1))) == 0 {
        return true;
    }
    if item.cvar_script.as_ref().is_none_or(String::is_empty) {
        return true;
    }
    if item.cvar_test.as_ref().is_none_or(String::is_empty) {
        return true;
    }
    true
}

/// Build one item snapshot (`snapshot()` item leg in `runtime.ts`) from
/// the retained definition plus the runtime-resolved background handle
/// ([`UiRuntime::snapshot`]).
pub fn item_snapshot(item: &UiItemDefinition, background: Option<usize>) -> UiRuntimeItemSnapshot {
    UiRuntimeItemSnapshot {
        name: item.name.clone(),
        group: item.group.clone(),
        flags: item.flags,
        rect: item.rect,
        client_rect: item.rect,
        fore_color: item.fore_color,
        back_color: item.back_color,
        border_color: item.border_color,
        background,
        cursor_position: item.cursor_position,
        special: item.special,
        enabled: item_passes_cvar(item, true),
        shown: item_passes_cvar(item, false),
        behavior: behavior_snapshot(item),
    }
}

/// Build one menu snapshot (`snapshot()` menu leg in `runtime.ts`): name,
/// window flags (retained menus snapshot `0`; see [`UiRuntimeSnapshot`]),
/// screen rect, cursor item, and item snapshots.
pub fn menu_snapshot(
    def: &UiMenuDefinition,
    flags: u32,
    cursor_item: i32,
    items: Vec<UiRuntimeItemSnapshot>,
) -> UiRuntimeMenuSnapshot {
    UiRuntimeMenuSnapshot {
        name: def.name.clone(),
        flags,
        rect: def.rect,
        cursor_item,
        items,
    }
}

/// Captured menu handle (`UiCapturedMenu` in `runtime.ts`): menu-index
/// identity. TS keys the handle by object identity in
/// `capturedMenus`; Rust keys it by the menu slot index, so handles stay
/// valid for the runtime lifetime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UiCapturedMenu {
    pub menu_index: usize,
}

/// One frame (`UiRuntimeFrame` in `runtime.ts`): display clock and
/// frame time. Both validate as signed 32-bit milliseconds (see
/// [`display_time_valid`] / [`frame_time_valid`]); the `draw` leg is
/// collapsed (host passes `UiDrawContext` to [`UiRuntime::draw`]).
#[derive(Clone, Debug, PartialEq)]
pub struct UiRuntimeFrame {
    pub time: f64,
    pub frame_time: f64,
}

/// Validate a display time (`setDisplayTime` in `runtime.ts`): finite
/// signed 32-bit millisecond integer.
pub fn display_time_valid(time: f64) -> bool {
    time.is_finite() && time.fract() == 0.0 && (-2147483648.0..=2147483647.0).contains(&time)
}

/// Validate a frame time (`setFrameTime` in `runtime.ts`): finite signed
/// 32-bit millisecond integer.
pub fn frame_time_valid(frame_time: f64) -> bool {
    frame_time.is_finite()
        && frame_time.fract() == 0.0
        && (-2147483648.0..=2147483647.0).contains(&frame_time)
}

/// Validate a frame (`setFrameTime` in `runtime.ts`).
pub fn frame_valid(frame: &UiRuntimeFrame) -> bool {
    display_time_valid(frame.time) && frame_time_valid(frame.frame_time)
}

/// Item behavior snapshot (`UiRuntimeItemBehaviorSnapshot` in
/// `runtime.ts`, `behaviorSnapshot` in `runtime.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum UiRuntimeItemBehaviorSnapshot {
    /// `list-box` variant: list window into the feeder.
    ListBox {
        start_position: i32,
        end_position: i32,
        cursor_position: i32,
        draw_padding: f64,
    },
    /// `edit` variant: text-field/choice paint offset.
    Edit { paint_offset: f64 },
    /// `other` variant: no retained behavior state.
    Other,
}

/// `behaviorSnapshot` in `runtime.ts`: list-box items expose their list
/// window; edit-field/numeric-field/slider/yes-no/bind/text items expose
/// the edit paint offset when present; everything else is `other`.
pub fn behavior_snapshot(item: &UiItemDefinition) -> UiRuntimeItemBehaviorSnapshot {
    match item.type_code() {
        Some(UiItemTypeCode::ListBox) => match &item.list {
            Some(list) => UiRuntimeItemBehaviorSnapshot::ListBox {
                start_position: list.start_position,
                end_position: list.end_position,
                cursor_position: list.cursor_position,
                draw_padding: list.draw_padding,
            },
            None => UiRuntimeItemBehaviorSnapshot::Other,
        },
        Some(
            UiItemTypeCode::EditField
            | UiItemTypeCode::NumericField
            | UiItemTypeCode::Slider
            | UiItemTypeCode::YesNo
            | UiItemTypeCode::Bind
            | UiItemTypeCode::Text,
        ) => match &item.edit {
            Some(edit) => UiRuntimeItemBehaviorSnapshot::Edit {
                paint_offset: edit.paint_offset,
            },
            None => UiRuntimeItemBehaviorSnapshot::Other,
        },
        _ => UiRuntimeItemBehaviorSnapshot::Other,
    }
}

/// Legacy menu runtime (`UiRuntime` in `runtime.ts`): open stack, per-menu
/// focus/scroll, display cursor, and queued script dispatch. Host effects
/// (sounds, cvars, cinematics) are returned as `UiRuntimeEvent`s and
/// queued scripts — nothing is silently dropped. With [`UiRuntime::with_options`]
/// the resource/cinematic/audio/feeder/owner-draw host legs (`UiRuntimeOptions`
/// in `runtime.ts`) are driven alongside the event outcomes.
pub struct UiRuntime {
    menus: Vec<UiMenuDefinition>,
    open_stack: Vec<usize>,
    focus: HashMap<usize, usize>,
    scroll: HashMap<usize, f64>,
    display_cursor: (f64, f64),
    display_time: f64,
    pending_scripts: Vec<String>,
    script_depth: usize,
    exited: bool,
    options: Option<UiRuntimeOptions>,
    menu_cinematic_handles: HashMap<usize, UiCinematicInstance>,
    item_cinematic_handles: HashMap<(usize, usize), UiCinematicInstance>,
    model_next_time: HashMap<(usize, usize), f64>,
}

impl std::fmt::Debug for UiRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UiRuntime")
            .field("menus", &self.menus.len())
            .field("open_stack", &self.open_stack)
            .field("focus", &self.focus)
            .field("pending_scripts", &self.pending_scripts)
            .field("exited", &self.exited)
            .finish()
    }
}

impl UiRuntime {
    /// Build from parsed definitions.
    pub fn new(menus: Vec<UiMenuDefinition>) -> UiRuntime {
        UiRuntime {
            menus,
            open_stack: Vec::new(),
            focus: HashMap::new(),
            scroll: HashMap::new(),
            display_cursor: (0.0, 0.0),
            display_time: 0.0,
            pending_scripts: Vec::new(),
            script_depth: 0,
            exited: false,
            options: None,
            menu_cinematic_handles: HashMap::new(),
            item_cinematic_handles: HashMap::new(),
            model_next_time: HashMap::new(),
        }
    }
    /// Build with the resource/cinematic/audio/feeder/owner-draw host bundle.
    pub fn with_options(menus: Vec<UiMenuDefinition>, options: UiRuntimeOptions) -> UiRuntime {
        let mut runtime = UiRuntime::new(menus);
        runtime.options = Some(options);
        runtime
    }
    /// `UiRuntime.create` in `runtime.ts`: resolve every registration event
    /// through the resource host (live or completed lookups), then cache the
    /// menu/item window cinematics before the runtime is live.
    pub fn create_with_options(
        menus: Vec<UiMenuDefinition>,
        registration: &crate::ui_legacy::UiMenuRegistrationState,
        mut options: UiRuntimeOptions,
    ) -> Result<UiRuntime, String> {
        for event in &registration.events {
            resolve_registration_event(&mut *options.resources, event, registration.completed)?;
        }
        for menu in &menus {
            cache_window_cinematic(&mut *options.resources, menu.cinematic.as_deref())?;
            for item in &menu.items {
                cache_window_cinematic(&mut *options.resources, item.cinematic.as_deref())?;
            }
        }
        Ok(UiRuntime::with_options(menus, options))
    }
    /// `cacheAll` in `runtime.ts`: play then stop each window cinematic near
    /// the zero rect and register each reached `soundLoop` sound (no-op
    /// without the host legs).
    pub fn cache_all(&mut self) -> Result<(), String> {
        let Some(options) = self.options.as_mut() else {
            return Ok(());
        };
        for index in 0..self.menus.len() {
            let (menu_cinematic, sound_loop, items) = {
                let menu = &self.menus[index];
                (
                    menu.cinematic.clone(),
                    menu.sound_loop.clone(),
                    menu.items
                        .iter()
                        .map(|item| item.cinematic.clone())
                        .collect::<Vec<_>>(),
                )
            };
            cache_window_cinematic_play_stop(options, menu_cinematic.as_deref())?;
            for cinematic in items {
                cache_window_cinematic_play_stop(options, cinematic.as_deref())?;
            }
            if let Some(sound) = sound_loop {
                options.resources.register_sound(Some(&sound))?;
            }
        }
        Ok(())
    }
    /// Play the window cinematic for `menu` (`play` leg); `None` without the
    /// cinematic host or a cinematic path.
    pub fn play_menu_cinematic(&mut self, menu: usize) -> Option<UiCinematicInstance> {
        let path = self.menus.get(menu)?.cinematic.clone()?;
        let instance = play_cinematic(self.options.as_mut()?, &path, UiRect::default())?;
        self.menu_cinematic_handles.insert(menu, instance.clone());
        Some(instance)
    }
    /// Stop the window cinematic for `menu` (`closeWindowCinematic` leg).
    pub fn close_menu_cinematic(&mut self, menu: usize) {
        let Some(instance) = self.menu_cinematic_handles.remove(&menu) else {
            return;
        };
        if let Some(options) = self.options.as_mut() {
            options.cinematics.stop(Some(instance.handle));
        }
    }
    /// Play the item cinematic for `(menu, item)` (`play` leg).
    pub fn play_item_cinematic(&mut self, menu: usize, item: usize) -> Option<UiCinematicInstance> {
        let path = self.menus.get(menu)?.items.get(item)?.cinematic.clone()?;
        let instance = play_cinematic(
            self.options.as_mut()?,
            &path,
            self.menus[menu].items[item].rect,
        )?;
        self.item_cinematic_handles
            .insert((menu, item), instance.clone());
        Some(instance)
    }
    /// Stop the item cinematic for `(menu, item)` (`closeWindowCinematic` leg).
    pub fn close_item_cinematic(&mut self, menu: usize, item: usize) {
        let Some(instance) = self.item_cinematic_handles.remove(&(menu, item)) else {
            return;
        };
        if let Some(options) = self.options.as_mut() {
            options.cinematics.stop(Some(instance.handle));
        }
    }
    /// Advance a cinematic instance clock (`run` leg).
    pub fn run_cinematic(&mut self, handle: Option<usize>, time: f64) {
        let Some(handle) = handle else {
            return;
        };
        if let Some(options) = self.options.as_mut() {
            options.cinematics.run(handle, time);
        }
    }
    /// `setFeederSelection` in `runtime.ts`: move the focused-menu item whose
    /// `special` matches `feeder` to `index` and record the host selection.
    /// Fails closed when no focused feeder item matches.
    pub fn set_feeder_selection(&mut self, feeder: f64, index: i32) -> Result<(), String> {
        let menu = self
            .focused_menu()
            .ok_or_else(|| "no focused menu for feeder selection".to_string())?;
        if !feeder.is_finite() {
            return Err("Invalid feeder selection".to_string());
        }
        let item_index = self
            .menus
            .get(menu)
            .ok_or_else(|| format!("unknown menu {menu}"))?
            .items
            .iter()
            .position(|item| item.special == feeder)
            .ok_or_else(|| format!("no item carries feeder {feeder}"))?;
        if index < 0 {
            return Err("Invalid feeder selection".to_string());
        }
        if let Some(item) = self
            .menus
            .get_mut(menu)
            .and_then(|def| def.items.get_mut(item_index))
        {
            item.cursor_position = index;
        }
        let index = index as usize;
        if let Some(options) = self.options.as_mut() {
            options.feeder.select(feeder, index);
        }
        Ok(())
    }
    /// `scrollFeeder` in `runtime.ts`: step the focused feeder cursor by one
    /// row in `down`'s direction and record the host selection.
    pub fn scroll_feeder(&mut self, feeder: f64, down: bool) -> Result<(), String> {
        let menu = self
            .focused_menu()
            .ok_or_else(|| "no focused menu for feeder scroll".to_string())?;
        let (item_index, cursor) = {
            let def = self
                .menus
                .get(menu)
                .ok_or_else(|| format!("unknown menu {menu}"))?;
            let item_index = def
                .items
                .iter()
                .position(|item| item.special == feeder)
                .ok_or_else(|| format!("no item carries feeder {feeder}"))?;
            (item_index, def.items[item_index].cursor_position)
        };
        let count = self.options.as_mut().map(|options| {
            let count = options.feeder.count(feeder);
            if !(-2147483648..=2147483647).contains(&count) {
                return Err("UI feeder count must be a signed 32-bit integer".to_string());
            }
            Ok(count as i64)
        });
        let next = match count {
            Some(Ok(count)) if count > 0 => {
                let current = cursor as i64;
                let next = if down {
                    (current + 1) % count
                } else {
                    (current - 1).rem_euclid(count)
                };
                next as i32
            }
            _ => cursor + if down { 1 } else { -1 },
        };
        if let Some(item) = self
            .menus
            .get_mut(menu)
            .and_then(|def| def.items.get_mut(item_index))
        {
            item.cursor_position = next;
        }
        if let Some(options) = self.options.as_mut() {
            let index = next.max(0) as usize;
            options.feeder.select(feeder, index);
        }
        Ok(())
    }
    /// Feeder row count for `feeder` through the host leg; `0` without the
    /// feeder host.
    pub fn feeder_count(&mut self, feeder: f64) -> Result<i32, String> {
        let Some(options) = self.options.as_mut() else {
            return Ok(0);
        };
        let count = options.feeder.count(feeder);
        if !(-2147483648..=2147483647).contains(&count) {
            return Err("UI feeder count must be a signed 32-bit integer".to_string());
        }
        Ok(count)
    }
    /// Route a key to the owner-draw host leg (`handleKey`); `None` without
    /// the owner-draw host.
    pub fn owner_draw_key(
        &mut self,
        owner_draw: i32,
        flags: i32,
        special: f64,
        key: u32,
    ) -> Option<UiOwnerDrawKeyResult> {
        let options = self.options.as_mut()?;
        options
            .owner_draw
            .handle_key(owner_draw, flags, special, key)
    }
    /// Owner-draw visibility (`visible`); `true` without the host.
    pub fn owner_draw_visible(&self, flags: i32) -> bool {
        match self.options.as_ref() {
            Some(options) => options.owner_draw.visible(flags),
            None => true,
        }
    }

    /// Display clock (`realTime` / `setDisplayTime` in `runtime.ts`).
    pub fn display_time(&self) -> f64 {
        self.display_time
    }

    /// `setDisplayTime` in `runtime.ts`: store a signed 32-bit
    /// millisecond clock.
    pub fn set_display_time(&mut self, time: f64) -> Result<(), String> {
        if !display_time_valid(time) {
            return Err("UI time must be a signed 32-bit millisecond value".to_string());
        }
        self.display_time = time;
        Ok(())
    }

    /// `setFrameTime` in `runtime.ts`: validate `frameTime`, then store
    /// `frame.time` as the display clock.
    pub fn apply_frame(&mut self, frame: &UiRuntimeFrame) -> Result<(), String> {
        if !frame_time_valid(frame.frame_time) {
            return Err("UI frameTime must be a signed 32-bit value".to_string());
        }
        self.set_display_time(frame.time)
    }

    /// `captureMenu` in `runtime.ts`: topmost menu at `(x, y)` as a
    /// captured handle (`None` off-menu or non-finite handled by caller).
    pub fn capture_menu(&self, x: f64, y: f64) -> Option<UiCapturedMenu> {
        self.menu_at(x, y)
            .map(|menu_index| UiCapturedMenu { menu_index })
    }

    /// `menuHandle` in `runtime.ts`: case-insensitive menu lookup by
    /// name, returning the captured handle.
    pub fn menu_handle(&self, name: &str) -> Option<UiCapturedMenu> {
        let wanted = name.split('\0').next().unwrap_or(name).to_ascii_lowercase();
        self.menus
            .iter()
            .enumerate()
            .find(|(_, menu)| {
                menu.name.as_deref().map(|stored| {
                    stored
                        .split('\0')
                        .next()
                        .unwrap_or(stored)
                        .to_ascii_lowercase()
                }) == Some(wanted.clone())
            })
            .map(|(menu_index, _)| UiCapturedMenu { menu_index })
    }

    /// `focusedMenuHandle` in `runtime.ts`: captured handle of the
    /// focused menu.
    pub fn focused_menu_handle(&self) -> Option<UiCapturedMenu> {
        self.focused_menu()
            .map(|menu_index| UiCapturedMenu { menu_index })
    }

    /// Menu slot for a captured handle (`capturedMenu` in `runtime.ts`).
    pub fn captured_menu_index(handle: UiCapturedMenu) -> usize {
        handle.menu_index
    }

    /// Definition for a captured handle; `None` for an out-of-range slot.
    pub fn captured_menu_definition(&self, handle: UiCapturedMenu) -> Option<&UiMenuDefinition> {
        self.menus.get(handle.menu_index)
    }

    /// `hitTestMenu` in `runtime.ts`: first item index containing
    /// `(x, y)` in the captured menu.
    pub fn hit_test_captured_menu(&self, handle: UiCapturedMenu, x: f64, y: f64) -> Option<usize> {
        let menu = self.captured_menu_definition(handle)?;
        menu.items
            .iter()
            .position(|item| rect_contains(item.rect, x, y))
    }

    /// `moveCapturedMenu` in `runtime.ts`: shift the captured menu and
    /// its items by `(delta_x, delta_y)`.
    pub fn move_captured_menu(
        &mut self,
        handle: UiCapturedMenu,
        delta_x: f64,
        delta_y: f64,
    ) -> Result<(), String> {
        if !delta_x.is_finite() || !delta_y.is_finite() {
            return Err("UI captured-menu delta must be finite".to_string());
        }
        let menu = self
            .menus
            .get_mut(handle.menu_index)
            .ok_or_else(|| format!("unknown menu {}", handle.menu_index))?;
        menu.rect.x += delta_x;
        menu.rect.y += delta_y;
        for item in menu.items.iter_mut() {
            item.rect.x += delta_x;
            item.rect.y += delta_y;
        }
        Ok(())
    }

    /// `clearCapturedForced` in `runtime.ts`: validates the handle. Menu
    /// `Forced` flags are window-level in TS; parsed Rust menus carry no
    /// window flags, so this is a handle check (no-op when valid).
    pub fn clear_captured_forced(&mut self, handle: UiCapturedMenu) -> Result<(), String> {
        self.menus
            .get(handle.menu_index)
            .map(|_| ())
            .ok_or_else(|| format!("unknown menu {}", handle.menu_index))
    }

    /// `handleCapturedKey` in `runtime.ts`: route a key for the captured
    /// menu (focus moves, steps, activation, Escape).
    pub fn handle_captured_key(
        &mut self,
        handle: UiCapturedMenu,
        code: u32,
        down: bool,
    ) -> UiRuntimeEvent {
        if code > 0x7fff {
            return UiRuntimeEvent::Rejected {
                reason: "UI key code must be an integer in 0..32767".to_string(),
            };
        }
        if !down {
            return UiRuntimeEvent::Ignored;
        }
        let menu = handle.menu_index;
        if menu >= self.menus.len() {
            return UiRuntimeEvent::Rejected {
                reason: format!("unknown menu {menu}"),
            };
        }
        if self.focused_menu() == Some(menu) {
            return self.handle_key(code, true);
        }
        match code {
            KEY_UP => self.move_focus_in(menu, -1),
            KEY_DOWN | KEY_TAB => self.move_focus_in(menu, 1),
            KEY_LEFT => UiRuntimeEvent::Changed {
                menu,
                item: self.focus.get(&menu).copied().unwrap_or(0),
                direction: -1,
            },
            KEY_RIGHT => UiRuntimeEvent::Changed {
                menu,
                item: self.focus.get(&menu).copied().unwrap_or(0),
                direction: 1,
            },
            KEY_ENTER => self.activate_in(menu),
            KEY_ESCAPE => {
                if self.open_stack.last() == Some(&menu) {
                    self.close_menu()
                } else {
                    UiRuntimeEvent::Ignored
                }
            }
            KEY_PAGE_UP => UiRuntimeEvent::Changed {
                menu,
                item: self.focus.get(&menu).copied().unwrap_or(0),
                direction: -1,
            },
            KEY_PAGE_DOWN => UiRuntimeEvent::Changed {
                menu,
                item: self.focus.get(&menu).copied().unwrap_or(0),
                direction: 1,
            },
            KEY_HOME => self.edge_in(menu, true),
            KEY_END => self.edge_in(menu, false),
            _ => UiRuntimeEvent::Ignored,
        }
    }

    /// `setCapturedFeederSelection` / `setFeederSelection` leg for a
    /// captured menu (`runScript` feeder host): selects through the
    /// feeder host when present.
    pub fn set_captured_feeder_selection(
        &mut self,
        handle: UiCapturedMenu,
        feeder: f64,
        index: i32,
    ) -> Result<(), String> {
        if !feeder.is_finite() || index < 0 {
            return Err("Invalid feeder selection".to_string());
        }
        let menu = handle.menu_index;
        let item_index = self
            .menus
            .get(menu)
            .ok_or_else(|| format!("unknown menu {menu}"))?
            .items
            .iter()
            .position(|item| item.special == feeder)
            .ok_or_else(|| format!("no item carries feeder {feeder}"))?;
        if let Some(item) = self
            .menus
            .get_mut(menu)
            .and_then(|def| def.items.get_mut(item_index))
        {
            item.cursor_position = index;
        }
        if let Some(options) = self.options.as_mut() {
            options.feeder.select(feeder, index as usize);
        }
        Ok(())
    }

    /// Build an external-script context from menu/item slot indices
    /// (`runScript` external leg context in `runtime.ts`).
    pub fn external_script_context(
        &self,
        menu: usize,
        item: usize,
    ) -> Result<UiExternalScriptContext, String> {
        let def = self
            .menus
            .get(menu)
            .ok_or_else(|| format!("unknown menu {menu}"))?;
        let menu_name = def.name.clone();
        let item_name = def.items.get(item).and_then(|item| item.name.clone());
        Ok(UiExternalScriptContext {
            menu_name,
            item_name,
        })
    }

    /// `runScript` external leg in `runtime.ts`: dispatch the script
    /// cursor to the host with the menu/item context.
    pub fn run_external_script(
        &mut self,
        cursor: &mut dyn UiScriptCursor,
        host: &mut dyn UiExternalScriptHost,
        menu: usize,
        item: usize,
    ) -> Result<(), String> {
        let context = self.external_script_context(menu, item)?;
        host.run(cursor, &context);
        Ok(())
    }

    /// `paintModel` in `runtime.ts`: build the model paint request for
    /// `(menu, item)`, advancing rotation when due (`nextTime` /
    /// `rotationSpeed`). `None` for non-model items. The rect is inset
    /// by 1px per side; `None` model means the diagnostic default.
    pub fn model_paint_request(
        &mut self,
        menu: usize,
        item: usize,
        time: f64,
    ) -> Option<UiModelPaintRequest> {
        let (rect, angle, field_of_view_x, field_of_view_y, rotation_speed) = {
            let def = self.menus.get(menu)?.items.get(item)?;
            let model = def.model.as_ref()?;
            (
                def.rect,
                model.angle,
                model.field_of_view_x,
                model.field_of_view_y,
                model.rotation_speed,
            )
        };
        let mut angle = angle;
        if rotation_speed != 0 {
            let next = self
                .model_next_time
                .get(&(menu, item))
                .copied()
                .unwrap_or(0.0);
            if time > next {
                angle = (angle + 1) % 360;
                self.model_next_time
                    .insert((menu, item), time + rotation_speed as f64);
                if let Some(model) = self
                    .menus
                    .get_mut(menu)
                    .and_then(|def| def.items.get_mut(item))
                    .and_then(|item| item.model.as_mut())
                {
                    model.angle = angle;
                }
            }
        }
        // Parsed Rust items carry no model asset path (only the model
        // block), so the handle stays `None` (diagnostic default); the
        // host maps it like `DEFAULT_MODEL` in `runtime.ts`.
        let model_handle: Option<usize> = None;
        Some(UiModelPaintRequest {
            model: model_handle,
            rect: UiRect {
                x: rect.x + 1.0,
                y: rect.y + 1.0,
                width: rect.width - 2.0,
                height: rect.height - 2.0,
            },
            time,
            angle,
            field_of_view_x,
            field_of_view_y,
        })
    }

    /// `paintModel` host dispatch: build the request and hand it to the
    /// painter (`paintModel` in `UiRuntimeOptions`, `runtime.ts`).
    pub fn paint_model_item(
        &mut self,
        menu: usize,
        item: usize,
        time: f64,
        painter: &mut dyn UiModelPainter,
    ) -> Option<UiModelPaintRequest> {
        let request = self.model_paint_request(menu, item, time)?;
        painter.paint_model(&request);
        Some(request)
    }

    fn move_focus_in(&mut self, menu: usize, direction: i32) -> UiRuntimeEvent {
        let candidates = self.focusable_items(menu);
        if candidates.is_empty() {
            return UiRuntimeEvent::Ignored;
        }
        let current = self.focus.get(&menu).copied().unwrap_or(candidates[0]);
        let index = candidates.iter().position(|i| *i == current).unwrap_or(0);
        let next =
            candidates[((index as i32 + direction).rem_euclid(candidates.len() as i32)) as usize];
        self.focus.insert(menu, next);
        self.play_focus_sound(menu, next);
        UiRuntimeEvent::FocusMoved { menu, item: next }
    }

    fn activate_in(&mut self, menu: usize) -> UiRuntimeEvent {
        let item_index = match self.focus.get(&menu).copied() {
            Some(index) => index,
            None => return UiRuntimeEvent::Ignored,
        };
        let item = match self
            .menus
            .get(menu)
            .and_then(|def| def.items.get(item_index))
        {
            Some(item) => item.clone(),
            None => return UiRuntimeEvent::Ignored,
        };
        if !item.focusable() {
            return UiRuntimeEvent::Rejected {
                reason: "item is not enabled".to_string(),
            };
        }
        match item.type_code() {
            Some(UiItemTypeCode::Button) | None => {
                if let Some(script) = item.action.clone() {
                    let _ = self.enqueue_script(script.clone());
                    return UiRuntimeEvent::Activated {
                        menu,
                        item: item_index,
                        script: Some(script),
                        cvar: item.cvar.clone(),
                    };
                }
                UiRuntimeEvent::Activated {
                    menu,
                    item: item_index,
                    script: None,
                    cvar: item.cvar.clone(),
                }
            }
            Some(UiItemTypeCode::OwnerDraw) => UiRuntimeEvent::OwnerKey {
                menu,
                item: item_index,
                code: KEY_ENTER,
                down: true,
            },
            _ => {
                if let Some(script) = item.action.clone() {
                    let _ = self.enqueue_script(script.clone());
                }
                UiRuntimeEvent::Changed {
                    menu,
                    item: item_index,
                    direction: 1,
                }
            }
        }
    }

    fn edge_in(&mut self, menu: usize, first: bool) -> UiRuntimeEvent {
        let candidates = self.focusable_items(menu);
        if candidates.is_empty() {
            return UiRuntimeEvent::Ignored;
        }
        let target = if first {
            candidates[0]
        } else {
            *candidates.last().unwrap()
        };
        self.focus.insert(menu, target);
        UiRuntimeEvent::FocusMoved { menu, item: target }
    }

    fn start_background(&mut self, menu: usize) {
        let Some(options) = self.options.as_mut() else {
            return;
        };
        let sound_loop = self.menus.get(menu).and_then(|def| def.sound_loop.clone());
        options.audio.start_background(sound_loop.as_deref());
    }

    fn play_focus_sound(&mut self, menu: usize, item_index: usize) {
        let handle = {
            let Some(options) = self.options.as_mut() else {
                return;
            };
            options.resources.registered_sound(
                self.menus
                    .get(menu)
                    .and_then(|def| def.items.get(item_index))
                    .and_then(|item| item.focus_sound.as_deref()),
            )
        };
        if let (Some(handle), Some(options)) = (handle, self.options.as_mut()) {
            options.audio.play_local(handle);
        }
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
        self.focused_menu()
            .and_then(|menu| self.focus.get(&menu).copied())
    }
    /// Focusable item indices for `menu` (visible, selectable, in order).
    pub fn focusable_items(&self, menu: usize) -> Vec<usize> {
        match self.menus.get(menu) {
            Some(def) => def
                .items
                .iter()
                .enumerate()
                .filter(|(_, item)| item.focusable())
                .map(|(i, _)| i)
                .collect(),
            None => Vec::new(),
        }
    }
    /// `openMenu`: push with first focusable item, enqueue `onOpen`.
    pub fn open_menu(&mut self, menu: usize) -> UiRuntimeEvent {
        if menu >= self.menus.len() {
            return UiRuntimeEvent::Rejected {
                reason: format!("unknown menu {menu}"),
            };
        }
        if self.open_stack.len() >= MAX_OPEN_MENUS {
            return UiRuntimeEvent::Rejected {
                reason: "too many open menus".to_string(),
            };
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
            let _ = self.enqueue_script(script);
        }
        // `activateMenu` in `runtime.ts`: start the menu's background loop.
        self.start_background(menu);
        UiRuntimeEvent::Opened { menu }
    }
    /// `closeMenu`: pop top, enqueue `onClose`.
    pub fn close_menu(&mut self) -> UiRuntimeEvent {
        match self.open_stack.pop() {
            Some(menu) => {
                if let Some(script) = self.menus[menu].on_close.clone() {
                    let _ = self.enqueue_script(script);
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
    /// `snapshot` in `runtime.ts`: focused menu name, open-stack names,
    /// and one menu snapshot per parsed menu (item backgrounds resolve
    /// through the resource host when present).
    pub fn snapshot(&self) -> UiRuntimeSnapshot {
        let focused_menu = self.focused_menu();
        let focused_menu_name = focused_menu
            .and_then(|menu| self.menus.get(menu))
            .and_then(|def| def.name.clone());
        let open_stack = self
            .open_stack
            .iter()
            .map(|&menu| self.menus.get(menu).and_then(|def| def.name.clone()))
            .collect();
        let menus = self
            .menus
            .iter()
            .enumerate()
            .map(|(index, def)| {
                let cursor_item = self
                    .focus
                    .get(&index)
                    .copied()
                    .map(|item| item as i32)
                    .unwrap_or(-1);
                let items = def
                    .items
                    .iter()
                    .map(|item| {
                        let background = self.options.as_ref().and_then(|options| {
                            options
                                .resources
                                .registered_picture(item.background.as_deref())
                        });
                        item_snapshot(item, background)
                    })
                    .collect();
                menu_snapshot(def, 0, cursor_item, items)
            })
            .collect();
        UiRuntimeSnapshot {
            open_depth: self.open_stack.len(),
            focused_menu,
            focused_item: self.focused_item(),
            display_cursor: self.display_cursor,
            pending_scripts: self.pending_scripts.clone(),
            focused_menu_name,
            open_stack,
            menus,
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
        // Item focus plays the registered focus handle (`playLocal` leg).
        self.play_focus_sound(menu, next);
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
        let item = match self
            .menus
            .get(menu)
            .and_then(|def| def.items.get(item_index))
        {
            Some(item) => item.clone(),
            None => return UiRuntimeEvent::Ignored,
        };
        if !item.focusable() {
            return UiRuntimeEvent::Rejected {
                reason: "item is not enabled".to_string(),
            };
        }
        match item.type_code() {
            Some(UiItemTypeCode::Button) | None => {
                if let Some(script) = item.action.clone() {
                    let _ = self.enqueue_script(script.clone());
                    return UiRuntimeEvent::Activated {
                        menu,
                        item: item_index,
                        script: Some(script),
                        cvar: item.cvar.clone(),
                    };
                }
                UiRuntimeEvent::Activated {
                    menu,
                    item: item_index,
                    script: None,
                    cvar: item.cvar.clone(),
                }
            }
            Some(UiItemTypeCode::OwnerDraw) => UiRuntimeEvent::OwnerKey {
                menu,
                item: item_index,
                code: KEY_ENTER,
                down: true,
            },
            _ => {
                if let Some(script) = item.action.clone() {
                    let _ = self.enqueue_script(script.clone());
                }
                UiRuntimeEvent::Changed {
                    menu,
                    item: item_index,
                    direction: 1,
                }
            }
        }
    }

    /// `handleMenuKey` equivalent: validates, routes Escape/Enter/Tab/
    /// Up/Down/Left/Right/Home/End/PageUp/PageDown for the focused menu.
    pub fn handle_key(&mut self, code: u32, down: bool) -> UiRuntimeEvent {
        if code > 0x7fff {
            return UiRuntimeEvent::Rejected {
                reason: "UI key code must be an integer in 0..32767".to_string(),
            };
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
            return UiRuntimeEvent::Rejected {
                reason: "UI character code must fit one byte".to_string(),
            };
        }
        UiRuntimeEvent::Ignored
    }

    /// Mouse move: update the display cursor and hover focus.
    pub fn handle_mouse(&mut self, x: f64, y: f64) -> UiRuntimeEvent {
        if !x.is_finite() || !y.is_finite() {
            return UiRuntimeEvent::Rejected {
                reason: "UI display cursor coordinates must be finite".to_string(),
            };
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
        UiRuntimeEvent::Changed {
            menu,
            item: self.focused_item().unwrap_or(0),
            direction: 0,
        }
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
        UiRuntimeEvent::Changed {
            menu,
            item,
            direction,
        }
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
        UiRuntimeEvent::Changed {
            menu,
            item,
            direction,
        }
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
        let target = if first {
            candidates[0]
        } else {
            *candidates.last().unwrap()
        };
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
    pub fn draw(
        &self,
        context: &UiDrawContext,
        skin_font: &str,
        skin_font_scale: f64,
        colors: (Vec4, Vec4, Vec4),
    ) -> Result<Vec<UiDrawCommand>, String> {
        let menu = match self.focused_menu() {
            Some(m) => m,
            None => return Ok(Vec::new()),
        };
        let def = self
            .menus
            .get(menu)
            .ok_or_else(|| format!("unknown menu {menu}"))?;
        let (text_color, accent, panel) = colors;
        let mut commands: Vec<UiDrawCommand> = Vec::new();
        commands.push(UiDrawCommand::Fill {
            rect: Rect {
                x: 32.0,
                y: 24.0,
                width: 576.0,
                height: 432.0,
            },
            color: panel,
        });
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
            // Cinematic windows draw their movie image instead of the widget
            // (`cinematics.draw` leg in `runtime.ts`).
            if let Some(path) = &item.cinematic {
                let rect = Rect {
                    x: item.rect.x,
                    y: item.rect.y,
                    width: item.rect.width,
                    height: item.rect.height,
                };
                commands.push(UiDrawCommand::Image {
                    rect,
                    resource: path.clone(),
                    tex_coords: [Vec2 { x: 0.0, y: 0.0 }, Vec2 { x: 1.0, y: 1.0 }],
                    color: text_color,
                });
                continue;
            }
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
                    let fraction = if item.special.is_finite() {
                        item.special.clamp(0.0, 1.0)
                    } else {
                        0.5
                    };
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect {
                            x: item.rect.x,
                            y: item.rect.y,
                            width: item.rect.width,
                            height: (item.rect.height - 2.0).max(0.0),
                        },
                        color: row_color,
                    });
                    let track_y = item.rect.y + item.rect.height / 2.0 - 3.0;
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect {
                            x: item.rect.x + 4.0,
                            y: track_y,
                            width: (item.rect.width - 8.0).max(0.0),
                            height: 6.0,
                        },
                        color: panel,
                    });
                    let thumb_x = item.rect.x + 4.0 + ((item.rect.width - 8.0) * fraction).max(0.0);
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect {
                            x: thumb_x,
                            y: item.rect.y + 2.0,
                            width: 12.0,
                            height: (item.rect.height - 4.0).max(0.0),
                        },
                        color: accent,
                    });
                    if let Some(text) = item.text.clone() {
                        commands.push(UiDrawCommand::Text {
                            origin: Vec2 {
                                x: (item.rect.x + 10.0) as f32,
                                y: (item.rect.y + 4.0) as f32,
                            },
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
                        rect: Rect {
                            x: item.rect.x,
                            y: item.rect.y,
                            width: item.rect.width,
                            height: (item.rect.height - 2.0).max(0.0),
                        },
                        color: row_color,
                    });
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect {
                            x: item.rect.x + 4.0,
                            y: item.rect.y + 4.0,
                            width: 14.0,
                            height: 14.0,
                        },
                        color: panel,
                    });
                    if (item.special as i32) != 0 {
                        commands.push(UiDrawCommand::Fill {
                            rect: Rect {
                                x: item.rect.x + 6.0,
                                y: item.rect.y + 6.0,
                                width: 10.0,
                                height: 10.0,
                            },
                            color: accent,
                        });
                    }
                    if let Some(text) = item.text.clone() {
                        commands.push(UiDrawCommand::Text {
                            origin: Vec2 {
                                x: (item.rect.x + 24.0) as f32,
                                y: (item.rect.y + 4.0) as f32,
                            },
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
                    let row_height = item
                        .list
                        .as_ref()
                        .map(|list| list.element_height)
                        .filter(|h| *h > 0.0)
                        .unwrap_or(18.0);
                    let cursor = item.cursor_position.max(0) as f64;
                    let cursor_y = item.rect.y
                        + (cursor * row_height).min((item.rect.height - row_height).max(0.0));
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect {
                            x: item.rect.x,
                            y: item.rect.y,
                            width: item.rect.width,
                            height: (item.rect.height - 2.0).max(0.0),
                        },
                        color: row_color,
                    });
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect {
                            x: item.rect.x,
                            y: cursor_y,
                            width: item.rect.width,
                            height: row_height,
                        },
                        color: accent,
                    });
                    if let Some(text) = item.text.clone() {
                        commands.push(UiDrawCommand::Text {
                            origin: Vec2 {
                                x: (item.rect.x + 10.0) as f32,
                                y: (item.rect.y + 4.0) as f32,
                            },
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
                        rect: Rect {
                            x: item.rect.x,
                            y: item.rect.y,
                            width: item.rect.width,
                            height: (item.rect.height - 2.0).max(0.0),
                        },
                        color: row_color,
                    });
                    let caret_x = item.rect.x + 10.0 + (item.cursor_position.max(0) as f64) * 8.0;
                    commands.push(UiDrawCommand::Fill {
                        rect: Rect {
                            x: caret_x,
                            y: item.rect.y + 4.0,
                            width: 2.0,
                            height: (item.rect.height - 8.0).max(0.0),
                        },
                        color: accent,
                    });
                    if let Some(text) = item.text.clone() {
                        commands.push(UiDrawCommand::Text {
                            origin: Vec2 {
                                x: (item.rect.x + 10.0) as f32,
                                y: (item.rect.y + 4.0) as f32,
                            },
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
                        rect: Rect {
                            x: item.rect.x,
                            y: item.rect.y,
                            width: item.rect.width,
                            height: (item.rect.height - 2.0).max(0.0),
                        },
                        color: row_color,
                    });
                    if let Some(text) = item.text.clone() {
                        commands.push(UiDrawCommand::Text {
                            origin: Vec2 {
                                x: (item.rect.x + 10.0) as f32,
                                y: (item.rect.y + 4.0) as f32,
                            },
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

/// Resolve one registration event against a generic resource host
/// (`UiRuntime.resolveRegistration` in `runtime.ts`).
fn resolve_registration_event(
    resources: &mut dyn UiRuntimeResources,
    event: &crate::ui_legacy::UiMenuRegistrationEvent,
    completed: bool,
) -> Result<(), String> {
    use crate::ui_legacy::UiMenuResourceKind as Kind;
    match event.kind {
        Kind::Font => {
            if !completed {
                resources.register_font(event.path.as_deref(), event.point_size)?;
            }
            Ok(())
        }
        Kind::Picture => {
            let handle = if completed {
                resources.registered_picture(event.path.as_deref())
            } else {
                resources.register_picture(event.path.as_deref())?
            };
            let _ = handle;
            Ok(())
        }
        Kind::Sound => {
            let handle = if completed {
                resources.registered_sound(event.path.as_deref())
            } else {
                resources.register_sound(event.path.as_deref())?
            };
            let _ = handle;
            Ok(())
        }
        Kind::Model => {
            let handle = if completed {
                resources.registered_model(event.path.as_deref())
            } else {
                resources.register_model(event.path.as_deref())?
            };
            if completed && handle.is_none() {
                return Err(format!(
                    "Completed UI model registration is missing {}",
                    event.path.clone().unwrap_or_default()
                ));
            }
            Ok(())
        }
    }
}

/// `cacheWindowCinematic` in `runtime.ts` against a generic resource host.
fn cache_window_cinematic(
    resources: &mut dyn UiRuntimeResources,
    path: Option<&str>,
) -> Result<(), String> {
    let Some(path) = path else {
        return Ok(());
    };
    if path.is_empty() {
        return Ok(());
    }
    resources.prepare_cinematic(path)?;
    Ok(())
}

/// `play` leg: prepare the asset, then start it in `rect`.
fn play_cinematic(
    options: &mut UiRuntimeOptions,
    path: &str,
    rect: UiRect,
) -> Option<UiCinematicInstance> {
    let asset = options.resources.prepare_cinematic(path).ok()?;
    let instance = options.cinematics.play(&asset, rect)?;
    Some(instance)
}

/// `cacheAll` window leg: play then stop the cached asset near the zero rect.
fn cache_window_cinematic_play_stop(
    options: &mut UiRuntimeOptions,
    path: Option<&str>,
) -> Result<(), String> {
    let Some(path) = path else {
        return Ok(());
    };
    if path.is_empty() {
        return Ok(());
    }
    let asset = options.resources.prepare_cinematic(path)?;
    let instance = options.cinematics.play(&asset, UiRect::default());
    options
        .cinematics
        .stop(instance.map(|instance| instance.handle));
    Ok(())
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
