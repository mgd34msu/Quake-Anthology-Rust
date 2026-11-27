// SPDX-License-Identifier: GPL-2.0-or-later
//! Movement hull kernels. Pure core of
//! `src/movement/body-shape.ts`, `q1/common.ts`.

/// Bounds: (min, max) as [f64; 3] pairs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

/// A requested hull expands if any bound exceeds the previous.
pub fn expands(previous: &Bounds, requested: &Bounds) -> bool {
    requested.min[0] < previous.min[0]
        || requested.min[1] < previous.min[1]
        || requested.min[2] < previous.min[2]
        || requested.max[0] > previous.max[0]
        || requested.max[1] > previous.max[1]
        || requested.max[2] > previous.max[2]
}
/// Accepted bounds: expands && !clear -> previous, else requested.
pub fn movement_bounds(previous: &Bounds, requested: &Bounds, clear: bool) -> Bounds {
    if expands(previous, requested) && !clear {
        *previous
    } else {
        *requested
    }
}
/// Trace hit kinds: none 0, world 1, solid 2.
pub const HIT_NONE: i32 = 0;
pub const HIT_WORLD: i32 = 1;
pub const HIT_SOLID: i32 = 2;
/// World model number.
pub const WORLD_MODEL: i32 = 0;
