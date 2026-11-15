// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic/kfont/truetype glyph atlases (port of `src/text/atlas.ts`).
//! The async registry (`TextFontRegistry`) and its image services stay
//! staged until the content/content-image facet lands; the pure atlas
//! construction, glyph resolution and UV helpers are exact.
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::resources::RendererImage;

/// `AtlasGlyph` in `text/atlas.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtlasGlyph {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub advance: f64,
    pub color: bool,
}

/// `ImagePicture` in `text/draw2d.ts` (image variant only).
#[derive(Clone, Debug)]
pub struct ImagePicture {
    pub name: String,
    pub image: Rc<RendererImage>,
}

/// Atlas kind in `text/atlas.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AtlasKind {
    Classic,
    Kfont,
    TrueType,
}

/// `TextAtlas` in `text/atlas.ts`.
#[derive(Clone, Debug)]
pub struct TextAtlas {
    pub kind: AtlasKind,
    pub name: String,
    pub picture: ImagePicture,
    pub line_height: f64,
    pub cap_ink: Option<(f64, f64)>,
    pub glyphs: BTreeMap<i64, AtlasGlyph>,
}

/// `TextFontSelection` in `text/atlas.ts`.
#[derive(Clone, Debug)]
pub enum TextFontSelection {
    Classic {
        classic: Rc<TextAtlas>,
        unicode: Option<Rc<TextAtlas>>,
    },
    Atlas {
        font: Rc<TextAtlas>,
        classic: Rc<TextAtlas>,
        fallbacks: Vec<Rc<TextAtlas>>,
    },
}

/// `ResolvedTextGlyph` in `text/atlas.ts`.
#[derive(Clone, Debug)]
pub struct ResolvedTextGlyph {
    pub atlas: Rc<TextAtlas>,
    pub glyph: AtlasGlyph,
    pub codepoint: i64,
    pub visible: bool,
}

/// `TextureRect` in `text/draw2d.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextureRect {
    pub s: f64,
    pub t: f64,
    pub s2: f64,
    pub t2: f64,
}

/// `classicCharset` in `text/atlas.ts`.
pub fn classic_charset(
    image: Rc<RendererImage>,
    name: &str,
    baked: bool,
) -> Result<TextAtlas, String> {
    if image.width % 16 != 0 || image.height % 16 != 0 {
        return Err("Charset needs 16 by 16 glyph cells".to_string());
    }
    let width = image.width as f64 / 16.0;
    let height = image.height as f64 / 16.0;
    let mut glyphs = BTreeMap::new();
    for code in 0i64..256 {
        glyphs.insert(
            code,
            AtlasGlyph {
                x: (code & 15) as f64 * width,
                y: (code >> 4) as f64 * height,
                width,
                height,
                advance: width,
                color: baked,
            },
        );
    }
    Ok(TextAtlas {
        kind: AtlasKind::Classic,
        name: name.to_string(),
        picture: ImagePicture {
            name: name.to_string(),
            image,
        },
        line_height: height,
        cap_ink: None,
        glyphs,
    })
}

fn atlas_glyph(atlas: &Rc<TextAtlas>, codepoint: i64) -> Option<ResolvedTextGlyph> {
    let glyph = atlas.glyphs.get(&codepoint).copied()?;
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

/// `resolveTextGlyph` in `text/atlas.ts`.
pub fn resolve_text_glyph(
    selection: &TextFontSelection,
    codepoint: i64,
    alternate: bool,
) -> Result<ResolvedTextGlyph, String> {
    let (classic_atlas, unicode) = match selection {
        TextFontSelection::Classic { classic, unicode } => (classic, unicode),
        TextFontSelection::Atlas { classic, .. } => (classic, &None),
    };
    let classic = |code: i64| -> Result<ResolvedTextGlyph, String> {
        let result = atlas_glyph(
            classic_atlas,
            (code & 255) | if alternate { 128 } else { 0 },
        )
        .ok_or_else(|| "Classic charset is missing a cell".to_string())?;
        Ok(ResolvedTextGlyph {
            visible: (code & 127) != 32,
            ..result
        })
    };
    if let TextFontSelection::Classic { unicode, .. } = selection {
        if codepoint <= 255 {
            return classic(codepoint);
        }
        if let Some(unicode_atlas) = unicode {
            let glyph =
                atlas_glyph(unicode_atlas, codepoint).or_else(|| atlas_glyph(unicode_atlas, 63));
            if let Some(glyph) = glyph {
                return Ok(glyph);
            }
        }
        return classic(63);
    }
    let TextFontSelection::Atlas {
        font, fallbacks, ..
    } = selection
    else {
        unreachable!();
    };
    if let Some(glyph) = atlas_glyph(font, codepoint) {
        return Ok(glyph);
    }
    for fallback in fallbacks {
        if let Some(glyph) = atlas_glyph(fallback, codepoint) {
            return Ok(glyph);
        }
    }
    if codepoint <= 255 {
        return classic(codepoint);
    }
    Ok(atlas_glyph(font, 63).unwrap_or_else(|| classic(63).expect("classic 63")))
}

/// `glyphUv` in `text/atlas.ts`.
pub fn glyph_uv(glyph: &ResolvedTextGlyph) -> TextureRect {
    let image = &glyph.atlas.picture.image;
    TextureRect {
        s: glyph.glyph.x / image.width as f64,
        t: glyph.glyph.y / image.height as f64,
        s2: (glyph.glyph.x + glyph.glyph.width) / image.width as f64,
        t2: (glyph.glyph.y + glyph.glyph.height) / image.height as f64,
    }
}

/// `textCodepoints` in `text/atlas.ts`.
pub fn text_codepoints(text: &str) -> Vec<i64> {
    let mut points: Vec<i64> = Vec::new();
    for character in text.chars() {
        let code = character as i64;
        if !points.contains(&code) {
            points.push(code);
        }
    }
    points
}

#[cfg(test)]
mod tests;
