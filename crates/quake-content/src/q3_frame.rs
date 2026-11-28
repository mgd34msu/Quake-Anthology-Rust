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
