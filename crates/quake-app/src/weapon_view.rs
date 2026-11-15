// SPDX-License-Identifier: GPL-2.0-or-later
//! View weapon anchoring.
//! Port of `src/app/bootstrap/weapon-view.ts` (`anchoredViewWeapon`,
//! `anchoredViewWeaponAxis`, `weaponViewOrigin`, `weaponViewCamera`).

use quake_contracts::math::{Axis, Vec3};
use quake_core::math::{add3, dot3, scale3, sub3};

/// A first-person weapon entity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewWeaponEntity {
    pub origin: Vec3,
    pub previous_origin: Vec3,
    pub lighting_origin: Vec3,
    pub shadow_plane: f32,
}

/// Translate a tick-authored first-person weapon to the rendered eye.
pub fn anchored_view_weapon(entity: ViewWeaponEntity, anchor: Vec3, camera: Vec3) -> ViewWeaponEntity {
    let delta = sub3(camera, anchor);
    if delta.x == 0.0 && delta.y == 0.0 && delta.z == 0.0 {
        return entity;
    }
    ViewWeaponEntity {
        origin: add3(entity.origin, delta),
        previous_origin: add3(entity.previous_origin, delta),
        lighting_origin: add3(entity.lighting_origin, delta),
        shadow_plane: entity.shadow_plane + delta.z,
    }
}

/// Re-express a gun axis authored against anchor eye axes in camera axes.
pub fn anchored_view_weapon_axis(axis: &Axis, anchor: &Axis, camera: &Axis) -> Axis {
    let rotate = |vector: Vec3| -> Vec3 {
        add3(
            add3(scale3(camera.forward, dot3(vector, anchor.forward)), scale3(camera.left, dot3(vector, anchor.left))),
            scale3(camera.up, dot3(vector, anchor.up)),
        )
    };
    Axis {
        forward: rotate(axis.forward),
        left: rotate(axis.left),
        up: rotate(axis.up),
    }
}

/// Q1 V_CalcRefdef's default viewsize-100 gun calibration (+2 z for Q1).
pub fn weapon_view_origin(origin: Vec3, family: &str, has_weapon: bool) -> Vec3 {
    if has_weapon && family == "q1" {
        Vec3 {
            x: origin.x,
            y: origin.y,
            z: origin.z + 2.0,
        }
    } else {
        origin
    }
}

/// A 2D rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Keep horizontal scale; move the projection above occupied HUD space.
pub fn weapon_view_projection(projection: [f64; 16], area: Rect, occupied: &[Rect]) -> [f64; 16] {
    let mut bottom = area.y + area.height;
    for rect in occupied {
        if rect.width > 0.0
            && rect.height > 0.0
            && rect.x < area.x + area.width
            && rect.x + rect.width > area.x
            && rect.y + rect.height > area.y + area.height / 2.0
        {
            bottom = bottom.min(rect.y.max(area.y));
        }
    }
    if bottom == area.y + area.height || bottom <= area.y {
        return projection;
    }
    let offset = (area.y + area.height - bottom) / area.height;
    let mut adjusted = projection;
    for index in [1, 5, 9, 13] {
        adjusted[index] += offset * projection[index + 2];
    }
    adjusted
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }

    #[test]
    fn anchors_weapon_to_camera() {
        let entity = ViewWeaponEntity {
            origin: v(1.0, 2.0, 3.0),
            previous_origin: v(0.0, 0.0, 0.0),
            lighting_origin: v(5.0, 5.0, 5.0),
            shadow_plane: 10.0,
        };
        let moved = anchored_view_weapon(entity, v(0.0, 0.0, 0.0), v(1.0, 1.0, 1.0));
        assert_eq!(moved.origin, v(2.0, 3.0, 4.0));
        assert_eq!(moved.previous_origin, v(1.0, 1.0, 1.0));
        assert_eq!(moved.lighting_origin, v(6.0, 6.0, 6.0));
        assert_eq!(moved.shadow_plane, 11.0);
    }

    #[test]
    fn zero_delta_is_identity() {
        let entity = ViewWeaponEntity {
            origin: v(1.0, 2.0, 3.0),
            previous_origin: v(4.0, 5.0, 6.0),
            lighting_origin: v(7.0, 8.0, 9.0),
            shadow_plane: 1.0,
        };
        assert_eq!(anchored_view_weapon(entity, v(2.0, 2.0, 2.0), v(2.0, 2.0, 2.0)), entity);
    }

    #[test]
    fn axis_rebases_onto_camera_axes() {
        let identity = Axis {
            forward: v(1.0, 0.0, 0.0),
            left: v(0.0, 1.0, 0.0),
            up: v(0.0, 0.0, 1.0),
        };
        let axis = Axis {
            forward: v(1.0, 2.0, 3.0),
            left: v(4.0, 5.0, 6.0),
            up: v(7.0, 8.0, 9.0),
        };
        assert_eq!(anchored_view_weapon_axis(&axis, &identity, &identity), axis);
    }

    #[test]
    fn origin_calibration() {
        let origin = v(0.0, 0.0, 10.0);
        assert_eq!(weapon_view_origin(origin, "q1", true).z, 12.0);
        assert_eq!(weapon_view_origin(origin, "q2", true).z, 10.0);
        assert_eq!(weapon_view_origin(origin, "q1", false).z, 10.0);
    }

    #[test]
    fn projection_moves_above_hud() {
        let area = Rect { x: 0.0, y: 0.0, width: 800.0, height: 600.0 };
        let projection = [1.0; 16];
        let unchanged = weapon_view_projection(projection, area, &[]);
        assert_eq!(unchanged, projection);
        let hud = [Rect { x: 0.0, y: 480.0, width: 800.0, height: 120.0 }];
        let moved = weapon_view_projection(projection, area, &hud);
        assert_eq!(moved[1], 1.0 + 0.2);
        assert_eq!(moved[2], 1.0);
    }
}
