// SPDX-License-Identifier: GPL-2.0-or-later
//! Scene texture loading (port of `src/render/scene/textures.ts`).
//!
//! The TS promise/WeakMap caches become sync `Rc` maps keyed by string
//! and image pointer id; promise in-flight dedup is async-only behavior.

use crate::image_policy::{default_image_policy, snapshot_image_policy, ImagePolicy};
use crate::q2_image::q2_mipmapped_image;
use crate::resources::TextureSampling;
use crate::resources::{
    ImageContentLevel, ImageLevel, Palette, PaletteTransparency, RenderImage, RendererImage,
    RendererImageSource, SceneImageRegistry, TextureFilter,
};
use crate::skin::flood_skin;
use quake_formats::gif::{decode_gif, GifRgba};
use quake_formats::indexed::{decode_pcx, decode_qpic, decode_wal, PcxImage, Q1MipTexture};
use quake_formats::jpeg::{decode_jpeg, JpegError};

fn jpeg_error_text(error: JpegError) -> String {
    match &error {
        JpegError::Source(inner) => format!("JpegSourceError:{}:{}", inner.offset, inner.message),
        JpegError::Binary(inner) => format!("BinaryError:{inner}"),
    }
}
use quake_formats::mip::{generate_mip_chain, MipProfile, RgbaImage as FormatsRgba};
use quake_formats::png::decode_png;
use quake_formats::tga::decode_q3_tga;
use quake_formats::tga::decode_tga;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// `SceneAsset` in `render/scene/textures.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneAsset {
    pub bytes: Vec<u8>,
    pub source: RendererImageSource,
}

/// `SceneAssetReader` in `render/scene/textures.ts`.
///
/// `read` returning `Err` mirrors a rejecting promise; the loader skips
/// errors whose message starts with "Ambiguous content path" and
/// propagates the rest.
pub trait SceneAssetReader {
    fn read(&self, path: &str) -> Result<Option<SceneAsset>, String>;
    fn read_original(&self, _path: &str) -> Result<Option<SceneAsset>, String> {
        Ok(None)
    }
    /// Enumerate asset paths under a directory prefix (shader script
    /// discovery); empty when the backing store cannot list.
    fn list(&self, _prefix: &str) -> Vec<String> {
        Vec::new()
    }
}

/// `TextureFamily` for `SceneTextureLoadOptions`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextureFamily {
    Q1,
    Q2,
    Q3,
}

/// `SceneTextureLoadOptions` in `render/scene/textures.ts`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SceneTextureLoadOptions {
    pub mipmap: Option<bool>,
    pub wrap: Option<String>,
    pub family: Option<TextureFamily>,
    pub usage: Option<String>,
}

/// `SceneTexture` in `render/scene/textures.ts`.
#[derive(Debug)]
pub struct SceneTexture {
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub image: Rc<RendererImage>,
    pub content: RenderImage,
    pub fullbright: Option<Rc<RendererImage>>,
}

fn repeat_sampling() -> TextureSampling {
    TextureSampling {
        wrap_repeat: true,
        filter: TextureFilter::LinearMipmapNearest,
    }
}

/// `SceneTextureLoader` in `render/scene/textures.ts`.
pub struct SceneTextureLoader {
    pub images: Rc<SceneImageRegistry>,
    pub reader: Rc<RefCell<dyn SceneAssetReader>>,
    pub palette: Option<Rc<Palette>>,
    policy: Option<ImagePolicy>,
    strict: bool,
    fullbright_first: usize,
    loaded: RefCell<std::collections::HashMap<String, Rc<SceneTexture>>>,
    requests: RefCell<std::collections::HashMap<String, (String, SceneTextureLoadOptions)>>,
    owned_images: RefCell<Vec<Rc<RendererImage>>>,
    animation_frames: RefCell<Vec<(Rc<RendererImage>, Rc<Vec<RenderImage>>)>>,
    stop_animations: RefCell<Vec<Rc<dyn Fn()>>>,
    closed: Cell<bool>,
    pub white: Rc<SceneTexture>,
    pub missing: Rc<SceneTexture>,
}

impl SceneTextureLoader {
    /// `new SceneTextureLoader(owner, reader, palette, options)` in
    /// `render/scene/textures.ts`.
    pub fn new(
        images: Rc<SceneImageRegistry>,
        reader: Rc<RefCell<dyn SceneAssetReader>>,
        palette: Option<Rc<Palette>>,
        policy: Option<ImagePolicy>,
        fullbright_first: Option<usize>,
        strict: bool,
    ) -> SceneTextureLoader {
        let mut loader = SceneTextureLoader {
            images: images.clone(),
            reader,
            palette,
            policy: policy.as_ref().map(snapshot_image_policy),
            strict,
            fullbright_first: fullbright_first.unwrap_or(224),
            loaded: RefCell::new(std::collections::HashMap::new()),
            requests: RefCell::new(std::collections::HashMap::new()),
            owned_images: RefCell::new(Vec::new()),
            animation_frames: RefCell::new(Vec::new()),
            stop_animations: RefCell::new(Vec::new()),
            closed: Cell::new(false),
            white: Rc::new(SceneTexture {
                name: String::new(),
                width: 0,
                height: 0,
                image: Rc::new(RendererImage {
                    owner: images.owner.clone(),
                    ordinal: 0,
                    source: RendererImageSource::Generated {
                        name: String::new(),
                    },
                    width: 0,
                    height: 0,
                }),
                content: RenderImage::Rgba8 {
                    levels: Vec::new(),
                    border_color: border(0.0),
                },
                fullbright: None,
            }),
            missing: Rc::new(SceneTexture {
                name: String::new(),
                width: 0,
                height: 0,
                image: Rc::new(RendererImage {
                    owner: images.owner.clone(),
                    ordinal: 0,
                    source: RendererImageSource::Generated {
                        name: String::new(),
                    },
                    width: 0,
                    height: 0,
                }),
                content: RenderImage::Rgba8 {
                    levels: Vec::new(),
                    border_color: border(0.0),
                },
                fullbright: None,
            }),
        };
        loader.white = loader.register(
            "*white",
            RenderImage::Rgba8 {
                levels: vec![ImageLevel {
                    width: 1,
                    height: 1,
                    pixels: vec![255, 255, 255, 255],
                }],
                border_color: border(1.0),
            },
            TextureSampling {
                wrap_repeat: true,
                filter: TextureFilter::Nearest,
            },
            None,
            (1, 1),
        );
        let mut pixels = vec![0u8; 16 * 16 * 4];
        for y in 0..16 {
            for x in 0..16 {
                let edge = x == 0 || y == 0 || x == 15 || y == 15;
                pixels[(y * 16 + x) * 4..(y * 16 + x) * 4 + 4].copy_from_slice(if edge {
                    &[255, 255, 255, 255]
                } else {
                    &[32, 32, 32, 255]
                });
            }
        }
        let missing_levels: Vec<ImageLevel> = generate_mip_chain(
            &FormatsRgba {
                width: 16,
                height: 16,
                pixels,
            },
            MipProfile::Box,
        )
        .unwrap_or_else(|_| {
            vec![FormatsRgba {
                width: 16,
                height: 16,
                pixels: vec![0; 1024],
            }]
        })
        .into_iter()
        .map(|level| ImageLevel {
            width: level.width,
            height: level.height,
            pixels: level.pixels,
        })
        .collect();
        loader.missing = loader.register(
            "*default",
            RenderImage::Rgba8 {
                levels: missing_levels,
                border_color: quake_contracts::math::Vec4 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    w: 1.0,
                },
            },
            repeat_sampling(),
            None,
            (16, 16),
        );
        loader
    }

    /// `register` in `render/scene/textures.ts`.
    ///
    /// Panics with "Scene texture loader is closed" once closed, mirroring
    /// the throwing `requireOpen` in the original; every other loader
    /// entry point returns errors.
    pub fn register(
        &self,
        name: &str,
        content: RenderImage,
        sampling: TextureSampling,
        source: Option<RendererImageSource>,
        logical: (usize, usize),
    ) -> Rc<SceneTexture> {
        self.require_open().expect("Scene texture loader is closed");
        let image = self
            .images
            .register(name, content.clone(), sampling, source.clone())
            .expect("image registered");
        self.owned_images.borrow_mut().push(image.clone());
        let mut fullbright = None;
        if let RenderImage::Indexed8 {
            levels,
            palette,
            transparency,
            fullbright: Some(range),
            translation,
        } = &content
        {
            {
                let convert = |level: &ImageLevel| -> ImageLevel {
                    let mut pixels = vec![0u8; level.width * level.height * 4];
                    for (offset, index) in level.pixels.iter().enumerate() {
                        let index = *index as usize;
                        if index < range.0 || index > range.1 {
                            continue;
                        }
                        if matches!(transparency, PaletteTransparency::Index { index: transparent } if *transparent == index)
                            || matches!(transparency, PaletteTransparency::Q1Fence { index: transparent } if *transparent as usize == index)
                        {
                            continue;
                        }
                        let translated = translation
                            .as_ref()
                            .and_then(|translation| translation.get(index))
                            .copied()
                            .unwrap_or(index as u8)
                            as usize;
                        for channel in 0..3 {
                            pixels[offset * 4 + channel] = palette
                                .colors
                                .get(translated * 3 + channel)
                                .copied()
                                .unwrap_or(0);
                        }
                        pixels[offset * 4 + 3] = 255;
                    }
                    ImageLevel {
                        width: level.width,
                        height: level.height,
                        pixels,
                    }
                };
                let mut combined: Vec<ImageLevel> = levels.iter().map(convert).collect();
                let first = combined.first().cloned().unwrap_or(ImageLevel {
                    width: 0,
                    height: 0,
                    pixels: Vec::new(),
                });
                combined[0] = first;
                let image_fullbright = self
                    .images
                    .register(
                        &format!("{name}:fullbright"),
                        RenderImage::Rgba8 {
                            levels: combined,
                            border_color: border(0.0),
                        },
                        sampling,
                        source,
                    )
                    .expect("fullbright registered");
                self.owned_images
                    .borrow_mut()
                    .push(image_fullbright.clone());
                fullbright = Some(image_fullbright);
            }
        }
        Rc::new(SceneTexture {
            name: name.to_string(),
            width: logical.0,
            height: logical.1,
            image,
            content,
            fullbright,
        })
    }

    /// `q1Embedded` in `render/scene/textures.ts`.
    pub fn q1_embedded(&self, texture: &Q1MipTexture) -> Result<Option<Rc<SceneTexture>>, String> {
        let (name, width, height, levels) = match texture {
            Q1MipTexture::Embedded {
                name,
                width,
                height,
                levels,
            } => (name.clone(), *width, *height, levels),
            Q1MipTexture::External { .. } => return Ok(None),
        };
        let palette = self
            .palette
            .clone()
            .ok_or_else(|| "Embedded Quake textures require their content palette".to_string())?;
        let to_levels = |index: usize, level: &quake_formats::indexed::MipLevel| -> ImageLevel {
            ImageLevel {
                width: (width >> index).max(1),
                height: (height >> index).max(1),
                pixels: level.pixels.clone(),
            }
        };
        let render_levels: Vec<ImageLevel> = levels
            .iter()
            .enumerate()
            .map(|(index, level)| to_levels(index, level))
            .collect();
        let transparency = if name.starts_with('{') {
            PaletteTransparency::Q1Fence { index: 255 }
        } else {
            PaletteTransparency::Opaque
        };
        let fullbright = if name.starts_with("sky") || name.starts_with('*') {
            None
        } else {
            Some((self.fullbright_first, 255))
        };
        let content =
            indexed_render_image(render_levels, &palette, transparency, fullbright, None)?;
        let (logical_width, logical_height) = content.levels_size();
        Ok(Some(self.register(
            &name,
            content,
            repeat_sampling(),
            None,
            (logical_width, logical_height),
        )))
    }

    /// `sampleSurface` in `render/scene/textures.ts`.
    pub fn sample_surface(
        &self,
        texture: &Rc<SceneTexture>,
        mipmap: bool,
        wrap: &str,
    ) -> Result<Rc<SceneTexture>, String> {
        self.require_open()?;
        if mipmap && wrap == "repeat" {
            return Ok(texture.clone());
        }
        let key = format!("\0surface:{}\0{mipmap}\0{wrap}", texture.image.ordinal);
        if let Some(existing) = self.loaded.borrow().get(&key) {
            return Ok(existing.clone());
        }
        let content = match &texture.content {
            RenderImage::Rgba8 {
                levels,
                border_color,
            } => RenderImage::Rgba8 {
                levels: if mipmap {
                    levels.clone()
                } else {
                    levels[..1].to_vec()
                },
                border_color: *border_color,
            },
            RenderImage::Indexed8 {
                levels,
                palette,
                transparency,
                fullbright,
                translation,
            } => RenderImage::Indexed8 {
                levels: if mipmap {
                    levels.clone()
                } else {
                    levels[..1].to_vec()
                },
                palette: palette.clone(),
                transparency: *transparency,
                fullbright: *fullbright,
                translation: translation.clone(),
            },
            RenderImage::Depth32f { levels } => RenderImage::Depth32f {
                levels: if mipmap {
                    levels.clone()
                } else {
                    levels[..1].to_vec()
                },
            },
        };
        let logical = (texture.width, texture.height);
        let sampled = self.register(
            &texture.name.clone(),
            content,
            TextureSampling {
                wrap_repeat: wrap == "repeat",
                filter: if mipmap {
                    TextureFilter::LinearMipmapNearest
                } else {
                    TextureFilter::Linear
                },
            },
            Some(texture.image.source.clone()),
            logical,
        );
        if let Some(frames) = self.frames_for(&texture.image) {
            let transformed: Vec<RenderImage> = frames
                .iter()
                .map(|frame| match frame {
                    RenderImage::Rgba8 {
                        levels,
                        border_color,
                    } => RenderImage::Rgba8 {
                        levels: if mipmap {
                            levels.clone()
                        } else {
                            levels[..1].to_vec()
                        },
                        border_color: *border_color,
                    },
                    other => other.clone(),
                })
                .collect();
            self.animate(&sampled, transformed);
        }
        self.loaded.borrow_mut().insert(key, sampled.clone());
        Ok(sampled)
    }

    /// `load` in `render/scene/textures.ts`.
    pub fn load(
        &self,
        name: &str,
        options: SceneTextureLoadOptions,
    ) -> Result<Option<Rc<SceneTexture>>, String> {
        self.require_open()?;
        if options
            .family
            .is_none_or(|family| family == TextureFamily::Q3)
        {
            if name == "*white" {
                return Ok(Some(self.white.clone()));
            }
            if name == "*default" {
                return Ok(Some(self.missing.clone()));
            }
        }
        let key = format!(
            "{name}\0{}\0{}\0{}\0{}",
            options.mipmap != Some(false),
            options.wrap.as_deref().unwrap_or("repeat"),
            match options.family {
                Some(TextureFamily::Q1) => "q1",
                Some(TextureFamily::Q2) => "q2",
                _ => "q3",
            },
            options.usage.as_deref().unwrap_or("")
        );
        if let Some(existing) = self.loaded.borrow().get(&key) {
            return Ok(Some(existing.clone()));
        }
        self.requests
            .borrow_mut()
            .insert(key.clone(), (name.to_string(), options.clone()));
        match self.load_uncached(name, &options) {
            Ok(texture) => {
                if let Some(texture) = &texture {
                    self.loaded.borrow_mut().insert(key, texture.clone());
                }
                Ok(texture)
            }
            Err(error) => {
                // The promise eviction on throw removes BOTH caches.
                self.loaded.borrow_mut().remove(&key);
                self.requests.borrow_mut().remove(&key);
                Err(error)
            }
        }
    }

    /// `prepareReplacement` in `render/scene/textures.ts`.
    pub fn prepare_replacement(&self, replacement: &SceneTextureLoader) -> Result<(), String> {
        self.require_open()?;
        let requests: Vec<(String, SceneTextureLoadOptions)> = self
            .requests
            .borrow()
            .values()
            .map(|(name, options)| (name.clone(), options.clone()))
            .collect();
        for (name, options) in requests {
            let _ = replacement.load(&name, options)?;
        }
        self.require_open()?;
        Ok(())
    }

    fn require_open(&self) -> Result<(), String> {
        if self.closed.get() {
            return Err("Scene texture loader is closed".to_string());
        }
        Ok(())
    }

    /// `disposeImages` in `render/scene/textures.ts`.
    pub fn dispose_images(&self) {
        self.close();
        let owned: Vec<Rc<RendererImage>> = self.owned_images.borrow().clone();
        for image in owned {
            if self.images.is_resident(&image) {
                let _ = self.images.release(&image);
            }
        }
        self.owned_images.borrow_mut().clear();
    }

    /// `close` in `render/scene/textures.ts`.
    pub fn close(&self) {
        self.closed.set(true);
        let stops: Vec<Rc<dyn Fn()>> = self.stop_animations.borrow().clone();
        for stop in stops {
            stop();
        }
        self.stop_animations.borrow_mut().clear();
        self.animation_frames.borrow_mut().clear();
        self.loaded.borrow_mut().clear();
        self.requests.borrow_mut().clear();
    }

    fn frames_for(&self, image: &Rc<RendererImage>) -> Option<Rc<Vec<RenderImage>>> {
        self.animation_frames
            .borrow()
            .iter()
            .find(|(entry, _)| Rc::ptr_eq(entry, image))
            .map(|(_, frames)| frames.clone())
    }

    fn animate(&self, texture: &Rc<SceneTexture>, frames: Vec<RenderImage>) {
        if frames.len() < 2 {
            return;
        }
        self.animation_frames
            .borrow_mut()
            .push((texture.image.clone(), Rc::new(frames.clone())));
        let frames = Rc::new(frames);
        let images = self.images.clone();
        let image = texture.image.clone();
        let previous = Cell::new(0usize);
        // The tracked-animation onStop in the original also clears the
        // animation/frame collections; those clear at close() instead,
        // which has identical observable behavior.
        let frames_update = frames.clone();
        let images_update = images.clone();
        let image_update = image.clone();
        match images.track_animation(
            &image,
            Box::new(move |milliseconds: f64| {
                // The Q2 donor deliberately ignores GIF delays and loops forever at 10 Hz.
                let beat = (milliseconds / 100.0).floor() as i64;
                let index = beat.rem_euclid(frames_update.len() as i64) as usize;
                if index == previous.get() {
                    return;
                }
                previous.set(index);
                let frame = &frames_update[index];
                if let RenderImage::Rgba8 { levels, .. } = frame {
                    for (level, content) in levels.iter().enumerate() {
                        let _ = images_update.update(
                            &image_update,
                            level,
                            ImageContentLevel::Pixels(content.clone()),
                        );
                    }
                }
            }),
            Box::new(move || {}),
        ) {
            Ok(stop) => self.stop_animations.borrow_mut().push(stop),
            Err(_) => {
                self.animation_frames
                    .borrow_mut()
                    .retain(|(entry, _)| !Rc::ptr_eq(entry, &texture.image));
            }
        }
    }
}

fn border(v: f32) -> quake_contracts::math::Vec4 {
    quake_contracts::math::Vec4 {
        x: v,
        y: v,
        z: v,
        w: v,
    }
}

trait LevelsSize {
    fn levels_size(&self) -> (usize, usize);
}

impl LevelsSize for RenderImage {
    fn levels_size(&self) -> (usize, usize) {
        match self {
            RenderImage::Rgba8 { levels, .. } => levels
                .first()
                .map(|level| (level.width, level.height))
                .unwrap_or((0, 0)),
            RenderImage::Indexed8 { levels, .. } => levels
                .first()
                .map(|level| (level.width, level.height))
                .unwrap_or((0, 0)),
            RenderImage::Depth32f { levels } => levels
                .first()
                .map(|level| (level.width, level.height))
                .unwrap_or((0, 0)),
        }
    }
}

/// Bridge for `indexedRenderImage` in `formats/images/palette.ts`.
///
/// Validates through the same checks as `indexed_image` in
/// `quake-formats`, then builds the staged render-contract `Indexed8`.
fn indexed_render_image(
    levels: Vec<ImageLevel>,
    palette: &Palette,
    transparency: PaletteTransparency,
    fullbright: Option<(usize, usize)>,
    translation: Option<Vec<u8>>,
) -> Result<RenderImage, String> {
    if palette.colors.len() != 768 {
        return Err("RangeError:A Quake palette requires 256 RGB entries".to_string());
    }
    if let Some(translation) = &translation {
        if translation.len() != 256 {
            return Err("RangeError:Palette translation requires 256 entries".to_string());
        }
    }
    for level in &levels {
        if level.width == 0 || level.height == 0 || level.pixels.len() != level.width * level.height
        {
            return Err("RangeError:Indexed image dimensions do not match its indices".to_string());
        }
    }
    Ok(RenderImage::Indexed8 {
        levels,
        palette: palette.clone(),
        transparency,
        fullbright,
        translation,
    })
}

/// `rgba` private helper in `render/scene/textures.ts`.
fn rgba_content(image: &FormatsRgba, mipmap: bool) -> Result<RenderImage, String> {
    let indexed_levels = if mipmap {
        generate_mip_chain(image, MipProfile::Box)?
    } else {
        vec![image.clone()]
    };
    let levels: Vec<ImageLevel> = indexed_levels
        .into_iter()
        .map(|level| ImageLevel {
            width: level.width,
            height: level.height,
            pixels: level.pixels,
        })
        .collect();
    Ok(RenderImage::Rgba8 {
        levels,
        border_color: border(0.0),
    })
}

impl SceneTextureLoader {
    fn adopt_original_size(
        &self,
        logical: &mut (usize, usize),
        decode: impl Fn() -> Result<(usize, usize), String>,
    ) -> Result<(), String> {
        match decode() {
            Ok(size) => {
                *logical = size;
                Ok(())
            }
            Err(error) => {
                if self.strict {
                    Err(error)
                } else {
                    self.require_open()?;
                    Ok(())
                }
            }
        }
    }

    /// `loadUncached` in `render/scene/textures.ts`.
    fn load_uncached(
        &self,
        name: &str,
        options: &SceneTextureLoadOptions,
    ) -> Result<Option<Rc<SceneTexture>>, String> {
        let dot = name.rfind('.');
        let slash = name.rfind('/');
        let explicit = dot.is_some_and(|dot| slash.is_none_or(|slash| dot > slash));
        let base = match dot {
            Some(dot) if explicit => name[..dot].to_string(),
            _ => name.to_string(),
        };
        let wall = options.usage == Some("wall".to_string())
            || (options.usage.is_none()
                && (name.starts_with("textures/") || name.to_ascii_lowercase().ends_with(".wal")));
        let policy = match &self.policy {
            Some(policy) => Some(policy.clone()),
            None => match options.family {
                Some(TextureFamily::Q2) => Some(default_image_policy()),
                _ => None,
            },
        };
        let source_extensions: Vec<&str> = match options.family {
            Some(TextureFamily::Q2) => vec![
                ".png",
                ".jpg",
                ".tga",
                ".jpeg",
                ".bmp",
                ".gif",
                if wall { ".wal" } else { ".pcx" },
            ],
            Some(TextureFamily::Q1) => vec![
                ".lmp", ".tga", ".jpg", ".png", ".jpeg", ".pcx", ".bmp", ".gif",
            ],
            _ => vec![".tga", ".jpg", ".png", ".jpeg", ".pcx", ".bmp", ".gif"],
        };
        let overrides: Vec<String> = policy
            .as_ref()
            .and_then(|policy| policy.formats.clone())
            .map(|formats| {
                formats
                    .into_iter()
                    .map(|format| format!(".{format}"))
                    .collect()
            })
            .unwrap_or_else(|| {
                source_extensions
                    .iter()
                    .filter(|extension| ![".lmp", ".wal", ".pcx"].contains(extension))
                    .map(ToString::to_string)
                    .collect()
            });
        let extensions: Vec<String> = match &policy {
            Some(policy) if policy.formats.is_some() => {
                let mut combined = overrides.clone();
                match options.family {
                    Some(TextureFamily::Q1) => {
                        combined.extend([".lmp".to_string(), ".pcx".to_string()])
                    }
                    _ => combined.push(if options.family == Some(TextureFamily::Q2) && wall {
                        ".wal".to_string()
                    } else {
                        ".pcx".to_string()
                    }),
                }
                combined
            }
            _ => source_extensions.iter().map(ToString::to_string).collect(),
        };
        // Q2 Mod_LoadTexinfo requests .wal; shared BSP callers retain extensionless material names.
        let requested_name = if !explicit && options.family == Some(TextureFamily::Q2) && wall {
            format!("{name}.wal")
        } else {
            name.to_string()
        };
        let requested = if explicit {
            name[dot.unwrap() + 1..].to_ascii_lowercase()
        } else if requested_name != name {
            "wal".to_string()
        } else {
            String::new()
        };
        let native = requested == "pcx"
            || requested == "wal"
            || (options.family == Some(TextureFamily::Q1) && requested == "lmp");
        let truecolor = ["png", "jpg", "tga", "jpeg", "bmp", "gif"].contains(&requested.as_str());
        let usage = options.usage.clone().unwrap_or_else(|| {
            if wall {
                "wall".to_string()
            } else {
                "picture".to_string()
            }
        });
        let override_native = policy.as_ref().is_some_and(|policy| {
            policy.override_level >= 1
                && policy.override_usages.iter().any(|entry| entry == &usage)
                && (native || (policy.override_level > 1 && truecolor))
        });
        let produced: Vec<String> = extensions
            .iter()
            .map(|extension| format!("{base}{extension}"))
            .collect();
        let mut candidates: Vec<String> = Vec::new();
        let push_unique = |candidates: &mut Vec<String>, item: String| {
            if !candidates.contains(&item) {
                candidates.push(item);
            }
        };
        if override_native {
            for extension in &overrides {
                push_unique(&mut candidates, format!("{base}{extension}"));
            }
        }
        if explicit || requested_name != name {
            push_unique(&mut candidates, requested_name.clone());
        }
        for alternative in produced {
            push_unique(&mut candidates, alternative);
        }
        for path in candidates {
            // An unreadable candidate (for example an ambiguous
            // case-colliding path) is skipped like an absent one.
            let asset = match self.reader.borrow().read(&path) {
                Ok(asset) => asset,
                Err(error) => {
                    self.require_open()?;
                    if error.starts_with("Ambiguous content path") {
                        continue;
                    }
                    return Err(error);
                }
            };
            self.require_open()?;
            let Some(asset) = asset else { continue };
            // A candidate that cannot be decoded is skipped, like the source
            // engines trying each extension in turn -- not a fatal load.
            match self.decode_candidate(
                name, &path, &base, &asset, options, explicit, &requested, wall,
            ) {
                Ok(Some(texture)) => return Ok(Some(texture)),
                Ok(None) => continue,
                Err(error) => {
                    if self.strict || self.images.is_closed() {
                        return Err(error);
                    }
                    self.require_open()?;
                    continue;
                }
            }
        }
        Ok(None)
    }

    #[allow(clippy::too_many_arguments)]
    fn decode_candidate(
        &self,
        name: &str,
        path: &str,
        base: &str,
        asset: &SceneAsset,
        options: &SceneTextureLoadOptions,
        explicit: bool,
        requested: &str,
        wall: bool,
    ) -> Result<Option<Rc<SceneTexture>>, String> {
        let mipmap = options.mipmap != Some(false);
        let suffix = path.rsplit('.').next().unwrap_or(path).to_ascii_lowercase();
        let suffix_owned = format!(".{suffix}");
        let mut content: RenderImage;
        let mut animation: Option<Vec<RenderImage>> = None;
        if suffix_owned == ".gif" {
            let decoded = decode_gif(&asset.bytes, path).map_err(|error| error.to_string())?;
            let convert = |image: &GifRgba| -> Result<RenderImage, String> {
                let rgba = rgba_content(
                    &FormatsRgba {
                        width: image.width,
                        height: image.height,
                        pixels: image.pixels.clone(),
                    },
                    mipmap,
                )?;
                if options.family == Some(TextureFamily::Q2) && mipmap {
                    q2_mipmapped_image(&rgba).map_err(|error| error.to_string())
                } else {
                    Ok(rgba)
                }
            };
            let mut frames: Vec<RenderImage> = Vec::new();
            for frame in &decoded.frames {
                frames.push(convert(&frame.image)?);
            }
            if frames.is_empty() {
                let empty = GifRgba {
                    width: decoded.width,
                    height: decoded.height,
                    pixels: vec![],
                };
                frames.push(convert(&empty)?);
            }
            content = frames[0].clone();
            animation = Some(frames);
        } else if suffix_owned == ".lmp" {
            let palette = self.palette.clone().ok_or_else(|| {
                "Quake picture textures require their content palette".to_string()
            })?;
            let pic = decode_qpic(&asset.bytes, path).map_err(|error| error.to_string())?;
            content = indexed_render_image(
                vec![ImageLevel {
                    width: pic.width,
                    height: pic.height,
                    pixels: pic.indices.clone(),
                }],
                &palette,
                PaletteTransparency::Opaque,
                Some((self.fullbright_first, 255)),
                None,
            )?;
        } else if suffix_owned == ".wal" {
            let palette = self
                .palette
                .clone()
                .ok_or_else(|| "WAL textures require their content palette".to_string())?;
            let wal = decode_wal(&asset.bytes, path).map_err(|error| error.to_string())?;
            let levels: Vec<ImageLevel> = wal
                .levels
                .iter()
                .map(|level| ImageLevel {
                    width: level.width,
                    height: level.height,
                    pixels: level.pixels.clone(),
                })
                .collect();
            content =
                indexed_render_image(levels, &palette, PaletteTransparency::Opaque, None, None)?;
        } else if suffix_owned == ".pcx" {
            let pcx = decode_pcx(&asset.bytes, path).map_err(|error| error.to_string())?;
            content = self.pcx_content(path, &pcx, options)?;
        } else {
            if ![".png", ".tga", ".bmp", ".jpg", ".jpeg"].contains(&suffix_owned.as_str()) {
                return Err(format!("Unsupported scene image format: {path}"));
            }
            let (width, height, pixels): (usize, usize, Vec<u8>) = match suffix_owned.as_str() {
                ".png" => {
                    let decoded =
                        decode_png(&asset.bytes, path).map_err(|error| error.to_string())?;
                    (decoded.width, decoded.height, decoded.pixels)
                }
                ".tga" => match options.family {
                    None | Some(TextureFamily::Q3) => {
                        let decoded = decode_q3_tga(&asset.bytes, path, &mut |_| {})
                            .map_err(|error| error.to_string())?;
                        (decoded.width, decoded.height, decoded.pixels)
                    }
                    _ => {
                        let decoded =
                            decode_tga(&asset.bytes, path).map_err(|error| error.to_string())?;
                        (decoded.width, decoded.height, decoded.pixels)
                    }
                },
                ".bmp" => {
                    let decoded = quake_formats::bmp::decode_bmp(&asset.bytes, path)
                        .map_err(|error| error.to_string())?;
                    (decoded.width, decoded.height, decoded.pixels)
                }
                _ => {
                    let decoded =
                        decode_jpeg(&asset.bytes, path, |_| {}).map_err(jpeg_error_text)?;
                    (decoded.width, decoded.height, decoded.pixels)
                }
            };
            content = rgba_content(
                &FormatsRgba {
                    width,
                    height,
                    pixels,
                },
                mipmap,
            )?;
        }
        let mut logical = content.levels_size();
        let first_size = logical;
        // The original beneath a replacement only recovers the logical
        // size; an undecodable original keeps the loaded image's size.
        if options.family == Some(TextureFamily::Q2)
            && suffix_owned != ".wal"
            && (name.to_ascii_lowercase().ends_with(".wal") || (!explicit && wall))
        {
            if let Some(original) = self.read_original_file(&format!("{base}.wal"))? {
                self.adopt_original_size(&mut logical, || {
                    let wal = decode_wal(&original.bytes, &format!("{base}.wal"))
                        .map_err(|error| error.to_string())?;
                    Ok((wal.width, wal.height))
                })?;
            }
        }
        if options.family == Some(TextureFamily::Q2)
            && name.to_ascii_lowercase().ends_with(".pcx")
            && suffix_owned != ".pcx"
        {
            if let Some(requested) = self.read_original_file(name)? {
                self.adopt_original_size(&mut logical, || {
                    let pcx =
                        decode_pcx(&requested.bytes, name).map_err(|error| error.to_string())?;
                    Ok((pcx.width, pcx.height))
                })?;
            }
        }
        if options.family == Some(TextureFamily::Q1) && requested == "lmp" && suffix_owned != ".lmp"
        {
            if let Some(original) = self.read_original_file(name)? {
                self.adopt_original_size(&mut logical, || {
                    let pic =
                        decode_qpic(&original.bytes, name).map_err(|error| error.to_string())?;
                    Ok((pic.width, pic.height))
                })?;
            }
        }
        if let Some(original) = self.read_original_file(path)? {
            if logical == first_size {
                let fallback = logical;
                self.adopt_original_size(&mut logical, move || {
                    let decode_original = |bytes: &[u8]| -> Result<(usize, usize), String> {
                        match suffix_owned.as_str() {
                            ".pcx" => decode_pcx(bytes, path)
                                .map(|image| (image.width, image.height))
                                .map_err(|error| error.to_string()),
                            ".wal" => decode_wal(bytes, path)
                                .map(|image| (image.width, image.height))
                                .map_err(|error| error.to_string()),
                            ".lmp" => decode_qpic(bytes, path)
                                .map(|image| (image.width, image.height))
                                .map_err(|error| error.to_string()),
                            ".gif" => decode_gif(bytes, path)
                                .map(|image| (image.width, image.height))
                                .map_err(|error| error.to_string()),
                            ".png" => decode_png(bytes, path)
                                .map(|image| (image.width, image.height))
                                .map_err(|error| error.to_string()),
                            ".tga" => decode_tga(bytes, path)
                                .map(|image| (image.width, image.height))
                                .map_err(|error| error.to_string()),
                            ".jpg" | ".jpeg" => decode_jpeg(bytes, path, |_| {})
                                .map(|image| (image.width, image.height))
                                .map_err(jpeg_error_text),
                            ".bmp" => quake_formats::bmp::decode_bmp(bytes, path)
                                .map(|image| (image.width, image.height))
                                .map_err(|error| error.to_string()),
                            _ => Ok(fallback),
                        }
                    };
                    decode_original(&original.bytes)
                })?;
            }
        }
        if animation.is_none() && options.family == Some(TextureFamily::Q2) && mipmap {
            content = q2_mipmapped_image(&content).map_err(|error| error.to_string())?;
        }
        let wrap_repeat = !matches!(
            options.wrap.as_deref(),
            Some("clamp") | Some("clamp-to-edge")
        );
        let texture = self.register(
            name,
            content,
            TextureSampling {
                wrap_repeat,
                filter: if options.mipmap == Some(false) {
                    TextureFilter::Linear
                } else {
                    TextureFilter::LinearMipmapNearest
                },
            },
            Some(asset.source.clone()),
            logical,
        );
        if let Some(frames) = animation {
            self.animate(&texture, frames);
        }
        Ok(Some(texture))
    }

    fn read_original_file(&self, path: &str) -> Result<Option<SceneAsset>, String> {
        let original = self.reader.borrow().read_original(path);
        let original = original?;
        match original {
            Some(asset) => Ok(Some(asset)),
            None => self.reader.borrow().read(path),
        }
    }

    fn pcx_content(
        &self,
        path: &str,
        pcx: &PcxImage,
        options: &SceneTextureLoadOptions,
    ) -> Result<RenderImage, String> {
        let mipmap = options.mipmap != Some(false);
        if self.palette.is_none() && pcx.palette.is_none() {
            return Err(format!("PCX has no palette: {path}"));
        }
        // PCX-embedded palette wins over the content palette, matching
        // `pcx.palette ?? this.palette?.colors` in `textures.ts`.
        let palette_colors = match (&pcx.palette, &self.palette) {
            (Some(palette), _) => palette.clone(),
            (None, Some(palette)) => palette.colors.clone(),
            (None, None) => return Err(format!("PCX palette was lost: {path}")),
        };
        if options.family == Some(TextureFamily::Q2)
            && (options.usage == Some("skin".to_string())
                || options.usage == Some("sprite".to_string()))
            && self.palette.is_some()
        {
            let palette = self.palette.clone().expect("palette checked");
            let pixels = if options.usage == Some("skin".to_string()) {
                flood_skin(&pcx.indices, pcx.width, pcx.height, &palette.colors)
            } else {
                pcx.indices.clone()
            };
            return indexed_render_image(
                vec![ImageLevel {
                    width: pcx.width,
                    height: pcx.height,
                    pixels,
                }],
                &palette,
                PaletteTransparency::Index { index: 255 },
                None,
                None,
            );
        }
        let mut pixels = vec![0u8; pcx.width * pcx.height * 4];
        let count = pcx.indices.len();
        for (offset, index) in pcx.indices.iter().enumerate() {
            let index = *index as usize;
            let mut color = index;
            if options.family == Some(TextureFamily::Q2) && index == 255 {
                let above = if offset > pcx.width {
                    Some(pcx.indices[offset - pcx.width] as usize)
                } else {
                    None
                };
                let below = if offset < count.saturating_sub(pcx.width) {
                    Some(pcx.indices[offset + pcx.width] as usize)
                } else {
                    None
                };
                let left = if offset > 0 {
                    Some(pcx.indices[offset - 1] as usize)
                } else {
                    None
                };
                let right = if offset + 1 < count {
                    Some(pcx.indices[offset + 1] as usize)
                } else {
                    None
                };
                color = [above, below, left, right]
                    .into_iter()
                    .flatten()
                    .find(|value| *value != 255)
                    .unwrap_or(0);
            }
            for channel in 0..3 {
                pixels[offset * 4 + channel] = palette_colors
                    .get(color * 3 + channel)
                    .copied()
                    .unwrap_or(0);
            }
            pixels[offset * 4 + 3] = if options.family == Some(TextureFamily::Q2) && index == 255 {
                0
            } else {
                255
            };
        }
        rgba_content(
            &FormatsRgba {
                width: pcx.width,
                height: pcx.height,
                pixels,
            },
            mipmap,
        )
    }
}
