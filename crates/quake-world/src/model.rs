// SPDX-License-Identifier: GPL-2.0-or-later
//! Model collision: AABB and sphere.
//! Port of `src/world/collision/q3/model.ts` (bounds subset).

use quake_contracts::math::{bounds, Bounds, Vec3};

#[derive(Clone, Debug, PartialEq)]
pub struct ModelBounds {
    pub bounds: Bounds,
    pub radius: f32,
}

impl ModelBounds {
    pub fn from_bounds(bounds: Bounds) -> Self {
        let center = Vec3 {
            x: (bounds.min.x + bounds.max.x) * 0.5,
            y: (bounds.min.y + bounds.max.y) * 0.5,
            z: (bounds.min.z + bounds.max.z) * 0.5,
        };
        let dx = (bounds.max.x - bounds.min.x) * 0.5;
        let dy = (bounds.max.y - bounds.min.y) * 0.5;
        let dz = (bounds.max.z - bounds.min.z) * 0.5;
        let _ = center;
        Self {
            bounds,
            radius: (dx * dx + dy * dy + dz * dz).sqrt(),
        }
    }
}

/// Sphere-sphere overlap.
pub fn sphere_overlap(a_center: Vec3, a_radius: f32, b_center: Vec3, b_radius: f32) -> bool {
    let dx = a_center.x - b_center.x;
    let dy = a_center.y - b_center.y;
    let dz = a_center.z - b_center.z;
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    distance < a_radius + b_radius
}

/// Point vs AABB.
pub fn point_in_bounds(point: Vec3, bounds: &Bounds) -> bool {
    point.x >= bounds.min.x
        && point.x <= bounds.max.x
        && point.y >= bounds.min.y
        && point.y <= bounds.max.y
        && point.z >= bounds.min.z
        && point.z <= bounds.max.z
}

/// AABB vs AABB (inclusive).
pub fn bounds_overlap(a: &Bounds, b: &Bounds) -> bool {
    a.min.x <= b.max.x
        && a.max.x >= b.min.x
        && a.min.y <= b.max.y
        && a.max.y >= b.min.y
        && a.min.z <= b.max.z
        && a.max.z >= b.min.z
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec3;

    #[test]
    fn sphere_and_aabb() {
        assert!(sphere_overlap(
            vec3(0.0, 0.0, 0.0),
            10.0,
            vec3(5.0, 0.0, 0.0),
            10.0
        ));
        assert!(!sphere_overlap(
            vec3(0.0, 0.0, 0.0),
            5.0,
            vec3(20.0, 0.0, 0.0),
            5.0
        ));
        let bounds =
            ModelBounds::from_bounds(bounds(vec3(-8.0, -8.0, -24.0), vec3(8.0, 8.0, 24.0)));
        assert!(bounds.radius > 10.0);
        assert!(point_in_bounds(vec3(0.0, 0.0, 0.0), &bounds.bounds));
    }
}
