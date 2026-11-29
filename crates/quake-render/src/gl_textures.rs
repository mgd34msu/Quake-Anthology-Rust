// SPDX-License-Identifier: GPL-2.0-or-later
//! GL texture registry (Q3 tr_image.c lifetime and filtering; palette
//! expansion is shared). Port of `src/render/gl/textures.ts`.
//!
//! The registry/validation/lift logic is CPU-side; the GL symbol calls
//! are behind `GlTextureDevice`, which the platform phase implements
//! over `loadGl`. `withPixelStore` state save/restore lives inside the
//! device's upload methods.

use crate::resources::{
    DepthImageLevel, ImageContentLevel, ImageLevel, ImageResourceOperation, RenderImage,
    RendererImage, RendererResourceOwner, TextureFilter,
};
use crate::submissions::TextureBinding;
use quake_contracts::math::Vec4;
use quake_formats::palette::{
    expand_indexed_image, IndexedImage, PaletteError, PaletteLayer,
    PaletteTransparency as FormatsTransparency,
};
use std::collections::HashMap;
use std::rc::Rc;

fn range_error(message: &str) -> String {
    format!("RangeError: {message}")
}

/// `filters` in `render/gl/textures.ts` (min, mag) per filter.
pub fn filter_values(filter: TextureFilter) -> (u32, u32) {
    match filter {
        TextureFilter::Nearest => (0x2600, 0x2600),
        TextureFilter::Linear => (0x2601, 0x2601),
        TextureFilter::NearestMipmapNearest => (0x2700, 0x2600),
        TextureFilter::LinearMipmapNearest => (0x2701, 0x2601),
        TextureFilter::NearestMipmapLinear => (0x2702, 0x2600),
        TextureFilter::LinearMipmapLinear => (0x2703, 0x2601),
    }
}

/// GL symbol calls the registry needs (implemented by the platform
/// layer over `platform/gl.ts`).
pub trait GlTextureDevice {
    /// `glGenTextures` + nonzero allocation check (the Uint32Array
    /// handle; the registry keeps it).
    fn gen_texture(&mut self) -> u32;
    fn delete_texture(&mut self, name: u32);
    fn bind_texture(&mut self, name: u32);
    /// `glTexImage2D` for one level (device wraps `withPixelStore`).
    fn upload_level(
        &mut self,
        name: u32,
        level: usize,
        internal: u32,
        width: usize,
        height: usize,
        format: u32,
        data_type: u32,
        pixels_u8: Option<&[u8]>,
        pixels_f32: Option<&[f32]>,
    ) -> Result<(), String>;
    /// `glTexSubImage2D` for one level (device wraps `withPixelStore`).
    fn update_level(
        &mut self,
        name: u32,
        level: usize,
        width: usize,
        height: usize,
        format: u32,
        data_type: u32,
        pixels_u8: Option<&[u8]>,
        pixels_f32: Option<&[f32]>,
    ) -> Result<(), String>;
    /// `glTexSubImage2D` for a sub-rectangle `(x, y, width, height)` of one RGBA8 level.
    #[allow(clippy::too_many_arguments)]
    fn update_sub_rect(
        &mut self,
        name: u32,
        level: usize,
        _x: usize,
        _y: usize,
        width: usize,
        height: usize,
        format: u32,
        data_type: u32,
        pixels_u8: &[u8],
    ) -> Result<(), String> {
        self.update_level(
            name,
            level,
            width,
            height,
            format,
            data_type,
            Some(pixels_u8),
            None,
        )
    }
    /// `glTexParameteri(TEXTURE_MIN/MAG_FILTER)` for the bound texture.
    fn set_filter(&mut self, filter: TextureFilter);
    /// `glTexParameteri(TEXTURE_BASE_LEVEL)` (serialized levels).
    fn set_base_level(&mut self, name: u32, levels: usize);
    /// Wrap parameter application.
    fn set_wrap(&mut self, repeat: bool, depth: bool);
    /// Border color (`glTexParameterfv(TEXTURE_BORDER_COLOR)`).
    fn set_border_color(&mut self, name: u32, color: Vec4);
}

fn palette_error(error: &PaletteError) -> String {
    match error {
        PaletteError::Range { message } => range_error(message),
    }
}

/// `withoutPixels` in `render/gl/textures.ts` (stored content keeps
/// kind, palette and translation but no level pixels).
fn without_pixels(content: &RenderImage) -> RenderImage {
    fn hollow_u8(level: &ImageLevel) -> ImageLevel {
        ImageLevel {
            width: level.width,
            height: level.height,
            pixels: Vec::new(),
        }
    }
    fn hollow_f32(level: &DepthImageLevel) -> DepthImageLevel {
        DepthImageLevel {
            width: level.width,
            height: level.height,
            pixels: Vec::new(),
        }
    }
    match content {
        RenderImage::Rgba8 {
            levels,
            border_color,
        } => RenderImage::Rgba8 {
            levels: levels.iter().map(hollow_u8).collect(),
            border_color: *border_color,
        },
        RenderImage::Indexed8 {
            levels,
            palette,
            transparency,
            fullbright,
            translation,
        } => RenderImage::Indexed8 {
            levels: levels.iter().map(hollow_u8).collect(),
            palette: palette.clone(),
            transparency: *transparency,
            fullbright: *fullbright,
            translation: translation.clone(),
        },
        RenderImage::Depth32f { levels } => RenderImage::Depth32f {
            levels: levels.iter().map(hollow_f32).collect(),
        },
    }
}

fn expand_indexed_level(
    content: &RenderImage,
    levels: &[ImageLevel],
) -> Result<Vec<ImageLevel>, String> {
    let RenderImage::Indexed8 {
        palette,
        transparency,
        fullbright,
        translation,
        ..
    } = content
    else {
        return Err(range_error("OpenGL image content is not indexed"));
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

/// Registered texture record (`Texture` in `render/gl/textures.ts`).
#[derive(Debug, Clone, PartialEq)]
pub struct GlTextureRecord {
    pub name: u32,
    pub mipmap: bool,
    pub width: usize,
    pub height: usize,
    pub content: RenderImage,
    pub levels: Vec<(usize, usize)>,
    pub filter: TextureFilter,
}

/// `GlTextures` in `render/gl/textures.ts`.
pub struct GlTextures {
    images: HashMap<u64, GlTextureRecord>,
    owner: Rc<RendererResourceOwner>,
    maximum: usize,
}

impl GlTextures {
    /// `new GlTextures(gl, owner, maximum)`.
    pub fn new(owner: Rc<RendererResourceOwner>, maximum: usize) -> Self {
        GlTextures {
            images: HashMap::new(),
            owner,
            maximum,
        }
    }

    fn own(&self, image: &RendererImage) -> Result<(), String> {
        if image.owner.session != self.owner.session
            || image.owner.generation != self.owner.generation
        {
            return Err("OpenGL image belongs to another renderer owner".to_string());
        }
        if image.ordinal > (1u64 << 53) - 1 {
            return Err(range_error(
                "OpenGL image ordinal must be a nonnegative safe integer",
            ));
        }
        Ok(())
    }

    /// `registered` in `render/gl/textures.ts`.
    pub fn registered(&self, image: &RendererImage) -> Result<&GlTextureRecord, String> {
        self.own(image)?;
        let texture = self
            .images
            .get(&image.ordinal)
            .ok_or_else(|| "OpenGL image is not registered".to_string())?;
        if image.width != texture.width || image.height != texture.height {
            return Err(range_error(
                "OpenGL image handle dimensions differ from its allocation",
            ));
        }
        Ok(texture)
    }

    /// Registered record by ordinal (`registered` in
    /// `render/gl/textures.ts` without the descriptor dimension check,
    /// for staged submission images that carry no dimensions).
    pub fn record_for_ordinal(&self, ordinal: u64) -> Result<&GlTextureRecord, String> {
        self.images
            .get(&ordinal)
            .ok_or_else(|| "OpenGL image is not registered".to_string())
    }

    /// Texture name by ordinal (`registered(...).name` in
    /// `render/gl/textures.ts` for staged submission images).
    pub fn name_for_ordinal(&self, ordinal: u64) -> Result<u32, String> {
        Ok(self.record_for_ordinal(ordinal)?.name)
    }

    /// `bind` in `render/gl/textures.ts`.
    pub fn bind(
        &mut self,
        device: &mut dyn GlTextureDevice,
        binding: &TextureBinding,
    ) -> Result<(), String> {
        match binding {
            crate::submissions::TextureBinding::DynamicImage { .. } => {
                Err("Dynamic texture must resolve before binding".to_string())
            }
            crate::submissions::TextureBinding::RetainCurrentTexture => Ok(()),
            crate::submissions::TextureBinding::BindImage { image } => {
                let name = self
                    .images
                    .get(&(image.ordinal as u64))
                    .map(|record| record.name)
                    .ok_or_else(|| "OpenGL image is not registered".to_string())?;
                device.bind_texture(name);
                Ok(())
            }
        }
    }

    fn dimensions(
        &self,
        width: usize,
        height: usize,
        pixels_len: usize,
        channels: usize,
    ) -> Result<(), String> {
        if width == 0
            || height == 0
            || width > self.maximum
            || height > self.maximum
            || pixels_len != width * height * channels
        {
            return Err(range_error(
                "OpenGL image dimensions do not match its pixel allocation",
            ));
        }
        Ok(())
    }

    fn depth_dimensions(&self, level: &DepthImageLevel) -> Result<(), String> {
        self.dimensions(level.width, level.height, level.pixels.len(), 1)?;
        if !level
            .pixels
            .iter()
            .all(|value| value.is_finite() && *value >= 0.0 && *value <= 1.0)
        {
            return Err(range_error(
                "OpenGL depth samples must be finite values in 0..1",
            ));
        }
        Ok(())
    }

    /// `apply` in `render/gl/textures.ts`.
    pub fn apply(
        &mut self,
        device: &mut dyn GlTextureDevice,
        operation: &ImageResourceOperation,
    ) -> Result<(), String> {
        match operation {
            ImageResourceOperation::TextureMode { filter } => {
                for texture in self.images.values_mut() {
                    if !texture.mipmap {
                        continue;
                    }
                    device.bind_texture(texture.name);
                    device.set_filter(*filter);
                    texture.filter = *filter;
                }
                Ok(())
            }
            ImageResourceOperation::ReleaseImage { image } => {
                let name = self.registered(image)?.name;
                device.delete_texture(name);
                self.images.remove(&image.ordinal);
                Ok(())
            }
            ImageResourceOperation::CreateImage {
                image,
                content,
                sampling,
            } => {
                self.own(image)?;
                if self.images.contains_key(&image.ordinal) {
                    return Err("OpenGL image is already registered".to_string());
                }
                let base = match content {
                    RenderImage::Rgba8 { levels, .. } | RenderImage::Indexed8 { levels, .. } => {
                        levels[0].clone()
                    }
                    RenderImage::Depth32f { levels } => ImageLevel {
                        width: levels[0].width,
                        height: levels[0].height,
                        pixels: Vec::new(),
                    },
                };
                if image.width != base.width || image.height != base.height {
                    return Err(range_error(
                        "OpenGL image descriptor dimensions differ from its base mip level",
                    ));
                }
                let (first_width, first_height) = (base.width, base.height);
                let channels = match content {
                    RenderImage::Rgba8 { .. } => 4,
                    _ => 1,
                };
                match content {
                    RenderImage::Rgba8 { levels, .. } | RenderImage::Indexed8 { levels, .. } => {
                        for (index, level) in levels.iter().enumerate() {
                            self.dimensions(
                                level.width,
                                level.height,
                                level.pixels.len(),
                                channels,
                            )?;
                            if level.width != (first_width / (1usize << index)).max(1)
                                || level.height != (first_height / (1usize << index)).max(1)
                                || index > (first_width.max(first_height).ilog2()) as usize
                            {
                                return Err(range_error(
                                    "OpenGL mip levels must halve their preceding dimensions",
                                ));
                            }
                        }
                    }
                    RenderImage::Depth32f { levels } => {
                        for (index, level) in levels.iter().enumerate() {
                            self.depth_dimensions(level)?;
                            if level.width != (first_width / (1usize << index)).max(1)
                                || level.height != (first_height / (1usize << index)).max(1)
                                || index > (first_width.max(first_height).ilog2()) as usize
                            {
                                return Err(range_error(
                                    "OpenGL mip levels must halve their preceding dimensions",
                                ));
                            }
                        }
                    }
                }
                let rgba_levels = match content {
                    RenderImage::Indexed8 { levels, .. } => expand_indexed_level(content, levels)?,
                    RenderImage::Rgba8 { levels, .. } => levels.clone(),
                    RenderImage::Depth32f { .. } => Vec::new(),
                };
                let name = device.gen_texture();
                if name == 0 {
                    return Err("OpenGL could not allocate a texture".to_string());
                }
                device.bind_texture(name);
                match content {
                    RenderImage::Depth32f { levels } => {
                        for (index, level) in levels.iter().enumerate() {
                            device.upload_level(
                                name,
                                index,
                                0x8cac,
                                level.width,
                                level.height,
                                0x1902,
                                0x1406,
                                None,
                                Some(&level.pixels),
                            )?;
                        }
                    }
                    _ => {
                        for (index, level) in rgba_levels.iter().enumerate() {
                            device.upload_level(
                                name,
                                index,
                                0x8058,
                                level.width,
                                level.height,
                                0x1908,
                                0x1401,
                                Some(&level.pixels),
                                None,
                            )?;
                        }
                    }
                }
                let level_count = match content {
                    RenderImage::Depth32f { levels } => levels.len(),
                    _ => rgba_levels.len(),
                };
                device.set_base_level(name, level_count);
                device.set_filter(sampling.filter);
                let wrap = sampling.wrap_repeat && !matches!(content, RenderImage::Depth32f { .. });
                device.set_wrap(wrap, matches!(content, RenderImage::Depth32f { .. }));
                if let RenderImage::Rgba8 { border_color, .. } = content {
                    device.set_border_color(name, *border_color);
                }
                let record_levels = rgba_levels
                    .iter()
                    .map(|level| (level.width, level.height))
                    .collect::<Vec<_>>();
                let record_levels = match content {
                    RenderImage::Depth32f { levels } => levels
                        .iter()
                        .map(|level| (level.width, level.height))
                        .collect(),
                    _ => record_levels,
                };
                let mipmap = !matches!(
                    sampling.filter,
                    TextureFilter::Nearest | TextureFilter::Linear
                );
                let filter = sampling.filter;
                self.images.insert(
                    image.ordinal,
                    GlTextureRecord {
                        name,
                        mipmap,
                        width: first_width,
                        height: first_height,
                        content: without_pixels(content),
                        levels: record_levels,
                        filter,
                    },
                );
                Ok(())
            }
            ImageResourceOperation::UpdateImage {
                image,
                level,
                content,
            } => {
                let record = self.registered(image)?.clone();
                let Some(descriptor) = record.levels.get(*level) else {
                    return Err(range_error(
                        "OpenGL update dimensions differ from the registered mip level",
                    ));
                };
                if let ImageContentLevel::PixelsSubRect {
                    x,
                    y,
                    width,
                    height,
                    pixels,
                } = content
                {
                    if !matches!(record.content, RenderImage::Rgba8 { .. })
                        || *width == 0
                        || *height == 0
                        || *x + *width > descriptor.0
                        || *y + *height > descriptor.1
                        || pixels.len() != (*width) * (*height) * 4
                    {
                        return Err(range_error(
                            "OpenGL sub-rect update exceeds the registered mip level",
                        ));
                    }
                    device.bind_texture(record.name);
                    device.update_sub_rect(
                        record.name,
                        *level,
                        *x,
                        *y,
                        *width,
                        *height,
                        0x1908,
                        0x1401,
                        pixels,
                    )?;
                    return Ok(());
                }
                let (width, height) = match content {
                    ImageContentLevel::Pixels(level) => (level.width, level.height),
                    ImageContentLevel::Depth(level) => (level.width, level.height),
                    ImageContentLevel::PixelsSubRect { .. } => unreachable!(),
                };
                if width != descriptor.0 || height != descriptor.1 {
                    return Err(range_error(
                        "OpenGL update dimensions differ from the registered mip level",
                    ));
                }
                let is_depth = matches!(record.content, RenderImage::Depth32f { .. });
                let channels = if is_depth {
                    1
                } else if matches!(record.content, RenderImage::Rgba8 { .. }) {
                    4
                } else {
                    1
                };
                self.dimensions(
                    width,
                    height,
                    match content {
                        ImageContentLevel::Pixels(level) => level.pixels.len(),
                        ImageContentLevel::Depth(level) => level.pixels.len(),
                        ImageContentLevel::PixelsSubRect { .. } => unreachable!(),
                    },
                    channels,
                )?;
                if is_depth {
                    let ImageContentLevel::Depth(data) = content else {
                        return Err(range_error("OpenGL depth updates require float32 samples"));
                    };
                    device.bind_texture(record.name);
                    device.update_level(
                        record.name,
                        *level,
                        data.width,
                        data.height,
                        0x1902,
                        0x1406,
                        None,
                        Some(&data.pixels),
                    )?;
                } else {
                    let ImageContentLevel::Pixels(data) = content else {
                        return Err(range_error("OpenGL color updates require byte samples"));
                    };
                    let uploaded = match &record.content {
                        RenderImage::Indexed8 { .. } => {
                            expand_indexed_level(&record.content, std::slice::from_ref(data))?[0]
                                .clone()
                        }
                        _ => data.clone(),
                    };
                    device.bind_texture(record.name);
                    device.update_level(
                        record.name,
                        *level,
                        uploaded.width,
                        uploaded.height,
                        0x1908,
                        0x1401,
                        Some(&uploaded.pixels),
                        None,
                    )?;
                }
                Ok(())
            }
        }
    }

    /// `close` in `render/gl/textures.ts`.
    pub fn close(&mut self, device: &mut dyn GlTextureDevice) {
        for texture in self.images.values() {
            device.delete_texture(texture.name);
        }
        self.images.clear();
    }
}
