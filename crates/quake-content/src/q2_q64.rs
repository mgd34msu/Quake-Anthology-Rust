// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease Q64 entities. Pure core of
//! `src/content/q2/rerelease/q64/index.ts` (angle quantization, eye/spinning
//! spawn defaults). Entity wiring stays host-bound.

/// Angle quantized to 65536 steps (native anglemod).
pub fn anglemod(angle: f64) -> f64 {
    (((angle * 65536.0 / 360.0).trunc() as i64 & 65535) as f64 * 360.0) / 65536.0
}

/// Turn toward an ideal angle at max speed (native `turn`).
pub fn turn(current: f64, ideal: f64, speed: f64) -> f64 {
    let current = anglemod(current);
    let mut delta = ideal - current;
    if ideal > current && delta >= 180.0 {
        delta -= 360.0;
    } else if ideal <= current && delta <= -180.0 {
        delta += 360.0;
    }
    anglemod(current + delta.clamp(-speed, speed))
}

/// func_spinning defaults: speed 100, damage 2.
pub const SPINNING_SPEED: f64 = 100.0;
pub const SPINNING_DAMAGE: f64 = 2.0;
/// func_eye defaults: radius 512, speed 45, wait 1.
pub const EYE_RADIUS: f64 = 512.0;
pub const EYE_SPEED: f64 = 45.0;
pub const EYE_WAIT: f64 = 1.0;
/// func_eye vision cone default (0.5).
pub const EYE_CONE: f64 = 0.5;
/// func_eye think delay (0.1).
pub const EYE_THINK: f64 = 0.1;
/// Spinning re-roll window: 1 + random * 5.
pub const SPINNING_WINDOW: (f64, f64) = (1.0, 5.0);

#[cfg(test)]
mod q64_tests {
    use super::*;

    #[test]
    fn angles() {
        assert_eq!(anglemod(360.0), 0.0);
        assert_eq!(anglemod(0.0), 0.0);
        assert_eq!(anglemod(180.0), 180.0);
        assert!((turn(0.0, 90.0, 10.0) - ((1820.0 * 360.0) / 65536.0)).abs() < 1e-9);
        assert!((turn(350.0, 10.0, 10.0) - 359.9945068359375).abs() < 1e-9);
        assert_eq!(SPINNING_SPEED, 100.0);
        assert_eq!(SPINNING_DAMAGE, 2.0);
        assert_eq!(EYE_RADIUS, 512.0);
        assert_eq!(EYE_SPEED, 45.0);
        assert_eq!(EYE_WAIT, 1.0);
        assert_eq!(EYE_CONE, 0.5);
        assert_eq!(EYE_THINK, 0.1);
        assert_eq!(SPINNING_WINDOW, (1.0, 5.0));
    }
}
