// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease spatial kernels: rotated brush envelopes and the network solid
//! packing (`src/compat/q2/rerelease/spatial.ts`).

/// Vector triple.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// Axis-aligned bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

/// Body state relevant to linking.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyState {
    pub origin: Vec3,
    pub angles: Vec3,
    pub bounds: Bounds,
}

/// `rereleaseLinkBounds`: rotated brush envelope plus one-unit padding.
pub fn rerelease_link_bounds(state: &BodyState, solid: i32) -> Bounds {
    let (mut min, mut max) = (state.bounds.min, state.bounds.max);
    let rotated =
        solid == 3 && (state.angles.x != 0.0 || state.angles.y != 0.0 || state.angles.z != 0.0);
    if rotated {
        let extent = min
            .x
            .abs()
            .max(min.y.abs())
            .max(min.z.abs())
            .max(max.x.abs())
            .max(max.y.abs())
            .max(max.z.abs());
        min = Vec3 {
            x: -extent,
            y: -extent,
            z: -extent,
        };
        max = Vec3 {
            x: extent,
            y: extent,
            z: extent,
        };
    }
    let add = |origin: f32, bound: f32| f32::from_le_bytes((origin + bound).to_le_bytes());
    let pad = |value: f32| f32::from_le_bytes(value.to_le_bytes());
    Bounds {
        min: Vec3 {
            x: pad(add(state.origin.x, min.x) - 1.0),
            y: pad(add(state.origin.y, min.y) - 1.0),
            z: pad(add(state.origin.z, min.z) - 1.0),
        },
        max: Vec3 {
            x: pad(add(state.origin.x, max.x) + 1.0),
            y: pad(add(state.origin.y, max.y) + 1.0),
            z: pad(add(state.origin.z, max.z) + 1.0),
        },
    }
}

/// `rereleaseNetworkSolid`: q2pro v2 packing of a PVS solid.
pub fn rerelease_network_solid(bounds: &Bounds, solid: i32, server_flags: i32) -> u32 {
    if solid == 3 {
        return 31;
    }
    let degenerate = bounds.min.x == bounds.max.x
        && bounds.min.y == bounds.max.y
        && bounds.min.z == bounds.max.z;
    if solid != 2 || (server_flags & 2) != 0 || degenerate {
        return 0;
    }
    let clamp = |value: f32, minimum: i32| i32::max(minimum, i32::min(255, (value as i32).max(0)));
    let packed = ((clamp(bounds.max.z + 32.0, 0) as u32) << 24)
        | ((clamp(-bounds.min.z, 0) as u32) << 16)
        | ((clamp(bounds.max.y, 1) as u32) << 8)
        | clamp(bounds.max.x, 1) as u32;
    if packed == 31 {
        0
    } else {
        packed
    }
}
