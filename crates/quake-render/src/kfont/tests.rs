// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

mod kfont_goldens;
use kfont_goldens::EXPECTED;

const FONT: &str = "texture \"fonts/conchars.png\"\nunicode\nmapchar {\n  32 0 0 8 8 0\n  65 1 0 10 12 0\n  66 20 0 6 4 0\n  200 5 5 7 9 0\n}\n";

fn as_font(parsed: &ParsedKfont) -> Kfont {
    Kfont {
        pic: parsed.texture_token.clone(),
        chars: parsed.chars.clone(),
        glyphs: parsed.glyphs.clone(),
        line_height: parsed.line_height,
    }
}

fn fmt_glyph(g: &Option<KfontChar>) -> String {
    match g {
        Some(g) => format!("{},{},{},{}", g.x, g.y, g.w, g.h),
        None => "-".to_string(),
    }
}

fn fmt_json(g: &Option<KfontChar>) -> String {
    match g {
        Some(g) => format!(
            "{{\"x\":{},\"y\":{},\"w\":{},\"h\":{}}}",
            g.x, g.y, g.w, g.h
        ),
        None => "null".to_string(),
    }
}

#[test]
fn golden_parse() {
    let parsed = parse_kfont(FONT).unwrap();
    assert_eq!(
        format!(
            "meta|{}:{}:{}:{}",
            parsed.texture_token,
            parsed.line_height,
            parsed.glyphs.len(),
            parsed.chars.len()
        ),
        EXPECTED[0]
    );
    assert_eq!(
        format!(
            "glyphs|{}",
            parsed
                .glyphs
                .iter()
                .map(|(c, g)| format!("{c}:{}", fmt_glyph(&Some(*g))))
                .collect::<Vec<_>>()
                .join(";")
        ),
        EXPECTED[1]
    );
    assert_eq!(
        format!(
            "chars|{}",
            parsed
                .chars
                .iter()
                .enumerate()
                .map(|(i, c)| match c {
                    Some(g) => format!(
                        "{}:{},{},{},{}",
                        i as i64 + KFONT_ASCII_MIN,
                        g.x,
                        g.y,
                        g.w,
                        g.h
                    ),
                    None => "-".to_string(),
                })
                .collect::<Vec<_>>()
                .join(";")
        ),
        EXPECTED[2]
    );
    let font = as_font(&parsed);
    assert_eq!(
        format!("lookup|{}", fmt_json(&scr_kfont_lookup(&font, 65))),
        EXPECTED[3]
    );
    assert_eq!(
        format!("lookup-miss|{}", fmt_json(&scr_kfont_lookup(&font, 90))),
        EXPECTED[4]
    );
    assert_eq!(
        format!("lookup-space|{}", fmt_json(&scr_kfont_lookup(&font, 32))),
        EXPECTED[5]
    );
    assert_eq!(
        format!("glyph|{}", fmt_glyph(&kfont_glyph(&font, 200))),
        "glyph|5,5,7,9"
    );
    assert!(parse_kfont("mapchar { 65 0 0 1 1 }").is_none());
    assert!(parse_kfont("").is_none());
    assert_eq!("nope|null", EXPECTED[6]);
    assert_eq!("empty|null", EXPECTED[7]);
}
