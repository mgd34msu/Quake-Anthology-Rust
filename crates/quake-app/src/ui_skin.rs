// SPDX-License-Identifier: GPL-2.0-or-later
//! UI skin defaults and nine-slice command builder.
//! Port of `src/ui/common/skin.ts`.

use quake_contracts::math::{Vec2, Vec4};
use quake_contracts::ui::{Rect, UiImageDrawCommand};

/// `UiImageSlice` in `src/ui/common/skin.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct UiImageSlice {
    pub resource: String,
    pub width: f64,
    pub height: f64,
    pub uv: [Vec2; 2],
    pub border: [f64; 4],
    pub border_scale: Option<f64>,
}

/// `UiSkin` in `src/ui/common/skin.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct UiSkin {
    pub font: String,
    pub title_font: Option<String>,
    pub title_scale: Option<f64>,
    pub font_scale: f64,
    pub cap_ink: Option<(f64, f64)>,
    pub line_height: f64,
    pub panel: Option<UiImageSlice>,
    pub button: Option<UiImageSlice>,
    pub focus: Option<UiImageSlice>,
    pub background: Option<String>,
    pub colors: UiSkinColors,
}

/// `UiSkin.colors`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiSkinColors {
    pub text: Vec4,
    pub disabled: Vec4,
    pub accent: Vec4,
    pub panel: Vec4,
    pub control: Vec4,
    pub focused: Vec4,
}

fn color(x: f32, y: f32, z: f32, w: f32) -> Vec4 {
    Vec4 { x, y, z, w }
}

/// `defaultUiSkin`.
pub fn default_ui_skin(font: String) -> UiSkin {
    UiSkin {
        font,
        title_font: None,
        title_scale: None,
        font_scale: 1.5,
        cap_ink: None,
        line_height: 14.0,
        panel: None,
        button: None,
        focus: None,
        background: None,
        colors: UiSkinColors {
            text: color(0.92, 0.88, 0.78, 1.0),
            disabled: color(0.4, 0.4, 0.4, 1.0),
            accent: color(1.0, 0.65, 0.22, 1.0),
            panel: color(0.055, 0.06, 0.065, 0.94),
            control: color(0.12, 0.13, 0.14, 0.9),
            focused: color(0.3, 0.19, 0.09, 0.98),
        },
    }
}

/// `uiSkinFont`: W21 normalizes every atlas to an eight-unit text
/// line before applying the scale.
pub fn ui_skin_font(skin: &UiSkin, line_height: f64) -> Result<UiSkin, String> {
    if line_height <= 0.0 {
        return Err("Menu font line height must be positive".to_string());
    }
    Ok(UiSkin {
        font_scale: line_height / 8.0,
        line_height,
        ..skin.clone()
    })
}

/// `hudSkinFont`.
pub fn hud_skin_font(skin: &UiSkin, cap_ink: Option<(f64, f64)>) -> UiSkin {
    UiSkin {
        cap_ink: Some(cap_ink.unwrap_or((0.0, 8.0))),
        ..skin.clone()
    }
}

/// `nineSlice`: insets are pixels in the atlas region, independently
/// scaled down for small destinations.
pub fn nine_slice(slice: &UiImageSlice, rect: &Rect, color: Vec4) -> Result<Vec<UiImageDrawCommand>, String> {
    let [left, top, right, bottom] = slice.border;
    if slice.width <= 0.0
        || slice.height <= 0.0
        || [left, top, right, bottom].iter().any(|value| *value < 0.0)
        || left + right > slice.width
        || top + bottom > slice.height
    {
        return Err("Invalid UI nine-slice image".to_string());
    }
    let border_scale = slice.border_scale.unwrap_or(1.0);
    let sx = border_scale.min(rect.width / (left + right).max(1.0));
    let sy = border_scale.min(rect.height / (top + bottom).max(1.0));
    let xs = [
        rect.x,
        rect.x + left * sx,
        rect.x + rect.width - right * sx,
        rect.x + rect.width,
    ];
    let ys = [
        rect.y,
        rect.y + top * sy,
        rect.y + rect.height - bottom * sy,
        rect.y + rect.height,
    ];
    let [uv0, uv1] = slice.uv;
    let du = uv1.x - uv0.x;
    let dv = uv1.y - uv0.y;
    let us = [
        uv0.x,
        (uv0.x as f64 + (du as f64 * left) / slice.width) as f32,
        (uv1.x as f64 - (du as f64 * right) / slice.width) as f32,
        uv1.x,
    ];
    let vs = [
        uv0.y,
        (uv0.y as f64 + (dv as f64 * top) / slice.height) as f32,
        (uv1.y as f64 - (dv as f64 * bottom) / slice.height) as f32,
        uv1.y,
    ];
    let mut commands = Vec::new();
    for y in 0..3 {
        for x in 0..3 {
            let (x0, x1, y0, y1, u0, u1, v0, v1) = (
                xs[x], xs[x + 1], ys[y], ys[y + 1], us[x], us[x + 1], vs[y], vs[y + 1],
            );
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            commands.push(UiImageDrawCommand {
                resource: slice.resource.clone(),
                rect: Rect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 },
                tex_coords: [Vec2 { x: u0, y: v0 }, Vec2 { x: u1, y: v1 }],
                color,
            });
        }
    }
    Ok(commands)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slice() -> UiImageSlice {
        UiImageSlice {
            resource: "r".to_string(),
            width: 100.0,
            height: 100.0,
            uv: [Vec2 { x: 0.0, y: 0.0 }, Vec2 { x: 1.0, y: 1.0 }],
            border: [10.0, 10.0, 10.0, 10.0],
            border_scale: None,
        }
    }

    #[test]
    fn default_skin_constants() {
        let skin = default_ui_skin("f".to_string());
        assert_eq!(skin.font_scale, 1.5);
        assert_eq!(skin.line_height, 14.0);
        assert_eq!(skin.colors.accent, Vec4 { x: 1.0, y: 0.65, z: 0.22, w: 1.0 });
    }

    #[test]
    fn skin_font_scales_to_eight_units() {
        let skin = default_ui_skin("f".to_string());
        let scaled = ui_skin_font(&skin, 16.0).unwrap();
        assert_eq!(scaled.font_scale, 2.0);
        assert_eq!(scaled.line_height, 16.0);
        assert!(ui_skin_font(&skin, 0.0).is_err());
    }

    #[test]
    fn nine_slice_emits_nine_commands() {
        let rect = Rect { x: 0.0, y: 0.0, width: 100.0, height: 100.0 };
        let commands = nine_slice(&slice(), &rect, Vec4 { x: 1.0, y: 1.0, z: 1.0, w: 1.0 }).unwrap();
        assert_eq!(commands.len(), 9);
        assert_eq!(commands[4].rect.width, 80.0);
    }

    #[test]
    fn nine_slice_rejects_invalid_borders() {
        let mut bad = slice();
        bad.border = [60.0, 10.0, 60.0, 10.0];
        let rect = Rect { x: 0.0, y: 0.0, width: 100.0, height: 100.0 };
        assert!(nine_slice(&bad, &rect, Vec4 { x: 1.0, y: 1.0, z: 1.0, w: 1.0 }).is_err());
    }
}