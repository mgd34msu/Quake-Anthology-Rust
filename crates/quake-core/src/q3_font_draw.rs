// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q3_font_draw;` to crates/quake-core/src/lib.rs (orchestrator step).
//! Q3 font draw helpers.
//! Port of `src/text/q3-font.ts` draw helpers over
//! [`crate::text_registry::RegisteredFont`]: fixed-string painting,
//! UI-string alignment/pulse, atlas prop/banner metrics, and text
//! measurement. The `Draw2D` seam stays host-side; these helpers expose
//! the pure layout/color decisions the host paints.

use crate::text_registry::{FontGlyphMetrics, RegisteredFont};

/// `UI_LEFT`..`UI_RIGHT` in `q3-font.ts`.
pub const UI_LEFT: i32 = 0;
pub const UI_CENTER: i32 = 1;
pub const UI_RIGHT: i32 = 2;
pub const UI_SMALLFONT: i32 = 0x10;
pub const UI_GIANTFONT: i32 = 0x40;
pub const UI_DROPSHADOW: i32 = 0x800;
pub const UI_BLINK: i32 = 0x1000;
pub const UI_INVERSE: i32 = 0x2000;
pub const UI_PULSE: i32 = 0x4000;

/// `FontSet` in `q3-font.ts`.
#[derive(Clone, Debug)]
pub struct FontSet {
    pub small: RegisteredFont,
    pub normal: RegisteredFont,
    pub big: RegisteredFont,
    pub profile: String,
    pub small_threshold: f32,
    pub big_threshold: f32,
}

fn f(x: f64) -> f64 {
    (x as f32) as f64
}

/// Byte-string truncation at NUL with 8-bit check.
pub fn byte_text(text: &str) -> String {
    let end = text.find('\0').unwrap_or(text.len());
    let value = &text[..end];
    assert!(
        value.chars().all(|c| (c as u32) <= 255),
        "Quake text requires an 8-bit source string"
    );
    value.to_string()
}

/// `escapeAt`/`escapeColor` in `q3-font.ts`.
pub fn escape_at(text: &str, index: usize) -> bool {
    text.as_bytes().get(index).copied() == Some(94)
        && text.as_bytes().get(index + 1).is_some_and(|b| *b != 94)
}

pub fn escape_color(code: u8, alpha: f32) -> [f32; 4] {
    let colors: [[f32; 3]; 8] = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
    ];
    let color = colors[((code - 48) & 7) as usize];
    [color[0], color[1], color[2], alpha]
}

/// `drawChar` UV rect in `q3-font.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharRect {
    pub s: f32,
    pub t: f32,
    pub s2: f32,
    pub t2: f32,
}

pub fn draw_char_rect(code: u8) -> Option<CharRect> {
    let ch = code & 255;
    if ch == 32 {
        return None;
    }
    let s = ((ch & 15) as f32) / 16.0;
    let t = (((ch >> 4) & 15) as f32) / 16.0;
    Some(CharRect {
        s,
        t,
        s2: s + 1.0 / 16.0,
        t2: t + 1.0 / 16.0,
    })
}

/// `pulse` in `q3-font.ts`.
pub fn pulse(time: i32) -> f32 {
    f(0.5 + f(0.5 * f((time / 75) as f64 * 1.0).sin())) as f32
}

/// `drawUiString` width/height decision from style.
pub fn ui_text_size(style: i32) -> (f32, f32) {
    let width = if (style & UI_SMALLFONT) != 0 {
        8.0
    } else if (style & UI_GIANTFONT) != 0 {
        32.0
    } else {
        16.0
    };
    let height = if (style & UI_GIANTFONT) != 0 && (style & UI_SMALLFONT) == 0 {
        48.0
    } else {
        16.0
    };
    (width, height)
}

/// Blink gate: returns whether the string is visible.
pub fn blink_visible(style: i32, time: i32) -> bool {
    if (style & UI_BLINK) != 0 && ((time / 200) & 1) != 0 {
        false
    } else {
        true
    }
}

fn select_font(fonts: &FontSet, scale: f32) -> &RegisteredFont {
    if f(scale as f64) <= f(fonts.small_threshold as f64) {
        &fonts.small
    } else if (fonts.profile == "ui" && f(scale as f64) >= f(fonts.big_threshold as f64))
        || (fonts.profile != "ui" && f(scale as f64) > f(fonts.big_threshold as f64))
    {
        &fonts.big
    } else {
        &fonts.normal
    }
}

fn glyph_at(font: &RegisteredFont, code: usize) -> &crate::text_registry::RegisteredGlyph {
    font.glyphs.get(code).expect("Missing font glyph")
}

/// `textWidth` in `q3-font.ts`.
pub fn text_width(fonts: &FontSet, text: &str, scale: f32, limit: i32) -> i32 {
    let text = byte_text(text);
    let font = select_font(fonts, scale);
    let use_scale = f(f(scale as f64) * font.glyph_scale as f64) as f32;
    let maximum = if limit > 0 {
        (text.len() as i32).min(limit)
    } else {
        text.len() as i32
    };
    let mut value = 0.0f32;
    let mut count = 0i32;
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && count < maximum {
        if escape_at(&text, i) {
            i += 2;
            continue;
        }
        let glyph = glyph_at(font, bytes[i] as usize);
        value = f(value as f64 + glyph.metrics.x_skip as f64) as f32;
        count += 1;
        i += 1;
    }
    f(value as f64 * use_scale as f64) as i32
}

/// `textHeight` in `q3-font.ts`.
pub fn text_height(fonts: &FontSet, text: &str, scale: f32, limit: i32) -> i32 {
    let text = byte_text(text);
    let font = select_font(fonts, scale);
    let use_scale = f(f(scale as f64) * font.glyph_scale as f64) as f32;
    let maximum = if limit > 0 {
        (text.len() as i32).min(limit)
    } else {
        text.len() as i32
    };
    let mut value = 0.0f32;
    let mut count = 0i32;
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && count < maximum {
        if escape_at(&text, i) {
            i += 2;
            continue;
        }
        let glyph = glyph_at(font, bytes[i] as usize);
        value = value.max(glyph.metrics.height as f32);
        count += 1;
        i += 1;
    }
    f(value as f64 * use_scale as f64) as i32
}

/// `PROP_ASCII` / `PROP_END` / `BANNER` tables in `q3-font.ts`.
pub const PROP_ASCII: [(i32, i32, i32); 65] = [
    (0, 0, 8),
    (11, 122, 7),
    (154, 181, 14),
    (55, 122, 17),
    (79, 122, 18),
    (101, 122, 23),
    (153, 122, 18),
    (9, 93, 7),
    (207, 122, 8),
    (230, 122, 9),
    (177, 122, 18),
    (30, 152, 18),
    (85, 181, 7),
    (34, 93, 11),
    (110, 181, 6),
    (130, 152, 14),
    (22, 64, 17),
    (41, 64, 12),
    (58, 64, 17),
    (78, 64, 18),
    (98, 64, 19),
    (120, 64, 18),
    (141, 64, 18),
    (204, 64, 16),
    (162, 64, 17),
    (182, 64, 18),
    (59, 181, 7),
    (35, 181, 7),
    (203, 152, 14),
    (56, 93, 14),
    (228, 152, 14),
    (177, 181, 18),
    (28, 122, 22),
    (5, 4, 18),
    (27, 4, 18),
    (48, 4, 18),
    (69, 4, 17),
    (90, 4, 13),
    (106, 4, 13),
    (121, 4, 18),
    (143, 4, 17),
    (164, 4, 8),
    (175, 4, 16),
    (195, 4, 18),
    (216, 4, 12),
    (230, 4, 23),
    (6, 34, 18),
    (27, 34, 18),
    (48, 34, 18),
    (68, 34, 18),
    (90, 34, 17),
    (110, 34, 18),
    (130, 34, 14),
    (146, 34, 18),
    (166, 34, 19),
    (185, 34, 29),
    (215, 34, 18),
    (234, 34, 18),
    (5, 64, 14),
    (60, 152, 7),
    (106, 151, 13),
    (83, 152, 7),
    (128, 122, 17),
    (4, 152, 21),
    (134, 181, 5),
];
pub const PROP_END: [(i32, i32, i32); 4] =
    [(153, 152, 13), (11, 181, 5), (180, 152, 13), (79, 93, 17)];
pub const BANNER: [(i32, i32, i32); 26] = [
    (11, 12, 33),
    (49, 12, 31),
    (85, 12, 31),
    (120, 12, 30),
    (156, 12, 21),
    (183, 12, 21),
    (207, 12, 32),
    (13, 55, 30),
    (49, 55, 13),
    (66, 55, 29),
    (101, 55, 31),
    (135, 55, 21),
    (158, 55, 40),
    (204, 55, 32),
    (12, 97, 31),
    (48, 97, 31),
    (82, 97, 30),
    (118, 97, 30),
    (153, 97, 30),
    (185, 97, 25),
    (213, 97, 30),
    (11, 139, 32),
    (42, 139, 51),
    (93, 139, 32),
    (126, 139, 31),
    (158, 139, 25),
];
pub const INVALID_METRIC: (i32, i32, i32) = (0, 0, -1);

/// `propMetric` in `q3-font.ts`.
pub fn prop_metric(code: u8) -> (i32, i32, i32) {
    let mut ch = (code & 127) as i32;
    if ch < 32 || ch == 127 {
        return INVALID_METRIC;
    }
    if (97..=122).contains(&ch) {
        ch -= 32;
    }
    if ch >= 123 {
        PROP_END[(ch - 123) as usize]
    } else {
        PROP_ASCII[(ch - 32) as usize]
    }
}

/// `bannerMetric` in `q3-font.ts`.
pub fn banner_metric(code: u8) -> (i32, i32, i32) {
    BANNER[(code - 65) as usize]
}

/// `proportionalStringWidth` in `q3-font.ts`.
pub fn proportional_string_width(input: &str) -> i32 {
    let text = byte_text(input);
    let mut width = 0i32;
    for byte in text.as_bytes() {
        let metric = prop_metric(*byte);
        if metric.2 != -1 {
            width += metric.2 + 3;
        }
    }
    width - 3
}

/// `bannerStringWidth` in `q3-font.ts`.
pub fn banner_string_width(input: &str) -> i32 {
    let text = byte_text(input);
    let mut width = 0i32;
    for byte in text.as_bytes() {
        if *byte == 32 {
            width += 12;
        } else if (65..=90).contains(byte) {
            width += banner_metric(*byte).2 + 4;
        }
    }
    width - 4
}

/// `alignedX` for UI/banner text.
pub fn aligned_x(x: f32, width: f32, style: i32) -> f32 {
    x.trunc()
        - if (style & 7) == UI_CENTER {
            (width / 2.0).trunc()
        } else if (style & 7) == UI_RIGHT {
            width
        } else {
            0.0
        }
}

/// Glyph placeholder for measurement tests.
pub fn test_glyph(x_skip: i32, height: i32) -> RegisteredFont {
    let glyphs = (0..256)
        .map(|_| crate::text_registry::RegisteredGlyph {
            metrics: FontGlyphMetrics {
                height,
                top: 0,
                bottom: 0,
                pitch: 0,
                x_skip,
                image_width: 0,
                image_height: 0,
                s: 0.0,
                t: 0.0,
                s2: 0.0,
                t2: 0.0,
                shader_name: String::new(),
            },
            image: None,
        })
        .collect();
    RegisteredFont {
        name: String::new(),
        glyph_scale: 1.0,
        glyphs,
    }
}

#[cfg(test)]
mod q3_font_draw_tests {
    use super::*;

    #[test]
    fn metrics_and_widths() {
        assert_eq!(INVALID_METRIC, (0, 0, -1));
        assert_eq!(prop_metric(31), INVALID_METRIC);
        assert_eq!(prop_metric(b'A'), PROP_ASCII[(65 - 32) as usize]);
        assert_eq!(prop_metric(b'a'), PROP_ASCII[(65 - 32) as usize]);
        assert_eq!(banner_metric(b'A'), BANNER[0]);
        assert!(proportional_string_width("A") > 0);
        assert_eq!(banner_string_width(" "), 8);
        assert_eq!(draw_char_rect(32), None);
        assert!(draw_char_rect(b'A').is_some());
    }

    #[test]
    fn ui_size_and_blink() {
        assert_eq!(ui_text_size(UI_LEFT), (16.0, 16.0));
        assert_eq!(ui_text_size(UI_SMALLFONT), (8.0, 16.0));
        assert_eq!(ui_text_size(UI_GIANTFONT), (32.0, 48.0));
        assert!(blink_visible(UI_LEFT, 0));
        assert!(!blink_visible(UI_BLINK, 200));
        assert!(blink_visible(UI_BLINK, 0));
    }

    #[test]
    fn measurement_uses_glyph_tables() {
        let font = test_glyph(10, 5);
        let set = FontSet {
            small: font.clone(),
            normal: font.clone(),
            big: font.clone(),
            profile: "cgame".to_string(),
            small_threshold: 0.5,
            big_threshold: 2.0,
        };
        assert_eq!(text_width(&set, "AB", 1.0, 0), 20);
        assert_eq!(text_height(&set, "AB", 1.0, 0), 5);
        assert_eq!(escape_color(b'1', 1.0), [1.0, 0.0, 0.0, 1.0]);
    }
}

// ---------------------------------------------------------------------------
// Proportional/banner atlas draw. Port of `atlasPass` /
// `proportionalText` / `bannerText` in `src/text/q3-font.ts`
// (`drawProportionalString`, `drawCgProportionalString`,
// `drawBannerString`, `drawCgBannerString`) onto
// [`crate::draw_2d::TextCommandSink`], plus the `textPaint` family
// (`textPaint`, `textPaintWithCursor`, `textPaintLimit`).
// The legacy atlas pictures stay host-side; these emit the exact
// rect/UV stream the TS `atlasPass` emits.

use crate::draw_2d::{adjust, Color4, CoordinateSpace, PictureAsset, RectF, TextCommandSink, UvRect};

fn black(alpha: f32) -> Color4 {
    Color4 { r: 0.0, g: 0.0, b: 0.0, a: alpha }
}

/// `LegacyFonts` in `src/text/q3-font.ts`.
#[derive(Clone, Debug)]
pub struct LegacyFonts {
    pub charset: PictureAsset,
    pub proportional: PictureAsset,
    pub glow: PictureAsset,
    pub banner: PictureAsset,
}

/// Legacy profile (`LegacyProfile` in `q3-font.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegacyProfile {
    Ui,
    Cgame,
}

impl LegacyProfile {
    /// Parses `"ui"` / `"cgame"`.
    pub fn parse(text: &str) -> LegacyProfile {
        match text {
            "cgame" => LegacyProfile::Cgame,
            _ => LegacyProfile::Ui,
        }
    }
}

/// One atlas draw command, before the sink clips it.
#[derive(Clone, Debug, PartialEq)]
pub struct AtlasDraw {
    pub rect: RectF,
    pub uv: UvRect,
}

/// `atlasPass` in `src/text/q3-font.ts`: per-glyph proportional
/// advances over one atlas picture. Returns the emitted rects so the
/// stream can be inspected without a sink.
pub fn atlas_pass_draws(
    space: CoordinateSpace,
    target: RectF,
    picture: &PictureAsset,
    text: &str,
    x: f64,
    y: f64,
    color: Color4,
    size: f64,
    banner: bool,
    profile: LegacyProfile,
) -> (Vec<AtlasDraw>, Color4) {
    let scale_x = crate::draw_2d::scale_x(space, target.width, target.height);
    let vertical_scale = if profile == LegacyProfile::Cgame {
        scale_x
    } else {
        crate::draw_2d::scale_y(space, target.width, target.height)
    };
    let position = adjust(
        space,
        target,
        RectF { x, y, width: 0.0, height: 0.0 },
    );
    let top = if profile == LegacyProfile::Cgame {
        ff64(y * scale_x as f64)
    } else {
        position.y
    };
    let gap = ff64(ff64((if banner { 4.0 } else { 3.0 }) * scale_x as f64) * size);
    let height = ff64(ff64((if banner { 36.0 } else { 27.0 }) * vertical_scale as f64) * size);
    let mut ax = position.x;
    let mut draws = Vec::new();
    let text = byte_text(text);
    for byte in text.as_bytes() {
        let code = (*byte & 127) as i64;
        if banner && code != 32 && !(65..=90).contains(&code) {
            continue;
        }
        let metric = if banner && code != 32 {
            banner_metric(code as u8)
        } else {
            prop_metric(code as u8)
        };
        let mut aw = 0.0f64;
        if code == 32 {
            aw = ff64(ff64((if banner { 12.0 } else { 8.0 }) * scale_x as f64) * size);
        } else if metric.2 != -1 {
            aw = ff64(ff64(metric.2 as f64 * scale_x as f64) * size);
            draws.push(AtlasDraw {
                rect: RectF { x: ax, y: top, width: aw, height },
                uv: UvRect {
                    s: metric.0 as f64 / 256.0,
                    t: metric.1 as f64 / 256.0,
                    s2: (metric.0 + metric.2) as f64 / 256.0,
                    t2: (metric.1 + if banner { 36 } else { 27 }) as f64 / 256.0,
                },
            });
            let _ = picture;
        } else if profile == LegacyProfile::Cgame {
            aw = 0.0;
        }
        ax = ff64(ax + ff64(aw + gap));
    }
    (draws, color)
}

fn ff64(value: f64) -> f64 {
    // Math.fround round-trip.
    value as f32 as f64
}

fn emit_atlas_pass(
    sink: &mut TextCommandSink,
    space: CoordinateSpace,
    picture: &PictureAsset,
    text: &str,
    x: f64,
    y: f64,
    color: Color4,
    size: f64,
    banner: bool,
    profile: LegacyProfile,
) {
    sink.set_color(Some(color));
    let target = RectF {
        x: 0.0,
        y: 0.0,
        width: sink.target.width,
        height: sink.target.height,
    };
    let (draws, _) = atlas_pass_draws(space, target, picture, text, x, y, color, size, banner, profile);
    for draw in draws {
        sink.stretch_pixels(&draw.rect, &draw.uv, picture);
    }
    sink.set_color(None);
}

/// `proportionalText` in `src/text/q3-font.ts`.
fn proportional_text(
    sink: &mut TextCommandSink,
    space: CoordinateSpace,
    fonts: &LegacyFonts,
    options: &crate::draw_2d::UiTextOptions,
    profile: LegacyProfile,
) {
    let text = byte_text(&options.text);
    let size = if (options.style & UI_SMALLFONT) != 0 { 0.75 } else { 1.0 };
    let x = aligned_x(
        options.x as f32,
        (proportional_string_width(&text) as f32 * size as f32) as f64 as f32,
        options.style,
    ) as f64;
    let y = options.y.trunc();
    if (options.style & UI_DROPSHADOW) != 0 {
        emit_atlas_pass(sink, space, &fonts.proportional, &text, x + 2.0, y + 2.0, black(options.color.a), size, false, profile);
    }
    if (options.style & UI_INVERSE) != 0 {
        let inverse = ff64(if profile == LegacyProfile::Cgame { 0.8 } else { 0.7 });
        let c = options.color;
        emit_atlas_pass(
            sink,
            space,
            &fonts.proportional,
            &text,
            x,
            y,
            Color4 {
                r: ff64(ff64(c.r as f64) * inverse) as f32,
                g: ff64(ff64(c.g as f64) * inverse) as f32,
                b: ff64(ff64(c.b as f64) * inverse) as f32,
                a: c.a,
            },
            size,
            false,
            profile,
        );
        return;
    }
    emit_atlas_pass(sink, space, &fonts.proportional, &text, x, y, options.color, size, false, profile);
    if (options.style & UI_PULSE) != 0 {
        let p = pulse(options.time);
        emit_atlas_pass(
            sink,
            space,
            &fonts.glow,
            &text,
            x,
            y,
            Color4 { a: p, ..options.color },
            size,
            false,
            profile,
        );
    }
}

/// `drawProportionalString` in `src/text/q3-font.ts` (ui profile).
pub fn draw_proportional_string(
    sink: &mut TextCommandSink,
    space: CoordinateSpace,
    fonts: &LegacyFonts,
    options: &crate::draw_2d::UiTextOptions,
) {
    proportional_text(sink, space, fonts, options, LegacyProfile::Ui);
}

/// `drawCgProportionalString` in `src/text/q3-font.ts` (cgame profile).
pub fn draw_cg_proportional_string(
    sink: &mut TextCommandSink,
    space: CoordinateSpace,
    fonts: &LegacyFonts,
    options: &crate::draw_2d::UiTextOptions,
) {
    proportional_text(sink, space, fonts, options, LegacyProfile::Cgame);
}

/// `bannerText` in `src/text/q3-font.ts`.
fn banner_text(
    sink: &mut TextCommandSink,
    space: CoordinateSpace,
    fonts: &LegacyFonts,
    options: &crate::draw_2d::UiTextOptions,
    profile: LegacyProfile,
) {
    let text = byte_text(&options.text);
    let x = aligned_x(
        options.x as f32,
        banner_string_width(&text) as f32,
        options.style,
    ) as f64;
    let y = options.y.trunc();
    if (options.style & UI_DROPSHADOW) != 0 {
        emit_atlas_pass(sink, space, &fonts.banner, &text, x + 2.0, y + 2.0, black(options.color.a), 1.0, true, profile);
    }
    emit_atlas_pass(sink, space, &fonts.banner, &text, x, y, options.color, 1.0, true, profile);
}

/// `drawBannerString` in `src/text/q3-font.ts` (ui profile).
pub fn draw_banner_string(
    sink: &mut TextCommandSink,
    space: CoordinateSpace,
    fonts: &LegacyFonts,
    options: &crate::draw_2d::UiTextOptions,
) {
    banner_text(sink, space, fonts, options, LegacyProfile::Ui);
}

/// `drawCgBannerString` in `src/text/q3-font.ts` (cgame profile).
pub fn draw_cg_banner_string(
    sink: &mut TextCommandSink,
    space: CoordinateSpace,
    fonts: &LegacyFonts,
    options: &crate::draw_2d::UiTextOptions,
) {
    banner_text(sink, space, fonts, options, LegacyProfile::Cgame);
}

/// `TextPaintOptions` in `src/text/q3-font.ts`.
#[derive(Clone, Debug)]
pub struct TextPaintOptions {
    pub x: f64,
    pub y: f64,
    pub scale: f32,
    pub color: Color4,
    pub text: String,
    pub adjust: f32,
    pub limit: i32,
    pub style: i32,
}

/// `TextCursor` in `src/text/q3-font.ts`.
#[derive(Clone, Copy, Debug)]
pub struct TextCursor {
    pub position: i32,
    pub character: u8,
    pub time: i32,
}

fn paint_glyph(
    sink: &mut TextCommandSink,
    glyph: &crate::text_registry::RegisteredGlyph,
    x: f64,
    baseline: f64,
    scale: f32,
) {
    if glyph.image.is_some() {
        let pic = PictureAsset::Image {
            name: glyph.image.clone().unwrap_or_default(),
            ordinal: 0,
        };
        sink.stretch_pixels(
            &RectF {
                x,
                y: ff64(baseline - ff64(scale as f64 * glyph.metrics.top as f64)),
                width: ff64(glyph.metrics.image_width as f64 * scale as f64),
                height: ff64(glyph.metrics.image_height as f64 * scale as f64),
            },
            &UvRect {
                s: glyph.metrics.s as f64,
                t: glyph.metrics.t as f64,
                s2: glyph.metrics.s2 as f64,
                t2: glyph.metrics.t2 as f64,
            },
            &pic,
        );
    }
}

fn paint_text(
    sink: &mut TextCommandSink,
    fonts: &FontSet,
    options: &TextPaintOptions,
    cursor: Option<TextCursor>,
) {
    let text = byte_text(&options.text);
    let font = {
        let scale = options.scale as f64;
        let small = f(scale) <= f(fonts.small_threshold as f64);
        let big = if fonts.profile == "ui" {
            f(scale) >= f(fonts.big_threshold as f64)
        } else {
            f(scale) > f(fonts.big_threshold as f64)
        };
        if small {
            &fonts.small
        } else if big {
            &fonts.big
        } else {
            &fonts.normal
        }
    };
    let scale = f(f(options.scale as f64) * font.glyph_scale as f64) as f32;
    let maximum = if options.limit > 0 {
        (text.len() as i32).min(options.limit.max(0))
    } else {
        text.len() as i32
    };
    let mut x = ff64(options.x);
    let mut color = options.color;
    let mut count = 0i32;
    let cursor_glyph = cursor.map(|c| glyph_at(font, (c.character & 255) as usize));
    let cursor_visible = match cursor {
        None => false,
        Some(c) => ((c.time / 200) & 1) == 0,
    };
    sink.set_color(Some(color));
    let mut i = 0usize;
    while i < text.len() && count < maximum {
        if escape_at(&text, i) {
            color = Color4 {
                r: escape_color(text.as_bytes()[i + 1], options.color.a)[0],
                g: escape_color(text.as_bytes()[i + 1], options.color.a)[1],
                b: escape_color(text.as_bytes()[i + 1], options.color.a)[2],
                a: escape_color(text.as_bytes()[i + 1], options.color.a)[3],
            };
            sink.set_color(Some(color));
            i += 2;
            continue;
        }
        let glyph = glyph_at(font, text.as_bytes()[i] as usize);
        let baseline = ff64(options.y);
        if options.style == 3 || options.style == 6 {
            let offset = if options.style == 3 { 1.0 } else { 2.0 };
            if glyph.image.is_some() {
                let saved = color;
                sink.set_color(Some(black(color.a)));
                paint_glyph(
                    sink,
                    glyph,
                    ff64(x + offset),
                    ff64(baseline + offset),
                    scale,
                );
                sink.set_color(Some(saved));
                color = saved;
            }
        }
        paint_glyph(sink, glyph, x, baseline, scale);
        if cursor_visible && cursor.is_some_and(|c| c.position == count) {
            if let Some(glyph) = cursor_glyph {
                paint_glyph(sink, glyph, x, baseline, scale);
            }
        }
        x = ff64(x + ff64(ff64(glyph.metrics.x_skip as f64 * scale as f64) + if cursor.is_none() { ff64(options.adjust as f64) } else { 0.0 }));
        count += 1;
        i += 1;
    }
    if cursor_visible && cursor.is_some_and(|c| c.position == maximum) {
        if let Some(glyph) = cursor_glyph {
            paint_glyph(sink, glyph, x, ff64(options.y), scale);
        }
    }
    sink.set_color(None);
}

/// `textPaint` in `src/text/q3-font.ts`.
pub fn text_paint(
    sink: &mut TextCommandSink,
    fonts: &FontSet,
    options: &TextPaintOptions,
) {
    paint_text(sink, fonts, options, None);
}

/// `textPaintWithCursor` in `src/text/q3-font.ts`.
pub fn text_paint_with_cursor(
    sink: &mut TextCommandSink,
    fonts: &FontSet,
    options: &TextPaintOptions,
    cursor: TextCursor,
) {
    let options = TextPaintOptions { adjust: 0.0, ..options.clone() };
    paint_text(sink, fonts, &options, Some(cursor));
}

/// `textPaintLimit` in `src/text/q3-font.ts`: paints until the next
/// glyph would cross `max_x`; returns the pen x (0 when clipped).
pub fn text_paint_limit(
    sink: &mut TextCommandSink,
    fonts: &FontSet,
    x: f64,
    y: f64,
    scale: f32,
    color: Color4,
    text: &str,
    adjust: f32,
    limit: i32,
    max_x: f64,
) -> f64 {
    let text = byte_text(text);
    let cgame_fonts = FontSet {
        small: fonts.small.clone(),
        normal: fonts.normal.clone(),
        big: fonts.big.clone(),
        profile: "cgame".to_string(),
        small_threshold: fonts.small_threshold,
        big_threshold: fonts.big_threshold,
    };
    let font = {
        let s = scale as f64;
        if f(s) <= f(cgame_fonts.small_threshold as f64) {
            &cgame_fonts.small
        } else if f(s) > f(cgame_fonts.big_threshold as f64) {
            &cgame_fonts.big
        } else {
            &cgame_fonts.normal
        }
    };
    let use_scale = f(f(scale as f64) * font.glyph_scale as f64) as f32;
    let maximum = if limit > 0 {
        (text.len() as i32).min(limit.max(0))
    } else {
        text.len() as i32
    };
    let mut pen = ff64(x);
    let mut result = ff64(max_x);
    let mut count = 0i32;
    sink.set_color(Some(color));
    let mut i = 0usize;
    while i < text.len() && count < maximum {
        if escape_at(&text, i) {
            let code = text.as_bytes()[i + 1];
            sink.set_color(Some(Color4 {
                r: escape_color(code, color.a)[0],
                g: escape_color(code, color.a)[1],
                b: escape_color(code, color.a)[2],
                a: escape_color(code, color.a)[3],
            }));
            i += 2;
            continue;
        }
        let slice = text[i..].to_string();
        let width = text_width(&cgame_fonts, &slice, use_scale, 1);
        if ff64(width as f64 + pen) > ff64(max_x) {
            result = 0.0;
            break;
        }
        let glyph = glyph_at(font, text.as_bytes()[i] as usize);
        paint_glyph(sink, glyph, pen, ff64(y), use_scale);
        pen = ff64(pen + ff64(ff64(glyph.metrics.x_skip as f64 * use_scale as f64) + ff64(adjust as f64)));
        result = pen;
        count += 1;
        i += 1;
    }
    sink.set_color(None);
    result
}
