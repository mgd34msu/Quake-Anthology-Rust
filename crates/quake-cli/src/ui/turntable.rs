// SPDX-License-Identifier: GPL-2.0-or-later
//! Live 3D Character Turntable preview for the Custom Game Character picker.
//! Faithful port of `src/app/bootstrap/character-turntable.ts`:
//! - Renders Q1 `progs/player.mdl` (with authentic Q1 shirt/pants palette translation)
//! - Renders Q2 `players/<model>/tris.md2` + `players/<model>/<skin>.pcx`
//! - Renders Q3 `lower.md3` + `upper.md3` (`tag_torso`) + `head.md3` (`tag_head`) + `.skin` textures
//! - Software-rasterizes into a 288x384 RGBA texture updated dynamically in `SceneImageRegistry`.

use std::collections::HashMap;
use std::rc::Rc;

use quake_cli::catalog_reader::CatalogSceneAssetReader;
use quake_content::catalog_index::SyncInstalledCatalog;
use quake_content::q3_animation_config::parse_player_animation_config;
use quake_contracts::content::GameFamily;
use quake_core::math::{AxisOut, Vec2Out, Vec3Out};
use quake_formats::bmp::decode_bmp;
use quake_formats::indexed::decode_pcx;
use quake_formats::jpeg::decode_jpeg;
use quake_formats::md2::parse_md2;
use quake_formats::md3::{parse_md3, DecodedMd3Model};
use quake_formats::mdl::{parse_mdl, Q1AliasFrameSet};
use quake_formats::palette::decode_palette;
use quake_formats::png::decode_png;
use quake_formats::q12_common::TimedFrames;
use quake_formats::tga::{decode_q3_tga, decode_tga};
use quake_render::materials::material::{
    inspect_shader_script, strip_shader_extension, ParsedShaderStage, RegistrationTerminal,
    ShaderDefinition, ShaderMap, TexCoordGenerator,
};
use quake_render::resources::{
    rgba_image, ImageContentLevel, ImageLevel, RendererImage as RegistryImage, SceneImageRegistry,
    TextureFilter, TextureSampling,
};
use quake_render::submissions::{AlphaTest, BlendFactor, RendererImage};
use quake_render::textures::SceneAssetReader;

/// Q3 `PlayerAnimation.TORSO_STAND` (11) & `PlayerAnimation.LEGS_IDLE` (22).
const Q3_TORSO_STAND: usize = 11;
const Q3_LEGS_IDLE: usize = 22;

pub const TURNTABLE_WIDTH: usize = 288;
pub const TURNTABLE_HEIGHT: usize = 384;
const TURNTABLE_FRAME_MS: f64 = 40.0;
const TURNTABLE_ROTATION_MS: f64 = 9000.0;

/// Kind of 3D preview rendered on the turntable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TurntablePreviewKind {
    #[default]
    Character,
    Weapon,
    Monster,
}

impl TurntablePreviewKind {
    fn tag(self) -> &'static str {
        match self {
            Self::Character => "char",
            Self::Weapon => "weapon",
            Self::Monster => "monster",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterPreviewRequest {
    pub product: String,
    pub family: GameFamily,
    pub model: String,
    pub skin: String,
    pub top_color: u8,
    pub bottom_color: u8,
    pub preview_kind: TurntablePreviewKind,
    pub model_override: Option<String>,
}

impl CharacterPreviewRequest {
    pub fn character(
        product: impl Into<String>,
        family: GameFamily,
        model: impl Into<String>,
        skin: impl Into<String>,
        top_color: u8,
        bottom_color: u8,
    ) -> Self {
        Self {
            product: product.into(),
            family,
            model: model.into(),
            skin: skin.into(),
            top_color,
            bottom_color,
            preview_kind: TurntablePreviewKind::Character,
            model_override: None,
        }
    }

    pub fn weapon(
        product: impl Into<String>,
        family: GameFamily,
        model: impl Into<String>,
        model_override: Option<String>,
    ) -> Self {
        Self {
            product: product.into(),
            family,
            model: model.into(),
            skin: String::new(),
            top_color: 0,
            bottom_color: 0,
            preview_kind: TurntablePreviewKind::Weapon,
            model_override,
        }
    }

    pub fn monster(
        product: impl Into<String>,
        family: GameFamily,
        model: impl Into<String>,
        model_override: Option<String>,
    ) -> Self {
        Self {
            product: product.into(),
            family,
            model: model.into(),
            skin: String::new(),
            top_color: 0,
            bottom_color: 0,
            preview_kind: TurntablePreviewKind::Monster,
            model_override,
        }
    }

    fn cache_key(&self) -> String {
        let fam = match self.family {
            GameFamily::Q1 => "q1",
            GameFamily::Q2 => "q2",
            GameFamily::Q3 => "q3",
        };
        format!(
            "{}|{fam}|{}|{}|{}|{}|{}|{}",
            self.product,
            self.preview_kind.tag(),
            self.model,
            self.skin,
            self.top_color,
            self.bottom_color,
            self.model_override.as_deref().unwrap_or("")
        )
    }
}

#[derive(Clone)]
struct TurntableTexture {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
    alpha_test: AlphaTest,
}

#[derive(Clone, Copy)]
struct TurntableVertex {
    pos: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    texture: usize,
}

struct TurntableScene {
    vertices: Vec<TurntableVertex>,
    indices: Vec<usize>,
    textures: Vec<TurntableTexture>,
    center: [f32; 3],
    radius: f32,
    half_height: f32,
    floor_z: f32,
    initial_yaw: f32,
}

/// Live animated character turntable owning one RGBA texture slot in `SceneImageRegistry`.
pub struct CharacterTurntable {
    pub image: Rc<RendererImage>,
    registry_image: Rc<RegistryImage>,
    scenes: HashMap<String, Option<TurntableScene>>,
    active_key: Option<CharacterPreviewRequest>,
    rotation_started_ms: Option<f64>,
    last_rendered_ms: f64,
}

impl CharacterTurntable {
    pub fn new(images: &Rc<SceneImageRegistry>) -> Result<Self, String> {
        let reg = images.register(
            "*character-turntable",
            rgba_image(ImageLevel {
                width: TURNTABLE_WIDTH,
                height: TURNTABLE_HEIGHT,
                pixels: vec![0u8; TURNTABLE_WIDTH * TURNTABLE_HEIGHT * 4],
            }),
            TextureSampling {
                filter: TextureFilter::Linear,
                wrap_repeat: false,
            },
            None,
        )?;
        let image = Rc::new(RendererImage {
            ordinal: reg.ordinal as u32,
        });
        Ok(Self {
            image,
            registry_image: reg,
            scenes: HashMap::new(),
            active_key: None,
            rotation_started_ms: None,
            last_rendered_ms: -1e9,
        })
    }

    pub fn has_content(&self) -> bool {
        self.active_key
            .as_ref()
            .is_some_and(|k| self.scenes.get(&k.cache_key()).is_some_and(|o| o.is_some()))
    }

    /// Ensure the requested character preview is loaded and render an updated animation frame
    /// into `SceneImageRegistry` when due (~25 FPS turntable rotation, matching TS 40ms cadence).
    /// Returns `true` if the texture pixels were updated (so the caller should drain image ops).
    pub fn update(
        &mut self,
        catalog: Option<&SyncInstalledCatalog>,
        images: &Rc<SceneImageRegistry>,
        req: &CharacterPreviewRequest,
        now_ms: f64,
    ) -> bool {
        let changed = self.active_key.as_ref() != Some(req);
        let key = req.cache_key();
        if changed {
            self.active_key = Some(req.clone());
            self.rotation_started_ms = Some(now_ms);
            self.last_rendered_ms = -1e9;
            if !self.scenes.contains_key(&key) {
                if self.scenes.len() >= 24 {
                    self.scenes.clear();
                }
                let loaded = catalog.and_then(|cat| load_scene(cat, req).ok());
                self.scenes.insert(key.clone(), loaded);
            }
        }

        if !changed && (now_ms - self.last_rendered_ms) < TURNTABLE_FRAME_MS {
            return false;
        }

        let start = *self.rotation_started_ms.get_or_insert(now_ms);
        let elapsed = (now_ms - start).max(0.0);
        let pixels = if let Some(Some(scene)) = self.scenes.get(&key) {
            let yaw = scene.initial_yaw
                + ((elapsed % TURNTABLE_ROTATION_MS) / TURNTABLE_ROTATION_MS) as f32
                    * std::f32::consts::TAU;
            render_turntable(scene, yaw, TURNTABLE_WIDTH, TURNTABLE_HEIGHT)
        } else {
            vec![0u8; TURNTABLE_WIDTH * TURNTABLE_HEIGHT * 4]
        };
        let level = ImageLevel {
            width: TURNTABLE_WIDTH,
            height: TURNTABLE_HEIGHT,
            pixels,
        };
        if images
            .update(&self.registry_image, 0, ImageContentLevel::Pixels(level))
            .is_ok()
        {
            self.last_rendered_ms = now_ms;
            true
        } else {
            false
        }
    }
}

fn missing_texture() -> TurntableTexture {
    let w = 16;
    let h = 16;
    let mut pixels = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let off = (y * w + x) * 4;
            let c = if ((x + y) & 1) == 0 {
                [72, 72, 78, 255]
            } else {
                [38, 38, 44, 255]
            };
            pixels[off..off + 4].copy_from_slice(&c);
        }
    }
    TurntableTexture {
        width: w,
        height: h,
        pixels,
        alpha_test: AlphaTest::None,
    }
}

fn finish_scene(
    vertices: Vec<TurntableVertex>,
    indices: Vec<usize>,
    textures: Vec<TurntableTexture>,
    initial_yaw: f32,
) -> Result<TurntableScene, String> {
    if vertices.is_empty() || indices.len() < 3 {
        return Err("Character model has no preview geometry".to_string());
    }
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for v in &vertices {
        for i in 0..3 {
            min[i] = min[i].min(v.pos[i]);
            max[i] = max[i].max(v.pos[i]);
        }
    }
    let center = [
        (min[0] + max[0]) * 0.5,
        (min[1] + max[1]) * 0.5,
        (min[2] + max[2]) * 0.5,
    ];
    let mut radius = 1.0f32;
    for v in &vertices {
        radius = radius.max((v.pos[0] - center[0]).hypot(v.pos[1] - center[1]));
    }
    Ok(TurntableScene {
        vertices,
        indices,
        textures,
        center,
        radius,
        half_height: ((max[2] - min[2]) * 0.5).max(1.0),
        floor_z: min[2],
        initial_yaw,
    })
}

/// Quake 1 shirt/pants palette translation table (`q1PlayerTranslation` in TS).
fn q1_player_translation(top_color: u8, bottom_color: u8) -> [u8; 256] {
    let mut table = [0u8; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        *slot = i as u8;
    }
    let top = (top_color.min(13) as usize) * 16;
    let bottom = (bottom_color.min(13) as usize) * 16;
    for j in 0..16usize {
        if top < 128 {
            table[16 + j] = (top + j) as u8;
        } else {
            table[16 + j] = (top + 15 - j) as u8;
        }
        if bottom < 128 {
            table[96 + j] = (bottom + j) as u8;
        } else {
            table[96 + j] = (bottom + 15 - j) as u8;
        }
    }
    table
}

fn load_scene(
    catalog: &SyncInstalledCatalog,
    req: &CharacterPreviewRequest,
) -> Result<TurntableScene, String> {
    let reader = CatalogSceneAssetReader::from_catalog(catalog, &req.product)?;
    match req.preview_kind {
        TurntablePreviewKind::Character => {
            if req.model.trim().is_empty() {
                return Err("Character preview has no model".to_string());
            }
            match req.family {
                GameFamily::Q1 => load_q1_scene(&reader, req),
                GameFamily::Q2 => load_q2_scene(&reader, req),
                GameFamily::Q3 => load_q3_scene(&reader, req),
            }
        }
        TurntablePreviewKind::Weapon => load_weapon_scene(&reader, req),
        TurntablePreviewKind::Monster => load_monster_scene(&reader, req),
    }
}

/// Load any Q1 `.mdl` asset with optional player shirt/pants palette translation.
fn load_q1_mdl_path(
    reader: &CatalogSceneAssetReader,
    mdl_path: &str,
    translate_colors: Option<(u8, u8)>,
    initial_yaw: f32,
) -> Result<TurntableScene, String> {
    let model_asset = reader
        .read(mdl_path)?
        .ok_or_else(|| format!("{mdl_path} missing"))?;
    let pal_asset = reader
        .read("gfx/palette.lmp")?
        .ok_or_else(|| "gfx/palette.lmp missing".to_string())?;
    let palette = decode_palette(&pal_asset.bytes).map_err(|e| format!("{e:?}"))?;
    let model = parse_mdl(&model_asset.bytes, mdl_path).map_err(|e| e.to_string())?;

    let frame = model
        .frames
        .iter()
        .find_map(|entry| match entry {
            Q1AliasFrameSet::Single { frame }
                if frame.name.to_ascii_lowercase().starts_with("stand") =>
            {
                Some(frame)
            }
            Q1AliasFrameSet::Group { frames, .. } => frames
                .iter()
                .find(|i| i.frame.name.to_ascii_lowercase().starts_with("stand"))
                .map(|i| &i.frame),
            _ => None,
        })
        .or_else(|| {
            model.frames.first().and_then(|e| match e {
                Q1AliasFrameSet::Single { frame } => Some(frame),
                Q1AliasFrameSet::Group { frames, .. } => frames.first().map(|i| &i.frame),
            })
        })
        .ok_or_else(|| format!("{mdl_path} has no frames"))?;

    let skin_indices: &[u8] = match model
        .skins
        .first()
        .ok_or_else(|| format!("{mdl_path} has no skins"))?
    {
        TimedFrames::Single { frame } => frame.as_slice(),
        TimedFrames::Group { frames } => frames
            .first()
            .map(|f| f.frame.as_slice())
            .ok_or_else(|| format!("{mdl_path} has empty skin group"))?,
    };
    let trans = translate_colors.map(|(top, bot)| q1_player_translation(top, bot));
    let sw = model.skin_width.max(1) as usize;
    let sh = model.skin_height.max(1) as usize;
    let mut rgba = vec![0u8; sw * sh * 4];
    for (i, &idx) in skin_indices.iter().take(sw * sh).enumerate() {
        let mapped = match &trans {
            Some(t) => t[idx as usize] as usize,
            None => idx as usize,
        };
        let off = i * 4;
        rgba[off] = palette.get(mapped * 3).copied().unwrap_or(0);
        rgba[off + 1] = palette.get(mapped * 3 + 1).copied().unwrap_or(0);
        rgba[off + 2] = palette.get(mapped * 3 + 2).copied().unwrap_or(0);
        rgba[off + 3] = 255;
    }

    let mut vertices = Vec::with_capacity(model.triangles.len() * 3);
    let mut indices = Vec::with_capacity(model.triangles.len() * 3);
    for tri in &model.triangles {
        for &vi in &tri.vertices {
            let v_idx = vi as usize;
            let Some(mv) = frame.vertices.get(v_idx) else {
                continue;
            };
            let Some(st) = model.texture_coordinates.get(v_idx) else {
                continue;
            };
            let mut s = st.s as f32;
            if !tri.front && st.on_seam {
                s += (model.skin_width as f32) * 0.5;
            }
            let u = (s + 0.5) / (model.skin_width.max(1) as f32);
            let v = (st.t as f32 + 0.5) / (model.skin_height.max(1) as f32);
            let idx = vertices.len();
            vertices.push(TurntableVertex {
                pos: [mv.position.x, mv.position.y, mv.position.z],
                normal: [mv.normal.x, mv.normal.y, mv.normal.z],
                uv: [u, v],
                texture: 0,
            });
            indices.push(idx);
        }
    }

    finish_scene(
        vertices,
        indices,
        vec![TurntableTexture {
            width: sw,
            height: sh,
            pixels: rgba,
            alpha_test: AlphaTest::Gt0,
        }],
        initial_yaw,
    )
}

/// Load any Q2 `.md2` model asset (weapon or monster) with automatic PCX skin discovery.
fn load_q2_md2_path(
    reader: &CatalogSceneAssetReader,
    mdl_path: &str,
    initial_yaw: f32,
) -> Result<TurntableScene, String> {
    let model_asset = reader
        .read(mdl_path)?
        .ok_or_else(|| format!("{mdl_path} missing"))?;
    let model = parse_md2(&model_asset.bytes, mdl_path).map_err(|e| e.to_string())?;
    let pal_asset = reader
        .read("pics/colormap.pcx")?
        .ok_or_else(|| "pics/colormap.pcx missing".to_string())?;
    let colormap = decode_pcx(&pal_asset.bytes, "pics/colormap.pcx").map_err(|e| e.to_string())?;
    let pal = colormap
        .palette
        .ok_or_else(|| "Q2 colormap has no palette".to_string())?;

    let dir = mdl_path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let mut candidates: Vec<String> = Vec::new();
    for s in &model.skins {
        let trimmed = s.trim().trim_start_matches('/');
        if !trimmed.is_empty() {
            candidates.push(trimmed.to_string());
        }
    }
    if !dir.is_empty() {
        candidates.push(format!("{dir}/skin.pcx"));
        candidates.push(format!("{dir}/skin1.pcx"));
    }

    let mut skin_asset = None;
    for path in &candidates {
        if let Ok(Some(asset)) = reader.read(path) {
            if !asset.bytes.is_empty() {
                skin_asset = Some((path.clone(), asset.bytes));
                break;
            }
        }
    }
    if skin_asset.is_none() && !dir.is_empty() {
        let prefix = format!("{dir}/");
        let mut listed: Vec<String> = reader
            .list(&prefix)
            .into_iter()
            .filter(|p| p.to_ascii_lowercase().ends_with(".pcx"))
            .collect();
        listed.sort();
        if let Some(first) = listed.first() {
            if let Ok(Some(asset)) = reader.read(first) {
                skin_asset = Some((first.clone(), asset.bytes));
            }
        }
    }

    let texture = if let Some((spath, bytes)) = skin_asset {
        let pcx = decode_pcx(&bytes, &spath).map_err(|e| e.to_string())?;
        let active_pal = pcx.palette.as_deref().unwrap_or(&pal);
        let w = pcx.width as usize;
        let h = pcx.height as usize;
        let mut rgba = vec![0u8; w * h * 4];
        for (i, &idx) in pcx.indices.iter().take(w * h).enumerate() {
            let off = i * 4;
            let p = idx as usize * 3;
            rgba[off] = active_pal.get(p).copied().unwrap_or(0);
            rgba[off + 1] = active_pal.get(p + 1).copied().unwrap_or(0);
            rgba[off + 2] = active_pal.get(p + 2).copied().unwrap_or(0);
            rgba[off + 3] = if idx == 255 { 0 } else { 255 };
        }
        TurntableTexture {
            width: w,
            height: h,
            pixels: rgba,
            alpha_test: AlphaTest::Gt0,
        }
    } else {
        missing_texture()
    };

    let frame = model
        .frames
        .iter()
        .find(|f| f.name.to_ascii_lowercase().starts_with("stand"))
        .or_else(|| model.frames.first())
        .ok_or_else(|| format!("{mdl_path} has no frames"))?;

    let sw = model.skin_width.max(1) as f32;
    let sh = model.skin_height.max(1) as f32;
    let mut vertices = Vec::with_capacity(model.triangles.len() * 3);
    let mut indices = Vec::with_capacity(model.triangles.len() * 3);
    for tri in &model.triangles {
        for c in 0..3 {
            let Some(mv) = frame.vertices.get(tri.vertices[c] as usize) else {
                continue;
            };
            let Some(st) = model.texture_coordinates.get(tri.tex_coords[c] as usize) else {
                continue;
            };
            let u = (st.x + 0.5) / sw;
            let v = (st.y + 0.5) / sh;
            let idx = vertices.len();
            vertices.push(TurntableVertex {
                pos: [mv.position.x, mv.position.y, mv.position.z],
                normal: [mv.normal.x, mv.normal.y, mv.normal.z],
                uv: [u, v],
                texture: 0,
            });
            indices.push(idx);
        }
    }
    finish_scene(vertices, indices, vec![texture], initial_yaw)
}

/// Load a standalone Q3 `.md3` model (e.g. a Q3 weapon model in `models/weapons2/`).
fn load_q3_single_md3(
    reader: &CatalogSceneAssetReader,
    md3_path: &str,
    initial_yaw: f32,
) -> Result<TurntableScene, String> {
    let asset = reader
        .read(md3_path)?
        .ok_or_else(|| format!("{md3_path} missing"))?;
    let model = parse_md3(&asset.bytes, md3_path).map_err(|e| e.to_string())?;
    let shaders = load_q3_shaders(reader);
    let mut textures: Vec<TurntableTexture> = Vec::new();
    let mut tex_cache: HashMap<String, Option<usize>> = HashMap::new();
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    for surface in &model.surfaces {
        let shader = surface
            .shaders
            .first()
            .map(|s| s.name.clone())
            .unwrap_or_default();
        let tex_idx = if let Some(&existing) = tex_cache.get(&shader) {
            existing
        } else {
            let loaded = load_q3_texture(reader, &shaders, &shader).map(|decoded| {
                let idx = textures.len();
                textures.push(decoded);
                idx
            });
            tex_cache.insert(shader, loaded);
            loaded
        };
        let Some(tex_idx) = tex_idx else {
            continue;
        };
        let Some(frame_verts) = surface.frames.first() else {
            continue;
        };
        let base = vertices.len();
        for (i, v) in frame_verts.iter().enumerate() {
            let uv = surface
                .tex_coords
                .get(i)
                .copied()
                .unwrap_or(Vec2Out { x: 0.0, y: 0.0 });
            vertices.push(TurntableVertex {
                pos: [v.position.x, v.position.y, v.position.z],
                normal: [v.normal.x, v.normal.y, v.normal.z],
                uv: [uv.x, uv.y],
                texture: tex_idx,
            });
        }
        for tri in &surface.triangles {
            for &tri_idx in &tri.indices {
                indices.push(base + tri_idx as usize);
            }
        }
    }
    finish_scene(vertices, indices, textures, initial_yaw)
}

fn load_weapon_scene(
    reader: &CatalogSceneAssetReader,
    req: &CharacterPreviewRequest,
) -> Result<TurntableScene, String> {
    if let Some(override_path) = req
        .model_override
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        let lower = override_path.to_ascii_lowercase();
        if lower.ends_with(".mdl") {
            return load_q1_mdl_path(reader, override_path, None, 0.75);
        }
        if lower.ends_with(".md2") {
            return load_q2_md2_path(reader, override_path, 0.75);
        }
        if lower.ends_with(".md3") {
            return load_q3_single_md3(reader, override_path, 0.75);
        }
    }
    match req.family {
        GameFamily::Q1 => {
            let mut candidates: Vec<String> = Vec::new();
            let m = req.model.trim();
            if !m.is_empty() {
                if m.ends_with(".mdl") {
                    candidates.push(m.to_string());
                } else {
                    candidates.push(format!("progs/{m}.mdl"));
                    candidates.push(format!("progs/v_{m}.mdl"));
                }
            }
            for def in [
                "progs/v_rock2.mdl",
                "progs/v_shot2.mdl",
                "progs/v_nail2.mdl",
                "progs/v_light.mdl",
                "progs/v_shot.mdl",
                "progs/v_axe.mdl",
            ] {
                candidates.push(def.to_string());
            }
            for p in &candidates {
                if let Ok(scene) = load_q1_mdl_path(reader, p, None, 0.75) {
                    return Ok(scene);
                }
            }
            let mut listed: Vec<String> = reader
                .list("progs/")
                .into_iter()
                .filter(|p| {
                    let l = p.to_ascii_lowercase();
                    l.starts_with("progs/v_") && l.ends_with(".mdl")
                })
                .collect();
            listed.sort();
            for p in listed {
                if let Ok(scene) = load_q1_mdl_path(reader, &p, None, 0.75) {
                    return Ok(scene);
                }
            }
            Err("No Q1 weapon model available for preview".to_string())
        }
        GameFamily::Q2 => {
            let mut candidates: Vec<String> = Vec::new();
            let m = req.model.trim();
            if !m.is_empty() {
                if m.ends_with(".md2") {
                    candidates.push(m.to_string());
                } else {
                    candidates.push(format!("models/weapons/{m}/tris.md2"));
                    candidates.push(format!("models/weapons/v_{m}/tris.md2"));
                }
            }
            for def in [
                "models/weapons/v_rocket/tris.md2",
                "models/weapons/v_rail/tris.md2",
                "models/weapons/v_shotg2/tris.md2",
                "models/weapons/v_hyperb/tris.md2",
                "models/weapons/v_blast/tris.md2",
                "models/weapons/g_rocket/tris.md2",
            ] {
                candidates.push(def.to_string());
            }
            for p in &candidates {
                if let Ok(scene) = load_q2_md2_path(reader, p, 0.75) {
                    return Ok(scene);
                }
            }
            let mut listed: Vec<String> = reader
                .list("models/weapons/")
                .into_iter()
                .filter(|p| p.to_ascii_lowercase().ends_with("/tris.md2"))
                .collect();
            listed.sort();
            for p in listed {
                if let Ok(scene) = load_q2_md2_path(reader, &p, 0.75) {
                    return Ok(scene);
                }
            }
            Err("No Q2 weapon model available for preview".to_string())
        }
        GameFamily::Q3 => {
            let mut candidates: Vec<String> = Vec::new();
            let m = req.model.trim();
            if !m.is_empty() {
                if m.ends_with(".md3") {
                    candidates.push(m.to_string());
                } else {
                    candidates.push(format!("models/weapons2/{m}/{m}.md3"));
                }
            }
            for def in [
                "models/weapons2/rocketl/rocketl.md3",
                "models/weapons2/railgun/railgun.md3",
                "models/weapons2/plasma/plasma.md3",
                "models/weapons2/shotgun/shotgun.md3",
                "models/weapons2/lightning/lightning.md3",
                "models/weapons2/machinegun/machinegun.md3",
                "models/weapons2/bfg/bfg.md3",
            ] {
                candidates.push(def.to_string());
            }
            for p in &candidates {
                if let Ok(scene) = load_q3_single_md3(reader, p, 0.75) {
                    return Ok(scene);
                }
            }
            let mut listed: Vec<String> = reader
                .list("models/weapons2/")
                .into_iter()
                .filter(|p| {
                    let l = p.to_ascii_lowercase();
                    l.ends_with(".md3")
                        && !l.ends_with("_hand.md3")
                        && !l.ends_with("_flash.md3")
                        && !l.ends_with("_barrel.md3")
                })
                .collect();
            listed.sort();
            for p in listed {
                if let Ok(scene) = load_q3_single_md3(reader, &p, 0.75) {
                    return Ok(scene);
                }
            }
            Err("No Q3 weapon model available for preview".to_string())
        }
    }
}

fn load_monster_scene(
    reader: &CatalogSceneAssetReader,
    req: &CharacterPreviewRequest,
) -> Result<TurntableScene, String> {
    if let Some(override_path) = req
        .model_override
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        let lower = override_path.to_ascii_lowercase();
        if lower.ends_with(".mdl") {
            return load_q1_mdl_path(reader, override_path, None, -0.55);
        }
        if lower.ends_with(".md2") {
            return load_q2_md2_path(reader, override_path, 0.85);
        }
        if lower.ends_with(".md3") {
            return load_q3_single_md3(reader, override_path, 0.85);
        }
    }
    match req.family {
        GameFamily::Q1 => {
            let mut candidates: Vec<String> = Vec::new();
            let m = req.model.trim();
            if !m.is_empty() {
                if m.ends_with(".mdl") {
                    candidates.push(m.to_string());
                } else {
                    candidates.push(format!("progs/{m}.mdl"));
                }
            }
            for def in [
                "progs/shambler.mdl",
                "progs/ogre.mdl",
                "progs/demon.mdl",
                "progs/soldier.mdl",
                "progs/knight.mdl",
                "progs/wizard.mdl",
                "progs/enforcer.mdl",
                "progs/zombie.mdl",
            ] {
                candidates.push(def.to_string());
            }
            for p in &candidates {
                if let Ok(scene) = load_q1_mdl_path(reader, p, None, -0.55) {
                    return Ok(scene);
                }
            }
            let mut listed: Vec<String> = reader
                .list("progs/")
                .into_iter()
                .filter(|p| {
                    let l = p.to_ascii_lowercase();
                    l.ends_with(".mdl")
                        && !l.starts_with("progs/v_")
                        && !l.starts_with("progs/g_")
                        && !l.starts_with("progs/h_")
                        && !l.starts_with("progs/s_")
                        && !l.contains("player")
                        && !l.contains("gib")
                        && !l.contains("bolt")
                        && !l.contains("missile")
                        && !l.contains("grenade")
                        && !l.contains("spike")
                })
                .collect();
            listed.sort();
            for p in listed {
                if let Ok(scene) = load_q1_mdl_path(reader, &p, None, -0.55) {
                    return Ok(scene);
                }
            }
            Err("No Q1 monster model available for preview".to_string())
        }
        GameFamily::Q2 => {
            let mut candidates: Vec<String> = Vec::new();
            let m = req.model.trim();
            if !m.is_empty() {
                if m.ends_with(".md2") {
                    candidates.push(m.to_string());
                } else {
                    candidates.push(format!("models/monsters/{m}/tris.md2"));
                }
            }
            for def in [
                "models/monsters/tank/tris.md2",
                "models/monsters/soldier/tris.md2",
                "models/monsters/gladiatr/tris.md2",
                "models/monsters/berserk/tris.md2",
                "models/monsters/gunner/tris.md2",
                "models/monsters/infantry/tris.md2",
            ] {
                candidates.push(def.to_string());
            }
            for p in &candidates {
                if let Ok(scene) = load_q2_md2_path(reader, p, 0.85) {
                    return Ok(scene);
                }
            }
            let mut listed: Vec<String> = reader
                .list("models/monsters/")
                .into_iter()
                .filter(|p| p.to_ascii_lowercase().ends_with("/tris.md2"))
                .collect();
            listed.sort();
            for p in listed {
                if let Ok(scene) = load_q2_md2_path(reader, &p, 0.85) {
                    return Ok(scene);
                }
            }
            Err("No Q2 monster model available for preview".to_string())
        }
        GameFamily::Q3 => {
            // Q3 Arena enemies are bots using player MD3 assemblies.
            let mut candidates: Vec<String> = Vec::new();
            if !req.model.trim().is_empty() {
                candidates.push(req.model.trim().to_string());
            }
            for def in [
                "visor", "sarge", "anarki", "xaero", "orbb", "klesk", "grunt",
            ] {
                candidates.push(def.to_string());
            }
            for bot in candidates {
                let bot_req = CharacterPreviewRequest::character(
                    req.product.clone(),
                    GameFamily::Q3,
                    bot,
                    "default",
                    0,
                    0,
                );
                if let Ok(scene) = load_q3_scene(reader, &bot_req) {
                    return Ok(scene);
                }
            }
            Err("No Q3 bot model available for preview".to_string())
        }
    }
}

fn load_q1_scene(
    reader: &CatalogSceneAssetReader,
    req: &CharacterPreviewRequest,
) -> Result<TurntableScene, String> {
    load_q1_mdl_path(
        reader,
        "progs/player.mdl",
        Some((req.top_color, req.bottom_color)),
        -0.55,
    )
}

fn load_q2_scene(
    reader: &CatalogSceneAssetReader,
    req: &CharacterPreviewRequest,
) -> Result<TurntableScene, String> {
    let mdl_path = format!("players/{}/tris.md2", req.model);
    let model_asset = reader
        .read(&mdl_path)?
        .ok_or_else(|| format!("{mdl_path} missing"))?;
    let model = parse_md2(&model_asset.bytes, &mdl_path).map_err(|e| e.to_string())?;
    let pal_asset = reader
        .read("pics/colormap.pcx")?
        .ok_or_else(|| "pics/colormap.pcx missing".to_string())?;
    let colormap = decode_pcx(&pal_asset.bytes, "pics/colormap.pcx").map_err(|e| e.to_string())?;
    let pal = colormap
        .palette
        .ok_or_else(|| "Q2 colormap has no palette".to_string())?;

    let known = match req.model.to_ascii_lowercase().as_str() {
        "female" => "athena",
        "cyborg" => "oni911",
        _ => "grunt",
    };
    let mut candidates = Vec::new();
    if !req.skin.is_empty() {
        candidates.push(format!("players/{}/{}.pcx", req.model, req.skin));
    } else {
        for s in &model.skins {
            if !s.trim().is_empty() {
                candidates.push(s.clone());
            }
        }
        candidates.push(format!("players/{}/{known}.pcx", req.model));
        candidates.push(format!("players/{}/grunt.pcx", req.model));
        candidates.push(format!("players/{}/skin.pcx", req.model));
    }
    let mut skin_asset = None;
    for path in &candidates {
        if let Ok(Some(asset)) = reader.read(path) {
            if !asset.bytes.is_empty() {
                skin_asset = Some((path.clone(), asset.bytes));
                break;
            }
        }
    }
    if skin_asset.is_none() {
        let prefix = format!("players/{}/", req.model);
        let mut listed: Vec<String> = reader
            .list(&prefix)
            .into_iter()
            .filter(|p| {
                let l = p.to_ascii_lowercase();
                l.ends_with(".pcx") && !l.ends_with("_i.pcx") && !l.ends_with("/weapon.pcx")
            })
            .collect();
        listed.sort();
        if let Some(first) = listed.first() {
            if let Ok(Some(asset)) = reader.read(first) {
                skin_asset = Some((first.clone(), asset.bytes));
            }
        }
    }
    let texture = if let Some((spath, bytes)) = skin_asset {
        let pcx = decode_pcx(&bytes, &spath).map_err(|e| e.to_string())?;
        let active_pal = pcx.palette.as_deref().unwrap_or(&pal);
        let w = pcx.width as usize;
        let h = pcx.height as usize;
        let mut rgba = vec![0u8; w * h * 4];
        for (i, &idx) in pcx.indices.iter().take(w * h).enumerate() {
            let off = i * 4;
            let p = idx as usize * 3;
            rgba[off] = active_pal.get(p).copied().unwrap_or(0);
            rgba[off + 1] = active_pal.get(p + 1).copied().unwrap_or(0);
            rgba[off + 2] = active_pal.get(p + 2).copied().unwrap_or(0);
            rgba[off + 3] = if idx == 255 { 0 } else { 255 };
        }
        TurntableTexture {
            width: w,
            height: h,
            pixels: rgba,
            alpha_test: AlphaTest::Gt0,
        }
    } else {
        missing_texture()
    };

    let frame = model
        .frames
        .iter()
        .find(|f| f.name.to_ascii_lowercase().starts_with("stand"))
        .or_else(|| model.frames.first())
        .ok_or_else(|| "Q2 model has no frames".to_string())?;

    let sw = model.skin_width.max(1) as f32;
    let sh = model.skin_height.max(1) as f32;
    let mut vertices = Vec::with_capacity(model.triangles.len() * 3);
    let mut indices = Vec::with_capacity(model.triangles.len() * 3);
    for tri in &model.triangles {
        for c in 0..3 {
            let Some(mv) = frame.vertices.get(tri.vertices[c] as usize) else {
                continue;
            };
            let Some(st) = model.texture_coordinates.get(tri.tex_coords[c] as usize) else {
                continue;
            };
            let u = (st.x + 0.5) / sw;
            let v = (st.y + 0.5) / sh;
            let idx = vertices.len();
            vertices.push(TurntableVertex {
                pos: [mv.position.x, mv.position.y, mv.position.z],
                normal: [mv.normal.x, mv.normal.y, mv.normal.z],
                uv: [u, v],
                texture: 0,
            });
            indices.push(idx);
        }
    }
    finish_scene(vertices, indices, vec![texture], 0.85)
}

fn parse_q3_skin_file(bytes: &[u8]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in String::from_utf8_lossy(bytes).lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if let Some((surf, shader)) = trimmed.split_once(',') {
            let k = surf.trim().to_ascii_lowercase();
            let v = shader.trim().to_string();
            if !k.is_empty() && !v.is_empty() {
                map.insert(k, v);
            }
        }
    }
    map
}

fn q3_shader_key(name: &str) -> String {
    let clean = name.trim().replace('\\', "/");
    let stripped = clean.trim_start_matches('/');
    strip_shader_extension(stripped).to_ascii_lowercase()
}

fn load_q3_shaders(reader: &CatalogSceneAssetReader) -> HashMap<String, ShaderDefinition> {
    let mut defs = HashMap::new();
    for path in reader.list("scripts/") {
        if !path.to_ascii_lowercase().ends_with(".shader") {
            continue;
        }
        let Ok(Some(asset)) = reader.read(&path) else {
            continue;
        };
        let text: String = asset.bytes.iter().map(|&b| b as char).collect();
        let Ok(entries) = inspect_shader_script(&text, &path) else {
            continue;
        };
        for entry in entries {
            let def = match entry.text_result {
                RegistrationTerminal::Accepted { definition } => definition,
                RegistrationTerminal::Rejected { partial, .. } => partial,
            };
            let key = q3_shader_key(&def.name);
            defs.entry(key).or_insert(def);
        }
    }
    defs
}

fn stage_image_name(stage: &ParsedShaderStage) -> Option<&str> {
    match &stage.stage.map {
        ShaderMap::Image { name, .. } => Some(name.as_str()),
        ShaderMap::Animation { frames, .. } => frames.first().map(String::as_str),
        _ => None,
    }
}

fn decode_q3_direct_image(
    reader: &CatalogSceneAssetReader,
    shader: &str,
    alpha_test: AlphaTest,
) -> TurntableTexture {
    let clean = shader
        .trim()
        .replace('\\', "/")
        .trim_start_matches('/')
        .to_string();
    if clean.is_empty() {
        return missing_texture();
    }
    let mut variants = vec![clean.clone()];
    if let Some(rest) = clean.strip_prefix("models/players/medium/") {
        variants.push(format!("models/players/{rest}"));
    }
    let mut candidates = Vec::new();
    for v in variants {
        if let Some(dot) = v.rfind('.') {
            if dot > v.rfind('/').unwrap_or(0) {
                candidates.push(v.clone());
                let stem = &v[..dot];
                for ext in [".tga", ".jpg", ".png", ".jpeg", ".bmp"] {
                    let alt = format!("{stem}{ext}");
                    if alt != v {
                        candidates.push(alt);
                    }
                }
                continue;
            }
        }
        for ext in [".tga", ".jpg", ".png", ".jpeg", ".bmp"] {
            candidates.push(format!("{v}{ext}"));
        }
    }
    for path in candidates {
        let Ok(Some(asset)) = reader.read(&path) else {
            continue;
        };
        if asset.bytes.is_empty() {
            continue;
        }
        let lower = path.to_ascii_lowercase();
        let decoded = if lower.ends_with(".tga") {
            decode_q3_tga(&asset.bytes, &path, &mut |_| {})
                .map(|img| (img.width, img.height, img.pixels))
                .or_else(|_| {
                    decode_tga(&asset.bytes, &path).map(|img| (img.width, img.height, img.pixels))
                })
                .ok()
        } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
            decode_jpeg(&asset.bytes, &path, |_| {})
                .ok()
                .map(|img| (img.width, img.height, img.pixels))
        } else if lower.ends_with(".png") {
            decode_png(&asset.bytes, &path)
                .ok()
                .map(|img| (img.width, img.height, img.pixels))
        } else if lower.ends_with(".bmp") {
            decode_bmp(&asset.bytes, &path)
                .ok()
                .map(|img| (img.width, img.height, img.pixels))
        } else {
            None
        };
        if let Some((width, height, mut pixels)) = decoded {
            if alpha_test == AlphaTest::None {
                for px in pixels.as_chunks_mut::<4>().0 {
                    px[3] = 255;
                }
            }
            return TurntableTexture {
                width,
                height,
                pixels,
                alpha_test,
            };
        }
    }
    missing_texture()
}

fn load_q3_texture(
    reader: &CatalogSceneAssetReader,
    shaders: &HashMap<String, ShaderDefinition>,
    shader: &str,
) -> Option<TurntableTexture> {
    let clean = shader.trim().replace('\\', "/");
    let normalized = clean.trim_start_matches('/');
    if normalized.is_empty() {
        return Some(missing_texture());
    }
    let Some(def) = shaders.get(&q3_shader_key(normalized)) else {
        return Some(decode_q3_direct_image(reader, normalized, AlphaTest::None));
    };
    if def.surface_parms.iter().any(|p| p == "nodraw") {
        return None;
    }
    let image_stages: Vec<(&ParsedShaderStage, &str)> = def
        .stages
        .iter()
        .filter_map(|stage| stage_image_name(stage).map(|name| (stage, name)))
        .collect();
    let is_additive = |stage: &ParsedShaderStage| -> bool {
        let (src, dst) = stage.stage.blend;
        dst == BlendFactor::One && (src == BlendFactor::One || src == BlendFactor::SrcAlpha)
    };
    let chosen = image_stages
        .iter()
        .rev()
        .find(|(stage, _)| stage.stage.tc_gen == TexCoordGenerator::Texture && !is_additive(stage))
        .or_else(|| image_stages.first())
        .copied();
    if let Some((stage, name)) = chosen {
        return Some(decode_q3_direct_image(reader, name, stage.stage.alpha_func));
    }
    if def
        .stages
        .iter()
        .any(|s| matches!(s.stage.map, ShaderMap::WhiteImage))
    {
        return Some(TurntableTexture {
            width: 1,
            height: 1,
            pixels: vec![255, 255, 255, 255],
            alpha_test: AlphaTest::None,
        });
    }
    Some(missing_texture())
}

fn q3_model_world_point(origin: Vec3Out, axis: &AxisOut, p: Vec3Out) -> [f32; 3] {
    [
        origin.x + axis.forward.x * p.x + axis.left.x * p.y + axis.up.x * p.z,
        origin.y + axis.forward.y * p.x + axis.left.y * p.y + axis.up.y * p.z,
        origin.z + axis.forward.z * p.x + axis.left.z * p.y + axis.up.z * p.z,
    ]
}

fn q3_model_world_dir(axis: &AxisOut, n: Vec3Out) -> [f32; 3] {
    [
        axis.forward.x * n.x + axis.left.x * n.y + axis.up.x * n.z,
        axis.forward.y * n.x + axis.left.y * n.y + axis.up.y * n.z,
        axis.forward.z * n.x + axis.left.z * n.y + axis.up.z * n.z,
    ]
}

fn compose_q3_tag(
    parent_origin: Vec3Out,
    parent_axis: &AxisOut,
    tag_origin: Vec3Out,
    tag_axis: &AxisOut,
) -> (Vec3Out, AxisOut) {
    let o = q3_model_world_point(parent_origin, parent_axis, tag_origin);
    let f = q3_model_world_dir(parent_axis, tag_axis.forward);
    let l = q3_model_world_dir(parent_axis, tag_axis.left);
    let u = q3_model_world_dir(parent_axis, tag_axis.up);
    (
        Vec3Out {
            x: o[0],
            y: o[1],
            z: o[2],
        },
        AxisOut {
            forward: Vec3Out {
                x: f[0],
                y: f[1],
                z: f[2],
            },
            left: Vec3Out {
                x: l[0],
                y: l[1],
                z: l[2],
            },
            up: Vec3Out {
                x: u[0],
                y: u[1],
                z: u[2],
            },
        },
    )
}

fn load_q3_part(
    reader: &CatalogSceneAssetReader,
    candidates: &[String],
) -> Result<DecodedMd3Model, String> {
    for p in candidates {
        if let Ok(Some(asset)) = reader.read(p) {
            if !asset.bytes.is_empty() {
                return parse_md3(&asset.bytes, p).map_err(|e| e.to_string());
            }
        }
    }
    Err(format!("Missing Q3 part: {}", candidates.join(", ")))
}

fn load_q3_skin(
    reader: &CatalogSceneAssetReader,
    candidates: &[String],
) -> HashMap<String, String> {
    for p in candidates {
        if let Ok(Some(asset)) = reader.read(p) {
            if !asset.bytes.is_empty() {
                return parse_q3_skin_file(&asset.bytes);
            }
        }
    }
    HashMap::new()
}

fn load_q3_scene(
    reader: &CatalogSceneAssetReader,
    req: &CharacterPreviewRequest,
) -> Result<TurntableScene, String> {
    let m = &req.model;
    let skin = if req.skin.is_empty() {
        "default"
    } else {
        req.skin.as_str()
    };
    let lower = load_q3_part(
        reader,
        &[
            format!("models/players/{m}/lower.md3"),
            format!("models/players/characters/{m}/lower.md3"),
        ],
    )?;
    let upper = load_q3_part(
        reader,
        &[
            format!("models/players/{m}/upper.md3"),
            format!("models/players/characters/{m}/upper.md3"),
        ],
    )?;
    let head = load_q3_part(
        reader,
        &[
            format!("models/players/{m}/head.md3"),
            format!("models/players/heads/{m}/{m}.md3"),
        ],
    )?;
    let lower_skin = load_q3_skin(
        reader,
        &[
            format!("models/players/{m}/lower_{skin}.skin"),
            format!("models/players/characters/{m}/lower_{skin}.skin"),
            format!("models/players/{m}/lower_default.skin"),
        ],
    );
    let upper_skin = load_q3_skin(
        reader,
        &[
            format!("models/players/{m}/upper_{skin}.skin"),
            format!("models/players/characters/{m}/upper_{skin}.skin"),
            format!("models/players/{m}/upper_default.skin"),
        ],
    );
    let head_skin = load_q3_skin(
        reader,
        &[
            format!("models/players/{m}/head_{skin}.skin"),
            format!("models/players/heads/{m}/head_{skin}.skin"),
            format!("models/players/{m}/head_default.skin"),
        ],
    );

    // Parse `animation.cfg` identically to TS `loadQ3Character` so legs use `LEGS_IDLE`
    // and torso uses `TORSO_STAND` (NOT frame 0 `BOTH_DEATH1`!).
    let anim_cfg = [
        format!("models/players/{m}/animation.cfg"),
        format!("models/players/characters/{m}/animation.cfg"),
    ]
    .into_iter()
    .find_map(|p| {
        let asset = reader.read(&p).ok().flatten()?;
        if asset.bytes.is_empty() {
            return None;
        }
        let text: String = asset.bytes.iter().map(|&b| b as char).collect();
        parse_player_animation_config(&text, &p).ok()
    });
    let clamp_frame = |model: &DecodedMd3Model, first: Option<i32>| -> usize {
        if model.frames.is_empty() {
            return 0;
        }
        let max_idx = model.frames.len() - 1;
        first.unwrap_or(0).clamp(0, max_idx as i32) as usize
    };
    let legs_frame = clamp_frame(
        &lower,
        anim_cfg
            .as_ref()
            .and_then(|c| c.animations.get(Q3_LEGS_IDLE))
            .and_then(|a| a.as_ref())
            .map(|a| a.first_frame),
    );
    let torso_frame = clamp_frame(
        &upper,
        anim_cfg
            .as_ref()
            .and_then(|c| c.animations.get(Q3_TORSO_STAND))
            .and_then(|a| a.as_ref())
            .map(|a| a.first_frame),
    );

    let shaders = load_q3_shaders(reader);
    let mut textures: Vec<TurntableTexture> = Vec::new();
    let mut tex_cache: HashMap<String, Option<usize>> = HashMap::new();
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    let mut append_part = |model: &DecodedMd3Model,
                           skin_map: &HashMap<String, String>,
                           frame_idx: usize,
                           origin: Vec3Out,
                           axis: &AxisOut| {
        for surface in &model.surfaces {
            let sname = surface.name.to_ascii_lowercase();
            let shader = skin_map
                .get(&sname)
                .or_else(|| skin_map.get(&format!("{sname}_t")))
                .or_else(|| sname.strip_suffix("_t").and_then(|base| skin_map.get(base)))
                .cloned()
                .or_else(|| surface.shaders.first().map(|s| s.name.clone()))
                .unwrap_or_default();
            let tex_idx = if let Some(&existing) = tex_cache.get(&shader) {
                existing
            } else {
                let loaded = load_q3_texture(reader, &shaders, &shader).map(|decoded| {
                    let idx = textures.len();
                    textures.push(decoded);
                    idx
                });
                tex_cache.insert(shader, loaded);
                loaded
            };
            let Some(tex_idx) = tex_idx else {
                continue;
            };
            let Some(frame_verts) = surface
                .frames
                .get(frame_idx)
                .or_else(|| surface.frames.first())
            else {
                continue;
            };
            let base = vertices.len();
            for (i, v) in frame_verts.iter().enumerate() {
                let uv = surface
                    .tex_coords
                    .get(i)
                    .copied()
                    .unwrap_or(Vec2Out { x: 0.0, y: 0.0 });
                vertices.push(TurntableVertex {
                    pos: q3_model_world_point(origin, axis, v.position),
                    normal: q3_model_world_dir(axis, v.normal),
                    uv: [uv.x, uv.y],
                    texture: tex_idx,
                });
            }
            for tri in &surface.triangles {
                for &tri_idx in &tri.indices {
                    indices.push(base + tri_idx as usize);
                }
            }
        }
    };

    let identity_origin = Vec3Out {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let identity_axis = AxisOut {
        forward: Vec3Out {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        left: Vec3Out {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        up: Vec3Out {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
    };
    append_part(
        &lower,
        &lower_skin,
        legs_frame,
        identity_origin,
        &identity_axis,
    );

    let (torso_origin, torso_axis) = lower
        .tags
        .get(legs_frame)
        .and_then(|tags| {
            tags.iter()
                .find(|t| t.name.eq_ignore_ascii_case("tag_torso"))
        })
        .map(|t| (t.origin, t.axes.clone()))
        .unwrap_or((identity_origin, identity_axis));
    append_part(&upper, &upper_skin, torso_frame, torso_origin, &torso_axis);

    let (head_origin, head_axis) = upper
        .tags
        .get(torso_frame)
        .and_then(|tags| {
            tags.iter()
                .find(|t| t.name.eq_ignore_ascii_case("tag_head"))
        })
        .map(|t| compose_q3_tag(torso_origin, &torso_axis, t.origin, &t.axes))
        .unwrap_or((torso_origin, torso_axis));
    append_part(&head, &head_skin, 0, head_origin, &head_axis);

    finish_scene(vertices, indices, textures, 0.85)
}

fn sample_bilinear(tex: &TurntableTexture, u: f32, v: f32) -> [f32; 4] {
    let wu = u - u.floor();
    let wv = v - v.floor();
    let px = wu * tex.width as f32 - 0.5;
    let py = wv * tex.height as f32 - 0.5;
    let x0 = px.floor() as isize;
    let y0 = py.floor() as isize;
    let fx = px - x0 as f32;
    let fy = py - y0 as f32;
    let w = tex.width as isize;
    let h = tex.height as isize;
    let xa = x0.rem_euclid(w) as usize;
    let xb = (x0 + 1).rem_euclid(w) as usize;
    let ya = y0.rem_euclid(h) as usize;
    let yb = (y0 + 1).rem_euclid(h) as usize;
    let mut out = [0.0f32; 4];
    let xs = [xa, xb];
    let ys = [ya, yb];
    for (ry, &yy) in ys.iter().enumerate() {
        let wy = if ry == 0 { 1.0 - fy } else { fy };
        for (rx, &xx) in xs.iter().enumerate() {
            let weight = (if rx == 0 { 1.0 - fx } else { fx }) * wy;
            let off = (yy * tex.width + xx) * 4;
            for (c, slot) in out.iter_mut().enumerate() {
                *slot += tex.pixels[off + c] as f32 * weight;
            }
        }
    }
    out
}

/// Exact port of `renderCharacterTurntable` (`src/app/bootstrap/character-turntable.ts`).
fn render_turntable(
    scene: &TurntableScene,
    yaw_radians: f32,
    width: usize,
    height: usize,
) -> Vec<u8> {
    let mut pixels = vec![0u8; width * height * 4];
    let mut depths = vec![f32::NEG_INFINITY; width * height];
    let cos = yaw_radians.cos();
    let sin = yaw_radians.sin();
    let pitch = 0.18f32;
    let cos_p = pitch.cos();
    let sin_p = pitch.sin();
    let vertical_extent = scene.half_height * cos_p + scene.radius * sin_p;
    let scale = (width as f32 * 0.44 / scene.radius).min(height as f32 * 0.47 / vertical_extent);
    let cam_dist = (scene.radius * 4.5).max(scene.half_height * 3.0).max(80.0);

    let project = |p: [f32; 3]| -> (f32, f32, f32, f32) {
        let dx = p[0] - scene.center[0];
        let dy = p[1] - scene.center[1];
        let dz = p[2] - scene.center[2];
        let forward = dx * cos - dy * sin;
        let right = dx * sin + dy * cos;
        let up = dz * cos_p - forward * sin_p;
        let toward = forward * cos_p + dz * sin_p;
        let persp = cam_dist / (cam_dist - toward).max(1.0);
        (
            width as f32 * 0.5 + right * scale * persp,
            height as f32 * 0.52 - up * scale * persp,
            persp / cam_dist,
            persp,
        )
    };

    // Amber floor ring ellipse (exact TS coordinates & colors).
    let floor = project([scene.center[0], scene.center[1], scene.floor_z]);
    let frx = (scene.radius * 1.1 * scale * floor.3).max(4.0);
    let fry = (frx * 0.24).max(5.0);
    let min_fy = ((floor.1 - fry).floor() as isize).max(0) as usize;
    let max_fy = ((floor.1 + fry).ceil() as isize)
        .min(height as isize - 1)
        .max(0) as usize;
    let min_fx = ((floor.0 - frx).floor() as isize).max(0) as usize;
    let max_fx = ((floor.0 + frx).ceil() as isize)
        .min(width as isize - 1)
        .max(0) as usize;
    for y in min_fy..=max_fy {
        for x in min_fx..=max_fx {
            let ex = (x as f32 + 0.5 - floor.0) / frx;
            let ey = (y as f32 + 0.5 - floor.1) / fry;
            let ellipse = ex * ex + ey * ey;
            if ellipse > 1.0 {
                continue;
            }
            let off = (y * width + x) * 4;
            if ellipse > 0.9 {
                pixels[off..off + 4].copy_from_slice(&[176, 118, 52, 150]);
            } else {
                pixels[off..off + 4].copy_from_slice(&[
                    5,
                    8,
                    12,
                    (105.0 * (1.0 - ellipse * 0.45)) as u8,
                ]);
            }
        }
    }

    #[derive(Clone, Copy)]
    struct Proj {
        x: f32,
        y: f32,
        q: f32,
        u: f32,
        v: f32,
        nx: f32,
        ny: f32,
        nz: f32,
        tex: usize,
    }
    let projected: Vec<Proj> = scene
        .vertices
        .iter()
        .map(|v| {
            let (px, py, q, _) = project(v.pos);
            let fwd = v.normal[0] * cos - v.normal[1] * sin;
            let right = v.normal[0] * sin + v.normal[1] * cos;
            Proj {
                x: px,
                y: py,
                q,
                u: v.uv[0],
                v: v.uv[1],
                nx: right,
                ny: v.normal[2] * cos_p - fwd * sin_p,
                nz: fwd * cos_p + v.normal[2] * sin_p,
                tex: v.texture,
            }
        })
        .collect();

    let fallback = missing_texture();
    for tri in scene.indices.as_chunks::<3>().0 {
        let (Some(&a), Some(&b), Some(&c)) = (
            projected.get(tri[0]),
            projected.get(tri[1]),
            projected.get(tri[2]),
        ) else {
            continue;
        };
        let denom = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
        if denom.abs() < 1e-6 {
            continue;
        }
        let inv_d = 1.0 / denom;
        let min_x = a.x.min(b.x).min(c.x).floor().max(0.0) as usize;
        let max_x =
            a.x.max(b.x)
                .max(c.x)
                .ceil()
                .min((width - 1) as f32)
                .max(0.0) as usize;
        let min_y = a.y.min(b.y).min(c.y).floor().max(0.0) as usize;
        let max_y =
            a.y.max(b.y)
                .max(c.y)
                .ceil()
                .min((height - 1) as f32)
                .max(0.0) as usize;
        let tex = scene.textures.get(a.tex).unwrap_or(&fallback);
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let wa = ((b.y - c.y) * (px - c.x) + (c.x - b.x) * (py - c.y)) * inv_d;
                let wb = ((c.y - a.y) * (px - c.x) + (a.x - c.x) * (py - c.y)) * inv_d;
                let wc = 1.0 - wa - wb;
                if wa < -0.0001 || wb < -0.0001 || wc < -0.0001 {
                    continue;
                }
                let q = wa * a.q + wb * b.q + wc * c.q;
                if q <= 0.0 {
                    continue;
                }
                let idx = y * width + x;
                if q <= depths[idx] {
                    continue;
                }
                let inv_q = 1.0 / q;
                let u = (wa * a.u * a.q + wb * b.u * b.q + wc * c.u * c.q) * inv_q;
                let v = (wa * a.v * a.q + wb * b.v * b.q + wc * c.v * c.q) * inv_q;
                let sample = sample_bilinear(tex, u, v);
                match tex.alpha_test {
                    AlphaTest::None => {}
                    AlphaTest::Gt0 => {
                        if sample[3] <= 0.0 {
                            continue;
                        }
                    }
                    AlphaTest::Ge128 => {
                        if sample[3] < 128.0 {
                            continue;
                        }
                    }
                    AlphaTest::Lt128 => {
                        if sample[3] >= 128.0 {
                            continue;
                        }
                    }
                }
                let mut nx = (wa * a.nx * a.q + wb * b.nx * b.q + wc * c.nx * c.q) * inv_q;
                let mut ny = (wa * a.ny * a.q + wb * b.ny * b.q + wc * c.ny * c.q) * inv_q;
                let mut nz = (wa * a.nz * a.q + wb * b.nz * b.q + wc * c.nz * c.q) * inv_q;
                let nlen = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-6);
                nx /= nlen;
                ny /= nlen;
                nz /= nlen;
                let key = (nx * -0.35 + ny * 0.72 + nz * 0.6).max(0.0);
                let fill = (nx * 0.45 + ny * 0.2 + nz * 0.75).max(0.0);
                let shade = (0.42 + key * 0.62 + fill * 0.28).min(1.18);
                depths[idx] = q;
                let off = idx * 4;
                pixels[off] = (sample[0] * shade).clamp(0.0, 255.0) as u8;
                pixels[off + 1] = (sample[1] * shade).clamp(0.0, 255.0) as u8;
                pixels[off + 2] = (sample[2] * shade).clamp(0.0, 255.0) as u8;
                pixels[off + 3] = sample[3].clamp(0.0, 255.0) as u8;
            }
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_requests_distinguish_character_weapon_and_monster_cache_keys() {
        let ch = CharacterPreviewRequest::character(
            "q1-classic-id1",
            GameFamily::Q1,
            "player",
            "",
            0,
            0,
        );
        let wp = CharacterPreviewRequest::weapon(
            "q1-classic-id1",
            GameFamily::Q1,
            "v_rock2",
            Some("progs/v_rock2.mdl".into()),
        );
        let mn =
            CharacterPreviewRequest::monster("q1-classic-id1", GameFamily::Q1, "shambler", None);
        assert_eq!(ch.preview_kind, TurntablePreviewKind::Character);
        assert_eq!(wp.preview_kind, TurntablePreviewKind::Weapon);
        assert_eq!(mn.preview_kind, TurntablePreviewKind::Monster);
        assert_ne!(ch.cache_key(), wp.cache_key());
        assert_ne!(ch.cache_key(), mn.cache_key());
        assert_ne!(wp.cache_key(), mn.cache_key());
    }
}
