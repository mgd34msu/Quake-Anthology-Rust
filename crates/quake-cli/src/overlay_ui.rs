// SPDX-License-Identifier: GPL-2.0-or-later
//! Authentic Quake Anthology 2D UI, HUD & Console renderer (identical on OpenGL and CPU):
//! - Uses `assets/ui/main-menu-background.png`, TrueType Montserrat-Regular + NotoSans-Bold
//!   fonts, and live software-rasterized 3D Character Turntable previews.
//! - Software scissor clipping in `OverlayBuilder::push_quad` guarantees identical clipped
//!   scrolling on OpenGL and Software renderers.
//! - Delegates ALL startup & in-game menus to `crate::ui::menus::AnthologyMenus` (100% TS parity).

use std::rc::Rc;

use quake_contracts::content::GameFamily;
use quake_contracts::math::{Vec2, Vec4};
use quake_render::resources::{
    rgba_image, ImageLevel, SceneImageRegistry, TextureFilter, TextureSampling,
};
use quake_render::submissions::{
    AlphaTest, BatchLighting, BatchPrimitive, BatchSpace, BatchTexturing, BlendFactor, CullMode,
    DepthTest, DrawBatch, RenderState, RenderVertex, RendererImage, TextureBinding,
};

use crate::menu_art_assets::{
    load_menu_art_textures, load_menu_fonts, MenuArtTextures, MenuFonts, ProportionalFont,
};
use crate::ui::menus::{AnthologyMenus, CatalogProductInfo, MenuHostContext};
use crate::ui::settings::AllSettings;
use crate::ui::theme::{wrap_words, TypefaceMode, UiRect};
use crate::ui::turntable::CharacterTurntable;

/// 16x6 grid of 8x8 fallback bitmap glyphs covering ASCII 32..=127 (128x48 pixels).
const ATLAS_COLS: usize = 16;
const ATLAS_ROWS: usize = 6;
const GLYPH_W: usize = 8;
const GLYPH_H: usize = 8;
const ATLAS_W: usize = ATLAS_COLS * GLYPH_W;
const ATLAS_H: usize = ATLAS_ROWS * GLYPH_H;

fn glyph_rows(ch: u8) -> [u8; 8] {
    match ch {
        b' ' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        b'!' => [0x18, 0x18, 0x18, 0x18, 0x18, 0x00, 0x18, 0x00],
        b'"' => [0x6c, 0x6c, 0x24, 0x00, 0x00, 0x00, 0x00, 0x00],
        b'#' => [0x6c, 0xfe, 0x6c, 0x6c, 0xfe, 0x6c, 0x00, 0x00],
        b'$' => [0x18, 0x7e, 0xc0, 0x7c, 0x06, 0xfc, 0x18, 0x00],
        b'%' => [0xc6, 0xcc, 0x18, 0x30, 0x66, 0xc6, 0x00, 0x00],
        b'&' => [0x38, 0x6c, 0x38, 0x76, 0xdc, 0xcc, 0x76, 0x00],
        b'\'' => [0x18, 0x18, 0x30, 0x00, 0x00, 0x00, 0x00, 0x00],
        b'(' => [0x0c, 0x18, 0x30, 0x30, 0x30, 0x18, 0x0c, 0x00],
        b')' => [0x30, 0x18, 0x0c, 0x0c, 0x0c, 0x18, 0x30, 0x00],
        b'*' => [0x00, 0x66, 0x3c, 0xff, 0x3c, 0x66, 0x00, 0x00],
        b'+' => [0x00, 0x18, 0x18, 0x7e, 0x18, 0x18, 0x00, 0x00],
        b',' => [0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x30, 0x00],
        b'-' => [0x00, 0x00, 0x00, 0x7e, 0x00, 0x00, 0x00, 0x00],
        b'.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x00],
        b'/' => [0x06, 0x0c, 0x18, 0x30, 0x60, 0xc0, 0x00, 0x00],
        b'0' => [0x7c, 0xc6, 0xce, 0xd6, 0xe6, 0xc6, 0x7c, 0x00],
        b'1' => [0x18, 0x38, 0x18, 0x18, 0x18, 0x18, 0x7e, 0x00],
        b'2' => [0x7c, 0xc6, 0x06, 0x1c, 0x30, 0x60, 0xfe, 0x00],
        b'3' => [0x7c, 0xc6, 0x06, 0x3c, 0x06, 0xc6, 0x7c, 0x00],
        b'4' => [0x0c, 0x1c, 0x3c, 0x6c, 0xfe, 0x0c, 0x0c, 0x00],
        b'5' => [0xfe, 0xc0, 0xfc, 0x06, 0x06, 0xc6, 0x7c, 0x00],
        b'6' => [0x3c, 0x60, 0xc0, 0xfc, 0xc6, 0xc6, 0x7c, 0x00],
        b'7' => [0xfe, 0x06, 0x0c, 0x18, 0x30, 0x30, 0x30, 0x00],
        b'8' => [0x7c, 0xc6, 0xc6, 0x7c, 0xc6, 0xc6, 0x7c, 0x00],
        b'9' => [0x7c, 0xc6, 0xc6, 0x7e, 0x06, 0x0c, 0x78, 0x00],
        b':' => [0x00, 0x18, 0x18, 0x00, 0x18, 0x18, 0x00, 0x00],
        b';' => [0x00, 0x18, 0x18, 0x00, 0x18, 0x18, 0x30, 0x00],
        b'<' => [0x0c, 0x18, 0x30, 0x60, 0x30, 0x18, 0x0c, 0x00],
        b'=' => [0x00, 0x00, 0x7e, 0x00, 0x7e, 0x00, 0x00, 0x00],
        b'>' => [0x60, 0x30, 0x18, 0x0c, 0x18, 0x30, 0x60, 0x00],
        b'?' => [0x7c, 0xc6, 0x0c, 0x18, 0x18, 0x00, 0x18, 0x00],
        b'@' => [0x7c, 0xc6, 0xde, 0xde, 0xdc, 0xc0, 0x7c, 0x00],
        b'A' => [0x38, 0x6c, 0xc6, 0xc6, 0xfe, 0xc6, 0xc6, 0x00],
        b'B' => [0xfc, 0xc6, 0xc6, 0xfc, 0xc6, 0xc6, 0xfc, 0x00],
        b'C' => [0x7c, 0xc6, 0xc0, 0xc0, 0xc0, 0xc6, 0x7c, 0x00],
        b'D' => [0xf8, 0xcc, 0xc6, 0xc6, 0xc6, 0xcc, 0xf8, 0x00],
        b'E' => [0xfe, 0xc0, 0xc0, 0xf8, 0xc0, 0xc0, 0xfe, 0x00],
        b'F' => [0xfe, 0xc0, 0xc0, 0xf8, 0xc0, 0xc0, 0xc0, 0x00],
        b'G' => [0x7c, 0xc6, 0xc0, 0xce, 0xc6, 0xc6, 0x7e, 0x00],
        b'H' => [0xc6, 0xc6, 0xc6, 0xfe, 0xc6, 0xc6, 0xc6, 0x00],
        b'I' => [0x7e, 0x18, 0x18, 0x18, 0x18, 0x18, 0x7e, 0x00],
        b'J' => [0x1e, 0x06, 0x06, 0x06, 0xc6, 0xc6, 0x7c, 0x00],
        b'K' => [0xc6, 0xcc, 0xd8, 0xf0, 0xd8, 0xcc, 0xc6, 0x00],
        b'L' => [0xc0, 0xc0, 0xc0, 0xc0, 0xc0, 0xc0, 0xfe, 0x00],
        b'M' => [0xc6, 0xee, 0xfe, 0xd6, 0xc6, 0xc6, 0xc6, 0x00],
        b'N' => [0xc6, 0xe6, 0xf6, 0xde, 0xce, 0xc6, 0xc6, 0x00],
        b'O' => [0x7c, 0xc6, 0xc6, 0xc6, 0xc6, 0xc6, 0x7c, 0x00],
        b'P' => [0xfc, 0xc6, 0xc6, 0xfc, 0xc0, 0xc0, 0xc0, 0x00],
        b'Q' => [0x7c, 0xc6, 0xc6, 0xc6, 0xd6, 0xde, 0x7c, 0x06],
        b'R' => [0xfc, 0xc6, 0xc6, 0xfc, 0xd8, 0xcc, 0xc6, 0x00],
        b'S' => [0x7c, 0xc6, 0xc0, 0x7c, 0x06, 0xc6, 0x7c, 0x00],
        b'T' => [0xfe, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00],
        b'U' => [0xc6, 0xc6, 0xc6, 0xc6, 0xc6, 0xc6, 0x7c, 0x00],
        b'V' => [0xc6, 0xc6, 0xc6, 0xc6, 0x6c, 0x38, 0x10, 0x00],
        b'W' => [0xc6, 0xc6, 0xc6, 0xd6, 0xfe, 0xee, 0xc6, 0x00],
        b'X' => [0xc6, 0x6c, 0x38, 0x38, 0x6c, 0xc6, 0xc6, 0x00],
        b'Y' => [0xc6, 0xc6, 0x6c, 0x38, 0x18, 0x18, 0x18, 0x00],
        b'Z' => [0xfe, 0x0c, 0x18, 0x30, 0x60, 0xc0, 0xfe, 0x00],
        b'[' => [0x3c, 0x30, 0x30, 0x30, 0x30, 0x30, 0x3c, 0x00],
        b'\\' => [0xc0, 0x60, 0x30, 0x18, 0x0c, 0x06, 0x00, 0x00],
        b']' => [0x3c, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c, 0x3c, 0x00],
        b'^' => [0x10, 0x38, 0x6c, 0xc6, 0x00, 0x00, 0x00, 0x00],
        b'_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xfe, 0x00],
        b'`' => [0x30, 0x18, 0x0c, 0x00, 0x00, 0x00, 0x00, 0x00],
        b'a' => [0x00, 0x00, 0x7c, 0x06, 0x7e, 0xc6, 0x7e, 0x00],
        b'b' => [0xc0, 0xc0, 0xfc, 0xc6, 0xc6, 0xc6, 0xfc, 0x00],
        b'c' => [0x00, 0x00, 0x7c, 0xc0, 0xc0, 0xc6, 0x7c, 0x00],
        b'd' => [0x06, 0x06, 0x7e, 0xc6, 0xc6, 0xc6, 0x7e, 0x00],
        b'e' => [0x00, 0x00, 0x7c, 0xc6, 0xfe, 0xc0, 0x7c, 0x00],
        b'f' => [0x1c, 0x30, 0x7c, 0x30, 0x30, 0x30, 0x30, 0x00],
        b'g' => [0x00, 0x00, 0x7e, 0xc6, 0xc6, 0x7e, 0x06, 0x7c],
        b'h' => [0xc0, 0xc0, 0xfc, 0xc6, 0xc6, 0xc6, 0xc6, 0x00],
        b'i' => [0x18, 0x00, 0x38, 0x18, 0x18, 0x18, 0x3c, 0x00],
        b'j' => [0x0c, 0x00, 0x1c, 0x0c, 0x0c, 0x0c, 0xcc, 0x78],
        b'k' => [0xc0, 0xc0, 0xcc, 0xd8, 0xf0, 0xd8, 0xcc, 0x00],
        b'l' => [0x38, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3c, 0x00],
        b'm' => [0x00, 0x00, 0xec, 0xfe, 0xd6, 0xc6, 0xc6, 0x00],
        b'n' => [0x00, 0x00, 0xfc, 0xc6, 0xc6, 0xc6, 0xc6, 0x00],
        b'o' => [0x00, 0x00, 0x7c, 0xc6, 0xc6, 0xc6, 0x7c, 0x00],
        b'p' => [0x00, 0x00, 0xfc, 0xc6, 0xc6, 0xfc, 0xc0, 0xc0],
        b'q' => [0x00, 0x00, 0x7e, 0xc6, 0xc6, 0x7e, 0x06, 0x06],
        b'r' => [0x00, 0x00, 0xdc, 0xe6, 0xc0, 0xc0, 0xc0, 0x00],
        b's' => [0x00, 0x00, 0x7e, 0xc0, 0x7c, 0x06, 0xfc, 0x00],
        b't' => [0x30, 0x30, 0x7c, 0x30, 0x30, 0x36, 0x1c, 0x00],
        b'u' => [0x00, 0x00, 0xc6, 0xc6, 0xc6, 0xc6, 0x7e, 0x00],
        b'v' => [0x00, 0x00, 0xc6, 0xc6, 0x6c, 0x38, 0x10, 0x00],
        b'w' => [0x00, 0x00, 0xc6, 0xd6, 0xfe, 0xee, 0xc6, 0x00],
        b'x' => [0x00, 0x00, 0xc6, 0x6c, 0x38, 0x6c, 0xc6, 0x00],
        b'y' => [0x00, 0x00, 0xc6, 0xc6, 0xc6, 0x7e, 0x06, 0x7c],
        b'z' => [0x00, 0x00, 0xfe, 0x0c, 0x38, 0x60, 0xfe, 0x00],
        b'{' => [0x0e, 0x18, 0x18, 0x70, 0x18, 0x18, 0x0e, 0x00],
        b'|' => [0x18, 0x18, 0x18, 0x00, 0x18, 0x18, 0x18, 0x00],
        b'}' => [0x70, 0x18, 0x18, 0x0e, 0x18, 0x18, 0x70, 0x00],
        b'~' => [0x76, 0xdc, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        _ => [0x7e, 0x42, 0x42, 0x42, 0x42, 0x42, 0x7e, 0x00],
    }
}

pub fn build_font_atlas_rgba() -> Vec<u8> {
    let mut pixels = vec![0u8; ATLAS_W * ATLAS_H * 4];
    for code in 32u8..=127u8 {
        let idx = (code - 32) as usize;
        let col = idx % ATLAS_COLS;
        let row = idx / ATLAS_COLS;
        let glyph = glyph_rows(code);
        for (gy, &bits) in glyph.iter().enumerate() {
            for gx in 0..GLYPH_W {
                if (bits & (0x80 >> gx)) != 0 {
                    let px = col * GLYPH_W + gx;
                    let py = row * GLYPH_H + gy;
                    let off = (py * ATLAS_W + px) * 4;
                    pixels[off] = 255;
                    pixels[off + 1] = 255;
                    pixels[off + 2] = 255;
                    pixels[off + 3] = 255;
                }
            }
        }
    }
    pixels
}

/// Complete game-native HUD textures loaded directly from the installed game assets:
/// - Quake 1 (`gfx.wad` + `gfx/palette.lmp`, exact `WinQuake/sbar.c` sprites)
/// - Quake 2 (`pics/*.pcx` + `pics/colormap.pcx`, exact `client/cl_scrn.c` + `game/g_spawn.c` sprites)
/// - Quake 3 Arena (`gfx/2d/numbers/*_32b.tga`, `icons/*.tga`, `gfx/2d/select.tga`, `models/players/*/icon_default.tga`, exact `cgame/cg_draw.c` sprites)
#[derive(Clone, Debug, Default)]
pub struct NativeHudAssets {
    // Quake 1 (`gfx.wad`)
    pub q1_sbar: Option<HudIcon>,
    pub q1_ibar: Option<HudIcon>,
    pub q1_scorebar: Option<HudIcon>,
    pub q1_disc: Option<HudIcon>,
    pub q1_complete: Option<HudIcon>,
    pub q1_inter: Option<HudIcon>,
    pub q1_colon: Option<HudIcon>,
    pub q1_slash: Option<HudIcon>,
    pub q1_nums: [Option<HudIcon>; 11],
    pub q1_anums: [Option<HudIcon>; 11],
    pub q1_armor: [Option<HudIcon>; 3],
    pub q1_ammo: [Option<HudIcon>; 4],
    pub q1_faces: [Option<HudIcon>; 5],
    pub q1_faces_pain: [Option<HudIcon>; 5],
    pub q1_face_invis: Option<HudIcon>,
    pub q1_face_invuln: Option<HudIcon>,
    pub q1_face_invis_invuln: Option<HudIcon>,
    pub q1_face_quad: Option<HudIcon>,
    pub q1_items: [Option<HudIcon>; 6],
    pub q1_sigils: [Option<HudIcon>; 4],
    pub q1_weapons_owned: [Option<HudIcon>; 7],
    pub q1_weapons_active: [Option<HudIcon>; 7],
    pub q1_hip_weapons: [Option<HudIcon>; 3],
    /// Hipnotic `sbar.c` powerups: `[sb_wsuit, sb_eshld]`.
    pub q1_hip_items: [Option<HudIcon>; 2],
    /// Rogue `sbar.c` inventory backgrounds: `[r_invbar1, r_invbar2]`.
    pub q1_rogue_invbar: [Option<HudIcon>; 2],
    /// Rogue `sbar.c` alt weapons: `[r_lava, r_superlava, r_gren, r_multirock, r_plasma]`.
    pub q1_rogue_weapons: [Option<HudIcon>; 5],
    /// Rogue `sbar.c` powerups: `[r_shield1, r_agrav1]`.
    pub q1_rogue_items: [Option<HudIcon>; 2],
    pub q1_rogue_ammo: [Option<HudIcon>; 3],
    // Quake 2 (`pics/*.pcx`)
    pub q2_nums: [Option<HudIcon>; 11],
    pub q2_anums: [Option<HudIcon>; 11],
    pub q2_field3: Option<HudIcon>,
    pub q2_health: Option<HudIcon>,
    pub q2_armors: [Option<HudIcon>; 3],
    pub q2_powershield: Option<HudIcon>,
    pub q2_powerups: [Option<HudIcon>; 3],
    /// Extra Q2 Rerelease powerups: `[ir, double, quadfire, invisibility, rebreather, silencer]`.
    pub q2_extra_powerups: [Option<HudIcon>; 6],
    pub q2_crosshair: Option<HudIcon>,
    /// Q2 Official CTF (`g_ctf.c`): `[i_ctf1, i_ctf1d, i_ctf1t]` (base, dropped, taken).
    pub q2_ctf_team1: [Option<HudIcon>; 3],
    /// Q2 Official CTF (`g_ctf.c`): `[i_ctf2, i_ctf2d, i_ctf2t]` (base, dropped, taken).
    pub q2_ctf_team2: [Option<HudIcon>; 3],
    /// Q2 Official CTF joined-team highlight frame (`pics/i_ctfj.pcx`).
    pub q2_ctf_joined: Option<HudIcon>,
    /// Q2 Official CTF tech rune icons (`pics/tech1.pcx`..`pics/tech4.pcx`).
    pub q2_ctf_techs: [Option<HudIcon>; 4],
    // Quake 3 Arena (`gfx/2d/numbers/*_32b.tga`, `icons/*.tga`, `gfx/2d/*.tga`)
    pub q3_nums: [Option<HudIcon>; 11],
    pub q3_armor_yellow: Option<HudIcon>,
    pub q3_armor_red: Option<HudIcon>,
    pub q3_select: Option<HudIcon>,
    pub q3_noammo: Option<HudIcon>,
    pub q3_head: Option<HudIcon>,
    pub q3_flag_red: Option<HudIcon>,
    pub q3_flag_blue: Option<HudIcon>,
    /// Q3A flag state icons (`icons/iconf_red1..3.tga`, `icons/iconf_blu1..3.tga`, `icons/iconf_neutral1.tga`).
    pub q3_flags_red: [Option<HudIcon>; 3],
    pub q3_flags_blue: [Option<HudIcon>; 3],
    pub q3_flag_neutral: Option<HudIcon>,
    /// Q3A/TA holdable icons: `[teleporter, medkit, kamikaze, portal, invulnerability]`.
    pub q3_holdables: [Option<HudIcon>; 5],
    /// Team Arena persistent rune icons: `[scout, guard, doubler, ammo_regen]`.
    pub q3_ta_runes: [Option<HudIcon>; 4],
    pub q3_crosshair: Option<HudIcon>,
    /// Q3A 10 crosshairs `gfx/2d/crosshaira..j.tga` (default index `4` = `crosshaire`).
    pub q3_crosshairs: [Option<HudIcon>; 10],
    /// Q3A active powerup icons: `[quad, battlesuit, haste, invis, regen, flight]`.
    pub q3_powerup_icons: [Option<HudIcon>; 6],
    /// Q3A medal icons (`menu/medals/medal_*.tga`): `[impressive, excellent, gauntlet, defend, assist, capture]`.
    pub q3_medals: [Option<HudIcon>; 6],
}

/// Session-scoped 2D overlay textures: white (ordinal 0), 8x8 fallback font (ordinal 1),
/// Quake Anthology artwork (`main-menu-background.png`), TrueType Montserrat/NotoSans fonts,
/// live 3D Character Turntable texture, and optional native HUD assets.
pub struct OverlayAssets {
    pub font_image: Rc<RendererImage>,
    pub white_image: Rc<RendererImage>,
    /// 32x32 soft circular dot texture for sparks, blood drops, gibs, splashes, and trails.
    pub particle_dot_image: Rc<RendererImage>,
    /// 64x64 smooth radial glow texture for muzzle flashes, explosions, and energy cores.
    pub glow_sprite_image: Rc<RendererImage>,
    /// 64x64 soft cloudy wisp texture for rocket/grenade smoke trails and dust puffs.
    pub smoke_puff_image: Rc<RendererImage>,
    /// 64x64 soft ragged circular decal for bullet holes and explosion scorch marks.
    pub decal_mark_image: Rc<RendererImage>,
    /// 64x64 organic crimson splatter texture for gib/impact blood marks (never a flat square!).
    pub blood_splat_image: Rc<RendererImage>,
    pub art: Option<MenuArtTextures>,
    pub fonts: MenuFonts,
    pub turntable: Option<CharacterTurntable>,
}

impl OverlayAssets {
    #[cfg(test)]
    pub fn create(images: &Rc<SceneImageRegistry>) -> Result<Self, String> {
        Self::create_with_catalog(images, None, false)
    }

    pub fn create_with_catalog(
        images: &Rc<SceneImageRegistry>,
        catalog: Option<&quake_content::catalog_index::SyncInstalledCatalog>,
        load_art: bool,
    ) -> Result<Self, String> {
        let white = images.register(
            "*overlay-white",
            rgba_image(ImageLevel {
                width: 1,
                height: 1,
                pixels: vec![255, 255, 255, 255],
            }),
            TextureSampling {
                filter: TextureFilter::Nearest,
                wrap_repeat: false,
            },
            None,
        )?;
        let font_pixels = build_font_atlas_rgba();
        let font = images.register(
            "*overlay-font",
            rgba_image(ImageLevel {
                width: ATLAS_W,
                height: ATLAS_H,
                pixels: font_pixels,
            }),
            TextureSampling {
                filter: TextureFilter::Nearest,
                wrap_repeat: false,
            },
            None,
        )?;
        let particle_dot = images.register(
            "*fx-particle-dot",
            rgba_image(ImageLevel {
                width: 32,
                height: 32,
                pixels: build_particle_dot_rgba(32),
            }),
            TextureSampling {
                filter: TextureFilter::Linear,
                wrap_repeat: false,
            },
            None,
        )?;
        let glow_sprite = images.register(
            "*fx-glow-sprite",
            rgba_image(ImageLevel {
                width: 64,
                height: 64,
                pixels: build_glow_sprite_rgba(64),
            }),
            TextureSampling {
                filter: TextureFilter::Linear,
                wrap_repeat: false,
            },
            None,
        )?;
        let smoke_puff = images.register(
            "*fx-smoke-puff",
            rgba_image(ImageLevel {
                width: 64,
                height: 64,
                pixels: build_smoke_puff_rgba(64),
            }),
            TextureSampling {
                filter: TextureFilter::Linear,
                wrap_repeat: false,
            },
            None,
        )?;
        let decal_mark = images.register(
            "*fx-decal-mark",
            rgba_image(ImageLevel {
                width: 64,
                height: 64,
                pixels: build_decal_mark_rgba(64),
            }),
            TextureSampling {
                filter: TextureFilter::Linear,
                wrap_repeat: false,
            },
            None,
        )?;
        let blood_splat = images.register(
            "*fx-blood-splat",
            rgba_image(ImageLevel {
                width: 64,
                height: 64,
                pixels: build_blood_splat_rgba(64),
            }),
            TextureSampling {
                filter: TextureFilter::Linear,
                wrap_repeat: false,
            },
            None,
        )?;
        let art = if load_art {
            load_menu_art_textures(images).ok()
        } else {
            None
        };
        let fonts = load_menu_fonts(images, catalog);
        let turntable = if load_art {
            CharacterTurntable::new(images).ok()
        } else {
            None
        };
        Ok(Self {
            font_image: Rc::new(RendererImage {
                ordinal: font.ordinal as u32,
            }),
            white_image: Rc::new(RendererImage {
                ordinal: white.ordinal as u32,
            }),
            particle_dot_image: Rc::new(RendererImage {
                ordinal: particle_dot.ordinal as u32,
            }),
            glow_sprite_image: Rc::new(RendererImage {
                ordinal: glow_sprite.ordinal as u32,
            }),
            smoke_puff_image: Rc::new(RendererImage {
                ordinal: smoke_puff.ordinal as u32,
            }),
            decal_mark_image: Rc::new(RendererImage {
                ordinal: decal_mark.ordinal as u32,
            }),
            blood_splat_image: Rc::new(RendererImage {
                ordinal: blood_splat.ordinal as u32,
            }),
            art,
            fonts,
            turntable,
        })
    }
}

/// 32x32 soft circular dot sprite (`GLQuake` `R_InitParticleTexture` / Q2 particle style).
fn build_particle_dot_rgba(size: usize) -> Vec<u8> {
    let mut px = vec![0u8; size * size * 4];
    let half = (size as f32 - 1.0) * 0.5;
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 - half) / half;
            let dy = (y as f32 - half) / half;
            let r2 = dx * dx + dy * dy;
            let a = if r2 >= 1.0 {
                0.0
            } else {
                let fall = 1.0 - r2;
                fall * fall
            };
            let idx = (y * size + x) * 4;
            px[idx] = 255;
            px[idx + 1] = 255;
            px[idx + 2] = 255;
            px[idx + 3] = (a * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
    px
}

/// 64x64 smooth radial energy/fireball/muzzle-flash glow with hot white core fading to 0 at edges.
fn build_glow_sprite_rgba(size: usize) -> Vec<u8> {
    let mut px = vec![0u8; size * size * 4];
    let half = (size as f32 - 1.0) * 0.5;
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 - half) / half;
            let dy = (y as f32 - half) / half;
            let r2 = dx * dx + dy * dy;
            let a = if r2 >= 1.0 {
                0.0
            } else {
                let edge = 1.0 - r2;
                ((-r2 * 4.2).exp() * edge).clamp(0.0, 1.0)
            };
            let idx = (y * size + x) * 4;
            px[idx] = 255;
            px[idx + 1] = 255;
            px[idx + 2] = 255;
            px[idx + 3] = (a * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
    px
}

/// 64x64 soft cloudy smoke wisp with gentle organic edge variation fading smoothly to transparent.
fn build_smoke_puff_rgba(size: usize) -> Vec<u8> {
    let mut px = vec![0u8; size * size * 4];
    let half = (size as f32 - 1.0) * 0.5;
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 - half) / half;
            let dy = (y as f32 - half) / half;
            let r = (dx * dx + dy * dy).sqrt();
            let ang = dy.atan2(dx);
            let wobble = 0.14 * (ang * 3.0 + 0.5).sin() + 0.08 * (ang * 5.0 - 1.2).cos();
            let nr = (r / (0.86 + wobble)).clamp(0.0, 1.0);
            let a = if nr >= 1.0 {
                0.0
            } else {
                let s = 1.0 - nr * nr;
                s * s * 0.85
            };
            let idx = (y * size + x) * 4;
            px[idx] = 255;
            px[idx + 1] = 255;
            px[idx + 2] = 255;
            px[idx + 3] = (a * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
    px
}

/// 64x64 soft ragged circular scorch/bullet-hole decal fading cleanly to 0 at perimeter.
fn build_decal_mark_rgba(size: usize) -> Vec<u8> {
    let mut px = vec![0u8; size * size * 4];
    let half = (size as f32 - 1.0) * 0.5;
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 - half) / half;
            let dy = (y as f32 - half) / half;
            let r = (dx * dx + dy * dy).sqrt();
            let ang = dy.atan2(dx);
            let edge = 0.82 + 0.11 * (ang * 5.0).sin() + 0.07 * (ang * 9.0 + 0.8).cos();
            let nr = (r / edge).clamp(0.0, 1.0);
            let a = if nr >= 1.0 {
                0.0
            } else {
                let s = 1.0 - nr;
                (s * s * 1.4).min(1.0)
            };
            let idx = (y * size + x) * 4;
            px[idx] = 255;
            px[idx + 1] = 255;
            px[idx + 2] = 255;
            px[idx + 3] = (a * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
    px
}

/// 64x64 organic blood splatter with central ragged pool + small satellite droplets.
fn build_blood_splat_rgba(size: usize) -> Vec<u8> {
    let mut px = vec![0u8; size * size * 4];
    let half = (size as f32 - 1.0) * 0.5;
    let drops: [(f32, f32, f32); 6] = [
        (0.0, 0.0, 0.48),
        (0.42, 0.25, 0.18),
        (-0.38, 0.30, 0.15),
        (0.28, -0.44, 0.14),
        (-0.46, -0.22, 0.16),
        (0.55, -0.10, 0.10),
    ];
    for y in 0..size {
        for x in 0..size {
            let nx = (x as f32 - half) / half;
            let ny = (y as f32 - half) / half;
            let mut a = 0.0f32;
            for &(cx, cy, rad) in &drops {
                let dx = nx - cx;
                let dy = ny - cy;
                let d = (dx * dx + dy * dy).sqrt();
                let ang = dy.atan2(dx);
                let r_eff = rad * (1.0 + 0.18 * (ang * 4.0 + cx * 7.0).sin());
                if d < r_eff {
                    let t = 1.0 - d / r_eff;
                    a = a.max((t * 2.2).min(1.0));
                }
            }
            let idx = (y * size + x) * 4;
            px[idx] = 255;
            px[idx + 1] = 255;
            px[idx + 2] = 255;
            px[idx + 3] = (a * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
    px
}

/// Native HUD icon texture + intrinsic pixel dimensions & aspect ratio (`width / height`).
#[derive(Clone, Debug)]
pub struct HudIcon {
    pub image: Rc<RendererImage>,
    pub width: u32,
    pub height: u32,
    pub aspect: f32,
}

/// Native 16x16 bitmap charset (`conchars` from Q1 `gfx.wad`, Q2 `pics/conchars.pcx`,
/// or Q3 `gfx/2d/bigchars.tga`), matching TS `classicCharset`.
#[derive(Clone, Debug)]
pub struct HudBitmapFont {
    pub image: Rc<RendererImage>,
    /// Q3 `bigchars` is white and tinted by vertex color; Q1/Q2 `conchars` has baked palette colors.
    pub tinted: bool,
}

/// Ordered 2D batch builder with software scissor clipping (identical on GL and CPU),
/// arbitrary texture draws, cover-fit backdrops, and TS-accurate TrueType typography.
pub struct OverlayBuilder {
    width: f32,
    height: f32,
    white_image: Rc<RendererImage>,
    fallback_font: Rc<RendererImage>,
    clip: Option<UiRect>,
    runs: Vec<(Rc<RendererImage>, Vec<RenderVertex>, Vec<u32>)>,
}

impl OverlayBuilder {
    pub fn new(width: usize, height: usize, assets: &OverlayAssets) -> Self {
        Self {
            width: width.max(1) as f32,
            height: height.max(1) as f32,
            white_image: assets.white_image.clone(),
            fallback_font: assets.font_image.clone(),
            clip: None,
            runs: Vec::new(),
        }
    }

    pub fn set_clip(&mut self, rect: UiRect) {
        self.clip = Some(rect);
    }

    pub fn clear_clip(&mut self) {
        self.clip = None;
    }

    fn to_ndc(&self, x: f32, y: f32) -> (f32, f32) {
        let nx = (x / self.width) * 2.0 - 1.0;
        let ny = 1.0 - (y / self.height) * 2.0;
        (nx, ny)
    }

    #[allow(clippy::too_many_arguments)]
    fn push_quad(
        &mut self,
        image: &Rc<RendererImage>,
        mut x: f32,
        mut y: f32,
        mut w: f32,
        mut h: f32,
        mut u0: f32,
        mut v0: f32,
        mut u1: f32,
        mut v1: f32,
        color: [f32; 4],
    ) {
        if w <= 0.0 || h <= 0.0 || color[3] <= 0.001 {
            return;
        }
        // Software scissor clip (clamps position and linearly interpolates UVs).
        if let Some(clip) = self.clip {
            let x_end = x + w;
            let y_end = y + h;
            let cx0 = clip.x;
            let cy0 = clip.y;
            let cx1 = clip.x + clip.width;
            let cy1 = clip.y + clip.height;
            let nx0 = x.max(cx0);
            let ny0 = y.max(cy0);
            let nx1 = x_end.min(cx1);
            let ny1 = y_end.min(cy1);
            if nx1 <= nx0 || ny1 <= ny0 {
                return;
            }
            let du = u1 - u0;
            let dv = v1 - v0;
            let nu0 = u0 + ((nx0 - x) / w) * du;
            let nu1 = u0 + ((nx1 - x) / w) * du;
            let nv0 = v0 + ((ny0 - y) / h) * dv;
            let nv1 = v0 + ((ny1 - y) / h) * dv;
            x = nx0;
            y = ny0;
            w = nx1 - nx0;
            h = ny1 - ny0;
            u0 = nu0;
            u1 = nu1;
            v0 = nv0;
            v1 = nv1;
        }

        let need_new = match self.runs.last() {
            Some((last_img, _, _)) => last_img.ordinal != image.ordinal,
            None => true,
        };
        if need_new {
            self.runs.push((image.clone(), Vec::new(), Vec::new()));
        }
        let (x0, y0) = self.to_ndc(x, y);
        let (x1, y1) = self.to_ndc(x + w, y + h);
        let c = Vec4 {
            x: color[0],
            y: color[1],
            z: color[2],
            w: color[3],
        };
        let (_, verts, indices) = self.runs.last_mut().expect("run just ensured");
        let base = verts.len() as u32;
        verts.push(RenderVertex {
            position: Vec4 {
                x: x0,
                y: y0,
                z: 0.0,
                w: 1.0,
            },
            tex_coord: Vec2 { x: u0, y: v0 },
            color: c,
        });
        verts.push(RenderVertex {
            position: Vec4 {
                x: x1,
                y: y0,
                z: 0.0,
                w: 1.0,
            },
            tex_coord: Vec2 { x: u1, y: v0 },
            color: c,
        });
        verts.push(RenderVertex {
            position: Vec4 {
                x: x1,
                y: y1,
                z: 0.0,
                w: 1.0,
            },
            tex_coord: Vec2 { x: u1, y: v1 },
            color: c,
        });
        verts.push(RenderVertex {
            position: Vec4 {
                x: x0,
                y: y1,
                z: 0.0,
                w: 1.0,
            },
            tex_coord: Vec2 { x: u0, y: v1 },
            color: c,
        });
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        let img = self.white_image.clone();
        self.push_quad(&img, x, y, w, h, 0.0, 0.0, 1.0, 1.0, color);
    }

    pub fn draw_image(
        &mut self,
        image: &Rc<RendererImage>,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: [f32; 4],
    ) {
        self.push_quad(image, x, y, w, h, 0.0, 0.0, 1.0, 1.0, color);
    }

    /// Cover-crop an image into `(x, y, w, h)` matching TS `menuBackdrop`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_image_cover(
        &mut self,
        image: &Rc<RendererImage>,
        img_w: u32,
        img_h: u32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: [f32; 4],
    ) {
        let ratio = w / h.max(1.0);
        let art_ratio = img_w as f32 / img_h.max(1) as f32;
        let crop_x = if ratio < art_ratio {
            (1.0 - ratio / art_ratio) * 0.5
        } else {
            0.0
        };
        let crop_y = if ratio > art_ratio {
            (1.0 - art_ratio / ratio) * 0.5
        } else {
            0.0
        };
        self.push_quad(
            image,
            x,
            y,
            w,
            h,
            crop_x,
            crop_y,
            1.0 - crop_x,
            1.0 - crop_y,
            color,
        );
    }

    /// Measure text width using TS `layoutText` semantics: `lineHeight = 8 * scale`,
    /// normalized by `font.line_height`!
    pub fn measure_text_ts(font: Option<&ProportionalFont>, scale: f32, text: &str) -> f32 {
        let line_h = 8.0 * scale;
        if let Some(f) = font {
            f.measure(text, line_h)
        } else {
            text.chars().count() as f32 * (line_h * 0.72)
        }
    }

    pub fn measure_text(font: Option<&ProportionalFont>, target_px: f32, text: &str) -> f32 {
        if let Some(f) = font {
            f.measure(text, target_px)
        } else {
            text.chars().count() as f32 * (target_px * 0.72)
        }
    }

    /// Draw text with exact TS `layoutText` normalization (`scale = line_px / font.line_height`).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_ts(
        &mut self,
        font: Option<&ProportionalFont>,
        x: f32,
        y: f32,
        line_px: f32,
        color: [f32; 4],
        shadow: bool,
        text: &str,
    ) {
        if shadow {
            let off = (line_px * 0.08).clamp(1.0, 3.0);
            self.draw_text_normalized(
                font,
                x + off,
                y + off,
                line_px,
                [0.0, 0.0, 0.0, color[3] * 0.75],
                text,
            );
        }
        self.draw_text_normalized(font, x, y, line_px, color, text);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &mut self,
        font: Option<&ProportionalFont>,
        x: f32,
        y: f32,
        target_px: f32,
        color: [f32; 4],
        shadow: bool,
        text: &str,
    ) {
        self.draw_text_ts(font, x, y, target_px, color, shadow, text);
    }

    fn draw_text_normalized(
        &mut self,
        font: Option<&ProportionalFont>,
        x: f32,
        y: f32,
        line_px: f32,
        color: [f32; 4],
        text: &str,
    ) {
        if let Some(f) = font {
            let scale = line_px / f.line_height.max(1.0);
            let space_w = f
                .glyphs
                .get(&(b' ' as u32))
                .map(|g| g.w as f32)
                .unwrap_or(f.line_height * 0.28);
            let mut cursor_x = x;
            let mut cursor_y = y;
            for ch in text.chars() {
                if ch == '\r' {
                    continue;
                }
                if ch == '\n' {
                    cursor_x = x;
                    cursor_y += line_px * 1.2;
                    continue;
                }
                let cp = ch as u32;
                if ch == ' ' {
                    cursor_x += space_w * scale;
                    continue;
                }
                if let Some(g) = f.glyphs.get(&cp).or_else(|| f.glyphs.get(&(b'?' as u32))) {
                    let gw = g.w as f32 * scale;
                    let gh = g.h as f32 * scale;
                    let u0 = g.x as f32 / f.atlas_w;
                    let v0 = g.y as f32 / f.atlas_h;
                    let u1 = (g.x + g.w) as f32 / f.atlas_w;
                    let v1 = (g.y + g.h) as f32 / f.atlas_h;
                    self.push_quad(&f.image, cursor_x, cursor_y, gw, gh, u0, v0, u1, v1, color);
                    cursor_x += gw;
                } else {
                    cursor_x += space_w * scale;
                }
            }
            return;
        }
        // Fallback 8x8 bitmap font.
        let cell_h = line_px.max(8.0);
        let cell_w = cell_h * 0.72;
        let font_img = self.fallback_font.clone();
        let mut cursor_x = x;
        let mut cursor_y = y;
        for ch in text.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' {
                cursor_x = x;
                cursor_y += cell_h * 1.2;
                continue;
            }
            let code = if (32..=127).contains(&(ch as u32)) {
                ch as u8
            } else {
                b'?'
            };
            if code != b' ' {
                let idx = (code - 32) as usize;
                let col = idx % ATLAS_COLS;
                let row = idx / ATLAS_COLS;
                let u0 = (col * GLYPH_W) as f32 / ATLAS_W as f32;
                let v0 = (row * GLYPH_H) as f32 / ATLAS_H as f32;
                let u1 = ((col + 1) * GLYPH_W) as f32 / ATLAS_W as f32;
                let v1 = ((row + 1) * GLYPH_H) as f32 / ATLAS_H as f32;
                self.push_quad(
                    &font_img, cursor_x, cursor_y, cell_w, cell_h, u0, v0, u1, v1, color,
                );
            }
            cursor_x += cell_w;
        }
    }

    /// Draw a string using a game-native 16x16 `conchars`/`bigchars` bitmap font
    /// (matching TS `classicCharset`: 8x8 virtual cells scaled by `scale`).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_conchars_text(
        &mut self,
        font: &HudBitmapFont,
        x: f32,
        y: f32,
        char_size: f32,
        color: [f32; 4],
        shadow: bool,
        text: &str,
    ) {
        let cell = char_size.max(4.0);
        let draw_pass = |this: &mut Self, ox: f32, oy: f32, col: [f32; 4]| {
            let mut cx = ox;
            let mut cy = oy;
            for ch in text.chars() {
                if ch == '\r' {
                    continue;
                }
                if ch == '\n' {
                    cx = ox;
                    cy += cell * 1.25;
                    continue;
                }
                let code = match ch {
                    '—' | '–' => b'-',
                    c if (c as u32) < 256 => c as u8,
                    _ => b'?',
                };
                if code != b' ' {
                    let col_i = (code & 15) as f32;
                    let row_i = (code >> 4) as f32;
                    let u0 = col_i / 16.0;
                    let v0 = row_i / 16.0;
                    let u1 = (col_i + 1.0) / 16.0;
                    let v1 = (row_i + 1.0) / 16.0;
                    this.push_quad(&font.image, cx, cy, cell, cell, u0, v0, u1, v1, col);
                }
                cx += cell;
            }
        };
        if shadow {
            let off = (cell * 0.1).clamp(1.0, 2.5);
            draw_pass(self, x + off, y + off, [0.0, 0.0, 0.0, color[3] * 0.75]);
        }
        let tint = if font.tinted {
            color
        } else {
            // Preserve baked Q1/Q2 palette color unless explicitly tinted for warning (red/amber).
            if color[1] < 0.85 || color[2] < 0.85 {
                color
            } else {
                [1.0, 1.0, 1.0, color[3]]
            }
        };
        draw_pass(self, x, y, tint);
    }

    /// Draw a single raw glyph code (0..=255) from a 16x16 `conchars`/`bigchars` sheet.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_conchars_glyph(
        &mut self,
        font: &HudBitmapFont,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        code: u8,
        color: [f32; 4],
    ) {
        let col_i = (code & 15) as f32;
        let row_i = (code >> 4) as f32;
        let u0 = col_i / 16.0;
        let v0 = row_i / 16.0;
        let u1 = (col_i + 1.0) / 16.0;
        let v1 = (row_i + 1.0) / 16.0;
        self.push_quad(&font.image, x, y, w, h, u0, v0, u1, v1, color);
    }

    pub fn build(self) -> Vec<DrawBatch> {
        let state = RenderState {
            blend_source: BlendFactor::SrcAlpha,
            blend_destination: BlendFactor::OneMinusSrcAlpha,
            depth_test: DepthTest::Always,
            depth_write: false,
            alpha_test: AlphaTest::None,
            cull: CullMode::None,
            depth_range: [0.0, 1.0],
            polygon_offset: None,
        };
        self.runs
            .into_iter()
            .filter(|(_, _, indices)| !indices.is_empty())
            .map(|(image, vertices, indices)| DrawBatch {
                space: BatchSpace::Clip,
                primitive: Rc::new(BatchPrimitive::Triangles),
                indices,
                state,
                texture: Rc::new(TextureBinding::BindImage { image }),
                texturing: BatchTexturing::Single { vertices },
                lighting: BatchLighting::Vertex,
                fog: None,
                texture_effect: None,
            })
            .collect()
    }
}

/// Explicit top-level UI mode (mutually exclusive: never Menu + Console at once).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiMode {
    Gameplay,
    Menu,
    Console,
}

/// Live HUD status snapshot passed from gameplay into the overlay renderer.
#[derive(Clone, Debug)]
pub struct HudStats<'a> {
    pub in_game: bool,
    pub product: &'a str,
    pub map: &'a str,
    pub renderer_label: &'a str,
    pub fps: f32,
    pub health: i32,
    pub armor: i32,
    pub ammo: Option<i32>,
    pub ammo_warning: Option<&'a str>,
    pub kills: i32,
    pub total_enemies: i32,
    pub weapon: &'a str,
    pub weapon_slot: usize,
    pub weapon_count: usize,
    pub damage_flash: f32,
    pub pickup_flash: f32,
    pub hit_marker: f32,
    pub quad_timer: f32,
    pub invuln_timer: f32,
    pub invis_timer: f32,
    pub suit_timer: f32,
    pub hud_font: Option<&'a HudBitmapFont>,
    pub weapon_icon: Option<&'a HudIcon>,
    pub ammo_icon: Option<&'a HudIcon>,
    pub native_hud: Option<&'a NativeHudAssets>,
    pub weapon_icons: Option<&'a std::collections::HashMap<String, HudIcon>>,
    pub ammo_pools: [i32; 4],
    pub armor_type: f32,
    pub secrets_found: i32,
    pub total_secrets: i32,
    pub level_time: f32,
    pub firing: bool,
    pub remote_peers: usize,
    pub noclip: bool,
    pub god: bool,
}

fn fit_ui(width: f32, height: f32) -> (f32, f32, f32) {
    let scale = (width / 640.0).min(height / 480.0).max(0.5);
    let ox = (width - 640.0 * scale) * 0.5;
    let oy = (height - 480.0 * scale) * 0.5;
    (scale, ox, oy)
}

/// One player or bot row in the `Tab` scoreboard overlay.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScoreboardRow {
    pub name: String,
    pub frags: i32,
    pub deaths: i32,
    pub ping_ms: u32,
    /// `Some(0)` = Red team, `Some(1)` = Blue team, `None` = FFA / Solo.
    pub team: Option<u8>,
    pub is_local: bool,
}

/// End-of-level intermission summary card state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IntermissionState {
    pub map: String,
    pub next_map: String,
    pub kills: i32,
    pub total_kills: i32,
    pub secrets: i32,
    pub total_secrets: i32,
    pub elapsed_secs: f32,
    pub par_secs: f32,
}

/// Live compact profiler stats (`F3` overlay).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfilerStats {
    pub fps: f32,
    pub frame_ms: f32,
    pub gp_ms: f32,
    pub vis_ms: f32,
    pub draw_ms: f32,
    pub batches: usize,
    pub tris: usize,
    pub entities: usize,
    pub tick_hz: f32,
    pub renderer: String,
}

/// Extended runtime HUD, accessibility, scoreboard, weapon wheel, intermission, finale,
/// and profiler state stored directly on `OverlayUiState`.
#[derive(Clone, Debug)]
pub struct ExtendedHudState {
    pub map_family: GameFamily,
    /// Player character family driving HUD layout, statusbar sprites, crosshair, and screen blends.
    /// Defaults to `None` (falling back to `map_family` via `effective_hud_family()`).
    pub hud_family: Option<GameFamily>,
    pub weapon_family: GameFamily,
    /// True only when running a Rerelease product (gates Rerelease HUD indicators off in Classic!).
    pub is_rerelease: bool,
    pub hud_style: String, // "native" | "compact" | "minimal"
    pub hud_scale: f32,
    pub dpi_scale: f32,
    pub keys_mask: u32,
    pub q1_sigils: u8,
    pub power_shield_active: bool,
    pub q3_medal: Option<String>,
    pub haste_timer: f32,
    pub regen_timer: f32,
    pub flight_timer: f32,
    pub air_remaining: f32,
    pub red_score: i32,
    pub blue_score: i32,
    pub carrying_flag: Option<u8>,
    pub horde_wave: u32,
    pub horde_enemies_remaining: u32,
    pub horde_countdown: f32,
    pub match_mode: String,
    pub match_rules: String,
    pub owned_weapons_mask: u32,
    pub weapon_names: Vec<String>,
    pub weapon_ammo: Vec<Option<i32>>,
    pub weapon_max_ammo: Vec<Option<i32>>,
    pub damage_indicators: Vec<(f32, f32)>, // (relative angle deg, alpha)
    pub captions: Vec<(String, f32)>,       // (subtitle text, alpha)
    pub scoreboard_open: bool,
    pub scoreboard_rows: Vec<ScoreboardRow>,
    pub weapon_wheel_open: bool,
    pub weapon_wheel_selection: Option<usize>,
    pub intermission: Option<IntermissionState>,
    pub finale_text: Option<(String, f32)>, // (episode end text, typewriter elapsed secs)
    pub profiler_open: bool,
    pub profiler: ProfilerStats,
    pub crosshair_style: String,
    pub crosshair_color: String,
    pub colorblind_mode: String,
    pub captions_enabled: bool,
    // Q2 Rerelease HUD state (`cg_screen.cpp`)
    /// `STAT_FLASHES` bitmask: bit 1 = health, bit 2 = armor, bit 4 = ammo.
    pub q2_stat_flashes: u8,
    pub q2_health_flash_timer: f32,
    pub q2_armor_flash_timer: f32,
    pub q2_ammo_flash_timer: f32,
    pub q2_ir_timer: f32,
    pub q2_double_timer: f32,
    pub q2_quadfire_timer: f32,
    pub q2_rebreather_timer: f32,
    pub q2_silencer_shots: i32,
    /// `CONFIG_HEALTH_BAR_NAME` + up to 2 boss health bars (`0.0..=1.0`) for `target_healthbar`.
    pub q2_health_bar_name: Option<String>,
    pub q2_health_bar_names: [Option<String>; 2],
    pub q2_health_bars: [Option<f32>; 2],
    /// Q2 Rerelease drowning dark screen edge vignette intensity (`0.0..=0.75`, `rerelease/p_view.cpp:656-666`).
    pub q2_drowning_vignette: f32,
    /// `CONFIG_STORY` centered narrative text overlay.
    pub q2_story_text: Option<String>,
    /// 19-row Q2 `CG_DrawInventory` overlay state.
    pub q2_inventory_open: bool,
    pub q2_inventory_items: Vec<(String, i32)>,
    pub q2_inventory_selected: usize,
    /// Q2 Rerelease typewriter centerprint (`scr_printspeed = 0.04`s/char, `scr_centertime = 5.0`s).
    pub centerprint_text: Option<String>,
    pub centerprint_elapsed: f32,
    pub centerprint_instant: bool,
    // Q2 Official CTF HUD state (`g_ctf.c` `ctf_statusbar`)
    /// `0` = none/spectator, `1` = Red (`CTF_TEAM1`), `2` = Blue (`CTF_TEAM2`).
    pub q2_ctf_team: u8,
    /// Flag state: `0` = at base, `1` = dropped, `2` = taken.
    pub q2_ctf_red_flag_state: u8,
    pub q2_ctf_blue_flag_state: u8,
    /// Held CTF tech index `0..=3` (`tech1`..`tech4`).
    pub q2_ctf_tech: Option<u8>,
    /// Crosshair target player name (`STAT_CTF_ID_VIEW`).
    pub q2_ctf_id_view: Option<String>,
    /// Match status/clock string (`STAT_CTF_MATCH`).
    pub q2_ctf_match_clock: Option<String>,
    // Q3A/TA HUD state (`cg_draw.c`, `cg_weapons.c`)
    /// Explicit remaining time for Q3 `CG_DrawWeaponSelect` (`WEAPON_SELECT_TIME = 1.4s`).
    pub q3_weapon_select_timer: f32,
    /// Selected Q3 crosshair index `0..10` (`crosshaira..j`, default `4` = `crosshaire`).
    pub q3_crosshair_index: usize,
    /// Q3 `cg_crosshairHealth`: tint crosshair by `CG_ColorForHealth` (default `true`).
    pub q3_crosshair_health: bool,
    /// Remaining seconds of Q3 `ITEM_BLOB_TIME` (`0.2s`) crosshair pickup pulse.
    pub q3_pickup_pulse_timer: f32,
    /// Match capture limit shown in Q3 CTF scorebox (default `8`).
    pub capture_limit: i32,
    /// Match frag limit shown in Q3 FFA scorebox (`0` falls back to `total_enemies.max(5)`).
    pub frag_limit: i32,
    /// Q3 medal stack count & remaining display timer (`REWARD_TIME = 3.0s`).
    pub q3_medal_count: u32,
    pub q3_medal_timer: f32,
    // Q1/QW `WinQuake/view.c` exact cshifts
    /// Damage cshift RGB (`armor > blood` -> `{200,100,100}`, `armor > 0` -> `{220,50,50}`, else `{255,0,0}`).
    pub q1_damage_cshift_rgb: [f32; 3],
    /// Damage cshift percent (`0..=150`, decays `150/s`).
    pub q1_damage_cshift_percent: f32,
    /// Bonus pickup flash percent (`50`, decays `100/s`, color `{215, 186, 69}`).
    pub q1_bonus_cshift_percent: f32,
    /// Optional Q1 eye-liquid cshift RGBA when rendered via overlay.
    pub q1_eye_liquid_cshift: Option<[f32; 4]>,
    /// Q1 `sbar.c` expansion variant (`Standard`, `Hipnotic`, `Rogue`).
    pub q1_sbar_variant: quake_core::seats_fx_hud::Q1SbarVariant,
    /// Hipnotic Wetsuit & Empathy Shield active timers.
    pub q1_hip_wetsuit_timer: f32,
    pub q1_hip_empathy_timer: f32,
    /// Rogue Power Shield & Anti-Grav Belt active timers + alt ammo `[lava_nails, multi_rockets, plasma]`.
    pub q1_rogue_shield_timer: f32,
    pub q1_rogue_antigrav_timer: f32,
    pub q1_rogue_alt_ammo: [i32; 3],
    /// Q1 `viewsize` (`<= 100`: full sbar+ibar, `110`: sbar only, `120`: hidden).
    pub q1_viewsize: i32,
    /// Optional Quake II `SCR_ExecuteLayoutString` override layout string.
    pub q2_layout_string: Option<String>,
    /// Team Arena Obelisk/Harvester HUD counters, holdable & persistent rune state.
    pub q3_ta_counters: quake_core::seats_fx_hud::Q3TeamArenaHudCounters,
    /// Q3 FFA 1st / 2nd place scores for two-box lower-right score widget.
    pub q3_ffa_leader_score: i32,
    pub q3_ffa_second_score: i32,
    /// Rerelease `target_poi` / compass label & bearing angle (only drawn when `is_rerelease`).
    pub rerelease_poi_label: Option<String>,
    pub rerelease_poi_angle_deg: Option<f32>,
}

impl ExtendedHudState {
    #[inline]
    pub fn effective_hud_family(&self) -> GameFamily {
        self.hud_family.unwrap_or(self.map_family)
    }
}

impl Default for ExtendedHudState {
    fn default() -> Self {
        Self {
            map_family: GameFamily::Q1,
            hud_family: None,
            weapon_family: GameFamily::Q1,
            is_rerelease: false,
            hud_style: "native".to_string(),
            hud_scale: 1.0,
            dpi_scale: 1.0,
            keys_mask: 0,
            q1_sigils: 0,
            power_shield_active: false,
            q3_medal: None,
            haste_timer: 0.0,
            regen_timer: 0.0,
            flight_timer: 0.0,
            air_remaining: 1.0,
            red_score: 0,
            blue_score: 0,
            carrying_flag: None,
            horde_wave: 0,
            horde_enemies_remaining: 0,
            horde_countdown: 0.0,
            match_mode: "singleplayer".to_string(),
            match_rules: "standard".to_string(),
            owned_weapons_mask: 0x03,
            weapon_names: Vec::new(),
            weapon_ammo: Vec::new(),
            weapon_max_ammo: Vec::new(),
            damage_indicators: Vec::new(),
            captions: Vec::new(),
            scoreboard_open: false,
            scoreboard_rows: Vec::new(),
            weapon_wheel_open: false,
            weapon_wheel_selection: None,
            intermission: None,
            finale_text: None,
            profiler_open: false,
            profiler: ProfilerStats::default(),
            crosshair_style: "classic".to_string(),
            crosshair_color: "white".to_string(),
            colorblind_mode: "standard".to_string(),
            captions_enabled: false,
            q2_stat_flashes: 0,
            q2_health_flash_timer: 0.0,
            q2_armor_flash_timer: 0.0,
            q2_ammo_flash_timer: 0.0,
            q2_ir_timer: 0.0,
            q2_double_timer: 0.0,
            q2_quadfire_timer: 0.0,
            q2_rebreather_timer: 0.0,
            q2_silencer_shots: 0,
            q2_health_bar_name: None,
            q2_health_bar_names: [None, None],
            q2_health_bars: [None, None],
            q2_drowning_vignette: 0.0,
            q2_story_text: None,
            q2_inventory_open: false,
            q2_inventory_items: Vec::new(),
            q2_inventory_selected: 0,
            centerprint_text: None,
            centerprint_elapsed: 0.0,
            centerprint_instant: false,
            q2_ctf_team: 0,
            q2_ctf_red_flag_state: 0,
            q2_ctf_blue_flag_state: 0,
            q2_ctf_tech: None,
            q2_ctf_id_view: None,
            q2_ctf_match_clock: None,
            q3_weapon_select_timer: 0.0,
            q3_crosshair_index: 4, // Q3 default `cg_drawCrosshair 4` -> `crosshaire.tga`
            q3_crosshair_health: true,
            q3_pickup_pulse_timer: 0.0,
            capture_limit: 8,
            frag_limit: 0,
            q3_medal_count: 1,
            q3_medal_timer: 0.0,
            q1_damage_cshift_rgb: [1.0, 0.0, 0.0],
            q1_damage_cshift_percent: 0.0,
            q1_bonus_cshift_percent: 0.0,
            q1_eye_liquid_cshift: None,
            q1_sbar_variant: quake_core::seats_fx_hud::Q1SbarVariant::Standard,
            q1_hip_wetsuit_timer: 0.0,
            q1_hip_empathy_timer: 0.0,
            q1_rogue_shield_timer: 0.0,
            q1_rogue_antigrav_timer: 0.0,
            q1_rogue_alt_ammo: [0; 3],
            q1_viewsize: 100,
            q2_layout_string: None,
            q3_ta_counters: quake_core::seats_fx_hud::Q3TeamArenaHudCounters::default(),
            q3_ffa_leader_score: 0,
            q3_ffa_second_score: 0,
            rerelease_poi_label: None,
            rerelease_poi_angle_deg: None,
        }
    }
}

/// Exact `WinQuake/view.c:255-257` liquid cshift RGBA (`0..=1`):
/// - `Water`: `{130, 80, 50, 128}`
/// - `Slime`: `{0, 25, 5, 150}`
/// - `Lava`: `{255, 80, 0, 150}`
pub fn q1_liquid_cshift_rgba(liquid: crate::player_controller::LiquidKind) -> [f32; 4] {
    match liquid {
        crate::player_controller::LiquidKind::Water => {
            [130.0 / 255.0, 80.0 / 255.0, 50.0 / 255.0, 128.0 / 255.0]
        }
        crate::player_controller::LiquidKind::Slime => {
            [0.0, 25.0 / 255.0, 5.0 / 255.0, 150.0 / 255.0]
        }
        crate::player_controller::LiquidKind::Lava => [1.0, 80.0 / 255.0, 0.0, 150.0 / 255.0],
        crate::player_controller::LiquidKind::None => [0.0; 4],
    }
}

/// Exact `GLQuake` `V_CalcBlend` (`WinQuake/view.c:470-505`) compositing multiple `(rgb_0_1, percent_0_255)` cshifts.
pub fn q1_calc_blend(cshifts: &[([f32; 3], f32)]) -> [f32; 4] {
    let mut r = 0.0f32;
    let mut g = 0.0f32;
    let mut b = 0.0f32;
    let mut a = 0.0f32;
    for &(rgb, percent) in cshifts {
        let a2 = (percent / 255.0).clamp(0.0, 1.0);
        if a2 <= 1e-4 {
            continue;
        }
        a = a + a2 * (1.0 - a);
        let weight = a2 / a;
        r = r * (1.0 - weight) + rgb[0] * weight;
        g = g * (1.0 - weight) + rgb[1] * weight;
        b = b * (1.0 - weight) + rgb[2] * weight;
    }
    [
        r.clamp(0.0, 1.0),
        g.clamp(0.0, 1.0),
        b.clamp(0.0, 1.0),
        a.clamp(0.0, 1.0),
    ]
}

/// Exact Q3A `CG_GetColorForHealth` (`code/cgame/cg_drawtools.c:384-420`, `ARMOR_PROTECTION = 0.66`).
pub fn q3_color_for_health(health: i32, armor: i32) -> [f32; 4] {
    if health <= 0 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    const ARMOR_PROTECTION: f32 = 0.66;
    let max_count = (health as f32 * ARMOR_PROTECTION / (1.0 - ARMOR_PROTECTION)) as i32;
    let effective_hp = health + armor.max(0).min(max_count);
    let b = if effective_hp >= 100 {
        1.0
    } else if effective_hp < 66 {
        0.0
    } else {
        (effective_hp - 66) as f32 / 33.0
    };
    let g = if effective_hp > 60 {
        1.0
    } else if effective_hp < 30 {
        0.0
    } else {
        (effective_hp - 30) as f32 / 30.0
    };
    [1.0, g.clamp(0.0, 1.0), b.clamp(0.0, 1.0), 1.0]
}

/// Exact Q2 Rerelease typewriter centerprint character reveal count (`scr_printspeed = 0.04`s/char,
/// `scr_centertime = 5.0`s after reveal finishes). Returns `None` once expired.
pub fn q2_typewriter_visible_chars(text: &str, elapsed: f32, instant: bool) -> Option<usize> {
    const PRINT_SPEED: f32 = 0.04;
    const CENTER_TIME: f32 = 5.0;
    let total = text.chars().count();
    if total == 0 || elapsed < 0.0 {
        return None;
    }
    if instant {
        return if elapsed <= CENTER_TIME {
            Some(total)
        } else {
            None
        };
    }
    let reveal_duration = total as f32 * PRINT_SPEED;
    if elapsed > reveal_duration + CENTER_TIME {
        return None;
    }
    let shown = ((elapsed / PRINT_SPEED).floor() as usize).clamp(1, total);
    Some(shown)
}

/// Pick the radial weapon wheel sector from cursor/stick offset `(dx, dy)` relative to center.
/// Sector `0` is centered at 12 o'clock (`dx = 0, dy < 0`) and advances clockwise.
/// Returns `None` inside the center deadzone (`r < 12.0`) or when `count == 0`.
pub fn pick_weapon_wheel_sector(dx: f32, dy: f32, count: usize) -> Option<usize> {
    if count == 0 || dx.hypot(dy) < 12.0 {
        return None;
    }
    let angle = (dy.atan2(dx) + std::f32::consts::FRAC_PI_2).rem_euclid(std::f32::consts::TAU);
    let sector = ((angle / std::f32::consts::TAU) * count as f32 + 0.5).floor() as usize;
    Some(sector % count)
}

/// Console command & cvar catalog `(name, syntax_hint)` used for tab completion and live hints.
const CONSOLE_CATALOG: &[(&str, &str)] = &[
    ("help", "help - list available console commands"),
    (
        "map",
        "map <mapname> - load a BSP map in the current product",
    ),
    (
        "game",
        "game <product> [map] - switch active game/expansion and load map",
    ),
    (
        "mapgame",
        "mapgame <product> [map] - mix map source product while keeping weapons",
    ),
    (
        "weapons",
        "weapons <q1|q2|q3|product> - swap active weapon arsenal",
    ),
    (
        "character",
        "character <q1|q2|q3|product> [model] - swap player character and HUD family",
    ),
    (
        "monsters",
        "monsters <q1|q2|q3|product> - swap active enemy monster/bot roster",
    ),
    (
        "movement",
        "movement <q1|q2|q3|qw> - swap player movement physics profile",
    ),
    (
        "preset",
        "preset <q2-q1-q3|q1-q2|q3-q1|q1-mg2|q3-n64|qw-dopa> - apply mix-and-match preset",
    ),
    ("save", "save [slot] - save game state and thumbnail"),
    ("load", "load [slot] - load a previously saved slot"),
    (
        "give",
        "give [all|health|armor] - grant weapons, ammo, health, or armor",
    ),
    ("weapon", "weapon <slot> - switch to weapon slot (1..9)"),
    (
        "impulse",
        "impulse <num> - trigger classic Quake impulse command",
    ),
    ("noclip", "noclip - toggle flying through walls"),
    ("god", "god - toggle invulnerability"),
    ("fly", "fly - toggle flight mode"),
    ("kill", "kill - self-destruct and trigger death menu"),
    ("fov", "fov [60..130] - get or set field of view"),
    (
        "gamma",
        "gamma [0.5..3.0] - get or set display brightness gamma",
    ),
    (
        "sensitivity",
        "sensitivity [0.1..20.0] - get or set mouse look sensitivity",
    ),
    ("volume", "volume [0.0..1.0] - get or set effects volume"),
    (
        "music_volume",
        "music_volume [0.0..1.0] - get or set music volume",
    ),
    (
        "music_next",
        "music_next - skip to the next soundtrack track",
    ),
    ("music_pause", "music_pause - pause background music"),
    ("music_resume", "music_resume - resume background music"),
    (
        "music_info",
        "music_info - show current soundtrack and track",
    ),
    (
        "llm_ask",
        "llm_ask <question> - ask the built-in LLM assistant",
    ),
    (
        "llm_exec",
        "llm_exec <request> - translate natural language to console commands",
    ),
    ("llm_clear", "llm_clear - clear LLM conversation history"),
    ("llm_cancel", "llm_cancel - cancel an in-flight LLM request"),
    (
        "hud_style",
        "hud_style <native|compact|minimal> - switch HUD layout style",
    ),
    (
        "visual_preset",
        "visual_preset <classic|modern> - toggle Classic Accurate vs Modern Enhanced visuals",
    ),
    (
        "balance_preset",
        "balance_preset <authentic|normalized> - cross-game damage/health balance preset",
    ),
    (
        "crosshair_style",
        "crosshair_style <classic|dot|cross|circle|chevron|brackets|none>",
    ),
    (
        "crosshair_color",
        "crosshair_color <white|green|cyan|yellow|red|magenta>",
    ),
    (
        "anisotropy",
        "anisotropy <1|4|8|16> - anisotropic texture filtering",
    ),
    ("msaa", "msaa <0|1> - toggle hardware MSAA anti-aliasing"),
    (
        "bloom",
        "bloom <0|1> - toggle subtle additive emissive bloom",
    ),
    (
        "smooth_anim",
        "smooth_anim <0|1> - toggle smooth model frame interpolation",
    ),
    (
        "dynamic_shadows",
        "dynamic_shadows <0|1> - toggle dynamic entity shadows",
    ),
    (
        "spatial_hrtf",
        "spatial_hrtf <0|1> - toggle binaural HRTF 3D audio",
    ),
    (
        "efx_reverb",
        "efx_reverb <0|1> - toggle BSP-room EFX stereo reverb",
    ),
    (
        "profiler",
        "profiler [0|1] - toggle F3 compact performance profiler",
    ),
    (
        "captions",
        "captions [0|1] - toggle closed captions / subtitles",
    ),
    (
        "view_bob",
        "view_bob [0.0..1.5] - camera view bobbing intensity",
    ),
    (
        "screen_shake",
        "screen_shake [0.0..1.5] - damage kick / screen shake intensity",
    ),
    (
        "status",
        "status - print current level, position, and renderer status",
    ),
    ("menu", "menu - open pause or startup menu"),
    ("clear", "clear - clear console output history"),
    (
        "connect",
        "connect <host:port> - connect to multiplayer server",
    ),
    ("disconnect", "disconnect - disconnect from current server"),
    ("bind", "bind <key> <command> - bind physical key to action"),
    ("unbind", "unbind <key> - remove key binding"),
    ("record", "record <demoname> - start demo recording"),
    ("stop", "stop - stop demo recording"),
    (
        "screenshot",
        "screenshot [path] - capture framebuffer image",
    ),
    ("quit", "quit - exit Quake Anthology"),
    ("exit", "exit - exit Quake Anthology"),
];

fn fuzzy_subsequence_score(query: &str, candidate: &str) -> Option<usize> {
    if query.is_empty() {
        return Some(0);
    }
    let mut qi = query.bytes().peekable();
    let mut gaps = 0usize;
    let mut started = false;
    for b in candidate.bytes() {
        if let Some(&qb) = qi.peek() {
            if b.eq_ignore_ascii_case(&qb) {
                qi.next();
                started = true;
            } else if started {
                gaps += 1;
            }
        }
    }
    if qi.peek().is_none() {
        Some(gaps)
    } else {
        None
    }
}

fn longest_common_prefix<'a>(items: &[&'a str]) -> &'a str {
    let Some(&first) = items.first() else {
        return "";
    };
    let mut end = first.len();
    for item in &items[1..] {
        end = first
            .bytes()
            .zip(item.bytes())
            .take(end)
            .take_while(|(a, b)| a.eq_ignore_ascii_case(b))
            .count();
    }
    &first[..end]
}

fn crosshair_rgba(color: &str, colorblind_mode: &str) -> [f32; 4] {
    let raw = match color.to_ascii_lowercase().as_str() {
        "green" => [0.22, 0.96, 0.34, 0.96],
        "cyan" => [0.20, 0.92, 1.0, 0.96],
        "yellow" => [1.0, 0.92, 0.22, 0.96],
        "red" => [1.0, 0.26, 0.24, 0.96],
        "magenta" => [0.98, 0.34, 0.96, 0.96],
        _ => [1.0, 1.0, 1.0, 0.96],
    };
    apply_colorblind_tint(raw, colorblind_mode)
}

fn apply_colorblind_tint(c: [f32; 4], mode: &str) -> [f32; 4] {
    match mode.to_ascii_lowercase().as_str() {
        "monochrome" => {
            let luma = (0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]).clamp(0.0, 1.0);
            [luma, luma, luma, c[3]]
        }
        "blue-yellow" | "tritanopia" => {
            // Preserve high red/cyan separation for tritanopia.
            [
                (c[0] * 0.95 + c[1] * 0.05).clamp(0.0, 1.0),
                (c[1] * 0.75 + c[2] * 0.25).clamp(0.0, 1.0),
                (c[2] * 0.85 + c[1] * 0.15).clamp(0.0, 1.0),
                c[3],
            ]
        }
        "protanopia" | "deuteranopia" => {
            // Shift red-green signals toward high-contrast amber/blue axis.
            [
                (c[0] * 0.62 + c[1] * 0.38).clamp(0.0, 1.0),
                (c[0] * 0.30 + c[1] * 0.70).clamp(0.0, 1.0),
                (c[2] * 0.95 + c[0] * 0.05).clamp(0.0, 1.0),
                c[3],
            ]
        }
        _ => c,
    }
}

fn format_mm_ss(secs: f32) -> String {
    let total = secs.max(0.0).round() as u32;
    format!("{:02}:{:02}", total / 60, total % 60)
}

#[derive(Clone, Debug, PartialEq)]
struct SyncedSettingsSnapshot {
    hud_style: String,
    hud_scale: f32,
    crosshair_style: String,
    crosshair_color: String,
    colorblind_mode: String,
    captions_enabled: bool,
    profiler_open: bool,
}

impl SyncedSettingsSnapshot {
    fn from_settings(s: &AllSettings) -> Self {
        Self {
            hud_style: s.hud_style.clone(),
            hud_scale: s.appearance.hud_scale,
            crosshair_style: s.crosshair_style.clone(),
            crosshair_color: s.crosshair_color.clone(),
            colorblind_mode: s.appearance.color_mode.as_id().to_string(),
            captions_enabled: s.appearance.captions,
            profiler_open: s.profiler_overlay,
        }
    }
}

/// State of the interactive overlay (TS-authentic Menu System + Console + HUD).
pub struct OverlayUiState {
    mode: UiMode,
    pub menus: AnthologyMenus,
    pub llm: crate::llm_host::LiveLlmHost,
    pub console_lines: Vec<String>,
    pub console_input: String,
    pub command_history: Vec<String>,
    pub history_cursor: Option<usize>,
    pub status_banner: String,
    pub status_timer: f32,
    pub ext_hud: ExtendedHudState,
    synced_settings: SyncedSettingsSnapshot,
    /// Tracks Q3 `CG_DrawWeaponSelect` 1400ms display window on weapon slot change.
    q3_last_weapon_slot: Option<usize>,
    q3_weapon_select_until_ms: f64,
}

impl OverlayUiState {
    pub fn new(
        menu_open: bool,
        products: Vec<CatalogProductInfo>,
        settings: AllSettings,
        active_product: &str,
    ) -> Self {
        let map_family = products
            .iter()
            .find(|p| p.id == active_product)
            .map(|p| p.family)
            .unwrap_or_else(|| {
                if active_product.starts_with("q3-") {
                    GameFamily::Q3
                } else if active_product.starts_with("q2-") {
                    GameFamily::Q2
                } else {
                    GameFamily::Q1
                }
            });
        let synced_settings = SyncedSettingsSnapshot::from_settings(&settings);
        let ext_hud = ExtendedHudState {
            map_family,
            weapon_family: map_family,
            hud_style: settings.hud_style.clone(),
            hud_scale: settings.appearance.hud_scale,
            crosshair_style: settings.crosshair_style.clone(),
            crosshair_color: settings.crosshair_color.clone(),
            colorblind_mode: settings.appearance.color_mode.as_id().to_string(),
            captions_enabled: settings.appearance.captions,
            profiler_open: settings.profiler_overlay,
            ..ExtendedHudState::default()
        };
        let mut menus = AnthologyMenus::new(products, settings, active_product);
        let mut llm =
            crate::llm_host::LiveLlmHost::open(quake_app::bootstrap::llm_settings_directory());
        let active_prov = llm.current_provider();
        if llm.is_configured(active_prov) {
            llm.start_refresh_models(active_prov);
        }
        llm.sync_to_ui(&mut menus.settings, &mut menus.llm_view);
        Self {
            mode: if menu_open {
                UiMode::Menu
            } else {
                UiMode::Gameplay
            },
            menus,
            llm,
            console_lines: vec![
                "Quake Anthology (Rust) - Type 'help' for commands (Tab to complete)".to_string(),
                "Controls: WASD move, Mouse look, Space jump, Click fire, ` console, Esc menu"
                    .to_string(),
            ],
            console_input: String::new(),
            command_history: Vec::new(),
            history_cursor: None,
            status_banner: String::new(),
            status_timer: 0.0,
            ext_hud,
            synced_settings,
            q3_last_weapon_slot: None,
            q3_weapon_select_until_ms: -10_000.0,
        }
    }

    pub fn mode(&self) -> UiMode {
        self.mode
    }

    pub fn is_menu(&self) -> bool {
        self.mode == UiMode::Menu
    }

    pub fn is_console(&self) -> bool {
        self.mode == UiMode::Console
    }

    pub fn is_gameplay(&self) -> bool {
        self.mode == UiMode::Gameplay
    }

    pub fn set_mode(&mut self, mode: UiMode, in_game: bool) {
        self.mode = mode;
        if mode == UiMode::Menu {
            if in_game {
                self.menus.open_pause_menu();
            } else {
                self.menus.open_startup_main();
            }
        }
    }

    pub fn open_death_menu(&mut self) {
        self.mode = UiMode::Menu;
        self.menus.open_death_menu();
    }

    pub fn toggle_console(&mut self, has_level: bool) {
        self.mode = match self.mode {
            UiMode::Console => {
                if has_level {
                    UiMode::Gameplay
                } else {
                    UiMode::Menu
                }
            }
            UiMode::Gameplay | UiMode::Menu => UiMode::Console,
        };
    }

    pub fn push_console(&mut self, line: impl Into<String>) {
        self.console_lines.push(line.into());
        if self.console_lines.len() > 200 {
            let excess = self.console_lines.len() - 200;
            self.console_lines.drain(..excess);
        }
    }

    pub fn show_banner(&mut self, text: impl Into<String>) {
        self.status_banner = text.into();
        self.status_timer = 3.0;
    }

    /// Tab-complete `self.console_input` using prefix match first, falling back to fuzzy subsequence match.
    pub fn autocomplete_console(&mut self) {
        let trimmed = self.console_input.trim_start();
        if trimmed.is_empty() {
            let preview: Vec<&str> = CONSOLE_CATALOG.iter().take(10).map(|(c, _)| *c).collect();
            self.push_console(format!("Commands: {} ...", preview.join(", ")));
            return;
        }
        // Only autocomplete the command token if there's no space yet.
        if trimmed.contains(char::is_whitespace) {
            return;
        }
        let query = trimmed.to_ascii_lowercase();
        let prefix_matches: Vec<&str> = CONSOLE_CATALOG
            .iter()
            .map(|(cmd, _)| *cmd)
            .filter(|cmd| cmd.starts_with(&query))
            .collect();
        if prefix_matches.len() == 1 {
            self.console_input = format!("{} ", prefix_matches[0]);
            return;
        }
        if prefix_matches.len() > 1 {
            let lcp = longest_common_prefix(&prefix_matches);
            if lcp.len() > query.len() {
                self.console_input = lcp.to_string();
            }
            self.push_console(format!("Matches: {}", prefix_matches.join("  ")));
            return;
        }
        // Fuzzy fallback (subsequence match ordered by lowest gap score).
        let mut fuzzy: Vec<(&str, usize)> = CONSOLE_CATALOG
            .iter()
            .filter_map(|(cmd, _)| fuzzy_subsequence_score(&query, cmd).map(|s| (*cmd, s)))
            .collect();
        fuzzy.sort_by_key(|(cmd, score)| (*score, cmd.len(), *cmd));
        if fuzzy.len() == 1 {
            self.console_input = format!("{} ", fuzzy[0].0);
        } else if !fuzzy.is_empty() {
            let best: Vec<&str> = fuzzy.iter().take(8).map(|(c, _)| *c).collect();
            self.console_input = format!("{} ", best[0]);
            self.push_console(format!("Fuzzy matches: {}", best.join("  ")));
        }
    }

    /// Live syntax hint for the command currently being typed in the console.
    pub fn console_hint(&self) -> Option<&'static str> {
        let trimmed = self.console_input.trim_start();
        let token = trimmed.split_whitespace().next()?;
        if token.is_empty() {
            return None;
        }
        let q = token.to_ascii_lowercase();
        if let Some((_, hint)) = CONSOLE_CATALOG.iter().find(|(cmd, _)| *cmd == q) {
            return Some(*hint);
        }
        if let Some((_, hint)) = CONSOLE_CATALOG.iter().find(|(cmd, _)| cmd.starts_with(&q)) {
            return Some(*hint);
        }
        CONSOLE_CATALOG
            .iter()
            .filter_map(|(cmd, hint)| fuzzy_subsequence_score(&q, cmd).map(|s| (s, *hint)))
            .min_by_key(|(s, _)| *s)
            .map(|(_, hint)| hint)
    }

    /// `Ctrl-R` reverse incremental search across `self.command_history`.
    /// Updates `self.console_input` and `self.history_cursor` when a match is found.
    pub fn reverse_search_history(&mut self, query: &str) -> Option<String> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return None;
        }
        for (idx, entry) in self.command_history.iter().enumerate().rev() {
            if entry.to_ascii_lowercase().contains(&q) {
                self.console_input = entry.clone();
                self.history_cursor = Some(idx);
                return Some(entry.clone());
            }
        }
        None
    }

    /// Sync any changed menu settings into `self.ext_hud` while keeping direct `ext_hud` overrides intact.
    pub fn sync_ext_hud_from_settings(&mut self) {
        let cur = SyncedSettingsSnapshot::from_settings(&self.menus.settings);
        if cur.hud_style != self.synced_settings.hud_style {
            self.ext_hud.hud_style = cur.hud_style.clone();
        }
        if (cur.hud_scale - self.synced_settings.hud_scale).abs() > 1e-4 {
            self.ext_hud.hud_scale = cur.hud_scale;
        }
        if cur.crosshair_style != self.synced_settings.crosshair_style {
            self.ext_hud.crosshair_style = cur.crosshair_style.clone();
        }
        if cur.crosshair_color != self.synced_settings.crosshair_color {
            self.ext_hud.crosshair_color = cur.crosshair_color.clone();
        }
        if cur.colorblind_mode != self.synced_settings.colorblind_mode {
            self.ext_hud.colorblind_mode = cur.colorblind_mode.clone();
        }
        if cur.captions_enabled != self.synced_settings.captions_enabled {
            self.ext_hud.captions_enabled = cur.captions_enabled;
        }
        if cur.profiler_open != self.synced_settings.profiler_open {
            self.ext_hud.profiler_open = cur.profiler_open;
        }
        self.synced_settings = cur;
    }

    /// Build overlay draw batches for HUD, TS-exact Menus, and Console.
    pub fn build_batches(
        &mut self,
        assets: &OverlayAssets,
        width: usize,
        height: usize,
        hud: &HudStats<'_>,
        ctx: &MenuHostContext,
        now_ms: f64,
    ) -> Vec<DrawBatch> {
        self.sync_ext_hud_from_settings();

        // Automatically trigger Q3 `WEAPON_SELECT_TIME` (`1400ms`) whenever active weapon slot changes.
        if hud.in_game && self.ext_hud.effective_hud_family() == GameFamily::Q3 {
            match self.q3_last_weapon_slot {
                None => {
                    self.q3_last_weapon_slot = Some(hud.weapon_slot);
                }
                Some(prev) if prev != hud.weapon_slot => {
                    self.q3_last_weapon_slot = Some(hud.weapon_slot);
                    self.q3_weapon_select_until_ms = now_ms + 1400.0;
                }
                _ => {}
            }
        }

        let mut ui = OverlayBuilder::new(width, height, assets);
        let w = width as f32;
        let h = height as f32;
        let app = self.menus.settings.appearance;
        let body_font = match app.typeface {
            TypefaceMode::Bold => assets.fonts.title.as_ref().or(assets.fonts.body.as_ref()),
            TypefaceMode::Standard => assets.fonts.body.as_ref(),
        };
        let title_font = assets.fonts.title.as_ref().or(body_font);

        if hud.in_game && !self.is_menu() {
            self.draw_hud(&mut ui, assets, body_font, title_font, w, h, hud, now_ms);
        }

        if self.ext_hud.profiler_open && !self.is_menu() {
            self.draw_profiler_hud(&mut ui, body_font, w, h, hud);
        }

        if self.status_timer > 0.0 && !self.status_banner.is_empty() && !self.is_menu() {
            let (base_s, ox, oy) = fit_ui(w, h);
            let banner_scale = base_s * app.text_scale;
            let bx = ox + 320.0 * base_s;
            let by = oy + 18.0 * base_s;
            let normalized_banner = self.status_banner.replace("\\n", "\n");
            if let Some(con) = hud.hud_font {
                let char_sz = (8.0 * banner_scale).clamp(10.0, 22.0);
                for (row, raw_line) in normalized_banner.lines().enumerate() {
                    let line = raw_line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    let tw = line.chars().count() as f32 * char_sz;
                    ui.draw_conchars_text(
                        con,
                        bx - tw * 0.5,
                        by + (row as f32) * (char_sz * 1.25),
                        char_sz,
                        [1.0, 1.0, 1.0, 0.95],
                        true,
                        line,
                    );
                }
            } else {
                let text_px = (12.0 * banner_scale).clamp(12.0, 22.0);
                for (row, raw_line) in normalized_banner.lines().enumerate() {
                    let line = raw_line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    let tw = OverlayBuilder::measure_text(title_font, text_px, line);
                    ui.draw_text(
                        title_font,
                        bx - tw * 0.5,
                        by + (row as f32) * (text_px * 1.25),
                        text_px,
                        [1.0, 1.0, 1.0, 0.95],
                        true,
                        line,
                    );
                }
            }
        }

        if self.is_menu() {
            self.menus.draw(&mut ui, assets, width, height, ctx, now_ms);
        }

        if self.is_console() {
            self.draw_console(&mut ui, body_font, w, h);
        }

        ui.build()
    }

    /// Builds a per-seat HUD batch list positioned within a split-screen viewport rectangle
    /// `(vp_x, vp_y, vp_w, vp_h)` inside a full-window framebuffer `(full_w, full_h)`.
    #[allow(clippy::too_many_arguments)]
    pub fn build_seat_hud_batches(
        &mut self,
        assets: &OverlayAssets,
        full_w: usize,
        full_h: usize,
        vp: quake_core::seats_fx_hud::SeatViewport,
        hud: &HudStats<'_>,
        now_ms: f64,
    ) -> Vec<DrawBatch> {
        let mut seat_batches = {
            let mut ui = OverlayBuilder::new(vp.width as usize, vp.height as usize, assets);
            let app = self.menus.settings.appearance;
            let body_font = match app.typeface {
                TypefaceMode::Bold => assets.fonts.title.as_ref().or(assets.fonts.body.as_ref()),
                TypefaceMode::Standard => assets.fonts.body.as_ref(),
            };
            let title_font = assets.fonts.title.as_ref().or(body_font);
            if hud.in_game && !self.is_menu() {
                self.draw_hud(
                    &mut ui,
                    assets,
                    body_font,
                    title_font,
                    vp.width as f32,
                    vp.height as f32,
                    hud,
                    now_ms,
                );
            }
            ui.build()
        };
        if vp.x == 0 && vp.y == 0 && vp.width as usize == full_w && vp.height as usize == full_h {
            return seat_batches;
        }
        // Remap seat-local NDC positions into the full-window split-screen sub-rect.
        let fw = (full_w.max(1)) as f32;
        let fh = (full_h.max(1)) as f32;
        let vw = (vp.width.max(1)) as f32;
        let vh = (vp.height.max(1)) as f32;
        let vx = vp.x as f32;
        let vy = vp.y as f32;
        for batch in &mut seat_batches {
            if let BatchTexturing::Single { ref mut vertices } = batch.texturing {
                for v in vertices {
                    let local_px = (v.position.x * 0.5 + 0.5) * vw;
                    let local_py = (0.5 - v.position.y * 0.5) * vh;
                    v.position.x = ((vx + local_px) / fw) * 2.0 - 1.0;
                    v.position.y = 1.0 - ((vy + local_py) / fh) * 2.0;
                }
            }
        }
        seat_batches
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_hud(
        &self,
        ui: &mut OverlayBuilder,
        assets: &OverlayAssets,
        body_font: Option<&ProportionalFont>,
        title_font: Option<&ProportionalFont>,
        w: f32,
        h: f32,
        hud: &HudStats<'_>,
        now_ms: f64,
    ) {
        let app = self.menus.settings.appearance;
        let cb = self.ext_hud.colorblind_mode.as_str();
        let hud_fam = self.ext_hud.effective_hud_family();
        if !app.reduced_flashes {
            if hud_fam == GameFamily::Q1 {
                // Exact `WinQuake/view.c:255-257,316-408,442-505` composite `V_CalcBlend` cshifts:
                // powerup (`Quad`/`Suit`/`Ring`/`Pent`), damage, bonus `{215,186,69,50}`, optional eye liquid.
                let mut shifts: Vec<([f32; 3], f32)> = Vec::with_capacity(4);
                if let Some(liq) = self.ext_hud.q1_eye_liquid_cshift {
                    if liq[3] > 0.001 {
                        shifts.push(([liq[0], liq[1], liq[2]], liq[3] * 255.0));
                    }
                }
                // `V_CalcPowerupCshift` exact priority: Quad -> Suit -> Ring -> Pent
                if hud.quad_timer > 0.05 {
                    shifts.push(([0.0, 0.0, 1.0], 30.0));
                } else if hud.suit_timer > 0.05 {
                    shifts.push(([0.0, 1.0, 0.0], 20.0));
                } else if hud.invis_timer > 0.05 {
                    shifts.push(([100.0 / 255.0, 100.0 / 255.0, 100.0 / 255.0], 100.0));
                } else if hud.invuln_timer > 0.05 {
                    shifts.push(([1.0, 1.0, 0.0], 30.0));
                }
                let dmg_pct = if self.ext_hud.q1_damage_cshift_percent > 0.01 {
                    self.ext_hud.q1_damage_cshift_percent.clamp(0.0, 150.0)
                } else if hud.damage_flash > 0.01 {
                    (hud.damage_flash * 150.0).clamp(0.0, 150.0)
                } else {
                    0.0
                };
                if dmg_pct > 0.01 {
                    shifts.push((self.ext_hud.q1_damage_cshift_rgb, dmg_pct));
                }
                let bonus_pct = if self.ext_hud.q1_bonus_cshift_percent > 0.01 {
                    self.ext_hud.q1_bonus_cshift_percent.clamp(0.0, 50.0)
                } else if hud.pickup_flash > 0.01 {
                    (hud.pickup_flash * 50.0).clamp(0.0, 50.0)
                } else {
                    0.0
                };
                if bonus_pct > 0.01 {
                    shifts.push(([215.0 / 255.0, 186.0 / 255.0, 69.0 / 255.0], bonus_pct));
                }
                if !shifts.is_empty() {
                    let blend = apply_colorblind_tint(q1_calc_blend(&shifts), cb);
                    if blend[3] > 0.002 {
                        ui.fill_rect(0.0, 0.0, w, h, blend);
                    }
                }
            } else {
                if self.ext_hud.is_rerelease
                    && hud_fam == GameFamily::Q2
                    && self.ext_hud.q2_drowning_vignette > 0.01
                {
                    let da = self.ext_hud.q2_drowning_vignette.clamp(0.0, 0.75);
                    let band_w = (w * 0.14).max(24.0);
                    let band_h = (h * 0.14).max(20.0);
                    let edge_col = [0.06, 0.07, 0.16, da * 0.55];
                    ui.fill_rect(0.0, 0.0, w, band_h, edge_col);
                    ui.fill_rect(0.0, h - band_h, w, band_h, edge_col);
                    ui.fill_rect(0.0, band_h, band_w, (h - 2.0 * band_h).max(0.0), edge_col);
                    ui.fill_rect(
                        w - band_w,
                        band_h,
                        band_w,
                        (h - 2.0 * band_h).max(0.0),
                        edge_col,
                    );
                }
                if hud.damage_flash > 0.01 {
                    let col =
                        apply_colorblind_tint([0.85, 0.08, 0.05, hud.damage_flash * 0.38], cb);
                    ui.fill_rect(0.0, 0.0, w, h, col);
                }
                if hud.pickup_flash > 0.01 {
                    let col =
                        apply_colorblind_tint([0.95, 0.82, 0.25, hud.pickup_flash * 0.20], cb);
                    ui.fill_rect(0.0, 0.0, w, h, col);
                }
            }
        }

        let (base_s, fitted_x, fitted_y) = fit_ui(w, h);
        let group_scale = (self.ext_hud.hud_scale * self.ext_hud.dpi_scale).clamp(0.5, 3.0);
        let scale = base_s * group_scale;
        let cx = w * 0.5;
        let cy = h * 0.5;

        // 1. Crosshair (real game asset in Native mode + customizable accessibility styles).
        // Modern crosshair hit-markers & directional damage chevrons ONLY appear in non-native
        // modern HUD presets ("compact"/"unified"/"minimal") — NEVER in Native Q1/Q2/Q3 HUD!
        let style = self.ext_hud.hud_style.to_ascii_lowercase();
        let allow_modern_indicators = style != "native";
        if self.ext_hud.intermission.is_none() && self.ext_hud.finale_text.is_none() {
            if app.crosshair {
                self.draw_crosshair(ui, cx, cy, scale, app.crosshair_size, hud);
            }
            if allow_modern_indicators && hud.hit_marker > 0.01 && !app.reduced_flashes {
                let a = hud.hit_marker.clamp(0.0, 1.0);
                let col = apply_colorblind_tint([0.95, 0.72, 0.28, a], cb);
                let sz = (app.crosshair_size * scale).clamp(6.0, 32.0);
                let dot = (4.0 * scale).clamp(2.5, 6.0);
                for sx in [-1.0f32, 1.0] {
                    for sy in [-1.0f32, 1.0] {
                        ui.fill_rect(
                            cx + sx * (sz + 2.0 * scale) - dot * 0.5,
                            cy + sy * (sz + 2.0 * scale) - dot * 0.5,
                            dot,
                            dot,
                            col,
                        );
                    }
                }
            }
            if allow_modern_indicators
                && !app.reduced_flashes
                && !self.ext_hud.damage_indicators.is_empty()
            {
                self.draw_damage_indicators(ui, cx, cy, scale);
            }
        }

        // 2. Bottom Status HUD (Native Q1/Q2/Q3 vs Compact vs Minimal)
        // Authentic `WinQuake/sbar.c:482-498`: during singleplayer intermission (`cl.intermission == 1`),
        // `Sbar_Draw` renders ONLY `Sbar_IntermissionOverlay` and hides the bottom status bar!
        let hide_bottom_hud_for_intermission =
            self.ext_hud.intermission.is_some() || self.ext_hud.finale_text.is_some();
        let hud_top_y = if hide_bottom_hud_for_intermission {
            h
        } else {
            match style.as_str() {
                "minimal" => self.draw_minimal_hud(ui, body_font, title_font, w, h, scale, hud),
                "compact" | "unified" => self.draw_compact_hud(
                    ui,
                    body_font,
                    title_font,
                    base_s,
                    fitted_x,
                    fitted_y,
                    group_scale,
                    scale,
                    hud,
                ),
                _ => match hud_fam {
                    GameFamily::Q1 => {
                        self.draw_q1_sbar_hud(ui, assets, body_font, title_font, w, h, hud, now_ms)
                    }
                    GameFamily::Q2 => self
                        .draw_q2_native_hud(ui, assets, body_font, title_font, w, h, hud, now_ms),
                    GameFamily::Q3 => self
                        .draw_q3_native_hud(ui, assets, body_font, title_font, w, h, hud, now_ms),
                },
            }
        };

        // 3. Underwater air bar + Active powerup timers ONLY in non-native modern HUD presets
        //    (Native Q1/Q2/Q3 HUDs already render authentic `sb_quad`/`p_quad.pcx`/`icons/quad.tga`!).
        let mut above_y = hud_top_y - 8.0 * scale.min(2.0);
        if !hide_bottom_hud_for_intermission && allow_modern_indicators {
            if self.ext_hud.air_remaining < 0.99 {
                above_y = self.draw_air_bar(ui, body_font, w, above_y, scale.min(2.0));
            }
            above_y = self.draw_powerup_timers(ui, body_font, w, above_y, scale.min(2.0), hud);
        }

        // 4. Closed Captions / Subtitles pill
        if self.ext_hud.captions_enabled && !self.ext_hud.captions.is_empty() {
            self.draw_captions(ui, body_font, w, above_y, scale.min(2.0));
        }

        // 4b. Persistent Horde Mode Wave & Remaining Hostiles HUD badge (top-right corner).
        if !hide_bottom_hud_for_intermission
            && (self.ext_hud.match_rules.eq_ignore_ascii_case("horde")
                || self.ext_hud.horde_wave > 0)
        {
            self.draw_horde_hud(ui, body_font, title_font, w, scale.min(2.0), hud);
        }

        // 5. Radial Weapon Wheel
        if self.ext_hud.weapon_wheel_open {
            self.draw_weapon_wheel(ui, body_font, title_font, cx, cy, scale.min(2.0), hud);
        }

        // 6. Tab Scoreboard (suppressed in Native Q1 singleplayer where `Sbar_SoloScoreboard` draws in the bottom bar)
        let q1_native_solo_sb = hud_fam == GameFamily::Q1
            && style == "native"
            && self.ext_hud.scoreboard_rows.len() <= 1;
        if self.ext_hud.scoreboard_open && !q1_native_solo_sb {
            self.draw_scoreboard(ui, body_font, title_font, w, h, scale.min(2.0), hud);
        }

        // 7. Level Intermission Screen (`WinQuake/sbar.c:Sbar_IntermissionOverlay` / Q2 `p_hud.c` / Q3)
        if let Some(inter) = self.ext_hud.intermission.as_ref() {
            self.draw_intermission(
                ui,
                hud,
                body_font,
                title_font,
                w,
                h,
                scale.min(2.0),
                inter,
                now_ms,
            );
        }

        // 8. Episode Finale / End-Text Typewriter Screen (`WinQuake/screen.c:SCR_DrawFinale`)
        if let Some((text, elapsed)) = self.ext_hud.finale_text.as_ref() {
            self.draw_finale_text(
                ui,
                hud,
                body_font,
                title_font,
                w,
                h,
                scale.min(2.0),
                text,
                *elapsed,
                now_ms,
            );
        }

        // 9. Q2 `cl_inv.c` inventory + CenterPrint (instant in Classic!) + Rerelease-only boss bars / story / POI compass
        if self.ext_hud.intermission.is_none() && self.ext_hud.finale_text.is_none() {
            self.draw_q2_rerelease_overlays(ui, body_font, title_font, w, h, scale, hud, now_ms);
        }
    }

    fn draw_crosshair(
        &self,
        ui: &mut OverlayBuilder,
        cx: f32,
        cy: f32,
        scale: f32,
        ch_size: f32,
        hud: &HudStats<'_>,
    ) {
        let style = self.ext_hud.crosshair_style.to_ascii_lowercase();
        if style == "none" {
            return;
        }
        let col = crosshair_rgba(&self.ext_hud.crosshair_color, &self.ext_hud.colorblind_mode);
        // Authentic game-asset crosshair sprites in Classic mode:
        // Q3: 10 crosshairs `crosshaira..j` (default index `4` = `crosshaire`), tinted by `CG_ColorForHealth`,
        //     pulsing for `ITEM_BLOB_TIME = 200ms` on pickup (`cg_draw.c:1935-1965`).
        // Q2: `pics/ch1.pcx`. Q1: `conchars` '+' glyph.
        if style == "classic" || style.is_empty() {
            if let Some(nh) = hud.native_hud {
                match self.ext_hud.effective_hud_family() {
                    GameFamily::Q3 => {
                        let ch_idx = self.ext_hud.q3_crosshair_index % 10;
                        let ch_pic = nh.q3_crosshairs[ch_idx]
                            .as_ref()
                            .or(nh.q3_crosshair.as_ref());
                        if let Some(ch) = ch_pic {
                            let q3_col = if self.ext_hud.q3_crosshair_health {
                                apply_colorblind_tint(
                                    q3_color_for_health(hud.health, hud.armor),
                                    &self.ext_hud.colorblind_mode,
                                )
                            } else {
                                col
                            };
                            let pulse = if self.ext_hud.q3_pickup_pulse_timer > 0.001 {
                                1.0 + (self.ext_hud.q3_pickup_pulse_timer / 0.2).clamp(0.0, 1.0)
                            } else if hud.pickup_flash > 0.01 {
                                1.0 + hud.pickup_flash.clamp(0.0, 1.0) * 0.5
                            } else {
                                1.0
                            };
                            let sz = (24.0 * scale * pulse).clamp(16.0, 96.0);
                            ui.draw_image(&ch.image, cx - sz * 0.5, cy - sz * 0.5, sz, sz, q3_col);
                            return;
                        }
                    }
                    GameFamily::Q2 => {
                        if let Some(ch) = nh.q2_crosshair.as_ref() {
                            let s = scale.round().max(1.0);
                            let cw = ch.width as f32 * s;
                            let ch_h = ch.height as f32 * s;
                            ui.draw_image(&ch.image, cx - cw * 0.5, cy - ch_h * 0.5, cw, ch_h, col);
                            return;
                        }
                    }
                    GameFamily::Q1 => {
                        // Authentic Quake 1 `conchars` '+' crosshair glyph (`cl_main.c`/`view.c`).
                        if let Some(font) = hud.hud_font {
                            let s = (scale * 1.4).round().max(1.0);
                            let sz = 8.0 * s;
                            ui.draw_conchars_glyph(
                                font,
                                (cx - sz * 0.5).round(),
                                (cy - sz * 0.5).round(),
                                sz,
                                sz,
                                b'+',
                                col,
                            );
                            return;
                        }
                    }
                }
            }
        }
        let shadow = [0.0, 0.0, 0.0, col[3] * 0.55];
        let size = (ch_size * scale).clamp(4.0, 48.0);
        let thick = (2.0 * scale).clamp(1.5, 4.0);
        match style.as_str() {
            "dot" => {
                let d = (thick * 2.0).clamp(3.0, 10.0);
                ui.fill_rect(
                    cx - d * 0.5 - 1.0,
                    cy - d * 0.5 - 1.0,
                    d + 2.0,
                    d + 2.0,
                    shadow,
                );
                ui.fill_rect(cx - d * 0.5, cy - d * 0.5, d, d, col);
            }
            "cross" => {
                let gap = (size * 0.25).max(2.0);
                let arm = (size * 0.5).max(3.0);
                ui.fill_rect(cx - gap - arm, cy - thick * 0.5, arm, thick, col);
                ui.fill_rect(cx + gap, cy - thick * 0.5, arm, thick, col);
                ui.fill_rect(cx - thick * 0.5, cy - gap - arm, thick, arm, col);
                ui.fill_rect(cx - thick * 0.5, cy + gap, thick, arm, col);
            }
            "circle" => {
                let r = (size * 0.65).clamp(5.0, 24.0);
                let segs = 16;
                let dot = (thick * 1.1).clamp(1.5, 3.5);
                for i in 0..segs {
                    let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
                    ui.fill_rect(
                        cx + a.cos() * r - dot * 0.5,
                        cy + a.sin() * r - dot * 0.5,
                        dot,
                        dot,
                        col,
                    );
                }
                ui.fill_rect(cx - thick * 0.5, cy - thick * 0.5, thick, thick, col);
            }
            "chevron" => {
                let steps = 5;
                let step_px = (size * 0.14).clamp(1.5, 4.0);
                for i in 0..steps {
                    let dx = i as f32 * step_px;
                    let dy = i as f32 * step_px;
                    ui.fill_rect(
                        cx - dx - thick * 0.5,
                        cy + dy - thick * 0.5,
                        thick,
                        thick,
                        col,
                    );
                    if i > 0 {
                        ui.fill_rect(
                            cx + dx - thick * 0.5,
                            cy + dy - thick * 0.5,
                            thick,
                            thick,
                            col,
                        );
                    }
                }
            }
            "brackets" => {
                let r = (size * 0.65).clamp(6.0, 24.0);
                let cap = (r * 0.45).max(3.0);
                // Left bracket
                ui.fill_rect(cx - r, cy - r * 0.7, thick, r * 1.4, col);
                ui.fill_rect(cx - r, cy - r * 0.7, cap, thick, col);
                ui.fill_rect(cx - r, cy + r * 0.7 - thick, cap, thick, col);
                // Right bracket
                ui.fill_rect(cx + r - thick, cy - r * 0.7, thick, r * 1.4, col);
                ui.fill_rect(cx + r - cap, cy - r * 0.7, cap, thick, col);
                ui.fill_rect(cx + r - cap, cy + r * 0.7 - thick, cap, thick, col);
                // Center dot
                ui.fill_rect(cx - thick * 0.5, cy - thick * 0.5, thick, thick, col);
            }
            _ => {
                // Classic `+` crosshair
                ui.fill_rect(cx - size * 0.5, cy - thick * 0.5, size, thick, col);
                ui.fill_rect(cx - thick * 0.5, cy - size * 0.5, thick, size, col);
            }
        }
    }

    fn draw_damage_indicators(&self, ui: &mut OverlayBuilder, cx: f32, cy: f32, scale: f32) {
        let radius = (52.0 * scale).clamp(32.0, 120.0);
        let seg_sz = (5.0 * scale).clamp(3.0, 10.0);
        let cb = self.ext_hud.colorblind_mode.as_str();
        for &(angle_deg, alpha) in &self.ext_hud.damage_indicators {
            let a = alpha.clamp(0.0, 1.0);
            if a <= 0.01 {
                continue;
            }
            // 0 deg = straight ahead (top), 90 deg = right, 180 deg = behind (bottom), 270 deg = left.
            let base_rad = (angle_deg - 90.0).to_radians();
            let col = apply_colorblind_tint([0.96, 0.14, 0.10, a * 0.85], cb);
            for step in -3i32..=3 {
                let rad = base_rad + (step as f32) * 0.065;
                let r_off = radius + (3 - step.abs()) as f32 * (seg_sz * 0.35);
                let px = cx + rad.cos() * r_off - seg_sz * 0.5;
                let py = cy + rad.sin() * r_off - seg_sz * 0.5;
                ui.fill_rect(px, py, seg_sz, seg_sz, col);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_hud_text_helper(
        ui: &mut OverlayBuilder,
        body_font: Option<&ProportionalFont>,
        title_font: Option<&ProportionalFont>,
        hud: &HudStats<'_>,
        sx: f32,
        sy: f32,
        px: f32,
        col: [f32; 4],
        text: &str,
    ) {
        if let Some(con) = hud.hud_font {
            ui.draw_conchars_text(con, sx, sy, px, col, true, text);
        } else {
            let f = if px >= 16.0 {
                title_font.or(body_font)
            } else {
                body_font
            };
            ui.draw_text(f, sx, sy, px, col, true, text);
        }
    }

    /// Helper: draw a right-aligned 3-digit Quake 1 `sbar.c` `Sbar_DrawNum` using real `gfx.wad` `num_0..9`/`anum_0..9` sprites.
    #[allow(clippy::too_many_arguments)]
    fn draw_q1_sbar_num(
        ui: &mut OverlayBuilder,
        nh: &NativeHudAssets,
        x0: f32,
        y_sbar: f32,
        u: f32,
        vx: f32,
        vy: f32,
        num: i32,
        digits: usize,
        red: bool,
    ) {
        let s = format!("{num}");
        let bytes = s.as_bytes();
        let slice = if bytes.len() > digits {
            &bytes[bytes.len() - digits..]
        } else {
            bytes
        };
        let mut cur_x = vx + ((digits - slice.len()) as f32) * 24.0;
        let bank = if red { &nh.q1_anums } else { &nh.q1_nums };
        for &b in slice {
            let frame = if b == b'-' {
                10
            } else if b.is_ascii_digit() {
                (b - b'0') as usize
            } else {
                cur_x += 24.0;
                continue;
            };
            if let Some(pic) = bank[frame].as_ref() {
                ui.draw_image(
                    &pic.image,
                    x0 + cur_x * u,
                    y_sbar + vy * u,
                    pic.width as f32 * u,
                    pic.height as f32 * u,
                    [1.0; 4],
                );
            }
            cur_x += 24.0;
        }
    }

    /// 100% Authentic Quake 1 `WinQuake/sbar.c` HUD rendered directly from `gfx.wad` sprites:
    /// `ibar` (weapons `inv_*`/`inv2_*`, gold small ammo counts in `conchars`, keys/powerups `sb_*`, sigils)
    /// and `sbar` (`sb_armor1..3`, `face1..5`/`face_p1..5`/`face_quad`/`face_invis`/`face_invul2`,
    /// `sb_shells`/`nails`/`rocket`/`cells`, and `num_0..9`/`anum_0..9`).
    #[allow(clippy::too_many_arguments)]
    fn draw_q1_sbar_hud(
        &self,
        ui: &mut OverlayBuilder,
        _assets: &OverlayAssets,
        body_font: Option<&ProportionalFont>,
        title_font: Option<&ProportionalFont>,
        w: f32,
        h: f32,
        hud: &HudStats<'_>,
        _now_ms: f64,
    ) -> f32 {
        let Some(nh) = hud.native_hud.filter(|n| n.q1_sbar.is_some()) else {
            let (base_s, fx, fy) = fit_ui(w, h);
            let gs = self.ext_hud.hud_scale.clamp(0.5, 2.0);
            return self.draw_compact_hud(
                ui,
                body_font,
                title_font,
                base_s,
                fx,
                fy,
                gs,
                base_s * gs,
                hud,
            );
        };
        // Authentic WinQuake widescreen status bar scale matching classic proportions.
        // Respect `viewsize` (`sb_lines`): >= 120 hides the entire bar, >= 110 hides `ibar`.
        if self.ext_hud.q1_viewsize >= 120 {
            return h;
        }
        let draw_ibar = self.ext_hud.q1_viewsize <= 100;
        let base_u = (h / 400.0).min(w / 700.0).max(1.0);
        let u = (base_u * self.ext_hud.hud_scale).clamp(1.0, (w / 320.0).max(1.0));
        let bar_w = 320.0 * u;
        let x0 = ((w - bar_w) * 0.5).round();
        let y_sbar = (h - 24.0 * u).round();
        let y_ibar = (h - 48.0 * u).round();
        let variant = self.ext_hud.q1_sbar_variant;
        let is_hipnotic = variant == quake_core::seats_fx_hud::Q1SbarVariant::Hipnotic;
        let is_rogue = variant == quake_core::seats_fx_hud::Q1SbarVariant::Rogue;

        let draw_pic =
            |ui: &mut OverlayBuilder, x_base: f32, y_base: f32, vx: f32, vy: f32, pic: &HudIcon| {
                ui.draw_image(
                    &pic.image,
                    x_base + vx * u,
                    y_base + vy * u,
                    pic.width as f32 * u,
                    pic.height as f32 * u,
                    [1.0; 4],
                );
            };

        // 1. Top inventory strip (`Sbar_DrawInventory` at y = -24 -> `y_ibar`)
        if draw_ibar {
            let rogue_alt_active = is_rogue
                && matches!(
                    hud.weapon,
                    "LAVA NAILGUN"
                        | "SUPER LAVA NAILGUN"
                        | "MULTI-GRENADE"
                        | "MULTI-ROCKET"
                        | "PLASMA GUN"
                );
            if is_rogue {
                let r_bg = if rogue_alt_active {
                    nh.q1_rogue_invbar[1]
                        .as_ref()
                        .or(nh.q1_rogue_invbar[0].as_ref())
                        .or(nh.q1_ibar.as_ref())
                } else {
                    nh.q1_rogue_invbar[0].as_ref().or(nh.q1_ibar.as_ref())
                };
                if let Some(ibar) = r_bg {
                    draw_pic(ui, x0, y_ibar, 0.0, 0.0, ibar);
                }
            } else if let Some(ibar) = nh.q1_ibar.as_ref() {
                draw_pic(ui, x0, y_ibar, 0.0, 0.0, ibar);
            }
            // Owned / Active weapons (`sbar.c` lines 566-587: slots 1..=7 map to `i = 0..7` at `(i*24, -16)`)
            if self.ext_hud.weapon_family == GameFamily::Q1 {
                for i in 0..7usize {
                    let slot = i + 1;
                    let owned = (self.ext_hud.owned_weapons_mask & (1u32 << slot)) != 0
                        || hud.weapon_slot == slot;
                    if !owned {
                        continue;
                    }
                    let active = hud.weapon_slot == slot;
                    let pic = if active {
                        nh.q1_weapons_active[i]
                            .as_ref()
                            .or(nh.q1_weapons_owned[i].as_ref())
                    } else {
                        nh.q1_weapons_owned[i].as_ref()
                    };
                    if let Some(p) = pic {
                        draw_pic(ui, x0, y_ibar, (i * 24) as f32, 8.0, p);
                    }
                }
                if is_hipnotic {
                    // Authentic Hipnotic `sbar.c`: Proximity at x=96 (shared with GL), Laser at x=176, Mjolnir at x=200
                    for (h_idx, slot, vx) in [
                        (0usize, 8usize, 96.0f32),
                        (1usize, 9usize, 176.0f32),
                        (2usize, 10usize, 200.0f32),
                    ] {
                        let owned = (self.ext_hud.owned_weapons_mask & (1u32 << slot)) != 0
                            || hud.weapon_slot == slot;
                        if owned {
                            if let Some(p) = nh.q1_hip_weapons[h_idx].as_ref() {
                                draw_pic(ui, x0, y_ibar, vx, 8.0, p);
                            }
                        }
                    }
                } else if is_rogue {
                    // Authentic Rogue `sbar.c`: `r_lava..r_plasma` drawn at `(i+2)*24` (48, 72, 96, 120, 144)
                    for (r_idx, slot) in (0..5usize).zip(8..13usize) {
                        let owned = (self.ext_hud.owned_weapons_mask & (1u32 << slot)) != 0
                            || hud.weapon_slot == slot;
                        if owned {
                            if let Some(p) = nh.q1_rogue_weapons[r_idx].as_ref() {
                                draw_pic(ui, x0, y_ibar, ((r_idx + 2) * 24) as f32, 8.0, p);
                            }
                        }
                    }
                } else {
                    for (h_idx, slot) in [(0usize, 8usize), (1usize, 9usize), (2usize, 10usize)] {
                        let owned = (self.ext_hud.owned_weapons_mask & (1u32 << slot)) != 0
                            || hud.weapon_slot == slot;
                        if owned {
                            if let Some(p) = nh.q1_hip_weapons[h_idx].as_ref() {
                                draw_pic(ui, x0, y_ibar, (168 + h_idx * 24) as f32, 8.0, p);
                            }
                        }
                    }
                }
            } else if let Some(w_icons) = hud.weapon_icons {
                // Cross-family weapons on Q1 Ranger HUD: render owned Q2/Q3 weapon icons along `ibar`.
                let mut drawn = 0usize;
                for slot in 0..hud.weapon_count.min(12) {
                    let owned = (self.ext_hud.owned_weapons_mask & (1u32 << slot)) != 0
                        || hud.weapon_slot == slot;
                    if !owned {
                        continue;
                    }
                    let wname = self
                        .ext_hud
                        .weapon_names
                        .get(slot)
                        .map(String::as_str)
                        .unwrap_or("");
                    if let Some(icon) = w_icons.get(wname) {
                        let tint = if hud.weapon_slot == slot {
                            [1.0, 1.0, 1.0, 1.0]
                        } else {
                            [0.68, 0.68, 0.68, 0.90]
                        };
                        ui.draw_image(
                            &icon.image,
                            x0 + (4 + drawn * 22) as f32 * u,
                            y_ibar + 8.0 * u,
                            16.0 * u,
                            16.0 * u,
                            tint,
                        );
                        drawn += 1;
                        if drawn >= 8 {
                            break;
                        }
                    }
                }
            }
            // Small gold ammo counts (`sbar.c` lines 662-671: `conchars` glyphs `18 + digit` at `((6*i+1..3)*8 - 2 + 4, -24)`)
            if let Some(font) = hud.hud_font {
                let display_pools = if is_rogue && rogue_alt_active {
                    [
                        hud.ammo_pools[0],
                        self.ext_hud.q1_rogue_alt_ammo[0],
                        self.ext_hud.q1_rogue_alt_ammo[1],
                        self.ext_hud.q1_rogue_alt_ammo[2],
                    ]
                } else {
                    hud.ammo_pools
                };
                for (i, &raw_val) in display_pools.iter().enumerate() {
                    let val = raw_val.clamp(0, 999);
                    let num_str = format!("{val:3}");
                    for (c_idx, b) in num_str.bytes().enumerate() {
                        if b.is_ascii_digit() {
                            let gx = ((6 * i + 1 + c_idx) * 8) as f32 - 2.0 + 4.0;
                            ui.draw_conchars_glyph(
                                font,
                                x0 + gx * u,
                                y_ibar,
                                8.0 * u,
                                8.0 * u,
                                18 + (b - b'0'),
                                [1.0; 4],
                            );
                        }
                    }
                }
            }
            // Items (`sb_key1`, `sb_key2`, `sb_invis`, `sb_invuln`, `sb_suit`, `sb_quad` at `192 + i*16, -16`)
            // In Hipnotic `sbar.c`, keys relocate onto `sbar` at `(209, 3)` & `(209, 12)` and wetsuit/empathy occupy `(288, 8)` & `(304, 8)`.
            let item_active = [
                (self.ext_hud.keys_mask & 1) != 0,
                (self.ext_hud.keys_mask & 2) != 0,
                hud.invis_timer > 0.05,
                hud.invuln_timer > 0.05,
                hud.suit_timer > 0.05,
                hud.quad_timer > 0.05,
            ];
            for (i, &has) in item_active.iter().enumerate() {
                if !has {
                    continue;
                }
                if is_hipnotic && i < 2 {
                    if let Some(p) = nh.q1_items[i].as_ref() {
                        draw_pic(ui, x0, y_sbar, 209.0, if i == 0 { 3.0 } else { 12.0 }, p);
                    }
                } else if let Some(p) = nh.q1_items[i].as_ref() {
                    draw_pic(ui, x0, y_ibar, (192 + i * 16) as f32, 8.0, p);
                }
            }
            if is_hipnotic {
                if self.ext_hud.q1_hip_wetsuit_timer > 0.05 {
                    if let Some(p) = nh.q1_hip_items[0].as_ref() {
                        draw_pic(ui, x0, y_ibar, 288.0, 8.0, p);
                    }
                }
                if self.ext_hud.q1_hip_empathy_timer > 0.05 {
                    if let Some(p) = nh.q1_hip_items[1].as_ref() {
                        draw_pic(ui, x0, y_ibar, 304.0, 8.0, p);
                    }
                }
            } else if is_rogue {
                if self.ext_hud.q1_rogue_shield_timer > 0.05 {
                    if let Some(p) = nh.q1_rogue_items[0].as_ref() {
                        draw_pic(ui, x0, y_ibar, 288.0, 8.0, p);
                    }
                }
                if self.ext_hud.q1_rogue_antigrav_timer > 0.05 {
                    if let Some(p) = nh.q1_rogue_items[1].as_ref() {
                        draw_pic(ui, x0, y_ibar, 304.0, 8.0, p);
                    }
                }
            } else {
                // Episode Runes / Sigils (`sbar.c` lines 651-657: `sb_sigil1..4` at `(288 + i*8, -16)`, plus 5..6 for MG1)
                let sigil_slots = if self.ext_hud.q1_sigils >= 16 {
                    6usize
                } else {
                    4
                };
                for i in 0..sigil_slots {
                    if (self.ext_hud.q1_sigils & (1u8 << i)) != 0 {
                        if let Some(p) = nh.q1_sigils[i.min(3)].as_ref() {
                            let sx = if sigil_slots == 6 {
                                284.0 + i as f32 * 6.0
                            } else {
                                (288 + i * 8) as f32
                            };
                            draw_pic(ui, x0, y_ibar, sx, 8.0, p);
                        }
                    }
                }
            }
        }

        // 2. Bottom status bar (`Sbar_Draw` at `y = 0` -> `y_sbar`)
        if self.ext_hud.scoreboard_open || hud.health <= 0 {
            if let Some(sb) = nh.q1_scorebar.as_ref().or(nh.q1_sbar.as_ref()) {
                draw_pic(ui, x0, y_sbar, 0.0, 0.0, sb);
            }
            // Exact `Sbar_SoloScoreboard` (`sbar.c` lines 457-480)
            if let Some(font) = hud.hud_font {
                let m_str = format!("Monsters:{:3} /{:3}", hud.kills, hud.total_enemies);
                let s_str = format!("Secrets :{:3} /{:3}", hud.secrets_found, hud.total_secrets);
                let total_s = hud.level_time.max(0.0) as i32;
                let mins = total_s / 60;
                let secs = total_s % 60;
                let t_str = format!("Time :{:3}:{}{}", mins, secs / 10, secs % 10);
                ui.draw_conchars_text(
                    font,
                    x0 + 8.0 * u,
                    y_sbar + 4.0 * u,
                    8.0 * u,
                    [1.0; 4],
                    false,
                    &m_str,
                );
                ui.draw_conchars_text(
                    font,
                    x0 + 8.0 * u,
                    y_sbar + 12.0 * u,
                    8.0 * u,
                    [1.0; 4],
                    false,
                    &s_str,
                );
                ui.draw_conchars_text(
                    font,
                    x0 + 184.0 * u,
                    y_sbar + 4.0 * u,
                    8.0 * u,
                    [1.0; 4],
                    false,
                    &t_str,
                );
                let map_lbl = hud.map.trim_start_matches("maps/").trim_end_matches(".bsp");
                let lx = (232.0 - map_lbl.len() as f32 * 4.0).max(168.0);
                ui.draw_conchars_text(
                    font,
                    x0 + lx * u,
                    y_sbar + 12.0 * u,
                    8.0 * u,
                    [1.0; 4],
                    false,
                    map_lbl,
                );
            }
            return y_ibar;
        }

        if let Some(sbar) = nh.q1_sbar.as_ref() {
            draw_pic(ui, x0, y_sbar, 0.0, 0.0, sbar);
        }

        // Armor (`sbar.c` lines 968-997)
        if hud.invuln_timer > 0.05 {
            Self::draw_q1_sbar_num(ui, nh, x0, y_sbar, u, 24.0, 0.0, 666, 3, true);
            if let Some(disc) = nh.q1_disc.as_ref() {
                draw_pic(ui, x0, y_sbar, 0.0, 0.0, disc);
            }
        } else {
            Self::draw_q1_sbar_num(
                ui,
                nh,
                x0,
                y_sbar,
                u,
                24.0,
                0.0,
                hud.armor.max(0),
                3,
                hud.armor <= 25,
            );
            if hud.armor > 0 {
                // Authentic `WinQuake/sbar.c`: select `sb_armor1/2/3` strictly by armor tier (`armor_type`),
                // NEVER by numeric count (50 Red Armor must still show Red Armor!).
                let armor_idx = if hud.armor_type >= 0.75 {
                    2
                } else if hud.armor_type >= 0.55 {
                    1
                } else {
                    0
                };
                if let Some(p) = nh.q1_armor[armor_idx].as_ref() {
                    draw_pic(ui, x0, y_sbar, 0.0, 0.0, p);
                }
            }
        }

        // Face (`Sbar_DrawFace` in `sbar.c` lines 884-919 at `(112, 0)`)
        let face_pic = if hud.invis_timer > 0.05 && hud.invuln_timer > 0.05 {
            nh.q1_face_invis_invuln.as_ref()
        } else if hud.quad_timer > 0.05 {
            nh.q1_face_quad.as_ref()
        } else if hud.invis_timer > 0.05 {
            nh.q1_face_invis.as_ref()
        } else if hud.invuln_timer > 0.05 {
            nh.q1_face_invuln.as_ref()
        } else {
            let f = if hud.health >= 100 {
                4
            } else {
                (hud.health.clamp(0, 99) / 20) as usize
            };
            if hud.damage_flash > 0.05 {
                nh.q1_faces_pain[f].as_ref().or(nh.q1_faces[f].as_ref())
            } else {
                nh.q1_faces[f].as_ref()
            }
        };
        if let Some(face) = face_pic {
            draw_pic(ui, x0, y_sbar, 112.0, 0.0, face);
        }

        // Health (`sbar.c` line 1003 at `(136, 0)`)
        Self::draw_q1_sbar_num(
            ui,
            nh,
            x0,
            y_sbar,
            u,
            136.0,
            0.0,
            hud.health.max(0),
            3,
            hud.health <= 25,
        );

        // Active ammo icon (`sbar.c` lines 1026-1034 at `(224, 0)`) + count (`(248, 0)`)
        // Includes Rogue alt-ammo icons with the original `sbar.c` swapped Lava Nails / Multi Rockets bug fixed!
        if let Some(ammo_val) = hud.ammo {
            if self.ext_hud.weapon_family == GameFamily::Q1 {
                let pic = match hud.weapon {
                    "LAVA NAILGUN" | "SUPER LAVA NAILGUN" => {
                        nh.q1_rogue_ammo[0].as_ref().or(nh.q1_ammo[1].as_ref())
                    }
                    "MULTI-GRENADE" | "MULTI-ROCKET" => {
                        nh.q1_rogue_ammo[1].as_ref().or(nh.q1_ammo[2].as_ref())
                    }
                    "PLASMA GUN" => nh.q1_rogue_ammo[2].as_ref().or(nh.q1_ammo[3].as_ref()),
                    "SHOTGUN" | "SUPER SHOTGUN" => nh.q1_ammo[0].as_ref(),
                    "NAILGUN" | "SUPER NAILGUN" => nh.q1_ammo[1].as_ref(),
                    "GRENADE LAUNCHER" | "ROCKET LAUNCHER" | "PROXIMITY GUN" => {
                        nh.q1_ammo[2].as_ref()
                    }
                    "LIGHTNING GUN" | "LASER CANNON" => nh.q1_ammo[3].as_ref(),
                    _ => None,
                };
                if let Some(p) = pic {
                    draw_pic(ui, x0, y_sbar, 224.0, 0.0, p);
                }
            } else if let Some(icon) = hud.ammo_icon.or(hud.weapon_icon) {
                let ih = 24.0 * u;
                let iw = (ih * icon.aspect.clamp(0.4, 2.0)).min(24.0 * u);
                ui.draw_image(&icon.image, x0 + 224.0 * u, y_sbar, iw, ih, [1.0; 4]);
            }
            Self::draw_q1_sbar_num(
                ui,
                nh,
                x0,
                y_sbar,
                u,
                248.0,
                0.0,
                ammo_val.max(0),
                3,
                ammo_val <= 10,
            );
        }

        y_ibar
    }

    /// Helper: exact Quake 2 `cl_scrn.c` `SCR_DrawField` (`CHAR_WIDTH = 16`, real `pics/num_*.pcx` & `anum_*.pcx`).
    #[allow(clippy::too_many_arguments)]
    fn draw_q2_field(
        ui: &mut OverlayBuilder,
        nh: &NativeHudAssets,
        x: f32,
        y: f32,
        u: f32,
        red: bool,
        width: usize,
        value: i32,
    ) {
        let s = format!("{value}");
        let bytes = s.as_bytes();
        let l = bytes.len().min(width);
        let mut cur_x = x + (2.0 + 16.0 * (width - l) as f32) * u;
        let bank = if red { &nh.q2_anums } else { &nh.q2_nums };
        for &b in &bytes[..l] {
            let frame = if b == b'-' {
                10
            } else if b.is_ascii_digit() {
                (b - b'0') as usize
            } else {
                cur_x += 16.0 * u;
                continue;
            };
            if let Some(pic) = bank[frame].as_ref() {
                ui.draw_image(
                    &pic.image,
                    cur_x,
                    y,
                    pic.width as f32 * u,
                    pic.height as f32 * u,
                    [1.0; 4],
                );
            }
            cur_x += 16.0 * u;
        }
    }

    /// 100% Authentic Quake II `single_statusbar` (`game/g_spawn.c` + `client/cl_scrn.c`):
    /// crisp floating `pics/num_*.pcx` / `anum_*.pcx` numerals + `pics/i_health.pcx`, `pics/a_*.pcx`,
    /// `pics/i_*armor.pcx`, `pics/field_3.pcx` flash, and powerup timers — ZERO boxes!
    #[allow(clippy::too_many_arguments)]
    fn draw_q2_native_hud(
        &self,
        ui: &mut OverlayBuilder,
        _assets: &OverlayAssets,
        body_font: Option<&ProportionalFont>,
        title_font: Option<&ProportionalFont>,
        w: f32,
        h: f32,
        hud: &HudStats<'_>,
        now_ms: f64,
    ) -> f32 {
        let Some(nh) = hud.native_hud.filter(|n| n.q2_nums[0].is_some()) else {
            let (base_s, fx, fy) = fit_ui(w, h);
            let gs = self.ext_hud.hud_scale.clamp(0.5, 2.0);
            return self.draw_compact_hud(
                ui,
                body_font,
                title_font,
                base_s,
                fx,
                fy,
                gs,
                base_s * gs,
                hud,
            );
        };
        // Authentic Quake II `cl_scrn.c` widescreen status bar scale matching classic proportions.
        let base_u = (h / 400.0).min(w / 700.0).max(1.0);
        let u = (base_u * self.ext_hud.hud_scale).clamp(1.0, (w / 320.0).max(1.0));
        // If a server/mod provided a custom Q2 layout string, evaluate it via authentic `SCR_ExecuteLayoutString`.
        if let Some(layout_str) = self.ext_hud.q2_layout_string.as_deref() {
            let mut stats = [0i16; 32];
            stats[1] = hud.health.clamp(0, i16::MAX as i32) as i16;
            stats[3] = hud.ammo.unwrap_or(0).clamp(0, i16::MAX as i32) as i16;
            stats[5] = hud.armor.clamp(0, i16::MAX as i32) as i16;
            stats[14] = hud.kills.clamp(0, i16::MAX as i32) as i16;
            let cs = std::collections::HashMap::new();
            let names: Vec<String> = self
                .ext_hud
                .scoreboard_rows
                .iter()
                .map(|r| r.name.clone())
                .collect();
            let ops = quake_core::seats_fx_hud::execute_q2_layout_string(
                layout_str,
                (w / u).round() as i32,
                (h / u).round() as i32,
                &stats,
                &cs,
                &names,
            );
            for op in ops {
                match op {
                    quake_core::seats_fx_hud::Q2LayoutOp::Num {
                        x,
                        y,
                        width,
                        value,
                        color,
                    } => {
                        Self::draw_q2_field(
                            ui,
                            nh,
                            x as f32 * u,
                            y as f32 * u,
                            u,
                            color != 0,
                            width,
                            value,
                        );
                    }
                    quake_core::seats_fx_hud::Q2LayoutOp::Text {
                        x,
                        y,
                        text,
                        alt_color,
                        ..
                    } => {
                        let col = if alt_color {
                            [0.45, 0.96, 0.45, 1.0]
                        } else {
                            [1.0, 1.0, 1.0, 1.0]
                        };
                        Self::draw_hud_text_helper(
                            ui,
                            body_font,
                            title_font,
                            hud,
                            x as f32 * u,
                            y as f32 * u,
                            8.0 * u,
                            col,
                            &text,
                        );
                    }
                    quake_core::seats_fx_hud::Q2LayoutOp::Pic { x, y, name } => {
                        let pic = match name.as_str() {
                            "i_health" => nh.q2_health.as_ref(),
                            "i_bodyarmor" => nh.q2_armors[2].as_ref(),
                            "i_combatarmor" => nh.q2_armors[1].as_ref(),
                            "i_jacketarmor" => nh.q2_armors[0].as_ref(),
                            "p_quad" => nh.q2_powerups[0].as_ref(),
                            "p_invulnerability" => nh.q2_powerups[1].as_ref(),
                            "p_envirosuit" => nh.q2_powerups[2].as_ref(),
                            _ => None,
                        };
                        if let Some(p) = pic {
                            ui.draw_image(
                                &p.image,
                                x as f32 * u,
                                y as f32 * u,
                                p.width as f32 * u,
                                p.height as f32 * u,
                                [1.0; 4],
                            );
                        }
                    }
                    quake_core::seats_fx_hud::Q2LayoutOp::ClientBlock {
                        x,
                        y,
                        name,
                        score,
                        ping,
                        ..
                    }
                    | quake_core::seats_fx_hud::Q2LayoutOp::CtfBlock {
                        x,
                        y,
                        name,
                        score,
                        ping,
                        ..
                    } => {
                        let line = format!("{name}  {score}  {ping}ms");
                        Self::draw_hud_text_helper(
                            ui,
                            body_font,
                            title_font,
                            hud,
                            x as f32 * u,
                            y as f32 * u,
                            8.0 * u,
                            [0.95, 0.95, 0.95, 1.0],
                            &line,
                        );
                    }
                }
            }
            return (h - 50.0 * u).round();
        }
        let xv = |v: f32| (w * 0.5 - 160.0 * u + v * u).round();
        let xl = |v: f32| (v * u).round();
        let xr = |v: f32| (w + v * u).round();
        let yt = |v: f32| (v * u).round();
        let yb = |v: f32| (h + v * u).round();
        // Exact Q2 / Q2 Rerelease `cg_screen.cpp:801` 500ms blink period (1 Hz): `(CL_ClientTime() % 1000) < 500`.
        let blink = ((now_ms as u64) % 1000) < 500;

        let draw_pic = |ui: &mut OverlayBuilder, x: f32, y: f32, pic: &HudIcon| {
            ui.draw_image(
                &pic.image,
                x,
                y,
                pic.width as f32 * u,
                pic.height as f32 * u,
                [1.0; 4],
            );
        };

        let y_row = yb(-24.0);

        // Health: `xv 0 hnum`, `xv 50 pic i_health` (`g_spawn.c` + `cg_screen.cpp:1029-1035`).
        // `field_3` flashes ONLY when `STAT_FLASHES` bit 1 (health) or its short flash timer is set!
        let hp_flash = (self.ext_hud.q2_stat_flashes & 1) != 0
            || self.ext_hud.q2_health_flash_timer > 0.01
            || hud.damage_flash > 0.15;
        if hp_flash {
            if let Some(f3) = nh.q2_field3.as_ref() {
                draw_pic(ui, xv(0.0), y_row, f3);
            }
        }
        let hp_red = hud.health <= 0 || (hud.health <= 25 && blink);
        Self::draw_q2_field(ui, nh, xv(0.0), y_row, u, hp_red, 3, hud.health.max(0));
        if let Some(hp_pic) = nh.q2_health.as_ref() {
            draw_pic(ui, xv(50.0), y_row, hp_pic);
        }

        // Ammo: `if 2: xv 100 anum, xv 150 pic 2` (hidden for infinite Blaster).
        // `field_3` flashes ONLY on `STAT_FLASHES` bit 4 (ammo), NEVER continuously on low ammo!
        if let Some(ammo_val) = hud.ammo {
            let ammo_red = ammo_val <= 5 && blink;
            let ammo_flash =
                (self.ext_hud.q2_stat_flashes & 4) != 0 || self.ext_hud.q2_ammo_flash_timer > 0.01;
            if ammo_flash {
                if let Some(f3) = nh.q2_field3.as_ref() {
                    draw_pic(ui, xv(100.0), y_row, f3);
                }
            }
            Self::draw_q2_field(ui, nh, xv(100.0), y_row, u, ammo_red, 3, ammo_val.max(0));
            if let Some(a_pic) = hud.ammo_icon.or(hud.weapon_icon) {
                let ih = 24.0 * u;
                let iw = (ih * a_pic.aspect.clamp(0.5, 2.0)).min(24.0 * u);
                ui.draw_image(&a_pic.image, xv(150.0), y_row, iw, ih, [1.0; 4]);
            }
        }

        // Armor: `if 4: xv 200 rnum, xv 250 pic 4`.
        // `field_3` flashes ONLY on `STAT_FLASHES` bit 2 (armor), NEVER continuously on low armor!
        if hud.armor > 0 || self.ext_hud.power_shield_active {
            let armor_flash =
                (self.ext_hud.q2_stat_flashes & 2) != 0 || self.ext_hud.q2_armor_flash_timer > 0.01;
            if armor_flash {
                if let Some(f3) = nh.q2_field3.as_ref() {
                    draw_pic(ui, xv(200.0), y_row, f3);
                }
            }
            if hud.armor > 0 {
                Self::draw_q2_field(ui, nh, xv(200.0), y_row, u, false, 3, hud.armor);
            }
            let arm_pic = if self.ext_hud.power_shield_active {
                nh.q2_powershield.as_ref().or(nh.q2_armors[2].as_ref())
            } else if hud.armor > 0 {
                let armor_idx = if hud.armor_type >= 0.75 {
                    2
                } else if hud.armor_type >= 0.55 {
                    1
                } else {
                    0
                };
                nh.q2_armors[armor_idx]
                    .as_ref()
                    .or(nh.q2_armors[0].as_ref())
            } else {
                None
            };
            if let Some(arm_pic) = arm_pic {
                draw_pic(ui, xv(250.0), y_row, arm_pic);
            }
        }

        // Row `yb -50`: Active Q2 / Q2 Rerelease powerup timers (`quad`, `invuln`, `suit`,
        // `ir`, `double`, `quadfire`, `invisibility`, `rebreather`, `silencer`).
        let y_top = yb(-50.0);
        let q2_timers: [(i32, Option<&HudIcon>, &str); 9] = [
            (
                if hud.quad_timer > 0.05 {
                    hud.quad_timer.ceil() as i32
                } else {
                    0
                },
                nh.q2_powerups[0].as_ref(),
                "QD",
            ),
            (
                if hud.invuln_timer > 0.05 {
                    hud.invuln_timer.ceil() as i32
                } else {
                    0
                },
                nh.q2_powerups[1].as_ref(),
                "IN",
            ),
            (
                if hud.suit_timer > 0.05 {
                    hud.suit_timer.ceil() as i32
                } else {
                    0
                },
                nh.q2_powerups[2].as_ref(),
                "EN",
            ),
            (
                if self.ext_hud.q2_ir_timer > 0.05 {
                    self.ext_hud.q2_ir_timer.ceil() as i32
                } else {
                    0
                },
                nh.q2_extra_powerups[0].as_ref(),
                "IR",
            ),
            (
                if self.ext_hud.q2_double_timer > 0.05 {
                    self.ext_hud.q2_double_timer.ceil() as i32
                } else {
                    0
                },
                nh.q2_extra_powerups[1].as_ref(),
                "2X",
            ),
            (
                if self.ext_hud.q2_quadfire_timer > 0.05 {
                    self.ext_hud.q2_quadfire_timer.ceil() as i32
                } else {
                    0
                },
                nh.q2_extra_powerups[2].as_ref(),
                "QF",
            ),
            (
                if hud.invis_timer > 0.05 {
                    hud.invis_timer.ceil() as i32
                } else {
                    0
                },
                nh.q2_extra_powerups[3].as_ref(),
                "IV",
            ),
            (
                if self.ext_hud.q2_rebreather_timer > 0.05 {
                    self.ext_hud.q2_rebreather_timer.ceil() as i32
                } else {
                    0
                },
                nh.q2_extra_powerups[4].as_ref(),
                "RB",
            ),
            (
                self.ext_hud.q2_silencer_shots.max(0),
                nh.q2_extra_powerups[5].as_ref(),
                "SL",
            ),
        ];
        let mut timer_row = 0usize;
        for (val, icon, tag) in q2_timers {
            if val <= 0 {
                continue;
            }
            let ty = yb(-50.0 - (timer_row as f32) * 26.0);
            Self::draw_q2_field(ui, nh, xv(262.0), ty, u, false, 2, val.min(99));
            if let Some(ppic) = icon {
                draw_pic(ui, xv(296.0), ty, ppic);
            } else {
                Self::draw_hud_text_helper(
                    ui,
                    body_font,
                    title_font,
                    hud,
                    xv(296.0),
                    ty + 6.0 * u,
                    8.0 * u,
                    [0.95, 0.85, 0.35, 1.0],
                    tag,
                );
            }
            timer_row += 1;
            if timer_row >= 3 {
                break;
            }
        }

        // Authentic Q2 Official CTF `ctf_statusbar` (`quake-2/ctf/g_ctf.c:75-210`):
        let is_q2_ctf = self.ext_hud.match_rules.eq_ignore_ascii_case("ctf")
            || self.ext_hud.match_rules.eq_ignore_ascii_case("lmctf")
            || self.ext_hud.q2_ctf_team != 0
            || self.ext_hud.carrying_flag.is_some();
        if is_q2_ctf {
            // Frags: `xr -50, yt 2, num 3`
            Self::draw_q2_field(ui, nh, xr(-50.0), yt(2.0), u, false, 3, hud.kills);

            // Tech icon: `yb -129, xr -26` (`tech1..tech4`)
            if let Some(tech_idx) = self.ext_hud.q2_ctf_tech.filter(|&i| i < 4) {
                if let Some(tpic) = nh.q2_ctf_techs[tech_idx as usize].as_ref() {
                    draw_pic(ui, xr(-26.0), yb(-129.0), tpic);
                } else {
                    let lbl = format!("T{}", tech_idx + 1);
                    ui.fill_rect(
                        xr(-26.0),
                        yb(-129.0),
                        24.0 * u,
                        24.0 * u,
                        [0.1, 0.12, 0.16, 0.85],
                    );
                    Self::draw_hud_text_helper(
                        ui,
                        body_font,
                        title_font,
                        hud,
                        xr(-23.0),
                        yb(-122.0),
                        8.0 * u,
                        [0.95, 0.85, 0.35, 1.0],
                        &lbl,
                    );
                }
            }

            // Red team flag state (`i_ctf1` / `i_ctf1d` / `i_ctf1t`) & capture count: `yb -102, xr -26 / xr -62`
            let rstate = (self.ext_hud.q2_ctf_red_flag_state as usize).min(2);
            if let Some(rpic) = nh.q2_ctf_team1[rstate]
                .as_ref()
                .or(nh.q2_ctf_team1[0].as_ref())
            {
                draw_pic(ui, xr(-26.0), yb(-102.0), rpic);
            } else {
                ui.fill_rect(
                    xr(-26.0),
                    yb(-102.0),
                    24.0 * u,
                    24.0 * u,
                    [0.75, 0.14, 0.12, 0.88],
                );
            }
            Self::draw_q2_field(
                ui,
                nh,
                xr(-62.0),
                yb(-102.0),
                u,
                false,
                2,
                self.ext_hud.red_score,
            );
            if self.ext_hud.q2_ctf_team == 1 {
                if let Some(jpic) = nh.q2_ctf_joined.as_ref() {
                    draw_pic(ui, xr(-28.0), yb(-104.0), jpic);
                } else {
                    ui.fill_rect(
                        xr(-28.0),
                        yb(-104.0),
                        28.0 * u,
                        2.0 * u,
                        [1.0, 0.9, 0.2, 1.0],
                    );
                }
            }

            // Blue team flag state (`i_ctf2` / `i_ctf2d` / `i_ctf2t`) & capture count: `yb -75, xr -26 / xr -62`
            let bstate = (self.ext_hud.q2_ctf_blue_flag_state as usize).min(2);
            if let Some(bpic) = nh.q2_ctf_team2[bstate]
                .as_ref()
                .or(nh.q2_ctf_team2[0].as_ref())
            {
                draw_pic(ui, xr(-26.0), yb(-75.0), bpic);
            } else {
                ui.fill_rect(
                    xr(-26.0),
                    yb(-75.0),
                    24.0 * u,
                    24.0 * u,
                    [0.14, 0.34, 0.82, 0.88],
                );
            }
            Self::draw_q2_field(
                ui,
                nh,
                xr(-62.0),
                yb(-75.0),
                u,
                false,
                2,
                self.ext_hud.blue_score,
            );
            if self.ext_hud.q2_ctf_team == 2 {
                if let Some(jpic) = nh.q2_ctf_joined.as_ref() {
                    draw_pic(ui, xr(-28.0), yb(-77.0), jpic);
                } else {
                    ui.fill_rect(
                        xr(-28.0),
                        yb(-77.0),
                        28.0 * u,
                        2.0 * u,
                        [1.0, 0.9, 0.2, 1.0],
                    );
                }
            }

            // Have flag indicator: `yt 26, xr -24` (flashing)
            if let Some(flag_team) = self.ext_hud.carrying_flag {
                if blink {
                    let fpic = if flag_team == 0 {
                        nh.q2_ctf_team1[0].as_ref()
                    } else {
                        nh.q2_ctf_team2[0].as_ref()
                    };
                    if let Some(pic) = fpic {
                        draw_pic(ui, xr(-24.0), yt(26.0), pic);
                    } else {
                        let col = if flag_team == 0 {
                            [0.9, 0.2, 0.2, 0.9]
                        } else {
                            [0.2, 0.45, 0.95, 0.9]
                        };
                        ui.fill_rect(xr(-24.0), yt(26.0), 22.0 * u, 22.0 * u, col);
                    }
                }
            }

            // Crosshair player ID (`STAT_CTF_ID_VIEW`): `xv 0, yb -58, "Viewing", xv 64, name`
            if let Some(id_name) = self.ext_hud.q2_ctf_id_view.as_deref() {
                if !id_name.is_empty() {
                    Self::draw_hud_text_helper(
                        ui,
                        body_font,
                        title_font,
                        hud,
                        xv(0.0),
                        yb(-58.0),
                        8.0 * u,
                        [0.85, 0.95, 0.85, 1.0],
                        "Viewing",
                    );
                    Self::draw_hud_text_helper(
                        ui,
                        body_font,
                        title_font,
                        hud,
                        xv(64.0),
                        yb(-58.0),
                        8.0 * u,
                        [1.0, 1.0, 1.0, 1.0],
                        id_name,
                    );
                }
            }

            // Match clock / state (`STAT_CTF_MATCH`): `xl 0, yb -78`
            if let Some(clock) = self.ext_hud.q2_ctf_match_clock.as_deref() {
                if !clock.is_empty() {
                    Self::draw_hud_text_helper(
                        ui,
                        body_font,
                        title_font,
                        hud,
                        xl(4.0),
                        yb(-78.0),
                        8.0 * u,
                        [1.0, 0.92, 0.65, 1.0],
                        clock,
                    );
                }
            }
        }

        y_top
    }

    /// Q2 Rerelease `health_bars`, `story`, 19-row `CG_DrawInventory`, and `0.04`s/char typewriter centerprint
    /// (`rerelease/cg_screen.cpp:498-617, 1574-1713`).
    #[allow(clippy::too_many_arguments)]
    fn draw_q2_rerelease_overlays(
        &self,
        ui: &mut OverlayBuilder,
        body_font: Option<&ProportionalFont>,
        title_font: Option<&ProportionalFont>,
        w: f32,
        h: f32,
        scale: f32,
        hud: &HudStats<'_>,
        now_ms: f64,
    ) {
        let s = scale.clamp(0.8, 3.0);

        // 1. Boss `health_bars` (`target_healthbar`) & `target_poi` compass: STRICTLY Rerelease-only!
        let has_boss_bar =
            self.ext_hud.is_rerelease && self.ext_hud.q2_health_bars.iter().any(|b| b.is_some());
        if has_boss_bar {
            let mut y = 24.0 * s;
            let bar_w = (w * 0.5).clamp(160.0, 480.0);
            let bar_h = (6.0 * s).clamp(5.0, 16.0);
            let x = (w - bar_w) * 0.5;
            let px = (12.0 * s).clamp(11.0, 22.0);
            for (bar_idx, pct_opt) in self.ext_hud.q2_health_bars.iter().copied().enumerate() {
                let Some(pct) = pct_opt else {
                    continue;
                };
                let bar_name =
                    self.ext_hud.q2_health_bar_names[bar_idx]
                        .as_deref()
                        .or(if bar_idx == 0 {
                            self.ext_hud.q2_health_bar_name.as_deref()
                        } else {
                            None
                        });
                if let Some(name) = bar_name.filter(|n| !n.is_empty()) {
                    let tw = OverlayBuilder::measure_text(title_font.or(body_font), px, name);
                    Self::draw_hud_text_helper(
                        ui,
                        body_font,
                        title_font,
                        hud,
                        (w - tw) * 0.5,
                        y,
                        px,
                        [1.0, 0.94, 0.84, 1.0],
                        name,
                    );
                    y += px * 1.4;
                }
                let frac = pct.clamp(0.0, 1.0);
                ui.fill_rect(
                    x - 1.0,
                    y - 1.0,
                    bar_w + 2.0,
                    bar_h + 2.0,
                    [0.0, 0.0, 0.0, 1.0],
                );
                if frac > 0.0 {
                    ui.fill_rect(x, y, bar_w * frac, bar_h, [0.92, 0.14, 0.12, 1.0]);
                }
                if frac < 1.0 {
                    ui.fill_rect(
                        x + bar_w * frac,
                        y,
                        bar_w * (1.0 - frac),
                        bar_h,
                        [80.0 / 255.0, 80.0 / 255.0, 80.0 / 255.0, 1.0],
                    );
                }
                y += bar_h * 2.5;
            }
        }
        if self.ext_hud.is_rerelease {
            if let Some(poi) = self.ext_hud.rerelease_poi_label.as_deref() {
                let bearing = self
                    .ext_hud
                    .rerelease_poi_angle_deg
                    .map(|deg| format!(" ({:.0} deg)", deg))
                    .unwrap_or_default();
                let label = format!("POI: {poi}{bearing}");
                let px = (10.5 * s).clamp(10.0, 18.0);
                let tw = OverlayBuilder::measure_text(body_font, px, &label);
                Self::draw_hud_text_helper(
                    ui,
                    body_font,
                    title_font,
                    hud,
                    (w - tw) * 0.5,
                    10.0 * s,
                    px,
                    [0.95, 0.84, 0.36, 1.0],
                    &label,
                );
            }
        }

        // 2. Centered `story` overlay (`CONFIG_STORY`) — Rerelease-only.
        if self.ext_hud.is_rerelease {
            if let Some(story) = self.ext_hud.q2_story_text.as_deref() {
                if !story.is_empty() {
                    let px = (13.0 * s).clamp(11.0, 22.0);
                    let lines = wrap_words(story, 44);
                    let line_h = px * 1.4;
                    let total_h = lines.len() as f32 * line_h;
                    let mut sy = (h - total_h) * 0.5;
                    for line in &lines {
                        let tw = OverlayBuilder::measure_text(body_font, px, line);
                        Self::draw_hud_text_helper(
                            ui,
                            body_font,
                            title_font,
                            hud,
                            (w - tw) * 0.5,
                            sy,
                            px,
                            [1.0, 1.0, 1.0, 1.0],
                            line,
                        );
                        sy += line_h;
                    }
                }
            }
        }

        // 3. `SCR_CenterPrint`: INSTANT in Classic Q1/Q2/Q3 (no Rerelease fade/typewriter bleed!);
        //    typewriter (`scr_printspeed = 0.04`s/char) only when `is_rerelease` and `!centerprint_instant`.
        if let Some(cp) = self.ext_hud.centerprint_text.as_deref() {
            let instant = self.ext_hud.centerprint_instant
                || quake_core::seats_fx_hud::centerprint_is_instant(self.ext_hud.is_rerelease);
            if let Some(visible) =
                q2_typewriter_visible_chars(cp, self.ext_hud.centerprint_elapsed, instant)
            {
                let revealed: String = cp.chars().take(visible).collect();
                let lines: Vec<&str> = revealed.lines().collect();
                let px = (12.0 * s).clamp(10.0, 20.0);
                let line_h = px * 1.35;
                let mut cy = if lines.len() <= 4 { h * 0.22 } else { 48.0 * s };
                for line in &lines {
                    let tw = OverlayBuilder::measure_text(body_font, px, line);
                    Self::draw_hud_text_helper(
                        ui,
                        body_font,
                        title_font,
                        hud,
                        (w - tw) * 0.5,
                        cy,
                        px,
                        [0.98, 0.96, 0.88, 1.0],
                        line,
                    );
                    cy += line_h;
                }
            }
        }

        // 4. Q2 `cl_inv.c` `CL_DrawInventory` (`17` rows in Classic Q2, `19` rows in Rerelease).
        if self.ext_hud.q2_inventory_open {
            let display_items: usize = if self.ext_hud.is_rerelease { 19 } else { 17 };
            let row_h = (11.0 * s).clamp(10.0, 20.0);
            let box_w = (256.0 * s).min(w - 32.0);
            let box_h = (display_items as f32 + 2.5) * row_h;
            let x0 = ((w - box_w) * 0.5).round();
            let y0 = ((h - box_h) * 0.5).round();
            ui.fill_rect(x0, y0, box_w, box_h, [0.05, 0.06, 0.07, 0.90]);
            ui.fill_rect(x0, y0, box_w, 2.0, [0.55, 0.65, 0.35, 0.95]);
            ui.fill_rect(x0, y0 + box_h - 2.0, box_w, 2.0, [0.55, 0.65, 0.35, 0.95]);
            Self::draw_hud_text_helper(
                ui,
                body_font,
                title_font,
                hud,
                x0 + 12.0 * s,
                y0 + 5.0 * s,
                row_h * 0.85,
                [0.82, 0.95, 0.58, 1.0],
                "INVENTORY",
            );
            let items = &self.ext_hud.q2_inventory_items;
            let sel = self
                .ext_hud
                .q2_inventory_selected
                .min(items.len().saturating_sub(1));
            let top = sel.saturating_sub(display_items / 2);
            let cursor_on = (((now_ms as u64) / 100) & 1) != 0;
            for (row_i, (item_idx, (name, qty))) in items
                .iter()
                .enumerate()
                .skip(top)
                .take(display_items)
                .enumerate()
            {
                let ry = y0 + (row_i as f32 + 1.8) * row_h;
                let is_sel = item_idx == sel;
                let col = if is_sel {
                    [1.0, 0.92, 0.42, 1.0]
                } else {
                    [0.92, 0.94, 0.96, 0.95]
                };
                if is_sel && cursor_on {
                    Self::draw_hud_text_helper(
                        ui,
                        body_font,
                        title_font,
                        hud,
                        x0 + 6.0 * s,
                        ry,
                        row_h * 0.8,
                        col,
                        ">",
                    );
                }
                let line = format!("{qty:3} {name}");
                Self::draw_hud_text_helper(
                    ui,
                    body_font,
                    title_font,
                    hud,
                    x0 + 18.0 * s,
                    ry,
                    row_h * 0.8,
                    col,
                    &line,
                );
            }
        }
    }

    /// Helper: exact Quake III Arena `cg_draw.c` `CG_DrawField` (`CHAR_WIDTH=32, CHAR_HEIGHT=48`, real `*_32b.tga` digits).
    #[allow(clippy::too_many_arguments)]
    fn draw_q3_field(
        ui: &mut OverlayBuilder,
        nh: &NativeHudAssets,
        ox: f32,
        oy: f32,
        u: f32,
        vx: f32,
        vy: f32,
        width: usize,
        value: i32,
        color: [f32; 4],
    ) {
        let clamped = match width {
            1 => value.clamp(0, 9),
            2 => value.clamp(-9, 99),
            3 => value.clamp(-99, 999),
            4 => value.clamp(-999, 9999),
            _ => value,
        };
        let s = format!("{clamped}");
        let bytes = s.as_bytes();
        let l = bytes.len().min(width);
        let mut cur_x = vx + 2.0 + 32.0 * (width - l) as f32;
        for &b in &bytes[..l] {
            let frame = if b == b'-' {
                10
            } else if b.is_ascii_digit() {
                (b - b'0') as usize
            } else {
                cur_x += 32.0;
                continue;
            };
            if let Some(pic) = nh.q3_nums[frame].as_ref() {
                ui.draw_image(
                    &pic.image,
                    ox + cur_x * u,
                    oy + vy * u,
                    32.0 * u,
                    48.0 * u,
                    color,
                );
            }
            cur_x += 32.0;
        }
    }

    /// 100% Authentic Quake III Arena `cgame/cg_draw.c` + `cg_weapons.c` HUD rendered directly from
    /// `pak0.pk3` assets: `gfx/2d/numbers/*_32b.tga`, `icons/icona_*.tga`, `icons/iconr_*.tga`,
    /// `icons/iconw_*.tga`, `gfx/2d/select.tga`, `models/players/*/icon_default.tga`, and `bigchars.tga`.
    #[allow(clippy::too_many_arguments)]
    fn draw_q3_native_hud(
        &self,
        ui: &mut OverlayBuilder,
        assets: &OverlayAssets,
        body_font: Option<&ProportionalFont>,
        title_font: Option<&ProportionalFont>,
        w: f32,
        h: f32,
        hud: &HudStats<'_>,
        now_ms: f64,
    ) -> f32 {
        // Authentic `cg_draw.c`: hide bottom status bar while dead (`health <= 0`) or behind Tab scoreboard.
        if hud.health <= 0 || self.ext_hud.scoreboard_open {
            return h;
        }
        let Some(nh) = hud.native_hud.filter(|n| n.q3_nums[0].is_some()) else {
            let (base_s, fx, fy) = fit_ui(w, h);
            let gs = self.ext_hud.hud_scale.clamp(0.5, 2.0);
            return self.draw_compact_hud(
                ui,
                body_font,
                title_font,
                base_s,
                fx,
                fy,
                gs,
                base_s * gs,
                hud,
            );
        };
        let cb = self.ext_hud.colorblind_mode.as_str();
        // Exact Q3 `colors[4][4]` (`cg_draw.c` lines 536-541)
        let q3_normal = apply_colorblind_tint([1.0, 0.69, 0.0, 1.0], cb);
        let q3_low = apply_colorblind_tint([1.0, 0.2, 0.2, 1.0], cb);
        let q3_firing = [0.5, 0.5, 0.5, 1.0];
        let q3_white = [1.0, 1.0, 1.0, 1.0];

        let u = ((w / 640.0).min(h / 480.0) * self.ext_hud.hud_scale).clamp(0.6, 3.5);
        let ox = ((w - 640.0 * u) * 0.5).round();
        let oy = (h - 480.0 * u).round();
        let blink = (((now_ms as u64) >> 8) & 1) != 0;

        // 1. Ammo (`cg_draw.c` lines 600-629: `CG_DrawField(0, 432, 3, value)`, icon at `(100, 432)` 48x48)
        if let Some(ammo_val) = hud.ammo {
            let ammo_col = if hud.firing {
                q3_firing
            } else if ammo_val <= 0 {
                q3_low
            } else {
                q3_normal
            };
            Self::draw_q3_field(ui, nh, ox, oy, u, 0.0, 432.0, 3, ammo_val.max(0), ammo_col);
            if let Some(icon) = hud.ammo_icon.or(hud.weapon_icon) {
                ui.draw_image(
                    &icon.image,
                    ox + 100.0 * u,
                    oy + 432.0 * u,
                    48.0 * u,
                    48.0 * u,
                    [1.0; 4],
                );
            }
        }

        // 2. Health (`cg_draw.c` lines 634-649: `CG_DrawField(185, 432, 3, value)` + 3D Head at `(285, 480-size)`)
        let hp_col = if hud.health > 100 {
            q3_white
        } else if hud.health > 25 {
            q3_normal
        } else if hud.health > 0 {
            if blink {
                q3_low
            } else {
                q3_normal
            }
        } else {
            q3_low
        };
        Self::draw_q3_field(
            ui,
            nh,
            ox,
            oy,
            u,
            185.0,
            432.0,
            3,
            hud.health.max(0),
            hp_col,
        );
        // Exact `CG_DrawStatusBarHead`: 60x60 base, stretches up to 1.5x during damage kick (`cg_draw.c` line 436)
        // Prefer live 3D turntable portrait when available, falling back to `icon_default.tga`.
        let head_sz = 60.0 * (1.0 + hud.damage_flash.clamp(0.0, 1.0) * 0.5);
        let head_x = 285.0 - (head_sz - 60.0) * 0.5;
        let head_y = 480.0 - head_sz;
        if let Some(tt) = assets.turntable.as_ref().filter(|t| t.has_content()) {
            ui.draw_image(
                &tt.image,
                ox + head_x * u,
                oy + head_y * u,
                head_sz * u,
                head_sz * u,
                [1.0; 4],
            );
        } else if let Some(head) = nh.q3_head.as_ref() {
            ui.draw_image(
                &head.image,
                ox + head_x * u,
                oy + head_y * u,
                head_sz * u,
                head_sz * u,
                [1.0; 4],
            );
        }

        // 3. Armor (`cg_draw.c:655-665`): hidden when 0; 2D icon is ALWAYS `icons/iconr_yellow.tga` at `(470, 432)`!
        if hud.armor > 0 {
            Self::draw_q3_field(ui, nh, ox, oy, u, 370.0, 432.0, 3, hud.armor, q3_normal);
            if let Some(icon) = nh.q3_armor_yellow.as_ref() {
                ui.draw_image(
                    &icon.image,
                    ox + 470.0 * u,
                    oy + 432.0 * u,
                    48.0 * u,
                    48.0 * u,
                    [1.0; 4],
                );
            }
        }

        // 4. Owned Weapon Icon Bar (`CG_DrawWeaponSelect` in `cg_weapons.c:1468-1522`):
        // Drawn ONLY for `WEAPON_SELECT_TIME = 1400ms` after weapon change (fading last 200ms) at `y = 380`!
        let remaining_ws_ms = if self.ext_hud.q3_weapon_select_timer > 0.0 {
            (self.ext_hud.q3_weapon_select_timer * 1000.0) as f64
        } else {
            (self.q3_weapon_select_until_ms - now_ms).max(0.0)
        };
        let wy = 380.0;
        if remaining_ws_ms > 0.0 {
            let alpha = (remaining_ws_ms / 200.0).clamp(0.0, 1.0) as f32;
            let fade_white = [1.0, 1.0, 1.0, alpha];
            let mut owned_slots: Vec<usize> = Vec::new();
            for idx in 0..hud.weapon_count.min(12) {
                if (self.ext_hud.owned_weapons_mask & (1u32 << idx)) != 0 || idx == hud.weapon_slot
                {
                    owned_slots.push(idx);
                }
            }
            let mut wx = 320.0 - (owned_slots.len() as f32) * 20.0;
            for &slot in &owned_slots {
                let wname = self
                    .ext_hud
                    .weapon_names
                    .get(slot)
                    .map(String::as_str)
                    .unwrap_or("");
                if let Some(icon) = hud.weapon_icons.and_then(|m| m.get(wname)) {
                    ui.draw_image(
                        &icon.image,
                        ox + wx * u,
                        oy + wy * u,
                        32.0 * u,
                        32.0 * u,
                        fade_white,
                    );
                }
                if slot == hud.weapon_slot {
                    if let Some(sel) = nh.q3_select.as_ref() {
                        ui.draw_image(
                            &sel.image,
                            ox + (wx - 4.0) * u,
                            oy + (wy - 4.0) * u,
                            40.0 * u,
                            40.0 * u,
                            fade_white,
                        );
                    }
                }
                if self.ext_hud.weapon_ammo.get(slot).copied().flatten() == Some(0) {
                    if let Some(noa) = nh.q3_noammo.as_ref() {
                        ui.draw_image(
                            &noa.image,
                            ox + wx * u,
                            oy + wy * u,
                            32.0 * u,
                            32.0 * u,
                            fade_white,
                        );
                    }
                }
                wx += 40.0;
            }
            if let Some(font) = hud.hud_font {
                let wname = hud.weapon;
                let nw = (wname.len() as f32) * 10.0 * u;
                // Draw weapon name cleanly ABOVE the icon bar so it never overlaps Sarge's portrait!
                ui.draw_conchars_text(
                    font,
                    (ox + 320.0 * u - nw * 0.5).round(),
                    oy + (wy - 18.0) * u,
                    10.0 * u,
                    fade_white,
                    true,
                    wname,
                );
            }
        }
        // `LOW AMMO WARNING` / `OUT OF AMMO` (`CG_DrawAmmoWarning`) & `CG_DrawReward` (`REWARD_TIME = 3000ms`).
        if let Some(font) = hud.hud_font {
            if let Some(warn) = hud.ammo_warning {
                let ww = (warn.len() as f32) * 14.0 * u;
                ui.draw_conchars_text(
                    font,
                    (ox + 320.0 * u - ww * 0.5).round(),
                    oy + 64.0 * u,
                    14.0 * u,
                    if blink { q3_low } else { q3_normal },
                    true,
                    warn,
                );
            }
        }
        if let Some(medal) = self.ext_hud.q3_medal.as_deref() {
            let medal_alpha = if self.ext_hud.q3_medal_timer > 0.0 {
                (self.ext_hud.q3_medal_timer / 0.2).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let m_lower = medal.to_ascii_lowercase();
            let medal_idx = if m_lower.contains("impressive") {
                Some(0usize)
            } else if m_lower.contains("excellent") {
                Some(1)
            } else if m_lower.contains("gauntlet") || m_lower.contains("humiliation") {
                Some(2)
            } else if m_lower.contains("defend") {
                Some(3)
            } else if m_lower.contains("assist") {
                Some(4)
            } else if m_lower.contains("capture") {
                Some(5)
            } else {
                None
            };
            let icon_pic = medal_idx.and_then(|idx| nh.q3_medals[idx].as_ref());
            if let Some(pic) = icon_pic {
                let count = self.ext_hud.q3_medal_count.clamp(1, 9) as usize;
                let icon_sz = 44.0;
                let start_x = 320.0 - (count as f32 * icon_sz) * 0.5;
                for i in 0..count {
                    ui.draw_image(
                        &pic.image,
                        ox + (start_x + i as f32 * icon_sz) * u,
                        oy + 56.0 * u,
                        (icon_sz - 4.0) * u,
                        (icon_sz - 4.0) * u,
                        [1.0, 1.0, 1.0, medal_alpha],
                    );
                }
            } else if let Some(font) = hud.hud_font {
                let mw = (medal.len() as f32) * 16.0 * u;
                ui.draw_conchars_text(
                    font,
                    (ox + 320.0 * u - mw * 0.5).round(),
                    oy + 40.0 * u,
                    16.0 * u,
                    [q3_normal[0], q3_normal[1], q3_normal[2], medal_alpha],
                    true,
                    medal,
                );
            }
        }

        // 5. Lower-Right Score Box (`CG_DrawScores` in `cg_draw.c:1057-1195`) + Active Powerups (`CG_DrawPowerups`).
        let cell_h = 24.0 * u;
        let by = (h - cell_h - 4.0 * u).round();
        let mut rx = (w - 4.0 * u).round();
        let draw_score_cell = |ui: &mut OverlayBuilder,
                               right_x: &mut f32,
                               val: i32,
                               bg: Option<[f32; 4]>,
                               selected: bool| {
            let s = format!("{val:2}");
            let cw = ((s.len() as f32) * 16.0 + 8.0) * u;
            *right_x -= cw;
            if let Some(col) = bg {
                ui.fill_rect(*right_x, by, cw, cell_h, col);
            }
            if selected {
                if let Some(sel) = nh.q3_select.as_ref() {
                    ui.draw_image(&sel.image, *right_x, by, cw, cell_h, [1.0; 4]);
                }
            }
            if let Some(font) = hud.hud_font {
                ui.draw_conchars_text(
                    font,
                    *right_x + 4.0 * u,
                    by + 4.0 * u,
                    16.0 * u,
                    q3_white,
                    true,
                    &s,
                );
            }
        };
        let is_ctf = self.ext_hud.match_rules.eq_ignore_ascii_case("ctf")
            || self.ext_hud.match_rules.eq_ignore_ascii_case("lmctf")
            || self.ext_hud.match_rules.eq_ignore_ascii_case("oneflag")
            || self.ext_hud.carrying_flag.is_some();
        if is_ctf {
            let b_flag = nh.q3_flags_blue[(self.ext_hud.q2_ctf_blue_flag_state as usize).min(2)]
                .as_ref()
                .or(nh.q3_flag_blue.as_ref());
            if let Some(bf) = b_flag {
                ui.draw_image(
                    &bf.image,
                    rx - cell_h,
                    by - cell_h - 4.0 * u,
                    cell_h,
                    cell_h,
                    [1.0; 4],
                );
            }
            draw_score_cell(
                ui,
                &mut rx,
                self.ext_hud.blue_score,
                Some([0.0, 0.0, 1.0, 0.33]),
                false,
            );
            let r_flag = nh.q3_flags_red[(self.ext_hud.q2_ctf_red_flag_state as usize).min(2)]
                .as_ref()
                .or(nh.q3_flag_red.as_ref());
            if let Some(rf) = r_flag {
                ui.draw_image(
                    &rf.image,
                    rx - cell_h,
                    by - cell_h - 4.0 * u,
                    cell_h,
                    cell_h,
                    [1.0; 4],
                );
            }
            draw_score_cell(
                ui,
                &mut rx,
                self.ext_hud.red_score,
                Some([1.0, 0.0, 0.0, 0.33]),
                true,
            );
            if self.ext_hud.match_rules.eq_ignore_ascii_case("oneflag") {
                if let Some(nf) = nh.q3_flag_neutral.as_ref() {
                    ui.draw_image(
                        &nf.image,
                        rx - cell_h,
                        by - cell_h - 4.0 * u,
                        cell_h,
                        cell_h,
                        [1.0; 4],
                    );
                }
            }
            if self.ext_hud.capture_limit > 0 {
                draw_score_cell(ui, &mut rx, self.ext_hud.capture_limit, None, false);
            }
        } else {
            // Exact Q3 FFA lower-right two-box 1st/2nd score widget (`cg_draw.c:CG_DrawScores`); hide `frag_limit` when 0.
            let box_state = quake_core::seats_fx_hud::q3_ffa_scorebox(
                hud.kills,
                self.ext_hud.q3_ffa_leader_score.max(self.ext_hud.red_score),
                self.ext_hud.q3_ffa_second_score,
                self.ext_hud.frag_limit,
            );
            draw_score_cell(
                ui,
                &mut rx,
                box_state.secondary_score,
                Some(if box_state.player_is_first {
                    [1.0, 0.0, 0.0, 0.33]
                } else {
                    [0.0, 0.0, 1.0, 0.33]
                }),
                !box_state.player_is_first,
            );
            draw_score_cell(
                ui,
                &mut rx,
                box_state.primary_score,
                Some(if box_state.player_is_first {
                    [0.0, 0.0, 1.0, 0.33]
                } else {
                    [1.0, 0.0, 0.0, 0.33]
                }),
                box_state.player_is_first,
            );
            if box_state.show_frag_limit {
                draw_score_cell(ui, &mut rx, box_state.frag_limit, None, false);
            }
        }

        // Holdable icon at `(592, 216)` and Team Arena persistent rune icon at `(592, 168)` (`cg_draw.c`).
        if let Some(h_idx) = self.ext_hud.q3_ta_counters.active_holdable {
            if let Some(hpic) = nh.q3_holdables.get(h_idx as usize).and_then(|o| o.as_ref()) {
                ui.draw_image(
                    &hpic.image,
                    ox + 592.0 * u,
                    oy + 216.0 * u,
                    40.0 * u,
                    40.0 * u,
                    [1.0; 4],
                );
            }
        }
        if let Some(r_idx) = self.ext_hud.q3_ta_counters.active_ta_rune {
            if let Some(rpic) = nh.q3_ta_runes.get(r_idx as usize).and_then(|o| o.as_ref()) {
                ui.draw_image(
                    &rpic.image,
                    ox + 592.0 * u,
                    oy + 168.0 * u,
                    40.0 * u,
                    40.0 * u,
                    [1.0; 4],
                );
            }
        }
        // Team Arena Overload (Obelisk health) & Harvester (skull counters)
        let ta = self.ext_hud.q3_ta_counters;
        if ta.red_obelisk_health > 0 || ta.blue_obelisk_health > 0 {
            let txt = format!(
                "OBELISK R:{} B:{}",
                ta.red_obelisk_health, ta.blue_obelisk_health
            );
            Self::draw_hud_text_helper(
                ui,
                body_font,
                title_font,
                hud,
                ox + 420.0 * u,
                oy + 10.0 * u,
                10.0 * u,
                q3_normal,
                &txt,
            );
        } else if ta.red_skulls > 0 || ta.blue_skulls > 0 || ta.carried_skulls > 0 {
            let txt = format!(
                "SKULLS R:{} B:{} (CARRY {})",
                ta.red_skulls, ta.blue_skulls, ta.carried_skulls
            );
            Self::draw_hud_text_helper(
                ui,
                body_font,
                title_font,
                hud,
                ox + 380.0 * u,
                oy + 10.0 * u,
                10.0 * u,
                q3_normal,
                &txt,
            );
        }

        // Exact `CG_DrawPowerups` (`cg_draw.c:1223-1325`): stack active powerup icons + 2-digit timers
        // on the lower right above the score box with 5-second blink modulation (`POWERUP_BLINKS = 5`).
        let mut q3_pw: Vec<(f32, usize, &str)> = Vec::new();
        if hud.quad_timer > 0.05 {
            q3_pw.push((hud.quad_timer, 0, "QUAD"));
        }
        if hud.invuln_timer > 0.05 || hud.suit_timer > 0.05 {
            q3_pw.push((hud.invuln_timer.max(hud.suit_timer), 1, "SUIT"));
        }
        if self.ext_hud.haste_timer > 0.05 {
            q3_pw.push((self.ext_hud.haste_timer, 2, "HASTE"));
        }
        if hud.invis_timer > 0.05 {
            q3_pw.push((hud.invis_timer, 3, "INVIS"));
        }
        if self.ext_hud.regen_timer > 0.05 {
            q3_pw.push((self.ext_hud.regen_timer, 4, "REGEN"));
        }
        if self.ext_hud.flight_timer > 0.05 {
            q3_pw.push((self.ext_hud.flight_timer, 5, "FLIGHT"));
        }
        q3_pw.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut pw_y = 432.0 - 48.0;
        for (secs, pidx, label) in q3_pw {
            Self::draw_q3_field(
                ui,
                nh,
                ox,
                oy,
                u,
                640.0 - 48.0 - 64.0,
                pw_y,
                2,
                secs.ceil() as i32,
                q3_low,
            );
            let mod_a = if secs < 5.0 {
                secs.fract().clamp(0.15, 1.0)
            } else {
                1.0
            };
            if let Some(icon) = nh.q3_powerup_icons[pidx].as_ref() {
                ui.draw_image(
                    &icon.image,
                    ox + (640.0 - 48.0) * u,
                    oy + pw_y * u,
                    48.0 * u,
                    48.0 * u,
                    [mod_a, mod_a, mod_a, mod_a],
                );
            } else if let Some(font) = hud.hud_font {
                ui.draw_conchars_text(
                    font,
                    ox + (640.0 - 46.0) * u,
                    oy + (pw_y + 18.0) * u,
                    8.0 * u,
                    [1.0, 0.85, 0.35, mod_a],
                    true,
                    label,
                );
            }
            pw_y -= 48.0;
        }

        oy + wy * u
    }

    /// Compact / Unified 3-card HUD (classic TS layout fallback).
    #[allow(clippy::too_many_arguments)]
    fn draw_compact_hud(
        &self,
        ui: &mut OverlayBuilder,
        body_font: Option<&ProportionalFont>,
        title_font: Option<&ProportionalFont>,
        base_s: f32,
        fitted_x: f32,
        fitted_y: f32,
        group_scale: f32,
        scale: f32,
        hud: &HudStats<'_>,
    ) -> f32 {
        let app = self.menus.settings.appearance;
        let text_scale = app.text_scale.clamp(0.75, 2.0);
        let label_top = (4.0 + 8.0 * text_scale * 1.5 + 4.0).max(25.0);
        let card_h_virt = (label_top + 8.0 * text_scale * 0.9 + 4.0).ceil().max(42.0);
        let count = 3usize;
        let slot_w_virt = (600.0 / group_scale / count as f32).min(160.0);
        let start_x_virt = 320.0 - (slot_w_virt * count as f32) * 0.5;
        let card_y_virt = 476.0 - card_h_virt;
        let tx = fitted_x + 320.0 * base_s * (1.0 - group_scale);
        let ty = fitted_y + 480.0 * base_s * (1.0 - group_scale);
        let to_screen_x = |vx: f32| tx + vx * scale;
        let to_screen_y = |vy: f32| ty + vy * scale;

        let panel_bg = if app.high_contrast {
            [0.0, 0.0, 0.0, 0.92]
        } else {
            [0.06, 0.06, 0.07, 0.68]
        };
        let text_col = [0.96, 0.95, 0.92, 1.0];
        let accent_col =
            apply_colorblind_tint([0.98, 0.42, 0.24, 1.0], &self.ext_hud.colorblind_mode);

        let draw_hud_text =
            |ui: &mut OverlayBuilder, sx: f32, sy: f32, virt_scale: f32, col: [f32; 4], s: &str| {
                if let Some(con) = hud.hud_font {
                    ui.draw_conchars_text(con, sx, sy, 8.0 * virt_scale * scale, col, true, s);
                } else {
                    let f = if virt_scale >= 1.2 {
                        title_font.or(body_font)
                    } else {
                        body_font
                    };
                    ui.draw_text(f, sx, sy, 8.0 * virt_scale * scale, col, true, s);
                }
            };
        let measure_hud_text = |virt_scale: f32, s: &str| -> f32 {
            if hud.hud_font.is_some() {
                s.chars().count() as f32 * 8.0 * virt_scale
            } else {
                OverlayBuilder::measure_text(body_font, 8.0 * virt_scale, s)
            }
        };

        let vitals: [(&str, i32, bool); 2] = [
            ("Health", hud.health, hud.health <= 25),
            ("Armor", hud.armor, false),
        ];
        for (index, (label, value, warning)) in vitals.iter().enumerate() {
            let vx = start_x_virt + index as f32 * slot_w_virt;
            let vw = slot_w_virt - 4.0;
            ui.fill_rect(
                to_screen_x(vx),
                to_screen_y(card_y_virt),
                vw * scale,
                card_h_virt * scale,
                panel_bg,
            );
            let left_v = vx + 4.0;
            let avail_v = vw - 8.0;
            let val_str = value.to_string();
            let raw_val_w = measure_hud_text(1.0, &val_str).max(1.0);
            let val_scale = (text_scale * 1.5).min(avail_v / raw_val_w);
            let vcol = if *warning { accent_col } else { text_col };
            draw_hud_text(
                ui,
                to_screen_x(left_v),
                to_screen_y(card_y_virt + 4.0),
                val_scale,
                vcol,
                &val_str,
            );
            draw_hud_text(
                ui,
                to_screen_x(left_v),
                to_screen_y(card_y_virt + label_top),
                text_scale * 0.8,
                vcol,
                label,
            );
        }

        // Card 2: Weapon + Ammo
        {
            let vx = start_x_virt + 2.0 * slot_w_virt;
            let vw = slot_w_virt - 4.0;
            ui.fill_rect(
                to_screen_x(vx),
                to_screen_y(card_y_virt),
                vw * scale,
                card_h_virt * scale,
                panel_bg,
            );
            let warn = hud.ammo_warning;
            let wcol = if warn.is_some() { accent_col } else { text_col };
            let primary_icon = hud.weapon_icon.or(hud.ammo_icon);
            let secondary_ammo_icon =
                hud.ammo_icon.is_some() && hud.weapon_icon.is_some() && hud.ammo.is_some();
            if let Some(icon) = primary_icon {
                let aspect = icon.aspect.clamp(0.25, 4.0);
                let max_w: f32 = if warn.is_none() { 48.0 } else { 30.0 };
                let max_h: f32 = if warn.is_none() { 32.0 } else { 20.0 };
                let iw = max_w.min(max_h * aspect);
                let ih = iw / aspect;
                let ix = vx + 4.0 + (48.0 - iw) * 0.5;
                let iy = card_y_virt + 5.0;
                ui.draw_image(
                    &icon.image,
                    to_screen_x(ix),
                    to_screen_y(iy),
                    iw * scale,
                    ih * scale,
                    [1.0, 1.0, 1.0, 1.0],
                );
            }
            let text_x = vx + if primary_icon.is_none() { 8.0 } else { 58.0 };
            if let Some(ammo_val) = hud.ammo {
                let val_str = ammo_val.to_string();
                let avail =
                    (vx + vw - if secondary_ammo_icon { 26.0 } else { 8.0 } - text_x).max(12.0);
                let raw_w = measure_hud_text(1.0, &val_str).max(1.0);
                let val_scale = (text_scale * 1.5).min(avail / raw_w);
                draw_hud_text(
                    ui,
                    to_screen_x(text_x),
                    to_screen_y(card_y_virt + 4.0),
                    val_scale,
                    wcol,
                    &val_str,
                );
            }
            if let Some(warn_text) = warn {
                let avail = (vw - 8.0).max(16.0);
                let raw_w = measure_hud_text(1.0, warn_text).max(1.0);
                let ws = (text_scale * 0.9).min(avail / raw_w);
                draw_hud_text(
                    ui,
                    to_screen_x(vx + 4.0),
                    to_screen_y(card_y_virt + label_top),
                    ws,
                    wcol,
                    warn_text,
                );
            } else if primary_icon.is_none() {
                let avail = (vx + vw - 4.0 - text_x).max(16.0);
                let raw_w = measure_hud_text(1.0, hud.weapon).max(1.0);
                let ws = (text_scale * 0.8).min(avail / raw_w);
                draw_hud_text(
                    ui,
                    to_screen_x(text_x),
                    to_screen_y(card_y_virt + label_top),
                    ws,
                    wcol,
                    hud.weapon,
                );
            }
            if secondary_ammo_icon {
                if let Some(aicon) = hud.ammo_icon {
                    let a_aspect = aicon.aspect.clamp(0.25, 4.0);
                    let aw = 18.0f32.min(18.0 * a_aspect);
                    let ah = aw / a_aspect;
                    ui.draw_image(
                        &aicon.image,
                        to_screen_x(vx + vw - 22.0),
                        to_screen_y(card_y_virt + 4.0),
                        aw * scale,
                        ah * scale,
                        [1.0, 1.0, 1.0, 1.0],
                    );
                }
            }
        }

        to_screen_y(card_y_virt)
    }

    /// Minimal HUD: ultra-clean floating translucent vitals without heavy bars.
    #[allow(clippy::too_many_arguments)]
    fn draw_minimal_hud(
        &self,
        ui: &mut OverlayBuilder,
        body_font: Option<&ProportionalFont>,
        title_font: Option<&ProportionalFont>,
        w: f32,
        h: f32,
        scale: f32,
        hud: &HudStats<'_>,
    ) -> f32 {
        let cb = self.ext_hud.colorblind_mode.as_str();
        let px = (20.0 * scale).clamp(14.0, 40.0);
        let y0 = h - px - 14.0;
        let hp_col = if hud.health <= 25 {
            apply_colorblind_tint([1.0, 0.30, 0.24, 0.95], cb)
        } else {
            [0.95, 0.96, 0.98, 0.90]
        };
        let ammo_str = match hud.ammo {
            Some(v) => format!("AMMO {v}"),
            None => hud.weapon.to_string(),
        };
        let line = format!("HP {}   AR {}   {ammo_str}", hud.health, hud.armor);
        let tw = OverlayBuilder::measure_text(title_font.or(body_font), px, &line);
        Self::draw_hud_text_helper(
            ui,
            body_font,
            title_font,
            hud,
            (w - tw) * 0.5,
            y0,
            px,
            hp_col,
            &line,
        );
        y0
    }

    fn draw_air_bar(
        &self,
        ui: &mut OverlayBuilder,
        body_font: Option<&ProportionalFont>,
        w: f32,
        bottom_y: f32,
        scale: f32,
    ) -> f32 {
        let frac = self.ext_hud.air_remaining.clamp(0.0, 1.0);
        let bar_w = (180.0 * scale).min(w * 0.45);
        let bar_h = (12.0 * scale).clamp(8.0, 20.0);
        let x0 = (w - bar_w) * 0.5;
        let y0 = bottom_y - bar_h;
        ui.fill_rect(x0, y0, bar_w, bar_h, [0.04, 0.08, 0.14, 0.85]);
        let fill_col = if frac < 0.25 {
            apply_colorblind_tint([0.96, 0.24, 0.20, 0.95], &self.ext_hud.colorblind_mode)
        } else {
            apply_colorblind_tint([0.24, 0.72, 0.98, 0.92], &self.ext_hud.colorblind_mode)
        };
        ui.fill_rect(
            x0 + 2.0,
            y0 + 2.0,
            (bar_w - 4.0) * frac,
            bar_h - 4.0,
            fill_col,
        );
        ui.draw_text(
            body_font,
            x0 + 6.0,
            y0 + 1.0,
            (bar_h * 0.78).max(8.0),
            [1.0, 1.0, 1.0, 0.95],
            true,
            "AIR",
        );
        y0 - 4.0
    }

    fn draw_powerup_timers(
        &self,
        ui: &mut OverlayBuilder,
        body_font: Option<&ProportionalFont>,
        w: f32,
        bottom_y: f32,
        scale: f32,
        hud: &HudStats<'_>,
    ) -> f32 {
        let cb = self.ext_hud.colorblind_mode.as_str();
        let mut active_timers: Vec<(&str, i32, [f32; 4])> = Vec::new();
        if hud.quad_timer > 0.05 {
            active_timers.push((
                "QUAD",
                hud.quad_timer.ceil() as i32,
                apply_colorblind_tint([0.45, 0.72, 1.0, 1.0], cb),
            ));
        }
        if hud.invuln_timer > 0.05 {
            active_timers.push((
                "PENT",
                hud.invuln_timer.ceil() as i32,
                apply_colorblind_tint([1.0, 0.35, 0.25, 1.0], cb),
            ));
        }
        if hud.invis_timer > 0.05 {
            active_timers.push((
                "RING",
                hud.invis_timer.ceil() as i32,
                [0.85, 0.85, 0.65, 1.0],
            ));
        }
        if hud.suit_timer > 0.05 {
            active_timers.push((
                "SUIT",
                hud.suit_timer.ceil() as i32,
                apply_colorblind_tint([0.42, 0.92, 0.48, 1.0], cb),
            ));
        }
        if active_timers.is_empty() {
            return bottom_y;
        }
        let pill_w = 88.0 * scale;
        let pill_h = 20.0 * scale;
        let total_w = active_timers.len() as f32 * (pill_w + 4.0 * scale) - 4.0 * scale;
        let px0 = (w - total_w) * 0.5;
        let py = bottom_y - pill_h;
        for (i, (tag, secs, col)) in active_timers.iter().enumerate() {
            let px = px0 + i as f32 * (pill_w + 4.0 * scale);
            ui.fill_rect(px, py, pill_w, pill_h, [0.05, 0.06, 0.08, 0.78]);
            let txt = format!("{tag} {secs}");
            Self::draw_hud_text_helper(
                ui,
                body_font,
                body_font,
                hud,
                px + 6.0 * scale,
                py + 5.0 * scale,
                10.0 * scale,
                *col,
                &txt,
            );
        }
        py - 6.0 * scale
    }

    fn draw_horde_hud(
        &self,
        ui: &mut OverlayBuilder,
        body_font: Option<&ProportionalFont>,
        title_font: Option<&ProportionalFont>,
        w: f32,
        scale: f32,
        hud: &HudStats<'_>,
    ) {
        let wave = self.ext_hud.horde_wave.max(1);
        let is_boss = wave.is_multiple_of(3);
        let cb = self.ext_hud.colorblind_mode.as_str();
        let accent = if is_boss {
            apply_colorblind_tint([0.96, 0.24, 0.18, 0.96], cb)
        } else {
            apply_colorblind_tint([0.98, 0.68, 0.22, 0.96], cb)
        };
        let header = if is_boss {
            format!("BOSS WAVE {wave}")
        } else {
            format!("HORDE · WAVE {wave}")
        };
        let detail = if self.ext_hud.horde_countdown > 0.05 {
            format!("NEXT WAVE: {:.1}s", self.ext_hud.horde_countdown)
        } else {
            format!("HOSTILES: {}", self.ext_hud.horde_enemies_remaining)
        };
        let title_px = (12.5 * scale).clamp(11.0, 22.0);
        let body_px = (10.5 * scale).clamp(9.5, 18.0);
        let hw = OverlayBuilder::measure_text(title_font.or(body_font), title_px, &header);
        let dw = OverlayBuilder::measure_text(body_font.or(title_font), body_px, &detail);
        let pad_x = 12.0 * scale;
        let pad_y = 7.0 * scale;
        let box_w = hw.max(dw).max(120.0 * scale) + pad_x * 2.0;
        let box_h = title_px + body_px + pad_y * 2.5;
        let x0 = (w - box_w - 14.0 * scale).max(8.0);
        let y0 = 14.0 * scale;
        ui.fill_rect(x0, y0, box_w, box_h, [0.03, 0.04, 0.06, 0.82]);
        ui.fill_rect(x0, y0, box_w, (2.5 * scale).max(2.0), accent);
        Self::draw_hud_text_helper(
            ui,
            body_font,
            title_font,
            hud,
            x0 + pad_x,
            y0 + pad_y,
            title_px,
            accent,
            &header,
        );
        Self::draw_hud_text_helper(
            ui,
            body_font,
            title_font,
            hud,
            x0 + pad_x,
            y0 + pad_y + title_px + 3.0 * scale,
            body_px,
            [0.95, 0.96, 0.98, 0.95],
            &detail,
        );
    }

    fn draw_captions(
        &self,
        ui: &mut OverlayBuilder,
        body_font: Option<&ProportionalFont>,
        w: f32,
        bottom_y: f32,
        scale: f32,
    ) {
        let active: Vec<&(String, f32)> = self
            .ext_hud
            .captions
            .iter()
            .filter(|(txt, a)| !txt.trim().is_empty() && *a > 0.01)
            .collect();
        if active.is_empty() {
            return;
        }
        let font_px = (12.0 * scale * self.menus.settings.appearance.text_scale).clamp(11.0, 22.0);
        let pad_x = 12.0 * scale;
        let pad_y = 6.0 * scale;
        let line_h = font_px * 1.25;
        let shown: Vec<&(String, f32)> = active.into_iter().rev().take(3).rev().collect();
        let max_tw = shown
            .iter()
            .map(|(txt, _)| OverlayBuilder::measure_text(body_font, font_px, txt))
            .fold(80.0f32, f32::max);
        let box_w = (max_tw + pad_x * 2.0).min(w - 24.0);
        let box_h = shown.len() as f32 * line_h + pad_y * 2.0;
        let x0 = (w - box_w) * 0.5;
        let y0 = (bottom_y - box_h).max(16.0);
        let max_alpha = shown
            .iter()
            .map(|(_, a)| a.clamp(0.0, 1.0))
            .fold(0.0f32, f32::max);
        ui.fill_rect(x0, y0, box_w, box_h, [0.02, 0.03, 0.04, 0.80 * max_alpha]);
        for (i, (txt, a)) in shown.iter().enumerate() {
            let tw = OverlayBuilder::measure_text(body_font, font_px, txt);
            ui.draw_text(
                body_font,
                x0 + (box_w - tw) * 0.5,
                y0 + pad_y + i as f32 * line_h,
                font_px,
                [0.98, 0.96, 0.88, a.clamp(0.0, 1.0)],
                true,
                txt,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_weapon_wheel(
        &self,
        ui: &mut OverlayBuilder,
        body_font: Option<&ProportionalFont>,
        title_font: Option<&ProportionalFont>,
        cx: f32,
        cy: f32,
        scale: f32,
        hud: &HudStats<'_>,
    ) {
        let count = if !self.ext_hud.weapon_names.is_empty() {
            self.ext_hud.weapon_names.len()
        } else {
            hud.weapon_count.clamp(1, 10)
        };
        let radius = (118.0 * scale).clamp(72.0, 190.0);
        let node_w = (96.0 * scale).clamp(64.0, 148.0);
        let node_h = (34.0 * scale).clamp(24.0, 52.0);
        let selected = self
            .ext_hud
            .weapon_wheel_selection
            .unwrap_or(hud.weapon_slot);

        // Translucent radial ring guide
        let segs = 32;
        let dot = (4.0 * scale).clamp(2.5, 6.0);
        for i in 0..segs {
            let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
            ui.fill_rect(
                cx + a.cos() * (radius * 0.68) - dot * 0.5,
                cy + a.sin() * (radius * 0.68) - dot * 0.5,
                dot,
                dot,
                [0.90, 0.64, 0.24, 0.40],
            );
        }

        // Center hub showing currently highlighted weapon
        let hub_w = 128.0 * scale;
        let hub_h = 36.0 * scale;
        ui.fill_rect(
            cx - hub_w * 0.5,
            cy - hub_h * 0.5,
            hub_w,
            hub_h,
            [0.03, 0.04, 0.06, 0.88],
        );
        let center_name = self
            .ext_hud
            .weapon_names
            .get(selected)
            .map(String::as_str)
            .unwrap_or(hud.weapon);
        let cpx = (12.0 * scale).clamp(10.0, 20.0);
        let ctw = OverlayBuilder::measure_text(title_font, cpx, center_name);
        ui.draw_text(
            title_font,
            cx - ctw * 0.5,
            cy - cpx * 0.55,
            cpx,
            [1.0, 0.78, 0.34, 1.0],
            true,
            center_name,
        );

        let accent = apply_colorblind_tint([1.0, 0.72, 0.24, 1.0], &self.ext_hud.colorblind_mode);
        let lpx = (10.5 * scale).clamp(9.0, 16.0);
        for i in 0..count {
            let a =
                -std::f32::consts::FRAC_PI_2 + (i as f32 / count as f32) * std::f32::consts::TAU;
            let nx = cx + a.cos() * radius - node_w * 0.5;
            let ny = cy + a.sin() * radius - node_h * 0.5;
            let owned = (self.ext_hud.owned_weapons_mask & (1 << i)) != 0 || i == hud.weapon_slot;
            let is_sel = i == selected;
            let bg = if is_sel {
                [0.24, 0.16, 0.07, 0.94]
            } else if owned {
                [0.05, 0.07, 0.09, 0.84]
            } else {
                [0.04, 0.04, 0.05, 0.52]
            };
            ui.fill_rect(nx, ny, node_w, node_h, bg);
            if is_sel {
                ui.fill_rect(nx, ny, node_w, 2.0, accent);
                ui.fill_rect(nx, ny + node_h - 2.0, node_w, 2.0, accent);
            }
            let name = self
                .ext_hud
                .weapon_names
                .get(i)
                .cloned()
                .unwrap_or_else(|| format!("Slot {}", i + 1));
            let ammo_opt = self.ext_hud.weapon_ammo.get(i).copied().flatten();
            let ammo_suffix = ammo_opt.map(|a| format!(" [{a}]")).unwrap_or_default();
            let lbl = format!("{}. {name}{ammo_suffix}", i + 1);
            let tc = if is_sel {
                [1.0, 0.94, 0.74, 1.0]
            } else if owned {
                [0.90, 0.92, 0.95, 0.95]
            } else {
                [0.45, 0.47, 0.50, 0.70]
            };
            let text_y_offset = if ammo_opt.is_some() {
                (node_h - lpx) * 0.30
            } else {
                (node_h - lpx) * 0.45
            };
            ui.draw_text(body_font, nx + 6.0, ny + text_y_offset, lpx, tc, true, &lbl);
            if let Some(ammo_val) = ammo_opt {
                let max_ammo = self
                    .ext_hud
                    .weapon_max_ammo
                    .get(i)
                    .copied()
                    .flatten()
                    .unwrap_or(100)
                    .max(1);
                let frac = (ammo_val.max(0) as f32 / max_ammo as f32).clamp(0.0, 1.0);
                let bar_w = (node_w - 12.0).max(8.0);
                let bar_h = (3.5 * scale).clamp(2.5, 5.5);
                let bx = nx + 6.0;
                let by = ny + node_h - bar_h - 3.5;
                ui.fill_rect(bx, by, bar_w, bar_h, [0.14, 0.16, 0.20, 0.88]);
                if frac > 0.0 {
                    let fill_col = if ammo_val <= 0 || frac <= 0.20 {
                        apply_colorblind_tint(
                            [0.94, 0.22, 0.18, 0.96],
                            &self.ext_hud.colorblind_mode,
                        )
                    } else if is_sel {
                        accent
                    } else {
                        apply_colorblind_tint(
                            [0.36, 0.82, 0.96, 0.92],
                            &self.ext_hud.colorblind_mode,
                        )
                    };
                    ui.fill_rect(bx, by, bar_w * frac, bar_h, fill_col);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_scoreboard(
        &self,
        ui: &mut OverlayBuilder,
        body_font: Option<&ProportionalFont>,
        title_font: Option<&ProportionalFont>,
        w: f32,
        h: f32,
        scale: f32,
        hud: &HudStats<'_>,
    ) {
        let cb = self.ext_hud.colorblind_mode.as_str();
        let panel_w = (460.0 * scale).min(w - 32.0);
        let row_h = (22.0 * scale).clamp(16.0, 34.0);
        let default_row = ScoreboardRow {
            name: self.menus.settings.player_name.clone(),
            frags: hud.kills,
            deaths: 0,
            ping_ms: 0,
            team: None,
            is_local: true,
        };
        let rows: Vec<&ScoreboardRow> = if self.ext_hud.scoreboard_rows.is_empty() {
            vec![&default_row]
        } else {
            self.ext_hud.scoreboard_rows.iter().take(12).collect()
        };
        let header_h = 56.0 * scale;
        let panel_h = (header_h + (rows.len() + 1) as f32 * row_h + 16.0 * scale).min(h - 40.0);
        let x0 = ((w - panel_w) * 0.5).round();
        let y0 = ((h - panel_h) * 0.45).round();

        ui.fill_rect(x0, y0, panel_w, panel_h, [0.025, 0.035, 0.05, 0.90]);
        ui.fill_rect(x0, y0, panel_w, 2.0, [0.85, 0.56, 0.22, 0.95]);

        let tpx = (16.0 * scale).clamp(13.0, 26.0);
        let bpx = (12.0 * scale).clamp(10.0, 20.0);
        let is_ctf = self.ext_hud.match_rules.eq_ignore_ascii_case("ctf")
            || self.ext_hud.match_rules.eq_ignore_ascii_case("lmctf");
        let title = if is_ctf {
            format!(
                "CTF SCOREBOARD  ·  RED {} - {} BLUE",
                self.ext_hud.red_score, self.ext_hud.blue_score
            )
        } else if self.ext_hud.horde_wave > 0
            || self.ext_hud.match_rules.eq_ignore_ascii_case("horde")
        {
            format!(
                "HORDE WAVE {}  ·  {}",
                self.ext_hud.horde_wave.max(1),
                hud.map
            )
        } else {
            format!(
                "SCOREBOARD  ·  {} ({})",
                hud.map,
                self.ext_hud.match_mode.to_ascii_uppercase()
            )
        };
        ui.draw_text(
            title_font,
            x0 + 14.0 * scale,
            y0 + 12.0 * scale,
            tpx,
            [1.0, 0.78, 0.36, 1.0],
            true,
            &title,
        );

        let col_y = y0 + header_h - row_h * 0.8;
        let c_name = x0 + 16.0 * scale;
        let c_frags = x0 + panel_w * 0.58;
        let c_deaths = x0 + panel_w * 0.73;
        let c_ping = x0 + panel_w * 0.87;
        for (cx_col, lbl) in [
            (c_name, "PLAYER"),
            (c_frags, "FRAGS"),
            (c_deaths, "DEATHS"),
            (c_ping, "PING"),
        ] {
            ui.draw_text(
                body_font,
                cx_col,
                col_y,
                bpx * 0.9,
                [0.68, 0.72, 0.78, 0.95],
                true,
                lbl,
            );
        }
        ui.fill_rect(
            x0 + 12.0 * scale,
            col_y + row_h * 0.82,
            panel_w - 24.0 * scale,
            1.0,
            [0.5, 0.4, 0.25, 0.7],
        );

        for (i, row) in rows.iter().enumerate() {
            let ry = y0 + header_h + i as f32 * row_h;
            if row.is_local {
                ui.fill_rect(
                    x0 + 10.0 * scale,
                    ry - 2.0,
                    panel_w - 20.0 * scale,
                    row_h,
                    [0.24, 0.16, 0.08, 0.62],
                );
            }
            if let Some(team) = row.team {
                let tcol = if team == 0 {
                    apply_colorblind_tint([0.90, 0.24, 0.20, 0.95], cb)
                } else {
                    apply_colorblind_tint([0.24, 0.50, 0.96, 0.95], cb)
                };
                ui.fill_rect(x0 + 8.0 * scale, ry + 2.0, 4.0 * scale, row_h - 6.0, tcol);
            }
            let tc = if row.is_local {
                [1.0, 0.92, 0.64, 1.0]
            } else {
                [0.90, 0.92, 0.95, 0.95]
            };
            ui.draw_text(body_font, c_name, ry + 2.0, bpx, tc, true, &row.name);
            ui.draw_text(
                body_font,
                c_frags,
                ry + 2.0,
                bpx,
                tc,
                true,
                &row.frags.to_string(),
            );
            ui.draw_text(
                body_font,
                c_deaths,
                ry + 2.0,
                bpx,
                tc,
                true,
                &row.deaths.to_string(),
            );
            ui.draw_text(
                body_font,
                c_ping,
                ry + 2.0,
                bpx,
                [0.72, 0.86, 0.74, 0.95],
                true,
                &format!("{}ms", row.ping_ms),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_intermission(
        &self,
        ui: &mut OverlayBuilder,
        hud: &HudStats<'_>,
        body_font: Option<&ProportionalFont>,
        title_font: Option<&ProportionalFont>,
        w: f32,
        h: f32,
        scale: f32,
        inter: &IntermissionState,
        _now_ms: f64,
    ) {
        // 1. Authentic Quake 1 `WinQuake/sbar.c:1269-1306` `Sbar_IntermissionOverlay`:
        //    Draws `gfx/complete.lmp` at `(64, 24)`, `gfx/inter.lmp` at `(0, 56)`,
        //    `time` (`160, 64` + `num_colon` at `234, 64` + `secs` at `246/266, 64`),
        //    `secrets` (`160, 104` + `num_slash` at `232, 104` + `total` at `240, 104`),
        //    `kills` (`160, 144` + `num_slash` at `232, 144` + `total` at `240, 144`)
        //    directly over the live `info_intermission` camera view — ZERO modern card or prompt!
        let hud_fam = self.ext_hud.effective_hud_family();
        if hud_fam == GameFamily::Q1 {
            if let Some(nh) = hud
                .native_hud
                .filter(|n| n.q1_complete.is_some() || n.q1_inter.is_some())
            {
                let u = (w / 320.0).min(h / 200.0).floor().max(1.0);
                let x0 = ((w - 320.0 * u) * 0.5).round();
                let y0 = ((h - 200.0 * u) * 0.5).round();
                let draw_lmp = |ui: &mut OverlayBuilder, vx: f32, vy: f32, p: &HudIcon| {
                    ui.draw_image(
                        &p.image,
                        x0 + vx * u,
                        y0 + vy * u,
                        p.width as f32 * u,
                        p.height as f32 * u,
                        [1.0; 4],
                    );
                };
                if let Some(comp) = nh.q1_complete.as_ref() {
                    draw_lmp(ui, 64.0, 24.0, comp);
                }
                if let Some(inter_pic) = nh.q1_inter.as_ref() {
                    draw_lmp(ui, 0.0, 56.0, inter_pic);
                }
                let total_s = inter.elapsed_secs.max(0.0) as i32;
                let mins = total_s / 60;
                let secs = total_s - mins * 60;
                Self::draw_q1_sbar_num(ui, nh, x0, y0, u, 160.0, 64.0, mins, 3, false);
                if let Some(colon) = nh.q1_colon.as_ref() {
                    draw_lmp(ui, 234.0, 64.0, colon);
                }
                if let Some(d1) = nh.q1_nums[((secs / 10) % 10) as usize].as_ref() {
                    draw_lmp(ui, 246.0, 64.0, d1);
                }
                if let Some(d0) = nh.q1_nums[(secs % 10) as usize].as_ref() {
                    draw_lmp(ui, 266.0, 64.0, d0);
                }
                Self::draw_q1_sbar_num(ui, nh, x0, y0, u, 160.0, 104.0, inter.secrets, 3, false);
                if let Some(slash) = nh.q1_slash.as_ref() {
                    draw_lmp(ui, 232.0, 104.0, slash);
                }
                Self::draw_q1_sbar_num(
                    ui,
                    nh,
                    x0,
                    y0,
                    u,
                    240.0,
                    104.0,
                    inter.total_secrets,
                    3,
                    false,
                );
                Self::draw_q1_sbar_num(ui, nh, x0, y0, u, 160.0, 144.0, inter.kills, 3, false);
                if let Some(slash) = nh.q1_slash.as_ref() {
                    draw_lmp(ui, 232.0, 144.0, slash);
                }
                Self::draw_q1_sbar_num(
                    ui,
                    nh,
                    x0,
                    y0,
                    u,
                    240.0,
                    144.0,
                    inter.total_kills,
                    3,
                    false,
                );
                return;
            }
        }

        // 2. Quake 2 unit-end (`p_hud.c:MoveClientToIntermission`) / Quake 3 scoreboard overlay:
        //    Rendered directly over the intermission camera with native bitmap font when available
        //    (no fake Par Time or "PRESS FIRE OR SPACE TO CONTINUE" prompt).
        let fam = match hud_fam {
            GameFamily::Q1 => quake_core::seats_fx_hud::GameEditionFamily::Q1,
            GameFamily::Q2 => quake_core::seats_fx_hud::GameEditionFamily::Q2,
            GameFamily::Q3 => quake_core::seats_fx_hud::GameEditionFamily::Q3,
        };
        let show_par = quake_core::seats_fx_hud::should_show_par_time(
            fam,
            self.ext_hud.is_rerelease,
            (inter.par_secs > 0.0).then_some(inter.par_secs),
        );
        let u = (w / 320.0).min(h / 240.0).floor().max(1.0);
        if let Some(font) = hud.hud_font {
            let x0 = ((w - 320.0 * u) * 0.5).round();
            let y0 = ((h - 200.0 * u) * 0.5).round();
            let mut lines = vec![
                inter.map.to_ascii_uppercase(),
                format!("KILLS    {:3}/{:3}", inter.kills, inter.total_kills),
                format!("SECRETS  {:3}/{:3}", inter.secrets, inter.total_secrets),
                format!("TIME       {}", format_mm_ss(inter.elapsed_secs)),
            ];
            if show_par {
                lines.push(format!("PAR        {}", format_mm_ss(inter.par_secs)));
            }
            for (i, line) in lines.iter().enumerate() {
                let lx = x0 + ((320.0 - line.len() as f32 * 8.0) * 0.5).max(16.0) * u;
                let ly = y0 + (48.0 + i as f32 * 24.0) * u;
                ui.draw_conchars_text(font, lx, ly, 8.0 * u, [1.0; 4], i == 0, line);
            }
            return;
        }

        let tpx = (20.0 * scale).clamp(15.0, 32.0);
        let bpx = (14.0 * scale).clamp(11.0, 22.0);
        let card_w = (360.0 * scale).min(w - 32.0);
        let x0 = ((w - card_w) * 0.5).round();
        let y0 = ((h - 180.0 * scale) * 0.5).round();
        let tw = OverlayBuilder::measure_text(title_font, tpx, &inter.map);
        ui.draw_text(
            title_font,
            x0 + (card_w - tw) * 0.5,
            y0,
            tpx,
            [1.0, 0.86, 0.42, 1.0],
            true,
            &inter.map,
        );
        let mut rows = vec![
            ("KILLS", format!("{} / {}", inter.kills, inter.total_kills)),
            (
                "SECRETS",
                format!("{} / {}", inter.secrets, inter.total_secrets),
            ),
            ("TIME", format_mm_ss(inter.elapsed_secs)),
        ];
        if show_par {
            rows.push(("PAR", format_mm_ss(inter.par_secs)));
        }
        let mut ry = y0 + 44.0 * scale;
        for (lbl, val) in rows {
            ui.draw_text(
                body_font,
                x0 + 24.0 * scale,
                ry,
                bpx,
                [0.88, 0.90, 0.92, 1.0],
                true,
                lbl,
            );
            let vw = OverlayBuilder::measure_text(title_font, bpx, &val);
            ui.draw_text(
                title_font,
                x0 + card_w - 24.0 * scale - vw,
                ry,
                bpx,
                [1.0, 0.96, 0.86, 1.0],
                true,
                &val,
            );
            ry += 28.0 * scale;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_finale_text(
        &self,
        ui: &mut OverlayBuilder,
        hud: &HudStats<'_>,
        body_font: Option<&ProportionalFont>,
        title_font: Option<&ProportionalFont>,
        w: f32,
        h: f32,
        scale: f32,
        text: &str,
        elapsed: f32,
        now_ms: f64,
    ) {
        ui.fill_rect(0.0, 0.0, w, h, [0.03, 0.025, 0.02, 0.90]);
        let box_w = (480.0 * scale).min(w - 36.0);
        let box_h = (320.0 * scale).min(h - 36.0);
        let x0 = ((w - box_w) * 0.5).round();
        let y0 = ((h - box_h) * 0.5).round();

        // Dark parchment / bronze classic Quake `SCR_DrawFinale` frame (`10 chars/sec` typewriter).
        ui.fill_rect(x0, y0, box_w, box_h, [0.11, 0.09, 0.07, 0.96]);
        ui.fill_rect(x0, y0, box_w, 2.0, [0.74, 0.54, 0.28, 0.95]);
        ui.fill_rect(x0, y0 + box_h - 2.0, box_w, 2.0, [0.74, 0.54, 0.28, 0.95]);

        let revealed = quake_core::seats_fx_hud::finale_visible_prefix(text, elapsed);
        let lines = wrap_words(revealed, 42);
        let fpx = (13.0 * scale).clamp(11.0, 20.0);
        let line_h = fpx * 1.45;
        let max_lines = ((box_h - 68.0 * scale) / line_h).max(1.0) as usize;
        for (i, line) in lines.iter().take(max_lines).enumerate() {
            Self::draw_hud_text_helper(
                ui,
                body_font,
                title_font,
                hud,
                x0 + 24.0 * scale,
                y0 + 24.0 * scale + i as f32 * line_h,
                fpx,
                [0.95, 0.90, 0.78, 1.0],
                line,
            );
        }
        if revealed.len() >= text.len()
            && quake_core::seats_fx_hud::can_dismiss_intermission(elapsed)
        {
            let pulse = 0.65 + 0.35 * ((now_ms / 420.0).sin() as f32);
            let cont = "PRESS SPACE TO CONTINUE";
            let cw = OverlayBuilder::measure_text(title_font, fpx, cont);
            ui.draw_text(
                title_font,
                x0 + (box_w - cw) * 0.5,
                y0 + box_h - 30.0 * scale,
                fpx,
                [1.0, 0.78, 0.34, pulse],
                true,
                cont,
            );
        }
    }

    fn draw_profiler_hud(
        &self,
        ui: &mut OverlayBuilder,
        body_font: Option<&ProportionalFont>,
        w: f32,
        _h: f32,
        hud: &HudStats<'_>,
    ) {
        let p = &self.ext_hud.profiler;
        let fps = if p.fps > 0.0 { p.fps } else { hud.fps };
        let frame_ms = if p.frame_ms > 0.0 {
            p.frame_ms
        } else if fps > 0.1 {
            1000.0 / fps
        } else {
            0.0
        };
        let renderer = if !p.renderer.is_empty() {
            p.renderer.as_str()
        } else {
            hud.renderer_label
        };
        let mut flags = Vec::new();
        if hud.god {
            flags.push("GOD");
        }
        if hud.noclip {
            flags.push("NOCLIP");
        }
        let flag_suffix = if flags.is_empty() {
            String::new()
        } else {
            format!(" [{}]", flags.join("+"))
        };
        let lines = [
            format!("FPS: {fps:>5.1}  ({frame_ms:>4.1} ms)"),
            format!(
                "GP:{:.1}  VIS:{:.1}  DRAW:{:.1} ms",
                p.gp_ms, p.vis_ms, p.draw_ms
            ),
            format!("BATCHES: {}   TRIS: {}", p.batches, p.tris),
            format!(
                "ENTITIES: {}   PEERS: {}   TICK: {:.0} Hz",
                p.entities, hud.remote_peers, p.tick_hz
            ),
            format!("{} | {}{flag_suffix}", hud.product, renderer),
        ];
        let font_px = 11.5f32;
        let line_h = 15.0f32;
        let box_w = 224.0f32.min(w - 16.0);
        let box_h = lines.len() as f32 * line_h + 14.0;
        let x0 = (w - box_w - 10.0).max(8.0);
        let y0 = 10.0f32;

        ui.fill_rect(x0, y0, box_w, box_h, [0.025, 0.035, 0.05, 0.84]);
        let fps_col = if fps >= 55.0 {
            [0.36, 0.94, 0.46, 1.0]
        } else if fps >= 30.0 {
            [0.98, 0.82, 0.28, 1.0]
        } else {
            [0.98, 0.32, 0.24, 1.0]
        };
        ui.fill_rect(x0, y0, box_w, 2.0, fps_col);
        for (i, line) in lines.iter().enumerate() {
            let col = if i == 0 {
                fps_col
            } else {
                [0.86, 0.90, 0.95, 0.96]
            };
            ui.draw_text(
                body_font,
                x0 + 8.0,
                y0 + 7.0 + i as f32 * line_h,
                font_px,
                col,
                true,
                line,
            );
        }
    }

    fn draw_console(
        &self,
        ui: &mut OverlayBuilder,
        body_font: Option<&ProportionalFont>,
        w: f32,
        h: f32,
    ) {
        let con_h = h * 0.48;
        ui.fill_rect(0.0, 0.0, w, con_h, [0.025, 0.035, 0.05, 0.90]);
        ui.fill_rect(0.0, con_h - 2.0, w, 2.0, [0.85, 0.50, 0.18, 1.0]);
        let mult = match self.menus.settings.console_scale.as_str() {
            "1" => 0.85,
            "2" => 1.15,
            "3" => 1.45,
            "4" => 1.75,
            _ => 1.0,
        };
        let font_px = ((h * 0.024).clamp(12.0, 18.0) * mult).clamp(10.0, 32.0);
        let line_h = font_px * 1.28;
        let visible = ((con_h - line_h * 2.4) / line_h).max(1.0) as usize;
        let start = self.console_lines.len().saturating_sub(visible);
        for (i, line) in self.console_lines[start..].iter().enumerate() {
            ui.draw_text(
                body_font,
                12.0,
                10.0 + i as f32 * line_h,
                font_px,
                [0.86, 0.89, 0.94, 1.0],
                true,
                line,
            );
        }
        let prompt = format!("] {}_", self.console_input);
        ui.draw_text(
            body_font,
            12.0,
            con_h - line_h - 6.0,
            font_px,
            [1.0, 0.84, 0.40, 1.0],
            true,
            &prompt,
        );

        // Live syntax hint bar rendered directly beneath the console input line.
        if let Some(hint) = self.console_hint() {
            let hint_px = (font_px * 0.85).clamp(10.0, 22.0);
            let bar_h = hint_px * 1.45;
            ui.fill_rect(0.0, con_h, w, bar_h, [0.04, 0.06, 0.09, 0.92]);
            ui.fill_rect(0.0, con_h + bar_h - 1.0, w, 1.0, [0.45, 0.34, 0.18, 0.75]);
            ui.draw_text(
                body_font,
                12.0,
                con_h + (bar_h - hint_px) * 0.45,
                hint_px,
                [0.68, 0.86, 0.98, 0.95],
                true,
                &format!("Hint: {hint}"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::content::GameFamily;
    use quake_contracts::identity::create_identity_owner;
    use quake_render::resources::{MediaClock, RendererResourceOwner};
    use std::collections::HashMap;

    fn sample_hud() -> HudStats<'static> {
        HudStats {
            in_game: false,
            product: "q1-classic-id1",
            map: "maps/e1m1.bsp",
            renderer_label: "GL",
            fps: 60.0,
            health: 100,
            armor: 50,
            ammo: Some(25),
            ammo_warning: None,
            kills: 1,
            total_enemies: 10,
            weapon: "SHOTGUN",
            weapon_slot: 1,
            weapon_count: 6,
            damage_flash: 0.0,
            pickup_flash: 0.0,
            hit_marker: 0.0,
            quad_timer: 0.0,
            invuln_timer: 0.0,
            invis_timer: 0.0,
            suit_timer: 0.0,
            hud_font: None,
            weapon_icon: None,
            ammo_icon: None,
            native_hud: None,
            weapon_icons: None,
            ammo_pools: [25, 0, 0, 0],
            armor_type: 0.3,
            secrets_found: 0,
            total_secrets: 0,
            level_time: 0.0,
            firing: false,
            remote_peers: 0,
            noclip: false,
            god: false,
        }
    }

    fn sample_ctx() -> MenuHostContext {
        MenuHostContext {
            in_game: false,
            active_product: "q1-classic-id1".into(),
            active_map: "maps/e1m1.bsp".into(),
            active_family: GameFamily::Q1,
            renderer_backend: "gl".into(),
            window_width: 960,
            window_height: 600,
            fullscreen: false,
            display_modes: vec![(960, 600), (1920, 1080)],
            audio_devices: Vec::new(),
            user_root: None,
            is_hosting: false,
        }
    }

    fn make_assets() -> OverlayAssets {
        let owner = Rc::new(RendererResourceOwner {
            session: create_identity_owner("overlay-test").session().clone(),
            generation: 0,
        });
        let images = SceneImageRegistry::new(owner, MediaClock::system());
        OverlayAssets::create(&images).expect("overlay assets")
    }

    #[test]
    fn overlay_assets_register_white_at_ordinal_zero() {
        let assets = make_assets();
        assert_eq!(assets.white_image.ordinal, 0);
        assert_eq!(assets.font_image.ordinal, 1);

        let mut ui = OverlayUiState::new(
            true,
            vec![CatalogProductInfo {
                id: "q1-classic-id1".to_string(),
                title: "Quake".to_string(),
                family: GameFamily::Q1,
                edition: "classic".to_string(),
                installed: true,
                default_map: "maps/start.bsp".to_string(),
                maps: vec!["maps/start.bsp".to_string(), "maps/e1m1.bsp".to_string()],
                map_labels: HashMap::new(),
                models: vec!["player".to_string()],
                skins_by_model: HashMap::new(),
            }],
            AllSettings::default(),
            "q1-classic-id1",
        );
        let batches = ui.build_batches(&assets, 960, 600, &sample_hud(), &sample_ctx(), 0.0);
        assert!(!batches.is_empty(), "expected non-empty menu draw batches");
    }

    #[test]
    fn ui_mode_state_machine_is_mutually_exclusive() {
        let mut ui = OverlayUiState::new(true, Vec::new(), AllSettings::default(), "");
        assert_eq!(ui.mode(), UiMode::Menu);
        assert!(ui.is_menu());
        assert!(!ui.is_console());
        assert!(!ui.is_gameplay());

        ui.toggle_console(false);
        assert_eq!(ui.mode(), UiMode::Console);
        assert!(!ui.is_menu());
        ui.toggle_console(false);
        assert_eq!(ui.mode(), UiMode::Menu);

        ui.set_mode(UiMode::Gameplay, true);
        assert!(ui.is_gameplay());
        ui.toggle_console(true);
        assert!(ui.is_console());
        ui.toggle_console(true);
        assert!(ui.is_gameplay());
    }

    #[test]
    fn weapon_wheel_sector_picker_maps_directions_and_deadzone() {
        // Inside center deadzone -> None
        assert_eq!(pick_weapon_wheel_sector(0.0, 0.0, 8), None);
        assert_eq!(pick_weapon_wheel_sector(5.0, -5.0, 8), None);
        assert_eq!(pick_weapon_wheel_sector(50.0, 0.0, 0), None);
        // 12 o'clock (up) -> sector 0
        assert_eq!(pick_weapon_wheel_sector(0.0, -60.0, 8), Some(0));
        // 3 o'clock (right) -> sector 2
        assert_eq!(pick_weapon_wheel_sector(60.0, 0.0, 8), Some(2));
        // 6 o'clock (down) -> sector 4
        assert_eq!(pick_weapon_wheel_sector(0.0, 60.0, 8), Some(4));
        // 9 o'clock (left) -> sector 6
        assert_eq!(pick_weapon_wheel_sector(-60.0, 0.0, 8), Some(6));
    }

    #[test]
    fn console_autocomplete_hints_and_reverse_history_search() {
        let mut ui = OverlayUiState::new(false, Vec::new(), AllSettings::default(), "");
        // Prefix unique completion
        ui.console_input = "nocl".into();
        ui.autocomplete_console();
        assert_eq!(ui.console_input, "noclip ");
        assert!(ui.console_hint().unwrap_or("").contains("flying"));

        // Fuzzy subsequence completion (`vprs` -> `visual_preset`)
        ui.console_input = "vispre".into();
        ui.autocomplete_console();
        assert_eq!(ui.console_input, "visual_preset ");
        assert!(ui.console_hint().unwrap_or("").contains("classic|modern"));

        // Reverse history search (`Ctrl-R`)
        ui.command_history = vec!["map e1m1".into(), "fov 110".into(), "map q3dm1".into()];
        let matched = ui.reverse_search_history("map");
        assert_eq!(matched.as_deref(), Some("map q3dm1"));
        assert_eq!(ui.console_input, "map q3dm1");
        assert_eq!(ui.history_cursor, Some(2));
    }

    #[test]
    fn native_q1_q2_q3_compact_and_minimal_huds_generate_draw_batches() {
        let assets = make_assets();
        let ctx = sample_ctx();
        let mut hud = sample_hud();
        hud.in_game = true;
        hud.quad_timer = 12.0;

        for (family, style) in [
            (GameFamily::Q1, "native"),
            (GameFamily::Q2, "native"),
            (GameFamily::Q3, "native"),
            (GameFamily::Q1, "compact"),
            (GameFamily::Q3, "minimal"),
        ] {
            let mut ui = OverlayUiState::new(false, Vec::new(), AllSettings::default(), "");
            ui.ext_hud.map_family = family;
            ui.ext_hud.hud_style = style.to_string();
            ui.ext_hud.keys_mask = 0x3;
            ui.ext_hud.air_remaining = 0.4;
            ui.ext_hud.damage_indicators = vec![(0.0, 0.9), (180.0, 0.6)];
            ui.ext_hud.captions = vec![("[Rocket fired]".into(), 1.0)];
            ui.ext_hud.crosshair_style = "circle".into();
            ui.ext_hud.crosshair_color = "cyan".into();
            let batches = ui.build_batches(&assets, 1280, 720, &hud, &ctx, 500.0);
            assert!(
                !batches.is_empty(),
                "expected draw batches for family={family:?}, style={style}"
            );
        }
    }

    #[test]
    fn profiler_scoreboard_weapon_wheel_intermission_and_finale_render_cleanly() {
        let assets = make_assets();
        let ctx = sample_ctx();
        let mut hud = sample_hud();
        hud.in_game = true;

        let mut ui = OverlayUiState::new(false, Vec::new(), AllSettings::default(), "");
        ui.ext_hud.profiler_open = true;
        ui.ext_hud.profiler = ProfilerStats {
            fps: 120.0,
            frame_ms: 8.3,
            gp_ms: 1.2,
            vis_ms: 0.9,
            draw_ms: 4.5,
            batches: 64,
            tris: 18500,
            entities: 42,
            tick_hz: 72.0,
            renderer: "OpenGL".into(),
        };
        ui.ext_hud.scoreboard_open = true;
        ui.ext_hud.match_rules = "ctf".into();
        ui.ext_hud.red_score = 3;
        ui.ext_hud.blue_score = 2;
        ui.ext_hud.scoreboard_rows = vec![
            ScoreboardRow {
                name: "Ranger".into(),
                frags: 15,
                deaths: 4,
                ping_ms: 12,
                team: Some(0),
                is_local: true,
            },
            ScoreboardRow {
                name: "Sarge".into(),
                frags: 12,
                deaths: 6,
                ping_ms: 28,
                team: Some(1),
                is_local: false,
            },
        ];
        ui.ext_hud.weapon_wheel_open = true;
        ui.ext_hud.weapon_names = vec![
            "AXE".into(),
            "SHOTGUN".into(),
            "ROCKET".into(),
            "RAIL".into(),
        ];
        ui.ext_hud.weapon_ammo = vec![None, Some(25), Some(10), Some(8)];
        ui.ext_hud.weapon_wheel_selection = Some(2);
        let batches_mid = ui.build_batches(&assets, 1280, 720, &hud, &ctx, 1000.0);
        assert!(!batches_mid.is_empty());

        ui.ext_hud.scoreboard_open = false;
        ui.ext_hud.weapon_wheel_open = false;
        ui.ext_hud.intermission = Some(IntermissionState {
            map: "e1m1".into(),
            next_map: "e1m2".into(),
            kills: 24,
            total_kills: 24,
            secrets: 3,
            total_secrets: 4,
            elapsed_secs: 145.0,
            par_secs: 180.0,
        });
        let batches_inter = ui.build_batches(&assets, 1280, 720, &hud, &ctx, 1500.0);
        assert!(!batches_inter.is_empty());

        ui.ext_hud.intermission = None;
        ui.ext_hud.finale_text = Some((
            "As the corpse of the monstrous entity Chthon sinks back into the lava whence it came, you grip the Rune of Earth Magic tightly.".into(),
            10.0,
        ));
        let batches_finale = ui.build_batches(&assets, 1280, 720, &hud, &ctx, 2000.0);
        assert!(!batches_finale.is_empty());
    }

    #[test]
    fn q1_cshifts_q2_rerelease_ctf_and_q3_hud_parity() {
        // #562: Exact Q1 liquid cshift RGBA values (`WinQuake/view.c:255-257`) & V_CalcBlend.
        let w = q1_liquid_cshift_rgba(crate::player_controller::LiquidKind::Water);
        assert!((w[0] - 130.0 / 255.0).abs() < 1e-4);
        assert!((w[1] - 80.0 / 255.0).abs() < 1e-4);
        assert!((w[2] - 50.0 / 255.0).abs() < 1e-4);
        assert!((w[3] - 128.0 / 255.0).abs() < 1e-4);
        let s = q1_liquid_cshift_rgba(crate::player_controller::LiquidKind::Slime);
        assert!((s[1] - 25.0 / 255.0).abs() < 1e-4 && (s[3] - 150.0 / 255.0).abs() < 1e-4);
        let l = q1_liquid_cshift_rgba(crate::player_controller::LiquidKind::Lava);
        assert!((l[0] - 1.0).abs() < 1e-4 && (l[1] - 80.0 / 255.0).abs() < 1e-4);
        let blend = q1_calc_blend(&[
            ([0.0, 0.0, 1.0], 30.0),
            ([215.0 / 255.0, 186.0 / 255.0, 69.0 / 255.0], 50.0),
        ]);
        assert!(blend[3] > 0.25 && blend[3] < 0.35);

        // #192: Q2 Rerelease typewriter centerprint (`0.04`s/char, `5.0`s hold).
        assert_eq!(q2_typewriter_visible_chars("Hello", 0.08, false), Some(2));
        assert_eq!(q2_typewriter_visible_chars("Hello", 0.40, false), Some(5));
        assert_eq!(q2_typewriter_visible_chars("Hello", 5.50, false), None);

        // #194: Q3 `CG_GetColorForHealth` & default crosshair index 4 (`crosshaire`).
        let full = q3_color_for_health(100, 0);
        assert_eq!(full, [1.0, 1.0, 1.0, 1.0]);
        let critical = q3_color_for_health(20, 0);
        assert_eq!(critical, [1.0, 0.0, 0.0, 1.0]);

        // Render Q2 Rerelease + Q2 CTF (#192/#195) and Q3 HUD (#194) with native assets.
        let assets = make_assets();
        let ctx = sample_ctx();
        let dummy_icon = HudIcon {
            image: assets.white_image.clone(),
            width: 16,
            height: 24,
            aspect: 16.0 / 24.0,
        };
        let mut nh = NativeHudAssets::default();
        nh.q2_nums[0] = Some(dummy_icon.clone());
        nh.q2_nums[1] = Some(dummy_icon.clone());
        nh.q2_nums[2] = Some(dummy_icon.clone());
        nh.q2_field3 = Some(dummy_icon.clone());
        nh.q3_nums[0] = Some(dummy_icon.clone());
        nh.q3_nums[1] = Some(dummy_icon.clone());
        nh.q3_armor_yellow = Some(dummy_icon.clone());
        nh.q3_select = Some(dummy_icon.clone());
        nh.q3_crosshairs[4] = Some(dummy_icon.clone());

        let mut hud = sample_hud();
        hud.in_game = true;
        hud.native_hud = Some(&nh);
        hud.quad_timer = 4.5;

        let mut ui_q2 = OverlayUiState::new(false, Vec::new(), AllSettings::default(), "");
        ui_q2.ext_hud.map_family = GameFamily::Q2;
        ui_q2.ext_hud.match_rules = "ctf".into();
        ui_q2.ext_hud.q2_ctf_team = 1;
        ui_q2.ext_hud.q2_ctf_tech = Some(2);
        ui_q2.ext_hud.q2_ctf_id_view = Some("Bitterman".into());
        ui_q2.ext_hud.q2_ctf_match_clock = Some("14:32".into());
        ui_q2.ext_hud.q2_ir_timer = 15.0;
        ui_q2.ext_hud.is_rerelease = true;
        ui_q2.ext_hud.q2_drowning_vignette = 0.55;
        ui_q2.ext_hud.q2_health_bar_name = Some("Makron".into());
        ui_q2.ext_hud.q2_health_bar_names = [Some("Makron".into()), Some("Jorg".into())];
        ui_q2.ext_hud.q2_health_bars = [Some(0.75), Some(0.40)];
        ui_q2.ext_hud.q2_story_text = Some("Infiltrate the Stroggos stronghold.".into());
        ui_q2.ext_hud.q2_inventory_open = true;
        ui_q2.ext_hud.q2_inventory_items =
            vec![("Quad Damage".into(), 1), ("Power Shield".into(), 1)];
        ui_q2.ext_hud.centerprint_text = Some("Objective updated".into());
        ui_q2.ext_hud.centerprint_elapsed = 0.2;
        let q2_batches = ui_q2.build_batches(&assets, 1280, 720, &hud, &ctx, 250.0);
        assert!(!q2_batches.is_empty());

        let mut ui_q3 = OverlayUiState::new(false, Vec::new(), AllSettings::default(), "");
        assert_eq!(ui_q3.ext_hud.q3_crosshair_index, 4);
        ui_q3.ext_hud.map_family = GameFamily::Q3;
        ui_q3.ext_hud.match_rules = "ctf".into();
        ui_q3.ext_hud.capture_limit = 5;
        ui_q3.ext_hud.haste_timer = 3.2;
        ui_q3.ext_hud.q3_medal = Some("EXCELLENT".into());
        ui_q3.ext_hud.q3_medal_timer = 2.5;
        let _ = ui_q3.build_batches(&assets, 1280, 720, &hud, &ctx, 1000.0);
        hud.weapon_slot = 2; // triggers 1400ms weapon select bar!
        let q3_batches = ui_q3.build_batches(&assets, 1280, 720, &hud, &ctx, 1100.0);
        assert!(!q3_batches.is_empty());
    }

    #[test]
    fn hud_follows_player_character_family_independently_of_map_family() {
        let assets = make_assets();
        let ctx = sample_ctx();
        let dummy_icon = HudIcon {
            image: assets.white_image.clone(),
            width: 24,
            height: 24,
            aspect: 1.0,
        };
        let mut nh = NativeHudAssets {
            q1_sbar: Some(dummy_icon.clone()),
            q1_ibar: Some(dummy_icon.clone()),
            q2_health: Some(dummy_icon.clone()),
            q3_head: Some(dummy_icon.clone()),
            q3_armor_yellow: Some(dummy_icon.clone()),
            ..NativeHudAssets::default()
        };
        nh.q1_nums[0] = Some(dummy_icon.clone());
        nh.q1_nums[1] = Some(dummy_icon.clone());
        nh.q1_nums[2] = Some(dummy_icon.clone());
        nh.q2_nums[0] = Some(dummy_icon.clone());
        nh.q2_nums[1] = Some(dummy_icon.clone());
        nh.q3_nums[0] = Some(dummy_icon.clone());
        nh.q3_nums[1] = Some(dummy_icon.clone());
        nh.q3_nums[2] = Some(dummy_icon.clone());
        nh.q3_crosshairs[4] = Some(dummy_icon);

        let mut hud = sample_hud();
        hud.in_game = true;
        hud.native_hud = Some(&nh);

        // 1. Q3 character (`hud_family = Some(Q3)`) playing on a Q1 map (`map_family = Q1`) -> Q3 HUD!
        let mut ui = OverlayUiState::new(false, Vec::new(), AllSettings::default(), "");
        ui.ext_hud.map_family = GameFamily::Q1;
        ui.ext_hud.hud_family = Some(GameFamily::Q3);
        ui.ext_hud.weapon_family = GameFamily::Q1;
        assert_eq!(ui.ext_hud.effective_hud_family(), GameFamily::Q3);
        hud.weapon_slot = 1;
        let _ = ui.build_batches(&assets, 1280, 720, &hud, &ctx, 100.0);
        hud.weapon_slot = 2;
        let q3_on_q1 = ui.build_batches(&assets, 1280, 720, &hud, &ctx, 200.0);
        assert!(!q3_on_q1.is_empty());
        assert!(
            ui.q3_weapon_select_until_ms > 1500.0,
            "Q3 character on Q1 map must trigger Q3 WEAPON_SELECT_TIME HUD carousel"
        );

        // 2. Q2 character (`hud_family = Some(Q2)`) playing on a Q3 map (`map_family = Q3`) -> Q2 HUD!
        ui.ext_hud.map_family = GameFamily::Q3;
        ui.ext_hud.hud_family = Some(GameFamily::Q2);
        assert_eq!(ui.ext_hud.effective_hud_family(), GameFamily::Q2);
        let q2_on_q3 = ui.build_batches(&assets, 1280, 720, &hud, &ctx, 300.0);
        assert!(!q2_on_q3.is_empty());

        // 3. Q1 character (`hud_family = Some(Q1)`) playing on a Q2 map (`map_family = Q2`) -> Q1 HUD!
        ui.ext_hud.map_family = GameFamily::Q2;
        ui.ext_hud.hud_family = Some(GameFamily::Q1);
        ui.ext_hud.weapon_family = GameFamily::Q3;
        assert_eq!(ui.ext_hud.effective_hud_family(), GameFamily::Q1);
        let q1_on_q2 = ui.build_batches(&assets, 1280, 720, &hud, &ctx, 400.0);
        assert!(!q1_on_q2.is_empty());
    }
}
