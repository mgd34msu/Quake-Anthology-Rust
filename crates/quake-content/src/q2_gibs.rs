// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 gib kernels. Pure core of
//! `src/content/q2/foundation/monsters/gibs.ts`.

/// Gib base flag.
pub const GIB_FLAG: i32 = 2048;
/// Gib clip mask.
pub const GIB_CLIP_MASK: i32 = 3;
/// Gib lifetime: 10 + rand*10.
pub const GIB_LIFETIME_BASE: f64 = 10.0;
/// Gib angular speed.
pub const GIB_ANGULAR: f64 = 600.0;
/// Gib velocity clip bounds.
pub const GIB_CLIP_XY: f64 = 300.0;
pub const GIB_CLIP_Z_MIN: f64 = 200.0;
pub const GIB_CLIP_Z_MAX: f64 = 500.0;

/// Gib impulse scale: damage < 50 -> 0.7 else 1.2.
pub fn gib_impulse_scale(damage: f64) -> f64 {
    if damage < 50.0 {
        0.7
    } else {
        1.2
    }
}
/// Metallic velocity factor: 1 else 0.5.
pub fn gib_metallic_factor(metallic: bool) -> f64 {
    if metallic {
        1.0
    } else {
        0.5
    }
}
/// Clip gib velocity.
pub fn gib_clip(velocity: [f64; 3]) -> [f64; 3] {
    [
        velocity[0].clamp(-GIB_CLIP_XY, GIB_CLIP_XY),
        velocity[1].clamp(-GIB_CLIP_XY, GIB_CLIP_XY),
        velocity[2].clamp(GIB_CLIP_Z_MIN, GIB_CLIP_Z_MAX),
    ]
}
/// Gib lifetime.
pub fn gib_lifetime(rand: f64) -> f64 {
    GIB_LIFETIME_BASE + rand * 10.0
}
/// Rerelease gib effects.
pub const GIB_EFFECTS: i32 = 2;
/// Rerelease gib render flags: (1<<24)|(1<<13)|(1<<15).
pub const GIB_RENDER_FLAGS: i32 = (1 << 24) | (1 << 13) | (1 << 15);

#[cfg(test)]
mod q2_gibs_tests {
    use super::*;

    #[test]
    fn impulse() {
        assert_eq!(GIB_FLAG, 2048);
        assert_eq!(GIB_CLIP_MASK, 3);
        assert_eq!(gib_impulse_scale(49.0), 0.7);
        assert_eq!(gib_impulse_scale(50.0), 1.2);
        assert_eq!(gib_impulse_scale(200.0), 1.2);
        assert_eq!(gib_metallic_factor(true), 1.0);
        assert_eq!(gib_metallic_factor(false), 0.5);
    }

    #[test]
    fn clips() {
        assert_eq!(gib_clip([400.0, -400.0, 600.0]), [300.0, -300.0, 500.0]);
        assert_eq!(gib_clip([10.0, 20.0, 100.0]), [10.0, 20.0, 200.0]);
        assert_eq!(gib_clip([10.0, 20.0, 300.0]), [10.0, 20.0, 300.0]);
        assert_eq!(gib_lifetime(0.0), 10.0);
        assert_eq!(gib_lifetime(0.5), 15.0);
        assert_eq!(GIB_EFFECTS, 2);
        assert_eq!(GIB_RENDER_FLAGS, (1 << 24) | (1 << 13) | (1 << 15));
        assert_eq!(GIB_ANGULAR, 600.0);
    }
}
