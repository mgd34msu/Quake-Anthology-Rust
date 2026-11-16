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

// --- Live layer: Q3RendererResources ---
// Port of `Q3RendererResources` in `src/content/q3/presentation/resources.ts`:
// handle-owned model/skin/shader caches with failed-lookup caps and the
// client-handle checkpoint gate.

use std::collections::HashMap;

/// `Q3ResourceHost` seam (renderer owns the resources).
pub trait ResourceHost {
    fn load_model(&mut self, path: &str) -> Option<u32>;
    fn load_skin(&mut self, path: &str) -> Option<u32>;
    fn load_shader(&mut self, path: &str, mip: bool) -> Option<u32>;
    fn world_loaded(&self) -> bool;
}

/// `Q3RendererResources` live state.
#[derive(Debug, Default)]
pub struct Q3RendererResources {
    pub client_handles: bool,
    pub world_loaded: bool,
    model_names: HashMap<String, i32>,
    models: Vec<u32>,
    failed_models: i32,
    skins: HashMap<String, i32>,
    skin_handles: Vec<Option<u32>>,
    failed_skins: i32,
    pictures: HashMap<String, i32>,
    shaders: HashMap<String, i32>,
    operations: i32,
}

impl Q3RendererResources {
    pub fn new(client_handles: bool) -> Self {
        Self {
            client_handles,
            world_loaded: false,
            models: vec![0],
            skin_handles: vec![None],
            ..Default::default()
        }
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
                    self.model_names.insert(path.to_string(), default_model_handle());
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
    pub fn register_shader<H: ResourceHost>(&mut self, host: &mut H, path: &str, mip: bool) -> Option<i32> {
        let key = path.to_ascii_lowercase();
        if let Some(&handle) = self.pictures.get(&key) {
            return Some(handle);
        }
        self.operations += 1;
        let loaded = host.load_shader(path, mip);
        self.operations -= 1;
        let handle = match loaded {
            Some(_) => {
                let handle = next_handle(self.pictures.len() + FIRST_SHADER_HANDLE as usize);
                handle
            }
            None => FIRST_SHADER_HANDLE,
        };
        self.pictures.insert(key.clone(), handle);
        self.shaders.insert(key, handle);
        Some(handle)
    }

    pub fn shader_no_mip<H: ResourceHost>(&mut self, host: &mut H, path: Option<&str>) -> Option<i32> {
        path.map(|p| self.register_shader(host, p, false)).unwrap_or(None)
    }

    /// Checkpoint requires the client owner and no pending work.
    pub fn checkpoint_guard(&self) -> Result<(), String> {
        if !self.client_handles || self.operations != 0 {
            return Err("Resource checkpoint requires an idle client handle owner".to_string());
        }
        Ok(())
    }

    pub fn model_count(&self) -> usize {
        self.models.len()
    }

    pub fn failed_models(&self) -> i32 {
        self.failed_models
    }
}

#[cfg(test)]
mod q3_resources_tests {
    use super::*;

    #[test]
    fn caps() {
        assert_eq!(MAX_FAILED_LOOKUPS, 256);
        assert!(cache_failed_lookup(0));
        assert!(cache_failed_lookup(255));
        assert!(!cache_failed_lookup(256));
        assert_eq!(next_handle(0), 0);
        assert_eq!(next_handle(1), 1);
        assert_eq!(next_handle(42), 42);
        assert_eq!(default_model_handle(), 0);
        assert_eq!(NULL_SKIN_HANDLE, 0);
        assert_eq!(FIRST_SHADER_HANDLE, 1);
    }
}
