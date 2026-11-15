// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle test for the flare port.

use super::*;
use crate::view::{ClipKind, SceneCamera};
use quake_contracts::math::{Axis, Vec4};
use quake_core::math::vec3;
#[path = "tests/flare_goldens.rs"]
mod flare_goldens;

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
fn flare_matches_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();
    for (name, path) in [
        ("img-standard", "misc/flare.tga"),
        ("img-standard-case", "MISC/FLARE.TGA"),
        ("img-psx", "sprites/psx_flare2"),
        ("img-psx-case", "SPRITES/PSX_FLARE"),
        ("img-other", "sprites/other.tga"),
        ("img-backslash", "misc\\flare.tga"),
        ("img-prefix-only", "misc/flare.tga.bak"),
        ("img-empty", ""),
    ] {
        got.push((name.into(), default_flare_image(path).to_string()));
    }
    let camera = SceneCamera {
        origin: vec3(0.0, 0.0, 0.0),
        axis: Axis {
            forward: vec3(1.0, 0.0, 0.0),
            left: vec3(0.0, 1.0, 0.0),
            up: vec3(0.0, 0.0, 1.0),
        },
        projection: [1.0; 16],
        clip: ClipKind::None,
    };
    let fmt = |geometry: FlareGeometry| {
        format!(
            "{}#{}",
            geometry
                .vertices
                .iter()
                .map(|vertex| format!(
                    "{}({},{}){}",
                    v(vertex.position),
                    js_num(f64::from(vertex.tex_coord[0])),
                    js_num(f64::from(vertex.tex_coord[1])),
                    [
                        vertex.color.x,
                        vertex.color.y,
                        vertex.color.z,
                        vertex.color.w
                    ]
                    .iter()
                    .map(|c| js_num(f64::from(*c)))
                    .collect::<Vec<_>>()
                    .join("/")
                ))
                .collect::<Vec<_>>()
                .join(";"),
            geometry
                .indices
                .iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(",")
        )
    };
    let flare = SceneFlare {
        fade_start: 100.0,
        fade_end: 500.0,
        scale: 2.0,
        color: Vec3 {
            x: 255.0,
            y: 128.0,
            z: 64.0,
        },
        rim_color: Some(Vec3 {
            x: 10.0,
            y: 20.0,
            z: 30.0,
        }),
        lock_angle: false,
    };
    got.push((
        "flare-basic".into(),
        fmt(flare_geometry(
            &flare,
            vec3(0.0, 0.0, 200.0),
            &camera,
            "sprites/other.tga",
        )),
    ));
    got.push((
        "flare-standard".into(),
        fmt(flare_geometry(
            &flare,
            vec3(0.0, 0.0, 200.0),
            &camera,
            "misc/flare.tga",
        )),
    ));
    got.push((
        "flare-locked".into(),
        fmt(flare_geometry(
            &SceneFlare {
                lock_angle: true,
                ..flare.clone()
            },
            vec3(0.0, 0.0, 200.0),
            &camera,
            "sprites/other.tga",
        )),
    ));
    got.push((
        "flare-too-close".into(),
        fmt(flare_geometry(
            &flare,
            vec3(0.0, 0.0, 50.0),
            &camera,
            "sprites/other.tga",
        )),
    ));
    got.push((
        "flare-at-start".into(),
        fmt(flare_geometry(
            &flare,
            vec3(0.0, 0.0, 100.0),
            &camera,
            "sprites/other.tga",
        )),
    ));
    got.push((
        "flare-at-end".into(),
        fmt(flare_geometry(
            &flare,
            vec3(0.0, 0.0, 500.0),
            &camera,
            "sprites/other.tga",
        )),
    ));
    got.push((
        "flare-beyond".into(),
        fmt(flare_geometry(
            &flare,
            vec3(0.0, 0.0, 900.0),
            &camera,
            "sprites/other.tga",
        )),
    ));
    got.push((
        "flare-no-rim".into(),
        fmt(flare_geometry(
            &SceneFlare {
                rim_color: None,
                ..flare.clone()
            },
            vec3(0.0, 0.0, 200.0),
            &camera,
            "sprites/other.tga",
        )),
    ));
    got.push((
        "flare-oblique".into(),
        fmt(flare_geometry(
            &flare,
            vec3(30.0, -40.0, 120.0),
            &camera,
            "sprites/other.tga",
        )),
    ));
    got.push((
        "flare-half-scale".into(),
        fmt(flare_geometry(
            &SceneFlare {
                scale: 0.5,
                ..flare.clone()
            },
            vec3(0.0, 0.0, 200.0),
            &camera,
            "sprites/psx_flare1",
        )),
    ));
    let _ = ee::<()>(&Ok(()), "Error");
    let _ = Vec4 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 0.0,
    };

    let want: Vec<(String, String)> = flare_goldens::OBS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    assert_eq!(got, want);
}
