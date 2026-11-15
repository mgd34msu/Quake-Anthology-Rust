// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::md3::{parse_md3, Md3Model};
use crate::quaternion::{Vec3f64, Vec4f64};
use quake_core::math::{Vec2Out, Vec3Out};

mod scene_goldens;
use scene_goldens::EXPECTED;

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
fn v3f(v: Vec3f64) -> String {
    format!("{},{},{}", n(v.x), n(v.y), n(v.z))
}
fn v2(v: Vec2Out) -> String {
    format!("{},{}", n(v.x as f64), n(v.y as f64))
}

fn to_model() -> Md3Model {
    let dec = parse_md3(&fixture(), "test-md3").unwrap();
    Md3Model {
        name: dec.name,
        flags: dec.flags,
        skin_count: dec.skin_count,
        frames: dec.frames,
        tags: dec.tags,
        surfaces: dec.surfaces,
    }
}

fn fixture() -> Vec<u8> {
    fn put_u32(buf: &mut Vec<u8>, v: u32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_i32(buf: &mut Vec<u8>, v: i32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_f32(buf: &mut Vec<u8>, v: f32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_i16(buf: &mut Vec<u8>, v: i16) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_u16(buf: &mut Vec<u8>, v: u16) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_str(buf: &mut Vec<u8>, s: &str, n: usize) {
        let b = s.as_bytes();
        let mut w = b.to_vec();
        w.resize(n, 0);
        buf.extend_from_slice(&w);
    }
    let mut buf = Vec::new();
    put_u32(&mut buf, 0x33504449);
    put_u32(&mut buf, 15);
    put_str(&mut buf, "models/test", 64);
    let hdr_pos = buf.len();
    for v in [0, 2, 1, 1, 3, 0, 0, 0, 0] {
        put_i32(&mut buf, v);
    }
    for f in 0..2i32 {
        put_f32(&mut buf, -10.0);
        put_f32(&mut buf, -10.0);
        put_f32(&mut buf, -10.0);
        put_f32(&mut buf, 10.0);
        put_f32(&mut buf, 10.0);
        put_f32(&mut buf, 10.0);
        put_f32(&mut buf, f as f32 * 1.5);
        put_f32(&mut buf, f as f32 * 2.5);
        put_f32(&mut buf, f as f32 * 3.5);
        put_f32(&mut buf, 17.3 + f as f32);
        put_str(&mut buf, if f == 0 { "idle" } else { "walk" }, 16);
    }
    let tags_start = buf.len() as i32;
    for f in 0..2i32 {
        put_str(&mut buf, "tag_torso", 64);
        put_f32(&mut buf, f as f32);
        put_f32(&mut buf, 2.0 * f as f32);
        put_f32(&mut buf, 3.0 * f as f32);
        put_f32(&mut buf, 1.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 1.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 0.0);
        put_f32(&mut buf, 1.0);
    }
    let surfaces_start = buf.len() as i32;
    put_u32(&mut buf, 0x33504449);
    put_str(&mut buf, "torso", 64);
    put_i32(&mut buf, 8);
    put_i32(&mut buf, 2);
    put_i32(&mut buf, 1);
    put_i32(&mut buf, 3);
    put_i32(&mut buf, 1);
    let surf_fields_pos = buf.len();
    for _ in 0..5 {
        put_i32(&mut buf, 0);
    }
    let tris_rel = 176i32;
    let shaders_rel = 108i32;
    let tc_rel = 188i32;
    let verts_rel = 212i32;
    buf[surf_fields_pos..surf_fields_pos + 4].copy_from_slice(&tris_rel.to_le_bytes());
    buf[surf_fields_pos + 4..surf_fields_pos + 8].copy_from_slice(&shaders_rel.to_le_bytes());
    buf[surf_fields_pos + 8..surf_fields_pos + 12].copy_from_slice(&tc_rel.to_le_bytes());
    buf[surf_fields_pos + 12..surf_fields_pos + 16].copy_from_slice(&verts_rel.to_le_bytes());
    buf[surf_fields_pos + 16..surf_fields_pos + 20]
        .copy_from_slice(&(verts_rel + 48).to_le_bytes());
    put_str(&mut buf, "textures/weapon", 64);
    put_i32(&mut buf, 3);
    put_i32(&mut buf, 0);
    put_i32(&mut buf, 1);
    put_i32(&mut buf, 2);
    put_f32(&mut buf, 0.5);
    put_f32(&mut buf, 0.25);
    put_f32(&mut buf, 0.0);
    put_f32(&mut buf, 0.0);
    put_f32(&mut buf, 1.0);
    put_f32(&mut buf, 1.0);
    for f in 0..2i32 {
        for v in 0..3i32 {
            put_i16(&mut buf, ((f + 1) * 64) as i16);
            put_i16(&mut buf, ((f + 2) * 32) as i16);
            put_i16(&mut buf, (-(f + 1) * 64) as i16);
            put_u16(&mut buf, (0x1234 + v + f * 3) as u16);
        }
    }
    let model_end = buf.len() as i32;
    buf[hdr_pos + 20..hdr_pos + 24].copy_from_slice(&108i32.to_le_bytes());
    buf[hdr_pos + 24..hdr_pos + 28].copy_from_slice(&tags_start.to_le_bytes());
    buf[hdr_pos + 28..hdr_pos + 32].copy_from_slice(&surfaces_start.to_le_bytes());
    buf[hdr_pos + 32..hdr_pos + 36].copy_from_slice(&model_end.to_le_bytes());
    buf
}

#[test]
fn golden_scene() {
    let model = to_model();
    let scene = to_scene_md3(&model);
    // `kind` is type-level in Rust (`DecodedSceneMd3`); the oracle line
    // labels it explicitly.
    assert_eq!(
        format!(
            "meta|q3-md3:{}|{}",
            scene.name,
            scene.source_model.name == scene.name
        ),
        EXPECTED[0]
    );
    let f0 = format!(
        "frames|{}",
        scene
            .frames
            .iter()
            .map(|f| format!(
                "{}:{}|{}|{}|{}|{}",
                f.name,
                v3(f.bounds.min),
                v3(f.bounds.max),
                v3f(f.origin),
                v3f(f.local_origin),
                n(f.radius)
            ))
            .collect::<Vec<_>>()
            .join(";")
    );
    assert_eq!(f0, EXPECTED[1]);
    let t0 = format!(
        "tags|{}",
        scene
            .tags
            .iter()
            .map(|ts| ts
                .iter()
                .map(|t| format!(
                    "{}:{}|{}|{}|{}",
                    t.name,
                    v3f(t.origin),
                    v3f(t.axis[0]),
                    v3f(t.axis[1]),
                    v3f(t.axis[2])
                ))
                .collect::<Vec<_>>()
                .join(";"))
            .collect::<Vec<_>>()
            .join(";")
    );
    assert_eq!(t0, EXPECTED[2]);
    let s0 = format!(
        "surf|{}",
        scene
            .surfaces
            .iter()
            .map(|s| format!(
                "{}|sh:{}|tc:{}|i:{}|vf:{}",
                s.name,
                s.shaders
                    .iter()
                    .map(String::from)
                    .collect::<Vec<_>>()
                    .join(";"),
                s.texture_coordinates
                    .iter()
                    .map(|v| v2(*v))
                    .collect::<Vec<_>>()
                    .join(";"),
                s.indices
                    .iter()
                    .map(|i| i.to_string())
                    .collect::<Vec<_>>()
                    .join(","),
                s.frames
                    .iter()
                    .map(|fr| fr.len().to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            ))
            .collect::<Vec<_>>()
            .join(";")
    );
    assert_eq!(s0, EXPECTED[3]);
    let tag = joint_attachment_tag(
        "socket",
        Vec4f64 {
            x: 0.0,
            y: 0.0,
            z: std::f64::consts::FRAC_1_SQRT_2,
            w: std::f64::consts::FRAC_1_SQRT_2,
        },
        Vec3f64 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        2.0,
    );
    let j = format!(
        "joint|{}:{}|{}|{}|{}|{}",
        tag.name,
        v3f(tag.origin),
        v3f(tag.axis[0]),
        v3f(tag.axis[1]),
        v3f(tag.axis[2]),
        n(tag.scale)
    );
    assert_eq!(j, EXPECTED[4]);
}
