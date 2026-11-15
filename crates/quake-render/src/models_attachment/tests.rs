// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::transform::ModelTransform;
use quake_contracts::math::{Axis, Vec3};

mod attach_goldens;
use attach_goldens::OBS;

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

fn t(origin: Vec3, a: [f32; 9]) -> ModelTransform {
    ModelTransform {
        origin,
        axis: Axis {
            forward: Vec3 {
                x: a[0],
                y: a[1],
                z: a[2],
            },
            left: Vec3 {
                x: a[3],
                y: a[4],
                z: a[5],
            },
            up: Vec3 {
                x: a[6],
                y: a[7],
                z: a[8],
            },
        },
        scale: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    }
}

fn sum_t(transform: &ModelTransform) -> String {
    format!(
        "o:{}|a:{};{};{}|s:{}",
        vec3(&transform.origin),
        vec3(&transform.axis.forward),
        vec3(&transform.axis.left),
        vec3(&transform.axis.up),
        vec3(&transform.scale),
    )
}

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    let t1 = t(
        Vec3 {
            x: 10.0,
            y: 20.0,
            z: 30.0,
        },
        [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
    );
    let t2 = t(
        Vec3 {
            x: 100.0,
            y: 0.0,
            z: 0.0,
        },
        [0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
    );
    got.push(format!(
        "align-identity|{}",
        sum_t(&align_model_attachment(&t1, &t1).expect("identity"))
    ));
    got.push(format!(
        "align-rot|{}",
        sum_t(&align_model_attachment(&t1, &t2).expect("rot"))
    ));
    got.push(format!(
        "align-sym|{}",
        sum_t(&align_model_attachment(&t2, &t1).expect("sym"))
    ));
    let scaled = ModelTransform {
        origin: Vec3 {
            x: 5.0,
            y: 5.0,
            z: 5.0,
        },
        axis: t2.axis.clone(),
        scale: Vec3 {
            x: 2.0,
            y: 3.0,
            z: 4.0,
        },
    };
    got.push(format!(
        "align-scale|{}",
        sum_t(&align_model_attachment(&scaled, &scaled).expect("scale"))
    ));
    let singular = align_model_attachment(
        &t(
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        ),
        &t1,
    );
    got.push(format!(
        "align-singular|{}",
        match singular {
            Ok(result) => sum_t(&result),
            Err(message) => format!("Error:{message}"),
        }
    ));
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}
