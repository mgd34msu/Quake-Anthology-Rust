// NEEDS-LIB-REGISTRATION: add `pub mod text_atlas;` to crates/quake-core/src/lib.rs (orchestrator step).
// SPDX-License-Identifier: GPL-2.0-or-later
//! Text atlas glyphs and glyph resolution.
//! Port of the pure kernels of `src/text/atlas.ts`: `classicCharset`,
//! `resolveTextGlyph`, `glyphUv`, `textCodepoints`, and cap-ink
//! measurement, onto the existing kfont parser
//! ([`crate::kfont::parse_kfont`]).
//!
//! Renderer independence: a [`TextAtlas`] carries the image name and
//! its dimensions instead of the TS `RendererImage` handle, so no
//! renderer FFI is needed for layout or resolution. Font loading
//! needs host services (mounted content, PNG/TGA decode, FreeType)
//! and image registration, which stay caller-provided behind
//! [`FontImageServices`] and the decoder closure on
//! [`TextFontRegistry::load_kfont`].

use std::collections::HashMap;

use crate::kfont::parse_kfont;

/// One glyph cell's rectangle in atlas pixels (`AtlasGlyph`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AtlasGlyph {
    /// Left pixel.
    pub x: f64,
    /// Top pixel.
    pub y: f64,
    /// Width in pixels; `0` means absent.
    pub width: f64,
    /// Height in pixels.
    pub height: f64,
    /// Advance in pixels.
    pub advance: f64,
    /// Whether the glyph carries its own color.
    pub color: bool,
}

/// Where a font's glyphs come from (`TextAtlas.kind`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AtlasKind {
    /// The 16x16 classic charset.
    #[default]
    Classic,
    /// A kfont descriptor plus texture.
    Kfont,
    /// A TrueType atlas.
    Truetype,
}

/// Vertical ink extent of the cap band (`capInk`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CapInk {
    /// Top as a fraction of the line height.
    pub top: f64,
    /// Height as a fraction of the line height.
    pub height: f64,
}

/// A text atlas: glyph rectangles over one image (`TextAtlas`).
#[derive(Clone, Debug, PartialEq)]
pub struct TextAtlas {
    /// Atlas kind.
    pub kind: AtlasKind,
    /// Atlas name (usually the font path).
    pub name: String,
    /// Image name the glyphs sample.
    pub image_name: String,
    /// Image width in pixels.
    pub image_width: f64,
    /// Image height in pixels.
    pub image_height: f64,
    /// Font line height in pixels.
    pub line_height: f64,
    /// Cap ink band, when measured.
    pub cap_ink: Option<CapInk>,
    /// Glyph cells by codepoint.
    pub glyphs: HashMap<u32, AtlasGlyph>,
}

/// A font selection: one atlas, or a primary font with the classic
/// charset as the final fallback (`TextFontSelection`).
#[derive(Clone, Debug, PartialEq)]
pub enum TextFontSelection {
    /// Classic-only selection with an optional unicode kfont.
    Classic {
        /// The classic charset atlas.
        classic: TextAtlas,
        /// Optional unicode atlas.
        unicode: Option<TextAtlas>,
    },
    /// A primary font atlas with classic and optional fallbacks.
    Atlas {
        /// The primary font atlas.
        font: TextAtlas,
        /// The classic charset (final fallback).
        classic: TextAtlas,
        /// Fallback atlases tried in order.
        fallbacks: Vec<TextAtlas>,
    },
}

/// A glyph resolved against a selection (`ResolvedTextGlyph`): the
/// owning atlas, the glyph cell, the requested codepoint, and
/// whether it should be drawn (space is invisible).
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedTextGlyph {
    /// The owning atlas.
    pub atlas: TextAtlas,
    /// The glyph cell.
    pub glyph: AtlasGlyph,
    /// The requested codepoint.
    pub codepoint: u32,
    /// Whether the glyph is visible (false for space).
    pub visible: bool,
}

/// A texture rectangle in UV space (`TextureRect`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextureRect {
    /// Left UV.
    pub s: f64,
    /// Top UV.
    pub t: f64,
    /// Right UV.
    pub s2: f64,
    /// Bottom UV.
    pub t2: f64,
}

/// `classicCharset`: builds the 16x16 classic atlas over an image of
/// the given dimensions. The image must divide into whole cells.
pub fn classic_charset(
    image_width: f64,
    image_height: f64,
    name: &str,
    color_policy_baked: bool,
) -> Result<TextAtlas, String> {
    if !(image_width.is_finite() && image_height.is_finite()) {
        return Err("Charset needs finite image dimensions".to_string());
    }
    if image_width.fract() != 0.0 || image_height.fract() != 0.0 {
        return Err("Charset needs integral image dimensions".to_string());
    }
    if (image_width as i64) % 16 != 0 || (image_height as i64) % 16 != 0 {
        return Err("Charset needs 16 by 16 glyph cells".to_string());
    }
    let cell_width = image_width / 16.0;
    let cell_height = image_height / 16.0;
    let mut glyphs = HashMap::new();
    for code in 0..256u32 {
        glyphs.insert(
            code,
            AtlasGlyph {
                x: (code & 15) as f64 * cell_width,
                y: (code >> 4) as f64 * cell_height,
                width: cell_width,
                height: cell_height,
                advance: cell_width,
                color: color_policy_baked,
            },
        );
    }
    Ok(TextAtlas {
        kind: AtlasKind::Classic,
        name: name.to_string(),
        image_name: name.to_string(),
        image_width,
        image_height,
        line_height: cell_height,
        cap_ink: None,
        glyphs,
    })
}

fn atlas_glyph(atlas: &TextAtlas, codepoint: u32) -> Option<ResolvedTextGlyph> {
    let glyph = *atlas.glyphs.get(&codepoint)?;
    if glyph.width == 0.0 {
        return None;
    }
    Some(ResolvedTextGlyph {
        atlas: atlas.clone(),
        glyph,
        codepoint,
        visible: codepoint != 32,
    })
}

/// `resolveTextGlyph`: resolves one codepoint against a selection.
/// Classic lookups mask to 0..=255 (with the alternate set); unicode
/// codepoints fall back to `?` (63), then to the classic cell. With
/// an atlas font, direct hits win, then fallbacks in order, then the
/// classic charset.
pub fn resolve_text_glyph(
    selection: &TextFontSelection,
    codepoint: u32,
    alternate: bool,
) -> Result<ResolvedTextGlyph, String> {
    let classic_glyph = |classic: &TextAtlas, code: u32| -> Result<ResolvedTextGlyph, String> {
        let index = (code & 255) | if alternate { 128 } else { 0 };
        let resolved = atlas_glyph(classic, index)
            .ok_or_else(|| "Classic charset is missing a cell".to_string())?;
        Ok(ResolvedTextGlyph {
            visible: (code & 127) != 32,
            ..resolved
        })
    };
    match selection {
        TextFontSelection::Classic { classic, unicode } => {
            if codepoint <= 255 {
                return classic_glyph(classic, codepoint);
            }
            if let Some(unicode) = unicode {
                if let Some(glyph) = atlas_glyph(unicode, codepoint).or_else(|| atlas_glyph(unicode, 63)) {
                    return Ok(glyph);
                }
            }
            classic_glyph(classic, 63)
        }
        TextFontSelection::Atlas { font, classic, fallbacks } => {
            if let Some(glyph) = atlas_glyph(font, codepoint) {
                return Ok(glyph);
            }
            for fallback in fallbacks {
                if let Some(glyph) = atlas_glyph(fallback, codepoint) {
                    return Ok(glyph);
                }
            }
            if codepoint <= 255 {
                return classic_glyph(classic, codepoint);
            }
            atlas_glyph(font, 63).map(Ok).unwrap_or_else(|| classic_glyph(classic, 63))
        }
    }
}

/// `glyphUv`: UVs of a resolved glyph over its atlas image.
pub fn glyph_uv(glyph: &ResolvedTextGlyph) -> TextureRect {
    let width = glyph.atlas.image_width;
    let height = glyph.atlas.image_height;
    TextureRect {
        s: glyph.glyph.x / width,
        t: glyph.glyph.y / height,
        s2: (glyph.glyph.x + glyph.glyph.width) / width,
        t2: (glyph.glyph.y + glyph.glyph.height) / height,
    }
}

/// `textCodepoints`: distinct codepoints of `text` in first-seen order.
pub fn text_codepoints(text: &str) -> Vec<u32> {
    let mut seen = Vec::new();
    for ch in text.chars() {
        let code = ch as u32;
        if !seen.contains(&code) {
            seen.push(code);
        }
    }
    seen
}

/// Cap-ink measurement over an RGBA level: scans the `H` and digit
/// glyphs for opaque pixels (alpha > 127) and reports the ink band
/// as line-height fractions. Pure over caller-supplied pixels.
pub fn compute_cap_ink(
    pixels: &[u8],
    level_width: usize,
    glyphs: &HashMap<u32, AtlasGlyph>,
    line_height: f64,
) -> Option<CapInk> {
    if line_height <= 0.0 || !line_height.is_finite() || level_width == 0 {
        return None;
    }
    let mut top = line_height;
    let mut bottom = -1.0f64;
    for code in [72u32, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57] {
        let Some(glyph) = glyphs.get(&code) else { continue };
        let width = glyph.width as usize;
        let height = glyph.height as usize;
        if width == 0 || height == 0 {
            continue;
        }
        for y in 0..height {
            for x in 0..width {
                let px = glyph.x as usize + x;
                let py = glyph.y as usize + y;
                let alpha = pixels.get((py * level_width + px) * 4 + 3).copied().unwrap_or(0);
                if alpha > 127 {
                    top = top.min(y as f64);
                    bottom = bottom.max(y as f64);
                }
            }
        }
    }
    if bottom < top {
        return None;
    }
    Some(CapInk {
        top: top * 8.0 / line_height,
        height: (bottom - top + 1.0) * 8.0 / line_height,
    })
}

/// Host image services for font loading (`FontImageServices`
/// in `text/atlas.ts`): mounted-content reads and renderer image
/// registration. File IO and FFI stay with the caller.
pub trait FontImageServices {
    /// Reads a mounted file, or `None` when absent.
    fn read_file(&self, path: &str) -> Option<Vec<u8>>;
    /// Registers an RGBA image and returns its handle.
    fn register_image(&mut self, name: &str, width: usize, height: usize, pixels: &[u8]) -> Result<String, String>;
    /// Releases a registered image.
    fn release_image(&mut self, image: &str);
}

/// A font registry over host image services (`TextFontRegistry`).
/// Caches kfont atlases by path and releases images on close.
/// Codepage decoders arrive as closures because `quake-core` has no
/// `quake-formats` dependency, so PNG/TGA decoding stays
/// caller-provided.
pub struct TextFontRegistry<S: FontImageServices> {
    services: S,
    cache: HashMap<String, Option<TextAtlas>>,
    images: Vec<String>,
    closed: bool,
}

impl<S: FontImageServices> TextFontRegistry<S> {
    /// New registry over `services`.
    pub fn new(services: S) -> Self {
        Self { services, cache: HashMap::new(), images: Vec::new(), closed: false }
    }

    /// Loads a kfont atlas: parses the descriptor, reads plus
    /// decodes the named texture through `decode`, bounds-checks
    /// every glyph rectangle, and registers the image. `Ok(None)`
    /// when the descriptor or texture is absent.
    pub fn load_kfont(
        &mut self,
        path: &str,
        decode: &impl Fn(&str, &[u8]) -> Result<(usize, usize, Vec<u8>), String>,
    ) -> Result<Option<TextAtlas>, String> {
        if self.closed {
            return Err("Text font registry is closed".to_string());
        }
        if let Some(cached) = self.cache.get(path) {
            return Ok(cached.clone());
        }
        let loaded = self.load_kfont_uncached(path, decode);
        if let Ok(value) = &loaded {
            self.cache.insert(path.to_string(), value.clone());
        }
        loaded
    }

    fn load_kfont_uncached(
        &mut self,
        path: &str,
        decode: &impl Fn(&str, &[u8]) -> Result<(usize, usize, Vec<u8>), String>,
    ) -> Result<Option<TextAtlas>, String> {
        let Some(bytes) = self.services.read_file(path) else {
            return Ok(None);
        };
        let Ok(text) = String::from_utf8(bytes) else {
            return Ok(None);
        };
        let Some(parsed) = parse_kfont(&text) else {
            return Ok(None);
        };
        let Some(bitmap) = self.services.read_file(&parsed.texture_token) else {
            return Ok(None);
        };
        let (level_width, level_height, pixels) = decode(&parsed.texture_token, &bitmap)?;
        let mut glyphs = HashMap::new();
        for (code, glyph) in &parsed.glyphs {
            if glyph.x < 0 || glyph.y < 0 || glyph.w < 0 || glyph.h < 0
                || glyph.x as usize + glyph.w as usize > level_width
                || glyph.y as usize + glyph.h as usize > level_height
            {
                return Err(format!("Kfont glyph {code} exceeds {}", parsed.texture_token));
            }
            glyphs.insert(
                *code as u32,
                AtlasGlyph {
                    x: glyph.x as f64,
                    y: glyph.y as f64,
                    width: glyph.w as f64,
                    height: glyph.h as f64,
                    advance: glyph.w as f64,
                    color: false,
                },
            );
        }
        let line_height = parsed.line_height as f64;
        let cap_ink = compute_cap_ink(&pixels, level_width, &glyphs, line_height);
        let image = self.services.register_image(path, level_width, level_height, &pixels)?;
        self.images.push(image.clone());
        Ok(Some(TextAtlas {
            kind: AtlasKind::Kfont,
            name: path.to_string(),
            image_name: image,
            image_width: level_width as f64,
            image_height: level_height as f64,
            line_height,
            cap_ink,
            glyphs,
        }))
    }

    /// Closes the registry, releasing every registered image.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        for image in std::mem::take(&mut self.images) {
            self.services.release_image(&image);
        }
        self.cache.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classic() -> TextAtlas {
        classic_charset(256.0, 256.0, "conchars", true).expect("classic charset")
    }

    #[test]
    fn classic_cells() {
        let atlas = classic();
        assert_eq!(atlas.glyphs.len(), 256);
        assert_eq!(atlas.glyphs[&65], AtlasGlyph { x: 16.0, y: 64.0, width: 16.0, height: 16.0, advance: 16.0, color: true });
        assert_eq!(atlas.line_height, 16.0);
        assert!(classic_charset(250.0, 256.0, "c", true).is_err());
    }

    #[test]
    fn resolves_classic_and_unicode() {
        let classic = classic();
        let selection = TextFontSelection::Classic { classic: classic.clone(), unicode: None };
        let resolved = resolve_text_glyph(&selection, 65, false).expect("A");
        assert_eq!(resolved.glyph.x, 16.0);
        assert!(resolved.visible);
        let space = resolve_text_glyph(&selection, 32, false).expect("space");
        assert!(!space.visible);
        let wide = resolve_text_glyph(&selection, 0x20ac, false).expect("euro falls back");
        assert_eq!(wide.codepoint, 63);
    }

    #[test]
    fn glyph_uv_spans_cell() {
        let selection = TextFontSelection::Classic { classic: classic(), unicode: None };
        let resolved = resolve_text_glyph(&selection, 0, false).expect("first cell");
        let uv = glyph_uv(&resolved);
        assert_eq!((uv.s, uv.t, uv.s2, uv.t2), (0.0, 0.0, 16.0 / 256.0, 16.0 / 256.0));
    }

    #[test]
    fn codepoints_dedup() {
        assert_eq!(text_codepoints("abca"), vec![97, 98, 99]);
        assert_eq!(text_codepoints(""), Vec::<u32>::new());
    }

    struct MemServices {
        files: HashMap<String, Vec<u8>>,
        released: Vec<String>,
    }

    impl FontImageServices for MemServices {
        fn read_file(&self, path: &str) -> Option<Vec<u8>> {
            self.files.get(path).cloned()
        }
        fn register_image(&mut self, name: &str, width: usize, height: usize, pixels: &[u8]) -> Result<String, String> {
            if pixels.len() != width * height * 4 {
                return Err("RGBA size mismatch".to_string());
            }
            Ok(name.to_string())
        }
        fn release_image(&mut self, image: &str) {
            self.released.push(image.to_string());
        }
    }

    #[test]
    fn loads_kfont_through_host() {
        let mut files = HashMap::new();
        files.insert("f.kfont".to_string(), b"texture tex.png\nmapchar m {\n65 0 0 4 4 color\n}\n".to_vec());
        files.insert("tex.png".to_string(), vec![0u8; 8 * 8 * 4]);
        let mut registry = TextFontRegistry::new(MemServices { files, released: Vec::new() });
        let decode = |_name: &str, bytes: &[u8]| Ok((8usize, 8usize, bytes.to_vec()));
        let atlas = registry.load_kfont("f.kfont", &decode).expect("load").expect("present");
        assert_eq!(atlas.kind, AtlasKind::Kfont);
        assert_eq!(atlas.glyphs[&65].width, 4.0);
        assert_eq!(registry.load_kfont("missing", &decode).expect("miss"), None);
        registry.close();
    }
}
