// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::resources::{
    ImageLevel, PaletteTransparency, ResolvedResourceReference, ResourceProvenance,
    ResourceResolution,
};

mod types_goldens;
use types_goldens::EXPECTED;

fn fmt15(v: f64) -> String {
    if v == 0.0 {
        let s = if v.is_sign_negative() { "-0." } else { "0." };
        return format!("{s}00000000000000");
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

fn palette() -> crate::resources::Palette {
    crate::resources::Palette {
        colors: vec![1, 2, 3],
        source: ResolvedResourceReference {
            id: "pal".to_string(),
            requested_path: "pal".to_string(),
            provenance: ResourceProvenance::Loose {
                mount: "pal".to_string(),
                member_path: "pal".to_string(),
            },
            digest: "pal".to_string(),
            byte_length: 3,
            resolution: ResourceResolution::DefaultOrder {
                plan: "pal".to_string(),
                rank: 0,
            },
        },
    }
}

fn dump(image: &RenderImage) -> String {
    let RenderImage::Indexed8 {
        levels,
        palette,
        transparency,
        fullbright,
        translation,
    } = image
    else {
        panic!("not indexed8");
    };
    let level = &levels[0];
    let transparency = match transparency {
        PaletteTransparency::Opaque => "{\"kind\":\"opaque\"}".to_string(),
        PaletteTransparency::Index { index } => format!("{{\"kind\":\"index\",\"index\":{index}}}"),
        PaletteTransparency::Q1Fence { index } => {
            format!("{{\"kind\":\"fence\",\"index\":{index}}}")
        }
    };
    let fullbright = match fullbright {
        None => "null".to_string(),
        Some((first, last)) => format!("{{\"first\":{first},\"last\":{last}}}"),
    };
    let translation = match translation {
        None => "null".to_string(),
        Some(t) => format!(
            "[{}]",
            t.iter()
                .map(|b| b.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ),
    };
    format!("{{\"kind\":\"indexed8\",\"levels\":[{{\"width\":{},\"height\":{},\"pixels\":[{}]}}],\"palette\":{{\"source\":\"{}\",\"colors\":[{}]}},\"transparency\":{},\"fullbright\":{},\"translation\":{}}}",
        level.width, level.height,
        level.pixels.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(","),
        palette.source.id,
        palette.colors.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(","),
        transparency, fullbright, translation,
    )
}

fn selection(transparent: Option<usize>, fullbright: bool) -> ModelImageSelection {
    ModelImageSelection::Indexed {
        name: "x".to_string(),
        width: 4,
        height: 2,
        pixels: vec![1, 2, 3, 4, 5, 6, 7, 8],
        transparent_index: transparent,
        fullbright,
    }
}

#[test]
fn golden_types() {
    assert_eq!(
        format!(
            "img1|{}",
            dump(&model_image(&selection(None, false), palette(), None).unwrap())
        ),
        EXPECTED[0]
    );
    assert_eq!(
        format!(
            "img2|{}",
            dump(&model_image(&selection(Some(255), true), palette(), None).unwrap())
        ),
        EXPECTED[1]
    );
    assert_eq!(
        format!(
            "img3|{}",
            dump(&model_image(&selection(Some(5), true), palette(), Some(vec![9, 9])).unwrap())
        ),
        EXPECTED[2]
    );
    let c = byte_color(Vec4 {
        x: 0.5,
        y: 0.25,
        z: 1.0,
        w: 0.0,
    });
    assert_eq!(
        format!(
            "byte|{},{},{},{}",
            fmt15(c.x as f64),
            fmt15(c.y as f64),
            fmt15(c.z as f64),
            fmt15(c.w as f64)
        ),
        EXPECTED[3]
    );
}

#[test]
fn level_shape() {
    let image = model_image(&selection(None, false), palette(), None).unwrap();
    let RenderImage::Indexed8 { levels, .. } = image else {
        panic!()
    };
    assert_eq!(
        levels,
        vec![ImageLevel {
            width: 4,
            height: 2,
            pixels: vec![1, 2, 3, 4, 5, 6, 7, 8]
        }]
    );
    assert!(model_image(&ModelImageSelection::White, palette(), None).is_none());
}
