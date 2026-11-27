// SPDX-License-Identifier: GPL-2.0-or-later
//! Kfont definitions (port of `src/text/kfont.ts`).
use quake_core::common_parse::{parse_q2_token, LegacyParseState};
use std::collections::BTreeMap;

pub const KFONT_ASCII_MIN: i64 = 32;
pub const KFONT_ASCII_MAX: i64 = 126;
const KFONT_NUM_CHARS: i64 = KFONT_ASCII_MAX - KFONT_ASCII_MIN + 1;

/// `KfontCharT` in `text/kfont.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KfontChar {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub color: Option<bool>,
}

/// `ParsedKfontT` in `text/kfont.ts`.
#[derive(Clone, Debug)]
pub struct ParsedKfont {
    pub texture_token: String,
    pub chars: Vec<Option<KfontChar>>,
    pub glyphs: BTreeMap<i64, KfontChar>,
    pub line_height: i64,
}

/// `ParseKfont` in `text/kfont.ts`.
pub fn parse_kfont(text: &str) -> Option<ParsedKfont> {
    let mut state = LegacyParseState::new(text);
    let mut texture_token: Option<String> = None;
    let mut chars: Vec<Option<KfontChar>> = vec![None; KFONT_NUM_CHARS as usize];
    let mut glyphs: BTreeMap<i64, KfontChar> = BTreeMap::new();
    let mut line_height: i64 = 0;
    loop {
        let token = parse_q2_token(&mut state);
        if token.is_empty() {
            break;
        }
        if token == "texture" {
            texture_token = Some(parse_q2_token(&mut state));
        } else if token == "unicode" {
        } else if token == "mapchar" {
            parse_q2_token(&mut state);
            loop {
                let entry_token = parse_q2_token(&mut state);
                if entry_token == "}" || entry_token.is_empty() {
                    break;
                }
                let codepoint = parse_int(&entry_token);
                let x = parse_int(&parse_q2_token(&mut state));
                let y = parse_int(&parse_q2_token(&mut state));
                let w = parse_int(&parse_q2_token(&mut state));
                let h = parse_int(&parse_q2_token(&mut state));
                parse_q2_token(&mut state);
                if ![codepoint, x, y, w, h].iter().all(|v| v.is_finite()) {
                    return None;
                }
                let glyph = KfontChar {
                    x,
                    y,
                    w,
                    h,
                    color: None,
                };
                glyphs.insert(codepoint as i64, glyph);
                if h as i64 > line_height {
                    line_height = h as i64;
                }
                let index = codepoint as i64 - KFONT_ASCII_MIN;
                if (0..KFONT_NUM_CHARS).contains(&index) {
                    chars[index as usize] = Some(glyph);
                }
            }
        }
    }
    Some(ParsedKfont {
        texture_token: texture_token?,
        chars,
        glyphs,
        line_height,
    })
}

fn parse_int(token: &str) -> f64 {
    // JS `parseInt(token, 10)`: leading whitespace/sign/digits.
    let trimmed = token.trim_start();
    let bytes = trimmed.bytes();
    let mut digits = String::new();
    for b in bytes {
        if (b.is_ascii_digit() && digits.len() < 18)
            || (digits.is_empty() && (b == b'-' || b == b'+'))
        {
            digits.push(b as char);
        } else {
            break;
        }
    }
    if digits.is_empty() || digits == "-" || digits == "+" {
        f64::NAN
    } else {
        digits.parse::<f64>().unwrap_or(f64::NAN)
    }
}

/// `KfontT` lookup tables.
#[derive(Clone, Debug)]
pub struct Kfont {
    pub pic: String,
    pub chars: Vec<Option<KfontChar>>,
    pub glyphs: BTreeMap<i64, KfontChar>,
    pub line_height: i64,
}

/// `SCR_KFontLookup` in `text/kfont.ts`.
pub fn scr_kfont_lookup(font: &Kfont, codepoint: i64) -> Option<KfontChar> {
    let index = codepoint - KFONT_ASCII_MIN;
    if (0..KFONT_NUM_CHARS).contains(&index) {
        if let Some(Some(ch)) = font.chars.get(index as usize).copied() {
            if ch.w != 0.0 {
                return Some(ch);
            }
        }
    }
    kfont_glyph(font, codepoint)
}

/// `kfontGlyph` in `text/kfont.ts`.
pub fn kfont_glyph(font: &Kfont, codepoint: i64) -> Option<KfontChar> {
    let ch = font.glyphs.get(&codepoint).copied()?;
    if ch.w == 0.0 {
        return None;
    }
    Some(ch)
}
