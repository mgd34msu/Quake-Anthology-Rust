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
        Some(seat) => AudioAudience::Seat { seat: seat.to_string() },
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Store;
    impl CinematicMixer for Store {
        fn queue_stream(&self, _routing: &CinematicAudioRouting, _width: usize) {}
        fn stop_stream(&self, _id: &str) {}
        fn pause_stream(&self, _id: &str, _paused: bool) {}
    }

    #[test]
    fn cinematic_routing() {
        let (routing, width) = audio_routing("movie", Some("seat-1"), 2.0, 48000);
        assert_eq!(routing.gain, 2.0);
        assert_eq!(routing.audience, AudioAudience::Seat { seat: "seat-1".to_string() });
        assert_eq!(width, 48000);
        let mixer = Store;
        mixer.stop_stream("movie");
        mixer.pause_stream("movie", true);
        let (world, _) = audio_routing("movie", None, 1.0, 0);
        assert_eq!(world.audience, AudioAudience::World);
    }
}
