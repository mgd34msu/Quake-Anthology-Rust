// SPDX-License-Identifier: GPL-2.0-or-later
//! Skin collision (mesh vs point).
//! Port of skin collision in `src/formats/` model loaders.

use quake_contracts::math::Vec3;

use crate::triangle::{trace_triangle, Triangle, TriangleHit};

#[derive(Clone, Debug, PartialEq)]
pub struct SkinMesh {
    pub triangles: Vec<Triangle>,
}

/// Traces a ray against all triangles, returning every hit sorted
/// nearest-first (UVs carried per hit).
pub fn trace_mesh_all(mesh: &SkinMesh, origin: Vec3, direction: Vec3) -> Vec<TriangleHit> {
    let mut hits: Vec<TriangleHit> = mesh
        .triangles
        .iter()
        .filter_map(|triangle| trace_triangle(origin, direction, triangle))
        .collect();
    hits.sort_by(|a, b| {
        a.fraction
            .partial_cmp(&b.fraction)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hits
}

/// Traces a ray against all triangles, returning the nearest hit.
pub fn trace_mesh(mesh: &SkinMesh, origin: Vec3, direction: Vec3) -> Option<TriangleHit> {
    let mut best: Option<TriangleHit> = None;
    for triangle in &mesh.triangles {
        if let Some(hit) = trace_triangle(origin, direction, triangle) {
            match &best {
                None => best = Some(hit),
                Some(current) if hit.fraction < current.fraction => best = Some(hit),
                _ => {}
            }
        }
    }
    best
}
