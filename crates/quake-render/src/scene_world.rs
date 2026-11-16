// SPDX-License-Identifier: GPL-2.0-or-later
//! World scene emission (`render/scene/world.ts`, port subset).
//! Copyright (C) 1996-2005 Id Software, Inc. GPL-2.0-or-later.
//!
//! `WorldScene` worldspawn/brush emission into draw batches over
//! prepared surfaces, using the existing scene seams:
//! `submissions::{sequence, compiled, source}` groups,
//! `finish_scene_operations`/`merge_draw_operations`,
//! `q1_fog::fog_scene_operations`, `view::{camera_frustum,
//! bounds_in_frustum, create_view_projector, view_projection_matrix,
//! portal_clip_plane}`, and the `world` culling/admission/mask
//! predicates.
//!
//! Surfaces are prepared inputs (bounds/plane/geometry/material), the
//! `WorldScene::load` half of TS (async texture/shader loading from
//! `DecodedWorld` through `SceneTextureLoader`/`SceneShaderRegistry`).
//! Q1 sky surfaces emit solid/overlay batches via `Q1SkyLayers`; Q2
//! sky images (`q2_sky_sides`) and Q3 compiled-sky box/cloud geometry
//! (`SkyBuilder` + outer images) run through `sky_operations`.
//! Legacy per-face lightmap relight rebuilds with dynamic lights and
//! per-frame lightstyles; rebuilt pixels are queued in
//! `take_lightmap_uploads` for the image-owning caller because this
//! scene holds no image registry. Q2 fragment lighting, portal
//! `prepare_views`, and shadow `shadow_model`/`prepare_shadows` run
//! over the existing `portal`/`shadows` kernels. `SceneAdmission`
//! executes the TS `WorldSurfaceAdmission` (cached traversal + world
//! operations, cross-pass surface dedupe), and the free
//! `prepare_entities_operations`/`prepare_scene_entity_groups` legs
//! execute `SceneModelRenderer.prepare`/`prepareSceneEntityGroups`
//! over the `models_prepare`/`models_renderer` seams.

use crate::geometry::geometry_bounds;
use crate::materials::compile::CompiledMaterial;
use crate::materials::deform::{DeformView, RendererNoise};
use crate::materials::evaluate::{prepare_material_batches, MaterialDrawContext};
use crate::materials::geometry::MaterialGeometry;
use crate::materials::legacy::{
    prepare_legacy_material_batches, q1_sky_tex_coords, LegacyBatchTexturing, LegacyDrawBatch,
    LegacyMaterial, LegacyMaterialDrawContext, LegacyMultitextureVertex, LegacyRenderVertex,
    Q1SurfaceKind, SurfaceLighting,
};
use crate::materials::lighting::{
    build_q1_lightmap, build_q2_lightmap, direct_lightmap_pixels, dynamic_light_reaches_face,
    LightmapFace, Q2LightStyle, SurfaceDynamicLight,
};
use crate::materials::sky::SkyBuilder;
use crate::materials::lighting::BuiltLightmapEncoding;
use crate::materials::material_iterator::MaterialIteratorKind;
use crate::materials::q3_lighting::DynamicLight;
use crate::materials::material_name_key;
use crate::portal::{portal_camera, portal_surface_offscreen, PortalEntity, PortalVertex};
use crate::q1_fog::{fog_scene_operations, Q1SceneFog};
use crate::q2_sky::{q2_sky_sides, Q2SkyView};
use crate::resources::ImageLevel;
use crate::shadow_geometry::{shadow_finish_quad, shadow_material_geometry, sky_face_name};
use crate::shadows::{
    shadow_caster, PreparedShadows, Q2ShadowScene, SceneLight, SceneLightProfile,
    ShadowAtlasOptions, ShadowCaster, ShadowMesh, ShadowWorldInput, StaticShadowWorld,
    Q2SceneShadow,
};
use crate::shader_registry::SceneShaderBinding;
use crate::submissions::{
    compiled_draw_group, finish_scene_operations, merge_draw_operations, source_draw_group,
    sequence_draw_group, BatchFog, BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing,
    BlendFactor, DrawBatch, MultitextureVertex, RegisteredSceneMaterial, RendererImage,
    RenderOperation, RenderVertex, SceneCamera as SubmissionsCamera, SceneGroupOrder,
    SceneOperation, SceneQ2Fog, SourceEntityOrder, SourceSurfaceOrder, SourceViewOrder,
    SequencePhase, TextureBinding, TextureBundle,
};
use crate::view::{
    bounds_in_frustum, camera_frustum, create_view_projector, far_clip, local_point, model_scale,
    portal_clip_plane, view_projection_matrix, world_point, world_vector, ClipKind, SceneCamera,
    ViewModelTransform, ViewProjector,
};
use quake_contracts::scene::{
    DecodedWorld, Q1WorldGeometryFull, Q2WorldGeometryFull, Q3WorldGeometryFull,
};
use crate::visibility::{
    visible_world, visibility_world_from_decoded, VisibilityOptions, VisibilityWorld, VisibleWorld,
};
use crate::vmath::{Vec2f64, Vec3f64, Vec4f64};
use crate::world::{
    admit_surface, create_world_surface_admission, frontend_light_mask, is_translucent_operation,
    legacy_surface_order_rank, local_box_culled, model_face_range, patch_sphere_culled, planar_culled,
    source_surface_order_fields, worldspawn_range, ModelFaceRange,
    SurfaceLightKind, WorldSurfaceAdmission,
};
use quake_contracts::math::{Axis, Bounds, Mat4, Plane, Vec2, Vec3, Vec4};
use quake_core::math::{dot3, normalize3};
use quake_contracts::scene::Q3BspSurfaceKind;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// One prepared world surface (`WorldSurface` in `render/scene/world.ts`,
/// prepared-input form). `shader_name` is the authored name (remap key).
#[derive(Clone, Debug, PartialEq)]
pub struct WorldSurface {
    pub index: usize,
    pub shader_name: String,
    pub bounds: Bounds,
    pub plane: Option<Plane>,
    pub geometry: MaterialGeometry,
    pub kind: WorldSurfaceKind,
}

/// Q1 sky solid/overlay layer pair (`WorldSurface.q1Sky` in
/// `render/scene/world.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1SkyLayers {
    pub solid: RendererImage,
    pub overlay: RendererImage,
}

/// Legacy per-face lightmap data (`WorldSurface.lightmap` in
/// `render/scene/world.ts`): the `LightmapFace` sample source plus the
/// lightmap/direct image handles the relight rebuilds upload into.
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyLightmapDef {
    pub face: LightmapFace,
    pub image: RendererImage,
    pub direct: RendererImage,
    pub encoding: BuiltLightmapEncoding,
}

/// Prepared surface material (`WorldSurface` kind variant).
#[derive(Clone, Debug, PartialEq)]
pub enum WorldSurfaceKind {
    /// Legacy Q1/Q2 brush surface with its `LegacyMaterial`.
    Legacy {
        material: LegacyMaterial,
        shader: Option<RegisteredSceneMaterial>,
        fullbright: Option<RendererImage>,
        q1_sky: Option<Q1SkyLayers>,
        lightmap: Option<LegacyLightmapDef>,
    },
    /// Q3 shader surface with its compiled material.
    Q3 {
        compiled: CompiledMaterial,
        shader: Option<RegisteredSceneMaterial>,
        fog_index: i32,
        kind: Q3BspSurfaceKind,
        flare: bool,
        skip: bool,
    },
}

impl WorldSurface {
    /// Legacy Q1/Q2 brush surface; bounds from geometry.
    pub fn legacy(
        index: usize,
        shader_name: impl Into<String>,
        plane: Option<Plane>,
        geometry: MaterialGeometry,
        material: LegacyMaterial,
        shader: Option<RegisteredSceneMaterial>,
        fullbright: Option<RendererImage>,
    ) -> WorldSurface {
        let bounds = surface_bounds(&geometry);
        WorldSurface {
            index,
            shader_name: shader_name.into(),
            bounds,
            plane,
            geometry,
            kind: WorldSurfaceKind::Legacy {
                material,
                shader,
                fullbright,
                q1_sky: None,
                lightmap: None,
            },
        }
    }

    /// Attach legacy per-face lightmap data (`WorldSurface.lightmap` in
    /// `render/scene/world.ts`); surfaces without lightmaps skip the
    /// relight rebuild in `legacy_operations`.
    pub fn with_lightmap(
        mut self,
        face: LightmapFace,
        image: RendererImage,
        direct: RendererImage,
        encoding: BuiltLightmapEncoding,
    ) -> WorldSurface {
        if let WorldSurfaceKind::Legacy { lightmap, .. } = &mut self.kind {
            *lightmap = Some(LegacyLightmapDef {
                face,
                image,
                direct,
                encoding,
            });
        }
        self
    }

    /// Attach Q1 sky solid/overlay layers (`WorldSurface.q1Sky` in
    /// `render/scene/world.ts`); sky surfaces without layers stay
    /// staged (see `legacy_operations`).
    pub fn with_q1_sky(mut self, solid: RendererImage, overlay: RendererImage) -> WorldSurface {
        if let WorldSurfaceKind::Legacy { q1_sky, .. } = &mut self.kind {
            *q1_sky = Some(Q1SkyLayers { solid, overlay });
        }
        self
    }

    /// Q3 shader surface; bounds from geometry.
    pub fn q3(
        index: usize,
        shader_name: impl Into<String>,
        plane: Option<Plane>,
        geometry: MaterialGeometry,
        compiled: CompiledMaterial,
        shader: Option<RegisteredSceneMaterial>,
        fog_index: i32,
        kind: Q3BspSurfaceKind,
        flare: bool,
        skip: bool,
    ) -> WorldSurface {
        let bounds = surface_bounds(&geometry);
        WorldSurface {
            index,
            shader_name: shader_name.into(),
            bounds,
            plane,
            geometry,
            kind: WorldSurfaceKind::Q3 {
                compiled,
                shader,
                fog_index,
                kind,
                flare,
                skip,
            },
        }
    }

    /// True for legacy brush surfaces.
    pub fn is_legacy(&self) -> bool {
        matches!(self.kind, WorldSurfaceKind::Legacy { .. })
    }

    /// True for Q3 shader surfaces.
    pub fn is_q3(&self) -> bool {
        matches!(self.kind, WorldSurfaceKind::Q3 { .. })
    }
}

/// One brush model (entity) placement (`WorldViewInput.inlineModels[]`
/// in `render/scene/world.ts`).
#[derive(Clone, Debug)]
pub struct InlineModel {
    pub model: usize,
    pub transform: ViewModelTransform,
    pub entity: SourceEntityOrder,
    pub animation_frame: f64,
    pub alternate_animation: bool,
    pub entity_rgba: Option<Vec4f64>,
    /// `castsShadow !== false` in `prepareShadows` (`render/scene/world.ts`).
    pub casts_shadow: bool,
}

/// `WorldViewInput` in `render/scene/world.ts` (prepared-input form).
/// `visible_surfaces`/`surface_masks` are the `VisibleWorld` traversal
/// result (see `visibility::visible_world`); `trailing_operations` are
/// the caller-supplied entity/model operations.
#[derive(Clone, Debug)]
pub struct WorldViewInput {
    pub camera: SceneCamera,
    pub time: f64,
    pub no_world_model: bool,
    pub no_cull: bool,
    pub visible_surfaces: Vec<usize>,
    pub surface_masks: HashMap<usize, i32>,
    pub inline_models: Vec<InlineModel>,
    pub trailing_operations: Vec<SceneOperation>,
    pub source_view: Option<SourceViewOrder>,
    pub q3_lights: Vec<DynamicLight>,
    pub animation_frame: f64,
    pub alternate_animation: bool,
    pub entity_rgba: Vec4f64,
    pub depth_range: [f64; 2],
    pub q1_fog: Option<Q1SceneFog>,
    /// Sky factor for Q1 sky batches (`SceneFog` `q1` variant `skyFactor`
    /// in `contracts/render.ts`); supplied alongside `q1_fog` by the
    /// fog sampler (`q1_fog_state`). Default `0.5` per `Q1MapFog`.
    pub q1_sky_factor: f64,
    pub q2_fog: Option<SceneQ2Fog>,
    pub world_space_batches: bool,
    pub identity_light: f64,
    pub render_text: Vec<String>,
    /// Q2 sky images for sky-flagged surfaces (`WorldViewInput.q2Sky`).
    /// `source_sky` is the remap-source override (`sourceSky`).
    pub q2_sky: Option<Q2SkyView>,
    pub source_sky: Option<Q2SkyView>,
    /// Per-frame lightstyles for the relight rebuild (`q1Styles`/`q2Styles`).
    /// Defaults are 256x256 / 256xwhite-3, matching `q1DefaultStyles` /
    /// `q2DefaultStyles` in `render/scene/world.ts`.
    pub q1_styles: Vec<f64>,
    pub q2_styles: Vec<Q2LightStyle>,
    /// Surface dynamic lights for the relight rebuild (`input.lights`).
    pub surface_lights: Vec<SurfaceDynamicLight>,
    /// Q2 fragment lighting (`input.q2FragmentLighting`): modulated,
    /// shadow-filtered per surface kind in `legacy_batches`.
    pub q2_fragment_lights: Vec<crate::submissions::Q2FragmentLight>,
    pub q2_fragment_has_lights: bool,
    pub q2_fragment_atlas: Option<Rc<crate::submissions::Q2ShadowAtlas>>,
    /// Source `r_shadows` for model surfaces (`modelShadows` in
    /// `render/scene/world.ts`): 2 draws stencil shadow volumes (and
    /// `prepare_view` appends the shadow-finish quad), 3 projects
    /// RF_SHADOW_PLANE entities.
    pub model_shadows: Option<i64>,
    /// White image for the shadow-finish quad (`shaders.textures.white`
    /// in `render/scene/world.ts`, caller-supplied in prepared form).
    pub white_image: RendererImage,
}

impl WorldViewInput {
    /// Input with source defaults (opaque, non-modulated, clip space).
    pub fn new(camera: SceneCamera, visible_surfaces: Vec<usize>) -> WorldViewInput {
        WorldViewInput {
            camera,
            time: 0.0,
            no_world_model: false,
            no_cull: false,
            visible_surfaces,
            surface_masks: HashMap::new(),
            inline_models: Vec::new(),
            trailing_operations: Vec::new(),
            source_view: None,
            q3_lights: Vec::new(),
            animation_frame: 0.0,
            alternate_animation: false,
            entity_rgba: Vec4f64 {
                x: 255.0,
                y: 255.0,
                z: 255.0,
                w: 255.0,
            },
            depth_range: [0.0, 1.0],
            q1_fog: None,
            q1_sky_factor: 0.5,
            q2_fog: None,
            world_space_batches: false,
            identity_light: 1.0,
            render_text: Vec::new(),
            q2_sky: None,
            source_sky: None,
            q1_styles: vec![256.0; 256],
            q2_styles: vec![
                Q2LightStyle {
                    rgb: Vec3f64 { x: 1.0, y: 1.0, z: 1.0 },
                    white: 3.0,
                };
                256
            ],
            surface_lights: Vec::new(),
            q2_fragment_lights: Vec::new(),
            q2_fragment_has_lights: false,
            q2_fragment_atlas: None,
            model_shadows: None,
            white_image: RendererImage { ordinal: 0 },
        }
    }
}

/// `WorldSurfaceAdmission` in `render/scene/world.ts`: one context owns
/// one accepted view after its camera and lights are finalized. World
/// operations and the visibility traversal are prepared once per world
/// and shared by the world-operation and view passes; submitted
/// surfaces dedupe across worldspawn and brush-model emission. Worlds
/// are keyed by `WorldScene` world id (the `world` seam identity).
pub struct SceneAdmission {
    /// Source scene order every admitted surface orders against.
    pub view: SourceViewOrder,
    surfaces: WorldSurfaceAdmission,
    world_operations: HashMap<u32, Vec<SceneOperation>>,
    world_visibility: HashMap<u32, VisibleWorld>,
}

/// `createWorldSurfaceAdmission(view)` in `render/scene/world.ts`.
pub fn create_scene_admission(view: SourceViewOrder) -> SceneAdmission {
    SceneAdmission::new(view)
}

impl SceneAdmission {
    /// Admission for one accepted view (`createWorldSurfaceAdmission`).
    pub fn new(view: SourceViewOrder) -> SceneAdmission {
        SceneAdmission {
            view,
            surfaces: create_world_surface_admission(),
            world_operations: HashMap::new(),
            world_visibility: HashMap::new(),
        }
    }

    /// Cached world operations for one world, when its world pass has
    /// already run in this view (`worldOperations.get` in TS).
    pub fn world_operations(&self, world_id: u32) -> Option<&[SceneOperation]> {
        self.world_operations.get(&world_id).map(Vec::as_slice)
    }

    /// Cached traversal for one world (`worldVisibility.get` in TS).
    pub fn world_visibility(&self, world_id: u32) -> Option<&VisibleWorld> {
        self.world_visibility.get(&world_id)
    }
}

/// `PreparedWorldView` in `render/scene/world.ts` (emission subset).
pub struct PreparedWorldView {
    pub scene_operations: Vec<SceneOperation>,
    pub operations: Vec<RenderOperation>,
    pub view_projection: Mat4,
    pub clip_plane: Option<crate::vmath::Vec4f64>,
    pub visibility_surfaces: Vec<usize>,
    /// View clear must include stencil (`modelShadows === 2` in
    /// `prepareView`, `render/scene/world.ts`).
    pub stencil_clear: bool,
}

/// `WorldScene` in `render/scene/world.ts` over prepared surfaces.
/// `visibility` is the `WorldScene.map` traversal input, retained from
/// `from_decoded` so portal children can recompute `visibleWorld` under
/// their own camera; prepared-input scenes (`new`/`with_surfaces`) hold
/// none and keep parent-set reuse.
pub struct WorldScene {
    surfaces: Vec<WorldSurface>,
    visibility: Option<VisibilityWorld>,
    bounds: Bounds,
    model_ranges: Vec<ModelFaceRange>,
    model_bounds: Vec<Bounds>,
    world_id: u32,
    q3_world: bool,
    fog_image: RendererImage,
    dlight_image: RendererImage,
    noise: RendererNoise,
    raw_remaps: HashMap<usize, crate::material_registrations::SceneMaterialRemap>,
    /// Q2 sky images (`WorldScene.q2Sky`); empty until `with_q2_sky_images`.
    q2_sky_images: Vec<RendererImage>,
    /// `WorldSceneOptions.q2LightModulate` (relight + fragment lighting).
    q2_light_modulate: f64,
    /// Q3 compiled-sky clip/build state (`SceneShaderRegistry.sky`).
    sky_builder: RefCell<SkyBuilder>,
    /// Static per-surface style snapshots (`staticLightStyles`).
    static_light_styles: RefCell<HashMap<usize, Vec<f64>>>,
    /// Queued relight uploads: (surface index, lightmap image level).
    pending_lightmap_uploads: RefCell<Vec<(usize, ImageLevel)>>,
    /// Q2 shadow atlas scene (`shadowScene`), created on first use.
    shadow_scene: RefCell<Option<Q2ShadowScene>>,
    /// Static shadow world cache (`staticShadowWorld` + revision).
    static_shadow_world: RefCell<Option<StaticShadowCache>>,
    /// Non-static shadow world meshes for the current frame (deformed
    /// materials make the world non-cacheable; rebuilt every call).
    shadow_meshes_vec: RefCell<Option<Vec<ShadowMesh>>>,
    /// Material-changing generation for the shadow-world revision check.
    remap_generation: Cell<u64>,
}

/// `WorldScene.staticShadowWorld` cache entry in `render/scene/world.ts`.
struct StaticShadowCache {
    first: usize,
    count: usize,
    generation: u64,
    world: StaticShadowWorld,
}

impl WorldScene {
    /// World from prepared surfaces (worldspawn = all surfaces).
    pub fn new(surfaces: Vec<WorldSurface>) -> WorldScene {
        let bounds = union_bounds(&surfaces);
        let q3_world = surfaces.iter().any(|surface| surface.is_q3());
        let count = surfaces.len();
        WorldScene {
            surfaces,
            visibility: None,
            bounds,
            model_ranges: vec![ModelFaceRange { first: 0, count }],
            model_bounds: Vec::new(),
            world_id: 0,
            q3_world,
            fog_image: RendererImage { ordinal: 0 },
            dlight_image: RendererImage { ordinal: 0 },
            noise: RendererNoise::new(),
            raw_remaps: HashMap::new(),
            q2_sky_images: Vec::new(),
            q2_light_modulate: 1.0,
            sky_builder: RefCell::new(SkyBuilder::new()),
            static_light_styles: RefCell::new(HashMap::new()),
            pending_lightmap_uploads: RefCell::new(Vec::new()),
            shadow_scene: RefCell::new(None),
            static_shadow_world: RefCell::new(None),
            shadow_meshes_vec: RefCell::new(None),
            remap_generation: Cell::new(0),
        }
    }

    /// World with explicit model ranges, world id, and fog/dlight images.
    pub fn with_surfaces(
        surfaces: Vec<WorldSurface>,
        model_ranges: Vec<ModelFaceRange>,
        model_bounds: Vec<Bounds>,
        world_id: u32,
        fog_image: RendererImage,
        dlight_image: RendererImage,
    ) -> WorldScene {
        let bounds = union_bounds(&surfaces);
        let q3_world = surfaces.iter().any(|surface| surface.is_q3());
        WorldScene {
            surfaces,
            visibility: None,
            bounds,
            model_ranges,
            model_bounds,
            world_id,
            q3_world,
            fog_image,
            dlight_image,
            noise: RendererNoise::new(),
            raw_remaps: HashMap::new(),
            q2_sky_images: Vec::new(),
            q2_light_modulate: 1.0,
            sky_builder: RefCell::new(SkyBuilder::new()),
            static_light_styles: RefCell::new(HashMap::new()),
            pending_lightmap_uploads: RefCell::new(Vec::new()),
            shadow_scene: RefCell::new(None),
            static_shadow_world: RefCell::new(None),
            shadow_meshes_vec: RefCell::new(None),
            remap_generation: Cell::new(0),
        }
    }

    /// Q2 sky images in SKY_FACE_SUFFIXES order (`env/<skyname>rt/lf/bk/
    /// ft/up/dn`, `WorldScene.load` Q2 half in `render/scene/world.ts`).
    pub fn with_q2_sky_images(mut self, images: Vec<RendererImage>) -> WorldScene {
        self.q2_sky_images = images;
        self
    }

    /// `WorldSceneOptions.q2LightModulate` (fragment-light modulate).
    pub fn with_q2_light_modulate(mut self, modulate: f64) -> WorldScene {
        self.q2_light_modulate = modulate;
        self
    }

    /// Drain queued relight uploads (TS `images.update` calls in
    /// `surfaceOperations`, returned because this scene holds no image
    /// registry): (surface index, lightmap image level).
    pub fn take_lightmap_uploads(&self) -> Vec<(usize, ImageLevel)> {
        std::mem::take(&mut *self.pending_lightmap_uploads.borrow_mut())
    }

    pub fn surfaces(&self) -> &[WorldSurface] {
        &self.surfaces
    }

    pub fn bounds(&self) -> &Bounds {
        &self.bounds
    }

    pub fn world_id(&self) -> u32 {
        self.world_id
    }

    /// `worldspawn` range (`map.models[0]`, else all surfaces).
    pub fn worldspawn_range(&self) -> ModelFaceRange {
        worldspawn_range(&self.model_ranges, self.surfaces.len())
    }

    /// Visibility surface list to input form (`VisibleWorld.surfaces`).
    pub fn visible_input(visibility: &VisibleWorld) -> (Vec<usize>, HashMap<usize, i32>) {
        (
            visibility.surfaces.clone(),
            visibility
                .surface_dlight_masks
                .iter()
                .map(|(index, mask)| (*index, *mask))
                .collect(),
        )
    }

    /// `rawRemapBindings` in `render/scene/world.ts`: shader-less
    /// surfaces whose name matches `name` by remap key, with their
    /// world bindings.
    pub fn raw_remap_bindings(&self, name: &str) -> Vec<(usize, SceneShaderBinding)> {
        let key = material_name_key(name);
        self.surfaces
            .iter()
            .filter(|surface| {
                self.selected_material(surface).is_none()
                    && material_name_key(&surface.shader_name) == key
            })
            .map(|surface| {
                (
                    surface.index,
                    SceneShaderBinding::World {
                        world: self.world_id,
                        lightmap_index: -1,
                        lightmap_ordinal: None,
                        base_texture_ordinal: None,
                    },
                )
            })
            .collect()
    }

    /// `publishRawRemap` in `render/scene/world.ts`: (re)bind the
    /// name-matching shader-less surfaces to the prepared materials.
    /// Error kind: Error (`Prepared remap lost its surface`).
    pub fn publish_raw_remap(
        &mut self,
        name: &str,
        materials: Vec<RegisteredSceneMaterial>,
        source: u32,
        time_offset: f64,
    ) -> Result<(), String> {
        self.remap_generation.set(self.remap_generation.get() + 1);
        *self.static_shadow_world.borrow_mut() = None;
        *self.static_light_styles.borrow_mut() = HashMap::new();
        let bindings = self.raw_remap_bindings(name);
        for (index, _) in &bindings {
            self.raw_remaps.remove(index);
        }
        for (position, material) in materials.iter().enumerate() {
            let index = bindings
                .get(position)
                .map(|(index, _)| *index)
                .ok_or_else(|| "Prepared remap lost its surface".to_string())?;
            self.raw_remaps.insert(
                index,
                crate::material_registrations::SceneMaterialRemap {
                    material: material.clone(),
                    time_offset,
                    source,
                },
            );
        }
        Ok(())
    }

    /// `remap` in `render/scene/world.ts`: the raw remap for a
    /// shader-less surface, else its registered shader.
    pub fn selected_material<'a>(
        &'a self,
        surface: &'a WorldSurface,
    ) -> Option<&'a RegisteredSceneMaterial> {
        if let Some(remap) = self.raw_remaps.get(&surface.index) {
            return Some(&remap.material);
        }
        match &surface.kind {
            WorldSurfaceKind::Legacy { shader, .. } => shader.as_ref(),
            WorldSurfaceKind::Q3 { shader, .. } => shader.as_ref(),
        }
    }

    fn remap(&self, surface: &WorldSurface) -> Option<&crate::material_registrations::SceneMaterialRemap> {
        self.raw_remaps.get(&surface.index)
    }
}

/// `submit` in `prepareView` (`render/scene/world.ts`): translucent
/// sequence groups defer, everything else submits in order.
fn submit_split(
    prepared: Vec<SceneOperation>,
    operations: &mut Vec<SceneOperation>,
    deferred: &mut Vec<SceneOperation>,
) {
    for operation in prepared {
        if is_translucent_operation(&operation) {
            deferred.push(operation);
        } else {
            operations.push(operation);
        }
    }
}

fn surface_bounds(geometry: &MaterialGeometry) -> Bounds {
    let points: Vec<Vec3> = geometry
        .vertices
        .iter()
        .map(|vertex| Vec3 {
            x: vertex.position.x as f32,
            y: vertex.position.y as f32,
            z: vertex.position.z as f32,
        })
        .collect();
    geometry_bounds(&points)
}

fn union_bounds(surfaces: &[WorldSurface]) -> Bounds {
    if surfaces.is_empty() {
        return Bounds {
            min: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            max: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        };
    }
    let mut min = surfaces[0].bounds.min;
    let mut max = surfaces[0].bounds.max;
    for surface in &surfaces[1..] {
        min.x = min.x.min(surface.bounds.min.x);
        min.y = min.y.min(surface.bounds.min.y);
        min.z = min.z.min(surface.bounds.min.z);
        max.x = max.x.max(surface.bounds.max.x);
        max.y = max.y.max(surface.bounds.max.y);
        max.z = max.z.max(surface.bounds.max.z);
    }
    Bounds { min, max }
}

fn f64_vec_of(point: Vec3) -> Vec3f64 {
    Vec3f64 {
        x: f64::from(point.x),
        y: f64::from(point.y),
        z: f64::from(point.z),
    }
}

fn f32_vec_of(point: Vec3f64) -> Vec3 {
    Vec3 {
        x: point.x as f32,
        y: point.y as f32,
        z: point.z as f32,
    }
}

fn deform_axis_of(axis: &Axis) -> crate::materials::deform::Axis {
    crate::materials::deform::Axis {
        forward: f64_vec_of(axis.forward),
        left: f64_vec_of(axis.left),
        up: f64_vec_of(axis.up),
    }
}

fn fog_plane_of(plane: &Plane) -> crate::materials::fog::FogPlane {
    crate::materials::fog::FogPlane {
        normal: f64_vec_of(plane.normal),
        distance: f64::from(plane.distance),
    }
}

fn submissions_camera_of(camera: &SceneCamera) -> SubmissionsCamera {
    let clip = match &camera.clip {
        ClipKind::None => None,
        ClipKind::Portal { mirror, plane } => Some((*plane, *mirror)),
    };
    SubmissionsCamera {
        origin: camera.origin,
        axis: camera.axis.clone(),
        projection: camera.projection,
        viewport: crate::submissions::Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
        clip,
    }
}

fn compiled_facet(compiled: &CompiledMaterial) -> crate::submissions::CompiledMaterial {
    crate::submissions::CompiledMaterial {
        finished_sort: compiled.finished.sort as f64,
    }
}

fn dlight_material_of(compiled: &CompiledMaterial) -> crate::materials::dlight::DlightCompiledMaterial {
    crate::materials::dlight::DlightCompiledMaterial {
        sort: compiled.finished.sort as f64,
        iterator_kind: compiled.finished.iterator.kind,
        surface_parms: compiled.material.surface_parameters.clone(),
    }
}

fn legacy_render_vertex_to(vertex: LegacyRenderVertex) -> RenderVertex {
    RenderVertex {
        position: Vec4 {
            x: vertex.position.x as f32,
            y: vertex.position.y as f32,
            z: vertex.position.z as f32,
            w: vertex.position.w as f32,
        },
        tex_coord: Vec2 {
            x: vertex.tex_coord.x as f32,
            y: vertex.tex_coord.y as f32,
        },
        color: Vec4 {
            x: vertex.color.x as f32,
            y: vertex.color.y as f32,
            z: vertex.color.z as f32,
            w: vertex.color.w as f32,
        },
    }
}

fn legacy_multi_vertex_to(vertex: LegacyMultitextureVertex) -> MultitextureVertex {
    MultitextureVertex {
        base: legacy_render_vertex_to(vertex.base),
        tex_coord2: Vec2 {
            x: vertex.tex_coord2.x as f32,
            y: vertex.tex_coord2.y as f32,
        },
    }
}

/// `LegacyDrawBatch` (f64 staged) to `DrawBatch` (submission contract),
/// mirroring `models_renderer` (world-space mode only changes `space`).
fn legacy_batch_to_draw_batch(batch: LegacyDrawBatch, world_space: bool) -> DrawBatch {
    let texturing = match batch.texturing {
        LegacyBatchTexturing::Single { vertices } => BatchTexturing::Single {
            vertices: vertices.into_iter().map(legacy_render_vertex_to).collect(),
        },
        LegacyBatchTexturing::Pair { vertices, second } => BatchTexturing::Pair {
            vertices: vertices.into_iter().map(legacy_multi_vertex_to).collect(),
            second: TextureBundle {
                binding: second.binding.clone(),
                environment: second.environment,
            },
        },
    };
    DrawBatch {
        fog: batch.fog,
        texture_effect: None,
        space: if world_space {
            BatchSpace::World
        } else {
            BatchSpace::Clip
        },
        primitive: Rc::new(BatchPrimitive::Triangles),
        indices: batch.indices,
        texture: batch.texture,
        state: batch.state,
        lighting: batch.lighting,
        texturing,
    }
}

fn projector_point(projector: &ViewProjector, point: Vec3f64) -> Vec4f64 {
    let value = projector.point(f32_vec_of(point));
    Vec4f64 {
        x: f64::from(value.x),
        y: f64::from(value.y),
        z: f64::from(value.z),
        w: f64::from(value.w),
    }
}

fn world_space_point(point: Vec3f64, model: Option<&ViewModelTransform>, _scale: f32) -> Vec4f64 {
    let local = f32_vec_of(point);
    let world = match model {
        None => local,
        Some(model) => crate::view::world_point(local, model).unwrap_or(Vec3 { x: 0.0, y: 0.0, z: 0.0 }),
    };
    Vec4f64 {
        x: f64::from(world.x),
        y: f64::from(world.y),
        z: f64::from(world.z),
        w: 1.0,
    }
}

fn to_int32(value: f64) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    let mut remainder = value.trunc() % 4294967296.0;
    if remainder < 0.0 {
        remainder += 4294967296.0;
    }
    (remainder as i64) as i32
}

fn legacy_sky(material: &LegacyMaterial) -> bool {
    match material {
        LegacyMaterial::Q1(material) => material.surface == Q1SurfaceKind::Sky,
        LegacyMaterial::Q2(material) => (to_int32(material.surface_flags) & 4) != 0,
    }
}

fn legacy_alpha(material: &LegacyMaterial) -> f64 {
    material.alpha()
}

fn legacy_phase(material: &LegacyMaterial, entity_rgba: &Vec4f64) -> SequencePhase {
    if (legacy_alpha(material) * entity_rgba.w) / 255.0 < 1.0 {
        SequencePhase::Translucent
    } else {
        SequencePhase::Opaque
    }
}

/// `WorldScene.worldArrays` in `render/scene/world.ts`: static world
/// position/normal arrays for fragment lighting.
fn world_arrays(
    geometry: &MaterialGeometry,
    model: Option<&ViewModelTransform>,
) -> (Vec<Vec3>, Vec<Vec3>) {
    match model {
        None => (
            geometry
                .vertices
                .iter()
                .map(|vertex| f32_vec_of(vertex.position))
                .collect(),
            geometry
                .vertices
                .iter()
                .map(|vertex| {
                    normalize3(f32_vec_of(vertex.normal))
                })
                .collect(),
        ),
        Some(model) => (
            geometry
                .vertices
                .iter()
                .map(|vertex| {
                    world_point(f32_vec_of(vertex.position), model)
                        .unwrap_or(Vec3 { x: 0.0, y: 0.0, z: 0.0 })
                })
                .collect(),
            geometry
                .vertices
                .iter()
                .map(|vertex| {
                    normalize3(
                        world_vector(f32_vec_of(vertex.normal), model)
                            .unwrap_or(Vec3 { x: 0.0, y: 0.0, z: 1.0 }),
                    )
                })
                .collect(),
        ),
    }
}

fn local_lights(lights: &[DynamicLight], model: &ViewModelTransform) -> Result<Vec<DynamicLight>, String> {
    let scale = model_scale(model)?.abs();
    lights
        .iter()
        .map(|light| {
            let origin = local_point(f32_vec_of(light.origin), model)?;
            Ok(DynamicLight {
                origin: f64_vec_of(origin),
                radius: light.radius / f64::from(scale),
                color: light.color,
                additive: light.additive,
            })
        })
        .collect()
}

impl WorldScene {
    fn surface_type(&self, kind: &Q3BspSurfaceKind, flare: bool, skip: bool) -> SurfaceLightKind {
        if flare || skip || *kind == Q3BspSurfaceKind::Flare {
            SurfaceLightKind::FlareOrSkip
        } else {
            match kind {
                Q3BspSurfaceKind::Triangles => SurfaceLightKind::Triangles,
                Q3BspSurfaceKind::Patch => SurfaceLightKind::Patch,
                Q3BspSurfaceKind::Planar => SurfaceLightKind::PlanarOrOther,
                Q3BspSurfaceKind::Flare => SurfaceLightKind::FlareOrSkip,
            }
        }
    }

    fn frustum_culls(
        &self,
        surface: &WorldSurface,
        input: &WorldViewInput,
        model: Option<&ViewModelTransform>,
    ) -> Result<bool, String> {
        if input.no_cull {
            return Ok(false);
        }
        match &surface.kind {
            WorldSurfaceKind::Legacy { .. } => Ok(!bounds_in_frustum(
                &surface.bounds,
                &camera_frustum(&input.camera),
            )),
            WorldSurfaceKind::Q3 {
                kind,
                flare,
                skip,
                compiled,
                ..
            } => {
                if *flare || *skip || *kind == Q3BspSurfaceKind::Flare {
                    return Ok(false);
                }
                match kind {
                    Q3BspSurfaceKind::Triangles => {
                        local_box_culled(&surface.bounds, &input.camera, model)
                    }
                    Q3BspSurfaceKind::Patch => {
                        patch_sphere_culled(&surface.bounds, &input.camera, model)
                    }
                    Q3BspSurfaceKind::Planar | Q3BspSurfaceKind::Flare => {
                        let Some(plane) = surface.plane else {
                            return Ok(false);
                        };
                        match compiled.material.cull {
                            crate::submissions::CullMode::None => Ok(false),
                            cull => {
                                let front = cull == crate::submissions::CullMode::Front;
                                let view_origin = match model {
                                    None => input.camera.origin,
                                    Some(model) => local_point(input.camera.origin, model)?,
                                };
                                Ok(planar_culled(view_origin, &plane, front))
                            }
                        }
                    }
                }
            }
        }
    }

    fn world_visible(&self, input: &WorldViewInput) -> Vec<&WorldSurface> {
        let range = self.worldspawn_range();
        input
            .visible_surfaces
            .iter()
            .filter_map(|index| {
                let surface = self.surfaces.iter().find(|surface| surface.index == *index)?;
                if surface.is_q3() {
                    Some(surface)
                } else if surface.index >= range.first && surface.index < range.first + range.count {
                    Some(surface)
                } else {
                    None
                }
            })
            .collect()
    }

    fn surface_order_rank(surface: &WorldSurface, scene: &WorldScene) -> f64 {
        if let Some(material) = scene.selected_material(surface) {
            return material.finished_sort;
        }
        match &surface.kind {
            WorldSurfaceKind::Legacy {
                material, q1_sky, ..
            } => legacy_surface_order_rank(
                legacy_alpha(material),
                q1_sky.is_some() || legacy_sky(material),
            ),
            WorldSurfaceKind::Q3 { compiled, .. } => compiled.finished.sort as f64,
        }
    }

    fn source_order(
        surface: &WorldSurface,
        view: &SourceViewOrder,
        entity: SourceEntityOrder,
        fog_index: Option<usize>,
        mask: i32,
    ) -> SourceSurfaceOrder {
        let (fog, dlight) = source_surface_order_fields(fog_index, mask);
        SourceSurfaceOrder {
            view: view.clone(),
            entity,
            surface: surface.index as f64,
            fog,
            dlight,
        }
    }

    /// `WorldScene.prepareWorldOperations` in `render/scene/world.ts`:
    /// worldspawn emission from visibility into scene operations.
    pub fn prepare_world_operations(
        &self,
        input: &WorldViewInput,
        admission: Option<&mut WorldSurfaceAdmission>,
    ) -> Result<Vec<SceneOperation>, String> {
        if input.no_world_model {
            return Ok(Vec::new());
        }
        let mut admission = admission;
        let mut surfaces = self.world_visible(input);
        // TS sorts when any surface carries no registered shader of its
        // own (`surfaces.some(surface => surface.shader === null)`); a
        // raw remap does not suppress the sort.
        let any_shaderless = surfaces.iter().any(|surface| match &surface.kind {
            WorldSurfaceKind::Legacy { shader, .. } => shader.is_none(),
            WorldSurfaceKind::Q3 { shader, .. } => shader.is_none(),
        });
        if any_shaderless {
            let rank: HashMap<usize, usize> = surfaces
                .iter()
                .enumerate()
                .map(|(position, surface)| (surface.index, position))
                .collect();
            surfaces.sort_by(|a, b| {
                let rank_a = Self::surface_order_rank(a, self);
                let rank_b = Self::surface_order_rank(b, self);
                let mut order = rank_a.partial_cmp(&rank_b).unwrap_or(std::cmp::Ordering::Equal);
                if order == std::cmp::Ordering::Equal && rank_a == 9.0 {
                    let index_a = rank.get(&a.index).copied().unwrap_or(0);
                    let index_b = rank.get(&b.index).copied().unwrap_or(0);
                    order = index_b.cmp(&index_a);
                }
                order
            });
        }
        let mut operations = Vec::new();
        for surface in surfaces {
            let admitted = match admission.as_deref_mut() {
                None => true,
                Some(admission) => admit_surface(admission, self.world_id, surface.index),
            };
            if !admitted {
                continue;
            }
            if self.frustum_culls(surface, input, None)? {
                continue;
            }
            let incoming = self.world_incoming_mask(input, surface.index)?;
            let mask = self.frontend_q3_mask(surface, incoming as f64, &input.q3_lights)?;
            let order = self.outgoing_order(surface, input, SourceEntityOrder::World, mask);
            operations.extend(self.surface_operations(
                surface, input, None, None, mask, order,
            )?);
        }
        Ok(operations)
    }

    /// `WorldScene.prepareModel` in `render/scene/world.ts`:
    /// brush-entity emission for one model range.
    pub fn prepare_model(
        &self,
        input: &WorldViewInput,
        model: usize,
        transform: &ViewModelTransform,
        entity: SourceEntityOrder,
        admission: Option<&mut WorldSurfaceAdmission>,
    ) -> Result<Vec<SceneOperation>, String> {
        let mut admission = admission;
        let range = model_face_range(&self.model_ranges, model)?;
        if input.q3_lights.len() > 32 {
            return Err("Q3 world lighting supports the source 32-light mask".to_string());
        }
        if self.q3_world && !input.no_cull {
            let box_bounds = self
                .model_bounds
                .get(model)
                .ok_or_else(|| "Scene world model bounds are missing".to_string())?;
            if local_box_culled(box_bounds, &input.camera, Some(transform))? {
                return Ok(Vec::new());
            }
        }
        // Source-ordered Q3 inline models at unit scale transform lights
        // by rotation only and take a 0/1 bmodel mask against the model
        // bounds (`prepareModel` in `render/scene/world.ts`); the
        // frontend mask then runs over the untransformed lights while
        // surface emission projects the transformed ones.
        let scale = model_scale(transform)?;
        let source_inline = self.q3_world
            && scale == 1.0
            && input.source_view.is_some()
            && self.model_bounds.get(model).is_some();
        let (lights, incoming, mask_lights) = if source_inline {
            let axis = [
                f64_vec_of(transform.axis.forward),
                f64_vec_of(transform.axis.left),
                f64_vec_of(transform.axis.up),
            ];
            let transformed = crate::materials::dlight::transform_dlights(
                &input.q3_lights,
                f64_vec_of(transform.origin),
                &axis,
            );
            let bounds = self.model_bounds[model];
            let incoming =
                i32::from(crate::materials::dlight::bmodel_dlight_mask(&transformed, &bounds) != 0);
            (transformed, incoming, input.q3_lights.clone())
        } else {
            let transformed = local_lights(&input.q3_lights, transform)?;
            let incoming = if input.q3_lights.len() == 32 {
                -1
            } else {
                ((1i64 << input.q3_lights.len()) - 1) as i32
            };
            let mask_lights = transformed.clone();
            (transformed, incoming, mask_lights)
        };
        let mut operations = Vec::new();
        for offset in 0..range.count {
            let target = range.first + offset;
            let Some(surface) = self.surfaces.iter().find(|surface| surface.index == target) else {
                continue;
            };
            let admitted = match admission.as_deref_mut() {
                None => true,
                Some(admission) => admit_surface(admission, self.world_id, surface.index),
            };
            if !admitted {
                continue;
            }
            if surface.is_q3() && self.frustum_culls(surface, input, Some(transform))? {
                continue;
            }
            let mask = self.frontend_q3_mask(surface, incoming as f64, &mask_lights)?;
            let order = self.outgoing_order(surface, input, entity, mask);
            operations.extend(self.surface_operations(
                surface, input, Some(transform), Some(&lights), mask, order,
            )?);
        }
        Ok(operations)
    }

    fn frontend_q3_mask(
        &self,
        surface: &WorldSurface,
        incoming: f64,
        lights: &[DynamicLight],
    ) -> Result<i32, String> {
        let kind = match &surface.kind {
            WorldSurfaceKind::Q3 { kind, flare, skip, .. } => {
                self.surface_type(kind, *flare, *skip)
            }
            _ => SurfaceLightKind::PlanarOrOther,
        };
        let plane = surface.plane.as_ref().map(fog_plane_of);
        Ok(frontend_light_mask(
            kind,
            incoming,
            lights,
            plane.as_ref(),
            &surface.bounds,
        ))
    }

    fn world_incoming_mask(&self, input: &WorldViewInput, index: usize) -> Result<i32, String> {
        input
            .surface_masks
            .get(&index)
            .copied()
            .ok_or_else(|| "Visible surface lost its first-encounter light mask".to_string())
    }

    fn outgoing_order(
        &self,
        surface: &WorldSurface,
        input: &WorldViewInput,
        entity: SourceEntityOrder,
        mask: i32,
    ) -> Option<SourceSurfaceOrder> {
        input.source_view.as_ref().map(|view| {
            let fog_index = match &surface.kind {
                WorldSurfaceKind::Q3 { fog_index, .. } if *fog_index >= 0 => {
                    Some(*fog_index as usize)
                }
                _ => None,
            };
            Self::source_order(surface, view, entity, fog_index, mask)
        })
    }

    /// `WorldScene.surfaceOperations` in `render/scene/world.ts`
    /// (prepared-input subset): batch preparation over the existing
    /// legacy/evaluate seams.
    pub fn surface_operations(
        &self,
        surface: &WorldSurface,
        input: &WorldViewInput,
        model: Option<&ViewModelTransform>,
        effective_lights: Option<&[DynamicLight]>,
        mask: i32,
        order: Option<SourceSurfaceOrder>,
    ) -> Result<Vec<SceneOperation>, String> {
        match &surface.kind {
            WorldSurfaceKind::Legacy {
                material,
                fullbright,
                q1_sky,
                lightmap,
                ..
            } => self.legacy_operations(
                surface,
                input,
                material,
                *fullbright,
                *q1_sky,
                lightmap.as_ref(),
                model,
                order,
            ),
            WorldSurfaceKind::Q3 {
                compiled,
                fog_index: _,
                kind: _,
                flare,
                skip,
                ..
            } => self.q3_operations(
                surface,
                input,
                compiled,
                *flare,
                *skip,
                model,
                effective_lights,
                mask,
                order,
            ),
        }
    }

    fn legacy_operations(
        &self,
        surface: &WorldSurface,
        input: &WorldViewInput,
        material: &LegacyMaterial,
        fullbright: Option<RendererImage>,
        q1_sky: Option<Q1SkyLayers>,
        lightmap: Option<&LegacyLightmapDef>,
        model: Option<&ViewModelTransform>,
        order: Option<SourceSurfaceOrder>,
    ) -> Result<Vec<SceneOperation>, String> {
        if self.selected_material(surface).is_none() && !self.raw_remaps.contains_key(&surface.index) {
            // Q2 warp surfaces without sky render nothing
            // (`WorldScene.surfaceOperations` in `render/scene/world.ts`).
            if material.is_q2() && (to_int32(material.q2_flags()) & 128) != 0 && (to_int32(material.q2_flags()) & 4) == 0 {
                return Ok(Vec::new());
            }
            if let Some(plane) = surface.plane {
                let view_origin = match model {
                    None => input.camera.origin,
                    Some(model) => local_point(input.camera.origin, model)?,
                };
                if dot3(view_origin, plane.normal) - plane.distance < -0.01 {
                    return Ok(Vec::new());
                }
            }
            if q1_sky.is_some() && input.source_sky.is_some() {
                return Ok(vec![SceneOperation::Group(
                    crate::submissions::SceneGroup {
                        order: SceneGroupOrder::Sequence {
                            phase: SequencePhase::Sky,
                        },
                        operations: self.legacy_q2_sky_operations(surface, input, model)?,
                    },
                )]);
            }
            if legacy_sky(material) {
                return match q1_sky {
                    Some(layers) => self.q1_sky_operations(surface, layers, input, model),
                    None if material.is_q2() => Ok(vec![SceneOperation::Group(
                        crate::submissions::SceneGroup {
                            order: SceneGroupOrder::Sequence {
                                phase: SequencePhase::Sky,
                            },
                            operations: self.legacy_q2_sky_operations(surface, input, model)?,
                        },
                    )]),
                    None => Err(
                        "Sky surface requires Q1 sky solid/overlay layers".to_string(),
                    ),
                };
            }
        }
        if let Some(lightmap) = lightmap {
            self.relight_surface(surface, input, material, lightmap, model)?;
        }
        let scale = match model {
            None => 1.0,
            Some(model) => model_scale(model)?,
        };
        let mirror = matches!(&input.camera.clip, ClipKind::Portal { mirror: true, .. });
        let mirrored = model.is_some_and(|model| scale < 0.0);
        let cull = if mirror != mirrored {
            crate::submissions::CullMode::Back
        } else {
            crate::submissions::CullMode::Front
        };
        // Portal child views keep the clip-space path (TS gates
        // world-space emission on `camera.clip.kind === "none"`).
        let world_space = input.world_space_batches && matches!(input.camera.clip, ClipKind::None);
        let batches: Vec<DrawBatch> = if world_space {
            let projection = |point: Vec3f64| world_space_point(point, model, scale);
            self.legacy_batches(input, material, fullbright, surface, model, cull, &projection)
                .into_iter()
                .map(|batch| legacy_batch_to_draw_batch(batch, true))
                .collect()
        } else {
            let projector = create_view_projector(&input.camera, model)?;
            let projection = |point: Vec3f64| projector_point(&projector, point);
            self.legacy_batches(input, material, fullbright, surface, model, cull, &projection)
                .into_iter()
                .map(|batch| legacy_batch_to_draw_batch(batch, false))
                .collect()
        };
        // A selected shader routes through `shaderOperations` in TS:
        // source-ordered when the view carries an order, compiled
        // otherwise. The staged registered-material facet carries no
        // compiled payload for legacy surfaces, so batch generation
        // stays on the legacy seam and only the grouping follows TS.
        let group = match self.selected_material(surface) {
            Some(selected) => match order {
                Some(order) => source_draw_group(selected.clone(), order, batches)?,
                None => compiled_draw_group(
                    crate::submissions::CompiledMaterial {
                        finished_sort: selected.finished_sort,
                    },
                    batches,
                ),
            },
            None => sequence_draw_group(legacy_phase(material, &input.entity_rgba), batches),
        };
        Ok(vec![SceneOperation::Group(group)])
    }

    /// `WorldScene.q1SkyBatches` in `render/scene/world.ts`: Q1 sky
    /// solid/overlay triangles, clip-space projected with
    /// `q1_sky_tex_coords`, constant fog at the sampler sky factor.
    fn q1_sky_operations(
        &self,
        surface: &WorldSurface,
        layers: Q1SkyLayers,
        input: &WorldViewInput,
        model: Option<&ViewModelTransform>,
    ) -> Result<Vec<SceneOperation>, String> {
        let origin = f64_vec_of(input.camera.origin);
        let projector = create_view_projector(&input.camera, model)?;
        let fog = input
            .q1_fog
            .filter(|fog| fog.density > 0.0)
            .map(|fog| BatchFog::Constant {
                color: Vec3 {
                    x: fog.color[0] as f32,
                    y: fog.color[1] as f32,
                    z: fog.color[2] as f32,
                },
                amount: input.q1_sky_factor,
            });
        let indices: Vec<u32> = surface
            .geometry
            .indices
            .iter()
            .map(|index| *index as u32)
            .collect();
        let batch = |image: RendererImage, overlay: bool| -> DrawBatch {
            let vertices: Vec<RenderVertex> = surface
                .geometry
                .vertices
                .iter()
                .map(|vertex| {
                    let position = projector_point(&projector, vertex.position);
                    let tex = q1_sky_tex_coords(vertex.position, origin, input.time, overlay);
                    RenderVertex {
                        position: Vec4 {
                            x: position.x as f32,
                            y: position.y as f32,
                            z: position.z as f32,
                            w: position.w as f32,
                        },
                        tex_coord: Vec2 {
                            x: tex.x as f32,
                            y: tex.y as f32,
                        },
                        color: Vec4 {
                            x: 1.0,
                            y: 1.0,
                            z: 1.0,
                            w: 1.0,
                        },
                    }
                })
                .collect();
            DrawBatch {
                fog: fog.clone(),
                texture_effect: None,
                space: BatchSpace::Clip,
                primitive: Rc::new(BatchPrimitive::Triangles),
                indices: indices.clone(),
                texture: Rc::new(TextureBinding::BindImage {
                    image: Rc::new(image),
                }),
                state: crate::submissions::RenderState {
                    blend_source: if overlay {
                        BlendFactor::SrcAlpha
                    } else {
                        BlendFactor::One
                    },
                    blend_destination: if overlay {
                        BlendFactor::OneMinusSrcAlpha
                    } else {
                        BlendFactor::Zero
                    },
                    depth_test: crate::submissions::DepthTest::LessEqual,
                    depth_write: true,
                    alpha_test: crate::submissions::AlphaTest::None,
                    cull: crate::submissions::CullMode::None,
                    depth_range: [0.0, 1.0],
                    polygon_offset: None,
                },
                lighting: BatchLighting::Vertex,
                texturing: BatchTexturing::Single { vertices },
            }
        };
        Ok(vec![SceneOperation::Group(sequence_draw_group(
            SequencePhase::Sky,
            vec![
                batch(layers.solid, false),
                batch(layers.overlay, true),
            ],
        ))])
    }

    /// `WorldScene.surfaceOperations` relight half in
    /// `render/scene/world.ts`: only lights that can reach the face force
    /// a rebuild; the rest leave the cached static lightmap valid.
    /// Rebuilt pixels are queued for the image-owning caller.
    fn relight_surface(
        &self,
        surface: &WorldSurface,
        input: &WorldViewInput,
        material: &LegacyMaterial,
        lightmap: &LegacyLightmapDef,
        model: Option<&ViewModelTransform>,
    ) -> Result<(), String> {
        // Q2 fragment lighting replaces surface lights on Q2 faces.
        let source_lights: &[SurfaceDynamicLight] = if material.is_q2() && input.q2_fragment_has_lights {
            &[]
        } else {
            &input.surface_lights
        };
        let local_lights: Vec<SurfaceDynamicLight> = match model {
            None => source_lights.to_vec(),
            Some(model) => {
                let scale = model_scale(model)?.abs();
                source_lights
                    .iter()
                    .map(|light| {
                        Ok::<_, String>(SurfaceDynamicLight {
                            origin: f64_vec_of(local_point(f32_vec_of(light.origin), model)?),
                            radius: light.radius / f64::from(scale),
                            minimum: light.minimum / f64::from(scale),
                            color: Vec3f64 {
                                x: light.color.x * f64::from(scale),
                                y: light.color.y * f64::from(scale),
                                z: light.color.z * f64::from(scale),
                            },
                        })
                    })
                    .collect::<Result<_, String>>()?
            }
        };
        let lights: Vec<SurfaceDynamicLight> = if lightmap.face.lighting.is_none() {
            Vec::new()
        } else {
            local_lights
                .iter()
                .filter(|light| dynamic_light_reaches_face(&lightmap.face, light))
                .copied()
                .collect()
        };
        let mut styles: Vec<f64> = vec![self.q2_light_modulate];
        for index in &lightmap.face.styles {
            if *index == 255 {
                break;
            }
            if material.is_q1() {
                let value = input
                    .q1_styles
                    .get(*index as usize)
                    .copied()
                    .ok_or_else(|| format!("Scene world style {index} outside {}", input.q1_styles.len()))?;
                styles.push(value);
            } else {
                let rgb = input
                    .q2_styles
                    .get(*index as usize)
                    .map(|style| style.rgb)
                    .ok_or_else(|| format!("Scene world style {index} outside {}", input.q2_styles.len()))?;
                styles.push(rgb.x);
                styles.push(rgb.y);
                styles.push(rgb.z);
            }
        }
        let reusable = lights.is_empty();
        let mut cache = self.static_light_styles.borrow_mut();
        let cached_matches = cache.get(&surface.index).is_some_and(|cached: &Vec<f64>| {
            cached.len() == styles.len()
                && cached
                    .iter()
                    .zip(styles.iter())
                    .all(|(current, next)| current == next)
        });
        if reusable && cached_matches {
            // `images.require(image)` / `images.require(direct)`: the
            // caller already owns these registered images.
            return Ok(());
        }
        cache.remove(&surface.index);
        if reusable {
            cache.insert(surface.index, styles);
        }
        drop(cache);
        let built = if material.is_q1() {
            build_q1_lightmap(&lightmap.face, &input.q1_styles, Some(lightmap.encoding), false, &lights)
        } else {
            build_q2_lightmap(&lightmap.face, &input.q2_styles, self.q2_light_modulate, "0", &lights)
        };
        let direct = direct_lightmap_pixels(&built);
        self.pending_lightmap_uploads
            .borrow_mut()
            .push((surface.index, built.image));
        self.pending_lightmap_uploads
            .borrow_mut()
            .push((surface.index, direct));
        Ok(())
    }

    fn legacy_batches(
        &self,
        input: &WorldViewInput,
        material: &LegacyMaterial,
        fullbright: Option<RendererImage>,
        surface: &WorldSurface,
        model: Option<&ViewModelTransform>,
        cull: crate::submissions::CullMode,
        project: &dyn Fn(Vec3f64) -> Vec4f64,
    ) -> Vec<LegacyDrawBatch> {
        let fragment_lighting = if input.q2_fragment_has_lights {
            Some(self.fragment_batch_lighting(surface, material, input, model))
        } else {
            None
        };
        let context = LegacyMaterialDrawContext {
            entity_rgba: Some(input.entity_rgba),
            time: input.time,
            animation_frame: input.animation_frame,
            alternate_animation: input.alternate_animation,
            fullbright,
            q1_fog_active: input.q1_fog.is_some_and(|fog| fog.density > 0.0),
            q1_lightmap_encoding: BuiltLightmapEncoding::Rgb,
            translucent_lightmap: None,
            fragment_lighting,
            cull,
            depth_range: input.depth_range,
            project,
        };
        prepare_legacy_material_batches(material, &surface.geometry, &context)
    }

    /// `WorldScene.fragmentLights` + `worldArrays` in
    /// `render/scene/world.ts`: modulated, shadow-filtered fragment
    /// lights with per-vertex world positions/normals, texture pass.
    fn fragment_batch_lighting(
        &self,
        surface: &WorldSurface,
        material: &LegacyMaterial,
        input: &WorldViewInput,
        model: Option<&ViewModelTransform>,
    ) -> BatchLighting {
        let modulate = self.q2_light_modulate;
        let lights: Vec<crate::submissions::Q2FragmentLight> = input
            .q2_fragment_lights
            .iter()
            .filter(|light| {
                !material.is_q1()
                    || light.cone.is_some()
                    || light.shadow != crate::submissions::Q2ShadowProjection::None
            })
            .map(|light| crate::submissions::Q2FragmentLight {
                scale: light.scale * modulate,
                ..light.clone()
            })
            .collect();
        let (positions, normals) = world_arrays(&surface.geometry, model);
        BatchLighting::Q2World {
            pass: crate::submissions::Q2WorldPass::Texture,
            atlas: input.q2_fragment_atlas.clone(),
            lights: Rc::new(lights),
            world_positions: positions,
            normals,
            shade_scale: None,
        }
    }

    /// `WorldScene.q2SkyOperations` in `render/scene/world.ts`: Q2 sky
    /// image faces at depth range [1, 1].
    fn legacy_q2_sky_operations(
        &self,
        surface: &WorldSurface,
        input: &WorldViewInput,
        model: Option<&ViewModelTransform>,
    ) -> Result<Vec<RenderOperation>, String> {
        let sky = match (&input.source_sky, &input.q2_sky) {
            (Some(sky), _) => sky.clone(),
            (None, Some(sky)) => sky.clone(),
            (None, None) => Q2SkyView {
                images: self.q2_sky_images.clone(),
                rotation: 0.0,
                auto_rotate: false,
                axis: Vec3f64 { x: 0.0, y: 0.0, z: 1.0 },
            },
        };
        let project = self.sky_project(input, model);
        let mut operations = vec![RenderOperation::DepthRange { range: [1.0, 1.0] }];
        operations.extend(q2_sky_sides(&surface.geometry, f64_vec_of(input.camera.origin), &sky, input.time, &project)?);
        operations.push(RenderOperation::DepthRange { range: input.depth_range });
        Ok(operations)
    }

    fn sky_project(
        &self,
        input: &WorldViewInput,
        model: Option<&ViewModelTransform>,
    ) -> Box<dyn Fn(Vec3f64) -> Vec4> {
        if input.world_space_batches && matches!(input.camera.clip, ClipKind::None) {
            let _ = model;
            Box::new(|point: Vec3f64| {
                let world = f32_vec_of(point);
                Vec4 { x: world.x, y: world.y, z: world.z, w: 1.0 }
            })
        } else {
            let projector = create_view_projector(&input.camera, model).expect("sky projector");
            Box::new(move |point: Vec3f64| projector.point(f32_vec_of(point)))
        }
    }

    /// `WorldScene.skyOperations` in `render/scene/world.ts`: Q3
    /// compiled-sky box faces from the outer images plus the cloud
    /// geometry passes at depth range [1, 1]. With a source sky the
    /// Q2 image path runs instead.
    fn sky_operations(
        &self,
        surface: &WorldSurface,
        input: &WorldViewInput,
        compiled: &CompiledMaterial,
        model: Option<&ViewModelTransform>,
        order: Option<SourceSurfaceOrder>,
    ) -> Result<Vec<SceneOperation>, String> {
        let group_order = match order {
            None => SceneGroupOrder::Compiled {
                material: compiled_facet(compiled),
            },
            Some(order) => {
                let Some(material) = self.selected_material(surface) else {
                    return Err("Source world surface lost its shader".to_string());
                };
                SceneGroupOrder::Source {
                    material: material.clone(),
                    source: order,
                }
            }
        };
        let operations = if input.source_sky.is_some() || input.q2_sky.is_some() {
            self.legacy_q2_sky_operations(surface, input, model)?
        } else {
            let origin = input.camera.origin;
            let origin_f64 = f64_vec_of(origin);
            let far = (2048.0f64).max(f64::from(far_clip(origin, &self.bounds)));
            let built = {
                let mut builder = self.sky_builder.borrow_mut();
                builder.clip(std::slice::from_ref(&surface.geometry), origin_f64);
                builder.build(origin_f64, far)
            };
            let project = self.sky_project(input, model);
            let mut operations = vec![RenderOperation::DepthRange { range: [1.0, 1.0] }];
            if let Some(sky) = &compiled.registered.sky {
                if let Some(outer) = &sky.outer {
                    for face in &built.r#box {
                        let name = sky_face_name(face.face)
                            .ok_or_else(|| "Sky face is outside the cube".to_string())?;
                        let image = outer.image(name);
                        let strips: Vec<Vec<crate::submissions::SkyStripVertex>> = face
                            .strips
                            .iter()
                            .map(|strip| {
                                strip
                                    .iter()
                                    .map(|index| {
                                        let vertex = face
                                            .geometry
                                            .vertices
                                            .get(*index as usize)
                                            .ok_or_else(|| "Sky face vertex is outside its geometry".to_string())?;
                                        Ok(crate::submissions::SkyStripVertex {
                                            position: project(vertex.position),
                                            tex_coord: Vec2 {
                                                x: vertex.tex_coord.x as f32,
                                                y: vertex.tex_coord.y as f32,
                                            },
                                        })
                                    })
                                    .collect::<Result<_, String>>()
                            })
                            .collect::<Result<_, String>>()?;
                        operations.push(RenderOperation::SkySide {
                            image: RendererImage { ordinal: image.ordinal as u32 },
                            color: Vec4 {
                                x: input.identity_light as f32,
                                y: input.identity_light as f32,
                                z: input.identity_light as f32,
                                w: 1.0,
                            },
                            strips,
                        });
                    }
                }
            }
            if !built.clouds.indices.is_empty() {
                let batches = self.cloud_batches(surface, compiled, &built.clouds, input, model)?;
                operations.push(RenderOperation::Draw { batches });
            }
            operations.push(RenderOperation::DepthRange { range: input.depth_range });
            operations
        };
        Ok(vec![SceneOperation::Group(
            crate::submissions::SceneGroup { order: group_order, operations },
        )])
    }

    fn cloud_batches(
        &self,
        surface: &WorldSurface,
        compiled: &CompiledMaterial,
        clouds: &MaterialGeometry,
        input: &WorldViewInput,
        model: Option<&ViewModelTransform>,
    ) -> Result<Vec<DrawBatch>, String> {
        let projector = create_view_projector(&input.camera, model)?;
        let project = |point: Vec3f64| projector_point(&projector, point);
        let context = self.q3_base_context(surface, input, model, [1.0, 1.0], &project)?;
        Ok(prepare_material_batches(compiled, clouds, &context)
            .into_iter()
            .map(|batch| legacy_batch_to_draw_batch(batch, false))
            .collect())
    }

    /// Shared `MaterialDrawContext` for Q3 shader passes and sky clouds
    /// (`WorldScene.materialContext` + `shaderOperations` context in
    /// `render/scene/world.ts`, without fog volumes / fragment lightmaps).
    fn q3_base_context<'a>(
        &'a self,
        surface: &WorldSurface,
        input: &WorldViewInput,
        model: Option<&ViewModelTransform>,
        depth_range: [f64; 2],
        project: &'a dyn Fn(Vec3f64) -> Vec4f64,
    ) -> Result<MaterialDrawContext<'a>, String> {
        let mirror = matches!(&input.camera.clip, ClipKind::Portal { mirror: true, .. });
        let source_origin = f64_vec_of(input.camera.origin);
        let local_origin = match model {
            None => source_origin,
            Some(model) => f64_vec_of(local_point(input.camera.origin, model)?),
        };
        Ok(MaterialDrawContext {
            time: input.time,
            time_offset: self.remap(surface).map(|remap| remap.time_offset).unwrap_or(0.0),
            refdef_time: (input.time * 1000.0).trunc(),
            shader_tex_coord: Vec2f64 { x: 0.0, y: 0.0 },
            deform_view: DeformView {
                axis: deform_axis_of(&input.camera.axis),
                mirror,
                entity_axis: model.map(|model| deform_axis_of(&model.axis)),
                non_normalized_axis: None,
            },
            projection_shadow: None,
            render_text: input.render_text.clone(),
            noise: &self.noise,
            identity_light: input.identity_light,
            entity_rgba: input.entity_rgba,
            lighting: None,
            view_origin: source_origin,
            local_view_origin: local_origin,
            dynamic_lights: None,
            dynamic_light_batches: None,
            model_lighting: None,
            lightmap_lighting: None,
            depth_range,
            polygon_offset: Some((-1.0, -2.0)),
            q1_fog: None,
            fog: None,
            project,
        })
    }

    /// `WorldScene.prepareViews` in `render/scene/world.ts`: source Q3
    /// allows a single portal child. Every split seat starts its own search.
    /// The child runs `visibleWorld` under its own camera from the retained
    /// map (`WorldScene.map` in TS, `self.visibility` here), with the
    /// child's `pvsOrigin` and cleared visible areas; scenes without a
    /// retained map (prepared-input form) reuse the parent set.
    pub fn prepare_views(
        &self,
        input: &WorldViewInput,
        portals: &[PortalEntity],
        admission: Option<&mut WorldSurfaceAdmission>,
    ) -> Result<Vec<PreparedWorldView>, String> {
        if input.no_world_model {
            return Ok(vec![self.prepare_view(input, admission)?]);
        }
        let mut result: Vec<PreparedWorldView> = Vec::new();
        if matches!(input.camera.clip, ClipKind::None) && !portals.is_empty() {
            let visible: Vec<&WorldSurface> = input
                .visible_surfaces
                .iter()
                .filter_map(|index| self.surfaces.iter().find(|surface| surface.index == *index))
                .collect();
            for surface in visible {
                let portal = self.portal_candidate(surface, input, portals)?;
                let Some(child) = portal else { continue };
                let mut child_input = input.clone();
                child_input.trailing_operations = Vec::new();
                if let Some(visibility) = &self.visibility {
                    let child_visibility = visible_world(
                        visibility,
                        &child.camera,
                        &VisibilityOptions {
                            pvs_origin: Some(child.pvs_origin),
                            no_vis: false,
                            no_cull: input.no_cull,
                            visible_areas: None,
                            secondary_cluster: None,
                            q3_lights: input.q3_lights.clone(),
                        },
                    )?;
                    child_input.visible_surfaces = child_visibility.surfaces;
                    child_input.surface_masks = child_visibility
                        .surface_dlight_masks
                        .into_iter()
                        .collect();
                }
                child_input.camera = child.camera;
                let mut child_admission = if input.source_view.is_some() {
                    Some(create_world_surface_admission())
                } else {
                    None
                };
                result.push(self.prepare_view(&child_input, child_admission.as_mut())?);
                break;
            }
        }
        result.push(self.prepare_view(input, admission)?);
        Ok(result)
    }

    fn portal_candidate(
        &self,
        surface: &WorldSurface,
        input: &WorldViewInput,
        portals: &[PortalEntity],
    ) -> Result<Option<crate::portal::PortalCamera>, String> {
        let Some(plane) = surface.plane else { return Ok(None) };
        let (sort, portal_range) = match &surface.kind {
            WorldSurfaceKind::Q3 { compiled, .. } => (compiled.finished.sort as f64, compiled.material.portal_range),
            WorldSurfaceKind::Legacy { .. } => {
                let Some(material) = self.selected_material(surface) else { return Ok(None) };
                (material.finished_sort, 0.0)
            }
        };
        if sort != 1.0 {
            return Ok(None);
        }
        let milliseconds = (input.time * 1000.0) as f32;
        let Some(child) = portal_camera(&plane, portals, &input.camera, milliseconds, None)? else {
            return Ok(None);
        };
        let vertices: Vec<PortalVertex> = surface
            .geometry
            .vertices
            .iter()
            .map(|vertex| PortalVertex {
                position: f32_vec_of(vertex.position),
                normal: f32_vec_of(vertex.normal),
            })
            .collect();
        let indices: Vec<usize> = surface
            .geometry
            .indices
            .iter()
            .map(|index| *index as usize)
            .collect();
        if portal_surface_offscreen(&vertices, &indices, &input.camera, portal_range as f32, child.mirror)? {
            return Ok(None);
        }
        Ok(Some(child))
    }

    /// `WorldScene.shadowModel` in `render/scene/world.ts`: brush models
    /// use their real transformed, deformed surfaces.
    pub fn shadow_model(
        &self,
        model: usize,
        transform: &ViewModelTransform,
        input: &WorldViewInput,
    ) -> Result<ShadowCaster, String> {
        let range = model_face_range(&self.model_ranges, model)?;
        let meshes = self.shadow_meshes(range, transform, input, true)?;
        Ok(shadow_caster(transform.origin, meshes))
    }

    /// `WorldScene.prepareShadows` in `render/scene/world.ts`: world
    /// meshes are prepared once before color/model submission; the
    /// static world is cached across frames until the material
    /// generation changes.
    pub fn prepare_shadows(
        &self,
        images: &crate::resources::SceneImageRegistry,
        lights: &[SceneLight],
        input: &WorldViewInput,
        casters: &[ShadowCaster],
        options: &ShadowAtlasOptions,
    ) -> Result<PreparedShadows, String> {
        if self.remap_generation.get() != self.static_shadow_world.borrow().as_ref().map(|cache| cache.generation).unwrap_or(u64::MAX) {
            *self.static_shadow_world.borrow_mut() = None;
        }
        let range = self.worldspawn_range();
        let needs_world = options.enabled
            && lights.iter().any(|light| match light.profile {
                SceneLightProfile::Q2 { cone, shadow, .. } => {
                    light.radius > 0.0 && (cone.is_some() || matches!(shadow, Q2SceneShadow::Cast { .. }))
                }
                _ => false,
            });
        *self.shadow_meshes_vec.borrow_mut() = None;
        if needs_world {
            let cached_ok = self.static_shadow_world.borrow().as_ref().is_some_and(|cache| {
                cache.first == range.first
                    && cache.count == range.count
                    && cache.generation == self.remap_generation.get()
            });
            if !cached_ok {
                *self.static_shadow_world.borrow_mut() = None;
                let mut static_world = true;
                let mut meshes: Vec<ShadowMesh> = Vec::new();
                for offset in 0..range.count {
                    let surface = self
                        .surfaces
                        .iter()
                        .find(|surface| surface.index == range.first + offset);
                    let Some(surface) = surface else { continue };
                    if let WorldSurfaceKind::Q3 { compiled, .. } = &surface.kind {
                        if !compiled.material.deformations.is_empty() {
                            static_world = false;
                        }
                    }
                    if let Some(geometry) = self.shadow_geometry(surface, input, false)? {
                        meshes.push(ShadowMesh {
                            positions: geometry
                                .vertices
                                .iter()
                                .map(|vertex| f32_vec_of(vertex.position))
                                .collect(),
                            indices: geometry
                                .indices
                                .iter()
                                .map(|index| *index as u32)
                                .collect(),
                        });
                    }
                }
                if static_world {
                    let world = StaticShadowWorld::new(meshes);
                    *self.static_shadow_world.borrow_mut() = Some(StaticShadowCache {
                        first: range.first,
                        count: range.count,
                        generation: self.remap_generation.get(),
                        world,
                    });
                } else {
                    *self.shadow_meshes_vec.borrow_mut() = Some(meshes);
                }
            }
        }
        let mut all_casters: Vec<ShadowCaster> = casters.to_vec();
        for inline in &input.inline_models {
            if inline.casts_shadow {
                all_casters.push(self.shadow_model(inline.model, &inline.transform, input)?);
            }
        }
        {
            let mut scene = self.shadow_scene.borrow_mut();
            if scene.is_none() {
                *scene = Some(Q2ShadowScene::new(images));
            }
            let scene = scene.as_mut().expect("shadow scene");
            let prepared = if needs_world {
                let cache = self.static_shadow_world.borrow();
                if let Some(cache) = cache.as_ref() {
                    scene.prepare(images, lights, &ShadowWorldInput::World(&cache.world), &all_casters, options)?
                } else if let Some(meshes) = self.shadow_meshes_vec.borrow().as_ref() {
                    scene.prepare(images, lights, &ShadowWorldInput::Meshes(meshes), &all_casters, options)?
                } else {
                    scene.prepare(images, lights, &ShadowWorldInput::Meshes(&[]), &all_casters, options)?
                }
            } else {
                scene.prepare(images, lights, &ShadowWorldInput::Meshes(&[]), &all_casters, options)?
            };
            Ok(prepared)
        }
    }

    fn shadow_meshes(
        &self,
        range: crate::world::ModelFaceRange,
        transform: &ViewModelTransform,
        input: &WorldViewInput,
        entity: bool,
    ) -> Result<Vec<ShadowMesh>, String> {
        let mut meshes: Vec<ShadowMesh> = Vec::new();
        for offset in 0..range.count {
            let surface = self
                .surfaces
                .iter()
                .find(|surface| surface.index == range.first + offset);
            let Some(surface) = surface else { continue };
            if let Some(geometry) = self.shadow_geometry(surface, input, entity)? {
                let positions: Vec<Vec3> = geometry
                    .vertices
                    .iter()
                    .map(|vertex| world_point(f32_vec_of(vertex.position), transform).unwrap_or(Vec3 { x: 0.0, y: 0.0, z: 0.0 }))
                    .collect();
                meshes.push(ShadowMesh {
                    positions,
                    indices: geometry.indices.iter().map(|index| *index as u32).collect(),
                });
            }
        }
        Ok(meshes)
    }

    fn shadow_geometry(
        &self,
        surface: &WorldSurface,
        input: &WorldViewInput,
        entity: bool,
    ) -> Result<Option<MaterialGeometry>, String> {
        if let WorldSurfaceKind::Q3 { compiled, flare, .. } = &surface.kind {
            if *flare {
                return Ok(None);
            }
            let mirror = matches!(&input.camera.clip, ClipKind::Portal { mirror: true, .. });
            let deform_view = DeformView {
                axis: deform_axis_of(&input.camera.axis),
                mirror,
                entity_axis: None,
                non_normalized_axis: None,
            };
            let time_offset = self.remap(surface).map(|remap| remap.time_offset).unwrap_or(0.0);
            return shadow_material_geometry(
                compiled,
                &surface.geometry,
                &deform_view,
                input.time,
                time_offset,
                (input.time * 1000.0).trunc(),
                &input.render_text,
                &self.noise,
                None,
            );
        }
        let WorldSurfaceKind::Legacy { material, .. } = &surface.kind else {
            return Ok(None);
        };
        if material.is_q1() {
            let surface_kind = material.q1_surface().unwrap_or(Q1SurfaceKind::Ordinary);
            if (surface_kind != Q1SurfaceKind::Ordinary && surface_kind != Q1SurfaceKind::Fence)
                || material.alpha() < 1.0
            {
                return Ok(None);
            }
            return Ok(Some(surface.geometry.clone()));
        }
        let flags = to_int32(material.q2_flags());
        if (flags & (4 | 8 | 128)) != 0 || (entity && (flags & (16 | 32)) != 0) {
            return Ok(None);
        }
        Ok(Some(surface.geometry.clone()))
    }

    #[allow(clippy::too_many_arguments)]
    fn q3_operations(
        &self,
        surface: &WorldSurface,
        input: &WorldViewInput,
        compiled: &CompiledMaterial,
        flare: bool,
        skip: bool,
        model: Option<&ViewModelTransform>,
        effective_lights: Option<&[DynamicLight]>,
        mask: i32,
        order: Option<SourceSurfaceOrder>,
    ) -> Result<Vec<SceneOperation>, String> {
        if flare || skip {
            return match order {
                None => Ok(Vec::new()),
                Some(order) => {
                    let Some(material) = self.selected_material(surface) else {
                        return Err("Source world surface lost its shader".to_string());
                    };
                    Ok(vec![SceneOperation::Group(source_draw_group(
                        material.clone(),
                        order,
                        Vec::new(),
                    )? )])
                }
            };
        }
        if compiled.material.surface_parameters.iter().any(|flag| flag == "nodraw") {
            return match order {
                None => Ok(Vec::new()),
                Some(order) => {
                    let Some(material) = self.selected_material(surface) else {
                        return Err("Source world surface lost its shader".to_string());
                    };
                    Ok(vec![SceneOperation::Group(source_draw_group(
                        material.clone(),
                        order,
                        Vec::new(),
                    )? )])
                }
            };
        }
        if input.q3_lights.len() > 32 {
            return Err("Q3 projected lighting supports the source 32-light mask".to_string());
        }
        if compiled.finished.iterator.kind == MaterialIteratorKind::Sky {
            return self.sky_operations(surface, input, compiled, model, order);
        }
        let own_lights: Vec<DynamicLight> = match effective_lights {
            Some(lights) => lights.to_vec(),
            None => input.q3_lights.clone(),
        };
        let lights = own_lights.as_slice();
        let scale = match model {
            None => 1.0,
            Some(model) => model_scale(model)?,
        };
        let projector = create_view_projector(&input.camera, model)?;
        let mirror = matches!(&input.camera.clip, ClipKind::Portal { mirror: true, .. });
        let projector = Rc::new(projector);
        let project = {
            let projector = projector.clone();
            move |point: Vec3f64| projector_point(&projector, point)
        };
        let dlight_image = self.dlight_image;
        let cull = compiled.material.cull;
        let dlight_material = dlight_material_of(compiled);
        let receives = crate::materials::dlight::receives_projected_dlights(&dlight_material);
        let dyn_project = {
            let projector = projector.clone();
            move |point: Vec3f64| projector_point(&projector, point)
        };
        let dyn_lights = |geometry: &MaterialGeometry| -> Vec<LegacyDrawBatch> {
            if !receives || mask == 0 {
                return Vec::new();
            }
            crate::materials::dlight::project_dlight_texture(
                geometry,
                mask as f64,
                lights,
                dlight_image,
                &dyn_project,
                cull,
            )
        };
        let mut context = self.q3_base_context(surface, input, model, input.depth_range, &project)?;
        context.dynamic_light_batches = Some(&dyn_lights);
        let mut batches: Vec<DrawBatch> = prepare_material_batches(compiled, &surface.geometry, &context)
            .into_iter()
            .map(|batch| legacy_batch_to_draw_batch(batch, false))
            .collect();
        let mirrored = model.is_some_and(|model| scale < 0.0);
        if mirror != mirrored {
            for batch in &mut batches {
                batch.state.cull = match batch.state.cull {
                    crate::submissions::CullMode::None => crate::submissions::CullMode::None,
                    crate::submissions::CullMode::Front => crate::submissions::CullMode::Back,
                    crate::submissions::CullMode::Back => crate::submissions::CullMode::Front,
                };
            }
        }
        let group = match order {
            None => SceneOperation::Group(compiled_draw_group(compiled_facet(compiled), batches)),
            Some(order) => {
                let Some(material) = self.selected_material(surface) else {
                    return Err("Source world surface lost its shader".to_string());
                };
                SceneOperation::Group(source_draw_group(material.clone(), order, batches)?)
            }
        };
        Ok(vec![group])
    }

    /// `WorldScene.prepareView` in `render/scene/world.ts`:
    /// worldspawn + inline brush models + trailing operations, with
    /// translucent deferral, scene finishing, and fog.
    pub fn prepare_view(
        &self,
        input: &WorldViewInput,
        admission: Option<&mut WorldSurfaceAdmission>,
    ) -> Result<PreparedWorldView, String> {
        let mut admission = admission;
        let visibility_surfaces: Vec<usize> = if input.no_world_model {
            Vec::new()
        } else {
            input.visible_surfaces.clone()
        };
        // Legacy sequence groups keep insertion order downstream, so
        // translucent world/brush surfaces defer until opaque model
        // and entity submission is complete; trailing (entity/model)
        // operations are submitted unsplit, before the deferred set
        // (`prepareView` in `render/scene/world.ts`).
        let mut operations: Vec<SceneOperation> = Vec::new();
        let mut deferred: Vec<SceneOperation> = Vec::new();
        submit_split(
            self.prepare_world_operations(input, admission.as_deref_mut())?,
            &mut operations,
            &mut deferred,
        );
        for model in &input.inline_models {
            // `WorldScene.prepareView` inline child input in
            // `render/scene/world.ts`: per-model animation/entity
            // overrides over the shared view input.
            let mut child = input.clone();
            child.animation_frame = model.animation_frame;
            child.alternate_animation = model.alternate_animation;
            if let Some(entity_rgba) = model.entity_rgba {
                child.entity_rgba = entity_rgba;
            }
            submit_split(
                self.prepare_model(
                    &child,
                    model.model,
                    &model.transform,
                    model.entity,
                    admission.as_deref_mut(),
                )?,
                &mut operations,
                &mut deferred,
            );
        }
        operations.extend(input.trailing_operations.iter().cloned());
        operations.extend(deferred);
        self.build_view(input, operations, visibility_surfaces)
    }

    /// `WorldScene.visibleFor` in `render/scene/world.ts`: the cached
    /// traversal for this admission, computed once from the retained
    /// map (`from_decoded` scenes) over the `visible_world` seam.
    /// Prepared-input scenes hold no map, so the caller's visible
    /// set/masks are the traversal.
    pub fn visible_for(
        &self,
        input: &WorldViewInput,
        admission: &mut SceneAdmission,
    ) -> Result<VisibleWorld, String> {
        if let Some(known) = admission.world_visibility.get(&self.world_id) {
            return Ok(known.clone());
        }
        let visibility = match &self.visibility {
            Some(world) => visible_world(
                world,
                &input.camera,
                &VisibilityOptions {
                    pvs_origin: None,
                    no_vis: false,
                    no_cull: input.no_cull,
                    visible_areas: None,
                    secondary_cluster: None,
                    q3_lights: input.q3_lights.clone(),
                },
            )?,
            None => VisibleWorld {
                leaf: -1,
                leaves: Vec::new(),
                surfaces: input.visible_surfaces.clone(),
                surface_dlight_masks: input.surface_masks.clone(),
            },
        };
        admission
            .world_visibility
            .insert(self.world_id, visibility.clone());
        Ok(visibility)
    }

    fn admitted_input(
        &self,
        input: &WorldViewInput,
        admission: &SceneAdmission,
        visibility: &VisibleWorld,
    ) -> WorldViewInput {
        let mut effective = input.clone();
        effective.source_view = Some(admission.view.clone());
        effective.visible_surfaces = visibility.surfaces.clone();
        effective.surface_masks = visibility.surface_dlight_masks.clone();
        effective
    }

    /// `WorldScene.prepareWorldOperations` under an admission in
    /// `render/scene/world.ts`: world surfaces are admitted before
    /// polygons and refentities in this view, and the prepared
    /// operations are cached on the admission so the view pass reuses
    /// them instead of re-emitting (repeat calls return the cache).
    pub fn prepare_world_operations_admitted(
        &self,
        input: &WorldViewInput,
        admission: &mut SceneAdmission,
    ) -> Result<Vec<SceneOperation>, String> {
        if input.no_world_model {
            return Ok(Vec::new());
        }
        if let Some(cached) = admission.world_operations.get(&self.world_id) {
            return Ok(cached.clone());
        }
        let visibility = self.visible_for(input, admission)?;
        let effective = self.admitted_input(input, admission, &visibility);
        let operations =
            self.prepare_world_operations(&effective, Some(&mut admission.surfaces))?;
        admission
            .world_operations
            .insert(self.world_id, operations.clone());
        Ok(operations)
    }

    /// `WorldScene.prepareModel` under an admission in
    /// `render/scene/world.ts`: brush surfaces already admitted by the
    /// world pass are skipped, and surfaces order against the
    /// admission view.
    pub fn prepare_model_admitted(
        &self,
        input: &WorldViewInput,
        model: usize,
        transform: &ViewModelTransform,
        entity: SourceEntityOrder,
        admission: &mut SceneAdmission,
    ) -> Result<Vec<SceneOperation>, String> {
        let mut effective = input.clone();
        effective.source_view = Some(admission.view.clone());
        self.prepare_model(
            &effective,
            model,
            transform,
            entity,
            Some(&mut admission.surfaces),
        )
    }

    /// `WorldScene.prepareView` under an admission in
    /// `render/scene/world.ts`: one accepted view shares its
    /// traversal, world operations, and surface admissions across the
    /// world, inline-model, and entity passes.
    pub fn prepare_view_admitted(
        &self,
        input: &WorldViewInput,
        admission: &mut SceneAdmission,
    ) -> Result<PreparedWorldView, String> {
        let visibility = if input.no_world_model {
            VisibleWorld {
                leaf: -1,
                leaves: Vec::new(),
                surfaces: Vec::new(),
                surface_dlight_masks: HashMap::new(),
            }
        } else {
            self.visible_for(input, admission)?
        };
        let mut operations: Vec<SceneOperation> = Vec::new();
        let mut deferred: Vec<SceneOperation> = Vec::new();
        submit_split(
            self.prepare_world_operations_admitted(input, admission)?,
            &mut operations,
            &mut deferred,
        );
        for model in &input.inline_models {
            let mut child = input.clone();
            child.animation_frame = model.animation_frame;
            child.alternate_animation = model.alternate_animation;
            if let Some(entity_rgba) = model.entity_rgba {
                child.entity_rgba = entity_rgba;
            }
            submit_split(
                self.prepare_model_admitted(
                    &child,
                    model.model,
                    &model.transform,
                    model.entity,
                    admission,
                )?,
                &mut operations,
                &mut deferred,
            );
        }
        operations.extend(input.trailing_operations.iter().cloned());
        operations.extend(deferred);
        self.build_view(input, operations, visibility.surfaces)
    }

    /// `prepareView` finish leg in `render/scene/world.ts`: Q2 fog
    /// joins before finishing, the shadow-finish quad follows the
    /// sorted draw list when stencil volumes were drawn, then Q1 fog
    /// and batch merging run over the finished operations.
    fn build_view(
        &self,
        input: &WorldViewInput,
        mut scene_operations: Vec<SceneOperation>,
        visibility_surfaces: Vec<usize>,
    ) -> Result<PreparedWorldView, String> {
        if !input.no_world_model {
            if let Some(fog) = input.q2_fog {
                scene_operations.push(SceneOperation::Operation(RenderOperation::Q2Fog {
                    camera: submissions_camera_of(&input.camera),
                    fog,
                    far_depth: 1.0 - 1e-6,
                    sky_drawn: self.sky_drawn(&visibility_surfaces),
                }));
            }
        }
        let sorted = finish_scene_operations(&scene_operations)?;
        // RB_ShadowFinish runs once after the whole draw list, and
        // only where stencil volumes were drawn.
        let finished = if input.model_shadows == Some(2)
            && sorted
                .iter()
                .any(|operation| matches!(operation, RenderOperation::ShadowVolume(_)))
        {
            let mut finished = sorted;
            finished.push(RenderOperation::ShadowFinish {
                positions: shadow_finish_quad(&input.camera.projection),
                white_image: input.white_image,
            });
            finished
        } else {
            sorted
        };
        let fogged = fog_scene_operations(
            &finished,
            if input.no_world_model { None } else { input.q1_fog },
        );
        let operations = merge_draw_operations(&fogged);
        Ok(PreparedWorldView {
            scene_operations,
            operations,
            view_projection: view_projection_matrix(&input.camera),
            clip_plane: portal_clip_plane(&input.camera),
            visibility_surfaces,
            stencil_clear: input.model_shadows == Some(2),
        })
    }

    /// `skyDrawn` in `prepareView` (`render/scene/world.ts`): any
    /// *visible* surface draws sky (shader sky iterator, or the legacy
    /// Q2 sky flag on shader-less surfaces).
    fn sky_drawn(&self, visible: &[usize]) -> bool {
        visible.iter().any(|index| {
            let Some(surface) = self.surfaces.iter().find(|surface| surface.index == *index)
            else {
                return false;
            };
            match &surface.kind {
                WorldSurfaceKind::Legacy { material, .. } => legacy_sky(material),
                WorldSurfaceKind::Q3 { compiled, .. } => {
                    compiled.finished.iterator.kind == MaterialIteratorKind::Sky
                }
            }
        })
    }

    /// `WorldScene.fromDecoded` live layer: builds prepared surfaces from
    /// the `DecodedWorld` contract (Q1/Q2 fan-triangulated brush faces,
    /// Q3 shader surfaces with implicit compiled materials). Real geometry
    /// from the codec map; texture/shader loading remains caller-supplied
    /// via `raw_remap_bindings` / `publish_raw_remap`. The BSP traversal
    /// input (`WorldScene.map`) is retained for portal-child visibility
    /// recompute.
    pub fn from_decoded(world: &DecodedWorld) -> WorldScene {
        let mut scene = match world {
            DecodedWorld::Q1(geometry) => Self::from_decoded_q1(geometry),
            DecodedWorld::Q2(geometry) => Self::from_decoded_q2(geometry),
            DecodedWorld::Q3(geometry) => Self::from_decoded_q3(geometry),
        };
        scene.visibility = Some(visibility_world_from_decoded(world));
        scene
    }

    /// Q1 brush-face surfaces from `Q1WorldGeometryFull`.
    pub fn from_decoded_q1(geometry: &Q1WorldGeometryFull) -> WorldScene {
        let mut surfaces = Vec::new();
        for (index, face) in geometry.faces.iter().enumerate() {
            if let Ok(built) = q1_face_geometry(geometry, face, index) {
                let material = crate::materials::legacy::create_q1_material(
                    &format!("textures/face-{index}"),
                    RendererImage { ordinal: 0 },
                    SurfaceLighting::Unlit,
                    None,
                    Vec::new(),
                    Vec::new(),
                );
                let legacy = LegacyMaterial::Q1(material);
                let plane = geometry
                    .planes
                    .get(face.plane as usize)
                    .map(|plane| plane.plane);
                surfaces.push(WorldSurface::legacy(
                    index,
                    format!("textures/face-{index}"),
                    plane,
                    built,
                    legacy,
                    None,
                    None,
                ));
            }
        }
        let ranges = if geometry.models.is_empty() {
            vec![ModelFaceRange {
                first: 0,
                count: surfaces.len(),
            }]
        } else {
            geometry
                .models
                .iter()
                .map(|model| ModelFaceRange {
                    first: model.faces.first as usize,
                    count: model.faces.count as usize,
                })
                .collect()
        };
        Self::with_surfaces(
            surfaces,
            ranges,
            Vec::new(),
            0,
            RendererImage { ordinal: 0 },
            RendererImage { ordinal: 0 },
        )
    }

    /// Q2 brush-face surfaces from `Q2WorldGeometryFull`.
    pub fn from_decoded_q2(geometry: &Q2WorldGeometryFull) -> WorldScene {
        let mut surfaces = Vec::new();
        for (index, face) in geometry.faces.iter().enumerate() {
            if let Ok(built) = q2_face_geometry(geometry, face, index) {
                let material = crate::materials::legacy::create_q2_material(
                    &format!("textures/face-{index}"),
                    vec![RendererImage { ordinal: 0 }],
                    SurfaceLighting::Unlit,
                    32.0,
                    "",
                );
                let legacy = LegacyMaterial::Q2(material);
                let plane = geometry
                    .planes
                    .get(face.plane as usize)
                    .map(|plane| plane.plane);
                surfaces.push(WorldSurface::legacy(
                    index,
                    format!("textures/face-{index}"),
                    plane,
                    built,
                    legacy,
                    None,
                    None,
                ));
            }
        }
        let ranges = if geometry.models.is_empty() {
            vec![ModelFaceRange {
                first: 0,
                count: surfaces.len(),
            }]
        } else {
            geometry
                .models
                .iter()
                .map(|model| ModelFaceRange {
                    first: model.faces.first as usize,
                    count: model.faces.count as usize,
                })
                .collect()
        };
        Self::with_surfaces(
            surfaces,
            ranges,
            Vec::new(),
            0,
            RendererImage { ordinal: 0 },
            RendererImage { ordinal: 0 },
        )
    }

    /// Q3 shader surfaces from `Q3WorldGeometryFull` with implicit
    /// compiled materials (white stage) so the established `prepare_*`
    /// emission path drives real geometry.
    pub fn from_decoded_q3(geometry: &Q3WorldGeometryFull) -> WorldScene {
        let mut surfaces = Vec::new();
        for (index, surface) in geometry.surfaces.iter().enumerate() {
            let geometry_out = q3_surface_geometry(geometry, surface);
            let shader_name = geometry
                .shaders
                .get(surface.shader as usize)
                .map(|shader| shader.name.clone())
                .unwrap_or_else(|| format!("textures/q3-{index}"));
            // Sky surfaces are compiled by the caller's shader scripts;
            // the implicit material is a plain opaque stage and never a
            // sky iterator, so they take the regular emission path.
            let compiled = q3_implicit_material(&shader_name, index as u64);
            let plane = if surface.vertices.count >= 3 && surface.indices.count >= 3 {
                q3_surface_plane(geometry, surface)
            } else {
                None
            };
            let kind = match surface.kind {
                quake_contracts::scene::Q3BspSurfaceKind::Flare => {
                    Q3BspSurfaceKind::Flare
                }
                quake_contracts::scene::Q3BspSurfaceKind::Patch => {
                    Q3BspSurfaceKind::Patch
                }
                quake_contracts::scene::Q3BspSurfaceKind::Triangles => {
                    Q3BspSurfaceKind::Triangles
                }
                quake_contracts::scene::Q3BspSurfaceKind::Planar => {
                    Q3BspSurfaceKind::Planar
                }
            };
            let skip = kind == Q3BspSurfaceKind::Patch && false;
            surfaces.push(WorldSurface::q3(
                index,
                shader_name,
                plane,
                geometry_out,
                compiled,
                None,
                surface.fog,
                kind,
                false,
                skip,
            ));
        }
        let ranges = if geometry.models.is_empty() {
            vec![ModelFaceRange {
                first: 0,
                count: surfaces.len(),
            }]
        } else {
            geometry
                .models
                .iter()
                .map(|model| ModelFaceRange {
                    first: model.surfaces.first as usize,
                    count: model.surfaces.count as usize,
                })
                .collect()
        };
        Self::with_surfaces(
            surfaces,
            ranges,
            Vec::new(),
            0,
            RendererImage { ordinal: 0 },
            RendererImage { ordinal: 0 },
        )
    }

    /// Scene-entity prepare pipeline (`render/scene/models/prepare.ts`
    /// -> `render/scene/models/renderer.ts` -> `SceneOperation`):
    /// wires `SceneEntity`/`DecodedModel` through the existing
    /// `prepare_scene_entity` + `draw_groups` kernels into world-view
    /// emission. Real projection via the renderer's view projector.
    pub fn prepare_entity_operations(
        renderer: &crate::models_renderer::SceneModelRenderer,
        entity: &crate::models_prepare::SceneEntity,
        input: &crate::models_renderer::ModelViewInput,
        options: &crate::models_prepare::ModelSourceOptions,
    ) -> Result<Vec<SceneOperation>, String> {
        let prepared = renderer.prepare(entity, input, options)?;
        let groups = prepared_model_groups_execution(renderer, &prepared, input)?;
        Ok(groups.into_iter().map(SceneOperation::Group).collect())
    }
}

/// `WorldViewInput` slice the model renderer reads, built from the
/// world view input so one accepted view drives world and entity
/// preparation with the same camera, time, styles, and lights.
pub fn model_view_input(input: &WorldViewInput) -> crate::models_renderer::ModelViewInput<'_> {
    crate::models_renderer::ModelViewInput {
        camera: input.camera.clone(),
        time: input.time,
        q1_styles: Some(&input.q1_styles),
        q2_styles: Some(&input.q2_styles),
        lights: &input.surface_lights,
        q3_lights: &input.q3_lights,
        q2_fragment_lights: if input.q2_fragment_has_lights {
            Some(&input.q2_fragment_lights)
        } else {
            None
        },
        q2_shadow_atlas: input.q2_fragment_atlas.as_deref().copied(),
        world_space_batches: input.world_space_batches,
        identity_light: Some(input.identity_light),
        model_shadows: input.model_shadows,
        no_world_model: input.no_world_model,
    }
}

/// `preparedModelGroups` execution in `render/scene/models/prepare.ts`
/// over the renderer's `draw`: culled-out models submit no colour
/// surfaces, attachments recurse, and each surface draws with the
/// options it was prepared with (`surface.options` in
/// `SceneModelRenderer.prepare`). Draw failures propagate (TS throws
/// `Model material was not preloaded`).
pub fn prepared_model_groups_execution(
    renderer: &crate::models_renderer::SceneModelRenderer,
    prepared: &crate::models_prepare::PreparedModelEntity,
    input: &crate::models_renderer::ModelViewInput,
) -> Result<Vec<crate::submissions::SceneGroup>, String> {
    fn walk(
        renderer: &crate::models_renderer::SceneModelRenderer,
        model: &crate::models_prepare::PreparedModelEntity,
        input: &crate::models_renderer::ModelViewInput,
        groups: &mut Vec<crate::submissions::SceneGroup>,
    ) -> Result<(), String> {
        if model.cull != crate::models_prepare::CullState::Out {
            for surface in &model.surfaces {
                groups.extend(renderer.draw(surface, input, &surface.options)?);
            }
        }
        for attachment in &model.attachments {
            walk(renderer, attachment, input, groups)?;
        }
        Ok(())
    }
    let mut groups = Vec::new();
    walk(renderer, prepared, input, &mut groups)?;
    Ok(groups)
}

/// `prepareSceneEntityGroups` in `render/scene/models/prepare.ts`:
/// `preparedModelGroups(prepareSceneEntity(entity, context), draw)`
/// with the renderer's draw as the material mapping.
pub fn prepare_scene_entity_groups(
    renderer: &crate::models_renderer::SceneModelRenderer,
    entity: &crate::models_prepare::SceneEntity,
    context: &crate::models_prepare::ModelPreparationContext,
    input: &crate::models_renderer::ModelViewInput,
) -> Result<Vec<crate::submissions::SceneGroup>, String> {
    let prepared = crate::models_prepare::prepare_scene_entity(entity, context)?;
    prepared_model_groups_execution(renderer, &prepared, input)
}

/// `SceneModelRenderer.prepare(entities, input, sourceOptions)` in
/// `render/scene/models/renderer.ts`: per entity, resolve its source
/// options once, fold per-vertex lighting through the renderer
/// prepare, then emit prepared model groups in entity order. The
/// result is the entity/model operation list a view submits as its
/// trailing operations (`WorldViewInput.operations` in TS).
pub fn prepare_entities_operations<'e>(
    renderer: &crate::models_renderer::SceneModelRenderer,
    entities: &[crate::models_prepare::SceneEntity<'e>],
    input: &WorldViewInput,
    options: &dyn Fn(&crate::models_prepare::SceneEntity<'e>) -> crate::models_prepare::ModelSourceOptions,
) -> Result<Vec<SceneOperation>, String> {
    let model_input = model_view_input(input);
    let mut operations = Vec::new();
    for entity in entities {
        let entity_options = options(entity);
        let prepared = renderer.prepare(entity, &model_input, &entity_options)?;
        let groups = prepared_model_groups_execution(renderer, &prepared, &model_input)?;
        operations.extend(groups.into_iter().map(SceneOperation::Group));
    }
    Ok(operations)
}

/// `SceneModelRenderer.prepareShadowCasters(entities, input, options)`
/// in `render/scene/models/renderer.ts`: shadow casters for every
/// entity (attachments included by the renderer walk), with source
/// options resolved per original entity.
pub fn prepare_entity_shadow_casters<'e>(
    renderer: &crate::models_renderer::SceneModelRenderer,
    entities: &[crate::models_prepare::SceneEntity<'e>],
    input: &WorldViewInput,
    options: &dyn Fn(&crate::models_prepare::SceneEntity<'e>) -> crate::models_prepare::ModelSourceOptions,
) -> Result<Vec<ShadowCaster>, String> {
    let model_input = model_view_input(input);
    let mut casters = Vec::new();
    for entity in entities {
        let entity_options = options(entity);
        casters.extend(renderer.prepare_shadow_casters(
            std::slice::from_ref(entity),
            &model_input,
            &entity_options,
        )?);
    }
    Ok(casters)
}

/// Fan-triangulated geometry for one Q1 brush face.
fn q1_face_geometry(
    geometry: &Q1WorldGeometryFull,
    face: &quake_contracts::scene::BspFace,
    _index: usize,
) -> Result<MaterialGeometry, String> {
    let mut points: Vec<Vec3> = Vec::new();
    for edge_index in 0..face.edges.count {
        let signed = *geometry
            .surface_edges
            .get((face.edges.first + edge_index) as usize)
            .ok_or_else(|| "Q1 face edge outside surface_edges".to_string())?;
        let edge = geometry
            .edges
            .get(signed.unsigned_abs() as usize)
            .ok_or_else(|| "Q1 face edge outside edges".to_string())?;
        let vertex_index = edge.vertices[usize::from(signed < 0)];
        let vertex = *geometry
            .vertices
            .get(vertex_index as usize)
            .ok_or_else(|| "Q1 face vertex outside vertices".to_string())?;
        points.push(vertex);
    }
    Ok(fan_geometry(&points))
}

/// Fan-triangulated geometry for one Q2 brush face.
fn q2_face_geometry(
    geometry: &Q2WorldGeometryFull,
    face: &quake_contracts::scene::BspFace,
    _index: usize,
) -> Result<MaterialGeometry, String> {
    let mut points: Vec<Vec3> = Vec::new();
    for edge_index in 0..face.edges.count {
        let signed = *geometry
            .surface_edges
            .get((face.edges.first + edge_index) as usize)
            .ok_or_else(|| "Q2 face edge outside surface_edges".to_string())?;
        let edge = geometry
            .edges
            .get(signed.unsigned_abs() as usize)
            .ok_or_else(|| "Q2 face edge outside edges".to_string())?;
        let vertex_index = edge.vertices[usize::from(signed < 0)];
        let vertex = *geometry
            .vertices
            .get(vertex_index as usize)
            .ok_or_else(|| "Q2 face vertex outside vertices".to_string())?;
        points.push(vertex);
    }
    Ok(fan_geometry(&points))
}

fn fan_geometry(points: &[Vec3]) -> MaterialGeometry {
    use crate::materials::geometry::{MaterialGeometry, MaterialVertex};
    use crate::vmath::{Vec2f64, Vec3f64 as VMath3, Vec4f64};
    let normal = if points.len() >= 3 {
        let a = points[0];
        let b = points[1];
        let c = points[2];
        let ab = Vec3 {
            x: b.x - a.x,
            y: b.y - a.y,
            z: b.z - a.z,
        };
        let ac = Vec3 {
            x: c.x - a.x,
            y: c.y - a.y,
            z: c.z - a.z,
        };
        let cross = Vec3 {
            x: ab.y * ac.z - ab.z * ac.y,
            y: ab.z * ac.x - ab.x * ac.z,
            z: ab.x * ac.y - ab.y * ac.x,
        };
        let length = (cross.x * cross.x + cross.y * cross.y + cross.z * cross.z).sqrt();
        if length == 0.0 {
            Vec3 { x: 0.0, y: 0.0, z: 1.0 }
        } else {
            Vec3 {
                x: cross.x / length,
                y: cross.y / length,
                z: cross.z / length,
            }
        }
    } else {
        Vec3 { x: 0.0, y: 0.0, z: 1.0 }
    };
    let vertices = points
        .iter()
        .map(|point| MaterialVertex {
            position: VMath3 {
                x: f64::from(point.x),
                y: f64::from(point.y),
                z: f64::from(point.z),
            },
            normal: VMath3 {
                x: f64::from(normal.x),
                y: f64::from(normal.y),
                z: f64::from(normal.z),
            },
            tex_coord: Vec2f64 { x: 0.0, y: 0.0 },
            lightmap_coord: Vec2f64 { x: 0.0, y: 0.0 },
            color: Vec4f64 {
                x: 255.0,
                y: 255.0,
                z: 255.0,
                w: 255.0,
            },
        })
        .collect();
    let indices = if points.len() < 3 {
        Vec::new()
    } else {
        let mut indices: Vec<i64> = Vec::new();
        for index in 2..points.len() {
            indices.extend([0, index as i64 - 1, index as i64]);
        }
        indices
    };
    MaterialGeometry { vertices, indices }
}

fn q3_surface_geometry(
    geometry: &Q3WorldGeometryFull,
    surface: &quake_contracts::scene::Q3BspSurfaceFull,
) -> MaterialGeometry {
    use crate::materials::geometry::{MaterialGeometry, MaterialVertex};
    use crate::vmath::{Vec2f64, Vec3f64 as VMath3, Vec4f64};
    let vertices: Vec<MaterialVertex> = geometry
        .vertices
        .iter()
        .skip(surface.vertices.first as usize)
        .take(surface.vertices.count as usize)
        .map(|vertex| MaterialVertex {
            position: VMath3 {
                x: f64::from(vertex.position.x),
                y: f64::from(vertex.position.y),
                z: f64::from(vertex.position.z),
            },
            normal: VMath3 {
                x: f64::from(vertex.normal.x),
                y: f64::from(vertex.normal.y),
                z: f64::from(vertex.normal.z),
            },
            tex_coord: Vec2f64 {
                x: f64::from(vertex.tex_coord.x),
                y: f64::from(vertex.tex_coord.y),
            },
            lightmap_coord: Vec2f64 {
                x: f64::from(vertex.lightmap_coord.x),
                y: f64::from(vertex.lightmap_coord.y),
            },
            color: Vec4f64 {
                x: f64::from(vertex.color.x),
                y: f64::from(vertex.color.y),
                z: f64::from(vertex.color.z),
                w: f64::from(vertex.color.w),
            },
        })
        .collect();
    let indices: Vec<i64> = geometry
        .indices
        .iter()
        .skip(surface.indices.first as usize)
        .take(surface.indices.count as usize)
        .map(|index| i64::from(*index - surface.vertices.first))
        .collect();
    MaterialGeometry { vertices, indices }
}

fn q3_surface_plane(
    geometry: &Q3WorldGeometryFull,
    surface: &quake_contracts::scene::Q3BspSurfaceFull,
) -> Option<Plane> {
    let first = surface.indices.first;
    if surface.indices.count < 3 || surface.vertices.count < 3 {
        return None;
    }
    let a_index = geometry.indices.get(first as usize).copied()? - surface.vertices.first;
    let b_index = geometry.indices.get((first + 1) as usize).copied()? - surface.vertices.first;
    let c_index = geometry.indices.get((first + 2) as usize).copied()? - surface.vertices.first;
    let a = geometry.vertices.get((surface.vertices.first + a_index) as usize)?;
    let b = geometry.vertices.get((surface.vertices.first + b_index) as usize)?;
    let c = geometry.vertices.get((surface.vertices.first + c_index) as usize)?;
    let ab = Vec3 {
        x: b.position.x - a.position.x,
        y: b.position.y - a.position.y,
        z: b.position.z - a.position.z,
    };
    let ac = Vec3 {
        x: c.position.x - a.position.x,
        y: c.position.y - a.position.y,
        z: c.position.z - a.position.z,
    };
    // (c-a) x (b-a) as in `WorldScene.load` (R_PlaneForSurface).
    let normal = Vec3 {
        x: ac.y * ab.z - ac.z * ab.y,
        y: ac.z * ab.x - ac.x * ab.z,
        z: ac.x * ab.y - ac.y * ab.x,
    };
    let length = (normal.x * normal.x + normal.y * normal.y + normal.z * normal.z).sqrt();
    if length == 0.0 {
        return None;
    }
    let normal = Vec3 {
        x: normal.x / length,
        y: normal.y / length,
        z: normal.z / length,
    };
    let distance = normal.x * a.position.x + normal.y * a.position.y + normal.z * a.position.z;
    Some(Plane { normal, distance })
}

fn q3_implicit_material(name: &str, ordinal: u64) -> CompiledMaterial {
    use crate::materials::compile::compile_implicit_material;
    use crate::materials::material::{
        FinishedImagePlayback, FinishedStageBinding, FinishedStageImage,
        RegisteredShaderStage,
    };
    use crate::materials::material_finish::{
        FinishImplicitShaderInput, ImplicitShaderKind,
    };
    let image = RegisteredShaderStage::Loaded {
        tmu: 0,
        binding: FinishedStageBinding::Images {
            playback: FinishedImagePlayback::Single {
                image: FinishedStageImage { ordinal },
            },
        },
    };
    compile_implicit_material(&FinishImplicitShaderInput {
        kind: ImplicitShaderKind::Default,
        name: name.to_string(),
        base_image: image.clone(),
        profile: crate::materials::compile::default_shader_profile(),
        white_image: Some(image),
        lightmap_index: None,
        lightmap_image: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::materials::geometry::MaterialVertex;
    use crate::materials::legacy::{create_q1_material, create_q2_material};
    use crate::submissions::ShaderRegistration;
    use crate::view::perspective_projection;
    use crate::world::create_world_surface_admission;
    use std::cell::Cell;

    fn camera() -> SceneCamera {
        SceneCamera {
            origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            axis: Axis {
                forward: Vec3 { x: 1.0, y: 0.0, z: 0.0 },
                left: Vec3 { x: 0.0, y: 1.0, z: 0.0 },
                up: Vec3 { x: 0.0, y: 0.0, z: 1.0 },
            },
            projection: perspective_projection(90.0, 90.0, 4096.0, None).expect("projection"),
            clip: ClipKind::None,
        }
    }

    fn identity_model() -> ViewModelTransform {
        ViewModelTransform {
            origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            axis: Axis {
                forward: Vec3 { x: 1.0, y: 0.0, z: 0.0 },
                left: Vec3 { x: 0.0, y: 1.0, z: 0.0 },
                up: Vec3 { x: 0.0, y: 0.0, z: 1.0 },
            },
            scale: None,
        }
    }

    fn vertex(x: f64, y: f64, z: f64) -> MaterialVertex {
        MaterialVertex {
            position: Vec3f64 { x, y, z },
            normal: Vec3f64 { x: 1.0, y: 0.0, z: 0.0 },
            tex_coord: Vec2f64 { x: 0.0, y: 0.0 },
            lightmap_coord: Vec2f64 { x: 0.0, y: 0.0 },
            color: Vec4f64 { x: 255.0, y: 255.0, z: 255.0, w: 255.0 },
        }
    }

    fn pane(x: f64) -> MaterialGeometry {
        MaterialGeometry {
            vertices: vec![
                vertex(x, -8.0, -8.0),
                vertex(x, 8.0, -8.0),
                vertex(x, 0.0, 8.0),
            ],
            indices: vec![0, 1, 2],
        }
    }

    fn wall_surface(index: usize, name: &str, x: f64) -> WorldSurface {
        let material = LegacyMaterial::Q1(create_q1_material(
            name,
            RendererImage { ordinal: 7 },
            SurfaceLighting::Unlit,
            None,
            Vec::new(),
            Vec::new(),
        ));
        WorldSurface::legacy(index, name, None, pane(x), material, None, None)
    }

    fn glass_surface(index: usize, name: &str, x: f64) -> WorldSurface {
        let material = LegacyMaterial::Q2(create_q2_material(
            name,
            vec![RendererImage { ordinal: 7 }],
            SurfaceLighting::Unlit,
            32.0,
            "",
        ));
        WorldSurface::legacy(index, name, None, pane(x), material, None, None)
    }

    fn masks(indices: &[usize]) -> HashMap<usize, i32> {
        indices.iter().map(|index| (*index, 0)).collect()
    }

    fn draw_batches(operations: &[RenderOperation]) -> Vec<&DrawBatch> {
        operations
            .iter()
            .flat_map(|operation| {
                let batches: Vec<&DrawBatch> = match operation {
                    RenderOperation::Draw { batches } => batches.iter().collect(),
                    _ => Vec::new(),
                };
                batches
            })
            .collect()
    }

    fn marker_batch() -> DrawBatch {
        DrawBatch {
            fog: None,
            texture_effect: None,
            space: BatchSpace::Clip,
            primitive: Rc::new(BatchPrimitive::Triangles),
            indices: vec![0, 1, 2],
            texture: Rc::new(crate::submissions::TextureBinding::BindImage {
                image: Rc::new(RendererImage { ordinal: 999 }),
            }),
            state: crate::submissions::RenderState {
                blend_source: crate::submissions::BlendFactor::One,
                blend_destination: crate::submissions::BlendFactor::Zero,
                depth_test: crate::submissions::DepthTest::LessEqual,
                depth_write: true,
                alpha_test: crate::submissions::AlphaTest::None,
                cull: crate::submissions::CullMode::Back,
                depth_range: [0.0, 1.0],
                polygon_offset: None,
            },
            lighting: crate::submissions::BatchLighting::Vertex,
            texturing: BatchTexturing::Single { vertices: Vec::new() },
        }
    }

    #[test]
    fn fixture_world_emits_batches() {
        let scene = WorldScene::new(vec![wall_surface(0, "textures/wall", 32.0)]);
        let mut input = WorldViewInput::new(camera(), vec![0]);
        input.surface_masks = masks(&[0]);
        let operations = scene
            .prepare_world_operations(&input, None)
            .expect("worldspawn emission");
        assert_eq!(operations.len(), 1);
        let finished = finish_scene_operations(&operations).expect("finish");
        let batches = draw_batches(&finished);
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].indices, vec![0, 1, 2]);
    }

    #[test]
    fn fixture_brush_entity_emits() {
        let scene = WorldScene::with_surfaces(
            vec![
                wall_surface(0, "textures/wall", 32.0),
                wall_surface(1, "textures/wall", 64.0),
            ],
            vec![
                ModelFaceRange { first: 0, count: 1 },
                ModelFaceRange { first: 1, count: 1 },
            ],
            Vec::new(),
            0,
            RendererImage { ordinal: 0 },
            RendererImage { ordinal: 0 },
        );
        let mut input = WorldViewInput::new(camera(), vec![0]);
        input.surface_masks = masks(&[0, 1]);
        let transform = identity_model();
        let operations = scene
            .prepare_model(&input, 1, &transform, SourceEntityOrder::World, None)
            .expect("brush emission");
        assert_eq!(operations.len(), 1);
    }

    #[test]
    fn behind_camera_culled() {
        let scene = WorldScene::new(vec![wall_surface(0, "textures/wall", -32.0)]);
        let mut input = WorldViewInput::new(camera(), vec![0]);
        input.surface_masks = masks(&[0]);
        let operations = scene.prepare_world_operations(&input, None).expect("emission");
        assert!(operations.is_empty());
    }

    #[test]
    fn no_world_model_emits_nothing() {
        let scene = WorldScene::new(vec![wall_surface(0, "textures/wall", 32.0)]);
        let mut input = WorldViewInput::new(camera(), vec![0]);
        input.no_world_model = true;
        input.surface_masks = masks(&[0]);
        let operations = scene.prepare_world_operations(&input, None).expect("emission");
        assert!(operations.is_empty());
        let view = scene.prepare_view(&input, None).expect("view");
        assert!(view.visibility_surfaces.is_empty());
    }

    #[test]
    fn admission_dedupes_world_and_brush() {
        let scene = WorldScene::with_surfaces(
            vec![wall_surface(0, "textures/wall", 32.0)],
            vec![ModelFaceRange { first: 0, count: 1 }],
            Vec::new(),
            3,
            RendererImage { ordinal: 0 },
            RendererImage { ordinal: 0 },
        );
        let mut input = WorldViewInput::new(camera(), vec![0]);
        input.surface_masks = masks(&[0]);
        let mut admission = create_world_surface_admission();
        let world = scene
            .prepare_world_operations(&input, Some(&mut admission))
            .expect("world");
        assert_eq!(world.len(), 1);
        let transform = identity_model();
        let brush = scene
            .prepare_model(&input, 0, &transform, SourceEntityOrder::World, Some(&mut admission))
            .expect("brush");
        assert!(brush.is_empty());
    }

    #[test]
    fn translucent_defers_after_trailing_opaque() {
        let scene = WorldScene::new(vec![glass_surface(0, "textures/glass", 32.0)]);
        let mut input = WorldViewInput::new(camera(), vec![0]);
        input.surface_masks = masks(&[0]);
        input.trailing_operations = vec![SceneOperation::Group(sequence_draw_group(
            SequencePhase::Opaque,
            vec![marker_batch()],
        ))];
        let view = scene.prepare_view(&input, None).expect("view");
        let batches = draw_batches(&view.operations);
        assert_eq!(batches.len(), 2);
        let opaque_index = batches
            .iter()
            .position(|batch| match &*batch.texture {
                crate::submissions::TextureBinding::BindImage { image } => image.ordinal == 999,
                _ => false,
            })
            .expect("opaque marker");
        let translucent_index = batches
            .iter()
            .position(|batch| {
                batch.state.depth_write == false
                    && batch.state.blend_source == crate::submissions::BlendFactor::SrcAlpha
            })
            .expect("translucent glass");
        assert!(opaque_index < translucent_index);
    }

    #[test]
    fn translucent_draws_back_to_front() {
        let scene = WorldScene::new(vec![
            glass_surface(0, "textures/glass", 32.0),
            glass_surface(1, "textures/glass", 128.0),
        ]);
        let mut input = WorldViewInput::new(camera(), vec![0, 1]);
        input.world_space_batches = true;
        input.surface_masks = masks(&[0, 1]);
        let operations = scene
            .prepare_world_operations(&input, None)
            .expect("worldspawn emission");
        assert_eq!(operations.len(), 2);
        let first_x = match &operations[0] {
            SceneOperation::Group(group) => match &group.operations[0] {
                RenderOperation::Draw { batches } => match &batches[0].texturing {
                    BatchTexturing::Single { vertices } => vertices[0].position.x,
                    _ => panic!("single"),
                },
                _ => panic!("draw"),
            },
            _ => panic!("group"),
        };
        assert_eq!(first_x, 128.0);
    }

    #[test]
    fn remap_selects_by_name() {
        let mut scene = WorldScene::new(vec![
            wall_surface(0, "textures/wall", 32.0),
            glass_surface(1, "textures/glass", 32.0),
        ]);
        let bindings = scene.raw_remap_bindings("TEXTURES/GLASS.PNG");
        assert_eq!(bindings.len(), 1);
        assert_eq!(bindings[0].0, 1);
        let replacement = RegisteredSceneMaterial {
            registration: ShaderRegistration {
                id: 42,
                provider: Rc::new(crate::submissions::ProviderIdentity { owner: 1 }),
            },
            finished_sort: 9.0,
        };
        scene
            .publish_raw_remap("textures/glass", vec![replacement], 5, 0.0)
            .expect("publish");
        let wall = &scene.surfaces()[0];
        let glass = &scene.surfaces()[1];
        assert_eq!(scene.selected_material(glass).map(|material| material.registration.id), Some(42));
        assert!(scene.selected_material(wall).is_none());
    }

    use crate::materials::material::{
        FinishedStageImage, RegisteredImage, RegisteredShaderVideo, SourceImageRequest,
        ShaderRegistrationHost,
    };

    struct Host {
        next: Cell<u32>,
    }

    impl ShaderRegistrationHost for Host {
        fn white_image(&self) -> RegisteredImage {
            RegisteredImage { frame: FinishedStageImage { ordinal: 1 }, tmu: 0 }
        }
        fn default_image(&self) -> RegisteredImage {
            RegisteredImage { frame: FinishedStageImage { ordinal: 2 }, tmu: 0 }
        }
        fn lightmap_image(&self) -> RegisteredImage {
            RegisteredImage { frame: FinishedStageImage { ordinal: 3 }, tmu: 0 }
        }
        fn find_image(&mut self, _request: &SourceImageRequest) -> Option<RegisteredImage> {
            self.next.set(self.next.get() + 1);
            Some(RegisteredImage {
                frame: FinishedStageImage { ordinal: self.next.get() as u64 },
                tmu: 0,
            })
        }
        fn play_shader_cinematic(&mut self, _name: &str) -> Option<RegisteredShaderVideo> {
            None
        }
        fn apply_sun(&mut self, _sun: &crate::materials::material::RegisteredSun) {}
        fn initialize_sky_tex_coords(&mut self, _height: f64) {}
        fn print_warning(&mut self, _message: &str) {}
    }

    fn compile(script: &str) -> crate::materials::compile::CompiledMaterial {
        let mut host = Host { next: Cell::new(10) };
        let mut materials =
            crate::materials::compile::compile_shader_script(script, &mut host, Some("<shader>"), -1, None)
                .expect("compile");
        materials.remove(0)
    }

    #[test]
    fn q3_fixture_emits_batches() {
        let compiled = compile("textures/wall\n{\n\t{\n\t\tmap textures/wall\n\t}\n}\n");
        let shader = RegisteredSceneMaterial {
            registration: ShaderRegistration {
                id: 1,
                provider: Rc::new(crate::submissions::ProviderIdentity { owner: 1 }),
            },
            finished_sort: compiled.finished.sort as f64,
        };
        let scene = WorldScene::new(vec![WorldSurface::q3(
            0,
            "textures/wall",
            None,
            pane(32.0),
            compiled,
            Some(shader),
            -1,
            Q3BspSurfaceKind::Triangles,
            false,
            false,
        )]);
        let mut input = WorldViewInput::new(camera(), vec![0]);
        input.surface_masks = masks(&[0]);
        let operations = scene
            .prepare_world_operations(&input, None)
            .expect("Q3 worldspawn emission");
        assert_eq!(operations.len(), 1);
        let finished = finish_scene_operations(&operations).expect("finish");
        assert!(!draw_batches(&finished).is_empty());
    }

    #[test]
    fn nodraw_emits_nothing() {
        let compiled = compile("textures/nodraw\n{\n\tsurfaceparm nodraw\n\t{\n\t\tmap textures/nodraw\n\t}\n}\n");
        let shader = RegisteredSceneMaterial {
            registration: ShaderRegistration {
                id: 2,
                provider: Rc::new(crate::submissions::ProviderIdentity { owner: 1 }),
            },
            finished_sort: compiled.finished.sort as f64,
        };
        let scene = WorldScene::new(vec![WorldSurface::q3(
            0,
            "textures/nodraw",
            None,
            pane(32.0),
            compiled,
            Some(shader),
            -1,
            Q3BspSurfaceKind::Triangles,
            false,
            false,
        )]);
        let mut input = WorldViewInput::new(camera(), vec![0]);
        input.surface_masks = masks(&[0]);
        let operations = scene
            .prepare_world_operations(&input, None)
            .expect("nodraw emission");
        assert!(operations.is_empty());
    }

    #[test]
    fn sky_surfaces_error() {
        let material = LegacyMaterial::Q1(create_q1_material(
            "sky",
            RendererImage { ordinal: 7 },
            SurfaceLighting::Unlit,
            None,
            Vec::new(),
            Vec::new(),
        ));
        let scene = WorldScene::new(vec![WorldSurface::legacy(
            0,
            "sky",
            None,
            pane(32.0),
            material,
            None,
            None,
        )]);
        let mut input = WorldViewInput::new(camera(), vec![0]);
        input.surface_masks = masks(&[0]);
        let error = scene
            .prepare_world_operations(&input, None)
            .expect_err("sky must stage");
        assert!(error.contains("Sky surface"));
    }

    fn sky_surface(index: usize) -> WorldSurface {
        let material = LegacyMaterial::Q1(create_q1_material(
            "sky",
            RendererImage { ordinal: 7 },
            SurfaceLighting::Unlit,
            None,
            Vec::new(),
            Vec::new(),
        ));
        WorldSurface::legacy(index, "sky", None, pane(32.0), material, None, None)
            .with_q1_sky(
                RendererImage { ordinal: 101 },
                RendererImage { ordinal: 102 },
            )
    }

    #[test]
    fn fixture_world_emits_sky_batches() {
        let scene = WorldScene::new(vec![sky_surface(0)]);
        let mut input = WorldViewInput::new(camera(), vec![0]);
        input.surface_masks = masks(&[0]);
        input.q1_fog = Some(Q1SceneFog {
            density: 0.02,
            color: [0.5, 0.5, 0.5],
        });
        input.q1_sky_factor = 0.75;
        let operations = scene
            .prepare_world_operations(&input, None)
            .expect("sky emission");
        assert_eq!(operations.len(), 1);
        let finished = finish_scene_operations(&operations).expect("finish");
        let batches = draw_batches(&finished);
        assert_eq!(batches.len(), 2);
        let ordinals: Vec<u32> = batches
            .iter()
            .map(|batch| match &*batch.texture {
                crate::submissions::TextureBinding::BindImage { image } => image.ordinal,
                _ => panic!("bind image"),
            })
            .collect();
        assert_eq!(ordinals, vec![101, 102]);
        assert_eq!(batches[0].state.blend_source, crate::submissions::BlendFactor::One);
        assert_eq!(
            batches[1].state.blend_source,
            crate::submissions::BlendFactor::SrcAlpha
        );
        for batch in &batches {
            match &batch.fog {
                Some(crate::submissions::BatchFog::Constant { amount, .. }) => {
                    assert_eq!(*amount, 0.75);
                }
                other => panic!("constant sky fog, got {other:?}"),
            }
        }
    }

    #[test]
    fn fixture_view_emits_sky_and_inline_batches() {
        let scene = WorldScene::with_surfaces(
            vec![sky_surface(0), wall_surface(1, "textures/wall", 64.0)],
            vec![
                ModelFaceRange { first: 0, count: 1 },
                ModelFaceRange { first: 1, count: 1 },
            ],
            Vec::new(),
            0,
            RendererImage { ordinal: 0 },
            RendererImage { ordinal: 0 },
        );
        let mut input = WorldViewInput::new(camera(), vec![0]);
        input.surface_masks = masks(&[0, 1]);
        input.inline_models = vec![InlineModel {
            model: 1,
            transform: identity_model(),
            entity: SourceEntityOrder::World,
            animation_frame: 0.0,
            alternate_animation: false,
            entity_rgba: Some(Vec4f64 {
                x: 255.0,
                y: 255.0,
                z: 255.0,
                w: 255.0,
            }),
            casts_shadow: true,
        }];
        let view = scene.prepare_view(&input, None).expect("view");
        let batches = draw_batches(&view.operations);
        // Sky solid+overlay plus the inline brush model batch.
        assert_eq!(batches.len(), 3);
        let ordinals: Vec<u32> = batches
            .iter()
            .map(|batch| match &*batch.texture {
                crate::submissions::TextureBinding::BindImage { image } => image.ordinal,
                _ => panic!("bind image"),
            })
            .collect();
        assert!(ordinals.contains(&101));
        assert!(ordinals.contains(&102));
    }

    #[test]
    fn inline_entity_alpha_defers_translucent() {
        let scene = WorldScene::with_surfaces(
            vec![wall_surface(1, "textures/wall", 64.0)],
            vec![
                ModelFaceRange { first: 0, count: 0 },
                ModelFaceRange { first: 1, count: 1 },
            ],
            Vec::new(),
            0,
            RendererImage { ordinal: 0 },
            RendererImage { ordinal: 0 },
        );
        let mut input = WorldViewInput::new(camera(), vec![]);
        input.surface_masks = masks(&[1]);
        input.inline_models = vec![InlineModel {
            model: 1,
            transform: identity_model(),
            entity: SourceEntityOrder::World,
            animation_frame: 0.0,
            alternate_animation: false,
            entity_rgba: Some(Vec4f64 {
                x: 255.0,
                y: 255.0,
                z: 255.0,
                w: 0.0,
            }),
            casts_shadow: true,
        }];
        let view = scene.prepare_view(&input, None).expect("view");
        let batches = draw_batches(&view.operations);
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].state.depth_write, false);
        assert_eq!(
            batches[0].state.blend_source,
            crate::submissions::BlendFactor::SrcAlpha
        );
    }
}
