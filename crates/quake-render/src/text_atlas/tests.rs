// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::resources::{RendererImage, RendererResourceOwner};
use std::rc::Rc;

mod atlas_goldens;
use atlas_goldens::EXPECTED;

fn fmt15(v: f64) -> String {
    if v == 0.0 {
        return "0.00000000000000".to_string();
    }
    let neg = v < 0.0;
    let a = v.abs();
    let s = format!("{a:.40e}");
    let (mant, exp_s) = s.split_once('e').unwrap();
    let exp: i32 = exp_s.parse().unwrap();
    let digits: Vec<u8> = mant
        .bytes()
        .filter(|b| b.is_ascii_digit())
        .map(|b| b - b'0')
        .collect();
    let keep = 15;
    let mut k: Vec<u8> = digits.iter().take(keep).map(|d| *d).collect();
    let next = digits.get(keep).copied().unwrap_or(0);
    let rest_nonzero = digits.iter().skip(keep + 1).any(|d| *d != 0);
    if next > 5
        || (next == 5 && rest_nonzero)
        || (next == 5 && !rest_nonzero && k.last().map(|l| l % 2 == 0).unwrap_or(false))
    {
        let mut carry = 1i32;
        for p in (0..k.len()).rev() {
            let d = k[p] as i32 + carry;
            k[p] = (d % 10) as u8;
            carry = d / 10;
        }
        if carry > 0 {
            k.insert(0, carry as u8);
        }
    }
    let use_exp = exp >= 15 || exp < -6;
    let mut s2 = String::new();
    if neg {
        s2.push('-');
    }
    if use_exp {
        s2.push(char::from_digit(k[0] as u32, 10).unwrap());
        s2.push('.');
        for d in &k[1..] {
            s2.push(char::from_digit(*d as u32, 10).unwrap());
        }
        s2.push('e');
        s2.push_str(&format!("{}{}", if exp < 0 { "-" } else { "+" }, exp.abs()));
    } else if exp >= 0 {
        let e = exp as usize;
        let int_digits = e + 1;
        for i in 0..int_digits {
            s2.push(if i < k.len() {
                char::from_digit(k[i] as u32, 10).unwrap()
            } else {
                '0'
            });
        }
        s2.push('.');
        for i in 0..(15 - int_digits) {
            s2.push(if int_digits + i < k.len() {
                char::from_digit(k[int_digits + i] as u32, 10).unwrap()
            } else {
                '0'
            });
        }
    } else {
        s2.push_str("0.");
        for _ in 0..(-exp - 1) {
            s2.push('0');
        }
        for d in &k {
            s2.push(char::from_digit(*d as u32, 10).unwrap());
        }
    }
    s2
}

fn n(v: f64) -> String {
    fmt15(v)
}

fn image(width: usize, height: usize) -> Rc<RendererImage> {
    Rc::new(RendererImage {
        owner: Rc::new(RendererResourceOwner {
            session: quake_contracts::create_identity_owner("text-atlas-test")
                .session()
                .clone(),
            generation: 0,
        }),
        ordinal: 0,
        source: crate::resources::RendererImageSource::Generated {
            name: "test".to_string(),
        },
        width,
        height,
    })
}

#[test]
fn golden_charset() {
    let atlas = classic_charset(image(256, 256), "conchars", true).unwrap();
    assert_eq!(
        format!(
            "meta|{}:{}:{}:{}",
            "classic",
            atlas.name,
            atlas.line_height,
            atlas.glyphs.len()
        ),
        EXPECTED[0]
    );
    let g = atlas.glyphs[&65];
    assert_eq!(
        format!(
            "g65|{},{},{},{},{},{}",
            g.x, g.y, g.width, g.height, g.advance, g.color
        ),
        EXPECTED[1]
    );
    let g3 = atlas.glyphs[&3];
    assert_eq!(format!("g3|{},{}", g3.x, g3.y), EXPECTED[2]);
    let tinted = classic_charset(image(256, 256), "conchars", false).unwrap();
    assert_eq!(format!("tint-g|{}", tinted.glyphs[&65].color), EXPECTED[3]);
    assert_eq!(
        format!(
            "bad|{}",
            classic_charset(image(250, 256), "conchars", true).unwrap_err()
        ),
        EXPECTED[4]
    );
}

#[test]
fn golden_resolve() {
    let classic = Rc::new(classic_charset(image(256, 256), "conchars", true).unwrap());
    let sel = TextFontSelection::Classic {
        classic: classic.clone(),
        unicode: None,
    };
    for (i, &code) in [65, 32, 200, 65 + 16384].iter().enumerate() {
        let g = resolve_text_glyph(&sel, code, false).unwrap();
        assert_eq!(
            format!(
                "res{}|{}:{}:{},{}",
                code, g.codepoint, g.visible, g.glyph.x, g.glyph.y
            ),
            EXPECTED[5 + i]
        );
    }
    let alt = resolve_text_glyph(&sel, 65, true).unwrap();
    assert_eq!(
        format!(
            "alt|{}:{}:{},{}",
            alt.codepoint, alt.visible, alt.glyph.x, alt.glyph.y
        ),
        EXPECTED[9]
    );
    let g = resolve_text_glyph(&sel, 65, false).unwrap();
    let uv = glyph_uv(&g);
    assert_eq!(
        format!("uv|{},{},{},{}", n(uv.s), n(uv.t), n(uv.s2), n(uv.t2)),
        EXPECTED[10]
    );
    let unicode = Rc::new(classic_charset(image(16384, 16), "uni", true).unwrap());
    let usel = TextFontSelection::Classic {
        classic: classic.clone(),
        unicode: Some(unicode),
    };
    let ug = resolve_text_glyph(&usel, 16384, false).unwrap();
    assert_eq!(format!("uni|{}:{}", ug.codepoint, ug.visible), EXPECTED[11]);
    let miss = resolve_text_glyph(&usel, 999999, false).unwrap();
    assert_eq!(
        format!("miss|{}:{}", miss.codepoint, miss.visible),
        EXPECTED[12]
    );
    assert_eq!(
        format!(
            "cps|{}",
            text_codepoints("aA a")
                .iter()
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ),
        EXPECTED[13]
    );
}
