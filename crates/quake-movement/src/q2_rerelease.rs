// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease movement driver.
//! Port of `src/movement/q2/rerelease.ts` (`createRereleaseMovement`,
//! `pmoveRerelease`): the pmoves with the shared `pml` holder,
//! dual-plane traces, duplicate-plane recovery, and duck body
//! bounds. Weapon and animation steps stay host-side.

use crate::q2_math::MovementMath;
use crate::q2_types::{TraceT, Vec3};

/// Bit of a touch plane check.
pub type Element = fn(usize) -> f64;

/// `Q2RereleaseMovementContext`: the game DLL shares `pml` between
/// all Pmove and SV_FlyMove calls. Prediction owns a separate
/// context. Pmove resets it; server duplicate-plane recovery does not.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RereleaseMovementContext {
    pub pml_origin: Vec3,
}

impl RereleaseMovementContext {
    pub fn capture(&self) -> Vec3 {
        self.pml_origin
    }

    pub fn restore(&mut self, origin: Vec3) {
        self.pml_origin = origin;
    }
}

pub use crate::q2_types::TouchListT as TouchList;

/// Side check for stuck detection.
#[derive(Clone, Debug, PartialEq)]
pub struct SideCheck {
    pub normal: [f64; 3],
    pub mins: [f64; 3],
    pub maxs: [f64; 3],
}

pub const SIDE_CHECKS: [SideCheck; 6] = [
    SideCheck {
        normal: [0.0, 0.0, 1.0],
        mins: [-1.0, -1.0, 0.0],
        maxs: [1.0, 1.0, 0.0],
    },
    SideCheck {
        normal: [0.0, 0.0, -1.0],
        mins: [-1.0, -1.0, 0.0],
        maxs: [1.0, 1.0, 0.0],
    },
    SideCheck {
        normal: [1.0, 0.0, 0.0],
        mins: [0.0, -1.0, -1.0],
        maxs: [0.0, 1.0, 1.0],
    },
    SideCheck {
        normal: [-1.0, 0.0, 0.0],
        mins: [0.0, -1.0, -1.0],
        maxs: [0.0, 1.0, 1.0],
    },
    SideCheck {
        normal: [0.0, 1.0, 0.0],
        mins: [-1.0, 0.0, -1.0],
        maxs: [1.0, 0.0, 1.0],
    },
    SideCheck {
        normal: [0.0, -1.0, 0.0],
        mins: [-1.0, 0.0, -1.0],
        maxs: [1.0, 0.0, 1.0],
    },
];

/// Stuck detection result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StuckResultT {
    Fixed,
    GoodPosition,
    NoGoodPosition,
}

/// `G_FixStuckObject_Generic`: push out of a solid until the body fits.
pub fn fix_stuck_object_generic(
    origin: Vec3,
    own_mins: Vec3,
    own_maxs: Vec3,
    math: &MovementMath,
    trace: &mut dyn FnMut(Vec3, Vec3, Vec3, Vec3) -> TraceT,
) -> (StuckResultT, Vec3) {
    if !trace(origin, own_mins, own_maxs, origin).start_solid {
        return (StuckResultT::GoodPosition, origin);
    }
    let mut good_positions: Vec<(f64, Vec3)> = Vec::new();
    for side in SIDE_CHECKS.iter() {
        let mut start = origin;
        let mut mins = [0.0; 3];
        let mut maxs = [0.0; 3];
        for i in 0..3 {
            if side.normal[i] < 0.0 {
                start[i] = math.scalar_add(start[i], own_mins[i]);
            } else if side.normal[i] > 0.0 {
                start[i] = math.scalar_add(start[i], own_maxs[i]);
            }
            if side.mins[i] == -1.0 {
                mins[i] = own_mins[i];
            } else if side.mins[i] == 1.0 {
                mins[i] = own_maxs[i];
            }
            if side.maxs[i] == -1.0 {
                maxs[i] = own_mins[i];
            } else if side.maxs[i] == 1.0 {
                maxs[i] = own_maxs[i];
            }
        }
        let mut trace_result = trace(start, mins, maxs, start);
        let mut epsilon_fix: Option<usize> = None;
        let mut epsilon_dir = 0.0;
        if trace_result.start_solid {
            for i in 0..3 {
                if side.normal[i] != 0.0 {
                    continue;
                }
                let mut step = start;
                step[i] = math.scalar_add(step[i], 1.0);
                trace_result = trace(step, mins, maxs, step);
                if !trace_result.start_solid {
                    start = step;
                    epsilon_fix = Some(i);
                    epsilon_dir = 1.0;
                    break;
                }
                step[i] = math.scalar_subtract(step[i], 2.0);
                trace_result = trace(step, mins, maxs, step);
                if !trace_result.start_solid {
                    start = step;
                    epsilon_fix = Some(i);
                    epsilon_dir = -1.0;
                    break;
                }
            }
        }
        if trace_result.start_solid {
            continue;
        }
        let mut opposite = origin;
        let other_side = &SIDE_CHECKS[SIDE_CHECKS
            .iter()
            .position(|other| std::ptr::eq(other, side))
            .unwrap_or(0)
            ^ 1];
        for i in 0..3 {
            if other_side.normal[i] < 0.0 {
                opposite[i] = math.scalar_add(opposite[i], own_mins[i]);
            } else if other_side.normal[i] > 0.0 {
                opposite[i] = math.scalar_add(opposite[i], own_maxs[i]);
            }
        }
        if let Some(axis) = epsilon_fix {
            opposite[axis] = math.scalar_add(opposite[axis], epsilon_dir);
        }
        trace_result = trace(start, mins, maxs, opposite);
        if trace_result.start_solid {
            continue;
        }
        let mut end = trace_result.end_pos;
        for (i, slot) in end.iter_mut().enumerate() {
            *slot = math.scalar_add(*slot, math.scalar_multiply(side.normal[i], 0.125));
        }
        let delta = [
            end[0] - opposite[0],
            end[1] - opposite[1],
            end[2] - opposite[2],
        ];
        let mut new_origin = [
            origin[0] + delta[0],
            origin[1] + delta[1],
            origin[2] + delta[2],
        ];
        if let Some(axis) = epsilon_fix {
            new_origin[axis] = math.scalar_add(new_origin[axis], epsilon_dir);
        }
        if trace(new_origin, own_mins, own_maxs, new_origin).start_solid {
            continue;
        }
        good_positions.push((math.length_squared(delta), new_origin));
    }
    if !good_positions.is_empty() {
        if good_positions.len() > 1 {
            good_positions.sort_by(|a, b| a.0.total_cmp(&b.0));
            good_positions.dedup();
        }
        return (StuckResultT::Fixed, good_positions[0].1);
    }
    (StuckResultT::NoGoodPosition, origin)
}

/// `PM_StepSlideMove_Generic`: swept clip with touch records,
/// dual-plane selection, and duplicate-plane recovery (`p_move.cpp:282-434`).
pub fn step_slide_move_generic(
    mut origin: Vec3,
    mut velocity: Vec3,
    frametime: f64,
    mins: Vec3,
    maxs: Vec3,
    math: &MovementMath,
    touch: &mut TouchList,
    has_time: bool,
    trace_func: &mut dyn FnMut(Vec3, Vec3, Vec3, Vec3) -> TraceT,
    context: &mut RereleaseMovementContext,
) -> (Vec3, Vec3) {
    let primal_velocity = velocity;
    let mut planes: Vec<Vec3> = Vec::with_capacity(5);
    let mut time_left = frametime;
    for _ in 0..4 {
        let end = [
            math.scalar_add(origin[0], math.scalar_multiply(time_left, velocity[0])),
            math.scalar_add(origin[1], math.scalar_multiply(time_left, velocity[1])),
            math.scalar_add(origin[2], math.scalar_multiply(time_left, velocity[2])),
        ];
        let mut trace = trace_func(origin, mins, maxs, end);
        if trace.all_solid {
            velocity[2] = math.scalar_store(0.0);
            touch.record(trace);
            return (origin, velocity);
        }
        if trace.surface2.is_some() {
            let clipped_a = math.slide_clip_velocity(velocity, trace.plane.normal, 1.01);
            let clipped_b = math.slide_clip_velocity(velocity, trace.plane2.normal, 1.01);
            let better = (0..3).any(|i| clipped_a[i].abs() < clipped_b[i].abs());
            if better {
                trace.plane = trace.plane2.clone();
                trace.surface = trace.surface2.clone();
            }
        }
        if trace.fraction > 0.0 {
            origin = trace.end_pos;
            planes.clear();
        }
        if trace.fraction == 1.0 {
            break;
        }
        touch.record(trace.clone());
        time_left =
            math.scalar_subtract(time_left, math.scalar_multiply(time_left, trace.fraction));
        if planes.len() >= 5 {
            velocity = [0.0; 3];
            break;
        }
        let mut duplicate = false;
        for plane in &planes {
            if math.dot(trace.plane.normal, *plane) > 0.99 {
                origin[0] =
                    math.scalar_add(origin[0], math.scalar_multiply(trace.plane.normal[0], 0.01));
                origin[1] =
                    math.scalar_add(origin[1], math.scalar_multiply(trace.plane.normal[1], 0.01));
                let (stuck_result, fixed) =
                    fix_stuck_object_generic(origin, mins, maxs, math, trace_func);
                if stuck_result == StuckResultT::Fixed {
                    origin = fixed;
                }
                context.pml_origin = origin;
                duplicate = true;
                break;
            }
        }
        if duplicate {
            continue;
        }
        planes.push(trace.plane.normal);
        let mut found = false;
        for (i, &plane) in planes.iter().enumerate() {
            velocity = math.slide_clip_velocity(velocity, plane, 1.01);
            if planes
                .iter()
                .enumerate()
                .all(|(j, &other)| j == i || math.dot(velocity, other) >= 0.0)
            {
                found = true;
                break;
            }
        }
        if !found {
            if planes.len() != 2 {
                velocity = [0.0; 3];
                break;
            }
            let dir = math.cross(planes[0], planes[1]);
            let d = math.dot(dir, velocity);
            velocity = math.scale(dir, d);
        }
        if math.dot(velocity, primal_velocity) <= 0.0 {
            velocity = [0.0; 3];
            break;
        }
    }
    if has_time {
        velocity = primal_velocity;
    }
    (origin, velocity)
}
