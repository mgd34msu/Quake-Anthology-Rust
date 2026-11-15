// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle test for the alias lighting port.

use super::*;
#[path = "tests/alias_goldens.rs"]
mod alias_goldens;

fn js_num(n: f64) -> String {
    if !n.is_finite() {
        return n.to_string();
    }
    if n == 0.0 {
        return "0".to_string();
    }
    let a = n.abs();
    if (1e-6..1e21).contains(&a) {
        let v: f64 = format!("{n:.11e}").parse().unwrap_or(n);
        let mut text = if v == v.trunc() && v.abs() < 1e15 {
            format!("{}", v as i64)
        } else {
            format!("{v}")
        };
        if text == "-0" {
            text = "0".to_string();
        }
        return text;
    }
    // JS String() number formatting: exponential outside [1e-6, 1e21).
    format!("{n:e}")
}

fn v(p: Vec3f64) -> String {
    [p.x, p.y, p.z]
        .iter()
        .map(|c| js_num(*c))
        .collect::<Vec<_>>()
        .join(",")
}

fn ee<T>(r: &Result<T, String>, kind: &str) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(m) => format!("ERR:{kind}:{m}"),
    }
}

#[test]
#[allow(clippy::approx_constant)]
fn alias_lighting_matches_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();
    got.push(("mask".into(), Q2_SHELL_MASK.to_string()));
    for bits in 0..32 {
        let flags: i64 = [1024, 2048, 4096, 65536, 131072]
            .iter()
            .enumerate()
            .fold(0, |acc, (i, bit)| {
                acc + if (bits >> i) & 1 == 1 { *bit } else { 0 }
            });
        got.push((
            format!("shell-{flags}"),
            match q2_shell_color(flags) {
                Some(color) => v(color),
                None => "null".to_string(),
            },
        ));
    }
    let sampled = v3(0.5, 0.4, 0.3);
    got.push((
        "alias-plain".into(),
        v(q2_alias_light(0, sampled, 0.0, false, false)),
    ));
    got.push((
        "alias-shell-red".into(),
        v(q2_alias_light(1024, sampled, 0.0, false, false)),
    ));
    got.push((
        "alias-shell-blue-double".into(),
        v(q2_alias_light(4096 | 65536, sampled, 0.0, false, false)),
    ));
    got.push((
        "alias-white-flag".into(),
        v(q2_alias_light(8, sampled, 0.0, false, false)),
    ));
    got.push((
        "alias-white-no-mono".into(),
        v(q2_alias_light(8, sampled, 0.0, true, false)),
    ));
    got.push((
        "alias-mono".into(),
        v(q2_alias_light(0, sampled, 0.0, true, false)),
    ));
    got.push((
        "alias-mono-bright".into(),
        v(q2_alias_light(0, v3(0.1, 0.05, 0.01), 0.0, true, false)),
    ));
    got.push((
        "alias-floor".into(),
        v(q2_alias_light(1, v3(0.05, 0.05, 0.05), 0.0, false, false)),
    ));
    got.push((
        "alias-floor-ok".into(),
        v(q2_alias_light(1, v3(0.5, 0.5, 0.5), 0.0, false, false)),
    ));
    got.push((
        "alias-pulse".into(),
        v(q2_alias_light(512, v3(1.0, 0.5, 0.25), 0.0, false, false)),
    ));
    got.push((
        "alias-pulse-t".into(),
        v(q2_alias_light(512, v3(1.0, 0.5, 0.25), 1.0, false, false)),
    ));
    got.push((
        "alias-infrared".into(),
        v(q2_alias_light(32768 | 8, sampled, 0.0, false, true)),
    ));
    got.push((
        "alias-infrared-off".into(),
        v(q2_alias_light(8, sampled, 0.0, false, false)),
    ));

    got.push((
        "shadow-point".into(),
        v(alias_shadow_point(
            v3(10.0, 20.0, 30.0),
            v3(0.1, -0.2, 0.5),
            100.0,
            40.0,
        )),
    ));
    got.push((
        "shadow-point2".into(),
        v(alias_shadow_point(
            v3(0.0, 0.0, -50.0),
            v3(1.0, 1.0, 1.0),
            10.0,
            10.0,
        )),
    ));
    got.push((
        "q1-shadow-point".into(),
        v(q1_alias_shadow_point(
            v3(10.0, 20.0, 30.0),
            v3(0.1, -0.2, 0.5),
            100.0,
            40.0,
        )),
    ));
    got.push((
        "q1-shadow-point2".into(),
        v(q1_alias_shadow_point(
            v3(3.14159, -2.71828, -50.5),
            v3(0.3333, -0.6666, 0.9999),
            10.0,
            10.0,
        )),
    ));

    for (name, yaw) in [
        ("dir-0", 0.0),
        ("dir-90", std::f64::consts::PI / 2.0),
        ("dir-180", std::f64::consts::PI),
        ("dir-270", 3.0 * std::f64::consts::PI / 2.0),
        ("dir-45", std::f64::consts::PI / 4.0),
        ("dir-neg", -std::f64::consts::PI / 3.0),
        ("dir-720", 4.0 * std::f64::consts::PI),
    ] {
        got.push((name.into(), v(q1_alias_shadow_direction(yaw))));
    }

    let light =
        |origin: Vec3f64, radius: f64, color: Vec3f64, kind: LightShadowKind| FragmentLight {
            origin,
            radius,
            color,
            shadow_kind: kind,
        };
    let lights = vec![
        light(
            v3(100.0, 100.0, 100.0),
            256.0,
            v3(1.0, 1.0, 1.0),
            LightShadowKind::Equirect,
        ),
        light(
            v3(0.0, 0.0, 0.0),
            256.0,
            v3(0.5, 0.5, 0.5),
            LightShadowKind::Equirect,
        ),
        light(
            v3(500.0, 0.0, 0.0),
            256.0,
            v3(1.0, 1.0, 1.0),
            LightShadowKind::Equirect,
        ),
        light(
            v3(0.0, 0.0, 0.0),
            256.0,
            v3(1.0, 1.0, 1.0),
            LightShadowKind::None,
        ),
        light(
            v3(0.0, 0.0, 0.0),
            100.0,
            v3(2.0, 1.0, 0.5),
            LightShadowKind::Equirect,
        ),
    ];
    let describe = |lights: &[ModelShadowLight]| {
        lights
            .iter()
            .map(|l| format!("{}:{}:{}", v(l.origin), js_num(l.radius), v(l.fraction)))
            .collect::<Vec<_>>()
            .join(";")
    };
    got.push((
        "fractions".into(),
        describe(&alias_shadow_light_fractions(
            v3(0.0, 0.0, 0.0),
            v3(1.0, 1.0, 1.0),
            &lights,
            1.0,
            false,
        )),
    ));
    got.push((
        "fractions-mono".into(),
        alias_shadow_light_fractions(v3(0.0, 0.0, 0.0), v3(1.0, 1.0, 1.0), &lights, 1.0, true)
            .iter()
            .map(|l| v(l.fraction))
            .collect::<Vec<_>>()
            .join(";"),
    ));
    got.push((
        "fractions-modulate".into(),
        alias_shadow_light_fractions(v3(0.0, 0.0, 0.0), v3(0.4, 0.6, 0.8), &lights, 2.0, false)
            .iter()
            .map(|l| v(l.fraction))
            .collect::<Vec<_>>()
            .join(";"),
    ));
    got.push((
        "fractions-empty".into(),
        format!(
            "{}x",
            alias_shadow_light_fractions(v3(0.0, 0.0, 0.0), v3(1.0, 1.0, 1.0), &[], 1.0, false)
                .len()
        ),
    ));
    got.push((
        "fractions-zero-shade".into(),
        format!(
            "{}x",
            alias_shadow_light_fractions(v3(0.0, 0.0, 0.0), v3(0.0, 0.0, 0.0), &lights, 1.0, false)
                .len()
        ),
    ));
    got.push((
        "divisor".into(),
        [
            alias_shade_divisor(v3(0.3, 0.8, 0.0)),
            alias_shade_divisor(v3(1.0, 1.0, 1.0)),
            alias_shade_divisor(v3(0.0, 0.0, 0.0)),
            alias_shade_divisor(v3(2.0, 0.1, 0.0)),
        ]
        .iter()
        .map(|d| js_num(*d))
        .collect::<Vec<_>>()
        .join("/"),
    ));
    let _ = ee::<()>(&Ok(()), "Error");

    let want: Vec<(String, String)> = alias_goldens::OBS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    assert_eq!(got, want);
}
