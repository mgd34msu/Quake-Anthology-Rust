// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 grapple + radius kernels. Pure core of
//! `src/content/q3/base/game/grapple.ts` and `radius-damage.ts`: cable
//! placement, radius falloff, and visibility corners.

pub const Q3_GRAPPLE_SPEED: f64 = 800.0;
pub const Q3_GRAPPLE_LIFETIME: i32 = 10000;
pub const Q3_GRAPPLE_THINK_INTERVAL: i32 = 100;
pub const GRAPPLE_CABLE_MIN: f64 = 64.0;
pub const GRAPPLE_CABLE_DROP: f64 = 6.0;
pub const GRAPPLE_VIEW_HEIGHT: f64 = 26.0;
pub const RADIUS_CORNER: f64 = 15.0;
pub const RADIUS_UP_OFFSET: f64 = 24.0;
pub const RADIUS_MIN: f64 = 1.0;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Grapple target: origin plus the bounds center.
pub fn grapple_target(origin: [f64; 3], mins: [f64; 3], maxs: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + 0.5 * (mins[0] + maxs[0]),
        origin[1] + 0.5 * (mins[1] + maxs[1]),
        origin[2] + 0.5 * (mins[2] + maxs[2]),
    ]
}

/// Grapple cable: start at view height minus 6 up; suppressed under 64.
pub fn grapple_cable(
    origin: [f64; 3],
    up: [f64; 3],
    point: [f64; 3],
    view_height: f64,
) -> Option<([f64; 3], [f64; 3])> {
    let start = [
        origin[0] - 6.0 * up[0],
        origin[1] - 6.0 * up[1],
        origin[2] + view_height - 6.0 * up[2],
    ];
    let dx = start[0] - point[0];
    let dy = start[1] - point[1];
    let dz = start[2] - point[2];
    let length = (dx * dx + dy * dy + dz * dz).sqrt();
    if length < GRAPPLE_CABLE_MIN {
        None
    } else {
        Some((start, point))
    }
}

/// Grapple pull speed: 10 * distance up to 100, else full speed.
pub fn grapple_pull_speed(distance: f64) -> f64 {
    if distance <= 100.0 {
        f(10.0 * distance)
    } else {
        Q3_GRAPPLE_SPEED
    }
}

/// Radius damage falloff: amount * (1 - distance / radius).
pub fn radius_points(amount: f64, distance: f64, radius: f64) -> i32 {
    let points = f(f(amount) * f(1.0 - f(f(distance) / f(radius))));
    points as i64 as i32
}

/// Axis clearance outside a bounds interval.
pub fn axis_clearance(value: f64, min: f64, max: f64) -> f64 {
    if value < min {
        min - value
    } else if value > max {
        value - max
    } else {
        0.0
    }
}

/// Radius damage applies inside the clamped radius.
pub fn inside_radius(distance: f64, radius: f64) -> bool {
    f(distance) < radius
}

#[cfg(test)]
mod q3_grapple_radius_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(Q3_GRAPPLE_SPEED, 800.0);
        assert_eq!(Q3_GRAPPLE_LIFETIME, 10000);
        assert_eq!(Q3_GRAPPLE_THINK_INTERVAL, 100);
        assert_eq!(GRAPPLE_CABLE_MIN, 64.0);
        assert_eq!(RADIUS_CORNER, 15.0);
        assert_eq!(RADIUS_UP_OFFSET, 24.0);
        assert_eq!(RADIUS_MIN, 1.0);
    }

    #[test]
    fn grapple() {
        assert_eq!(
            grapple_target([0.0, 0.0, 0.0], [-10.0, -10.0, -10.0], [10.0, 10.0, 10.0]),
            [0.0, 0.0, 0.0]
        );
        let cable = grapple_cable([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 200.0], 26.0);
        assert!(cable.is_some());
        assert!(grapple_cable([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 20.0], 26.0).is_none());
        assert_eq!(grapple_pull_speed(50.0), 500.0);
        assert_eq!(grapple_pull_speed(200.0), 800.0);
    }

    #[test]
    fn radius() {
        assert_eq!(radius_points(100.0, 0.0, 100.0), 100);
        assert_eq!(radius_points(100.0, 50.0, 100.0), 50);
        assert_eq!(radius_points(100.0, 100.0, 100.0), 0);
        assert_eq!(axis_clearance(5.0, 0.0, 10.0), 0.0);
        assert_eq!(axis_clearance(-5.0, 0.0, 10.0), 5.0);
        assert_eq!(axis_clearance(15.0, 0.0, 10.0), 5.0);
        assert!(inside_radius(50.0, 100.0));
        assert!(!inside_radius(100.0, 100.0));
    }
}
