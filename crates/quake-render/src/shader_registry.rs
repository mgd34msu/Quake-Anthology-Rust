// SPDX-License-Identifier: GPL-2.0-or-later
//! Scene shader registry (`render/scene/shaders.ts`).
//! Copyright (C) 1996-2005 Id Software, Inc. GPL-2.0-or-later.
//!
//! Registry slice the serializers need: name keying (`normalizeShaderName`
//! / `stripShaderExtension`), authored-program ingest, cinematic queries,
//! implicit/default compilation (`compileImplicitMaterial` fallback when
//! no authoring exists), compilation caching per binding key, and the
//! imaged-host playground (findImage runs through the real texture
//! loader like its TS counterpart; `textures.register` is the same).
//!
//! Staged: the world/replacement machinery (arm pieces hold UBO buffers
//! that land with the GL port) and the cloud/sun/sky registries' per-host
//! callbacks.

use crate::materials::compile::compile_implicit_material;
use crate::materials::material::{
    FinishedStageImage, ImageWrap, RegisteredImage, RegisteredShaderVideo, RegisteredSun,
    SourceImageRequest,
};
use crate::submissions::{ProviderIdentity, RegisteredSceneMaterial, ShaderRegistration};
use crate::textures::SceneTextureLoader;

/// `ShaderLogicalKey` in `render/scene/material-registrations.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ShaderLogicalKey {
    Unlit {
        name: String,
        lightmap_index: i64,
    },
    Source {
        name: String,
        request: u64,
    },
    World {
        name: String,
        world_ordinal: u32,
        lightmap_index: i64,
        base_texture_name: Option<String>,
    },
}

/// `SceneShaderBinding` in `render/scene/shaders.ts` (ShaderWorldIdentity
/// is the host opaque identity staged as u32).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SceneShaderBinding {
    Unlit {
        lightmap_index: i64,
        mipmap: bool,
    },
    World {
        world: u32,
        lightmap_index: i64,
        lightmap_ordinal: Option<u64>,
        base_texture_ordinal: Option<u64>,
    },
}

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub struct SceneShaderRegistry {
    textures: Rc<SceneTextureLoader>,
    programs: HashMap<String, crate::materials::material::CompiledShaderRegistrationProgram>,
    cinematic_programs: HashSet<String>,
    compiled: HashMap<String, RegisteredSceneMaterial>,
    compiled_materials: HashMap<u32, crate::materials::compile::CompiledMaterial>,
    defaulted: HashSet<String>,
    next_id: u32,
    identity: Rc<ProviderIdentity>,
    finished_sorts: HashMap<String, f64>,
    source_default: Option<RegisteredSceneMaterial>,
    source_stencil_shadow: Option<RegisteredSceneMaterial>,
    source_initialized: bool,
    sky_cloud_height: Option<f64>,
}

impl SceneShaderRegistry {
    /// Registry owned by the same textures the scene reads.
    pub fn new(textures: Rc<SceneTextureLoader>) -> SceneShaderRegistry {
        SceneShaderRegistry {
            textures,
            programs: HashMap::new(),
            cinematic_programs: HashSet::new(),
            compiled: HashMap::new(),
            compiled_materials: HashMap::new(),
            defaulted: HashSet::new(),
            next_id: 1,
            identity: Rc::new(ProviderIdentity { owner: 0 }),
            finished_sorts: HashMap::new(),
            source_default: None,
            source_stencil_shadow: None,
            source_initialized: false,
            sky_cloud_height: None,
        }
    }

    /// Last `skyParms` cloud height reported by any compiled authored shader.
    pub fn sky_cloud_height(&self) -> Option<f64> {
        self.sky_cloud_height
    }

    /// `key(name)` in `render/scene/shaders.ts`.
    pub fn key(&self, name: &str) -> String {
        crate::materials::material::normalize_shader_name(
            crate::materials::material::strip_shader_extension(name),
        )
    }

    /// Authored (exact case-insensitive name lookup).
    pub fn has_authored(&self, name: &str) -> bool {
        self.programs.contains_key(&self.key(name))
    }

    /// `hasCinematic` in `render/scene/shaders.ts`.
    pub fn has_cinematic(&self, name: &str) -> bool {
        self.cinematic_programs.contains(&self.key(name))
    }

    #[allow(dead_code)]
    fn compile_implicit(&self, kind: &str) -> crate::materials::compile::CompiledMaterial {
        use crate::materials::material_finish::{FinishImplicitShaderInput, ImplicitShaderKind};
        let stage_kind = match kind {
            "stencil-shadow" => ImplicitShaderKind::StencilShadow,
            _ => ImplicitShaderKind::Default,
        };
        compile_implicit_material(&FinishImplicitShaderInput {
            kind: stage_kind,
            name: if kind == "default" {
                "*default".to_string()
            } else {
                "<stencil shadow>".to_string()
            },
            base_image: crate::materials::material::RegisteredShaderStage::Loaded {
                tmu: 0,
                binding: crate::materials::material::FinishedStageBinding::RetainCurrentTexture,
            },
            profile: crate::materials::compile::default_shader_profile(),
            white_image: None,
            lightmap_index: None,
            lightmap_image: None,
        })
    }

    /// Implicit shader for a texture/shader name with no authored
    /// program: one stage mapping the name's image (resolved through
    /// the scene texture loader), as id's `R_ImplicitShader` builds
    /// from the surface texture name.
    fn compile_implicit_named(
        &mut self,
        name: &str,
        binding: &SceneShaderBinding,
    ) -> crate::materials::compile::CompiledMaterial {
        use crate::materials::material::{
            FinishedStageBinding, FinishedStageImage, ImageWrap, RegisteredShaderStage,
            ShaderRegistrationHost, SourceImageRequest,
        };
        use crate::materials::material_finish::{FinishImplicitShaderInput, ImplicitShaderKind};
        let mut host = ImageHost {
            loader: self.textures.clone(),
            lightmap_ordinal: match binding {
                SceneShaderBinding::World {
                    lightmap_ordinal, ..
                } => *lightmap_ordinal,
                SceneShaderBinding::Unlit { .. } => None,
            },
            sky_cloud_height: None,
        };
        let found = host.find_image(&SourceImageRequest {
            name: name.to_string(),
            mipmap: true,
            allow_picmip: true,
            wrap: ImageWrap::Repeat,
        });
        let base_image = RegisteredShaderStage::Loaded {
            tmu: 0,
            binding: FinishedStageBinding::Images {
                playback: crate::materials::material::FinishedImagePlayback::Single {
                    image: found
                        .map(|image| image.frame)
                        .unwrap_or(FinishedStageImage {
                            ordinal: self.textures.missing.image.ordinal,
                        }),
                },
            },
        };
        let white_stage = RegisteredShaderStage::Loaded {
            tmu: 0,
            binding: FinishedStageBinding::Images {
                playback: crate::materials::material::FinishedImagePlayback::Single {
                    image: FinishedStageImage {
                        ordinal: self.textures.white.image.ordinal,
                    },
                },
            },
        };
        let (lightmap_index, lightmap_image) = match binding {
            SceneShaderBinding::World {
                lightmap_index,
                lightmap_ordinal,
                ..
            } => (
                Some(*lightmap_index as f64),
                lightmap_ordinal.map(|ordinal| RegisteredShaderStage::Loaded {
                    tmu: 1,
                    binding: FinishedStageBinding::Images {
                        playback: crate::materials::material::FinishedImagePlayback::Single {
                            image: FinishedStageImage { ordinal },
                        },
                    },
                }),
            ),
            SceneShaderBinding::Unlit { lightmap_index, .. } => {
                (Some(*lightmap_index as f64), None)
            }
        };
        let kind = match lightmap_index.map(|v| v as i64) {
            Some(idx) if idx >= 0 && lightmap_image.is_some() => ImplicitShaderKind::Lightmap,
            Some(-3) => ImplicitShaderKind::Vertex,
            Some(-2) => ImplicitShaderKind::White,
            Some(-1) => ImplicitShaderKind::Dynamic,
            _ => ImplicitShaderKind::Default,
        };
        compile_implicit_material(&FinishImplicitShaderInput {
            kind,
            name: name.to_string(),
            base_image,
            profile: crate::materials::compile::default_shader_profile(),
            white_image: Some(white_stage),
            lightmap_index,
            lightmap_image,
        })
    }

    fn next_registration(&mut self) -> ShaderRegistration {
        let id = self.next_id;
        self.next_id += 1;
        ShaderRegistration {
            id,
            provider: self.identity.clone(),
        }
    }

    /// `register(name, binding)` in `render/scene/shaders.ts`.
    /// `addScript` in `render/scene/shaders.ts`: ingest authored
    /// programs; first-registration wins per name and cinematic names
    /// (any video stage) are recorded.
    pub fn add_script(&mut self, text: &str) {
        let entries =
            crate::materials::material::inspect_shader_script(text, "scripts").unwrap_or_default();
        for entry in entries {
            let key = self.key(&entry.name);
            if self.programs.contains_key(&key) {
                continue;
            }
            let definition = match &entry.text_result {
                crate::materials::material::RegistrationTerminal::Accepted { definition } => {
                    definition
                }
                crate::materials::material::RegistrationTerminal::Rejected {
                    partial: definition,
                    ..
                } => definition,
            };
            if definition.stages.iter().any(|stage| {
                matches!(
                    &stage.stage.map,
                    crate::materials::material::ShaderMap::Video { .. }
                )
            }) {
                self.cinematic_programs.insert(key.clone());
            }
            self.programs.insert(
                key,
                crate::materials::material::CompiledShaderRegistrationProgram {
                    instructions: entry.instructions.clone(),
                    terminal: entry.text_result.clone(),
                },
            );
        }
    }

    /// `register` in `render/scene/shaders.ts`.
    pub fn register(
        &mut self,
        name: &str,
        binding: &SceneShaderBinding,
    ) -> Result<RegisteredSceneMaterial, String> {
        let key = self.key(name);
        let logical_key = match binding {
            SceneShaderBinding::Unlit { lightmap_index, .. } => {
                format!("{key}\0unlit\0{lightmap_index}")
            }
            SceneShaderBinding::World {
                world,
                lightmap_index,
                lightmap_ordinal,
                base_texture_ordinal,
            } => {
                format!("{key}\0world\0{world}\0{lightmap_index}\0{lightmap_ordinal:?}\0{base_texture_ordinal:?}")
            }
        };
        if let Some(existing) = self.compiled.get(&logical_key) {
            return Ok(existing.clone());
        }
        let compiled = self.compile(name, &key, binding)?;
        let is_default = self.defaulted.contains(&key);
        let material = RegisteredSceneMaterial {
            registration: self.next_registration(),
            finished_sort: compiled.finished.sort as f64,
        };
        self.compiled_materials
            .insert(material.registration.id, compiled);
        if is_default {
            self.defaulted.insert(logical_key.clone());
        }
        self.finished_sorts
            .insert(logical_key.clone(), material.finished_sort);
        self.compiled.insert(logical_key, material.clone());
        Ok(material)
    }

    fn compile(
        &mut self,
        name: &str,
        key: &str,
        binding: &SceneShaderBinding,
    ) -> Result<crate::materials::compile::CompiledMaterial, String> {
        if let Some(program) = self.programs.get(key).cloned() {
            let mut host: ImageHost = ImageHost {
                loader: self.textures.clone(),
                lightmap_ordinal: match binding {
                    SceneShaderBinding::World {
                        lightmap_ordinal, ..
                    } => *lightmap_ordinal,
                    SceneShaderBinding::Unlit { .. } => None,
                },
                sky_cloud_height: None,
            };
            let registered = program.register(&mut host)?;
            if let Some(height) = host.sky_cloud_height {
                self.sky_cloud_height = Some(height);
            }
            if registered.kind == crate::materials::material::ExplicitKind::Defaulted {
                self.defaulted.insert(key.to_string());
                let is_utility_empty = registered
                    .definition
                    .surface_parms
                    .iter()
                    .any(|p| matches!(p.as_str(), "nodraw" | "skip"))
                    || (registered.definition.stages.is_empty() && registered.failure.is_none());
                if is_utility_empty {
                    let mut def = registered.definition.clone();
                    def.stages.clear();
                    let finished = crate::materials::material_finish::finish_shader(
                        &crate::materials::material_finish::FinishShaderInput {
                            definition: def.clone(),
                            images: Vec::new(),
                            lightmap_index: match binding {
                                SceneShaderBinding::Unlit { lightmap_index, .. } => *lightmap_index,
                                SceneShaderBinding::World { lightmap_index, .. } => *lightmap_index,
                            },
                            profile: crate::materials::compile::default_shader_profile(),
                        },
                    );
                    let mut clean_registered = registered;
                    clean_registered.definition = def.clone();
                    clean_registered.stages.clear();
                    return Ok(crate::materials::compile::CompiledMaterial {
                        material: crate::materials::compile::shader_render_material(&def),
                        registered: clean_registered,
                        finished,
                    });
                }
                // Match Q3 R_FindShader: a shader whose stage image failed to load or
                // failed parsing falls back to the default shader (missing texture), never
                // passing unbound/missing stages into FinishShader/evaluate.
                let fallback_image = crate::materials::material::RegisteredShaderStage::Loaded {
                    tmu: 0,
                    binding: crate::materials::material::FinishedStageBinding::Images {
                        playback: crate::materials::material::FinishedImagePlayback::Single {
                            image: crate::materials::material::FinishedStageImage {
                                ordinal: self.textures.missing.image.ordinal,
                            },
                        },
                    },
                };
                let mut fallback = compile_implicit_material(
                    &crate::materials::material_finish::FinishImplicitShaderInput {
                        kind: crate::materials::material_finish::ImplicitShaderKind::Default,
                        name: name.to_string(),
                        base_image: fallback_image,
                        profile: crate::materials::compile::default_shader_profile(),
                        white_image: None,
                        lightmap_index: None,
                        lightmap_image: None,
                    },
                );
                fallback.registered.kind = crate::materials::material::ExplicitKind::Defaulted;
                fallback.registered.definition.fog = registered.definition.fog;
                fallback.registered.failure = registered.failure;
                return Ok(fallback);
            }
            let finished = crate::materials::material_finish::finish_shader(
                &crate::materials::material_finish::FinishShaderInput {
                    definition: registered.definition.clone(),
                    images: registered.stages.clone(),
                    lightmap_index: match binding {
                        SceneShaderBinding::Unlit { lightmap_index, .. } => *lightmap_index,
                        SceneShaderBinding::World { lightmap_index, .. } => *lightmap_index,
                    },
                    profile: crate::materials::compile::default_shader_profile(),
                },
            );
            return Ok(crate::materials::compile::CompiledMaterial {
                material: crate::materials::compile::shader_render_material(&registered.definition),
                registered,
                finished,
            });
        }
        Ok(self.compile_implicit_named(name, binding))
    }

    /// `initializeSourceMaterials` in `render/scene/shaders.ts` (sync).
    pub fn initialize_source_materials(&mut self) {
        let defaulted = self
            .register(
                "*default",
                &SceneShaderBinding::Unlit {
                    lightmap_index: -1,
                    mipmap: true,
                },
            )
            .expect("implicit default");
        self.source_default = Some(defaulted);
        let stencil = self
            .register(
                "<stencil shadow>",
                &SceneShaderBinding::Unlit {
                    lightmap_index: -1,
                    mipmap: true,
                },
            )
            .expect("implicit stencil");
        self.source_stencil_shadow = Some(stencil);
        self.source_initialized = true;
    }

    pub fn compiled_material(
        &self,
        id: u32,
    ) -> Option<crate::materials::compile::CompiledMaterial> {
        self.compiled_materials.get(&id).cloned()
    }

    /// `sourceMaterials` in `render/scene/shaders.ts`.
    pub fn source_material(&self, role: &str) -> Option<RegisteredSceneMaterial> {
        match role {
            "default" => self.source_default.clone(),
            "stencilShadow" => self.source_stencil_shadow.clone(),
            _ => None,
        }
    }
}

/// `ShaderRegistrationHost` playground (`render/scene/shaders.ts`):
/// implicit image resolution through the scene's texture loader.
struct ImageHost {
    loader: Rc<SceneTextureLoader>,
    lightmap_ordinal: Option<u64>,
    sky_cloud_height: Option<f64>,
}

impl crate::materials::material::ShaderRegistrationHost for ImageHost {
    fn white_image(&self) -> RegisteredImage {
        RegisteredImage {
            frame: FinishedStageImage {
                ordinal: self.loader.white.image.ordinal,
            },
            tmu: 0,
        }
    }

    fn default_image(&self) -> RegisteredImage {
        RegisteredImage {
            frame: FinishedStageImage {
                ordinal: self.loader.missing.image.ordinal,
            },
            tmu: 0,
        }
    }

    fn lightmap_image(&self) -> RegisteredImage {
        RegisteredImage {
            frame: FinishedStageImage {
                ordinal: self
                    .lightmap_ordinal
                    .unwrap_or(self.loader.white.image.ordinal),
            },
            tmu: 1,
        }
    }

    fn find_image(&mut self, request: &SourceImageRequest) -> Option<RegisteredImage> {
        let path = request.name.clone();
        let wrapped_kind = match request.wrap {
            ImageWrap::Repeat => Some("repeat".to_string()),
            ImageWrap::Clamp => Some("clamp".to_string()),
        };
        let loaded = self
            .loader
            .load(
                &crate::models_types::model_image_path(&path).unwrap_or(path),
                crate::textures::SceneTextureLoadOptions {
                    mipmap: Some(request.mipmap),
                    wrap: wrapped_kind,
                    family: None,
                    usage: None,
                },
            )
            .unwrap_or(None);
        loaded.map(|texture| RegisteredImage {
            frame: FinishedStageImage {
                ordinal: texture.image.ordinal,
            },
            tmu: 0,
        })
    }

    fn play_shader_cinematic(&mut self, _name: &str) -> Option<RegisteredShaderVideo> {
        None
    }

    fn apply_sun(&mut self, _sun: &RegisteredSun) {}

    fn initialize_sky_tex_coords(&mut self, height: f64) {
        self.sky_cloud_height = Some(height);
    }

    fn print_warning(&mut self, _message: &str) {}
}

/// Renderer provider trait adapter: `ShaderRegistry` in
/// `render/scene/models/renderer.ts` (the models' provider-facing subset).
impl crate::models_renderer::ShaderRegistry for SceneShaderRegistry {
    fn register(&mut self, name: &str) -> Result<crate::models_renderer::StagedCompiled, String> {
        let material = self.register(
            name,
            &SceneShaderBinding::Unlit {
                lightmap_index: -1,
                mipmap: true,
            },
        )?;
        Ok(crate::models_renderer::StagedCompiled {
            id: material.registration.id as u64,
        })
    }

    fn has_cinematic(&self, name: &str) -> bool {
        self.has_cinematic(name)
    }

    fn source_material(&self, role: &str) -> Option<crate::models_renderer::StagedCompiled> {
        self.source_material(role)
            .map(|material| crate::models_renderer::StagedCompiled {
                id: material.registration.id as u64,
            })
    }

    fn compiled_material(&self, id: u64) -> Option<crate::materials::compile::CompiledMaterial> {
        crate::shader_registry::SceneShaderRegistry::compiled_material(self, id as u32)
    }
}
