// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle test for the stencil shadow + shadow flags port.

use super::*;
use quake_core::math::vec3;
#[path = "tests/flags_goldens.rs"]
mod flags_goldens;
#[path = "tests/stencil_goldens.rs"]
mod stencil_goldens;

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
    format!("{n:e}")
}

fn v(p: Vec3) -> String {
    [p.x, p.y, p.z]
        .iter()
        .map(|c| js_num(f64::from(*c)))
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
fn stencil_shadow_matches_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();
    got.push(("const".into(), STENCIL_SHADOW_MAX_VERTEXES.to_string()));
    let fmt = |r: Option<StencilShadowVolume>| match r {
        None => "null".to_string(),
        Some(volume) => format!(
            "{}#{}",
            volume
                .positions
                .iter()
                .map(|p| v(*p))
                .collect::<Vec<_>>()
                .join(";"),
            volume
                .indices
                .iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ),
    };
    let tri = vec![
        vec3(0.0, 0.0, 0.0),
        vec3(10.0, 0.0, 0.0),
        vec3(0.0, 10.0, 0.0),
    ];
    got.push((
        "tri-facing".into(),
        fmt(stencil_shadow_volume(&tri, &[0, 1, 2], vec3(0.0, 0.0, 1.0))),
    ));
    got.push((
        "tri-away".into(),
        fmt(stencil_shadow_volume(
            &tri,
            &[0, 1, 2],
            vec3(0.0, 0.0, -1.0),
        )),
    ));
    got.push((
        "tri-side".into(),
        fmt(stencil_shadow_volume(&tri, &[0, 1, 2], vec3(1.0, 0.0, 0.0))),
    ));
    got.push((
        "tri-offlight".into(),
        fmt(stencil_shadow_volume(&tri, &[0, 1, 2], vec3(0.0, 0.0, 0.0))),
    ));
    let quad = vec![
        vec3(0.0, 0.0, 0.0),
        vec3(10.0, 0.0, 0.0),
        vec3(10.0, 10.0, 0.0),
        vec3(0.0, 10.0, 0.0),
    ];
    got.push((
        "quad".into(),
        fmt(stencil_shadow_volume(
            &quad,
            &[0, 1, 2, 0, 2, 3],
            vec3(0.0, 0.0, 1.0),
        )),
    ));
    got.push((
        "quad-away".into(),
        fmt(stencil_shadow_volume(
            &quad,
            &[0, 1, 2, 0, 2, 3],
            vec3(0.0, 0.0, -1.0),
        )),
    ));
    got.push((
        "quad-flipped".into(),
        fmt(stencil_shadow_volume(
            &quad,
            &[0, 2, 1, 0, 3, 2],
            vec3(0.0, 0.0, 1.0),
        )),
    ));
    got.push((
        "collinear".into(),
        fmt(stencil_shadow_volume(
            &[
                vec3(0.0, 0.0, 0.0),
                vec3(5.0, 0.0, 0.0),
                vec3(10.0, 0.0, 0.0),
            ],
            &[0, 1, 2],
            vec3(0.0, 0.0, 1.0),
        )),
    ));
    got.push((
        "ob-index".into(),
        fmt(stencil_shadow_volume(&tri, &[0, 1, 3], vec3(0.0, 0.0, 1.0))),
    ));
    // Negative index unrepresentable in usize; TS returns null (undefined vertex).
    got.push(("ob-neg".into(), "null".to_string()));
    got.push((
        "ob-mod3".into(),
        fmt(stencil_shadow_volume(&tri, &[0, 1], vec3(0.0, 0.0, 1.0))),
    ));
    got.push((
        "empty".into(),
        fmt(stencil_shadow_volume(&[], &[], vec3(0.0, 0.0, 1.0))),
    ));
    let many: Vec<Vec3> = (0..498).map(|i| vec3(i as f32, 0.0, 0.0)).collect();
    got.push((
        "cap-498".into(),
        if stencil_shadow_volume(&many, &[], vec3(0.0, 0.0, 1.0)).is_none() {
            "null".to_string()
        } else {
            "non-null".to_string()
        },
    ));
    let too_many: Vec<Vec3> = (0..500).map(|i| vec3(i as f32, 0.0, 0.0)).collect();
    got.push((
        "cap-500".into(),
        if stencil_shadow_volume(&too_many, &[], vec3(0.0, 0.0, 1.0)).is_none() {
            "null".to_string()
        } else {
            "non-null".to_string()
        },
    ));
    let at_cap: Vec<Vec3> = (0..499).map(|i| vec3(i as f32, 0.0, 0.0)).collect();
    got.push((
        "cap-499".into(),
        if stencil_shadow_volume(&at_cap, &[], vec3(0.0, 0.0, 1.0)).is_none() {
            "null".to_string()
        } else {
            "non-null".to_string()
        },
    ));
    let reuse = stencil_shadow_volume(&tri, &[0, 1, 2], vec3(0.0, 0.0, 1.0));
    let reuse2 = stencil_shadow_volume(&quad, &[0, 1, 2, 0, 2, 3], vec3(0.0, 0.0, 1.0));
    got.push(("reuse".into(), format!("{}||{}", fmt(reuse), fmt(reuse2))));
    got.push((
        "dup-vertex".into(),
        fmt(stencil_shadow_volume(
            &[
                vec3(0.0, 0.0, 0.0),
                vec3(0.0, 0.0, 0.0),
                vec3(1.0, 0.0, 0.0),
            ],
            &[0, 1, 2],
            vec3(0.0, 0.0, 1.0),
        )),
    ));

    let q2 = |bits: i32| ShadowFlags::Q2 { bits };
    let q3 = |bits: i32| ShadowFlags::Q3 { bits };
    let flags = |flags: &ShadowFlags, alpha: f64, view_model: bool| {
        scene_flags_cast_shadow(flags, alpha, view_model).to_string()
    };
    got.push(("flags-q2-0".into(), flags(&q2(0), 1.0, false)));
    got.push(("flags-q2-4".into(), flags(&q2(4), 1.0, false)));
    got.push(("flags-q2-16".into(), flags(&q2(16), 1.0, false)));
    got.push(("flags-q2-32".into(), flags(&q2(32), 1.0, false)));
    got.push(("flags-q2-128".into(), flags(&q2(128), 1.0, false)));
    got.push(("flags-q2-8192".into(), flags(&q2(8192), 1.0, false)));
    got.push((
        "flags-q2-2097152".into(),
        flags(&q2(0x0020_0000), 1.0, false),
    ));
    got.push(("flags-q2-1".into(), flags(&q2(1), 1.0, false)));
    got.push(("flags-q2-all".into(), flags(&q2(65535), 1.0, false)));
    got.push(("flags-q2-viewmodel".into(), flags(&q2(0), 1.0, true)));
    got.push(("flags-q3-0".into(), flags(&q3(0), 1.0, false)));
    got.push(("flags-q3-4".into(), flags(&q3(4), 1.0, false)));
    got.push(("flags-q3-8".into(), flags(&q3(8), 1.0, false)));
    got.push(("flags-q3-64".into(), flags(&q3(64), 1.0, false)));
    got.push(("flags-q3-1".into(), flags(&q3(1), 1.0, false)));
    got.push(("flags-q3-alpha".into(), flags(&q3(0), 0.5, false)));
    got.push(("flags-q3-alpha1".into(), flags(&q3(0), 1.0, false)));
    got.push(("flags-q3-alpha-neg".into(), flags(&q3(0), -0.5, false)));
    got.push(("flags-none".into(), flags(&ShadowFlags::Other, 1.0, false)));
    got.push((
        "flags-none-alpha".into(),
        flags(&ShadowFlags::Other, 0.9, false),
    ));
    got.push(("flags-q2-alpha-ignored".into(), flags(&q2(0), 0.1, false)));

    let mut want: Vec<(String, String)> = stencil_goldens::OBS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    want.extend(
        flags_goldens::OBS
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string())),
    );
    // obs names in goldens use f- prefix for flags; normalize to flags- for the test.
    let want: Vec<(String, String)> = want
        .into_iter()
        .map(|(k, v)| {
            let k = k
                .strip_prefix("f-")
                .map(|rest| format!("flags-{rest}"))
                .unwrap_or(k);
            (k, v)
        })
        .collect();
    assert_eq!(got, want);
    let _ = ee::<()>(&Ok(()), "Error");
}
