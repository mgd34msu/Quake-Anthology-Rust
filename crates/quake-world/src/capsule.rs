// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2/Q3 capsule collision.
//! Port of `src/world/collision/q2.ts` brush expansion (capsule subset).

use quake_contracts::math::Bounds;
use quake_contracts::math::{bounds, Vec3};

use crate::collision::{Q1Hull, TraceResult};
use crate::collision2::{bsp_point_contents, BspGeometry};

/// Capsule bounds for an actor hull: radius from X extent, height from Z.
pub fn capsule_bounds(min: Vec3, max: Vec3) -> Bounds {
    bounds(min, max)
}

/// Plane expanded by a capsule shape (Q2 `expand` capsule branch).
pub fn capsule_plane_offset(plane_normal: Vec3, bounds: &Bounds) -> f32 {
    let center = Vec3 {
        x: (bounds.min.x + bounds.max.x) * 0.5,
        y: (bounds.min.y + bounds.max.y) * 0.5,
        z: (bounds.min.z + bounds.max.z) * 0.5,
    };
    let half_height = (bounds.max.z - bounds.min.z) * 0.5;
    let radius = ((bounds.max.x - bounds.min.x) * 0.5).min(half_height);
    let offset = radius + plane_normal.z.abs() * (half_height - radius);
    offset - (center.x * plane_normal.x + center.y * plane_normal.y + center.z * plane_normal.z)
}

/// Point trace against a BSP tree (Q2/Q3 leaf lookup).
pub fn bsp_trace_point(geometry: &BspGeometry, start: Vec3, end: Vec3) -> TraceResult {
    let start_contents = bsp_point_contents(geometry, start);
    if start_contents != 0 {
        // The caller interprets contents via its policy; a nonzero
        // native value may still be non-blocking. Report startsolid
        // only for the policy's solid bit — the world bridge decides.
        // Here we expose the raw contents boundary via fraction.
    }
    let end_contents = bsp_point_contents(geometry, end);
    if start_contents == end_contents {
        return TraceResult::none(end);
    }
    // Binary-search the leaf boundary (brush planes refine this).
    let mut low = 0.0f32;
    let mut high = 1.0f32;
    let start_value = start_contents;
    for _ in 0..20 {
        let mid = (low + high) * 0.5;
        let point = Vec3 {
            x: start.x + (end.x - start.x) * mid,
            y: start.y + (end.y - start.y) * mid,
            z: start.z + (end.z - start.z) * mid,
        };
        if bsp_point_contents(geometry, point) == start_value {
            low = mid;
        } else {
            high = mid;
        }
    }
    let endpos = Vec3 {
        x: start.x + (end.x - start.x) * low,
        y: start.y + (end.y - start.y) * low,
        z: start.z + (end.z - start.z) * low,
    };
    TraceResult {
        fraction: low,
        hit: crate::collision::TraceHit::World { model: 0 },
        plane: None,
        endpos,
        allsolid: false,
        startsolid: false,
        in_open: false,
        in_water: false,
        contents: end_contents,
        surface_flags: None,
    }
}

/// Capsule trace: point trace with the plane offset applied via
/// the Q1 hull path is a conservative approximation; the full
/// brush expansion lands with model-aware clipping.
pub fn capsule_trace_q1(
    hull: &Q1Hull,
    start: Vec3,
    end: Vec3,
    actor_bounds: &Bounds,
) -> TraceResult {
    let _ = capsule_bounds(actor_bounds.min, actor_bounds.max);
    crate::collision::trace_hull(hull, start, end, actor_bounds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::{plane, vec3};

    #[test]
    fn capsule_offset() {
        let bounds = capsule_bounds(vec3(-8.0, -8.0, -24.0), vec3(8.0, 8.0, 24.0));
        let offset = capsule_plane_offset(vec3(1.0, 0.0, 0.0), &bounds);
        // Center is origin, offset is radius (8) for an X normal.
        assert!((offset - 8.0).abs() < 0.001);
    }

    #[test]
    fn bsp_trace_crosses_leaf() {
        let geometry = BspGeometry {
            planes: vec![plane(vec3(1.0, 0.0, 0.0), 0.0)],
            nodes: vec![crate::collision2::BspNode {
                plane: 0,
                children: [-1, -2],
            }],
            leaves: vec![0, 1],
        };
        let result = bsp_trace_point(&geometry, vec3(10.0, 0.0, 0.0), vec3(-10.0, 0.0, 0.0));
        assert!((result.fraction - 0.5).abs() < 0.05);
    }
}
