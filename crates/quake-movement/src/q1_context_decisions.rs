// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 movement-context pure decisions.
//! Pure core of `src/movement/q1/common.ts` (`MovementContext` decision
//! surface) and `MovementMath.horizontal`.
//!
//! The context orchestration (trace/state/effect plumbing) stays
//! host-side.

use crate::constants::Q1_CONTENTS_WATER;
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::scene_trace::TraceShape;

/// Default view height when no pose/options override applies.
pub const DEFAULT_VIEW_HEIGHT: f64 = 22.0;

/// Horizontal (XY) speed of a velocity vector.
pub fn horizontal_speed(velocity: [f64; 3]) -> f64 {
    (velocity[0] * velocity[0] + velocity[1] * velocity[1]).sqrt()
}

/// `SV_PointContents` collapse: source currents map to water.
pub fn collapse_contents(contents: i32) -> i32 {
    if (-14..=-9).contains(&contents) {
        Q1_CONTENTS_WATER
    } else {
        contents
    }
}

/// Vertical ladder wish from pitch-driven forward wish and upmove
/// (Quake II `PM_AddCurrents` model, grafted onto Q1).
pub fn ladder_wish_z(wish_z: f64, forward_move: f64, up_move: f64, velocity_z: f64) -> f64 {
    if velocity_z.abs() > 200.0 {
        return wish_z;
    }
    if forward_move > 0.0 && wish_z > 0.0 {
        return 200.0;
    }
    if forward_move > 0.0 && wish_z < 0.0 {
        return -200.0;
    }
    if up_move > 0.0 {
        return 200.0;
    }
    if up_move < 0.0 {
        return -200.0;
    }
    wish_z
}

/// Whether a stationary trace at this origin is free.
pub fn position_free(start_solid: bool, all_solid: bool) -> bool {
    !start_solid && !all_solid
}

/// `shapeBounds` in `movement/q1/common.ts`: point traces collapse to
/// zero bounds, other shapes keep their authored bounds.
pub fn shape_bounds(shape: &TraceShape) -> Bounds {
    match shape {
        TraceShape::Point => Bounds {
            min: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            max: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        },
        TraceShape::Box { bounds } | TraceShape::Capsule { bounds } => *bounds,
    }
}
