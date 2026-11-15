// SPDX-License-Identifier: GPL-2.0-or-later
//! Shader material registrations (`render/scene/material-registrations.ts`).
//! Copyright (C) 1996-2005 Id Software, Inc. GPL-2.0-or-later.
//!
//! Registration admission/snapshot core: per-provider reservations,
//! owner-checked publishes, snapshot sorting by `finished.sort`, remap
//! record bookkeeping, and material-handle identity.
//!
//! The TS `bindWorld`/`remap`/`prepareRemapRefresh` flows await
//! `prepareRemapMaterials` on the scene shader registry (async, keyed
//! by shader name). They are ported synchronously against the
//! [`RemapPreparer`] trait seam: the caller supplies the prepare
//! step, so the revision/token/commit bookkeeping runs here without
//! the registry host. The world-side `rawRemapBindings` /
//! `publishRawRemap` half needs `WorldScene` and stays staged; world
//! bind/release tracking below covers the revision half.

use crate::shader_registry::SceneShaderBinding;
use crate::submissions::{ProviderIdentity, RegisteredSceneMaterial, ShaderRegistration};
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

/// Prepared `prepareRemapMaterials` outcome (host seam).
pub struct PreparedRemap {
    pub materials: Vec<RegisteredSceneMaterial>,
    pub accepted: bool,
    pub is_current: bool,
    committed: bool,
    discarded: bool,
}

impl PreparedRemap {
    /// `prepared.commit()` in `render/scene/material-registrations.ts`.
    pub fn commit(&mut self) {
        if self.discarded {
            panic!("Shader remap is discarded");
        }
        self.committed = true;
    }

    /// `prepared.discard()` in `render/scene/material-registrations.ts`.
    pub fn discard(&mut self) {
        if self.committed {
            panic!("Shader remap is committed");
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
    providers: HashMap<String, Rc<ProviderShaderRegistrations>>,
    worlds: HashMap<u64, u32>,
    next_world: u32,
    admitted: HashMap<u32, Option<Rc<RegisteredSceneMaterial>>>,
    bindings: HashMap<u32, (Rc<RegisteredSceneMaterial>, SceneShaderBinding)>,
    remaps: HashMap<String, EffectiveRemap>,
    remap_requests: HashMap<String, u64>,
    scenes: HashSet<u32>,
    binding_revision: u64,
    remap_revision: u64,
    material_epoch: u64,
    next_request: u64,
}

impl SceneMaterialRegistrations {
    pub fn new() -> SceneMaterialRegistrations {
        SceneMaterialRegistrations {
            providers: HashMap::new(),
            worlds: HashMap::new(),
            next_world: 0,
            admitted: HashMap::new(),
            bindings: HashMap::new(),
            remaps: HashMap::new(),
            remap_requests: HashMap::new(),
            scenes: HashSet::new(),
            binding_revision: 0,
            remap_revision: 0,
            material_epoch: 0,
            next_request: 0,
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
            registrations: std::cell::RefCell::new(HashMap::new()),
            next_id: std::cell::RefCell::new(1),
        });
        self.providers.insert(content.to_string(), provider.clone());
        provider
    }

    /// `admit` in `render/scene/material-registrations.ts`.
    pub fn admit(&mut self, registration: &ShaderRegistration) {
        self.admitted.entry(registration.id).or_insert(None);
    }

    /// `bindMaterial` in `render/scene/material-registrations.ts` (sync subset).
    pub fn bind_material(
        &mut self,
        material: &RegisteredSceneMaterial,
        binding: SceneShaderBinding,
    ) -> bool {
        let id = material.registration.id;
        let previous = self.bindings.get(&id).map(|(kept, _)| (kept.clone(),));
        if let Some((kept,)) = previous {
            if kept.as_ref() == material {
                return false;
            }
        }
        self.bindings
            .insert(id, (Rc::new(material.clone()), binding));
        self.binding_revision += 1;
        true
    }

    /// `publish` in `render/scene/material-registrations.ts`:
    /// re-publishing replaces the compiled material (`MaterialHandle.replace`)
    /// and bumps the material epoch.
    pub fn publish(
        &mut self,
        registration: &ShaderRegistration,
        compiled: &RegisteredSceneMaterial,
    ) -> Result<Rc<RegisteredSceneMaterial>, String> {
        if !self.admitted.contains_key(&registration.id) {
            return Err("Shader was not admitted to this scene".to_string());
        }
        let handle = Rc::new(compiled.clone());
        self.admitted.insert(registration.id, Some(handle.clone()));
        self.material_epoch += 1;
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

    /// `retained` in `render/scene/material-registrations.ts`.
    pub fn retained(&self, registration: &ShaderRegistration) -> Result<Rc<RegisteredSceneMaterial>, String> {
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

    /// `snapshot` in `render/scene/material-registrations.ts`
    /// (unsorted variant, insertion order of the admitted map).
    pub fn snapshot_unsorted(&self) -> Vec<Rc<RegisteredSceneMaterial>> {
        let mut materials: Vec<Rc<RegisteredSceneMaterial>> = self
            .admitted
            .values()
            .filter_map(|slot| slot.clone())
            .collect();
        materials.sort_by(|a, b| {
            a.registration
                .id
                .partial_cmp(&b.registration.id)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        materials
    }

    /// `materialEpoch` in `render/scene/material-registrations.ts`.
    pub fn material_epoch(&self) -> u64 {
        self.material_epoch
    }

    /// `currentRemap` in `render/scene/material-registrations.ts`: TS
    /// looks up by registration name; the staged material has no name
    /// facet, and ids are scene-unique, so the scan is equivalent.
    pub fn current_remap(&self, material: &RegisteredSceneMaterial) -> Option<&SceneMaterialRemap> {
        self.remaps
            .values()
            .find_map(|remap| remap.materials.get(&material.registration.id))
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
    /// tracks the bound world and bumps `bindingRevision`. The per-world
    /// raw-remap prepare loop needs `WorldScene` and stays staged.
    pub fn bind_world(&mut self, world: u32) {
        self.scenes.insert(world);
        self.binding_revision += 1;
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
        let token_still_current =
            |registrations: &SceneMaterialRegistrations| registrations.remap_requests.get(&key) == Some(&token);
        if !token_still_current(self) || !current() {
            return Ok(ShaderRemapResult::Stale);
        }
        if key == shader_name(replacement) {
            self.remaps.remove(&key);
            self.remap_revision += 1;
            return Ok(ShaderRemapResult::Committed);
        }
        let revision = self.binding_revision;
        let originals: Vec<SceneShaderBinding> = self
            .bindings
            .values()
            .filter(|(material, _)| {
                // Originals are keyed by material name in TS; the staged
                // material has no name facet, so all bound originals for
                // the key are selected (see unresolved).
                let _ = material;
                true
            })
            .map(|(_, binding)| *binding)
            .collect();
        let bindings = if originals.is_empty() {
            vec![SceneShaderBinding::Unlit {
                lightmap_index: -1,
                mipmap: true,
            }]
        } else {
            originals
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
        for (index, material) in prepared.materials.iter().enumerate() {
            let _ = index;
            materials.insert(
                material.registration.id,
                SceneMaterialRemap {
                    material: material.clone(),
                    time_offset,
                    source,
                },
            );
        }
        prepared.commit();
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

    /// `snapshot` in `render/scene/material-registrations.ts`: materials
    /// sorted by `finished.sort`.
    pub fn snapshot(&self) -> Vec<Rc<RegisteredSceneMaterial>> {
        let mut materials: Vec<Rc<RegisteredSceneMaterial>> = self
            .admitted
            .values()
            .filter_map(|slot| slot.clone())
            .collect();
        materials.sort_by(|a, b| {
            a.finished_sort
                .partial_cmp(&b.finished_sort)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        materials
    }

    pub fn material_revision(&self) -> u64 {
        self.remap_revision
    }

    pub fn bindings(&self) -> Vec<(Rc<RegisteredSceneMaterial>, SceneShaderBinding)> {
        self.bindings
            .values()
            .map(|(material, binding)| (material.clone(), *binding))
            .collect()
    }
}

/// `ProviderShaderRegistrations` in `render/scene/material-registrations.ts`.
pub struct ProviderShaderRegistrations {
    pub identity: Rc<ProviderIdentity>,
    pub registrations: std::cell::RefCell<HashMap<String, ShaderRegistration>>,
    next_id: std::cell::RefCell<u32>,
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
    pub fn allocate(&self, _name: &str) -> ShaderRegistration {
        let mut next = self.next_id.borrow_mut();
        let registration = ShaderRegistration {
            id: *next,
            provider: self.identity.clone(),
        };
        *next += 1;
        registration
    }

    /// `reserve` in `render/scene/material-registrations.ts`. TS admits
    /// into the owner scene inside `reserve`; Rust stages that half
    /// (the provider has no scene back-reference), so the caller must
    /// follow with `scene.admit(&registration)`.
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
        let _ = shader_name(&name);
        let registration = self.allocate(&name);
        self.registrations.borrow_mut().insert(cache_key, registration.clone());
        registration
    }

    /// `cancel` in `render/scene/material-registrations.ts` (provider
    /// half; the owner-scene `cancel` follows via `scene.cancel`).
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

    /// `commit` in `render/scene/material-registrations.ts` (provider
    /// half; checks the registration didn't change mid-replacement and
    /// re-admits. The owner `publish` follows via `scene.publish`).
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
        self.registrations.borrow_mut().insert(cache_key, registration.clone());
        Ok(())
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
    material: Option<RegisteredSceneMaterial>,
}

/// `ShaderReplacementStage` in `render/scene/material-registrations.ts`:
/// the staged collect/publish/validate/commit lifecycle. `commit`
/// returns the staged triples for the caller to publish through the
/// parent provider (TS commits through the provider owner back-ref).
pub struct ShaderReplacementStage {
    state: ReplacementStageState,
    entries: HashMap<String, StagedEntry>,
    by_registration: HashMap<u32, String>,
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
            Err(format!("Shader replacement is {}", match self.state {
                ReplacementStageState::Preparing => "preparing",
                ReplacementStageState::Committed => "committed",
                ReplacementStageState::Discarded => "discarded",
            }))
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
        self.by_registration.insert(registration.id, cache_key.clone());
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
    /// `render/scene/material-registrations.ts`.
    pub fn publish(
        &mut self,
        registration: &ShaderRegistration,
        compiled: &RegisteredSceneMaterial,
    ) -> Result<(), String> {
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
        entry.material = Some(compiled.clone());
        Ok(())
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
    pub fn validate(
        &self,
        provider: &ProviderShaderRegistrations,
    ) -> Result<(), String> {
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
    ) -> Result<Vec<(String, crate::shader_registry::ShaderLogicalKey, ShaderRegistration, RegisteredSceneMaterial)>, String>
    {
        self.validate(provider)?;
        let mut committed = Vec::new();
        for (cache_key, entry) in self.entries.iter() {
            if let Some(material) = &entry.material {
                committed.push((cache_key.clone(), entry.key.clone(), entry.registration.clone(), material.clone()));
            }
        }
        self.state = ReplacementStageState::Committed;
        Ok(committed)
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

#[cfg(test)]
mod tests;
