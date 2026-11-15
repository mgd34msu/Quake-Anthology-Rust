// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use quake_core::math::{AxisOut as Axis, BoundsOut as Bounds, Vec2Out as Vec2, Vec3Out as Vec3};

mod md3_goldens;
use md3_goldens::OBS;

fn fmt15(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value == f64::INFINITY {
        return "Infinity".to_string();
    }
    if value == f64::NEG_INFINITY {
        return "-Infinity".to_string();
    }
    if value == 0.0 {
        return "0.00000000000000".to_string();
    }
    let wide = format!("{value:.40e}");
    let (wmant, wexp) = wide.split_once('e').expect("scientific");
    let wexp: i32 = wexp.parse().expect("exponent");
    let negative = wmant.starts_with('-');
    let mut wdigits: Vec<u8> = wmant.bytes().filter(|b| b.is_ascii_digit()).collect();
    let mut exponent = wexp;
    if wdigits.len() > 15 && wdigits[15] >= b'5' {
        let mut i = 14usize;
        loop {
            if wdigits[i] == b'9' {
                wdigits[i] = b'0';
                if i == 0 {
                    wdigits.insert(0, b'1');
                    exponent += 1;
                    break;
                }
                i -= 1;
            } else {
                wdigits[i] += 1;
                break;
            }
        }
    }
    let digits: String = wdigits.iter().take(15).map(|b| *b as char).collect();
    let point = exponent + 1;
    let sci_exp = exponent;
    if sci_exp < -6 || sci_exp >= 15 {
        let sign = if negative { "-" } else { "" };
        let frac = &digits[1..];
        let exp_sign = if sci_exp >= 0 { "+" } else { "-" };
        return format!("{sign}{}.{frac}e{exp_sign}{}", &digits[..1], sci_exp.abs());
    }
    let body = if point <= 0 {
        format!("0.{}{}", "0".repeat((-point) as usize), digits)
    } else if (point as usize) >= digits.len() {
        format!("{}{}", digits, "0".repeat(point as usize - digits.len()))
    } else {
        format!(
            "{}.{}",
            &digits[..point as usize],
            &digits[point as usize..]
        )
    };
    format!("{}{}", if negative { "-" } else { "" }, body)
}

fn vec3(v: &Vec3) -> String {
    [f64::from(v.x), f64::from(v.y), f64::from(v.z)]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn vec2(v: &Vec2) -> String {
    [f64::from(v.x), f64::from(v.y)]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

struct Writer {
    bytes: [u8; 2048],
    pos: usize,
}

impl Writer {
    fn i32(&mut self, value: i32) {
        let pos = self.pos;
        self.bytes[pos..pos + 4].copy_from_slice(&value.to_le_bytes());
        self.pos += 4;
    }

    fn f32(&mut self, value: f32) {
        let pos = self.pos;
        self.bytes[pos..pos + 4].copy_from_slice(&value.to_le_bytes());
        self.pos += 4;
    }

    fn i16(&mut self, value: i16) {
        let pos = self.pos;
        self.bytes[pos..pos + 2].copy_from_slice(&value.to_le_bytes());
        self.pos += 2;
    }

    fn u16(&mut self, value: u16) {
        let pos = self.pos;
        self.bytes[pos..pos + 2].copy_from_slice(&value.to_le_bytes());
        self.pos += 2;
    }

    fn name(&mut self, text: &str, width: usize) {
        let start = self.pos;
        for (index, byte) in text.bytes().enumerate() {
            self.bytes[start + index] = byte;
        }
        self.pos += width;
    }

    fn raw(&mut self, absolute: usize, value: i32) {
        self.bytes[absolute..absolute + 4].copy_from_slice(&value.to_le_bytes());
    }
}

fn build_model_bytes() -> Vec<u8> {
    let mut w = Writer {
        bytes: [0u8; 2048],
        pos: 0,
    };
    w.i32(0x3350_4449_u32 as i32);
    w.i32(15);
    w.name("models/test", 64);
    let hdr = w.pos;
    w.i32(0);
    w.i32(2);
    w.i32(1);
    w.i32(1);
    w.i32(3);
    w.i32(0);
    w.i32(0);
    w.i32(0);
    w.i32(0);
    assert_eq!(hdr, 72);
    for frame in 0..2 {
        for _ in 0..3 {
            w.f32(-10.0);
        }
        for _ in 0..3 {
            w.f32(10.0);
        }
        w.f32(frame as f32 * 1.5);
        w.f32(frame as f32 * 2.5);
        w.f32(frame as f32 * 3.5);
        w.f32(17.3 + frame as f32);
        w.name(if frame == 0 { "idle" } else { "walk" }, 16);
    }
    let tags_start = w.pos;
    for frame in 0..2 {
        w.name("tag_torso", 64);
        w.f32(frame as f32);
        w.f32(frame as f32 * 2.0);
        w.f32(frame as f32 * 3.0);
        w.f32(1.0);
        w.f32(0.0);
        w.f32(0.0);
        w.f32(0.0);
        w.f32(1.0);
        w.f32(0.0);
        w.f32(0.0);
        w.f32(0.0);
        w.f32(1.0);
    }
    let surfaces_start = w.pos;
    w.i32(0x3350_4449_u32 as i32);
    w.name("torso", 64);
    w.i32(8);
    w.i32(2);
    w.i32(1);
    w.i32(3);
    w.i32(1);
    let fields = w.pos;
    let (shaders_rel, triangles_rel, tc_rel, verts_rel) = (108i32, 176i32, 188i32, 212i32);
    w.i32(triangles_rel);
    w.i32(shaders_rel);
    w.i32(tc_rel);
    w.i32(verts_rel);
    w.i32(260);
    w.name("textures/weapon", 64);
    w.i32(3);
    w.i32(0);
    w.i32(1);
    w.i32(2);
    w.f32(0.5);
    w.f32(0.25);
    w.f32(0.0);
    w.f32(0.0);
    w.f32(1.0);
    w.f32(1.0);
    for frame in 0..2i16 {
        for vertex in 0..3i16 {
            w.i16((frame + 1) * 64);
            w.i16((frame + 2) * 32);
            w.i16(-(frame + 1) * 64);
            w.u16((0x1234 + vertex + frame * 3) as u16);
            let _ = vertex;
        }
    }
    let model_end = w.pos as i32;
    w.raw(hdr + 20, 108);
    w.raw(hdr + 24, tags_start as i32);
    w.raw(hdr + 28, surfaces_start as i32);
    w.raw(hdr + 32, model_end);
    w.bytes[..model_end as usize].to_vec()
}

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    let data = build_model_bytes();
    let model = parse_md3(&data, "test-md3").expect("parse");
    got.push(format!("bytes {}", data.len()));
    got.push(format!("model|{}", sum_model(&model)));
    got.push(format!(
        "normal|{}",
        vec3(&decode_md3_normal(0x1234).expect("n0"))
    ));
    got.push(format!(
        "normal2|{}",
        vec3(&decode_md3_normal(7).expect("n1"))
    ));
    let surface = &model.surfaces[0];
    got.push(format!(
        "interp|{}",
        interpolate_surface(surface, 1, 0, 0.5)
            .expect("interp")
            .iter()
            .map(|v| format!("{}>{}", vec3(&v.position), vec3(&v.normal)))
            .collect::<Vec<_>>()
            .join(";")
    ));
    got.push(format!(
        "interp-same|{}",
        interpolate_surface(surface, 0, 0, 0.5)
            .expect("interp-same")
            .iter()
            .map(|v| format!("{}>{}", vec3(&v.position), vec3(&v.normal)))
            .collect::<Vec<_>>()
            .join(";")
    ));
    got.push(format!(
        "lerpclamp|{}",
        match lerp_tag(&model, "tag_torso", 1, 5, 0.25).expect("lerp") {
            Some(tag) => format!("{}:{}", tag.name, vec3(&tag.origin)),
            None => "null".to_string(),
        }
    ));
    let none = lerp_tag(&model, "nope", 0, 1, 0.5).expect("none");
    got.push(format!(
        "lerpnone|{}",
        if none.is_none() { "none" } else { "found" }
    ));
    let interpolated =
        interpolate_md3_tags(&model.tags[0][0], &model.tags[1][0], "tag_torso", 0.5).expect("tag");
    got.push(format!(
        "taginterp|{}|{}",
        vec3(&interpolated.origin),
        vec3(&interpolated.axes.forward)
    ));
    got.push(format!(
        "skin|{}",
        parse_skin("// c\ntorso\n,\ntextures/weapon\n// d\nlegs,shaders/legs\ntag_next,stale\n")
            .expect("skin")
            .iter()
            .map(|entry| format!("{}|{}", entry.name, entry.shader))
            .collect::<Vec<_>>()
            .join(";")
    ));
    got.push(format!(
        "skinQ|{}",
        parse_skin("torso\n,\n\"textures/a b\"\n")
            .expect("skin q")
            .iter()
            .map(|entry| format!("{}|{}", entry.name, entry.shader))
            .collect::<Vec<_>>()
            .join(";")
    ));
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}

fn sum_model(model: &DecodedMd3Model) -> String {
    let frames = model
        .frames
        .iter()
        .map(|frame| {
            format!(
                "{}|{}|{}|{}|{}",
                vec3(&frame.bounds.min),
                vec3(&frame.bounds.max),
                vec3(&frame.origin),
                fmt15(frame.radius),
                frame.name,
            )
        })
        .collect::<Vec<_>>()
        .join(";");
    let tags = model
        .tags
        .iter()
        .map(|frame| {
            frame
                .iter()
                .map(|tag| {
                    format!(
                        "{}:{}|{}|{}|{}",
                        tag.name,
                        vec3(&tag.origin),
                        vec3(&tag.axes.forward),
                        vec3(&tag.axes.left),
                        vec3(&tag.axes.up),
                    )
                })
                .collect::<Vec<_>>()
                .join(";")
        })
        .collect::<Vec<_>>()
        .join(";");
    let surfaces = model
        .surfaces
        .iter()
        .map(|surface| {
            let shaders = surface
                .shaders
                .iter()
                .map(|shader| format!("{},{}", shader.name, shader.index))
                .collect::<Vec<_>>()
                .join(";");
            let triangles = surface
                .triangles
                .iter()
                .map(|triangle| {
                    format!(
                        "{},{},{}",
                        triangle.indices[0], triangle.indices[1], triangle.indices[2]
                    )
                })
                .collect::<Vec<_>>()
                .join(";");
            let tex_coords = surface
                .tex_coords
                .iter()
                .map(|coord| vec2(coord))
                .collect::<Vec<_>>()
                .join(";");
            let vertices = surface
                .frames
                .iter()
                .map(|frame| {
                    frame
                        .iter()
                        .map(|vertex| {
                            format!("{}>{}", vec3(&vertex.position), vec3(&vertex.normal))
                        })
                        .collect::<Vec<_>>()
                        .join(";")
                })
                .collect::<Vec<_>>()
                .join(";");
            format!(
                "{}:{}|sh:{}|tr:{}|tc:{}|v:{}",
                surface.name, surface.flags, shaders, triangles, tex_coords, vertices
            )
        })
        .collect::<Vec<_>>()
        .join(";");
    format!(
        "meta:{}:{}:{}:{}:{}|frames:{}|tags:{}|surf:{}",
        model.source,
        model.byte_length,
        model.name,
        model.flags,
        model.skin_count,
        frames,
        tags,
        surfaces
    )
}
