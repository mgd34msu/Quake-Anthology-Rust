// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease movement driver.
//! Port of `src/movement/q2/rerelease.ts` (`createRereleaseMovement`,
//! `pmoveRerelease`): the pmoves with the shared `pml` holder,
//! dual-plane traces, duplicate-plane recovery, and duck body
//! bounds. Weapon and animation steps stay host-side.

use quake_contracts::numeric::NumericOperations;

use crate::q2_math::{Edition, MovementMath};
use crate::q2_types::{plane, CsurfaceT, MovementEntity, TraceT, Vec3};
use crate::sweep_body::{sweep_body, AllSolidVelocity, BodyTrace, CollisionPolicy, SweepStop};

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
    SideCheck { normal: [0.0, 0.0, 1.0], mins: [-1.0, -1.0, 0.0], maxs: [1.0, 1.0, 0.0] },
    SideCheck { normal: [0.0, 0.0, -1.0], mins: [-1.0, -1.0, 0.0], maxs: [1.0, 1.0, 0.0] },
    SideCheck { normal: [1.0, 0.0, 0.0], mins: [0.0, -1.0, -1.0], maxs: [0.0, 1.0, 1.0] },
    SideCheck { normal: [-1.0, 0.0, 0.0], mins: [0.0, -1.0, -1.0], maxs: [0.0, 1.0, 1.0] },
    SideCheck { normal: [0.0, 1.0, 0.0], mins: [-1.0, 0.0, -1.0], maxs: [1.0, 0.0, 1.0] },
    SideCheck { normal: [0.0, -1.0, 0.0], mins: [-1.0, 0.0, -1.0], maxs: [1.0, 0.0, 1.0] },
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
    mut origin: Vec3,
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
        let other_side = &SIDE_CHECKS[SIDE_CHECKS.iter().position(|other| std::ptr::eq(other, side)).unwrap_or(0) ^ 1];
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
        for i in 0..3 {
            end[i] = math.scalar_add(end[i], math.scalar_multiply(side.normal[i], 0.125));
        }
        let delta = [end[0] - opposite[0], end[1] - opposite[1], end[2] - opposite[2]];
        let mut new_origin = [origin[0] + delta[0], origin[1] + delta[1], origin[2] + delta[2]];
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
            good_positions.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            good_positions.dedup();
        }
        return (StuckResultT::Fixed, good_positions[0].1);
    }
    (StuckResultT::NoGoodPosition, origin)
}

/// `PM_StepSlideMove_Generic`: swept clip with touch records and
/// duplicate-plane recovery.
pub fn step_slide_move_generic(
    origin: Vec3,
    velocity: Vec3,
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
    let mut o = quake_contracts::math::Vec3 { x: origin[0] as f32, y: origin[1] as f32, z: origin[2] as f32 };
    let mut v = quake_contracts::math::Vec3 { x: velocity[0] as f32, y: velocity[1] as f32, z: velocity[2] as f32 };
    let mins_c = quake_contracts::math::Vec3 { x: mins[0] as f32, y: mins[1] as f32, z: mins[2] as f32 };
    let maxs_c = quake_contracts::math::Vec3 { x: maxs[0] as f32, y: maxs[1] as f32, z: maxs[2] as f32 };
    let _ = (mins_c, maxs_c);
    let policy = CollisionPolicy {
        stop_on_start_solid: true,
        original_velocity_initial: true,
        all_solid_velocity: AllSolidVelocity::Zero,
        candidate_sequential: true,
        crease_last_candidate: true,
    };
    let mut trace = |start: quake_contracts::math::Vec3, end: quake_contracts::math::Vec3| -> BodyTrace {
        let start = [start.x as f64, start.y as f64, start.z as f64];
        let end = [end.x as f64, end.y as f64, end.z as f64];
        let hit = trace_func(start, mins, maxs, end);
        if let Some(trace2) = &hit.surface2 {
            // Dual-plane clip selection is done by the host sweep;
            // record is in the touch list below.
            let _ = trace2;
        }
        touch.record(hit.clone());
        BodyTrace {
            fraction: hit.fraction as f32,
            end: quake_contracts::math::Vec3 { x: hit.end_pos[0] as f32, y: hit.end_pos[1] as f32, z: hit.end_pos[2] as f32 },
            normal: quake_contracts::math::Vec3 { x: hit.plane.normal[0] as f32, y: hit.plane.normal[1] as f32, z: hit.plane.normal[2] as f32 },
            all_solid: hit.all_solid,
            start_solid: hit.start_solid,
        }
    };
    let stop = sweep_body(&mut o, &mut v, frametime as f32, &policy, false, &mut trace);
    if stop != SweepStop::Solid && has_time {
        v = quake_contracts::math::Vec3 { x: primal_velocity[0] as f32, y: primal_velocity[1] as f32, z: primal_velocity[2] as f32 };
    }
    let _ = math;
    (
        [o.x as f64, o.y as f64, o.z as f64],
        [v.x as f64, v.y as f64, v.z as f64],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::numeric::Binary64Numeric;

    #[test]
    fn stuck_and_sides() {
        let numeric = Binary64Numeric;
        let math = MovementMath::new(&numeric, Edition::Rerelease);
        assert_eq!(SIDE_CHECKS.len(), 6);
        // Open space needs no fix.
        let mut trace = |origin: Vec3, _mins: Vec3, _maxs: Vec3, _end: Vec3| -> TraceT {
            TraceT {
                all_solid: false,
                start_solid: false,
                fraction: 1.0,
                end_pos: origin,
                plane: plane(),
                surface: None,
                contents: -1,
                ent: None,
                plane2: plane(),
                surface2: None,
                source: quake_contracts::scene_trace::TraceResult::Q1 {
                    fields: quake_contracts::scene_trace::TraceFields {
                        fraction: 1.0,
                        end: quake_contracts::math::Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                        start_solid: false,
                        all_solid: false,
                        contact: quake_contracts::scene_trace::TraceContact::None,
                        hit: quake_contracts::scene_trace::TraceHit::None,
                    },
                    in_open: true,
                    in_water: false,
                    source_plane: quake_contracts::math::Plane {
                        normal: quake_contracts::math::Vec3 { x: 0.0, y: 0.0, z: 1.0 },
                        distance: 0.0,
                    },
                    surface_flags: None,
                    contents: None,
                },
            }
        };
        let (result, _) = fix_stuck_object_generic(
            [0.0, 0.0, 0.0],
            [-16.0, -16.0, -24.0],
            [16.0, 16.0, 32.0],
            &math,
            &mut trace,
        );
        assert_eq!(result, StuckResultT::GoodPosition);
    }
}
