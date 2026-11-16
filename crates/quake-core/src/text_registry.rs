// SPDX-License-Identifier: GPL-2.0-or-later
//! Mounted text fonts, the Q3 font registry, and the UI text renderer.
//! Ports of `src/text/mounted.ts` (`createMountedTextFonts` services and
//! `MountedFontReader`), `src/text/q3-font-registry.ts`
//! (`RendererFontRegistry`), and `src/text/ui.ts` (`UiTextRenderer`) onto
//! the existing `text_layout` kernel.
//!
//! Host seams: content mounts, scene image registration, and FreeType are
//! renderer/platform FFI (the TS `MountedContent`, `SceneImageRegistry`,
//! and `FreeTypeFontLibrary`), so [`FontFileReader`], [`FontImageHost`],
//! [`FontGenerationHost`], and [`FreeTypeHost`] are traits. The
//! `fontInfo_t` record (20548 bytes: 256 glyphs at stride 80, scale at
//! 20480, name at 20484) is parsed locally: `quake-core` has no
//! `quake-formats` dependency, so `q3_font_dat::read_font_data` cannot be
//! reused here; the offsets mirror `q3-font.ts` / `q3_font_dat.rs`
//! field-for-field.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use quake_contracts::identity::SeatId;

use crate::text_layout::{self, Align, LayoutOptions, TextLayout};

/// `fontInfo_t` size.
pub const FONT_DATA_BYTES: usize = 20548;
/// Glyph records.
pub const GLYPH_COUNT: usize = 256;
/// Bytes per glyph record.
pub const GLYPH_STRIDE: usize = 80;
/// Offset of the glyph scale.
pub const SCALE_OFFSET: usize = 20480;
/// Offset of the fixed font name.
pub const NAME_OFFSET: usize = 20484;
/// Maximum cached fonts (`RE_RegisterFont` limit).
pub const MAX_FONTS: usize = 6;
/// Generated atlas size (256x256).
pub const GENERATED_ATLAS_BYTES: usize = 256 * 256 * 4;

/// One retained font file (`RetainedFontFile`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetainedFontFile {
    /// The file bytes.
    pub bytes: Vec<u8>,
    /// The length (mirrors `bytes.len()`).
    pub length: usize,
}

/// File reads for fonts (`FontFileReader`).
pub trait FontFileReader {
    /// The file length, or `-1` when missing.
    fn read_file_length(&self, path: &str) -> i64;
    /// The retained bytes, when present.
    fn read_file_retained(&self, path: &str) -> Option<RetainedFontFile>;
    /// Releases one retained file.
    fn free_file(&self, file: &RetainedFontFile);
}

/// Scene-image host for mounted fonts (`FontImageServices`).
pub trait FontImageHost {
    /// Opens one resource by path.
    fn open(&self, path: &str) -> Option<Vec<u8>>;
    /// Registers one generated image.
    fn register_image(&self, name: &str, rgba: &[u8]) -> String;
    /// Releases one image.
    fn release_image(&self, image: &str);
}

/// Adapts a [`FontImageHost`] to [`FontFileReader`] (`MountedFontReader`
/// backed by mounted content).
pub struct MountedFontReader<H: FontImageHost> {
    host: Arc<H>,
    cache: std::sync::Mutex<HashMap<String, Option<Vec<u8>>>>,
    retained: std::sync::Mutex<HashSet<String>>,
}

impl<H: FontImageHost> MountedFontReader<H> {
    /// New reader over mounted content.
    pub fn new(host: Arc<H>) -> Self {
        Self {
            host,
            cache: std::sync::Mutex::new(HashMap::new()),
            retained: std::sync::Mutex::new(HashSet::new()),
        }
    }

    /// Opens one path (cached).
    fn open(&self, path: &str) -> Option<Vec<u8>> {
        if let Some(cached) = self.cache.lock().unwrap().get(path).cloned() {
            return cached;
        }
        let bytes = self.host.open(path);
        self.cache
            .lock()
            .unwrap()
            .insert(path.to_string(), bytes.clone());
        bytes
    }

    /// Releases every retained file and the cache (`close`).
    pub fn close(&self) {
        self.retained.lock().unwrap().clear();
        self.cache.lock().unwrap().clear();
    }
}

impl<H: FontImageHost> FontFileReader for MountedFontReader<H> {
    fn read_file_length(&self, path: &str) -> i64 {
        match self.open(path) {
            Some(bytes) => bytes.len() as i64,
            None => -1,
        }
    }

    fn read_file_retained(&self, path: &str) -> Option<RetainedFontFile> {
        let bytes = self.open(path)?;
        let length = bytes.len();
        self.retained.lock().unwrap().insert(path.to_string());
        Some(RetainedFontFile { bytes, length })
    }

    fn free_file(&self, file: &RetainedFontFile) {
        let _ = file;
    }
}

/// One glyph's metrics (`GlyphMetrics` in `q3-font.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct FontGlyphMetrics {
    /// Bitmap height.
    pub height: i32,
    /// Cap top.
    pub top: i32,
    /// Cap bottom.
    pub bottom: i32,
    /// Pitch.
    pub pitch: i32,
    /// Horizontal skip.
    pub x_skip: i32,
    /// Image width.
    pub image_width: i32,
    /// Image height.
    pub image_height: i32,
    /// `s` coordinate.
    pub s: f32,
    /// `t` coordinate.
    pub t: f32,
    /// `s2` coordinate.
    pub s2: f32,
    /// `t2` coordinate.
    pub t2: f32,
    /// Shader name.
    pub shader_name: String,
}

/// Font data (`FontData` in `q3-font.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct FontData {
    /// The fixed font name.
    pub name: String,
    /// The glyph scale.
    pub glyph_scale: f32,
    /// The glyph records (256).
    pub glyphs: Vec<FontGlyphMetrics>,
}

/// `readFontData`: exact-size parse with no semantic validation.
pub fn read_font_data(bytes: &[u8], source: &str) -> Result<FontData, String> {
    if bytes.len() != FONT_DATA_BYTES {
        return Err(format!(
            "{source}: fontInfo_t must contain exactly 20548 bytes"
        ));
    }
    let read_i32 = |at: usize| -> i32 {
        i32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
    };
    let read_f32 = |at: usize| -> f32 {
        f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
    };
    let fixed = |at: usize, len: usize| -> String {
        let mut text = String::new();
        for byte in &bytes[at..at + len] {
            if *byte == 0 {
                break;
            }
            text.push(*byte as char);
        }
        text
    };
    let mut glyphs = Vec::with_capacity(GLYPH_COUNT);
    for index in 0..GLYPH_COUNT {
        let base = index * GLYPH_STRIDE;
        glyphs.push(FontGlyphMetrics {
            height: read_i32(base),
            top: read_i32(base + 4),
            bottom: read_i32(base + 8),
            pitch: read_i32(base + 12),
            x_skip: read_i32(base + 16),
            image_width: read_i32(base + 20),
            image_height: read_i32(base + 24),
            s: read_f32(base + 28),
            t: read_f32(base + 32),
            s2: read_f32(base + 36),
            t2: read_f32(base + 40),
            shader_name: fixed(base + 48, 32),
        });
    }
    Ok(FontData {
        name: fixed(NAME_OFFSET, 64),
        glyph_scale: read_f32(SCALE_OFFSET),
        glyphs,
    })
}

/// Writes one glyph record (`writeGlyph`).
pub fn write_glyph_record(
    bytes: &mut [u8],
    code: usize,
    height: i32,
    top: i32,
    bottom: i32,
    pitch: i32,
    x_skip: i32,
    x: f32,
    y: f32,
    height_uv: f32,
) {
    let offset = code * GLYPH_STRIDE;
    for byte in &mut bytes[offset..offset + GLYPH_STRIDE] {
        *byte = 0;
    }
    let fields = [height, top, bottom, pitch, x_skip, pitch, height];
    for (index, value) in fields.iter().enumerate() {
        bytes[offset + index * 4..offset + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
    let uv = [x, y, x + (pitch as f32) / 256.0, y + height_uv];
    for (index, value) in uv.iter().enumerate() {
        bytes[offset + 28 + index * 4..offset + 28 + index * 4 + 4]
            .copy_from_slice(&value.to_le_bytes());
    }
}

/// Writes one fixed name field (`writeName`).
pub fn write_name_field(bytes: &mut [u8], offset: usize, length: usize, name: &str) {
    for byte in &mut bytes[offset..offset + length] {
        *byte = 0;
    }
    let bytes_name = name.as_bytes();
    let take = bytes_name.len().min(length.saturating_sub(1));
    bytes[offset..offset + take].copy_from_slice(&bytes_name[..take]);
}

/// Wraps one RGBA atlas in a TGA header (`tga`).
pub fn tga_wrap(rgba: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0u8; rgba.len() + 18];
    bytes[2] = 2;
    bytes[13] = 1;
    bytes[15] = 1;
    bytes[16] = 32;
    bytes[17] = 0x28;
    bytes[18..].copy_from_slice(rgba);
    bytes
}

/// One registered font (`RegisteredFont` in `q3-font.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredFont {
    /// The font name.
    pub name: String,
    /// The glyph scale.
    pub glyph_scale: f32,
    /// The glyph records with image ids.
    pub glyphs: Vec<RegisteredGlyph>,
}

/// One registered glyph.
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredGlyph {
    /// The metrics.
    pub metrics: FontGlyphMetrics,
    /// The image id, if the glyph has one.
    pub image: Option<String>,
}

/// Font generation services (`FontGenerationServices`).
///
/// `register_image` returns the image name and its material order (the
/// TS `MaterialPicture.material.order` written into the glyph record).
pub trait FontGenerationHost: Send + Sync {
    /// Registers one generated atlas.
    fn register_image(&self, name: &str, rgba: &[u8]) -> (String, i32);
    /// Whether `savefontdata` is on.
    fn save_font_data(&self) -> bool;
    /// Writes one file.
    fn write_file(&self, name: &str, bytes: &[u8]);
}

/// FreeType host (`FreeTypeFontLibrary`).
pub trait FreeTypeHost {
    /// Opens the library: `Ok(true)` when ready.
    fn open(&self, print: &mut dyn FnMut(&str)) -> Result<bool, String>;
    /// Creates one face.
    fn create_face(&self, bytes: &[u8], size: i32) -> Option<usize>;
    /// Renders one codepoint.
    fn render_glyph(&self, face: usize, code: i32) -> Option<GlyphBitmap>;
    /// Releases one face.
    fn release_face(&self, face: usize);
}

/// One rendered glyph bitmap (`FontGlyphBitmap` in `freetype.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlyphBitmap {
    /// The pixel rows.
    pub pixels: Vec<u8>,
    /// The row pitch.
    pub pitch: usize,
    /// The bitmap height.
    pub height: usize,
    /// The bitmap top bearing (`top`).
    pub top: i32,
    /// The bitmap bottom bearing (`bottom`).
    pub bottom: i32,
    /// The horizontal skip (`xSkip`).
    pub x_skip: i32,
}

/// The checkpoint image (`captureCheckpoint`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontCheckpoint {
    /// Whether FreeType was ready.
    pub free_type_ready: bool,
    /// Generated atlases (name -> rgba).
    pub generated: Vec<(String, Vec<u8>)>,
    /// Font records (record bytes + per-glyph image names).
    pub records: Vec<(Vec<u8>, Vec<Option<String>>)>,
}

/// The registry (`RendererFontRegistry`).
pub struct RendererFontRegistry {
    reader: Box<dyn FontFileReader>,
    register_picture: Box<dyn Fn(&str) -> (String, i32)>,
    sync_render_thread: Box<dyn Fn()>,
    generation: Option<Box<dyn FontGenerationHost>>,
    free_type: Option<Box<dyn FreeTypeHost>>,
    fonts: Vec<(RegisteredFont, Vec<u8>)>,
    generated: HashMap<String, Vec<u8>>,
    retained: Vec<RetainedFontFile>,
    closed: bool,
}

impl RendererFontRegistry {
    /// New registry.
    pub fn new(
        reader: Box<dyn FontFileReader>,
        register_picture: impl Fn(&str) -> (String, i32) + 'static,
        sync_render_thread: impl Fn() + 'static,
        generation: Option<Box<dyn FontGenerationHost>>,
    ) -> Self {
        Self {
            reader,
            register_picture: Box::new(register_picture),
            sync_render_thread: Box::new(sync_render_thread),
            generation,
            free_type: None,
            fonts: Vec::new(),
            generated: HashMap::new(),
            retained: Vec::new(),
            closed: false,
        }
    }

    /// Attaches the FreeType host.
    pub fn set_free_type(&mut self, free_type: Box<dyn FreeTypeHost>) {
        self.free_type = Some(free_type);
    }

    fn require_open(&self) -> Result<(), String> {
        if self.closed {
            Err("Renderer font registry is closed".to_string())
        } else {
            Ok(())
        }
    }

    /// Snapshots the registry (`captureCheckpoint`; errors with pending work).
    pub fn capture_checkpoint(&self) -> Result<FontCheckpoint, String> {
        self.require_open()?;
        Ok(FontCheckpoint {
            free_type_ready: self.free_type.is_some(),
            generated: self
                .generated
                .iter()
                .map(|(name, rgba)| (name.clone(), rgba.clone()))
                .collect(),
            records: self
                .fonts
                .iter()
                .map(|(font, record)| {
                    let pictures = font
                        .glyphs
                        .iter()
                        .map(|glyph| glyph.image.clone())
                        .collect();
                    (record.clone(), pictures)
                })
                .collect(),
        })
    }

    /// Restores a checkpoint (`restoreCheckpoint`).
    ///
    /// Requires an empty registry; generated atlases re-register through the
    /// generation host and font records re-resolve their pictures.
    pub fn restore_checkpoint(&mut self, checkpoint: &FontCheckpoint) -> Result<(), String> {
        self.require_open()?;
        if !self.fonts.is_empty() || self.free_type.is_some() {
            return Err("Font restore requires an empty owner".to_string());
        }
        if checkpoint.records.len() > MAX_FONTS {
            return Err("too many cached fonts".to_string());
        }
        let mut generated: HashMap<String, String> = HashMap::new();
        for (name, rgba) in &checkpoint.generated {
            if rgba.len() != GENERATED_ATLAS_BYTES || generated.contains_key(name) {
                return Err("invalid generated font atlas".to_string());
            }
            if self.generation.is_none() {
                return Err("Generated font restore requires its atlas owner".to_string());
            }
            let (image, _) = self.generation.as_ref().unwrap().register_image(name, rgba);
            generated.insert(name.clone(), image);
        }
        for (record, pictures) in &checkpoint.records {
            if record.len() != FONT_DATA_BYTES || pictures.len() != GLYPH_COUNT {
                return Err("invalid font record".to_string());
            }
            let data = read_font_data(record, "client-fonts")?;
            let mut glyphs = Vec::with_capacity(GLYPH_COUNT);
            for (index, glyph) in data.glyphs.iter().enumerate() {
                let image = match pictures[index].as_deref() {
                    None => None,
                    Some(name) => Some(
                        generated
                            .get(name)
                            .cloned()
                            .unwrap_or_else(|| (self.register_picture)(name).0),
                    ),
                };
                glyphs.push(RegisteredGlyph {
                    metrics: glyph.clone(),
                    image,
                });
            }
            let font = RegisteredFont {
                name: data.name,
                glyph_scale: data.glyph_scale,
                glyphs,
            };
            self.fonts.push((font, record.clone()));
        }
        Ok(())
    }

    /// Registers one font (`registerFont`).
    ///
    /// `path` is the FreeType source (generation only); `point_size` selects
    /// the `fonts/fontImage_<size>.dat` cache name.
    pub fn register_font(
        &mut self,
        path: Option<&str>,
        point_size: f64,
        print: &mut dyn FnMut(&str),
    ) -> Result<Option<RegisteredFont>, String> {
        if !point_size.is_finite() {
            return Err("Invalid font point size".to_string());
        }
        let integer = point_size.trunc() as i64;
        let size = if integer <= 0 { 12 } else { integer as usize };
        let name = format!("fonts/fontImage_{size}.dat");
        self.load_font(&name, path, size, print)
    }

    fn load_font(
        &mut self,
        name: &str,
        path: Option<&str>,
        size: usize,
        print: &mut dyn FnMut(&str),
    ) -> Result<Option<RegisteredFont>, String> {
        self.require_open()?;
        (self.sync_render_thread)();
        if self.fonts.len() >= MAX_FONTS {
            print("RE_RegisterFont: Too many fonts registered already.\n");
            return Ok(None);
        }
        if let Some((font, _)) = self
            .fonts
            .iter()
            .find(|(font, _)| font.name.eq_ignore_ascii_case(name))
        {
            return Ok(Some(font.clone()));
        }
        let file = if self.reader.read_file_length(name) == FONT_DATA_BYTES as i64 {
            self.reader.read_file_retained(name)
        } else {
            None
        };
        if file.is_none() || file.as_ref().map(|f| f.length).unwrap_or(0) != FONT_DATA_BYTES {
            if let Some(file) = file {
                self.reader.free_file(&file);
            }
            return self.generate_font(path, size, print);
        }
        let file = file.unwrap();
        self.retained.push(file.clone());
        // Materials resolve before the record is parsed (Q3 retains the DAT
        // allocation through registration); the order lands at +44 like the
        // TS `setInt32(index * 80 + 44, picture.material.order)`.
        let mut record = file.bytes.clone();
        // The cache name overwrites the fixed name field (`record.fill(0,
        // 20484)` plus the `name` write in `loadFont`).
        write_name_field(&mut record, NAME_OFFSET, 64, name);
        // The first 255 glyphs always resolve (glyph 255 stays imageless),
        // exactly like the TS `for (index < 255)` loop.
        let mut images: Vec<Option<String>> = Vec::with_capacity(GLYPH_COUNT);
        for index in 0..GLYPH_COUNT {
            if index == 255 {
                images.push(None);
                continue;
            }
            let start = index * GLYPH_STRIDE + 48;
            let mut shader = String::new();
            let mut terminated = false;
            for byte in &file.bytes[start..start + 32] {
                if *byte == 0 {
                    terminated = true;
                    break;
                }
                shader.push(*byte as char);
            }
            if !terminated {
                return Err("Font shader name has no terminator inside fontInfo_t".to_string());
            }
            let (image, order) = (self.register_picture)(&shader);
            record[index * GLYPH_STRIDE + 44..index * GLYPH_STRIDE + 48]
                .copy_from_slice(&order.to_le_bytes());
            images.push(Some(image));
        }
        let data = read_font_data(&record, name)?;
        let mut glyphs = Vec::with_capacity(GLYPH_COUNT);
        for (index, glyph) in data.glyphs.iter().enumerate() {
            glyphs.push(RegisteredGlyph {
                metrics: glyph.clone(),
                image: images[index].clone(),
            });
        }
        let font = RegisteredFont {
            name: data.name,
            glyph_scale: data.glyph_scale,
            glyphs,
        };
        self.fonts.push((font.clone(), record));
        Ok(Some(font))
    }

    fn generate_font(
        &mut self,
        path: Option<&str>,
        size: usize,
        print: &mut dyn FnMut(&str),
    ) -> Result<Option<RegisteredFont>, String> {
        if self.generation.is_none() {
            print("RE_RegisterFont: FreeType code not available\n");
            return Ok(None);
        }
        if self.free_type.is_none() {
            print("RE_RegisterFont: FreeType code not available\n");
            return Ok(None);
        }
        let ready = {
            let free_type = self.free_type.as_ref().unwrap();
            free_type.open(print)?
        };
        if !ready {
            print("RE_RegisterFont: FreeType not initialized.\n");
            return Ok(None);
        }
        let source = path.unwrap_or("");
        let Some(file) = self.reader.read_file_retained(source) else {
            print("RE_RegisterFont: Unable to read font file\n");
            return Ok(None);
        };
        if file.length <= 0 {
            self.reader.free_file(&file);
            print("RE_RegisterFont: Unable to read font file\n");
            return Ok(None);
        }
        let face = {
            let free_type = self.free_type.as_ref().unwrap();
            free_type.create_face(&file.bytes, size as i32)
        };
        let Some(face) = face else {
            self.reader.free_file(&file);
            return Ok(None);
        };
        let result = self.generate_with_face(face, size, print);
        {
            let free_type = self.free_type.as_ref().unwrap();
            free_type.release_face(face);
        }
        self.reader.free_file(&file);
        result
    }

    fn generate_with_face(
        &mut self,
        face: usize,
        size: usize,
        print: &mut dyn FnMut(&str),
    ) -> Result<Option<RegisteredFont>, String> {
        let mut record = vec![0u8; FONT_DATA_BYTES];
        let mut pictures: Vec<Option<String>> = vec![None; GLYPH_COUNT];
        let mut atlas = vec![0u8; 256 * 256];
        let mut max_height = 0usize;
        for code in 0..255i32 {
            if let Some(glyph) = self.free_type.as_ref().unwrap().render_glyph(face, code) {
                max_height = max_height.max(glyph.height);
            }
        }
        let (mut x, mut y, mut last_start, mut image_number) = (0usize, 0usize, 0usize, 0usize);
        for code in 0..=255i32 {
            let glyph = self.free_type.as_ref().unwrap().render_glyph(face, code);
            let mut overflow = false;
            if let Some(bitmap) = &glyph {
                max_height = max_height.max(bitmap.height);
                if x + bitmap.pitch + 1 >= 255 {
                    if y + max_height + 1 >= 255 {
                        overflow = true;
                    } else {
                        x = 0;
                        y += max_height + 1;
                    }
                } else if y + max_height + 1 >= 255 {
                    overflow = true;
                }
                if !overflow {
                    for row in 0..bitmap.height {
                        let start = row * bitmap.pitch;
                        let end = (start + bitmap.pitch).min(bitmap.pixels.len());
                        let target = (y + row) * 256 + x;
                        atlas[target..target + (end - start)]
                            .copy_from_slice(&bitmap.pixels[start..end]);
                    }
                }
            }
            if overflow || code == 255 {
                let rgba = scale_atlas(&atlas);
                let name = format!("fonts/fontImage_{image_number}_{size}.tga");
                image_number += 1;
                if let Some(generation) = &self.generation {
                    if generation.save_font_data() {
                        generation.write_file(&name, &tga_wrap(&rgba));
                    }
                    let (image, order) = generation.register_image(&name, &rgba);
                    for index in last_start..code as usize {
                        record[index * GLYPH_STRIDE + 44..index * GLYPH_STRIDE + 48]
                            .copy_from_slice(&order.to_le_bytes());
                        write_name_field(&mut record, index * GLYPH_STRIDE + 48, 32, &name);
                        pictures[index] = Some(image.clone());
                    }
                    self.generated.insert(name.clone(), rgba.clone());
                }
                last_start = code as usize;
                for byte in &mut atlas {
                    *byte = 0;
                }
                x = 0;
                y = 0;
                if code == 255 {
                    break;
                }
            } else {
                if let Some(bitmap) = &glyph {
                    write_glyph_record(
                        &mut record,
                        code as usize,
                        bitmap.height as i32,
                        bitmap.top,
                        bitmap.bottom,
                        bitmap.pitch as i32,
                        bitmap.x_skip,
                        (x as f32) / 256.0,
                        (y as f32) / 256.0,
                        (bitmap.height as f32) / 256.0,
                    );
                    x += bitmap.pitch + 1;
                }
            }
            let _ = print;
        }
        record[SCALE_OFFSET..SCALE_OFFSET + 4]
            .copy_from_slice(&(48.0 / (size as f32)).to_le_bytes());
        write_name_field(
            &mut record,
            NAME_OFFSET,
            64,
            &format!("fonts/fontImage_{size}.dat"),
        );
        let data = read_font_data(&record, "")?;
        let glyphs = data
            .glyphs
            .iter()
            .enumerate()
            .map(|(index, glyph)| RegisteredGlyph {
                metrics: glyph.clone(),
                image: pictures[index].clone(),
            })
            .collect();
        let font = RegisteredFont {
            name: data.name,
            glyph_scale: data.glyph_scale,
            glyphs,
        };
        self.fonts.push((font.clone(), record.clone()));
        if let Some(generation) = &self.generation {
            if generation.save_font_data() {
                generation.write_file(&format!("fonts/fontImage_{size}.dat"), &record);
            }
        }
        Ok(Some(font))
    }

    /// Closes the registry.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.free_type = None;
        self.fonts.clear();
        self.generated.clear();
        for file in std::mem::take(&mut self.retained) {
            self.reader.free_file(&file);
        }
    }
}

/// Scales one 256x256 coverage atlas to white RGBA (`generateFont`).
pub fn scale_atlas(atlas: &[u8]) -> Vec<u8> {
    let maximum = atlas.iter().copied().max().unwrap_or(0);
    let scale = if maximum > 0 {
        255.0 / (maximum as f32)
    } else {
        0.0
    };
    let mut rgba = vec![0u8; GENERATED_ATLAS_BYTES];
    for pixel in 0..256 * 256 {
        let value = atlas[pixel] as f32;
        rgba[pixel * 4] = 255;
        rgba[pixel * 4 + 1] = 255;
        rgba[pixel * 4 + 2] = 255;
        rgba[pixel * 4 + 3] = (value * scale) as u8;
    }
    rgba
}

// ---------------------------------------------------------------------------
// ui.ts
// ---------------------------------------------------------------------------

/// One bound UI font (`TextFontSelection` advances/widths).
#[derive(Clone, Debug, PartialEq)]
pub struct UiFontFace {
    /// The atlas line height.
    pub line_height: f64,
    /// Per-codepoint `(advance, width, height)`.
    pub glyphs: HashMap<u32, (f64, f64, f64)>,
}

impl UiFontFace {
    /// The default advance for a missing codepoint.
    pub fn resolve(&self, codepoint: u32) -> (f64, f64, f64) {
        self.glyphs.get(&codepoint).copied().unwrap_or((
            self.line_height,
            self.line_height,
            self.line_height,
        ))
    }
}

/// Text alignment (`align` in `ui.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAlign {
    /// Left-aligned.
    Left,
    /// Center-aligned.
    Center,
    /// Right-aligned.
    Right,
}

impl UiAlign {
    /// Parses `left` / `center` / `right`.
    pub fn parse(text: &str) -> UiAlign {
        match text {
            "center" => Self::Center,
            "right" => Self::Right,
            _ => Self::Left,
        }
    }
}

/// One UI text command (`UiDrawCommand` text arm).
#[derive(Clone, Debug)]
pub struct UiTextCommand {
    /// The origin.
    pub origin: (f64, f64),
    /// The text.
    pub text: String,
    /// The font resource.
    pub font: String,
    /// The scale.
    pub scale: f64,
    /// The color.
    pub color: [f64; 4],
    /// The alignment.
    pub align: UiAlign,
    /// Whether to draw a shadow.
    pub shadow: bool,
}

/// Draw sink for UI text (`Draw2D` emit).
pub trait UiDrawSink {
    /// Draws the laid-out text at the computed origin.
    fn draw_text(&self, layout: &TextLayout, x: f64, y: f64, shadow: bool);
}

/// The UI text renderer (`UiTextRenderer`).
pub struct UiTextRenderer {
    seat: SeatId,
    fonts: HashMap<String, UiFontFace>,
}

impl UiTextRenderer {
    /// New renderer for one seat.
    pub fn new(seat: SeatId) -> Self {
        Self {
            seat,
            fonts: HashMap::new(),
        }
    }

    /// Binds one font resource.
    pub fn bind(&mut self, resource: &str, font: UiFontFace) {
        self.fonts.insert(resource.to_string(), font);
    }

    /// Releases one font resource.
    pub fn release(&mut self, resource: &str) {
        self.fonts.remove(resource);
    }

    /// Releases every font.
    pub fn clear(&mut self) {
        self.fonts.clear();
    }

    /// Lays out and draws one text command.
    pub fn draw(
        &self,
        seat: &SeatId,
        command: &UiTextCommand,
        sink: &dyn UiDrawSink,
        layout_seat: &SeatId,
    ) -> Result<TextLayout, String> {
        if !self.seat.equals(seat) || !self.seat.equals(layout_seat) {
            return Err("UI text belongs to a different seat".to_string());
        }
        let font = self
            .fonts
            .get(&command.font)
            .ok_or_else(|| "UI font has not been registered for this seat".to_string())?;
        let options = LayoutOptions {
            text: command.text.clone(),
            scale: command.scale,
            color: command.color,
            color_codes_q3: false,
            force_color: false,
            alternate: false,
            max_width: None,
            align: Align::Left,
            line_height: None,
            max_glyphs: None,
            tab_columns: 4,
        };
        let layout = text_layout::layout_text(&options, &|codepoint| font.resolve(codepoint))?;
        let offset = match command.align {
            UiAlign::Center => layout.width / 2.0,
            UiAlign::Right => layout.width,
            UiAlign::Left => 0.0,
        };
        sink.draw_text(
            &layout,
            command.origin.0 - offset,
            command.origin.1,
            command.shadow,
        );
        Ok(layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use std::sync::{Arc, Mutex};

    struct MapHost {
        files: HashMap<String, Vec<u8>>,
        images: Arc<Mutex<Vec<String>>>,
    }

    impl FontImageHost for MapHost {
        fn open(&self, path: &str) -> Option<Vec<u8>> {
            self.files.get(path).cloned()
        }
        fn register_image(&self, name: &str, _rgba: &[u8]) -> String {
            self.images.lock().unwrap().push(name.to_string());
            name.to_string()
        }
        fn release_image(&self, image: &str) {
            let _ = image;
        }
    }

    fn seat() -> SeatId {
        let owner = create_identity_owner("text-registry-test");
        owner.seat(0)
    }

    struct CollectingSink {
        draws: Arc<Mutex<Vec<(f64, f64)>>>,
    }

    impl UiDrawSink for CollectingSink {
        fn draw_text(&self, _layout: &TextLayout, x: f64, y: f64, _shadow: bool) {
            self.draws.lock().unwrap().push((x, y));
        }
    }

    #[test]
    fn mounted_reader_caches_and_lengths() {
        let host = MapHost {
            files: [("fonts/a.dat".to_string(), vec![1u8; FONT_DATA_BYTES])]
                .into_iter()
                .collect(),
            images: Arc::new(Mutex::new(Vec::new())),
        };
        let reader = MountedFontReader::new(Arc::new(host));
        assert_eq!(
            reader.read_file_length("fonts/a.dat"),
            FONT_DATA_BYTES as i64
        );
        assert_eq!(reader.read_file_length("missing"), -1);
        let file = reader.read_file_retained("fonts/a.dat").unwrap();
        assert_eq!(file.length, FONT_DATA_BYTES);
        reader.free_file(&file);
        reader.close();
        assert_eq!(reader.read_file_length("missing"), -1);
    }

    #[test]
    fn font_record_roundtrip_and_names() {
        let mut record = vec![0u8; FONT_DATA_BYTES];
        write_glyph_record(
            &mut record,
            65,
            10,
            2,
            8,
            12,
            12,
            32.0 / 256.0,
            0.0,
            10.0 / 256.0,
        );
        write_name_field(&mut record, NAME_OFFSET, 64, "fonts/fontImage_12.dat");
        record[SCALE_OFFSET..SCALE_OFFSET + 4].copy_from_slice(&4.0f32.to_le_bytes());
        let data = read_font_data(&record, "<font>").unwrap();
        assert_eq!(data.name, "fonts/fontImage_12.dat");
        assert_eq!(data.glyph_scale, 4.0);
        assert_eq!(data.glyphs.len(), GLYPH_COUNT);
        assert_eq!(data.glyphs[65].height, 10);
        assert!(read_font_data(&[0u8; 10], "<font>").is_err());
        let tga = tga_wrap(&[0u8; 4]);
        assert_eq!(tga.len(), 22);
        assert_eq!(tga[2], 2);
    }

    #[test]
    fn registry_dat_path_and_limit() {
        let mut record = vec![0u8; FONT_DATA_BYTES];
        write_name_field(&mut record, NAME_OFFSET, 64, "fonts/fontImage_12.dat");
        record[SCALE_OFFSET..SCALE_OFFSET + 4].copy_from_slice(&4.0f32.to_le_bytes());
        let host = MapHost {
            files: [("fonts/fontImage_12.dat".to_string(), record)]
                .into_iter()
                .collect(),
            images: Arc::new(Mutex::new(Vec::new())),
        };
        let reader = MountedFontReader::new(Arc::new(host));
        let pictures: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let capture = Arc::clone(&pictures);
        let mut registry = RendererFontRegistry::new(
            Box::new(reader),
            move |name: &str| {
                capture.lock().unwrap().push(name.to_string());
                (name.to_string(), 1)
            },
            || {},
            None,
        );
        let mut printed = Vec::new();
        let font = registry
            .register_font(None, 12.0, &mut |text: &str| printed.push(text.to_string()))
            .unwrap()
            .unwrap();
        assert_eq!(font.name, "fonts/fontImage_12.dat");
        // Second registration hits the name cache.
        let again = registry
            .register_font(None, 12.0, &mut |text: &str| printed.push(text.to_string()))
            .unwrap()
            .unwrap();
        assert_eq!(again.name, font.name);
        assert!(printed.is_empty());
        let checkpoint = registry.capture_checkpoint().unwrap();
        assert!(!checkpoint.free_type_ready);
    }

    #[test]
    fn ui_renderer_seat_and_alignment() {
        let seat = seat();
        let other = {
            let owner = create_identity_owner("other");
            owner.seat(1)
        };
        let mut renderer = UiTextRenderer::new(seat.clone());
        let mut glyphs = HashMap::new();
        glyphs.insert('A' as u32, (8.0, 8.0, 8.0));
        renderer.bind(
            "font1",
            UiFontFace {
                line_height: 16.0,
                glyphs,
            },
        );
        let command = UiTextCommand {
            origin: (100.0, 50.0),
            text: "A".to_string(),
            font: "font1".to_string(),
            scale: 2.0,
            color: [1.0, 1.0, 1.0, 1.0],
            align: UiAlign::Center,
            shadow: true,
        };
        let draws = Arc::new(Mutex::new(Vec::new()));
        let sink = CollectingSink {
            draws: Arc::clone(&draws),
        };
        let layout = renderer.draw(&seat, &command, &sink, &seat).unwrap();
        assert!(layout.width > 0.0);
        assert_eq!(draws.lock().unwrap().len(), 1);
        let (x, _) = draws.lock().unwrap()[0];
        assert!(x < 100.0);
        assert!(renderer.draw(&other, &command, &sink, &seat).is_err());
        let mut missing = command.clone();
        missing.font = "nope".to_string();
        assert!(renderer.draw(&seat, &missing, &sink, &seat).is_err());
        assert_eq!(UiAlign::parse("right"), UiAlign::Right);
        assert_eq!(UiAlign::parse("bogus"), UiAlign::Left);
        renderer.release("font1");
        renderer.clear();
    }
}
