// SPDX-License-Identifier: GPL-2.0-or-later
//! UI layout geometry.
//! Port of `src/ui/common/layout.ts` (`fitUi`, `uiPoint`,
//! `contains`, `intersect`, `menuRow`): Q3 `ui_atoms.c`
//! aspect-correct 640x480 space fitted to each seat's safe
//! area. `transformUi` maps 640x480 commands into screen space for
//! both the local [`UiDrawCommand`] and the full contract
//! `UiDrawCommand` ([`transform_ui_draw_command`]).

/// 2D point.
use quake_contracts::math::Vec2 as ContractVec2;
use quake_contracts::ui::{Rect as ContractRect, UiDrawCommand as ContractDrawCommand};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec2Point {
    pub x: f64,
    pub y: f64,
}

/// Rectangle in screen space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Fitted transform into 640x480 space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiTransform {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
}

/// `fitUi`.
pub fn fit_ui(area: Rect, scale: f64) -> Result<UiTransform, String> {
    if !scale.is_finite() || scale <= 0.0 || area.width <= 0.0 || area.height <= 0.0 {
        return Err("UI requires a positive scale and safe area".to_string());
    }
    let factor = (area.width / 640.0).min(area.height / 480.0) * scale;
    Ok(UiTransform {
        x: area.x + (area.width - 640.0 * factor) / 2.0,
        y: area.y + (area.height - 480.0 * factor) / 2.0,
        scale: factor,
    })
}

/// `uiPoint`: back-transform a screen point.
pub fn ui_point(point: Vec2Point, transform: UiTransform) -> Vec2Point {
    Vec2Point {
        x: (point.x - transform.x) / transform.scale,
        y: (point.y - transform.y) / transform.scale,
    }
}

/// `contains`.
pub fn contains(rect: Rect, point: Vec2Point) -> bool {
    point.x >= rect.x
        && point.y >= rect.y
        && point.x < rect.x + rect.width
        && point.y < rect.y + rect.height
}

/// `intersect`.
pub fn intersect(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    Rect {
        x,
        y,
        width: (a.x + a.width).min(b.x + b.width).max(x) - x,
        height: (a.y + a.height).min(b.y + b.height).max(y) - y,
    }
}

/// UI draw command (the layout-relevant fields).
#[derive(Clone, Debug, PartialEq)]
pub enum UiDrawCommand {
    Fill { rect: Rect, color: String },
    Image { rect: Rect, texture: String },
    Clip { rect: Option<Rect> },
    Text { origin: Vec2Point, scale: f64, text: String },
}

/// `transformUi`: maps commands from 640x480 space into screen space.
pub fn transform_ui(command: &UiDrawCommand, transform: UiTransform) -> UiDrawCommand {
    let rect = |value: Rect| Rect {
        x: transform.x + value.x * transform.scale,
        y: transform.y + value.y * transform.scale,
        width: value.width * transform.scale,
        height: value.height * transform.scale,
    };
    match command {
        UiDrawCommand::Fill { rect: value, color } => UiDrawCommand::Fill { rect: rect(*value), color: color.clone() },
        UiDrawCommand::Image { rect: value, texture } => UiDrawCommand::Image { rect: rect(*value), texture: texture.clone() },
        UiDrawCommand::Clip { rect: value } => UiDrawCommand::Clip {
            rect: value.map(rect),
        },
        UiDrawCommand::Text { origin, scale, text } => UiDrawCommand::Text {
            origin: Vec2Point {
                x: transform.x + origin.x * transform.scale,
                y: transform.y + origin.y * transform.scale,
            },
            scale: scale * transform.scale,
            text: text.clone(),
        },
    }
}

/// `transformUi` over the full contract `UiDrawCommand`
/// (`contracts/ui.ts`): rects, origins and text scales map into
/// screen space while every other field (resource, tex-coords,
/// color, font, align, shadow) is preserved, matching the TS
/// `{ ...command }` spread.
pub fn transform_ui_draw_command(
    command: &ContractDrawCommand,
    transform: UiTransform,
) -> ContractDrawCommand {
    let rect = |value: &ContractRect| ContractRect {
        x: transform.x + value.x * transform.scale,
        y: transform.y + value.y * transform.scale,
        width: value.width * transform.scale,
        height: value.height * transform.scale,
    };
    match command {
        ContractDrawCommand::Fill { rect: value, color } => ContractDrawCommand::Fill {
            rect: rect(value),
            color: *color,
        },
        ContractDrawCommand::Image {
            rect: value,
            resource,
            tex_coords,
            color,
        } => ContractDrawCommand::Image {
            rect: rect(value),
            resource: resource.clone(),
            tex_coords: *tex_coords,
            color: *color,
        },
        ContractDrawCommand::Text {
            origin,
            text,
            font,
            scale,
            color,
            align,
            shadow,
        } => ContractDrawCommand::Text {
            origin: ContractVec2 {
                x: (transform.x + f64::from(origin.x) * transform.scale) as f32,
                y: (transform.y + f64::from(origin.y) * transform.scale) as f32,
            },
            text: text.clone(),
            font: font.clone(),
            scale: scale * transform.scale,
            color: *color,
            align: align.clone(),
            shadow: *shadow,
        },
        ContractDrawCommand::Clip { rect: value } => ContractDrawCommand::Clip {
            rect: value.as_ref().map(rect),
        },
    }
}

/// `menuRow`.
pub fn menu_row(index: usize, x: Option<f64>, y: Option<f64>, width: Option<f64>, height: Option<f64>) -> Rect {
    let height = height.unwrap_or(28.0);
    Rect {
        x: x.unwrap_or(64.0),
        y: y.unwrap_or(92.0) + index as f64 * height,
        width: width.unwrap_or(512.0),
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_aspect_correctly() {
        let transform = fit_ui(Rect { x: 0.0, y: 0.0, width: 640.0, height: 480.0 }, 1.0).unwrap();
        assert_eq!(transform.scale, 1.0);
        assert_eq!(transform.x, 0.0);
        assert_eq!(ui_point(Vec2Point { x: 640.0, y: 480.0 }, transform).x, 640.0);
    }

    #[test]
    fn intersects_and_contains() {
        let a = Rect { x: 0.0, y: 0.0, width: 10.0, height: 10.0 };
        let b = Rect { x: 5.0, y: 5.0, width: 10.0, height: 10.0 };
        assert_eq!(intersect(a, b).width, 5.0);
        assert!(contains(a, Vec2Point { x: 5.0, y: 5.0 }));
        assert!(!contains(a, Vec2Point { x: 10.0, y: 5.0 }));
    }

    #[test]
    fn transforms_draw_commands() {
        let transform = UiTransform { x: 10.0, y: 20.0, scale: 2.0 };
        let rect = Rect { x: 1.0, y: 2.0, width: 3.0, height: 4.0 };
        let UiDrawCommand::Fill { rect: scaled, .. } =
            transform_ui(&UiDrawCommand::Fill { rect, color: "red".to_string() }, transform)
        else {
            unreachable!()
        };
        assert_eq!(scaled, Rect { x: 12.0, y: 24.0, width: 6.0, height: 8.0 });
        let UiDrawCommand::Clip { rect: clipped } = transform_ui(&UiDrawCommand::Clip { rect: None }, transform)
        else {
            unreachable!()
        };
        assert_eq!(clipped, None);
        let UiDrawCommand::Text { origin, scale, .. } = transform_ui(
            &UiDrawCommand::Text { origin: Vec2Point { x: 1.0, y: 1.0 }, scale: 1.0, text: "x".to_string() },
            transform,
        ) else {
            unreachable!()
        };
        assert_eq!(origin, Vec2Point { x: 12.0, y: 22.0 });
        assert_eq!(scale, 2.0);
    }

    #[test]
    fn rows_stack_down() {
        assert_eq!(menu_row(2, None, None, None, None).y, 92.0 + 56.0);
    }
}
