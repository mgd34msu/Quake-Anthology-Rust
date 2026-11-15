// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle test for the MD3 world envelope port.

use super::*;
use quake_contracts::math::Axis;
use quake_core::math::vec3;
#[path = "tests/md3b_goldens.rs"]
mod md3b_goldens;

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
    n.to_string()
}

fn v(p: Vec3) -> String {
    [p.x, p.y, p.z]
        .iter()
        .map(|c| js_num(f64::from(*c)))
        .collect::<Vec<_>>()
        .join(",")
}

fn fmt(bounds: Option<Bounds>) -> String {
    match bounds {
        None => "null".to_string(),
        Some(bounds) => format!("{}|{}", v(bounds.min), v(bounds.max)),
    }
}

fn frame(positions: Vec<Vec3>, tex: usize) -> Md3SurfaceFrame {
    Md3SurfaceFrame {
        positions,
        texcoord_count: tex,
    }
}

#[test]
fn md3_bounds_match_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();
    let t0 = ModelTransform {
        origin: vec3(10.0, 20.0, 30.0),
        axis: Axis {
            forward: vec3(1.0, 0.0, 0.0),
            left: vec3(0.0, 1.0, 0.0),
            up: vec3(0.0, 0.0, 1.0),
        },
        scale: vec3(2.0, 3.0, 4.0),
    };
    let t1 = ModelTransform {
        origin: vec3(0.0, 0.0, 0.0),
        axis: Axis {
            forward: vec3(0.0, 1.0, 0.0),
            left: vec3(-1.0, 0.0, 0.0),
            up: vec3(0.0, 0.0, 1.0),
        },
        scale: vec3(1.0, 1.0, 1.0),
    };
    let model = Md3Model {
        surfaces: vec![
            vec![
                frame(vec![vec3(-1.0, -2.0, -3.0), vec3(4.0, 5.0, 6.0)], 5),
                frame(vec![vec3(0.0, 0.0, 0.0), vec3(1.0, 1.0, 1.0)], 5),
            ],
            vec![
                frame(vec![vec3(2.0, 2.0, 2.0)], 1),
                frame(vec![vec3(3.0, 3.0, 3.0)], 1),
            ],
        ],
    };
    got.push((
        "env-basic".into(),
        fmt(md3_world_envelope(&model, 0, 1, 0.0, &t0)),
    ));
    got.push((
        "env-frame1".into(),
        fmt(md3_world_envelope(&model, 1, 0, 0.0, &t0)),
    ));
    got.push((
        "env-lerp".into(),
        fmt(md3_world_envelope(&model, 1, 0, 0.5, &t0)),
    ));
    got.push((
        "env-lerp-partial".into(),
        fmt(md3_world_envelope(&model, 1, 0, 0.25, &t0)),
    ));
    got.push((
        "env-lerp-over".into(),
        fmt(md3_world_envelope(&model, 1, 0, 1.5, &t0)),
    ));
    got.push((
        "env-lerp-neg".into(),
        fmt(md3_world_envelope(&model, 1, 0, -0.5, &t0)),
    ));
    got.push((
        "env-rotated".into(),
        fmt(md3_world_envelope(&model, 0, 1, 0.0, &t1)),
    ));
    got.push((
        "env-lerp-rotated".into(),
        fmt(md3_world_envelope(&model, 1, 0, 0.5, &t1)),
    ));
    got.push((
        "env-frame-oob".into(),
        fmt(md3_world_envelope(&model, 5, 0, 0.0, &t0)),
    ));
    got.push((
        "env-prev-oob-with-back".into(),
        fmt(md3_world_envelope(&model, 0, 9, 0.5, &t0)),
    ));
    got.push((
        "env-back-nan".into(),
        fmt(md3_world_envelope(&model, 0, 1, f32::NAN, &t0)),
    ));
    got.push((
        "env-back-inf".into(),
        fmt(md3_world_envelope(&model, 0, 1, f32::INFINITY, &t0)),
    ));

    let mismatch = Md3Model {
        surfaces: vec![vec![
            frame(vec![vec3(0.0, 0.0, 0.0)], 1),
            frame(vec![vec3(0.0, 0.0, 0.0), vec3(1.0, 1.0, 1.0)], 1),
        ]],
    };
    got.push((
        "env-count-mismatch".into(),
        fmt(md3_world_envelope(&mismatch, 0, 1, 0.5, &t0)),
    ));

    let over_tex = Md3Model {
        surfaces: vec![vec![frame(
            vec![vec3(0.0, 0.0, 0.0), vec3(1.0, 1.0, 1.0)],
            1,
        )]],
    };
    got.push((
        "env-over-tex".into(),
        fmt(md3_world_envelope(&over_tex, 0, 0, 0.0, &t0)),
    ));

    let nan_model = Md3Model {
        surfaces: vec![vec![frame(
            vec![vec3(0.0, 0.0, 0.0), vec3(f32::NAN, 1.0, 1.0)],
            2,
        )]],
    };
    got.push((
        "env-nan-vertex".into(),
        fmt(md3_world_envelope(&nan_model, 0, 0, 0.0, &t0)),
    ));

    let inf_model = Md3Model {
        surfaces: vec![vec![frame(
            vec![vec3(0.0, 0.0, 0.0), vec3(f32::INFINITY, 1.0, 1.0)],
            2,
        )]],
    };
    got.push((
        "env-inf-vertex".into(),
        fmt(md3_world_envelope(&inf_model, 0, 0, 0.0, &t0)),
    ));

    let empty_model = Md3Model { surfaces: vec![] };
    got.push((
        "env-empty".into(),
        fmt(md3_world_envelope(&empty_model, 0, 0, 0.0, &t0)),
    ));

    let no_verts = Md3Model {
        surfaces: vec![vec![frame(vec![], 0)]],
    };
    got.push((
        "env-no-verts".into(),
        fmt(md3_world_envelope(&no_verts, 0, 0, 0.0, &t0)),
    ));

    let want: Vec<(String, String)> = md3b_goldens::OBS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    assert_eq!(got, want);
}
