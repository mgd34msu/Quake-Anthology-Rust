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
use quake_contracts::math::Axis;

/// Scene-admission origin (`"native"` | `"mixed"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneOrigin {
    Native,
    Mixed,
}

/// `SceneAdmissionIdentity` (`scene.ts` `SceneAdmissionIdentity`):
/// frozen identity token per admission; equality is token identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneAdmissionIdentity {
    pub token: u64,
    pub origin: SceneOrigin,
}

use std::sync::atomic::{AtomicU64, Ordering};
static ADMISSION_TOKEN: AtomicU64 = AtomicU64::new(1);

impl SceneAdmissionIdentity {
    pub fn new(origin: SceneOrigin) -> Self {
        Self {
            token: ADMISSION_TOKEN.fetch_add(1, Ordering::Relaxed),
            origin,
        }
    }

    pub fn equals(&self, other: &Self) -> bool {
        self.token == other.token
    }

    pub fn origin(&self) -> SceneOrigin {
        self.origin
    }
}

/// `Q3SceneAdmission`: an immutable copy of admitted entities/polygons.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SceneAdmission {
    pub id: SceneAdmissionIdentity,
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
        id: SceneAdmissionIdentity::new(origin),
        origin,
        entities: entities.iter().map(copy_ref_entity).collect(),
        polygons: polygons.iter().map(copy_typed_poly).collect(),
    }
}

/// Legacy snapshot helper without identity (keeps the call shape).
/// Prefer `snapshot_q3_scene_admission` which mints an identity.
pub fn snapshot_q3_scene_admission_with_origin(
    origin: SceneOrigin,
    entities: &[RefEntity],
    polygons: &[crate::q3_ref_entity::RefPoly],
) -> Q3SceneAdmission {
    snapshot_q3_scene_admission(origin, entities, polygons)
}

// --- Scene graph types for `PresentedModel` / admission content ---
// Minimal pure mirrors of `src/contracts/scene.ts` `SceneEntity` and
// `src/render/scene/models/transform.ts` helpers. Decoded model payloads
// stay host-side; this keeps the path-backed description the scene
// admission owns.

/// Model transform (`ModelTransform`).
#[derive(Clone, Debug, PartialEq)]
pub struct ModelTransform {
    pub origin: Vec3,
    pub axis: Axis,
    pub scale: Vec3,
}

impl Default for ModelTransform {
    fn default() -> Self {
        Self {
            origin: Vec3::default(),
            axis: Axis::default(),
            scale: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
        }
    }
}

/// Model pose (`ModelPose::Frame`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelPoseFrame {
    pub frame: i32,
    pub previous_frame: i32,
    pub back_lerp: f64,
}

/// `SceneEntity` pure mirror: resource/model identifiers plus transform,
/// pose, shading and attachment graph.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneEntity {
    pub actor: Option<u32>,
    pub resource: String,
    pub model_path: String,
    pub is_inline: bool,
    pub inline_index: i32,
    pub transform: ModelTransform,
    pub previous_origin: Vec3,
    pub pose: ModelPoseFrame,
    pub skin: i32,
    pub color: Vec4,
    pub shader_time: f64,
    pub render_flags: i32,
    pub lighting_origin: Vec3,
    pub shadow_plane: f64,
    pub attachments: Vec<(String, Box<SceneEntity>)>,
    pub opacity: f64,
}

impl SceneEntity {
    pub fn new(resource: String, model_path: String) -> Self {
        Self {
            actor: None,
            resource,
            model_path,
            is_inline: false,
            inline_index: 0,
            transform: ModelTransform::default(),
            previous_origin: Vec3::default(),
            pose: ModelPoseFrame { frame: 0, previous_frame: 0, back_lerp: 0.0 },
            skin: 0,
            color: Vec4 { x: 1.0, y: 1.0, z: 1.0, w: 1.0 },
            shader_time: 0.0,
            render_flags: 0,
            lighting_origin: Vec3::default(),
            shadow_plane: 0.0,
            attachments: Vec::new(),
            opacity: 1.0,
        }
    }
}

/// `ModelSourceOptions` (`PresentedModel.options`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSourceOptions {
    pub custom_shader: Option<String>,
    pub custom_skin: Option<String>,
    pub non_normalized_axes: bool,
}

/// `Q3GeometryAdmission`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3GeometryAdmission {
    RefEntity { index: usize },
    Polygon { index: usize },
}

/// `PresentedSpecialEntity`.
#[derive(Clone, Debug, PartialEq)]
pub struct PresentedSpecialEntity {
    pub entity_index: usize,
    /// Beam or default-model record; kept as the admitted value copy.
    pub source: RefEntity,
}

/// `PresentedPortal`.
#[derive(Clone, Debug, PartialEq)]
pub struct PresentedPortal {
    pub entity_index: usize,
    pub source: crate::q3_ref_entity::RefPortalEntity,
}

/// `PresentedGeometry` for non-model effects.
#[derive(Clone, Debug, PartialEq)]
pub struct PresentedGeometry {
    pub admission: Q3GeometryAdmission,
    pub shader: Option<String>,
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
    /// Full scene-graph entity (the `PresentedModel.entity` in TS).
    pub entity: SceneEntity,
    /// Source model options (`PresentedModel.options`).
    pub options: ModelSourceOptions,
    /// Source ref record retained for stage evaluation.
    pub source: RefModelEntity,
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
    let (resource, model_path, is_inline, inline_index) = match &entity.model {
        crate::q3_ref_entity::SceneModel::Default => ("*default".to_string(), "*default".to_string(), false, 0),
        crate::q3_ref_entity::SceneModel::Loaded { path, resource } => (resource.clone(), path.clone(), false, 0),
        crate::q3_ref_entity::SceneModel::Inline { path, index, .. } => (path.clone(), path.clone(), true, *index),
    };
    let color = Vec4 {
        x: entity.shaded.shader_rgba.x / 255.0,
        y: entity.shaded.shader_rgba.y / 255.0,
        z: entity.shaded.shader_rgba.z / 255.0,
        w: entity.shaded.shader_rgba.w / 255.0,
    };
    let scene_entity = SceneEntity {
        actor: None,
        resource: resource.clone(),
        model_path: model_path.clone(),
        is_inline,
        inline_index,
        transform: ModelTransform {
            origin: entity.origin,
            axis: entity.axis.clone(),
            scale: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
        },
        previous_origin: entity.old_origin,
        pose: ModelPoseFrame {
            frame: entity.frame,
            previous_frame: entity.old_frame,
            back_lerp: entity.back_lerp,
        },
        skin: entity.skin_num,
        color,
        shader_time: entity.shaded.shader_time,
        render_flags: entity.shaded.render_flags,
        lighting_origin: entity.lighting_origin,
        shadow_plane: entity.shadow_plane,
        attachments: Vec::new(),
        opacity: 1.0,
    };
    let options = ModelSourceOptions {
        custom_shader: entity.shaded.custom_shader.as_ref().map(|s| s.name.clone()),
        custom_skin: entity.custom_skin.as_ref().map(|s| s.path.clone()),
        non_normalized_axes: entity.non_normalized_axes,
    };
    Some(PresentedModel {
        entity_index,
        model_path,
        origin: entity.origin,
        old_origin: entity.old_origin,
        frame: entity.frame,
        old_frame: entity.old_frame,
        back_lerp: entity.back_lerp,
        skin_num: entity.skin_num,
        color,
        render_flags: entity.shaded.render_flags,
        shadow_plane: entity.shadow_plane,
        entity: scene_entity,
        options,
        source: entity.clone(),
    })
}

/// `prepareQ3Model` with actor (the `actor` argument in TS).
pub fn prepare_q3_model_with_actor(
    entity: &RefModelEntity,
    actor: Option<u32>,
    entity_index: usize,
) -> Option<PresentedModel> {
    let mut presented = prepare_q3_model(entity, entity_index)?;
    presented.entity.actor = actor;
    Some(presented)
}

// --- Canonical scene light (`SceneLight` + `DynamicLight`) ---
/// Canonical scene light (`SceneLight` in `contracts/scene.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneLight {
    pub origin: Vec3,
    pub color: Vec3,
    pub radius: f32,
    pub additive: bool,
}

/// `Q3SceneContent` (`scene.ts`): admission + presented models/effects/
/// portals/specials + lights.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SceneContent {
    pub admission: Q3SceneAdmission,
    pub models: Vec<PresentedModel>,
    pub effects: Vec<PresentedGeometry>,
    pub portals: Vec<PresentedPortal>,
    pub special_entities: Vec<PresentedSpecialEntity>,
    pub lights: Vec<SceneLight>,
}

/// Viewport rect (`contracts/render.ts` `Rect`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Minimal `Refdef` for `renderScene` (`refdef.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct RenderRefDef {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub fov_x: f64,
    pub fov_y: f64,
    pub view_origin: Vec3,
    pub view_axis: Axis,
    pub time: i32,
    pub render_flags: i32,
}

impl Default for RenderRefDef {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            fov_x: 0.0,
            fov_y: 0.0,
            view_origin: Vec3::default(),
            view_axis: Axis::default(),
            time: 0,
            render_flags: 0,
        }
    }
}

/// Minimal `SceneCamera` published by `renderScene`.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneCamera {
    pub viewport: ViewRect,
    pub origin: Vec3,
    pub axis: Axis,
    pub projection: [f64; 16],
    pub clip: Option<String>,
}

/// `Q3PresentedScene` (`scene.ts`): admitted content plus seat/camera/source.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PresentedScene {
    pub content: Q3SceneContent,
    pub seat: u32,
    pub viewport: ViewRect,
    pub camera: SceneCamera,
    pub source: RenderRefDef,
}

/// `Q3SceneTarget` seam (full `scene.ts` interface as a trait).
pub trait Q3SceneTarget {
    fn seat(&self) -> u32;
    fn viewport(&self) -> ViewRect;
    fn far_clip(&self) -> f64;
    fn near_clip(&self) -> f64;
    fn fog_selections(&self) -> Vec<Q3FogSelection>;
    fn print(&mut self, text: &str);
    fn actor(&self, entity: &RefModelEntity) -> Option<u32>;
    fn publish(&mut self, scene: Q3PresentedScene);
}

/// `Q3SceneTarget` seam (minimal, retained).
pub trait SceneTarget {
    fn fog_selections(&self) -> Vec<Q3FogSelection>;
    fn print(&mut self, text: &str);
}

// --- Live layer: Q3SceneRecorder ---
// Port of `Q3SceneRecorder` in `src/content/q3/presentation/scene.ts`:
// per-seat admission lists with reject-once warnings, fog attachment,
// and the captured scene snapshot.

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
    // Full typed admission state (for `capture_full`/`render_scene`).
    typed_entities: Vec<RefEntity>,
    typed_polygons: Vec<crate::q3_ref_entity::RefPoly>,
    scene_lights: Vec<SceneLight>,
}

impl Q3SceneRecorder {
    pub fn new() -> Self {
        Self {
            entities: Vec::new(),
            polygons: Vec::new(),
            lights: Vec::new(),
            rejected: false,
            typed_entities: Vec::new(),
            typed_polygons: Vec::new(),
            scene_lights: Vec::new(),
        }
    }

    pub fn clear_scene(&mut self) {
        self.entities.clear();
        self.polygons.clear();
        self.lights.clear();
        self.typed_entities.clear();
        self.typed_polygons.clear();
        self.scene_lights.clear();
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

    // --- Full `scene.ts` admission (typed entities/polygons) ---

    /// `addRefEntity` over typed `RefEntity` (value copy + admissibility).
    pub fn add_typed_entity<T: Q3SceneTarget>(&mut self, target: &mut T, entity: RefEntity) {
        if !crate::q3_ref_entity::ref_entity_is_admissible(&entity) {
            if !self.rejected {
                self.rejected = true;
                target.print("^3WARNING: RE_AddRefEntityToScene: non-finite or out-of-range coordinates, dropped\n");
            }
            return;
        }
        self.typed_entities.push(copy_ref_entity(&entity));
        // Keep the legacy count in sync for the minimal `capture`.
        match &entity {
            RefEntity::Model(record) if record.model.is_default() => self.entities.push(RefKind::Model(record.model.path().to_string())),
            RefEntity::Model(record) => self.entities.push(RefKind::Model(record.model.path().to_string())),
            RefEntity::Beam(_) => self.entities.push(RefKind::Beam),
            RefEntity::Portal(_) => self.entities.push(RefKind::Portal),
            _ => self.entities.push(RefKind::Other),
        }
    }

    /// `addPoly` over typed `RefPoly` (shader null + admissibility + fog).
    pub fn add_typed_poly<T: Q3SceneTarget>(&mut self, target: &mut T, poly: crate::q3_ref_entity::RefPoly) {
        if poly.shader.is_none() {
            target.print("^3WARNING: RE_AddPolyToScene: NULL poly shader\n");
            return;
        }
        if !crate::q3_ref_entity::ref_poly_is_admissible(&poly) {
            if !self.rejected {
                self.rejected = true;
                target.print("^3WARNING: RE_AddPolyToScene: non-finite or out-of-range coordinates, dropped\n");
            }
            return;
        }
        // Fog selection is host-owned; admission keeps the value copy.
        // `admitQ3Poly` on the untyped mirror would attach fog, but the
        // typed record keeps the shader itself for the renderer.
        let _ = target.fog_selections();
        self.typed_polygons.push(copy_typed_poly(&poly));
    }

    /// `addLight` over canonical `SceneLight` (finite guard).
    pub fn add_scene_light<T: Q3SceneTarget>(&mut self, target: &mut T, light: SceneLight) {
        let finite = light.origin.x.is_finite()
            && light.origin.y.is_finite()
            && light.origin.z.is_finite()
            && light.color.x.is_finite()
            && light.color.y.is_finite()
            && light.color.z.is_finite()
            && light.radius.is_finite();
        if !finite {
            if !self.rejected {
                self.rejected = true;
                target.print("^3WARNING: RE_AddLightToScene: non-finite or out-of-range coordinates, dropped\n");
            }
            return;
        }
        self.scene_lights.push(light);
    }

    /// `capture()` over the typed admission: splits into
    /// models/effects/portals/specialEntities/lights.
    pub fn capture_full(&self) -> Q3SceneContent {
        let admission = snapshot_q3_scene_admission(SceneOrigin::Native, &self.typed_entities, &self.typed_polygons);
        let mut models = Vec::new();
        let mut effects = Vec::new();
        let mut portals = Vec::new();
        let mut special_entities = Vec::new();
        for (entity_index, entity) in admission.entities.iter().enumerate() {
            match entity {
                RefEntity::Model(record) => {
                    if record.model.is_default() {
                        special_entities.push(PresentedSpecialEntity { entity_index, source: entity.clone() });
                        continue;
                    }
                    if let Some(prepared) = prepare_q3_model(record, entity_index) {
                        models.push(prepared);
                    }
                }
                RefEntity::Beam(_) => {
                    special_entities.push(PresentedSpecialEntity { entity_index, source: entity.clone() });
                }
                RefEntity::Portal(portal) => {
                    portals.push(PresentedPortal { entity_index, source: portal.clone() });
                }
                RefEntity::Poly(_) => {}
                _ => {
                    effects.push(PresentedGeometry {
                        admission: Q3GeometryAdmission::RefEntity { index: entity_index },
                        shader: None,
                    });
                }
            }
        }
        for (index, poly) in admission.polygons.iter().enumerate() {
            effects.push(PresentedGeometry {
                admission: Q3GeometryAdmission::Polygon { index },
                shader: poly.shader.as_ref().map(|s| s.name.clone()),
            });
        }
        Q3SceneContent {
            admission,
            models,
            effects,
            portals,
            special_entities,
            lights: self.scene_lights.clone(),
        }
    }

    /// `renderScene(input)`: freezes the refdef copy and publishes the
    /// presented scene with camera/viewport/seat.
    pub fn render_scene<T: Q3SceneTarget>(&self, target: &mut T, source: RenderRefDef) {
        let content = self.capture_full();
        let viewport = ViewRect {
            x: target.viewport().x + source.x,
            y: target.viewport().y + source.y,
            width: source.width,
            height: source.height,
        };
        let projection = perspective_projection(source.fov_x, source.fov_y, target.far_clip(), target.near_clip());
        let camera = SceneCamera {
            viewport,
            origin: source.view_origin,
            axis: source.view_axis.clone(),
            projection,
            clip: None,
        };
        target.publish(Q3PresentedScene {
            content,
            seat: target.seat(),
            viewport,
            camera,
            source,
        });
    }
}

/// `perspectiveProjection` (`render/scene/view.ts`) mirror for refdef->camera.
fn perspective_projection(fov_x: f64, fov_y: f64, far_clip: f64, near_clip: f64) -> [f64; 16] {
    let fx = if fov_x == 0.0 { 90.0_f64.to_radians() } else { fov_x.to_radians() };
    let fy = if fov_y == 0.0 { 90.0_f64.to_radians() } else { fov_y.to_radians() };
    let tan_x = (fx * 0.5).tan();
    let tan_y = (fy * 0.5).tan();
    let mut m = [0.0; 16];
    if tan_x != 0.0 {
        m[0] = 1.0 / tan_x;
    }
    if tan_y != 0.0 {
        m[5] = 1.0 / tan_y;
    }
    if far_clip != 0.0 && near_clip != 0.0 {
        m[10] = far_clip / (near_clip - far_clip);
        m[11] = -1.0;
        m[14] = (far_clip * near_clip) / (near_clip - far_clip);
    } else {
        m[10] = -1.0;
        m[11] = -1.0;
    }
    m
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
