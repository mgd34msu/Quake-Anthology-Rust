// SPDX-License-Identifier: GPL-2.0-or-later
//! Ordered backend operations and shader data.
//! Port of `src/contracts/render.ts`.
//!
//! `Rect` is shared with [`crate::ui`]: `ui.ts` imports it from
//! `render.ts`, so the single definition lives in `ui` and is
//! re-exported here. Resource references use
//! [`crate::content::ResolvedResourceReferenceStripped`] (the
//! stripped row the contracts crate carries); the full
//! `ResolvedResourceReference` surface is owned by `quake-content`.

pub use crate::ui::Rect;

use crate::content::ResolvedResourceReferenceStripped;
use crate::identity::{SeatId, SessionId};
use crate::math::{Mat4, Plane, Vec2, Vec3, Vec4};
use crate::scene::DecoupledLightmap;
use crate::time::SourceTime;

/// `ImageLevel` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageLevel {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}

/// `DepthImageLevel` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DepthImageLevel {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<f32>,
}

/// `Palette` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub colors: Vec<u8>,
    pub source: ResolvedResourceReferenceStripped,
}

/// `PaletteTransparency` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteTransparency {
    Opaque,
    Index { index: i32 },
    Q1Fence { index: i32 },
}

/// `RenderImage` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum RenderImage {
    Indexed8 {
        levels: Vec<ImageLevel>,
        palette: Palette,
        transparency: PaletteTransparency,
        fullbright: Option<FullbrightRange>,
        translation: Option<Vec<u8>>,
    },
    Rgba8 {
        levels: Vec<ImageLevel>,
        border_color: Vec4,
    },
    Depth32f {
        levels: Vec<DepthImageLevel>,
    },
}

/// `RenderImage.fullbright` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FullbrightRange {
    pub first: i32,
    pub last: i32,
}

/// `TextureFilter` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextureFilter {
    Nearest,
    Linear,
    NearestMipmapNearest,
    LinearMipmapNearest,
    NearestMipmapLinear,
    LinearMipmapLinear,
}

impl TextureFilter {
    pub fn name(self) -> &'static str {
        match self {
            TextureFilter::Nearest => "nearest",
            TextureFilter::Linear => "linear",
            TextureFilter::NearestMipmapNearest => "nearest-mipmap-nearest",
            TextureFilter::LinearMipmapNearest => "linear-mipmap-nearest",
            TextureFilter::NearestMipmapLinear => "nearest-mipmap-linear",
            TextureFilter::LinearMipmapLinear => "linear-mipmap-linear",
        }
    }

    pub fn from_name(name: &str) -> Option<TextureFilter> {
        match name {
            "nearest" => Some(TextureFilter::Nearest),
            "linear" => Some(TextureFilter::Linear),
            "nearest-mipmap-nearest" => Some(TextureFilter::NearestMipmapNearest),
            "linear-mipmap-nearest" => Some(TextureFilter::LinearMipmapNearest),
            "nearest-mipmap-linear" => Some(TextureFilter::NearestMipmapLinear),
            "linear-mipmap-linear" => Some(TextureFilter::LinearMipmapLinear),
            _ => None,
        }
    }
}

/// `TextureSampling` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureSampling {
    pub wrap: TextureWrap,
    pub filter: TextureFilter,
}

/// `TextureSampling.wrap` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureWrap {
    Repeat,
    Clamp,
}

impl TextureWrap {
    pub fn name(self) -> &'static str {
        match self {
            TextureWrap::Repeat => "repeat",
            TextureWrap::Clamp => "clamp",
        }
    }

    pub fn from_name(name: &str) -> Option<TextureWrap> {
        match name {
            "repeat" => Some(TextureWrap::Repeat),
            "clamp" => Some(TextureWrap::Clamp),
            _ => None,
        }
    }
}

/// `RendererResourceOwner` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RendererResourceOwner {
    pub identity: String,
    pub session: SessionId,
    pub generation: u64,
}

/// `RendererImage` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RendererImage {
    pub owner: RendererResourceOwner,
    pub ordinal: i64,
    pub source: RendererImageSource,
    pub width: i32,
    pub height: i32,
}

/// `RendererImage.source` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RendererImageSource {
    Resource { resource: ResolvedResourceReferenceStripped },
    Generated { name: String },
}

/// `ImageResourceOperation` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ImageResourceOperation {
    CreateImage {
        image: RendererImage,
        content: RenderImage,
        sampling: TextureSampling,
    },
    UpdateImage {
        image: RendererImage,
        /// Pixel encoding and palette remain those selected by `create-image`.
        level: i32,
        content: ImageLevelUpdate,
    },
    ReleaseImage { image: RendererImage },
    TextureMode { filter: TextureFilter },
}

/// `ImageResourceOperation::UpdateImage.content` in
/// `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ImageLevelUpdate {
    Color(ImageLevel),
    Depth(DepthImageLevel),
}

/// `BlendFactor` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendFactor {
    Zero,
    One,
    SrcColor,
    OneMinusSrcColor,
    DstColor,
    OneMinusDstColor,
    SrcAlpha,
    OneMinusSrcAlpha,
    DstAlpha,
    OneMinusDstAlpha,
    SrcAlphaSaturate,
}

impl BlendFactor {
    pub fn name(self) -> &'static str {
        match self {
            BlendFactor::Zero => "zero",
            BlendFactor::One => "one",
            BlendFactor::SrcColor => "src-color",
            BlendFactor::OneMinusSrcColor => "one-minus-src-color",
            BlendFactor::DstColor => "dst-color",
            BlendFactor::OneMinusDstColor => "one-minus-dst-color",
            BlendFactor::SrcAlpha => "src-alpha",
            BlendFactor::OneMinusSrcAlpha => "one-minus-src-alpha",
            BlendFactor::DstAlpha => "dst-alpha",
            BlendFactor::OneMinusDstAlpha => "one-minus-dst-alpha",
            BlendFactor::SrcAlphaSaturate => "src-alpha-saturate",
        }
    }

    pub fn from_name(name: &str) -> Option<BlendFactor> {
        match name {
            "zero" => Some(BlendFactor::Zero),
            "one" => Some(BlendFactor::One),
            "src-color" => Some(BlendFactor::SrcColor),
            "one-minus-src-color" => Some(BlendFactor::OneMinusSrcColor),
            "dst-color" => Some(BlendFactor::DstColor),
            "one-minus-dst-color" => Some(BlendFactor::OneMinusDstColor),
            "src-alpha" => Some(BlendFactor::SrcAlpha),
            "one-minus-src-alpha" => Some(BlendFactor::OneMinusSrcAlpha),
            "dst-alpha" => Some(BlendFactor::DstAlpha),
            "one-minus-dst-alpha" => Some(BlendFactor::OneMinusDstAlpha),
            "src-alpha-saturate" => Some(BlendFactor::SrcAlphaSaturate),
            _ => None,
        }
    }
}

/// `RenderState.depthTest` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DepthTest {
    LessEqual,
    Equal,
    Always,
}

impl DepthTest {
    pub fn name(self) -> &'static str {
        match self {
            DepthTest::LessEqual => "less-equal",
            DepthTest::Equal => "equal",
            DepthTest::Always => "always",
        }
    }

    pub fn from_name(name: &str) -> Option<DepthTest> {
        match name {
            "less-equal" => Some(DepthTest::LessEqual),
            "equal" => Some(DepthTest::Equal),
            "always" => Some(DepthTest::Always),
            _ => None,
        }
    }
}

/// `RenderState.alphaTest` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlphaTest {
    None,
    Gt0,
    Lt128,
    Ge128,
}

impl AlphaTest {
    pub fn name(self) -> &'static str {
        match self {
            AlphaTest::None => "none",
            AlphaTest::Gt0 => "gt0",
            AlphaTest::Lt128 => "lt128",
            AlphaTest::Ge128 => "ge128",
        }
    }

    pub fn from_name(name: &str) -> Option<AlphaTest> {
        match name {
            "none" => Some(AlphaTest::None),
            "gt0" => Some(AlphaTest::Gt0),
            "lt128" => Some(AlphaTest::Lt128),
            "ge128" => Some(AlphaTest::Ge128),
            _ => None,
        }
    }
}

/// `RenderState.cull` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CullMode {
    None,
    Back,
    Front,
}

impl CullMode {
    pub fn name(self) -> &'static str {
        match self {
            CullMode::None => "none",
            CullMode::Back => "back",
            CullMode::Front => "front",
        }
    }

    pub fn from_name(name: &str) -> Option<CullMode> {
        match name {
            "none" => Some(CullMode::None),
            "back" => Some(CullMode::Back),
            "front" => Some(CullMode::Front),
            _ => None,
        }
    }
}

/// `RenderState` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderState {
    pub blend: BlendPair,
    pub depth_test: DepthTest,
    pub depth_write: bool,
    pub alpha_test: AlphaTest,
    pub cull: CullMode,
    pub depth_range: [f64; 2],
    pub polygon_offset: Option<PolygonOffset>,
}

/// `RenderState.blend` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlendPair {
    pub source: BlendFactor,
    pub destination: BlendFactor,
}

/// `RenderState.polygonOffset` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PolygonOffset {
    pub factor: f64,
    pub units: f64,
}

impl RenderState {
    /// Opaque, depth-writing, back-face-culling state used for
    /// ordinary scene geometry.
    pub fn opaque() -> RenderState {
        RenderState {
            blend: BlendPair { source: BlendFactor::One, destination: BlendFactor::Zero },
            depth_test: DepthTest::LessEqual,
            depth_write: true,
            alpha_test: AlphaTest::None,
            cull: CullMode::Back,
            depth_range: [0.0, 1.0],
            polygon_offset: None,
        }
    }
}

/// `Waveform` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Waveform {
    pub kind: WaveformKind,
    pub base: f64,
    pub amplitude: f64,
    pub phase: f64,
    pub frequency: f64,
}

/// `Waveform.kind` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaveformKind {
    None,
    Sin,
    Square,
    Triangle,
    Sawtooth,
    InverseSawtooth,
    Noise,
}

impl WaveformKind {
    pub fn name(self) -> &'static str {
        match self {
            WaveformKind::None => "none",
            WaveformKind::Sin => "sin",
            WaveformKind::Square => "square",
            WaveformKind::Triangle => "triangle",
            WaveformKind::Sawtooth => "sawtooth",
            WaveformKind::InverseSawtooth => "inversesawtooth",
            WaveformKind::Noise => "noise",
        }
    }

    pub fn from_name(name: &str) -> Option<WaveformKind> {
        match name {
            "none" => Some(WaveformKind::None),
            "sin" => Some(WaveformKind::Sin),
            "square" => Some(WaveformKind::Square),
            "triangle" => Some(WaveformKind::Triangle),
            "sawtooth" => Some(WaveformKind::Sawtooth),
            "inversesawtooth" => Some(WaveformKind::InverseSawtooth),
            "noise" => Some(WaveformKind::Noise),
            _ => None,
        }
    }
}

/// `ColorGenerator` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ColorGenerator {
    Identity,
    IdentityLighting,
    Entity,
    OneMinusEntity,
    Vertex,
    ExactVertex,
    LightingDiffuse,
    OneMinusVertex,
    Const { color: Vec3 },
    Wave { wave: Waveform },
}

impl ColorGenerator {
    pub fn name(&self) -> &'static str {
        match self {
            ColorGenerator::Identity => "identity",
            ColorGenerator::IdentityLighting => "identitylighting",
            ColorGenerator::Entity => "entity",
            ColorGenerator::OneMinusEntity => "oneminusentity",
            ColorGenerator::Vertex => "vertex",
            ColorGenerator::ExactVertex => "exactvertex",
            ColorGenerator::LightingDiffuse => "lightingdiffuse",
            ColorGenerator::OneMinusVertex => "oneminusvertex",
            ColorGenerator::Const { .. } => "const",
            ColorGenerator::Wave { .. } => "wave",
        }
    }
}

/// `AlphaGenerator` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum AlphaGenerator {
    Identity,
    Entity,
    OneMinusEntity,
    Vertex,
    LightingSpecular,
    OneMinusVertex,
    Const { alpha: f64 },
    Wave { wave: Waveform },
    Portal { range: f64 },
}

impl AlphaGenerator {
    pub fn name(&self) -> &'static str {
        match self {
            AlphaGenerator::Identity => "identity",
            AlphaGenerator::Entity => "entity",
            AlphaGenerator::OneMinusEntity => "oneminusentity",
            AlphaGenerator::Vertex => "vertex",
            AlphaGenerator::LightingSpecular => "lightingspecular",
            AlphaGenerator::OneMinusVertex => "oneminusvertex",
            AlphaGenerator::Const { .. } => "const",
            AlphaGenerator::Wave { .. } => "wave",
            AlphaGenerator::Portal { .. } => "portal",
        }
    }
}

/// `TexCoordGenerator` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TexCoordGenerator {
    Texture,
    Lightmap,
    Environment,
    Vector { s: Vec3, t: Vec3 },
}

/// `TexCoordModifier` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum TexCoordModifier {
    Scale { amount: Vec2 },
    Scroll { amount: Vec2 },
    Stretch { wave: Waveform },
    Turb { wave: Waveform },
    Rotate { degrees_per_second: f64 },
    Transform { matrix: [f64; 4], translation: Vec2 },
    EntityTranslate,
    None,
}

/// `ShaderMap` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ShaderMap {
    Image { name: String, clamp: bool },
    Lightmap,
    WhiteImage,
    None,
    Animation { frequency: f64, frames: Vec<String> },
    Video { name: String },
}

/// `ShaderStage` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderStage {
    pub map: ShaderMap,
    pub blend: BlendPair,
    pub depth_test: DepthTest,
    pub depth_write: bool,
    pub alpha_test: AlphaTest,
    pub detail: bool,
    pub color: ColorGenerator,
    pub alpha: AlphaGenerator,
    pub coordinates: TexCoordGenerator,
    pub modifiers: Vec<TexCoordModifier>,
    /// Original parser fields survive repeated directives and
    /// `FinishShader` changes.
    pub source_state: ShaderSourceState,
}

/// `ShaderStage.sourceState` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderSourceState {
    pub active: bool,
    pub state_bits: i64,
    pub rgb_gen: i64,
    pub alpha_gen: i64,
    pub tc_gen: i64,
    pub rgb_wave: Waveform,
    pub alpha_wave: Waveform,
    pub is_lightmap: bool,
    pub vertex_lightmap: bool,
}

/// `VertexDeformation` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum VertexDeformation {
    ProjectionShadow,
    AutoSprite,
    AutoSprite2,
    None,
    Text { index: i32 },
    Wave { spread: f64, wave: Waveform },
    Normal { amplitude: f64, frequency: f64 },
    Move { direction: Vec3, wave: Waveform },
    Bulge { width: f64, height: f64, speed: f64 },
}

/// `SurfaceLighting` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SurfaceLighting {
    Unlit,
    Vertex,
    Lightmap { image: RendererImage, styles: Vec<i32> },
    DecoupledLightmap { image: RendererImage, styles: Vec<i32>, mapping: DecoupledLightmap },
}

/// `RenderMaterial` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum RenderMaterial {
    Q1 {
        name: String,
        texture: RendererImage,
        lighting: SurfaceLighting,
        animation: Vec<MaterialAnimation>,
        alternate_animation: Vec<MaterialAnimation>,
        surface: Q1SurfaceKind,
        alpha: f64,
    },
    Q2 {
        name: String,
        frames: Vec<RendererImage>,
        lighting: SurfaceLighting,
        surface_flags: i64,
        material: String,
        flowing: bool,
        warp: bool,
        alpha: f64,
    },
    Q3 {
        name: String,
        stages: Vec<ShaderStage>,
        deformations: Vec<VertexDeformation>,
        surface_parameters: Vec<String>,
        sort: Option<i32>,
        cull: CullMode,
        polygon_offset: bool,
        no_mipmaps: bool,
        no_picmip: bool,
        entity_mergeable: bool,
        portal_range: f64,
        clamp_time: f64,
        sky: Option<Q3Sky>,
        fog: Option<Q3MaterialFog>,
        sun: Option<Q3Sun>,
    },
}

/// One `RenderMaterial::Q1.animation` entry in
/// `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialAnimation {
    pub image: RendererImage,
    pub start_tenths: i32,
    pub end_tenths: i32,
}

/// `RenderMaterial::Q1.surface` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1SurfaceKind {
    Ordinary,
    Sky,
    Water,
    Slime,
    Lava,
    Teleport,
    Fence,
}

impl Q1SurfaceKind {
    pub fn name(self) -> &'static str {
        match self {
            Q1SurfaceKind::Ordinary => "ordinary",
            Q1SurfaceKind::Sky => "sky",
            Q1SurfaceKind::Water => "water",
            Q1SurfaceKind::Slime => "slime",
            Q1SurfaceKind::Lava => "lava",
            Q1SurfaceKind::Teleport => "teleport",
            Q1SurfaceKind::Fence => "fence",
        }
    }

    pub fn from_name(name: &str) -> Option<Q1SurfaceKind> {
        match name {
            "ordinary" => Some(Q1SurfaceKind::Ordinary),
            "sky" => Some(Q1SurfaceKind::Sky),
            "water" => Some(Q1SurfaceKind::Water),
            "slime" => Some(Q1SurfaceKind::Slime),
            "lava" => Some(Q1SurfaceKind::Lava),
            "teleport" => Some(Q1SurfaceKind::Teleport),
            "fence" => Some(Q1SurfaceKind::Fence),
            _ => None,
        }
    }
}

/// `RenderMaterial::Q3.sky` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3Sky {
    pub outer_box: Option<String>,
    pub inner_box: Option<String>,
    pub cloud_height: f64,
}

/// `RenderMaterial::Q3.fog` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3MaterialFog {
    pub color: Vec3,
    pub depth_for_opaque: f64,
}

/// `RenderMaterial::Q3.sun` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3Sun {
    pub color: Vec3,
    pub intensity: f64,
    pub azimuth: f64,
    pub elevation: f64,
}

/// `RenderVertex` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderVertex {
    pub position: Vec4,
    pub tex_coord: Vec2,
    pub color: Vec4,
}

/// `MultitextureVertex` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MultitextureVertex {
    pub position: Vec4,
    pub tex_coord: Vec2,
    pub color: Vec4,
    pub tex_coord2: Vec2,
}

/// `DynamicImageSource` in `src/contracts/render.ts` (host-bound
/// image resolver).
pub trait DynamicImageSource {
    fn resolve(&mut self, apply: &mut dyn FnMut(ImageResourceOperation)) -> RendererImage;
}

/// `TextureBinding` in `src/contracts/render.ts`. The
/// `dynamic-image` variant carries a [`DynamicImageSource`] in TS;
/// here it carries the host registry id that source was resolved
/// against (the `resolve` behavior stays on the trait and on the
/// host), so batches stay `Clone`.
#[derive(Clone, Debug, PartialEq)]
pub enum TextureBinding {
    DynamicImage { source_id: String },
    BindImage { image: RendererImage },
    RetainCurrentTexture,
}

/// `TextureBundle` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct TextureBundle {
    pub binding: TextureBinding,
    pub environment: TextureEnvironment,
}

/// `TextureBundle.environment` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureEnvironment {
    Modulate,
    Add,
    Replace,
}

impl TextureEnvironment {
    pub fn name(self) -> &'static str {
        match self {
            TextureEnvironment::Modulate => "modulate",
            TextureEnvironment::Add => "add",
            TextureEnvironment::Replace => "replace",
        }
    }

    pub fn from_name(name: &str) -> Option<TextureEnvironment> {
        match name {
            "modulate" => Some(TextureEnvironment::Modulate),
            "add" => Some(TextureEnvironment::Add),
            "replace" => Some(TextureEnvironment::Replace),
            _ => None,
        }
    }
}

/// `Q2ShadowProjection` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2ShadowProjection {
    None,
    Cone { matrix: Mat4, atlas_rect: Vec4 },
    Point { atlas_rect: Vec4 },
}

/// `Q2ShadowAtlas` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ShadowAtlas {
    pub image: RendererImage,
    pub texel_size: f64,
    pub near_plane: f64,
}

/// `Q2FragmentLight` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FragmentLight {
    pub origin: Vec3,
    pub radius: f64,
    /// A negative red channel retains Q2's fullbright sentinel.
    pub color: Vec3,
    pub scale: f64,
    pub cone: Option<Q2LightCone>,
    pub shadow: Q2ShadowProjection,
}

/// `Q2FragmentLight.cone` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2LightCone {
    pub direction: Vec3,
    pub cos_half_angle: f64,
}

/// `Q2ModelShadowLight` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ModelShadowLight {
    pub origin: Vec3,
    pub radius: f64,
    pub fraction: Vec3,
    pub shadow: Q2ShadowProjection,
}

/// `BatchLighting` in `src/contracts/render.ts` ("World-space arrays
/// use the same vertex indices as the batch and survive clipping.").
#[derive(Clone, Debug, PartialEq)]
pub enum BatchLighting {
    Vertex,
    Q2World {
        world_positions: Vec<Vec3>,
        normals: Vec<Vec3>,
        atlas: Option<Q2ShadowAtlas>,
        pass: Q2WorldPass,
    },
    Q2ModelShadow {
        world_positions: Vec<Vec3>,
        lights: Vec<Q2ModelShadowLight>,
        shade_scale: f64,
        atlas: Q2ShadowAtlas,
    },
}

/// `BatchLighting::Q2World.pass` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2WorldPass {
    Lightmap { lights: Vec<Q2FragmentLight> },
    Texture { lights: Vec<Q2FragmentLight> },
    MaterialLightmap { lights: Vec<Q2FragmentLight> },
    Model { lights: Vec<Q2ModelLight>, shade_scale: Option<f64> },
}

/// `BatchLighting::Q2World pass: "model"` light (fragment light plus
/// a fraction) in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ModelLight {
    pub origin: Vec3,
    pub radius: f64,
    pub color: Vec3,
    pub scale: f64,
    pub cone: Option<Q2LightCone>,
    pub shadow: Q2ShadowProjection,
    pub fraction: Vec3,
}

/// `BatchFog` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum BatchFog {
    Exp2 { effect: Option<FogEffect>, color: Vec3, density: f64 },
    Constant { color: Vec3, amount: f64 },
}

/// `BatchFog` exp2 effect in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FogEffect {
    Color,
    None,
    Rgb,
    Alpha,
    Rgba,
    Overlay,
}

impl FogEffect {
    pub fn name(self) -> &'static str {
        match self {
            FogEffect::Color => "color",
            FogEffect::None => "none",
            FogEffect::Rgb => "rgb",
            FogEffect::Alpha => "alpha",
            FogEffect::Rgba => "rgba",
            FogEffect::Overlay => "overlay",
        }
    }

    pub fn from_name(name: &str) -> Option<FogEffect> {
        match name {
            "color" => Some(FogEffect::Color),
            "none" => Some(FogEffect::None),
            "rgb" => Some(FogEffect::Rgb),
            "alpha" => Some(FogEffect::Alpha),
            "rgba" => Some(FogEffect::Rgba),
            "overlay" => Some(FogEffect::Overlay),
            _ => None,
        }
    }
}

/// `BatchData.space` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchSpace {
    Clip,
    World,
}

/// `BatchPrimitive` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BatchPrimitive {
    Triangles,
    Lines { line_width: f64 },
}

/// Vertex payload of `DrawBatch` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum DrawBatchVertices {
    Single { vertices: Vec<RenderVertex> },
    Pair { vertices: Vec<MultitextureVertex>, second_texture: TextureBundle },
}

/// `DrawBatch` in `src/contracts/render.ts` ("Lightstyles, palettes
/// and shader time are resolved before either backend draws.").
#[derive(Clone, Debug, PartialEq)]
pub struct DrawBatch {
    pub fog: Option<BatchFog>,
    pub texture_effect: Option<String>,
    pub space: BatchSpace,
    pub indices: Vec<i32>,
    pub texture: TextureBinding,
    pub state: RenderState,
    pub lighting: BatchLighting,
    pub primitive: BatchPrimitive,
    pub vertices: DrawBatchVertices,
}

impl DrawBatch {
    pub fn vertex_count(&self) -> usize {
        match &self.vertices {
            DrawBatchVertices::Single { vertices } => vertices.len(),
            DrawBatchVertices::Pair { vertices, .. } => vertices.len(),
        }
    }
}

/// `TextureRect` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextureRect {
    pub s1: f64,
    pub t1: f64,
    pub s2: f64,
    pub t2: f64,
}

/// `SceneCamera.clip` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SceneClip {
    None,
    Portal { plane: Plane, mirror: bool },
}

/// `SceneCamera` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneCamera {
    pub origin: Vec3,
    pub axis: crate::math::Axis,
    pub projection: Mat4,
    pub viewport: Rect,
    pub clip: SceneClip,
}

/// `SceneFog` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SceneFog {
    None,
    Q1 { color: Vec3, density: f64, sky_factor: f64 },
    Q2 { color: Vec3, density: f64, sky_factor: f64, height: Q2HeightFog },
    Q3 { color: Vec3, depth_for_opaque: f64, plane: Option<Plane> },
}

/// `SceneFog::Q2.height` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2HeightFog {
    pub start_color: Vec3,
    pub start_distance: f64,
    pub end_color: Vec3,
    pub end_distance: f64,
    pub density: f64,
    pub falloff: f64,
}

/// `DepthAtlasDraw` in `src/contracts/render.ts` ("Clip-space x, y, z,
/// w per vertex, already projected by the scene.").
#[derive(Clone, Debug, PartialEq)]
pub struct DepthAtlasDraw {
    pub positions: Vec<f64>,
    pub indices: Vec<i32>,
    pub cull: CullMode,
    pub polygon_offset: Option<PolygonOffset>,
}

impl DepthAtlasDraw {
    pub fn vertex_count(&self) -> usize {
        self.positions.len() / 4
    }
}

/// `DepthAtlasPass` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DepthAtlasPass {
    pub viewport: Rect,
    pub clear_depth: Option<f64>,
    pub draws: Vec<DepthAtlasDraw>,
}

/// `Q2FogOperation` in `src/contracts/render.ts` ("Q2 rerelease fog
/// runs once after scene lighting and transparency, before screen
/// blends. The camera uses the source symmetric perspective
/// projection. Far depth includes the source 1e-6 sky threshold;
/// skyDrawn distinguishes a sky view from an empty view.").
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FogOperation {
    pub camera: SceneCamera,
    pub fog_color: Vec3,
    pub fog_density: f64,
    pub fog_sky_factor: f64,
    pub fog_height: Q2HeightFog,
    pub far_depth: f64,
    pub sky_drawn: bool,
}

/// `RenderOperation` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum RenderOperation {
    Draw { batches: Vec<DrawBatch> },
    /// Interpolates the complete ordered object against the current
    /// backdrop once.
    ObjectOpacity { opacity: f64, batches: Vec<DrawBatch> },
    Q2Fog(Q2FogOperation),
    /// Binds a depth32f image, executes the passes, then restores
    /// the previous target and viewport.
    DepthAtlas { image: RendererImage, passes: Vec<DepthAtlasPass> },
    DepthRange { range: [f64; 2] },
    Cull { cull: CullMode },
    PolygonOffset { value: Option<PolygonOffset> },
    DisablePortalClip,
    SkySide { image: RendererImage, color: Vec4, strips: Vec<Vec<SkyStripVertex>> },
    ShadowVolume { positions: Vec<Vec4>, indices: Vec<i32>, mirror: bool, white_image: RendererImage },
    ShadowFinish { positions: [Vec4; 4], white_image: RendererImage },
}

/// One sky strip vertex (`Pick<RenderVertex, "position" | "texCoord">`)
/// in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyStripVertex {
    pub position: Vec4,
    pub tex_coord: Vec2,
}

/// `RenderViewState` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderViewState {
    pub viewport: Rect,
    pub clear: Option<RenderClear>,
    pub clip_plane: Option<Vec4>,
    /// Column-major view-projection for batches in `"world"` space.
    pub view_projection: Option<Mat4>,
}

/// `RenderViewState.clear` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderClear {
    pub depth: f64,
    pub color: Option<Vec4>,
    pub stencil: bool,
}

/// `RenderView.target` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderTarget {
    Seat { seat: SeatId },
    Preview { id: String },
}

/// `RenderView` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderView {
    pub viewport: Rect,
    pub clear: Option<RenderClear>,
    pub clip_plane: Option<Vec4>,
    pub view_projection: Option<Mat4>,
    pub target: RenderTarget,
    pub time: SourceTime,
    pub before_view: Vec<RenderOperation>,
    pub operations: Vec<RenderOperation>,
}



/// `RendererDrawBuffer` in `src/contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RendererDrawBuffer {
    Front,
    Back,
    BackLeft,
    BackRight,
}

impl RendererDrawBuffer {
    pub fn name(self) -> &'static str {
        match self {
            RendererDrawBuffer::Front => "front",
            RendererDrawBuffer::Back => "back",
            RendererDrawBuffer::BackLeft => "back-left",
            RendererDrawBuffer::BackRight => "back-right",
        }
    }

    pub fn from_name(name: &str) -> Option<RendererDrawBuffer> {
        match name {
            "front" => Some(RendererDrawBuffer::Front),
            "back" => Some(RendererDrawBuffer::Back),
            "back-left" => Some(RendererDrawBuffer::BackLeft),
            "back-right" => Some(RendererDrawBuffer::BackRight),
            _ => None,
        }
    }
}

/// `RenderCommand` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum RenderCommand {
    DrawBuffer { buffer: RendererDrawBuffer, clear: bool },
    ImageResource { operation: ImageResourceOperation },
    SetColor { color: Vec4 },
    StretchPic { rect: Rect, uv: TextureRect, image: RendererImage },
    View { view: RenderView },
    SwapBuffers,
}

/// `RenderFrame` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderFrame {
    pub owner: RendererResourceOwner,
    pub sequence: i64,
    pub commands: Vec<RenderCommand>,
}

/// `PreparedBackendDraw` in `src/contracts/render.ts` (host-bound
/// prepared geometry).
pub trait PreparedBackendDraw {
    fn begin(&mut self);
    fn apply_texture(&mut self, unit: i32, operation: &TextureBinding);
    fn draw(&mut self);
    fn cleanup(&mut self);
}

/// `RendererBackend` in `src/contracts/render.ts` ("CPU and GL
/// implementations consume the same ordered operations
/// synchronously.").
pub trait RendererBackend {
    fn owner(&self) -> &RendererResourceOwner;
    fn width(&self) -> i32;
    fn height(&self) -> i32;
    fn stencil_bits(&self) -> i32;
    fn apply_image_resource(&mut self, operation: ImageResourceOperation);
    fn select_draw_buffer(&mut self, buffer: RendererDrawBuffer, clear: bool);
    fn set_overdraw_measurement(&mut self, enabled: bool);
    fn read_stencil_overdraw(&mut self, destination: &mut [u8]);
    fn read_depth_pixel(&self, window_x: i32, window_y: i32) -> f64;
    fn begin_view(&mut self, view: &RenderViewState);
    /// Partial opacity commits color only; zero skips draw, one
    /// preserves direct rendering.
    fn with_object_opacity(&mut self, opacity: f64, draw: &mut dyn FnMut());
    fn draw_immediate(&mut self, operation: RenderOperationImmediate);
    fn prepare_geometry(&mut self, batch: DrawBatch) -> Box<dyn PreparedBackendDraw>;
    fn clear_color_buffer(&mut self);
    fn draw_show_image(&mut self, image: &RendererImage, rect: &Rect, proportional: bool);
    fn finish(&mut self);
    fn close(&mut self);
}

/// `RenderOperation` minus the draw variants, as consumed by
/// `RendererBackend::draw_immediate` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum RenderOperationImmediate {
    Q2Fog(Q2FogOperation),
    DepthAtlas { image: RendererImage, passes: Vec<DepthAtlasPass> },
    DepthRange { range: [f64; 2] },
    Cull { cull: CullMode },
    PolygonOffset { value: Option<PolygonOffset> },
    DisablePortalClip,
    SkySide { image: RendererImage, color: Vec4, strips: Vec<Vec<SkyStripVertex>> },
    ShadowVolume { positions: Vec<Vec4>, indices: Vec<i32>, mirror: bool, white_image: RendererImage },
    ShadowFinish { positions: [Vec4; 4], white_image: RendererImage },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::vec3;
    use crate::math::vec4;

    #[test]
    fn filter_and_factor_names() {
        for name in ["nearest", "linear", "nearest-mipmap-nearest", "linear-mipmap-nearest", "nearest-mipmap-linear", "linear-mipmap-linear"] {
            assert_eq!(TextureFilter::from_name(name).unwrap().name(), name);
        }
        assert_eq!(TextureFilter::from_name("bad"), None);
        for name in ["zero", "one", "src-color", "one-minus-src-color", "dst-color", "one-minus-dst-color", "src-alpha", "one-minus-src-alpha", "dst-alpha", "one-minus-dst-alpha", "src-alpha-saturate"] {
            assert_eq!(BlendFactor::from_name(name).unwrap().name(), name);
        }
        assert_eq!(BlendFactor::from_name("bad"), None);
        assert_eq!(WaveformKind::from_name("inversesawtooth"), Some(WaveformKind::InverseSawtooth));
        assert_eq!(RendererDrawBuffer::from_name("back-left"), Some(RendererDrawBuffer::BackLeft));
        assert_eq!(TextureEnvironment::from_name("replace"), Some(TextureEnvironment::Replace));
        assert_eq!(FogEffect::from_name("overlay"), Some(FogEffect::Overlay));
        assert_eq!(Q1SurfaceKind::from_name("fence"), Some(Q1SurfaceKind::Fence));
        assert_eq!(CullMode::from_name("front"), Some(CullMode::Front));
        assert_eq!(DepthTest::from_name("always"), Some(DepthTest::Always));
        assert_eq!(AlphaTest::from_name("ge128"), Some(AlphaTest::Ge128));
        assert_eq!(TextureWrap::from_name("clamp"), Some(TextureWrap::Clamp));
    }

    #[test]
    fn opaque_state() {
        let state = RenderState::opaque();
        assert_eq!(state.blend.source, BlendFactor::One);
        assert_eq!(state.blend.destination, BlendFactor::Zero);
        assert!(state.depth_write);
        assert_eq!(state.cull, CullMode::Back);
        assert_eq!(state.depth_range, [0.0, 1.0]);
    }

    #[test]
    fn generator_names() {
        assert_eq!(ColorGenerator::Identity.name(), "identity");
        assert_eq!(ColorGenerator::Const { color: vec3(1.0, 0.0, 0.0) }.name(), "const");
        assert_eq!(AlphaGenerator::Portal { range: 1.0 }.name(), "portal");
        let wave = Waveform { kind: WaveformKind::Sin, base: 0.0, amplitude: 1.0, phase: 0.0, frequency: 1.0 };
        assert_eq!(ColorGenerator::Wave { wave }.name(), "wave");
    }

    #[test]
    fn batch_counts_and_vertices() {
        let batch = DrawBatch {
            fog: None,
            texture_effect: None,
            space: BatchSpace::Clip,
            indices: vec![0, 1, 2],
            texture: TextureBinding::RetainCurrentTexture,
            state: RenderState::opaque(),
            lighting: BatchLighting::Vertex,
            primitive: BatchPrimitive::Triangles,
            vertices: DrawBatchVertices::Single {
                vertices: vec![RenderVertex { position: vec4(0.0, 0.0, 0.0, 1.0), tex_coord: crate::math::vec2(0.0, 0.0), color: vec4(1.0, 1.0, 1.0, 1.0) }],
            },
        };
        assert_eq!(batch.vertex_count(), 1);
        let draw = DepthAtlasDraw { positions: vec![0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0], indices: vec![], cull: CullMode::Back, polygon_offset: None };
        assert_eq!(draw.vertex_count(), 2);
    }

}
