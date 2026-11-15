// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 Rogue pendulum + misc world kernels. Generated swing table plus pure
//! core of `src/content/q1/missionpacks/world/rogue-pendulum.ts` and
//! `rogue-misc.ts`. Entity wiring stays host-bound.

/// One pendulum swing frame: (frame, min, max, low, high, delay, impact, sound).
pub struct Swing {
    pub frame: i32,
    pub low: i32,
    pub high: i32,
    pub delay: f64,
    pub impact: i32,
    pub sound: i32,
}

/// Swing bounds extent along the axis of motion.
pub struct SwingBounds {
    pub min: i32,
    pub max: i32,
}

/// All 26 swing frames in order.
pub const SWINGS: &[Swing] = &[
    Swing {
        frame: 0,
        low: 48,
        high: 128,
        delay: 0.17,
        impact: 1,
        sound: 0,
    },
    Swing {
        frame: 1,
        low: 12,
        high: 88,
        delay: 0.15,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 2,
        low: -22,
        high: 50,
        delay: 0.13,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 3,
        low: -51,
        high: 17,
        delay: 0.11,
        impact: 0,
        sound: 1,
    },
    Swing {
        frame: 4,
        low: -72,
        high: -8,
        delay: 0.09,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 5,
        low: -83,
        high: -23,
        delay: 0.07,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 6,
        low: -88,
        high: -32,
        delay: 0.05,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 7,
        low: -83,
        high: -23,
        delay: 0.07,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 8,
        low: -72,
        high: -8,
        delay: 0.09,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 9,
        low: -51,
        high: 17,
        delay: 0.11,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 10,
        low: -22,
        high: 50,
        delay: 0.13,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 11,
        low: 12,
        high: 88,
        delay: 0.15,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 12,
        low: 48,
        high: 128,
        delay: 0.17,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 12,
        low: 48,
        high: 128,
        delay: 0.17,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 11,
        low: 12,
        high: 88,
        delay: 0.15,
        impact: -1,
        sound: 0,
    },
    Swing {
        frame: 10,
        low: -22,
        high: 50,
        delay: 0.13,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 9,
        low: -51,
        high: 17,
        delay: 0.11,
        impact: 0,
        sound: 1,
    },
    Swing {
        frame: 8,
        low: -72,
        high: -8,
        delay: 0.09,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 7,
        low: -83,
        high: -23,
        delay: 0.07,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 6,
        low: -88,
        high: -32,
        delay: 0.05,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 5,
        low: -83,
        high: -23,
        delay: 0.07,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 4,
        low: -72,
        high: -8,
        delay: 0.09,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 3,
        low: -51,
        high: 17,
        delay: 0.11,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 2,
        low: -22,
        high: 50,
        delay: 0.13,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 1,
        low: 12,
        high: 88,
        delay: 0.15,
        impact: 0,
        sound: 0,
    },
    Swing {
        frame: 0,
        low: 48,
        high: 128,
        delay: 0.17,
        impact: 0,
        sound: 0,
    },
];

/// Swing axis extents (min, max) per frame, in table order.
pub const SWING_EXTENTS: &[SwingBounds] = &[
    SwingBounds {
        min: -176,
        max: -120,
    },
    SwingBounds {
        min: -172,
        max: -112,
    },
    SwingBounds {
        min: -160,
        max: -96,
    },
    SwingBounds {
        min: -138,
        max: -70,
    },
    SwingBounds {
        min: -110,
        max: -38,
    },
    SwingBounds { min: -76, max: 0 },
    SwingBounds { min: -40, max: 40 },
    SwingBounds { min: 0, max: 76 },
    SwingBounds { min: 38, max: 100 },
    SwingBounds { min: 70, max: 138 },
    SwingBounds { min: 96, max: 160 },
    SwingBounds { min: 112, max: 172 },
    SwingBounds { min: 120, max: 176 },
    SwingBounds { min: 120, max: 176 },
    SwingBounds { min: 112, max: 172 },
    SwingBounds { min: 96, max: 160 },
    SwingBounds { min: 70, max: 138 },
    SwingBounds { min: 38, max: 100 },
    SwingBounds { min: 0, max: 76 },
    SwingBounds { min: -40, max: 40 },
    SwingBounds { min: -76, max: 0 },
    SwingBounds {
        min: -110,
        max: -28,
    },
    SwingBounds {
        min: -172,
        max: -70,
    },
    SwingBounds {
        min: -160,
        max: -96,
    },
    SwingBounds {
        min: -172,
        max: -112,
    },
    SwingBounds {
        min: -176,
        max: -120,
    },
];

/// Swing index 13 (the turnaround) skips bound updates.
pub const TURNAROUND_INDEX: usize = 13;
/// Impact velocity scale (250) and vertical pop (200).
pub const IMPACT_SCALE: f64 = 250.0;
pub const IMPACT_POP: f64 = 200.0;
/// Touch re-hit cooldown (attackFinished = time + 1).
pub const TOUCH_COOLDOWN: f64 = 1.0;
/// Pendulum default damage (`currentammo`).
pub const PENDULUM_DAMAGE: i32 = 5;
/// Pendulum default spawn delay.
pub const PENDULUM_DELAY: f64 = 1.0;
/// Pendulum spawn bounds, Y-swing (min/max).
pub const PENDULUM_BOUNDS_Y: ([f64; 3], [f64; 3]) = ([-8.0, -24.0, -100.0], [8.0, 24.0, 100.0]);
/// Pendulum spawn bounds, X-swing (min/max).
pub const PENDULUM_BOUNDS_X: ([f64; 3], [f64; 3]) = ([-24.0, -8.0, -100.0], [24.0, 8.0, 100.0]);
/// Rubble touch damage (10).
pub const RUBBLE_DAMAGE: f64 = 10.0;
/// Rubble throw speed (300) with per-axis random spread 0.2 around the direction.
pub const RUBBLE_SPEED: f64 = 300.0;
pub const RUBBLE_SPREAD: f64 = 0.2;
/// Rubble lifetime (30s).
pub const RUBBLE_LIFETIME: f64 = 30.0;
/// Rubble generator default delay (5s).
pub const RUBBLE_GENERATOR_DELAY: f64 = 5.0;
/// Explosion trigger default health.
pub const EXPLOSION_TRIGGER_HEALTH: f64 = 20.0;
/// Explosion trigger removal delay (0.1s).
pub const EXPLOSION_REMOVE_DELAY: f64 = 0.1;

#[cfg(test)]
mod pendulum_tests {
    use super::*;

    #[test]
    fn swings_table() {
        assert_eq!(SWINGS.len(), 26);
        assert_eq!(SWING_EXTENTS.len(), 26);
        assert_eq!(SWINGS[0].frame, 0);
        assert_eq!(SWINGS[0].delay, 0.17);
        assert_eq!(SWINGS[12].frame, 12);
        assert_eq!(SWINGS[13].frame, 12);
        assert_eq!(SWINGS[14].impact, -1);
        assert_eq!(SWING_EXTENTS[0].min, -176);
        assert_eq!(SWING_EXTENTS[0].max, -120);
        assert_eq!(SWINGS[25].frame, 0);
    }

    #[test]
    fn misc_constants() {
        assert_eq!(TURNAROUND_INDEX, 13);
        assert_eq!(IMPACT_SCALE, 250.0);
        assert_eq!(IMPACT_POP, 200.0);
        assert_eq!(TOUCH_COOLDOWN, 1.0);
        assert_eq!(PENDULUM_DAMAGE, 5);
        assert_eq!(PENDULUM_DELAY, 1.0);
        assert_eq!(RUBBLE_DAMAGE, 10.0);
        assert_eq!(RUBBLE_SPEED, 300.0);
        assert_eq!(RUBBLE_LIFETIME, 30.0);
        assert_eq!(RUBBLE_GENERATOR_DELAY, 5.0);
        assert_eq!(EXPLOSION_TRIGGER_HEALTH, 20.0);
        assert_eq!(EXPLOSION_REMOVE_DELAY, 0.1);
        assert_eq!(PENDULUM_BOUNDS_Y.1[2], 100.0);
        assert_eq!(PENDULUM_BOUNDS_X.0[0], -24.0);
    }
}
