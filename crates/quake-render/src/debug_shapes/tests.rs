// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::vmath::Vec4f64 as V4;

mod dbgshape_goldens;
use dbgshape_goldens::OBS;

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

fn vec3(v: &Vec3f64) -> String {
    [v.x, v.y, v.z]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn vec4(v: &V4) -> String {
    [v.x, v.y, v.z, v.w]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

const C: V4 = V4 {
    x: 0.5,
    y: 0.25,
    z: 0.75,
    w: 1.0,
};
const C2: V4 = V4 {
    x: 0.0,
    y: 0.0,
    z: 0.5,
    w: 1.0,
};

fn v3(x: f64, y: f64, z: f64) -> Vec3f64 {
    Vec3f64 { x, y, z }
}

fn sum_lines(lines: &[DebugLine]) -> String {
    lines
        .iter()
        .map(|l| {
            format!(
                "{}>{}|{}|{}",
                vec3(&l.start),
                vec3(&l.end),
                vec4(&l.color),
                l.depth_test
            )
        })
        .collect::<Vec<_>>()
        .join(" ;; ")
}

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    got.push(format!(
        "line|{}",
        sum_lines(&debug_shape_lines(
            &DebugShape::Line {
                start: v3(1.0, 2.0, 3.0),
                end: v3(4.0, 5.0, 6.0)
            },
            C,
            true
        ))
    ));
    got.push(format!(
        "point|{}",
        sum_lines(&debug_shape_lines(
            &DebugShape::Point {
                origin: v3(10.0, 20.0, 30.0),
                size: 4.0
            },
            C,
            false
        ))
    ));
    got.push(format!(
        "bounds|{}",
        sum_lines(&debug_shape_lines(
            &DebugShape::Bounds {
                min: v3(0.0, 1.0, 2.0),
                max: v3(3.0, 4.0, 5.0)
            },
            C,
            true
        ))
    ));
    got.push(format!(
        "circle|{}",
        sum_lines(&debug_shape_lines(
            &DebugShape::Circle {
                origin: v3(1.0, 2.0, 3.0),
                radius: 8.0
            },
            C,
            true
        ))
    ));
    got.push(format!(
        "circle-big|{}",
        sum_lines(&debug_shape_lines(
            &DebugShape::Circle {
                origin: v3(0.0, 0.0, 0.0),
                radius: 24.0
            },
            C,
            true
        ))
    ));
    got.push(format!(
        "cylinder|{}",
        sum_lines(&debug_shape_lines(
            &DebugShape::Cylinder {
                origin: v3(1.0, 2.0, 3.0),
                half_height: 5.0,
                radius: 16.0
            },
            C,
            false
        ))
    ));
    got.push(format!(
        "sphere|{}",
        sum_lines(&debug_shape_lines(
            &DebugShape::Sphere {
                origin: v3(0.0, 0.0, 0.0),
                radius: 32.0
            },
            C,
            true
        ))
    ));
    got.push(format!(
        "arrow|{}",
        sum_lines(&debug_shape_lines(
            &DebugShape::Arrow {
                start: v3(0.0, 0.0, 0.0),
                end: v3(10.0, 0.0, 0.0),
                size: 2.0,
                cap_color: C2
            },
            C,
            true
        ))
    ));
    got.push(format!(
        "arrow-short|{}",
        sum_lines(&debug_shape_lines(
            &DebugShape::Arrow {
                start: v3(0.0, 0.0, 0.0),
                end: v3(1.0, 0.0, 0.0),
                size: 5.0,
                cap_color: C2
            },
            C,
            false
        ))
    ));
    got.push(format!(
        "ray|{}",
        sum_lines(&debug_shape_lines(
            &DebugShape::Ray {
                origin: v3(0.0, 0.0, 0.0),
                direction: v3(0.0, 1.0, 0.0),
                length: 10.0,
                size: 2.0
            },
            C,
            true
        ))
    ));
    assert_eq!(got.len(), 10, "shape observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}

#[test]
fn q2_debug_shape_event_wraps_lines_and_lifetime() {
    assert_eq!(rerelease_debug_lifetime(1.5), 1500);
    assert_eq!(rerelease_debug_lifetime(0.0), 0);
    assert_eq!(rerelease_debug_lifetime(-0.001), 4_294_967_295);
    let event = q2_debug_shape(
        &DebugShape::Line {
            start: v3(0.0, 0.0, 0.0),
            end: v3(1.0, 0.0, 0.0),
        },
        V4 { x: 1.0, y: 0.0, z: 0.0, w: 1.0 },
        1.5,
        true,
    );
    assert_eq!(event.lifetime_milliseconds, 1500);
    assert_eq!(event.lines.len(), 1);
    assert!(event.lines[0].depth_test);
}
