// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 slide-move pure kernels.
//! Pure core of `src/movement/q3/slide-move.ts` (`clipVelocity`,
//! gravity split, `stepSlideMove` event ladder).
//!
//! This differs from `walk.rs::clip_velocity` (Q2 classic): the Q3 path
//! divides by overbounce for positive dots and never zeroes small
//! components. Sweep orchestration stays host-side.

/// Step-sound events (`EV_STEP_4`..`EV_STEP_16`).
pub const EV_STEP_4: i32 = 6;
pub const EV_STEP_8: i32 = 7;
pub const EV_STEP_12: i32 = 8;
pub const EV_STEP_16: i32 = 9;
/// Default overbounce (`clipVelocity` default).
pub const Q3_OVERBOUNCE: f32 = 1.001;
/// Minimum ground normal z for a step-up.
pub const STEP_MIN_NORMAL_Z: f32 = 0.7;
/// Step height.
pub const STEP_HEIGHT: f64 = 18.0;

fn f32(v: f64) -> f32 {
    v as f32
}

/// Q3 `clipVelocity`: sign-dependent overbounce, no small-component zeroing.
pub fn q3_clip_velocity(velocity: [f64; 3], normal: [f64; 3], overbounce: f64) -> [f64; 3] {
    let dot = f32(velocity[0] * normal[0] + velocity[1] * normal[1] + velocity[2] * normal[2]);
    let bounce = f32(overbounce);
    let backoff = if dot < 0.0 {
        dot * bounce
    } else {
        dot / bounce
    };
    let mut out = [0.0f64; 3];
    for i in 0..3 {
        out[i] = (velocity[i] as f32 - (normal[i] as f32 * backoff)) as f64;
    }
    out
}

/// Gravity split from `slideMove`: returns (average, end, primal) velocities.
/// `primal` (the end velocity) restores when `pmTime != 0` on completion.
pub fn slide_gravity_split(
    velocity: [f64; 3],
    gravity: f64,
    frame_time: f64,
    ground_normal: Option<[f64; 3]>,
) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let end_z = (f32(velocity[2]) - f32(gravity * frame_time)) as f64;
    let end = [velocity[0], velocity[1], end_z];
    let mut average = [velocity[0], velocity[1], ((velocity[2] + end_z) * 0.5)];
    if let Some(normal) = ground_normal {
        average = q3_clip_velocity(average, normal, Q3_OVERBOUNCE as f64);
    }
    let primal = end;
    (average, end, primal)
}

/// Step-up event ladder: height delta above 2 picks a step sound.
pub fn step_event_for_delta(delta: f64) -> Option<i32> {
    if delta <= 2.0 {
        None
    } else if delta < 7.0 {
        Some(EV_STEP_4)
    } else if delta < 11.0 {
        Some(EV_STEP_8)
    } else if delta < 15.0 {
        Some(EV_STEP_12)
    } else {
        Some(EV_STEP_16)
    }
}

/// Whether the ground trace accepts the step-up (steep enough).
pub fn ground_accepts_step(normal_z: f64, fraction: f64, has_plane: bool) -> bool {
    fraction != 1.0 && has_plane && normal_z >= STEP_MIN_NORMAL_Z as f64
}

/// Whether the raised trace blocks the step.
pub fn raised_blocks_step(all_solid: bool) -> bool {
    all_solid
}
