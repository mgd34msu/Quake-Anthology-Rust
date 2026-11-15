// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 proportional/banner text metrics.
//! Pure core of `src/text/q3-font.ts`: the `PROP_ASCII`, `PROP_END`,
//! and `BANNER` atlas tables plus the width estimators. The Draw2D
//! passes that paint these metrics stay host-side.

/// Atlas metric: (x, y, width).
pub type AtlasMetric = (i32, i32, i32);

/// Invalid metric (width -1).
pub const INVALID_METRIC: AtlasMetric = (0, 0, -1);

/// Proportional ASCII metrics for codes 32..=122.
pub const PROP_ASCII: &[AtlasMetric] = &[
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

/// Proportional metrics for codes 123..=126.
pub const PROP_END: &[AtlasMetric] = &[(153, 152, 13), (11, 181, 5), (180, 152, 13), (79, 93, 17)];

/// Banner metrics for `A`..=`Z`.
pub const BANNER: &[AtlasMetric] = &[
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

/// `propMetric`: proportional metric for a code (7-bit, lowercase folds up).
pub fn prop_metric(code: i64) -> Result<AtlasMetric, String> {
    let mut ch = (code & 127) as i64;
    if ch < 32 || ch == 127 {
        return Ok(INVALID_METRIC);
    }
    if (97..=122).contains(&ch) {
        ch -= 32;
    }
    let metric = if ch >= 123 {
        PROP_END.get((ch - 123) as usize)
    } else {
        PROP_ASCII.get((ch - 32) as usize)
    };
    metric.copied().ok_or_else(|| "Invalid proportional glyph index".to_string())
}

/// `bannerMetric`: banner metric for a code.
pub fn banner_metric(code: i64) -> Result<AtlasMetric, String> {
    BANNER
        .get((code - 65) as usize)
        .copied()
        .ok_or_else(|| "Invalid banner glyph index".to_string())
}

fn byte_text(text: &str) -> Result<String, String> {
    let text = match text.find('\0') {
        Some(end) => &text[..end],
        None => text,
    };
    if text.chars().any(|c| (c as u32) > 255) {
        return Err("Quake text requires an 8-bit source string".to_string());
    }
    Ok(text.to_string())
}

/// `proportionalStringWidth`.
pub fn proportional_string_width(input: &str) -> Result<i32, String> {
    let text = byte_text(input)?;
    let mut width = 0i32;
    for c in text.chars() {
        let metric = prop_metric(c as i64)?;
        if metric.2 != -1 {
            width += metric.2 + 3;
        }
    }
    Ok(width - 3)
}

/// `bannerStringWidth`.
pub fn banner_string_width(input: &str) -> Result<i32, String> {
    let text = byte_text(input)?;
    let mut width = 0i32;
    for c in text.chars() {
        let ch = c as i64;
        if ch == 32 {
            width += 12;
        } else if (65..=90).contains(&ch) {
            width += banner_metric(ch)?.2 + 4;
        }
    }
    Ok(width - 4)
}

/// UI alignment styles.
pub const UI_LEFT: i32 = 0;
pub const UI_CENTER: i32 = 1;
pub const UI_RIGHT: i32 = 2;
pub const UI_SMALLFONT: i32 = 0x10;
pub const UI_GIANTFONT: i32 = 0x40;
/// UI effect styles.
pub const UI_DROPSHADOW: i32 = 0x800;
pub const UI_BLINK: i32 = 0x1000;
pub const UI_INVERSE: i32 = 0x2000;
pub const UI_PULSE: i32 = 0x4000;

/// `alignedX`: trunc x then subtract half width (center) or width (right).
pub fn aligned_x(x: f64, width: f64, style: i32) -> i64 {
    let x = x.trunc() as i64;
    match style & 7 {
        1 => x - (width.trunc() as i64) / 2,
        2 => x - width.trunc() as i64,
        _ => x,
    }
}

/// `pulse`: binary32 pulse in ~[0, 1].
pub fn pulse(time: i64) -> Result<f32, String> {
    if time < -2147483648 || time > 2147483647 {
        return Err("Font pulse time requires a signed int32".to_string());
    }
    let ticks = ((time / 75) as f32).trunc();
    let sine = ticks.sin();
    let mid = (0.5f32 * sine) + 0.5f32;
    Ok(mid)
}

/// Whether the blink gate culls the string.
pub fn blink_culled(style: i32, time: f64) -> bool {
    (style & UI_BLINK) != 0 && (time.trunc() as i64 / 200 & 1) != 0
}

/// Fixed-grid cell width for a style.
pub fn fixed_width(style: i32) -> i32 {
    if (style & UI_SMALLFONT) != 0 {
        8
    } else if (style & UI_GIANTFONT) != 0 {
        32
    } else {
        16
    }
}

/// Fixed-grid cell height for a style.
pub fn fixed_height(style: i32) -> i32 {
    if (style & UI_GIANTFONT) != 0 && (style & UI_SMALLFONT) == 0 {
        48
    } else {
        16
    }
}

/// `selectFont` kernel: 0 small, 1 normal, 2 big.
pub fn select_font(scale: f64, small_threshold: f64, big_threshold: f64, profile: &str) -> Result<usize, String> {
    if !scale.is_finite() {
        return Err("Non-finite text scale".to_string());
    }
    let scale = scale as f32;
    if scale <= small_threshold as f32 {
        return Ok(0);
    }
    let big = if profile == "ui" {
        scale >= big_threshold as f32
    } else {
        scale > big_threshold as f32
    };
    Ok(if big { 2 } else { 1 })
}

fn escape_at(bytes: &[u8], index: usize) -> bool {
    bytes[index] == 94 && index + 1 < bytes.len() && bytes[index + 1] != 94
}

/// `textMetric` kernel over one font's glyph tables.
pub fn text_metric(
    input: &str,
    scale: f64,
    glyph_scale: f64,
    heights: &[i32],
    x_skips: &[i32],
    limit: i64,
    height: bool,
) -> Result<i64, String> {
    let text = byte_text(input)?;
    let bytes: Vec<u8> = text.bytes().collect();
    let use_scale = (scale as f32 * glyph_scale as f32) as f32;
    let maximum = if limit > 0 {
        std::cmp::min(bytes.len() as i64, limit)
    } else {
        bytes.len() as i64
    };
    let mut value = 0f32;
    let mut count = 0i64;
    let mut i = 0usize;
    while i < bytes.len() && count < maximum {
        if escape_at(&bytes, i) {
            i += 1;
            continue;
        }
        let code = bytes[i] as usize;
        let glyph_height = heights.get(code).copied().ok_or_else(|| format!("Missing font glyph {code}"))?;
        let glyph_skip = x_skips.get(code).copied().ok_or_else(|| format!("Missing font glyph {code}"))?;
        value = if height {
            value.max(glyph_height as f32)
        } else {
            value + glyph_skip as f32
        };
        count += 1;
        i += 1;
    }
    Ok((value * use_scale) as i64)
}

/// `textWidth`.
pub fn text_width(input: &str, scale: f64, glyph_scale: f64, heights: &[i32], x_skips: &[i32], limit: i64) -> Result<i64, String> {
    text_metric(input, scale, glyph_scale, heights, x_skips, limit, false)
}

/// `textHeight`.
pub fn text_height(input: &str, scale: f64, glyph_scale: f64, heights: &[i32], x_skips: &[i32], limit: i64) -> Result<i64, String> {
    text_metric(input, scale, glyph_scale, heights, x_skips, limit, true)
}

#[cfg(test)]
mod q3_metrics_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(PROP_ASCII.len(), 65);
        assert_eq!(PROP_END.len(), 4);
        assert_eq!(BANNER.len(), 26);
        assert_eq!(INVALID_METRIC, (0, 0, -1));
    }

    #[test]
    fn metrics() {
        assert_eq!(prop_metric(65), Ok((5, 4, 18)));
        assert_eq!(prop_metric(97), prop_metric(65));
        assert_eq!(prop_metric(32), Ok((0, 0, 8)));
        assert_eq!(prop_metric(31), Ok(INVALID_METRIC));
        assert_eq!(prop_metric(127), Ok(INVALID_METRIC));
        assert_eq!(banner_metric(65), Ok((11, 12, 33)));
        assert!(banner_metric(64).is_err());
        assert!(banner_metric(91).is_err());
    }

    #[test]
    fn styles_and_pulse() {
        assert_eq!((UI_LEFT, UI_CENTER, UI_RIGHT), (0, 1, 2));
        assert_eq!((UI_SMALLFONT, UI_GIANTFONT), (0x10, 0x40));
        assert_eq!((UI_DROPSHADOW, UI_BLINK, UI_INVERSE, UI_PULSE), (0x800, 0x1000, 0x2000, 0x4000));
        assert_eq!(aligned_x(100.9, 40.0, UI_CENTER), 80);
        assert_eq!(aligned_x(100.0, 40.0, UI_RIGHT), 60);
        assert_eq!(aligned_x(100.0, 40.0, UI_LEFT), 100);
        assert!(blink_culled(UI_BLINK, 200.0));
        assert!(!blink_culled(UI_BLINK, 0.0));
        assert!(!blink_culled(0, 200.0));
        assert_eq!(fixed_width(UI_SMALLFONT), 8);
        assert_eq!(fixed_width(UI_GIANTFONT), 32);
        assert_eq!(fixed_width(0), 16);
        assert_eq!(fixed_height(UI_GIANTFONT), 48);
        assert_eq!(fixed_height(UI_GIANTFONT | UI_SMALLFONT), 16);
        let p = pulse(0).unwrap();
        assert!((p - 0.5).abs() < 1e-6);
        assert!(pulse(3_000_000_000).is_err());
    }

    #[test]
    fn selection_and_metric() {
        assert_eq!(select_font(0.5, 0.75, 1.5, "ui"), Ok(0));
        assert_eq!(select_font(1.0, 0.75, 1.5, "ui"), Ok(1));
        assert_eq!(select_font(1.5, 0.75, 1.5, "ui"), Ok(2));
        assert_eq!(select_font(1.5, 0.75, 1.5, "cgame"), Ok(1));
        assert!(select_font(f64::INFINITY, 0.75, 1.5, "ui").is_err());
        let heights: Vec<i32> = (0..256).map(|c| if c == 65 { 20 } else { 10 }).collect();
        let skips: Vec<i32> = (0..256).map(|c| if c == 65 { 12 } else { 8 }).collect();
        assert_eq!(text_width("A", 1.0, 1.0, &heights, &skips, 0), Ok(12));
        assert_eq!(text_height("A", 1.0, 1.0, &heights, &skips, 0), Ok(20));
        assert_eq!(text_width("^A", 1.0, 1.0, &heights, &skips, 0), Ok(12));
        assert_eq!(text_width("AA", 1.0, 1.0, &heights, &skips, 1), Ok(12));
    }

    #[test]
    fn widths() {
        assert_eq!(proportional_string_width("A"), Ok(18));
        assert_eq!(banner_string_width("A"), Ok(33));
        assert_eq!(banner_string_width(" "), Ok(8));
        assert!(proportional_string_width("Ā").is_err());
    }
}
