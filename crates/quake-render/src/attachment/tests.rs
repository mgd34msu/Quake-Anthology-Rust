// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle tests for the attachment port.

use super::*;
use crate::transform::ModelTransform;
use quake_contracts::math::{Axis, Vec3};
#[path = "tests/attachment_goldens.rs"]
mod attachment_goldens;

fn vec(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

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

fn show(transform: &ModelTransform) -> String {
    format!(
        "{};{};{};{};{}",
        vec_text(transform.origin),
        vec_text(transform.axis.forward),
        vec_text(transform.axis.left),
        vec_text(transform.axis.up),
        vec_text(transform.scale)
    )
}

fn err(result: Result<ModelTransform, String>) -> String {
    match result {
        Ok(_) => "ok".to_string(),
        Err(error) => format!("RangeError:{error}"),
    }
}

#[test]
fn attachment_oracle() {
    let identity_axis = || Axis {
        forward: vec(1.0, 0.0, 0.0),
        left: vec(0.0, 1.0, 0.0),
        up: vec(0.0, 0.0, 1.0),
    };
    let source = ModelTransform {
        origin: vec(10.0, 20.0, 30.0),
        axis: identity_axis(),
        scale: vec(1.0, 1.0, 1.0),
    };
    let dest = ModelTransform {
        origin: vec(0.0, 0.0, 0.0),
        axis: identity_axis(),
        scale: vec(1.0, 1.0, 1.0),
    };
    // Dyadic-exact quotients: TS `modelLocalDelta` skips the `vec3` fround,
    // so the Rust f32 storage is exact only for dyadic quotient inputs.
    let source2 = ModelTransform {
        origin: vec(5.0, -3.0, 2.0),
        axis: identity_axis(),
        scale: vec(2.0, 4.0, 1.0),
    };
    let dest2 = ModelTransform {
        origin: vec(-4.0, 7.0, 1.0),
        axis: Axis {
            forward: vec(0.5, -0.5, 0.25),
            left: vec(-0.75, 0.5, -0.5),
            up: vec(0.25, 0.75, 0.5),
        },
        scale: vec(1.0, 2.0, 1.0),
    };
    let singular = ModelTransform {
        origin: vec(0.0, 0.0, 0.0),
        axis: Axis {
            forward: vec(1.0, 0.0, 0.0),
            left: vec(0.0, 1.0, 0.0),
            up: vec(0.0, 0.0, 0.0),
        },
        scale: vec(1.0, 1.0, 1.0),
    };
    let observed: Vec<(String, String)> = vec![
        (
            "identity".into(),
            show(&align_model_attachment(&source, &dest).unwrap()),
        ),
        (
            "scaled".into(),
            show(&align_model_attachment(&source2, &dest2).unwrap()),
        ),
        (
            "singular".into(),
            err(align_model_attachment(&singular, &dest)),
        ),
    ];
    assert_eq!(observed.len(), attachment_goldens::OBS.len());
    for (actual, expected) in observed.iter().zip(attachment_goldens::OBS.iter()) {
        assert_eq!(actual.0, expected.0);
        assert_eq!(actual.1, expected.1, "observation {}", expected.0);
    }
}
