// SPDX-License-Identifier: GPL-2.0-or-later
//! OGV playback drive loop.
//! Port of `src/media/ogv-playback.ts`: Theora frame stepping from
//! elapsed time, Vorbis audio queued 200 ms ahead, and the loop/hold
//! state machines over an `OggMovie`. Pixel decode (libtheoradec FFI)
//! and Vorbis decode stay behind the [`TheoraHost`] and
//! [`OgvAudioHost`] traits, so a playback without hosts keeps
//! timing-only status tracking while a host-primed playback decodes
//! real frames and submits audio. Save checkpoints are deferred
//! like the CIN and RoQ drivers.

use crate::ogg::OggMovie;

/// Playback status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OgvStatus {
    Playing,
    Looped,
    Held,
    Ended,
}

/// One presented frame (`CinematicFrame` in `ogv-playback.ts`).
#[derive(Clone, Debug)]
pub struct OgvFrame {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub index: i64,
    pub loop_index: i64,
    pub source_time: f64,
    pub time: f64,
}

/// One decoded PCM chunk from the audio host (`PcmSound`).
#[derive(Clone, Debug)]
pub struct OgvAudioChunk {
    pub samples: Vec<i16>,
    pub channels: u32,
    pub sample_rate: u32,
}

/// One submitted audio chunk (`CinematicAudio` in `types.ts`).
#[derive(Clone, Debug)]
pub struct OgvAudioEvent {
    pub samples: Vec<i16>,
    pub channels: u32,
    pub sample_rate: u32,
    pub source_sample: i64,
    pub source_time: f64,
    pub time: f64,
    pub loop_index: i64,
    pub reset_stream: bool,
}

/// Theora pixel host (`TheoraDecoder` in `platform/theora.ts`).
/// The first three video packets construct the host; frame packets
/// are decoded one at a time and the host is recreated on loop.
pub trait TheoraHost {
    /// Frame width in pixels.
    fn width(&self) -> u32;
    /// Frame height in pixels.
    fn height(&self) -> u32;
    /// Milliseconds per frame.
    fn frame_milliseconds(&self) -> f64;
    /// Decodes one frame packet to RGBA.
    fn decode(&mut self, packet: &[u8]) -> Result<Vec<u8>, String>;
    /// Releases native state.
    fn close(&mut self);
}

/// Vorbis PCM host (`VorbisPcmStream` in `audio/streams.ts`).
/// Reads forward, seeks back to frame zero on loop.
pub trait OgvAudioHost {
    /// Sample rate in Hz.
    fn sample_rate(&self) -> u32;
    /// Total sample frames.
    fn frame_count(&self) -> i64;
    /// Current sample position.
    fn position_frames(&self) -> i64;
    /// Reads up to `max_frames` frames, or `None` at end of stream.
    fn read(&mut self, max_frames: i64) -> Result<Option<OgvAudioChunk>, String>;
    /// Seeks to a sample frame.
    fn seek(&mut self, frame: i64) -> Result<(), String>;
    /// Releases native state.
    fn close(&mut self);
}

/// Recreates the Theora host on loop (fresh decode state).
pub type TheoraFactory = Box<dyn Fn() -> Result<Box<dyn TheoraHost>, String>>;

/// Playback tick.
#[derive(Clone, Debug)]
pub struct OgvTick {
    pub status: OgvStatus,
    pub frame_index: i64,
    pub frame: Option<OgvFrame>,
    pub changed: bool,
}

/// OGV playback drive loop.
pub struct OgvPlayback {
    movie: OggMovie,
    epoch: f64,
    pass: i64,
    next_index: i64,
    state: OgvStatus,
    closed: bool,
    frame_milliseconds: f64,
    width: u32,
    height: u32,
    theora: Option<Box<dyn TheoraHost>>,
    theora_factory: Option<TheoraFactory>,
    audio: Option<Box<dyn OgvAudioHost>>,
    picture: Option<OgvFrame>,
    audio_events: Vec<OgvAudioEvent>,
    reset_audio: bool,
    closed_audio_position: Option<i64>,
}

impl OgvPlayback {
    /// New playback over a movie. Frame timing defaults to 33 ms.
    pub fn new(movie: OggMovie, frame_milliseconds: f64, width: u32, height: u32, now: f64) -> Result<Self, String> {
        if !now.is_finite() || now < 0.0 {
            return Err("OGV clock must be finite and monotonic".to_string());
        }
        Ok(OgvPlayback { movie, epoch: now, pass: 0, next_index: 0, state: OgvStatus::Playing, closed: false, frame_milliseconds, width, height, theora: None, theora_factory: None, audio: None, picture: None, audio_events: Vec::new(), reset_audio: true, closed_audio_position: None })
    }

    /// Attaches a Theora pixel host and the factory that recreates it
    /// on loop. Dimensions and frame time come from the host.
    pub fn attach_theora(&mut self, host: Box<dyn TheoraHost>, factory: Option<TheoraFactory>) {
        self.width = host.width();
        self.height = host.height();
        self.frame_milliseconds = host.frame_milliseconds();
        self.theora = Some(host);
        self.theora_factory = factory;
    }

    /// Attaches the Vorbis audio host.
    pub fn attach_audio(&mut self, stream: Box<dyn OgvAudioHost>) {
        self.audio = Some(stream);
    }

    /// Decodes the first frame and queues the first 200 ms of audio,
    /// mirroring the TS constructor.
    pub fn prime(&mut self) -> Result<(), String> {
        if self.theora.is_some() {
            self.decode_frame()?;
        }
        self.queue_audio(0.0)
    }

    /// The presented picture, if a host decoded one.
    pub fn current_frame(&self) -> Option<OgvFrame> {
        self.picture.clone()
    }

    /// Drains the submitted audio queue for the host to consume.
    pub fn drain_audio_events(&mut self) -> Vec<OgvAudioEvent> {
        std::mem::take(&mut self.audio_events)
    }

    /// The submitted audio queue (peek).
    pub fn audio_events(&self) -> &[OgvAudioEvent] {
        &self.audio_events
    }

    /// The audio sample position preserved at close.
    pub fn closed_audio_position(&self) -> Option<i64> {
        self.closed_audio_position
    }

    /// Dimensions.
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Next frame index.
    pub fn next_index(&self) -> i64 {
        self.next_index
    }

    /// Closes playback, preserving the audio position and releasing
    /// any attached hosts.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed_audio_position = self.audio.as_ref().map(|audio| audio.position_frames());
        self.closed = true;
        self.state = OgvStatus::Ended;
        if let Some(mut audio) = self.audio.take() {
            audio.close();
        }
        if let Some(mut theora) = self.theora.take() {
            theora.close();
        }
    }

    /// Runs playback up to a clock reading. With hosts attached this
    /// decodes frames and submits 200 ms of audio lookahead; without
    /// them it tracks timing status from the frame count only.
    pub fn run(&mut self, now: f64, should_loop: bool, hold: bool) -> Result<OgvTick, String> {
        if self.closed || self.state != OgvStatus::Playing {
            return Ok(OgvTick { status: self.state, frame_index: self.next_index, frame: self.picture.clone(), changed: false });
        }
        if !now.is_finite() || now < self.epoch {
            return Err("OGV clock must be finite and monotonic".to_string());
        }
        let count = (self.movie.video.len() - 3) as i64;
        let duration = count as f64 * self.frame_milliseconds;
        let mut elapsed = now - self.epoch;
        let mut looped = false;
        if elapsed >= duration {
            if hold {
                while self.next_index < count {
                    if self.theora.is_some() {
                        self.decode_frame()?;
                    } else {
                        self.next_index = count;
                    }
                }
                self.state = OgvStatus::Held;
                return Ok(OgvTick { status: self.state, frame_index: self.next_index, frame: self.picture.clone(), changed: true });
            }
            if !should_loop {
                self.state = OgvStatus::Ended;
                return Ok(OgvTick { status: self.state, frame_index: self.next_index, frame: self.picture.clone(), changed: false });
            }
            let passes = (elapsed / duration).floor();
            self.pass += passes as i64;
            self.epoch += passes * duration;
            elapsed = now - self.epoch;
            if self.theora.is_some() {
                let factory = self.theora_factory.as_ref().ok_or_else(|| "Theora host factory is required to loop".to_string())?;
                let next = factory()?;
                let mut old = self.theora.take().expect("theora presence checked above");
                old.close();
                self.width = next.width();
                self.height = next.height();
                self.frame_milliseconds = next.frame_milliseconds();
                self.theora = Some(next);
            }
            if let Some(audio) = self.audio.as_mut() {
                audio.seek(0)?;
            }
            self.next_index = 0;
            self.reset_audio = true;
            looped = true;
        }
        let target = (elapsed / self.frame_milliseconds).floor().clamp(0.0, (count - 1) as f64) as i64;
        let mut changed = false;
        while self.next_index <= target {
            if self.theora.is_some() {
                self.decode_frame()?;
            } else {
                self.next_index += 1;
            }
            changed = true;
        }
        self.queue_audio(elapsed)?;
        Ok(OgvTick { status: if looped { OgvStatus::Looped } else { OgvStatus::Playing }, frame_index: self.next_index, frame: self.picture.clone(), changed })
    }

    /// Decodes the packet at the next index into the picture.
    fn decode_frame(&mut self) -> Result<(), String> {
        let packet = self.movie.video.get((self.next_index + 3) as usize).ok_or_else(|| "Missing Theora frame packet".to_string())?;
        let rgba = self.theora.as_mut().ok_or_else(|| "Theora host is not attached".to_string())?.decode(&packet.data)?;
        let source_time = self.next_index as f64 * self.frame_milliseconds;
        self.picture = Some(OgvFrame { rgba, width: self.width, height: self.height, index: self.next_index, loop_index: self.pass, source_time, time: self.epoch + source_time });
        self.next_index += 1;
        Ok(())
    }

    /// Submits audio up to `elapsed + 200` ms (the TS lookahead).
    fn queue_audio(&mut self, elapsed: f64) -> Result<(), String> {
        let wanted = match self.audio.as_ref() {
            None => return Ok(()),
            Some(audio) => audio.frame_count().min(((elapsed + 200.0) * audio.sample_rate() as f64 / 1000.0).ceil() as i64),
        };
        loop {
            let position = match self.audio.as_ref() {
                None => break,
                Some(audio) => audio.position_frames(),
            };
            if position >= wanted {
                break;
            }
            let chunk = match self.audio.as_mut().expect("presence checked above").read(4096.min(wanted - position))? {
                None => break,
                Some(chunk) => chunk,
            };
            let source_time = (position as f64 * 1000.0) / chunk.sample_rate as f64;
            let reset = self.reset_audio;
            self.audio_events.push(OgvAudioEvent { samples: chunk.samples, channels: chunk.channels, sample_rate: chunk.sample_rate, source_sample: position, source_time, time: self.epoch + source_time, loop_index: self.pass, reset_stream: reset });
            self.reset_audio = false;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ogg::OggPacket;

    fn movie(count: usize) -> OggMovie {
        OggMovie {
            video: (0..count)
                .map(|index| OggPacket { data: vec![0u8; 4], first: index == 0, last: false, granule: -1, index })
                .collect(),
            audio: None,
        }
    }

    #[test]
    fn advances_frames() {
        let mut playback = OgvPlayback::new(movie(6), 40.0, 320, 240, 1000.0).unwrap();
        let tick = playback.run(1080.0, false, false).unwrap();
        assert!(tick.changed);
        assert_eq!(playback.next_index(), 3);
        assert_eq!(playback.dimensions(), (320, 240));
    }

    #[test]
    fn holds_at_end() {
        let mut playback = OgvPlayback::new(movie(4), 40.0, 10, 10, 0.0).unwrap();
        let tick = playback.run(1000.0, false, true).unwrap();
        assert_eq!(tick.status, OgvStatus::Held);
        assert_eq!(playback.next_index(), 1);
    }
}
