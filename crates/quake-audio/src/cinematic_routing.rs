// SPDX-License-Identifier: GPL-2.0-or-later
//! Cinematic audio routing.
//! Port of `src/media/audio.ts` (`cinematicAudio`): one PCM lane
//! in the shared mixer, regardless of renderer or video format.

/// Audio audience.
#[derive(Clone, Debug, PartialEq)]
pub enum AudioAudience {
    Seat { seat: String },
    World,
}

/// Queued PCM routing.
#[derive(Clone, Debug, PartialEq)]
pub struct CinematicAudioRouting {
    pub stream_id: String,
    pub gain: f64,
    pub audience: AudioAudience,
}

/// Cinematic mixer surface.
pub trait CinematicMixer {
    fn queue_stream(&self, routing: &CinematicAudioRouting, pcm_width: usize);
    fn stop_stream(&self, id: &str);
    fn pause_stream(&self, id: &str, paused: bool);
}

/// Routing for one PCM chunk.
pub fn audio_routing(
    id: &str,
    seat: Option<&str>,
    gain: f64,
    pcm_width: usize,
) -> (CinematicAudioRouting, usize) {
    let audience = match seat {
        Some(seat) => AudioAudience::Seat {
            seat: seat.to_string(),
        },
        None => AudioAudience::World,
    };
    (
        CinematicAudioRouting {
            stream_id: id.to_string(),
            gain,
            audience,
        },
        pcm_width,
    )
}
