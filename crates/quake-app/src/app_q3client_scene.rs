// NEEDS-LIB-REGISTRATION: pub mod app_q3client_scene; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client scene live layer.
//! Port of `src/app/bootstrap/q3-client/scene.ts`
//! (`ApplicationQ3SceneRenderer`, `Q3SceneRenderOptions`):
//! model grouping by asset provider, render-flag filtering for
//! view weapons and mirror clips, default-model/fog selection,
//! closed-renderer guards, the `operations` per-entity dispatch
//! (skips, bad-retype error, default/brush/provider model draws,
//! beam/sprite/rail effect facts), surface-order construction,
//! polygon-addition partitioning, and the renderer lifecycle
//! (lazy per-provider renderer cache, preload planning, close).
//! Material/model rendering stays host-bound (`SceneModelRenderer`
//! preload/prepare, world model preparation and material
//! contexts, material batch preparation, primitive geometry and
//! batches, picture/material-registration lookups, the view
//! projector and white image); this module owns admission facts.

use quake_content::q3_ref_entity::{RefEntity, RefModelEntity, SceneModel, ShadedEntity};
use quake_content::q3_scene::{
    q3_procedural_fog, ModelSourceOptions, PresentedModel, Q3AdmittedPoly, Q3FogSelection,
    Q3SceneContent,
};
use quake_contracts::math::{Axis, Vec2, Vec3, Vec4};
use quake_contracts::render::{RenderState, SceneCamera, SceneClip};
use quake_core::common_parse::{CommonError, CommonErrorCode};

use crate::app_presentation_host::SceneSurfaceOrder;
use crate::render_settings::{RailSettings, DEFAULT_RAIL_SETTINGS};

/// Render flag: view weapon (offset into weapon camera).
pub const RENDER_FIRST_PERSON: i32 = 4;

/// Render flag: skip in default clip (`clip.kind === "none"`).
pub const RENDER_SKIP_IN_CLIP: i32 = 2;

/// `Q3SceneRenderOptions` in TS.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SceneRenderOptions {
    /// `viewOffset`: first-person camera translation, if any.
    pub view_offset: Option<Vec3>,
    /// `noWorldModel`: render without the world model.
    pub no_world_model: bool,
    /// `rail`: rail geometry settings (`None` selects the defaults).
    pub rail: Option<RailSettings>,
    /// `splitScreen`: the view is one seat of a split-screen layout.
    pub split_screen: bool,
    /// `supplementalViewWeapon`: this pass only supplements the
    /// view weapon, so first-person entities are skipped.
    pub supplemental_view_weapon: bool,
}

impl Default for Q3SceneRenderOptions {
    fn default() -> Self {
        Self {
            view_offset: None,
            no_world_model: false,
            rail: None,
            split_screen: false,
            supplemental_view_weapon: false,
        }
    }
}

/// Resolved rail settings (`options.rail ?? DEFAULT_RAIL_SETTINGS`).
pub fn rail_settings(options: &Q3SceneRenderOptions) -> RailSettings {
    options.rail.unwrap_or(DEFAULT_RAIL_SETTINGS)
}

/// Fixed batch render state (module `state` in TS, used by the
/// default-model and beam batches): opaque blending, less-equal
/// depth test with writes, no alpha test, back-face culling,
/// full depth range, no polygon offset.
pub fn batch_state() -> RenderState {
    RenderState::opaque()
}

/// Should a view-weapon entity use the weapon camera?
pub fn uses_weapon_camera(render_flags: i32, options: &Q3SceneRenderOptions) -> bool {
    (render_flags & RENDER_FIRST_PERSON) != 0 && options.split_screen && !options.no_world_model
}

/// Should a supplemental view weapon be skipped?
pub fn skips_supplemental_weapon(render_flags: i32, options: &Q3SceneRenderOptions) -> bool {
    options.supplemental_view_weapon
        && !options.no_world_model
        && (render_flags & RENDER_FIRST_PERSON) != 0
}

/// Should an entity be skipped inside portal/mirror clips?
pub fn skips_in_portal_clip(render_flags: i32, portal_clip: bool) -> bool {
    portal_clip && (render_flags & RENDER_FIRST_PERSON) != 0
}

/// Should an entity be skipped in the default (none) clip?
pub fn skips_in_default_clip(render_flags: i32, none_clip: bool) -> bool {
    none_clip && (render_flags & RENDER_SKIP_IN_CLIP) != 0
}

/// Default-model skip (flag 2 in the none clip).
pub fn default_model_visible(render_flags: i32, none_clip: bool) -> bool {
    !(none_clip && (render_flags & RENDER_SKIP_IN_CLIP) != 0)
}

/// Fog index for a polygon/entity (fog volume + 1, else 0).
pub fn fog_index(fog_volume: Option<usize>) -> i32 {
    match fog_volume {
        Some(index) => index as i32 + 1,
        None => 0,
    }
}

/// Model grouping by provider id (brush models are skipped).
pub fn group_models_by_provider(models: &[(String, bool)]) -> Vec<(String, usize)> {
    let mut groups: Vec<(String, usize)> = Vec::new();
    for (provider, is_brush) in models {
        if *is_brush {
            continue;
        }
        if let Some(entry) = groups.iter_mut().find(|(id, _)| id == provider) {
            entry.1 += 1;
        } else {
            groups.push((provider.clone(), 1));
        }
    }
    groups
}

/// Closed-renderer guard message.
pub fn closed_error() -> String {
    "Q3 scene renderer is closed".to_string()
}

/// First-entity index offset for admission entities.
pub fn entity_order_index(first_entity: usize, index: usize) -> usize {
    first_entity + index
}

/// Missing-source-admission error (`operations` guard in TS).
pub fn missing_source_admission_error() -> String {
    "Q3 view has no source admission".to_string()
}

/// Lost-provider error (`models` and the model branch in TS).
pub fn lost_asset_provider_error() -> String {
    "Cgame model lost its selected asset provider".to_string()
}

/// Lost-descriptor error (admitted model without a prepared model).
pub fn lost_model_descriptor_error() -> String {
    "Admitted Q3 model lost its prepared descriptor".to_string()
}

/// Bad-retype error for an admitted poly entity
/// (`CommonError("drop", ...)` in TS).
pub fn bad_retype_error() -> CommonError {
    CommonError::new(CommonErrorCode::Drop, "R_AddEntitySurfaces: Bad reType")
}

/// Require the view source admission (`input.source` in TS
/// `operations`): `None` fails with the missing-source error.
pub fn require_source_admission<T>(source: Option<T>) -> Result<T, String> {
    source.ok_or_else(missing_source_admission_error)
}

/// Whether the camera clip is a portal clip (`clip.kind`).
pub fn clip_is_portal(clip: &SceneClip) -> bool {
    matches!(clip, SceneClip::Portal { .. })
}

/// Whether the camera clip is the default clip (`clip.kind`).
pub fn clip_is_none(clip: &SceneClip) -> bool {
    matches!(clip, SceneClip::None)
}

/// Whether the camera clip is a mirroring portal (the sprite
/// geometry mirror flag in TS `operations`).
pub fn clip_is_mirror_portal(clip: &SceneClip) -> bool {
    matches!(clip, SceneClip::Portal { mirror: true, .. })
}

/// Render flags of an admitted entity. The Rust poly record
/// carries no flags, so polys read as zero here (the TS
/// source-handle poly record can carry flags, but admitted
/// scene polys are not ref entities).
pub fn entity_render_flags(entity: &RefEntity) -> i32 {
    match entity {
        RefEntity::Model(record) => record.shaded.render_flags,
        RefEntity::Sprite(record) => record.shaded.render_flags,
        RefEntity::Beam(record) => record.shaded.render_flags,
        RefEntity::RailCore(record) => record.shaded.render_flags,
        RefEntity::Portal(record) => record.render_flags,
        RefEntity::Poly(_) => 0,
    }
}

/// Weapon camera for the view (`q3WeaponCamera` applied in TS
/// `operations` with `splitScreen && !noWorldModel`).
pub fn weapon_camera(camera: &SceneCamera, options: &Q3SceneRenderOptions) -> SceneCamera {
    crate::app_q3client_view::q3_weapon_camera(
        camera,
        options.split_screen && !options.no_world_model,
    )
}

/// Whether an entity is translated by the view offset
/// (`!noWorldModel && (renderFlags & 4) !== 0`, applied to the
/// admitted ref entity and to the prepared model entity).
pub fn applies_view_offset(render_flags: i32, options: &Q3SceneRenderOptions) -> bool {
    !options.no_world_model && (render_flags & RENDER_FIRST_PERSON) != 0
}

/// Admitted entity as rendered in this view: first-person
/// entities follow the translated camera (`offsetQ3ViewReference`
/// in TS `operations`); every other entity is unchanged.
pub fn admitted_entity_for_view(entity: &RefEntity, options: &Q3SceneRenderOptions) -> RefEntity {
    if applies_view_offset(entity_render_flags(entity), options) {
        crate::app_q3client_view::offset_q3_view_reference(entity, options.view_offset)
    } else {
        entity.clone()
    }
}

/// Whether a model entity renders through the weapon view input
/// instead of the world view input (`(renderFlags & 4) !== 0`
/// selects `weaponInput` in TS, regardless of world-model mode).
pub fn selects_weapon_input(render_flags: i32) -> bool {
    (render_flags & RENDER_FIRST_PERSON) != 0
}

/// Rendered origin of a presented model: its transform origin
/// after the view offset when the offset applies (the
/// `offsetQ3ViewEntity` result read by the brush-model branch).
pub fn rendered_model_origin(
    model: &PresentedModel,
    render_flags: i32,
    options: &Q3SceneRenderOptions,
) -> Vec3 {
    let origin = model.entity.transform.origin;
    if applies_view_offset(render_flags, options) {
        if let Some(delta) = options.view_offset {
            return Vec3 {
                x: origin.x + delta.x,
                y: origin.y + delta.y,
                z: origin.z + delta.z,
            };
        }
    }
    origin
}

/// Per-entity outcome of the TS `operations` dispatch, in TS
/// check order: supplemental-weapon skip, portal first-person
/// skip, poly bad-retype, portal-surface skip, then the model
/// branches, then the default-clip skip for effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3EntityDisposition {
    /// Supplemental view weapon pass skips first-person entities.
    SkipSupplementalWeapon,
    /// Portal clips skip first-person entities.
    SkipPortalFirstPerson,
    /// Admitted poly entity: caller raises [`bad_retype_error`].
    BadRetype,
    /// Portal surface: never drawn by this renderer.
    SkipPortalSurface,
    /// Default placeholder model draw.
    DefaultModel,
    /// Flag-2 entity inside the default clip (default model or
    /// beam/sprite/rail effect).
    SkipInDefaultClip,
    /// Prepared model: caller resolves its descriptor and
    /// provider (brush models draw through the world).
    Model,
    /// Beam batch draw.
    Beam,
    /// Sprite geometry draw.
    Sprite,
    /// Rail-core/rail-rings/lightning geometry draw.
    Rail,
}

/// Classify one admitted entity for `operations`. Pass the
/// original admitted entity: the view offset never changes
/// render flags or kind, matching the TS checks on the
/// possibly-offset entity.
pub fn entity_disposition(
    entity: &RefEntity,
    clip: &SceneClip,
    options: &Q3SceneRenderOptions,
) -> Q3EntityDisposition {
    let flags = entity_render_flags(entity);
    if skips_supplemental_weapon(flags, options) {
        return Q3EntityDisposition::SkipSupplementalWeapon;
    }
    if skips_in_portal_clip(flags, clip_is_portal(clip)) {
        return Q3EntityDisposition::SkipPortalFirstPerson;
    }
    match entity {
        RefEntity::Poly(_) => Q3EntityDisposition::BadRetype,
        RefEntity::Portal(_) => Q3EntityDisposition::SkipPortalSurface,
        RefEntity::Model(record) => {
            if record.model.is_default() {
                if skips_in_default_clip(flags, clip_is_none(clip)) {
                    Q3EntityDisposition::SkipInDefaultClip
                } else {
                    Q3EntityDisposition::DefaultModel
                }
            } else {
                Q3EntityDisposition::Model
            }
        }
        RefEntity::Beam(_) | RefEntity::Sprite(_) | RefEntity::RailCore(_) => {
            if skips_in_default_clip(flags, clip_is_none(clip)) {
                return Q3EntityDisposition::SkipInDefaultClip;
            }
            match entity {
                RefEntity::Beam(_) => Q3EntityDisposition::Beam,
                RefEntity::Sprite(_) => Q3EntityDisposition::Sprite,
                _ => Q3EntityDisposition::Rail,
            }
        }
    }
}

/// Presented model prepared for one admitted entity index (the
/// `entityIndex` map in TS `operations`; a later duplicate
/// index wins, as in `Map` construction). Missing descriptors
/// fail with the lost-descriptor error.
pub fn presented_model_for(
    models: &[PresentedModel],
    admission_index: usize,
) -> Result<&PresentedModel, String> {
    models
        .iter()
        .rev()
        .find(|model| model.entity_index == admission_index)
        .ok_or_else(lost_model_descriptor_error)
}

/// Whether a presented model draws as a world brush model
/// (`entity.model.kind === "brush-model"` in TS, the inline
/// model of the source ref entity).
pub fn is_brush_model(model: &PresentedModel) -> bool {
    model.entity.is_inline
}

/// Default-model draw facts (`defaultModelBatch` input in TS):
/// the admitted entity pose at unit scale, drawn with
/// [`batch_state`] and the white image at fog index zero.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3DefaultModelDraw {
    pub origin: Vec3,
    pub axis: Axis,
    pub scale: Vec3,
}

/// Default-model draw for one admitted model entity (pass the
/// view-offset entity from [`admitted_entity_for_view`]).
pub fn default_model_draw(entity: &RefModelEntity) -> Q3DefaultModelDraw {
    Q3DefaultModelDraw {
        origin: entity.origin,
        axis: entity.axis.clone(),
        scale: Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    }
}

/// Brush-model draw facts (the world `prepareModel` call in
/// TS): inline model index, rendered pose, animation frame and
/// entity color from the admitted entity, and whether the
/// weapon view input is selected.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3BrushModelDraw {
    pub model_index: i32,
    pub origin: Vec3,
    pub axis: Axis,
    pub animation_frame: i32,
    pub entity_rgba: Vec4,
    pub weapon_input: bool,
}

/// Brush-model draw for one admitted model entity and its
/// presented model (entity pose fields come from the admitted
/// entity; the origin is the rendered presented origin).
pub fn brush_model_draw(
    entity: &RefModelEntity,
    model: &PresentedModel,
    options: &Q3SceneRenderOptions,
) -> Q3BrushModelDraw {
    let flags = entity.shaded.render_flags;
    Q3BrushModelDraw {
        model_index: model.entity.inline_index,
        origin: rendered_model_origin(model, flags, options),
        axis: entity.axis.clone(),
        animation_frame: entity.frame,
        entity_rgba: entity.shaded.shader_rgba,
        weapon_input: selects_weapon_input(flags),
    }
}

/// Provider-model prepare options (the options object built for
/// `SceneModelRenderer.prepare` in TS): the presented model
/// options, world-model mode, shader texcoord, refentity order
/// index, and whether the weapon view input is selected. The
/// source view token stays with the host order.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ModelPrepareOptions {
    pub options: ModelSourceOptions,
    pub no_world_model: bool,
    pub shader_tex_coord: Vec2,
    pub entity_order: usize,
    pub weapon_input: bool,
}

/// Provider-model prepare options for one admitted model entity.
pub fn model_prepare_options(
    entity: &RefModelEntity,
    model: &PresentedModel,
    first_entity: usize,
    index: usize,
    options: &Q3SceneRenderOptions,
) -> Q3ModelPrepareOptions {
    Q3ModelPrepareOptions {
        options: model.options.clone(),
        no_world_model: options.no_world_model,
        shader_tex_coord: entity.shaded.shader_tex_coord,
        entity_order: entity_order_index(first_entity, index),
        weapon_input: selects_weapon_input(entity.shaded.render_flags),
    }
}

/// Effect material source: entities without a custom shader
/// draw with the default source material; custom shaders draw
/// with their registered picture material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3EffectMaterial {
    Default,
    Custom,
}

/// Effect material source for one shaded entity.
pub fn effect_material(shaded: &ShadedEntity) -> Q3EffectMaterial {
    if shaded.custom_shader.is_none() {
        Q3EffectMaterial::Default
    } else {
        Q3EffectMaterial::Custom
    }
}

/// Effect geometry selection in TS `operations`: beams draw as
/// a fixed-state batch, sprites orient against the camera axis
/// (mirrored inside mirror portals), rail-family entities
/// build rail geometry against the camera origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q3EffectGeometry {
    Beam,
    Sprite { mirror: bool },
    Rail { settings: RailSettings },
}

/// Effect geometry for one admitted entity, or `None` for
/// models, portal surfaces and polys.
pub fn effect_geometry(
    entity: &RefEntity,
    clip: &SceneClip,
    options: &Q3SceneRenderOptions,
) -> Option<Q3EffectGeometry> {
    match entity {
        RefEntity::Beam(_) => Some(Q3EffectGeometry::Beam),
        RefEntity::Sprite(_) => Some(Q3EffectGeometry::Sprite {
            mirror: clip_is_mirror_portal(clip),
        }),
        RefEntity::RailCore(_) => Some(Q3EffectGeometry::Rail {
            settings: rail_settings(options),
        }),
        _ => None,
    }
}

/// Fog-selection sphere (origin, radius) of an effect entity.
/// The Rust beam record carries no fog radius (the TS beam
/// `radius` field), so beams return `None` here and resolve
/// through [`procedural_fog_for`] with the caller's source
/// radius. Pass the view-offset entity.
pub fn effect_fog_sphere(entity: &RefEntity) -> Option<(Vec3, f32)> {
    match entity {
        RefEntity::Sprite(record) => Some((record.origin, record.radius as f32)),
        RefEntity::RailCore(record) => Some((record.origin, record.radius as f32)),
        _ => None,
    }
}

/// Procedural fog for one effect sphere (`noWorldModel` views
/// never select fog; otherwise the first overlapping fog
/// selection wins, as in `q3ProceduralFog`).
pub fn procedural_fog_for(
    origin: Vec3,
    radius: f32,
    fogs: &[Q3FogSelection],
    options: &Q3SceneRenderOptions,
) -> Option<Q3FogSelection> {
    if options.no_world_model {
        None
    } else {
        q3_procedural_fog(origin, radius, fogs)
    }
}

/// Procedural fog for one effect entity with a recorded fog
/// sphere (see [`effect_fog_sphere`] for beams).
pub fn effect_fog(
    entity: &RefEntity,
    fogs: &[Q3FogSelection],
    options: &Q3SceneRenderOptions,
) -> Option<Q3FogSelection> {
    let (origin, radius) = effect_fog_sphere(entity)?;
    procedural_fog_for(origin, radius, fogs, options)
}

/// Material time offset after a shader remap (`base +
/// (remap?.timeOffset ?? 0)` in TS, for admission polygons
/// with the material-context offset and for effects with the
/// entity shader time).
pub fn remap_time_offset(base: f64, remap_offset: Option<f64>) -> f64 {
    base + remap_offset.unwrap_or(0.0)
}

/// Draw-order fog index of a fog selection (`fog === null ? 0
/// : fog.index + 1` in TS).
pub fn selection_fog_index(fog: &Option<Q3FogSelection>) -> i32 {
    match fog {
        Some(selection) => selection.index + 1,
        None => 0,
    }
}

fn surface_order(entity: Option<usize>, surface: i64, fog: i32) -> SceneSurfaceOrder {
    SceneSurfaceOrder {
        entity_is_world: entity.is_none(),
        entity_index: entity,
        surface,
        // Out-of-range indices stay for `SceneSurfaceOrder::
        // validate` to reject, as `sourceDrawGroup` does in TS.
        fog: u32::try_from(fog).unwrap_or(u32::MAX),
        dlight: 0,
    }
}

/// Surface order of one admission polygon: world entity,
/// polygon index as surface, polygon fog, no dlight. The
/// source view token rides the host scene order.
pub fn polygon_surface_order(index: usize, fog: &Option<Q3FogSelection>) -> SceneSurfaceOrder {
    surface_order(None, index as i64, selection_fog_index(fog))
}

/// Surface orders for the admission-polygon pass, in polygon
/// order. Material batches stay host-bound.
pub fn admission_polygon_orders(polygons: &[Q3AdmittedPoly]) -> Vec<SceneSurfaceOrder> {
    polygons
        .iter()
        .enumerate()
        .map(|(index, poly)| polygon_surface_order(index, &poly.fog))
        .collect()
}

/// Surface order of one admitted entity draw: refentity order
/// index, surface zero, selected fog, no dlight (default-model
/// and effect draws in TS).
pub fn entity_surface_order(first_entity: usize, index: usize, fog: i32) -> SceneSurfaceOrder {
    surface_order(Some(entity_order_index(first_entity, index)), 0, fog)
}

/// World-polygon operation predicate in TS `operations`:
/// a scene group with a source order whose entity is the
/// world.
pub fn is_world_polygon_operation(
    is_scene_group: bool,
    order_is_source: bool,
    entity_is_world: bool,
) -> bool {
    is_scene_group && order_is_source && entity_is_world
}

/// Partition caller additions the way TS `operations` splices
/// them: world-polygon additions (first list of original
/// indices, stable order) follow the admission polygons; the
/// rest (second list) are appended after the entity draws.
pub fn partition_polygon_additions<T>(
    additions: &[T],
    is_polygon: impl Fn(&T) -> bool,
) -> (Vec<usize>, Vec<usize>) {
    let mut polygons = Vec::new();
    let mut rest = Vec::new();
    for (index, addition) in additions.iter().enumerate() {
        if is_polygon(addition) {
            polygons.push(index);
        } else {
            rest.push(index);
        }
    }
    (polygons, rest)
}

/// One provider group of presented models (`models` in TS):
/// model indices into the scene model list, in scene order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3ModelGroup {
    pub provider: String,
    pub model_indices: Vec<usize>,
}

/// Group presented models by their selected asset provider,
/// in first-seen provider order. Brush models are skipped
/// (they draw through the world); a model without a provider
/// fails with the lost-provider error. `provider_of` resolves
/// the provider id for a source model (`modelProviders` in TS,
/// keyed by `model.source.model`).
pub fn group_presented_models(
    models: &[PresentedModel],
    provider_of: impl Fn(&SceneModel) -> Option<String>,
) -> Result<Vec<Q3ModelGroup>, String> {
    let mut groups: Vec<Q3ModelGroup> = Vec::new();
    for (index, model) in models.iter().enumerate() {
        if is_brush_model(model) {
            continue;
        }
        let provider = provider_of(&model.source.model).ok_or_else(lost_asset_provider_error)?;
        if let Some(group) = groups.iter_mut().find(|group| group.provider == provider) {
            group.model_indices.push(index);
        } else {
            groups.push(Q3ModelGroup {
                provider,
                model_indices: vec![index],
            });
        }
    }
    Ok(groups)
}

/// Empty model source options (the `{}` fallback of the TS
/// preload options lookup).
pub fn empty_model_options() -> ModelSourceOptions {
    ModelSourceOptions {
        custom_shader: None,
        custom_skin: None,
        non_normalized_axes: false,
    }
}

/// Preload options for one grouped model: its presented
/// options, or empty options when the index has no model.
pub fn preload_options(models: &[PresentedModel], index: usize) -> ModelSourceOptions {
    models
        .get(index)
        .map(|model| model.options.clone())
        .unwrap_or_else(empty_model_options)
}

/// One preload group (`preload` in TS): provider, content
/// index, and model indices into that content's model list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3PreloadGroup {
    pub provider: String,
    pub content_index: usize,
    pub model_indices: Vec<usize>,
}

/// Preload plan over scene contents, in content order and
/// first-seen provider order per content. The per-provider
/// model preload itself stays host-bound.
pub fn plan_preload(
    contents: &[Q3SceneContent],
    provider_of: impl Fn(&SceneModel) -> Option<String>,
) -> Result<Vec<Q3PreloadGroup>, String> {
    let mut plan = Vec::new();
    for (content_index, content) in contents.iter().enumerate() {
        for group in group_presented_models(&content.models, &provider_of)? {
            plan.push(Q3PreloadGroup {
                provider: group.provider,
                content_index,
                model_indices: group.model_indices,
            });
        }
    }
    Ok(plan)
}

/// Q3 scene renderer lifecycle (`ApplicationQ3SceneRenderer`
/// in TS): the closed flag and the lazily-created per-provider
/// model renderer cache, tracked by provider id. The media
/// assets and model renderers themselves stay host-bound.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApplicationQ3SceneRenderer {
    closed: bool,
    providers: Vec<String>,
}

impl ApplicationQ3SceneRenderer {
    /// Open a renderer with an empty provider cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the renderer is closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Closed-renderer guard (`assertCurrent` in TS).
    pub fn assert_current(&self) -> Result<(), String> {
        if self.closed {
            Err(closed_error())
        } else {
            Ok(())
        }
    }

    /// Renderer slot for one provider, created on first use
    /// (the `renderer` cache in TS): returns the provider's
    /// slot index in insertion order.
    pub fn renderer(&mut self, provider: &str) -> Result<usize, String> {
        self.assert_current()?;
        if let Some(index) = self.providers.iter().position(|known| known == provider) {
            return Ok(index);
        }
        self.providers.push(provider.to_string());
        Ok(self.providers.len() - 1)
    }

    /// Cached provider count.
    pub fn renderer_count(&self) -> usize {
        self.providers.len()
    }

    /// Plan a preload the way TS `preload` drives it: guard,
    /// then per content/provider group take the renderer slot
    /// and re-check the guard after each group (the awaited
    /// host preload runs between the slot take and the
    /// re-check at the call site).
    pub fn preload_plan(
        &mut self,
        contents: &[Q3SceneContent],
        provider_of: impl Fn(&SceneModel) -> Option<String>,
    ) -> Result<Vec<Q3PreloadGroup>, String> {
        self.assert_current()?;
        let plan = plan_preload(contents, provider_of)?;
        for group in &plan {
            self.renderer(&group.provider)?;
            self.assert_current()?;
        }
        Ok(plan)
    }

    /// Guards at the head of TS `operations`, in TS order:
    /// the renderer must be current, then the view must carry
    /// a source admission.
    pub fn operations_source<T>(&self, source: Option<T>) -> Result<T, String> {
        self.assert_current()?;
        require_source_admission(source)
    }

    /// Close the renderer (`close` in TS): later use fails the
    /// guard and the provider cache is dropped.
    pub fn close(&mut self) {
        self.closed = true;
        self.providers.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapon_camera_and_supplemental() {
        let split = Q3SceneRenderOptions {
            split_screen: true,
            ..Q3SceneRenderOptions::default()
        };
        assert!(uses_weapon_camera(RENDER_FIRST_PERSON, &split));
        assert!(!uses_weapon_camera(RENDER_SKIP_IN_CLIP, &split));
        let single = Q3SceneRenderOptions::default();
        assert!(!uses_weapon_camera(RENDER_FIRST_PERSON, &single));
        let supplemental = Q3SceneRenderOptions {
            supplemental_view_weapon: true,
            ..Q3SceneRenderOptions::default()
        };
        assert!(skips_supplemental_weapon(
            RENDER_FIRST_PERSON,
            &supplemental
        ));
        assert!(!skips_supplemental_weapon(
            RENDER_SKIP_IN_CLIP,
            &supplemental
        ));
    }

    #[test]
    fn clip_skips() {
        assert!(skips_in_portal_clip(RENDER_FIRST_PERSON, true));
        assert!(!skips_in_portal_clip(RENDER_FIRST_PERSON, false));
        assert!(skips_in_default_clip(RENDER_SKIP_IN_CLIP, true));
        assert!(default_model_visible(RENDER_SKIP_IN_CLIP, false));
        assert!(!default_model_visible(RENDER_SKIP_IN_CLIP, true));
    }

    #[test]
    fn fog_and_grouping() {
        assert_eq!(fog_index(Some(0)), 1);
        assert_eq!(fog_index(Some(3)), 4);
        assert_eq!(fog_index(None), 0);
        let models = vec![
            ("p1".to_string(), false),
            ("p2".to_string(), false),
            ("p1".to_string(), false),
            ("p3".to_string(), true),
        ];
        assert_eq!(
            group_models_by_provider(&models),
            vec![("p1".to_string(), 2), ("p2".to_string(), 1)]
        );
        assert_eq!(entity_order_index(10, 2), 12);
        assert_eq!(closed_error(), "Q3 scene renderer is closed");
    }
}
