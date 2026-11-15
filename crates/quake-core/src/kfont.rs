// NEEDS-LIB-REGISTRATION: add `pub mod kfont;` to crates/quake-core/src/lib.rs (orchestrator step).
// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake rerelease kfont glyph tables.
//! Port of `src/text/kfont.ts` (`ParseKfont`, `SCR_KFontLookup`,
//! `kfontGlyph`) onto the existing Q2 legacy token parser
//! ([`crate::common_parse::parse_q2_token`]).
//!
//! A kfont descriptor names one texture token and a `mapchar` block
//! of `codepoint x y w h` entries. The glyph rectangle (`x`, `y`,
//! `w`, `h`) is in texture pixels; glyphs with `w == 0` count as
//! absent at lookup time, exactly like the TS.

use std::collections::HashMap;

use crate::common_parse::{parse_q2_token, LegacyParseState};

/// First ASCII codepoint with a rectatable cell (space).
pub const KFONT_ASCII_MIN: i64 = 32;
/// Last ASCII codepoint with a rectatable cell (tilde).
pub const KFONT_ASCII_MAX: i64 = 126;

/// One glyph rectangle in texture pixels (`KfontCharT`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KfontChar {
    /// Left pixel.
    pub x: i64,
    /// Top pixel.
    pub y: i64,
    /// Width in pixels; `0` means absent.
    pub w: i64,
    /// Height in pixels.
    pub h: i64,
    /// Whether the glyph carries its own color (vs. tinted by the
    /// caller). Always `false` from this parser.
    pub color: bool,
}

/// A parsed kfont descriptor (`ParsedKfontT`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedKfont {
    /// Texture token named by the `texture` line.
    pub texture_token: String,
    /// ASCII cells for codepoints 32..=126 (length 95).
    pub chars: Vec<Option<KfontChar>>,
    /// Every mapped codepoint (including non-ASCII).
    pub glyphs: HashMap<i64, KfontChar>,
    /// Tallest glyph height seen (the font's line height).
    pub line_height: i64,
}

/// A live kfont font face (`KfontT`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KfontFont {
    /// Texture picture name.
    pub pic: String,
    /// ASCII cells for codepoints 32..=126 (length 95).
    pub chars: Vec<Option<KfontChar>>,
    /// Every mapped codepoint (including non-ASCII).
    pub glyphs: HashMap<i64, KfontChar>,
    /// Font line height in pixels.
    pub line_height: i64,
}

/// `parseInt(token, 10)`: leading optional sign plus at least one
/// decimal digit. `None` mirrors `NaN`, so truncated entries fail
/// closed instead of silently mapping to `0`.
fn parse_int(token: &str) -> Option<i64> {
    let token = token.as_bytes();
    let mut index = 0usize;
    if token.first() == Some(&b'-') || token.first() == Some(&b'+') {
        index = 1;
    }
    let mut digits = 0usize;
    while token.get(index).is_some_and(|byte| byte.is_ascii_digit()) {
        index += 1;
        digits += 1;
    }
    if digits == 0 {
        return None;
    }
    token[..index].iter().map(|byte| *byte as char).collect::<String>().parse().ok()
}

/// `ParseKfont`: parses one kfont descriptor. Returns `None` on a
/// malformed `mapchar` entry or a missing `texture` line.
pub fn parse_kfont(text: &str) -> Option<ParsedKfont> {
    let mut state = LegacyParseState::new(text);
    let mut texture_token: Option<String> = None;
    let mut chars: Vec<Option<KfontChar>> = vec![None; 95];
    let mut glyphs: HashMap<i64, KfontChar> = HashMap::new();
    let mut line_height = 0i64;
    loop {
        let token = parse_q2_token(&mut state);
        if token.is_empty() {
            break;
        }
        if token == "texture" {
            texture_token = Some(parse_q2_token(&mut state));
        } else if token == "unicode" {
            // Marker only; the block itself is entered as `mapchar`.
        } else if token == "mapchar" {
            parse_q2_token(&mut state); // block name
            loop {
                let entry = parse_q2_token(&mut state);
                if entry == "}" || entry.is_empty() {
                    break;
                }
                let codepoint = parse_int(&entry)?;
                let x = parse_int(&parse_q2_token(&mut state))?;
                let y = parse_int(&parse_q2_token(&mut state))?;
                let w = parse_int(&parse_q2_token(&mut state))?;
                let h = parse_int(&parse_q2_token(&mut state))?;
                parse_q2_token(&mut state); // trailing field
                let glyph = KfontChar { x, y, w, h, color: false };
                glyphs.insert(codepoint, glyph);
                if h > line_height {
                    line_height = h;
                }
                let index = codepoint - KFONT_ASCII_MIN;
                if (0..95).contains(&index) {
                    chars[index as usize] = Some(glyph);
                }
            }
        }
    }
    let texture_token = texture_token?;
    Some(ParsedKfont { texture_token, chars, glyphs, line_height })
}

/// `SCR_KFontLookup`: the ASCII-cell lookup. `None` for
/// out-of-range codepoints and zero-width glyphs.
pub fn scr_kfont_lookup(font: &KfontFont, codepoint: i64) -> Option<KfontChar> {
    let index = codepoint - KFONT_ASCII_MIN;
    if !(0..95).contains(&index) {
        return None;
    }
    let glyph = font.chars[index as usize]?;
    if glyph.w == 0 {
        return None;
    }
    Some(glyph)
}

/// `kfontGlyph`: the full-codepoint lookup over the glyph map.
pub fn kfont_glyph(font: &KfontFont, codepoint: i64) -> Option<KfontChar> {
    let glyph = *font.glyphs.get(&codepoint)?;
    if glyph.w == 0 {
        return None;
    }
    Some(glyph)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "texture gfx/conchars.png\nunicode\nmapchar main {\n65 0 0 8 12 color\n66 8 0 8 12 color\n8364 16 0 16 12 color\n}\n";

    #[test]
    fn parses_texture_and_glyphs() {
        let parsed = parse_kfont(SAMPLE).expect("valid kfont");
        assert_eq!(parsed.texture_token, "gfx/conchars.png");
        assert_eq!(parsed.line_height, 12);
        assert_eq!(parsed.chars.len(), 95);
        assert_eq!(parsed.chars[(65 - KFONT_ASCII_MIN) as usize], Some(KfontChar { x: 0, y: 0, w: 8, h: 12, color: false }));
        assert_eq!(parsed.glyphs.get(&8364), Some(&KfontChar { x: 16, y: 0, w: 16, h: 12, color: false }));
    }

    #[test]
    fn lookups_agree() {
        let parsed = parse_kfont(SAMPLE).expect("valid kfont");
        let font = KfontFont {
            pic: parsed.texture_token.clone(),
            chars: parsed.chars.clone(),
            glyphs: parsed.glyphs.clone(),
            line_height: parsed.line_height,
        };
        assert_eq!(scr_kfont_lookup(&font, 66).map(|glyph| glyph.x), Some(8));
        assert_eq!(kfont_glyph(&font, 8364).map(|glyph| glyph.w), Some(16));
        assert_eq!(scr_kfont_lookup(&font, 31), None);
        assert_eq!(scr_kfont_lookup(&font, 200), None);
        assert_eq!(kfont_glyph(&font, 67), None);
    }

    #[test]
    fn rejects_malformed_and_missing_texture() {
        assert_eq!(parse_kfont("mapchar m {\n65 0 0 8 12 color\n}\n"), None);
        assert_eq!(parse_kfont("texture t.png\nmapchar m {\n65 nope 0 8 12 color\n}\n"), None);
    }
}
