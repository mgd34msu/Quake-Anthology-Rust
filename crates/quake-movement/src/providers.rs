// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2/Q3 provider movement steps.
//! Port of `src/movement/q2/classic.ts` + `src/movement/q3/move.ts`
//! walk/jump subsets.

use quake_contracts::math::Vec3;
use quake_core::math::normalize3_or_zero;

use crate::constants::PhysicsPreset;
use crate::slide::slide_clip;
use crate::step::{air_step, apply_gravity, apply_jump, Q1_MOVE_WALK};
use crate::sweep_body::{
    sweep_body, sweep_body_paired, BodyTrace, CollisionPolicy, PairedResponse, SweepStop,
};
use crate::walk::{accelerate, friction, water_move};

/// Q2 swept step: `sweepQ2Body` with the Q2 collision policy.
pub fn q2_swept_step(
    origin: &mut Vec3,
    velocity: &mut Vec3,
    frame_seconds: f32,
    trace: &mut dyn FnMut(Vec3, Vec3) -> BodyTrace,
) -> SweepStop {
    sweep_body(
        origin,
        velocity,
        frame_seconds,
        &CollisionPolicy::q2(),
        false,
        trace,
    )
}

/// Q3 swept step: `slideMove` gravity branch + paired sweep with the
/// Q3 policy (`q3/slide-move.ts`). Sweeps at half gravity with the
/// paired plane response (seeds: ground normal, then normalized
/// velocity), restoring the tracked end velocity on completion.
/// Returns `(stop, max_impact_speed)`; `ground_normal` clips the
/// sweep velocity first and seeds the first plane when provided.
pub fn q3_swept_step(
    origin: &mut Vec3,
    velocity: &mut Vec3,
    gravity: f32,
    frame_seconds: f32,
    ground_normal: Option<Vec3>,
    trace: &mut dyn FnMut(Vec3, Vec3) -> BodyTrace,
) -> (SweepStop, f32) {
    let end_vz = velocity.z - gravity * frame_seconds;
    let mut end_velocity = Vec3 {
        x: velocity.x,
        y: velocity.y,
        z: end_vz,
    };
    velocity.z = (velocity.z + end_vz) * 0.5;
    if let Some(gn) = ground_normal {
        *velocity = slide_clip(*velocity, gn);
    }
    let mut seeds = Vec::new();
    if let Some(gn) = ground_normal {
        seeds.push(gn);
    }
    seeds.push(normalize3_or_zero(*velocity));
    let paired = PairedResponse {
        seeds,
        enter_threshold: 0.1,
        end_velocity,
        duplicate_threshold: Some(0.99),
    };
    let mut impact = 0.0;
    let stop = sweep_body_paired(
        origin,
        velocity,
        &mut end_velocity,
        frame_seconds,
        &paired,
        &CollisionPolicy::q3(),
        false,
        &mut impact,
        trace,
    );
    if stop == SweepStop::Complete {
        *velocity = end_velocity;
    }
    (stop, impact)
}

/// Q3 step-up: `stepSlideMove` in `q3/slide-move.ts`.
/// After a blocking slide, tries to rise up to 18 units and drop back,
/// accepting the result when lower ground exists. Returns
/// `(stepped, delta_z)`; the caller maps `delta_z` to step sounds.
pub fn q3_step_slide(
    origin: &mut Vec3,
    velocity: &mut Vec3,
    gravity: f32,
    frame_seconds: f32,
    trace: &mut dyn FnMut(Vec3, Vec3) -> BodyTrace,
) -> (bool, f32) {
    let start_origin = *origin;
    let start_velocity = *velocity;
    if q3_swept_step(origin, velocity, gravity, frame_seconds, None, trace).0 == SweepStop::Complete
    {
        return (false, 0.0);
    }
    let down = Vec3 {
        x: start_origin.x,
        y: start_origin.y,
        z: start_origin.z - 18.0,
    };
    let ground = trace(start_origin, down);
    if velocity.z > 0.0 && (ground.fraction == 1.0 || ground.normal.z < 0.7) {
        return (false, 0.0);
    }
    let up = Vec3 {
        x: start_origin.x,
        y: start_origin.y,
        z: start_origin.z + 18.0,
    };
    let raised = trace(start_origin, up);
    if raised.all_solid {
        return (false, 0.0);
    }
    let step_size = raised.end.z - start_origin.z;
    *origin = raised.end;
    *velocity = start_velocity;
    q3_swept_step(origin, velocity, gravity, frame_seconds, None, trace);
    let dropped_target = Vec3 {
        x: origin.x,
        y: origin.y,
        z: origin.z - step_size,
    };
    let dropped = trace(*origin, dropped_target);
    if !dropped.all_solid {
        *origin = dropped.end;
    }
    if dropped.fraction < 1.0 {
        *velocity = crate::slide::slide_clip(*velocity, dropped.normal);
    }
    let delta = origin.z - start_origin.z;
    if delta > 2.0 {
        (true, delta)
    } else {
        (false, 0.0)
    }
}

/// Q2 classic walk: friction + accelerate on ground, air accelerate.
pub fn q2_walk_step(
    velocity: Vec3,
    wish_dir: Vec3,
    wish_speed: f32,
    preset: &PhysicsPreset,
    frame_seconds: f32,
    on_ground: bool,
) -> Vec3 {
    if on_ground {
        let after_friction = friction(velocity, preset, frame_seconds, 1.0);
        accelerate(
            after_friction,
            wish_dir,
            wish_speed,
            preset,
            frame_seconds,
            false,
        )
    } else {
        accelerate(velocity, wish_dir, wish_speed, preset, frame_seconds, true)
    }
}

/// Q3 walk: same kernel with the Q3 preset (higher air accelerate).
pub fn q3_walk_step(
    velocity: Vec3,
    wish_dir: Vec3,
    wish_speed: f32,
    preset: &PhysicsPreset,
    frame_seconds: f32,
    on_ground: bool,
) -> Vec3 {
    if on_ground {
        let after_friction = friction(velocity, preset, frame_seconds, 1.0);
        accelerate(
            after_friction,
            wish_dir,
            wish_speed,
            preset,
            frame_seconds,
            false,
        )
    } else {
        accelerate(velocity, wish_dir, wish_speed, preset, frame_seconds, true)
    }
}

/// Water branch used by all three families.
pub fn water_step(
    velocity: Vec3,
    wish_dir: Vec3,
    wish_speed: f32,
    preset: &PhysicsPreset,
    frame_seconds: f32,
) -> Vec3 {
    water_move(velocity, wish_dir, wish_speed, preset, frame_seconds)
}

/// Full Q1 step: air/water choice + gravity.
pub fn q1_step(
    velocity: Vec3,
    wish: Vec3,
    wish_speed: f32,
    preset: &PhysicsPreset,
    frame_seconds: f32,
    on_ground: bool,
    in_water: bool,
) -> Vec3 {
    let stepped = if in_water {
        let len = (wish.x * wish.x + wish.y * wish.y + wish.z * wish.z).sqrt();
        let dir = if len > 0.0 {
            Vec3 {
                x: wish.x / len,
                y: wish.y / len,
                z: wish.z / len,
            }
        } else {
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            }
        };
        water_step(velocity, dir, wish_speed, preset, frame_seconds)
    } else {
        air_step(
            velocity,
            wish,
            wish_speed,
            preset,
            frame_seconds,
            on_ground,
            Q1_MOVE_WALK,
        )
    };
    apply_gravity(stepped, preset, frame_seconds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec3;
    use quake_core::math::length3;

    #[test]
    fn q2_ground_decays_and_accelerates() {
        let preset = PhysicsPreset::q2();
        let stepped = q2_walk_step(
            vec3(200.0, 0.0, 0.0),
            vec3(0.0, 0.0, 0.0),
            0.0,
            &preset,
            0.016,
            true,
        );
        assert!(length3(stepped) < 200.0);
        let boosted = q2_walk_step(
            vec3(0.0, 0.0, 0.0),
            vec3(1.0, 0.0, 0.0),
            100.0,
            &preset,
            1.0,
            true,
        );
        assert!(length3(boosted) > 0.0);
    }

    #[test]
    fn q2_q3_swept_steps() {
        use crate::sweep_body::{BodyTrace, SweepStop};
        let mut open = |_start: Vec3, end: Vec3| BodyTrace {
            fraction: 1.0,
            end,
            normal: vec3(0.0, 0.0, 1.0),
            all_solid: false,
            start_solid: false,
        };
        let mut origin = vec3(0.0, 0.0, 100.0);
        let mut velocity = vec3(0.0, 0.0, 0.0);
        let stop = q2_swept_step(&mut origin, &mut velocity, 0.016, &mut open);
        assert_eq!(stop, SweepStop::Complete);
        let mut origin = vec3(0.0, 0.0, 100.0);
        let mut velocity = vec3(0.0, 0.0, 0.0);
        let (stop, _) = q3_swept_step(&mut origin, &mut velocity, 800.0, 0.016, None, &mut open);
        assert_eq!(stop, SweepStop::Complete);
        assert!(velocity.z < 0.0);
        assert!(origin.z < 100.0);
    }

    #[test]
    fn q3_swept_step_paired_reports_impact() {
        use crate::sweep_body::{BodyTrace, SweepStop};
        // Wall x=5, normal (-1,0,0); velocity (100, 0, 0), gravity 0.
        let mut trace = |start: Vec3, end: Vec3| {
            if end.x > 5.0 && start.x <= 5.0 {
                let fraction = (5.0 - start.x) / (end.x - start.x);
                BodyTrace {
                    fraction,
                    end: Vec3 {
                        x: 5.0,
                        y: start.y,
                        z: start.z,
                    },
                    normal: vec3(-1.0, 0.0, 0.0),
                    all_solid: false,
                    start_solid: false,
                }
            } else {
                BodyTrace {
                    fraction: 1.0,
                    end,
                    normal: vec3(0.0, 0.0, 1.0),
                    all_solid: false,
                    start_solid: false,
                }
            }
        };
        let mut origin = vec3(0.0, 0.0, 0.0);
        let mut velocity = vec3(100.0, 0.0, 0.0);
        let (stop, impact) = q3_swept_step(&mut origin, &mut velocity, 0.0, 1.0, None, &mut trace);
        assert_eq!(stop, SweepStop::Complete);
        assert!(impact > 90.0, "impact={impact}");
        assert!((origin.x - 5.0).abs() < 0.1);
    }

    #[test]
    fn q1_step_gravity() {
        let preset = PhysicsPreset::q1();
        let stepped = q1_step(
            vec3(0.0, 0.0, 0.0),
            vec3(0.0, 0.0, 0.0),
            0.0,
            &preset,
            0.1,
            false,
            false,
        );
        assert!(stepped.z < 0.0);
    }
}
