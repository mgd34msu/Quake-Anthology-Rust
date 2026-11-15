// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use std::collections::HashMap;

mod deform_goldens;
use deform_goldens::OBS;

fn fmt15(value: f64) -> String {
    // Number.prototype.toPrecision(15): exactly 15 significant digits.
    if value == 0.0 {
        return "0.00000000000000".to_string();
    }
    let text = format!("{value:.14e}"); // d.dddddddddddddd e exp  (15 sig digits, half-even)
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

fn vertex(x: f64, y: f64, z: f64, nx: f64, ny: f64, nz: f64, u: f64) -> MaterialVertex {
    MaterialVertex {
        position: Vec3f64 { x, y, z },
        tex_coord: crate::vmath::Vec2f64 { x: u, y: 0.0 },
        lightmap_coord: crate::vmath::Vec2f64 { x: 0.0, y: 0.0 },
        normal: Vec3f64 {
            x: nx,
            y: ny,
            z: nz,
        },
        color: crate::vmath::Vec4f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 255.0,
        },
    }
}

fn geometry_state(
    vertices: Vec<MaterialVertex>,
    indices: Vec<i64>,
    render_text: Vec<String>,
) -> MaterialDeformState {
    MaterialDeformState::new(
        MaterialGeometry { vertices, indices },
        1.0,
        render_text,
        Some("test".to_string()),
    )
}

fn axis() -> Axis {
    Axis {
        forward: Vec3f64 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        left: Vec3f64 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        up: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    }
}

fn view() -> DeformView {
    DeformView {
        axis: axis(),
        mirror: false,
        entity_axis: None,
        non_normalized_axis: None,
    }
}

fn positions(geometry: &MaterialGeometry) -> String {
    geometry
        .vertices
        .iter()
        .map(|vertex| {
            [
                fmt15(vertex.position.x as f64),
                fmt15(vertex.position.y as f64),
                fmt15(vertex.position.z as f64),
            ]
            .join(",")
        })
        .collect::<Vec<_>>()
        .join(";")
}

fn normals(geometry: &MaterialGeometry) -> String {
    geometry
        .vertices
        .iter()
        .map(|vertex| {
            [
                fmt15(vertex.normal.x as f64),
                fmt15(vertex.normal.y as f64),
                fmt15(vertex.normal.z as f64),
            ]
            .join(",")
        })
        .collect::<Vec<_>>()
        .join(";")
}

#[test]
fn goldens_match() {
    let mut observed: HashMap<String, String> = HashMap::new();
    let noise = RendererNoise::new();
    observed.insert(
        "noise".to_string(),
        [
            noise.sample(0.3, 1.7, -2.2, 3.1),
            noise.sample(10.5, -4.25, 100.0, 0.0),
            noise.sample(-3.75, 2.5, 0.125, 7.75),
        ]
        .iter()
        .map(|value| js_full(*value))
        .collect::<Vec<_>>()
        .join(","),
    );
    {
        let mut tess = geometry_state(
            vec![
                vertex(1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0),
                vertex(0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0),
                vertex(0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0),
                vertex(1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0),
            ],
            vec![0, 1, 3, 3, 1, 2],
            vec![],
        );
        let geometry = deform_geometry(
            &mut tess,
            &[VertexDeformation::AutoSprite],
            &view(),
            1.0,
            &noise,
            None,
        )
        .expect("sprite");
        observed.insert(
            "sprite".to_string(),
            format!(
                "{}|{}|{}",
                geometry.vertices.len(),
                geometry.indices.len(),
                positions(&geometry)
            ),
        );
    }
    {
        let mut tess = geometry_state(
            vec![
                vertex(0.0, 0.0, 5.0, 0.0, 0.0, 1.0, 0.0),
                vertex(3.0, 0.0, 5.0, 0.0, 0.0, 1.0, 0.0),
                vertex(0.0, 4.0, 5.0, 0.0, 0.0, 1.0, 0.0),
                vertex(0.0, 0.0, 8.0, 0.0, 0.0, 1.0, 0.0),
            ],
            vec![0, 1, 3, 3, 1, 2],
            vec![],
        );
        let context = ProjectionShadowContext {
            axis: axis(),
            origin: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 10.0,
            },
            shadow_plane: 0.0,
            light_dir: Vec3f64 {
                x: 0.5,
                y: 0.25,
                z: -1.0,
            },
        };
        let geometry = deform_geometry(
            &mut tess,
            &[VertexDeformation::ProjectionShadow],
            &view(),
            1.0,
            &noise,
            Some(&context),
        )
        .expect("pshadow");
        observed.insert("pshadow".to_string(), positions(&geometry));
    }
    {
        let mut tess = geometry_state(
            vec![
                vertex(1.0, 2.0, 3.0, 0.0, 0.0, 1.0, 0.0),
                vertex(4.0, 5.0, 6.0, 0.0, 0.0, 1.0, 0.0),
                vertex(-1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0),
                vertex(2.0, 2.0, 2.0, 0.0, 0.0, 1.0, 0.0),
            ],
            vec![0, 1, 3],
            vec![],
        );
        let wave = Waveform {
            kind: WaveKind::Sin,
            base: 0.5,
            amplitude: 0.5,
            phase: 0.0,
            frequency: 1.0,
        };
        let geometry = deform_geometry(
            &mut tess,
            &[VertexDeformation::Move {
                direction: Vec3f64 {
                    x: 0.1,
                    y: 0.2,
                    z: 0.3,
                },
                wave,
            }],
            &view(),
            0.5,
            &noise,
            None,
        )
        .expect("move");
        observed.insert("move".to_string(), positions(&geometry));
    }
    {
        let mut tess = geometry_state(
            vec![
                vertex(1.0, 2.0, 3.0, 0.0, 0.0, 1.0, 0.0),
                vertex(4.0, 5.0, 6.0, 0.0, 0.0, 1.0, 0.0),
                vertex(-1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0),
                vertex(2.0, 2.0, 2.0, 0.0, 0.0, 1.0, 0.0),
            ],
            vec![0, 1, 3],
            vec![],
        );
        let wave = Waveform {
            kind: WaveKind::Sin,
            base: 0.5,
            amplitude: 0.5,
            phase: 0.0,
            frequency: 1.0,
        };
        let geometry = deform_geometry(
            &mut tess,
            &[VertexDeformation::Wave { spread: 0.01, wave }],
            &view(),
            0.5,
            &noise,
            None,
        )
        .expect("wave");
        observed.insert("wave".to_string(), positions(&geometry));
    }
    {
        let mut tess = geometry_state(
            vec![vertex(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0)],
            vec![],
            vec![],
        );
        let wave_none = Waveform {
            kind: WaveKind::None,
            base: 0.0,
            amplitude: 0.0,
            phase: 0.0,
            frequency: 0.0,
        };
        observed.insert(
            "wave-none".to_string(),
            deform_geometry(
                &mut tess,
                &[VertexDeformation::Move {
                    direction: Vec3f64 {
                        x: 1.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    wave: wave_none,
                }],
                &view(),
                1.0,
                &noise,
                None,
            )
            .err()
            .expect("err")
            .trim_end()
            .to_string(),
        );
        let wave_noise = Waveform {
            kind: WaveKind::Noise,
            base: 0.0,
            amplitude: 0.0,
            phase: 0.0,
            frequency: 0.0,
        };
        observed.insert(
            "wave-noise".to_string(),
            deform_geometry(
                &mut tess,
                &[VertexDeformation::Move {
                    direction: Vec3f64 {
                        x: 1.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    wave: wave_noise,
                }],
                &view(),
                1.0,
                &noise,
                None,
            )
            .err()
            .expect("err")
            .trim_end()
            .to_string(),
        );
    }
    {
        let quad = || {
            vec![
                vertex(1.0, 2.0, 3.0, 0.0, 0.0, 1.0, 0.5),
                vertex(-2.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.25),
                vertex(3.0, -1.0, 2.0, 1.0, 0.0, 0.0, 0.75),
                vertex(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.125),
            ]
        };
        let mut tess = geometry_state(quad(), vec![0, 1, 3], vec![]);
        let geometry = deform_geometry(
            &mut tess,
            &[VertexDeformation::Normal {
                amplitude: 0.5,
                frequency: 2.0,
            }],
            &view(),
            1.5,
            &noise,
            None,
        )
        .expect("normal");
        observed.insert("normal".to_string(), normals(&geometry));
        let mut tess = geometry_state(quad(), vec![0, 1, 3], vec![]);
        let geometry = deform_geometry(
            &mut tess,
            &[VertexDeformation::Bulge {
                width: 10.0,
                height: 20.0,
                speed: 30.0,
            }],
            &view(),
            1.5,
            &noise,
            None,
        )
        .expect("bulge");
        observed.insert("bulge".to_string(), positions(&geometry));
    }
    {
        let mut tess = geometry_state(
            vec![
                vertex(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0),
                vertex(10.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0),
                vertex(10.0, 10.0, 4.0, 0.0, 0.0, 1.0, 0.0),
                vertex(0.0, 10.0, 4.0, 0.0, 0.0, 1.0, 0.0),
            ],
            vec![0, 1, 3, 3, 1, 2],
            vec!["AB".to_string()],
        );
        let geometry = deform_geometry(
            &mut tess,
            &[VertexDeformation::Text { index: 0 }],
            &view(),
            1.0,
            &noise,
            None,
        )
        .expect("text");
        observed.insert(
            "text".to_string(),
            format!("{}|{}", geometry.vertices.len(), geometry.indices.len()),
        );
    }
    {
        let mut tess = geometry_state(
            vec![
                vertex(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0),
                vertex(4.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0),
                vertex(0.0, 5.0, 0.0, 0.0, 0.0, 1.0, 0.0),
                vertex(4.0, 5.0, 0.0, 0.0, 0.0, 1.0, 0.0),
            ],
            vec![0, 1, 3, 3, 1, 2],
            vec![],
        );
        let geometry = deform_geometry(
            &mut tess,
            &[VertexDeformation::AutoSprite2],
            &view(),
            1.0,
            &noise,
            None,
        )
        .expect("pivot");
        observed.insert("pivot".to_string(), positions(&geometry));
    }
    assert_eq!(
        observed.get("noise").expect("noise"),
        OBS.iter()
            .find(|(key, _)| *key == "noise")
            .expect("noise obs")
            .1,
        "key noise"
    );
    for (key, expected) in OBS {
        assert_eq!(
            observed.get(*key).expect("observed key"),
            *expected,
            "key {key}"
        );
    }
}

fn js_full(value: f64) -> String {
    if value == value.trunc() && value.is_finite() && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value:?}")
    }
}
