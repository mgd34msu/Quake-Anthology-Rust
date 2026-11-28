// SPDX-License-Identifier: GPL-2.0-or-later
//! Music playlist settings.
//! Port of `src/app/bootstrap/audio/playlist-settings.ts`
//! (`validMenuTrack`, `readMusicSettings`).

use quake_content::paths::normalize_resource_path;

/// Music preferences.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MusicPreferences {
    pub music_shuffle: bool,
    pub menu_track: String,
}

/// `validMenuTrack`: auto/0, a number 1..255, or a mounted OGG/WAV path.
pub fn valid_menu_track(value: &str) -> bool {
    if value == "auto" || value == "0" {
        return true;
    }
    if value.chars().all(|c| c.is_ascii_digit()) && !value.is_empty() {
        return match value.parse::<i64>() {
            Ok(n) => (1..=255).contains(&n),
            Err(_) => false,
        };
    }
    if value.len() > 255
        || value.trim() != value
        || value
            .chars()
            .any(|c| c == '"' || c == '\\' || (c as u32) < 0x20 || (c as u32) == 0x7f)
    {
        return false;
    }
    if normalize_resource_path(value).is_err() {
        return false;
    }
    let name = value.rsplit('/').next().unwrap_or("");
    !name.contains('.')
        || name.to_lowercase().ends_with(".ogg")
        || name.to_lowercase().ends_with(".wav")
}

/// `readMusicSettings`, with cvar values passed in.
pub fn read_music_settings(shuffle: Option<i64>, menu_track: Option<&str>) -> MusicPreferences {
    MusicPreferences {
        music_shuffle: shuffle.unwrap_or(0) != 0,
        menu_track: menu_track.unwrap_or("auto").to_string(),
    }
}

/// `music_shuffle` validation ("0" or "1").
pub fn valid_shuffle(value: &str) -> bool {
    value == "0" || value == "1"
}
