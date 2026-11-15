// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation gib/ai kernels. Pure core of
//! `src/content/q2/foundation/monsters/gibs.ts` and the mask/flag constants
//! of `ai.ts`. Entity wiring, combat, and trace stay host-bound.

/// Trace masks.
pub const MASK_MONSTERSOLID: i32 = 1 | 2 | 0x20000 | 0x2000000;
pub const MASK_SHOT: i32 = 1 | 2 | 8 | 16 | 0x2000000;
pub const MASK_OPAQUE: i32 = 1 | 8 | 16;
pub const MASK_WATER: i32 = 8 | 16 | 32;
/// Not-target flag.
pub const FL_NOTARGET: i32 = 32;
/// Gib impulse: xz 100, z 200 + 100r, scaled 0.7 below 50 damage else 1.2.
pub fn gib_impulse_scale(damage: f64) -> f64 {
    if damage < 50.0 {
        0.7
    } else {
        1.2
    }
}
/// Gib velocity clip: xy +/-300, z 200..500.
pub const GIB_CLIP_XY: f64 = 300.0;
pub const GIB_CLIP_Z_LOW: f64 = 200.0;
pub const GIB_CLIP_Z_HIGH: f64 = 500.0;
/// Gib clip function.
pub fn gib_clip(v: f64) -> f64 {
    v.clamp(-300.0, 300.0)
}
/// Gib z clip function.
pub fn gib_clip_z(v: f64) -> f64 {
    v.clamp(200.0, 500.0)
}
/// Gib angular velocity cap (600).
pub const GIB_SPIN: f64 = 600.0;
/// Gib lifetime: 10 + random * 10.
pub fn gib_lifetime(random: f64) -> f64 {
    10.0 + random * 10.0
}
/// Gib flags: base 2048; rerelease adds (1<<20) | (1<<28).
pub const GIB_FLAGS: i32 = 2048;
pub const GIB_FLAGS_RERELEASE: i32 = (1 << 20) | (1 << 28);
/// Gib clip mask (3).
pub const GIB_CLIP_MASK: i32 = 3;
/// Gib placement tries (rerelease, up to 3).
pub const GIB_PLACE_TRIES: i32 = 3;
/// Gib classic center nudge (-1 per axis).
pub const GIB_NUDGE: f64 = -1.0;
/// Gib motion: metallic bounce, else toss.
pub fn gib_motion(metallic: bool) -> &'static str {
    if metallic {
        "bounce"
    } else {
        "toss"
    }
}
/// Gib velocity scale: metallic 1, else 0.5.
pub fn gib_velocity_scale(metallic: bool) -> f64 {
    if metallic {
        1.0
    } else {
        0.5
    }
}

#[cfg(test)]
mod gibs_tests {
    use super::*;

    #[test]
    fn masks() {
        assert_eq!(MASK_MONSTERSOLID, 1 | 2 | 0x20000 | 0x2000000);
        assert_eq!(MASK_SHOT, 1 | 2 | 8 | 16 | 0x2000000);
        assert_eq!(MASK_OPAQUE, 1 | 8 | 16);
        assert_eq!(MASK_WATER, 8 | 16 | 32);
        assert_eq!(FL_NOTARGET, 32);
        assert_eq!(GIB_FLAGS, 2048);
        assert_eq!(GIB_FLAGS_RERELEASE, (1 << 20) | (1 << 28));
        assert_eq!(GIB_CLIP_MASK, 3);
        assert_eq!(GIB_PLACE_TRIES, 3);
        assert_eq!(GIB_NUDGE, -1.0);
    }

    #[test]
    fn gib_math() {
        assert_eq!(gib_impulse_scale(20.0), 0.7);
        assert_eq!(gib_impulse_scale(60.0), 1.2);
        assert_eq!(gib_clip(400.0), 300.0);
        assert_eq!(gib_clip(-400.0), -300.0);
        assert_eq!(gib_clip_z(100.0), 200.0);
        assert_eq!(gib_clip_z(600.0), 500.0);
        assert_eq!(GIB_CLIP_XY, 300.0);
        assert_eq!(GIB_CLIP_Z_LOW, 200.0);
        assert_eq!(GIB_CLIP_Z_HIGH, 500.0);
        assert_eq!(GIB_SPIN, 600.0);
        assert_eq!(gib_lifetime(0.5), 15.0);
        assert_eq!(gib_motion(true), "bounce");
        assert_eq!(gib_motion(false), "toss");
        assert_eq!(gib_velocity_scale(true), 1.0);
        assert_eq!(gib_velocity_scale(false), 0.5);
    }
}
