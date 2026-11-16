// NEEDS-LIB-REGISTRATION: pub mod sound_captions; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Seat sound caption timing.
//!
//! Ports the pure timing kernels of
//! `src/app/bootstrap/sound-captions.ts`: the caption source-time
//! projection and the active-voice window. The per-voice
//! tracking class (`SeatSoundCaptions`) stays behind the audio
//! host; the caption cache key and retirement kernel are in
//! `scores.rs`.

/// Caption source time in milliseconds:
/// `sourceOffsetSeconds * 1000 + (now - voiceStart) * 1000 / sampleRate`.
pub fn caption_source_time_ms(
    source_offset_seconds: f64,
    output_sample: i64,
    voice_output_sample: i64,
    sample_rate: f64,
) -> f64 {
    source_offset_seconds * 1000.0
        + ((output_sample - voice_output_sample) as f64 * 1000.0) / sample_rate
}

/// Voice caption window: started and not yet stopped.
pub fn caption_voice_active(
    output_sample: i64,
    voice_output_sample: i64,
    stop_sample: Option<i64>,
) -> bool {
    output_sample >= voice_output_sample
        && stop_sample.map_or(true, |stop| output_sample < stop)
}

/// Caption status from the mixer clock.
pub fn caption_status(paused: bool) -> &'static str {
    if paused {
        "paused"
    } else {
        "playing"
    }
}
