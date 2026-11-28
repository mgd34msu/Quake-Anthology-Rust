// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 classic pmove pure kernels.
//! Pure core of `src/movement/q2/classic.ts` (`PM_Friction`,
//! `PM_Accelerate` air variant, `PM_StepSlideMove` decision,
//! `equipmentSpeed`, `toShort`).
//!
//! These differ from the generic walk kernels in `walk.rs`: slick-surface
//! exemption with water-level scaling, the 30-unit air wish-speed cap, and
//! the step-up/step-down distance decision. Full pmove orchestration
//! (tracing, categorization, duck/fly branches) stays host-side.

/// Surface flag that exempts ground friction (`SURF_SLICK`).
pub const SURF_SLICK: i32 = 2;
/// Step-up height (`STEPSIZE`).
pub const STEP_SIZE: f64 = 18.0;
/// Minimum step normal z (`MIN_STEP_NORMAL`).
pub const MIN_STEP_NORMAL: f64 = 0.7;
/// Air wish-speed cap.
pub const AIR_WISH_CAP: f64 = 30.0;
/// Default classic friction/stopspeed/waterfriction.
pub const PM_FRICTION: f64 = 6.0;
pub const PM_STOPSPEED: f64 = 100.0;
pub const PM_WATERFRICTION: f64 = 1.0;

/// `toShort`: 16-bit signed truncation (`(x << 16) >> 16`).
pub fn to_short(value: i32) -> i32 {
    (value << 16) >> 16
}

/// `equipmentSpeed`: apply the speed multiplier unless it is 1.
pub fn equipment_speed(value: f64, multiplier: f64) -> f64 {
    if multiplier == 1.0 {
        value
    } else {
        value * multiplier
    }
}

/// Q2 classic friction drop for one frame. Returns the post-friction
/// velocity (x/y zeroed below speed 1, z preserved).
pub fn classic_friction(
    velocity: [f64; 3],
    frametime: f64,
    has_ground: bool,
    ground_slick: bool,
    ladder: bool,
    water_level: i32,
) -> [f64; 3] {
    let speed =
        (velocity[0] * velocity[0] + velocity[1] * velocity[1] + velocity[2] * velocity[2]).sqrt();
    if speed < 1.0 {
        return [0.0, 0.0, velocity[2]];
    }
    let mut drop = 0.0;
    if (has_ground && !ground_slick) || ladder {
        let control = if speed < PM_STOPSPEED {
            PM_STOPSPEED
        } else {
            speed
        };
        drop += control * PM_FRICTION * frametime;
    }
    if water_level != 0 && !ladder {
        drop += speed * PM_WATERFRICTION * (water_level as f64) * frametime;
    }
    let new_speed = (speed - drop).max(0.0);
    if new_speed == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        let scale = new_speed / speed;
        [
            velocity[0] * scale,
            velocity[1] * scale,
            velocity[2] * scale,
        ]
    }
}

/// Ground accelerate: current-speed gate plus capped add, always applied.
pub fn classic_accelerate(
    velocity: [f64; 3],
    wish_dir: [f64; 3],
    wish_speed: f64,
    accel: f64,
    frametime: f64,
) -> [f64; 3] {
    let current = velocity[0] * wish_dir[0] + velocity[1] * wish_dir[1] + velocity[2] * wish_dir[2];
    let add = wish_speed - current;
    if add <= 0.0 {
        return velocity;
    }
    let accel_speed = (accel * frametime * wish_speed).min(add);
    [
        velocity[0] + accel_speed * wish_dir[0],
        velocity[1] + accel_speed * wish_dir[1],
        velocity[2] + accel_speed * wish_dir[2],
    ]
}

/// Air accelerate: wish speed capped at 30 before the add check.
pub fn classic_air_accelerate(
    velocity: [f64; 3],
    wish_dir: [f64; 3],
    wish_speed: f64,
    accel: f64,
    frametime: f64,
) -> [f64; 3] {
    let capped = wish_speed.min(AIR_WISH_CAP);
    let current = velocity[0] * wish_dir[0] + velocity[1] * wish_dir[1] + velocity[2] * wish_dir[2];
    let add = capped - current;
    if add <= 0.0 {
        return velocity;
    }
    let accel_speed = (accel * wish_speed * frametime).min(add);
    [
        velocity[0] + accel_speed * wish_dir[0],
        velocity[1] + accel_speed * wish_dir[1],
        velocity[2] + accel_speed * wish_dir[2],
    ]
}

/// Horizontal squared distance between two origins (`down_dist`/`up_dist`).
pub fn horizontal_distance_squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    dx * dx + dy * dy
}

/// Step decision: keep the stepped move unless the flat move traveled
/// farther or the stepped plane is too steep (the source reverts then).
pub fn step_prefers_stepped(
    down_origin: [f64; 3],
    start_origin: [f64; 3],
    up_origin: [f64; 3],
    plane_normal_z: f64,
) -> bool {
    let down_dist = horizontal_distance_squared(down_origin, start_origin);
    let up_dist = horizontal_distance_squared(up_origin, start_origin);
    !(down_dist > up_dist || plane_normal_z < MIN_STEP_NORMAL)
}
