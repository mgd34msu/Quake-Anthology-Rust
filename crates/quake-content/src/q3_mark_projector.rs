// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 mark projector kernels. Pure core of
//! `src/content/q3/presentation/mark-projector.ts` (tr_marks.c): clip
//! limits, bounds seeds, depth clamps, and facing thresholds.

pub const MAX_CLIP_VERTICES: usize = 64;
pub const MAX_MARK_SURFACES: usize = 64;
pub const CLIP_EPSILON: f64 = 0.5;
pub const BOUNDS_SEED_MIN: f64 = 99999.0;
pub const BOUNDS_SEED_MAX: f64 = -99999.0;
pub const BACK_PROJECT: f64 = 20.0;
pub const DEPTH_CLAMP_FORWARD: f64 = 32.0;
pub const DEPTH_CLAMP_BACKWARD: f64 = 20.0;
pub const FACE_THRESHOLD: f64 = -0.5;
pub const GRID_THRESHOLD_1: f64 = -0.1;
pub const GRID_THRESHOLD_2: f64 = -0.05;
pub const PLANE_SIDE_FRONT: i32 = 1;
pub const PLANE_SIDE_BACK: i32 = 2;
pub const PLANE_SIDE_CROSS: i32 = 3;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Clip-side classification from a signed distance (q_math SignBits).
pub fn clip_side(distance: f64) -> i32 {
    if distance > CLIP_EPSILON {
        0
    } else if distance < -CLIP_EPSILON {
        1
    } else {
        2
    }
}

/// Clip input cap: polygons at 62+ vertices chop to nothing.
pub fn clip_rejects(point_count: usize) -> bool {
    point_count >= MAX_CLIP_VERTICES - 2
}

/// Mark input points kept: first 64.
pub fn kept_points(point_count: i32) -> i32 {
    point_count.min(MAX_CLIP_VERTICES as i32)
}

/// Plane distance for a depth clamp offset.
pub fn depth_distance(direction: [f64; 3], point: [f64; 3], back: bool) -> f64 {
    let clamp = if back {
        DEPTH_CLAMP_BACKWARD
    } else {
        DEPTH_CLAMP_FORWARD
    };
    let dot = direction[0] * point[0] + direction[1] * point[1] + direction[2] * point[2];
    f(dot - clamp)
}

/// Facing gate: surface normal must face against the projection.
pub fn is_facing(normal_dot: f64, threshold: f64) -> bool {
    normal_dot <= threshold
}

#[cfg(test)]
mod q3_mark_projector_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MAX_CLIP_VERTICES, 64);
        assert_eq!(MAX_MARK_SURFACES, 64);
        assert_eq!(CLIP_EPSILON, 0.5);
        assert_eq!(BOUNDS_SEED_MIN, 99999.0);
        assert_eq!(BOUNDS_SEED_MAX, -99999.0);
        assert_eq!(BACK_PROJECT, 20.0);
        assert_eq!(DEPTH_CLAMP_FORWARD, 32.0);
        assert_eq!(DEPTH_CLAMP_BACKWARD, 20.0);
        assert_eq!(FACE_THRESHOLD, -0.5);
        assert_eq!(GRID_THRESHOLD_1, -0.1);
        assert_eq!(GRID_THRESHOLD_2, -0.05);
    }

    #[test]
    fn clipping() {
        assert_eq!(clip_side(1.0), 0);
        assert_eq!(clip_side(-1.0), 1);
        assert_eq!(clip_side(0.0), 2);
        assert_eq!(clip_side(0.5), 2);
        assert_eq!(clip_side(-0.5), 2);
        assert!(!clip_rejects(61));
        assert!(clip_rejects(62));
        assert!(clip_rejects(100));
        assert_eq!(kept_points(10), 10);
        assert_eq!(kept_points(100), 64);
        assert!(is_facing(-0.6, FACE_THRESHOLD));
        assert!(!is_facing(-0.4, FACE_THRESHOLD));
        assert!(is_facing(-0.1, GRID_THRESHOLD_1));
        assert!(is_facing(-0.05, GRID_THRESHOLD_2));
        assert_eq!(PLANE_SIDE_CROSS, 3);
        let distance = depth_distance([1.0, 0.0, 0.0], [50.0, 0.0, 0.0], false);
        assert_eq!(distance, 18.0);
    }
}
