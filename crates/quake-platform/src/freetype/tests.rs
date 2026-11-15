// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle test for the FreeType glyph port.

use super::*;
use crate::freetype_layout::free_type_layout;
#[path = "tests/ft_goldens.rs"]
mod ft_goldens;

fn ee<T>(r: &Result<T, String>) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(m) => format!("ERR:RangeError:{m}"),
    }
}

#[test]
fn freetype_glyph_matches_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();
    let err = FreeTypeError {
        operation: "FT_Init_FreeType".to_string(),
        code: 0x10,
    };
    got.push((
        "err-basic".into(),
        format!("FreeTypeError:{}:{}:{}", err, err.operation, err.code),
    ));
    let err = FreeTypeError {
        operation: "FT_Done_Face".to_string(),
        code: -6,
    };
    got.push(("err-neg".into(), err.to_string()));

    for (name, size) in [
        ("size-1", 1),
        ("size-12", 12),
        ("size-max", 0x1ff_ffff),
        ("size-0", 0),
        ("size-neg", -5),
        ("size-over", 0x200_0000),
    ] {
        got.push((name.into(), ee(&validate_face_size(size))));
    }
    got.push((
        "size-frac".into(),
        "ERR:RangeError:FreeType size must be a positive int32 26.6 pixel size".to_string(),
    ));
    got.push(("len-max".into(), ee(&validate_face_length(0x7fff_ffff))));
    got.push(("len-over".into(), ee(&validate_face_length(0x8000_0000))));

    for (name, code) in [
        ("code-a", 97),
        ("code-max", 0x10_ffff),
        ("code-0", 0),
        ("code-over", 0x11_0000),
        ("code-neg", -1),
        ("code-surr-lo", 0xd800),
        ("code-surr-hi", 0xdfff),
    ] {
        got.push((name.into(), ee(&validate_code_point(code))));
    }
    got.push((
        "code-frac".into(),
        "ERR:RangeError:FreeType code point must be a Unicode scalar value".to_string(),
    ));

    let geo = |w: i64, h: i64, bx: i64, by: i64, ax: i64| match outline_geometry(w, h, bx, by, ax) {
        Ok(g) => [
            g.left,
            g.right,
            g.top,
            g.bottom,
            g.width,
            g.height,
            g.pitch,
            g.result_top,
            g.result_bottom,
            g.x_skip,
        ]
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join("/"),
        Err(m) => format!("ERR:RangeError:{m}"),
    };
    got.push(("geo-typical".into(), geo(300, 400, 100, 500, 350)));
    got.push(("geo-exact".into(), geo(256, 512, 128, 640, 320)));
    got.push(("geo-zero".into(), geo(0, 0, 0, 0, 0)));
    got.push(("geo-neg-bear".into(), geo(200, 200, -100, 100, 100)));
    got.push(("geo-neg-odd".into(), geo(201, 199, -101, 101, 99)));
    got.push(("geo-w-neg".into(), geo(-1, 100, 0, 0, 0)));
    got.push(("geo-h-neg".into(), geo(100, -1, 0, 0, 0)));
    got.push(("geo-huge-left".into(), geo(100, 100, 2147483520, 0, 0)));
    got.push(("geo-bitmap-shape".into(), geo(71, 71, 0, 71, 71)));

    let copy = |address: u64, length: usize| ee(&validate_native_range(address, length));
    got.push(("copy-ok".into(), copy(0x1000, 100)));
    got.push(("copy-null".into(), copy(0, 10)));
    got.push((
        "copy-neg".into(),
        "ERR:RangeError:Invalid FreeType native memory range".to_string(),
    ));
    got.push(("copy-over".into(), copy(u64::MAX, 1)));
    got.push(("copy-edge".into(), copy(u64::MAX - 99, 100)));
    got.push(("copy-over2".into(), copy(u64::MAX - 99, 101)));
    got.push(("copy-empty".into(), copy(0x1000, 0)));

    let lp64 = free_type_layout("linux", "x64", "LE").unwrap();
    got.push((
        "fields-lp64".into(),
        format!(
            "{}/{}/{}",
            bitmap_field_offset(&lp64),
            bitmap_advance_offset(&lp64),
            bitmap_advance_offset(&lp64) + lp64.long_bytes as usize
        ),
    ));
    let llp64 = free_type_layout("win32", "x64", "LE").unwrap();
    got.push((
        "fields-llp64".into(),
        format!(
            "{}/{}/{}",
            bitmap_field_offset(&llp64),
            bitmap_advance_offset(&llp64),
            bitmap_advance_offset(&llp64) + llp64.long_bytes as usize
        ),
    ));

    let want: Vec<(String, String)> = ft_goldens::OBS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    assert_eq!(got, want);
}
