// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 cgame draw helpers (pure half).
//! Port of `src/content/q3/presentation/draw-tools.ts`
//! (`drawStrlen`, `fadeColor`, `teamColor`, `getColorForHealth`).
//! The `ClientDrawTools` recorder stays host-bound.

use quake_contracts::math::Vec4;

use crate::q3_definitions::{ARMOR_PROTECTION, TEAM_BLUE, TEAM_RED, TEAM_SPECTATOR};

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
        return Err(format!("Mission HUD source string exceeds {} bytes", maximum.saturating_sub(1)));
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
    let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
    bytes[..end].iter().map(|byte| *byte as char).collect()
}

fn white(alpha: f64) -> Vec4 {
    Vec4 { x: 1.0, y: 1.0, z: 1.0, w: alpha as f32 }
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
        1 => Vec4 { x: 1.0, y: 0.2, z: 0.2, w: 1.0 },
        2 => Vec4 { x: 0.2, y: 0.2, z: 1.0, w: 1.0 },
        3 => Vec4 { x: 0.7, y: 0.7, z: 0.7, w: 1.0 },
        _ => white(1.0),
    }
}

/// `getColorForHealth`.
pub fn get_color_for_health(health: i32, armor: i32) -> Vec4 {
    if health <= 0 {
        return Vec4 { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strlen_counts_visible_characters() {
        assert_eq!(draw_strlen("abc").unwrap(), 3);
        assert_eq!(draw_strlen("a^b").unwrap(), 1);
        assert_eq!(draw_strlen("a^^b").unwrap(), 2);
        assert!(draw_strlen("Ā").is_err());
    }

    #[test]
    fn fade_and_team_colors() {
        assert_eq!(fade_color(100.0, 0.0, 200.0), None);
        let faded = fade_color(250.0, 100.0, 300.0).unwrap();
        assert_eq!(faded.w, 0.75);
        assert_eq!(team_color(TEAM_RED).x, 1.0);
        assert_eq!(team_color(TEAM_BLUE).z, 1.0);
        assert_eq!(team_color(TEAM_SPECTATOR).x, 0.7);
    }

    #[test]
    fn health_color_ramps() {
        assert_eq!(get_color_for_health(0, 0).x, 0.0);
        assert_eq!(get_color_for_health(100, 0).y, 1.0);
        assert_eq!(get_color_for_health(100, 0).z, 1.0);
        assert_eq!(get_color_for_health(25, 100).y, 1.0);
        assert_eq!(get_color_for_health(25, 0).y, 0.0);
    }

    #[test]
    fn mission_hud_source_helpers() {
        assert_eq!(MISSION_FEEDER_RED, 5);
        assert_eq!(MISSION_FEEDER_BLUE, 6);
        assert_eq!(MISSION_FEEDER_SCOREBOARD, 11);
        assert_eq!(mission_hud_source_text("ab\0cd", 10).unwrap(), "ab");
        assert!(mission_hud_source_text("toolong", 4).is_err());
        assert_eq!(mission_hud_fold("ABC"), "abc");
        assert_eq!(mission_hud_asset_key(Some("A/B")), Some("a/b".to_string()));
        assert_eq!(mission_hud_asset_key(None), None);
        assert_eq!(mission_hud_script_source(b"hi\0ignored"), "hi");
    }
}