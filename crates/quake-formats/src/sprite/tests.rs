// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

mod spr_goldens;
use spr_goldens::EXPECTED;

include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/src/q12_model/tests/fixture.rs"
));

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
fn v3(v: quake_core::math::Vec3Out) -> String {
    format!("{},{},{}", n(v.x as f64), n(v.y as f64), n(v.z as f64))
}
fn v3f(v: crate::quaternion::Vec3f64) -> String {
    format!("{},{},{}", n(v.x), n(v.y), n(v.z))
}

#[test]
fn golden_sprites() {
    let spr = parse_spr(&build_spr(), "test-spr").unwrap();
    let TimedFrames::Single { frame: frame } = spr.frames[0].clone() else {
        panic!()
    };
    let pix: String = frame
        .pixels
        .iter()
        .enumerate()
        .map(|(i, b)| format!("\"{}\":{}", i, b))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(format!("spr|q1-spr:{}:{}x{}:{}:{}:bounds={}|{}:frame=[\"single\"]:{{\"originX\":{},\"originY\":{},\"width\":{},\"height\":{},\"pixels\":{{{}}}}}", spr.orientation, spr.max_width, spr.max_height, n(spr.beam_length), match spr.sync { SyncType::Synchronized => "synchronized", SyncType::Random => "random" }, v3f(spr.bounds.min), v3f(spr.bounds.max), frame.origin_x, frame.origin_y, frame.width, frame.height, pix), EXPECTED[0]);
    assert_eq!(frame.pixels, vec![1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!((frame.origin_x, frame.origin_y), (2, 3));
    let sp2 = parse_sp2(&build_sp2(), "test-sp2").unwrap();
    assert_eq!(
        format!(
            "sp2|q2-sp2:frames={}:{}|{}",
            sp2.frames.len(),
            v3f(sp2.bounds.min),
            v3f(sp2.bounds.max)
        ),
        EXPECTED[1]
    );
}
