// SPDX-License-Identifier: GPL-2.0-or-later
//! UI accessibility color adaptation.
//! Port of `src/ui/common/accessibility.ts` (`accessibleColors`).

use quake_contracts::math::Vec4;

/// Skin color palette (`UiSkin["colors"]`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SkinColors {
    pub text: Vec4,
    pub disabled: Vec4,
    pub accent: Vec4,
    pub panel: Vec4,
    pub control: Vec4,
    pub focused: Vec4,
}

/// Appearance overrides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Appearance {
    pub high_contrast: bool,
    pub color_mode: Option<ColorMode>,
}

/// Color mode preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorMode {
    #[default]
    Standard,
    BlueYellow,
    Monochrome,
}

fn vec4(x: f32, y: f32, z: f32, w: f32) -> Vec4 {
    Vec4 { x, y, z, w }
}

/// Adapt skin colors for high-contrast and color-mode preferences.
pub fn accessible_colors(colors: SkinColors, appearance: Appearance) -> SkinColors {
    let white = vec4(1.0, 1.0, 1.0, 1.0);
    let black = vec4(0.0, 0.0, 0.0, 1.0);
    let mut base = if appearance.high_contrast {
        SkinColors {
            text: white,
            disabled: vec4(0.65, 0.65, 0.65, 1.0),
            accent: vec4(1.0, 1.0, 0.0, 1.0),
            panel: black,
            control: black,
            focused: vec4(0.2, 0.2, 0.2, 1.0),
        }
    } else {
        colors
    };
    match appearance.color_mode {
        Some(ColorMode::Monochrome) => {
            base.text = white;
            base.accent = white;
            base.focused = vec4(0.25, 0.25, 0.25, 1.0);
        }
        Some(ColorMode::BlueYellow) => {
            base.accent = vec4(1.0, 0.9, 0.2, 1.0);
            base.focused = vec4(0.06, 0.2, 0.42, 1.0);
        }
        _ => {}
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> SkinColors {
        SkinColors {
            text: vec4(0.9, 0.8, 0.7, 1.0),
            disabled: vec4(0.4, 0.4, 0.4, 1.0),
            accent: vec4(1.0, 0.6, 0.2, 1.0),
            panel: vec4(0.1, 0.1, 0.1, 1.0),
            control: vec4(0.2, 0.2, 0.2, 1.0),
            focused: vec4(0.3, 0.2, 0.1, 1.0),
        }
    }

    #[test]
    fn standard_passthrough() {
        let colors = palette();
        let result = accessible_colors(
            colors,
            Appearance {
                high_contrast: false,
                color_mode: Some(ColorMode::Standard),
            },
        );
        assert_eq!(result, colors);
    }

    #[test]
    fn high_contrast_overrides() {
        let result = accessible_colors(
            palette(),
            Appearance {
                high_contrast: true,
                color_mode: None,
            },
        );
        assert_eq!(result.text, vec4(1.0, 1.0, 1.0, 1.0));
        assert_eq!(result.panel, vec4(0.0, 0.0, 0.0, 1.0));
        assert_eq!(result.accent, vec4(1.0, 1.0, 0.0, 1.0));
    }

    #[test]
    fn monochrome_stacks_on_high_contrast() {
        let result = accessible_colors(
            palette(),
            Appearance {
                high_contrast: true,
                color_mode: Some(ColorMode::Monochrome),
            },
        );
        assert_eq!(result.accent, vec4(1.0, 1.0, 1.0, 1.0));
        assert_eq!(result.focused, vec4(0.25, 0.25, 0.25, 1.0));
    }

    #[test]
    fn blue_yellow_adjusts_accent() {
        let result = accessible_colors(
            palette(),
            Appearance {
                high_contrast: false,
                color_mode: Some(ColorMode::BlueYellow),
            },
        );
        assert_eq!(result.accent, vec4(1.0, 0.9, 0.2, 1.0));
        assert_eq!(result.focused, vec4(0.06, 0.2, 0.42, 1.0));
    }
}
