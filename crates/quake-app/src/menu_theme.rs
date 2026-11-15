// SPDX-License-Identifier: GPL-2.0-or-later
//! Menu theme data.
//! Port of the data tables of `src/ui/common/menu-theme.ts`
//! (`menuText`, `menuPanelRect`, `menuTitleFont`,
//! `menuSkin`): the frontend type scale and skin colors.
//! `menuBackdrop`/`menuPanel` draw-command envelopes need text/image
//! commands and stay host-side; the pure crop/panel geometry is ported.

/// Text type scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuText {
    pub main_title: f64,
    pub title: f64,
    pub section: f64,
    pub label: f64,
    pub body: f64,
    pub field: f64,
    pub small: f64,
}

/// The frontend type scale.
pub const MENU_TEXT: MenuText = MenuText {
    main_title: 5.4,
    title: 3.6,
    section: 1.55,
    label: 1.65,
    body: 2.3,
    field: 1.9,
    small: 1.35,
};

/// Title font resource.
pub const MENU_TITLE_FONT: &str = "resource:engine-menu:title";

/// The one menu box in 640x480 UI space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Menu panel rect.
pub const MENU_PANEL_RECT: PanelRect = PanelRect {
    x: 32.0,
    y: 24.0,
    width: 576.0,
    height: 432.0,
};

/// Skin accent color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkinColor {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: f64,
}

/// Skin colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkinColors {
    pub text: SkinColor,
    pub disabled: SkinColor,
    pub accent: SkinColor,
    pub panel: SkinColor,
    pub control: SkinColor,
    pub focused: SkinColor,
}

/// Menu skin.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuSkin {
    pub font: String,
    pub title_font: &'static str,
    pub title_scale: f64,
    pub font_scale: f64,
    pub line_height: f64,
    pub colors: SkinColors,
}

/// Main-menu background size from the art manifest (1672x941).
pub const MAIN_MENU_BACKGROUND_SIZE: (f64, f64) = (1672.0, 941.0);

/// `menuBackdrop` crop ratios: the texture is cover-cropped so the
/// viewport aspect fills without distortion. Returns `(cropX, cropY)`.
pub fn menu_backdrop_crop(viewport_w: f64, viewport_h: f64, art_w: f64, art_h: f64) -> (f64, f64) {
    let ratio = viewport_w / viewport_h;
    let art_ratio = art_w / art_h;
    let crop_x = if ratio < art_ratio { (1.0 - ratio / art_ratio) / 2.0 } else { 0.0 };
    let crop_y = if ratio > art_ratio { (1.0 - art_ratio / ratio) / 2.0 } else { 0.0 };
    (crop_x, crop_y)
}

/// `menuPanel` narrow width (640x480 UI space).
pub const MENU_PANEL_NARROW_WIDTH: f64 = 272.0;

/// `menuPanel` rect for the narrow or full layout.
pub fn menu_panel_rect_for(narrow: bool) -> PanelRect {
    PanelRect {
        x: 32.0,
        y: 24.0,
        width: if narrow { MENU_PANEL_NARROW_WIDTH } else { MENU_PANEL_RECT.width },
        height: 432.0,
    }
}

/// `menuSkin`.
pub fn menu_skin(font: &str) -> MenuSkin {
    MenuSkin {
        font: font.to_string(),
        title_font: MENU_TITLE_FONT,
        title_scale: MENU_TEXT.title,
        font_scale: MENU_TEXT.body,
        line_height: 24.0,
        colors: SkinColors {
            text: SkinColor { x: 0.9, y: 0.92, z: 0.94, w: 1.0 },
            disabled: SkinColor { x: 0.48, y: 0.5, z: 0.53, w: 1.0 },
            accent: SkinColor { x: 1.0, y: 0.73, z: 0.35, w: 1.0 },
            panel: SkinColor { x: 0.0, y: 0.0, z: 0.0, w: 0.0 },
            control: SkinColor { x: 0.06, y: 0.08, z: 0.1, w: 0.83 },
            focused: SkinColor { x: 0.23, y: 0.16, z: 0.09, w: 0.97 },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_type_scale() {
        assert_eq!(MENU_TEXT.main_title, 5.4);
        assert_eq!(MENU_TEXT.small, 1.35);
        assert_eq!(MENU_PANEL_RECT.width, 576.0);
    }

    #[test]
    fn builds_skin() {
        let skin = menu_skin("resource:engine-menu:body");
        assert_eq!(skin.title_scale, 3.6);
        assert_eq!(skin.font_scale, 2.3);
        assert_eq!(skin.colors.accent.y, 0.73);
    }

    #[test]
    fn backdrop_crop_and_narrow_panel() {
        let (art_w, art_h) = MAIN_MENU_BACKGROUND_SIZE;
        let (cx, cy) = menu_backdrop_crop(640.0, 480.0, art_w, art_h);
        assert!(cx > 0.0);
        assert_eq!(cy, 0.0);
        let (cx, cy) = menu_backdrop_crop(1920.0, 1080.0, 2560.0, 1440.0);
        assert_eq!((cx, cy), (0.0, 0.0));
        assert_eq!(menu_panel_rect_for(true).width, 272.0);
        assert_eq!(menu_panel_rect_for(false), MENU_PANEL_RECT);
    }
}
