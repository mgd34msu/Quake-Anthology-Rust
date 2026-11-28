// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 cgame draw helpers (pure half).
//! Port of `src/content/q3/presentation/draw-tools.ts`
//! (`drawStrlen`, `fadeColor`, `teamColor`, `getColorForHealth`, `colorForHealth`,
//! plus the `proportionalStringWidth` / `bannerStringWidth` re-exports).
//! The `ClientDrawTools` recorder stays host-bound.

use quake_contracts::math::Vec4;

/// Re-exports of `proportionalStringWidth` / `bannerStringWidth`
/// (`draw-tools.ts` re-exports them from `text/q3-font.ts`).
pub use quake_core::q3_font_draw::{banner_string_width, proportional_string_width};

use crate::q3_definitions::ARMOR_PROTECTION;
use crate::q3_presentation_runtime::ClientGameState;
use crate::{stat_schema, PlayerStateRecord};

/// `drawStrlen`: visible characters, skipping `^` escape pairs.
pub fn draw_strlen(text: &str) -> Result<usize, String> {
    for ch in text.chars() {
        if ch as u32 > 255 {
            return Err("Cgame text requires byte characters".to_string());
        }
    }
    let mut count = 0;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '^' {
            if let Some(next) = chars.peek() {
                let next_len = next.len_utf8();
                if next_len == 1 && *next as u32 != 0 && *next != '^' {
                    let _ = chars.next();
                    continue;
                }
            }
        }
        count += 1;
    }
    Ok(count)
}

/// Mission HUD score feeders (`mission-hud.ts`).
pub const MISSION_FEEDER_RED: i32 = 5;
/// Mission HUD score feeders.
pub const MISSION_FEEDER_BLUE: i32 = 6;
/// Mission HUD score feeders.
pub const MISSION_FEEDER_SCOREBOARD: i32 = 11;

/// `MissionOwnerDrawFlags` (`mission-owner-draw.ts`).
pub const MISSION_DRAW_BLUE_FLAG: i32 = 0x1;
/// Mission owner draw flags.
pub const MISSION_DRAW_RED_FLAG: i32 = 0x2;
/// Mission owner draw flags.
pub const MISSION_DRAW_ANY_TEAM_GAME: i32 = 0x4;
/// Mission owner draw flags.
pub const MISSION_DRAW_HARVESTER: i32 = 0x8;
/// Mission owner draw flags.
pub const MISSION_DRAW_ONEFLAG: i32 = 0x10;
/// Mission owner draw flags.
pub const MISSION_DRAW_CTF: i32 = 0x20;
/// Mission owner draw flags.
pub const MISSION_DRAW_OBELISK: i32 = 0x40;
/// Mission owner draw flags.
pub const MISSION_DRAW_HEALTH_CRITICAL: i32 = 0x80;
/// Mission owner draw flags.
pub const MISSION_DRAW_SINGLEPLAYER: i32 = 0x100;
/// Mission owner draw flags.
pub const MISSION_DRAW_TOURNAMENT: i32 = 0x200;
/// Mission owner draw flags.
pub const MISSION_DRAW_VOICE: i32 = 0x400;
/// Mission owner draw flags.
pub const MISSION_DRAW_PLAYER_FLAG: i32 = 0x800;
/// Mission owner draw flags.
pub const MISSION_DRAW_LAN_ONLY: i32 = 0x1000;
/// Mission owner draw flags.
pub const MISSION_DRAW_MINED: i32 = 0x2000;
/// Mission owner draw flags.
pub const MISSION_DRAW_HEALTH_OK: i32 = 0x4000;
/// Mission owner draw flags.
pub const MISSION_DRAW_TEAMINFO: i32 = 0x8000;
/// Mission owner draw flags.
pub const MISSION_DRAW_NO_TEAMINFO: i32 = 0x10000;
/// Mission owner draw flags.
pub const MISSION_DRAW_OTHER_FLAG: i32 = 0x20000;
/// Mission owner draw flags.
pub const MISSION_DRAW_YOUR_FLAG: i32 = 0x40000;
/// Mission owner draw flags.
pub const MISSION_DRAW_ANY_NON_TEAM: i32 = 0x80000;
/// Mission owner draw flags.
pub const MISSION_DRAW_2D_ONLY: i32 = 0x10000000;

/// `MissionOwnerDrawId` range (`mission-owner-draw.ts`).
pub const MISSION_OWNER_DRAW_FIRST: i32 = 1;
/// `MissionOwnerDrawId` range.
pub const MISSION_OWNER_DRAW_LAST: i32 = 69;

/// Mission HUD `sourceText`: NUL-terminated source-byte string, bounded.
pub fn mission_hud_source_text(value: &str, maximum: usize) -> Result<String, String> {
    let text = value.split('\0').next().unwrap_or("");
    if text.len() >= maximum {
        return Err(format!(
            "Mission HUD source string exceeds {} bytes",
            maximum.saturating_sub(1)
        ));
    }
    if text.chars().any(|ch| ch as u32 > 255) {
        return Err("Mission HUD text requires source byte characters".to_string());
    }
    Ok(text.to_string())
}

/// Mission HUD `fold`: ASCII lowercase.
pub fn mission_hud_fold(value: &str) -> String {
    value
        .chars()
        .map(|ch| {
            if ch.is_ascii_uppercase() {
                ((ch as u32) + 32) as u8 as char
            } else {
                ch
            }
        })
        .collect()
}

/// Mission HUD `assetKey`.
pub fn mission_hud_asset_key(path: Option<&str>) -> Option<String> {
    path.map(mission_hud_fold)
}

/// Mission HUD `scriptSource` text (NUL-terminated byte text).
pub fn mission_hud_script_source(bytes: &[u8]) -> String {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    bytes[..end].iter().map(|byte| *byte as char).collect()
}

fn white(alpha: f64) -> Vec4 {
    Vec4 {
        x: 1.0,
        y: 1.0,
        z: 1.0,
        w: alpha as f32,
    }
}

/// `fadeColor`.
pub fn fade_color(time: f64, start_msec: f64, total_msec: f64) -> Option<Vec4> {
    let start = start_msec as i32;
    let total = total_msec as i32;
    let elapsed = (time as i32).wrapping_sub(start);
    if start == 0 || elapsed >= total {
        return None;
    }
    let remaining = total.wrapping_sub(elapsed);
    Some(white(if remaining < 200 {
        remaining as f64 / 200.0
    } else {
        1.0
    }))
}

/// `teamColor`.
pub fn team_color(team: i32) -> Vec4 {
    match team {
        1 => Vec4 {
            x: 1.0,
            y: 0.2,
            z: 0.2,
            w: 1.0,
        },
        2 => Vec4 {
            x: 0.2,
            y: 0.2,
            z: 1.0,
            w: 1.0,
        },
        3 => Vec4 {
            x: 0.7,
            y: 0.7,
            z: 0.7,
            w: 1.0,
        },
        _ => white(1.0),
    }
}

/// `getColorForHealth`.
pub fn get_color_for_health(health: i32, armor: i32) -> Vec4 {
    if health <= 0 {
        return Vec4 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        };
    }
    let maximum = ((health as f64 * ARMOR_PROTECTION) / (1.0 - ARMOR_PROTECTION)) as i32;
    let health = health + armor.min(maximum);
    Vec4 {
        x: 1.0,
        y: if health > 60 {
            1.0
        } else if health < 30 {
            0.0
        } else {
            ((health - 30) as f64 / 30.0) as f32
        },
        z: if health >= 100 {
            1.0
        } else if health < 66 {
            0.0
        } else {
            ((health - 66) as f64 / 33.0) as f32
        },
        w: 1.0,
    }
}

/// `colorForHealth`: health color for a player state.
/// The state is passed directly and `stat_schema` selects the
/// health/armor slots for the state product. For the `ClientGameState`
/// snapshot entry point (`state.snap`), see
/// [`color_for_health_snapshot`].
pub fn color_for_health(player_state: &PlayerStateRecord) -> Vec4 {
    let schema = stat_schema(&player_state.product);
    get_color_for_health(
        player_state.stats.get(schema.health),
        player_state.stats.get(schema.armor),
    )
}

/// `colorForHealth` snapshot-level leg (`draw-tools.ts:62`):
/// reads `state.snap.stats` through `stat_schema(&state.product)`.
/// The TS form throws `"CG_ColorForHealth requires a current snapshot"`
/// when `snap` is null; the Rust port returns that as `Err`.
/// Uses the game-state product, mirroring how
/// `RetailSnapshot::from_player_state` resolves `owned_weapons_bits`
/// from the copied stats for the state's product.
pub fn color_for_health_snapshot(state: &ClientGameState) -> Result<Vec4, String> {
    let snapshot = state
        .snap
        .as_ref()
        .ok_or_else(|| "CG_ColorForHealth requires a current snapshot".to_string())?;
    let schema = stat_schema(&state.product);
    Ok(get_color_for_health(
        snapshot.stats[schema.health],
        snapshot.stats[schema.armor],
    ))
}

// --- Live layer: ClientDrawTools (draw-2D) ---
// Port of `ClientDrawTools` in `src/content/q3/presentation/draw-tools.ts`.
// The stretch-640 space gate, side/top-bottom thickness scaling, and the
// tile-clear box split are real layout math over the `Draw2D` seam.

fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Draw-2D seam (`Draw2D` in TS).
pub trait Draw2dHost {
    fn scale_x(&self) -> f64;
    fn scale_y(&self) -> f64;
    fn adjust_from_640(&self, rect: [i32; 4]) -> [i32; 4];
    fn set_color(&mut self, color: Option<[f64; 4]>);
    fn stretch_pic(&mut self, rect: [i32; 4], shader: Option<&str>);
    fn stretch_pixels(&mut self, rect: [i32; 4]);
    fn draw_pic(&mut self, rect: [i32; 4], shader: Option<&str>);
    fn draw_char(&mut self, x: i32, y: i32, w: i32, h: i32, code: i32);
    fn draw_string(&mut self, x: i32, y: i32, text: &str, char_w: i32, char_h: i32, shadow: bool);
}

/// Stretch-640 space label.
pub const DRAW_SPACE: &str = "stretch-640";

/// `ClientDrawTools` live recorder.
#[derive(Debug, Default)]
pub struct ClientDrawTools {
    pub space: String,
}

impl ClientDrawTools {
    pub fn new(space: &str) -> Result<Self, String> {
        if space != DRAW_SPACE {
            return Err("Cgame drawing requires stretch-640 coordinates".to_string());
        }
        Ok(Self {
            space: space.to_string(),
        })
    }

    /// `fillRect` — white-picture fill outlined by color set/reset.
    pub fn fill_rect<D: Draw2dHost>(&self, draw: &mut D, rect: [i32; 4], color: Option<[f64; 4]>) {
        draw.set_color(color);
        draw.stretch_pic(rect, None);
        draw.set_color(None);
    }

    /// `drawSides` — scaled side thickness over the adjusted rect.
    pub fn draw_sides<D: Draw2dHost>(&self, draw: &mut D, rect: [i32; 4], size: f64) {
        let r = draw.adjust_from_640(rect);
        let width = f(f(size) * draw.scale_x()) as i32;
        draw.stretch_pixels([r[0], r[1], width, r[3]]);
        draw.stretch_pixels([r[0] + r[2] - width, r[1], width, r[3]]);
    }

    /// `drawTopBottom`.
    pub fn draw_top_bottom<D: Draw2dHost>(&self, draw: &mut D, rect: [i32; 4], size: f64) {
        let r = draw.adjust_from_640(rect);
        let height = f(f(size) * draw.scale_y()) as i32;
        draw.stretch_pixels([r[0], r[1], r[2], height]);
        draw.stretch_pixels([r[0], r[1] + r[3] - height, r[2], height]);
    }

    /// `drawRect` — top/bottom then sides.
    pub fn draw_rect<D: Draw2dHost>(
        &self,
        draw: &mut D,
        rect: [i32; 4],
        size: f64,
        color: Option<[f64; 4]>,
    ) {
        draw.set_color(color);
        self.draw_top_bottom(draw, rect, size);
        self.draw_sides(draw, rect, size);
        draw.set_color(None);
    }

    /// `drawPic`.
    pub fn draw_pic<D: Draw2dHost>(&self, draw: &mut D, rect: [i32; 4], shader: Option<&str>) {
        draw.draw_pic(rect, shader);
    }

    /// `drawChar` — space code points are skipped.
    pub fn draw_char<D: Draw2dHost>(
        &self,
        draw: &mut D,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        code: i32,
    ) {
        if (code & 255) == 32 {
            return;
        }
        draw.draw_char(x, y, w, h, code);
    }

    /// `drawBigString` — 16x16 shadowed text.
    pub fn draw_big_string<D: Draw2dHost>(&self, draw: &mut D, x: i32, y: i32, text: &str) {
        draw.draw_string(x, y, text, 16, 16, true);
    }

    /// `drawSmallString` — 8x16 unshadowed text.
    pub fn draw_small_string<D: Draw2dHost>(&self, draw: &mut D, x: i32, y: i32, text: &str) {
        draw.draw_string(x, y, text, 8, 16, false);
    }

    /// `tileClear` boxes — top, bottom, left, right strips around the
    /// refdef window (full-screen views need no clearing).
    pub fn tile_clear_boxes(
        rect: [i32; 4],
        view: [i32; 4],
        width: i32,
        height: i32,
    ) -> Vec<[i32; 4]> {
        let _ = rect;
        let (x, y, w, h) = (view[0], view[1], view[2], view[3]);
        if x == 0 && y == 0 && w == width && h == height {
            return Vec::new();
        }
        let top = y;
        let bottom = top + h - 1;
        let left = x;
        let right = left + w - 1;
        vec![
            [0, 0, width, top],
            [0, bottom, width, height - bottom],
            [0, top, left, bottom - top + 1],
            [right, top, width - right, bottom - top + 1],
        ]
    }

    /// Health color for the status bar.
    pub fn health_color(health: i32, armor: i32) -> Vec4 {
        get_color_for_health(health, armor)
    }
}
