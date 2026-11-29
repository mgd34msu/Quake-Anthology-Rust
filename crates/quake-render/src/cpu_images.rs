// SPDX-License-Identifier: GPL-2.0-or-later
//! CPU texture storage: image registry, depth atlases, texture units.
//! Port of `src/render/cpu/textures.ts` (`CpuImages`).
//!
//! Uploaded pixels are detached from the caller; image ordinals belong
//! to one renderer generation.

use crate::resources::{
    DepthImageLevel, ImageContentLevel, ImageLevel, ImageResourceOperation, RenderImage,
    RendererImage, RendererResourceOwner, TextureFilter, TextureSampling,
};
use crate::submissions::TextureBinding;
use crate::triangle_kernel::{
    BoundTexture, ImageInternalFormat, Mipmapping, TextureStorage, UploadedTexture,
};
use quake_contracts::math::Vec4;
use quake_formats::palette::{
    expand_indexed_image, IndexedImage, PaletteError, PaletteLayer,
    PaletteTransparency as FormatsTransparency,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

fn range_error(message: &str) -> String {
    format!("RangeError: {message}")
}

fn palette_error(error: &PaletteError) -> String {
    match error {
        PaletteError::Range { message } => range_error(message),
    }
}

fn mip_filter(filter: TextureFilter) -> bool {
    !matches!(filter, TextureFilter::Nearest | TextureFilter::Linear)
}

fn linear_filter(filter: TextureFilter) -> bool {
    matches!(
        filter,
        TextureFilter::Linear
            | TextureFilter::LinearMipmapNearest
            | TextureFilter::LinearMipmapLinear
    )
}

fn content_levels(content: &RenderImage) -> &[ImageLevel] {
    match content {
        RenderImage::Indexed8 { levels, .. } | RenderImage::Rgba8 { levels, .. } => levels,
        RenderImage::Depth32f { .. } => &[],
    }
}

/// Rasterized RGBA level storage (`storage` in `cpu/textures.ts`).
fn storage(level: &ImageLevel) -> Result<TextureStorage, String> {
    if level.width == 0 || level.height == 0 || level.pixels.len() != level.width * level.height * 4
    {
        return Err(range_error("Invalid CPU RGBA image level"));
    }
    Ok(TextureStorage {
        width: level.width as u32,
        height: level.height as u32,
        pixels: level.pixels.clone(),
        internal_format: ImageInternalFormat::Rgba8,
        has_alpha: true,
        component_maximum: 255.0,
    })
}

/// Indexed levels expanded through the palette (TS `expandIndexedImage`).
fn expand_indexed(content: &RenderImage, levels: &[ImageLevel]) -> Result<Vec<ImageLevel>, String> {
    let RenderImage::Indexed8 {
        palette,
        transparency,
        fullbright,
        translation,
        ..
    } = content
    else {
        return Err(range_error("CPU image content is not indexed"));
    };
    let indexed = IndexedImage {
        levels: levels
            .iter()
            .map(|level| quake_formats::palette::ImageLevel {
                width: level.width,
                height: level.height,
            })
            .collect(),
        pixels: levels.iter().map(|level| level.pixels.clone()).collect(),
        palette: palette.colors.clone(),
        transparency: match transparency {
            crate::resources::PaletteTransparency::Opaque => FormatsTransparency::Opaque,
            crate::resources::PaletteTransparency::Index { index } => {
                FormatsTransparency::PaletteIndex {
                    index: *index as u8,
                }
            }
            crate::resources::PaletteTransparency::Q1Fence { index } => {
                FormatsTransparency::PaletteIndex { index: *index }
            }
        },
        fullbright: fullbright.map(|(first, last)| (first as u8, last as u8)),
        translation: translation.clone(),
    };
    levels
        .iter()
        .enumerate()
        .map(|(index, _)| {
            let (width, height, pixels) =
                expand_indexed_image(&indexed, index, PaletteLayer::Combined)
                    .map_err(|error| palette_error(&error))?;
            Ok(ImageLevel {
                width,
                height,
                pixels,
            })
        })
        .collect()
}

#[derive(Debug)]
struct TextureObject {
    content: RenderImage,
    levels: Vec<TextureStorage>,
    mipmap: bool,
    sampling: TextureSampling,
    border_color: Vec4,
    cached_bound: RefCell<Option<BoundTexture>>,
}

/// `CpuImages` in `render/cpu/textures.ts`.
#[derive(Debug)]
pub struct CpuImages {
    owner: Rc<RendererResourceOwner>,
    textures: HashMap<u64, TextureObject>,
    depths: HashMap<u64, Vec<DepthImageLevel>>,
    units: [Option<u64>; 2],
}

impl CpuImages {
    /// `new CpuImages(owner)` in `render/cpu/textures.ts`.
    pub fn new(owner: Rc<RendererResourceOwner>) -> Self {
        CpuImages {
            owner,
            textures: HashMap::new(),
            depths: HashMap::new(),
            units: [None, None],
        }
    }

    fn require_owner(&self, image: &RendererImage) -> Result<(), String> {
        if image.owner.session != self.owner.session
            || image.owner.generation != self.owner.generation
        {
            return Err("CPU image belongs to another renderer owner".to_string());
        }
        Ok(())
    }

    fn require(&self, image: &RendererImage) -> Result<&TextureObject, String> {
        self.require_owner(image)?;
        self.textures
            .get(&image.ordinal)
            .ok_or_else(|| "CPU image has not been uploaded".to_string())
    }

    /// `validate` in `render/cpu/textures.ts`.
    pub fn validate(&self, image: &RendererImage) -> Result<(), String> {
        self.require(image)?;
        Ok(())
    }

    /// Depth-atlas write-back (TS mutates the registered level in place).
    pub fn store_depth_pixels(
        &mut self,
        image: &RendererImage,
        pixels: &[f32],
    ) -> Result<(), String> {
        self.require_owner(image)?;
        self.store_depth_pixels_ordinal(image.ordinal, pixels)
    }

    /// Ordinal depth-atlas write-back. `RenderOperation` images are
    /// ordinal-only (`submissions::RendererImage`); the generation check
    /// there is the op stream's responsibility, and uploads still gate by
    /// the registry owner.
    pub fn store_depth_pixels_ordinal(
        &mut self,
        ordinal: u64,
        pixels: &[f32],
    ) -> Result<(), String> {
        let levels = self
            .depths
            .get_mut(&ordinal)
            .ok_or_else(|| "CPU image is not a registered depth atlas".to_string())?;
        let base = &mut levels[0];
        if base.pixels.len() != pixels.len() {
            return Err(range_error("CPU depth update dimensions disagree"));
        }
        base.pixels.copy_from_slice(pixels);
        Ok(())
    }

    /// Ordinal depth-image lookup for ordinal-only op carriers.
    pub fn depth_image_ordinal(&self, ordinal: u64) -> Result<DepthImageLevel, String> {
        self.depths
            .get(&ordinal)
            .and_then(|levels| levels.first())
            .cloned()
            .ok_or_else(|| "CPU image is not a registered depth atlas".to_string())
    }

    /// `depthImage` in `render/cpu/textures.ts`.
    pub fn depth_image(&self, image: &RendererImage) -> Result<DepthImageLevel, String> {
        self.require_owner(image)?;
        self.depths
            .get(&image.ordinal)
            .and_then(|levels| levels.first())
            .cloned()
            .ok_or_else(|| "CPU image is not a registered depth atlas".to_string())
    }

    /// Base-level dimensions for the staged ordinal bridge used by
    /// `drawShowImage` proportional sizing (the GL backend reads
    /// the same record through `record_for_ordinal`).
    pub fn level_dimensions(&self, ordinal: u32) -> Option<(usize, usize)> {
        let base = self.textures.get(&(ordinal as u64))?.levels.first()?;
        Some((base.width as usize, base.height as usize))
    }

    /// `apply` in `render/cpu/textures.ts`.
    pub fn apply(&mut self, operation: &ImageResourceOperation) -> Result<(), String> {
        match operation {
            ImageResourceOperation::CreateImage {
                image,
                content,
                sampling,
            } => {
                self.require_owner(image)?;
                if self.textures.contains_key(&image.ordinal)
                    || self.depths.contains_key(&image.ordinal)
                {
                    return Err("CPU image is already uploaded".to_string());
                }
                if let RenderImage::Depth32f { levels } = content {
                    let mut stored = Vec::with_capacity(levels.len());
                    for level in levels {
                        if level.pixels.len() != level.width * level.height
                            || level.width < 1
                            || level.height < 1
                        {
                            return Err(range_error("Invalid CPU depth image dimensions"));
                        }
                        stored.push(level.clone());
                    }
                    self.depths.insert(image.ordinal, stored);
                    return Ok(());
                }
                let base = &content_levels(content)[0];
                if base.width != image.width || base.height != image.height {
                    return Err(range_error("CPU image dimensions disagree"));
                }
                let rgba_levels = match content {
                    RenderImage::Rgba8 { levels, .. } => levels.clone(),
                    RenderImage::Indexed8 { .. } => {
                        expand_indexed(content, content_levels(content))?
                    }
                    RenderImage::Depth32f { .. } => unreachable!("depth handled above"),
                };
                let levels: Result<Vec<TextureStorage>, String> =
                    rgba_levels.iter().map(storage).collect();
                let border_color = match content {
                    RenderImage::Rgba8 { border_color, .. } => *border_color,
                    _ => Vec4 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                        w: 0.0,
                    },
                };
                self.textures.insert(
                    image.ordinal,
                    TextureObject {
                        content: content.clone(),
                        levels: levels?,
                        mipmap: mip_filter(sampling.filter),
                        sampling: *sampling,
                        border_color,
                        cached_bound: RefCell::new(None),
                    },
                );
                Ok(())
            }
            ImageResourceOperation::UpdateImage {
                image,
                level,
                content,
            } => {
                if let ImageContentLevel::Depth(incoming) = content {
                    self.require_owner(image)?;
                    let levels = self.depths.get_mut(&image.ordinal);
                    let Some(levels) = levels else {
                        return Err(range_error("CPU depth update dimensions disagree"));
                    };
                    let Some(stored) = levels.get_mut(*level) else {
                        return Err(range_error("CPU depth update dimensions disagree"));
                    };
                    if stored.width != incoming.width
                        || stored.height != incoming.height
                        || stored.pixels.len() != incoming.pixels.len()
                    {
                        return Err(range_error("CPU depth update dimensions disagree"));
                    }
                    stored.pixels.clone_from(&incoming.pixels);
                    return Ok(());
                }
                if let ImageContentLevel::PixelsSubRect {
                    x,
                    y,
                    width,
                    height,
                    pixels,
                } = content
                {
                    let _ = self.require(image)?;
                    let object = self.textures.get_mut(&image.ordinal).unwrap();
                    let Some(target) = object.levels.get_mut(*level) else {
                        return Err(range_error("CPU update level is outside its image"));
                    };
                    let tw = target.width as usize;
                    let th = target.height as usize;
                    if *width == 0
                        || *height == 0
                        || *x + *width > tw
                        || *y + *height > th
                        || pixels.len() != (*width) * (*height) * 4
                    {
                        return Err(range_error(
                            "CPU sub-rect update exceeds the existing image level",
                        ));
                    }
                    let row_bytes = (*width) * 4;
                    for row in 0..*height {
                        let dst_off = ((*y + row) * tw + *x) * 4;
                        let src_off = row * row_bytes;
                        target.pixels[dst_off..dst_off + row_bytes]
                            .copy_from_slice(&pixels[src_off..src_off + row_bytes]);
                    }
                    *object.cached_bound.borrow_mut() = None;
                    return Ok(());
                }
                let ImageContentLevel::Pixels(incoming) = content else {
                    return Err(range_error("Invalid CPU image update content"));
                };
                let updated = {
                    let object = self.require(image)?;
                    if *level >= object.levels.len() {
                        return Err(range_error("CPU update level is outside its image"));
                    }
                    match &object.content {
                        RenderImage::Indexed8 { .. } => {
                            expand_indexed(&object.content, std::slice::from_ref(incoming))?[0]
                                .clone()
                        }
                        _ => incoming.clone(),
                    }
                };
                let object = self.textures.get_mut(&image.ordinal).unwrap();
                let old = &object.levels[*level];
                if old.width as usize != updated.width || old.height as usize != updated.height {
                    return Err(range_error(
                        "CPU update dimensions must match the existing image level",
                    ));
                }
                object.levels[*level] = storage(&updated)?;
                *object.cached_bound.borrow_mut() = None;
                Ok(())
            }
            ImageResourceOperation::ReleaseImage { image } => {
                self.require_owner(image)?;
                if self.depths.remove(&image.ordinal).is_some() {
                    return Ok(());
                }
                self.require(image)?;
                self.textures.remove(&image.ordinal);
                for unit in &mut self.units {
                    if *unit == Some(image.ordinal) {
                        *unit = None;
                    }
                }
                Ok(())
            }
            ImageResourceOperation::TextureMode { filter } => {
                for object in self.textures.values_mut() {
                    if object.mipmap {
                        object.sampling.filter = *filter;
                        *object.cached_bound.borrow_mut() = None;
                    }
                }
                Ok(())
            }
        }
    }

    /// `bind` in `render/cpu/textures.ts`.
    pub fn bind(&mut self, unit: usize, operation: &TextureBinding) -> Result<(), String> {
        match operation {
            TextureBinding::DynamicImage { .. } => {
                Err("Dynamic texture must resolve before binding".to_string())
            }
            TextureBinding::RetainCurrentTexture => Ok(()),
            TextureBinding::BindImage { image } => {
                // Staged bridge: bind carries the ordinal-only carrier;
                // ordinals are identity handles keyed as u64.
                if !self.textures.contains_key(&(image.ordinal as u64)) {
                    return Err("CPU image has not been uploaded".to_string());
                }
                self.units[unit] = Some(image.ordinal as u64);
                Ok(())
            }
        }
    }

    /// `bound` in `render/cpu/textures.ts`.
    pub fn bound(&self, unit: usize) -> BoundTexture {
        let Some(ordinal) = self.units[unit] else {
            return BoundTexture::Incomplete;
        };
        let Some(object) = self.textures.get(&ordinal) else {
            return BoundTexture::Incomplete;
        };
        if let Some(cached) = object.cached_bound.borrow().as_ref() {
            return cached.clone();
        }
        let Some(base) = object.levels.first() else {
            return BoundTexture::Incomplete;
        };
        let linear = linear_filter(object.sampling.filter);
        let mipmapping = if !mip_filter(object.sampling.filter) {
            Mipmapping::None
        } else if matches!(
            object.sampling.filter,
            TextureFilter::NearestMipmapLinear | TextureFilter::LinearMipmapLinear
        ) {
            Mipmapping::Linear
        } else {
            Mipmapping::Nearest
        };
        let mut levels = vec![base.clone()];
        if mipmapping != Mipmapping::None {
            let (mut width, mut height) = (base.width, base.height);
            for child in object.levels.iter().skip(1) {
                if !(width > 1 || height > 1) {
                    break;
                }
                width = (width / 2).max(1);
                height = (height / 2).max(1);
                if child.width != width || child.height != height {
                    return BoundTexture::Incomplete;
                }
                levels.push(child.clone());
            }
        }
        let built = BoundTexture::Uploaded(Arc::new(UploadedTexture {
            internal_format: ImageInternalFormat::Rgba8,
            wrap_repeat: object.sampling.wrap_repeat,
            minify_linear: linear,
            magnify_linear: linear,
            mipmapping,
            magnification_limit: 1.0,
            levels,
            border_color: object.border_color,
        }));
        *object.cached_bound.borrow_mut() = Some(built.clone());
        built
    }

    /// `clear` in `render/cpu/textures.ts`.
    pub fn clear(&mut self) {
        self.textures.clear();
        self.depths.clear();
        self.units = [None, None];
    }
}
