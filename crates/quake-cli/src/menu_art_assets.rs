// SPDX-License-Identifier: GPL-2.0-or-later
//! Embedded Quake Anthology custom UI artwork (`assets/ui/*.png`) and
//! TrueType menu typography (`Montserrat-Regular.ttf` / `NotoSans-Bold.ttf`
//! loaded from installed rerelease `.kpf` archives via `quake_formats::truetype`).

use std::collections::BTreeMap;
use std::rc::Rc;

use quake_cli::catalog_reader::CatalogSceneAssetReader;
use quake_content::catalog_index::{SyncAvailability, SyncInstalledCatalog};
use quake_formats::png::{decode_png, PngImage};
use quake_formats::truetype::{build_font_atlas, parse_font, AtlasRect};
use quake_render::resources::{
    rgba_image, ImageLevel, SceneImageRegistry, TextureFilter, TextureSampling,
};
use quake_render::submissions::RendererImage;
use quake_render::textures::SceneAssetReader;

/// Embedded custom artwork copied directly from Quake Anthology (`assets/ui/`).
const MAIN_MENU_BG_PNG: &[u8] = include_bytes!("../../../assets/ui/main-menu-background.png");
#[cfg(test)]
const SUB_MENU_BG_PNG: &[u8] = include_bytes!("../../../assets/ui/menu-background.png");
#[cfg(test)]
const MENU_PANEL_PNG: &[u8] = include_bytes!("../../../assets/ui/menu-panel.png");
#[cfg(test)]
const MENU_FOCUS_PNG: &[u8] = include_bytes!("../../../assets/ui/menu-focus.png");
const SPLASH_TITLE_PNG: &[u8] = include_bytes!("../../../assets/ui/title.png");
const WINDOW_ICON_PNG: &[u8] =
    include_bytes!("../../../assets/icons/linux/hicolor/256x256/apps/quake-anthology.png");

/// Decode the embedded splash screen artwork (`assets/ui/title.png`).
pub fn decode_splash_title() -> Result<PngImage, String> {
    decode_png(SPLASH_TITLE_PNG, "assets/ui/title.png").map_err(|e| e.to_string())
}

/// Decode the embedded 256x256 transparent application window icon.
pub fn decode_window_icon() -> Result<PngImage, String> {
    decode_png(
        WINDOW_ICON_PNG,
        "assets/icons/linux/hicolor/256x256/apps/quake-anthology.png",
    )
    .map_err(|e| e.to_string())
}

/// Uploaded menu artwork textures.
pub struct MenuArtTextures {
    pub main_bg: Rc<RendererImage>,
    pub main_bg_size: (u32, u32),
}

fn register_embedded_png(
    images: &Rc<SceneImageRegistry>,
    name: &str,
    bytes: &[u8],
) -> Result<(Rc<RendererImage>, u32, u32), String> {
    let decoded = decode_png(bytes, name).map_err(|e| format!("{name}: {e}"))?;
    let width = decoded.width as usize;
    let height = decoded.height as usize;
    let img = images.register(
        name,
        rgba_image(ImageLevel {
            width,
            height,
            pixels: decoded.pixels,
        }),
        TextureSampling {
            filter: TextureFilter::Linear,
            wrap_repeat: false,
        },
        None,
    )?;
    Ok((
        Rc::new(RendererImage {
            ordinal: img.ordinal as u32,
        }),
        width as u32,
        height as u32,
    ))
}

/// Decode and register custom Quake Anthology menu artwork textures.
pub fn load_menu_art_textures(images: &Rc<SceneImageRegistry>) -> Result<MenuArtTextures, String> {
    let (main_bg, mw, mh) = register_embedded_png(
        images,
        "assets/ui/main-menu-background.png",
        MAIN_MENU_BG_PNG,
    )?;
    Ok(MenuArtTextures {
        main_bg,
        main_bg_size: (mw, mh),
    })
}

/// Proportional TrueType font atlas uploaded as an RGBA8 texture.
pub struct ProportionalFont {
    pub image: Rc<RendererImage>,
    pub atlas_w: f32,
    pub atlas_h: f32,
    pub line_height: f32,
    pub glyphs: BTreeMap<u32, AtlasRect>,
}

impl ProportionalFont {
    /// Measure a string's pixel width when rendered at target line height `line_px`.
    /// Matches TS `layoutText` (`const scale = lineHeight / Math.max(1, glyph.atlas.lineHeight)`).
    pub fn measure(&self, text: &str, line_px: f32) -> f32 {
        let scale = line_px / self.line_height.max(1.0);
        let space_w = self
            .glyphs
            .get(&(b' ' as u32))
            .map(|g| g.w as f32)
            .unwrap_or(self.line_height * 0.28);
        let mut width = 0.0f32;
        for ch in text.chars() {
            let cp = ch as u32;
            let gw = self
                .glyphs
                .get(&cp)
                .or_else(|| self.glyphs.get(&(b'?' as u32)))
                .map(|g| g.w as f32)
                .unwrap_or(space_w);
            width += gw * scale;
        }
        width
    }
}

/// Pair of proportional TrueType fonts (body = Montserrat Regular, title = NotoSans Bold).
pub struct MenuFonts {
    pub body: Option<ProportionalFont>,
    pub title: Option<ProportionalFont>,
}

fn build_ttf_font(
    images: &Rc<SceneImageRegistry>,
    name: &str,
    bytes: &[u8],
    px: f64,
) -> Option<ProportionalFont> {
    let parsed = parse_font(bytes).ok()?;
    // Exact TS `menu-font.ts` codepoint range: ASCII + Latin-1 (32..256) + General Punctuation (0x2000..0x2070).
    let mut codepoints: Vec<u32> = (32u32..256u32).collect();
    codepoints.extend(0x2000u32..0x2070u32);
    let atlas = build_font_atlas(&parsed, &codepoints, px, 2048).ok()?;
    let img = images
        .register(
            name,
            rgba_image(ImageLevel {
                width: atlas.width as usize,
                height: atlas.height as usize,
                pixels: atlas.pixels,
            }),
            TextureSampling {
                filter: TextureFilter::Linear,
                wrap_repeat: false,
            },
            None,
        )
        .ok()?;
    Some(ProportionalFont {
        image: Rc::new(RendererImage {
            ordinal: img.ordinal as u32,
        }),
        atlas_w: atlas.width as f32,
        atlas_h: atlas.height as f32,
        line_height: atlas.line_height.max(1) as f32,
        glyphs: atlas.glyphs,
    })
}

/// Load `Montserrat-Regular.ttf` (48px body) and `NotoSans-Bold.ttf` (72px title) from any
/// installed rerelease product (`QuakeEX.kpf` / `Q2Game.kpf`), matching TS `menu-font.ts`.
pub fn load_menu_fonts(
    images: &Rc<SceneImageRegistry>,
    catalog: Option<&SyncInstalledCatalog>,
) -> MenuFonts {
    let Some(catalog) = catalog else {
        return MenuFonts {
            body: None,
            title: None,
        };
    };
    let rerelease_product = catalog.products.iter().find(|p| {
        matches!(p.availability, SyncAvailability::Installed)
            && (p.expectation_id.contains("rerelease"))
    });
    let Some(prod) = rerelease_product else {
        return MenuFonts {
            body: None,
            title: None,
        };
    };
    let Ok(reader) = CatalogSceneAssetReader::from_catalog(catalog, &prod.expectation_id) else {
        return MenuFonts {
            body: None,
            title: None,
        };
    };
    let body = reader
        .read("fonts/Montserrat-Regular.ttf")
        .ok()
        .flatten()
        .and_then(|asset| build_ttf_font(images, "*font-montserrat-48", &asset.bytes, 48.0));
    let title = reader
        .read("fonts/NotoSans-Bold.ttf")
        .ok()
        .flatten()
        .and_then(|asset| build_ttf_font(images, "*font-notosans-bold-72", &asset.bytes, 72.0));
    MenuFonts { body, title }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_embedded_official_ui_pngs_decode_cleanly() {
        for (name, bytes) in [
            ("title.png", SPLASH_TITLE_PNG),
            ("main-menu-background.png", MAIN_MENU_BG_PNG),
            ("menu-background.png", SUB_MENU_BG_PNG),
            ("menu-panel.png", MENU_PANEL_PNG),
            ("menu-focus.png", MENU_FOCUS_PNG),
        ] {
            let decoded = decode_png(bytes, name).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(decoded.width > 0 && decoded.height > 0, "{name} empty");
            assert_eq!(decoded.pixels.len(), decoded.width * decoded.height * 4);
        }
    }

    #[test]
    fn embedded_window_icon_decodes_to_256x256_rgba() {
        let icon = decode_window_icon().expect("embedded window icon should decode");
        assert_eq!(icon.width, 256);
        assert_eq!(icon.height, 256);
        assert_eq!(icon.pixels.len(), 256 * 256 * 4);
        assert!(
            icon.pixels.as_chunks::<4>().0.iter().any(|px| px[3] > 0),
            "window icon should contain opaque pixels"
        );
    }
}
