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

#[cfg(test)]
#[path = "qc_link_goldens.rs"]
mod qc_link_goldens;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qc_link::qc_link_goldens::{LinkCase, VecR, LINK_CASES};
    use quake_contracts::math::vec3;
    use quake_contracts::numeric::NumericProfile;

    fn decompose(vector: VecR) -> Vec3 {
        vec3(
            f32::from_bits(vector.x),
            f32::from_bits(vector.y),
            f32::from_bits(vector.z),
        )
    }

    fn run_case(case: &LinkCase) {
        let state = BodyState {
            origin: decompose(case.origin),
            angles: vec3(0.0, 0.0, 0.0),
            velocity: vec3(0.0, 0.0, 0.0),
            bounds: mk_bounds(decompose(case.min), decompose(case.max)),
            ground: None,
        };
        let numeric = NumericOperations::new(NumericProfile::q1_donor());
        let result = qc_link_bounds(&state, f64::from_bits(case.flags), &numeric);
        assert_eq!(
            (
                result.min.x.to_bits(),
                result.min.y.to_bits(),
                result.min.z.to_bits()
            ),
            (
                case.expected_min.x,
                case.expected_min.y,
                case.expected_min.z
            ),
            "min {}",
            case.name
        );
        assert_eq!(
            (
                result.max.x.to_bits(),
                result.max.y.to_bits(),
                result.max.z.to_bits()
            ),
            (
                case.expected_max.x,
                case.expected_max.y,
                case.expected_max.z
            ),
            "max {}",
            case.name
        );
    }

    #[test]
    fn link_bounds_match_oracle() {
        for case in LINK_CASES {
            run_case(case);
        }
    }
}
