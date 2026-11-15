// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

mod quat_goldens;
use quat_goldens::OBS;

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

fn vec3(v: &Vec3f64) -> String {
    [v.x, v.y, v.z]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn vec4(v: &Vec4f64) -> String {
    [v.x, v.y, v.z, v.w]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

#[allow(clippy::approx_constant)]
const S: f64 = 0.7071067811865476;

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    got.push(format!(
        "md5|{}",
        vec4(&md5_quaternion(Vec3f64 {
            x: 1.0,
            y: 0.0,
            z: 0.0
        }))
    ));
    got.push(format!(
        "md5-neg|{}",
        vec4(&md5_quaternion(Vec3f64 {
            x: 2.0,
            y: 0.0,
            z: 0.0
        }))
    ));
    got.push(format!(
        "md5-zero|{}",
        vec4(&md5_quaternion(Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0
        }))
    ));
    got.push(format!(
        "conj|{}",
        vec4(&conjugate_quaternion(Vec4f64 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
            w: 4.0
        }))
    ));
    got.push(format!(
        "mul|{}",
        vec4(&multiply_quaternion(
            Vec4f64 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
                w: 4.0
            },
            Vec4f64 {
                x: 5.0,
                y: 6.0,
                z: 7.0,
                w: 8.0
            }
        ))
    ));
    got.push(format!(
        "norm|{}",
        vec4(&normalize_quaternion(Vec4f64 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
            w: 4.0
        }))
    ));
    got.push(format!(
        "norm0|{}",
        vec4(&normalize_quaternion(Vec4f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0
        }))
    ));
    got.push(format!(
        "rot|{}",
        vec3(&rotate_quaternion(
            Vec4f64 {
                x: 0.0,
                y: 0.0,
                z: S,
                w: S
            },
            Vec3f64 {
                x: 1.0,
                y: 0.0,
                z: 0.0
            }
        ))
    ));
    got.push(format!(
        "rotx|{}",
        vec3(&rotate_quaternion(
            Vec4f64 {
                x: S,
                y: 0.0,
                z: 0.0,
                w: S
            },
            Vec3f64 {
                x: 0.0,
                y: 1.0,
                z: 0.0
            }
        ))
    ));
    got.push(format!(
        "rax|{}",
        vec3(&rotate_quaternion_axis(
            &Vec4f64 {
                x: S,
                y: 0.0,
                z: 0.0,
                w: S
            },
            Vec3f64 {
                x: 0.0,
                y: 1.0,
                z: 0.0
            }
        ))
    ));
    got.push(format!(
        "raxz|{}",
        vec3(&rotate_quaternion_axis(
            &Vec4f64 {
                x: 0.0,
                y: 0.0,
                z: S,
                w: S
            },
            Vec3f64 {
                x: 10.0,
                y: 20.0,
                z: 30.0
            }
        ))
    ));
    got.push(format!(
        "rows|{}",
        quaternion_rotation_rows(&Vec4f64 {
            x: 0.5,
            y: 0.5,
            z: 0.5,
            w: 0.5
        })
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
    ));
    got.push(format!(
        "rowv|{}",
        vec3(&rotate_quaternion_rows(
            &quaternion_rotation_rows(&Vec4f64 {
                x: S,
                y: 0.0,
                z: 0.0,
                w: S
            }),
            Vec3f64 {
                x: 0.0,
                y: 1.0,
                z: 0.0
            }
        ))
    ));
    got.push(format!(
        "slerp-0|{}",
        vec4(&slerp_quaternion(
            &Vec4f64 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0
            },
            &Vec4f64 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
                w: 0.0
            },
            0.0
        ))
    ));
    got.push(format!(
        "slerp-1|{}",
        vec4(&slerp_quaternion(
            &Vec4f64 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0
            },
            &Vec4f64 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
                w: 0.0
            },
            1.0
        ))
    ));
    got.push(format!(
        "slerp-half|{}",
        vec4(&slerp_quaternion(
            &Vec4f64 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0
            },
            &Vec4f64 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
                w: 0.0
            },
            0.5
        ))
    ));
    got.push(format!(
        "slerp-neg|{}",
        vec4(&slerp_quaternion(
            &Vec4f64 {
                x: 0.0,
                y: 0.0,
                z: -1.0,
                w: 0.0
            },
            &Vec4f64 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0
            },
            0.25
        ))
    ));
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}
