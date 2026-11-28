// SPDX-License-Identifier: GPL-2.0-or-later
//! Shader material registrations (`render/scene/material-registrations.ts`).
//! Copyright (C) 1996-2005 Id Software, Inc. GPL-2.0-or-later.
//!
//! Registration admission/snapshot core: per-provider reservations,
//! owner-checked publishes, snapshot sorting by `finished.sort`, remap
//! record bookkeeping, and material-handle identity.
//!
//! The TS `bindWorld`/`bindMaterial`/`remap`/`prepareRemapRefresh`
//! flows await `prepareRemapMaterials` on the scene shader registry
//! (async, keyed by shader name). They execute here synchronously
//! against the [`RemapPreparer`] seam — implemented for
//! `SceneShaderRegistry` below, so a prepare runs the real
//! register/resolve/upload path (program registration against the
//! texture loader). The world-side `rawRemapBindings` /
//! `publishRawRemap` half executes through [`RawRemapWorld`]
//! (implemented for `WorldScene`). Because a synchronous preparer
//! holds no scene handle, the TS retry-until-current loops collapse
//! to a single attempt: a stale prepare reports `Stale` (or leaves a
//! bind without its remap) instead of re-preparing, matching the
//! collapse already used by [`SceneMaterialRegistrations::remap`].
//! Prepared materials are uploaded into this scene (admit + publish)
//! where TS calls `retained()` after the replacement-stage commit
//! published them; [`ShaderReplacementStage::commit_into`] executes
//! that stage-commit publish directly.

use crate::shader_registry::SceneShaderBinding;
use crate::submissions::{ProviderIdentity, RegisteredSceneMaterial, ShaderRegistration};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// `shaderName` in `render/scene/material-registrations.ts`.
pub fn shader_name(name: &str) -> String {
    crate::materials::material::normalize_shader_name(
        crate::materials::material::strip_shader_extension(name),
    )
}

/// `SceneMaterialRemap` in `render/scene/material-registrations.ts`
/// (`source` is the `SceneShaderRegistry` identity, staged as the
/// caller's source id).
pub struct SceneMaterialRemap {
    pub material: RegisteredSceneMaterial,
    pub time_offset: f64,
    pub source: u32,
}

/// `EffectiveRemap` in `render/scene/material-registrations.ts`.
pub struct EffectiveRemap {
    pub replacement: String,
    pub source: u32,
    pub time_offset: f64,
    pub materials: HashMap<u32, SceneMaterialRemap>,
}

/// `ShaderRemapResult` in `render/scene/material-registrations.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderRemapResult {
    Committed,
    Unchanged,
    Stale,
}

/// `MaterialHandle` in `render/scene/material-registrations.ts`: the
/// retained scene material. Re-publishing a registration replaces the
/// handle's current material in place (`MaterialHandle.replace`), so
/// every holder observes the replacement; the scene's material epoch
/// bumps on handle creation and on replace through
/// [`SceneMaterialRegistrations::publish`].
#[derive(Debug)]
pub struct MaterialHandle {
    pub registration: ShaderRegistration,
    current: RefCell<RegisteredSceneMaterial>,
}

impl MaterialHandle {
    pub fn new(
        registration: ShaderRegistration,
        material: RegisteredSceneMaterial,
    ) -> MaterialHandle {
        MaterialHandle {
            registration,
            current: RefCell::new(material),
        }
    }

    /// The handle's current material (`registered`/`finished`/
    /// `material` getters in TS, staged as the submission facet).
    pub fn current(&self) -> RegisteredSceneMaterial {
        self.current.borrow().clone()
    }

    /// `MaterialHandle.replace` in
    /// `render/scene/material-registrations.ts`.
    pub fn replace(&self, material: RegisteredSceneMaterial) {
        *self.current.borrow_mut() = material;
    }

    /// `finished.sort` of the current material (snapshot ordering).
    pub fn finished_sort(&self) -> f64 {
        self.current.borrow().finished_sort
    }
}

/// `BoundSceneMaterial` in `render/scene/material-registrations.ts`,
/// with the material's shader-name key attached: the staged
/// `RegisteredSceneMaterial` has no name facet, and remap selection
/// keys by `shaderName(material.material.name)`, so the name recorded
/// at reservation/bind time travels with the binding.
#[derive(Clone, Debug, PartialEq)]
pub struct BoundSceneMaterial {
    pub material: RegisteredSceneMaterial,
    pub source: u32,
    pub binding: SceneShaderBinding,
    pub name_key: String,
}

/// World-side raw-remap surface (`WorldScene.rawRemapBindings` /
/// `publishRawRemap` in `render/scene/world.ts`), executed by the
/// `bindWorld`/`remap` flows below.
pub trait RawRemapWorld {
    /// Identity key tracked in the scene's bound-world set.
    fn world_key(&self) -> u32;
    /// `rawRemapBindings(name)`: shader-less surfaces matching
    /// `name` by remap key, with their world bindings.
    fn raw_remap_bindings(&self, name: &str) -> Vec<(usize, SceneShaderBinding)>;
    /// `publishRawRemap(name, materials, source, timeOffset)`.
    fn publish_raw_remap(
        &mut self,
        name: &str,
        materials: Vec<RegisteredSceneMaterial>,
        source: u32,
        time_offset: f64,
    ) -> Result<(), String>;
}

impl RawRemapWorld for crate::scene_world::WorldScene {
    fn world_key(&self) -> u32 {
        self.world_id()
    }

    fn raw_remap_bindings(&self, name: &str) -> Vec<(usize, SceneShaderBinding)> {
        crate::scene_world::WorldScene::raw_remap_bindings(self, name)
    }

    fn publish_raw_remap(
        &mut self,
        name: &str,
        materials: Vec<RegisteredSceneMaterial>,
        source: u32,
        time_offset: f64,
    ) -> Result<(), String> {
        crate::scene_world::WorldScene::publish_raw_remap(
            self,
            name,
            materials,
            source,
            time_offset,
        )
    }
}

/// Prepared `prepareRemapMaterials` outcome (host seam).
pub struct PreparedRemap {
    pub materials: Vec<RegisteredSceneMaterial>,
    pub accepted: bool,
    pub is_current: bool,
    committed: bool,
    discarded: bool,
}

impl PreparedRemap {
    pub fn new(
        materials: Vec<RegisteredSceneMaterial>,
        accepted: bool,
        is_current: bool,
    ) -> PreparedRemap {
        PreparedRemap {
            materials,
            accepted,
            is_current,
            committed: false,
            discarded: false,
        }
    }

    /// `prepared.commit()` in `render/scene/shaders.ts`
    /// (`PreparedSceneRemap.commit`): commits the replacement stage
    /// and runs the deferred compile effects.
    pub fn commit(&mut self) {
        if self.discarded {
            panic!("Shader remap is discarded");
        }
        self.committed = true;
    }

    /// `prepared.discard()` in `render/scene/shaders.ts`: a no-op
    /// once finished (committed or already discarded).
    pub fn discard(&mut self) {
        if self.committed || self.discarded {
            return;
        }
        self.discarded = true;
    }
}

/// `SceneShaderRegistry.prepareRemapMaterials` seam: the host compiles
/// replacement materials for the given bindings. Liveness
/// (`prepared.current()`) is reported as `is_current`.
pub trait RemapPreparer {
    fn prepare_remap_materials(
        &mut self,
        replacement: &str,
        bindings: &[SceneShaderBinding],
    ) -> PreparedRemap;
}

pub struct SceneMaterialRegistrations {
    scene_id: u32,
    providers: HashMap<String, Rc<ProviderShaderRegistrations>>,
    worlds: HashMap<u64, u32>,
    next_world: u32,
    admitted: HashMap<u32, Option<Rc<MaterialHandle>>>,
    bindings: HashMap<u32, BoundSceneMaterial>,
    binding_order: Vec<u32>,
    registration_names: HashMap<u32, String>,
    remaps: HashMap<String, EffectiveRemap>,
    remap_requests: HashMap<String, u64>,
    scenes: HashSet<u32>,
    binding_revision: u64,
    remap_revision: u64,
    material_epoch: u64,
    next_request: u64,
    sorted_cache: RefCell<Option<(u64, usize, Vec<Rc<MaterialHandle>>)>>,
}

impl Default for SceneMaterialRegistrations {
    fn default() -> Self {
        Self::new()
    }
}

impl SceneMaterialRegistrations {
    pub fn new() -> SceneMaterialRegistrations {
        SceneMaterialRegistrations::with_id(0)
    }

    /// Scene identity staged as an id (TS `SceneMaterialRegistrations`
    /// object identity, read through `registration.provider.owner`
    /// and the remap-source owner check).
    pub fn with_id(scene_id: u32) -> SceneMaterialRegistrations {
        SceneMaterialRegistrations {
            scene_id,
            providers: HashMap::new(),
            worlds: HashMap::new(),
            next_world: 0,
            admitted: HashMap::new(),
            bindings: HashMap::new(),
            binding_order: Vec::new(),
            registration_names: HashMap::new(),
            remaps: HashMap::new(),
            remap_requests: HashMap::new(),
            scenes: HashSet::new(),
            binding_revision: 0,
            remap_revision: 0,
            material_epoch: 0,
            next_request: 0,
            sorted_cache: RefCell::new(None),
        }
    }

    pub fn scene_id(&self) -> u32 {
        self.scene_id
    }

    /// `Registration.name` (`shaderName(name)`) recorded for a
    /// registration at reservation/bind time, falling back to the
    /// owning provider's record.
    pub fn registration_name(&self, registration: &ShaderRegistration) -> Option<String> {
        if let Some(name) = self.registration_names.get(&registration.id) {
            return Some(name.clone());
        }
        self.providers
            .values()
            .find(|provider| provider.identity.owner == registration.provider.owner)
            .and_then(|provider| provider.registration_name(registration))
    }

    fn record_name(&mut self, registration: &ShaderRegistration) {
        if self.registration_names.contains_key(&registration.id) {
            return;
        }
        if let Some(provider) = self
            .providers
            .values()
            .find(|provider| provider.identity.owner == registration.provider.owner)
        {
            if let Some(name) = provider.registration_name(registration) {
                self.registration_names.insert(registration.id, name);
            }
        }
    }

    fn name_key_of(&self, material: &RegisteredSceneMaterial) -> String {
        self.registration_name(&material.registration)
            .unwrap_or_default()
    }

    /// Retained upload for a prepared material: TS `retained()` after
    /// the replacement-stage commit published the material into this
    /// scene. Admits + publishes staged materials from an owned
    /// provider that have not been published yet, then returns the
    /// retained handle's current material.
    fn retained_material(&mut self, material: &RegisteredSceneMaterial) -> RegisteredSceneMaterial {
        if !self.admitted.contains_key(&material.registration.id) {
            let owned = self
                .providers
                .values()
                .any(|provider| provider.identity.owner == material.registration.provider.owner);
            if !owned {
                return material.clone();
            }
            self.admit(&material.registration);
        }
        match self.publish(&material.registration, material) {
            Ok(handle) => handle.current(),
            Err(_) => material.clone(),
        }
    }

    /// `provider(content)` in `render/scene/material-registrations.ts`.
    pub fn provider(&mut self, content: &str) -> Rc<ProviderShaderRegistrations> {
        if let Some(existing) = self.providers.get(content) {
            return existing.clone();
        }
        let provider = Rc::new(ProviderShaderRegistrations {
            identity: Rc::new(ProviderIdentity {
                owner: self.providers.len() as u32 + 1,
            }),
            registrations: RefCell::new(HashMap::new()),
            names: RefCell::new(HashMap::new()),
            next_id: RefCell::new(1),
        });
        self.providers.insert(content.to_string(), provider.clone());
        provider
    }

    /// `admit` in `render/scene/material-registrations.ts`.
    pub fn admit(&mut self, registration: &ShaderRegistration) {
        self.admitted.entry(registration.id).or_insert(None);
        self.record_name(registration);
    }

    /// Owner-checked `admit` in
    /// `render/scene/material-registrations.ts`
    /// (`registration.provider.owner !== this`).
    pub fn admit_checked(&mut self, registration: &ShaderRegistration) -> Result<(), String> {
        let owned = self
            .providers
            .values()
            .any(|provider| provider.identity.owner == registration.provider.owner);
        if !owned {
            return Err("Shader registration belongs to another scene".to_string());
        }
        self.admit(registration);
        Ok(())
    }

    fn insert_binding(&mut self, bound: BoundSceneMaterial) {
        let id = bound.material.registration.id;
        if !self.bindings.contains_key(&id) {
            self.binding_order.push(id);
        }
        self.bindings.insert(id, bound);
        self.binding_revision += 1;
    }

    /// `bindMaterial` bookkeeping in
    /// `render/scene/material-registrations.ts` (binding record only;
    /// use [`Self::bind_named_material`] for the full remap-follow
    /// execution). The name key is resolved from the registration's
    /// recorded name.
    pub fn bind_material(
        &mut self,
        material: &RegisteredSceneMaterial,
        binding: SceneShaderBinding,
    ) -> bool {
        let id = material.registration.id;
        if let Some(previous) = self.bindings.get(&id) {
            if &previous.material == material {
                return false;
            }
        }
        let name_key = self.name_key_of(material);
        self.insert_binding(BoundSceneMaterial {
            material: material.clone(),
            source: 0,
            binding,
            name_key,
        });
        true
    }

    /// `bindMaterial(source, material, binding)` in
    /// `render/scene/material-registrations.ts`, full execution:
    /// record the binding, then when an effective remap selects the
    /// material's shader name, prepare the replacement for this
    /// binding through the remap source's preparer and attach it.
    /// `name` is `material.material.name`. Returns true when a new
    /// binding was recorded.
    pub fn bind_named_material(
        &mut self,
        source: u32,
        name: &str,
        material: &RegisteredSceneMaterial,
        binding: SceneShaderBinding,
        preparer: &mut dyn RemapPreparer,
    ) -> Result<bool, String> {
        let id = material.registration.id;
        if let Some(previous) = self.bindings.get(&id) {
            if &previous.material == material
                && previous.binding == binding
                && previous.source == source
            {
                return Ok(false);
            }
        }
        let key = shader_name(name);
        self.registration_names.insert(id, key.clone());
        self.insert_binding(BoundSceneMaterial {
            material: material.clone(),
            source,
            binding,
            name_key: key.clone(),
        });
        let Some(selected) = self.remaps.get(&key) else {
            return Ok(true);
        };
        if selected.materials.contains_key(&id) {
            return Ok(true);
        }
        let (replacement, remap_source, time_offset) = (
            selected.replacement.clone(),
            selected.source,
            selected.time_offset,
        );
        let mut prepared = preparer.prepare_remap_materials(&replacement, &[binding]);
        let still_selected = self
            .remaps
            .get(&key)
            .is_some_and(|remap| remap.replacement == replacement && remap.source == remap_source);
        if !still_selected || !prepared.is_current {
            prepared.discard();
            return Ok(true);
        }
        if !prepared.accepted {
            prepared.discard();
            return Ok(true);
        }
        let Some(replacement_material) = prepared.materials.first().cloned() else {
            prepared.discard();
            return Err("Shader remap lost its registered binding".to_string());
        };
        prepared.commit();
        let retained = self.retained_material(&replacement_material);
        if let Some(selected) = self.remaps.get_mut(&key) {
            selected.materials.insert(
                id,
                SceneMaterialRemap {
                    material: retained,
                    time_offset,
                    source: remap_source,
                },
            );
        }
        Ok(true)
    }

    /// `publish` in `render/scene/material-registrations.ts`:
    /// re-publishing replaces the compiled material in the retained
    /// handle (`MaterialHandle.replace`) and bumps the material
    /// epoch; first publish creates the handle.
    pub fn publish(
        &mut self,
        registration: &ShaderRegistration,
        compiled: &RegisteredSceneMaterial,
    ) -> Result<Rc<MaterialHandle>, String> {
        if !self.admitted.contains_key(&registration.id) {
            return Err("Shader was not admitted to this scene".to_string());
        }
        self.material_epoch += 1;
        if let Some(Some(handle)) = self.admitted.get(&registration.id) {
            let handle = handle.clone();
            handle.replace(compiled.clone());
            return Ok(handle);
        }
        let handle = Rc::new(MaterialHandle::new(registration.clone(), compiled.clone()));
        self.admitted.insert(registration.id, Some(handle.clone()));
        Ok(handle)
    }

    /// `world(map)` in `render/scene/material-registrations.ts`: worlds
    /// are keyed by identity, so each world id gets a stable ordinal.
    pub fn world_ordinal(&mut self, world_id: u64) -> u32 {
        if let Some(ordinal) = self.worlds.get(&world_id) {
            return *ordinal;
        }
        let ordinal = self.next_world;
        self.next_world += 1;
        self.worlds.insert(world_id, ordinal);
        ordinal
    }

    /// True when `ordinal` was issued by [`Self::world_ordinal`]
    /// (TS `binding.world.owner === this` for provider keys).
    pub fn has_world_ordinal(&self, ordinal: u32) -> bool {
        self.worlds.values().any(|value| *value == ordinal)
    }

    /// `retained` in `render/scene/material-registrations.ts`.
    pub fn retained(
        &self,
        registration: &ShaderRegistration,
    ) -> Result<Rc<MaterialHandle>, String> {
        match self.admitted.get(&registration.id) {
            Some(Some(material)) => Ok(material.clone()),
            _ => Err("Shader registration is not published".to_string()),
        }
    }

    /// `requireMaterial` in `render/scene/material-registrations.ts`:
    /// the material's provider must belong to this scene.
    pub fn require_material(&self, material: &RegisteredSceneMaterial) -> Result<(), String> {
        let owner = material.registration.provider.owner;
        let owned = self
            .providers
            .values()
            .any(|provider| provider.identity.owner == owner);
        if !owned || !self.admitted.contains_key(&material.registration.id) {
            return Err("Material is not registered in this scene".to_string());
        }
        Ok(())
    }

    /// `cancel` in `render/scene/material-registrations.ts`: only an
    /// unpublished admission can be cancelled.
    pub fn cancel(&mut self, registration: &ShaderRegistration) -> Result<(), String> {
        match self.admitted.get(&registration.id) {
            Some(None) => {
                self.admitted.remove(&registration.id);
                self.material_epoch += 1;
                Ok(())
            }
            _ => Err("Only an unpublished shader admission can be cancelled".to_string()),
        }
    }

    /// `snapshot(false)` in `render/scene/material-registrations.ts`
    /// (admitted order, staged by registration id).
    pub fn snapshot_unsorted(&self) -> Vec<Rc<MaterialHandle>> {
        let mut materials: Vec<Rc<MaterialHandle>> = self
            .admitted
            .values()
            .filter_map(|slot| slot.clone())
            .collect();
        materials.sort_by_key(|a| a.registration.id);
        materials
    }

    /// `materialEpoch` in `render/scene/material-registrations.ts`.
    pub fn material_epoch(&self) -> u64 {
        self.material_epoch
    }

    /// `currentRemap` in `render/scene/material-registrations.ts`:
    /// `remaps.get(registration.name)?.materials.get(registration)`,
    /// with the name resolved from the registration's recorded
    /// `shaderName` (see [`Self::registration_name`]).
    pub fn current_remap(&self, material: &RegisteredSceneMaterial) -> Option<&SceneMaterialRemap> {
        if self.remaps.is_empty() {
            return None;
        }
        let name = self.registration_name(&material.registration)?;
        self.current_remap_by(&material.registration, &name)
    }

    /// `currentRemap` with the caller-supplied shader name
    /// (`material.material.name` / `Registration.name` facet).
    pub fn current_remap_by(
        &self,
        registration: &ShaderRegistration,
        name: &str,
    ) -> Option<&SceneMaterialRemap> {
        if self.remaps.is_empty() {
            return None;
        }
        self.remaps
            .get(&shader_name(name))?
            .materials
            .get(&registration.id)
    }

    /// `currentRemap` for a retained handle (the TS free
    /// `currentRemap(material)` routes through
    /// `material.registration.provider.owner`).
    pub fn current_remap_of_handle(&self, handle: &MaterialHandle) -> Option<&SceneMaterialRemap> {
        self.current_remap(&handle.current())
    }

    /// `bindingRevision` in `render/scene/material-registrations.ts`.
    pub fn binding_revision(&self) -> u64 {
        self.binding_revision
    }

    /// `remapDefinition` in `render/scene/material-registrations.ts`.
    pub fn remap_definition(&self, name: &str) -> Option<&EffectiveRemap> {
        self.remaps.get(&shader_name(name))
    }

    /// `bindWorld` revision half in `render/scene/material-registrations.ts`:
    /// tracks the bound world and bumps `bindingRevision` (use
    /// [`Self::bind_world_live`] for the raw-remap execution).
    pub fn bind_world(&mut self, world: u32) {
        self.scenes.insert(world);
        self.binding_revision += 1;
    }

    /// `bindWorld(world)` in `render/scene/material-registrations.ts`,
    /// full execution: bind the world, then for every effective
    /// remap prepare replacements for the world's raw (shader-less)
    /// bindings through the remap source's preparer and publish them
    /// back to the world.
    pub fn bind_world_live(
        &mut self,
        world: &mut dyn RawRemapWorld,
        preparer: &mut dyn RemapPreparer,
    ) -> Result<(), String> {
        let world_key = world.world_key();
        self.scenes.insert(world_key);
        self.binding_revision += 1;
        let names: Vec<String> = self.remaps.keys().cloned().collect();
        for name in &names {
            let Some(selected) = self.remaps.get(name) else {
                continue;
            };
            let (replacement, source, time_offset) = (
                selected.replacement.clone(),
                selected.source,
                selected.time_offset,
            );
            let raw = world.raw_remap_bindings(name);
            if raw.is_empty() {
                continue;
            }
            let bindings: Vec<SceneShaderBinding> =
                raw.iter().map(|(_, binding)| *binding).collect();
            let mut prepared = preparer.prepare_remap_materials(&replacement, &bindings);
            if !self.scenes.contains(&world_key) {
                prepared.discard();
                return Ok(());
            }
            let still_selected = self
                .remaps
                .get(name)
                .is_some_and(|remap| remap.replacement == replacement && remap.source == source);
            if !still_selected || !prepared.is_current {
                prepared.discard();
                continue;
            }
            if !prepared.accepted {
                prepared.discard();
                continue;
            }
            prepared.commit();
            let materials: Vec<RegisteredSceneMaterial> = prepared
                .materials
                .iter()
                .map(|material| self.retained_material(material))
                .collect();
            world.publish_raw_remap(name, materials, source, time_offset)?;
        }
        Ok(())
    }

    /// `releaseWorld` in `render/scene/material-registrations.ts`.
    pub fn release_world(&mut self, world: u32) -> bool {
        let removed = self.scenes.remove(&world);
        if removed {
            self.binding_revision += 1;
        }
        removed
    }

    /// `remap` in `render/scene/material-registrations.ts`, synchronous
    /// form against the [`RemapPreparer`] seam. The TS async retry loop
    /// collapses here: nothing can mutate bindings mid-prepare because
    /// the preparer has no scene handle.
    pub fn remap(
        &mut self,
        original: &str,
        replacement: &str,
        time_offset: f64,
        source: u32,
        preparer: &mut dyn RemapPreparer,
        current: &dyn Fn() -> bool,
    ) -> Result<ShaderRemapResult, String> {
        if !current() {
            return Ok(ShaderRemapResult::Stale);
        }
        let key = shader_name(original);
        let token = self.next_request;
        self.next_request += 1;
        self.remap_requests.insert(key.clone(), token);
        let token_still_current = |registrations: &SceneMaterialRegistrations| {
            registrations.remap_requests.get(&key) == Some(&token)
        };
        if !token_still_current(self) || !current() {
            return Ok(ShaderRemapResult::Stale);
        }
        if key == shader_name(replacement) {
            self.remaps.remove(&key);
            self.remap_revision += 1;
            return Ok(ShaderRemapResult::Committed);
        }
        let revision = self.binding_revision;
        // Originals are the bound materials whose shader name selects
        // this remap key, in bind order (TS `bindings.values()`
        // filtered by `shaderName(material.material.name) === key`).
        let originals: Vec<BoundSceneMaterial> = self
            .binding_order
            .iter()
            .filter_map(|id| self.bindings.get(id))
            .filter(|bound| bound.name_key == key)
            .cloned()
            .collect();
        let bindings = if originals.is_empty() {
            vec![SceneShaderBinding::Unlit {
                lightmap_index: -1,
                mipmap: true,
            }]
        } else {
            originals.iter().map(|bound| bound.binding).collect()
        };
        let mut prepared = preparer.prepare_remap_materials(replacement, &bindings);
        if !token_still_current(self) || !current() || !prepared.is_current {
            prepared.discard();
            return Ok(ShaderRemapResult::Stale);
        }
        if !prepared.accepted {
            prepared.discard();
            return Ok(ShaderRemapResult::Unchanged);
        }
        if revision != self.binding_revision {
            prepared.discard();
            return Ok(ShaderRemapResult::Stale);
        }
        let mut materials: HashMap<u32, SceneMaterialRemap> = HashMap::new();
        for (index, original) in originals.iter().enumerate() {
            let Some(material) = prepared.materials.get(index) else {
                prepared.discard();
                return Err("Shader remap lost a prepared binding".to_string());
            };
            materials.insert(
                original.material.registration.id,
                SceneMaterialRemap {
                    material: material.clone(),
                    time_offset,
                    source,
                },
            );
        }
        prepared.commit();
        for remap in materials.values_mut() {
            remap.material = self.retained_material(&remap.material.clone());
        }
        self.remaps.insert(
            key,
            EffectiveRemap {
                replacement: replacement.to_string(),
                source,
                time_offset,
                materials,
            },
        );
        self.remap_revision += 1;
        Ok(ShaderRemapResult::Committed)
    }

    /// `remap(request)` in `render/scene/material-registrations.ts`,
    /// full execution including bound worlds: prepare replacements
    /// for the name-selected bound originals plus each world's raw
    /// bindings, commit the effective remap, and publish each
    /// world's slice back through `publishRawRemap`. `source_owner`
    /// is the scene id owning the source registry
    /// (`request.source.registrations.owner`).
    pub fn remap_live(
        &mut self,
        original: &str,
        replacement: &str,
        time_offset: f64,
        source: u32,
        source_owner: u32,
        preparer: &mut dyn RemapPreparer,
        current: &dyn Fn() -> bool,
        worlds: &mut [&mut dyn RawRemapWorld],
    ) -> Result<ShaderRemapResult, String> {
        if source_owner != self.scene_id {
            return Err("Shader remap source belongs to another scene".to_string());
        }
        if !current() {
            return Ok(ShaderRemapResult::Stale);
        }
        let key = shader_name(original);
        let token = self.next_request;
        self.next_request += 1;
        self.remap_requests.insert(key.clone(), token);
        let current_request = |registrations: &SceneMaterialRegistrations| {
            registrations.remap_requests.get(&key) == Some(&token) && current()
        };
        if !current_request(self) {
            return Ok(ShaderRemapResult::Stale);
        }
        if key == shader_name(replacement) {
            self.remaps.remove(&key);
            self.remap_revision += 1;
            for world in worlds.iter_mut() {
                world.publish_raw_remap(&key, Vec::new(), source, 0.0)?;
            }
            return Ok(ShaderRemapResult::Committed);
        }
        let revision = self.binding_revision;
        let originals: Vec<BoundSceneMaterial> = self
            .binding_order
            .iter()
            .filter_map(|id| self.bindings.get(id))
            .filter(|bound| bound.name_key == key)
            .cloned()
            .collect();
        let world_bindings: Vec<Vec<(usize, SceneShaderBinding)>> = worlds
            .iter()
            .map(|world| world.raw_remap_bindings(&key))
            .collect();
        let mut bindings: Vec<SceneShaderBinding> =
            originals.iter().map(|bound| bound.binding).collect();
        for raw in &world_bindings {
            bindings.extend(raw.iter().map(|(_, binding)| *binding));
        }
        let prepare_bindings = if bindings.is_empty() {
            vec![SceneShaderBinding::Unlit {
                lightmap_index: -1,
                mipmap: true,
            }]
        } else {
            bindings
        };
        let mut prepared = preparer.prepare_remap_materials(replacement, &prepare_bindings);
        if !current_request(self) || !prepared.is_current {
            prepared.discard();
            return Ok(ShaderRemapResult::Stale);
        }
        if !prepared.accepted {
            prepared.discard();
            return Ok(ShaderRemapResult::Unchanged);
        }
        if revision != self.binding_revision {
            prepared.discard();
            return Ok(ShaderRemapResult::Stale);
        }
        let mut materials: HashMap<u32, SceneMaterialRemap> = HashMap::new();
        for (index, original) in originals.iter().enumerate() {
            let Some(material) = prepared.materials.get(index) else {
                prepared.discard();
                return Err("Shader remap lost a prepared binding".to_string());
            };
            materials.insert(
                original.material.registration.id,
                SceneMaterialRemap {
                    material: material.clone(),
                    time_offset,
                    source,
                },
            );
        }
        prepared.commit();
        for remap in materials.values_mut() {
            remap.material = self.retained_material(&remap.material.clone());
        }
        self.remaps.insert(
            key.clone(),
            EffectiveRemap {
                replacement: replacement.to_string(),
                source,
                time_offset,
                materials,
            },
        );
        self.remap_revision += 1;
        let mut offset = originals.len();
        for (world, raw) in worlds.iter_mut().zip(world_bindings.iter()) {
            let slice: Vec<RegisteredSceneMaterial> = prepared
                .materials
                .get(offset..offset + raw.len())
                .unwrap_or(&[])
                .iter()
                .map(|material| self.retained_material(material))
                .collect();
            world.publish_raw_remap(&key, slice, source, time_offset)?;
            offset += raw.len();
        }
        Ok(ShaderRemapResult::Committed)
    }

    /// `prepareRemapRefresh(sources)` in
    /// `render/scene/material-registrations.ts`: rebuild every
    /// effective remap from replacement registries' bindings.
    /// `sources` pairs each old source id with the replacement
    /// registry's material bindings (`materialBindings()`);
    /// `prepare` dispatches `prepareRemapMaterials` by old source
    /// id. The returned refresh validates that revisions did not
    /// move during preparation and commits the rebound state.
    pub fn prepare_remap_refresh(
        &self,
        sources: Vec<(u32, Vec<BoundSceneMaterial>)>,
        prepare: &mut dyn FnMut(u32, &str, &[SceneShaderBinding]) -> PreparedRemap,
    ) -> Result<PreparedRemapRefresh, String> {
        let all_bindings: Vec<BoundSceneMaterial> = sources
            .iter()
            .flat_map(|(_, bindings)| bindings.iter().cloned())
            .collect();
        let names: Vec<String> = self.remaps.keys().cloned().collect();
        let mut replacements: Vec<(String, EffectiveRemap)> = Vec::new();
        for name in &names {
            let Some(selected) = self.remaps.get(name) else {
                continue;
            };
            if !sources.iter().any(|(source, _)| *source == selected.source) {
                return Err("Remap image source was not prepared".to_string());
            }
            let originals: Vec<BoundSceneMaterial> = all_bindings
                .iter()
                .filter(|bound| bound.name_key == *name)
                .cloned()
                .collect();
            let bindings: Vec<SceneShaderBinding> =
                originals.iter().map(|bound| bound.binding).collect();
            let mut prepared = prepare(selected.source, &selected.replacement, &bindings);
            if !prepared.accepted {
                prepared.discard();
                return Err("Current remap could not be rebuilt from its source images".to_string());
            }
            let mut materials: HashMap<u32, SceneMaterialRemap> = HashMap::new();
            for (index, original) in originals.iter().enumerate() {
                let Some(material) = prepared.materials.get(index) else {
                    prepared.discard();
                    return Err("Refreshed remap lost a binding".to_string());
                };
                materials.insert(
                    original.material.registration.id,
                    SceneMaterialRemap {
                        material: material.clone(),
                        source: selected.source,
                        time_offset: selected.time_offset,
                    },
                );
            }
            prepared.commit();
            replacements.push((
                name.clone(),
                EffectiveRemap {
                    replacement: selected.replacement.clone(),
                    source: selected.source,
                    time_offset: selected.time_offset,
                    materials,
                },
            ));
        }
        Ok(PreparedRemapRefresh {
            remap_revision: self.remap_revision,
            binding_revision: self.binding_revision,
            replacements,
            new_bindings: sources,
        })
    }

    /// `snapshot` in `render/scene/material-registrations.ts`:
    /// materials sorted by `finished.sort`, cached against the
    /// material epoch and admitted size.
    pub fn snapshot(&self) -> Vec<Rc<MaterialHandle>> {
        if let Some((epoch, size, materials)) = self.sorted_cache.borrow().as_ref() {
            if *epoch == self.material_epoch && *size == self.admitted.len() {
                return materials.clone();
            }
        }
        let mut materials: Vec<Rc<MaterialHandle>> = self
            .admitted
            .values()
            .filter_map(|slot| slot.clone())
            .collect();
        materials.sort_by(|a, b| {
            a.finished_sort()
                .partial_cmp(&b.finished_sort())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        *self.sorted_cache.borrow_mut() =
            Some((self.material_epoch, self.admitted.len(), materials.clone()));
        materials
    }

    pub fn material_revision(&self) -> u64 {
        self.remap_revision
    }

    pub fn bindings(&self) -> Vec<(Rc<RegisteredSceneMaterial>, SceneShaderBinding)> {
        self.binding_order
            .iter()
            .filter_map(|id| self.bindings.get(id))
            .map(|bound| (Rc::new(bound.material.clone()), bound.binding))
            .collect()
    }

    /// Bound materials with source and name key (`materialBindings()`
    /// rows plus the staged name facet), in bind order.
    pub fn bound_materials(&self) -> Vec<BoundSceneMaterial> {
        self.binding_order
            .iter()
            .filter_map(|id| self.bindings.get(id).cloned())
            .collect()
    }
}

/// Prepared `prepareRemapRefresh` outcome in
/// `render/scene/material-registrations.ts` (the TS `{validate,
/// commit}` pair).
pub struct PreparedRemapRefresh {
    remap_revision: u64,
    binding_revision: u64,
    replacements: Vec<(String, EffectiveRemap)>,
    new_bindings: Vec<(u32, Vec<BoundSceneMaterial>)>,
}

impl PreparedRemapRefresh {
    /// `validate()` returned by `prepareRemapRefresh`.
    pub fn validate(&self, registrations: &SceneMaterialRegistrations) -> Result<(), String> {
        if self.remap_revision != registrations.remap_revision
            || self.binding_revision != registrations.binding_revision
        {
            return Err("Shader remap bindings changed during image preparation".to_string());
        }
        Ok(())
    }

    /// `commit()` returned by `prepareRemapRefresh`: rebind from the
    /// replacement registries (retained in this scene), then install
    /// the rebuilt remaps.
    pub fn commit(self, registrations: &mut SceneMaterialRegistrations) -> Result<(), String> {
        self.validate(registrations)?;
        registrations.bindings.clear();
        registrations.binding_order.clear();
        for (source, bindings) in &self.new_bindings {
            for bound in bindings {
                let material = registrations.retained_material(&bound.material);
                registrations.insert_binding(BoundSceneMaterial {
                    material,
                    source: *source,
                    binding: bound.binding,
                    name_key: bound.name_key.clone(),
                });
            }
        }
        // `insert_binding` bumps per binding; TS bumps once for the
        // whole rebind. Recompute from the pre-commit revision.
        registrations.binding_revision = self.binding_revision + 1;
        registrations.remaps.clear();
        for (name, mut selected) in self.replacements {
            for remap in selected.materials.values_mut() {
                remap.material = registrations.retained_material(&remap.material.clone());
            }
            registrations.remaps.insert(name, selected);
        }
        registrations.remap_revision += 1;
        Ok(())
    }
}

/// `ProviderShaderRegistrations` in `render/scene/material-registrations.ts`.
pub struct ProviderShaderRegistrations {
    pub identity: Rc<ProviderIdentity>,
    pub registrations: RefCell<HashMap<String, ShaderRegistration>>,
    names: RefCell<HashMap<u32, String>>,
    next_id: RefCell<u32>,
}

impl ProviderShaderRegistrations {
    /// `key` in `render/scene/material-registrations.ts`.
    pub fn key(&self, key: &crate::shader_registry::ShaderLogicalKey) -> String {
        match key {
            crate::shader_registry::ShaderLogicalKey::Unlit {
                name,
                lightmap_index,
            } => {
                format!("{name}\0unlit\0{lightmap_index}")
            }
            crate::shader_registry::ShaderLogicalKey::Source { name, request } => {
                format!("{name}\0source\0{request}")
            }
            crate::shader_registry::ShaderLogicalKey::World {
                name,
                world_ordinal,
                lightmap_index,
                base_texture_name,
            } => {
                format!(
                    "{name}\0world\0{world_ordinal}\0{lightmap_index}\0{}",
                    base_texture_name.as_deref().unwrap_or("")
                )
            }
        }
    }

    pub fn find(
        &self,
        key: &crate::shader_registry::ShaderLogicalKey,
    ) -> Option<ShaderRegistration> {
        self.registrations.borrow().get(&self.key(key)).cloned()
    }

    pub fn registrations(&self) -> Vec<(String, ShaderRegistration)> {
        self.registrations
            .borrow()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// Fresh registration without caching (`new Registration(provider,
    /// name)` in `render/scene/material-registrations.ts`, whose
    /// constructor applies `shaderName`). Used by replacement stages.
    /// The applied name is recorded for remap-key lookups.
    pub fn allocate(&self, name: &str) -> ShaderRegistration {
        let mut next = self.next_id.borrow_mut();
        let registration = ShaderRegistration {
            id: *next,
            provider: self.identity.clone(),
        };
        *next += 1;
        self.names
            .borrow_mut()
            .insert(registration.id, shader_name(name));
        registration
    }

    /// `Registration.name` recorded by [`Self::allocate`].
    pub fn registration_name(&self, registration: &ShaderRegistration) -> Option<String> {
        self.names.borrow().get(&registration.id).cloned()
    }

    /// `key` in `render/scene/material-registrations.ts` with the
    /// world-owner check (`binding.world.owner !== this.owner`).
    pub fn key_checked(
        &self,
        key: &crate::shader_registry::ShaderLogicalKey,
        scene: &SceneMaterialRegistrations,
    ) -> Result<String, String> {
        if let crate::shader_registry::ShaderLogicalKey::World { world_ordinal, .. } = key {
            if !scene.has_world_ordinal(*world_ordinal) {
                return Err("Shader world belongs to another scene".to_string());
            }
        }
        Ok(self.key(key))
    }

    fn owns(&self, registration: &ShaderRegistration) -> bool {
        registration.provider.owner == self.identity.owner
    }

    /// `reserve` in `render/scene/material-registrations.ts` (provider
    /// cache half; use [`Self::reserve_into`] for the full execution
    /// including the owner-scene admission).
    pub fn reserve(&self, key: &crate::shader_registry::ShaderLogicalKey) -> ShaderRegistration {
        let cache_key = self.key(key);
        if let Some(existing) = self.registrations.borrow().get(&cache_key) {
            return existing.clone();
        }
        let name = match key {
            crate::shader_registry::ShaderLogicalKey::Unlit { name, .. } => name.clone(),
            crate::shader_registry::ShaderLogicalKey::Source { name, .. } => name.clone(),
            crate::shader_registry::ShaderLogicalKey::World { name, .. } => name.clone(),
        };
        let registration = self.allocate(&name);
        self.registrations
            .borrow_mut()
            .insert(cache_key, registration.clone());
        registration
    }

    /// `reserve` in `render/scene/material-registrations.ts`, full
    /// execution: reserve (or reuse) the registration and admit it
    /// into the owner scene (`this.owner.admit(registration)`).
    pub fn reserve_into(
        &self,
        scene: &mut SceneMaterialRegistrations,
        key: &crate::shader_registry::ShaderLogicalKey,
    ) -> Result<ShaderRegistration, String> {
        self.key_checked(key, scene)?;
        let registration = self.reserve(key);
        scene.admit(&registration);
        Ok(registration)
    }

    /// `publish` in `render/scene/material-registrations.ts`
    /// (provider): provider check, then owner-scene publish.
    pub fn publish_into(
        &self,
        scene: &mut SceneMaterialRegistrations,
        registration: &ShaderRegistration,
        compiled: &RegisteredSceneMaterial,
    ) -> Result<Rc<MaterialHandle>, String> {
        if !self.owns(registration) {
            return Err("Shader belongs to another provider".to_string());
        }
        scene.publish(registration, compiled)
    }

    /// `beginReplacement` in
    /// `render/scene/material-registrations.ts`.
    pub fn begin_replacement(&self) -> ShaderReplacementStage {
        ShaderReplacementStage::new()
    }

    /// `cancel` in `render/scene/material-registrations.ts` (provider
    /// half; use [`Self::cancel_into`] for the full execution).
    pub fn cancel(
        &self,
        key: &crate::shader_registry::ShaderLogicalKey,
        registration: &ShaderRegistration,
    ) -> Result<(), String> {
        let cache_key = self.key(key);
        let mut registrations = self.registrations.borrow_mut();
        match registrations.get(&cache_key) {
            Some(stored) if stored.id == registration.id => {
                registrations.remove(&cache_key);
                Ok(())
            }
            _ => Err("Shader admission does not match its request".to_string()),
        }
    }

    /// `cancel` in `render/scene/material-registrations.ts`, full
    /// execution: request check, owner-scene cancel, cache removal
    /// (in TS order, so a published admission keeps its cache row).
    pub fn cancel_into(
        &self,
        scene: &mut SceneMaterialRegistrations,
        key: &crate::shader_registry::ShaderLogicalKey,
        registration: &ShaderRegistration,
    ) -> Result<(), String> {
        let cache_key = self.key(key);
        let matches = self
            .registrations
            .borrow()
            .get(&cache_key)
            .is_some_and(|stored| stored.id == registration.id);
        if !matches {
            return Err("Shader admission does not match its request".to_string());
        }
        scene.cancel(registration)?;
        self.registrations.borrow_mut().remove(&cache_key);
        Ok(())
    }

    /// `commit` in `render/scene/material-registrations.ts` (provider
    /// half; checks the registration didn't change mid-replacement.
    /// Use [`Self::commit_into`] for the full admit + publish
    /// execution).
    pub fn commit(
        &self,
        key: &crate::shader_registry::ShaderLogicalKey,
        registration: &ShaderRegistration,
    ) -> Result<(), String> {
        let cache_key = self.key(key);
        if let Some(stored) = self.registrations.borrow().get(&cache_key) {
            if stored.id != registration.id {
                return Err("Shader registration changed during replacement".to_string());
            }
        }
        self.registrations
            .borrow_mut()
            .insert(cache_key, registration.clone());
        Ok(())
    }

    /// `commit` in `render/scene/material-registrations.ts`, full
    /// execution: change/provider checks, cache insert, owner-scene
    /// admit, and publish (the upload into the retained snapshot).
    pub fn commit_into(
        &self,
        scene: &mut SceneMaterialRegistrations,
        key: &crate::shader_registry::ShaderLogicalKey,
        registration: &ShaderRegistration,
        compiled: &RegisteredSceneMaterial,
    ) -> Result<Rc<MaterialHandle>, String> {
        let cache_key = self.key_checked(key, scene)?;
        if let Some(stored) = self.registrations.borrow().get(&cache_key) {
            if stored.id != registration.id {
                return Err("Shader registration changed during replacement".to_string());
            }
        }
        if !self.owns(registration) {
            return Err("Replacement shader belongs to another provider".to_string());
        }
        self.registrations
            .borrow_mut()
            .insert(cache_key, registration.clone());
        scene.admit(registration);
        self.publish_into(scene, registration, compiled)
    }
}

/// `ShaderReplacementStage` state in `render/scene/material-registrations.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplacementStageState {
    Preparing,
    Committed,
    Discarded,
}

struct StagedEntry {
    key: crate::shader_registry::ShaderLogicalKey,
    registration: ShaderRegistration,
    material: Option<Rc<MaterialHandle>>,
}

/// `ShaderReplacementStage` in `render/scene/material-registrations.ts`:
/// the staged collect/publish/validate/commit lifecycle. Staged
/// publishes create (or replace into) a [`MaterialHandle`];
/// [`Self::commit_into`] executes the TS commit through the parent
/// provider into the owner scene and replaces each staged handle's
/// current material with the retained one. [`Self::commit`] keeps
/// the staged-triples form for callers publishing manually.
pub struct ShaderReplacementStage {
    state: ReplacementStageState,
    entries: HashMap<String, StagedEntry>,
    by_registration: HashMap<u32, String>,
}

impl Default for ShaderReplacementStage {
    fn default() -> Self {
        Self::new()
    }
}

impl ShaderReplacementStage {
    pub fn new() -> ShaderReplacementStage {
        ShaderReplacementStage {
            state: ReplacementStageState::Preparing,
            entries: HashMap::new(),
            by_registration: HashMap::new(),
        }
    }

    pub fn state(&self) -> ReplacementStageState {
        self.state
    }

    fn require_preparing(&self) -> Result<(), String> {
        if self.state == ReplacementStageState::Preparing {
            Ok(())
        } else {
            Err(format!(
                "Shader replacement is {}",
                match self.state {
                    ReplacementStageState::Preparing => "preparing",
                    ReplacementStageState::Committed => "committed",
                    ReplacementStageState::Discarded => "discarded",
                }
            ))
        }
    }

    /// `ShaderReplacementStage.reserve` in
    /// `render/scene/material-registrations.ts`: reuses the provider's
    /// registration when present, otherwise allocates fresh.
    pub fn reserve(
        &mut self,
        provider: &ProviderShaderRegistrations,
        key: crate::shader_registry::ShaderLogicalKey,
    ) -> Result<ShaderRegistration, String> {
        self.require_preparing()?;
        let cache_key = provider.key(&key);
        if let Some(previous) = self.entries.get(&cache_key) {
            return Ok(previous.registration.clone());
        }
        let registration = match provider.find(&key) {
            Some(found) => found,
            None => {
                let name = match &key {
                    crate::shader_registry::ShaderLogicalKey::Unlit { name, .. } => name.clone(),
                    crate::shader_registry::ShaderLogicalKey::Source { name, .. } => name.clone(),
                    crate::shader_registry::ShaderLogicalKey::World { name, .. } => name.clone(),
                };
                provider.allocate(&name)
            }
        };
        self.by_registration
            .insert(registration.id, cache_key.clone());
        self.entries.insert(
            cache_key,
            StagedEntry {
                key,
                registration: registration.clone(),
                material: None,
            },
        );
        Ok(registration)
    }

    /// `ShaderReplacementStage.publish` in
    /// `render/scene/material-registrations.ts` (handle discarded;
    /// use [`Self::publish_live`] to retain it).
    pub fn publish(
        &mut self,
        registration: &ShaderRegistration,
        compiled: &RegisteredSceneMaterial,
    ) -> Result<(), String> {
        self.publish_live(registration, compiled).map(|_| ())
    }

    /// `ShaderReplacementStage.publish` in
    /// `render/scene/material-registrations.ts`, full form: first
    /// publish creates the staged `MaterialHandle`, later publishes
    /// replace into it, and the handle is returned.
    pub fn publish_live(
        &mut self,
        registration: &ShaderRegistration,
        compiled: &RegisteredSceneMaterial,
    ) -> Result<Rc<MaterialHandle>, String> {
        self.require_preparing()?;
        let Some(cache_key) = self.by_registration.get(&registration.id) else {
            return Err("Shader was not admitted to this replacement".to_string());
        };
        let cache_key = cache_key.clone();
        let Some(entry) = self.entries.get_mut(&cache_key) else {
            return Err("Shader was not admitted to this replacement".to_string());
        };
        if entry.registration.id != registration.id {
            return Err("Shader was not admitted to this replacement".to_string());
        }
        if let Some(handle) = &entry.material {
            let handle = handle.clone();
            handle.replace(compiled.clone());
            return Ok(handle);
        }
        let handle = Rc::new(MaterialHandle::new(registration.clone(), compiled.clone()));
        entry.material = Some(handle.clone());
        Ok(handle)
    }

    /// `ShaderReplacementStage.cancel` in
    /// `render/scene/material-registrations.ts`.
    pub fn cancel(
        &mut self,
        provider: &ProviderShaderRegistrations,
        key: &crate::shader_registry::ShaderLogicalKey,
        registration: &ShaderRegistration,
    ) -> Result<(), String> {
        self.require_preparing()?;
        let cache_key = provider.key(key);
        let Some(entry) = self.entries.get(&cache_key) else {
            return Err("Only an unpublished staged shader admission can be cancelled".to_string());
        };
        if entry.registration.id != registration.id || entry.material.is_some() {
            return Err("Only an unpublished staged shader admission can be cancelled".to_string());
        }
        self.entries.remove(&cache_key);
        self.by_registration.remove(&registration.id);
        Ok(())
    }

    /// `ShaderReplacementStage.validate` in
    /// `render/scene/material-registrations.ts`.
    pub fn validate(&self, provider: &ProviderShaderRegistrations) -> Result<(), String> {
        self.require_preparing()?;
        for entry in self.entries.values() {
            if entry.material.is_none() {
                return Err("Shader replacement has unfinished registrations".to_string());
            }
            if let Some(previous) = provider.find(&entry.key) {
                if previous.id != entry.registration.id {
                    return Err("Shader registration changed during replacement".to_string());
                }
            }
        }
        Ok(())
    }

    /// `ShaderReplacementStage.commit` in
    /// `render/scene/material-registrations.ts`: validates, then
    /// returns the staged triples for provider commit + scene publish.
    pub fn commit(
        &mut self,
        provider: &ProviderShaderRegistrations,
    ) -> Result<
        Vec<(
            String,
            crate::shader_registry::ShaderLogicalKey,
            ShaderRegistration,
            RegisteredSceneMaterial,
        )>,
        String,
    > {
        self.validate(provider)?;
        let mut committed = Vec::new();
        for (cache_key, entry) in self.entries.iter() {
            if let Some(material) = &entry.material {
                committed.push((
                    cache_key.clone(),
                    entry.key.clone(),
                    entry.registration.clone(),
                    material.current(),
                ));
            }
        }
        self.state = ReplacementStageState::Committed;
        Ok(committed)
    }

    /// `ShaderReplacementStage.commit` in
    /// `render/scene/material-registrations.ts`, full execution:
    /// validate, commit every entry through the provider into the
    /// owner scene (admit + publish), and replace each staged
    /// handle's current material with the retained scene material
    /// (`current.replace(retained)`), so staged handle holders and
    /// the scene snapshot agree.
    pub fn commit_into(
        &mut self,
        scene: &mut SceneMaterialRegistrations,
        provider: &ProviderShaderRegistrations,
    ) -> Result<Vec<Rc<MaterialHandle>>, String> {
        self.validate(provider)?;
        let staged: Vec<(
            crate::shader_registry::ShaderLogicalKey,
            ShaderRegistration,
            Rc<MaterialHandle>,
        )> = self
            .entries
            .values()
            .filter_map(|entry| {
                entry
                    .material
                    .clone()
                    .map(|handle| (entry.key.clone(), entry.registration.clone(), handle))
            })
            .collect();
        let mut handles = Vec::new();
        for (key, registration, handle) in staged {
            let retained = provider.commit_into(scene, &key, &registration, &handle.current())?;
            handle.replace(retained.current());
            handles.push(handle);
        }
        self.state = ReplacementStageState::Committed;
        Ok(handles)
    }

    /// `ShaderReplacementStage.discard` in
    /// `render/scene/material-registrations.ts`.
    pub fn discard(&mut self) -> Result<(), String> {
        self.require_preparing()?;
        self.entries.clear();
        self.by_registration.clear();
        self.state = ReplacementStageState::Discarded;
        Ok(())
    }
}

/// `SceneShaderRegistry.prepareRemapMaterials` in
/// `render/scene/shaders.ts`, executed against the live registry:
/// register the replacement name once per binding (which compiles
/// the authored program through `ShaderRegistrationHost.findImage`
/// into the scene texture loader, or falls back to an implicit
/// material) and report acceptance like TS (`accepted` is false
/// when any binding defaulted). Compilation failures throw in TS
/// after discarding the stage; the synchronous seam panics with the
/// same message. The TS replacement stage defers scene publication
/// to `commit()`; this registry's `register` publishes into its own
/// cache immediately, and the registrations flows upload the
/// prepared materials into the scene snapshot at commit time (see
/// `retained_material`).
impl RemapPreparer for crate::shader_registry::SceneShaderRegistry {
    fn prepare_remap_materials(
        &mut self,
        replacement: &str,
        bindings: &[SceneShaderBinding],
    ) -> PreparedRemap {
        let mut materials = Vec::new();
        let mut accepted = true;
        for binding in bindings {
            let material = self
                .register(replacement, binding)
                .unwrap_or_else(|message| panic!("{message}"));
            let defined = self
                .compiled_material(material.registration.id)
                .is_some_and(|compiled| {
                    compiled.registered.kind == crate::materials::material::ExplicitKind::Defined
                });
            accepted &= defined;
            materials.push(material);
        }
        PreparedRemap::new(materials, accepted, true)
    }
}
