// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for rerelease math.
use super::*;
#[test]
fn angle_mod_and_delta() {
    assert_eq!(angle_mod(370.0), 10.0);
    assert_eq!(angle_mod(-10.0), 350.0);
    assert_eq!(angle_delta(350.0, 10.0), 20.0);
    assert_eq!(angle_delta(10.0, 350.0), -20.0);
    assert_eq!(clamp(5.0, 0.0, 3.0), 3.0);
    let (pitch, yaw) = vector_to_angles(1.0, 0.0, 0.0);
    assert!(pitch.abs() < 0.001);
    assert!(yaw.abs() < 0.001);
    let (pitch2, _) = vector_to_angles(0.0, 0.0, 1.0);
    assert_eq!(pitch2, -90.0);
    let fwd = angle_vectors(0.0, 0.0, 0.0).forward;
    assert!((fwd.0 - 1.0).abs() < 0.001);
    assert!(angle_between(0.0, 0.0, (1.0, 0.0, 0.0)).abs() < 0.001);
}
