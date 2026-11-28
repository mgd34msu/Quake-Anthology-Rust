// SPDX-License-Identifier: GPL-2.0-or-later
//! Core math, tokenizer, and RNG tests.

use quake_core::math::{angles_to_axis, dot3, length3, vec3};

#[test]
fn angles_to_axis_produces_orthonormal_quake_basis() {
    for (pitch, yaw, roll) in [
        (0.0f32, 0.0f32, 0.0f32),
        (0.0, 90.0, 0.0),
        (-35.0, 145.0, 0.0),
        (45.0, -60.0, 15.0),
    ] {
        let axis = angles_to_axis(vec3(pitch, yaw, roll));
        assert!((length3(axis.forward) - 1.0).abs() < 1e-4);
        assert!((length3(axis.left) - 1.0).abs() < 1e-4);
        assert!((length3(axis.up) - 1.0).abs() < 1e-4);
        assert!(dot3(axis.forward, axis.left).abs() < 1e-4);
        assert!(dot3(axis.forward, axis.up).abs() < 1e-4);
        assert!(dot3(axis.left, axis.up).abs() < 1e-4);
    }
    let zero = angles_to_axis(vec3(0.0, 0.0, 0.0));
    assert!((zero.forward.x - 1.0).abs() < 1e-5);
    assert!((zero.left.y - 1.0).abs() < 1e-5);
    assert!((zero.up.z - 1.0).abs() < 1e-5);
}
