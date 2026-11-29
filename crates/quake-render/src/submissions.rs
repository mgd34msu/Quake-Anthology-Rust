// SPDX-License-Identifier: GPL-2.0-or-later
//! Scene submission ordering and batch merging (port of
//! `src/render/scene/submissions.ts`).
//!
//! The render-contract and material types below are staged in this module
//! (only the facets `submissions.ts` reads) until `contracts/render` and the
//! material registrations land. `mergeable` compares batch sub-objects
//! (primitive, texture bindings, images, lighting arrays, atlases) by TS
//! reference identity, so those fields are staged behind `Rc` and compared
//! with `Rc::ptr_eq`; string/enum fields compare by value. The
//! `retainedMerge` WeakMap cache is a pure optimization whose retained
//! batch is content-identical to a rebuild, so merges here always rebuild.

use crate::source_sort::{pack_source_draw_sort, sort_draw_surfs, SortRange};
use quake_contracts::math::{Axis, Mat4, Plane, Vec2, Vec3, Vec4};
use std::cell::RefCell;
use std::rc::Rc;

/// `BlendFactor` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BlendFactor {
    Zero,
    One,
    SrcColor,
    OneMinusSrcColor,
    DstColor,
    OneMinusDstColor,
    SrcAlpha,
    OneMinusSrcAlpha,
    DstAlpha,
    OneMinusDstAlpha,
    SrcAlphaSaturate,
}

/// `RenderState` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderState {
    pub blend_source: BlendFactor,
    pub blend_destination: BlendFactor,
    pub depth_test: DepthTest,
    pub depth_write: bool,
    pub alpha_test: AlphaTest,
    pub cull: CullMode,
    pub depth_range: [f64; 2],
    pub polygon_offset: Option<(f64, f64)>,
}

/// `depthTest` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DepthTest {
    LessEqual,
    Equal,
    Always,
}

/// `alphaTest` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaTest {
    None,
    Gt0,
    Lt128,
    Ge128,
}

/// `cull` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CullMode {
    None,
    Back,
    Front,
}

/// `RendererImage` in `contracts/render.ts` (staged identity).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RendererImage {
    pub ordinal: u32,
}

/// `DynamicImageSource` in `contracts/render.ts` (staged identity).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DynamicImageSource {
    pub id: u32,
}

/// `TextureBinding` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum TextureBinding {
    DynamicImage { source: Rc<DynamicImageSource> },
    BindImage { image: Rc<RendererImage> },
    RetainCurrentTexture,
}

/// `TextureBundle.environment` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BlendEnvironment {
    Modulate,
    Add,
    Replace,
}

/// `TextureBundle` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct TextureBundle {
    pub binding: Rc<TextureBinding>,
    pub environment: BlendEnvironment,
}

/// `RenderVertex` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderVertex {
    pub position: Vec4,
    pub tex_coord: Vec2,
    pub color: Vec4,
}

/// `MultitextureVertex` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MultitextureVertex {
    pub base: RenderVertex,
    pub tex_coord2: Vec2,
}

/// `Q2ShadowAtlas` in `contracts/render.ts` (staged identity).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2ShadowAtlas {
    pub id: u32,
    pub texel_size: f64,
    pub near_plane: f64,
}

/// `Q2ShadowProjection` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2ShadowProjection {
    None,
    Cone { matrix: Mat4, atlas_rect: Vec4 },
    Point { atlas_rect: Vec4 },
}

/// `Q2FragmentLight` cone in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2LightCone {
    pub direction: Vec3,
    pub cos_half_angle: f64,
}

/// `Q2FragmentLight` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FragmentLight {
    pub origin: Vec3,
    pub radius: f64,
    pub color: Vec3,
    pub scale: f64,
    pub cone: Option<Q2LightCone>,
    pub fraction: Option<Vec3>,
    pub shadow: Q2ShadowProjection,
}

/// `Q2ModelShadowLight` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ModelShadowLight {
    pub origin: Vec3,
    pub radius: f64,
    pub fraction: Vec3,
    pub shadow: Q2ShadowProjection,
}

/// `Q2WorldPass` (the `pass` field of `q2-world` in `contracts/render.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q2WorldPass {
    Lightmap,
    Texture,
    MaterialLightmap,
    Model,
}

/// `BatchLighting` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum BatchLighting {
    Vertex,
    /// Post-texture vertex overbright scale (e.g. opt-in 2.0x GLQuake alias overbright).
    VertexOverbright {
        scale: f64,
    },
    Q2World {
        pass: Q2WorldPass,
        atlas: Option<Rc<Q2ShadowAtlas>>,
        lights: Rc<Vec<Q2FragmentLight>>,
        world_positions: Vec<Vec3>,
        normals: Vec<Vec3>,
        shade_scale: Option<f64>,
    },
    Q2ModelShadow {
        world_positions: Vec<Vec3>,
        lights: Rc<Vec<Q2ModelShadowLight>>,
        shade_scale: f64,
        atlas: Rc<Q2ShadowAtlas>,
    },
}

/// `BatchFog` effect in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FogEffect {
    Color,
    None,
    Rgb,
    Alpha,
    Rgba,
    Overlay,
}

/// `BatchFog` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum BatchFog {
    Exp2 {
        effect: Option<FogEffect>,
        color: Vec3,
        density: f64,
    },
    Constant {
        color: Vec3,
        amount: f64,
    },
}

/// Vertex position space in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BatchSpace {
    Clip,
    World,
}

/// `BatchPrimitive` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BatchPrimitive {
    Triangles,
    Lines { line_width: Option<f64> },
}

/// `DrawBatch` texturing in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum BatchTexturing {
    Single {
        vertices: Vec<RenderVertex>,
    },
    Pair {
        vertices: Vec<MultitextureVertex>,
        second: TextureBundle,
    },
}

/// `DrawBatch` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawBatch {
    pub fog: Option<BatchFog>,
    pub texture_effect: Option<()>,
    pub space: BatchSpace,
    pub primitive: Rc<BatchPrimitive>,
    pub indices: Vec<u32>,
    pub texture: Rc<TextureBinding>,
    pub state: RenderState,
    pub lighting: BatchLighting,
    pub texturing: BatchTexturing,
}

/// `Rect` in `contracts/render.ts` (not yet in `quake-contracts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `SceneCamera` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneCamera {
    pub origin: Vec3,
    pub axis: Axis,
    pub projection: Mat4,
    pub viewport: Rect,
    pub clip: Option<(Plane, bool)>,
}

/// Q2 scene fog (the `q2` variant of `SceneFog` in `contracts/render.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneQ2Fog {
    pub color: Vec3,
    pub density: f64,
    pub sky_factor: f64,
    pub height_start_color: Vec3,
    pub height_start_distance: f64,
    pub height_end_color: Vec3,
    pub height_end_distance: f64,
    pub height_density: f64,
    pub falloff: f64,
}

/// `DepthAtlasDraw` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DepthAtlasDraw {
    pub positions: Vec<f64>,
    pub indices: Vec<u32>,
    pub cull: CullMode,
    pub polygon_offset: Option<(f64, f64)>,
}

/// `DepthAtlasPass` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DepthAtlasPass {
    pub viewport: Rect,
    pub clear_depth: Option<f64>,
    pub draws: Vec<DepthAtlasDraw>,
}

/// A `sky-side` strip vertex (`Pick<RenderVertex, "position" | "texCoord">`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyStripVertex {
    pub position: Vec4,
    pub tex_coord: Vec2,
}

/// `shadow-volume` payload in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShadowVolume {
    pub positions: Vec<Vec4>,
    pub indices: Vec<u32>,
    pub mirror: bool,
    pub white_image: RendererImage,
}

/// `RenderOperation` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum RenderOperation {
    Draw {
        batches: Vec<DrawBatch>,
    },
    ObjectOpacity {
        opacity: f64,
        batches: Vec<DrawBatch>,
    },
    Q2Fog {
        camera: SceneCamera,
        fog: SceneQ2Fog,
        far_depth: f64,
        sky_drawn: bool,
    },
    DepthAtlas {
        image: RendererImage,
        passes: Vec<DepthAtlasPass>,
    },
    DepthRange {
        range: [f64; 2],
    },
    Cull {
        cull: CullMode,
    },
    PolygonOffset {
        value: Option<(f64, f64)>,
    },
    DisablePortalClip,
    SkySide {
        image: RendererImage,
        color: Vec4,
        strips: Vec<Vec<SkyStripVertex>>,
    },
    ShadowVolume(ShadowVolume),
    ShadowFinish {
        positions: [Vec4; 4],
        white_image: RendererImage,
    },
}

/// `CompiledMaterial` facet read by `submissions.ts` (`finished.sort`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompiledMaterial {
    pub finished_sort: f64,
}

/// `RegisteredSceneMaterial` facet read by `submissions.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredSceneMaterial {
    pub registration: ShaderRegistration,
    pub finished_sort: f64,
}

/// `ShaderRegistration` facet read by `submissions.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderRegistration {
    pub id: u32,
    pub provider: Rc<ProviderIdentity>,
}

/// Provider identity staged for `registration.provider.owner` checks.
#[derive(Debug, PartialEq)]
pub struct ProviderIdentity {
    pub owner: u32,
}

/// `SceneMaterialRegistrations` facet read by `submissions.ts` (`snapshot`).
#[derive(Debug, PartialEq)]
pub struct SceneMaterialRegistrations {
    pub snapshot: Vec<Rc<RegisteredSceneMaterial>>,
    pub identity: u32,
}

/// `SourceViewOrder` in `render/scene/submissions.ts`.
#[derive(Clone, Debug)]
pub struct SourceViewOrder {
    registrations: Rc<SceneMaterialRegistrations>,
    entity_count: Rc<RefCell<u32>>,
}

/// `createSourceSceneOrder` in `render/scene/submissions.ts`.
pub fn create_source_scene_order(registrations: Rc<SceneMaterialRegistrations>) -> SourceViewOrder {
    SourceViewOrder {
        registrations,
        entity_count: Rc::new(RefCell::new(0)),
    }
}

impl SourceViewOrder {
    /// `SourceViewOrder.equals` in `render/scene/submissions.ts`.
    pub fn same_view(&self, other: &SourceViewOrder) -> bool {
        Rc::ptr_eq(&self.entity_count, &other.entity_count)
    }

    /// `SourceViewOrder.reserveEntities` in `render/scene/submissions.ts`.
    /// Error kind: RangeError.
    pub fn reserve_entities(&self, count: f64) -> Result<u32, String> {
        if !(count.is_finite() && count == count.trunc() && count >= 0.0)
            || *self.entity_count.borrow() as f64 + count > 1022.0
        {
            return Err("Source view exceeds the refentity draw-sort field".to_string());
        }
        let mut entity_count = self.entity_count.borrow_mut();
        let first = *entity_count;
        *entity_count += count as u32;
        Ok(first)
    }

    /// `reserveSourceEntityRange` in `render/scene/submissions.ts`.
    pub fn reserve_source_entity_range(&self, count: f64) -> Result<u32, String> {
        self.reserve_entities(count)
    }
}

/// `SourceEntityOrder` in `render/scene/submissions.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SourceEntityOrder {
    World,
    RefEntity { index: f64 },
}

/// `SourceSurfaceOrder` in `render/scene/submissions.ts`.
#[derive(Clone, Debug)]
pub struct SourceSurfaceOrder {
    pub view: SourceViewOrder,
    pub entity: SourceEntityOrder,
    pub surface: f64,
    pub fog: f64,
    pub dlight: f64,
}

/// `SequencePhase` in `render/scene/submissions.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SequencePhase {
    Sky,
    Opaque,
    Translucent,
}

/// `SceneGroupOrder` in `render/scene/submissions.ts`.
#[derive(Clone, Debug)]
pub enum SceneGroupOrder {
    Compiled {
        material: CompiledMaterial,
    },
    Source {
        material: RegisteredSceneMaterial,
        source: SourceSurfaceOrder,
    },
    Sequence {
        phase: SequencePhase,
    },
}

/// `SceneGroup` in `render/scene/submissions.ts`.
#[derive(Clone, Debug)]
pub struct SceneGroup {
    pub order: SceneGroupOrder,
    pub operations: Vec<RenderOperation>,
}

/// `SceneOperation` in `render/scene/submissions.ts`.
#[derive(Clone, Debug)]
pub enum SceneOperation {
    Group(SceneGroup),
    Operation(RenderOperation),
}

/// `compiledDrawGroup` in `render/scene/submissions.ts`.
pub fn compiled_draw_group(material: CompiledMaterial, batches: Vec<DrawBatch>) -> SceneGroup {
    SceneGroup {
        order: SceneGroupOrder::Compiled { material },
        operations: vec![RenderOperation::Draw { batches }],
    }
}

/// `sourceDrawGroup` in `render/scene/submissions.ts`. Error kind: RangeError.
pub fn source_draw_group(
    material: RegisteredSceneMaterial,
    source: SourceSurfaceOrder,
    batches: Vec<DrawBatch>,
) -> Result<SceneGroup, String> {
    let entity = source.entity;
    if !(source.surface.is_finite()
        && source.surface == source.surface.trunc()
        && source.surface >= 0.0)
    {
        return Err("Source surface index must be nonnegative".to_string());
    }
    if let SourceEntityOrder::RefEntity { index } = entity {
        if !(index.is_finite() && index == index.trunc() && (0.0..1022.0).contains(&index)) {
            return Err("Source refentity index exceeds the draw-sort field".to_string());
        }
    }
    if !(source.fog.is_finite()
        && source.fog == source.fog.trunc()
        && (0.0..=31.0).contains(&source.fog))
    {
        return Err("Source fog index exceeds the draw-sort field".to_string());
    }
    if !(source.dlight.is_finite()
        && source.dlight == source.dlight.trunc()
        && (0.0..=3.0).contains(&source.dlight))
    {
        return Err("Source light flag exceeds the draw-sort field".to_string());
    }
    if material.registration.provider.owner != source.view.registrations.identity {
        return Err("Source material belongs to another scene".to_string());
    }
    let operations = if batches.is_empty() {
        Vec::new()
    } else {
        vec![RenderOperation::Draw { batches }]
    };
    Ok(SceneGroup {
        order: SceneGroupOrder::Source { material, source },
        operations,
    })
}

/// `sequenceDrawGroup` in `render/scene/submissions.ts`.
pub fn sequence_draw_group(phase: SequencePhase, batches: Vec<DrawBatch>) -> SceneGroup {
    SceneGroup {
        order: SceneGroupOrder::Sequence { phase },
        operations: vec![RenderOperation::Draw { batches }],
    }
}

/// `shadowVolumeGroup` in `render/scene/submissions.ts`.
/// Error kind: RangeError (from `sourceDrawGroup`).
pub fn shadow_volume_group(
    material: RegisteredSceneMaterial,
    source: Option<SourceSurfaceOrder>,
    operation: ShadowVolume,
) -> Result<SceneGroup, String> {
    let order = match source {
        None => SceneGroupOrder::Compiled {
            material: CompiledMaterial {
                finished_sort: material.finished_sort,
            },
        },
        Some(source) => source_draw_group(material, source, Vec::new())?.order,
    };
    Ok(SceneGroup {
        order,
        operations: vec![RenderOperation::ShadowVolume(operation)],
    })
}

/// `sceneModelBatches` in `render/scene/submissions.ts`.
pub fn scene_model_batches(groups: &[SceneGroup]) -> Vec<&DrawBatch> {
    let mut result = Vec::new();
    for group in groups {
        for operation in &group.operations {
            if let RenderOperation::Draw { batches } = operation {
                result.extend(batches.iter());
            }
        }
    }
    result
}

fn priority(order: &SceneGroupOrder) -> f64 {
    match order {
        SceneGroupOrder::Sequence { phase } => match phase {
            SequencePhase::Sky => 2.0,
            SequencePhase::Opaque => 3.0,
            SequencePhase::Translucent => 9.0,
        },
        SceneGroupOrder::Compiled { material } => material.finished_sort,
        SceneGroupOrder::Source { material, .. } => material.finished_sort,
    }
}

struct PendingEntry {
    group: SceneGroup,
    ordinal: usize,
}

struct SourceWork {
    operations: Vec<RenderOperation>,
    ordinal: usize,
    priority: f64,
    registration: u32,
    view: SourceViewOrder,
    entity: SourceEntityOrder,
    fog: f64,
    dlight: f64,
    sort: u32,
}

struct WorkRange<'a> {
    source: &'a mut [SourceWork],
}

impl SortRange for WorkRange<'_> {
    fn length(&self) -> usize {
        self.source.len()
    }

    fn get_sort(&self, index: usize) -> u32 {
        self.source[index].sort
    }

    fn set_sort(&mut self, index: usize, value: u32) {
        self.source[index].sort = value;
    }

    fn swap(&mut self, first: usize, second: usize) {
        <[SourceWork]>::swap(self.source, first, second);
    }
}

fn compare_order(
    left_priority: f64,
    left_ordinal: usize,
    right_priority: f64,
    right_ordinal: usize,
) -> std::cmp::Ordering {
    left_priority
        .partial_cmp(&right_priority)
        .unwrap_or(std::cmp::Ordering::Equal)
        .then_with(|| left_ordinal.cmp(&right_ordinal))
}

fn flush_pending(
    pending: &mut Vec<PendingEntry>,
    result: &mut Vec<RenderOperation>,
) -> Result<(), String> {
    if pending.is_empty() {
        return Ok(());
    }
    let pending: Vec<PendingEntry> = std::mem::take(pending);
    let mut generic: Vec<PendingEntry> = Vec::new();
    let mut source: Vec<SourceWork> = Vec::new();
    let mut sequence: Vec<PendingEntry> = Vec::new();
    for entry in pending {
        match &entry.group.order {
            SceneGroupOrder::Compiled { .. } => generic.push(entry),
            SceneGroupOrder::Source {
                material,
                source: surface,
            } => source.push(SourceWork {
                operations: entry.group.operations,
                ordinal: entry.ordinal,
                priority: material.finished_sort,
                registration: material.registration.id,
                view: surface.view.clone(),
                entity: surface.entity,
                fog: surface.fog,
                dlight: surface.dlight,
                sort: 0,
            }),
            SceneGroupOrder::Sequence { .. } => sequence.push(entry),
        }
    }
    generic.sort_by(|a, b| {
        compare_order(
            priority(&a.group.order),
            a.ordinal,
            priority(&b.group.order),
            b.ordinal,
        )
    });
    if let Some(first) = source.first() {
        let view = first.view.clone();
        let ranks: Vec<(u32, usize)> = view
            .registrations
            .snapshot
            .iter()
            .enumerate()
            .map(|(index, material)| (material.registration.id, index))
            .collect();
        for entry in &mut source {
            if !entry.view.same_view(&view) {
                return Err("Different source views share a sortable range".to_string());
            }
            let rank = match ranks.iter().find(|(id, _)| *id == entry.registration) {
                Some((_, rank)) => *rank,
                None => return Err("Source material has no published shader rank".to_string()),
            };
            if rank >= 16384 {
                return Err("Source shader rank exceeds the draw-sort field".to_string());
            }
            let entity = match entry.entity {
                SourceEntityOrder::World => 1022,
                SourceEntityOrder::RefEntity { index } => index as u32,
            };
            entry.sort =
                pack_source_draw_sort(rank as u32, entity, entry.fog as u32, entry.dlight as u32);
        }
        sort_draw_surfs(&mut WorkRange {
            source: &mut source,
        })?;
    }
    // Merge generic (compiled) and source entries by (priority, ordinal) in O(N) via VecDeque.
    let mut compiled: std::collections::VecDeque<PendingEntry> =
        std::collections::VecDeque::with_capacity(source.len() + generic.len());
    let mut source_remaining: std::collections::VecDeque<SourceWork> = source.into();
    let mut generic_remaining: std::collections::VecDeque<PendingEntry> = generic.into();
    while !source_remaining.is_empty() || !generic_remaining.is_empty() {
        let native_priority = source_remaining.front().map(|entry| entry.priority);
        let other_priority = generic_remaining
            .front()
            .map(|entry| priority(&entry.group.order));
        let take_native = match (
            native_priority,
            other_priority,
            source_remaining.front(),
            generic_remaining.front(),
        ) {
            (Some(native), Some(other), Some(entry), Some(generic_entry)) => {
                compare_order(native, entry.ordinal, other, generic_entry.ordinal)
                    == std::cmp::Ordering::Less
            }
            (Some(_), None, _, _) => true,
            _ => false,
        };
        if take_native {
            let entry = source_remaining.pop_front().expect("source entry");
            compiled.push_back(PendingEntry {
                group: SceneGroup {
                    order: SceneGroupOrder::Compiled {
                        material: CompiledMaterial {
                            finished_sort: entry.priority,
                        },
                    },
                    operations: entry.operations,
                },
                ordinal: entry.ordinal,
            });
        } else {
            let entry = generic_remaining.pop_front().expect("generic entry");
            compiled.push_back(entry);
        }
    }
    let mut sequence_remaining: std::collections::VecDeque<PendingEntry> = sequence.into();
    while !compiled.is_empty() || !sequence_remaining.is_empty() {
        let material_priority = compiled.front().map(|entry| priority(&entry.group.order));
        let legacy_priority = sequence_remaining
            .front()
            .map(|entry| priority(&entry.group.order));
        let take_material = match (
            material_priority,
            legacy_priority,
            compiled.front(),
            sequence_remaining.front(),
        ) {
            (Some(material), Some(legacy), Some(entry), Some(sequence_entry)) => {
                compare_order(material, entry.ordinal, legacy, sequence_entry.ordinal)
                    == std::cmp::Ordering::Less
            }
            (Some(_), None, _, _) => true,
            _ => false,
        };
        if take_material {
            let entry = compiled.pop_front().expect("compiled entry");
            result.extend(entry.group.operations);
        } else {
            let entry = sequence_remaining.pop_front().expect("sequence entry");
            result.extend(entry.group.operations);
        }
    }
    Ok(())
}

/// `finishSceneOperations` in `render/scene/submissions.ts`.
/// Error kinds: RangeError.
pub fn finish_scene_operations(input: &[SceneOperation]) -> Result<Vec<RenderOperation>, String> {
    let mut result = Vec::new();
    let mut pending: Vec<PendingEntry> = Vec::new();
    for operation in input {
        match operation {
            SceneOperation::Group(group) => pending.push(PendingEntry {
                group: group.clone(),
                ordinal: pending.len(),
            }),
            SceneOperation::Operation(operation) => {
                flush_pending(&mut pending, &mut result)?;
                result.push(operation.clone());
            }
        }
    }
    flush_pending(&mut pending, &mut result)?;
    Ok(result)
}

fn same_render_state(a: &RenderState, b: &RenderState) -> bool {
    a.blend_source == b.blend_source
        && a.blend_destination == b.blend_destination
        && a.depth_test == b.depth_test
        && a.depth_write == b.depth_write
        && a.alpha_test == b.alpha_test
        && a.cull == b.cull
        && a.depth_range[0] == b.depth_range[0]
        && a.depth_range[1] == b.depth_range[1]
        && match (a.polygon_offset, b.polygon_offset) {
            (None, None) => true,
            (Some((a_factor, a_units)), Some((b_factor, b_units))) => {
                a_factor == b_factor && a_units == b_units
            }
            _ => false,
        }
}

fn same_texture(a: &TextureBinding, b: &TextureBinding) -> bool {
    match (a, b) {
        (TextureBinding::BindImage { image: left }, TextureBinding::BindImage { image: right }) => {
            Rc::ptr_eq(left, right) || left.ordinal == right.ordinal
        }
        (
            TextureBinding::DynamicImage { source: left },
            TextureBinding::DynamicImage { source: right },
        ) => Rc::ptr_eq(left, right),
        (TextureBinding::RetainCurrentTexture, TextureBinding::RetainCurrentTexture) => true,
        _ => false,
    }
}

fn same_atlas(a: &Option<Rc<Q2ShadowAtlas>>, b: &Option<Rc<Q2ShadowAtlas>>) -> bool {
    match (a, b) {
        (Some(left), Some(right)) => Rc::ptr_eq(left, right),
        (None, None) => true,
        _ => false,
    }
}

fn same_lighting(a: &BatchLighting, b: &BatchLighting) -> bool {
    match (a, b) {
        (BatchLighting::Vertex, BatchLighting::Vertex) => true,
        (
            BatchLighting::VertexOverbright { scale: scale_a },
            BatchLighting::VertexOverbright { scale: scale_b },
        ) => scale_a == scale_b,
        (
            BatchLighting::Q2World {
                pass: pass_a,
                atlas: atlas_a,
                lights: lights_a,
                shade_scale: scale_a,
                ..
            },
            BatchLighting::Q2World {
                pass: pass_b,
                atlas: atlas_b,
                lights: lights_b,
                shade_scale: scale_b,
                ..
            },
        ) => {
            if pass_a != pass_b || !same_atlas(atlas_a, atlas_b) || !Rc::ptr_eq(lights_a, lights_b)
            {
                return false;
            }
            if *pass_a == Q2WorldPass::Model {
                return scale_a == scale_b;
            }
            true
        }
        (
            BatchLighting::Q2ModelShadow {
                atlas: atlas_a,
                shade_scale: scale_a,
                lights: lights_a,
                ..
            },
            BatchLighting::Q2ModelShadow {
                atlas: atlas_b,
                shade_scale: scale_b,
                lights: lights_b,
                ..
            },
        ) => Rc::ptr_eq(atlas_a, atlas_b) && scale_a == scale_b && Rc::ptr_eq(lights_a, lights_b),
        _ => false,
    }
}

fn mergeable(a: &DrawBatch, b: &DrawBatch) -> bool {
    if a.space != b.space {
        return false;
    }
    if std::mem::discriminant(&a.texturing) != std::mem::discriminant(&b.texturing)
        || (*a.primitive != *b.primitive)
        || a.texture_effect != b.texture_effect
    {
        return false;
    }
    if let (
        BatchPrimitive::Lines { line_width: left },
        BatchPrimitive::Lines { line_width: right },
    ) = (&*a.primitive, &*b.primitive)
    {
        if left != right {
            return false;
        }
    }
    if !same_texture(&a.texture, &b.texture)
        || !same_render_state(&a.state, &b.state)
        || !same_lighting(&a.lighting, &b.lighting)
    {
        return false;
    }
    if let (BatchTexturing::Pair { second: left, .. }, BatchTexturing::Pair { second: right, .. }) =
        (&a.texturing, &b.texturing)
    {
        if left.environment != right.environment || !same_texture(&left.binding, &right.binding) {
            return false;
        }
    }
    match (&a.fog, &b.fog) {
        (None, None) => {}
        (Some(left), Some(right)) => {
            if std::mem::discriminant(left) != std::mem::discriminant(right) {
                return false;
            }
            match (left, right) {
                (
                    BatchFog::Exp2 {
                        effect: effect_a,
                        color: color_a,
                        density: density_a,
                    },
                    BatchFog::Exp2 {
                        effect: effect_b,
                        color: color_b,
                        density: density_b,
                    },
                ) => {
                    if effect_a != effect_b || density_a != density_b || color_a != color_b {
                        return false;
                    }
                }
                (
                    BatchFog::Constant {
                        color: color_a,
                        amount: amount_a,
                    },
                    BatchFog::Constant {
                        color: color_b,
                        amount: amount_b,
                    },
                ) => {
                    if color_a != color_b || amount_a != amount_b {
                        return false;
                    }
                }
                _ => return false,
            }
        }
        _ => return false,
    }
    true
}

enum LightingBuilder {
    Other {
        lighting: BatchLighting,
    },
    Q2World {
        template: BatchLighting,
        world_positions: Vec<Vec3>,
        normals: Vec<Vec3>,
    },
    Q2ModelShadow {
        template: BatchLighting,
        world_positions: Vec<Vec3>,
    },
}

fn lighting_builder(lighting: &BatchLighting) -> LightingBuilder {
    match lighting {
        BatchLighting::Q2World {
            world_positions,
            normals,
            ..
        } => LightingBuilder::Q2World {
            template: lighting.clone(),
            world_positions: world_positions.clone(),
            normals: normals.clone(),
        },
        BatchLighting::Q2ModelShadow {
            world_positions, ..
        } => LightingBuilder::Q2ModelShadow {
            template: lighting.clone(),
            world_positions: world_positions.clone(),
        },
        other => LightingBuilder::Other {
            lighting: other.clone(),
        },
    }
}

fn extend_lighting(builder: &mut LightingBuilder, lighting: &BatchLighting) {
    match (builder, lighting) {
        (
            LightingBuilder::Q2World {
                world_positions,
                normals,
                ..
            },
            BatchLighting::Q2World {
                world_positions: other_positions,
                normals: other_normals,
                ..
            },
        ) => {
            world_positions.extend_from_slice(other_positions);
            normals.extend_from_slice(other_normals);
        }
        (
            LightingBuilder::Q2ModelShadow {
                world_positions, ..
            },
            BatchLighting::Q2ModelShadow {
                world_positions: other_positions,
                ..
            },
        ) => {
            world_positions.extend_from_slice(other_positions);
        }
        _ => {}
    }
}

fn built_lighting(builder: LightingBuilder) -> BatchLighting {
    match builder {
        LightingBuilder::Q2World {
            template,
            world_positions,
            normals,
        } => match template {
            BatchLighting::Q2World {
                pass,
                atlas,
                lights,
                shade_scale,
                ..
            } => BatchLighting::Q2World {
                pass,
                atlas,
                lights,
                world_positions,
                normals,
                shade_scale,
            },
            other => other,
        },
        LightingBuilder::Q2ModelShadow {
            template,
            world_positions,
        } => match template {
            BatchLighting::Q2ModelShadow {
                lights,
                shade_scale,
                atlas,
                ..
            } => BatchLighting::Q2ModelShadow {
                world_positions,
                lights,
                shade_scale,
                atlas,
            },
            other => other,
        },
        LightingBuilder::Other { lighting } => lighting,
    }
}

struct BatchBuilder {
    template: DrawBatch,
    lighting: LightingBuilder,
}

fn start_builder(template: DrawBatch) -> BatchBuilder {
    let lighting = lighting_builder(&template.lighting);
    BatchBuilder { template, lighting }
}

fn extend_builder(builder: &mut BatchBuilder, batch: &DrawBatch) {
    let offset = match &builder.template.texturing {
        BatchTexturing::Single { vertices } => vertices.len(),
        BatchTexturing::Pair { vertices, .. } => vertices.len(),
    };
    match (&mut builder.template.texturing, &batch.texturing) {
        (BatchTexturing::Single { vertices }, BatchTexturing::Single { vertices: other }) => {
            vertices.extend(other.iter().copied())
        }
        (
            BatchTexturing::Pair { vertices, .. },
            BatchTexturing::Pair {
                vertices: other, ..
            },
        ) => {
            vertices.extend(other.iter().copied());
        }
        _ => {}
    }
    for index in &batch.indices {
        builder.template.indices.push(index + offset as u32);
    }
    extend_lighting(&mut builder.lighting, &batch.lighting);
}

fn finish_builder(builder: BatchBuilder) -> DrawBatch {
    let mut template = builder.template;
    template.lighting = built_lighting(builder.lighting);
    template
}

fn merge_run(run: &[DrawBatch]) -> DrawBatch {
    let first = run.first().expect("cannot merge an empty draw run");
    let mut builder = start_builder(first.clone());
    for batch in &run[1..] {
        extend_builder(&mut builder, batch);
    }
    finish_builder(builder)
}

/// `mergeDrawOperations` in `render/scene/submissions.ts`.
pub fn merge_draw_operations(input: &[RenderOperation]) -> Vec<RenderOperation> {
    let mut result = Vec::new();
    let mut pending: Vec<DrawBatch> = Vec::new();
    let mut run: Vec<DrawBatch> = Vec::new();
    let flush_run = |_result: &mut Vec<RenderOperation>,
                     pending: &mut Vec<DrawBatch>,
                     run: &mut Vec<DrawBatch>| {
        if run.len() == 1 {
            if let Some(only) = run.first() {
                pending.push(only.clone());
            }
        } else if run.len() > 1 {
            pending.push(merge_run(run));
        }
        run.clear();
    };
    let flush = |result: &mut Vec<RenderOperation>,
                 pending: &mut Vec<DrawBatch>,
                 run: &mut Vec<DrawBatch>| {
        flush_run(result, pending, run);
        if !pending.is_empty() {
            result.push(RenderOperation::Draw {
                batches: std::mem::take(pending),
            });
        }
    };
    for operation in input {
        match operation {
            RenderOperation::Draw { batches } => {
                for batch in batches {
                    if let Some(template) = run.first() {
                        if !mergeable(template, batch) {
                            flush_run(&mut result, &mut pending, &mut run);
                        }
                    }
                    run.push(batch.clone());
                }
            }
            other => {
                flush(&mut result, &mut pending, &mut run);
                result.push(other.clone());
            }
        }
    }
    flush(&mut result, &mut pending, &mut run);
    result
}
