// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle tests for the sprite port.

use super::*;
#[path = "tests/sprites_goldens.rs"]
mod sprites_goldens;

fn js_num(n: f64) -> String {
    if !n.is_finite() {
        return n.to_string();
    }
    if n == 0.0 {
        return "0".to_string();
    }
    let a = n.abs();
    if (1e-6..1e21).contains(&a) {
        let mut text = format!("{n}");
        if text == "-0" {
            text = "0".to_string();
        }
        return text;
    }
    let s = format!("{n:e}");
    if let Some(pos) = s.find('e') {
        let (mant, exp) = s.split_at(pos);
        let exp = &exp[1..];
        if exp.starts_with('-') {
            format!("{mant}e{exp}")
        } else {
            format!("{mant}e+{exp}")
        }
    } else {
        s
    }
}

fn vec_text(value: Vec3) -> String {
    [value.x, value.y, value.z]
        .iter()
        .map(|c| js_num(f64::from(*c)))
        .collect::<Vec<_>>()
        .join(",")
}

fn geometry_text(geometry: &MaterialGeometry) -> String {
    format!(
        "{}|{}",
        geometry
            .vertices
            .iter()
            .map(|vertex| format!("{}({})", vec_text(vertex.position), vec_text(vertex.normal)))
            .collect::<Vec<_>>()
            .join(";"),
        geometry
            .indices
            .iter()
            .map(|index| index.to_string())
            .collect::<Vec<_>>()
            .join(",")
    )
}

#[test]
fn sprites_oracle() {
    let camera_origin = Vec3 {
        x: 10.0,
        y: 20.0,
        z: 30.0,
    };
    let camera_axis = Axis {
        forward: Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        left: Vec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        up: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    };
    let transform_origin = Vec3 {
        x: 50.0,
        y: 50.0,
        z: 50.0,
    };
    let transform_axis = Axis {
        forward: Vec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        left: Vec3 {
            x: -1.0,
            y: 0.0,
            z: 0.0,
        },
        up: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    };
    let transform_scale = Vec3 {
        x: 2.0,
        y: 2.0,
        z: 1.0,
    };
    let frame = SpriteFrame {
        width: 10.0,
        height: 8.0,
        origin_x: 4.0,
        origin_y: 6.0,
    };
    let color = Vec4 {
        x: 1.0,
        y: 0.5,
        z: 0.0,
        w: 0.75,
    };
    let observed: Vec<(String, String)> = vec![
        (
            "ori-0".into(),
            geometry_text(&q1_sprite_geometry(
                &Q1SpriteModel {
                    orientation: 0,
                    beam_length: 5.0,
                },
                &frame,
                transform_origin,
                &transform_axis,
                transform_scale,
                camera_origin,
                &camera_axis,
                color,
                45.0,
                false,
            )),
        ),
        (
            "ori-1".into(),
            geometry_text(&q1_sprite_geometry(
                &Q1SpriteModel {
                    orientation: 1,
                    beam_length: 5.0,
                },
                &frame,
                transform_origin,
                &transform_axis,
                transform_scale,
                camera_origin,
                &camera_axis,
                color,
                45.0,
                false,
            )),
        ),
        (
            "ori-2".into(),
            geometry_text(&q1_sprite_geometry(
                &Q1SpriteModel {
                    orientation: 2,
                    beam_length: 5.0,
                },
                &frame,
                transform_origin,
                &transform_axis,
                transform_scale,
                camera_origin,
                &camera_axis,
                color,
                45.0,
                false,
            )),
        ),
        (
            "ori-3".into(),
            geometry_text(&q1_sprite_geometry(
                &Q1SpriteModel {
                    orientation: 3,
                    beam_length: 5.0,
                },
                &frame,
                transform_origin,
                &transform_axis,
                transform_scale,
                camera_origin,
                &camera_axis,
                color,
                45.0,
                false,
            )),
        ),
        (
            "ori-4".into(),
            geometry_text(&q1_sprite_geometry(
                &Q1SpriteModel {
                    orientation: 4,
                    beam_length: 5.0,
                },
                &frame,
                transform_origin,
                &transform_axis,
                transform_scale,
                camera_origin,
                &camera_axis,
                color,
                45.0,
                false,
            )),
        ),
        (
            "ori-steep".into(),
            q1_sprite_geometry(
                &Q1SpriteModel {
                    orientation: 0,
                    beam_length: 5.0,
                },
                &frame,
                transform_origin,
                &transform_axis,
                transform_scale,
                Vec3 {
                    x: 50.0,
                    y: 50.0,
                    z: 49.5,
                },
                &camera_axis,
                color,
                0.0,
                false,
            )
            .vertices
            .len()
            .to_string(),
        ),
        (
            "mirror".into(),
            geometry_text(&q1_sprite_geometry(
                &Q1SpriteModel {
                    orientation: 2,
                    beam_length: 0.0,
                },
                &frame,
                transform_origin,
                &transform_axis,
                transform_scale,
                camera_origin,
                &camera_axis,
                color,
                0.0,
                true,
            )),
        ),
        (
            "quad".into(),
            geometry_text(&sprite_quad(
                Vec3 {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                },
                &camera_axis,
                4.0,
                14.0,
                6.0,
                -2.0,
                color,
                false,
            )),
        ),
        (
            "quad-mirror".into(),
            geometry_text(&sprite_quad(
                Vec3 {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                },
                &camera_axis,
                4.0,
                14.0,
                6.0,
                -2.0,
                color,
                true,
            )),
        ),
        (
            "backface".into(),
            q1_sprite_geometry(
                &Q1SpriteModel {
                    orientation: 2,
                    beam_length: 0.0,
                },
                &frame,
                transform_origin,
                &transform_axis,
                transform_scale,
                Vec3 {
                    x: 100.0,
                    y: 20.0,
                    z: 30.0,
                },
                &camera_axis,
                color,
                0.0,
                false,
            )
            .vertices
            .len()
            .to_string(),
        ),
    ];
    assert_eq!(observed.len(), sprites_goldens::OBS.len());
    for (actual, expected) in observed.iter().zip(sprites_goldens::OBS.iter()) {
        assert_eq!(actual.0, expected.0);
        assert_eq!(actual.1, expected.1, "observation {}", expected.0);
    }
}
