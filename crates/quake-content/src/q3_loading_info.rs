// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 loading info kernels. Pure core of
//! `src/content/q3/presentation/info.ts` (cg_info.c): client loading
//! caps, icon grids, fallback paths, and info-line layout.

pub const MAX_LOADING_CLIENTS: i32 = 64;
pub const MAX_PLAYER_ICONS: usize = 16;
pub const MAX_ITEM_ICONS: usize = 26;
pub const PLAYER_ICON_X: i32 = 16;
pub const PLAYER_ICON_STRIDE: i32 = 78;
pub const PLAYER_ICON_Y: i32 = 284;
pub const PLAYER_ICON_SIZE: i32 = 64;
pub const ITEM_ICON_X: i32 = 16;
pub const ITEM_ICON_STRIDE: i32 = 48;
pub const ITEM_ICON_Y: i32 = 360;
pub const ITEM_ICON_ROW: i32 = 40;
pub const ITEM_ICON_PER_ROW: i32 = 13;
pub const ITEM_ICON_SIZE: i32 = 32;
pub const LOADING_TEXT_Y: i32 = 96;
pub const INFO_START_Y: i32 = 148;
pub const INFO_LINE_STEP: i32 = 27;
pub const INFO_MOTD_GAP: i32 = 10;
pub const LEVELSHOT_FALLBACK: &str = "menu/art/unknownmap";
pub const DEFAULT_ICON: &str = "models/players/sarge/icon_default.tga";
pub const GT_FFA: i32 = 0;
pub const GT_SINGLE_PLAYER: i32 = 2;
pub const GT_TOURNAMENT: i32 = 1;
pub const GT_TEAM: i32 = 3;
pub const GT_CTF: i32 = 4;
pub const GT_1FCTF: i32 = 5;
pub const GT_OBELISK: i32 = 6;
pub const GT_HARVESTER: i32 = 7;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Player icon grid position.
pub fn player_icon_pos(index: i32) -> (i32, i32) {
    (PLAYER_ICON_X + index * PLAYER_ICON_STRIDE, PLAYER_ICON_Y)
}

/// Item icon grid position (wraps at 13 per row).
pub fn item_icon_pos(index: i32) -> (i32, i32) {
    let row = if index >= ITEM_ICON_PER_ROW {
        ITEM_ICON_ROW
    } else {
        0
    };
    (
        PLAYER_ICON_X + (index % ITEM_ICON_PER_ROW) * ITEM_ICON_STRIDE,
        ITEM_ICON_Y + row,
    )
}

/// Split a model value into model and skin at the last slash.
pub fn split_model(value: &str) -> (String, String) {
    match value.rfind('/') {
        Some(slash) => (value[..slash].to_string(), value[slash + 1..].to_string()),
        None => (value.to_string(), "default".to_string()),
    }
}

/// Icon path candidates in fallback order.
pub fn icon_candidates(model: &str, skin: &str) -> Vec<String> {
    vec![
        format!("models/players/{}/icon_{}.tga", model, skin),
        format!("models/players/characters/{}/icon_{}.tga", model, skin),
        DEFAULT_ICON.to_string(),
    ]
}

/// Gametype display name.
pub fn gametype_name(missionpack: bool, game_type: i32) -> &'static str {
    match (game_type, missionpack) {
        (GT_FFA, _) => "Free For All",
        (GT_SINGLE_PLAYER, _) => "Single Player",
        (GT_TOURNAMENT, _) => "Tournament",
        (GT_TEAM, _) => "Team Deathmatch",
        (GT_CTF, _) => "Capture The Flag",
        (GT_1FCTF, true) => "One Flag CTF",
        (GT_OBELISK, true) => "Overload",
        (GT_HARVESTER, true) => "Harvester",
        _ => "Unknown Gametype",
    }
}

/// CleanText: caret escapes a following non-caret, printable kept.
pub fn clean_text(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut result = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        let byte = chars[index] as u32;
        let is_caret = byte == 94 && index + 1 < chars.len() && chars[index + 1] != '^';
        if is_caret {
            index += 1;
        } else if (32..=126).contains(&byte) {
            result.push(chars[index]);
        }
        index += 1;
    }
    result
}

#[cfg(test)]
mod q3_loading_info_tests {
    use super::*;

    #[test]
    fn grids() {
        assert_eq!(player_icon_pos(0), (16, 284));
        assert_eq!(player_icon_pos(3), (250, 284));
        assert_eq!(item_icon_pos(0), (16, 360));
        assert_eq!(item_icon_pos(12), (592, 360));
        assert_eq!(item_icon_pos(13), (16, 400));
        assert_eq!(item_icon_pos(25), (592, 400));
        assert_eq!(MAX_LOADING_CLIENTS, 64);
        assert_eq!(MAX_PLAYER_ICONS, 16);
        assert_eq!(MAX_ITEM_ICONS, 26);
        assert_eq!(LOADING_TEXT_Y, 96);
        assert_eq!(INFO_START_Y, 148);
        assert_eq!(INFO_LINE_STEP, 27);
    }

    #[test]
    fn names() {
        assert_eq!(
            split_model("sarge"),
            ("sarge".to_string(), "default".to_string())
        );
        assert_eq!(split_model("a/b"), ("a".to_string(), "b".to_string()));
        let candidates = icon_candidates("sarge", "default");
        assert_eq!(candidates[0], "models/players/sarge/icon_default.tga");
        assert_eq!(candidates[2], DEFAULT_ICON);
        assert_eq!(gametype_name(false, GT_CTF), "Capture The Flag");
        assert_eq!(gametype_name(true, GT_1FCTF), "One Flag CTF");
        assert_eq!(gametype_name(false, GT_1FCTF), "Unknown Gametype");
        assert_eq!(gametype_name(true, GT_OBELISK), "Overload");
        assert_eq!(clean_text("A^1B"), "AB");
        assert_eq!(clean_text("Hi\tThere"), "HiThere");
        assert_eq!(LEVELSHOT_FALLBACK, "menu/art/unknownmap");
    }
}
