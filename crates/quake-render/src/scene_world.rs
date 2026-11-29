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
use crate::materials::lighting::BuiltLightmapEncoding;
use crate::materials::lighting::{
    build_q1_lightmap, build_q2_lightmap, direct_lightmap_pixels, dynamic_light_reaches_face,
    LightmapFace, Q2LightStyle, SurfaceDynamicLight,
};
use crate::materials::material_iterator::MaterialIteratorKind;
use crate::materials::material_name_key;
use crate::materials::q3_lighting::DynamicLight;
use crate::materials::sky::SkyBuilder;
use crate::portal::{portal_camera, portal_surface_offscreen, PortalEntity, PortalVertex};
use crate::q1_fog::{fog_scene_operations, Q1SceneFog};
use crate::q2_sky::{q2_sky_sides, Q2SkyAccumulator, Q2SkyView};
use crate::resources::ImageLevel;
use crate::shader_registry::SceneShaderBinding;
use crate::shadow_geometry::{shadow_finish_quad, shadow_material_geometry, sky_face_name};
use crate::shadows::{
    shadow_caster, PreparedShadows, Q2SceneShadow, Q2ShadowScene, SceneLight, SceneLightProfile,
    ShadowAtlasOptions, ShadowCaster, ShadowMesh, ShadowWorldInput, StaticShadowWorld,
};
use crate::submissions::{
    compiled_draw_group, finish_scene_operations, merge_draw_operations, sequence_draw_group,
    source_draw_group, BatchFog, BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing,
    BlendFactor, DrawBatch, MultitextureVertex, RegisteredSceneMaterial, RenderOperation,
    RenderVertex, RendererImage, SceneCamera as SubmissionsCamera, SceneGroupOrder, SceneOperation,
    SceneQ2Fog, SequencePhase, SourceEntityOrder, SourceSurfaceOrder, SourceViewOrder,
    TextureBinding, TextureBundle,
};
use crate::view::{
    bounds_in_frustum, camera_frustum, create_view_projector, far_clip, local_point, model_scale,
    portal_clip_plane, view_projection_matrix, world_point, world_vector, ClipKind, SceneCamera,
    ViewModelTransform, ViewProjector,
};
use crate::visibility::{
    visibility_world_from_decoded, visible_world, VisibilityOptions, VisibilityWorld, VisibleWorld,
};
use crate::vmath::{Vec2f64, Vec3f64, Vec4f64};
use crate::world::{
    admit_surface, create_world_surface_admission, frontend_light_mask, is_translucent_operation,
    legacy_surface_order_rank, local_box_culled, model_face_range, patch_sphere_culled,
    planar_culled, source_surface_order_fields, worldspawn_range, ModelFaceRange, SurfaceLightKind,
    WorldSurfaceAdmission,
};
use quake_contracts::math::{Axis, Bounds, Mat4, Plane, Vec2, Vec3, Vec4};
use quake_contracts::scene::Q3BspSurfaceKind;
use quake_contracts::scene::{
    DecodedWorld, Q1WorldGeometryFull, Q2WorldGeometryFull, Q3WorldGeometryFull,
};
use quake_core::math::{dot3, normalize3};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// `Q3SceneWorld` in `render/scene/world.ts` (alias of `Q3WorldGeometry`
/// in `contracts/scene.ts`): the full Q3 BSP world geometry carried by
/// `DecodedWorld::Q3` (`Q3WorldGeometryFull`).
pub type Q3SceneWorld = Q3WorldGeometryFull;

/// `SourceSceneMaterials` in `render/scene/shaders.ts`: the five source
/// materials published by `initializeSourceMaterials` (`default` is the
/// `*default` source material, `sun` the registered sun material).
#[derive(Clone, Debug, PartialEq)]
pub struct SourceSceneMaterials {
    pub default: RegisteredSceneMaterial,
    pub stencil_shadow: RegisteredSceneMaterial,
    pub projection_shadow: RegisteredSceneMaterial,
    pub flare: RegisteredSceneMaterial,
    pub sun: RegisteredSceneMaterial,
}

/// GLQuake `SURF_UNDERWATER` flag (`WinQuake/gl_model.h:221`).
pub const Q1_SURF_UNDERWATER: i64 = 0x80;

/// GLQuake `DrawGLWaterPoly` / `DrawGLWaterPolyLightmap` (`WinQuake/gl_rsurf.c:608-610`)
/// per-vertex sinusoidal polygon coordinate warp.
pub fn warp_underwater_point(point: Vec3f64, time: f64) -> Vec3f64 {
    Vec3f64 {
        x: point.x + 8.0 * (point.y * 0.05 + time).sin() * (point.z * 0.05 + time).sin(),
        y: point.y + 8.0 * (point.x * 0.05 + time).sin() * (point.z * 0.05 + time).sin(),
        z: point.z,
    }
}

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
    /// Per-surface GLQuake `SURF_UNDERWATER` vertex warp + double-sided rendering flag.
    pub underwater: bool,
}

/// Q1 sky solid/overlay layer pair (`WorldSurface.q1Sky` in
/// `render/scene/world.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1SkyLayers {
    pub solid: RendererImage,
    pub overlay: RendererImage,
}

/// Atlas sub-rectangle for a packed Q1/Q2 face lightmap inside a shared 512x512 page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LightmapAtlasSlot {
    pub page: usize,
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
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
    pub atlas_slot: Option<LightmapAtlasSlot>,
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
            underwater: false,
        }
    }

    /// Enable or disable per-surface GLQuake `SURF_UNDERWATER` vertex warping and
    /// double-sided rendering (`WinQuake/gl_rsurf.c:588-635, 1275-1276`).
    pub fn with_underwater(mut self, underwater: bool) -> WorldSurface {
        self.underwater = underwater;
        self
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
                atlas_slot: None,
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
            underwater: false,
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
    /// When true, combine opaque Q1/Q2 diffuse + lightmap passes into a single
    /// multitexture draw batch using the direct RGB lightmap (halves draw calls
    /// and CPU rasterization work). Defaults to `false` for exact 2-pass parity
    /// with unit tests.
    pub single_pass_lightmaps: bool,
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
    /// Optional depth-tested Q3 lens flare intensities keyed by surface index
    /// (from [`crate::flare::Q3FlareTracker`]). When present, flares render
    /// with `DepthTest::Always` at the smoothly faded intensity (`tr_flares.c`).
    pub flare_intensities: Option<HashMap<usize, f32>>,
    /// Optional Q3 sun flare `(direction, rgb_color, size_scale)` rendered at
    /// depth `[1.0, 1.0]` when sky is visible (`tr_sky.c` `RB_DrawSun`).
    pub sun_flare: Option<(Vec3, Vec3, f32)>,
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
            single_pass_lightmaps: false,
            identity_light: 1.0,
            render_text: Vec::new(),
            q2_sky: None,
            source_sky: None,
            q1_styles: vec![256.0; 256],
            q2_styles: vec![
                Q2LightStyle {
                    rgb: Vec3f64 {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0
                    },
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
            flare_intensities: None,
            sun_flare: None,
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

const LEGACY_LIGHTMAP_ATLAS_SIZE: usize = 1024;

/// Shared 512x512 lightmap atlas page for Q1 & Q2 faces (GLQuake / Quake II
/// shelf-packed atlas). Reduces tens of thousands of per-face lightmap
/// textures down to a handful of shared pages and enables `merge_draw_operations`
/// to merge adjacent faces sharing `(diffuse_texture, lightmap_page)`.
struct LightmapAtlasPage {
    image: RendererImage,
    direct: RendererImage,
    image_pixels: Vec<u8>,
    direct_pixels: Vec<u8>,
    cursor_x: usize,
    cursor_y: usize,
    row_height: usize,
    image_dirty_rect: Option<(usize, usize, usize, usize)>,
    direct_dirty_rect: Option<(usize, usize, usize, usize)>,
}

impl LightmapAtlasPage {
    fn mark_dirty_rect(
        rect: &mut Option<(usize, usize, usize, usize)>,
        rx: usize,
        ry: usize,
        w: usize,
        h: usize,
    ) {
        let x0 = rx.saturating_sub(1);
        let y0 = ry.saturating_sub(1);
        let x1 = (rx + w + 1).min(LEGACY_LIGHTMAP_ATLAS_SIZE);
        let y1 = (ry + h + 1).min(LEGACY_LIGHTMAP_ATLAS_SIZE);
        *rect = Some(match *rect {
            Some((ax0, ay0, ax1, ay1)) => (ax0.min(x0), ay0.min(y0), ax1.max(x1), ay1.max(y1)),
            None => (x0, y0, x1, y1),
        });
    }

    fn extract_sub_rect(src: &[u8], x0: usize, y0: usize, x1: usize, y1: usize) -> Vec<u8> {
        let w = x1 - x0;
        let h = y1 - y0;
        let stride = LEGACY_LIGHTMAP_ATLAS_SIZE * 4;
        let row_bytes = w * 4;
        let mut out = vec![0u8; row_bytes * h];
        for row in 0..h {
            let src_off = (y0 + row) * stride + x0 * 4;
            let dst_off = row * row_bytes;
            out[dst_off..dst_off + row_bytes].copy_from_slice(&src[src_off..src_off + row_bytes]);
        }
        out
    }

    fn new(loader: &crate::textures::SceneTextureLoader, page_index: usize) -> Self {
        let size = LEGACY_LIGHTMAP_ATLAS_SIZE;
        let allocate = |suffix: &str| {
            loader
                .register(
                    &format!("world:lm_atlas_{page_index}:{suffix}"),
                    crate::resources::RenderImage::Rgba8 {
                        levels: vec![crate::resources::ImageLevel {
                            width: size,
                            height: size,
                            pixels: vec![255u8; size * size * 4],
                        }],
                        border_color: quake_contracts::math::Vec4 {
                            x: 0.0,
                            y: 0.0,
                            z: 0.0,
                            w: 0.0,
                        },
                    },
                    crate::resources::TextureSampling {
                        wrap_repeat: false,
                        filter: crate::resources::TextureFilter::Linear,
                    },
                    None,
                    (size, size),
                )
                .image
                .ordinal as u32
        };
        Self {
            image: RendererImage {
                ordinal: allocate("lightmap"),
            },
            direct: RendererImage {
                ordinal: allocate("direct"),
            },
            image_pixels: vec![255u8; size * size * 4],
            direct_pixels: vec![255u8; size * size * 4],
            cursor_x: 0,
            cursor_y: 0,
            row_height: 0,
            image_dirty_rect: None,
            direct_dirty_rect: None,
        }
    }

    /// Allocate a `width x height` sub-rect with a 1-pixel border on all sides
    /// so bilinear filtering never bleeds into neighboring faces.
    fn try_allocate(&mut self, width: usize, height: usize) -> Option<(usize, usize)> {
        let padded_w = width + 2;
        let padded_h = height + 2;
        if padded_w > LEGACY_LIGHTMAP_ATLAS_SIZE || padded_h > LEGACY_LIGHTMAP_ATLAS_SIZE {
            return None;
        }
        if self.cursor_x + padded_w > LEGACY_LIGHTMAP_ATLAS_SIZE {
            self.cursor_x = 0;
            self.cursor_y += self.row_height;
            self.row_height = 0;
        }
        if self.cursor_y + padded_h > LEGACY_LIGHTMAP_ATLAS_SIZE {
            return None;
        }
        let x = self.cursor_x + 1;
        let y = self.cursor_y + 1;
        self.cursor_x += padded_w;
        self.row_height = self.row_height.max(padded_h);
        Some((x, y))
    }

    /// Blit a `width x height` RGBA8 tile into `(rx, ry)` and duplicate its
    /// outer 1-pixel edges into the gutter to guarantee zero bilinear seam bleed.
    fn blit_tile(dst: &mut [u8], rx: usize, ry: usize, w: usize, h: usize, src: &[u8]) {
        if w == 0 || h == 0 || src.len() < w * h * 4 {
            return;
        }
        let stride = LEGACY_LIGHTMAP_ATLAS_SIZE * 4;
        for row in 0..h {
            let src_row = &src[row * w * 4..(row + 1) * w * 4];
            let dst_off = (ry + row) * stride + rx * 4;
            dst[dst_off..dst_off + w * 4].copy_from_slice(src_row);
            // Left & right 1px gutter clamp
            if rx > 0 {
                dst[dst_off - 4..dst_off].copy_from_slice(&src_row[0..4]);
            }
            if rx + w < LEGACY_LIGHTMAP_ATLAS_SIZE {
                dst[dst_off + w * 4..dst_off + (w + 1) * 4]
                    .copy_from_slice(&src_row[(w - 1) * 4..w * 4]);
            }
        }
        // Top & bottom 1px gutter clamp (including corners)
        let copy_x0 = rx.saturating_sub(1);
        let copy_x1 = (rx + w + 1).min(LEGACY_LIGHTMAP_ATLAS_SIZE);
        let span_bytes = (copy_x1 - copy_x0) * 4;
        if ry > 0 {
            let src_off = ry * stride + copy_x0 * 4;
            let dst_off = (ry - 1) * stride + copy_x0 * 4;
            dst.copy_within(src_off..src_off + span_bytes, dst_off);
        }
        if ry + h < LEGACY_LIGHTMAP_ATLAS_SIZE {
            let src_off = (ry + h - 1) * stride + copy_x0 * 4;
            let dst_off = (ry + h) * stride + copy_x0 * 4;
            dst.copy_within(src_off..src_off + span_bytes, dst_off);
        }
    }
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
    /// Prepared Q3 BSP fog volumes (`LUMP_FOGS`), indexed by 0-based BSP `fogNum`.
    fog_volumes: Vec<Option<crate::materials::fog::FogVolume>>,
    dlight_image: RendererImage,
    noise: RendererNoise,
    raw_remaps: HashMap<usize, crate::material_registrations::SceneMaterialRemap>,
    /// Q2 sky images (`WorldScene.q2Sky`); empty until `with_q2_sky_images`.
    q2_sky_images: Vec<RendererImage>,
    /// Default Q2 worldspawn `"skyrotate"` speed in degrees/sec.
    q2_sky_rotation: f64,
    /// Default Q2 worldspawn `"skyaxis"` rotation axis.
    q2_sky_axis: Vec3f64,
    /// `WorldSceneOptions.q2LightModulate` (relight + fragment lighting).
    q2_light_modulate: f64,
    /// Q3 compiled-sky clip/build state (`SceneShaderRegistry.sky`).
    sky_builder: RefCell<SkyBuilder>,
    /// Static per-surface style snapshots (`staticLightStyles`).
    static_light_styles: RefCell<HashMap<usize, Vec<f64>>>,
    /// Shared 512x512 lightmap atlas pages for Q1 & Q2 faces.
    lightmap_atlas: RefCell<Vec<LightmapAtlasPage>>,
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
    /// Q3 lens-flare billboard texture (`gfx/misc/flare.tga`), loaded during Q3 texture bind.
    flare_image: Option<RendererImage>,
    /// Q3 BSP type-4 flare metadata keyed by surface index: `(origin, rgb_color, normal)`.
    flare_data: HashMap<usize, (Vec3, Vec3, Vec3)>,
    /// Surface index of the active portal/mirror driving the current main view (so behind-the-wall
    /// secondary portal surfaces defer past opaque depth writes instead of bleeding through).
    active_portal_surface: Cell<Option<usize>>,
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
            fog_volumes: Vec::new(),
            dlight_image: RendererImage { ordinal: 0 },
            noise: RendererNoise::new(),
            raw_remaps: HashMap::new(),
            q2_sky_images: Vec::new(),
            q2_sky_rotation: 0.0,
            q2_sky_axis: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            q2_light_modulate: 1.0,
            sky_builder: RefCell::new(SkyBuilder::new()),
            static_light_styles: RefCell::new(HashMap::new()),
            lightmap_atlas: RefCell::new(Vec::new()),
            pending_lightmap_uploads: RefCell::new(Vec::new()),
            shadow_scene: RefCell::new(None),
            static_shadow_world: RefCell::new(None),
            shadow_meshes_vec: RefCell::new(None),
            remap_generation: Cell::new(0),
            flare_image: None,
            flare_data: HashMap::new(),
            active_portal_surface: Cell::new(None),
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
            fog_volumes: Vec::new(),
            dlight_image,
            noise: RendererNoise::new(),
            raw_remaps: HashMap::new(),
            q2_sky_images: Vec::new(),
            q2_sky_rotation: 0.0,
            q2_sky_axis: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            q2_light_modulate: 1.0,
            sky_builder: RefCell::new(SkyBuilder::new()),
            static_light_styles: RefCell::new(HashMap::new()),
            lightmap_atlas: RefCell::new(Vec::new()),
            pending_lightmap_uploads: RefCell::new(Vec::new()),
            shadow_scene: RefCell::new(None),
            static_shadow_world: RefCell::new(None),
            shadow_meshes_vec: RefCell::new(None),
            remap_generation: Cell::new(0),
            flare_image: None,
            flare_data: HashMap::new(),
            active_portal_surface: Cell::new(None),
        }
    }

    /// Q2 sky images in SKY_FACE_SUFFIXES order (`env/<skyname>rt/lf/bk/
    /// ft/up/dn`, `WorldScene.load` Q2 half in `render/scene/world.ts`).
    pub fn with_q2_sky_images(mut self, images: Vec<RendererImage>) -> WorldScene {
        self.q2_sky_images = images;
        self
    }

    /// Override default Q2 sky rotation speed (degrees/sec) and axis.
    pub fn with_q2_sky_rotation(mut self, rotation: f64, axis: Vec3f64) -> WorldScene {
        self.q2_sky_rotation = rotation;
        self.q2_sky_axis = axis;
        self
    }

    /// Default Q2 worldspawn `"skyrotate"` speed in degrees/sec.
    pub fn q2_sky_rotation(&self) -> f64 {
        self.q2_sky_rotation
    }

    /// Default Q2 worldspawn `"skyaxis"` vector.
    pub fn q2_sky_axis(&self) -> Vec3f64 {
        self.q2_sky_axis
    }

    /// Q3 BSP lens-flare metadata keyed by surface index: `(origin, rgb_color, normal)`.
    pub fn flare_entries(&self) -> &HashMap<usize, (Vec3, Vec3, Vec3)> {
        &self.flare_data
    }

    /// Loaded Q3 lens-flare billboard texture, if available.
    pub fn flare_image(&self) -> Option<RendererImage> {
        self.flare_image
    }

    /// Registered 256×32 Q3 `*fog` lookup texture image.
    pub fn fog_image(&self) -> RendererImage {
        self.fog_image
    }

    /// Prepared Q3 BSP fog volumes (`LUMP_FOGS`).
    pub fn fog_volumes(&self) -> &[Option<crate::materials::fog::FogVolume>] {
        &self.fog_volumes
    }

    /// Fog volume entries formatted for [`crate::models_renderer::RendererWorld::fog_entries`].
    pub fn model_fog_entries(&self) -> Vec<crate::models_renderer::FogEntry> {
        self.fog_volumes
            .iter()
            .flatten()
            .map(crate::models_renderer::FogEntry::from_volume)
            .collect()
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

    /// Journal queued relight uploads into the image registry as
    /// `UpdateImage` operations (built level to the surface lightmap
    /// image, direct level to its direct image, in queue order);
    /// drain the registry to the backend afterwards.
    pub fn apply_lightmap_uploads(
        &self,
        images: &std::rc::Rc<crate::resources::SceneImageRegistry>,
    ) -> Result<usize, String> {
        let mut count = 0usize;
        {
            let mut pages = self.lightmap_atlas.borrow_mut();
            for page in pages.iter_mut() {
                if let Some((x0, y0, x1, y1)) = page.image_dirty_rect.take() {
                    if let Some(image) = images.image_at(page.image.ordinal as u64) {
                        let pixels =
                            LightmapAtlasPage::extract_sub_rect(&page.image_pixels, x0, y0, x1, y1);
                        images.update(
                            &image,
                            0,
                            crate::resources::ImageContentLevel::PixelsSubRect {
                                x: x0,
                                y: y0,
                                width: x1 - x0,
                                height: y1 - y0,
                                pixels,
                            },
                        )?;
                        count += 1;
                    }
                }
                if let Some((x0, y0, x1, y1)) = page.direct_dirty_rect.take() {
                    if let Some(image) = images.image_at(page.direct.ordinal as u64) {
                        let pixels = LightmapAtlasPage::extract_sub_rect(
                            &page.direct_pixels,
                            x0,
                            y0,
                            x1,
                            y1,
                        );
                        images.update(
                            &image,
                            0,
                            crate::resources::ImageContentLevel::PixelsSubRect {
                                x: x0,
                                y: y0,
                                width: x1 - x0,
                                height: y1 - y0,
                                pixels,
                            },
                        )?;
                        count += 1;
                    }
                }
            }
        }
        let uploads = self.take_lightmap_uploads();
        let mut pending: std::collections::HashMap<usize, ImageLevel> =
            std::collections::HashMap::new();
        for (index, level) in uploads {
            match pending.remove(&index) {
                None => {
                    pending.insert(index, level);
                }
                Some(built) => {
                    let Some(surface) = self
                        .surfaces
                        .get(index)
                        .filter(|s| s.index == index)
                        .or_else(|| self.surfaces.iter().find(|s| s.index == index))
                    else {
                        continue;
                    };
                    let WorldSurfaceKind::Legacy {
                        lightmap: Some(def),
                        ..
                    } = &surface.kind
                    else {
                        continue;
                    };
                    for (staged, content) in [(def.image, built), (def.direct, level)] {
                        let Some(image) = images.image_at(staged.ordinal as u64) else {
                            continue;
                        };
                        images.update(
                            &image,
                            0,
                            crate::resources::ImageContentLevel::Pixels(content),
                        )?;
                        count += 1;
                    }
                }
            }
        }
        Ok(count)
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

    fn remap(
        &self,
        surface: &WorldSurface,
    ) -> Option<&crate::material_registrations::SceneMaterialRemap> {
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
            min: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            max: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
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

fn dlight_material_of(
    compiled: &CompiledMaterial,
) -> crate::materials::dlight::DlightCompiledMaterial {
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
        Some(model) => crate::view::world_point(local, model).unwrap_or(Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }),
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
                .map(|vertex| normalize3(f32_vec_of(vertex.normal)))
                .collect(),
        ),
        Some(model) => (
            geometry
                .vertices
                .iter()
                .map(|vertex| {
                    world_point(f32_vec_of(vertex.position), model).unwrap_or(Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    })
                })
                .collect(),
            geometry
                .vertices
                .iter()
                .map(|vertex| {
                    normalize3(
                        world_vector(f32_vec_of(vertex.normal), model).unwrap_or(Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 1.0,
                        }),
                    )
                })
                .collect(),
        ),
    }
}

fn local_lights(
    lights: &[DynamicLight],
    model: &ViewModelTransform,
) -> Result<Vec<DynamicLight>, String> {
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
        self.frustum_culls_with_frustum(surface, input, model, None)
    }

    fn frustum_culls_with_frustum(
        &self,
        surface: &WorldSurface,
        input: &WorldViewInput,
        model: Option<&ViewModelTransform>,
        cached_frustum: Option<&[Plane]>,
    ) -> Result<bool, String> {
        if input.no_cull {
            return Ok(false);
        }
        match &surface.kind {
            WorldSurfaceKind::Legacy { .. } => {
                if let Some(frustum) = cached_frustum {
                    Ok(!bounds_in_frustum(&surface.bounds, frustum))
                } else {
                    Ok(!bounds_in_frustum(
                        &surface.bounds,
                        &camera_frustum(&input.camera),
                    ))
                }
            }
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
                let surface = self
                    .surfaces
                    .get(*index)
                    .filter(|surface| surface.index == *index)
                    .or_else(|| self.surfaces.iter().find(|surface| surface.index == *index))?;
                if surface.is_q3()
                    || (surface.index >= range.first && surface.index < range.first + range.count)
                {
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
            let batch_key = |surface: &WorldSurface| -> (u32, u32) {
                match &surface.kind {
                    WorldSurfaceKind::Legacy {
                        material, lightmap, ..
                    } => {
                        let tex = match material {
                            LegacyMaterial::Q1(q1) => q1.texture.ordinal,
                            LegacyMaterial::Q2(q2) => {
                                q2.frames.first().map_or(0, |img| img.ordinal)
                            }
                        };
                        let lm = lightmap.as_ref().map_or(0, |lm| lm.direct.ordinal);
                        (lm, tex)
                    }
                    WorldSurfaceKind::Q3 { compiled, .. } => (compiled.finished.sort as u32, 0),
                }
            };
            let mut keyed: Vec<(f64, (u32, u32), usize, &WorldSurface)> = surfaces
                .into_iter()
                .enumerate()
                .map(|(position, surface)| {
                    let order_rank = Self::surface_order_rank(surface, self);
                    let bk = if input.single_pass_lightmaps && order_rank < 9.0 {
                        batch_key(surface)
                    } else {
                        (0, 0)
                    };
                    (order_rank, bk, position, surface)
                })
                .collect();
            keyed.sort_by(|a, b| {
                let mut order = a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal);
                if order == std::cmp::Ordering::Equal {
                    if a.0 == 9.0 {
                        order = b.2.cmp(&a.2);
                    } else if input.single_pass_lightmaps && a.0 < 9.0 {
                        // Group opaque Q1/Q2 walls by (lightmap_atlas_page, diffuse_tex) so
                        // `merge_draw_operations` collapses thousands of faces into ~30-80 draw calls.
                        order = a.1.cmp(&b.1);
                    }
                }
                order
            });
            surfaces = keyed.into_iter().map(|(_, _, _, s)| s).collect();
        }
        let cached_frustum = if !input.no_cull && !self.q3_world {
            Some(camera_frustum(&input.camera))
        } else {
            None
        };
        let mut operations = Vec::with_capacity(surfaces.len());
        let mut deferred_fullbrights: Vec<(u32, DrawBatch)> = Vec::new();
        let mut deferred_q1_sky_overlays: Vec<(u32, DrawBatch)> = Vec::new();
        let mut q2_sky_acc = Q2SkyAccumulator::new();
        let mut sky_visible = false;
        for surface in surfaces {
            let admitted = match admission.as_deref_mut() {
                None => true,
                Some(admission) => admit_surface(admission, self.world_id, surface.index),
            };
            if !admitted {
                continue;
            }
            if self.frustum_culls_with_frustum(surface, input, None, cached_frustum.as_deref())? {
                continue;
            }
            // Batch all visible Q2 skybox faces into one Q2SkyAccumulator pass per frame
            // (`R_ClearSkyBox` / `R_AddSkySurface` / `R_DrawSkyBox`) instead of emitting
            // redundant per-face skybox draws.
            if let WorldSurfaceKind::Legacy {
                material, q1_sky, ..
            } = &surface.kind
            {
                if self.selected_material(surface).is_none()
                    && !self.raw_remaps.contains_key(&surface.index)
                {
                    let is_batched_q2_sky = (q1_sky.is_some() && input.source_sky.is_some())
                        || (legacy_sky(material) && q1_sky.is_none() && material.is_q2());
                    if is_batched_q2_sky {
                        let backfacing = surface.plane.is_some_and(|plane| {
                            dot3(input.camera.origin, plane.normal) - plane.distance < -0.01
                        });
                        if !backfacing {
                            q2_sky_acc
                                .add_geometry(&surface.geometry, f64_vec_of(input.camera.origin))?;
                            sky_visible = true;
                        }
                        continue;
                    }
                    if legacy_sky(material) {
                        sky_visible = true;
                    }
                }
            } else if let WorldSurfaceKind::Q3 { compiled, .. } = &surface.kind {
                if compiled.finished.iterator.kind
                    == crate::materials::material_iterator::MaterialIteratorKind::Sky
                {
                    sky_visible = true;
                }
            }
            let incoming = self.world_incoming_mask(input, surface.index)?;
            let mask = self.frontend_q3_mask(surface, incoming as f64, &input.q3_lights)?;
            let order = self.outgoing_order(surface, input, SourceEntityOrder::World, mask);
            let mut surf_ops = self.surface_operations(surface, input, None, None, mask, order)?;
            // In single-pass lightmap mode, opaque Q1 walls with a fullbright glow mask emit
            // `[opaque_wall, additive_fullbright_equal_depth]`. Deferring the additive Equal-depth
            // fullbright pass until after opaque walls keeps both wall runs AND fullbright runs
            // contiguous so `merge_draw_operations` collapses thousands of draw calls into dozens!
            if input.single_pass_lightmaps && surf_ops.len() == 1 {
                if let Some(SceneOperation::Group(group)) = surf_ops.first_mut() {
                    if group.operations.len() == 1 {
                        match group.order {
                            SceneGroupOrder::Sequence {
                                phase: SequencePhase::Opaque,
                            } => {
                                if let Some(RenderOperation::Draw { batches }) =
                                    group.operations.first_mut()
                                {
                                    if batches.len() == 2
                                        && batches[0].state.depth_write
                                        && !batches[1].state.depth_write
                                        && batches[1].state.depth_test
                                            == crate::submissions::DepthTest::Equal
                                        && batches[1].state.blend_source == BlendFactor::One
                                        && batches[1].state.blend_destination == BlendFactor::One
                                    {
                                        let fb_batch = batches.pop().expect("fullbright batch");
                                        let fb_ord = match fb_batch.texture.as_ref() {
                                            crate::submissions::TextureBinding::BindImage {
                                                image,
                                            } => image.ordinal,
                                            _ => 0,
                                        };
                                        deferred_fullbrights.push((fb_ord, fb_batch));
                                    }
                                }
                            }
                            SceneGroupOrder::Sequence {
                                phase: SequencePhase::Sky,
                            } => {
                                // Q1 dual-layer sky emits `[solid, overlay]` per face; deferring the
                                // overlay layer collapses hundreds of interleaved sky faces into 2 batches!
                                if let Some(RenderOperation::Draw { batches }) =
                                    group.operations.first_mut()
                                {
                                    if batches.len() == 2
                                        && batches[0].state.blend_source == BlendFactor::One
                                        && batches[0].state.blend_destination == BlendFactor::Zero
                                        && batches[1].state.blend_source == BlendFactor::SrcAlpha
                                        && batches[1].state.blend_destination
                                            == BlendFactor::OneMinusSrcAlpha
                                    {
                                        let sky_ov = batches.pop().expect("sky overlay batch");
                                        let ov_ord = match sky_ov.texture.as_ref() {
                                            crate::submissions::TextureBinding::BindImage {
                                                image,
                                            } => image.ordinal,
                                            _ => 0,
                                        };
                                        deferred_q1_sky_overlays.push((ov_ord, sky_ov));
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            operations.extend(surf_ops);
        }
        if !deferred_q1_sky_overlays.is_empty() {
            deferred_q1_sky_overlays.sort_by_key(|(ord, _)| *ord);
            let sky_batches: Vec<DrawBatch> = deferred_q1_sky_overlays
                .into_iter()
                .map(|(_, b)| b)
                .collect();
            operations.push(SceneOperation::Group(sequence_draw_group(
                SequencePhase::Sky,
                sky_batches,
            )));
        }
        if !deferred_fullbrights.is_empty() {
            deferred_fullbrights.sort_by_key(|(ord, _)| *ord);
            let fb_batches: Vec<DrawBatch> =
                deferred_fullbrights.into_iter().map(|(_, b)| b).collect();
            operations.push(SceneOperation::Group(sequence_draw_group(
                SequencePhase::Opaque,
                fb_batches,
            )));
        }
        if !q2_sky_acc.is_empty() {
            let sky = match (&input.source_sky, &input.q2_sky) {
                (Some(sky), _) => sky.clone(),
                (None, Some(sky)) => sky.clone(),
                (None, None) => Q2SkyView {
                    images: self.q2_sky_images.clone(),
                    rotation: self.q2_sky_rotation,
                    auto_rotate: self.q2_sky_rotation != 0.0,
                    axis: self.q2_sky_axis,
                },
            };
            if sky.images.len() == 6 {
                let project = self.sky_project(input, None);
                let mut sky_ops = vec![RenderOperation::DepthRange { range: [1.0, 1.0] }];
                sky_ops.extend(q2_sky_acc.finish(
                    f64_vec_of(input.camera.origin),
                    &sky,
                    input.time,
                    &project,
                )?);
                sky_ops.push(RenderOperation::DepthRange {
                    range: input.depth_range,
                });
                operations.push(SceneOperation::Group(crate::submissions::SceneGroup {
                    order: SceneGroupOrder::Sequence {
                        phase: SequencePhase::Sky,
                    },
                    operations: sky_ops,
                }));
            }
        }
        if sky_visible {
            if let (Some((sun_dir, sun_color, sun_size)), Some(flare_img)) =
                (input.sun_flare, self.flare_image)
            {
                if let Some(batch) = crate::flare::prepare_q3_sun_flare(
                    sun_dir,
                    sun_color,
                    sun_size,
                    &input.camera,
                    flare_img,
                )? {
                    operations.push(SceneOperation::Group(
                        crate::submissions::sequence_draw_group(SequencePhase::Sky, vec![batch]),
                    ));
                }
            }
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
            let incoming = crate::materials::dlight::bmodel_dlight_mask(&transformed, &bounds);
            let mask_lights = transformed.clone();
            (transformed, incoming, mask_lights)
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
            let Some(surface) = self
                .surfaces
                .get(target)
                .filter(|surface| surface.index == target)
                .or_else(|| self.surfaces.iter().find(|surface| surface.index == target))
            else {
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
                surface,
                input,
                Some(transform),
                Some(&lights),
                mask,
                order,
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
            WorldSurfaceKind::Q3 {
                kind, flare, skip, ..
            } => self.surface_type(kind, *flare, *skip),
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
        if self.selected_material(surface).is_none()
            && !self.raw_remaps.contains_key(&surface.index)
        {
            // Q2 warp surfaces without sky render nothing
            // (`WorldScene.surfaceOperations` in `render/scene/world.ts`).
            if material.is_q2()
                && (to_int32(material.q2_flags()) & 128) != 0
                && (to_int32(material.q2_flags()) & 4) == 0
            {
                return Ok(Vec::new());
            }
            if !surface.underwater {
                if let Some(plane) = surface.plane {
                    let view_origin = match model {
                        None => input.camera.origin,
                        Some(model) => local_point(input.camera.origin, model)?,
                    };
                    if dot3(view_origin, plane.normal) - plane.distance < -0.01 {
                        return Ok(Vec::new());
                    }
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
                    None => Err("Sky surface requires Q1 sky solid/overlay layers".to_string()),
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
        let mirrored = model.is_some_and(|_model| scale < 0.0);
        let cull = if surface.underwater {
            crate::submissions::CullMode::None
        } else if mirror != mirrored {
            crate::submissions::CullMode::Back
        } else {
            crate::submissions::CullMode::Front
        };
        // Portal child views and SURF_UNDERWATER vertex-warped polygons keep the clip-space path.
        let world_space = !surface.underwater
            && input.world_space_batches
            && matches!(input.camera.clip, ClipKind::None);
        let batches: Vec<DrawBatch> = if world_space {
            let projection = |point: Vec3f64| world_space_point(point, model, scale);
            self.legacy_batches(
                input,
                material,
                fullbright,
                lightmap,
                surface,
                model,
                cull,
                &projection,
            )
            .into_iter()
            .map(|batch| legacy_batch_to_draw_batch(batch, true))
            .collect()
        } else {
            let projector = create_view_projector(&input.camera, model)?;
            let underwater = surface.underwater;
            let time = input.time;
            let projection = |point: Vec3f64| {
                let warped = if underwater {
                    warp_underwater_point(point, time)
                } else {
                    point
                };
                projector_point(&projector, warped)
            };
            self.legacy_batches(
                input,
                material,
                fullbright,
                lightmap,
                surface,
                model,
                cull,
                &projection,
            )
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
            vec![batch(layers.solid, false), batch(layers.overlay, true)],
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
        let source_lights: &[SurfaceDynamicLight] =
            if material.is_q2() && input.q2_fragment_has_lights {
                &[]
            } else {
                &input.surface_lights
            };
        // Zero-allocation fast path when no dynamic light reaches this face and the
        // cached static lightmap already matches the current light styles.
        let any_world_light_reaches =
            if source_lights.is_empty() || lightmap.face.lighting.is_none() {
                false
            } else if model.is_none() {
                source_lights
                    .iter()
                    .any(|light| dynamic_light_reaches_face(&lightmap.face, light))
            } else {
                true
            };
        if !any_world_light_reaches {
            let cache = self.static_light_styles.borrow();
            if let Some(cached) = cache.get(&surface.index) {
                let mut idx = 0usize;
                let mut matches = cached.first().copied() == Some(self.q2_light_modulate);
                idx += 1;
                if matches {
                    for &style_index in &lightmap.face.styles {
                        if style_index == 255 {
                            break;
                        }
                        if material.is_q1() {
                            let Some(&value) = input.q1_styles.get(style_index as usize) else {
                                matches = false;
                                break;
                            };
                            if cached.get(idx).copied() != Some(value) {
                                matches = false;
                                break;
                            }
                            idx += 1;
                        } else {
                            let Some(rgb) =
                                input.q2_styles.get(style_index as usize).map(|s| s.rgb)
                            else {
                                matches = false;
                                break;
                            };
                            if cached.get(idx).copied() != Some(rgb.x)
                                || cached.get(idx + 1).copied() != Some(rgb.y)
                                || cached.get(idx + 2).copied() != Some(rgb.z)
                            {
                                matches = false;
                                break;
                            }
                            idx += 3;
                        }
                    }
                    if matches && idx == cached.len() {
                        return Ok(());
                    }
                }
            }
        }
        let local_lights: Vec<SurfaceDynamicLight> = if source_lights.is_empty() {
            Vec::new()
        } else {
            match model {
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
                    .ok_or_else(|| {
                        format!(
                            "Scene world style {index} outside {}",
                            input.q1_styles.len()
                        )
                    })?;
                styles.push(value);
            } else {
                let rgb = input
                    .q2_styles
                    .get(*index as usize)
                    .map(|style| style.rgb)
                    .ok_or_else(|| {
                        format!(
                            "Scene world style {index} outside {}",
                            input.q2_styles.len()
                        )
                    })?;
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
            build_q1_lightmap(
                &lightmap.face,
                &input.q1_styles,
                Some(lightmap.encoding),
                false,
                &lights,
            )
        } else {
            build_q2_lightmap(
                &lightmap.face,
                &input.q2_styles,
                self.q2_light_modulate,
                "0",
                &lights,
            )
        };
        let direct = direct_lightmap_pixels(&built);
        if let Some(slot) = lightmap.atlas_slot {
            let mut pages = self.lightmap_atlas.borrow_mut();
            if let Some(page) = pages.get_mut(slot.page) {
                if !input.single_pass_lightmaps {
                    LightmapAtlasPage::blit_tile(
                        &mut page.image_pixels,
                        slot.x,
                        slot.y,
                        slot.width,
                        slot.height,
                        &built.image.pixels,
                    );
                    LightmapAtlasPage::mark_dirty_rect(
                        &mut page.image_dirty_rect,
                        slot.x,
                        slot.y,
                        slot.width,
                        slot.height,
                    );
                }
                LightmapAtlasPage::blit_tile(
                    &mut page.direct_pixels,
                    slot.x,
                    slot.y,
                    slot.width,
                    slot.height,
                    &direct.pixels,
                );
                LightmapAtlasPage::mark_dirty_rect(
                    &mut page.direct_dirty_rect,
                    slot.x,
                    slot.y,
                    slot.width,
                    slot.height,
                );
                return Ok(());
            }
        }
        self.pending_lightmap_uploads
            .borrow_mut()
            .push((surface.index, built.image));
        self.pending_lightmap_uploads
            .borrow_mut()
            .push((surface.index, direct));
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn legacy_batches(
        &self,
        input: &WorldViewInput,
        material: &LegacyMaterial,
        fullbright: Option<RendererImage>,
        lightmap: Option<&LegacyLightmapDef>,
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
            q1_lightmap_encoding: lightmap
                .map(|lm| lm.encoding)
                .unwrap_or(BuiltLightmapEncoding::Rgb),
            translucent_lightmap: lightmap.map(|lm| lm.direct),
            single_pass_lightmaps: input.single_pass_lightmaps,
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
                rotation: self.q2_sky_rotation,
                auto_rotate: self.q2_sky_rotation != 0.0,
                axis: self.q2_sky_axis,
            },
        };
        let project = self.sky_project(input, model);
        if sky.images.len() != 6 {
            return Ok(Vec::new());
        }
        let mut operations = vec![RenderOperation::DepthRange { range: [1.0, 1.0] }];
        operations.extend(q2_sky_sides(
            &surface.geometry,
            f64_vec_of(input.camera.origin),
            &sky,
            input.time,
            &project,
        )?);
        operations.push(RenderOperation::DepthRange {
            range: input.depth_range,
        });
        Ok(operations)
    }

    fn sky_project(
        &self,
        input: &WorldViewInput,
        model: Option<&ViewModelTransform>,
    ) -> Box<dyn Fn(Vec3f64) -> Vec4> {
        // RenderOperation::SkySide is always rasterized in clip space by both GL and CPU backends.
        let projector = create_view_projector(&input.camera, model).expect("sky projector");
        Box::new(move |point: Vec3f64| projector.point(f32_vec_of(point)))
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
                                            .ok_or_else(|| {
                                                "Sky face vertex is outside its geometry"
                                                    .to_string()
                                            })?;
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
                            image: RendererImage {
                                ordinal: image.ordinal as u32,
                            },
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
            operations.push(RenderOperation::DepthRange {
                range: input.depth_range,
            });
            operations
        };
        Ok(vec![SceneOperation::Group(
            crate::submissions::SceneGroup {
                order: group_order,
                operations,
            },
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
        // Sky frontend path: cloud coordinates are already generated
        // into `clouds`, so evaluate stages directly (the guarded
        // `prepare_material_batches` entry rejects sky materials).
        Ok(
            crate::materials::evaluate::evaluate_material_passes(compiled, clouds, &context)
                .into_iter()
                .map(|batch| legacy_batch_to_draw_batch(batch, false))
                .collect(),
        )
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
            time_offset: self
                .remap(surface)
                .map(|remap| remap.time_offset)
                .unwrap_or(0.0),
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

    fn q3_fog_stage(
        &self,
        surface: &WorldSurface,
        input: &WorldViewInput,
        model: Option<&ViewModelTransform>,
    ) -> Option<crate::materials::evaluate::FogVolumeStage> {
        let fog_index = match &surface.kind {
            WorldSurfaceKind::Q3 { fog_index, .. } if *fog_index >= 0 => *fog_index as usize,
            _ => return None,
        };
        let volume = self.fog_volumes.get(fog_index).copied().flatten()?;
        let world_coords = crate::materials::fog::fog_coordinates(
            &volume,
            f64_vec_of(input.camera.origin),
            f64_vec_of(input.camera.axis.forward),
        );
        let coordinates: Box<dyn Fn(Vec3f64) -> Vec2f64> = match model {
            None => world_coords,
            Some(model) => {
                let model = model.clone();
                Box::new(move |point: Vec3f64| {
                    let world = crate::view::world_point(f32_vec_of(point), &model)
                        .unwrap_or_else(|_| f32_vec_of(point));
                    world_coords(f64_vec_of(world))
                })
            }
        };
        let identity = input.identity_light;
        Some(crate::materials::evaluate::FogVolumeStage {
            coordinates,
            texture: crate::submissions::TextureBinding::BindImage {
                image: Rc::new(self.fog_image),
            },
            color: Vec4f64 {
                x: (volume.color.x * identity).clamp(0.0, 1.0),
                y: (volume.color.y * identity).clamp(0.0, 1.0),
                z: (volume.color.z * identity).clamp(0.0, 1.0),
                w: 1.0,
            },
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
        self.prepare_views_with_child_ops(input, portals, admission, &mut |_| Ok(Vec::new()))
    }

    /// Like [`prepare_views`], but lets the caller build extra trailing operations
    /// (e.g. world entities + third-person player model reflection) for the portal/mirror child view.
    pub fn prepare_views_with_child_ops(
        &self,
        input: &WorldViewInput,
        portals: &[PortalEntity],
        admission: Option<&mut WorldSurfaceAdmission>,
        child_ops_fn: &mut dyn FnMut(&WorldViewInput) -> Result<Vec<SceneOperation>, String>,
    ) -> Result<Vec<PreparedWorldView>, String> {
        if input.no_world_model {
            return Ok(vec![self.prepare_view(input, admission)?]);
        }
        let mut result: Vec<PreparedWorldView> = Vec::new();
        let mut active_portal_idx: Option<usize> = None;
        if matches!(input.camera.clip, ClipKind::None) && !portals.is_empty() {
            let mut visible: Vec<&WorldSurface> = input
                .visible_surfaces
                .iter()
                .filter_map(|index| self.surfaces.iter().find(|surface| surface.index == *index))
                .collect();
            // Prefer the closest visible portal/mirror surface to the camera so a foreground
            // mirror always wins over a behind-the-wall teleporter portal surface.
            let cam_o = input.camera.origin;
            visible.sort_by(|a, b| {
                let dist_sq = |s: &WorldSurface| -> f32 {
                    let cx = (s.bounds.min.x + s.bounds.max.x) * 0.5 - cam_o.x;
                    let cy = (s.bounds.min.y + s.bounds.max.y) * 0.5 - cam_o.y;
                    let cz = (s.bounds.min.z + s.bounds.max.z) * 0.5 - cam_o.z;
                    cx * cx + cy * cy + cz * cz
                };
                dist_sq(a)
                    .partial_cmp(&dist_sq(b))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            for surface in visible {
                let portal = self.portal_candidate(surface, input, portals)?;
                let Some(child) = portal else { continue };
                active_portal_idx = Some(surface.index);
                let mut child_input = input.clone();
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
                    child_input.surface_masks =
                        child_visibility.surface_dlight_masks.into_iter().collect();
                }
                child_input.camera = child.camera;
                child_input.world_space_batches = false;
                child_input.trailing_operations = child_ops_fn(&child_input)?;
                let mut child_admission = if input.source_view.is_some() {
                    Some(create_world_surface_admission())
                } else {
                    None
                };
                self.active_portal_surface.set(None);
                result.push(self.prepare_view(&child_input, child_admission.as_mut())?);
                break;
            }
        }
        self.active_portal_surface.set(active_portal_idx);
        let main_view = self.prepare_view(input, admission);
        self.active_portal_surface.set(None);
        result.push(main_view?);
        Ok(result)
    }

    fn portal_candidate(
        &self,
        surface: &WorldSurface,
        input: &WorldViewInput,
        portals: &[PortalEntity],
    ) -> Result<Option<crate::portal::PortalCamera>, String> {
        let Some(plane) = surface.plane else {
            return Ok(None);
        };
        let (sort, portal_range) = match &surface.kind {
            WorldSurfaceKind::Q3 { compiled, .. } => (
                compiled.finished.sort as f64,
                compiled.material.portal_range,
            ),
            WorldSurfaceKind::Legacy { .. } => {
                let Some(material) = self.selected_material(surface) else {
                    return Ok(None);
                };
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
        if portal_surface_offscreen(
            &vertices,
            &indices,
            &input.camera,
            portal_range as f32,
            child.mirror,
        )? {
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
        if self.remap_generation.get()
            != self
                .static_shadow_world
                .borrow()
                .as_ref()
                .map(|cache| cache.generation)
                .unwrap_or(u64::MAX)
        {
            *self.static_shadow_world.borrow_mut() = None;
        }
        let range = self.worldspawn_range();
        let needs_world = options.enabled
            && lights.iter().any(|light| match light.profile {
                SceneLightProfile::Q2 { cone, shadow, .. } => {
                    light.radius > 0.0
                        && (cone.is_some() || matches!(shadow, Q2SceneShadow::Cast { .. }))
                }
                _ => false,
            });
        *self.shadow_meshes_vec.borrow_mut() = None;
        if needs_world {
            let cached_ok = self
                .static_shadow_world
                .borrow()
                .as_ref()
                .is_some_and(|cache| {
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
                            indices: geometry.indices.iter().map(|index| *index as u32).collect(),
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
                    scene.prepare(
                        images,
                        lights,
                        &ShadowWorldInput::World(&cache.world),
                        &all_casters,
                        options,
                    )?
                } else if let Some(meshes) = self.shadow_meshes_vec.borrow().as_ref() {
                    scene.prepare(
                        images,
                        lights,
                        &ShadowWorldInput::Meshes(meshes),
                        &all_casters,
                        options,
                    )?
                } else {
                    scene.prepare(
                        images,
                        lights,
                        &ShadowWorldInput::Meshes(&[]),
                        &all_casters,
                        options,
                    )?
                }
            } else {
                scene.prepare(
                    images,
                    lights,
                    &ShadowWorldInput::Meshes(&[]),
                    &all_casters,
                    options,
                )?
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
                    .map(|vertex| {
                        world_point(f32_vec_of(vertex.position), transform).unwrap_or(Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 0.0,
                        })
                    })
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
        if let WorldSurfaceKind::Q3 {
            compiled, flare, ..
        } = &surface.kind
        {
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
            let time_offset = self
                .remap(surface)
                .map(|remap| remap.time_offset)
                .unwrap_or(0.0);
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
        if flare {
            if let (Some(&(origin, color, normal)), Some(flare_img)) =
                (self.flare_data.get(&surface.index), self.flare_image)
            {
                let (draw_intensity, depth_tested) = match &input.flare_intensities {
                    Some(map) => (map.get(&surface.index).copied().unwrap_or(0.0), true),
                    None => (1.0, false),
                };
                if let Some(batch) = crate::flare::prepare_q3_flare_billboard(
                    origin,
                    color,
                    Some(normal),
                    draw_intensity,
                    &input.camera,
                    flare_img,
                    input.depth_range,
                    depth_tested,
                )? {
                    let group = crate::submissions::sequence_draw_group(
                        SequencePhase::Translucent,
                        vec![batch],
                    );
                    return Ok(vec![SceneOperation::Group(group)]);
                }
            }
            return Ok(Vec::new());
        }
        if skip {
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
                    )?)])
                }
            };
        }
        if compiled
            .material
            .surface_parameters
            .iter()
            .any(|flag| flag == "nodraw")
        {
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
                    )?)])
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
        let mut context =
            self.q3_base_context(surface, input, model, input.depth_range, &project)?;
        context.dynamic_light_batches = Some(&dyn_lights);
        context.fog = self.q3_fog_stage(surface, input, model);
        let mut batches: Vec<DrawBatch> =
            prepare_material_batches(compiled, &surface.geometry, &context)
                .into_iter()
                .map(|batch| legacy_batch_to_draw_batch(batch, false))
                .collect();
        let mirrored = model.is_some_and(|_model| scale < 0.0);
        if mirror != mirrored {
            for batch in &mut batches {
                batch.state.cull = match batch.state.cull {
                    crate::submissions::CullMode::None => crate::submissions::CullMode::None,
                    crate::submissions::CullMode::Front => crate::submissions::CullMode::Back,
                    crate::submissions::CullMode::Back => crate::submissions::CullMode::Front,
                };
            }
        }
        // Non-active secondary portal surfaces (e.g. a behind-the-wall teleporter portal while
        // looking at a foreground mirror in `q3dm0`) defer to the translucent phase so opaque walls
        // and the active mirror's depthWrite clip them properly instead of bleeding through!
        let defer_secondary_portal = compiled.finished.sort == 1
            && self
                .active_portal_surface
                .get()
                .is_some_and(|active| active != surface.index);
        let group = if defer_secondary_portal {
            SceneOperation::Group(crate::submissions::sequence_draw_group(
                SequencePhase::Translucent,
                batches,
            ))
        } else {
            match order {
                None => {
                    SceneOperation::Group(compiled_draw_group(compiled_facet(compiled), batches))
                }
                Some(order) => {
                    let Some(material) = self.selected_material(surface) else {
                        return Err("Source world surface lost its shader".to_string());
                    };
                    SceneOperation::Group(source_draw_group(material.clone(), order, batches)?)
                }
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
        if !input.inline_models.is_empty() {
            // Lightweight base input for inline models: omits `visible_surfaces`,
            // `surface_masks`, `inline_models`, and `trailing_operations` so we
            // never deep-clone every entity's vertex arrays once per brush door!
            let mut child = WorldViewInput {
                visible_surfaces: Vec::new(),
                surface_masks: HashMap::new(),
                inline_models: Vec::new(),
                trailing_operations: Vec::new(),
                ..input.clone()
            };
            let base_rgba = input.entity_rgba;
            for model in &input.inline_models {
                child.animation_frame = model.animation_frame;
                child.alternate_animation = model.alternate_animation;
                child.entity_rgba = model.entity_rgba.unwrap_or(base_rgba);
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
        let active_q1_fog = if input.no_world_model {
            None
        } else {
            input.q1_fog.filter(|f| f.density > 0.0)
        };
        let operations = if active_q1_fog.is_some() {
            let fogged = fog_scene_operations(&finished, active_q1_fog);
            merge_draw_operations(&fogged)
        } else {
            merge_draw_operations(&finished)
        };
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
            let Some(surface) = self.surfaces.iter().find(|surface| surface.index == *index) else {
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
                // Back-side faces face along the negated plane.
                let plane = geometry.planes.get(face.plane as usize).map(|plane| {
                    if face.back {
                        Plane {
                            normal: Vec3 {
                                x: -plane.plane.normal.x,
                                y: -plane.plane.normal.y,
                                z: -plane.plane.normal.z,
                            },
                            distance: -plane.plane.distance,
                        }
                    } else {
                        plane.plane
                    }
                });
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
        let model_bounds: Vec<Bounds> = geometry.models.iter().map(|model| model.bounds).collect();
        Self::with_surfaces(
            surfaces,
            ranges,
            model_bounds,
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
                // Back-side faces face along the negated plane.
                let plane = geometry.planes.get(face.plane as usize).map(|plane| {
                    if face.back {
                        Plane {
                            normal: Vec3 {
                                x: -plane.plane.normal.x,
                                y: -plane.plane.normal.y,
                                z: -plane.plane.normal.z,
                            },
                            distance: -plane.plane.distance,
                        }
                    } else {
                        plane.plane
                    }
                });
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
        let model_bounds: Vec<Bounds> = geometry.models.iter().map(|model| model.bounds).collect();
        let mut scene = Self::with_surfaces(
            surfaces,
            ranges,
            model_bounds,
            0,
            RendererImage { ordinal: 0 },
            RendererImage { ordinal: 0 },
        );
        let (sky_rotation, sky_axis) = parse_q2_worldspawn_sky(&geometry.entities);
        scene.q2_sky_rotation = sky_rotation;
        scene.q2_sky_axis = sky_axis;
        scene
    }

    /// Q3 shader surfaces from `Q3WorldGeometryFull` with implicit
    /// compiled materials (white stage) so the established `prepare_*`
    /// emission path drives real geometry.
    pub fn from_decoded_q3(geometry: &Q3WorldGeometryFull) -> WorldScene {
        // Pre-tessellate all Q3 Bezier patches and stitch shared edges across
        // each LOD group (`R_StitchAllPatches` + `R_FixSharedVertexLodError`) so
        // adjacent curved patches have zero T-junction seam cracks.
        let mut patch_indices: Vec<usize> = Vec::new();
        let mut patch_grids: Vec<crate::patch_lod::PatchGrid> = Vec::new();
        for (index, surface) in geometry.surfaces.iter().enumerate() {
            if matches!(
                surface.kind,
                quake_contracts::scene::Q3BspSurfaceKind::Patch
            ) && surface.width >= 3
                && surface.height >= 3
            {
                let points: Vec<crate::patch_lod::BspVertex> = geometry
                    .vertices
                    .iter()
                    .skip(surface.vertices.first as usize)
                    .take(surface.vertices.count as usize)
                    .map(|vertex| crate::patch_lod::BspVertex {
                        position: vertex.position,
                        tex_coord: vertex.tex_coord,
                        lightmap_coord: vertex.lightmap_coord,
                        normal: vertex.normal,
                        color: vertex.color,
                    })
                    .collect();
                if let Ok(mesh) = crate::patch_lod::tessellate_patch(
                    &points,
                    i64::from(surface.width),
                    i64::from(surface.height),
                    4.0,
                ) {
                    let grid = crate::patch_lod::create_patch_grid(
                        mesh,
                        surface.lightmap.vectors[0],
                        surface.lightmap.vectors[1],
                    );
                    patch_indices.push(index);
                    patch_grids.push(grid);
                }
            }
        }
        let stitched_grids = crate::patch_lod::stitch_patch_lods(patch_grids);
        let mut stitched_patches: HashMap<usize, MaterialGeometry> =
            HashMap::with_capacity(patch_indices.len());
        for (surface_index, grid) in patch_indices.into_iter().zip(stitched_grids) {
            stitched_patches.insert(surface_index, patch_mesh_to_material_geometry(&grid.mesh));
        }

        let mut surfaces = Vec::new();
        let mut flare_data: HashMap<usize, (Vec3, Vec3, Vec3)> = HashMap::new();
        for (index, surface) in geometry.surfaces.iter().enumerate() {
            let geometry_out = match stitched_patches.remove(&index) {
                Some(stitched) => stitched,
                None => q3_surface_geometry(geometry, surface),
            };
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
                quake_contracts::scene::Q3BspSurfaceKind::Flare => Q3BspSurfaceKind::Flare,
                quake_contracts::scene::Q3BspSurfaceKind::Patch => Q3BspSurfaceKind::Patch,
                quake_contracts::scene::Q3BspSurfaceKind::Triangles => Q3BspSurfaceKind::Triangles,
                quake_contracts::scene::Q3BspSurfaceKind::Planar => Q3BspSurfaceKind::Planar,
            };
            let is_flare = kind == Q3BspSurfaceKind::Flare;
            if is_flare {
                flare_data.insert(
                    index,
                    (
                        surface.lightmap.origin,
                        surface.lightmap.vectors[0],
                        surface.lightmap.vectors[2],
                    ),
                );
            }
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
                is_flare,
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
        let model_bounds: Vec<Bounds> = geometry.models.iter().map(|model| model.bounds).collect();
        let mut scene = Self::with_surfaces(
            surfaces,
            ranges,
            model_bounds,
            0,
            RendererImage { ordinal: 0 },
            RendererImage { ordinal: 0 },
        );
        scene.flare_data = flare_data;
        scene
    }

    /// Classic per-face lightmap definition from a face's texinfo
    /// projection over its world-space vertices (GLQuake extents:
    /// snapped mins, `(max-min)/16 + 1` texels), with both lightmap
    /// images allocated white; `relight_surface` builds the real
    /// contents at prepare time and queues them for upload.
    #[allow(clippy::too_many_arguments)]
    fn legacy_lightmap_def(
        loader: &crate::textures::SceneTextureLoader,
        atlas_pages: &mut Vec<LightmapAtlasPage>,
        name: &str,
        vertices: &mut [crate::materials::geometry::MaterialVertex],
        projection_s: quake_contracts::math::Vec4,
        projection_t: quake_contracts::math::Vec4,
        lighting: Option<crate::materials::lighting::BspLighting>,
        offset: i64,
        styles: Vec<i64>,
        plane: Option<Plane>,
        encoding: BuiltLightmapEncoding,
        decoupled: Option<&quake_contracts::scene::DecoupledLightmap>,
    ) -> Option<LegacyLightmapDef> {
        if vertices.is_empty() {
            return None;
        }
        let (width, height, effective_offset, projection) = if let Some(dm) = decoupled {
            let dm_offset = dm.lighting_offset?;
            if dm.width <= 0 || dm.height <= 0 {
                return None;
            }
            let width = dm.width as usize;
            let height = dm.height as usize;
            let axis0 = crate::vmath::Vec3f64 {
                x: f64::from(dm.axes[0].x),
                y: f64::from(dm.axes[0].y),
                z: f64::from(dm.axes[0].z),
            };
            let axis1 = crate::vmath::Vec3f64 {
                x: f64::from(dm.axes[1].x),
                y: f64::from(dm.axes[1].y),
                z: f64::from(dm.axes[1].z),
            };
            let dm_off = crate::vmath::Vec2f64 {
                x: f64::from(dm.offset.x),
                y: f64::from(dm.offset.y),
            };
            for vertex in vertices.iter_mut() {
                let s = vertex.position.x * axis0.x
                    + vertex.position.y * axis0.y
                    + vertex.position.z * axis0.z
                    + dm_off.x;
                let t = vertex.position.x * axis1.x
                    + vertex.position.y * axis1.y
                    + vertex.position.z * axis1.z
                    + dm_off.y;
                vertex.lightmap_coord = crate::vmath::Vec2f64 {
                    x: (s + 0.5) / width as f64,
                    y: (t + 0.5) / height as f64,
                };
            }
            // Q1 RGB8 (`.lit` / `RGBLIGHTING`) stores 1-byte sample offsets in BSPX `DECOUPLED_LM`
            // so it multiplies by 3; Q2 BSP lighting is natively RGB so `DECOUPLED_LM` offsets are
            // already byte offsets and must NOT be multiplied by 3!
            let effective_dm_offset = if !matches!(
                encoding,
                BuiltLightmapEncoding::Q2Rgb | BuiltLightmapEncoding::Q2Mono
            ) && matches!(
                lighting,
                Some(crate::materials::lighting::BspLighting::Rgb8 { .. })
            ) {
                i64::from(dm_offset) * 3
            } else {
                i64::from(dm_offset)
            };
            (
                width,
                height,
                effective_dm_offset,
                crate::materials::lighting::LightmapProjection::Decoupled {
                    mapping: crate::materials::lighting::DecoupledLightmap {
                        width: width as f64,
                        height: height as f64,
                        lighting_offset: Some(effective_dm_offset as f64),
                        axes: [axis0, axis1],
                        offset: dm_off,
                    },
                },
            )
        } else {
            let dot = |pos: crate::vmath::Vec3f64, v: quake_contracts::math::Vec4| {
                pos.x * f64::from(v.x)
                    + pos.y * f64::from(v.y)
                    + pos.z * f64::from(v.z)
                    + f64::from(v.w)
            };
            let (mut s_min, mut s_max) = (f64::INFINITY, f64::NEG_INFINITY);
            let (mut t_min, mut t_max) = (f64::INFINITY, f64::NEG_INFINITY);
            for vertex in vertices.iter() {
                let s = dot(vertex.position, projection_s);
                let t = dot(vertex.position, projection_t);
                s_min = s_min.min(s);
                s_max = s_max.max(s);
                t_min = t_min.min(t);
                t_max = t_max.max(t);
            }
            let texture_mins = crate::vmath::Vec2f64 {
                x: (s_min / 16.0).floor() * 16.0,
                y: (t_min / 16.0).floor() * 16.0,
            };
            let width = ((s_max / 16.0).ceil() - (s_min / 16.0).floor() + 1.0).max(1.0) as usize;
            let height = ((t_max / 16.0).ceil() - (t_min / 16.0).floor() + 1.0).max(1.0) as usize;
            for vertex in vertices.iter_mut() {
                vertex.lightmap_coord = crate::vmath::Vec2f64 {
                    x: ((dot(vertex.position, projection_s) - texture_mins.x) / 16.0 + 0.5)
                        / width as f64,
                    y: ((dot(vertex.position, projection_t) - texture_mins.y) / 16.0 + 0.5)
                        / height as f64,
                };
            }
            (
                width,
                height,
                offset,
                crate::materials::lighting::LightmapProjection::Classic {
                    texture: crate::materials::lighting::TextureProjection {
                        s: crate::vmath::Vec4f64 {
                            x: f64::from(projection_s.x),
                            y: f64::from(projection_s.y),
                            z: f64::from(projection_s.z),
                            w: f64::from(projection_s.w),
                        },
                        t: crate::vmath::Vec4f64 {
                            x: f64::from(projection_t.x),
                            y: f64::from(projection_t.y),
                            z: f64::from(projection_t.z),
                            w: f64::from(projection_t.w),
                        },
                    },
                    texture_mins,
                },
            )
        };
        let (image, direct, atlas_slot) = if width + 2 <= LEGACY_LIGHTMAP_ATLAS_SIZE
            && height + 2 <= LEGACY_LIGHTMAP_ATLAS_SIZE
        {
            let mut placed = None;
            for (page_idx, page) in atlas_pages.iter_mut().enumerate() {
                if let Some((rx, ry)) = page.try_allocate(width, height) {
                    placed = Some((page_idx, rx, ry, page.image, page.direct));
                    break;
                }
            }
            let (page_idx, rx, ry, page_image, page_direct) = match placed {
                Some(hit) => hit,
                None => {
                    let page_idx = atlas_pages.len();
                    let mut page = LightmapAtlasPage::new(loader, page_idx);
                    let (rx, ry) = page
                        .try_allocate(width, height)
                        .expect("tile fits in fresh lightmap atlas page");
                    let (img, dir) = (page.image, page.direct);
                    atlas_pages.push(page);
                    (page_idx, rx, ry, img, dir)
                }
            };
            let inv_atlas = 1.0 / LEGACY_LIGHTMAP_ATLAS_SIZE as f64;
            let wf = width as f64;
            let hf = height as f64;
            let rxf = rx as f64;
            let ryf = ry as f64;
            for vertex in vertices.iter_mut() {
                vertex.lightmap_coord.x = (rxf + vertex.lightmap_coord.x * wf) * inv_atlas;
                vertex.lightmap_coord.y = (ryf + vertex.lightmap_coord.y * hf) * inv_atlas;
            }
            (
                page_image,
                page_direct,
                Some(LightmapAtlasSlot {
                    page: page_idx,
                    x: rx,
                    y: ry,
                    width,
                    height,
                }),
            )
        } else {
            let allocate = |suffix: &str| {
                loader
                    .register(
                        &format!("{name}:{suffix}"),
                        crate::resources::RenderImage::Rgba8 {
                            levels: vec![crate::resources::ImageLevel {
                                width,
                                height,
                                pixels: vec![255u8; width * height * 4],
                            }],
                            border_color: quake_contracts::math::Vec4 {
                                x: 0.0,
                                y: 0.0,
                                z: 0.0,
                                w: 0.0,
                            },
                        },
                        crate::resources::TextureSampling {
                            wrap_repeat: false,
                            filter: crate::resources::TextureFilter::Linear,
                        },
                        None,
                        (width, height),
                    )
                    .image
                    .ordinal as u32
            };
            (
                RendererImage {
                    ordinal: allocate("lightmap"),
                },
                RendererImage {
                    ordinal: allocate("direct"),
                },
                None,
            )
        };
        Some(LegacyLightmapDef {
            face: crate::materials::lighting::LightmapFace {
                width: width as f64,
                height: height as f64,
                lighting,
                offset: effective_offset,
                styles,
                plane: plane.map(|plane| crate::materials::lighting::Plane {
                    normal: crate::vmath::Vec3f64 {
                        x: f64::from(plane.normal.x),
                        y: f64::from(plane.normal.y),
                        z: f64::from(plane.normal.z),
                    },
                    distance: f64::from(plane.distance),
                })?,
                projection,
            },
            image,
            direct,
            encoding,
            atlas_slot,
        })
    }

    /// Bind real game textures to the decoded world's surfaces
    /// (`WorldScene.load` texture leg): Q1 faces resolve their embedded
    /// BSP mip textures through the loader (palette required), Q2
    /// faces load `textures/<name>.wal` (or truecolor overrides)
    /// through the loader's asset reader, and Q3 surfaces compile
    /// through the shader registry (authored scripts when fed via
    /// `add_script`, otherwise the implicit single-stage shader named
    /// by the surface). Surfaces keep their fallback material when a
    /// texture is missing (loader missing-texture), never erroring the
    /// whole world for one bad name. Call after `from_decoded`, before
    /// preparing views; drain `loader.images` operations to the
    /// backend before drawing.
    pub fn bind_world_textures(
        &mut self,
        world: &quake_contracts::scene::DecodedWorld,
        loader: &std::rc::Rc<crate::textures::SceneTextureLoader>,
        shaders: &mut crate::shader_registry::SceneShaderRegistry,
    ) -> Result<usize, String> {
        use std::collections::HashMap;
        let mut bound = 0usize;
        let mut atlas_pages = self.lightmap_atlas.borrow_mut();
        match world {
            quake_contracts::scene::DecodedWorld::Q1(geometry) => {
                let mut cache: HashMap<i32, Option<std::rc::Rc<crate::textures::SceneTexture>>> =
                    HashMap::new();
                // Pre-register every embedded texture so animated
                // (`+0..+9`/`+A..+J`) frame sequences can resolve
                // sibling frames by name.
                let all_staged: Vec<(String, RendererImage)> = geometry
                    .textures
                    .iter()
                    .enumerate()
                    .filter_map(|(index, texture)| {
                        let texture = texture.as_ref()?;
                        let loaded = {
                            let converted = match texture.clone() {
                                quake_contracts::scene::Q1MipTexture::External {
                                    name,
                                    width,
                                    height,
                                } => quake_formats::indexed::Q1MipTexture::External {
                                    name,
                                    width: width.max(0) as usize,
                                    height: height.max(0) as usize,
                                },
                                quake_contracts::scene::Q1MipTexture::Embedded {
                                    name,
                                    width,
                                    height,
                                    levels,
                                } => {
                                    let (w, h) = (width.max(0) as usize, height.max(0) as usize);
                                    quake_formats::indexed::Q1MipTexture::Embedded {
                                        name,
                                        width: w,
                                        height: h,
                                        levels: std::array::from_fn(|level| {
                                            quake_formats::indexed::MipLevel {
                                                width: (w >> level).max(1),
                                                height: (h >> level).max(1),
                                                pixels: levels[level].clone(),
                                            }
                                        }),
                                    }
                                }
                            };
                            loader.q1_embedded(&converted).ok().flatten()
                        };
                        let staged = loaded.as_ref().map(|texture| RendererImage {
                            ordinal: texture.image.ordinal as u32,
                        });
                        cache.insert(index as i32, loaded);
                        staged.map(|image| {
                            (
                                match texture {
                                    quake_contracts::scene::Q1MipTexture::External {
                                        name, ..
                                    }
                                    | quake_contracts::scene::Q1MipTexture::Embedded {
                                        name, ..
                                    } => name.clone(),
                                },
                                image,
                            )
                        })
                    })
                    .collect();
                let shared_q1_lighting: crate::materials::lighting::BspLighting =
                    match &geometry.lighting {
                        quake_contracts::scene::BspLighting::Rgb8 { samples, source } => {
                            crate::materials::lighting::BspLighting::Rgb8 {
                                samples: std::sync::Arc::new(samples.clone()),
                                source: match source.as_str() {
                                    "bspx" => crate::materials::lighting::Rgb8Source::Bspx,
                                    "lit" => crate::materials::lighting::Rgb8Source::Lit,
                                    _ => crate::materials::lighting::Rgb8Source::Bsp,
                                },
                            }
                        }
                        quake_contracts::scene::BspLighting::Luminance8 { samples } => {
                            crate::materials::lighting::BspLighting::Luminance8 {
                                samples: std::sync::Arc::new(samples.clone()),
                            }
                        }
                    };
                let q1_encoding = match &shared_q1_lighting {
                    crate::materials::lighting::BspLighting::Rgb8 { .. } => {
                        BuiltLightmapEncoding::Rgb
                    }
                    crate::materials::lighting::BspLighting::Luminance8 { .. } => {
                        BuiltLightmapEncoding::InvertedLuminance
                    }
                };
                let mut q1_sky_cache: HashMap<i32, Q1SkyLayers> = HashMap::new();
                for surface in &mut self.surfaces {
                    let Some(face) = geometry.faces.get(surface.index) else {
                        continue;
                    };
                    let Some(info) = geometry.texture_info.get(face.texture_info as usize) else {
                        continue;
                    };
                    let texture_index = info.texture;
                    let texture = match cache.entry(texture_index) {
                        std::collections::hash_map::Entry::Occupied(entry) => entry.get().clone(),
                        std::collections::hash_map::Entry::Vacant(entry) => {
                            let loaded = geometry
                                .textures
                                .get(texture_index as usize)
                                .cloned()
                                .flatten()
                                .and_then(|texture| {
                                    let tex_name = match &texture {
                                        quake_contracts::scene::Q1MipTexture::External {
                                            name,
                                            ..
                                        }
                                        | quake_contracts::scene::Q1MipTexture::Embedded {
                                            name,
                                            ..
                                        } => name.clone(),
                                    };
                                    // Match TS `world.ts:423`: try external override `textures/<name>` before embedded.
                                    if let Ok(Some(ext)) = loader.load(
                                        &format!("textures/{tex_name}"),
                                        crate::textures::SceneTextureLoadOptions {
                                            mipmap: Some(true),
                                            wrap: Some("repeat".to_string()),
                                            family: Some(crate::textures::TextureFamily::Q1),
                                            usage: Some("wall".to_string()),
                                        },
                                    ) {
                                        return Some(ext);
                                    }
                                    let formats_texture = match texture {
                                        quake_contracts::scene::Q1MipTexture::External {
                                            name,
                                            width,
                                            height,
                                        } => quake_formats::indexed::Q1MipTexture::External {
                                            name,
                                            width: width.max(0) as usize,
                                            height: height.max(0) as usize,
                                        },
                                        quake_contracts::scene::Q1MipTexture::Embedded {
                                            name,
                                            width,
                                            height,
                                            levels,
                                        } => {
                                            let (w, h) =
                                                (width.max(0) as usize, height.max(0) as usize);
                                            quake_formats::indexed::Q1MipTexture::Embedded {
                                                name,
                                                width: w,
                                                height: h,
                                                levels: std::array::from_fn(|level| {
                                                    quake_formats::indexed::MipLevel {
                                                        width: (w >> level).max(1),
                                                        height: (h >> level).max(1),
                                                        pixels: levels[level].clone(),
                                                    }
                                                }),
                                            }
                                        }
                                    };
                                    loader.q1_embedded(&formats_texture).ok().flatten()
                                });
                            entry.insert(loaded).clone()
                        }
                    };
                    let fallback_name = geometry
                        .textures
                        .get(texture_index as usize)
                        .and_then(|t| t.as_ref())
                        .map(|t| match t {
                            quake_contracts::scene::Q1MipTexture::External { name, .. }
                            | quake_contracts::scene::Q1MipTexture::Embedded { name, .. } => {
                                name.clone()
                            }
                        })
                        .unwrap_or_else(|| format!("missing-{texture_index}"));
                    let texture = texture.unwrap_or_else(|| loader.missing.clone());
                    let tex_name = if texture.name == "*default" {
                        fallback_name
                    } else {
                        texture.name.clone()
                    };
                    let is_warp = tex_name.starts_with('*');
                    surface.underwater = (i64::from(info.flags) & Q1_SURF_UNDERWATER) != 0;
                    if let WorldSurfaceKind::Legacy {
                        material,
                        fullbright,
                        ..
                    } = &mut surface.kind
                    {
                        let (animation, alternate_animation) =
                            crate::materials::legacy::q1_texture_animations(&tex_name, &all_staged);
                        *material = crate::materials::legacy::LegacyMaterial::Q1(
                            crate::materials::legacy::create_q1_material(
                                &tex_name,
                                RendererImage {
                                    ordinal: texture.image.ordinal as u32,
                                },
                                crate::materials::legacy::SurfaceLighting::Unlit,
                                None,
                                animation,
                                alternate_animation,
                            ),
                        );
                        *fullbright = texture.fullbright.as_ref().map(|image| RendererImage {
                            ordinal: image.ordinal as u32,
                        });
                        surface.shader_name = tex_name.clone();
                        bound += 1;
                    }
                    // Projected texture coordinates from the face's texinfo.
                    // Exact TS `geometry.ts:126`: liquid/warp faces stay in unscaled world texels
                    // because `liquid_tex_coords` divides by 64.0 and applies turbulence!
                    if texture.width > 0 && texture.height > 0 {
                        let projection = info.projection;
                        let div_w = if is_warp { 1.0 } else { texture.width as f64 };
                        let div_h = if is_warp { 1.0 } else { texture.height as f64 };
                        for vertex in &mut surface.geometry.vertices {
                            let pos = vertex.position;
                            vertex.tex_coord = crate::vmath::Vec2f64 {
                                x: (pos.x * f64::from(projection.s.x)
                                    + pos.y * f64::from(projection.s.y)
                                    + pos.z * f64::from(projection.s.z)
                                    + f64::from(projection.s.w))
                                    / div_w,
                                y: (pos.x * f64::from(projection.t.x)
                                    + pos.y * f64::from(projection.t.y)
                                    + pos.z * f64::from(projection.t.z)
                                    + f64::from(projection.t.w))
                                    / div_h,
                            };
                        }
                    }
                    // Legacy lightmap (classic or BSPX DECOUPLED_LM): per-face
                    // image pair built by `relight_surface` at prepare time.
                    // Shares the BSP lightmap lump via O(1) `Arc::clone`.
                    let q1_decoupled = geometry
                        .decoupled_lightmaps
                        .as_ref()
                        .and_then(|list| list.get(surface.index))
                        .filter(|dm| dm.lighting_offset.is_some() && dm.width > 0 && dm.height > 0);
                    let q1_lm_offset = q1_decoupled
                        .and_then(|dm| dm.lighting_offset)
                        .or(face.lighting_offset);
                    if let Some(offset) = q1_lm_offset {
                        // Exact TS `geometry.ts:105`: Q1 RGB8 stores sample offsets; multiply by 3 for byte offset.
                        let byte_offset = if matches!(
                            shared_q1_lighting,
                            crate::materials::lighting::BspLighting::Rgb8 { .. }
                        ) {
                            offset as i64 * 3
                        } else {
                            offset as i64
                        };
                        let style_count = face
                            .styles
                            .iter()
                            .take_while(|style| **style != 255)
                            .count();
                        if let Some(def) = Self::legacy_lightmap_def(
                            loader,
                            &mut atlas_pages,
                            &format!("{tex_name}:lm{}", surface.index),
                            &mut surface.geometry.vertices,
                            info.projection.s,
                            info.projection.t,
                            Some(shared_q1_lighting.clone()),
                            byte_offset,
                            face.styles.iter().map(|s| *s as i64).collect(),
                            surface.plane,
                            q1_encoding,
                            q1_decoupled,
                        ) {
                            if let WorldSurfaceKind::Legacy {
                                material, lightmap, ..
                            } = &mut surface.kind
                            {
                                if let crate::materials::legacy::LegacyMaterial::Q1(q1) = material {
                                    q1.lighting =
                                        crate::materials::legacy::SurfaceLighting::Lightmap {
                                            image: def.image,
                                            styles: vec![1.0; style_count],
                                        };
                                }
                                *lightmap = Some(def);
                            }
                        }
                    }
                    // Q1 sky: split the 256x128 side-by-side texture once per
                    // sky texture index and reuse across all sky faces.
                    let is_sky = matches!(
                        &surface.kind,
                        WorldSurfaceKind::Legacy { material, .. }
                            if material.q1_surface()
                                == Some(crate::materials::legacy::Q1SurfaceKind::Sky)
                    );
                    if is_sky {
                        if let WorldSurfaceKind::Legacy { q1_sky, .. } = &mut surface.kind {
                            if let Some(&cached) = q1_sky_cache.get(&texture_index) {
                                *q1_sky = Some(cached);
                            } else {
                                let legacy_image = match &texture.content {
                                    crate::resources::RenderImage::Indexed8 {
                                        levels,
                                        palette,
                                        ..
                                    } => Some(crate::materials::legacy::RenderImage::Indexed8 {
                                        levels: levels.clone(),
                                        palette_colors: palette.colors.clone(),
                                    }),
                                    crate::resources::RenderImage::Rgba8 { levels, .. } => {
                                        Some(crate::materials::legacy::RenderImage::Rgba8 {
                                            levels: levels.clone(),
                                        })
                                    }
                                    crate::resources::RenderImage::Depth32f { .. } => None,
                                };
                                if let Some(legacy_image) = legacy_image {
                                    let first_ok = match &legacy_image {
                                        crate::materials::legacy::RenderImage::Indexed8 {
                                            levels,
                                            ..
                                        }
                                        | crate::materials::legacy::RenderImage::Rgba8 { levels } => {
                                            levels.first().is_some_and(|level| {
                                                level.width == 256 && level.height == 128
                                            })
                                        }
                                        crate::materials::legacy::RenderImage::Depth32f => false,
                                    };
                                    if first_ok {
                                        let split = crate::materials::legacy::split_q1_sky_texture(
                                            &legacy_image,
                                        );
                                        let register_layer =
                                            |suffix: &str, level: crate::resources::ImageLevel| {
                                                loader
                                                    .register(
                                                        &format!("{}:{suffix}", texture.name),
                                                        crate::resources::RenderImage::Rgba8 {
                                                            levels: vec![level],
                                                            border_color:
                                                                quake_contracts::math::Vec4 {
                                                                    x: 0.0,
                                                                    y: 0.0,
                                                                    z: 0.0,
                                                                    w: 0.0,
                                                                },
                                                        },
                                                        crate::resources::TextureSampling {
                                                            wrap_repeat: true,
                                                            filter:
                                                                crate::resources::TextureFilter::Linear,
                                                        },
                                                        None,
                                                        (128, 128),
                                                    )
                                                    .image
                                                    .ordinal
                                                    as u32
                                            };
                                        let layers = Q1SkyLayers {
                                            solid: RendererImage {
                                                ordinal: register_layer("solid", split.solid),
                                            },
                                            overlay: RendererImage {
                                                ordinal: register_layer("overlay", split.overlay),
                                            },
                                        };
                                        q1_sky_cache.insert(texture_index, layers);
                                        *q1_sky = Some(layers);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            quake_contracts::scene::DecodedWorld::Q2(geometry) => {
                let mut cache: HashMap<i32, Option<std::rc::Rc<crate::textures::SceneTexture>>> =
                    HashMap::new();
                let shared_q2_lighting = crate::materials::lighting::BspLighting::Rgb8 {
                    samples: std::sync::Arc::new(match &geometry.lighting {
                        quake_contracts::scene::BspLighting::Rgb8 { samples, .. } => {
                            samples.clone()
                        }
                        quake_contracts::scene::BspLighting::Luminance8 { samples } => {
                            samples.clone()
                        }
                    }),
                    source: crate::materials::lighting::Rgb8Source::Bsp,
                };
                for surface in &mut self.surfaces {
                    let Some(face) = geometry.faces.get(surface.index) else {
                        continue;
                    };
                    let Some(info) = geometry.texture_info.get(face.texture_info as usize) else {
                        continue;
                    };
                    let texture_index = face.texture_info;
                    let texture = match cache.entry(texture_index) {
                        std::collections::hash_map::Entry::Occupied(entry) => entry.get().clone(),
                        std::collections::hash_map::Entry::Vacant(entry) => {
                            let loaded = loader
                                .load(
                                    &format!("textures/{}", info.name),
                                    crate::textures::SceneTextureLoadOptions {
                                        mipmap: Some(true),
                                        wrap: Some("repeat".to_string()),
                                        family: Some(crate::textures::TextureFamily::Q2),
                                        usage: Some("wall".to_string()),
                                    },
                                )
                                .ok()
                                .flatten();
                            entry.insert(loaded).clone()
                        }
                    };
                    let texture = texture.unwrap_or_else(|| loader.missing.clone());
                    // Traverse Q2 texinfo.next animation chain (with cycle detection) so animated
                    // wall consoles, switches, and monitors cycle frames properly!
                    let mut frame_images = vec![RendererImage {
                        ordinal: texture.image.ordinal as u32,
                    }];
                    let mut next_idx = info.next;
                    let mut visited = std::collections::HashSet::new();
                    visited.insert(texture_index);
                    while let Some(next_i) = next_idx {
                        if next_i < 0 || frame_images.len() >= 32 {
                            break;
                        }
                        if !visited.insert(next_i) {
                            break;
                        }
                        let Some(next_info) = geometry.texture_info.get(next_i as usize) else {
                            break;
                        };
                        let next_tex = match cache.entry(next_i) {
                            std::collections::hash_map::Entry::Occupied(e) => e.get().clone(),
                            std::collections::hash_map::Entry::Vacant(e) => {
                                let loaded = loader
                                    .load(
                                        &format!("textures/{}", next_info.name),
                                        crate::textures::SceneTextureLoadOptions {
                                            mipmap: Some(true),
                                            wrap: Some("repeat".to_string()),
                                            family: Some(crate::textures::TextureFamily::Q2),
                                            usage: Some("wall".to_string()),
                                        },
                                    )
                                    .ok()
                                    .flatten();
                                e.insert(loaded).clone()
                            }
                        };
                        if let Some(nt) = next_tex {
                            frame_images.push(RendererImage {
                                ordinal: nt.image.ordinal as u32,
                            });
                        }
                        next_idx = next_info.next;
                    }
                    if let WorldSurfaceKind::Legacy { material, .. } = &mut surface.kind {
                        *material = crate::materials::legacy::LegacyMaterial::Q2(
                            crate::materials::legacy::create_q2_material(
                                &info.name,
                                frame_images,
                                crate::materials::legacy::SurfaceLighting::Unlit,
                                info.flags as f64,
                                &info.material,
                            ),
                        );
                        surface.shader_name = info.name.clone();
                        bound += 1;
                    }
                    if texture.width > 0 && texture.height > 0 {
                        let projection = info.projection;
                        // Exact TS `geometry.ts:126`: SURF_WARP (bit 8) keeps unscaled texel UVs.
                        let is_warp = (info.flags & 8) != 0;
                        let div_w = if is_warp { 1.0 } else { texture.width as f64 };
                        let div_h = if is_warp { 1.0 } else { texture.height as f64 };
                        for vertex in &mut surface.geometry.vertices {
                            let pos = vertex.position;
                            vertex.tex_coord = crate::vmath::Vec2f64 {
                                x: (pos.x * f64::from(projection.s.x)
                                    + pos.y * f64::from(projection.s.y)
                                    + pos.z * f64::from(projection.s.z)
                                    + f64::from(projection.s.w))
                                    / div_w,
                                y: (pos.x * f64::from(projection.t.x)
                                    + pos.y * f64::from(projection.t.y)
                                    + pos.z * f64::from(projection.t.z)
                                    + f64::from(projection.t.w))
                                    / div_h,
                            };
                        }
                        let q2_decoupled = geometry
                            .decoupled_lightmaps
                            .as_ref()
                            .and_then(|list| list.get(surface.index))
                            .filter(|dm| {
                                dm.lighting_offset.is_some() && dm.width > 0 && dm.height > 0
                            });
                        let q2_lm_offset = q2_decoupled
                            .and_then(|dm| dm.lighting_offset)
                            .or(face.lighting_offset);
                        if let Some(offset) = q2_lm_offset {
                            let style_count = face
                                .styles
                                .iter()
                                .take_while(|style| **style != 255)
                                .count();
                            if let Some(def) = Self::legacy_lightmap_def(
                                loader,
                                &mut atlas_pages,
                                &format!("{}:lm{}", info.name, surface.index),
                                &mut surface.geometry.vertices,
                                info.projection.s,
                                info.projection.t,
                                Some(shared_q2_lighting.clone()),
                                offset as i64,
                                face.styles.iter().map(|s| *s as i64).collect(),
                                surface.plane,
                                BuiltLightmapEncoding::Q2Rgb,
                                q2_decoupled,
                            ) {
                                if let WorldSurfaceKind::Legacy {
                                    material, lightmap, ..
                                } = &mut surface.kind
                                {
                                    if let crate::materials::legacy::LegacyMaterial::Q2(q2) =
                                        material
                                    {
                                        q2.lighting =
                                            crate::materials::legacy::SurfaceLighting::Lightmap {
                                                image: def.image,
                                                styles: vec![1.0; style_count],
                                            };
                                    }
                                    *lightmap = Some(def);
                                }
                            }
                        }
                    }
                }
                // Q2 skybox: six faces from the worldspawn `sky`
                // name (`env/<sky><suffix>`), defaulting to Quake II's
                // standard `"unit1_"` sky when omitted (e.g. Call of the Machine),
                // plus worldspawn `"skyrotate"` and `"skyaxis"`.
                {
                    let (sky_rotation, sky_axis) = parse_q2_worldspawn_sky(&geometry.entities);
                    self.q2_sky_rotation = sky_rotation;
                    self.q2_sky_axis = sky_axis;
                    let mut sky_candidates: Vec<String> = Vec::new();
                    if let Ok(entities) = quake_formats::parse_q1_entities(&geometry.entities) {
                        if let Some(sky) = entities.iter().find_map(|entity| {
                            (quake_formats::q1_entity_value(entity, "classname")
                                == Some("worldspawn"))
                            .then(|| {
                                quake_formats::q1_entity_value(entity, "sky")
                                    .unwrap_or("")
                                    .trim()
                                    .to_string()
                            })
                        }) {
                            if !sky.is_empty() {
                                sky_candidates.push(sky);
                            }
                        }
                    }
                    if !sky_candidates
                        .iter()
                        .any(|s| s.eq_ignore_ascii_case("unit1_"))
                    {
                        sky_candidates.push("unit1_".to_string());
                    }
                    for sky in sky_candidates {
                        let mut images = Vec::new();
                        for suffix in crate::materials::sky::SKY_FACE_SUFFIXES {
                            let loaded = loader
                                .load(
                                    &format!("env/{sky}{suffix}"),
                                    crate::textures::SceneTextureLoadOptions {
                                        mipmap: Some(false),
                                        wrap: Some("clamp".to_string()),
                                        family: Some(crate::textures::TextureFamily::Q2),
                                        usage: Some("picture".to_string()),
                                    },
                                )
                                .ok()
                                .flatten();
                            match loaded {
                                Some(texture) => images.push(RendererImage {
                                    ordinal: texture.image.ordinal as u32,
                                }),
                                None => break,
                            }
                        }
                        if images.len() == 6 {
                            self.q2_sky_images = images;
                            break;
                        }
                    }
                }
            }
            quake_contracts::scene::DecodedWorld::Q3(geometry) => {
                // Authored shader scripts first (id loads every
                // `scripts/*.shader`): surfaces whose names have an
                // authored program compile through it; the rest take
                // the implicit single-stage shader.
                {
                    let reader = loader.reader.borrow();
                    for path in reader.list("scripts/") {
                        if !path.to_ascii_lowercase().ends_with(".shader") {
                            continue;
                        }
                        if let Ok(Some(asset)) = reader.read(&path) {
                            shaders.add_script(&String::from_utf8_lossy(&asset.bytes));
                        }
                    }
                }
                // Register genuine radial `*dlight` texture (`render/scene/world.ts:298`) so Q3
                // dynamic lights never project ordinal 0 (overlay/HUD texture).
                {
                    let mut dlight_pixels = vec![0u8; 16 * 16 * 4];
                    for y in 0..16usize {
                        for x in 0..16usize {
                            let dx = (x as f64 - 8.0) / 8.0;
                            let dy = (y as f64 - 8.0) / 8.0;
                            let d = (1.0 - (dx * dx + dy * dy)).max(0.0);
                            let v = ((d * d) * 255.0).round().clamp(0.0, 255.0) as u8;
                            let off = (y * 16 + x) * 4;
                            dlight_pixels[off] = v;
                            dlight_pixels[off + 1] = v;
                            dlight_pixels[off + 2] = v;
                            dlight_pixels[off + 3] = 255;
                        }
                    }
                    let dlight_tex = loader.register(
                        "*dlight",
                        crate::resources::RenderImage::Rgba8 {
                            levels: vec![crate::resources::ImageLevel {
                                width: 16,
                                height: 16,
                                pixels: dlight_pixels,
                            }],
                            border_color: quake_contracts::math::Vec4 {
                                x: 0.0,
                                y: 0.0,
                                z: 0.0,
                                w: 0.0,
                            },
                        },
                        crate::resources::TextureSampling {
                            wrap_repeat: false,
                            filter: crate::resources::TextureFilter::Linear,
                        },
                        None,
                        (16, 16),
                    );
                    self.dlight_image = RendererImage {
                        ordinal: dlight_tex.image.ordinal as u32,
                    };
                }
                // Build and register the 256×32 Q3 volumetric fog lookup texture
                // (`R_CreateFogImage` in `tr_image.c`) and prepare `LUMP_FOGS` volumes.
                {
                    let fog_level = crate::materials::fog::create_fog_texture(None);
                    let fog_tex = loader.register(
                        "*fog",
                        crate::resources::RenderImage::Rgba8 {
                            levels: vec![fog_level],
                            border_color: quake_contracts::math::Vec4 {
                                x: 1.0,
                                y: 1.0,
                                z: 1.0,
                                w: 1.0,
                            },
                        },
                        crate::resources::TextureSampling {
                            wrap_repeat: false,
                            filter: crate::resources::TextureFilter::Linear,
                        },
                        None,
                        (256, 32),
                    );
                    self.fog_image = RendererImage {
                        ordinal: fog_tex.image.ordinal as u32,
                    };
                    let brush_map = crate::materials::fog::FogBrushMap {
                        fogs: geometry
                            .fogs
                            .iter()
                            .map(|f| crate::materials::fog::FogEntry {
                                brush: i64::from(f.brush),
                                visible_side: i64::from(f.visible_side),
                            })
                            .collect(),
                        brushes: geometry
                            .brushes
                            .iter()
                            .map(|b| crate::materials::fog::FogBrush {
                                first_side: i64::from(b.sides.first),
                                side_count: i64::from(b.sides.count),
                            })
                            .collect(),
                        brush_sides: geometry
                            .brush_sides
                            .iter()
                            .map(|s| crate::materials::fog::FogBrushSide {
                                plane: i64::from(s.plane),
                            })
                            .collect(),
                        planes: geometry
                            .planes
                            .iter()
                            .map(|p| crate::materials::fog::FogPlane {
                                normal: Vec3f64 {
                                    x: f64::from(p.plane.normal.x),
                                    y: f64::from(p.plane.normal.y),
                                    z: f64::from(p.plane.normal.z),
                                },
                                distance: f64::from(p.plane.distance),
                            })
                            .collect(),
                    };
                    self.fog_volumes = geometry
                        .fogs
                        .iter()
                        .enumerate()
                        .map(|(idx, bsp_fog)| {
                            let brush = geometry.brushes.get(bsp_fog.brush as usize)?;
                            if brush.sides.count < 6 || brush.sides.first < 0 {
                                return None;
                            }
                            let first_side = brush.sides.first as usize;
                            let side_count = brush.sides.count as usize;
                            if first_side.checked_add(side_count)? > geometry.brush_sides.len() {
                                return None;
                            }
                            if bsp_fog.visible_side >= 0
                                && (bsp_fog.visible_side as usize) >= side_count
                            {
                                return None;
                            }
                            for s in 0..6 {
                                let plane_idx = geometry.brush_sides[first_side + s].plane;
                                if plane_idx < 0 || (plane_idx as usize) >= geometry.planes.len() {
                                    return None;
                                }
                            }
                            if bsp_fog.visible_side >= 0 {
                                let plane_idx = geometry.brush_sides
                                    [first_side + bsp_fog.visible_side as usize]
                                    .plane;
                                if plane_idx < 0 || (plane_idx as usize) >= geometry.planes.len() {
                                    return None;
                                }
                            }
                            let registered = shaders
                                .register(
                                    &bsp_fog.shader,
                                    &crate::shader_registry::SceneShaderBinding::Unlit {
                                        lightmap_index: -1,
                                        mipmap: true,
                                    },
                                )
                                .ok()?;
                            let compiled = shaders.compiled_material(registered.registration.id)?;
                            let fog_parms = compiled.registered.definition.fog.as_ref()?;
                            Some(crate::materials::fog::prepare_fog_volume(
                                &brush_map, idx as i64, fog_parms, 1.0,
                            ))
                        })
                        .collect();
                }
                // Load Q3 flare billboard texture (`gfx/misc/flare.tga`, or radial glow fallback).
                if !self.flare_data.is_empty() {
                    let flare_opts = crate::textures::SceneTextureLoadOptions {
                        mipmap: Some(false),
                        wrap: Some("clamp".to_string()),
                        family: Some(crate::textures::TextureFamily::Q3),
                        usage: None,
                    };
                    if let Ok(Some(flare_tex)) = loader.load("gfx/misc/flare.tga", flare_opts) {
                        self.flare_image = Some(RendererImage {
                            ordinal: flare_tex.image.ordinal as u32,
                        });
                    } else {
                        self.flare_image = Some(self.dlight_image);
                    }
                }
                // BSP lightmap pages as registered images, bound per
                // surface through the world binding's lightmap ordinal.
                // Exact TS `world.ts:196-212`: shift left by 2 (`r_mapOverBrightBits`) with
                // hue-preserving color normalization when any channel exceeds 255.
                let lightmap_ordinals: Vec<u64> = geometry
                    .lightmaps
                    .iter()
                    .enumerate()
                    .map(|(index, rgb)| {
                        let mut pixels = Vec::with_capacity(rgb.len() / 3 * 4);
                        for texel in rgb.as_chunks::<3>().0 {
                            let (r, g, b) = q3_overbright_rgb(texel[0], texel[1], texel[2], 2);
                            pixels.extend_from_slice(&[r, g, b, 255]);
                        }
                        loader
                            .register(
                                &format!("*lightmap{index}"),
                                crate::resources::RenderImage::Rgba8 {
                                    levels: vec![crate::resources::ImageLevel {
                                        width: 128,
                                        height: 128,
                                        pixels,
                                    }],
                                    border_color: quake_contracts::math::Vec4 {
                                        x: 0.0,
                                        y: 0.0,
                                        z: 0.0,
                                        w: 0.0,
                                    },
                                },
                                crate::resources::TextureSampling {
                                    wrap_repeat: false,
                                    filter: crate::resources::TextureFilter::Linear,
                                },
                                None,
                                (128, 128),
                            )
                            .image
                            .ordinal
                    })
                    .collect();
                for surface in &mut self.surfaces {
                    let Some(q3_surface) = geometry.surfaces.get(surface.index) else {
                        continue;
                    };
                    let name = surface.shader_name.clone();
                    // Exact TS `world.ts:381`: only planar and patch surfaces use lightmaps;
                    // triangle meshes/trisoups use LIGHTMAP_BY_VERTEX (-3).
                    let lm_index = if matches!(
                        q3_surface.kind,
                        quake_contracts::scene::Q3BspSurfaceKind::Planar
                            | quake_contracts::scene::Q3BspSurfaceKind::Patch
                    ) {
                        q3_surface.lightmap.image as i64
                    } else {
                        -3
                    };
                    let registered = shaders.register(
                        &name,
                        &crate::shader_registry::SceneShaderBinding::World {
                            world: self.world_id,
                            lightmap_index: lm_index,
                            lightmap_ordinal: (lm_index >= 0)
                                .then(|| lightmap_ordinals.get(lm_index as usize).copied())
                                .flatten(),
                            base_texture_ordinal: None,
                        },
                    )?;
                    let Some(compiled) = shaders.compiled_material(registered.registration.id)
                    else {
                        continue;
                    };
                    if let Some(sky) = &compiled.registered.sky {
                        if sky.cloud_height.is_finite() && sky.cloud_height > 0.0 {
                            self.sky_builder
                                .borrow_mut()
                                .initialize_cloud_coordinates(sky.cloud_height);
                        }
                    }
                    if let WorldSurfaceKind::Q3 {
                        compiled: slot,
                        shader,
                        ..
                    } = &mut surface.kind
                    {
                        *slot = compiled;
                        *shader = Some(registered);
                        bound += 1;
                    }
                }
                if let Some(height) = shaders.sky_cloud_height() {
                    if height.is_finite() && height > 0.0 {
                        self.sky_builder
                            .borrow_mut()
                            .initialize_cloud_coordinates(height);
                    }
                }
            }
        }
        Ok(bound)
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
    options: &dyn Fn(
        &crate::models_prepare::SceneEntity<'e>,
    ) -> crate::models_prepare::ModelSourceOptions,
) -> Result<Vec<SceneOperation>, String> {
    let model_input = model_view_input(input);
    let mut operations = Vec::new();
    for entity in entities {
        let entity_options = options(entity);
        // Isolate per-entity failures so one bad model/material never drops all other enemies/items.
        if let Ok(prepared) = renderer.prepare(entity, &model_input, &entity_options) {
            if let Ok(groups) = prepared_model_groups_execution(renderer, &prepared, &model_input) {
                operations.extend(groups.into_iter().map(SceneOperation::Group));
            }
        }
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
    options: &dyn Fn(
        &crate::models_prepare::SceneEntity<'e>,
    ) -> crate::models_prepare::ModelSourceOptions,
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

fn parse_q2_worldspawn_sky(entities_text: &str) -> (f64, Vec3f64) {
    let default_axis = Vec3f64 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };
    let Ok(entities) = quake_formats::parse_q1_entities(entities_text) else {
        return (0.0, default_axis);
    };
    let Some(worldspawn) = entities
        .iter()
        .find(|entity| quake_formats::q1_entity_value(entity, "classname") == Some("worldspawn"))
    else {
        return (0.0, default_axis);
    };
    let rotation = quake_formats::q1_entity_value(worldspawn, "skyrotate")
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(0.0);
    let axis = quake_formats::q1_entity_value(worldspawn, "skyaxis")
        .and_then(|v| {
            let mut parts = v.split_whitespace();
            let x = parts.next()?.parse::<f64>().ok()?;
            let y = parts.next()?.parse::<f64>().ok()?;
            let z = parts.next()?.parse::<f64>().ok()?;
            if x.is_finite() && y.is_finite() && z.is_finite() {
                Some(Vec3f64 { x, y, z })
            } else {
                None
            }
        })
        .unwrap_or(default_axis);
    (rotation, axis)
}

fn q3_overbright_rgb(r: u8, g: u8, b: u8, shift: u32) -> (u8, u8, u8) {
    let mut rr = (r as u32) << shift;
    let mut gg = (g as u32) << shift;
    let mut bb = (b as u32) << shift;
    let max = rr.max(gg).max(bb);
    if max > 255 {
        rr = rr * 255 / max;
        gg = gg * 255 / max;
        bb = bb * 255 / max;
    }
    (rr.min(255) as u8, gg.min(255) as u8, bb.min(255) as u8)
}

fn q3_overbright_vertex_color(c: quake_contracts::math::Vec4) -> crate::vmath::Vec4f64 {
    let (r, g, b) = q3_overbright_rgb(
        c.x.clamp(0.0, 255.0) as u8,
        c.y.clamp(0.0, 255.0) as u8,
        c.z.clamp(0.0, 255.0) as u8,
        2,
    );
    crate::vmath::Vec4f64 {
        x: f64::from(r),
        y: f64::from(g),
        z: f64::from(b),
        w: f64::from(c.w),
    }
}

/// Fan-triangulated geometry for one Q1 brush face.
/// Subdivides `*water`/`*lava`/`*slime`/`*tele` and `sky*` faces along 64-unit
/// axial boundaries (`GL_SubdivideSurface`) so vertex-warped surfaces ripple
/// smoothly without giant polygon stretching.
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
    let plane_normal = geometry.planes.get(face.plane as usize).map(|p| {
        if face.back {
            Vec3 {
                x: -p.plane.normal.x,
                y: -p.plane.normal.y,
                z: -p.plane.normal.z,
            }
        } else {
            p.plane.normal
        }
    });
    let should_subdivide = geometry
        .texture_info
        .get(face.texture_info as usize)
        .and_then(|info| geometry.textures.get(info.texture as usize))
        .and_then(|tex| tex.as_ref())
        .is_some_and(|tex| {
            let name = match tex {
                quake_contracts::scene::Q1MipTexture::External { name, .. }
                | quake_contracts::scene::Q1MipTexture::Embedded { name, .. } => name.as_str(),
            };
            name.starts_with('*') || name.len() >= 3 && name[..3].eq_ignore_ascii_case("sky")
        });
    if should_subdivide && points.len() >= 3 {
        Ok(subdivided_fan_geometry(&points, plane_normal, 64.0))
    } else {
        Ok(fan_geometry(&points, plane_normal))
    }
}

/// Fan-triangulated geometry for one Q2 brush face.
/// Subdivides `SURF_WARP` (flag bit 8) surfaces along 64-unit axial boundaries
/// (`GL_SubdivideSurface`) so vertex-warped liquids ripple smoothly.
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
    let plane_normal = geometry.planes.get(face.plane as usize).map(|p| {
        if face.back {
            Vec3 {
                x: -p.plane.normal.x,
                y: -p.plane.normal.y,
                z: -p.plane.normal.z,
            }
        } else {
            p.plane.normal
        }
    });
    let is_warp = geometry
        .texture_info
        .get(face.texture_info as usize)
        .is_some_and(|info| (info.flags & 8) != 0);
    if is_warp && points.len() >= 3 {
        Ok(subdivided_fan_geometry(&points, plane_normal, 64.0))
    } else {
        Ok(fan_geometry(&points, plane_normal))
    }
}

/// Subdivide a convex brush polygon along axial `subdivide_size` (64u) planes
/// (`GL_SubdivideSurface` / `geometry::split_water`) and fan-triangulate each
/// resulting sub-polygon.
fn subdivided_fan_geometry(
    points: &[Vec3],
    authored_normal: Option<Vec3>,
    subdivide_size: f64,
) -> MaterialGeometry {
    use crate::materials::geometry::{MaterialGeometry, MaterialVertex};
    use crate::vmath::{Vec2f64, Vec3f64 as VMath3};

    let pts64: Vec<crate::geometry::Vec3f64> = points
        .iter()
        .map(|p| crate::geometry::Vec3f64::from(*p))
        .collect();
    let subpolys = crate::geometry::split_water(&pts64, subdivide_size);
    if subpolys.len() <= 1 {
        return fan_geometry(points, authored_normal);
    }
    let normal = authored_normal.unwrap_or_else(|| {
        let base = fan_geometry(points, None);
        base.vertices
            .first()
            .map(|v| Vec3 {
                x: v.normal.x as f32,
                y: v.normal.y as f32,
                z: v.normal.z as f32,
            })
            .unwrap_or(Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            })
    });
    let mut vertices: Vec<MaterialVertex> = Vec::new();
    let mut indices: Vec<i64> = Vec::new();
    for poly in &subpolys {
        if poly.len() < 3 {
            continue;
        }
        let first = vertices.len() as i64;
        for pt in poly {
            vertices.push(MaterialVertex {
                position: VMath3 {
                    x: pt.x,
                    y: pt.y,
                    z: pt.z,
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
            });
        }
        for i in 2..poly.len() {
            indices.extend([first, first + i as i64 - 1, first + i as i64]);
        }
    }
    MaterialGeometry { vertices, indices }
}

fn patch_mesh_to_material_geometry(mesh: &crate::patch_lod::PatchMesh) -> MaterialGeometry {
    use crate::materials::geometry::{MaterialGeometry, MaterialVertex};
    use crate::vmath::{Vec2f64, Vec3f64 as VMath3};
    let vertices: Vec<MaterialVertex> = mesh
        .vertices
        .iter()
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
            color: q3_overbright_vertex_color(vertex.color),
        })
        .collect();
    MaterialGeometry {
        vertices,
        indices: mesh.indices.clone(),
    }
}

fn fan_geometry(points: &[Vec3], authored_normal: Option<Vec3>) -> MaterialGeometry {
    use crate::materials::geometry::{MaterialGeometry, MaterialVertex};
    use crate::vmath::{Vec2f64, Vec3f64 as VMath3};
    let normal = authored_normal.unwrap_or_else(|| {
        if points.len() >= 3 {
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
            // BSP faces are CW-wound, so cross(ac, ab) points outward.
            let cross = Vec3 {
                x: ac.y * ab.z - ac.z * ab.y,
                y: ac.z * ab.x - ac.x * ab.z,
                z: ac.x * ab.y - ac.y * ab.x,
            };
            let length = (cross.x * cross.x + cross.y * cross.y + cross.z * cross.z).sqrt();
            if length == 0.0 {
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                }
            } else {
                Vec3 {
                    x: cross.x / length,
                    y: cross.y / length,
                    z: cross.z / length,
                }
            }
        } else {
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            }
        }
    });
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
    use crate::vmath::{Vec2f64, Vec3f64 as VMath3};
    if matches!(
        surface.kind,
        quake_contracts::scene::Q3BspSurfaceKind::Patch
    ) && surface.width >= 3
        && surface.height >= 3
    {
        let points: Vec<crate::patch_lod::BspVertex> = geometry
            .vertices
            .iter()
            .skip(surface.vertices.first as usize)
            .take(surface.vertices.count as usize)
            .map(|vertex| crate::patch_lod::BspVertex {
                position: vertex.position,
                tex_coord: vertex.tex_coord,
                lightmap_coord: vertex.lightmap_coord,
                normal: vertex.normal,
                color: vertex.color,
            })
            .collect();
        if let Ok(mesh) = crate::patch_lod::tessellate_patch(
            &points,
            i64::from(surface.width),
            i64::from(surface.height),
            4.0,
        ) {
            let vertices: Vec<MaterialVertex> = mesh
                .vertices
                .iter()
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
                    color: q3_overbright_vertex_color(vertex.color),
                })
                .collect();
            return MaterialGeometry {
                vertices,
                indices: mesh.indices,
            };
        }
    }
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
            color: q3_overbright_vertex_color(vertex.color),
        })
        .collect();
    // Q3 meshverts are already surface-relative (0..numVerts).
    let indices: Vec<i64> = geometry
        .indices
        .iter()
        .skip(surface.indices.first as usize)
        .take(surface.indices.count as usize)
        .map(|index| i64::from(*index))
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
    let a_index = geometry.indices.get(first as usize).copied()?;
    let b_index = geometry.indices.get((first + 1) as usize).copied()?;
    let c_index = geometry.indices.get((first + 2) as usize).copied()?;
    let a = geometry
        .vertices
        .get((surface.vertices.first + a_index) as usize)?;
    let b = geometry
        .vertices
        .get((surface.vertices.first + b_index) as usize)?;
    let c = geometry
        .vertices
        .get((surface.vertices.first + c_index) as usize)?;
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
        FinishedImagePlayback, FinishedStageBinding, FinishedStageImage, RegisteredShaderStage,
    };
    use crate::materials::material_finish::{FinishImplicitShaderInput, ImplicitShaderKind};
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
