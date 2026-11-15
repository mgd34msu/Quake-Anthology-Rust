// SPDX-License-Identifier: GPL-2.0-or-later
//! Stencil shadow volume silhouettes (port of
//! `src/render/scene/models/stencil-shadow.ts`, from Quake III tr_shadows.c
//! `RB_ShadowTessEnd` / `R_RenderShadowEdges`). All math is f32 with
//! per-operation rounding, matching the TS `Math.fround` pipeline.

use quake_contracts::math::Vec3;
use quake_core::math::vec3;

/// `STENCIL_SHADOW_MAX_VERTEXES` in `render/scene/models/stencil-shadow.ts`:
/// id skips the surface when the tessellation is larger.
pub const STENCIL_SHADOW_MAX_VERTEXES: usize = 500;

const MAX_EDGE_DEFS: usize = 32;
const SHADOW_EXTRUSION: f32 = 512.0;

/// `StencilShadowVolume` in `render/scene/models/stencil-shadow.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct StencilShadowVolume {
    /// The surface vertices followed by the same vertices pushed 512 units
    /// away from the light.
    pub positions: Vec<Vec3>,
    /// Two triangles per silhouette edge, in the winding of id's triangle
    /// strip (v, s, v2, s2).
    pub indices: Vec<usize>,
}

/// `stencilShadowVolume` in `render/scene/models/stencil-shadow.ts`.
/// `lightDir` points toward the light in the surface's own space. Returns
/// None where id draws nothing.
pub fn stencil_shadow_volume(
    positions: &[Vec3],
    indices: &[usize],
    light_dir: Vec3,
) -> Option<StencilShadowVolume> {
    let count = positions.len();
    if count >= STENCIL_SHADOW_MAX_VERTEXES || !indices.len().is_multiple_of(3) {
        return None;
    }
    // Storage sized once, like id's static edgeDefs/numEdgeDefs/facing tables.
    let mut edge_counts = vec![0usize; count];
    let mut edge_targets = vec![0usize; count * MAX_EDGE_DEFS];
    let mut edge_facing = vec![0u8; count * MAX_EDGE_DEFS];
    let triangles = indices.len() / 3;
    for triangle in 0..triangles {
        let i1 = indices[triangle * 3];
        let i2 = indices[triangle * 3 + 1];
        let i3 = indices[triangle * 3 + 2];
        let (v1, v2, v3) = (positions.get(i1)?, positions.get(i2)?, positions.get(i3)?);
        let d1x = v2.x - v1.x;
        let d1y = v2.y - v1.y;
        let d1z = v2.z - v1.z;
        let d2x = v3.x - v1.x;
        let d2y = v3.y - v1.y;
        let d2z = v3.z - v1.z;
        let nx = d1y * d2z - d1z * d2y;
        let ny = d1z * d2x - d1x * d2z;
        let nz = d1x * d2y - d1y * d2x;
        let facing = if nx * light_dir.x + ny * light_dir.y + nz * light_dir.z > 0.0 {
            1u8
        } else {
            0u8
        };
        let add_edge = |from: usize,
                        to: usize,
                        facing: u8,
                        edge_counts: &mut [usize],
                        edge_targets: &mut [usize],
                        edge_facing: &mut [u8]| {
            let used = edge_counts[from];
            if used == MAX_EDGE_DEFS {
                return;
            }
            edge_targets[from * MAX_EDGE_DEFS + used] = to;
            edge_facing[from * MAX_EDGE_DEFS + used] = facing;
            edge_counts[from] = used + 1;
        };
        add_edge(
            i1,
            i2,
            facing,
            &mut edge_counts,
            &mut edge_targets,
            &mut edge_facing,
        );
        add_edge(
            i2,
            i3,
            facing,
            &mut edge_counts,
            &mut edge_targets,
            &mut edge_facing,
        );
        add_edge(
            i3,
            i1,
            facing,
            &mut edge_counts,
            &mut edge_targets,
            &mut edge_facing,
        );
    }
    let mut volume = positions.to_vec();
    for position in positions {
        volume.push(vec3(
            position.x + (-SHADOW_EXTRUSION * light_dir.x),
            position.y + (-SHADOW_EXTRUSION * light_dir.y),
            position.z + (-SHADOW_EXTRUSION * light_dir.z),
        ));
    }
    let mut result = Vec::new();
    for vertex in 0..count {
        for edge in 0..edge_counts[vertex] {
            if edge_facing[vertex * MAX_EDGE_DEFS + edge] == 0 {
                continue;
            }
            let other = edge_targets[vertex * MAX_EDGE_DEFS + edge];
            let mut front_hits = 0;
            for candidate in 0..edge_counts[other] {
                if edge_targets[other * MAX_EDGE_DEFS + candidate] == vertex
                    && edge_facing[other * MAX_EDGE_DEFS + candidate] == 1
                {
                    front_hits += 1;
                }
            }
            // A front-facing edge that no other front-facing triangle shares
            // is on the silhouette.
            if front_hits == 0 {
                result.extend([
                    vertex,
                    count + vertex,
                    other,
                    other,
                    count + vertex,
                    count + other,
                ]);
            }
        }
    }
    Some(StencilShadowVolume {
        positions: volume,
        indices: result,
    })
}

/// `sceneFlagsCastShadow` in `render/scene/shadow-geometry.ts`: brush
/// presentation uses the same flag rules without constructing an alias
/// entity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShadowFlags {
    Q2 { bits: i32 },
    Q3 { bits: i32 },
    Other,
}

pub fn scene_flags_cast_shadow(flags: &ShadowFlags, alpha: f64, view_model: bool) -> bool {
    if view_model {
        return false;
    }
    match flags {
        ShadowFlags::Q2 { bits } => bits & (4 | 16 | 32 | 128 | 8192 | 0x0020_0000) == 0,
        ShadowFlags::Q3 { bits } => {
            if bits & (4 | 8 | 64) != 0 {
                return false;
            }
            alpha >= 1.0
        }
        ShadowFlags::Other => alpha >= 1.0,
    }
}

#[cfg(test)]
mod tests;
