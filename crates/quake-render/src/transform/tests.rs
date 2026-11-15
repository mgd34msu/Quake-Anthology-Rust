// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle test for the model transform port.

use super::*;
use quake_core::math::vec3;
#[path = "tests/transform_goldens.rs"]
mod transform_goldens;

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

fn ee<T>(r: &Result<T, String>, kind: &str) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(m) => format!("ERR:{kind}:{m}"),
    }
}

fn axis(f: Vec3, l: Vec3, u: Vec3) -> Axis {
    Axis {
        forward: f,
        left: l,
        up: u,
    }
}

#[test]
fn transform_matches_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();
    let t0 = ModelTransform {
        origin: vec3(10.0, 20.0, 30.0),
        axis: axis(
            vec3(1.0, 0.0, 0.0),
            vec3(0.0, 1.0, 0.0),
            vec3(0.0, 0.0, 1.0),
        ),
        scale: vec3(2.0, 3.0, 4.0),
    };
    let t1 = ModelTransform {
        origin: vec3(0.0, 0.0, 0.0),
        axis: axis(
            vec3(0.0, 1.0, 0.0),
            vec3(-1.0, 0.0, 0.0),
            vec3(0.0, 0.0, 1.0),
        ),
        scale: vec3(1.0, 1.0, 1.0),
    };
    let t2 = ModelTransform {
        origin: vec3(-5.0, 7.0, 11.0),
        axis: axis(
            vec3(0.0, 0.0, -1.0),
            vec3(0.0, -1.0, 0.0),
            vec3(-1.0, 0.0, 0.0),
        ),
        scale: vec3(0.5, 2.0, 3.0),
    };
    got.push((
        "world-point".into(),
        v(model_world_point(&t0, vec3(1.0, 1.0, 1.0))),
    ));
    got.push((
        "world-direction".into(),
        v(model_world_direction(&t0, vec3(1.0, 2.0, 3.0))),
    ));
    got.push((
        "world-point-zero".into(),
        v(model_world_point(&t0, vec3(0.0, 0.0, 0.0))),
    ));
    got.push((
        "rot-point".into(),
        v(model_world_point(&t1, vec3(5.0, 0.0, 0.0))),
    ));
    got.push((
        "rot-dir".into(),
        v(model_world_direction(&t1, vec3(0.0, 7.0, 0.0))),
    ));
    got.push((
        "scaled-point".into(),
        v(model_world_point(&t2, vec3(4.0, -3.0, 2.0))),
    ));
    got.push((
        "scaled-dir".into(),
        v(model_world_direction(&t2, vec3(-1.0, 5.0, 0.5))),
    ));

    let identity_axis = axis(
        vec3(1.0, 0.0, 0.0),
        vec3(0.0, 1.0, 0.0),
        vec3(0.0, 0.0, 1.0),
    );
    got.push((
        "view-identity".into(),
        v(q3_model_view_origin(
            vec3(0.0, 0.0, 0.0),
            &identity_axis,
            vec3(10.0, 0.0, 0.0),
            false,
        )),
    ));
    got.push((
        "view-rotated".into(),
        v(q3_model_view_origin(
            vec3(5.0, 5.0, 5.0),
            &axis(
                vec3(0.0, 1.0, 0.0),
                vec3(-1.0, 0.0, 0.0),
                vec3(0.0, 0.0, 1.0),
            ),
            vec3(5.0, 15.0, 5.0),
            false,
        )),
    ));
    got.push((
        "view-unnormalized".into(),
        v(q3_model_view_origin(
            vec3(0.0, 0.0, 0.0),
            &axis(
                vec3(2.0, 0.0, 0.0),
                vec3(0.0, 1.0, 0.0),
                vec3(0.0, 0.0, 1.0),
            ),
            vec3(10.0, 0.0, 0.0),
            true,
        )),
    ));
    got.push((
        "view-zero-axis".into(),
        v(q3_model_view_origin(
            vec3(1.0, 2.0, 3.0),
            &axis(
                vec3(0.0, 0.0, 0.0),
                vec3(0.0, 1.0, 0.0),
                vec3(0.0, 0.0, 1.0),
            ),
            vec3(1.0, 2.0, 3.0),
            true,
        )),
    ));
    got.push((
        "view-offset".into(),
        v(q3_model_view_origin(
            vec3(1.0, 1.0, 1.0),
            &identity_axis,
            vec3(4.0, -2.0, 7.0),
            false,
        )),
    ));

    got.push((
        "local-identity".into(),
        v(model_local_delta(&t0, vec3(12.0, 21.0, 32.0)).unwrap()),
    ));
    got.push((
        "local-rotated".into(),
        v(model_local_delta(&t1, vec3(0.0, 5.0, 0.0)).unwrap()),
    ));
    // value chosen for exact quotients (see model_local_delta docs).
    got.push((
        "local-scaled".into(),
        v(model_local_delta(&t2, vec3(-6.0, 7.0, 11.0)).unwrap()),
    ));
    let singular = ModelTransform {
        origin: vec3(0.0, 0.0, 0.0),
        axis: axis(
            vec3(1.0, 0.0, 0.0),
            vec3(1.0, 0.0, 0.0),
            vec3(0.0, 0.0, 1.0),
        ),
        scale: vec3(1.0, 1.0, 1.0),
    };
    got.push((
        "local-singular".into(),
        ee(
            &model_local_delta(&singular, vec3(1.0, 2.0, 3.0)),
            "RangeError",
        ),
    ));

    let parent = ModelTransform {
        origin: vec3(1.0, 2.0, 3.0),
        axis: axis(
            vec3(0.0, 1.0, 0.0),
            vec3(-1.0, 0.0, 0.0),
            vec3(0.0, 0.0, 1.0),
        ),
        scale: vec3(1.0, 1.0, 1.0),
    };
    let child = ModelTransform {
        origin: vec3(4.0, 0.0, 0.0),
        axis: axis(
            vec3(1.0, 0.0, 0.0),
            vec3(0.0, 1.0, 0.0),
            vec3(0.0, 0.0, 1.0),
        ),
        scale: vec3(2.0, 2.0, 2.0),
    };
    let composed = compose_model_transform(&parent, &child);
    got.push((
        "compose".into(),
        format!(
            "{}|{}|{}",
            v(composed.origin),
            [composed.axis.forward, composed.axis.left, composed.axis.up]
                .iter()
                .map(|a| v(*a))
                .collect::<Vec<_>>()
                .join(";"),
            v(composed.scale)
        ),
    ));
    let self_composed = compose_model_transform(&t1, &t1);
    got.push((
        "compose-identity".into(),
        format!(
            "{}|{}",
            v(self_composed.origin),
            [
                self_composed.axis.forward,
                self_composed.axis.left,
                self_composed.axis.up
            ]
            .iter()
            .map(|a| v(*a))
            .collect::<Vec<_>>()
            .join(";")
        ),
    ));

    let bounds = Bounds {
        min: vec3(-1.0, -2.0, -3.0),
        max: vec3(4.0, 5.0, 6.0),
    };
    let world = model_world_bounds(&t0, &bounds);
    got.push((
        "bounds".into(),
        format!("{}|{}", v(world.min), v(world.max)),
    ));
    let bounds2 = Bounds {
        min: vec3(0.0, 0.0, 0.0),
        max: vec3(2.0, 2.0, 2.0),
    };
    let world2 = model_world_bounds(&t2, &bounds2);
    got.push((
        "bounds-rotated".into(),
        format!("{}|{}", v(world2.min), v(world2.max)),
    ));

    got.push((
        "at-ok".into(),
        at(&[10, 20, 30], 1, "entry")
            .map(|v| v.to_string())
            .unwrap_or_else(|m| format!("ERR:RangeError:{m}")),
    ));
    got.push((
        "at-oob".into(),
        at(&[10], 5, "entry")
            .map(|v| v.to_string())
            .unwrap_or_else(|m| format!("ERR:RangeError:{m}")),
    ));

    let want: Vec<(String, String)> = transform_goldens::OBS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    assert_eq!(got, want);
}
