// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease spatial helpers.
//! Port of `src/compat/q2/rerelease/spatial.ts`
//! (`rereleaseLinkBounds`, `rereleaseNetworkSolid`).

use quake_contracts::math::{Bounds, Vec3};

fn f(value: f64) -> f64 {
    value as f32 as f64
}

/// q2repro server/world.c SV_LinkEdict: rotated brush envelope plus
/// one-unit padding.
pub fn rerelease_link_bounds(origin: Vec3, bounds: &Bounds, angles: Vec3, solid: i32) -> Bounds {
    let (mut min, mut max) = (bounds.min, bounds.max);
    if solid == 3 && (angles.x != 0.0 || angles.y != 0.0 || angles.z != 0.0) {
        let extent = [min.x, min.y, min.z, max.x, max.y, max.z]
            .iter()
            .map(|value| value.abs())
            .fold(0.0f32, f32::max);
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
    Bounds {
        min: Vec3 {
            x: f(f(origin.x as f64 + min.x as f64) - 1.0) as f32,
            y: f(f(origin.y as f64 + min.y as f64) - 1.0) as f32,
            z: f(f(origin.z as f64 + min.z as f64) - 1.0) as f32,
        },
        max: Vec3 {
            x: f(f(origin.x as f64 + max.x as f64) + 1.0) as f32,
            y: f(f(origin.y as f64 + max.y as f64) + 1.0) as f32,
            z: f(f(origin.z as f64 + max.z as f64) + 1.0) as f32,
        },
    }
}

/// q2proto_proto_kex.c kex_pack_solid selects q2pro_v2; shared solid BSP
/// sentinel 31.
pub fn rerelease_network_solid(bounds: &Bounds, solid: i32, server_flags: i32) -> i32 {
    if solid == 3 {
        return 31;
    }
    if solid != 2
        || server_flags & 2 != 0
        || (bounds.min.x == bounds.max.x
            && bounds.min.y == bounds.max.y
            && bounds.min.z == bounds.max.z)
    {
        return 0;
    }
    let clamp = |value: f64, minimum: i64| -> i64 { (value as i64).max(minimum).min(255) };
    let packed = ((clamp(f(bounds.max.z as f64 + 32.0), 0) << 24)
        | (clamp(-(bounds.min.z as f64), 0) << 16)
        | (clamp(bounds.max.y as f64, 1) << 8)
        | clamp(bounds.max.x as f64, 1)) as u32;
    if packed == 31 {
        0
    } else {
        packed as i32
    }
}
