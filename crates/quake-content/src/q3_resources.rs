// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 resources kernels. Pure core of
//! `src/content/q3/presentation/resources.ts`: failed-lookup caps and
//! handle allocation rules.

pub const MAX_FAILED_LOOKUPS: i32 = 256;
pub const DEFAULT_MODEL_HANDLE: i32 = 0;
pub const NULL_SKIN_HANDLE: i32 = 0;
pub const FIRST_SHADER_HANDLE: i32 = 1;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Whether a failed lookup should still be cached (first 256).
pub fn cache_failed_lookup(failed_so_far: i32) -> bool {
    failed_so_far < MAX_FAILED_LOOKUPS
}

/// First free handle after a list of length n.
pub fn next_handle(count: usize) -> i32 {
    count as i32
}

/// Model handle for the default model.
pub fn default_model_handle() -> i32 {
    DEFAULT_MODEL_HANDLE
}

/// Checkpoint `resource` id for a model (`None` for the default model).
/// `SceneModel::Inline` carries no resource id downstream.
fn model_resource_id(model: &SceneModel) -> Option<String> {
    match model {
        SceneModel::Default => None,
        SceneModel::Loaded { resource, .. } => Some(resource.clone()),
        SceneModel::Inline { .. } => None,
    }
}

// --- Live layer: Q3RendererResources ---
// Port of `Q3RendererResources` in `src/content/q3/presentation/resources.ts`:
// handle-owned model/skin/shader caches with failed-lookup caps and the
// client-handle checkpoint gate.

use crate::q3_ref_entity::{RefEntity, RefPoly, SceneModel, SceneShader, SceneSkin};
use crate::q3_scene::{DynamicLight, RenderRefDef};
use quake_contracts::math::Vec3;
use quake_contracts::scene::{BspChild, Q3WorldGeometry};
use quake_core::common_parse::{CommonParseCursor, CommonParseState, ParserSaveState};
use std::collections::HashMap;

/// `Q3ResourceHost` seam (renderer owns the resources).
pub trait ResourceHost {
    fn load_model(&mut self, path: &str) -> Option<u32>;
    fn load_skin(&mut self, path: &str) -> Option<u32>;
    fn load_shader(&mut self, path: &str, mip: bool) -> Option<u32>;
    fn world_loaded(&self) -> bool;
}

// ---------------------------------------------------------------------------
// Live layer: Q3ResourceHost / Q3RendererResources host loop
// ---------------------------------------------------------------------------
// Port of `Q3ResourceHost` and the `Q3RendererResources` host dispatch in
// `src/content/q3/presentation/resources.ts` over the pure kernels above.
// Sibling crate pattern (see `q3_weapons.rs`, `q3_players.rs`): the host is
// a trait seam the owner implements, `Q3RendererResources` holds the
// handle-owned caches and dispatches through it; pure decisions stay as
// returned values, and effects no seam can carry stay host remainder
// documented below, never faked here.
//
// TS type mapping notes:
// * `MaterialPicture` (quake-render, `text/draw2d.ts`) has no crate type
//   in quake-content; the content layer carries it as `SceneShader`
//   (`name` only), exactly like `q3_weapons.rs` / `q3_players.rs`.
// * `WorldScene` (`resources.ts` `{ models: [{ bounds }] }`) is carried as
//   `Q3WorldGeometry` (the same geometry `Q3ResourceWorld::map` exposes).
// * `SourceClusterPVS` is carried as bytes via `cluster_byte` helpers on
//   `Q3WorldGeometry::visibility`; see `q3_world::CollisionWorld`.
// * `Q3ResourceWorld::clusterPVS` is the `Q3ResourceWorld` trait below.
// * Async (`Promise`/`async`) is synchronous: callers pass already-prepared
//   bytes; the host seam loads them synchronously.
//
// Host remainder (no seam carries them; never faked here):
// * Renderer-owned `material.order` allocation: renderer handles stay
//   sequential in `Q3RendererResources` (same approximation as the legacy
//   `ResourceHost` path); the exact `CompiledMaterial` order is host-bound.
// * `captureCheckpoint`/`restoreCheckpoint` save encode/decode via
//   `SaveReader` and `CommonParseState::capture_save_state` lives with the
//   save layer; this file carries the checkpoint guards, the
//   `Q3ResourceCheckpoint` plan, and the capture/restore assembly against
//   the decoded plan (the parser save state itself stays with the save
//   layer: the plan carries entity source/offset only).

/// `Q3ResourceHost` in `resources.ts`: the selected mount plan and shared
/// renderer own these resources, not cgame.
pub trait Q3ResourceHost {
    fn load_model(&mut self, path: &str) -> SceneModel;
    fn load_skin(&mut self, path: &str) -> Option<SceneSkin>;
    fn load_shader(&mut self, path: &str, mip: bool) -> Option<SceneShader>;
    fn load_world(&mut self, path: &str) -> Result<Q3WorldGeometry, String>;
    fn remap_shader(
        &mut self,
        original: &str,
        replacement: &str,
        offset: &str,
    ) -> Result<(), String>;
    fn zero_picture(&self) -> SceneShader;
    fn clear_scene(&mut self);
    fn add_ref_entity(&mut self, entity: RefEntity);
    fn add_poly(&mut self, poly: RefPoly);
    fn add_light(&mut self, light: DynamicLight);
    fn render_scene(&mut self, refdef: RenderRefDef);
}

/// `Q3ResourceWorld` in `resources.ts`.
pub trait Q3ResourceWorld {
    fn map(&self) -> &Q3WorldGeometry;
    fn cluster_pvs_byte(&self, cluster: i32, byte_index: usize) -> u8;
}

/// One `shaderRequests` row.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderRequest {
    pub path: String,
    pub mip: bool,
    pub handle: i32,
}

/// Checkpoint plan (`captureCheckpoint` in `resources.ts`).
/// Encode/decode stays with the save layer; this is the pure plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ResourceCheckpoint {
    pub models: Vec<(String, i32, Option<String>)>,
    pub skins: Vec<(String, i32, Option<Vec<(String, String)>>)>,
    pub shaders: Vec<(String, bool, i32, Option<String>)>,
    pub bindings: Vec<(String, i32)>,
    pub world_loaded: bool,
    pub entity_source: String,
    pub entity_offset: Option<usize>,
}

/// `Q3RendererResources` live state.
#[derive(Default)]
pub struct Q3RendererResources {
    pub client_handles: bool,
    pub world_loaded: bool,
    model_names: HashMap<String, i32>,
    models: Vec<u32>,
    model_objects: Vec<SceneModel>,
    failed_models: i32,
    skins: HashMap<String, i32>,
    skin_handles: Vec<Option<u32>>,
    skin_objects: Vec<Option<SceneSkin>>,
    failed_skins: i32,
    pictures: HashMap<String, i32>,
    shaders: HashMap<String, i32>,
    picture_objects: HashMap<String, SceneShader>,
    shaders_by_handle: HashMap<i32, SceneShader>,
    picture_handles: HashMap<String, i32>,
    lower_names: HashMap<String, String>,
    shader_requests: Vec<ShaderRequest>,
    operations: i32,
    entity_source: String,
    entity_offset: Option<usize>,
    entity_parser: CommonParseState,
    world_geometry: Option<Q3WorldGeometry>,
}

impl std::fmt::Debug for Q3RendererResources {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Q3RendererResources")
            .field("client_handles", &self.client_handles)
            .field("world_loaded", &self.world_loaded)
            .field("model_names", &self.model_names)
            .field("models", &self.models)
            .field("model_objects", &self.model_objects)
            .field("failed_models", &self.failed_models)
            .field("skins", &self.skins)
            .field("skin_handles", &self.skin_handles)
            .field("skin_objects", &self.skin_objects)
            .field("failed_skins", &self.failed_skins)
            .field("pictures", &self.pictures)
            .field("shaders", &self.shaders)
            .field("picture_objects", &self.picture_objects)
            .field("shaders_by_handle", &self.shaders_by_handle)
            .field("picture_handles", &self.picture_handles)
            .field("lower_names", &self.lower_names)
            .field("shader_requests", &self.shader_requests)
            .field("operations", &self.operations)
            .field("entity_source", &self.entity_source)
            .field("entity_offset", &self.entity_offset)
            .field("world_geometry", &self.world_geometry)
            .finish()
    }
}

impl Q3RendererResources {
    pub fn new(client_handles: bool) -> Self {
        Self {
            client_handles,
            world_loaded: false,
            models: vec![0],
            model_objects: vec![SceneModel::Default],
            skin_handles: vec![None],
            skin_objects: vec![None],
            entity_offset: Some(0),
            ..Default::default()
        }
    }

    /// World geometry slot (`Q3ResourceWorld::map` when loaded).
    pub fn world_geometry(&self) -> Option<&Q3WorldGeometry> {
        self.world_geometry.as_ref()
    }

    /// Entity source/offset for `getEntityToken` (`worldLoaded` gate).
    pub fn entity_source(&self) -> &str {
        &self.entity_source
    }

    pub fn entity_offset(&self) -> Option<usize> {
        self.entity_offset
    }

    /// `entityParser.captureSaveState` for the save layer
    /// (`captureCheckpoint` `entityParser` row).
    pub fn capture_parser_state(&self) -> ParserSaveState {
        self.entity_parser.capture_save_state()
    }

    /// `entityParser.restoreSaveState` for the save layer
    /// (`restoreCheckpoint` `entityParser` row).
    pub fn restore_parser_state(&mut self, saved: ParserSaveState) {
        self.entity_parser.restore_save_state(saved);
    }

    /// Shader requests in registration order.
    pub fn shader_requests(&self) -> &[ShaderRequest] {
        &self.shader_requests
    }

    pub fn pending_operations(&self) -> i32 {
        self.operations
    }

    /// `registerModel` — null/empty → default, cached, capped failures.
    pub fn register_model<H: ResourceHost>(&mut self, host: &mut H, path: Option<&str>) -> i32 {
        let path = match path {
            Some(p) if !p.is_empty() => p,
            _ => return default_model_handle(),
        };
        if let Some(&handle) = self.model_names.get(path) {
            return handle;
        }
        self.operations += 1;
        let loaded = host.load_model(path);
        self.operations -= 1;
        match loaded {
            Some(_) => {
                let handle = next_handle(self.models.len());
                self.models.push(handle as u32);
                self.model_names.insert(path.to_string(), handle);
                handle
            }
            None => {
                if cache_failed_lookup(self.failed_models) {
                    self.model_names
                        .insert(path.to_string(), default_model_handle());
                }
                self.failed_models += 1;
                default_model_handle()
            }
        }
    }

    /// `registerSkin`.
    pub fn register_skin<H: ResourceHost>(&mut self, host: &mut H, path: &str) -> Option<i32> {
        if let Some(&handle) = self.skins.get(path) {
            return Some(handle);
        }
        self.operations += 1;
        let loaded = host.load_skin(path);
        self.operations -= 1;
        match loaded {
            Some(resource) => {
                let handle = next_handle(self.skin_handles.len());
                self.skin_handles.push(Some(resource));
                self.skins.insert(path.to_string(), handle);
                Some(handle)
            }
            None => {
                if cache_failed_lookup(self.failed_skins) {
                    self.skins.insert(path.to_string(), NULL_SKIN_HANDLE);
                }
                self.failed_skins += 1;
                Some(NULL_SKIN_HANDLE)
            }
        }
    }

    /// Shader registration — lowercase key, cached, handle ≥ 1.
    pub fn register_shader<H: ResourceHost>(
        &mut self,
        host: &mut H,
        path: &str,
        mip: bool,
    ) -> Option<i32> {
        let key = path.to_ascii_lowercase();
        if let Some(&handle) = self.pictures.get(&key) {
            return Some(handle);
        }
        self.operations += 1;
        let loaded = host.load_shader(path, mip);
        self.operations -= 1;
        loaded?;
        let handle = next_handle(self.pictures.len() + FIRST_SHADER_HANDLE as usize);
        self.pictures.insert(key.clone(), handle);
        self.shaders.insert(key, handle);
        self.shader_requests.push(ShaderRequest {
            path: path.to_string(),
            mip,
            handle,
        });
        Some(handle)
    }

    pub fn shader_no_mip<H: ResourceHost>(
        &mut self,
        host: &mut H,
        path: Option<&str>,
    ) -> Option<i32> {
        path.map(|p| self.register_shader(host, p, false))
            .unwrap_or(None)
    }

    /// Checkpoint requires the client owner and no pending work.
    pub fn checkpoint_guard(&self) -> Result<(), String> {
        if !self.client_handles || self.operations != 0 {
            return Err("Resource checkpoint requires an idle client handle owner".to_string());
        }
        Ok(())
    }

    /// Restore requires the client owner, no pending work, and empty
    /// registries (`restoreCheckpoint` gate in `resources.ts`).
    pub fn restore_guard(&self) -> Result<(), String> {
        if !self.client_handles
            || self.operations != 0
            || !self.model_names.is_empty()
            || !self.skins.is_empty()
            || !self.pictures.is_empty()
            || !self.picture_objects.is_empty()
            || self.world_loaded
        {
            return Err("Resource restore requires an empty client handle owner".to_string());
        }
        Ok(())
    }

    /// `captureCheckpoint` in `resources.ts` as the decoded plan:
    /// model/skin rows in handle order (TS Map registration order),
    /// shader rows in request order, one row per binding. The entity
    /// parser save state stays with the save layer (the plan carries
    /// entity source/offset only); serialization does too.
    pub fn capture_checkpoint(&self) -> Result<Q3ResourceCheckpoint, String> {
        self.checkpoint_guard()?;
        let mut models = Vec::with_capacity(self.model_names.len());
        for (path, handle) in &self.model_names {
            let model = self
                .model_objects
                .get(*handle as usize)
                .ok_or_else(|| "Cgame model belongs to another resource owner".to_string())?;
            models.push((path.clone(), *handle, model_resource_id(model)));
        }
        models.sort_by_key(|row| row.1);
        let mut skins = Vec::with_capacity(self.skins.len());
        for (path, handle) in &self.skins {
            let skin = self
                .skin_objects
                .get(*handle as usize)
                .ok_or_else(|| "Cgame skin belongs to another resource owner".to_string())?;
            skins.push((
                path.clone(),
                *handle,
                skin.as_ref().map(|s| s.surfaces.clone()),
            ));
        }
        skins.sort_by_key(|row| row.1);
        let shaders = self
            .shader_requests
            .iter()
            .map(|row| {
                (
                    row.path.clone(),
                    row.mip,
                    row.handle,
                    self.shaders_by_handle
                        .get(&row.handle)
                        .map(|shader| shader.name.clone()),
                )
            })
            .collect::<Vec<_>>();
        let mut bindings = Vec::with_capacity(self.picture_objects.len());
        for name in self.picture_objects.keys() {
            let picture = self.picture_objects.get(name).cloned().ok_or_else(|| {
                format!("Cgame shader is not registered in this resource owner: {name}")
            })?;
            bindings.push((name.clone(), self.shader_handle(&Some(picture))?));
        }
        bindings.sort();
        Ok(Q3ResourceCheckpoint {
            models,
            skins,
            shaders,
            bindings,
            world_loaded: self.world_loaded,
            entity_source: self.entity_source.clone(),
            entity_offset: self.entity_offset,
        })
    }

    /// `restoreCheckpoint` in `resources.ts`: re-registration and
    /// binding verification against a decoded plan. Save-layer decode
    /// happens before this call; the entity parser save state stays
    /// with the save layer (source/offset only).
    pub fn restore_checkpoint<H: Q3ResourceHost>(
        &mut self,
        host: &mut H,
        saved: &Q3ResourceCheckpoint,
    ) -> Result<(), String> {
        self.restore_guard()?;
        for (path, handle, resource) in &saved.models {
            let model = self.register_model_typed(host, Some(path.as_str()));
            if self.model_handle(&model)? != *handle || model_resource_id(&model) != *resource {
                return Err("model binding changed".to_string());
            }
        }
        for (path, handle, surfaces) in &saved.skins {
            let skin = self.register_skin_typed(host, path);
            if self.skin_handle(&skin)? != *handle
                || skin.as_ref().map(|s| s.surfaces.clone()) != *surfaces
            {
                return Err("skin binding changed".to_string());
            }
        }
        for (path, mip, handle, name) in &saved.shaders {
            let shader = self.register_shader_typed(host, path, *mip);
            if self.shader_handle(&shader)? != *handle
                || shader.as_ref().map(|s| s.name.clone()) != *name
            {
                return Err("shader binding changed".to_string());
            }
        }
        if saved.bindings.len() != self.picture_objects.len()
            || saved.bindings.iter().any(|(name, handle)| {
                self.picture_objects.get(name) != self.shaders_by_handle.get(handle)
            })
        {
            return Err("shader aliases changed".to_string());
        }
        self.world_loaded = saved.world_loaded;
        self.entity_source = saved.entity_source.clone();
        self.entity_offset = saved.entity_offset;
        Ok(())
    }

    pub fn model_count(&self) -> usize {
        self.models.len()
    }

    pub fn failed_models(&self) -> i32 {
        self.failed_models
    }

    // -----------------------------------------------------------------
    // Typed host-loop dispatch (`Q3ResourceHost` seam)
    // -----------------------------------------------------------------

    /// `registerModel` typed leg: `null`/empty → default, cached, capped.
    pub fn register_model_typed<H: Q3ResourceHost>(
        &mut self,
        host: &mut H,
        path: Option<&str>,
    ) -> SceneModel {
        let Some(path) = path.filter(|p| !p.is_empty()) else {
            return SceneModel::Default;
        };
        if let Some(&handle) = self.model_names.get(path) {
            let idx = handle as usize;
            if idx < self.model_objects.len() {
                let prior = self.model_objects[idx].clone();
                if !prior.is_default() || handle == DEFAULT_MODEL_HANDLE {
                    // Cached default is indistinguishable from a
                    // fresh default by equality; keep TS identity
                    // semantics by returning the stored handle.
                    return prior;
                }
            }
            return SceneModel::Default;
        }
        self.operations += 1;
        let model = host.load_model(path);
        self.operations -= 1;
        if !model.is_default() {
            // New non-default model: push if not already owned.
            if !self.model_objects.iter().any(|m| m == &model) {
                let handle = next_handle(self.model_objects.len());
                self.model_objects.push(model.clone());
                self.models.push(handle as u32);
                self.model_names.insert(path.to_string(), handle);
            } else {
                // Already owned under another path: alias.
                let handle = self
                    .model_objects
                    .iter()
                    .position(|m| m == &model)
                    .unwrap_or(0) as i32;
                self.model_names.insert(path.to_string(), handle);
            }
        } else {
            // Default is never stored as a new handle except via
            // cached failure alias to handle 0 (TS `failedModels` path).
            if cache_failed_lookup(self.failed_models) {
                self.model_names
                    .insert(path.to_string(), DEFAULT_MODEL_HANDLE);
            }
            self.failed_models += 1;
        }
        model
    }

    /// `registerSkin` typed leg.
    pub fn register_skin_typed<H: Q3ResourceHost>(
        &mut self,
        host: &mut H,
        path: &str,
    ) -> Option<SceneSkin> {
        if let Some(&handle) = self.skins.get(path) {
            let idx = handle as usize;
            if idx < self.skin_objects.len() {
                return self.skin_objects[idx].clone();
            }
            return None;
        }
        self.operations += 1;
        let skin = host.load_skin(path);
        self.operations -= 1;
        match skin {
            Some(inner) => {
                if !self.skin_objects.iter().any(|s| s.as_ref() == Some(&inner)) {
                    let handle = next_handle(self.skin_objects.len());
                    self.skin_objects.push(Some(inner.clone()));
                    self.skin_handles.push(Some(handle as u32));
                    self.skins.insert(path.to_string(), handle);
                } else {
                    let handle = self
                        .skin_objects
                        .iter()
                        .position(|s| s.as_ref() == Some(&inner))
                        .unwrap_or(0) as i32;
                    self.skins.insert(path.to_string(), handle);
                }
                Some(inner)
            }
            None => {
                if cache_failed_lookup(self.failed_skins) {
                    self.skins.insert(path.to_string(), NULL_SKIN_HANDLE);
                }
                self.failed_skins += 1;
                None
            }
        }
    }

    /// `shader(path, mip)` typed leg: lowercase key, cached.
    pub fn register_shader_typed<H: Q3ResourceHost>(
        &mut self,
        host: &mut H,
        path: &str,
        mip: bool,
    ) -> Option<SceneShader> {
        let key = path.to_ascii_lowercase();
        if let Some(shader) = self.picture_objects.get(&key) {
            return Some(shader.clone());
        }
        self.operations += 1;
        let picture = host.load_shader(path, mip);
        self.operations -= 1;
        let pic = picture?;
        self.picture_objects.insert(key.clone(), pic.clone());
        self.picture_objects
            .insert(pic.name.to_ascii_lowercase(), pic.clone());
        let existing = self.picture_handles.get(&pic.name);
        let handle = match existing {
            Some(&h) => h,
            None => (self.shaders_by_handle.len() as i32) + FIRST_SHADER_HANDLE,
        };
        self.shaders_by_handle.insert(handle, pic.clone());
        self.picture_handles.insert(pic.name.clone(), handle);
        // Legacy mirrors for `ResourceHost` handle maps.
        self.pictures.insert(key.clone(), handle);
        self.shaders.insert(key, handle);
        // Name alias by shader name (TS second `pictures.set`).
        self.pictures.insert(pic.name.to_ascii_lowercase(), handle);
        self.shader_requests.push(ShaderRequest {
            path: path.to_string(),
            mip,
            handle,
        });
        Some(pic)
    }

    /// `registerShader` / `registerShaderNoMip` typed legs.
    pub fn register_shader_named<H: Q3ResourceHost>(
        &mut self,
        host: &mut H,
        path: &str,
    ) -> Option<SceneShader> {
        self.register_shader_typed(host, path, true)
    }

    pub fn register_shader_no_mip_typed<H: Q3ResourceHost>(
        &mut self,
        host: &mut H,
        path: Option<&str>,
    ) -> Option<SceneShader> {
        path.and_then(|p| self.register_shader_typed(host, p, false))
    }

    /// `loadWorld` — host geometry into the owner.
    pub fn load_world_typed<H: Q3ResourceHost>(
        &mut self,
        host: &mut H,
        path: &str,
    ) -> Result<Q3WorldGeometry, String> {
        let geometry = host.load_world(path)?;
        self.entity_source = geometry.entities.clone();
        self.entity_offset = Some(0);
        self.world_geometry = Some(geometry.clone());
        self.world_loaded = true;
        Ok(geometry)
    }

    /// `remapShader` — delegates to the host.
    pub fn remap_shader_typed<H: Q3ResourceHost>(
        &mut self,
        host: &mut H,
        original: &str,
        replacement: &str,
        offset: &str,
    ) -> Result<(), String> {
        host.remap_shader(original, replacement, offset)
    }

    /// `clearScene` — delegates to the host scene.
    pub fn clear_scene_typed<H: Q3ResourceHost>(&mut self, host: &mut H) {
        host.clear_scene();
    }

    pub fn add_ref_entity_typed<H: Q3ResourceHost>(&mut self, host: &mut H, entity: RefEntity) {
        host.add_ref_entity(entity);
    }

    pub fn add_poly_typed<H: Q3ResourceHost>(&mut self, host: &mut H, poly: RefPoly) {
        host.add_poly(poly);
    }

    pub fn add_light_typed<H: Q3ResourceHost>(&mut self, host: &mut H, light: DynamicLight) {
        host.add_light(light);
    }

    pub fn render_scene_typed<H: Q3ResourceHost>(&mut self, host: &mut H, refdef: RenderRefDef) {
        host.render_scene(refdef);
    }

    /// `picture(shader)` — `null` via `None` → host zero picture.
    /// HUD draws look pictures up by shader name every frame; the
    /// lowercase key is computed once per name (TS `lowerNames`).
    pub fn picture_typed(
        &mut self,
        shader: &Option<SceneShader>,
        host: &impl Q3ResourceHost,
    ) -> Result<SceneShader, String> {
        let Some(shader) = shader else {
            return Ok(host.zero_picture());
        };
        let key = if let Some(key) = self.lower_names.get(&shader.name) {
            key.clone()
        } else {
            let key = shader.name.to_ascii_lowercase();
            self.lower_names.insert(shader.name.clone(), key.clone());
            key
        };
        self.picture_objects.get(&key).cloned().ok_or_else(|| {
            format!(
                "Cgame shader is not registered in this resource owner: {}",
                shader.name
            )
        })
    }

    /// `modelHandle` — belongs to this owner.
    pub fn model_handle(&self, model: &SceneModel) -> Result<i32, String> {
        self.model_objects
            .iter()
            .position(|m| m == model)
            .map(|i| i as i32)
            .ok_or_else(|| "Cgame model belongs to another resource owner".to_string())
    }

    pub fn model_for_handle(&self, handle: i32) -> Result<SceneModel, String> {
        if handle < 0 || (handle as usize) >= self.model_objects.len() {
            return Err(format!("Invalid cgame model handle {handle}"));
        }
        Ok(self.model_objects[handle as usize].clone())
    }

    pub fn shader_for_handle(&self, handle: i32) -> Result<Option<SceneShader>, String> {
        if handle == 0 {
            return Ok(None);
        }
        self.shaders_by_handle
            .get(&handle)
            .cloned()
            .map(Some)
            .ok_or_else(|| format!("Invalid cgame shader handle {handle}"))
    }

    pub fn shader_handle(&self, shader: &Option<SceneShader>) -> Result<i32, String> {
        let Some(shader) = shader else {
            return Ok(0);
        };
        let key = shader.name.to_ascii_lowercase();
        // Renderer path returns `material.order`; content keeps the
        // sequential handle for both owners (host remainder above).
        self.picture_handles
            .get(&shader.name)
            .copied()
            .or_else(|| self.picture_handles.get(&key).copied())
            .or_else(|| {
                self.picture_objects
                    .get(&key)
                    .and_then(|pic| self.picture_handles.get(&pic.name).copied())
            })
            .ok_or_else(|| "Cgame shader belongs to another resource owner".to_string())
    }

    pub fn shader_handle_for(&self, shader: &SceneShader) -> Result<i32, String> {
        self.shader_handle(&Some(shader.clone()))
    }

    pub fn skin_handle(&self, skin: &Option<SceneSkin>) -> Result<i32, String> {
        let Some(skin) = skin else {
            // `null` skin is handle `null` (index 0); a `None` from
            // `registerSkin` is the same slot as TS `null`.
            return Ok(0);
        };
        self.skin_objects
            .iter()
            .position(|s| s.as_ref() == Some(skin))
            .map(|i| i as i32)
            .ok_or_else(|| "Cgame skin belongs to another resource owner".to_string())
    }

    pub fn skin_for_handle(&self, handle: i32) -> Result<Option<SceneSkin>, String> {
        if handle < 0 || (handle as usize) >= self.skin_objects.len() {
            return Err(format!("Invalid cgame skin handle {handle}"));
        }
        Ok(self.skin_objects[handle as usize].clone())
    }

    /// `registeredModels`.
    pub fn registered_models(&self) -> Result<Vec<(String, i32, SceneModel)>, String> {
        let mut out = Vec::new();
        for (handle, model) in self.model_objects.iter().enumerate() {
            if handle == 0 {
                continue;
            }
            let Some((path, _)) = self.model_names.iter().find(|(_, h)| **h == handle as i32)
            else {
                return Err("Registered cgame model has no source name".to_string());
            };
            out.push((path.clone(), handle as i32, model.clone()));
        }
        Ok(out)
    }

    /// `registeredSkins`.
    pub fn registered_skins(&self) -> Result<Vec<(String, i32, SceneSkin)>, String> {
        let mut out = Vec::new();
        for (handle, skin) in self.skin_objects.iter().enumerate() {
            let Some(inner) = skin else {
                continue;
            };
            let Some((path, _)) = self.skins.iter().find(|(_, h)| **h == handle as i32) else {
                return Err("Registered cgame skin has no source name".to_string());
            };
            out.push((path.clone(), handle as i32, inner.clone()));
        }
        Ok(out)
    }

    /// `getEntityToken`.
    pub fn get_entity_token(&mut self) -> Option<String> {
        let mut cursor = CommonParseCursor::new(&self.entity_source);
        cursor.set_offset(self.entity_offset);
        let token = self.entity_parser.parse(&mut cursor, true);
        self.entity_offset = cursor.offset();
        if self.entity_offset.is_none() || token.is_empty() {
            self.entity_offset = Some(0);
            return None;
        }
        Some(token)
    }

    /// `pointCluster` (`R_PointInLeaf`).
    pub fn point_cluster(&self, point: Vec3) -> Result<i32, String> {
        if !self.world_loaded {
            return Err("R_PointInLeaf: bad model".to_string());
        }
        let Some(geometry) = self.world_geometry.as_ref() else {
            return Err("R_PointInLeaf: bad model".to_string());
        };
        let mut leaf = 0usize;
        if !geometry.nodes.is_empty() {
            let mut index = 0usize;
            loop {
                let node = geometry
                    .nodes
                    .get(index)
                    .ok_or_else(|| "R_PointInLeaf: invalid node".to_string())?;
                let plane = geometry
                    .planes
                    .get(node.plane as usize)
                    .ok_or_else(|| "R_PointInLeaf: invalid plane".to_string())?;
                let dot = point.x * plane.plane.normal.x
                    + point.y * plane.plane.normal.y
                    + point.z * plane.plane.normal.z;
                let side = if dot - plane.plane.distance > 0.0 {
                    0
                } else {
                    1
                };
                match node.children[side] {
                    BspChild::Leaf { index: child } => {
                        leaf = child as usize;
                        break;
                    }
                    BspChild::Node { index: child } => {
                        index = child as usize;
                    }
                }
            }
        }
        let leaf_record = geometry
            .leaves
            .get(leaf)
            .ok_or_else(|| "R_PointInLeaf: invalid leaf".to_string())?;
        Ok(leaf_record.cluster)
    }

    /// `pointCluster` with a caller-supplied point reader (TS shape).
    pub fn point_cluster_via<F: FnOnce() -> Vec3>(&self, read: F) -> Result<i32, String> {
        if !self.world_loaded {
            return Err("R_PointInLeaf: bad model".to_string());
        }
        self.point_cluster(read())
    }

    /// `clusterPVS` byte for `inPVS` (`SourceClusterPVS.byteAt`).
    /// Mirrors `CollisionTopology::cluster_byte` over the decoded
    /// collision map: a missing `visibility` row synthesizes the
    /// 255-filled buffer, and an invalid cluster (or missing row) reads
    /// from offset 0.
    pub fn cluster_byte(&self, cluster: i32, byte_index: usize) -> Result<u8, String> {
        let Some(geometry) = self.world_geometry.as_ref() else {
            return Err("R_PointInLeaf: bad model".to_string());
        };
        match &geometry.visibility {
            Some(visibility) => {
                let cluster_count = visibility.cluster_count;
                let base = if cluster < 0 || cluster >= cluster_count {
                    0
                } else {
                    (cluster as usize).saturating_mul(visibility.bytes_per_cluster as usize)
                };
                let len = visibility.bits.len() + 8;
                let index = base.saturating_add(byte_index);
                if index < visibility.bits.len() {
                    Ok(visibility.bits[index])
                } else if index < len {
                    Ok(0)
                } else {
                    Err(format!(
                        "PVS byte {index} outside stored visibility allocation of {len} bytes"
                    ))
                }
            }
            None => {
                let mut cluster_count = 0i32;
                for leaf in &geometry.leaves {
                    let candidate = leaf.cluster.saturating_add(1);
                    if candidate > cluster_count {
                        cluster_count = candidate;
                    }
                }
                let len = ((cluster_count as usize) + 31) & !31usize;
                let index = byte_index;
                if index < len {
                    // 255-filled synthesized allocation (`decodedCollisionMap`).
                    Ok(255)
                } else {
                    Err(format!(
                        "PVS byte {index} outside stored visibility allocation of {len} bytes"
                    ))
                }
            }
        }
    }

    /// `inPVS` (`visibility.byteAt(second >> 3) & (1 << (second & 7))`).
    pub fn in_pvs(&self, first: Vec3, second: Vec3) -> Result<bool, String> {
        if !self.world_loaded {
            return Err("R_PointInLeaf: bad model".to_string());
        }
        let first_cluster = self.point_cluster(first)?;
        let second_cluster = self.point_cluster(second)?;
        // A negative `second` cluster shifts to a byte offset below the
        // allocation; it faults via `cluster_byte` like `byteAt` does.
        let byte = self.cluster_byte(first_cluster, (second_cluster as usize) >> 3)?;
        Ok((byte & (1u8 << ((second_cluster as usize) & 7))) != 0)
    }
}
