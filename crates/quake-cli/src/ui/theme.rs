// SPDX-License-Identifier: GPL-2.0-or-later
//! Exact port of `src/ui/common/menu-theme.ts`, `src/ui/common/layout.ts`,
//! `src/ui/common/accessibility.ts`, and `src/ui/common/controls.ts`.

/// Frontend type scale (`menuText` in `src/ui/common/menu-theme.ts`).
/// Every text draw scales relative to the normalized 8-unit virtual line height
/// (`line_height_virtual = 8.0 * scale`), matching TS `layoutText`.
pub const MENU_TEXT_MAIN_TITLE: f32 = 5.4;
pub const MENU_TEXT_TITLE: f32 = 3.6;
pub const MENU_TEXT_SECTION: f32 = 1.55;
pub const MENU_TEXT_LABEL: f32 = 1.65;
pub const MENU_TEXT_BODY: f32 = 2.3;
pub const MENU_TEXT_FIELD: f32 = 1.9;
pub const MENU_TEXT_SMALL: f32 = 1.35;

/// Horizontal divider rule color (`startup-menu.ts` line 1757).
pub const MENU_RULE_COLOR: [f32; 4] = [0.6, 0.39, 0.18, 0.65];
pub const BUILDER_DIVIDER_COLOR: [f32; 4] = [0.6, 0.39, 0.18, 0.30];
pub const BUILDER_PANEL_BORDER_COLOR: [f32; 4] = [0.6, 0.39, 0.18, 0.55];
pub const BUILDER_PANEL_BG_COLOR: [f32; 4] = [0.02, 0.03, 0.04, 0.97];
pub const BUILDER_SCROLL_TRACK: [f32; 4] = [0.6, 0.39, 0.18, 0.25];
pub const BUILDER_SCROLL_THUMB: [f32; 4] = [0.6, 0.39, 0.18, 0.90];

/// Axis-aligned rectangle in virtual (640x480) or pixel coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl UiRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.width && py < self.y + self.height
    }

    pub fn intersect(self, other: UiRect) -> UiRect {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let r = (self.x + self.width).min(other.x + other.width);
        let b = (self.y + self.height).min(other.y + other.height);
        UiRect {
            x,
            y,
            width: (r - x).max(0.0),
            height: (b - y).max(0.0),
        }
    }
}

/// 640x480 aspect-correct transform (`fitUi` in `src/ui/common/layout.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiTransform {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

impl UiTransform {
    pub fn fit(area: UiRect, menu_scale: f32) -> Self {
        let ms = if menu_scale.is_finite() && menu_scale > 0.0 {
            menu_scale
        } else {
            1.0
        };
        let factor = (area.width / 640.0).min(area.height / 480.0).max(0.1) * ms;
        Self {
            x: area.x + (area.width - 640.0 * factor) * 0.5,
            y: area.y + (area.height - 480.0 * factor) * 0.5,
            scale: factor,
        }
    }

    pub fn rect(self, r: UiRect) -> UiRect {
        UiRect {
            x: self.x + r.x * self.scale,
            y: self.y + r.y * self.scale,
            width: r.width * self.scale,
            height: r.height * self.scale,
        }
    }

    pub fn point_to_ui(self, px: f32, py: f32) -> (f32, f32) {
        ((px - self.x) / self.scale, (py - self.y) / self.scale)
    }

    pub fn sx(self, vx: f32) -> f32 {
        self.x + vx * self.scale
    }

    pub fn sy(self, vy: f32) -> f32 {
        self.y + vy * self.scale
    }
}

/// Standard TS `menuRow` (`src/ui/common/layout.ts` line 49).
pub fn menu_row(index: usize) -> UiRect {
    UiRect::new(64.0, 92.0 + index as f32 * 28.0, 512.0, 28.0)
}

pub fn menu_row_opts(index: usize, x: f32, y: f32, width: f32, height: f32) -> UiRect {
    UiRect::new(x, y + index as f32 * height, width, height)
}

/// Exact TS `menuSkin().colors` (`src/ui/common/menu-theme.ts` lines 43-50).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiSkinColors {
    pub text: [f32; 4],
    pub disabled: [f32; 4],
    pub accent: [f32; 4],
    pub panel: [f32; 4],
    pub control: [f32; 4],
    pub focused: [f32; 4],
}

impl UiSkinColors {
    pub const fn menu_default() -> Self {
        Self {
            text: [0.9, 0.92, 0.94, 1.0],
            disabled: [0.48, 0.5, 0.53, 1.0],
            accent: [1.0, 0.73, 0.35, 1.0],
            panel: [0.025, 0.035, 0.045, 0.96],
            control: [0.06, 0.08, 0.10, 0.83],
            focused: [0.23, 0.16, 0.09, 0.97],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypefaceMode {
    Standard,
    Bold,
}

impl TypefaceMode {
    pub fn as_id(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Bold => "bold",
        }
    }

    pub fn from_id(id: &str) -> Self {
        if id == "bold" {
            Self::Bold
        } else {
            Self::Standard
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    Standard,
    BlueYellow,
    Monochrome,
}

impl ColorMode {
    pub fn as_id(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::BlueYellow => "blue-yellow",
            Self::Monochrome => "monochrome",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "blue-yellow" => Self::BlueYellow,
            "monochrome" => Self::Monochrome,
            _ => Self::Standard,
        }
    }
}

/// Exact TS `UiPreferenceValues` (`src/ui/settings/accessibility.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiAppearance {
    pub hud_scale: f32,
    pub text_scale: f32,
    pub menu_scale: f32,
    pub high_contrast: bool,
    pub reduced_flashes: bool,
    pub captions: bool,
    pub crosshair: bool,
    pub crosshair_size: f32,
    pub typeface: TypefaceMode,
    pub color_mode: ColorMode,
}

impl Default for UiAppearance {
    fn default() -> Self {
        Self {
            hud_scale: 1.0,
            text_scale: 1.0,
            menu_scale: 1.0,
            high_contrast: false,
            reduced_flashes: false,
            captions: false,
            crosshair: true,
            crosshair_size: 8.0,
            typeface: TypefaceMode::Standard,
            color_mode: ColorMode::Standard,
        }
    }
}

/// Exact port of `accessibleColors` (`src/ui/common/accessibility.ts`).
pub fn accessible_colors(colors: UiSkinColors, appearance: &UiAppearance) -> UiSkinColors {
    let white = [1.0, 1.0, 1.0, 1.0];
    let black = [0.0, 0.0, 0.0, 1.0];
    let mut base = if appearance.high_contrast {
        UiSkinColors {
            text: white,
            disabled: [0.65, 0.65, 0.65, 1.0],
            accent: [1.0, 1.0, 0.0, 1.0],
            panel: black,
            control: black,
            focused: [0.2, 0.2, 0.2, 1.0],
        }
    } else {
        colors
    };
    match appearance.color_mode {
        ColorMode::Monochrome => {
            base.text = white;
            base.accent = white;
            base.focused = [0.25, 0.25, 0.25, 1.0];
        }
        ColorMode::BlueYellow => {
            base.accent = [1.0, 0.9, 0.2, 1.0];
            base.focused = [0.06, 0.2, 0.42, 1.0];
        }
        ColorMode::Standard => {}
    }
    base
}

/// Exact port of `menuPanel` (`src/ui/common/menu-theme.ts` lines 77-84).
pub fn menu_panel_rect(narrow: bool) -> UiRect {
    UiRect::new(32.0, 24.0, if narrow { 272.0 } else { 576.0 }, 432.0)
}

pub fn menu_panel_color(narrow: bool, appearance: &UiAppearance) -> [f32; 4] {
    if appearance.high_contrast {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        [0.025, 0.035, 0.045, if narrow { 0.86 } else { 0.96 }]
    }
}

/// Greedy word wrap matching `wrapWords` in `src/ui/common/controls.ts`.
pub fn wrap_words(text: &str, width: usize) -> Vec<String> {
    if width == 0 || text.trim().is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let mut chars: Vec<char> = word.chars().collect();
        while !chars.is_empty() {
            let take = chars.len().min(width);
            let piece: String = chars[..take].iter().collect();
            let last = take == chars.len();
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
            chars.drain(..take);
            lines.push(std::mem::take(&mut line));
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}
