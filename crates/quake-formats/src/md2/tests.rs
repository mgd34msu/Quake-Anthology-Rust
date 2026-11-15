// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

mod md2_goldens;
use md2_goldens::EXPECTED;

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
fn v2(v: quake_core::math::Vec2Out) -> String {
    format!("{},{}", n(v.x as f64), n(v.y as f64))
}

#[test]
fn golden_md2() {
    let md2 = parse_md2(&build_md2(), "test-md2").unwrap();
    assert_eq!(
        format!(
            "md2|sw={}:skins={:?}:tc={}:tri={}:frames={}:cmds={}:bounds={}|{}",
            md2.skin_width,
            md2.skins,
            md2.texture_coordinates.len(),
            md2.triangles.len(),
            md2.frames.len(),
            md2.gl_commands.len(),
            v3f(md2.bounds.min),
            v3f(md2.bounds.max)
        ),
        EXPECTED[0]
    );
    let frame = &md2.frames[0];
    let verts = frame
        .vertices
        .iter()
        .map(|v| format!("{}|{}", v3(v.position), v3(v.normal)))
        .collect::<Vec<_>>()
        .join(";");
    assert_eq!(
        format!(
            "md2-frame|{}:{}:{}:{}",
            frame.name,
            v3(frame.scale),
            v3(frame.translation),
            verts
        ),
        EXPECTED[1]
    );
    let commands = decode_md2_commands(&md2).unwrap();
    assert_eq!(
        format!(
            "md2-cmd|{}",
            commands
                .iter()
                .map(|c| format!(
                    "{}:{}",
                    match c.kind {
                        Md2CommandKind::Strip => "strip",
                        Md2CommandKind::Fan => "fan",
                    },
                    c.vertices
                        .iter()
                        .map(|v| format!("{}:{}", v2(v.tex_coord), v.vertex))
                        .collect::<Vec<_>>()
                        .join("/")
                ))
                .collect::<Vec<_>>()
                .join(";")
        ),
        EXPECTED[2]
    );
    let geometry = crate::animation::build_md2_geometry(&md2, &frame.vertices).unwrap();
    assert_eq!(
        format!(
            "md2-geo|v={}|i={}",
            geometry
                .vertices
                .iter()
                .map(|v| format!("{}:{}", v3(v.position), v2(v.tex_coord)))
                .collect::<Vec<_>>()
                .join(";"),
            geometry
                .indices
                .iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ),
        EXPECTED[3]
    );
}
