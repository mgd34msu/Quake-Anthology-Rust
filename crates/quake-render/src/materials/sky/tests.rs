// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

mod sky_goldens;
use sky_goldens::OBS;

fn fmt15(value: f64) -> String {
    // Number.prototype.toPrecision(15) plus NaN/Infinity spellings.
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
    let text = format!("{value:.14e}");
    let (mant, exp) = text.split_once('e').expect("scientific");
    let exponent: i32 = exp.parse().expect("exponent");
    let negative = mant.starts_with('-');
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let point = exponent + 1;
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

fn vec2(v: Vec2f64) -> String {
    [v.x, v.y]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn vec3(v: Vec3f64) -> String {
    [v.x, v.y, v.z]
        .iter()
        .map(|n| fmt15(*n))
        .collect::<Vec<_>>()
        .join(",")
}

fn err<T, F: FnOnce() -> T>(f: F) -> String {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(_) => "ok".to_string(),
        Err(payload) => {
            let message = if let Some(text) = payload.downcast_ref::<&str>() {
                text.to_string()
            } else if let Some(text) = payload.downcast_ref::<String>() {
                text.clone()
            } else {
                "unknown panic".to_string()
            };
            format!(
                "RangeError:{}",
                message.trim().split('\n').next().unwrap_or("")
            )
        }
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
        tex_coord: Vec2f64::default(),
        lightmap_coord: Vec2f64::default(),
        color: Vec4f64 {
            x: 255.0,
            y: 255.0,
            z: 255.0,
            w: 255.0,
        },
    }
}

#[test]
fn goldens_match() {
    let mut got: Vec<String> = Vec::new();
    got.push(format!("suffixes|{}", SKY_FACE_SUFFIXES.join(",")));
    for face in 0..6 {
        got.push(format!(
            "sv{face}|{}",
            vec3(sky_vector(face, 0.5, -0.25, 1.0))
        ));
    }
    got.push(format!(
        "sv-size|{}|{}",
        vec3(sky_vector(4, 1.0, -2.0, 100.0)),
        vec3(sky_vector(2, -1.5, 3.0, 7.3))
    ));
    got.push(format!("sv-bad|{}", err(|| sky_vector(6, 0.0, 0.0, 1.0))));
    for (face, s, t, h) in [
        (0, 0.5, -0.25, 100.0),
        (2, -1.0, 1.0, 50.0),
        (5, 0.0, 0.0, -100.0),
        (4, 2.0, -3.0, 0.0),
    ] {
        got.push(format!(
            "cloud{face}|{}",
            vec2(cloud_tex_coord(face, s, t, h))
        ));
    }
    got.push(format!(
        "cloud-nan|{}",
        err(|| cloud_tex_coord(0, 0.0, 0.0, f64::NAN))
    ));
    {
        let mut builder = SkyBuilder::new();
        builder.initialize_cloud_coordinates(100.0);
        let mesh = MaterialGeometry {
            vertices: vec![
                vtx(1000.0, 0.0, 0.0),
                vtx(0.0, 1000.0, 0.0),
                vtx(0.0, 0.0, 1000.0),
            ],
            indices: vec![0, 1, 2],
        };
        let mesh2 = MaterialGeometry {
            vertices: vec![
                vtx(-1000.0, -500.0, -1000.0),
                vtx(1000.0, -500.0, -1000.0),
                vtx(0.0, 1000.0, 1000.0),
            ],
            indices: vec![0, 1, 2],
        };
        let origin = Vec3f64 {
            x: 10.0,
            y: -20.0,
            z: 30.0,
        };
        builder.clip(&[mesh, mesh2], origin);
        let sky = builder.build(origin, 2000.0);
        got.push(format!("box-count|{}", sky.r#box.len()));
        for face in &sky.r#box {
            got.push(format!(
                "face{}|v:{}|i:{}|strips:{}",
                face.face,
                face.geometry.vertices.len(),
                face.geometry.indices.len(),
                face.strips
                    .iter()
                    .map(|s| s
                        .iter()
                        .map(|v| v.to_string())
                        .collect::<Vec<_>>()
                        .join(","))
                    .collect::<Vec<_>>()
                    .join(";")
            ));
            got.push(format!(
                "face{}-verts|{}",
                face.face,
                face.geometry
                    .vertices
                    .iter()
                    .map(|v| format!(
                        "{}/{}/{}",
                        vec3(v.position),
                        vec3(v.normal),
                        vec2(v.tex_coord)
                    ))
                    .collect::<Vec<_>>()
                    .join(";")
            ));
        }
        got.push(format!(
            "clouds-count|{}|{}",
            sky.clouds.vertices.len(),
            sky.clouds.indices.len()
        ));
        got.push(format!(
            "clouds|`{}",
            sky.clouds
                .vertices
                .iter()
                .map(|v| vec2(v.tex_coord))
                .collect::<Vec<_>>()
                .join(";")
        ));
    }
    {
        let mut builder = SkyBuilder::new();
        builder.initialize_cloud_coordinates(-100.0);
        builder.clip(&[], Vec3f64::default());
        let sky = builder.build(Vec3f64::default(), 1000.0);
        got.push(format!(
            "empty|{}|{}",
            sky.r#box.len(),
            sky.clouds.vertices.len()
        ));
    }
    assert_eq!(got.len(), OBS.len(), "observation count");
    for (index, (key, want)) in OBS.iter().zip(got.iter()).enumerate() {
        assert_eq!(key, want, "observation {index}");
    }
}
