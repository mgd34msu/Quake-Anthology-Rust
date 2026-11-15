// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use quake_core::math::{Vec2Out, Vec3Out, Vec4Out};

mod md4_goldens;
use md4_goldens::EXPECTED;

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

fn n(v: f64) -> String {
    fmt15(v)
}
fn v3(v: Vec3Out) -> String {
    format!("{},{},{}", n(v.x as f64), n(v.y as f64), n(v.z as f64))
}
fn v3f(v: crate::quaternion::Vec3f64) -> String {
    format!("{},{},{}", n(v.x), n(v.y), n(v.z))
}
fn v2(v: Vec2Out) -> String {
    format!("{},{}", n(v.x as f64), n(v.y as f64))
}
fn v4(v: Vec4Out) -> String {
    format!(
        "{},{},{},{}",
        n(v.x as f64),
        n(v.y as f64),
        n(v.z as f64),
        n(v.w as f64)
    )
}

fn fixture() -> Vec<u8> {
    fn put_i32(buf: &mut Vec<u8>, v: i32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_u32(buf: &mut Vec<u8>, v: u32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_f32(buf: &mut Vec<u8>, v: f32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_str(buf: &mut Vec<u8>, s: &str, n: usize) {
        let b = s.as_bytes();
        let mut w = b.to_vec();
        w.resize(n, 0);
        buf.extend_from_slice(&w);
    }
    let mut buf = Vec::new();
    put_u32(&mut buf, MD4_IDENT);
    put_i32(&mut buf, 1);
    put_str(&mut buf, "models/test", 64);
    put_i32(&mut buf, 2);
    put_i32(&mut buf, 1);
    put_i32(&mut buf, 0);
    put_i32(&mut buf, 100);
    put_i32(&mut buf, 1);
    put_i32(&mut buf, 0);
    put_i32(&mut buf, 0);
    for f in 0..2i32 {
        put_f32(&mut buf, -5.0);
        put_f32(&mut buf, -6.0);
        put_f32(&mut buf, -7.0);
        put_f32(&mut buf, 5.0);
        put_f32(&mut buf, 6.0);
        put_f32(&mut buf, 7.0);
        put_f32(&mut buf, 1.0 + f as f32);
        put_f32(&mut buf, 2.0 + f as f32);
        put_f32(&mut buf, 3.0 + f as f32);
        put_f32(&mut buf, 42.5);
        let w = f as f32 * 10.0;
        put_f32(&mut buf, 1.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, w);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 1.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, w * 2.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 1.0);
        put_f32(&mut buf, w * 3.0);
    }
    let lod_start = buf.len() as i32;
    put_i32(&mut buf, 1);
    put_i32(&mut buf, 12);
    put_i32(&mut buf, 348);
    let surf_start = buf.len() as i32;
    put_u32(&mut buf, 0xdead_beef);
    put_str(&mut buf, "UPPER", 64);
    put_str(&mut buf, "shaderX", 64);
    put_i32(&mut buf, 7);
    put_i32(&mut buf, -surf_start);
    put_i32(&mut buf, 3);
    put_i32(&mut buf, 168);
    put_i32(&mut buf, 1);
    put_i32(&mut buf, 320);
    put_i32(&mut buf, 1);
    put_i32(&mut buf, 332);
    put_i32(&mut buf, 336);
    put_f32(&mut buf, 0.5);
    put_f32(&mut buf, 0.5);
    put_f32(&mut buf, 0.0);
    put_f32(&mut buf, 0.25);
    put_f32(&mut buf, 0.75);
    put_i32(&mut buf, 1);
    put_i32(&mut buf, 0);
    put_f32(&mut buf, 0.5);
    put_f32(&mut buf, 1.0);
    put_f32(&mut buf, 2.0);
    put_f32(&mut buf, 3.0);
    put_f32(&mut buf, 0.0);
    put_f32(&mut buf, 1.0);
    put_f32(&mut buf, 0.0);
    put_f32(&mut buf, 0.0);
    put_f32(&mut buf, 1.0);
    put_i32(&mut buf, 1);
    put_i32(&mut buf, 0);
    put_f32(&mut buf, 0.25);
    put_f32(&mut buf, 2.0);
    put_f32(&mut buf, 0.0);
    put_f32(&mut buf, 0.0);
    put_f32(&mut buf, 1.0);
    put_f32(&mut buf, 0.0);
    put_f32(&mut buf, 0.0);
    put_f32(&mut buf, 0.5);
    put_f32(&mut buf, 0.5);
    put_i32(&mut buf, 2);
    put_i32(&mut buf, 0);
    put_f32(&mut buf, 0.5);
    put_f32(&mut buf, 0.0);
    put_f32(&mut buf, 1.0);
    put_f32(&mut buf, 0.0);
    put_i32(&mut buf, 0);
    put_f32(&mut buf, 0.5);
    put_f32(&mut buf, 0.0);
    put_f32(&mut buf, 0.0);
    put_f32(&mut buf, 1.0);
    put_i32(&mut buf, 0);
    put_i32(&mut buf, 1);
    put_i32(&mut buf, 2);
    put_i32(&mut buf, 0);
    let names_start = buf.len() as i32;
    put_str(&mut buf, "joint_0", 64);
    let end = buf.len() as i32;
    buf[80..84].copy_from_slice(&names_start.to_le_bytes());
    buf[92..96].copy_from_slice(&lod_start.to_le_bytes());
    buf[96..100].copy_from_slice(&end.to_le_bytes());
    buf
}

fn err_string(bytes: &[u8], source: &str) -> String {
    match parse_md4(bytes, source) {
        Ok(_) => "no-throw".to_string(),
        Err(e) => format!("BinaryError: {source}:{}: {}", e.offset, e.message),
    }
}

#[test]
fn golden_md4() {
    let model = parse_md4(&fixture(), "test-md4").unwrap();
    assert_eq!(model.source, "test-md4");
    assert_eq!(
        format!(
            "meta|q3-md4|{}:{}:bones={}:len={}|names={}",
            model.model.version,
            model.model.name,
            model.model.num_bones,
            model.model.byte_length,
            model.bone_names.as_deref().unwrap().join(",")
        ),
        EXPECTED[0]
    );
    let f = format!(
        "frames|{}",
        model
            .model
            .frames
            .iter()
            .map(|fr| format!(
                "{}|{}|{}|{}|{}",
                v3(fr.bounds.min),
                v3(fr.bounds.max),
                v3(fr.local_origin),
                n(fr.radius),
                fr.bones
                    .iter()
                    .map(|b| b
                        .matrix
                        .iter()
                        .map(|r| v4(*r))
                        .collect::<Vec<_>>()
                        .join(">"))
                    .collect::<Vec<_>>()
                    .join(";")
            ))
            .collect::<Vec<_>>()
            .join(";")
    );
    assert_eq!(f, EXPECTED[1]);
    let s = format!(
        "surf|{}",
        model.model.lods[0]
            .surfaces
            .iter()
            .map(|sf| format!(
                "{}:{}|v={}|t={}|b={}",
                sf.name,
                sf.shader,
                sf.vertices
                    .iter()
                    .map(|v| format!(
                        "{},{},w={}",
                        v3(v.normal),
                        v2(v.tex_coords),
                        v.weights
                            .iter()
                            .map(|w| format!(
                                "{}:{}:{}",
                                w.bone_index,
                                n(w.bone_weight),
                                v3(w.offset)
                            ))
                            .collect::<Vec<_>>()
                            .join("/")
                    ))
                    .collect::<Vec<_>>()
                    .join(";"),
                sf.triangles
                    .iter()
                    .map(|t| format!("{}:{}:{}", t.indices[0], t.indices[1], t.indices[2]))
                    .collect::<Vec<_>>()
                    .join(";"),
                sf.bone_references
                    .iter()
                    .map(|b| b.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            ))
            .collect::<Vec<_>>()
            .join(";")
    );
    assert_eq!(s, EXPECTED[2]);
    let surf = &model.model.lods[0].surfaces[0];
    let skin0 = skin_md4_surface(&model.model, surf, 0, 0, 0.0).unwrap();
    assert_eq!(
        format!(
            "skin0|{}",
            skin0
                .iter()
                .map(|v| format!("{}|{}", v3f(v.position), v3f(v.normal)))
                .collect::<Vec<_>>()
                .join(";")
        ),
        EXPECTED[3]
    );
    let skin1 = skin_md4_surface(&model.model, surf, 1, 0, 0.5).unwrap();
    assert_eq!(
        format!(
            "skin1|{}",
            skin1
                .iter()
                .map(|v| format!("{}|{}", v3f(v.position), v3f(v.normal)))
                .collect::<Vec<_>>()
                .join(";")
        ),
        EXPECTED[4]
    );
}

#[test]
fn golden_md4_errors() {
    let mut bad = fixture();
    bad[0] = 0;
    assert_eq!(
        format!("badmagic|{}", err_string(&bad, "badmagic")),
        EXPECTED[5]
    );
    let mut ver = fixture();
    ver[4..8].copy_from_slice(&2i32.to_le_bytes());
    assert_eq!(format!("ver2|{}", err_string(&ver, "ver2")), EXPECTED[6]);
    let mut nf = fixture();
    nf[72..76].copy_from_slice(&0i32.to_le_bytes());
    assert_eq!(
        format!("noframe|{}", err_string(&nf, "noframe")),
        EXPECTED[7]
    );
}
