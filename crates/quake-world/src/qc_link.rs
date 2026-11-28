// SPDX-License-Identifier: GPL-2.0-or-later
//! QC entity link bounds (`qcLinkBounds`). Port of
//! `src/compat/qc/world-host.ts` (`qcLinkBounds`).
//!
//! WinQuake `world.c` `SV_LinkEdict` expands items horizontally and
//! other edicts on all axes.

use quake_contracts::math::{bounds as mk_bounds, Bounds, Vec3};
use quake_core::numeric::NumericOperations;

use crate::body::BodyState;

fn low(numeric: &NumericOperations, origin: f32, bound: f32, padding: f32) -> f32 {
    numeric.subtract(numeric.add(origin, bound), padding)
}

fn high(numeric: &NumericOperations, origin: f32, bound: f32, padding: f32) -> f32 {
    numeric.add(numeric.add(origin, bound), padding)
}

/// `qcLinkBounds(state, flags, numeric)`: items (flag 256) pad 15 on
/// x/y and 0 on z; other edicts pad 1 on every axis.
pub fn qc_link_bounds(state: &BodyState, flags: f64, numeric: &NumericOperations) -> Bounds {
    let item = (flags.trunc() as i64 & 256) != 0;
    let xy = if item { 15.0f32 } else { 1.0 };
    let z = if item { 0.0 } else { 1.0 };
    mk_bounds(
        Vec3 {
            x: low(numeric, state.origin.x, state.bounds.min.x, xy),
            y: low(numeric, state.origin.y, state.bounds.min.y, xy),
            z: low(numeric, state.origin.z, state.bounds.min.z, z),
        },
        Vec3 {
            x: high(numeric, state.origin.x, state.bounds.max.x, xy),
            y: high(numeric, state.origin.y, state.bounds.max.y, xy),
            z: high(numeric, state.origin.z, state.bounds.max.z, z),
        },
    )
}
