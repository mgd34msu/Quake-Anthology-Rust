// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 frame kernels. Pure core of
//! `src/content/q3/presentation/frame.ts` (CG_DrawActiveFrame): FOV
//! conversion, frame times, stereo separation, and weapon clamping.

pub const ET_PLAYER: i32 = 1;
pub const ET_MISSILE: i32 = 3;
pub const ET_GRAPPLE: i32 = 11;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Horizontal FOV in degrees from the projection element.
pub fn fov_from_projection(projection: f64) -> f64 {
    f((1.0 / projection).atan() * 360.0 / std::f64::consts::PI)
}

/// Frame time since the last frame, floored at zero.
pub fn frame_time(time: i32, old_time: i32) -> i32 {
    (time.wrapping_sub(old_time)).max(0)
}

/// Stereo eye separation: center 0, left -0.5×, right +0.5×.
pub fn stereo_separation(stereo: u8, separation: f64) -> f64 {
    match stereo {
        0 => 0.0,
        1 => f(separation * -0.5),
        _ => f(separation * 0.5),
    }
}

/// Required-weapon clamp: weapons beyond the product count become 0.
pub fn clamp_weapon(weapon: i32, count: i32) -> i32 {
    if weapon > count {
        0
    } else {
        weapon
    }
}

/// Delta-snapshot gate: bit 1 set means skip the frame.
pub fn is_delta_snapshot(flags: i32) -> bool {
    (flags & 2) != 0
}

/// Weapon registration needed for an entity type.
pub fn needs_weapon_registration(e_type: i32) -> bool {
    e_type == ET_PLAYER || e_type == ET_MISSILE || e_type == ET_GRAPPLE
}

#[cfg(test)]
mod q3_frame_tests {
    use super::*;

    #[test]
    fn fov_and_time() {
        assert_eq!(fov_from_projection(1.0), 90.0);
        assert_eq!(fov_from_projection(0.0_f64).is_infinite(), false);
        assert_eq!(frame_time(1000, 900), 100);
        assert_eq!(frame_time(900, 1000), 0);
        assert_eq!(frame_time(1000, 1000), 0);
    }

    #[test]
    fn stereo_and_weapons() {
        assert_eq!(stereo_separation(0, 10.0), 0.0);
        assert_eq!(stereo_separation(1, 10.0), -5.0);
        assert_eq!(stereo_separation(2, 10.0), 5.0);
        assert_eq!(clamp_weapon(5, 11), 5);
        assert_eq!(clamp_weapon(99, 11), 0);
        assert!(is_delta_snapshot(2));
        assert!(!is_delta_snapshot(0));
        assert!(needs_weapon_registration(ET_PLAYER));
        assert!(needs_weapon_registration(ET_MISSILE));
        assert!(needs_weapon_registration(ET_GRAPPLE));
        assert!(!needs_weapon_registration(0));
    }
}
