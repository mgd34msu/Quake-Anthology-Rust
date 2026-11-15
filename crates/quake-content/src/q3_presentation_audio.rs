// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 presentation audio kernels. Pure core of
//! `src/content/q3/presentation/audio.ts`: sound handles, failed-sound
//! caching caps, and volume/attenuation terms.

pub const FAILED_SOUND_CAP: i32 = 256;
pub const VOLUME_MAX: f64 = 127.0;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Whether a registration path is accepted (non-empty, not dynamic).
pub fn registrable_path(path: &str) -> bool {
    !path.is_empty() && !path.starts_with('*')
}

/// Sound handle for a registered sound: index + 1, 0 for missing.
pub fn sound_handle(index: Option<usize>) -> i32 {
    match index {
        Some(i) => (i + 1) as i32,
        None => 0,
    }
}

/// Whether a missing sound should still be cached (first 256 failures).
pub fn cache_missing(failed_so_far: i32) -> bool {
    failed_so_far < FAILED_SOUND_CAP
}

/// Raw volume to playback volume (/127).
pub fn playback_volume(volume: f64) -> f64 {
    volume / VOLUME_MAX
}

/// Attenuation: local sounds are unattenuated.
pub fn attenuation(is_local: bool) -> i32 {
    if is_local {
        0
    } else {
        1
    }
}

/// Loop lifetime: persistent for real loops, else per-frame.
pub fn loop_persistent(real_loop: bool) -> bool {
    real_loop
}

#[cfg(test)]
mod q3_presentation_audio_tests {
    use super::*;

    #[test]
    fn sounds() {
        assert_eq!(FAILED_SOUND_CAP, 256);
        assert!(!registrable_path(""));
        assert!(!registrable_path("*dynamic"));
        assert!(registrable_path("sound/weapons/change.wav"));
        assert_eq!(sound_handle(None), 0);
        assert_eq!(sound_handle(Some(0)), 1);
        assert_eq!(sound_handle(Some(4)), 5);
        assert!(cache_missing(0));
        assert!(cache_missing(255));
        assert!(!cache_missing(256));
        assert_eq!(playback_volume(127.0), 1.0);
        assert_eq!(playback_volume(0.0), 0.0);
        assert_eq!(attenuation(true), 0);
        assert_eq!(attenuation(false), 1);
        assert!(loop_persistent(true));
        assert!(!loop_persistent(false));
    }
}
