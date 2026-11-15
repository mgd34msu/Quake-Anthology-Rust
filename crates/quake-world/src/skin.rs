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

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec3;

    #[test]
    fn all_hits_sorted() {
        let mesh = SkinMesh {
            triangles: vec![
                Triangle {
                    a: vec3(0.0, 0.0, 10.0),
                    b: vec3(10.0, 0.0, 10.0),
                    c: vec3(0.0, 10.0, 10.0),
                },
                Triangle {
                    a: vec3(0.0, 0.0, 5.0),
                    b: vec3(10.0, 0.0, 5.0),
                    c: vec3(0.0, 10.0, 5.0),
                },
            ],
        };
        let hits = trace_mesh_all(&mesh, vec3(1.0, 1.0, 0.0), vec3(0.0, 0.0, 1.0));
        assert_eq!(hits.len(), 2);
        assert!(hits[0].fraction < hits[1].fraction);
        assert_eq!(hits[0].point.z, 5.0);
    }

    #[test]
    fn picks_nearest() {
        let mesh = SkinMesh {
            triangles: vec![
                Triangle {
                    a: vec3(0.0, 0.0, 5.0),
                    b: vec3(10.0, 0.0, 5.0),
                    c: vec3(0.0, 10.0, 5.0),
                },
                Triangle {
                    a: vec3(0.0, 0.0, 10.0),
                    b: vec3(10.0, 0.0, 10.0),
                    c: vec3(0.0, 10.0, 10.0),
                },
            ],
        };
        let hit = trace_mesh(&mesh, vec3(1.0, 1.0, 0.0), vec3(0.0, 0.0, 1.0)).unwrap();
        assert!((hit.point.z - 5.0).abs() < 0.001);
    }
}
