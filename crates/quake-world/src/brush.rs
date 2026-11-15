// SPDX-License-Identifier: GPL-2.0-or-later
//! Brush collision.
//! Port of `src/world/collision/q2.ts` brush subset.

use quake_contracts::math::{bounds, Bounds, Plane, Vec3};

#[derive(Clone, Debug, PartialEq)]
pub struct Brush {
    pub planes: Vec<Plane>,
    pub contents: i32,
}

/// Point inside a convex brush (all plane distances >= 0).
pub fn brush_contains_point(brush: &Brush, point: Vec3) -> bool {
    brush.planes.iter().all(|plane| {
        plane.normal.x * point.x + plane.normal.y * point.y + plane.normal.z * point.z
            - plane.distance
            >= -0.001
    })
}

/// Point trace against one brush: fraction of the segment before entry.
/// Returns 1.0 when the segment does not cross the brush.
pub fn brush_trace(brush: &Brush, start: Vec3, end: Vec3, mask: i32) -> f32 {
    if (brush.contents & mask) == 0 {
        return 1.0;
    }
    let start_inside = brush_contains_point(brush, start);
    let end_inside = brush_contains_point(brush, end);
    if start_inside && end_inside {
        return 0.0;
    }
    if !start_inside && !end_inside {
        // Check for a through-cross: sample the midpoint.
        let mid = Vec3 {
            x: (start.x + end.x) * 0.5,
            y: (start.y + end.y) * 0.5,
            z: (start.z + end.z) * 0.5,
        };
        if !brush_contains_point(brush, mid) {
            return 1.0;
        }
    }
    // Binary-search the entry boundary.
    let mut low = 0.0f32;
    let mut high = 1.0f32;
    let start_value = brush_contains_point(brush, start);
    for _ in 0..20 {
        let fraction = (low + high) * 0.5;
        let point = Vec3 {
            x: start.x + (end.x - start.x) * fraction,
            y: start.y + (end.y - start.y) * fraction,
            z: start.z + (end.z - start.z) * fraction,
        };
        if brush_contains_point(brush, point) == start_value {
            low = fraction;
        } else {
            high = fraction;
        }
    }
    high
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::{plane, vec3};

    fn cube() -> Brush {
        // Convex cube [-10, 10]^3: inside when all dist >= 0.
        Brush {
            planes: vec![
                plane(vec3(1.0, 0.0, 0.0), -10.0),
                plane(vec3(-1.0, 0.0, 0.0), -10.0),
                plane(vec3(0.0, 1.0, 0.0), -10.0),
                plane(vec3(0.0, -1.0, 0.0), -10.0),
                plane(vec3(0.0, 0.0, 1.0), -10.0),
                plane(vec3(0.0, 0.0, -1.0), -10.0),
            ],
            contents: 1,
        }
    }

    #[test]
    fn contains_center() {
        let brush = cube();
        assert!(brush_contains_point(&brush, vec3(0.0, 0.0, 0.0)));
        assert!(!brush_contains_point(&brush, vec3(20.0, 0.0, 0.0)));
    }

    #[test]
    fn traces_through_cube() {
        let brush = cube();
        let fraction = brush_trace(&brush, vec3(20.0, 0.0, 0.0), vec3(-20.0, 0.0, 0.0), 1);
        assert!(fraction > 0.0 && fraction < 1.0);
        // Mask that excludes the brush never blocks.
        let fraction = brush_trace(&brush, vec3(20.0, 0.0, 0.0), vec3(-20.0, 0.0, 0.0), 2);
        assert_eq!(fraction, 1.0);
    }

    #[test]
    fn bounds_from_brush() {
        let brush = cube();
        let _ = bounds(brush.planes[0].normal, brush.planes[1].normal);
        let _ = Bounds {
            min: vec3(0.0, 0.0, 0.0),
            max: vec3(1.0, 1.0, 1.0),
        };
    }
}
