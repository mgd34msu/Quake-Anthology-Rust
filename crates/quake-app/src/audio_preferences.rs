// SPDX-License-Identifier: GPL-2.0-or-later
//! Audio preferences.
//! Port of `src/app/bootstrap/audio-settings.ts`
//! (`preferences`): bounded volumes and a clean device name.

/// `AudioPreferences` (validated form).
#[derive(Clone, Debug, PartialEq)]
pub struct AudioPreferences {
    pub device_name: Option<String>,
    pub effects_volume: f64,
    pub music_volume: f64,
    pub music_shuffle: Option<bool>,
    pub menu_track: Option<String>,
}

/// `preferences`: validate an audio document.
pub fn preferences(
    version: i32,
    device_name: Option<String>,
    effects_volume: f64,
    music_volume: f64,
    music_shuffle: Option<bool>,
    menu_track: Option<String>,
) -> Result<AudioPreferences, String> {
    if version != 1 {
        return Err("Invalid audio preferences".to_string());
    }
    if let Some(name) = device_name.as_deref() {
        if name.is_empty() || name.contains('\0') {
            return Err("Invalid audio preferences".to_string());
        }
    }
    for volume in [effects_volume, music_volume] {
        if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
            return Err("Invalid audio preferences".to_string());
        }
    }
    Ok(AudioPreferences {
        device_name,
        effects_volume,
        music_volume,
        music_shuffle,
        menu_track,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_preferences() {
        let prefs = preferences(1, Some("speaker".to_string()), 0.5, 0.75, Some(true), None).unwrap();
        assert_eq!(prefs.effects_volume, 0.5);
        assert!(preferences(2, None, 0.5, 0.5, None, None).is_err());
        assert!(preferences(1, Some("".to_string()), 0.5, 0.5, None, None).is_err());
        assert!(preferences(1, None, -0.1, 0.5, None, None).is_err());
        assert!(preferences(1, None, 1.5, 0.5, None, None).is_err());
        assert!(preferences(1, None, f64::NAN, 0.5, None, None).is_err());
        assert!(preferences(1, None, 0.0, 1.0, None, None).is_ok());
    }
}
