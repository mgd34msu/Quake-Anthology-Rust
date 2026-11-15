// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use quake_contracts::math::{Axis, Vec3};
use quake_formats::{md5::Md5Mesh, quaternion::Vec4f64};

mod sb_goldens;
use sb_goldens::EXPECTED;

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
fn v3(v: Vec3) -> String {
    format!("{},{},{}", n(v.x as f64), n(v.y as f64), n(v.z as f64))
}

fn vtx(first: i64, count: i64) -> quake_formats::md5::Md5Vertex {
    quake_formats::md5::Md5Vertex {
        tex_coord: quake_formats::q3_model_text::ModelVector {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        weights: quake_formats::md5::ModelWeights { first, count },
        normal: Vec3f64::default(),
    }
}

#[test]
fn golden_envelope() {
    let tf = ModelTransform {
        origin: Vec3 {
            x: 10.0,
            y: -20.0,
            z: 30.0,
        },
        axis: Axis {
            forward: Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            left: Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            up: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        },
        scale: Vec3 {
            x: 2.0,
            y: 3.0,
            z: 4.0,
        },
    };
    let joint = SkeletonJointPose {
        position: Vec3f64 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        orientation: Vec4f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        scale: 1.5,
    };
    let mesh = Md5Mesh {
        shader: "s".to_string(),
        vertices: vec![vtx(0, 2), vtx(2, 1)],
        indices: Vec::new(),
        weights: vec![
            quake_formats::md5::Md5Weight {
                joint: 0,
                bias: 0.5,
                position: Vec3f64 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
            },
            quake_formats::md5::Md5Weight {
                joint: 0,
                bias: -0.25,
                position: Vec3f64 {
                    x: 0.0,
                    y: 2.0,
                    z: 0.0,
                },
            },
            quake_formats::md5::Md5Weight {
                joint: 0,
                bias: 0.75,
                position: Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 3.0,
                },
            },
        ],
    };
    let r1 = md5_shadow_envelope(&[mesh.clone()], &[joint.clone()], &tf);
    assert_eq!(
        format!("env1|{}|{}", v3(r1.unwrap().origin), n(r1.unwrap().radius)),
        EXPECTED[0]
    );
    let r2 = md5_shadow_envelope(&[], &[joint.clone()], &tf);
    assert_eq!(format!("env-empty|{}", n(r2.unwrap().radius)), EXPECTED[1]);
    let mut big = mesh.clone();
    big.weights[0].position = Vec3f64 {
        x: 1e31,
        y: 0.0,
        z: 0.0,
    };
    assert_eq!(
        format!(
            "env-big|{}",
            if md5_shadow_envelope(&[big], &[joint.clone()], &tf).is_some() {
                "some"
            } else {
                "null"
            }
        ),
        EXPECTED[2]
    );
    let bad_joint = SkeletonJointPose {
        scale: 1e31,
        ..joint.clone()
    };
    assert_eq!(
        format!(
            "env-badjoint|{}",
            if md5_shadow_envelope(&[mesh], &[bad_joint], &tf).is_some() {
                "some"
            } else {
                "null"
            }
        ),
        EXPECTED[3]
    );
    let now = Md5Mesh {
        shader: "s".to_string(),
        vertices: Vec::new(),
        indices: Vec::new(),
        weights: Vec::new(),
    };
    let r5 = md5_shadow_envelope(&[now], &[], &tf).unwrap();
    let js = |v: f64| {
        let s = n(v);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    assert_eq!(
        format!(
            "env-noweights|{{\"origin\":{{\"x\":{},\"y\":{},\"z\":{}}},\"radius\":{}}}",
            js(r5.origin.x as f64),
            js(r5.origin.y as f64),
            js(r5.origin.z as f64),
            js(r5.radius)
        ),
        EXPECTED[4]
    );
}
