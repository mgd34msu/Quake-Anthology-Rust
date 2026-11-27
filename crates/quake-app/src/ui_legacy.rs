// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy UI limits and menu definition parsing.
//! Port of `src/ui/common/legacy/menu.ts` (limits, definitions) and
//! `src/ui/common/legacy/team-arena/memory.ts` (`TeamArenaUiMemory`) plus
//! HUD layout kernels from `src/ui/hud/index.ts` (`hudVitalRects`) and
//! `src/ui/hud/weapon.ts` (`hudStatusRows`).

use std::collections::HashMap;

use quake_contracts::math::Vec4;

/// `MAX_UI_MENUS`.
pub const MAX_UI_MENUS: usize = 64;
/// `MAX_UI_MENU_ITEMS`.
pub const MAX_UI_MENU_ITEMS: usize = 96;
/// `MAX_UI_COLOR_RANGES`.
pub const MAX_UI_COLOR_RANGES: usize = 10;
/// `MAX_UI_LIST_COLUMNS`.
pub const MAX_UI_LIST_COLUMNS: usize = 16;
/// `MAX_UI_MULTI_CHOICES`.
pub const MAX_UI_MULTI_CHOICES: usize = 31;
/// `MAX_UI_SCRIPT_BYTES`.
pub const MAX_UI_SCRIPT_BYTES: usize = 1023;
/// `MAX_HUD_MENU_SET_BYTES`.
pub const MAX_HUD_MENU_SET_BYTES: usize = 4095;
/// Bounded script nesting in `UiRuntime` (`runtime.ts`).
pub const MAX_SCRIPT_DEPTH: usize = 64;
/// Bounded open-menu stack in `UiRuntime` (`runtime.ts`).
pub const MAX_OPEN_MENUS: usize = 16;

/// `UiWindowFlag` (`menu.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiWindowFlag {
    MouseOver = 0x0000_0001,
    HasFocus = 0x0000_0002,
    Visible = 0x0000_0004,
    Grey = 0x0000_0008,
    Decoration = 0x0000_0010,
    FadingOut = 0x0000_0020,
    FadingIn = 0x0000_0040,
    MouseOverText = 0x0000_0080,
    InTransition = 0x0000_0100,
    ForeColorSet = 0x0000_0200,
    Horizontal = 0x0000_0400,
    ListLeftArrow = 0x0000_0800,
    ListRightArrow = 0x0000_1000,
    ListThumb = 0x0000_2000,
    ListPageUp = 0x0000_4000,
    ListPageDown = 0x0000_8000,
    Orbiting = 0x0001_0000,
    OutOfBoundsClick = 0x0002_0000,
    Wrapped = 0x0004_0000,
    AutoWrapped = 0x0008_0000,
    Forced = 0x0010_0000,
    Popup = 0x0020_0000,
    BackColorSet = 0x0040_0000,
    TimedVisible = 0x0080_0000,
}

impl UiWindowFlag {
    /// Numeric value of the flag.
    pub fn value(self) -> u32 {
        self as u32
    }
}

/// `UiItemTypeCode` (`menu.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum UiItemTypeCode {
    Text = 0,
    Button = 1,
    RadioButton = 2,
    CheckBox = 3,
    EditField = 4,
    Combo = 5,
    ListBox = 6,
    Model = 7,
    OwnerDraw = 8,
    NumericField = 9,
    Slider = 10,
    YesNo = 11,
    Multi = 12,
    Bind = 13,
}

impl UiItemTypeCode {
    /// Decode a `type` integer; unknown values map to `None`.
    pub fn from_code(code: i32) -> Option<UiItemTypeCode> {
        Some(match code {
            0 => UiItemTypeCode::Text,
            1 => UiItemTypeCode::Button,
            2 => UiItemTypeCode::RadioButton,
            3 => UiItemTypeCode::CheckBox,
            4 => UiItemTypeCode::EditField,
            5 => UiItemTypeCode::Combo,
            6 => UiItemTypeCode::ListBox,
            7 => UiItemTypeCode::Model,
            8 => UiItemTypeCode::OwnerDraw,
            9 => UiItemTypeCode::NumericField,
            10 => UiItemTypeCode::Slider,
            11 => UiItemTypeCode::YesNo,
            12 => UiItemTypeCode::Multi,
            13 => UiItemTypeCode::Bind,
            _ => return None,
        })
    }
}

/// `UiCvarRule` (`menu.ts`): cvar enable/disable/show/hide rule with the
/// brace-balanced script that runs when the rule fires. Script text uses
/// the same flattened `Option<String>` form as [`UiItemDefinition`]
/// scripts (TS `UiScript.text` bounded by `MAX_UI_SCRIPT_BYTES`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiCvarRule {
    Enable { script: Option<String> },
    Disable { script: Option<String> },
    Show { script: Option<String> },
    Hide { script: Option<String> },
}

impl UiCvarRule {
    /// Rule kind name (`enable`/`disable`/`show`/`hide`).
    pub fn kind(&self) -> &'static str {
        match self {
            UiCvarRule::Enable { .. } => "enable",
            UiCvarRule::Disable { .. } => "disable",
            UiCvarRule::Show { .. } => "show",
            UiCvarRule::Hide { .. } => "hide",
        }
    }
    /// Rule script text.
    pub fn script(&self) -> Option<&str> {
        match self {
            UiCvarRule::Enable { script } => script.as_deref(),
            UiCvarRule::Disable { script } => script.as_deref(),
            UiCvarRule::Show { script } => script.as_deref(),
            UiCvarRule::Hide { script } => script.as_deref(),
        }
    }
    /// `cvarFlags` encoding in `MutableItem::cvarRule`
    /// (`enable` = 1, `disable` = 2, `show` = 4, `hide` = 8).
    pub fn flags(&self) -> i32 {
        match self {
            UiCvarRule::Enable { .. } => 1,
            UiCvarRule::Disable { .. } => 2,
            UiCvarRule::Show { .. } => 4,
            UiCvarRule::Hide { .. } => 8,
        }
    }
    /// Rebuild a rule from `cvarFlags` + script (TS `cvarRule` getter:
    /// low 4 bits select the first set rule, otherwise `None`).
    pub fn from_flags(flags: i32, script: Option<String>) -> Option<UiCvarRule> {
        if flags & 15 == 0 {
            return None;
        }
        if flags & 1 != 0 {
            Some(UiCvarRule::Enable { script })
        } else if flags & 2 != 0 {
            Some(UiCvarRule::Disable { script })
        } else if flags & 4 != 0 {
            Some(UiCvarRule::Show { script })
        } else if flags & 8 != 0 {
            Some(UiCvarRule::Hide { script })
        } else {
            None
        }
    }
}

/// `UiItemBehavior` (`menu.ts`): per-type behavior payload derived from
/// the item `type` plus its `typeData`. `Text` carries an optional edit
/// definition; `EditField`/`NumericField`/`Slider`/`YesNo`/`Bind`
/// require one (defaulted when the parser has not allocated it);
/// `ListBox` requires the list definition; `Model`/`Multi` carry
/// optional definitions; `Unknown` preserves unknown numeric codes.
#[derive(Clone, Debug, PartialEq)]
pub enum UiItemBehavior {
    Text { edit: Option<UiEditFieldDefinition> },
    Button,
    RadioButton,
    CheckBox,
    EditField { edit: UiEditFieldDefinition },
    Combo,
    ListBox { list: UiListBoxDefinition },
    Model { model: Option<UiModelDefinition> },
    OwnerDraw,
    NumericField { edit: UiEditFieldDefinition },
    Slider { edit: UiEditFieldDefinition },
    YesNo { edit: UiEditFieldDefinition },
    Multi { multi: Option<UiMultiDefinition> },
    Bind { edit: UiEditFieldDefinition },
    Unknown { item_type: i32 },
}

/// `UiRect` (`menu.ts`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UiRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `UiColorRange` (`menu.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiColorRange {
    pub low: f64,
    pub high: f64,
    pub color: Vec4,
}

/// `UiFontReference` (`menu.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct UiFontReference {
    pub path: Option<String>,
    pub point_size: i32,
}

/// `UiEditFieldDefinition` (`menu.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct UiEditFieldDefinition {
    pub minimum: f64,
    pub maximum: f64,
    pub default_value: f64,
    pub range: f64,
    pub max_chars: i32,
    pub max_paint_chars: i32,
    pub paint_offset: f64,
}

impl Default for UiEditFieldDefinition {
    fn default() -> Self {
        UiEditFieldDefinition {
            minimum: 0.0,
            maximum: 0.0,
            default_value: 0.0,
            range: 0.0,
            max_chars: 0,
            max_paint_chars: 0,
            paint_offset: 0.0,
        }
    }
}

/// `UiListColumn` (`menu.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiListColumn {
    pub position: i32,
    pub width: i32,
    pub max_chars: i32,
}

/// `UiListBoxDefinition` (`menu.ts`; `start/end/cursor` positions reset by
/// the parser after each list item, mirroring `parseMenu`).
#[derive(Clone, Debug, PartialEq)]
pub struct UiListBoxDefinition {
    pub start_position: i32,
    pub end_position: i32,
    pub draw_padding: f64,
    pub cursor_position: i32,
    pub element_width: f64,
    pub element_height: f64,
    pub element_style: i32,
    pub columns: Vec<UiListColumn>,
    pub double_click: Option<String>,
    pub not_selectable: bool,
}

impl Default for UiListBoxDefinition {
    fn default() -> Self {
        UiListBoxDefinition {
            start_position: 0,
            end_position: 0,
            draw_padding: 0.0,
            cursor_position: 0,
            element_width: 0.0,
            element_height: 0.0,
            element_style: 0,
            columns: Vec::new(),
            double_click: None,
            not_selectable: false,
        }
    }
}

/// One `cvarStrList` / `cvarFloatList` choice (`UiMultiDefinition`).
#[derive(Clone, Debug, PartialEq)]
pub struct UiMultiChoice {
    pub label: String,
    pub string_value: Option<String>,
    pub number_value: f64,
}

/// `UiMultiDefinition` (`menu.ts`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiMultiDefinition {
    pub choices: Vec<UiMultiChoice>,
    pub string_definition: bool,
}

/// `UiModelDefinition` (`menu.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct UiModelDefinition {
    pub angle: i32,
    pub origin: [f64; 3],
    pub field_of_view_x: f64,
    pub field_of_view_y: f64,
    pub rotation_speed: i32,
}

impl Default for UiModelDefinition {
    fn default() -> Self {
        UiModelDefinition {
            angle: 0,
            origin: [0.0; 3],
            field_of_view_x: 0.0,
            field_of_view_y: 0.0,
            rotation_speed: 0,
        }
    }
}

/// `UiItemDefinition` (`menu.ts`): flattened retained form. Script fields
/// store the brace-balanced script text (bounded by `MAX_UI_SCRIPT_BYTES`)
/// exactly as `UiScript.text` does in TS.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiItemDefinition {
    pub name: Option<String>,
    pub text: Option<String>,
    pub group: Option<String>,
    pub item_type: i32,
    pub rect: UiRect,
    pub flags: u32,
    pub style: i32,
    pub border: i32,
    pub border_size: f64,
    pub owner_draw: i32,
    pub owner_draw_flags: i32,
    pub alignment: i32,
    pub text_alignment: i32,
    pub text_align_x: f64,
    pub text_align_y: f64,
    pub text_scale: f64,
    pub text_style: i32,
    pub back_color: Vec4,
    pub fore_color: Vec4,
    pub border_color: Vec4,
    pub outline_color: Vec4,
    pub background: Option<String>,
    pub action: Option<String>,
    pub on_focus: Option<String>,
    pub leave_focus: Option<String>,
    pub mouse_enter: Option<String>,
    pub mouse_exit: Option<String>,
    pub mouse_enter_text: Option<String>,
    pub mouse_exit_text: Option<String>,
    pub cvar: Option<String>,
    pub cvar_test: Option<String>,
    pub cvar_rule: Option<UiCvarRule>,
    pub cvar_flags: i32,
    pub cvar_script: Option<String>,
    pub focus_sound: Option<String>,
    pub color_ranges: Vec<UiColorRange>,
    pub special: f64,
    pub cursor_position: i32,
    pub edit: Option<UiEditFieldDefinition>,
    pub list: Option<UiListBoxDefinition>,
    pub multi: Option<UiMultiDefinition>,
    pub model: Option<UiModelDefinition>,
    pub not_selectable: bool,
    pub decoration: bool,
    pub wrapped: bool,
    pub auto_wrapped: bool,
    pub horizontal_scroll: bool,
    pub feeder: Option<f64>,
    pub cinematic: Option<String>,
}

impl UiItemDefinition {
    /// Whether the item can receive focus (`Visible && !notselectable`).
    pub fn focusable(&self) -> bool {
        (self.flags & UiWindowFlag::Visible.value()) != 0
            && !self.not_selectable
            && !self.decoration
    }
    /// `UiItemTypeCode` decoding for this item, `None` for unknown codes.
    pub fn type_code(&self) -> Option<UiItemTypeCode> {
        UiItemTypeCode::from_code(self.item_type)
    }
    /// `UiItemBehavior` (`MutableItem::behavior`): discriminated payload
    /// for this item's `type`. Edit/list model-multi data clones the
    /// retained fields; required edit/list data falls back to a default
    /// when the parser has not allocated it (TS throws on NULL
    /// `typeData`); unknown codes yield [`UiItemBehavior::Unknown`].
    pub fn behavior(&self) -> UiItemBehavior {
        let edit = self.edit.clone().unwrap_or_default();
        match self.type_code() {
            Some(UiItemTypeCode::Text) => UiItemBehavior::Text {
                edit: self.edit.clone(),
            },
            Some(UiItemTypeCode::Button) => UiItemBehavior::Button,
            Some(UiItemTypeCode::RadioButton) => UiItemBehavior::RadioButton,
            Some(UiItemTypeCode::CheckBox) => UiItemBehavior::CheckBox,
            Some(UiItemTypeCode::EditField) => UiItemBehavior::EditField { edit },
            Some(UiItemTypeCode::Combo) => UiItemBehavior::Combo,
            Some(UiItemTypeCode::ListBox) => UiItemBehavior::ListBox {
                list: self.list.clone().unwrap_or_default(),
            },
            Some(UiItemTypeCode::Model) => UiItemBehavior::Model {
                model: self.model.clone(),
            },
            Some(UiItemTypeCode::OwnerDraw) => UiItemBehavior::OwnerDraw,
            Some(UiItemTypeCode::NumericField) => UiItemBehavior::NumericField { edit },
            Some(UiItemTypeCode::Slider) => UiItemBehavior::Slider { edit },
            Some(UiItemTypeCode::YesNo) => UiItemBehavior::YesNo { edit },
            Some(UiItemTypeCode::Multi) => UiItemBehavior::Multi {
                multi: self.multi.clone(),
            },
            Some(UiItemTypeCode::Bind) => UiItemBehavior::Bind { edit },
            None => UiItemBehavior::Unknown {
                item_type: self.item_type,
            },
        }
    }
    /// Rebuild the cvar rule from `cvar_flags` + `cvar_script`
    /// (TS `cvarRule` getter). Explicit [`UiItemDefinition::cvar_rule`]
    /// wins when present.
    pub fn cvar_rule_from_flags(&self) -> Option<UiCvarRule> {
        if let Some(rule) = &self.cvar_rule {
            return Some(rule.clone());
        }
        UiCvarRule::from_flags(self.cvar_flags, self.cvar_script.clone())
    }
}

/// `UiMenuDefinition` (`menu.ts`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiMenuDefinition {
    pub name: Option<String>,
    pub font: Option<String>,
    pub full_screen: bool,
    pub rect: UiRect,
    pub style: i32,
    pub border: i32,
    pub border_size: f64,
    pub owner_draw: i32,
    pub owner_draw_flags: i32,
    pub focus_color: Vec4,
    pub disable_color: Vec4,
    pub on_open: Option<String>,
    pub on_close: Option<String>,
    pub on_escape: Option<String>,
    pub sound_loop: Option<String>,
    pub cinematic: Option<String>,
    pub fade_clamp: f64,
    pub fade_cycle: i32,
    pub fade_amount: f64,
    pub items: Vec<UiItemDefinition>,
}

/// `UiGlobalAssets` (`menu.ts`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiGlobalAssets {
    pub text_font: Option<UiFontReference>,
    pub small_font: Option<UiFontReference>,
    pub big_font: Option<UiFontReference>,
    pub cursor: Option<String>,
    pub gradient_bar: Option<String>,
    pub menu_enter_sound: Option<String>,
    pub menu_exit_sound: Option<String>,
    pub menu_buzz_sound: Option<String>,
    pub item_focus_sound: Option<String>,
    pub fade_clamp: f64,
    pub fade_cycle: i32,
    pub fade_amount: f64,
    pub shadow_x: f64,
    pub shadow_y: f64,
    pub shadow_color: Vec4,
    pub shadow_fade_clamp: f64,
}

/// `UiMenuRegistrationEvent` kind (`menu.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiMenuResourceKind {
    Font,
    Picture,
    Sound,
    Model,
}

/// One registration request recorded while parsing (`UiMenuRegistrationEvent`
/// in `menu.ts`): `path` is `None` for null references; `point_size` is only
/// meaningful for [`UiMenuResourceKind::Font`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiMenuRegistrationEvent {
    pub kind: UiMenuResourceKind,
    pub path: Option<String>,
    pub point_size: i32,
}

impl UiMenuRegistrationEvent {
    pub fn font(path: Option<String>, point_size: i32) -> Self {
        UiMenuRegistrationEvent {
            kind: UiMenuResourceKind::Font,
            path,
            point_size,
        }
    }
    pub fn picture(path: Option<String>) -> Self {
        UiMenuRegistrationEvent {
            kind: UiMenuResourceKind::Picture,
            path,
            point_size: 0,
        }
    }
    pub fn sound(path: Option<String>) -> Self {
        UiMenuRegistrationEvent {
            kind: UiMenuResourceKind::Sound,
            path,
            point_size: 0,
        }
    }
    pub fn model(path: Option<String>) -> Self {
        UiMenuRegistrationEvent {
            kind: UiMenuResourceKind::Model,
            path,
            point_size: 0,
        }
    }
}

/// Deferred vs completed registration (`UiMenuRegistrationState` in `menu.ts`):
/// `completed` means the sink already registered each event, so the runtime
/// resolves through `registered_*` lookups instead of `register_*` calls.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiMenuRegistrationState {
    pub completed: bool,
    pub events: Vec<UiMenuRegistrationEvent>,
}

/// Parsed menu definitions plus assets and diagnostics.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiParsedMenus {
    pub menus: Vec<UiMenuDefinition>,
    pub assets: UiGlobalAssets,
    pub loaded_files: Vec<String>,
    pub diagnostics: Vec<String>,
    pub registration: UiMenuRegistrationState,
}

/// `UiMenuAssetPublication` (`menu.ts`): one published asset field. Every
/// [`UiGlobalAssets`] field except `shadowColor` has a dedicated variant;
/// the shadow color publishes per component, and the menu font latch
/// publishes `FontRegistered`. `CursorStr` carries the raw cursor string
/// reference (`None` for a null source), matching the TS sink event.
#[derive(Clone, Debug, PartialEq)]
pub enum UiMenuAssetPublication {
    TextFont(UiFontReference),
    SmallFont(UiFontReference),
    BigFont(UiFontReference),
    Cursor(String),
    GradientBar(String),
    MenuEnterSound(String),
    MenuExitSound(String),
    MenuBuzzSound(String),
    ItemFocusSound(String),
    FadeClamp(f64),
    FadeCycle(i32),
    FadeAmount(f64),
    ShadowX(f64),
    ShadowY(f64),
    ShadowColorComponent { component: &'static str, value: f64 },
    ShadowFadeClamp(f64),
    FontRegistered(bool),
    CursorStr(Option<UiStringReference>),
}

impl UiMenuAssetPublication {
    /// Publication field name (`UiMenuAssetSink` field tag).
    pub fn field(&self) -> &'static str {
        match self {
            UiMenuAssetPublication::TextFont(_) => "textFont",
            UiMenuAssetPublication::SmallFont(_) => "smallFont",
            UiMenuAssetPublication::BigFont(_) => "bigFont",
            UiMenuAssetPublication::Cursor(_) => "cursor",
            UiMenuAssetPublication::GradientBar(_) => "gradientBar",
            UiMenuAssetPublication::MenuEnterSound(_) => "menuEnterSound",
            UiMenuAssetPublication::MenuExitSound(_) => "menuExitSound",
            UiMenuAssetPublication::MenuBuzzSound(_) => "menuBuzzSound",
            UiMenuAssetPublication::ItemFocusSound(_) => "itemFocusSound",
            UiMenuAssetPublication::FadeClamp(_) => "fadeClamp",
            UiMenuAssetPublication::FadeCycle(_) => "fadeCycle",
            UiMenuAssetPublication::FadeAmount(_) => "fadeAmount",
            UiMenuAssetPublication::ShadowX(_) => "shadowX",
            UiMenuAssetPublication::ShadowY(_) => "shadowY",
            UiMenuAssetPublication::ShadowColorComponent { .. } => "shadowColorComponent",
            UiMenuAssetPublication::ShadowFadeClamp(_) => "shadowFadeClamp",
            UiMenuAssetPublication::FontRegistered(_) => "fontRegistered",
            UiMenuAssetPublication::CursorStr(_) => "cursorStr",
        }
    }
}

/// `UiMenuAssetSink` (`menu.ts`): host receives each asset publication
/// as the parser stores it.
pub trait UiMenuAssetSink {
    /// Publish one asset field update.
    fn publish(&mut self, event: UiMenuAssetPublication);
}

/// Collecting [`UiMenuAssetSink`] for hosts that retain publications.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiMenuAssetCollector {
    /// Publications in parse order.
    pub events: Vec<UiMenuAssetPublication>,
}

impl UiMenuAssetSink for UiMenuAssetCollector {
    fn publish(&mut self, event: UiMenuAssetPublication) {
        self.events.push(event);
    }
}

impl UiMenuAssetSink for Vec<UiMenuAssetPublication> {
    fn publish(&mut self, event: UiMenuAssetPublication) {
        self.push(event);
    }
}

/// `UiMenuMemoryOwnership` (`menu.ts`): whether retained menu storage
/// is backed by the QVM32 pool.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UiMenuMemoryOwnership {
    /// Unaccounted storage (parser-owned string literals).
    #[default]
    Unaccounted,
    /// Backed by the retained QVM32 pool ([`TeamArenaUiMemory`]).
    Qvm32,
}

/// `UiMenuDefinitions` (`menu.ts`): finalized parse result. `font_registered`
/// records whether the global text font latch has fired (first menu
/// `font` keyword registers the default font).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiMenuDefinitions {
    pub memory: UiMenuMemoryOwnership,
    pub menus: Vec<UiMenuDefinition>,
    pub assets: UiGlobalAssets,
    pub loaded_files: Vec<String>,
    pub diagnostics: Vec<String>,
    pub registration: UiMenuRegistrationState,
    pub font_registered: bool,
}

impl UiParsedMenus {
    /// Convert into [`UiMenuDefinitions`]: unaccounted memory plus the
    /// current font latch state, as `UiMenuSourceParser::load` returns.
    pub fn into_definitions(self, font_registered: bool) -> UiMenuDefinitions {
        UiMenuDefinitions {
            memory: UiMenuMemoryOwnership::Unaccounted,
            menus: self.menus,
            assets: self.assets,
            loaded_files: self.loaded_files,
            diagnostics: self.diagnostics,
            registration: self.registration,
            font_registered,
        }
    }
}

/// `UiMenuLoadPlan` (`menu.ts`): `loadmenu` entry point. The HUD set is
/// the only plan (`kind: "hud"`), so the plan carries its set path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiMenuLoadPlan {
    pub set_path: String,
}

impl UiMenuLoadPlan {
    /// `defaultHudMenuPlan`: the HUD set path `ui/hud.txt`.
    pub fn hud() -> UiMenuLoadPlan {
        UiMenuLoadPlan {
            set_path: default_hud_menu_plan().to_string(),
        }
    }
}

/// Validate a menu count against source limits (kept from the port stub).
pub fn menu_count_valid(menus: usize, items: usize) -> bool {
    menus <= MAX_UI_MENUS && items <= MAX_UI_MENU_ITEMS
}

/// Validate a script size against source limits.
pub fn script_size_valid(bytes: usize) -> bool {
    bytes <= MAX_UI_SCRIPT_BYTES
}

/// `defaultHudMenuPlan` (`menu.ts`): the `loadmenu` set path.
pub fn default_hud_menu_plan() -> &'static str {
    "ui/hud.txt"
}

// ---------------------------------------------------------------------------
// Menu source tokenizer and parser (`UiMenuSourceParser`, `menu.ts`)
// ---------------------------------------------------------------------------

/// One COM text token. `quoted` marks `"..."` sources (value excludes quotes);
/// `line` is the 1-based source line where the token starts (feeds
/// [`UiMenuTokenPosition`]).
#[derive(Clone, Debug, PartialEq)]
struct Token {
    value: String,
    quoted: bool,
    line: i32,
}

/// Tokenize COM menu text: whitespace separated, `{`/`}`/`;` structural,
/// `"..."` quoted (no escapes, matching `CommonParseState`), `//` comments.
fn tokenize(text: &str) -> Vec<Token> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    let mut line: i32 = 1;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'\n' {
            line += 1;
        }
        if (b as char).is_whitespace() {
            i += 1;
            continue;
        }
        if b == b'{' || b == b'}' || b == b';' {
            tokens.push(Token {
                value: (b as char).to_string(),
                quoted: false,
                line,
            });
            i += 1;
            continue;
        }
        if b == b'"' {
            let token_line = line;
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != b'"' && bytes[i] != b'\n' {
                i += 1;
            }
            tokens.push(Token {
                value: text[start..i].to_string(),
                quoted: true,
                line: token_line,
            });
            if i < bytes.len() && bytes[i] == b'"' {
                i += 1;
            }
            continue;
        }
        let start = i;
        let token_line = line;
        while i < bytes.len() {
            let c = bytes[i];
            if (c as char).is_whitespace() || c == b'{' || c == b'}' || c == b';' || c == b'"' {
                break;
            }
            if c == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                break;
            }
            i += 1;
        }
        tokens.push(Token {
            value: text[start..i].to_string(),
            quoted: false,
            line: token_line,
        });
    }
    tokens
}

/// Errors surface as source diagnostics strings (TS `fail`/`sourceError`).
#[derive(Clone, Debug, PartialEq)]
struct ParseFault {
    message: String,
}

struct Cursor {
    tokens: Vec<Token>,
    pos: usize,
    path: String,
}

impl Cursor {
    fn new(text: &str, path: &str) -> Cursor {
        Cursor {
            tokens: tokenize(text),
            pos: 0,
            path: path.to_string(),
        }
    }
    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.pos).cloned();
        if token.is_some() {
            self.pos += 1;
        }
        token
    }
    fn loc(&self) -> String {
        format!("{}:token {}", self.path, self.pos)
    }
    fn fault(&self, message: &str) -> ParseFault {
        ParseFault {
            message: format!("{} at {}", message, self.loc()),
        }
    }
    fn expect(&mut self, want: &str, what: &str) -> Result<Token, ParseFault> {
        match self.next() {
            Some(token) if token.value == want => Ok(token),
            Some(token) => Err(self.fault(&format!(
                "expected {} but found {} ({})",
                want, token.value, what
            ))),
            None => Err(self.fault(&format!("end of file: {}", what))),
        }
    }
    fn expect_any(&mut self, what: &str) -> Result<Token, ParseFault> {
        match self.next() {
            Some(token) => Ok(token),
            None => Err(self.fault(&format!("end of file: {}", what))),
        }
    }
    /// `readInt`: optional leading `-` then a fresh token; `int32` range.
    fn read_int(&mut self) -> Result<i32, ParseFault> {
        let mut token = self.expect_any("expected integer")?;
        let mut negative = false;
        if token.value == "-" {
            negative = true;
            token = self.expect_any("expected integer after minus sign")?;
        }
        let value: i64 = token
            .value
            .parse()
            .map_err(|_| self.fault(&format!("expected integer but found {}", token.value)))?;
        let stored: i32 = value as i32;
        Ok(if negative { -stored } else { stored })
    }
    /// `readFloat`: optional leading `-`; `fround` to `f32` precision.
    fn read_float(&mut self) -> Result<f64, ParseFault> {
        let mut token = self.expect_any("expected float")?;
        let mut negative = false;
        if token.value == "-" {
            negative = true;
            token = self.expect_any("expected float after minus sign")?;
        }
        let value: f64 = token
            .value
            .parse()
            .map_err(|_| self.fault(&format!("expected float but found {}", token.value)))?;
        let stored = value as f32;
        Ok(if negative {
            (-stored) as f64
        } else {
            stored as f64
        })
    }
    fn read_string(&mut self) -> Result<Option<String>, ParseFault> {
        let token = self.expect_any("expected string")?;
        let value = token.value;
        if value == "}" {
            return Err(self.fault("expected string but found }"));
        }
        Ok(Some(value))
    }
    fn read_rect(&mut self) -> Result<UiRect, ParseFault> {
        Ok(UiRect {
            x: self.read_float()?,
            y: self.read_float()?,
            width: self.read_float()?,
            height: self.read_float()?,
        })
    }
    fn read_color(&mut self) -> Result<Vec4, ParseFault> {
        Ok(Vec4 {
            x: self.read_float()? as f32,
            y: self.read_float()? as f32,
            z: self.read_float()? as f32,
            w: self.read_float()? as f32,
        })
    }
    /// `readScript`: consume one `{ ... }` balanced block, returning its
    /// inner text joined with spaces. Rejects oversize scripts.
    fn read_script(&mut self) -> Result<Option<String>, ParseFault> {
        let open = self.expect_any("expected script block")?;
        if !open.value.starts_with('{') {
            return Err(self.fault(&format!(
                "expected {{ before script but found {}",
                open.value
            )));
        }
        let mut depth: i32 = 1;
        let mut parts: Vec<String> = Vec::new();
        if open.value.len() > 1 {
            parts.push(open.value[1..].to_string());
            depth += open.value.matches('{').count() as i32 - 1;
        }
        while depth > 0 {
            let token = self.expect_any("end of file inside script")?;
            if token.value == "{" {
                depth += 1;
            } else if token.value == "}" {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            } else if token.value.starts_with('{') {
                depth += (token.value.matches('{').count() as i32) - 1;
                if token.value.ends_with('}') {
                    depth -= (token.value.matches('}').count() as i32) - 1;
                }
            } else if token.value.starts_with('}') {
                depth -= (token.value.matches('}').count() as i32) - 1;
                if depth <= 0 {
                    break;
                }
            }
            parts.push(token.value.clone());
        }
        let text = parts.join(" ");
        if text.len() > MAX_UI_SCRIPT_BYTES {
            return Err(self.fault("UI script exceeds 1023 bytes"));
        }
        Ok(Some(text))
    }
}

// ---------------------------------------------------------------------------
// Token cursor (`UiMenuTokenCursor` / `UiMenuTokenSource` in `menu.ts`)
// ---------------------------------------------------------------------------

/// One token delivered by a [`UiMenuTokenSource`]: the token text (quotes
/// excluded for `"..."` sources) and whether it was quoted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiMenuToken {
    pub text: String,
    pub quoted: bool,
}

/// Reader position (`ScriptSourcePosition` in
/// `content/legacy-script/preprocessor.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiMenuTokenPosition {
    pub filename: String,
    pub line: i32,
}

/// Token source behind [`UiMenuTokenCursor`] (`UiMenuTokenSource` in
/// `menu.ts`): `next` returns `None` at end of input, `position` is the
/// reader position, `dispose` releases the source.
pub trait UiMenuTokenSource {
    /// Source path (`UiMenuTokenSource.path`).
    fn path(&self) -> &str;
    /// Next token, or `None` at end of input.
    fn next_token(&mut self) -> Option<UiMenuToken>;
    /// Current reader position.
    fn position(&self) -> UiMenuTokenPosition;
    /// Release the source (`UiMenuTokenSource.dispose`).
    fn dispose(&mut self);
}

/// In-memory token source: the `UiMenuTokenCursor.open` leg over owned
/// COM text (TS `open` routes through `ScriptSourceReader` with an include
/// resolver; the Rust parser is single-file, so the cursor tokenizes the
/// text it was given).
struct TextTokenSource {
    path: String,
    tokens: Vec<Token>,
    index: usize,
}

impl UiMenuTokenSource for TextTokenSource {
    fn path(&self) -> &str {
        &self.path
    }
    fn next_token(&mut self) -> Option<UiMenuToken> {
        let token = self.tokens.get(self.index)?;
        let text = token.value.clone();
        let quoted = token.quoted;
        self.index += 1;
        Some(UiMenuToken { text, quoted })
    }
    fn position(&self) -> UiMenuTokenPosition {
        let line = self
            .tokens
            .get(self.index)
            .map(|token| token.line)
            .or_else(|| self.tokens.last().map(|token| token.line))
            .unwrap_or(1);
        UiMenuTokenPosition {
            filename: self.path.clone(),
            line,
        }
    }
    fn dispose(&mut self) {
        self.tokens = Vec::new();
        self.index = 0;
    }
}

/// Menu token cursor (`UiMenuTokenCursor` in `menu.ts`): path, reader
/// position, next token, and dispose over a [`UiMenuTokenSource`].
pub struct UiMenuTokenCursor {
    source: Box<dyn UiMenuTokenSource>,
    disposed: bool,
}

impl UiMenuTokenCursor {
    /// Open a cursor over in-memory COM text (`UiMenuTokenCursor.open`
    /// without the include-resolver leg; Rust menu parsing is single-file).
    pub fn open(path: &str, text: &str) -> UiMenuTokenCursor {
        UiMenuTokenCursor::from_source(Box::new(TextTokenSource {
            path: path.to_string(),
            tokens: tokenize(text),
            index: 0,
        }))
    }

    /// Wrap an existing token source (`UiMenuTokenCursor` constructor).
    pub fn from_source(source: Box<dyn UiMenuTokenSource>) -> UiMenuTokenCursor {
        UiMenuTokenCursor {
            source,
            disposed: false,
        }
    }

    /// Source path.
    pub fn path(&self) -> &str {
        self.source.path()
    }

    /// Current reader position.
    pub fn position(&self) -> UiMenuTokenPosition {
        self.source.position()
    }

    /// Next token, or `None` at end of input (or after [`UiMenuTokenCursor::dispose`]).
    pub fn next(&mut self) -> Option<UiMenuToken> {
        if self.disposed {
            return None;
        }
        self.source.next_token()
    }

    /// Release the underlying source; later [`UiMenuTokenCursor::next`] calls
    /// return `None`.
    pub fn dispose(&mut self) {
        self.source.dispose();
        self.disposed = true;
    }

    /// Whether [`UiMenuTokenCursor::dispose`] has run.
    pub fn is_disposed(&self) -> bool {
        self.disposed
    }
}

/// Post-parse item screen coordinates (`postParse` in `menu.ts`): fullscreen
/// menus reset to 0,0,640,480; borders offset items; item rects copy the
/// client rect (minus nothing — TS copies clientRect verbatim).
fn post_parse(menu: &mut UiMenuDefinition) {
    if menu.full_screen {
        menu.rect = UiRect {
            x: 0.0,
            y: 0.0,
            width: 640.0,
            height: 480.0,
        };
    }
    let mut x = menu.rect.x;
    let mut y = menu.rect.y;
    if menu.border != 0 {
        x += menu.border_size;
        y += menu.border_size;
    }
    for item in menu.items.iter_mut() {
        let mut item_x = x;
        let mut item_y = y;
        if item.border != 0 {
            item_x += item.border_size;
            item_y += item.border_size;
        }
        item.rect.x += item_x;
        item.rect.y += item_y;
    }
}

/// Parse one menu source file into menus/assets/diagnostics.
/// `loadmenu { "path" ... }` blocks return their member paths via
/// `files`; `menudef`/`assetGlobalDef` blocks parse fully.
pub struct MenuParser {
    path: String,
}

impl MenuParser {
    /// Create a parser for `path` (diagnostic prefix).
    pub fn new(path: &str) -> MenuParser {
        MenuParser {
            path: path.to_string(),
        }
    }

    /// Parse a single menu file (no `loadmenu` indirection).
    pub fn parse_source(&self, text: &str) -> Result<UiParsedMenus, String> {
        let mut cursor = Cursor::new(text, &self.path);
        let mut menus: Vec<UiMenuDefinition> = Vec::new();
        let mut assets = UiGlobalAssets::default();
        let mut diagnostics: Vec<String> = Vec::new();
        let mut loaded_files: Vec<String> = vec![self.path.clone()];
        let mut registration: Vec<UiMenuRegistrationEvent> = Vec::new();
        let mut font_registered = false;
        while let Some(token) = cursor.next() {
            let keyword = token.value.to_ascii_lowercase();
            if keyword == "}" {
                break;
            }
            if keyword == "assetglobaldef" {
                match parse_assets(
                    &mut cursor,
                    &mut assets,
                    &mut diagnostics,
                    &mut registration,
                    None,
                ) {
                    Ok(()) => {}
                    Err(fault) => diagnostics.push(fault.message),
                }
            } else if keyword == "menudef" {
                if menus.len() >= MAX_UI_MENUS {
                    diagnostics.push(format!(
                        "more than {} menus defined at {}",
                        MAX_UI_MENUS,
                        cursor.loc()
                    ));
                    break;
                }
                if let Some(menu) = parse_menu(
                    &mut cursor,
                    &mut diagnostics,
                    &mut registration,
                    &mut assets,
                    &mut font_registered,
                    None,
                ) {
                    menus.push(menu)
                }
            } else if keyword == "loadmenu" {
                match parse_loadmenu(&mut cursor, &mut diagnostics) {
                    Ok(paths) => loaded_files.extend(paths),
                    Err(fault) => diagnostics.push(fault.message),
                }
            }
        }
        Ok(UiParsedMenus {
            menus,
            assets,
            loaded_files,
            diagnostics,
            registration: UiMenuRegistrationState {
                completed: false,
                events: registration,
            },
        })
    }

    /// Parse a single menu file with an asset-publication sink
    /// (`UiMenuParseOptions::assetSink`): each stored asset field also
    /// publishes to `sink`. `None` mirrors the default no-sink parse.
    pub fn parse_source_with_sink(
        &self,
        text: &str,
        mut sink: Option<&mut (dyn UiMenuAssetSink + '_)>,
    ) -> Result<UiParsedMenus, String> {
        let mut cursor = Cursor::new(text, &self.path);
        let mut menus: Vec<UiMenuDefinition> = Vec::new();
        let mut assets = UiGlobalAssets::default();
        let mut diagnostics: Vec<String> = Vec::new();
        let mut loaded_files: Vec<String> = vec![self.path.clone()];
        let mut registration: Vec<UiMenuRegistrationEvent> = Vec::new();
        let mut font_registered = false;
        while let Some(token) = cursor.next() {
            let keyword = token.value.to_ascii_lowercase();
            if keyword == "}" {
                break;
            }
            if keyword == "assetglobaldef" {
                let sink_ref = sink.as_deref_mut();
                match parse_assets(
                    &mut cursor,
                    &mut assets,
                    &mut diagnostics,
                    &mut registration,
                    sink_ref,
                ) {
                    Ok(()) => {}
                    Err(fault) => diagnostics.push(fault.message),
                }
            } else if keyword == "menudef" {
                if menus.len() >= MAX_UI_MENUS {
                    diagnostics.push(format!(
                        "more than {} menus defined at {}",
                        MAX_UI_MENUS,
                        cursor.loc()
                    ));
                    break;
                }
                let sink_ref = sink.as_deref_mut();
                if let Some(menu) = parse_menu(
                    &mut cursor,
                    &mut diagnostics,
                    &mut registration,
                    &mut assets,
                    &mut font_registered,
                    sink_ref,
                ) {
                    menus.push(menu)
                }
            } else if keyword == "loadmenu" {
                match parse_loadmenu(&mut cursor, &mut diagnostics) {
                    Ok(paths) => loaded_files.extend(paths),
                    Err(fault) => diagnostics.push(fault.message),
                }
            }
        }
        Ok(UiParsedMenus {
            menus,
            assets,
            loaded_files,
            diagnostics,
            registration: UiMenuRegistrationState {
                completed: false,
                events: registration,
            },
        })
    }

    /// Parse into [`UiMenuDefinitions`] (`UiMenuSourceParser::load`):
    /// unaccounted memory, `font_registered` latch from the first menu
    /// `font` keyword.
    pub fn parse_definitions(&self, text: &str) -> Result<UiMenuDefinitions, String> {
        let parsed = self.parse_source(text)?;
        let font_registered = parsed.assets.text_font.is_some();
        Ok(parsed.into_definitions(font_registered))
    }

    /// Parse into [`UiMenuDefinitions`] with an asset sink.
    pub fn parse_definitions_with_sink(
        &self,
        text: &str,
        sink: Option<&mut (dyn UiMenuAssetSink + '_)>,
    ) -> Result<UiMenuDefinitions, String> {
        let parsed = self.parse_source_with_sink(text, sink)?;
        let font_registered = parsed.assets.text_font.is_some();
        Ok(parsed.into_definitions(font_registered))
    }

    /// Parse a HUD set file (`ui/hud.txt`): bounded by
    /// `MAX_HUD_MENU_SET_BYTES`, returning member paths for `loadmenu`.
    pub fn parse_menu_set(&self, text: &str) -> Result<Vec<String>, String> {
        if text.len() > MAX_HUD_MENU_SET_BYTES {
            return Err(format!("menu file too large: {}", self.path));
        }
        let mut cursor = Cursor::new(text, &self.path);
        let mut diagnostics = Vec::new();
        let mut files = Vec::new();
        while let Some(token) = cursor.next() {
            if token.value == "}" {
                break;
            }
            let keyword = token.value.to_ascii_lowercase();
            if keyword != "loadmenu" {
                continue;
            }
            match parse_loadmenu(&mut cursor, &mut diagnostics) {
                Ok(paths) => files.extend(paths),
                Err(fault) => return Err(fault.message),
            }
        }
        Ok(files)
    }
}

/// Convenience: parse one menu source with default path `menu`.
pub fn parse_menu_source(text: &str) -> Result<UiParsedMenus, String> {
    MenuParser::new("menu").parse_source(text)
}

/// Convenience: parse a HUD set into member paths.
pub fn parse_menu_set(text: &str) -> Result<Vec<String>, String> {
    MenuParser::new("ui/hud.txt").parse_menu_set(text)
}

// ---------------------------------------------------------------------------
// Menu catalog IO (`loadmenu` + HUD-set loading in `menu.ts` over the
// filesystem): read a HUD set file, follow its `loadmenu` members, and
// parse each member source. All paths resolve under `base_dir`.
// ---------------------------------------------------------------------------

/// Read one menu source file; fails closed with the path in the message.
pub fn load_menu_source_file(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path)
        .map_err(|error| format!("Menu source read failed for {path}: {error}"))
}

/// Load every menu under a HUD set file (`ui/hud.txt` + `loadmenu`
/// members): reads `set_path` (bounded by `MAX_HUD_MENU_SET_BYTES` via
/// [`MenuParser::parse_menu_set`]), follows each member path under the
/// set file's directory, and concatenates the parsed menus/assets/
/// diagnostics in member order. The set file itself contributes no menus.
pub fn load_menus_from_set(set_path: &str) -> Result<UiParsedMenus, String> {
    let set_text = load_menu_source_file(set_path)?;
    let set_parser = MenuParser::new(set_path);
    let members = set_parser.parse_menu_set(&set_text)?;
    let base = std::path::Path::new(set_path)
        .parent()
        .map(|dir| dir.to_path_buf())
        .unwrap_or_default();
    let mut merged = UiParsedMenus::default();
    merged.loaded_files.push(set_path.to_string());
    for member in members {
        let member_path = base.join(&member);
        let member_str = member_path.to_string_lossy().into_owned();
        let text = load_menu_source_file(&member_str)?;
        let parsed = MenuParser::new(&member_str).parse_source(&text)?;
        merged.menus.extend(parsed.menus);
        merged.loaded_files.extend(parsed.loaded_files);
        merged.diagnostics.extend(parsed.diagnostics);
        merged
            .registration
            .events
            .extend(parsed.registration.events);
        merged.assets = parsed.assets;
    }
    Ok(merged)
}

/// Load one menu source file and parse it (`parse_source` over IO).
pub fn load_menu_source(path: &str) -> Result<UiParsedMenus, String> {
    let text = load_menu_source_file(path)?;
    MenuParser::new(path).parse_source(&text)
}

/// `loadmenu` block: `{ "a.menu" "b.menu" }`.
fn parse_loadmenu(
    cursor: &mut Cursor,
    _diagnostics: &mut Vec<String>,
) -> Result<Vec<String>, ParseFault> {
    let mut files = Vec::new();
    let open = cursor.expect_any("expected { after loadmenu")?;
    if !open.value.starts_with('{') {
        return Err(cursor.fault(&format!(
            "expected {{ after loadmenu but found {}",
            open.value
        )));
    }
    loop {
        let token = cursor.expect_any("end of file inside loadmenu")?;
        if token.value == "}" {
            return Ok(files);
        }
        files.push(token.value.clone());
    }
}

/// `assetGlobalDef` block (`parseAssets` in `menu.ts`). Each stored
/// field also publishes to `sink` (`UiMenuAssetPublication`), matching
/// `parseOptions.assetSink?.publish` at every TS call site.
fn parse_assets(
    cursor: &mut Cursor,
    assets: &mut UiGlobalAssets,
    diagnostics: &mut Vec<String>,
    registration: &mut Vec<UiMenuRegistrationEvent>,
    mut sink: Option<&mut (dyn UiMenuAssetSink + '_)>,
) -> Result<(), ParseFault> {
    fn publish(sink: &mut Option<&mut (dyn UiMenuAssetSink + '_)>, event: UiMenuAssetPublication) {
        if let Some(sink) = sink.as_mut() {
            sink.publish(event);
        }
    }
    cursor.expect("{", "expected { after assetGlobalDef")?;
    loop {
        let field = cursor.expect_any("end of file inside assetGlobalDef")?;
        let value = field.value.to_ascii_lowercase();
        if value == "}" {
            return Ok(());
        }
        match value.as_str() {
            "font" => {
                let path = cursor.read_string()?;
                let size = cursor.read_int()?;
                registration.push(UiMenuRegistrationEvent::font(path.clone(), size));
                let reference = UiFontReference {
                    path,
                    point_size: size,
                };
                publish(
                    &mut sink,
                    UiMenuAssetPublication::TextFont(reference.clone()),
                );
                assets.text_font = Some(reference);
            }
            "smallfont" => {
                let path = cursor.read_string()?;
                let size = cursor.read_int()?;
                registration.push(UiMenuRegistrationEvent::font(path.clone(), size));
                let reference = UiFontReference {
                    path,
                    point_size: size,
                };
                publish(
                    &mut sink,
                    UiMenuAssetPublication::SmallFont(reference.clone()),
                );
                assets.small_font = Some(reference);
            }
            "bigfont" => {
                let path = cursor.read_string()?;
                let size = cursor.read_int()?;
                registration.push(UiMenuRegistrationEvent::font(path.clone(), size));
                let reference = UiFontReference {
                    path,
                    point_size: size,
                };
                publish(
                    &mut sink,
                    UiMenuAssetPublication::BigFont(reference.clone()),
                );
                assets.big_font = Some(reference);
            }
            "gradientbar" => {
                assets.gradient_bar = cursor.read_string()?;
                registration.push(UiMenuRegistrationEvent::picture(
                    assets.gradient_bar.clone(),
                ));
                if let Some(path) = &assets.gradient_bar {
                    publish(&mut sink, UiMenuAssetPublication::GradientBar(path.clone()));
                }
            }
            "menuentersound" => {
                assets.menu_enter_sound = cursor.read_string()?;
                registration.push(UiMenuRegistrationEvent::sound(
                    assets.menu_enter_sound.clone(),
                ));
                if let Some(path) = &assets.menu_enter_sound {
                    publish(
                        &mut sink,
                        UiMenuAssetPublication::MenuEnterSound(path.clone()),
                    );
                }
            }
            "menuexitsound" => {
                assets.menu_exit_sound = cursor.read_string()?;
                registration.push(UiMenuRegistrationEvent::sound(
                    assets.menu_exit_sound.clone(),
                ));
                if let Some(path) = &assets.menu_exit_sound {
                    publish(
                        &mut sink,
                        UiMenuAssetPublication::MenuExitSound(path.clone()),
                    );
                }
            }
            "itemfocussound" => {
                assets.item_focus_sound = cursor.read_string()?;
                registration.push(UiMenuRegistrationEvent::sound(
                    assets.item_focus_sound.clone(),
                ));
                if let Some(path) = &assets.item_focus_sound {
                    publish(
                        &mut sink,
                        UiMenuAssetPublication::ItemFocusSound(path.clone()),
                    );
                }
            }
            "menubuzzsound" => {
                assets.menu_buzz_sound = cursor.read_string()?;
                registration.push(UiMenuRegistrationEvent::sound(
                    assets.menu_buzz_sound.clone(),
                ));
                if let Some(path) = &assets.menu_buzz_sound {
                    publish(
                        &mut sink,
                        UiMenuAssetPublication::MenuBuzzSound(path.clone()),
                    );
                }
            }
            "cursor" => {
                let source = cursor.read_string()?;
                publish(
                    &mut sink,
                    UiMenuAssetPublication::CursorStr(
                        source
                            .as_ref()
                            .and_then(|text| UiStringReference::literal(text).ok()),
                    ),
                );
                assets.cursor = source;
                registration.push(UiMenuRegistrationEvent::picture(assets.cursor.clone()));
                if let Some(path) = &assets.cursor {
                    publish(&mut sink, UiMenuAssetPublication::Cursor(path.clone()));
                }
            }
            "fadeclamp" => {
                assets.fade_clamp = cursor.read_float()?;
                publish(
                    &mut sink,
                    UiMenuAssetPublication::FadeClamp(assets.fade_clamp),
                );
            }
            "fadecycle" | "fadeamount" => {
                if value == "fadecycle" {
                    assets.fade_cycle = cursor.read_int()?;
                    publish(
                        &mut sink,
                        UiMenuAssetPublication::FadeCycle(assets.fade_cycle),
                    );
                } else {
                    assets.fade_amount = cursor.read_float()?;
                    publish(
                        &mut sink,
                        UiMenuAssetPublication::FadeAmount(assets.fade_amount),
                    );
                }
            }
            "shadowx" => {
                assets.shadow_x = cursor.read_float()?;
                publish(&mut sink, UiMenuAssetPublication::ShadowX(assets.shadow_x));
            }
            "shadowy" => {
                assets.shadow_y = cursor.read_float()?;
                publish(&mut sink, UiMenuAssetPublication::ShadowY(assets.shadow_y));
            }
            "shadowcolor" => {
                assets.shadow_color = cursor.read_color()?;
                let color = assets.shadow_color;
                publish(
                    &mut sink,
                    UiMenuAssetPublication::ShadowColorComponent {
                        component: "x",
                        value: color.x as f64,
                    },
                );
                publish(
                    &mut sink,
                    UiMenuAssetPublication::ShadowColorComponent {
                        component: "y",
                        value: color.y as f64,
                    },
                );
                publish(
                    &mut sink,
                    UiMenuAssetPublication::ShadowColorComponent {
                        component: "z",
                        value: color.z as f64,
                    },
                );
                publish(
                    &mut sink,
                    UiMenuAssetPublication::ShadowColorComponent {
                        component: "w",
                        value: color.w as f64,
                    },
                );
                assets.shadow_fade_clamp = assets.shadow_color.w as f64;
                publish(
                    &mut sink,
                    UiMenuAssetPublication::ShadowFadeClamp(assets.shadow_fade_clamp),
                );
            }
            _ => diagnostics.push(format!(
                "unknown asset keyword {} at {}",
                field.value,
                cursor.loc()
            )),
        }
    }
}

/// `menudef` block (`parseMenu` in `menu.ts`). Returns `None` on a
/// recoverable source error (diagnostic recorded, menu skipped).
fn parse_menu(
    cursor: &mut Cursor,
    diagnostics: &mut Vec<String>,
    registration: &mut Vec<UiMenuRegistrationEvent>,
    assets: &mut UiGlobalAssets,
    font_registered: &mut bool,
    mut sink: Option<&mut (dyn UiMenuAssetSink + '_)>,
) -> Option<UiMenuDefinition> {
    fn publish(sink: &mut Option<&mut (dyn UiMenuAssetSink + '_)>, event: UiMenuAssetPublication) {
        if let Some(sink) = sink.as_mut() {
            sink.publish(event);
        }
    }
    let opening = match cursor.next() {
        Some(token) if token.value.starts_with('{') => token,
        _ => return None,
    };
    let _ = opening;
    let mut menu = UiMenuDefinition::default();
    loop {
        let field = match cursor.next() {
            Some(token) => token,
            None => {
                diagnostics.push(format!("end of file inside menu at {}", cursor.loc()));
                return None;
            }
        };
        let value = field.value.to_ascii_lowercase();
        if value.starts_with('}') {
            post_parse(&mut menu);
            return Some(menu);
        }
        let keyword = value.as_str();
        macro_rules! fail {
            ($msg:expr) => {{
                diagnostics.push(format!("{} at {}", $msg, cursor.loc()));
                return None;
            }};
        }
        macro_rules! read {
            ($expr:expr) => {
                match $expr {
                    Ok(v) => v,
                    Err(f) => {
                        diagnostics.push(f.message);
                        return None;
                    }
                }
            };
        }
        match keyword {
            "font" => {
                menu.font = read!(cursor.read_string());
                registration.push(UiMenuRegistrationEvent::font(menu.font.clone(), 0));
                if !*font_registered {
                    let reference = UiFontReference {
                        path: menu.font.clone(),
                        point_size: 48,
                    };
                    registration.push(UiMenuRegistrationEvent::font(menu.font.clone(), 48));
                    publish(
                        &mut sink,
                        UiMenuAssetPublication::TextFont(reference.clone()),
                    );
                    assets.text_font = Some(reference);
                    *font_registered = true;
                    publish(&mut sink, UiMenuAssetPublication::FontRegistered(true));
                }
            }
            "name" => menu.name = read!(cursor.read_string()),
            "fullscreen" => menu.full_screen = read!(cursor.read_int()) != 0,
            "rect" => menu.rect = read!(cursor.read_rect()),
            "style" => menu.style = read!(cursor.read_int()),
            "visible" => {
                if read!(cursor.read_int()) != 0 {
                    // Menu visibility is implied by presence; flag is item-level.
                    menu.full_screen = menu.full_screen || false;
                }
            }
            "onopen" => menu.on_open = read!(cursor.read_script()),
            "onclose" => menu.on_close = read!(cursor.read_script()),
            "onesc" => menu.on_escape = read!(cursor.read_script()),
            "border" => menu.border = read!(cursor.read_int()),
            "bordersize" => menu.border_size = read!(cursor.read_float()),
            "backcolor" => {
                let _ = read!(cursor.read_color());
            }
            "forecolor" => {
                let _ = read!(cursor.read_color());
            }
            "bordercolor" => {
                let _ = read!(cursor.read_color());
            }
            "focuscolor" => menu.focus_color = read!(cursor.read_color()),
            "disablecolor" => menu.disable_color = read!(cursor.read_color()),
            "outlinecolor" => {
                let _ = read!(cursor.read_color());
            }
            "background" => {
                registration.push(UiMenuRegistrationEvent::picture(
                    read!(cursor.read_string()),
                ));
            }
            "ownerdraw" => menu.owner_draw = read!(cursor.read_int()),
            "ownerdrawflag" => menu.owner_draw_flags = read!(cursor.read_int()),
            "outofboundsclick" => {}
            "soundloop" => menu.sound_loop = read!(cursor.read_string()),
            "itemdef" => {
                if menu.items.len() >= MAX_UI_MENU_ITEMS {
                    diagnostics.push(format!(
                        "more than {} menu items defined at {}",
                        MAX_UI_MENU_ITEMS,
                        cursor.loc()
                    ));
                    return None;
                }
                {
                    let item = parse_item(cursor, diagnostics, registration)?;
                    menu.items.push(item)
                }
            }
            "cinematic" => menu.cinematic = read!(cursor.read_string()),
            "popup" => {}
            "fadeclamp" => menu.fade_clamp = read!(cursor.read_float()),
            "fadecycle" => menu.fade_cycle = read!(cursor.read_int()),
            "fadeamount" => menu.fade_amount = read!(cursor.read_float()),
            _ => fail!(format!("unknown menu keyword {}", field.value)),
        }
    }
}

/// `itemDef` block (`parseItem` in `menu.ts`). Type-specific data is
/// allocated on demand (`requireEdit`/`requireList`/`requireMulti`/
/// `requireModel` equivalents below). Returns `None` on source error.
fn parse_item(
    cursor: &mut Cursor,
    diagnostics: &mut Vec<String>,
    registration: &mut Vec<UiMenuRegistrationEvent>,
) -> Option<UiItemDefinition> {
    let opening = match cursor.next() {
        Some(token) if token.value.starts_with('{') => token,
        _ => {
            diagnostics.push(format!("expected {{ after itemDef at {}", cursor.loc()));
            return None;
        }
    };
    let _ = opening;
    let mut item = UiItemDefinition {
        flags: UiWindowFlag::Visible.value(),
        ..Default::default()
    };
    loop {
        let field = match cursor.next() {
            Some(token) => token,
            None => {
                diagnostics.push(format!("end of file inside menu item at {}", cursor.loc()));
                return None;
            }
        };
        let value = field.value.to_ascii_lowercase();
        if value.starts_with('}') {
            // `validateTypeData`: list items reset their window positions.
            if item.type_code() == Some(UiItemTypeCode::ListBox) {
                if let Some(list) = item.list.as_mut() {
                    list.cursor_position = 0;
                    list.start_position = 0;
                    list.end_position = 0;
                }
                item.cursor_position = 0;
            }
            return Some(item);
        }
        let keyword = value.as_str();
        macro_rules! read {
            ($expr:expr) => {
                match $expr {
                    Ok(v) => v,
                    Err(f) => {
                        diagnostics.push(f.message);
                        return None;
                    }
                }
            };
        }
        macro_rules! edit {
            () => {
                item.edit.get_or_insert_with(UiEditFieldDefinition::default)
            };
        }
        macro_rules! list {
            () => {
                item.list.get_or_insert_with(UiListBoxDefinition::default)
            };
        }
        macro_rules! multi {
            () => {
                item.multi.get_or_insert_with(UiMultiDefinition::default)
            };
        }
        macro_rules! model {
            () => {
                item.model.get_or_insert_with(UiModelDefinition::default)
            };
        }
        match keyword {
            "name" => item.name = read!(cursor.read_string()),
            "text" => item.text = read!(cursor.read_string()),
            "group" => item.group = read!(cursor.read_string()),
            "type" => item.item_type = read!(cursor.read_int()),
            "rect" => item.rect = read!(cursor.read_rect()),
            "style" => item.style = read!(cursor.read_int()),
            "border" => item.border = read!(cursor.read_int()),
            "bordersize" => item.border_size = read!(cursor.read_float()),
            "visible" => {
                if read!(cursor.read_int()) == 0 {
                    item.flags &= !UiWindowFlag::Visible.value();
                }
            }
            "decoration" => {
                if read!(cursor.read_int()) != 0 {
                    item.flags |= UiWindowFlag::Decoration.value();
                    item.decoration = true;
                }
            }
            "notselectable" => {
                if read!(cursor.read_int()) != 0 {
                    item.not_selectable = true;
                }
            }
            "wrapped" => {
                if read!(cursor.read_int()) != 0 {
                    item.wrapped = true;
                }
            }
            "autowrapped" => {
                if read!(cursor.read_int()) != 0 {
                    item.auto_wrapped = true;
                }
            }
            "horizontalscroll" => {
                if read!(cursor.read_int()) != 0 {
                    item.horizontal_scroll = true;
                }
            }
            "align" => item.alignment = read!(cursor.read_int()),
            "textalign" => item.text_alignment = read!(cursor.read_int()),
            "textalignx" => item.text_align_x = read!(cursor.read_float()),
            "textaligny" => item.text_align_y = read!(cursor.read_float()),
            "textscale" => item.text_scale = read!(cursor.read_float()),
            "textstyle" => item.text_style = read!(cursor.read_int()),
            "backcolor" => item.back_color = read!(cursor.read_color()),
            "forecolor" => item.fore_color = read!(cursor.read_color()),
            "bordercolor" => item.border_color = read!(cursor.read_color()),
            "outlinecolor" => item.outline_color = read!(cursor.read_color()),
            "background" => {
                item.background = read!(cursor.read_string());
                registration.push(UiMenuRegistrationEvent::picture(item.background.clone()));
            }
            "ownerdraw" => item.owner_draw = read!(cursor.read_int()),
            "ownerdrawflag" => item.owner_draw_flags = read!(cursor.read_int()),
            "action" => item.action = read!(cursor.read_script()),
            "onfocus" => item.on_focus = read!(cursor.read_script()),
            "leavefocus" => item.leave_focus = read!(cursor.read_script()),
            "mouseenter" => item.mouse_enter = read!(cursor.read_script()),
            "mouseexit" => item.mouse_exit = read!(cursor.read_script()),
            "mouseentertext" => item.mouse_enter_text = read!(cursor.read_script()),
            "mouseexittext" => item.mouse_exit_text = read!(cursor.read_script()),
            "cvar" => item.cvar = read!(cursor.read_string()),
            "cvartest" => item.cvar_test = read!(cursor.read_string()),
            "cvarflags" => item.cvar_flags = read!(cursor.read_int()),
            "focussound" => {
                item.focus_sound = read!(cursor.read_string());
                registration.push(UiMenuRegistrationEvent::sound(item.focus_sound.clone()));
            }
            "cinematic" => item.cinematic = read!(cursor.read_string()),
            "asset_shader" => {
                registration.push(UiMenuRegistrationEvent::picture(
                    read!(cursor.read_string()),
                ));
            }
            "asset_model" => {
                registration.push(UiMenuRegistrationEvent::model(read!(cursor.read_string())));
            }
            "model_origin" => {
                let o = model!();
                o.origin = [
                    read!(cursor.read_float()),
                    read!(cursor.read_float()),
                    read!(cursor.read_float()),
                ];
            }
            "model_fovx" => model!().field_of_view_x = read!(cursor.read_float()),
            "model_fovy" => model!().field_of_view_y = read!(cursor.read_float()),
            "model_rotation" => model!().rotation_speed = read!(cursor.read_int()),
            "model_angle" => model!().angle = read!(cursor.read_int()),
            "elementwidth" => list!().element_width = read!(cursor.read_float()),
            "elementheight" => list!().element_height = read!(cursor.read_float()),
            "elementtype" => list!().element_style = read!(cursor.read_int()),
            "feeder" => {
                let v = read!(cursor.read_float());
                item.feeder = Some(v);
                item.special = v;
            }
            "special" => item.special = read!(cursor.read_float()),
            "columns" => {
                let count = read!(cursor.read_int());
                let bounded = count.min(MAX_UI_LIST_COLUMNS as i32);
                let mut columns = Vec::new();
                for _ in 0..bounded {
                    let position = read!(cursor.read_int());
                    let width = read!(cursor.read_int());
                    let max_chars = read!(cursor.read_int());
                    columns.push(UiListColumn {
                        position,
                        width,
                        max_chars,
                    });
                }
                list!().columns = columns;
            }
            "doubleclick" => list!().double_click = read!(cursor.read_script()),
            "maxchars" => edit!().max_chars = read!(cursor.read_int()),
            "maxpaintchars" => edit!().max_paint_chars = read!(cursor.read_int()),
            "cvarfloat" => {
                item.cvar = read!(cursor.read_string());
                let edit = edit!();
                edit.default_value = read!(cursor.read_float());
                edit.minimum = read!(cursor.read_float());
                edit.maximum = read!(cursor.read_float());
            }
            "cvarstrlist" => {
                let m = multi!();
                m.string_definition = true;
                read!(read_string_choices(cursor, m));
            }
            "cvarfloatlist" => {
                let m = multi!();
                m.string_definition = false;
                read!(read_number_choices(cursor, m));
            }
            "addcolorrange" => {
                if item.color_ranges.len() >= MAX_UI_COLOR_RANGES {
                    diagnostics.push(format!(
                        "more than {} color ranges at {}",
                        MAX_UI_COLOR_RANGES,
                        cursor.loc()
                    ));
                    return None;
                }
                let low = read!(cursor.read_float());
                let high = read!(cursor.read_float());
                let color = read!(cursor.read_color());
                item.color_ranges.push(UiColorRange { low, high, color });
            }
            "enablecvar" | "disablecvar" | "showcvar" | "hidecvar" => {
                let script = read!(cursor.read_script());
                let rule = match keyword {
                    "enablecvar" => UiCvarRule::Enable {
                        script: script.clone(),
                    },
                    "disablecvar" => UiCvarRule::Disable {
                        script: script.clone(),
                    },
                    "showcvar" => UiCvarRule::Show {
                        script: script.clone(),
                    },
                    _ => UiCvarRule::Hide {
                        script: script.clone(),
                    },
                };
                item.cvar_flags = rule.flags();
                item.cvar_script = script;
                item.cvar_rule = Some(rule);
            }
            _ => {
                diagnostics.push(format!(
                    "unknown item keyword {} at {}",
                    field.value,
                    cursor.loc()
                ));
                return None;
            }
        }
    }
}

/// `cvarStrList { label, value label, value ... }` (`readStringChoices`).
fn read_string_choices(
    cursor: &mut Cursor,
    multi: &mut UiMultiDefinition,
) -> Result<(), ParseFault> {
    cursor.expect("{", "expected { before cvarStrList")?;
    let mut reading_label = true;
    let mut label = String::new();
    loop {
        let token = cursor.expect_any("end of file inside menu item")?;
        let value = token.value;
        if value.starts_with('}') {
            return Ok(());
        }
        if value.starts_with(',') || value.starts_with(';') {
            continue;
        }
        if reading_label {
            label = value;
            reading_label = false;
        } else {
            multi.choices.push(UiMultiChoice {
                label: label.clone(),
                string_value: Some(value),
                number_value: 0.0,
            });
            if multi.choices.len() >= 32 {
                return Err(cursor.fault("cvarStrList reached the source 32-slot failure"));
            }
            reading_label = true;
        }
    }
}

/// `cvarFloatList { label float ... }` (`readNumberChoices`).
fn read_number_choices(
    cursor: &mut Cursor,
    multi: &mut UiMultiDefinition,
) -> Result<(), ParseFault> {
    cursor.expect("{", "expected { before cvarFloatList")?;
    loop {
        let token = cursor.expect_any("end of file inside menu item")?;
        let value = token.value;
        if value.starts_with('}') {
            return Ok(());
        }
        if value.starts_with(',') || value.starts_with(';') {
            continue;
        }
        let number = cursor.read_float()?;
        multi.choices.push(UiMultiChoice {
            label: value,
            string_value: None,
            number_value: number,
        });
        if multi.choices.len() >= 32 {
            return Err(cursor.fault("cvarFloatList reached the source 32-slot failure"));
        }
    }
}

// ---------------------------------------------------------------------------
// Retained byte views (`team-arena/memory.ts`): `UiStringReference`,
// `UiMemoryAllocation`
// ---------------------------------------------------------------------------

/// `UiStringReference` (`team-arena/memory.ts`): a char pointer into
/// retained byte storage. `read` returns the NUL-terminated bytes at
/// `offset`; byte strings above 255 are rejected, mirroring
/// `String.fromCharCode` source limits. Owned copy (TS shares the pool
/// array and never invalidates it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiStringReference {
    bytes: Vec<u8>,
    offset: usize,
}

impl UiStringReference {
    /// Build a reference; offset must lie inside its byte storage
    /// (TS `RangeError` on an out-of-range pointer).
    pub fn new(bytes: Vec<u8>, offset: usize) -> Result<UiStringReference, String> {
        if offset >= bytes.len() {
            return Err("UI string pointer is outside its byte storage".to_string());
        }
        Ok(UiStringReference { bytes, offset })
    }
    /// NUL-truncated literal (TS `literal`: text stops at the first NUL).
    pub fn literal(text: &str) -> Result<UiStringReference, String> {
        let nul = text.find('\0');
        let truncated = match nul {
            Some(index) => &text[..index],
            None => text,
        };
        if truncated.chars().any(|c| (c as u32) > 255) {
            return Err("UI string requires source bytes".to_string());
        }
        let mut bytes = truncated.as_bytes().to_vec();
        bytes.push(0);
        Ok(UiStringReference { bytes, offset: 0 })
    }
    /// Read the NUL-terminated string at `offset`.
    pub fn read(&self) -> Result<String, String> {
        let mut out = Vec::new();
        let mut index = self.offset;
        while index < self.bytes.len() {
            let byte = self.bytes[index];
            if byte == 0 {
                return Ok(String::from_utf8_lossy(&out).into_owned());
            }
            out.push(byte);
            index += 1;
        }
        Err("UI string reads beyond its retained byte storage".to_string())
    }
    /// Pointer offset into its byte storage.
    pub fn offset(&self) -> usize {
        self.offset
    }
    /// Retained byte length.
    pub fn bytes_len(&self) -> usize {
        self.bytes.len()
    }
}

/// `UiMemoryAllocation` (`team-arena/memory.ts`): a physical `UI_Alloc`
/// span with typed string pointers. Numeric reads/writes go through the
/// byte window (little-endian); string pointers are tracked by absolute
/// offset, string stores clear the underlying word, and numeric stores
/// discard overlapping pointers, mirroring `checkWord`/`discardPointers`.
#[derive(Clone, Debug, PartialEq)]
pub struct UiMemoryAllocation {
    bytes: Vec<u8>,
    offset: usize,
    size: usize,
    strings: HashMap<usize, UiStringReference>,
}

impl UiMemoryAllocation {
    /// Build a view over `bytes` at `offset` for `size` bytes
    /// (TS constructor `RangeError` on an out-of-pool borrow).
    pub fn new(bytes: Vec<u8>, offset: usize, size: usize) -> Result<UiMemoryAllocation, String> {
        if offset.checked_add(size).is_none_or(|end| end > bytes.len()) {
            return Err("UI_Alloc borrow is outside the physical memory pool".to_string());
        }
        Ok(UiMemoryAllocation {
            bytes,
            offset,
            size,
            strings: HashMap::new(),
        })
    }
    /// Zeroed allocation (TS `zeroed`).
    pub fn zeroed(size: usize) -> UiMemoryAllocation {
        UiMemoryAllocation {
            bytes: vec![0; size],
            offset: 0,
            size,
            strings: HashMap::new(),
        }
    }
    /// Subrecord view (TS `subrecord`): same bytes, slid window.
    pub fn subrecord(&self, offset: usize, size: usize) -> Result<UiMemoryAllocation, String> {
        if offset.checked_add(size).is_none_or(|end| end > self.size) {
            return Err("UI record view is outside its retained storage".to_string());
        }
        Ok(UiMemoryAllocation {
            bytes: self.bytes.clone(),
            offset: self.offset + offset,
            size,
            strings: self.strings.clone(),
        })
    }
    /// Dereference view (TS `dereference`): same offset, new size.
    pub fn dereference(&self, size: usize) -> Result<UiMemoryAllocation, String> {
        if size > self.bytes.len().saturating_sub(self.offset) {
            return Err("UI record view is outside its retained storage".to_string());
        }
        Ok(UiMemoryAllocation {
            bytes: self.bytes.clone(),
            offset: self.offset,
            size,
            strings: self.strings.clone(),
        })
    }
    /// Absolute window offset.
    pub fn offset(&self) -> usize {
        self.offset
    }
    /// Window length.
    pub fn size(&self) -> usize {
        self.size
    }
    /// Zero the window and drop its pointers (TS `clear`).
    pub fn clear(&mut self) {
        let end = (self.offset + self.size).min(self.bytes.len());
        for byte in self.bytes[self.offset..end].iter_mut() {
            *byte = 0;
        }
        self.strings.clear();
    }
    /// Little-endian `Int32` read.
    pub fn get_int32(&self, offset: usize) -> Result<i32, String> {
        self.check_numeric(offset)?;
        let start = self.offset + offset;
        Ok(i32::from_le_bytes([
            self.bytes[start],
            self.bytes[start + 1],
            self.bytes[start + 2],
            self.bytes[start + 3],
        ]))
    }
    /// Little-endian `Float32` read (as `f64`, matching `read_float`).
    pub fn get_float32(&self, offset: usize) -> Result<f64, String> {
        self.check_numeric(offset)?;
        let start = self.offset + offset;
        Ok(f32::from_le_bytes([
            self.bytes[start],
            self.bytes[start + 1],
            self.bytes[start + 2],
            self.bytes[start + 3],
        ]) as f64)
    }
    /// Little-endian `Int32` write (discards overlapping pointers).
    pub fn set_int32(&mut self, offset: usize, value: i32) -> Result<(), String> {
        self.check_word(offset)?;
        self.discard_pointers(offset, 4);
        let start = self.offset + offset;
        self.bytes[start..start + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }
    /// Little-endian `Float32` write (discards overlapping pointers).
    pub fn set_float32(&mut self, offset: usize, value: f64) -> Result<(), String> {
        self.check_word(offset)?;
        self.discard_pointers(offset, 4);
        let start = self.offset + offset;
        self.bytes[start..start + 4].copy_from_slice(&(value as f32).to_le_bytes());
        Ok(())
    }
    /// String pointer read (`getString`).
    pub fn get_string(&self, offset: usize) -> Result<Option<String>, String> {
        match self.get_string_reference(offset)? {
            Some(reference) => Ok(Some(reference.read()?)),
            None => Ok(None),
        }
    }
    /// Raw string pointer (`getStringReference`).
    pub fn get_string_reference(&self, offset: usize) -> Result<Option<UiStringReference>, String> {
        self.check_word(offset)?;
        let absolute = self.offset + offset;
        if let Some(reference) = self.strings.get(&absolute) {
            return Ok(Some(reference.clone()));
        }
        self.check_numeric(offset)?;
        if self.word_bits(offset) == 0 {
            return Ok(None);
        }
        Err("UI pointer read contains non-pointer bytes".to_string())
    }
    /// Store a string pointer (`setString`): `None` clears, `Some`
    /// interns a literal (or stores the given reference).
    pub fn set_string(
        &mut self,
        offset: usize,
        value: Option<UiStringReference>,
    ) -> Result<(), String> {
        self.set_int32(offset, 0)?;
        if let Some(reference) = value {
            let absolute = self.offset + offset;
            self.strings.insert(absolute, reference);
        }
        Ok(())
    }
    /// Convenience: store an owned string via [`UiStringReference::literal`].
    pub fn set_string_text(&mut self, offset: usize, value: Option<&str>) -> Result<(), String> {
        let reference = match value {
            Some(text) => Some(UiStringReference::literal(text)?),
            None => None,
        };
        self.set_string(offset, reference)
    }
    /// Byte-backed string reference at this window (TS `stringReference`).
    pub fn string_reference(&self) -> Result<UiStringReference, String> {
        UiStringReference::new(self.bytes.clone(), self.offset)
    }
    /// Copy a NUL-terminated string into this window (`writeString`).
    pub fn write_string(&mut self, text: &str) -> Result<(), String> {
        let value = UiStringReference::literal(text)?.read()?;
        if value.len() + 1 > self.size {
            return Err("UI string copy exceeds its allocation".to_string());
        }
        self.discard_pointers(0, value.len() + 1);
        let start = self.offset;
        self.bytes[start..start + value.len()].copy_from_slice(value.as_bytes());
        self.bytes[start + value.len()] = 0;
        Ok(())
    }
    /// Null-pointer test (`isNullPointer`): no pointer and zero word.
    pub fn is_null_pointer(&self, offset: usize) -> Result<bool, String> {
        self.check_word(offset)?;
        let absolute = self.offset + offset;
        if self.strings.contains_key(&absolute) {
            return Ok(false);
        }
        self.check_numeric(offset)?;
        Ok(self.word_bits(offset) == 0)
    }
    fn word_bits(&self, offset: usize) -> u32 {
        let start = self.offset + offset;
        u32::from_le_bytes([
            self.bytes[start],
            self.bytes[start + 1],
            self.bytes[start + 2],
            self.bytes[start + 3],
        ])
    }
    fn check_word(&self, offset: usize) -> Result<(), String> {
        if offset.checked_add(4).is_none_or(|end| end > self.size) {
            return Err("UI_Alloc field is outside the borrowed record".to_string());
        }
        Ok(())
    }
    fn check_numeric(&self, offset: usize) -> Result<(), String> {
        self.check_word(offset)?;
        let absolute = self.offset + offset;
        let from = absolute.saturating_sub(3);
        let to = absolute + 4;
        if self.strings.keys().any(|key| *key >= from && *key < to) {
            return Err("UI_Alloc numeric read requires QVM pointer address bits".to_string());
        }
        Ok(())
    }
    fn discard_pointers(&mut self, offset: usize, size: usize) {
        if size == 0 {
            return;
        }
        let absolute = self.offset + offset;
        let from = absolute.saturating_sub(3);
        let to = absolute + size;
        self.strings.retain(|key, _| *key < from || *key >= to);
    }
}

// ---------------------------------------------------------------------------
// TeamArenaUiMemory (`team-arena/memory.ts`)
// ---------------------------------------------------------------------------

/// Retained string/alloc pools with `String_Alloc` hash interning.
/// Typed QVM pointer maps collapse to string offsets here; the hash,
/// dedup walk, 16-byte bump allocation and exhaustion flag match source.
#[derive(Clone, Debug)]
pub struct TeamArenaUiMemory {
    bytes: Vec<u8>,
    strings: Vec<u8>,
    buckets: Vec<Option<usize>>,
    string_point: usize,
    allocation_point: usize,
    exhausted: bool,
    empty_offset: usize,
    log: String,
}

impl TeamArenaUiMemory {
    /// `module`: `"ui"` (1MiB pools) or `"cgame"` (128KiB pools).
    pub fn new(module: &str) -> TeamArenaUiMemory {
        let cgame = module == "cgame";
        let strings_len = if cgame { 128 * 1024 } else { 384 * 1024 };
        let mut memory = TeamArenaUiMemory {
            bytes: vec![0; if cgame { 128 * 1024 } else { 1024 * 1024 }],
            strings: vec![0; strings_len],
            buckets: vec![None; 2048],
            string_point: 0,
            allocation_point: 0,
            exhausted: false,
            // The empty literal lives past the bump pointer so interning
            // from offset 0 never collides with it (TS keeps it separate).
            empty_offset: strings_len - 1,
            log: String::new(),
        };
        memory.strings[memory.empty_offset] = 0;
        memory
    }

    /// Stored string bytes (`stringBytes`).
    pub fn string_bytes(&self) -> usize {
        self.string_point
    }
    /// Stored allocation bytes (`allocatedBytes`).
    pub fn allocated_bytes(&self) -> usize {
        self.allocation_point
    }
    /// Exhaustion flag (`outOfMemory`).
    pub fn out_of_memory(&self) -> bool {
        self.exhausted
    }
    /// Captured `UI_Alloc: Failure` notices (host drains via `take_log`).
    pub fn take_log(&mut self) -> String {
        std::mem::take(&mut self.log)
    }
    /// `initializeMemory`.
    pub fn initialize_memory(&mut self) {
        self.allocation_point = 0;
        self.exhausted = false;
    }
    /// `initializeStrings` (storage part; menu/binding resets stay host-side).
    pub fn initialize_strings(&mut self) {
        for bucket in self.buckets.iter_mut() {
            *bucket = None;
        }
        self.string_point = 0;
        self.empty_offset = self.strings.len() - 1;
        self.strings[self.empty_offset] = 0;
        self.initialize_memory();
    }
    /// `UI_Alloc`: 16-byte aligned bump allocation.
    pub fn allocate(&mut self, size: usize) -> Option<usize> {
        if size > 0x7fff_ffffusize.saturating_sub(15) {
            return None;
        }
        if self.allocation_point + size > self.bytes.len() {
            self.exhausted = true;
            self.log.push_str("UI_Alloc: Failure. Out of memory!\n");
            return None;
        }
        let offset = self.allocation_point;
        self.allocation_point += (size + 15) & !15;
        Some(offset)
    }
    /// Borrow a byte span (validates bounds).
    pub fn borrow(&self, offset: usize, size: usize) -> Result<(usize, usize), String> {
        if offset + size > self.bytes.len() {
            return Err("UI_Alloc borrow is outside the physical memory pool".to_string());
        }
        Ok((offset, size))
    }
    /// `String_Alloc`: interns `input`, returning its string-pool offset.
    /// `None` input returns `None`; empty returns the empty offset.
    /// Err on non-byte-string input or pool exhaustion that the source
    /// would surface as a failed dereference.
    pub fn string_alloc(&mut self, input: Option<&str>) -> Result<Option<usize>, String> {
        let text = match input {
            None => return Ok(None),
            Some(value) => {
                let nul = value.find('\0');
                match nul {
                    Some(index) => &value[..index],
                    None => value,
                }
            }
        };
        if text.is_empty() {
            return Ok(Some(self.empty_offset));
        }
        if text.chars().any(|c| c.len_utf8() > 1 || (c as u32) > 255) {
            return Err("String_Alloc requires source byte strings".to_string());
        }
        let hash = string_hash(text) as usize & 2047;
        let mut current = self.buckets[hash];
        while let Some(node) = current {
            let stored = self.node_string(node);
            if stored == text {
                return Ok(Some(self.node_string_offset(node)));
            }
            current = self.node_next(node);
        }
        if text.len() + self.string_point + 1 >= self.strings.len() {
            return Ok(None);
        }
        let reference = self.write_string(self.string_point, text);
        self.string_point += text.len() + 1;
        let offset = match self.allocate(8) {
            Some(value) => value,
            None => {
                return Err("String_Alloc dereferences a failed UI_Alloc stringDef_t".to_string())
            }
        };
        self.write_node(offset, None, reference);
        // Append at the real tail (source replaces the penultimate link).
        let mut tail = self.buckets[hash];
        if tail.is_none() {
            self.buckets[hash] = Some(offset);
        } else {
            while let Some(next) = self.node_next(tail.unwrap()) {
                tail = Some(next);
            }
            let last = tail.unwrap();
            self.write_node(last, Some(offset), self.node_string_offset(last));
        }
        Ok(Some(reference))
    }
    /// Read a NUL-terminated string at `offset`.
    pub fn string_read(&self, offset: usize) -> Result<String, String> {
        let mut out = Vec::new();
        let mut i = offset;
        while i < self.strings.len() {
            let byte = self.strings[i];
            if byte == 0 {
                return Ok(String::from_utf8_lossy(&out).to_string());
            }
            out.push(byte);
            i += 1;
        }
        Err("UI string reads beyond its retained byte storage".to_string())
    }
    /// `report`: pool fill percentages (host prints; here returned).
    pub fn report(&self) -> String {
        let string_percent = self.string_point as f64 / self.strings.len() as f64 * 100.0;
        let memory_percent = self.allocation_point as f64 / self.bytes.len() as f64 * 100.0;
        format!(
            "Memory/String Pool Info\n----------------\nString Pool is {string_percent:.1}% full, {used} bytes out of {total} used.\nMemory Pool is {memory_percent:.1}% full, {used2} bytes out of {total2} used.\n",
            used = self.string_point,
            total = self.strings.len(),
            used2 = self.allocation_point,
            total2 = self.bytes.len(),
        )
    }

    fn write_string(&mut self, base: usize, text: &str) -> usize {
        for (i, byte) in text.bytes().enumerate() {
            self.strings[base + i] = byte;
        }
        self.strings[base + text.len()] = 0;
        base
    }
    fn write_node(&mut self, offset: usize, next: Option<usize>, string: usize) {
        self.bytes[offset..offset + 4].copy_from_slice(&(next.unwrap_or(0) as u32).to_le_bytes());
        self.bytes[offset + 4..offset + 8].copy_from_slice(&(string as u32).to_le_bytes());
    }
    fn node_next(&self, offset: usize) -> Option<usize> {
        let raw = u32::from_le_bytes([
            self.bytes[offset],
            self.bytes[offset + 1],
            self.bytes[offset + 2],
            self.bytes[offset + 3],
        ]) as usize;
        if raw == 0 {
            None
        } else {
            Some(raw)
        }
    }
    fn node_string_offset(&self, offset: usize) -> usize {
        u32::from_le_bytes([
            self.bytes[offset + 4],
            self.bytes[offset + 5],
            self.bytes[offset + 6],
            self.bytes[offset + 7],
        ]) as usize
    }
    fn node_string(&self, offset: usize) -> String {
        self.string_read(self.node_string_offset(offset))
            .unwrap_or_default()
    }
}

/// `String_Alloc` hash: signed-byte weighted sum masked to 2047.
fn string_hash(text: &str) -> i32 {
    let mut hash: i32 = 0;
    for (index, byte) in text.bytes().enumerate() {
        let mut signed = byte as i32;
        if (65..=90).contains(&signed) {
            signed += 32;
        }
        if signed >= 128 {
            signed -= 256;
        }
        hash = hash.wrapping_add(signed.wrapping_mul((index + 119) as i32));
    }
    hash & 2047
}

// ---------------------------------------------------------------------------
// HUD layout kernels (`hudVitalRects`, `hudStatusRows`)
// ---------------------------------------------------------------------------

/// `hudVitalRects` (`hud/index.ts`): centered vitals row in 640x480 space.
pub fn hud_vital_rects(count: usize, scale: f64, height: f64) -> Vec<UiRect> {
    let width = (600.0 / scale / (count as f64).max(1.0)).min(160.0);
    let start = 320.0 - (width * count as f64) / 2.0;
    (0..count)
        .map(|index| UiRect {
            x: start + index as f64 * width,
            y: 476.0 - height,
            width: width - 4.0,
            height,
        })
        .collect()
}

/// `hudStatusRows` (`hud/weapon.ts`): `(label_top, height)`.
pub fn hud_status_rows(text_scale: f64, cap_height: Option<f64>) -> (f64, f64) {
    let cap = cap_height.unwrap_or(8.0);
    let label_top = (25.0_f64).max(4.0 + cap * text_scale * 1.5 + 4.0);
    let height = (42.0_f64).max((label_top + cap * text_scale * 0.9 + 4.0).ceil());
    (label_top, height)
}
