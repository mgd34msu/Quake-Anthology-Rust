// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy CG border drawing.
//! Port of `src/ui/common/legacy/borders.ts`
//! (`drawCgTopBottom`, `drawCgSides`, `drawCgRect`), from
//! `code/cgame/cg_drawtools.c`.

use quake_contracts::math::Vec4;

use crate::submissions::Rect;
use crate::text_draw2d::{Draw2D, ImagePicture, TextureRect};

fn f(value: f64) -> f64 {
    value as f32 as f64
}

const ZERO_UV: TextureRect = TextureRect {
    s: 0.0,
    t: 0.0,
    s2: 0.0,
    t2: 0.0,
};

/// Top and bottom borders of a rect.
pub fn draw_cg_top_bottom(draw: &mut Draw2D, rect: &Rect, size: f64, picture: &ImagePicture) {
    let adjusted = draw.adjust(rect);
    let vertical = f(f(size) * draw.scale_y());
    draw.stretch_pixels(
        &Rect {
            height: vertical,
            ..adjusted
        },
        &ZERO_UV,
        picture,
    );
    draw.stretch_pixels(
        &Rect {
            y: f(f(adjusted.y + adjusted.height) - vertical),
            height: vertical,
            ..adjusted
        },
        &ZERO_UV,
        picture,
    );
}

/// Left and right borders of a rect.
pub fn draw_cg_sides(draw: &mut Draw2D, rect: &Rect, size: f64, picture: &ImagePicture) {
    let adjusted = draw.adjust(rect);
    let horizontal = f(f(size) * draw.scale_x());
    draw.stretch_pixels(
        &Rect {
            width: horizontal,
            ..adjusted
        },
        &ZERO_UV,
        picture,
    );
    draw.stretch_pixels(
        &Rect {
            x: f(f(adjusted.x + adjusted.width) - horizontal),
            width: horizontal,
            ..adjusted
        },
        &ZERO_UV,
        picture,
    );
}

/// Full tinted border rect.
pub fn draw_cg_rect(
    draw: &mut Draw2D,
    rect: &Rect,
    size: f64,
    color: Vec4,
    picture: &ImagePicture,
) {
    draw.set_color(Some(color));
    draw_cg_top_bottom(draw, rect, size, picture);
    draw_cg_sides(draw, rect, size, picture);
    draw.set_color(None);
}
