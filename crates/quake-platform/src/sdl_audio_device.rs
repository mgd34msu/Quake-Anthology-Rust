// SPDX-License-Identifier: GPL-2.0-or-later
//! SDL audio device selection.
//! Device-selection legs of `src/platform/audio.ts` and the
//! output-device application of `src/app/bootstrap/audio-settings.ts`
//! (`deviceName` / `outputFormat` persisted in `audio.json`).
//!
//! The buffered [`SdlAudioDevice`] itself lives in `sdl.rs` (no SDL FFI
//! backend exists in this crate, so the queued audio lives in memory).
//! This module adds what it lacks: building open options from a
//! persisted output format, validating a selected device name against
//! the enumerated outputs, and falling back to the system default the
//! way `ApplicationAudio` does.

pub use crate::sdl::{
    SdlAudioDevice, SdlAudioError, SdlAudioOptions, SdlAudioState, SdlAudioUnavailableError,
};

/// `AudioOutputFormat` in `src/audio/output.ts` (platform mirror).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SdlAudioOutputFormat {
    pub sample_rate: i64,
    pub channels: u8,
    pub sample_bits: u8,
}

pub const DEFAULT_AUDIO_OUTPUT_FORMAT: SdlAudioOutputFormat = SdlAudioOutputFormat {
    sample_rate: 44100,
    channels: 2,
    sample_bits: 16,
};

/// Default hardware buffer size, in frames.
pub const DEFAULT_BUFFER_FRAMES: i64 = 1024;

/// `audioOutputFormat` in `src/audio/output.ts`.
pub fn audio_output_format(
    sample_rate: i64,
    channels: i64,
    sample_bits: i64,
) -> Result<SdlAudioOutputFormat, String> {
    if !(8000..=192000).contains(&sample_rate)
        || !(1..=2).contains(&channels)
        || ![8, 16].contains(&sample_bits)
    {
        return Err(
            "Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits".to_string(),
        );
    }
    Ok(SdlAudioOutputFormat {
        sample_rate,
        channels: channels as u8,
        sample_bits: sample_bits as u8,
    })
}

/// Build open options from a persisted format plus a selected device.
pub fn sdl_audio_options(
    format: &SdlAudioOutputFormat,
    device_name: Option<&str>,
    buffer_frames: i64,
) -> SdlAudioOptions {
    SdlAudioOptions {
        sample_rate: format.sample_rate,
        channels: format.channels,
        sample_bits: format.sample_bits,
        device_name: device_name.map(str::to_string),
        buffer_frames,
    }
}

/// A device name the buffered device accepts: nonempty, no NUL
/// (`SdlAudioDevice::validate`).
pub fn device_name_valid(name: &str) -> bool {
    !name.is_empty() && !name.contains('\0')
}

/// Enumerated output names. The SDL backend is the OS-backend
/// remainder, so this is empty until that backend lands.
pub fn enumerated_output_devices() -> Vec<String> {
    SdlAudioDevice::output_device_names()
}

/// Select the device to open: the requested name when enumerated,
/// the system default (`None`) when the request is unavailable
/// (`ApplicationAudio` falls back with a printed warning). An empty
/// enumeration (no backend) passes the request through, as the
/// buffered device accepts any valid name.
pub fn select_output_device(requested: Option<&str>, available: &[String]) -> Option<String> {
    let Some(name) = requested else {
        return None;
    };
    if !device_name_valid(name) {
        return None;
    }
    if available.is_empty() || available.iter().any(|device| device == name) {
        Some(name.to_string())
    } else {
        None
    }
}

/// Outcome of opening the selected device with fallback.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenAudioOutcome {
    pub device: SdlAudioDevice,
    pub used_default: bool,
    pub warning: Option<String>,
}

impl OpenAudioOutcome {
    pub fn fallback_warning(name: &str, error: &SdlAudioError) -> String {
        format!("Audio output {name} unavailable: {error}. Using system default.\n")
    }
}

/// Open `format` on `device`, falling back to the system default when
/// a named device fails. A failing default is fatal, as in
/// `ApplicationAudio`.
pub fn open_audio_device(
    format: &SdlAudioOutputFormat,
    device_name: Option<&str>,
    buffer_frames: i64,
) -> Result<OpenAudioOutcome, SdlAudioError> {
    let options = sdl_audio_options(format, device_name, buffer_frames);
    match SdlAudioDevice::open(options) {
        Ok(device) => Ok(OpenAudioOutcome {
            device,
            used_default: device_name.is_none(),
            warning: None,
        }),
        Err(error) => {
            let Some(name) = device_name else {
                return Err(error);
            };
            let warning = OpenAudioOutcome::fallback_warning(name, &error);
            let fallback = sdl_audio_options(format, None, buffer_frames);
            SdlAudioDevice::open(fallback).map(|device| OpenAudioOutcome {
                device,
                used_default: true,
                warning: Some(warning),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_format_bounds() {
        assert_eq!(
            audio_output_format(44100, 2, 16).unwrap(),
            DEFAULT_AUDIO_OUTPUT_FORMAT
        );
        assert!(audio_output_format(8000, 1, 8).is_ok());
        assert!(audio_output_format(8001, 2, 16).is_ok());
        assert!(audio_output_format(7999, 2, 16).is_err());
        assert!(audio_output_format(192001, 2, 16).is_err());
        assert!(audio_output_format(44100, 3, 16).is_err());
        assert!(audio_output_format(44100, 2, 24).is_err());
    }

    #[test]
    fn device_name_rules() {
        assert!(device_name_valid("speaker"));
        assert!(!device_name_valid(""));
        assert!(!device_name_valid("a\0b"));
    }

    #[test]
    fn selection_falls_back_when_unenumerated() {
        let available = vec!["speaker".to_string(), "headset".to_string()];
        assert_eq!(select_output_device(None, &available), None);
        assert_eq!(
            select_output_device(Some("speaker"), &available),
            Some("speaker".to_string())
        );
        assert_eq!(select_output_device(Some("gone"), &available), None);
        assert_eq!(
            select_output_device(Some("gone"), &[]),
            Some("gone".to_string())
        );
        assert_eq!(select_output_device(Some(""), &available), None);
    }

    #[test]
    fn opens_default_and_named() {
        let named = open_audio_device(
            &DEFAULT_AUDIO_OUTPUT_FORMAT,
            Some("speaker"),
            DEFAULT_BUFFER_FRAMES,
        )
        .unwrap();
        assert!(!named.used_default);
        assert!(named.warning.is_none());
        assert_eq!(named.device.sample_rate, 44100);
        let default =
            open_audio_device(&DEFAULT_AUDIO_OUTPUT_FORMAT, None, DEFAULT_BUFFER_FRAMES).unwrap();
        assert!(default.used_default);
        assert!(default.warning.is_none());
    }

    #[test]
    fn invalid_format_fails_before_open() {
        let bad = SdlAudioOutputFormat {
            sample_rate: 100,
            channels: 2,
            sample_bits: 16,
        };
        let options = sdl_audio_options(&bad, None, DEFAULT_BUFFER_FRAMES);
        assert!(SdlAudioDevice::open(options).is_err());
    }
}
