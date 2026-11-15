// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

#[test]
fn helpers() {
    assert_eq!(
        bounds_from_points(&[]).unwrap_err(),
        "Cannot bound an empty model"
    );
    assert_eq!(
        at(&[1, 2], 5, "texture coordinate").unwrap_err(),
        "Missing texture coordinate 5"
    );
    assert_eq!(
        at(&[1, 2], -1, "texture coordinate").unwrap_err(),
        "Missing texture coordinate -1"
    );
    let p = packed_position(
        &PackedAliasVertex {
            position: [10, 20, 30],
            normal_index: 0,
        },
        quake_core::math::Vec3Out {
            x: 0.5,
            y: 0.5,
            z: 0.5,
        },
        quake_core::math::Vec3Out {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    );
    assert_eq!((p.x, p.y, p.z), (6.0, 11.0, 16.0));
}
