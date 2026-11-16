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

// --- Admission snapshot and model preparation ---
// `snapshotQ3SceneAdmission`/`prepareQ3Model` from
// `src/content/q3/presentation/scene.ts` over the typed
// `ref-entity` records in `crate::q3_ref_entity`.

use crate::q3_ref_entity::{copy_ref_entity, copy_ref_poly as copy_typed_poly, RefEntity, RefModelEntity};

/// Scene-admission origin (`"native"` | `"mixed"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneOrigin {
    Native,
    Mixed,
}

/// `Q3SceneAdmission`: an immutable copy of admitted entities/polygons.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SceneAdmission {
    pub origin: SceneOrigin,
    pub entities: Vec<RefEntity>,
    pub polygons: Vec<crate::q3_ref_entity::RefPoly>,
}

/// `snapshotQ3SceneAdmission`: freezes copies; the caller keeps the
/// live lists and the snapshot keeps value copies.
pub fn snapshot_q3_scene_admission(
    origin: SceneOrigin,
    entities: &[RefEntity],
    polygons: &[crate::q3_ref_entity::RefPoly],
) -> Q3SceneAdmission {
    Q3SceneAdmission {
        origin,
        entities: entities.iter().map(copy_ref_entity).collect(),
        polygons: polygons.iter().map(copy_typed_poly).collect(),
    }
}

/// Presented model fields (`PresentedModel` minus the scene graph).
#[derive(Clone, Debug, PartialEq)]
pub struct PresentedModel {
    pub entity_index: usize,
    pub model_path: String,
    pub origin: Vec3,
    pub old_origin: Vec3,
    pub frame: i32,
    pub old_frame: i32,
    pub back_lerp: f64,
    pub skin_num: i32,
    pub color: Vec4,
    pub render_flags: i32,
    pub shadow_plane: f64,
}

/// `prepareQ3Model`: converts the already-authored source pose; a
/// default model yields `None` (its special-entity path stays with
/// the recorder).
pub fn prepare_q3_model(
    entity: &RefModelEntity,
    entity_index: usize,
) -> Option<PresentedModel> {
    if entity.model.is_default() {
        return None;
    }
    Some(PresentedModel {
        entity_index,
        model_path: entity.model.path().to_string(),
        origin: entity.origin,
        old_origin: entity.old_origin,
        frame: entity.frame,
        old_frame: entity.old_frame,
        back_lerp: entity.back_lerp,
        skin_num: entity.skin_num,
        color: Vec4 {
            x: entity.shaded.shader_rgba.x / 255.0,
            y: entity.shaded.shader_rgba.y / 255.0,
            z: entity.shaded.shader_rgba.z / 255.0,
            w: entity.shaded.shader_rgba.w / 255.0,
        },
        render_flags: entity.shaded.render_flags,
        shadow_plane: entity.shadow_plane,
    })
}

// --- Live layer: Q3SceneRecorder ---
// Port of `Q3SceneRecorder` in `src/content/q3/presentation/scene.ts`:
// per-seat admission lists with reject-once warnings, fog attachment,
// and the captured scene snapshot.

/// `Q3SceneTarget` seam.
pub trait SceneTarget {
    fn fog_selections(&self) -> Vec<Q3FogSelection>;
    fn print(&mut self, text: &str);
}

/// Admitted ref-entity kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefKind {
    Model(String),
    Sprite,
    Beam,
    Portal,
    Other,
}

/// One dynamic light.
#[derive(Clone, Debug, PartialEq)]
pub struct DynamicLight {
    pub origin: [f64; 3],
    pub radius: f64,
    pub color: [f64; 3],
}

/// Captured scene content.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneContent {
    pub models: Vec<String>,
    pub special: Vec<RefKind>,
    pub entity_count: usize,
    pub polygon_count: usize,
    pub light_count: usize,
}

/// `Q3SceneRecorder` live state.
pub struct Q3SceneRecorder {
    entities: Vec<RefKind>,
    polygons: Vec<Q3AdmittedPoly>,
    lights: Vec<DynamicLight>,
    rejected: bool,
}

impl Q3SceneRecorder {
    pub fn new() -> Self {
        Self {
            entities: Vec::new(),
            polygons: Vec::new(),
            lights: Vec::new(),
            rejected: false,
        }
    }

    pub fn clear_scene(&mut self) {
        self.entities.clear();
        self.polygons.clear();
        self.lights.clear();
    }

    fn reject<T: SceneTarget>(&mut self, target: &mut T, what: &str, message: &str) {
        if self.rejected {
            return;
        }
        self.rejected = true;
        let _ = (what, message);
        target.print("^3WARNING: non-finite or out-of-range coordinates, dropped\n");
    }

    /// `addRefEntity` — admissible records are copied.
    pub fn add_ref_entity<T: SceneTarget>(&mut self, target: &mut T, kind: RefKind, admissible: bool) {
        if !admissible {
            self.reject(target, "RE_AddRefEntityToScene", "non-finite or out-of-range coordinates, dropped");
            return;
        }
        self.entities.push(kind);
    }

    /// `addPoly` — null shader warns, others are fog-admitted.
    pub fn add_poly<T: SceneTarget>(&mut self, target: &mut T, poly: RefPoly) {
        if poly.shader.is_none() {
            target.print("^3WARNING: RE_AddPolyToScene: NULL poly shader\n");
            return;
        }
        let fogs = target.fog_selections();
        match admit_q3_poly(&poly, &fogs) {
            Ok(admitted) => self.polygons.push(admitted),
            Err(_) => {
                self.reject(target, "RE_AddPolyToScene", "non-finite or out-of-range coordinates, dropped");
            }
        }
    }

    /// `addLight` — finite guard.
    pub fn add_light<T: SceneTarget>(&mut self, target: &mut T, light: DynamicLight) {
        let sum = light.origin.iter().sum::<f64>()
            + light.radius
            + light.color.iter().sum::<f64>();
        if !sum.is_finite() {
            self.reject(target, "RE_AddLightToScene", "non-finite or out-of-range coordinates, dropped");
            return;
        }
        self.lights.push(light);
    }

    pub fn entity_count(&self) -> usize {
        self.entities.len()
    }

    pub fn polygon_count(&self) -> usize {
        self.polygons.len()
    }

    pub fn light_count(&self) -> usize {
        self.lights.len()
    }

    /// `capture` — splits admitted records by kind.
    pub fn capture(&self) -> SceneContent {
        let mut models = Vec::new();
        let mut special = Vec::new();
        for entity in &self.entities {
            match entity {
                RefKind::Model(name) => models.push(name.clone()),
                RefKind::Beam | RefKind::Portal | RefKind::Other => special.push(entity.clone()),
                RefKind::Sprite => {}
            }
        }
        SceneContent {
            models,
            special,
            entity_count: self.entities.len(),
            polygon_count: self.polygons.len(),
            light_count: self.lights.len(),
        }
    }

    /// Procedural fog probe over registered selections.
    pub fn procedural_fog(&self, origin: Vec3, radius: f32, fogs: &[Q3FogSelection]) -> Option<Q3FogSelection> {
        q3_procedural_fog(origin, radius, fogs)
    }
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
