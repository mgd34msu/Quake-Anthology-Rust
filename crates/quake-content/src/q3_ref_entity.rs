// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 ref-entity kernels. Pure core of
//! `src/content/q3/presentation/ref-entity.ts`: RF flags, scene
//! coordinate admission, and beam radius.

pub const RF_MINLIGHT: i32 = 1;
pub const RF_THIRD_PERSON: i32 = 2;
pub const RF_FIRST_PERSON: i32 = 4;
pub const RF_DEPTHHACK: i32 = 8;
pub const RF_NOSHADOW: i32 = 64;
pub const RF_LIGHTING_ORIGIN: i32 = 128;
pub const RF_SHADOW_PLANE: i32 = 256;
pub const SCENE_COORDINATE_LIMIT: f64 = 1e9;
pub const BEAM_RADIUS: f64 = 4.0;
pub const DEFAULT_MODEL_PATH: &str = "*default";

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Scene coordinate admission: finite and within 1e9.
pub fn scene_coordinate(value: f64) -> bool {
    value.is_finite() && value.abs() <= SCENE_COORDINATE_LIMIT
}

/// Scene vector admission.
pub fn scene_vector(x: f64, y: f64, z: f64) -> bool {
    scene_coordinate(x) && scene_coordinate(y) && scene_coordinate(z)
}

/// Scalar admission (radius, rotation, shadow plane, back lerp, shader
/// time): finite only.
pub fn scene_scalar(value: f64) -> bool {
    value.is_finite()
}

/// Model default marker.
pub fn is_default_model(path: &str) -> bool {
    path == DEFAULT_MODEL_PATH
}

// --- Typed refEntity records ---
// `src/content/q3/presentation/ref-entity.ts`: the complete
// `refEntity_t` value (models, sprites, beams, rails, portals,
// polys) with factories that zero-fill like `Com_Memset`, plus the
// admission guard and value copies. Scene math stays in
// `quake_contracts::math`; models/skins stay opaque path/resource
// descriptors here (decoded payloads live with the caller).

use quake_contracts::math::{Axis, Vec2, Vec3, Vec4};

/// `SceneDefaultModel`/`SceneLoadedModel`/`SceneInlineModel` subset.
#[derive(Clone, Debug, PartialEq)]
pub enum SceneModel {
    Default,
    Loaded {
        path: String,
        resource: String,
    },
    Inline {
        path: String,
        index: i32,
        bounds: (Vec3, Vec3),
    },
}

impl SceneModel {
    pub fn is_default(&self) -> bool {
        matches!(self, SceneModel::Default)
    }
    pub fn path(&self) -> &str {
        match self {
            SceneModel::Default => DEFAULT_MODEL_PATH,
            SceneModel::Loaded { path, .. } => path,
            SceneModel::Inline { path, .. } => path,
        }
    }
}

/// `SceneDefaultModel` (`kind: "default"`, `path: "*default"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneDefaultModel;

impl SceneDefaultModel {
    pub fn path(&self) -> &'static str {
        DEFAULT_MODEL_PATH
    }
}

/// Frozen `DEFAULT_MODEL`: the default-model marker.
pub const DEFAULT_MODEL: SceneDefaultModel = SceneDefaultModel;

impl From<SceneDefaultModel> for SceneModel {
    fn from(_: SceneDefaultModel) -> Self {
        SceneModel::Default
    }
}

/// `SceneLoadedModel` (decoded model payload stays host-side).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneLoadedModel {
    pub path: String,
    pub resource: String,
}

impl SceneLoadedModel {
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn to_scene_model(&self) -> SceneModel {
        SceneModel::Loaded {
            path: self.path.clone(),
            resource: self.resource.clone(),
        }
    }
}

impl From<SceneLoadedModel> for SceneModel {
    fn from(model: SceneLoadedModel) -> Self {
        model.to_scene_model()
    }
}

/// `SceneInlineModel` (geometry/resource stay host-side).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneInlineModel {
    pub path: String,
    pub index: i32,
    pub bounds: (Vec3, Vec3),
}

impl SceneInlineModel {
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn to_scene_model(&self) -> SceneModel {
        SceneModel::Inline {
            path: self.path.clone(),
            index: self.index,
            bounds: self.bounds,
        }
    }
}

impl From<SceneInlineModel> for SceneModel {
    fn from(model: SceneInlineModel) -> Self {
        model.to_scene_model()
    }
}

/// `SceneShader` (name only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneShader {
    pub name: String,
}

/// `SceneSkin` (path + surface name/shader pairs).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneSkin {
    pub path: String,
    pub surfaces: Vec<(String, String)>,
}

/// Shared shaded fields (`ShadedEntity`).
#[derive(Clone, Debug, PartialEq)]
pub struct ShadedEntity {
    pub render_flags: i32,
    pub custom_shader: Option<SceneShader>,
    pub shader_rgba: Vec4,
    pub shader_tex_coord: Vec2,
    pub shader_time: f64,
}

impl Default for ShadedEntity {
    fn default() -> Self {
        Self {
            render_flags: 0,
            custom_shader: None,
            shader_rgba: Vec4 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 0.0,
            },
            shader_tex_coord: Vec2 { x: 0.0, y: 0.0 },
            shader_time: 0.0,
        }
    }
}

fn zero_vec() -> Vec3 {
    Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    }
}

fn zero_axis() -> Axis {
    Axis {
        forward: zero_vec(),
        left: zero_vec(),
        up: zero_vec(),
    }
}

/// `RefModelEntity`.
#[derive(Clone, Debug, PartialEq)]
pub struct RefModelEntity {
    pub shaded: ShadedEntity,
    pub model: SceneModel,
    pub origin: Vec3,
    pub old_origin: Vec3,
    pub axis: Axis,
    pub non_normalized_axes: bool,
    pub lighting_origin: Vec3,
    pub shadow_plane: f64,
    pub frame: i32,
    pub old_frame: i32,
    pub back_lerp: f64,
    pub skin_num: i32,
    pub custom_skin: Option<SceneSkin>,
}

impl RefModelEntity {
    pub fn axises(&self) -> [Vec3; 3] {
        [self.axis.forward, self.axis.left, self.axis.up]
    }
}

/// `RefSpriteEntity`.
#[derive(Clone, Debug, PartialEq)]
pub struct RefSpriteEntity {
    pub shaded: ShadedEntity,
    pub origin: Vec3,
    pub radius: f64,
    pub rotation: f64,
}

/// `RefBeamEntity` (fixed source radius four).
#[derive(Clone, Debug, PartialEq)]
pub struct RefBeamEntity {
    pub shaded: ShadedEntity,
    pub origin: Vec3,
    pub old_origin: Vec3,
    pub axis: Axis,
}

/// `RefRailCoreEntity`.
#[derive(Clone, Debug, PartialEq)]
pub struct RefRailCoreEntity {
    pub shaded: ShadedEntity,
    pub origin: Vec3,
    pub old_origin: Vec3,
    pub radius: f64,
}

/// `RefRailRingsEntity` (rail-rings leg; same zero-fill fields as rail core).
#[derive(Clone, Debug, PartialEq)]
pub struct RefRailRingsEntity {
    pub shaded: ShadedEntity,
    pub origin: Vec3,
    pub old_origin: Vec3,
    pub radius: f64,
}

/// `RefLightningEntity` (lightning leg; same zero-fill fields as rail core).
#[derive(Clone, Debug, PartialEq)]
pub struct RefLightningEntity {
    pub shaded: ShadedEntity,
    pub origin: Vec3,
    pub old_origin: Vec3,
    pub radius: f64,
}

/// `RefRailEntity` (`RefRailCoreEntity | RefRailRingsEntity |
/// RefLightningEntity`).
#[derive(Clone, Debug, PartialEq)]
pub enum RefRailEntity {
    Core(RefRailCoreEntity),
    Rings(RefRailRingsEntity),
    Lightning(RefLightningEntity),
}

/// `RefPolyVertex`.
#[derive(Clone, Debug, PartialEq)]
pub struct RefPolyVertex {
    pub position: Vec3,
    pub tex_coord: Vec2,
    pub color: Vec4,
}

/// `RefPoly`.
#[derive(Clone, Debug, PartialEq)]
pub struct RefPoly {
    pub shader: Option<SceneShader>,
    pub vertices: Vec<RefPolyVertex>,
}

/// `RefPortalEntity`.
#[derive(Clone, Debug, PartialEq)]
pub struct RefPortalEntity {
    pub render_flags: i32,
    pub origin: Vec3,
    pub old_origin: Vec3,
    pub axis: Axis,
    pub frame: i32,
    pub old_frame: i32,
    pub skin_num: i32,
}

/// `RefEntity` discriminated union (`RefModelEntity |
/// RefSpriteEntity | RefBeamEntity | RefRailEntity |
/// RefPortalEntity` in TS, with the admitted `RefPoly` leg).
#[derive(Clone, Debug, PartialEq)]
pub enum RefEntity {
    Model(RefModelEntity),
    Sprite(RefSpriteEntity),
    Beam(RefBeamEntity),
    RailCore(RefRailCoreEntity),
    RailRings(RefRailRingsEntity),
    Lightning(RefLightningEntity),
    Portal(RefPortalEntity),
    Poly(RefPoly),
}

/// `Q3AdmittedRefEntity` (the same records after admission).
pub type Q3AdmittedRefEntity = RefEntity;

/// `createModelEntity`.
pub fn create_model_entity(model: SceneModel) -> RefModelEntity {
    RefModelEntity {
        shaded: ShadedEntity::default(),
        model,
        origin: zero_vec(),
        old_origin: zero_vec(),
        axis: zero_axis(),
        non_normalized_axes: false,
        lighting_origin: zero_vec(),
        shadow_plane: 0.0,
        frame: 0,
        old_frame: 0,
        back_lerp: 0.0,
        skin_num: 0,
        custom_skin: None,
    }
}

pub fn create_default_model_entity() -> RefModelEntity {
    create_model_entity(SceneModel::Default)
}

/// `createSpriteEntity`.
pub fn create_sprite_entity() -> RefSpriteEntity {
    RefSpriteEntity {
        shaded: ShadedEntity::default(),
        origin: zero_vec(),
        radius: 0.0,
        rotation: 0.0,
    }
}

/// `createBeamEntity`.
pub fn create_beam_entity() -> RefBeamEntity {
    RefBeamEntity {
        shaded: ShadedEntity::default(),
        origin: zero_vec(),
        old_origin: zero_vec(),
        axis: zero_axis(),
    }
}

/// `createRailCoreEntity`.
pub fn create_rail_core_entity() -> RefRailCoreEntity {
    RefRailCoreEntity {
        shaded: ShadedEntity::default(),
        origin: zero_vec(),
        old_origin: zero_vec(),
        radius: 0.0,
    }
}

/// `createLightningEntity`.
pub fn create_lightning_entity() -> RefLightningEntity {
    RefLightningEntity {
        shaded: ShadedEntity::default(),
        origin: zero_vec(),
        old_origin: zero_vec(),
        radius: 0.0,
    }
}

/// `createPortalEntity`.
pub fn create_portal_entity() -> RefPortalEntity {
    RefPortalEntity {
        render_flags: 0,
        origin: zero_vec(),
        old_origin: zero_vec(),
        axis: zero_axis(),
        frame: 0,
        old_frame: 0,
        skin_num: 0,
    }
}

fn vec_ok(value: Vec3) -> bool {
    scene_vector(value.x as f64, value.y as f64, value.z as f64)
}

fn axis_ok(axis: &Axis) -> bool {
    vec_ok(axis.forward) && vec_ok(axis.left) && vec_ok(axis.up)
}

/// `refEntityIsAdmissible`.
pub fn ref_entity_is_admissible(entity: &RefEntity) -> bool {
    match entity {
        RefEntity::Model(record) => {
            vec_ok(record.origin)
                && vec_ok(record.old_origin)
                && axis_ok(&record.axis)
                && vec_ok(record.lighting_origin)
                && scene_scalar(record.shadow_plane)
                && scene_scalar(record.back_lerp)
                && scene_scalar(record.shaded.shader_time)
                && record.shaded.shader_tex_coord.x.is_finite()
                && record.shaded.shader_tex_coord.y.is_finite()
        }
        RefEntity::Sprite(record) => {
            vec_ok(record.origin) && scene_scalar(record.radius) && scene_scalar(record.rotation)
        }
        RefEntity::Beam(record) => {
            vec_ok(record.origin) && vec_ok(record.old_origin) && axis_ok(&record.axis)
        }
        RefEntity::RailCore(record) => {
            vec_ok(record.origin) && vec_ok(record.old_origin) && scene_scalar(record.radius)
        }
        RefEntity::RailRings(record) => {
            vec_ok(record.origin) && vec_ok(record.old_origin) && scene_scalar(record.radius)
        }
        RefEntity::Lightning(record) => {
            vec_ok(record.origin) && vec_ok(record.old_origin) && scene_scalar(record.radius)
        }
        RefEntity::Portal(record) => {
            vec_ok(record.origin) && vec_ok(record.old_origin) && axis_ok(&record.axis)
        }
        RefEntity::Poly(poly) => poly.vertices.iter().all(|vertex| {
            vec_ok(vertex.position)
                && vertex.tex_coord.x.is_finite()
                && vertex.tex_coord.y.is_finite()
        }),
    }
}

/// Rail-leg admission (`refEntityIsAdmissible` rail legs: origin and
/// old origin are scene vectors, radius is finite).
pub fn ref_rail_is_admissible(entity: &RefRailEntity) -> bool {
    match entity {
        RefRailEntity::Core(record) => {
            vec_ok(record.origin) && vec_ok(record.old_origin) && scene_scalar(record.radius)
        }
        RefRailEntity::Rings(record) => {
            vec_ok(record.origin) && vec_ok(record.old_origin) && scene_scalar(record.radius)
        }
        RefRailEntity::Lightning(record) => {
            vec_ok(record.origin) && vec_ok(record.old_origin) && scene_scalar(record.radius)
        }
    }
}

/// `refPolyIsAdmissible`.
pub fn ref_poly_is_admissible(poly: &RefPoly) -> bool {
    poly.vertices.iter().all(|vertex| {
        vec_ok(vertex.position) && vertex.tex_coord.x.is_finite() && vertex.tex_coord.y.is_finite()
    })
}

/// `copyRefEntity` (value copy; handle identity retained).
pub fn copy_ref_entity(entity: &RefEntity) -> RefEntity {
    entity.clone()
}

/// `copyRefPoly`.
pub fn copy_ref_poly(poly: &RefPoly) -> RefPoly {
    poly.clone()
}
