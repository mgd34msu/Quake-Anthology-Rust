// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::mdl::ModelVertex;
use crate::q12_common::{TimedFrame, TimedFrames};

mod ani_goldens;
use ani_goldens::EXPECTED;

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
fn v2(v: quake_core::math::Vec2Out) -> String {
    format!("{},{}", n(v.x as f64), n(v.y as f64))
}

#[test]
fn golden_animation() {
    let mdl = crate::mdl::parse_mdl(&build_mdl(), "test-mdl").unwrap();
    // frame vertices for geo probe from golden: use walk frame vertices
    let grp = match &mdl.frames[0] {
        crate::mdl::Q1AliasFrameSet::Group { frames, .. } => frames,
        crate::mdl::Q1AliasFrameSet::Single { .. } => panic!(),
    };
    let geometry = build_mdl_geometry(&mdl, &grp[1].frame.vertices).unwrap();
    assert_eq!(
        format!(
            "geo|v={}|i={}",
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
        EXPECTED[0]
    );
    let skins = &mdl.skins[0];
    assert_eq!(
        format!(
            "sample|{}:{}:{}",
            sample_timed_frame(skins, 0.75, 0.0).unwrap().len(),
            sample_timed_frame(skins, 0.25, 0.0).unwrap().len(),
            sample_timed_frame(skins, 5.0, 0.0).unwrap().len()
        ),
        EXPECTED[1]
    );
    let frame0 = &grp[0].frame;
    let frame1 = &grp[1].frame;
    let interp = interpolate_alias_frames(
        &AliasFrame {
            vertices: frame1.vertices.clone(),
        },
        &AliasFrame {
            vertices: frame0.vertices.clone(),
        },
        0.5,
        quake_core::math::Vec3Out {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
    )
    .unwrap();
    assert_eq!(
        format!(
            "interp|{}",
            interp
                .iter()
                .map(|v| format!("{}|{}", v3(v.position), v3(v.normal)))
                .collect::<Vec<_>>()
                .join(";")
        ),
        EXPECTED[2]
    );
}

#[test]
fn groups_and_errors() {
    let frames = TimedFrames::Group {
        frames: vec![
            TimedFrame {
                interval_seconds: 1.0,
                frame: "first",
            },
            TimedFrame {
                interval_seconds: 2.0,
                frame: "second",
            },
        ],
    };
    assert_eq!(*sample_timed_frame(&frames, 0.5, 0.0).unwrap(), "first");
    assert_eq!(*sample_timed_frame(&frames, 1.5, 0.0).unwrap(), "second");
    assert_eq!(*sample_timed_frame(&frames, 2.5, 0.0).unwrap(), "first");
    assert!(
        sample_timed_frame(&TimedFrames::<i32>::Group { frames: Vec::new() }, 0.0, 0.0).is_err()
    );
    let a = AliasFrame {
        vertices: vec![ModelVertex {
            position: quake_core::math::Vec3Out {
                x: 2.0,
                y: 4.0,
                z: 6.0,
            },
            normal: Default::default(),
        }],
    };
    let b = AliasFrame {
        vertices: vec![ModelVertex {
            position: quake_core::math::Vec3Out {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            normal: Default::default(),
        }],
    };
    assert!(interpolate_alias_frames(&a, &b, 1.5, Default::default()).is_err());
    assert!(interpolate_alias_frames(
        &a,
        &AliasFrame {
            vertices: Vec::new()
        },
        0.5,
        Default::default()
    )
    .is_err());
}
