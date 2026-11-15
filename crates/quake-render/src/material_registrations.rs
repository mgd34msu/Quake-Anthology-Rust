// SPDX-License-Identifier: GPL-2.0-or-later
//! Shader material registrations (`render/scene/material-registrations.ts`).
//! Copyright (C) 1996-2005 Id Software, Inc. GPL-2.0-or-later.
//!
//! Registration admission/snapshot core: per-provider reservations,
//! owner-checked publishes, snapshot sorting by `finished.sort`, remap
//! record bookkeeping, and material-handle identity. The asynchronous
//! bindWorld/remap flows (which await `prepareRemapMaterials` and need the
//! world port) are staged: they drive these same record maps synchronously
//! once the refresh machinery lands.

use crate::shader_registry::SceneShaderBinding;
use crate::submissions::{ProviderIdentity, RegisteredSceneMaterial, ShaderRegistration};
use std::collections::HashMap;
use std::rc::Rc;

pub struct SceneMaterialRegistrations {
    providers: HashMap<String, Rc<ProviderShaderRegistrations>>,
    admitted: HashMap<u32, Option<Rc<RegisteredSceneMaterial>>>,
    bindings: HashMap<u32, (Rc<RegisteredSceneMaterial>, SceneShaderBinding)>,
    remaps: HashMap<String, HashMap<u32, crate::shader_registry::ShaderLogicalKey>>,
    binding_revision: u64,
    remap_revision: u64,
}

impl SceneMaterialRegistrations {
    pub fn new() -> SceneMaterialRegistrations {
        SceneMaterialRegistrations {
            providers: HashMap::new(),
            admitted: HashMap::new(),
            bindings: HashMap::new(),
            remaps: HashMap::new(),
            binding_revision: 0,
            remap_revision: 0,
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

    /// `publish` in `render/scene/material-registrations.ts`.
    pub fn publish(
        &mut self,
        registration: &ShaderRegistration,
        compiled: &RegisteredSceneMaterial,
    ) -> Result<Rc<RegisteredSceneMaterial>, String> {
        if !self.admitted.contains_key(&registration.id) {
            return Err("Shader was not admitted to this scene".to_string());
        }
        if let Some(Some(existing)) = self.admitted.get(&registration.id) {
            return Ok(existing.clone());
        }
        let handle = Rc::new(compiled.clone());
        self.admitted.insert(registration.id, Some(handle.clone()));
        Ok(handle)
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
}

#[cfg(test)]
mod tests;
