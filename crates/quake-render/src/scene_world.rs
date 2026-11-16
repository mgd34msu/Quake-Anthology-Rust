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
//! sky images and Q3 compiled-sky box/cloud paths return staged
//! errors naming that cross-crate remainder instead of panicking or
//! emitting canned batches.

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
use crate::materials::lighting::BuiltLightmapEncoding;
use crate::materials::material_iterator::MaterialIteratorKind;
use crate::materials::q3_lighting::DynamicLight;
use crate::materials::material_name_key;
use crate::q1_fog::{fog_scene_operations, Q1SceneFog};
use crate::shader_registry::SceneShaderBinding;
use crate::submissions::{
    compiled_draw_group, finish_scene_operations, merge_draw_operations, source_draw_group,
    sequence_draw_group, BatchFog, BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing,
    BlendFactor, DrawBatch, MultitextureVertex, RegisteredSceneMaterial, RendererImage,
    RenderOperation, RenderVertex, SceneCamera as SubmissionsCamera, SceneOperation, SceneQ2Fog,
    SourceEntityOrder, SourceSurfaceOrder, SourceViewOrder, SequencePhase, TextureBinding,
    TextureBundle,
};
use crate::view::{
    bounds_in_frustum, camera_frustum, create_view_projector, local_point, model_scale,
    portal_clip_plane, view_projection_matrix, ClipKind, SceneCamera, ViewModelTransform,
    ViewProjector,
};
use quake_contracts::scene::{
    DecodedWorld, Q1WorldGeometryFull, Q2WorldGeometryFull, Q3WorldGeometryFull,
};
use crate::visibility::VisibleWorld;
use crate::vmath::{Vec2f64, Vec3f64, Vec4f64};
use crate::world::{
    admit_surface, frontend_light_mask, legacy_surface_order_rank, local_box_culled,
    model_face_range, patch_sphere_culled, planar_culled, source_surface_order_fields,
    split_translucent, worldspawn_range, ModelFaceRange, SurfaceLightKind,
    WorldSurfaceAdmission,
};
use quake_contracts::math::{Axis, Bounds, Mat4, Plane, Vec2, Vec3, Vec4};
use quake_core::math::dot3;
use quake_contracts::scene::Q3BspSurfaceKind;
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

/// Prepared surface material (`WorldSurface` kind variant).
#[derive(Clone, Debug, PartialEq)]
pub enum WorldSurfaceKind {
    /// Legacy Q1/Q2 brush surface with its `LegacyMaterial`.
    Legacy {
        material: LegacyMaterial,
        shader: Option<RegisteredSceneMaterial>,
        fullbright: Option<RendererImage>,
        q1_sky: Option<Q1SkyLayers>,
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
            },
        }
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
        }
    }
}

/// `PreparedWorldView` in `render/scene/world.ts` (emission subset).
pub struct PreparedWorldView {
    pub scene_operations: Vec<SceneOperation>,
    pub operations: Vec<RenderOperation>,
    pub view_projection: Mat4,
    pub clip_plane: Option<crate::vmath::Vec4f64>,
    pub visibility_surfaces: Vec<usize>,
}

/// `WorldScene` in `render/scene/world.ts` over prepared surfaces.
pub struct WorldScene {
    surfaces: Vec<WorldSurface>,
    bounds: Bounds,
    model_ranges: Vec<ModelFaceRange>,
    model_bounds: Vec<Bounds>,
    world_id: u32,
    q3_world: bool,
    fog_image: RendererImage,
    dlight_image: RendererImage,
    noise: RendererNoise,
    raw_remaps: HashMap<usize, crate::material_registrations::SceneMaterialRemap>,
}

impl WorldScene {
    /// World from prepared surfaces (worldspawn = all surfaces).
    pub fn new(surfaces: Vec<WorldSurface>) -> WorldScene {
        let bounds = union_bounds(&surfaces);
        let q3_world = surfaces.iter().any(|surface| surface.is_q3());
        let count = surfaces.len();
        WorldScene {
            surfaces,
            bounds,
            model_ranges: vec![ModelFaceRange { first: 0, count }],
            model_bounds: Vec::new(),
            world_id: 0,
            q3_world,
            fog_image: RendererImage { ordinal: 0 },
            dlight_image: RendererImage { ordinal: 0 },
            noise: RendererNoise::new(),
            raw_remaps: HashMap::new(),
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
            bounds,
            model_ranges,
            model_bounds,
            world_id,
            q3_world,
            fog_image,
            dlight_image,
            noise: RendererNoise::new(),
            raw_remaps: HashMap::new(),
        }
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

fn local_lights(lights: &[DynamicLight], model: &ViewModelTransform) -> Result<Vec<DynamicLight>, String> {
    let scale = model_scale(model)?.abs();
    lights
        .iter()
        .map(|light| {
            let origin = local_point(f32_vec_of(light.origin), model)?;
            Ok(DynamicLight {
                origin: f64_vec_of(origin),
                radius: light.radius / f64::from(scale),
                color: Vec3f64 {
                    x: light.color.x * f64::from(scale),
                    y: light.color.y * f64::from(scale),
                    z: light.color.z * f64::from(scale),
                },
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
            WorldSurfaceKind::Legacy { material, .. } => {
                legacy_surface_order_rank(legacy_alpha(material), legacy_sky(material))
            }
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
        if surfaces.iter().any(|surface| self.selected_material(surface).is_none()) {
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
        if self.q3_world && !input.no_cull {
            let box_bounds = self
                .model_bounds
                .get(model)
                .ok_or_else(|| "Scene world model bounds are missing".to_string())?;
            if local_box_culled(box_bounds, &input.camera, Some(transform))? {
                return Ok(Vec::new());
            }
        }
        let lights = local_lights(&input.q3_lights, transform)?;
        let incoming = if input.q3_lights.len() == 32 {
            -1
        } else {
            ((1i64 << input.q3_lights.len()) - 1) as i32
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
            let mask = self.frontend_q3_mask(surface, incoming as f64, &lights)?;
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
                ..
            } => self.legacy_operations(surface, input, material, *fullbright, *q1_sky, model, order),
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
        model: Option<&ViewModelTransform>,
        _order: Option<SourceSurfaceOrder>,
    ) -> Result<Vec<SceneOperation>, String> {
        if let Some(plane) = surface.plane {
            let view_origin = match model {
                None => input.camera.origin,
                Some(model) => local_point(input.camera.origin, model)?,
            };
            if dot3(view_origin, plane.normal) - plane.distance < -0.01 {
                return Ok(Vec::new());
            }
        }
        if legacy_sky(material) {
            return match q1_sky {
                Some(layers) => self.q1_sky_operations(surface, layers, input, model),
                None => Err(
                    "Sky surface requires Q1 sky solid/overlay layers (staged; Q2 sky images remain cross-crate)"
                        .to_string(),
                ),
            };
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
        if input.world_space_batches {
            let projection = |point: Vec3f64| world_space_point(point, model, scale);
            let batches = self.legacy_batches(
                input,
                material,
                fullbright,
                surface,
                model,
                cull,
                &projection,
            );
            Ok(vec![SceneOperation::Group(sequence_draw_group(
                legacy_phase(material, &input.entity_rgba),
                batches
                    .into_iter()
                    .map(|batch| legacy_batch_to_draw_batch(batch, true))
                    .collect(),
            ))])
        } else {
            let projector = create_view_projector(&input.camera, model)?;
            let projection = |point: Vec3f64| projector_point(&projector, point);
            let batches = self.legacy_batches(
                input,
                material,
                fullbright,
                surface,
                model,
                cull,
                &projection,
            );
            Ok(vec![SceneOperation::Group(sequence_draw_group(
                legacy_phase(material, &input.entity_rgba),
                batches
                    .into_iter()
                    .map(|batch| legacy_batch_to_draw_batch(batch, false))
                    .collect(),
            ))])
        }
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
        let _ = model;
        let context = LegacyMaterialDrawContext {
            entity_rgba: Some(input.entity_rgba),
            time: input.time,
            animation_frame: input.animation_frame,
            alternate_animation: input.alternate_animation,
            fullbright,
            q1_fog_active: input.q1_fog.is_some_and(|fog| fog.density > 0.0),
            q1_lightmap_encoding: BuiltLightmapEncoding::Rgb,
            translucent_lightmap: None,
            fragment_lighting: None,
            cull,
            depth_range: input.depth_range,
            project,
        };
        let _ = surface;
        prepare_legacy_material_batches(material, &surface.geometry, &context)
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
        if compiled.finished.iterator.kind == MaterialIteratorKind::Sky {
            return Err(
                "Sky material requires sky-box/cloud geometry preparation (staged; see unresolved)"
                    .to_string(),
            );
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
        let deform_view = DeformView {
            axis: deform_axis_of(&input.camera.axis),
            mirror,
            entity_axis: model.map(|model| deform_axis_of(&model.axis)),
            non_normalized_axis: None,
        };
        let source_origin = f64_vec_of(input.camera.origin);
        let local_origin = match model {
            None => source_origin,
            Some(model) => f64_vec_of(local_point(input.camera.origin, model)?),
        };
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
        let context = MaterialDrawContext {
            time: input.time,
            time_offset: self.remap(surface).map(|remap| remap.time_offset).unwrap_or(0.0),
            refdef_time: (input.time * 1000.0).trunc(),
            shader_tex_coord: Vec2f64 { x: 0.0, y: 0.0 },
            deform_view,
            projection_shadow: None,
            render_text: input.render_text.clone(),
            noise: &self.noise,
            identity_light: input.identity_light,
            entity_rgba: input.entity_rgba,
            lighting: None,
            view_origin: source_origin,
            local_view_origin: local_origin,
            dynamic_lights: None,
            dynamic_light_batches: Some(&dyn_lights),
            model_lighting: None,
            lightmap_lighting: None,
            depth_range: input.depth_range,
            polygon_offset: Some((-1.0, -2.0)),
            q1_fog: None,
            fog: None,
            project: &project,
        };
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
        let mut combined = self.prepare_world_operations(input, admission.as_deref_mut())?;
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
            combined.extend(self.prepare_model(
                &child,
                model.model,
                &model.transform,
                model.entity,
                admission.as_deref_mut(),
            )?);
        }
        combined.extend(input.trailing_operations.iter().cloned());
        let (front, deferred) = split_translucent(combined);
        let mut scene_operations = front;
        scene_operations.extend(deferred);
        let finished = finish_scene_operations(&scene_operations)?;
        let fogged = fog_scene_operations(&finished, input.q1_fog);
        let merged = merge_draw_operations(&fogged);
        let operations = if input.no_world_model || input.q2_fog.is_none() {
            merged
        } else {
            let mut with_fog = merged;
            with_fog.push(RenderOperation::Q2Fog {
                camera: submissions_camera_of(&input.camera),
                fog: input.q2_fog.unwrap(),
                far_depth: 1.0 - 1e-6,
                sky_drawn: self.sky_drawn(),
            });
            with_fog
        };
        Ok(PreparedWorldView {
            scene_operations,
            operations,
            view_projection: view_projection_matrix(&input.camera),
            clip_plane: portal_clip_plane(&input.camera),
            visibility_surfaces,
        })
    }

    fn sky_drawn(&self) -> bool {
        self.surfaces.iter().any(|surface| match &surface.kind {
            WorldSurfaceKind::Legacy { material, .. } => legacy_sky(material),
            WorldSurfaceKind::Q3 { compiled, .. } => {
                compiled.finished.iterator.kind == MaterialIteratorKind::Sky
            }
        })
    }

    /// `WorldScene.fromDecoded` live layer: builds prepared surfaces from
    /// the `DecodedWorld` contract (Q1/Q2 fan-triangulated brush faces,
    /// Q3 shader surfaces with implicit compiled materials). Real geometry
    /// from the codec map; texture/shader loading remains caller-supplied
    /// via `raw_remap_bindings` / `publish_raw_remap`.
    pub fn from_decoded(world: &DecodedWorld) -> WorldScene {
        match world {
            DecodedWorld::Q1(geometry) => Self::from_decoded_q1(geometry),
            DecodedWorld::Q2(geometry) => Self::from_decoded_q2(geometry),
            DecodedWorld::Q3(geometry) => Self::from_decoded_q3(geometry),
        }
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
            // Sky surfaces keep the staged error path; the implicit
            // material is a plain opaque stage.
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
        let groups = renderer.draw_groups(&prepared, input, options)?;
        Ok(groups
            .into_iter()
            .map(SceneOperation::Group)
            .collect())
    }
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
