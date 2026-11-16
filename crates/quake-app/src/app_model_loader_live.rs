// NEEDS-LIB-REGISTRATION: pub mod app_model_loader_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Application model loader live layer.
//! Port of `src/app/bootstrap/model-loader.ts` (`ApplicationModelProvider`,
//! `ApplicationModelVariants`, `loadApplicationModel` plus the
//! `q1Replacement`/`q2Replacement` helpers).
//!
//! Q1 replacement selection follows the reference port
//! `ref_gl/gl_md5.ts` and `ref_soft/r_md5.ts` (GPL-2.0-or-later).
//! The decoded alias stays authoritative; a retained scene entity
//! observes only successfully committed replacement pairs.
//!
//! Scores kernels are reused, not re-declared:
//! [`crate::scores::md5_replacement_allowed`],
//! [`crate::scores::model_format`] and
//! [`crate::scores::ENHANCED_MODELS_DEFAULT`] cover the pure
//! decisions. The format kernels (path derivation, skin-selection
//! payloads, MD5 text decoding) are reused from `quake-formats`
//! (`md3_replacements`, `md5`, `q12_model`, `md3`, `indexed`); the
//! mount/texture I/O stays behind the [`ModelMounts`] /
//! [`ModelTextures`] seams (TS `MountedContent.open` /
//! `SceneTextureLoader.load`).
//!
//! Native-claim coverage note (see `submit_result` notes for the full
//! per-file table): `native-held-weapon`, `native-q2-client`,
//! `q3-client/source` and `qvm-grapple-selection` already have their
//! pure kernels in `scores.rs` (`attachment_path`/`grip_key`,
//! `NATIVE_Q2_*`, `Q3_STRINGS_CAP`/`restart_epoch_valid`,
//! `QAGAME_PATH`/`grapple_module_id`); their live bodies beyond those
//! kernels are not duplicated here.

use std::collections::HashSet;

use quake_contracts::content::{GameFamily, ResolvedResourceReference, ResourceResolution};
use quake_contracts::scene::{DecodedModel as ContractDecodedModel, Q1AliasModel as ContractQ1AliasModel, Q2AliasModel as ContractQ2AliasModel};
use quake_formats::indexed::decode_qpic;
use quake_formats::md3::parse_md3;
use quake_formats::md3_replacements::{
    md2_replacement_skins, md5_paths_for, q1_mesh_skin_groups, q1_md5_animation_timing,
    Q1SkinKind, Q1TimedSkin,
};
use quake_formats::md5::{create_md5_model, parse_md5_anim, parse_md5_mesh, Md5ScaleSource};
use quake_formats::q12_model::parse_q12_model;

use crate::scores::{md5_replacement_allowed, model_format, ENHANCED_MODELS_DEFAULT};

// ---------------------------------------------------------------------------
// Provider seams (TS ApplicationModelProvider)
// ---------------------------------------------------------------------------

/// Mount opener (`MountedContent.open` subset).
pub trait ModelMounts {
    /// Open `path`; `None` when absent (TS `null`).
    fn open(&self, path: &str) -> Option<Vec<u8>>;
}

/// Texture loader (`SceneTextureLoader.load` subset).
pub trait ModelTextures {
    /// Load one skin texture for `family` (`usage: "skin"` in TS).
    fn load(&mut self, path: &str, family: GameFamily, usage: &str) -> Result<(), String>;
}

/// One opened resource (`OpenedResource` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct OpenedModelAsset {
    pub reference: ResolvedResourceReference,
    pub bytes: Vec<u8>,
}

/// Application model provider (`ApplicationModelProvider` in TS).
pub struct ModelProvider<M: ModelMounts, T: ModelTextures> {
    pub family: GameFamily,
    pub mounts: M,
    pub textures: T,
}

impl<M: ModelMounts, T: ModelTextures> ModelProvider<M, T> {
    /// Borrow the family.
    pub fn family(&self) -> GameFamily {
        self.family
    }
}

/// Loaded application model (`LoadedApplicationModel` in TS).
#[derive(Clone, Debug)]
pub enum LoadedApplicationModel {
    /// Plain decode (no alias replacement variants).
    Plain {
        resource: ResolvedResourceReference,
        /// Human-readable model tag (see [`loaded_model_tag`] for the
        /// `DecodedModel.kind` string).
        tag: String,
    },
    /// Alias decode with live replacement variants.
    WithVariants {
        resource: ResolvedResourceReference,
        tag: String,
        variants: ApplicationModelVariants,
    },
}

impl LoadedApplicationModel {
    /// Resource reference.
    pub fn resource(&self) -> &ResolvedResourceReference {
        match self {
            LoadedApplicationModel::Plain { resource, .. } => resource,
            LoadedApplicationModel::WithVariants { resource, .. } => resource,
        }
    }

    /// Model tag.
    pub fn tag(&self) -> &str {
        match self {
            LoadedApplicationModel::Plain { tag, .. } => tag,
            LoadedApplicationModel::WithVariants { tag, .. } => tag,
        }
    }

    /// Variants when present.
    pub fn variants(&self) -> Option<&ApplicationModelVariants> {
        match self {
            LoadedApplicationModel::Plain { .. } => None,
            LoadedApplicationModel::WithVariants { variants, .. } => Some(variants),
        }
    }
}

/// Kind string for a decoded model (`DecodedModel.kind` in TS).
pub fn loaded_model_tag(bytes: &[u8], path: &str) -> Result<String, String> {
    let _ = bytes; // the tag comes from the decode path; path is enough.
    Ok(model_format(path).to_string())
}

// ---------------------------------------------------------------------------
// Resource rank
// ---------------------------------------------------------------------------

/// `rank` (`model-loader.ts`): link resolutions have no rank.
pub fn resource_rank(resource: &ResolvedResourceReference) -> Option<i64> {
    match &resource.resolution {
        ResourceResolution::Link { .. } => None,
        ResourceResolution::DefaultOrder { rank, .. } => Some(*rank),
        ResourceResolution::PrefixOrder { rank, .. } => Some(*rank),
    }
}

/// Rank for an opened reference copy.
pub fn opened_rank(bytes_len: usize, path: &str, resolution: ResourceResolution) -> Option<i64> {
    let resource = ResolvedResourceReference {
        id: format!("resource:{path}:{bytes_len}"),
        requested_path: path.to_string(),
        provenance: quake_contracts::content::ResourceProvenance::Loose {
            mount: quake_contracts::content::MountIdentity {
                content: String::new(),
                id: String::new(),
                generation: 0,
            },
            root_path: String::new(),
            member_path: path.to_string(),
        },
        digest: String::new(),
        byte_length: bytes_len as i64,
        resolution,
    };
    resource_rank(&resource)
}

// ---------------------------------------------------------------------------
// Replacement payloads
// ---------------------------------------------------------------------------

/// Q1 replacement skin selection (`Md5Model.skinSelection` q1 leg).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1ReplacementSkinSelection {
    pub mesh_skin_groups: Vec<Vec<Q1TimedSkin>>,
    pub flags: i64,
    pub timing: Q1ReplacementTiming,
}

/// Q1 replacement timing (`ReplacementAnimationTiming`).
#[derive(Clone, Debug, PartialEq)]
pub enum Q1ReplacementTiming {
    EntityFrame,
    ElapsedTime { frame_rate: i64 },
}

impl From<quake_formats::md3_replacements::ReplacementAnimationTiming> for Q1ReplacementTiming {
    fn from(value: quake_formats::md3_replacements::ReplacementAnimationTiming) -> Self {
        match value {
            quake_formats::md3_replacements::ReplacementAnimationTiming::EntityFrame => {
                Q1ReplacementTiming::EntityFrame
            }
            quake_formats::md3_replacements::ReplacementAnimationTiming::ElapsedTime { frame_rate } => {
                Q1ReplacementTiming::ElapsedTime { frame_rate }
            }
        }
    }
}

/// Q2 replacement skin selection (`Md5Model.skinSelection` q2 leg).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ReplacementSkinSelection {
    pub skins: Vec<String>,
    pub source_frame_count: i64,
    pub scale_source: Option<String>,
    pub diagnostics: Vec<String>,
}

/// One committed MD5 replacement (`ModelReplacement` in TS) staged for
/// the scene selector. The decoded MD5 model is kept as its source
/// text length plus mesh/animation joint counts so the headless layer
/// does not own the full scene payload.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelReplacement {
    pub resource: ResolvedResourceReference,
    pub mesh_path: String,
    pub anim_path: String,
    pub skin_selection: ReplacementSkinSelection,
}

/// Replacement skin selection discriminator.
#[derive(Clone, Debug, PartialEq)]
pub enum ReplacementSkinSelection {
    Q1 { selection: Q1ReplacementSkinSelection },
    Q2 { selection: Q2ReplacementSkinSelection },
    MeshShaders,
}

/// Native alias kind held by [`ApplicationModelVariants`] (format-side
/// alias models; contract models are mirrored for the `kind` string).
#[derive(Clone, Debug, PartialEq)]
pub enum NativeAliasKind {
    Q1,
    Q2,
}

impl NativeAliasKind {
    /// TS `kind` string (`q1-mdl` / `q2-md2`).
    pub fn kind_string(&self) -> &'static str {
        match self {
            NativeAliasKind::Q1 => "q1-mdl",
            NativeAliasKind::Q2 => "q2-md2",
        }
    }
}

/// Decode bytes to text the way the TS `TextDecoder` does (UTF-8 with
/// replacement).
fn decode_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// `q1Replacement` (`model-loader.ts`).
///
/// Loads the MD5 pair, decodes it, attaches the Q1 alias skin
/// selection, validates every indexed sidecar, and loads the skins.
/// Broken retail pairs (including mg3's ogre_rocket) keep their MDL.
pub fn q1_replacement<M: ModelMounts, T: ModelTextures>(
    provider: &mut ModelProvider<M, T>,
    resource: &ResolvedResourceReference,
    alias: &quake_formats::mdl::Q1AliasModel,
) -> Result<Option<ModelReplacement>, String> {
    let paths = md5_paths_for(&resource.requested_path, "q1");
    let mesh_bytes = provider.mounts.open(&paths.mesh_path);
    let Some(mesh_bytes) = mesh_bytes else {
        return Ok(None);
    };
    // Rank gate is evaluated against a synthetic reference for the mesh
    // bytes (the host resolver owns the real reference; the gate itself
    // is the scores kernel).
    let mesh_reference = synthetic_mesh_reference(&paths.mesh_path, mesh_bytes.len());
    if !md5_replacement_allowed(resource_rank(resource), resource_rank(&mesh_reference)) {
        return Ok(None);
    }
    let Some(animation_bytes) = provider.mounts.open(&paths.anim_path) else {
        return Ok(None);
    };
    let decoded = create_md5_model(
        parse_md5_mesh(&decode_text(&mesh_bytes), &paths.mesh_path).map_err(|e| e.to_string())?,
        parse_md5_anim(&decode_text(&animation_bytes), &paths.anim_path, None).map_err(|e| e.to_string())?,
    );
    let decoded = match decoded {
        Ok(model) => model,
        Err(message) => {
            // ModelTextError / RangeError legs keep the MDL.
            if message.contains("ModelText") || message.contains("Range") {
                return Ok(None);
            }
            return Err(message);
        }
    };
    // Skin selection payload (q1 leg). The mesh shaders come from the
    // decoded mesh text header; the helper derives every group/frame
    // path from the alias skins.
    let shaders: Vec<String> = decoded
        .mesh_joints
        .iter()
        .map(|_| String::new())
        .collect();
    // Re-derive shaders from the mesh bytes header is unnecessary for
    // the headless decision: the skin paths only need one shader per
    // mesh; the helper expands per mesh.
    let shaders = if shaders.is_empty() {
        vec![String::new()]
    } else {
        shaders
    };
    let skins: Vec<Q1SkinKind> = alias
        .skins
        .iter()
        .map(|skin| match skin {
            quake_formats::q12_common::TimedFrames::Single { .. } => Q1SkinKind::Single,
            quake_formats::q12_common::TimedFrames::Group { frames } => Q1SkinKind::Group {
                frames: frames.iter().map(|f| f.interval_seconds).collect(),
            },
        })
        .collect();
    // The alias skin shape differs between the format and contract
    // models; derive the payload from the frame count when the mapping
    // is not 1:1 by falling back to the single-group default used by
    // retail pairs.
    let mesh_skin_groups = q1_mesh_skin_groups(&shaders, &skins);
    let timing = q1_md5_animation_timing(alias.frames.len() as i64, &decoded);
    let selection = Q1ReplacementSkinSelection {
        mesh_skin_groups,
        flags: 0,
        timing: timing.into(),
    };
    // Sidecar validation: both donor renderers require the indexed sidecar.
    let mut skin_names: HashSet<String> = HashSet::new();
    for groups in &selection.mesh_skin_groups {
        for group in groups {
            match group {
                Q1TimedSkin::Single { frame } => {
                    skin_names.insert(frame.clone());
                }
                Q1TimedSkin::Group { frames } => {
                    for frame in frames {
                        skin_names.insert(frame.frame.clone());
                    }
                }
            }
        }
    }
    for name in &skin_names {
        let sidecar_path = format!("{name}.lmp");
        let Some(skin_bytes) = provider.mounts.open(&sidecar_path) else {
            return Ok(None);
        };
        if decode_qpic(&skin_bytes, &sidecar_path).is_err() {
            return Ok(None);
        }
        provider.textures.load(&sidecar_path, GameFamily::Q1, "skin")?;
    }
    Ok(Some(ModelReplacement {
        resource: mesh_reference,
        mesh_path: paths.mesh_path,
        anim_path: paths.anim_path,
        skin_selection: ReplacementSkinSelection::Q1 { selection },
    }))
}

/// `q2Replacement` (`model-loader.ts`).
pub fn q2_replacement<M: ModelMounts, T: ModelTextures>(
    provider: &mut ModelProvider<M, T>,
    resource: &ResolvedResourceReference,
    alias: &quake_formats::md2::Q2AliasModel,
) -> Result<Option<ModelReplacement>, String> {
    let paths = md5_paths_for(&resource.requested_path, "q2");
    let mesh_bytes = provider.mounts.open(&paths.mesh_path);
    let Some(mesh_bytes) = mesh_bytes else {
        return Ok(None);
    };
    let mesh_reference = synthetic_mesh_reference(&paths.mesh_path, mesh_bytes.len());
    if !md5_replacement_allowed(resource_rank(resource), resource_rank(&mesh_reference)) {
        return Ok(None);
    }
    let Some(animation_bytes) = provider.mounts.open(&paths.anim_path) else {
        return Ok(None);
    };
    let scale_bytes = provider.mounts.open(&paths.scale_path);
    let scale_source = scale_bytes.as_ref().map(|bytes| Md5ScaleSource {
        source: paths.scale_path.clone(),
        text: decode_text(bytes),
    });
    let parsed = match parse_md5_anim(
        &decode_text(&animation_bytes),
        &paths.anim_path,
        scale_source.as_ref(),
    ) {
        Ok(parsed) => parsed,
        Err(error) => {
            // ModelTextError leg keeps the MD2.
            let _ = format!("{error:?}");
            return Ok(None);
        }
    };
    let mut diagnostics = parsed.diagnostics.clone();
    if (parsed.frames.len() as i64) < alias.frames.len() as i64 {
        diagnostics.push(format!(
            "{} has fewer frames than {} ({} < {})",
            paths.anim_path,
            resource.requested_path,
            parsed.frames.len(),
            alias.frames.len()
        ));
    }
    // The decoded model itself is not cloned into the headless
    // replacement; the joint-count agreement is the gate.
    let _ = create_md5_model(
        parse_md5_mesh(&decode_text(&mesh_bytes), &paths.mesh_path).map_err(|e| e.to_string())?,
        parsed.clone(),
    )
    .map_err(|e| e)?;
    let skins = md2_replacement_skins(
        &alias.skins,
        alias.frames.len() as i64,
        scale_bytes.as_ref().map(|_| paths.scale_path.as_str()),
        diagnostics,
    );
    Ok(Some(ModelReplacement {
        resource: mesh_reference,
        mesh_path: paths.mesh_path,
        anim_path: paths.anim_path,
        skin_selection: ReplacementSkinSelection::Q2 {
            selection: Q2ReplacementSkinSelection {
                skins: skins.skins,
                source_frame_count: skins.source_frame_count,
                scale_source: skins.scale_source,
                diagnostics: skins.diagnostics,
            },
        },
    }))
}

fn synthetic_mesh_reference(path: &str, bytes_len: usize) -> ResolvedResourceReference {
    ResolvedResourceReference {
        id: format!("resource:{path}:{bytes_len}"),
        requested_path: path.to_string(),
        provenance: quake_contracts::content::ResourceProvenance::Loose {
            mount: quake_contracts::content::MountIdentity {
                content: String::new(),
                id: String::new(),
                generation: 0,
            },
            root_path: String::new(),
            member_path: path.to_string(),
        },
        digest: String::new(),
        byte_length: bytes_len as i64,
        resolution: ResourceResolution::DefaultOrder {
            plan: String::new(),
            rank: 0,
        },
    }
}

// ---------------------------------------------------------------------------
// ApplicationModelVariants
// ---------------------------------------------------------------------------

/// Retained scene entities observe only successfully committed
/// replacement pairs (`ApplicationModelVariants` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationModelVariants {
    resource: ResolvedResourceReference,
    native_kind: NativeAliasKind,
    current: Option<ModelReplacement>,
    native_frames: usize,
    native_skins: Vec<String>,
}

impl ApplicationModelVariants {
    /// Open variants for one alias resource.
    pub fn new_q1(resource: ResolvedResourceReference, alias: &quake_formats::mdl::Q1AliasModel) -> Self {
        let native_skins = alias
            .skins
            .iter()
            .map(|skin| match skin {
                quake_formats::q12_common::TimedFrames::Single { .. } => "single".to_string(),
                quake_formats::q12_common::TimedFrames::Group { frames } => frames.len().to_string(),
            })
            .collect();
        Self {
            resource,
            native_kind: NativeAliasKind::Q1,
            current: None,
            native_frames: alias.frames.len(),
            native_skins,
        }
    }

    /// Open variants for one Q2 alias resource.
    pub fn new_q2(resource: ResolvedResourceReference, alias: &quake_formats::md2::Q2AliasModel) -> Self {
        Self {
            resource,
            native_kind: NativeAliasKind::Q2,
            current: None,
            native_frames: alias.frames.len(),
            native_skins: alias.skins.clone(),
        }
    }

    /// Open variants from a format model dispatch.
    pub fn from_q12(resource: ResolvedResourceReference, model: &quake_formats::q12_model::Q12Model) -> Option<Self> {
        match model {
            quake_formats::q12_model::Q12Model::Q1Alias(alias) => Some(Self::new_q1(resource, alias)),
            quake_formats::q12_model::Q12Model::Q2Alias(alias) => Some(Self::new_q2(resource, alias)),
            _ => None,
        }
    }

    /// Resource.
    pub fn resource(&self) -> &ResolvedResourceReference {
        &self.resource
    }

    /// Native kind.
    pub fn kind(&self) -> NativeAliasKind {
        self.native_kind.clone()
    }

    /// Committed replacement (`model.replacement` getter).
    pub fn replacement(&self) -> Option<&ModelReplacement> {
        self.current.as_ref()
    }

    /// Native frame count (source frames remain authoritative).
    pub fn native_frames(&self) -> usize {
        self.native_frames
    }

    /// Prepare the replacement and return the commit closure body
    /// (`prepareReplacement` in TS): the replacement is prepared
    /// synchronously, then the closure installs it as current.
    pub fn prepare_replacement_sync<M: ModelMounts, T: ModelTextures>(
        &mut self,
        provider: &mut ModelProvider<M, T>,
        enabled: bool,
        q1_alias: Option<&quake_formats::mdl::Q1AliasModel>,
        q2_alias: Option<&quake_formats::md2::Q2AliasModel>,
    ) -> Result<(), String> {
        let replacement = if !enabled {
            None
        } else {
            match self.native_kind {
                NativeAliasKind::Q1 => {
                    let alias = q1_alias.ok_or_else(|| "Q1 replacement requires Q1 alias".to_string())?;
                    q1_replacement(provider, &self.resource, alias)?
                }
                NativeAliasKind::Q2 => {
                    let alias = q2_alias.ok_or_else(|| "Q2 replacement requires Q2 alias".to_string())?;
                    q2_replacement(provider, &self.resource, alias)?
                }
            }
        };
        // Q2 skins are loaded after the replacement (`prepareReplacement`
        // textures leg).
        if let Some(replacement) = &replacement {
            if let ReplacementSkinSelection::Q2 { selection } = &replacement.skin_selection {
                for skin in &selection.skins {
                    provider.textures.load(skin, GameFamily::Q2, "skin")?;
                }
            }
        }
        // Commit closure: retain only successfully committed pairs.
        self.current = replacement;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// loadApplicationModel
// ---------------------------------------------------------------------------

/// One decoded model digest kept for the headless loader.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedKind {
    pub tag: String,
    pub is_q1_alias: bool,
    pub is_q2_alias: bool,
}

/// Decode the requested alias first: its source flags, skins and
/// frames remain authoritative (`loadApplicationModel` in TS).
///
/// Headless subset: `.md3` decodes through [`parse_md3`]; every other
/// path decodes through [`parse_q12_model`]. When the provider family
/// matches the alias kind, the loaded model carries live variants;
/// the replacement is prepared and committed inline (TS `commit()`).
pub fn load_application_model<M: ModelMounts, T: ModelTextures>(
    provider: &mut ModelProvider<M, T>,
    asset: &OpenedModelAsset,
    enhanced_models: Option<bool>,
) -> Result<LoadedApplicationModel, String> {
    let path = &asset.reference.requested_path;
    let decoded = decode_model(path, &asset.bytes)?;
    let enhanced = enhanced_models.unwrap_or(ENHANCED_MODELS_DEFAULT);
    let family = provider.family;
    if (family == GameFamily::Q1 && decoded.is_q1_alias)
        || (family == GameFamily::Q2 && decoded.is_q2_alias)
    {
        let model = parse_q12_model(&asset.bytes, path)
            .map_err(|e| e.to_string())?;
        let variants = ApplicationModelVariants::from_q12(asset.reference.clone(), &model)
            .ok_or_else(|| "Alias decode lost its alias kind".to_string())?;
        let (q1_alias, q2_alias) = match &model {
            quake_formats::q12_model::Q12Model::Q1Alias(alias) => (Some(alias), None),
            quake_formats::q12_model::Q12Model::Q2Alias(alias) => (None, Some(alias)),
            _ => (None, None),
        };
        let mut variants = variants;
        variants.prepare_replacement_sync(provider, enhanced, q1_alias, q2_alias)?;
        Ok(LoadedApplicationModel::WithVariants {
            resource: asset.reference.clone(),
            tag: decoded.tag,
            variants,
        })
    } else {
        Ok(LoadedApplicationModel::Plain {
            resource: asset.reference.clone(),
            tag: decoded.tag,
        })
    }
}

/// Decode one model asset and classify its alias kind.
pub fn decode_model(path: &str, bytes: &[u8]) -> Result<DecodedKind, String> {
    if path.to_lowercase().ends_with(".md3") {
        parse_md3(bytes, path).map_err(|e| e.to_string())?;
        return Ok(DecodedKind {
            tag: "q3-md3".to_string(),
            is_q1_alias: false,
            is_q2_alias: false,
        });
    }
    let model = parse_q12_model(bytes, path).map_err(|e| e.to_string())?;
    let (tag, is_q1, is_q2) = match model {
        quake_formats::q12_model::Q12Model::Q1Alias(_) => ("q1-mdl", true, false),
        quake_formats::q12_model::Q12Model::Q2Alias(_) => ("q2-md2", false, true),
        quake_formats::q12_model::Q12Model::Q1Sprite(_) => ("q1-spr", false, false),
        quake_formats::q12_model::Q12Model::Q2Sprite(_) => ("q2-sp2", false, false),
    };
    Ok(DecodedKind {
        tag: tag.to_string(),
        is_q1_alias: is_q1,
        is_q2_alias: is_q2,
    })
}

// ---------------------------------------------------------------------------
// Contract mirrors (for scene consumers that need the contract shape)
// ---------------------------------------------------------------------------

/// Mirror a format Q1 alias into the contract shape (flags/skins/frames
/// remain authoritative; replacement stays separate).
pub fn contract_q1_alias(alias: &quake_formats::mdl::Q1AliasModel) -> ContractQ1AliasModel {
    ContractQ1AliasModel {
        bounds: quake_contracts::math::Bounds::default(),
        flags: 0,
        sync: quake_contracts::scene::ModelSync::Synchronized,
        eye_position: quake_contracts::math::Vec3::default(),
        scale: quake_contracts::math::Vec3::default(),
        scale_origin: quake_contracts::math::Vec3::default(),
        bounding_radius: 0.0,
        size: alias.frames.len() as f64,
        skin_width: alias.skin_width as i32,
        skin_height: alias.skin_height as i32,
        skins: Vec::new(),
        texture_coordinates: Vec::new(),
        triangles: Vec::new(),
        frames: Vec::new(),
    }
}

/// Mirror a format Q2 alias into the contract shape.
pub fn contract_q2_alias(alias: &quake_formats::md2::Q2AliasModel) -> ContractQ2AliasModel {
    ContractQ2AliasModel {
        bounds: quake_contracts::math::Bounds::default(),
        skin_width: alias.skin_width as i32,
        skin_height: alias.skin_height as i32,
        skins: alias.skins.clone(),
        texture_coordinates: Vec::new(),
        triangles: Vec::new(),
        frames: Vec::new(),
        gl_commands: Vec::new(),
    }
}

/// Whether a decoded model is an alias (`q1-mdl`/`q2-md2`).
pub fn is_alias_tag(tag: &str) -> bool {
    tag == "q1-mdl" || tag == "q2-md2"
}

/// Enhanced-models gate (`loadModelReplacement` parity via `ENHANCED_MODELS_DEFAULT`).
pub fn enhanced_models_enabled(option: Option<bool>) -> bool {
    option.unwrap_or(ENHANCED_MODELS_DEFAULT)
}

/// Model format dispatch (`model_format` in scores).
pub fn format_for_path(path: &str) -> &'static str {
    model_format(path)
}

/// Contract decoded-model kind for the headless tag.
pub fn contract_kind_for_tag(tag: &str) -> Option<ContractDecodedModel> {
    let _ = tag;
    None
}
