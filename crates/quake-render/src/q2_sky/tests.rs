// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::materials::geometry::MaterialVertex;
use quake_contracts::math::{Vec2, Vec4};

mod q2sky_goldens;
use q2sky_goldens::OBS;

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
    // JS toPrecision(15) rounds half away from zero; Rust's {:.14e} uses
    // half-even, which differs on exact ties (common for f32 values). Use a
    // wide expansion and re-round half-up at the 15th significant digit.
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
        // JS toPrecision(15) switches to exponential notation outside
        // 1e-6 <= |x| < 1e15.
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

fn vec2(v: &Vec2) -> String {
    [f64::from(v.x), f64::from(v.y)]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn vec4(v: &Vec4) -> String {
    [
        f64::from(v.x),
        f64::from(v.y),
        f64::from(v.z),
        f64::from(v.w),
    ]
    .iter()
    .map(|n| fmt15(*n))
    .collect::<Vec<_>>()
    .join(",")
}

fn image(ordinal: u32) -> RendererImage {
    RendererImage { ordinal }
}

fn project(p: Vec3f64) -> Vec4 {
    Vec4 {
        x: p.x as f32,
        y: p.y as f32,
        z: p.z as f32,
        w: 7.0,
    }
}

fn vtx(x: f64, y: f64, z: f64) -> MaterialVertex {
    MaterialVertex {
        position: Vec3f64 { x, y, z },
        normal: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        tex_coord: crate::vmath::Vec2f64 { x: 0.0, y: 0.0 },
        lightmap_coord: crate::vmath::Vec2f64 { x: 0.0, y: 0.0 },
        color: crate::vmath::Vec4f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
        },
    }
}

fn cube() -> MaterialGeometry {
    MaterialGeometry {
        vertices: vec![
            vtx(-100.0, -100.0, -100.0),
            vtx(100.0, -100.0, -100.0),
            vtx(100.0, 100.0, -100.0),
            vtx(-100.0, 100.0, -100.0),
            vtx(-100.0, -100.0, 100.0),
            vtx(100.0, -100.0, 100.0),
            vtx(100.0, 100.0, 100.0),
            vtx(-100.0, 100.0, 100.0),
        ],
        indices: vec![
            0, 1, 2, 0, 2, 3, 4, 6, 5, 4, 7, 6, 0, 4, 5, 0, 5, 1, 2, 6, 7, 2, 7, 3, 0, 3, 7, 0, 7,
            4, 1, 5, 6, 1, 6, 2,
        ],
    }
}

fn sky(rotation: f64, auto_rotate: bool) -> Q2SkyView {
    Q2SkyView {
        images: (1..=6u32).map(image).collect(),
        rotation,
        auto_rotate,
        axis: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    }
}

fn sum_ops(ops: &[RenderOperation]) -> String {
    ops.iter()
        .map(|op| match op {
            RenderOperation::SkySide {
                image,
                color,
                strips,
            } => {
                let strips = strips
                    .iter()
                    .map(|strip| {
                        strip
                            .iter()
                            .map(|vertex| {
                                format!("{}/{}", vec4(&vertex.position), vec2(&vertex.tex_coord))
                            })
                            .collect::<Vec<_>>()
                            .join(";")
                    })
                    .collect::<Vec<_>>()
                    .join(";");
                format!(
                    "op:sky-side|img:{}|col:{}|strips:{strips}",
                    image.ordinal,
                    vec4(color)
                )
            }
            other => format!("op:{other:?} pad"),
        })
        .collect::<Vec<_>>()
        .join(" ;; ")
}

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    let cube = cube();
    got.push(format!(
        "cube|{}",
        sum_ops(
            &q2_sky_sides(&cube, Vec3f64::default(), &sky(0.0, false), 0.0, &project)
                .expect("cube")
        )
    ));
    got.push(format!(
        "cube-rot|{}",
        sum_ops(
            &q2_sky_sides(&cube, Vec3f64::default(), &sky(0.01, true), 12.5, &project)
                .expect("cube-rot")
        )
    ));
    let quad = MaterialGeometry {
        vertices: vec![
            vtx(-50.0, -50.0, 50.0),
            vtx(50.0, -50.0, 50.0),
            vtx(50.0, 50.0, 50.0),
            vtx(-50.0, 50.0, 50.0),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
    };
    got.push(format!(
        "quad|{}",
        sum_ops(
            &q2_sky_sides(&quad, Vec3f64::default(), &sky(0.0, false), 0.0, &project)
                .expect("quad")
        )
    ));
    let origin = Vec3f64 {
        x: 30.0,
        y: -20.0,
        z: 10.0,
    };
    got.push(format!(
        "cube-offset|{}",
        sum_ops(
            &q2_sky_sides(&cube, origin, &sky(0.0, false), 0.0, &project).expect("cube-offset")
        )
    ));
    got.push(format!(
        "quad-rotstatic|{}",
        sum_ops(
            &q2_sky_sides(&quad, Vec3f64::default(), &sky(0.02, false), 0.0, &project)
                .expect("quad-rotstatic")
        )
    ));
    got.push(format!(
        "empty|{}",
        sum_ops(
            &q2_sky_sides(
                &MaterialGeometry::default(),
                Vec3f64::default(),
                &sky(0.0, false),
                0.0,
                &project
            )
            .expect("empty")
        )
    ));
    let far = Vec3f64 {
        x: 1000.0,
        y: 1000.0,
        z: 1000.0,
    };
    got.push(format!(
        "quad-far|{}",
        sum_ops(&q2_sky_sides(&quad, far, &sky(0.0, false), 0.0, &project).expect("quad-far"))
    ));
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}
