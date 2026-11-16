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

// --- Live layer: ClientLoadingScreen ---
// Port of `ClientLoadingScreen` in `src/content/q3/presentation/info.ts`
// (`CG_LoadingString` / `CG_LoadingItem` / `CG_LoadingClient` /
// `CG_DrawInformation`): icon accumulation with source caps, configstring
// info lookups, and the information line order.

/// `ClientLoadingImports` seam.
pub trait LoadingHost {
    fn config_string(&self, index: i32) -> String;
    fn update_screen(&mut self);
    fn register_shader_no_mip(&mut self, path: &str) -> Option<String>;
    fn register_sound(&mut self, path: &str, compressed: bool) -> bool;
    fn game_type(&self) -> i32;
}

/// `sourceText` — NUL-terminated source-byte string, bounded.
pub fn source_text(value: &str, size: usize) -> Result<String, String> {
    let text = value.split('\0').next().unwrap_or("");
    for ch in text.chars() {
        if ch as u32 > 255 {
            return Err("Loading text requires source byte characters".to_string());
        }
    }
    Ok(text.chars().take(size.saturating_sub(1)).collect())
}

/// `infoValueForKey` — token scan over `key\value\` pairs.
pub fn info_value(info: &str, wanted: &str) -> String {
    let mut segments = info.strip_prefix('\\').unwrap_or(info).split('\\');
    loop {
        match segments.next() {
            Some(key) if key.eq_ignore_ascii_case(wanted) => {
                return segments.next().unwrap_or("").to_string();
            }
            Some(_) => continue,
            None => return String::new(),
        }
    }
}

/// `ClientLoadingScreen` live state.
#[derive(Debug, Default)]
pub struct ClientLoadingScreen {
    pub missionpack: bool,
    pub info_text: String,
    pub player_icons: Vec<String>,
    pub item_icons: Vec<Option<String>>,
}

impl ClientLoadingScreen {
    pub fn new(missionpack: bool) -> Self {
        Self {
            missionpack,
            ..Default::default()
        }
    }

    /// `loadingString`.
    pub fn loading_string<H: LoadingHost>(&mut self, host: &mut H, text: &str) -> Result<(), String> {
        self.info_text = source_text(text, 1024)?;
        host.update_screen();
        Ok(())
    }

    /// `loadingItem` — capped at 26 icons.
    pub fn loading_item<H: LoadingHost>(
        &mut self,
        host: &mut H,
        icon: Option<&str>,
        pickup_name: Option<&str>,
    ) -> Result<(), String> {
        let pickup = pickup_name.ok_or("CG_LoadingItem requires a named item".to_string())?;
        if let Some(icon_path) = icon {
            if self.item_icons.len() < MAX_ITEM_ICONS {
                let shader = host.register_shader_no_mip(icon_path);
                self.item_icons.push(shader);
            }
        }
        self.loading_string(host, pickup)?;
        Ok(())
    }

    /// `loadingClient` — icon candidate fallback + announce sound for
    /// single-player games.
    pub fn loading_client<H: LoadingHost>(
        &mut self,
        host: &mut H,
        client_num: i32,
        model_value: &str,
        personality: &str,
    ) -> Result<(), String> {
        if !(0..MAX_LOADING_CLIENTS).contains(&client_num) {
            return Err("CG_LoadingClient: bad client number".to_string());
        }
        let info = host.config_string(544 + client_num);
        let _ = info;
        if self.player_icons.len() < MAX_PLAYER_ICONS {
            let (model, skin) = split_model(model_value);
            let mut icon = host.register_shader_no_mip(&format!(
                "models/players/{}/icon_{}.tga",
                model, skin
            ));
            if icon.is_none() {
                icon = host.register_shader_no_mip(&format!(
                    "models/players/characters/{}/icon_{}.tga",
                    model, skin
                ));
            }
            if icon.is_none() {
                icon = host.register_shader_no_mip(DEFAULT_ICON);
            }
            if let Some(shader) = icon {
                self.player_icons.push(shader);
            }
        }
        let clean = clean_text(personality);
        if host.game_type() == GT_SINGLE_PLAYER {
            let path = format!("sound/player/announce/{}.wav", clean);
            host.register_sound(&path, true);
        }
        self.loading_string(host, &clean)?;
        Ok(())
    }

    /// Player icon draw positions.
    pub fn player_positions(&self) -> Vec<(i32, i32)> {
        (0..self.player_icons.len() as i32)
            .map(player_icon_pos)
            .collect()
    }

    /// Item icon draw positions.
    pub fn item_positions(&self) -> Vec<(i32, i32)> {
        (0..self.item_icons.len() as i32)
            .map(item_icon_pos)
            .collect()
    }

    /// `drawInformation` text line order.
    pub fn info_lines(
        &self,
        info: &str,
        system: &str,
        motd: &str,
        message: &str,
        sv_running: &str,
        game_type: i32,
    ) -> Vec<(i32, String)> {
        let mut lines: Vec<(i32, String)> = Vec::new();
        let mut y = INFO_START_Y;
        let running = game_atoi_pub(&source_text(sv_running, 1024).unwrap_or_default());
        if running == 0 {
            let hostname = info_value(info, "sv_hostname");
            lines.push((y, clean_text(&source_text(&hostname, 1024).unwrap_or_default())));
            y += INFO_LINE_STEP;
            if info_value(system, "sv_pure").starts_with('1') {
                lines.push((y, "Pure Server".to_string()));
                y += INFO_LINE_STEP;
            }
            if !motd.is_empty() {
                lines.push((y, motd.to_string()));
                y += INFO_LINE_STEP;
            }
            y += INFO_MOTD_GAP;
        }
        if !message.is_empty() {
            lines.push((y, message.to_string()));
            y += INFO_LINE_STEP;
        }
        if info_value(system, "sv_cheats").starts_with('1') {
            lines.push((y, "CHEATS ARE ENABLED".to_string()));
            y += INFO_LINE_STEP;
        }
        lines.push((y, gametype_name(self.missionpack, game_type).to_string()));
        let timelimit = game_atoi_pub(&info_value(info, "timelimit"));
        if timelimit != 0 {
            y += INFO_LINE_STEP;
            lines.push((y, format!("timelimit {}", timelimit)));
        }
        if game_type < GT_CTF {
            let fraglimit = game_atoi_pub(&info_value(info, "fraglimit"));
            if fraglimit != 0 {
                y += INFO_LINE_STEP;
                lines.push((y, format!("fraglimit {}", fraglimit)));
            }
        }
        if game_type >= GT_CTF {
            let capturelimit = game_atoi_pub(&info_value(info, "capturelimit"));
            if capturelimit != 0 {
                y += INFO_LINE_STEP;
                lines.push((y, format!("capturelimit {}", capturelimit)));
            }
        }
        lines
    }
}

fn game_atoi_pub(text: &str) -> i32 {
    let mut value: i32 = 0;
    let mut seen = false;
    for ch in text.trim_start().chars() {
        if ch.is_ascii_digit() {
            seen = true;
            value = value.saturating_mul(10).saturating_add(ch.to_digit(10).unwrap_or(0) as i32);
        } else if seen {
            break;
        }
    }
    value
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
