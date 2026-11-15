// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 alternate-fly steering math. Pure core of
//! `src/content/q2/foundation/monsters/alternate-fly.ts` (vector helpers and
//! spherical hover sampling). Trace and random services stay host-bound.

fn f(x: f64) -> f64 {
    (x as f32) as f64
}

pub const PI: f64 = std::f64::consts::PI;

/// Normalize with zero-length passthrough.
pub fn normal(v: [f64; 3]) -> ([f64; 3], f64) {
    let length = f((f(f(v[0] * v[0]) + f(v[1] * v[1])) + f(v[2] * v[2])).sqrt());
    if length == 0.0 {
        (v, length)
    } else {
        (
            [
                f(v[0] * f(1.0 / length)),
                f(v[1] * f(1.0 / length)),
                f(v[2] * f(1.0 / length)),
            ],
            length,
        )
    }
}

/// Yaw in degrees (0..360).
pub fn yaw(v: [f64; 3]) -> f64 {
    if v[0] == 0.0 {
        return if v[1] == 0.0 {
            0.0
        } else if v[1] > 0.0 {
            90.0
        } else {
            270.0
        };
    }
    let angle = f(f(v[1].atan2(v[0])) * f(180.0 / f(PI)));
    if angle < 0.0 {
        f(angle + 360.0)
    } else {
        angle
    }
}

/// Pitch in degrees (negated 0..360).
pub fn pitch(v: [f64; 3]) -> f64 {
    if v[0] == 0.0 && v[1] == 0.0 {
        return if v[2] > 0.0 { -90.0 } else { -270.0 };
    }
    let forward = f((f(f(v[0] * v[0]) + f(v[1] * v[1]))).sqrt());
    let angle = f(f(v[2].atan2(forward)) * f(180.0 / f(PI)));
    -if angle < 0.0 { f(angle + 360.0) } else { angle }
}

/// Spherical lerp between unit vectors.
pub fn slerp(from: [f64; 3], to: [f64; 3], t: f64) -> [f64; 3] {
    let product = f(f(f(from[0] * to[0]) + f(from[1] * to[1])) + f(from[2] * to[2]));
    let mut a = f(1.0 - t);
    let mut b = t;
    if product.abs() <= f(0.9995) {
        let angle = f(product.acos());
        let sine = f(angle.sin());
        a = f(f(f((1.0 - t) * angle).sin()) / sine);
        b = f(f(f(t * angle).sin()) / sine);
    }
    [
        f(f(from[0] * a) + f(to[0] * b)),
        f(f(from[1] * a) + f(to[1] * b)),
        f(f(from[2] * a) + f(to[2] * b)),
    ]
}

/// Ideal hover offset: spherical sample scaled by a distance roll.
/// `phi` in by the caller (acos of the gathered pose).
pub fn hover_offset(theta: f64, phi: f64, distance: f64) -> [f64; 3] {
    [
        f(f(f(phi.sin()) * f(theta.cos())) * distance),
        f(f(f(phi.sin()) * f(theta.sin())) * distance),
        f(f(phi.cos()) * distance),
    ]
}

/// Hover availability gate: enemy-or-medic, no combat point/sound/hint/path.
pub fn hover_allowed(
    enemy: bool,
    medic: bool,
    combat_point: bool,
    sound_target: bool,
    hint_path: bool,
    pathing: bool,
) -> bool {
    (enemy || medic) && !combat_point && !sound_target && !hint_path && !pathing
}
/// Fly-above phi gather: flyAbove -> 0.7 + 0.3r; buzzard/medic -> r; else
/// (2r - 1) * 0.06.
pub fn hover_phi(fly_above: bool, fly_buzzard: bool, medic: bool, zero: f64, one: f64) -> f64 {
    if fly_above {
        f(f(0.7) + zero)
    } else if fly_buzzard || medic {
        one
    } else {
        f(f(one * 2.0 - 1.0) * f(0.06))
    }
}
/// Solid mask (1 | 2 | 0x20000) and fit bounds (+/-8).
pub const SOLID_MASK: i32 = 1 | 2 | 0x20000;
pub const FIT_BOUNDS: f64 = 8.0;

#[cfg(test)]
mod alternate_fly_tests {
    use super::*;

    #[test]
    fn vectors() {
        let (dir, len) = normal([0.0, 0.0, 0.0]);
        assert_eq!(dir, [0.0, 0.0, 0.0]);
        assert_eq!(len, 0.0);
        let (dir, len) = normal([10.0, 0.0, 0.0]);
        assert!((dir[0] - 1.0).abs() < 1e-6);
        assert!((len - 10.0).abs() < 1e-6);
        assert_eq!(yaw([1.0, 0.0, 0.0]), 0.0);
        assert_eq!(yaw([0.0, 1.0, 0.0]), 90.0);
        assert_eq!(yaw([0.0, -1.0, 0.0]), 270.0);
        assert_eq!(pitch([1.0, 0.0, 0.0]), 0.0);
        assert_eq!(pitch([0.0, 0.0, 1.0]), -90.0);
        let mid = slerp([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 0.5);
        assert!((mid[0] - 0.7071068).abs() < 1e-5);
        assert!((mid[1] - 0.7071068).abs() < 1e-5);
        assert_eq!(hover_allowed(true, false, false, false, false, false), true);
        assert_eq!(
            hover_allowed(false, false, false, false, false, false),
            false
        );
        assert_eq!(hover_allowed(true, false, true, false, false, false), false);
        assert!((hover_phi(true, false, false, 0.15, 0.0) - 0.85).abs() < 1e-6);
        assert_eq!(hover_phi(false, false, false, 0.0, 0.5), 0.0);
        assert_eq!(hover_phi(false, true, false, 0.0, 0.5), 0.5);
        let off = hover_offset(0.0, 0.0, 10.0);
        assert_eq!(off, [0.0, 0.0, 10.0]);
        assert_eq!(SOLID_MASK, 1 | 2 | 0x20000);
        assert_eq!(FIT_BOUNDS, 8.0);
    }
}
