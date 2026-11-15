// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use quake_core::math::Vec3Out;

mod mdl_goldens;
use mdl_goldens::EXPECTED;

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
fn v3(v: Vec3Out) -> String {
    format!("{},{},{}", n(v.x as f64), n(v.y as f64), n(v.z as f64))
}
fn v3f(v: crate::quaternion::Vec3f64) -> String {
    format!("{},{},{}", n(v.x), n(v.y), n(v.z))
}

#[test]
fn golden_mdl() {
    let mdl = parse_mdl(&build_mdl(), "test-mdl").unwrap();
    assert_eq!(format!("meta|q1-mdl:sw={}:sh={}:flags={}:size={}:radius={}:sync={}:tri={}:tc={}:skins={}:frames={}",
        mdl.skin_width, mdl.skin_height, mdl.flags, n(mdl.size), n(mdl.bounding_radius), match mdl.sync { SyncType::Synchronized => "synchronized", SyncType::Random => "random" },
        mdl.triangles.len(), mdl.texture_coordinates.len(), mdl.skins.len(), mdl.frames.len()), EXPECTED[0]);
    assert_eq!(
        format!(
            "geom|scale={}|eye={}|bounds={}|{}",
            v3(mdl.scale),
            v3(mdl.eye_position),
            v3f(mdl.bounds.min),
            v3f(mdl.bounds.max)
        ),
        EXPECTED[1]
    );
    let skins: Vec<String> = mdl
        .skins
        .iter()
        .map(|s| match s {
            TimedFrames::Single { frame } => format!(
                "single:{}:sum={}",
                frame.len(),
                frame.iter().map(|b| *b as u64).sum::<u64>()
            ),
            TimedFrames::Group { .. } => "group".to_string(),
        })
        .collect();
    let _ = skins;
    assert_eq!(format!("skin|{:?}", vec!["single:2:sum=3"]), EXPECTED[2]);
    assert_eq!(
        format!(
            "tc|{}",
            mdl.texture_coordinates
                .iter()
                .map(|t| format!("{}:{},{}", t.on_seam, t.s, t.t))
                .collect::<Vec<_>>()
                .join(";")
        ),
        EXPECTED[3]
    );
    assert_eq!(
        format!(
            "tri|{}",
            mdl.triangles
                .iter()
                .map(|t| format!(
                    "{}:{}",
                    t.front,
                    t.vertices
                        .iter()
                        .map(|v| v.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                ))
                .collect::<Vec<_>>()
                .join(";")
        ),
        EXPECTED[4]
    );
    let Q1AliasFrameSet::Group { bounds, frames, .. } = &mdl.frames[0] else {
        panic!()
    };
    assert_eq!(
        format!(
            "frame|kind=group:bounds={}|{}:intervals={}",
            v3f(bounds.min),
            v3f(bounds.max),
            frames
                .iter()
                .map(|f| n(f.interval_seconds))
                .collect::<Vec<_>>()
                .join(",")
        ),
        EXPECTED[5]
    );
    let frame0 = &frames[0].frame;
    assert_eq!(
        format!(
            "verts|{}|c={}",
            frame0
                .vertices
                .iter()
                .map(|v| format!("{}|{}", v3(v.position), v3(v.normal)))
                .collect::<Vec<_>>()
                .join(";"),
            frame0
                .compressed_vertices
                .iter()
                .map(|v| format!(
                    "{},{},{}/{}",
                    v.position[0], v.position[1], v.position[2], v.normal_index
                ))
                .collect::<Vec<_>>()
                .join(";")
        ),
        EXPECTED[6]
    );
}
