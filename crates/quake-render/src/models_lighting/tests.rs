// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::submissions::{Q2FragmentLight, Q2ShadowProjection};
use quake_contracts::math::{Vec3, Vec4};

mod mlight_goldens;
use mlight_goldens::OBS;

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

fn vec3s(v: &Vec3) -> String {
    [f64::from(v.x), f64::from(v.y), f64::from(v.z)]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn v3(x: f64, y: f64, z: f64) -> Vec3f64 {
    Vec3f64 { x, y, z }
}

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    got.push(format!("mask|{Q2_SHELL_MASK}"));
    let shell = |flags: u64| -> String {
        match q2_shell_color(flags) {
            Some(color) => vec3(&color),
            None => "null".to_string(),
        }
    };
    got.push(format!("shell0|{}", shell(0)));
    got.push(format!("shell-r|{}", shell(1024)));
    got.push(format!("shell-rg|{}", shell(1024 | 2048)));
    got.push(format!("shell-rb|{}", shell(1024 | 4096)));
    got.push(format!("shell-all|{}", shell(1024 | 2048 | 4096)));
    got.push(format!("shell-dbl|{}", shell(65536)));
    got.push(format!("shell-rdbl|{}", shell(1024 | 65536)));
    got.push(format!("shell-blu|{}", shell(4096)));
    got.push(format!("shell-blud|{}", shell(4096 | 65536)));
    got.push(format!("shell-grnhalf|{}", shell(2048 | 131072)));
    got.push(format!("shell-half|{}", shell(131072)));
    got.push(format!("shell-mix|{}", shell(1024 | 2048 | 131072)));
    let sampled = v3(0.3, 0.4, 0.5);
    got.push(format!(
        "light-samp|{}",
        vec3(&q2_alias_light(0, sampled, 0.0, false, false))
    ));
    got.push(format!(
        "light-flag8|{}",
        vec3(&q2_alias_light(8, sampled, 0.0, false, false))
    ));
    got.push(format!(
        "light-mono|{}",
        vec3(&q2_alias_light(0, sampled, 0.0, true, false))
    ));
    got.push(format!(
        "light-shellmono|{}",
        vec3(&q2_alias_light(1024, sampled, 0.0, true, false))
    ));
    got.push(format!(
        "light-dim|{}",
        vec3(&q2_alias_light(1, v3(0.05, 0.05, 0.05), 0.0, false, false))
    ));
    got.push(format!(
        "light-pulse|{}",
        vec3(&q2_alias_light(512, sampled, 0.2, false, false))
    ));
    got.push(format!(
        "light-ir|{}",
        vec3(&q2_alias_light(32768, sampled, 0.0, false, true))
    ));
    got.push(format!(
        "light-irno|{}",
        vec3(&q2_alias_light(0, sampled, 0.0, false, true))
    ));
    got.push(format!(
        "asp|{}",
        vec3(&alias_shadow_point(
            v3(5.0, 6.0, 10.0),
            v3(0.5, 0.25, 0.0),
            100.0,
            20.0
        ))
    ));
    got.push(format!(
        "q1asp|{}",
        vec3(&q1_alias_shadow_point(
            v3(5.0, 6.0, 10.0),
            v3(0.5, 0.25, 0.0),
            100.0,
            20.0
        ))
    ));
    got.push(format!("q1dir|{}", vec3(&q1_alias_shadow_direction(1.0))));
    got.push(format!("q1dir2|{}", vec3(&q1_alias_shadow_direction(0.5))));
    let lights = [
        Q2FragmentLight {
            origin: v3f32(0.0, 0.0, 50.0),
            radius: 256.0,
            color: v3f32(0.5, 0.5, 0.5),
            scale: 1.0,
            cone: None,
            fraction: None,
            shadow: Q2ShadowProjection::None,
        },
        Q2FragmentLight {
            origin: v3f32(0.0, 0.0, 50.0),
            radius: 256.0,
            color: v3f32(1.0, 0.5, 0.5),
            scale: 1.0,
            cone: None,
            fraction: None,
            shadow: Q2ShadowProjection::Point {
                atlas_rect: Vec4 {
                    x: 0.0,
                    y: 0.0,
                    z: 32.0,
                    w: 32.0,
                },
            },
        },
    ];
    let origin = v3(0.0, 0.0, 0.0);
    let shade = v3(0.5, 0.25, 0.125);
    let fracs = alias_shadow_light_fractions(origin, shade, &lights, 1.0, false);
    got.push(format!(
        "fracs|{}",
        fracs
            .iter()
            .map(|f| format!(
                "{}:{}:{}",
                vec3s(&f.origin),
                f.radius.to_string(),
                vec3s(&f.fraction)
            ))
            .collect::<Vec<_>>()
            .join(";")
    ));
    let fracs2 = alias_shadow_light_fractions(origin, shade, &lights, 1.0, true);
    got.push(format!(
        "fracs-mono|{}",
        fracs2
            .iter()
            .map(|f| format!(
                "{}|{}|{}",
                vec3s(&f.origin),
                f.radius.to_string(),
                vec3s(&f.fraction)
            ))
            .collect::<Vec<_>>()
            .join(";")
    ));
    got.push(format!(
        "div|{}",
        fmt15(alias_shade_divisor(v3(0.25, 0.4, 0.5)))
    ));
    got.push(format!(
        "div-big|{}",
        fmt15(alias_shade_divisor(v3(1.5, 0.4, 0.5)))
    ));
    got.push(format!(
        "div-neg|{}",
        fmt15(alias_shade_divisor(v3(-1.0, -2.0, -3.0)))
    ));
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}

fn v3f32(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

fn v3_f32_of(v: &Vec3) -> Vec3 {
    *v
}
