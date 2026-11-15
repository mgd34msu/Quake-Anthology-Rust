// SPDX-License-Identifier: GPL-2.0-or-later
//! Hipnotic bullet-hole rules.
//! Pure kernels of `src/content/q1/missionpacks/world/hipnotic-holes.ts`
//! (hipholes.qc): shotgun bullet holes capped at ten sprites.

/// Maximum live bullet holes.
pub const BULLET_HOLE_LIMIT: usize = 10;
/// Hole lifetime (seconds).
pub const BULLET_HOLE_LIFETIME_SECONDS: f64 = 300.0;
/// Origin offset back along forward (units).
pub const BULLET_HOLE_BACK: f64 = 0.2;

/// Bullet-hole direction: negated normal x/y.
pub fn hole_direction(normal: (f64, f64, f64)) -> (f64, f64, f64) {
    (-normal.0, -normal.1, normal.2)
}

/// Hole origin: position backed off along forward.
pub fn hole_origin(position: (f64, f64, f64), forward: (f64, f64, f64)) -> (f64, f64, f64) {
    (
        position.0 - forward.0 * BULLET_HOLE_BACK,
        position.1 - forward.1 * BULLET_HOLE_BACK,
        position.2 - forward.2 * BULLET_HOLE_BACK,
    )
}

/// Whether the oldest hole must be removed before adding.
pub fn exceeds_limit(live_count: usize) -> bool {
    live_count + 1 > BULLET_HOLE_LIMIT
}

#[cfg(test)]
mod hipnotic_holes_tests {
    use super::*;

    #[test]
    fn holes() {
        assert_eq!(BULLET_HOLE_LIMIT, 10);
        assert_eq!(BULLET_HOLE_LIFETIME_SECONDS, 300.0);
        assert_eq!(hole_direction((1.0, 2.0, 3.0)), (-1.0, -2.0, 3.0));
        assert_eq!(hole_origin((10.0, 20.0, 30.0), (1.0, 0.0, 0.0)), (9.8, 20.0, 30.0));
        assert!(exceeds_limit(10));
        assert!(!exceeds_limit(9));
    }
}
