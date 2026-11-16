// SPDX-License-Identifier: GPL-2.0-or-later
//! Application asset ownership.
//! Port of `src/app/bootstrap/assets.ts` (`ApplicationAssets`,
//! `paletteFor`, `shaderPaths`, `createWorldAssets`).
//!
//! Presentation caches are distinct from authoritative map and game
//! state. Byte loading, decoding, and renderer upload stay behind the
//! [`AssetHost`] seam; the cache, ordering, and refresh state machines
//! are real and tested.
//!
//! Live slices: provider shader-script wiring (`shaderPaths` order
//! into the host loader, failures uncached), real `paletteFor`
//! decoding, the `materialMovie` and `model` caches (content-scoped
//! keys, inline `Number` addressing, brush-scene and variant
//! registries), the image/model policy values, `loadWorld` Q2
//! options from parsed worldspawn entities, the console-font and
//! menu-typography load caches, the staged `prepareImageRefresh`
//! commit/discard state machine with its retired-cleanup queue, and
//! `createWorldAssets` owner/fork construction. Texture, shader,
//! world-scene, and image-registry objects stay behind the host
//! seam, keyed by the content/world identities TS tracks them by.

use std::collections::{HashMap, HashSet};

use quake_contracts::content::GameFamily;
use quake_formats::indexed::decode_pcx;
use quake_formats::palette::{decode_palette, PaletteError};
use quake_formats::{classify_bsp, BspKind};

use crate::app_settings_io::{ModelDistance, ModelReplacementPolicy};
use crate::render_settings::{shader_profile_from_cvars, FinishShaderProfile, DEFAULT_SHADER_PROFILE};

/// Closed-assets error (TS `Application assets are closed`).
pub const ASSETS_CLOSED: &str = "Application assets are closed";
/// World getter error before `loadWorld` completes.
pub const WORLD_NOT_LOADED: &str = "World presentation has not loaded";
/// Silent material movies must never produce audio.
pub const SILENT_MOVIE_AUDIO: &str = "Silent material movie produced audio";
/// Provider finished loading after close.
pub const PROVIDER_AFTER_CLOSE: &str = "Scene provider loaded after assets closed";
/// Constructor registry-owner mismatch.
pub const IMAGES_OTHER_RENDERER: &str = "Application images belong to another renderer";
/// A world in `prepareImageRefresh` has no staged replacement provider.
pub const WORLD_PROVIDER_ABSENT: &str = "World image provider is absent";
/// A remap source in `prepareImageRefresh` has no staged provider.
pub const REMAP_PROVIDER_ABSENT: &str = "Remap image provider is absent";
/// Fonts, typography, or remaps never prepared in a refresh.
pub const REFRESH_NOT_PREPARED: &str = "Image refresh resources were not prepared";
/// Key of the shared presentation world in host world operations
/// (brush-scene keys are model cache keys, which always contain NUL).
pub const CURRENT_WORLD_KEY: &str = "world";

/// `paletteFor` path for a family (`None` for Q3, which has no palette).
pub fn palette_path(family: GameFamily) -> Option<&'static str> {
    match family {
        GameFamily::Q1 => Some("gfx/palette.lmp"),
        GameFamily::Q2 => Some("pics/colormap.pcx"),
        GameFamily::Q3 => None,
    }
}

/// Error when a family's palette asset is absent.
pub fn palette_missing(family: GameFamily) -> String {
    match palette_path(family) {
        Some(path) => format!("Selected {} content has no {path}", family.as_str()),
        None => format!("Selected {} content has no palette", family.as_str()),
    }
}

/// Error when the Q2 colormap PCX decodes without a palette.
pub fn palette_colormap_missing(reference_id: &str) -> String {
    format!("Selected Quake II colormap has no palette: {reference_id}")
}

/// An opened palette asset (`mounts.open(path)` result).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteAsset {
    pub bytes: Vec<u8>,
    pub reference_id: String,
}

/// Decoded provider palette (`Palette`: RGB colors + source reference).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderPalette {
    pub colors: Vec<u8>,
    pub source: String,
}

/// How the host serves palette bytes to [`palette_for`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteBytes {
    /// The host owns palette loading inside its provider seam; no
    /// palette is decoded or stored here.
    HostOwned,
    /// `mounts.open` found no asset.
    Absent,
    /// Opened asset bytes and their reference id.
    Present(PaletteAsset),
}

/// `paletteFor`: Q3 has no palette, Q1 decodes `gfx/palette.lmp`,
/// Q2 takes the palette of `pics/colormap.pcx`.
pub fn palette_for(family: GameFamily, asset: Option<&PaletteAsset>) -> Result<Option<ProviderPalette>, String> {
    if family == GameFamily::Q3 {
        return Ok(None);
    }
    let asset = asset.ok_or_else(|| palette_missing(family))?;
    if family == GameFamily::Q1 {
        let colors = decode_palette(&asset.bytes).map_err(|PaletteError::Range { message }| message.to_string())?;
        return Ok(Some(ProviderPalette {
            colors,
            source: asset.reference_id.clone(),
        }));
    }
    let colors = decode_pcx(&asset.bytes, "pics/colormap.pcx")
        .map_err(|error| error.to_string())?
        .palette;
    let colors = colors.ok_or_else(|| palette_colormap_missing(&asset.reference_id))?;
    Ok(Some(ProviderPalette {
        colors,
        source: asset.reference_id.clone(),
    }))
}

/// Content-scoped cache key (`${content}\0${path}` in TS).
pub fn cache_key(content: &str, path: &str) -> String {
    format!("{content}\0{path}")
}

/// `Missing inline model ${path}`.
pub fn missing_inline_model(path: &str) -> String {
    format!("Missing inline model {path}")
}

/// `Model is absent from selected content: ${content}/${path}`.
pub fn model_absent(content: &str, path: &str) -> String {
    format!("Model is absent from selected content: {content}/{path}")
}

/// One shader-path candidate from one mount.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShaderSource {
    /// Archive entries sorted by ordinal (file position in the zip).
    Archive(Vec<(u32, String)>),
    /// Names of loose `scripts/*.shader` files, already sorted.
    Directory(Vec<String>),
}

/// `shaderPaths` order: highest-priority mount first, zip order within
/// an archive, sorted names in a directory; first name wins, deduped
/// case-insensitively.
pub fn order_shader_paths(sources: &[ShaderSource]) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut paths: Vec<String> = Vec::new();
    for source in sources {
        let candidates: Vec<String> = match source {
            ShaderSource::Archive(entries) => {
                let mut sorted = entries.clone();
                sorted.sort_by_key(|(ordinal, _)| *ordinal);
                sorted
                    .into_iter()
                    .filter(|(_, path)| is_shader_script(path))
                    .map(|(_, path)| path.clone())
                    .collect()
            }
            ShaderSource::Directory(names) => names
                .iter()
                .filter(|name| name.to_lowercase().ends_with(".shader"))
                .map(|name| format!("scripts/{name}"))
                .collect(),
        };
        for path in candidates {
            if seen.insert(path.to_lowercase()) {
                paths.push(path);
            }
        }
    }
    paths
}

/// `scripts/<name>.shader` (case-insensitive).
pub fn is_shader_script(path: &str) -> bool {
    let lower = path.to_lowercase();
    if !lower.ends_with(".shader") {
        return false;
    }
    match lower.strip_prefix("scripts/") {
        Some(rest) => !rest.is_empty() && !rest.contains('/'),
        None => false,
    }
}

/// Directory file names in `shaderPaths` sort order (case-insensitive).
pub fn sort_shader_names(names: &[String]) -> Vec<String> {
    let mut sorted = names.to_vec();
    sorted.sort_by(|left, right| left.to_lowercase().cmp(&right.to_lowercase()));
    sorted
}

/// `materialMovie` path resolution: truncate at NUL, default
/// `video/<name>` when the argument has no separator.
pub fn material_movie_path(argument: &str) -> String {
    let name = match argument.find('\0') {
        Some(end) => &argument[..end],
        None => argument,
    };
    if name.contains('/') || name.contains('\\') {
        name.to_string()
    } else {
        format!("video/{name}")
    }
}

/// Material movies accept only roq/cin/ogv bytes.
pub fn is_material_movie(path: &str) -> bool {
    let lower = path.to_lowercase();
    ["roq", "cin", "ogv"].iter().any(|extension| {
        lower
            .rsplit('.')
            .next()
            .map(|found| found == *extension)
            .unwrap_or(false)
    })
}

/// `q2LightModulate`: Quake II worlds are lit at double intensity.
pub fn light_modulate(family: GameFamily) -> f64 {
    if family == GameFamily::Q2 {
        2.0
    } else {
        1.0
    }
}

/// Image override policy value (`ImagePolicy` in TS, held opaquely:
/// stored, passed to texture/font loads, swapped on refresh commit).
#[derive(Clone, Debug, PartialEq)]
pub struct ImagePolicy {
    pub override_level: f64,
    pub override_usages: Vec<String>,
    pub formats: Option<Vec<String>>,
}

/// `DEFAULT_MODEL_REPLACEMENT_POLICY`.
pub fn default_model_policy() -> ModelReplacementPolicy {
    ModelReplacementPolicy {
        q1_enhanced: true,
        q2_load: true,
        q2_use: true,
        q2_distance: 2048.0,
        distance: ModelDistance::Source,
    }
}

/// `loadModelReplacement`: Q1 follows `q1Enhanced`, Q2 follows
/// `q2Load`, Q3 never loads a replacement.
pub fn load_model_replacement(family: GameFamily, policy: &ModelReplacementPolicy) -> bool {
    match family {
        GameFamily::Q1 => policy.q1_enhanced,
        GameFamily::Q2 => policy.q2_load,
        GameFamily::Q3 => false,
    }
}

/// Default Q2 sky when worldspawn names none (`unit1_`).
pub const DEFAULT_Q2_SKY: &str = "unit1_";

/// `worldspawn?.get("sky") ?? "unit1_"` (empty string is kept).
pub fn q2_sky_name(worldspawn_sky: Option<&str>) -> &str {
    worldspawn_sky.unwrap_or(DEFAULT_Q2_SKY)
}

/// `WorldScene.load` options chosen by `loadWorld`: Q2 worlds carry a
/// sky name and light modulate; other worlds carry neither (`{}`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldLoadOptions {
    pub q2_sky_name: Option<String>,
    pub q2_light_modulate: Option<f64>,
}

/// Options for the presentation world; the modulate follows the map
/// geometry's provenance content family, not the asset provider.
pub fn world_load_options(is_q2_bsp: bool, worldspawn_sky: Option<&str>, map_family: GameFamily) -> WorldLoadOptions {
    if !is_q2_bsp {
        return WorldLoadOptions::default();
    }
    WorldLoadOptions {
        q2_sky_name: Some(q2_sky_name(worldspawn_sky).to_string()),
        q2_light_modulate: Some(light_modulate(map_family)),
    }
}

/// `parseEntities(world.entities).find(classname === "worldspawn")`
/// sky lookup in `loadWorld` (`None` when no worldspawn or no `sky`).
pub fn worldspawn_sky(entities: &str) -> Result<Option<String>, String> {
    let parsed = quake_core::common_entities::parse_entities(entities, "<entities>")?;
    Ok(parsed
        .iter()
        .find(|entity| entity.get("classname").map(String::as_str) == Some("worldspawn"))
        .and_then(|entity| entity.get("sky").cloned()))
}

/// A loaded console font selection (`TextFontSelection`): the classic
/// charset token typography builds on, plus the selection token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleFont {
    pub classic: String,
    pub selection: String,
}

/// `loadMenuFont` result: the font and its closeable handle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuFontLoad {
    pub font: ConsoleFont,
    pub handle: String,
}

/// `loadMenuTypography` result: its closeable handle and the classic
/// charset token it was built from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuTypographyLoad {
    pub handle: String,
    pub classic: String,
}

/// One retired disposal queued by a refresh commit (a `CleanupStack`
/// entry in TS), run in registration order by `finishImageRefresh`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RetiredCleanup {
    /// Dispose a provider's previous texture loader.
    Textures { content: String },
    /// Close the previous menu fonts, if any were loaded.
    Fonts { handle: Option<String> },
    /// Close the previous menu typography, if any was loaded.
    Typography { handle: Option<String> },
}

/// `PreparedApplicationImages`: staged refresh resources awaiting
/// commit or discard.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedImages {
    pub font: ConsoleFont,
    pub fonts_handle: String,
    pub typography: MenuTypographyLoad,
    pub policy: ImagePolicy,
    pub model_policy: ModelReplacementPolicy,
    /// Contents with staged texture/shader replacements, in the
    /// order they were staged.
    pub providers: Vec<String>,
    /// `(variant key, content, enhanced)` commits to run.
    pub model_commits: Vec<(String, String, bool)>,
    /// World keys with prepared image replacements, shared world
    /// first, then brush scenes in load order.
    pub worlds: Vec<String>,
}

/// Staged pieces accumulated while building a [`PreparedImages`];
/// on failure, everything recorded here is discarded.
#[derive(Default)]
struct PreparedParts {
    staged: Vec<String>,
    worlds: Vec<String>,
    fonts: Option<MenuFontLoad>,
    typography: Option<MenuTypographyLoad>,
}

/// Value view of `ProviderSceneAssets` for one loaded provider. The
/// model policy is read live (the TS getter), so each call to
/// [`ApplicationAssets::provider_assets`] reflects later
/// `setModelPolicy` swaps. Mounts, textures, and shaders are the
/// host's renderer objects, keyed here only by `content`.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderSceneAssets {
    pub content: String,
    pub family: GameFamily,
    /// Decoded palette; `None` for Q3 or a host-owned palette seam.
    pub palette: Option<ProviderPalette>,
    pub model_policy: ModelReplacementPolicy,
    /// Shader profile latched when the provider's shaders loaded.
    pub shader_profile: FinishShaderProfile,
}

/// Constructor options (TS `ApplicationAssets` options argument).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AssetsOptions {
    pub owner: Option<String>,
    pub image_registry_owner: Option<String>,
    pub image_policy: Option<ImagePolicy>,
    pub model_policy: Option<ModelReplacementPolicy>,
    /// Cvar values the shader profile is latched from, like the
    /// `shaderProfileFromCvars` closure; `None` latches the default
    /// profile.
    pub shader_cvars: Option<Vec<(String, f64)>>,
}

/// The `images` argument of `createWorldAssets`.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldAssetsImages {
    pub policy: ImagePolicy,
    pub model_policy: ModelReplacementPolicy,
    pub shader_cvars: Vec<(String, f64)>,
}

/// `createWorldAssets`: shares the renderer's image registry (owner
/// must match) and follows the live image/model policy and shader
/// cvars when `images` is present.
pub fn create_world_assets(owner: &str, registry_owner: &str, images: Option<WorldAssetsImages>) -> Result<ApplicationAssets, String> {
    ApplicationAssets::with_options(AssetsOptions {
        owner: Some(owner.to_string()),
        image_registry_owner: Some(registry_owner.to_string()),
        image_policy: images.as_ref().map(|images| images.policy.clone()),
        model_policy: images.as_ref().map(|images| images.model_policy.clone()),
        shader_cvars: images.map(|images| images.shader_cvars),
    })
}

/// JS `Number(string)` for inline model suffixes: trims whitespace,
/// empty is 0, unsigned `0x`/`0b`/`0o` radices, exact `Infinity`
/// spellings, otherwise decimal (NaN when unparsable).
pub fn js_number(text: &str) -> f64 {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return 0.0;
    }
    match trimmed {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    if let Some((digits, radix)) = trimmed
        .strip_prefix("0x")
        .map(|rest| (rest, 16))
        .or_else(|| trimmed.strip_prefix("0X").map(|rest| (rest, 16)))
        .or_else(|| trimmed.strip_prefix("0b").map(|rest| (rest, 2)))
        .or_else(|| trimmed.strip_prefix("0B").map(|rest| (rest, 2)))
        .or_else(|| trimmed.strip_prefix("0o").map(|rest| (rest, 8)))
        .or_else(|| trimmed.strip_prefix("0O").map(|rest| (rest, 8)))
    {
        if digits.is_empty() {
            return f64::NAN;
        }
        let mut value = 0.0f64;
        for ch in digits.chars() {
            match ch.to_digit(radix) {
                Some(digit) => value = value * f64::from(radix) + f64::from(digit),
                None => return f64::NAN,
            }
        }
        return value;
    }
    // Rust's parser also accepts `inf`/`nan` spellings JS rejects.
    let lowered = trimmed.to_lowercase();
    if ["inf", "+inf", "-inf", "infinity", "+infinity", "-infinity", "nan", "+nan", "-nan"].contains(&lowered.as_str()) {
        return f64::NAN;
    }
    trimmed.parse::<f64>().unwrap_or(f64::NAN)
}

/// `Number.isSafeInteger`.
pub fn is_safe_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0
}

/// Inline `*N` resolution in `model`: `Number(path.slice(1))` must be
/// a safe integer naming an existing world model. `-0` names model 0.
pub fn inline_model_index(path: &str, world_model_count: usize) -> Result<usize, String> {
    let suffix = path.strip_prefix('*').ok_or_else(|| missing_inline_model(path))?;
    let value = js_number(suffix);
    if !is_safe_integer(value) || value < 0.0 {
        return Err(missing_inline_model(path));
    }
    let index = value as usize;
    if index >= world_model_count {
        return Err(missing_inline_model(path));
    }
    Ok(index)
}

/// Model addressing: inline (`*N`) brush models vs file models.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelAddress {
    Inline { index: usize },
    File { path: String },
}

/// `model(content, path)`: `*` selects an inline model; `.bsp` files
/// are brush scenes.
pub fn model_address(path: &str) -> ModelAddress {
    if let Some(rest) = path.strip_prefix('*') {
        if let Ok(index) = rest.parse::<usize>() {
            return ModelAddress::Inline { index };
        }
    }
    ModelAddress::File {
        path: path.to_string(),
    }
}

/// Is a file model a `.bsp` brush scene.
pub fn is_brush_model(path: &str) -> bool {
    path.to_lowercase().ends_with(".bsp")
}

/// A registered material movie (`RegisteredShaderVideo`): looping,
/// silent playback bound to texture unit 0. Audio output is an error
/// ([`SILENT_MOVIE_AUDIO`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialMovie {
    pub key: String,
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub tmu: u32,
    pub looping: bool,
    pub silent: bool,
}

/// Which brush scene renders a model asset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelBrushScene {
    /// The shared presentation world (inline `*N` models).
    SharedWorld,
    /// A scene loaded for this `.bsp` file model.
    OwnScene,
    /// Non-brush file model.
    None,
}

/// Decoded-model side of a [`ModelAsset`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ModelAssetKind {
    /// `brush-model` into the presentation world at `index`.
    Inline { index: usize },
    /// `brush-model` 0 of a decoded `.bsp` file world.
    BrushFile { bsp: BspKind, light_modulate: Option<f64> },
    /// File model loaded through the model loader.
    File { enhanced: bool, has_variants: bool },
}

/// Resource reference side of a [`ModelAsset`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelResource {
    /// The map geometry reference (inline models).
    MapGeometry,
    /// The opened asset's reference (file models).
    Asset { content: String, path: String },
}

/// `ModelAsset`: a cached `model(content, path)` result.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelAsset {
    pub key: String,
    pub family: GameFamily,
    pub resource: ModelResource,
    pub kind: ModelAssetKind,
    pub brush_scene: ModelBrushScene,
}

/// Host seam for byte loading and renderer-side material registration.
pub trait AssetHost {
    fn provider_family(&self, content: &str) -> Option<GameFamily>;
    fn load_shaders(&mut self, content: &str, paths: &[String]) -> Result<(), String>;
    fn dialect_family(&self, content: &str) -> GameFamily {
        self.provider_family(content).unwrap_or(GameFamily::Q1)
    }
    /// Mount candidates for `shaderPaths` ordering, highest priority
    /// first. Missing script files are skipped by the loader, as in
    /// TS `loadScripts`; Q3 source-material initialization order is
    /// the host loader's concern.
    fn shader_sources(&self, _content: &str) -> Vec<ShaderSource> {
        Vec::new()
    }
    /// Number of inline models in the presentation world
    /// (`world.models` length; sparse holes are host-filtered).
    fn world_model_count(&self) -> usize {
        0
    }
    /// Whether inline model `index` exists in the world (`world.models`
    /// may be sparse; overrides the count check when a host knows).
    fn has_world_model(&self, index: usize) -> bool {
        index < self.world_model_count()
    }
    /// `mounts.open(path)` bytes for a file model; `None` is absent.
    fn open_model_bytes(&mut self, _content: &str, _path: &str) -> Option<Vec<u8>> {
        None
    }
    /// Family of the content an opened model asset came from
    /// (reference provenance); defaults to the provider family.
    fn model_asset_family(&self, content: &str, _path: &str) -> Option<GameFamily> {
        self.provider_family(content)
    }
    /// `loadApplicationModel` for a non-brush file model; returns
    /// whether replacement variants were produced.
    fn load_file_model(&mut self, _content: &str, _path: &str, _enhanced: bool) -> Result<bool, String> {
        Ok(false)
    }
    /// Decoded cinematic dimensions for a material movie; `None`
    /// covers both an absent file and an undecodable one (both fall
    /// back to the default image, never a fatal load).
    fn movie_dimensions(&mut self, _content: &str, _path: &str) -> Option<(u32, u32)> {
        None
    }
    /// Palette bytes for `paletteFor`; the default leaves palette
    /// loading inside the host's provider seam.
    fn palette_bytes(&mut self, _content: &str, _path: &str) -> PaletteBytes {
        PaletteBytes::HostOwned
    }
    /// Q3 source-material initialization order (`initializeSourceMaterials`
    /// around the same script load); defaults to plain script loads.
    fn initialize_source_materials(&mut self, content: &str, paths: &[String]) -> Result<(), String> {
        self.load_shaders(content, paths)
    }
    /// Dispose a provider texture loader that failed to load, and
    /// close texture loaders at close (`disposeImages`/`close` are
    /// host-side distinctions behind these two calls).
    fn dispose_provider_textures(&mut self, _content: &str) {}
    fn close_textures(&mut self, _content: &str) {}
    /// Whether a content's product edition is `rerelease` (menu-font
    /// and refresh font loads).
    fn content_rerelease(&self, _content: &str) -> bool {
        false
    }
    /// `loadMenuFont` for a provider under an image policy.
    fn load_menu_font(&mut self, _content: &str, _family: GameFamily, _rerelease: bool, _policy: Option<&ImagePolicy>) -> Result<MenuFontLoad, String> {
        Err("Menu font host is not installed".to_string())
    }
    /// `loadMenuTypography` over a classic charset token.
    fn load_menu_typography(&mut self, _classic: &str, _policy: Option<&ImagePolicy>) -> Result<MenuTypographyLoad, String> {
        Err("Menu typography host is not installed".to_string())
    }
    fn close_fonts(&mut self, _handle: &str) {}
    fn close_typography(&mut self, _handle: &str) {}
    fn close_material_movie(&mut self, _key: &str) {}
    fn close_world_scene(&mut self, _world_key: &str) {}
    fn close_images(&mut self) {}
    /// Create strict replacement textures and replacement shaders
    /// for a refresh (`SceneTextureLoader` + `shaders.replacement`).
    fn stage_provider_replacement(&mut self, _content: &str, _policy: &ImagePolicy) -> Result<(), String> {
        Ok(())
    }
    fn prepare_texture_replacement(&mut self, _content: &str) -> Result<(), String> {
        Ok(())
    }
    fn prepare_shader_replacement(&mut self, _content: &str) -> Result<(), String> {
        Ok(())
    }
    fn validate_shader_replacement(&mut self, _content: &str) -> Result<(), String> {
        Ok(())
    }
    fn commit_shader_replacement(&mut self, _content: &str) {}
    fn discard_shader_replacement(&mut self, _content: &str) {}
    fn dispose_staged_textures(&mut self, _content: &str) {}
    fn dispose_retired_textures(&mut self, _content: &str) {}
    /// `variants.prepareReplacement` for one model-variant registry.
    fn prepare_model_variant_replacement(&mut self, _variant_key: &str, _content: &str, _enhanced: bool) -> Result<(), String> {
        Ok(())
    }
    fn commit_model_variant(&mut self, _variant_key: &str, _content: &str, _enhanced: bool) {}
    /// `world.prepareImages`; returns the remap source contents the
    /// world needed staged providers for.
    fn prepare_world_images(&mut self, _world_key: &str, _content: &str) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    fn validate_world_images(&mut self, _world_key: &str) -> Result<(), String> {
        Ok(())
    }
    fn commit_world_images(&mut self, _world_key: &str) {}
    fn close_world_replacement(&mut self, _world_key: &str) {}
    /// `materialRegistrations.prepareRemapRefresh` over the staged
    /// provider contents.
    fn prepare_remap_refresh(&mut self, _contents: &[String]) -> Result<(), String> {
        Ok(())
    }
    fn validate_remap_refresh(&mut self, _contents: &[String]) -> Result<(), String> {
        Ok(())
    }
    fn commit_remap_refresh(&mut self, _contents: &[String]) {}
}

/// `ApplicationAssets` cache and refresh state machine.
///
/// The host trait seam stands in for `LoadedApplicationContent`,
/// `SceneTextureLoader`, `SceneShaderRegistry`, and the world scenes;
/// all cache/error/refresh semantics live here.
#[derive(Clone, Debug)]
pub struct ApplicationAssets {
    providers: HashMap<String, GameFamily>,
    provider_order: Vec<String>,
    palettes: HashMap<String, Option<ProviderPalette>>,
    provider_profiles: HashMap<String, FinishShaderProfile>,
    active_textures: Vec<String>,
    closed: bool,
    refresh_pending: bool,
    retired: Vec<RetiredCleanup>,
    warned: HashSet<String>,
    warnings: Vec<String>,
    world_loaded: bool,
    world_options: Option<WorldLoadOptions>,
    world_provider: Option<String>,
    presentation_content: Option<String>,
    image_policy: Option<ImagePolicy>,
    model_policy: ModelReplacementPolicy,
    shader_cvars: Option<Vec<(String, f64)>>,
    owner: Option<String>,
    registry_forked: bool,
    font_cache: Option<Result<ConsoleFont, String>>,
    fonts_handle: Option<String>,
    typography_cache: Option<Result<MenuTypographyLoad, String>>,
    loaded_typography_handle: Option<String>,
    movies: HashMap<String, Option<MaterialMovie>>,
    active_movies: HashSet<String>,
    models: HashMap<String, ModelAsset>,
    model_variants: HashMap<String, String>,
    variant_order: Vec<String>,
    brush_scenes: Vec<String>,
}

impl Default for ApplicationAssets {
    fn default() -> Self {
        Self {
            providers: HashMap::new(),
            provider_order: Vec::new(),
            palettes: HashMap::new(),
            provider_profiles: HashMap::new(),
            active_textures: Vec::new(),
            closed: false,
            refresh_pending: false,
            retired: Vec::new(),
            warned: HashSet::new(),
            warnings: Vec::new(),
            world_loaded: false,
            world_options: None,
            world_provider: None,
            presentation_content: None,
            image_policy: None,
            model_policy: default_model_policy(),
            shader_cvars: None,
            owner: None,
            registry_forked: false,
            font_cache: None,
            fonts_handle: None,
            typography_cache: None,
            loaded_typography_handle: None,
            movies: HashMap::new(),
            active_movies: HashSet::new(),
            models: HashMap::new(),
            model_variants: HashMap::new(),
            variant_order: Vec::new(),
            brush_scenes: Vec::new(),
        }
    }
}

impl ApplicationAssets {
    pub fn new() -> Self {
        Self::default()
    }

    /// Constructor with TS options. A registry owned by another
    /// renderer is refused; a supplied registry is forked, not
    /// shared outright.
    pub fn with_options(options: AssetsOptions) -> Result<Self, String> {
        if let (Some(owner), Some(registry_owner)) = (&options.owner, &options.image_registry_owner) {
            if owner != registry_owner {
                return Err(IMAGES_OTHER_RENDERER.to_string());
            }
        }
        Ok(Self {
            image_policy: options.image_policy,
            model_policy: options.model_policy.unwrap_or_else(default_model_policy),
            shader_cvars: options.shader_cvars,
            owner: options.owner,
            registry_forked: options.image_registry_owner.is_some(),
            ..Self::default()
        })
    }

    /// Renderer owner these assets were constructed for.
    pub fn owner(&self) -> Option<&str> {
        self.owner.as_deref()
    }

    /// Whether the image registry was forked from another registry.
    pub fn registry_forked(&self) -> bool {
        self.registry_forked
    }

    /// Current shader profile, sampled from the shader cvars like
    /// the TS `shaderProfile` closure; providers latch it.
    pub fn shader_profile(&self) -> FinishShaderProfile {
        match &self.shader_cvars {
            Some(cvars) => {
                let refs: Vec<(&str, f64)> = cvars.iter().map(|(name, value)| (name.as_str(), *value)).collect();
                shader_profile_from_cvars(&refs)
            }
            None => DEFAULT_SHADER_PROFILE.clone(),
        }
    }

    /// Replaces the shader cvar snapshot future providers latch.
    pub fn set_shader_cvars(&mut self, cvars: Option<Vec<(String, f64)>>) {
        self.shader_cvars = cvars;
    }

    /// `warnOnce(key, text)`: records the text for the warn sink
    /// only on the first call per key.
    pub fn warn_once_text(&mut self, key: &str, text: &str) -> bool {
        if !self.warned.insert(key.to_string()) {
            return false;
        }
        self.warnings.push(text.to_string());
        true
    }

    /// Warning texts emitted so far, in order.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Provider contents with live texture loaders, in creation order.
    pub fn active_textures(&self) -> &[String] {
        &self.active_textures
    }

    /// Retired disposals awaiting `finishImageRefresh`.
    pub fn retired_cleanups(&self) -> &[RetiredCleanup] {
        &self.retired
    }

    /// Current image policy value, when one was supplied.
    pub fn image_policy(&self) -> Option<&ImagePolicy> {
        self.image_policy.as_ref()
    }

    /// Sets the image policy value (constructor/refresh in TS).
    pub fn set_image_policy(&mut self, policy: Option<ImagePolicy>) {
        self.image_policy = policy;
    }

    /// Current model replacement policy (live on providers in TS).
    pub fn model_policy(&self) -> &ModelReplacementPolicy {
        &self.model_policy
    }

    /// `setModelPolicy`.
    pub fn set_model_policy(&mut self, policy: ModelReplacementPolicy) {
        self.model_policy = policy;
    }

    /// The `world` getter gate: loaded worlds pass, others fail with
    /// [`WORLD_NOT_LOADED`] (including after close, which unloads).
    pub fn require_world(&self) -> Result<(), String> {
        if self.world_loaded {
            Ok(())
        } else {
            Err(WORLD_NOT_LOADED.to_string())
        }
    }

    /// Reports a missing optional resource once per key.
    pub fn warn_once(&mut self, key: &str) -> bool {
        self.warned.insert(key.to_string())
    }

    pub fn provider(&mut self, content: &str, host: &mut impl AssetHost) -> Result<GameFamily, String> {
        if self.closed {
            return Err(ASSETS_CLOSED.to_string());
        }
        if let Some(family) = self.providers.get(content) {
            return Ok(*family);
        }
        let family = host.provider_family(content).ok_or_else(|| format!("Unknown content: {content}"))?;
        // The palette decodes before any texture loader exists; a
        // palette failure leaves the provider uncached, undisposed.
        let palette = match palette_path(family) {
            None => None,
            Some(path) => match host.palette_bytes(content, path) {
                PaletteBytes::HostOwned => None,
                PaletteBytes::Absent => palette_for(family, None)?,
                PaletteBytes::Present(asset) => palette_for(family, Some(&asset))?,
            },
        };
        if self.closed {
            return Err(PROVIDER_AFTER_CLOSE.to_string());
        }
        // Shader scripts load once, in `shaderPaths` order, when the
        // provider is created, with the profile latched at creation.
        // A load failure disposes the new texture loader and leaves
        // the provider uncached so a later request retries.
        self.active_textures.push(content.to_string());
        let profile = self.shader_profile();
        let paths = order_shader_paths(&host.shader_sources(content));
        let loaded = if family == GameFamily::Q3 {
            host.initialize_source_materials(content, &paths)
        } else {
            host.load_shaders(content, &paths)
        };
        // The synchronous seam cannot close mid-load; the checkpoint
        // mirrors TS, where both loads are awaited.
        let loaded = loaded.and_then(|()| {
            if self.closed {
                Err(PROVIDER_AFTER_CLOSE.to_string())
            } else {
                Ok(())
            }
        });
        if let Err(error) = loaded {
            self.active_textures.retain(|active| active != content);
            host.dispose_provider_textures(content);
            return Err(error);
        }
        self.providers.insert(content.to_string(), family);
        self.provider_order.push(content.to_string());
        self.palettes.insert(content.to_string(), palette);
        self.provider_profiles.insert(content.to_string(), profile);
        Ok(family)
    }

    /// Value view of a loaded provider (`ProviderSceneAssets`), with
    /// the model policy read live as the TS getter does.
    pub fn provider_assets(&self, content: &str) -> Option<ProviderSceneAssets> {
        let family = *self.providers.get(content)?;
        Some(ProviderSceneAssets {
            content: content.to_string(),
            family,
            palette: self.palettes.get(content).cloned().flatten(),
            model_policy: self.model_policy.clone(),
            shader_profile: self
                .provider_profiles
                .get(content)
                .cloned()
                .unwrap_or_else(|| DEFAULT_SHADER_PROFILE.clone()),
        })
    }

    /// `loadConsoleFont`: one load through the presentation
    /// provider, cached for the life of the assets. Like the cached
    /// TS promise, a failure is cached too and repeats.
    pub fn load_console_font(&mut self, host: &mut impl AssetHost, presentation: &str) -> Result<ConsoleFont, String> {
        if let Some(cached) = &self.font_cache {
            return cached.clone();
        }
        let outcome = (|| {
            let family = self.provider(presentation, host)?;
            let rerelease = host.content_rerelease(presentation);
            let policy = self.image_policy.clone();
            let loaded = host.load_menu_font(presentation, family, rerelease, policy.as_ref())?;
            self.fonts_handle = Some(loaded.handle);
            Ok(loaded.font)
        })();
        self.font_cache = Some(outcome.clone());
        outcome
    }

    /// `loadMenuTypography`: builds on the console font's classic
    /// charset, cached (failures included) like the TS promise.
    pub fn load_menu_typography(&mut self, host: &mut impl AssetHost, presentation: &str) -> Result<MenuTypographyLoad, String> {
        if let Some(cached) = &self.typography_cache {
            return cached.clone();
        }
        let outcome = (|| {
            let font = self.load_console_font(host, presentation)?;
            let policy = self.image_policy.clone();
            let loaded = host.load_menu_typography(&font.classic, policy.as_ref())?;
            self.loaded_typography_handle = Some(loaded.handle.clone());
            Ok(loaded)
        })();
        self.typography_cache = Some(outcome.clone());
        outcome
    }

    /// `materialMovie`: cached per content+path; absent, non-movie,
    /// and undecodable paths cache as `None` (default-image fallback,
    /// never fatal). Closed assets are the only error.
    pub fn material_movie(
        &mut self,
        host: &mut impl AssetHost,
        content: &str,
        argument: &str,
    ) -> Result<Option<MaterialMovie>, String> {
        if self.closed {
            return Err(ASSETS_CLOSED.to_string());
        }
        let path = material_movie_path(argument);
        let key = cache_key(content, &path);
        if let Some(cached) = self.movies.get(&key) {
            return Ok(cached.clone());
        }
        let outcome = if !is_material_movie(&path) {
            None
        } else {
            host.movie_dimensions(content, &path).map(|(width, height)| MaterialMovie {
                key: key.clone(),
                path: path.clone(),
                width,
                height,
                tmu: 0,
                looping: true,
                silent: true,
            })
        };
        if outcome.is_some() {
            self.active_movies.insert(key.clone());
        }
        self.movies.insert(key, outcome.clone());
        Ok(outcome)
    }

    /// `model`: cached per content+path, failures uncached. Cache
    /// hits return before any closed check (close empties the cache,
    /// so post-close misses fail through `provider`).
    pub fn model(&mut self, host: &mut impl AssetHost, content: &str, path: &str) -> Result<ModelAsset, String> {
        let key = cache_key(content, path);
        if let Some(cached) = self.models.get(&key) {
            return Ok(cached.clone());
        }
        let family = self.provider(content, host)?;
        let asset = if path.starts_with('*') {
            let index = inline_model_index(path, host.world_model_count())?;
            if !host.has_world_model(index) {
                return Err(missing_inline_model(path));
            }
            self.require_world()?;
            ModelAsset {
                key: key.clone(),
                family,
                resource: ModelResource::MapGeometry,
                kind: ModelAssetKind::Inline { index },
                brush_scene: ModelBrushScene::SharedWorld,
            }
        } else {
            let bytes = host
                .open_model_bytes(content, path)
                .ok_or_else(|| model_absent(content, path))?;
            let resource = ModelResource::Asset {
                content: content.to_string(),
                path: path.to_string(),
            };
            if is_brush_model(path) {
                let bsp = classify_bsp(&bytes)?;
                let light = if bsp == BspKind::Q2 {
                    Some(light_modulate(host.model_asset_family(content, path).unwrap_or(family)))
                } else {
                    None
                };
                self.brush_scenes.push(key.clone());
                ModelAsset {
                    key: key.clone(),
                    family,
                    resource,
                    kind: ModelAssetKind::BrushFile { bsp, light_modulate: light },
                    brush_scene: ModelBrushScene::OwnScene,
                }
            } else {
                let enhanced = load_model_replacement(family, &self.model_policy);
                let has_variants = host.load_file_model(content, path, enhanced)?;
                if has_variants {
                    self.model_variants.insert(key.clone(), content.to_string());
                    self.variant_order.push(key.clone());
                }
                ModelAsset {
                    key: key.clone(),
                    family,
                    resource,
                    kind: ModelAssetKind::File { enhanced, has_variants },
                    brush_scene: ModelBrushScene::None,
                }
            }
        };
        self.models.insert(key, asset.clone());
        Ok(asset)
    }

    /// Cache keys of file-brush scenes, in load order.
    pub fn brush_scenes(&self) -> &[String] {
        &self.brush_scenes
    }

    /// Variant cache key -> owning content (`modelVariants`).
    pub fn model_variants(&self) -> &HashMap<String, String> {
        &self.model_variants
    }

    /// Keys of movies with live playback (`activeMovies`).
    pub fn active_movies(&self) -> &HashSet<String> {
        &self.active_movies
    }

    pub fn load_world(&mut self) -> bool {
        if self.world_loaded {
            return false;
        }
        self.world_loaded = true;
        true
    }

    /// `loadWorld`: returns the loaded world's options on repeat
    /// calls; first calls resolve the presentation provider (closed
    /// or unknown content fails there) and latch the Q2 options.
    pub fn load_world_scene(
        &mut self,
        host: &mut impl AssetHost,
        presentation: &str,
        is_q2_bsp: bool,
        sky: Option<&str>,
        map_family: GameFamily,
    ) -> Result<WorldLoadOptions, String> {
        if let Some(options) = &self.world_options {
            return Ok(options.clone());
        }
        self.provider(presentation, host)?;
        let options = world_load_options(is_q2_bsp, sky, map_family);
        self.store_world(presentation, options.clone());
        Ok(options)
    }

    /// `loadWorld` with the worldspawn sky read from the world's
    /// entity text (parsed unconditionally, as TS parses it before
    /// choosing Q2 options).
    pub fn load_world_scene_from_entities(
        &mut self,
        host: &mut impl AssetHost,
        presentation: &str,
        is_q2_bsp: bool,
        entities: &str,
        map_family: GameFamily,
    ) -> Result<WorldLoadOptions, String> {
        if let Some(options) = &self.world_options {
            return Ok(options.clone());
        }
        self.provider(presentation, host)?;
        let sky = worldspawn_sky(entities)?;
        let options = world_load_options(is_q2_bsp, sky.as_deref(), map_family);
        self.store_world(presentation, options.clone());
        Ok(options)
    }

    fn store_world(&mut self, presentation: &str, options: WorldLoadOptions) {
        self.world_options = Some(options);
        self.world_loaded = true;
        self.world_provider = Some(presentation.to_string());
        self.presentation_content = Some(presentation.to_string());
    }

    /// Presentation content recorded by `loadWorld`.
    pub fn presentation_content(&self) -> Option<&str> {
        self.presentation_content.as_deref()
    }

    /// `prepareImageRefresh`: only one pending refresh at a time.
    pub fn begin_refresh(&mut self) -> Result<(), String> {
        if self.closed {
            return Err(ASSETS_CLOSED.to_string());
        }
        if self.refresh_pending || !self.retired.is_empty() {
            return Err("Previous image refresh has not finished rebinding".to_string());
        }
        self.refresh_pending = true;
        Ok(())
    }

    pub fn finish_refresh(&mut self) {
        self.refresh_pending = false;
    }

    /// `finishImageRefresh`: runs the retired disposals a commit
    /// queued, in registration order. Disposals queued while running
    /// wait for the next call (the `CleanupStack` snapshot).
    pub fn finish_image_refresh(&mut self, host: &mut impl AssetHost) {
        let retired = std::mem::take(&mut self.retired);
        for cleanup in retired {
            match cleanup {
                RetiredCleanup::Textures { content } => host.dispose_retired_textures(&content),
                RetiredCleanup::Fonts { handle } => {
                    if let Some(handle) = handle {
                        host.close_fonts(&handle);
                    }
                }
                RetiredCleanup::Typography { handle } => {
                    if let Some(handle) = handle {
                        host.close_typography(&handle);
                    }
                }
            }
        }
    }

    fn stage_provider(
        &mut self,
        host: &mut impl AssetHost,
        staged: &mut Vec<String>,
        policy: &ImagePolicy,
        content: &str,
    ) -> Result<GameFamily, String> {
        if staged.iter().any(|staged| staged == content) {
            return self.provider(content, host);
        }
        let family = self.provider(content, host)?;
        host.stage_provider_replacement(content, policy)?;
        // TS records the replacement before preparing it, so a
        // prepare failure still discards this provider.
        staged.push(content.to_string());
        host.prepare_texture_replacement(content)?;
        host.prepare_shader_replacement(content)?;
        Ok(family)
    }

    /// `prepareImageRefresh`: stages strict replacement textures and
    /// shaders for every loaded provider, replacement model variants
    /// when the model policy's load flags change, world and remap
    /// image replacements, and fresh fonts/typography under the new
    /// policy. Any failure discards everything staged so far.
    pub fn prepare_image_refresh(
        &mut self,
        host: &mut impl AssetHost,
        presentation: &str,
        policy: ImagePolicy,
        model_policy: Option<ModelReplacementPolicy>,
    ) -> Result<PreparedImages, String> {
        if self.closed {
            return Err(ASSETS_CLOSED.to_string());
        }
        if !self.retired.is_empty() {
            return Err("Previous image refresh has not finished rebinding".to_string());
        }
        let model_policy = model_policy.unwrap_or_else(|| self.model_policy.clone());
        let mut parts = PreparedParts::default();
        match self.build_prepared_images(host, presentation, &policy, &model_policy, &mut parts) {
            Ok(prepared) => Ok(prepared),
            Err(error) => {
                if let Some(typography) = &parts.typography {
                    host.close_typography(&typography.handle);
                }
                if let Some(fonts) = &parts.fonts {
                    host.close_fonts(&fonts.handle);
                }
                for world in &parts.worlds {
                    host.close_world_replacement(world);
                }
                for content in &parts.staged {
                    host.discard_shader_replacement(content);
                    host.dispose_staged_textures(content);
                }
                Err(error)
            }
        }
    }

    fn build_prepared_images(
        &mut self,
        host: &mut impl AssetHost,
        presentation: &str,
        policy: &ImagePolicy,
        model_policy: &ModelReplacementPolicy,
        parts: &mut PreparedParts,
    ) -> Result<PreparedImages, String> {
        for content in self.provider_order.clone() {
            self.stage_provider(host, &mut parts.staged, policy, &content)?;
        }
        let mut model_commits: Vec<(String, String, bool)> = Vec::new();
        if model_policy.q1_enhanced != self.model_policy.q1_enhanced || model_policy.q2_load != self.model_policy.q2_load {
            for variant_key in self.variant_order.clone() {
                let Some(content) = self.model_variants.get(&variant_key).cloned() else {
                    continue;
                };
                let family = self.stage_provider(host, &mut parts.staged, policy, &content)?;
                let enhanced = load_model_replacement(family, model_policy);
                if enhanced == load_model_replacement(family, &self.model_policy) {
                    continue;
                }
                host.prepare_model_variant_replacement(&variant_key, &content, enhanced)?;
                model_commits.push((variant_key, content, enhanced));
            }
        }
        let mut worlds: Vec<String> = Vec::new();
        if self.world_loaded {
            worlds.push(CURRENT_WORLD_KEY.to_string());
        }
        worlds.extend(self.brush_scenes.iter().cloned());
        for world in worlds {
            let content = if world == CURRENT_WORLD_KEY {
                self.world_provider.clone()
            } else {
                world.split('\0').next().map(str::to_string)
            };
            let content = content
                .filter(|content| parts.staged.iter().any(|staged| staged == content))
                .ok_or_else(|| WORLD_PROVIDER_ABSENT.to_string())?;
            let remaps = host.prepare_world_images(&world, &content)?;
            for remap in &remaps {
                if !parts.staged.iter().any(|staged| staged == remap) {
                    return Err(REMAP_PROVIDER_ABSENT.to_string());
                }
            }
            parts.worlds.push(world);
        }
        host.prepare_remap_refresh(&parts.staged)?;
        let family = self.provider(presentation, host)?;
        let rerelease = host.content_rerelease(presentation);
        let fonts = host.load_menu_font(presentation, family, rerelease, Some(policy))?;
        let classic = fonts.font.classic.clone();
        parts.fonts = Some(fonts);
        parts.typography = Some(host.load_menu_typography(&classic, Some(policy))?);
        let fonts = parts.fonts.take();
        let typography = parts.typography.take();
        let (fonts, typography) = match (fonts, typography) {
            (Some(fonts), Some(typography)) => (fonts, typography),
            _ => return Err(REFRESH_NOT_PREPARED.to_string()),
        };
        Ok(PreparedImages {
            font: fonts.font,
            fonts_handle: fonts.handle,
            typography,
            policy: policy.clone(),
            model_policy: model_policy.clone(),
            providers: std::mem::take(&mut parts.staged),
            model_commits,
            worlds: std::mem::take(&mut parts.worlds),
        })
    }

    /// Commit of [`PreparedImages`]: validates remaps, worlds, then
    /// shaders, commits model variants, swaps each provider's
    /// shaders (retiring the previous textures), commits worlds and
    /// remaps, and swaps fonts, typography, and both policies,
    /// retiring the previous fonts and typography.
    pub fn commit_image_refresh(&mut self, host: &mut impl AssetHost, prepared: &PreparedImages) -> Result<(), String> {
        host.validate_remap_refresh(&prepared.providers)?;
        for world in &prepared.worlds {
            host.validate_world_images(world)?;
        }
        for content in &prepared.providers {
            host.validate_shader_replacement(content)?;
        }
        for (variant_key, content, enhanced) in &prepared.model_commits {
            host.commit_model_variant(variant_key, content, *enhanced);
        }
        for content in &prepared.providers {
            host.commit_shader_replacement(content);
            if !self.active_textures.iter().any(|active| active == content) {
                self.active_textures.push(content.clone());
            }
            self.retired.push(RetiredCleanup::Textures { content: content.clone() });
        }
        for world in &prepared.worlds {
            host.commit_world_images(world);
        }
        host.commit_remap_refresh(&prepared.providers);
        let previous_fonts = self.fonts_handle.take();
        let previous_typography = self.loaded_typography_handle.take();
        self.retired.push(RetiredCleanup::Fonts { handle: previous_fonts });
        self.retired.push(RetiredCleanup::Typography { handle: previous_typography });
        self.fonts_handle = Some(prepared.fonts_handle.clone());
        self.font_cache = Some(Ok(prepared.font.clone()));
        self.loaded_typography_handle = Some(prepared.typography.handle.clone());
        self.typography_cache = Some(Ok(prepared.typography.clone()));
        self.image_policy = Some(prepared.policy.clone());
        self.model_policy = prepared.model_policy.clone();
        Ok(())
    }

    /// Discard of [`PreparedImages`]: closes the prepared typography
    /// and fonts, the world replacements, and every staged provider,
    /// leaving current state untouched.
    pub fn discard_image_refresh(&mut self, host: &mut impl AssetHost, prepared: &PreparedImages) {
        host.close_typography(&prepared.typography.handle);
        host.close_fonts(&prepared.fonts_handle);
        for world in &prepared.worlds {
            host.close_world_replacement(world);
        }
        for content in &prepared.providers {
            host.discard_shader_replacement(content);
            host.dispose_staged_textures(content);
        }
    }

    /// `close` with host disposals, in TS order: retired disposals,
    /// texture loaders, material movies, typography, fonts, the
    /// world, brush scenes, then the image registry.
    pub fn close_with(&mut self, host: &mut impl AssetHost) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.finish_image_refresh(host);
        for content in self.active_textures.clone() {
            host.close_textures(&content);
        }
        for key in self.active_movies.clone() {
            host.close_material_movie(&key);
        }
        if let Some(handle) = self.loaded_typography_handle.clone() {
            host.close_typography(&handle);
        }
        if let Some(handle) = self.fonts_handle.clone() {
            host.close_fonts(&handle);
        }
        if self.world_loaded {
            host.close_world_scene(CURRENT_WORLD_KEY);
        }
        for key in self.brush_scenes.clone() {
            host.close_world_scene(&key);
        }
        host.close_images();
        self.clear_after_close();
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.finish_refresh();
        self.clear_after_close();
    }

    fn clear_after_close(&mut self) {
        self.refresh_pending = false;
        self.retired.clear();
        self.active_textures.clear();
        self.active_movies.clear();
        self.movies.clear();
        self.loaded_typography_handle = None;
        self.typography_cache = None;
        self.fonts_handle = None;
        self.font_cache = None;
        self.world_loaded = false;
        self.world_options = None;
        self.world_provider = None;
        self.brush_scenes.clear();
        self.providers.clear();
        self.provider_order.clear();
        self.palettes.clear();
        self.provider_profiles.clear();
        self.models.clear();
        self.model_variants.clear();
        self.variant_order.clear();
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host;

    impl AssetHost for Host {
        fn provider_family(&self, content: &str) -> Option<GameFamily> {
            match content {
                "q1:classic" => Some(GameFamily::Q1),
                "q2:classic" => Some(GameFamily::Q2),
                "q3:classic" => Some(GameFamily::Q3),
                _ => None,
            }
        }
        fn load_shaders(&mut self, _content: &str, _paths: &[String]) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn palette_paths_by_family() {
        assert_eq!(palette_path(GameFamily::Q1), Some("gfx/palette.lmp"));
        assert_eq!(palette_path(GameFamily::Q2), Some("pics/colormap.pcx"));
        assert_eq!(palette_path(GameFamily::Q3), None);
        assert!(palette_missing(GameFamily::Q1).contains("gfx/palette.lmp"));
    }

    #[test]
    fn shader_order_keeps_mount_priority_and_dedups() {
        let sources = vec![
            ShaderSource::Archive(vec![(2, "scripts/b.shader".to_string()), (1, "SCRIPTS/A.SHADER".to_string())]),
            ShaderSource::Directory(vec!["c.shader".to_string(), "A.shader".to_string()]),
        ];
        assert_eq!(
            order_shader_paths(&sources),
            vec!["SCRIPTS/A.SHADER", "scripts/b.shader", "scripts/c.shader"]
        );
    }

    #[test]
    fn shader_script_test() {
        assert!(is_shader_script("scripts/prog.shader"));
        assert!(is_shader_script("SCRIPTS/PROG.SHADER"));
        assert!(!is_shader_script("scripts/sub/prog.shader"));
        assert!(!is_shader_script("other/prog.shader"));
        assert!(!is_shader_script("scripts/prog.cfg"));
    }

    #[test]
    fn shader_names_sort_case_insensitively() {
        let names = vec!["b.shader".to_string(), "A.shader".to_string()];
        assert_eq!(sort_shader_names(&names), vec!["A.shader", "b.shader"]);
    }

    #[test]
    fn material_movie_paths() {
        assert_eq!(material_movie_path("intro"), "video/intro");
        assert_eq!(material_movie_path("video/intro"), "video/intro");
        assert_eq!(material_movie_path("dir\\intro"), "dir\\intro");
        assert_eq!(material_movie_path("intro\0junk"), "video/intro");
        assert!(is_material_movie("video/intro.roq"));
        assert!(is_material_movie("video/intro.CIN"));
        assert!(is_material_movie("video/intro.ogv"));
        assert!(!is_material_movie("video/intro.mp4"));
    }

    #[test]
    fn light_modulate_by_family() {
        assert_eq!(light_modulate(GameFamily::Q2), 2.0);
        assert_eq!(light_modulate(GameFamily::Q1), 1.0);
        assert_eq!(light_modulate(GameFamily::Q3), 1.0);
    }

    #[test]
    fn model_addressing() {
        assert_eq!(model_address("*3"), ModelAddress::Inline { index: 3 });
        assert_eq!(model_address("*x"), ModelAddress::File { path: "*x".to_string() });
        assert_eq!(
            model_address("models/monster/tris.md2"),
            ModelAddress::File { path: "models/monster/tris.md2".to_string() }
        );
        assert!(is_brush_model("maps/dm1.bsp"));
        assert!(!is_brush_model("models/monster/tris.md2"));
    }

    #[test]
    fn providers_cache_and_close() {
        let mut assets = ApplicationAssets::new();
        let mut host = Host;
        assert_eq!(assets.provider("q1:classic", &mut host).unwrap(), GameFamily::Q1);
        assert_eq!(assets.provider("q1:classic", &mut host).unwrap(), GameFamily::Q1);
        assert!(assets.provider("missing", &mut host).is_err());
        assets.close();
        assert!(assets.is_closed());
        assert_eq!(
            assets.provider("q1:classic", &mut host),
            Err("Application assets are closed".to_string())
        );
        assets.close();
    }

    #[test]
    fn refresh_state_machine() {
        let mut assets = ApplicationAssets::new();
        assert!(assets.begin_refresh().is_ok());
        assert_eq!(
            assets.begin_refresh(),
            Err("Previous image refresh has not finished rebinding".to_string())
        );
        assets.finish_refresh();
        assert!(assets.begin_refresh().is_ok());
        assets.finish_refresh();
        assets.close();
        assert_eq!(
            assets.begin_refresh(),
            Err("Application assets are closed".to_string())
        );
    }

    #[test]
    fn warn_once_reports_each_key_once() {
        let mut assets = ApplicationAssets::new();
        assert!(assets.warn_once("missing-shader"));
        assert!(!assets.warn_once("missing-shader"));
        assert!(assets.warn_once("missing-sound"));
    }

    #[test]
    fn world_loads_once() {
        let mut assets = ApplicationAssets::new();
        assert!(assets.load_world());
        assert!(!assets.load_world());
    }
}
