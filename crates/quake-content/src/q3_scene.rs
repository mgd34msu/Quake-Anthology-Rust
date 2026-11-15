// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 cgame scene admission.
//! Port of `src/content/q3/presentation/scene.ts` (`admitQ3Poly`,
//! `q3ProceduralFog`, `copyRefPoly`) and `src/materials/fog.ts`
//! (`FogVolume`).

use quake_contracts::math::{Bounds, Plane, Vec2, Vec3, Vec4};

/// `FogVolume` from `src/materials/fog.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct FogVolume {
    pub bounds: Bounds,
    pub surface: Option<Plane>,
    pub color: Vec4,
    pub tc_scale: f32,
}

/// `RefPolyVertex` from `src/content/q3/presentation/ref-entity.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RefPolyVertex {
    pub position: Vec3,
    pub tex_coord: Vec2,
    pub color: Vec4,
}

/// `RefPoly`. The shader is opaque here and kept as a name.
#[derive(Clone, Debug, PartialEq)]
pub struct RefPoly {
    pub shader: Option<String>,
    pub vertices: Vec<RefPolyVertex>,
}

/// `Q3FogSelection`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3FogSelection {
    pub index: i32,
    pub volume: FogVolume,
}

/// `Q3AdmittedPoly`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3AdmittedPoly {
    pub poly: RefPoly,
    pub fog: Option<Q3FogSelection>,
}

/// `copyRefPoly` from `src/content/q3/presentation/ref-entity.ts`.
pub fn copy_ref_poly(poly: &RefPoly) -> RefPoly {
    poly.clone()
}

/// `admitQ3Poly` from `src/content/q3/presentation/scene.ts`.
/// Finds the first fog volume overlapping the polygon's vertex bounds.
#[allow(clippy::too_many_lines)]
pub fn admit_q3_poly(poly: &RefPoly, fogs: &[Q3FogSelection]) -> Result<Q3AdmittedPoly, String> {
    let copied = copy_ref_poly(poly);
    let first = match copied.vertices.first() {
        Some(v) => v,
        None => {
            if fogs.is_empty() {
                return Ok(Q3AdmittedPoly { poly: copied, fog: None });
            }
            return Err("Source polygon fog requires its first admitted vertex".to_string());
        }
    };
    if fogs.is_empty() {
        return Ok(Q3AdmittedPoly { poly: copied, fog: None });
    }
    let mut min = first.position;
    let mut max = first.position;
    for vertex in &copied.vertices {
        let p = vertex.position;
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        min.z = min.z.min(p.z);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
        max.z = max.z.max(p.z);
    }
    let fog = fogs
        .iter()
        .find(|selection| {
            let bounds = &selection.volume.bounds;
            max.x >= bounds.min.x
                && max.y >= bounds.min.y
                && max.z >= bounds.min.z
                && min.x <= bounds.max.x
                && min.y <= bounds.max.y
                && min.z <= bounds.max.z
        })
        .cloned();
    Ok(Q3AdmittedPoly { poly: copied, fog })
}

/// `q3ProceduralFog` from `src/content/q3/presentation/scene.ts`.
pub fn q3_procedural_fog(origin: Vec3, radius: f32, fogs: &[Q3FogSelection]) -> Option<Q3FogSelection> {
    fogs
        .iter()
        .find(|selection| {
            let bounds = &selection.volume.bounds;
            origin.x - radius < bounds.max.x
                && origin.x + radius > bounds.min.x
                && origin.y - radius < bounds.max.y
                && origin.y + radius > bounds.min.y
                && origin.z - radius < bounds.max.z
                && origin.z + radius > bounds.min.z
        })
        .cloned()
}

#[cfg(test)]
mod q3_scene_tests {
    use super::*;

    fn selection(index: i32, min: [f32; 3], max: [f32; 3]) -> Q3FogSelection {
        Q3FogSelection {
            index,
            volume: FogVolume {
                bounds: Bounds {
                    min: Vec3 { x: min[0], y: min[1], z: min[2] },
                    max: Vec3 { x: max[0], y: max[1], z: max[2] },
                },
                surface: None,
                color: Vec4 { x: 1.0, y: 1.0, z: 1.0, w: 1.0 },
                tc_scale: 1.0,
            },
        }
    }

    fn poly(points: &[[f32; 3]]) -> RefPoly {
        RefPoly {
            shader: None,
            vertices: points
                .iter()
                .map(|p| RefPolyVertex {
                    position: Vec3 { x: p[0], y: p[1], z: p[2] },
                    tex_coord: Vec2 { x: 0.0, y: 0.0 },
                    color: Vec4 { x: 1.0, y: 1.0, z: 1.0, w: 1.0 },
                })
                .collect(),
        }
    }

    #[test]
    fn admit_selects_overlapping_fog() {
        let fogs = vec![selection(1, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0])];
        let admitted = admit_q3_poly(&poly(&[[0.5, 0.5, 0.5], [0.6, 0.6, 0.6]]), &fogs).unwrap();
        assert_eq!(admitted.fog.map(|f| f.index), Some(1));
    }

    #[test]
    fn admit_without_fogs_is_none() {
        let admitted = admit_q3_poly(&poly(&[[5.0, 5.0, 5.0]]), &[]).unwrap();
        assert!(admitted.fog.is_none());
    }

    #[test]
    fn admit_empty_vertices_with_fogs_errors() {
        let fogs = vec![selection(1, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0])];
        let empty = RefPoly { shader: None, vertices: Vec::new() };
        assert!(admit_q3_poly(&empty, &fogs).is_err());
    }

    #[test]
    fn procedural_fog_sphere_overlap() {
        let fogs = vec![selection(2, [0.0, 0.0, 0.0], [10.0, 10.0, 10.0])];
        let hit = q3_procedural_fog(Vec3 { x: 20.0, y: 5.0, z: 5.0 }, 11.0, &fogs);
        assert_eq!(hit.map(|f| f.index), Some(2));
        let miss = q3_procedural_fog(Vec3 { x: 30.0, y: 5.0, z: 5.0 }, 5.0, &fogs);
        assert!(miss.is_none());
    }
}
