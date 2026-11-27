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
//! payloads, MD5 text decoding, MD3 scene reshape) are reused from
//! `quake-formats` (`md3_replacements`, `md5`, `q12_model`, `md3`,
//! `md3_scene`, `indexed`); the mount/texture I/O stays behind the
//! [`ModelMounts`] / [`ModelTextures`] seams (TS `MountedContent.open` /
//! `SceneTextureLoader.load`).
//!
//! Replacement preparation is two-phase, like TS `prepareReplacement`:
//! [`ApplicationModelVariants::prepare_replacement`] loads the pair and
//! its skins without touching the committed slot, and
//! [`ApplicationModelVariants::commit_prepared`] installs it (the TS
//! commit closure). Callers that stage several models (TS
//! `prepareImageRefresh`) commit only after every prepare succeeded.

use std::collections::HashSet;

use quake_contracts::content::{
    GameFamily, ResolvedResourceReference, ResolvedResourceReferenceStripped, ResourceResolution,
};
use quake_contracts::scene::{
    DecodedModel as ContractDecodedModel, Q1AliasModel as ContractQ1AliasModel,
    Q2AliasModel as ContractQ2AliasModel,
};
use quake_formats::indexed::decode_qpic;
use quake_formats::md3::parse_md3;
use quake_formats::md3_replacements::{
    md2_replacement_skins, md5_paths_for, q1_md5_animation_timing, q1_mesh_skin_groups, Q1SkinKind,
    Q1TimedSkin,
};
use quake_formats::md3_scene::{to_scene_md3, DecodedSceneMd3};
use quake_formats::md5::{
    create_md5_model, parse_md5_anim, parse_md5_mesh, DecodedMd5Model, Md5Mesh, Md5ScaleSource,
};
use quake_formats::q12_model::parse_q12_model;

use crate::scores::{md5_replacement_allowed, model_format, ENHANCED_MODELS_DEFAULT};

// ---------------------------------------------------------------------------
// Provider seams (TS ApplicationModelProvider)
// ---------------------------------------------------------------------------

/// One opened resource (`OpenedResource` in TS): the resolved reference
/// (whose resolution rank gates MD5 replacement) plus its bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenedModelAsset {
    pub reference: ResolvedResourceReference,
    pub bytes: Vec<u8>,
}

/// Mount opener (`MountedContent.open` subset).
pub trait ModelMounts {
    /// Open `path`; `None` when absent (TS `null`).
    fn open(&self, path: &str) -> Option<OpenedModelAsset>;
}

/// Texture loader (`SceneTextureLoader.load` subset).
pub trait ModelTextures {
    /// Load one skin texture for `family` (`usage: "skin"` in TS).
    fn load(&mut self, path: &str, family: GameFamily, usage: &str) -> Result<(), String>;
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

// ---------------------------------------------------------------------------
// Decoded application model (TS DecodedModel, format-side payloads)
// ---------------------------------------------------------------------------

/// One decoded model payload (`DecodedModel` in TS). Format-crate
/// payloads are retained whole; [`contract_decoded_model`] reshapes one
/// loaded model into the contract scene shape on demand.
#[derive(Clone, Debug, PartialEq)]
pub enum ApplicationDecodedModel {
    Q1Alias(quake_formats::mdl::Q1AliasModel),
    Q2Alias(quake_formats::md2::Q2AliasModel),
    Q1Sprite(quake_formats::sprite::Q1SpriteModel),
    Q2Sprite(quake_formats::sprite::Q2SpriteModel),
    Q3Md3(DecodedSceneMd3),
}

impl ApplicationDecodedModel {
    /// TS `DecodedModel.kind` string.
    pub fn kind(&self) -> &'static str {
        match self {
            ApplicationDecodedModel::Q1Alias(_) => "q1-mdl",
            ApplicationDecodedModel::Q2Alias(_) => "q2-md2",
            ApplicationDecodedModel::Q1Sprite(_) => "q1-spr",
            ApplicationDecodedModel::Q2Sprite(_) => "q2-sp2",
            ApplicationDecodedModel::Q3Md3(_) => "q3-md3",
        }
    }

    fn from_q12(model: quake_formats::q12_model::Q12Model) -> Self {
        match model {
            quake_formats::q12_model::Q12Model::Q1Alias(alias) => {
                ApplicationDecodedModel::Q1Alias(alias)
            }
            quake_formats::q12_model::Q12Model::Q2Alias(alias) => {
                ApplicationDecodedModel::Q2Alias(alias)
            }
            quake_formats::q12_model::Q12Model::Q1Sprite(sprite) => {
                ApplicationDecodedModel::Q1Sprite(sprite)
            }
            quake_formats::q12_model::Q12Model::Q2Sprite(sprite) => {
                ApplicationDecodedModel::Q2Sprite(sprite)
            }
        }
    }
}

/// Decode `.md3` through the scene reshape, everything else through the
/// Q1/Q2 model dispatch (the `loadApplicationModel` decode leg).
pub fn decode_application_model(
    path: &str,
    bytes: &[u8],
) -> Result<ApplicationDecodedModel, String> {
    if path.to_lowercase().ends_with(".md3") {
        let parsed = parse_md3(bytes, path).map_err(|e| e.to_string())?;
        let source_model = quake_formats::md3::Md3Model {
            name: parsed.name,
            flags: parsed.flags,
            skin_count: parsed.skin_count,
            frames: parsed.frames,
            tags: parsed.tags,
            surfaces: parsed.surfaces,
        };
        return Ok(ApplicationDecodedModel::Q3Md3(to_scene_md3(&source_model)));
    }
    let model = parse_q12_model(bytes, path).map_err(|e| e.to_string())?;
    Ok(ApplicationDecodedModel::from_q12(model))
}

// ---------------------------------------------------------------------------
// Loaded application model
// ---------------------------------------------------------------------------

/// Loaded application model (`LoadedApplicationModel` in TS).
#[derive(Clone, Debug)]
pub enum LoadedApplicationModel {
    /// Plain decode (no alias replacement variants).
    Plain {
        resource: ResolvedResourceReference,
        model: ApplicationDecodedModel,
    },
    /// Alias decode with live replacement variants. `model` is the
    /// authoritative native alias (TS `variants.model` spread); the
    /// committed replacement is observed through
    /// [`ApplicationModelVariants::replacement`] (TS `model.replacement`
    /// getter).
    WithVariants {
        resource: ResolvedResourceReference,
        model: ApplicationDecodedModel,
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

    /// Decoded model payload.
    pub fn model(&self) -> &ApplicationDecodedModel {
        match self {
            LoadedApplicationModel::Plain { model, .. } => model,
            LoadedApplicationModel::WithVariants { model, .. } => model,
        }
    }

    /// Model tag (TS `DecodedModel.kind`).
    pub fn tag(&self) -> &'static str {
        self.model().kind()
    }

    /// Variants when present.
    pub fn variants(&self) -> Option<&ApplicationModelVariants> {
        match self {
            LoadedApplicationModel::Plain { .. } => None,
            LoadedApplicationModel::WithVariants { variants, .. } => Some(variants),
        }
    }

    /// Mutable variants when present.
    pub fn variants_mut(&mut self) -> Option<&mut ApplicationModelVariants> {
        match self {
            LoadedApplicationModel::Plain { .. } => None,
            LoadedApplicationModel::WithVariants { variants, .. } => Some(variants),
        }
    }
}

/// Kind string for a decoded model (`DecodedModel.kind` in TS), derived
/// from the decoded bytes, not the path.
pub fn loaded_model_tag(bytes: &[u8], path: &str) -> Result<String, String> {
    Ok(decode_application_model(path, bytes)?.kind().to_string())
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
            quake_formats::md3_replacements::ReplacementAnimationTiming::ElapsedTime {
                frame_rate,
            } => Q1ReplacementTiming::ElapsedTime { frame_rate },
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

/// Replacement skin selection discriminator (`Md5Model.skinSelection`).
#[derive(Clone, Debug, PartialEq)]
pub enum ReplacementSkinSelection {
    Q1 {
        selection: Q1ReplacementSkinSelection,
    },
    Q2 {
        selection: Q2ReplacementSkinSelection,
    },
    MeshShaders,
}

impl ReplacementSkinSelection {
    /// TS `skinSelection.kind` string.
    pub fn kind(&self) -> &'static str {
        match self {
            ReplacementSkinSelection::Q1 { .. } => "q1-mdl-replacement",
            ReplacementSkinSelection::Q2 { .. } => "q2-md2-replacement",
            ReplacementSkinSelection::MeshShaders => "mesh-shaders",
        }
    }
}

/// One MD5 replacement pair (`ModelReplacement` in TS): the mesh
/// resource reference plus the decoded MD5 model. The parsed mesh list
/// (shaders/vertices/weights) is retained beside the decoded model
/// because the format-side [`DecodedMd5Model`] carries joints and
/// animation only (TS `Md5Model.meshes`).
#[derive(Clone, Debug, PartialEq)]
pub struct ModelReplacement {
    pub resource: ResolvedResourceReference,
    pub mesh_path: String,
    pub anim_path: String,
    pub model: DecodedMd5Model,
    pub meshes: Vec<Md5Mesh>,
    pub skin_selection: ReplacementSkinSelection,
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
/// Broken retail pairs (including mg3's ogre_rocket) keep their MDL:
/// `ModelTextError` parses and the joint-count `RangeError` from
/// `createMd5Model` return `None`.
pub fn q1_replacement<M: ModelMounts, T: ModelTextures>(
    provider: &mut ModelProvider<M, T>,
    resource: &ResolvedResourceReference,
    alias: &quake_formats::mdl::Q1AliasModel,
) -> Result<Option<ModelReplacement>, String> {
    let paths = md5_paths_for(&resource.requested_path, "q1");
    let Some(mesh) = provider.mounts.open(&paths.mesh_path) else {
        return Ok(None);
    };
    if !md5_replacement_allowed(resource_rank(resource), resource_rank(&mesh.reference)) {
        return Ok(None);
    }
    let Some(animation) = provider.mounts.open(&paths.anim_path) else {
        return Ok(None);
    };
    // ModelTextError legs keep the MDL.
    let Ok(mesh_file) = parse_md5_mesh(&decode_text(&mesh.bytes), &paths.mesh_path) else {
        return Ok(None);
    };
    let Ok(parsed_anim) = parse_md5_anim(&decode_text(&animation.bytes), &paths.anim_path, None)
    else {
        return Ok(None);
    };
    let shaders: Vec<String> = mesh_file
        .meshes
        .iter()
        .map(|mesh| mesh.shader.clone())
        .collect();
    let meshes = mesh_file.meshes.clone();
    // RangeError leg (mesh/animation joint counts differ) keeps the MDL.
    let Ok(decoded) = create_md5_model(mesh_file, parsed_anim) else {
        return Ok(None);
    };
    // q1ReplacementSkinSelection: per-mesh groups from mesh shaders and
    // alias skins, alias flags, animation timing from frame counts.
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
    let selection = Q1ReplacementSkinSelection {
        mesh_skin_groups: q1_mesh_skin_groups(&shaders, &skins),
        flags: alias.flags,
        timing: q1_md5_animation_timing(alias.frames.len() as i64, &decoded).into(),
    };
    // Sidecar validation: both donor renderers require the indexed
    // sidecar before attaching a pair. Skin names dedup in first-seen
    // order (TS Set iteration order over meshSkinGroups).
    let mut seen: HashSet<String> = HashSet::new();
    let mut skin_names: Vec<String> = Vec::new();
    for groups in &selection.mesh_skin_groups {
        for group in groups {
            match group {
                Q1TimedSkin::Single { frame } => {
                    if seen.insert(frame.clone()) {
                        skin_names.push(frame.clone());
                    }
                }
                Q1TimedSkin::Group { frames } => {
                    for frame in frames {
                        if seen.insert(frame.frame.clone()) {
                            skin_names.push(frame.frame.clone());
                        }
                    }
                }
            }
        }
    }
    for name in &skin_names {
        let sidecar_path = format!("{name}.lmp");
        let Some(skin) = provider.mounts.open(&sidecar_path) else {
            return Ok(None);
        };
        // BinaryError leg keeps the MDL (decode_qpic only fails that way).
        if decode_qpic(&skin.bytes, &sidecar_path).is_err() {
            return Ok(None);
        }
        provider
            .textures
            .load(&sidecar_path, GameFamily::Q1, "skin")?;
    }
    Ok(Some(ModelReplacement {
        resource: mesh.reference,
        mesh_path: paths.mesh_path,
        anim_path: paths.anim_path,
        model: decoded,
        meshes,
        skin_selection: ReplacementSkinSelection::Q1 { selection },
    }))
}

/// `q2Replacement` (`model-loader.ts`).
///
/// `ModelTextError` parses (mesh, animation, optional scale) and the
/// joint-count `RangeError` keep the MD2.
pub fn q2_replacement<M: ModelMounts, T: ModelTextures>(
    provider: &mut ModelProvider<M, T>,
    resource: &ResolvedResourceReference,
    alias: &quake_formats::md2::Q2AliasModel,
) -> Result<Option<ModelReplacement>, String> {
    let paths = md5_paths_for(&resource.requested_path, "q2");
    let Some(mesh) = provider.mounts.open(&paths.mesh_path) else {
        return Ok(None);
    };
    if !md5_replacement_allowed(resource_rank(resource), resource_rank(&mesh.reference)) {
        return Ok(None);
    }
    let Some(animation) = provider.mounts.open(&paths.anim_path) else {
        return Ok(None);
    };
    let scale = provider.mounts.open(&paths.scale_path);
    let scale_source = scale.as_ref().map(|opened| Md5ScaleSource {
        source: paths.scale_path.clone(),
        text: decode_text(&opened.bytes),
    });
    let Ok(parsed) = parse_md5_anim(
        &decode_text(&animation.bytes),
        &paths.anim_path,
        scale_source.as_ref(),
    ) else {
        return Ok(None);
    };
    let mut diagnostics = parsed.diagnostics.clone();
    if parsed.frames.len() < alias.frames.len() {
        diagnostics.push(format!(
            "{} has fewer frames than {} ({} < {})",
            paths.anim_path,
            resource.requested_path,
            parsed.frames.len(),
            alias.frames.len()
        ));
    }
    let Ok(mesh_file) = parse_md5_mesh(&decode_text(&mesh.bytes), &paths.mesh_path) else {
        return Ok(None);
    };
    let meshes = mesh_file.meshes.clone();
    let Ok(decoded) = create_md5_model(mesh_file, parsed) else {
        return Ok(None);
    };
    let skins = md2_replacement_skins(
        &alias.skins,
        alias.frames.len() as i64,
        scale.as_ref().map(|_| paths.scale_path.as_str()),
        diagnostics,
    );
    Ok(Some(ModelReplacement {
        resource: mesh.reference,
        mesh_path: paths.mesh_path,
        anim_path: paths.anim_path,
        model: decoded,
        meshes,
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

// ---------------------------------------------------------------------------
// ApplicationModelVariants
// ---------------------------------------------------------------------------

/// Native alias kind held by [`ApplicationModelVariants`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// The authoritative native alias retained by the variants (TS
/// `native`): its source flags, skins and frames drive replacement
/// preparation.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeAlias {
    Q1(quake_formats::mdl::Q1AliasModel),
    Q2(quake_formats::md2::Q2AliasModel),
}

impl NativeAlias {
    /// Alias kind.
    pub fn kind(&self) -> NativeAliasKind {
        match self {
            NativeAlias::Q1(_) => NativeAliasKind::Q1,
            NativeAlias::Q2(_) => NativeAliasKind::Q2,
        }
    }

    /// Native frame-set count.
    pub fn frame_count(&self) -> usize {
        match self {
            NativeAlias::Q1(alias) => alias.frames.len(),
            NativeAlias::Q2(alias) => alias.frames.len(),
        }
    }
}

/// A prepared replacement pair awaiting commit (the value behind the
/// TS `prepareReplacement` commit closure). Dropping it without
/// committing leaves the previously committed pair observable.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedModelReplacement {
    replacement: Option<ModelReplacement>,
}

impl PreparedModelReplacement {
    /// The staged replacement, when one was prepared.
    pub fn replacement(&self) -> Option<&ModelReplacement> {
        self.replacement.as_ref()
    }
}

/// Retained scene entities observe only successfully committed
/// replacement pairs (`ApplicationModelVariants` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationModelVariants {
    resource: ResolvedResourceReference,
    native: NativeAlias,
    current: Option<ModelReplacement>,
}

impl ApplicationModelVariants {
    /// Open variants for one Q1 alias resource.
    pub fn new_q1(
        resource: ResolvedResourceReference,
        alias: &quake_formats::mdl::Q1AliasModel,
    ) -> Self {
        Self {
            resource,
            native: NativeAlias::Q1(alias.clone()),
            current: None,
        }
    }

    /// Open variants for one Q2 alias resource.
    pub fn new_q2(
        resource: ResolvedResourceReference,
        alias: &quake_formats::md2::Q2AliasModel,
    ) -> Self {
        Self {
            resource,
            native: NativeAlias::Q2(alias.clone()),
            current: None,
        }
    }

    /// Open variants from a decoded model; `None` for non-alias models.
    pub fn from_decoded(
        resource: ResolvedResourceReference,
        model: &ApplicationDecodedModel,
    ) -> Option<Self> {
        match model {
            ApplicationDecodedModel::Q1Alias(alias) => Some(Self::new_q1(resource, alias)),
            ApplicationDecodedModel::Q2Alias(alias) => Some(Self::new_q2(resource, alias)),
            _ => None,
        }
    }

    /// Open variants from a format model dispatch.
    pub fn from_q12(
        resource: ResolvedResourceReference,
        model: &quake_formats::q12_model::Q12Model,
    ) -> Option<Self> {
        match model {
            quake_formats::q12_model::Q12Model::Q1Alias(alias) => {
                Some(Self::new_q1(resource, alias))
            }
            quake_formats::q12_model::Q12Model::Q2Alias(alias) => {
                Some(Self::new_q2(resource, alias))
            }
            _ => None,
        }
    }

    /// Resource.
    pub fn resource(&self) -> &ResolvedResourceReference {
        &self.resource
    }

    /// Native kind.
    pub fn kind(&self) -> NativeAliasKind {
        self.native.kind()
    }

    /// The authoritative native alias.
    pub fn native(&self) -> &NativeAlias {
        &self.native
    }

    /// Committed replacement (`model.replacement` getter).
    pub fn replacement(&self) -> Option<&ModelReplacement> {
        self.current.as_ref()
    }

    /// Native frame count (source frames remain authoritative).
    pub fn native_frames(&self) -> usize {
        self.native.frame_count()
    }

    /// Prepare the replacement pair without committing it
    /// (`prepareReplacement` in TS). Q2 skins load during preparation;
    /// the committed slot changes only in [`Self::commit_prepared`].
    pub fn prepare_replacement<M: ModelMounts, T: ModelTextures>(
        &self,
        provider: &mut ModelProvider<M, T>,
        enabled: bool,
    ) -> Result<PreparedModelReplacement, String> {
        let replacement = if !enabled {
            None
        } else {
            match &self.native {
                NativeAlias::Q1(alias) => q1_replacement(provider, &self.resource, alias)?,
                NativeAlias::Q2(alias) => q2_replacement(provider, &self.resource, alias)?,
            }
        };
        if let Some(replacement) = &replacement {
            if let ReplacementSkinSelection::Q2 { selection } = &replacement.skin_selection {
                for skin in &selection.skins {
                    provider.textures.load(skin, GameFamily::Q2, "skin")?;
                }
            }
        }
        Ok(PreparedModelReplacement { replacement })
    }

    /// Install a prepared pair as the committed replacement (the TS
    /// commit closure body).
    pub fn commit_prepared(&mut self, prepared: PreparedModelReplacement) {
        self.current = prepared.replacement;
    }

    /// Prepare and commit in one step (the `loadApplicationModel` path).
    pub fn prepare_replacement_sync<M: ModelMounts, T: ModelTextures>(
        &mut self,
        provider: &mut ModelProvider<M, T>,
        enabled: bool,
    ) -> Result<(), String> {
        let prepared = self.prepare_replacement(provider, enabled)?;
        self.commit_prepared(prepared);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// loadApplicationModel
// ---------------------------------------------------------------------------

/// One decoded model digest (kind classification only).
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedKind {
    pub tag: String,
    pub is_q1_alias: bool,
    pub is_q2_alias: bool,
}

/// Decode the requested alias first: its source flags, skins and
/// frames remain authoritative (`loadApplicationModel` in TS).
///
/// `.md3` decodes through the scene reshape; every other path decodes
/// through [`parse_q12_model`]. When the provider family matches the
/// alias kind, the loaded model carries live variants and the
/// replacement is prepared and committed inline (TS `commit()`),
/// gated by `enhanced_models !== false`.
pub fn load_application_model<M: ModelMounts, T: ModelTextures>(
    provider: &mut ModelProvider<M, T>,
    asset: &OpenedModelAsset,
    enhanced_models: Option<bool>,
) -> Result<LoadedApplicationModel, String> {
    let path = &asset.reference.requested_path;
    let model = decode_application_model(path, &asset.bytes)?;
    let family = provider.family;
    let matches_alias = (family == GameFamily::Q1
        && matches!(model, ApplicationDecodedModel::Q1Alias(_)))
        || (family == GameFamily::Q2 && matches!(model, ApplicationDecodedModel::Q2Alias(_)));
    if matches_alias {
        let mut variants = ApplicationModelVariants::from_decoded(asset.reference.clone(), &model)
            .ok_or_else(|| "Alias decode lost its alias kind".to_string())?;
        variants.prepare_replacement_sync(provider, enhanced_models_enabled(enhanced_models))?;
        Ok(LoadedApplicationModel::WithVariants {
            resource: asset.reference.clone(),
            model,
            variants,
        })
    } else {
        Ok(LoadedApplicationModel::Plain {
            resource: asset.reference.clone(),
            model,
        })
    }
}

/// Decode one model asset and classify its alias kind.
pub fn decode_model(path: &str, bytes: &[u8]) -> Result<DecodedKind, String> {
    let model = decode_application_model(path, bytes)?;
    Ok(DecodedKind {
        is_q1_alias: matches!(model, ApplicationDecodedModel::Q1Alias(_)),
        is_q2_alias: matches!(model, ApplicationDecodedModel::Q2Alias(_)),
        tag: model.kind().to_string(),
    })
}

/// Whether a decoded model is an alias (`q1-mdl`/`q2-md2`).
pub fn is_alias_tag(tag: &str) -> bool {
    tag == "q1-mdl" || tag == "q2-md2"
}

/// Enhanced-models gate (`options.enhancedModels !== false`; the
/// scores default is `true`).
pub fn enhanced_models_enabled(option: Option<bool>) -> bool {
    option.unwrap_or(ENHANCED_MODELS_DEFAULT)
}

/// Model format dispatch (`model_format` in scores).
pub fn format_for_path(path: &str) -> &'static str {
    model_format(path)
}

// ---------------------------------------------------------------------------
// Contract reshapes (format payloads -> contracts/scene.ts shapes)
// ---------------------------------------------------------------------------

use quake_contracts::math::{Axis, Bounds, Vec2, Vec3, Vec4};
use quake_contracts::scene::{
    AliasTexCoord, IndexRange, Md5Frame, Md5Joint, Md5Mesh as ContractMd5Mesh, Md5MeshVertex,
    Md5MeshWeight, Md5Model as ContractMd5Model, Md5SkinSelection, Md5SkinTiming,
    ModelReplacement as ContractModelReplacement, ModelSync, ModelTag,
    ModelVertex as ContractModelVertex, PackedAliasVertex as ContractPackedVertex,
    Q1AliasFrame as ContractQ1AliasFrame, Q1AliasFrameSet as ContractQ1AliasFrameSet,
    Q1AliasTriangle, Q1SpriteModel as ContractQ1SpriteModel, Q2AliasFrame as ContractQ2AliasFrame,
    Q2AliasTriangle, Q2SpriteFrame as ContractQ2SpriteFrame,
    Q2SpriteModel as ContractQ2SpriteModel, Q3MeshFrameHeader, Q3MeshModel, Q3MeshSurface,
    SkeletonJointPose as ContractPose, SpriteFrame as ContractSpriteFrame, SpriteModel,
    TimedFrameEntry, TimedFrames as ContractTimedFrames,
};

fn contract_vec3(value: quake_formats::quaternion::Vec3f64) -> Vec3 {
    Vec3 {
        x: value.x as f32,
        y: value.y as f32,
        z: value.z as f32,
    }
}

fn contract_bounds(bounds: quake_formats::q12_common::BoundsF64) -> Bounds {
    Bounds {
        min: contract_vec3(bounds.min),
        max: contract_vec3(bounds.max),
    }
}

fn contract_sync(sync: quake_formats::q12_common::SyncType) -> ModelSync {
    match sync {
        quake_formats::q12_common::SyncType::Synchronized => ModelSync::Synchronized,
        quake_formats::q12_common::SyncType::Random => ModelSync::Random,
    }
}

fn contract_packed(vertex: quake_formats::q12_common::PackedAliasVertex) -> ContractPackedVertex {
    ContractPackedVertex {
        position: [
            f64::from(vertex.position[0]),
            f64::from(vertex.position[1]),
            f64::from(vertex.position[2]),
        ],
        normal_index: i32::from(vertex.normal_index),
    }
}

fn contract_vertex(vertex: quake_formats::mdl::ModelVertex) -> ContractModelVertex {
    ContractModelVertex {
        position: vertex.position,
        normal: vertex.normal,
    }
}

fn contract_timed<T, U>(
    timed: &quake_formats::q12_common::TimedFrames<T>,
    map: impl Fn(&T) -> U,
) -> ContractTimedFrames<U> {
    match timed {
        quake_formats::q12_common::TimedFrames::Single { frame } => {
            ContractTimedFrames::Single { frame: map(frame) }
        }
        quake_formats::q12_common::TimedFrames::Group { frames } => ContractTimedFrames::Group {
            frames: frames
                .iter()
                .map(|entry| TimedFrameEntry {
                    interval_seconds: entry.interval_seconds,
                    frame: map(&entry.frame),
                })
                .collect(),
        },
    }
}

fn contract_q1_frame(frame: &quake_formats::mdl::Q1AliasFrame) -> ContractQ1AliasFrame {
    ContractQ1AliasFrame {
        name: frame.name.clone(),
        bounds: contract_bounds(frame.bounds),
        origin: frame.origin,
        vertices: frame
            .vertices
            .iter()
            .cloned()
            .map(contract_vertex)
            .collect(),
        compressed_bounds: [
            contract_packed(frame.compressed_bounds[0]),
            contract_packed(frame.compressed_bounds[1]),
        ],
        compressed_vertices: frame
            .compressed_vertices
            .iter()
            .cloned()
            .map(contract_packed)
            .collect(),
    }
}

/// Reshape a format Q1 alias into the contract shape (flags, skins and
/// frames stay authoritative; the replacement stays separate).
pub fn contract_q1_alias(alias: &quake_formats::mdl::Q1AliasModel) -> ContractQ1AliasModel {
    ContractQ1AliasModel {
        bounds: contract_bounds(alias.bounds),
        flags: alias.flags,
        sync: contract_sync(alias.sync),
        eye_position: alias.eye_position,
        scale: alias.scale,
        scale_origin: alias.scale_origin,
        bounding_radius: alias.bounding_radius,
        size: alias.size,
        skin_width: alias.skin_width as i32,
        skin_height: alias.skin_height as i32,
        skins: alias
            .skins
            .iter()
            .map(|skin| contract_timed(skin, |bytes| bytes.clone()))
            .collect(),
        texture_coordinates: alias
            .texture_coordinates
            .iter()
            .map(|coord| AliasTexCoord {
                on_seam: coord.on_seam,
                s: coord.s as f64,
                t: coord.t as f64,
            })
            .collect(),
        triangles: alias
            .triangles
            .iter()
            .map(|tri| Q1AliasTriangle {
                front: tri.front,
                vertices: [
                    tri.vertices[0] as i32,
                    tri.vertices[1] as i32,
                    tri.vertices[2] as i32,
                ],
            })
            .collect(),
        frames: alias
            .frames
            .iter()
            .map(|set| match set {
                quake_formats::mdl::Q1AliasFrameSet::Single { frame } => {
                    ContractQ1AliasFrameSet::Single {
                        frame: contract_q1_frame(frame),
                    }
                }
                quake_formats::mdl::Q1AliasFrameSet::Group {
                    bounds,
                    compressed_bounds,
                    frames,
                } => ContractQ1AliasFrameSet::Group {
                    bounds: contract_bounds(*bounds),
                    compressed_bounds: [
                        contract_packed(compressed_bounds[0]),
                        contract_packed(compressed_bounds[1]),
                    ],
                    frames: frames
                        .iter()
                        .map(|entry| TimedFrameEntry {
                            interval_seconds: entry.interval_seconds,
                            frame: contract_q1_frame(&entry.frame),
                        })
                        .collect(),
                },
            })
            .collect(),
    }
}

/// Reshape a format Q2 alias into the contract shape.
pub fn contract_q2_alias(alias: &quake_formats::md2::Q2AliasModel) -> ContractQ2AliasModel {
    ContractQ2AliasModel {
        bounds: contract_bounds(alias.bounds),
        skin_width: alias.skin_width as i32,
        skin_height: alias.skin_height as i32,
        skins: alias.skins.clone(),
        texture_coordinates: alias.texture_coordinates.clone(),
        triangles: alias
            .triangles
            .iter()
            .map(|tri| Q2AliasTriangle {
                vertices: [
                    tri.vertices[0] as i32,
                    tri.vertices[1] as i32,
                    tri.vertices[2] as i32,
                ],
                tex_coords: [
                    tri.tex_coords[0] as i32,
                    tri.tex_coords[1] as i32,
                    tri.tex_coords[2] as i32,
                ],
            })
            .collect(),
        frames: alias
            .frames
            .iter()
            .map(|frame| ContractQ2AliasFrame {
                name: frame.name.clone(),
                bounds: contract_bounds(frame.bounds),
                origin: frame.origin,
                vertices: frame
                    .vertices
                    .iter()
                    .cloned()
                    .map(contract_vertex)
                    .collect(),
                scale: frame.scale,
                translation: frame.translation,
                compressed_vertices: frame
                    .compressed_vertices
                    .iter()
                    .cloned()
                    .map(contract_packed)
                    .collect(),
            })
            .collect(),
        gl_commands: alias
            .gl_commands
            .iter()
            .map(|value| *value as i32)
            .collect(),
    }
}

/// Reshape a format Q1 sprite into the contract shape.
pub fn contract_q1_sprite(sprite: &quake_formats::sprite::Q1SpriteModel) -> ContractQ1SpriteModel {
    ContractQ1SpriteModel {
        bounds: contract_bounds(sprite.bounds),
        orientation: sprite.orientation as i32,
        max_width: sprite.max_width as i32,
        max_height: sprite.max_height as i32,
        bounding_radius: sprite.bounding_radius,
        sync: contract_sync(sprite.sync),
        beam_length: sprite.beam_length,
        frames: sprite
            .frames
            .iter()
            .map(|timed| {
                contract_timed(timed, |frame| ContractSpriteFrame {
                    width: frame.width as i32,
                    height: frame.height as i32,
                    origin_x: frame.origin_x as i32,
                    origin_y: frame.origin_y as i32,
                    pixels: frame.pixels.clone(),
                })
            })
            .collect(),
    }
}

/// Reshape a format Q2 sprite into the contract shape.
pub fn contract_q2_sprite(sprite: &quake_formats::sprite::Q2SpriteModel) -> ContractQ2SpriteModel {
    ContractQ2SpriteModel {
        bounds: contract_bounds(sprite.bounds),
        frames: sprite
            .frames
            .iter()
            .map(|frame| ContractQ2SpriteFrame {
                image: frame.image.clone(),
                width: frame.width as i32,
                height: frame.height as i32,
                origin_x: frame.origin_x as i32,
                origin_y: frame.origin_y as i32,
            })
            .collect(),
    }
}

/// Reshape a scene MD3 into the contract `Q3MeshModel` shape.
pub fn contract_q3_mesh(model: &DecodedSceneMd3) -> Q3MeshModel {
    Q3MeshModel {
        name: model.name.clone(),
        frames: model
            .frames
            .iter()
            .map(|frame| Q3MeshFrameHeader {
                name: frame.name.clone(),
                bounds: frame.bounds,
                local_origin: contract_vec3(frame.local_origin),
                radius: frame.radius,
            })
            .collect(),
        tags: model
            .tags
            .iter()
            .map(|tags| {
                tags.iter()
                    .map(|tag| ModelTag {
                        name: tag.name.clone(),
                        origin: contract_vec3(tag.origin),
                        axis: Axis {
                            forward: contract_vec3(tag.axis[0]),
                            left: contract_vec3(tag.axis[1]),
                            up: contract_vec3(tag.axis[2]),
                        },
                    })
                    .collect()
            })
            .collect(),
        surfaces: model
            .surfaces
            .iter()
            .map(|surface| Q3MeshSurface {
                name: surface.name.clone(),
                shaders: surface.shaders.clone(),
                texture_coordinates: surface.texture_coordinates.clone(),
                indices: surface.indices.iter().map(|value| *value as i32).collect(),
                frames: surface
                    .frames
                    .iter()
                    .map(|frame| {
                        frame
                            .iter()
                            .map(|vertex| ContractModelVertex {
                                position: vertex.position,
                                normal: vertex.normal,
                            })
                            .collect()
                    })
                    .collect(),
            })
            .collect(),
    }
}

fn contract_pose(pose: &quake_formats::md5::SkeletonJointPose) -> ContractPose {
    ContractPose {
        position: contract_vec3(pose.position),
        orientation: Vec4 {
            x: pose.orientation.x as f32,
            y: pose.orientation.y as f32,
            z: pose.orientation.z as f32,
            w: pose.orientation.w as f32,
        },
        scale: pose.scale,
    }
}

fn contract_skin_selection(selection: &ReplacementSkinSelection) -> Md5SkinSelection {
    match selection {
        ReplacementSkinSelection::MeshShaders => Md5SkinSelection::MeshShaders,
        ReplacementSkinSelection::Q1 { selection } => Md5SkinSelection::Q1MdlReplacement {
            mesh_skin_groups: selection
                .mesh_skin_groups
                .iter()
                .map(|groups| {
                    groups
                        .iter()
                        .map(|group| match group {
                            Q1TimedSkin::Single { frame } => ContractTimedFrames::Single {
                                frame: frame.clone(),
                            },
                            Q1TimedSkin::Group { frames } => ContractTimedFrames::Group {
                                frames: frames
                                    .iter()
                                    .map(|frame| TimedFrameEntry {
                                        interval_seconds: frame.interval_seconds,
                                        frame: frame.frame.clone(),
                                    })
                                    .collect(),
                            },
                        })
                        .collect()
                })
                .collect(),
            flags: selection.flags,
            timing: match selection.timing {
                Q1ReplacementTiming::EntityFrame => Md5SkinTiming::EntityFrame,
                Q1ReplacementTiming::ElapsedTime { frame_rate } => Md5SkinTiming::ElapsedTime {
                    frame_rate: frame_rate as i32,
                },
            },
        },
        ReplacementSkinSelection::Q2 { selection } => Md5SkinSelection::Q2Md2Replacement {
            skins: selection.skins.clone(),
            source_frame_count: selection.source_frame_count as i32,
            scale_source: selection.scale_source.clone(),
            diagnostics: selection.diagnostics.clone(),
        },
    }
}

/// Reshape a retained MD5 pair into the contract `Md5Model` shape
/// (joints from the animation hierarchy, frames from the animation,
/// meshes from the mesh file, plus the attached skin selection).
pub fn contract_md5_model(replacement: &ModelReplacement) -> ContractMd5Model {
    let animation = &replacement.model.animation;
    ContractMd5Model {
        joints: animation
            .hierarchy
            .iter()
            .map(|joint| Md5Joint {
                name: joint.name.clone(),
                parent: joint.parent as i32,
                scale_positions: joint.scale_positions,
            })
            .collect(),
        frame_rate: animation.frame_rate as i32,
        frames: animation
            .frames
            .iter()
            .map(|frame| Md5Frame {
                bounds: frame.bounds,
                joints: frame.joints.iter().map(contract_pose).collect(),
            })
            .collect(),
        meshes: replacement
            .meshes
            .iter()
            .map(|mesh| ContractMd5Mesh {
                shader: mesh.shader.clone(),
                vertices: mesh
                    .vertices
                    .iter()
                    .map(|vertex| Md5MeshVertex {
                        tex_coord: Vec2 {
                            x: vertex.tex_coord.x as f32,
                            y: vertex.tex_coord.y as f32,
                        },
                        normal: contract_vec3(vertex.normal),
                        weights: IndexRange {
                            first: vertex.weights.first as i32,
                            count: vertex.weights.count as i32,
                        },
                    })
                    .collect(),
                indices: mesh.indices.iter().map(|value| *value as i32).collect(),
                weights: mesh
                    .weights
                    .iter()
                    .map(|weight| Md5MeshWeight {
                        joint: weight.joint as i32,
                        bias: weight.bias,
                        position: contract_vec3(weight.position),
                    })
                    .collect(),
            })
            .collect(),
        skin_selection: contract_skin_selection(&replacement.skin_selection),
    }
}

/// Strip a resolved reference to the contract replacement surface.
pub fn stripped_reference(
    resource: &ResolvedResourceReference,
) -> ResolvedResourceReferenceStripped {
    ResolvedResourceReferenceStripped {
        id: resource.id.clone(),
        requested_path: resource.requested_path.clone(),
        digest: resource.digest.clone(),
        byte_length: resource.byte_length,
    }
}

/// Reshape a retained pair into the contract `ModelReplacement` shape.
pub fn contract_model_replacement(replacement: &ModelReplacement) -> ContractModelReplacement {
    ContractModelReplacement {
        resource: stripped_reference(&replacement.resource),
        model: contract_md5_model(replacement),
    }
}

/// Reshape one loaded model (with its committed replacement, when
/// variants are present) into the contract `DecodedModel` shape — the
/// TS `LoadedApplicationModel.model` value.
pub fn contract_decoded_model(loaded: &LoadedApplicationModel) -> ContractDecodedModel {
    let replacement = loaded
        .variants()
        .and_then(|variants| variants.replacement())
        .map(contract_model_replacement);
    match loaded.model() {
        ApplicationDecodedModel::Q1Alias(alias) => ContractDecodedModel::Q1Alias {
            model: contract_q1_alias(alias),
            replacement,
        },
        ApplicationDecodedModel::Q2Alias(alias) => ContractDecodedModel::Q2Alias {
            model: contract_q2_alias(alias),
            replacement,
        },
        ApplicationDecodedModel::Q1Sprite(sprite) => {
            ContractDecodedModel::Sprite(SpriteModel::Q1(contract_q1_sprite(sprite)))
        }
        ApplicationDecodedModel::Q2Sprite(sprite) => {
            ContractDecodedModel::Sprite(SpriteModel::Q2(contract_q2_sprite(sprite)))
        }
        ApplicationDecodedModel::Q3Md3(model) => {
            ContractDecodedModel::Q3Mesh(contract_q3_mesh(model))
        }
    }
}
