// SPDX-License-Identifier: GPL-2.0-or-later
//! CIN playback.
//! Pure core of `src/media/cin-playback.ts`: SCR_ReadNextFrame prefetch
//! with focus rebasing, frame-drop diagnostics, and loop/hold states.

use crate::cin::{CinDecoder, CinFrame, CinSamples, cin_rgba};

/// Playback status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CinPlaybackState {
    Playing,
    Held,
    Ended,
    Looped,
}

/// Playback tick.
#[derive(Clone, Debug)]
pub struct CinPlaybackTick {
    pub status: CinPlaybackState,
    pub frame: Option<PlaybackFrame>,
    pub changed: bool,
}

/// Presented frame.
#[derive(Clone, Debug)]
pub struct PlaybackFrame {
    pub rgba: Vec<u8>,
    pub width: i32,
    pub height: i32,
    pub index: i64,
    pub source_time: f64,
    pub time: f64,
    pub loop_index: i64,
}

/// Playback audio event.
#[derive(Clone, Debug)]
pub struct CinPlaybackAudio {
    pub samples: CinSamples,
    pub channels: u32,
    pub sample_rate: i32,
    pub source_sample: i64,
    pub source_time: f64,
    pub time: f64,
    pub loop_index: i64,
    pub reset_stream: bool,
}

fn milliseconds(now: f64) -> Result<i64, String> {
    if !now.is_finite() || now < 0.0 || now.trunc() > 0x7fff_ffffu32 as f64 {
        return Err("CIN clock requires nonnegative signed milliseconds".to_string());
    }
    Ok(now.trunc() as i64)
}

/// CIN playback controller.
pub struct CinPlayback {
    decoder: CinDecoder,
    epoch: i64,
    picture: Option<StoredFrame>,
    pending: Option<StoredFrame>,
    state: CinPlaybackState,
    pass: i64,
    silent: bool,
    hold: bool,
    should_loop: bool,
    /// Collected audio events.
    pub audio_events: Vec<CinPlaybackAudio>,
    /// Collected developer prints.
    pub prints: Vec<String>,
}

#[derive(Clone)]
struct StoredFrame {
    pixels: Vec<u8>,
    index: i64,
    time: f64,
    audio_samples: Vec<i16>,
    audio_channels: u32,
    audio_rate: i32,
    audio_sample: i64,
    has_audio: bool,
}

impl CinPlayback {
    /// New playback over bytes.
    pub fn from_bytes(data: Vec<u8>, should_loop: bool, hold: bool, silent: bool, now: f64) -> Result<Self, String> {
        let mut playback = CinPlayback {
            decoder: CinDecoder::from_bytes(data)?,
            epoch: milliseconds(now)?,
            picture: None,
            pending: None,
            state: CinPlaybackState::Playing,
            pass: 0,
            silent,
            hold,
            should_loop,
            audio_events: Vec::new(),
            prints: Vec::new(),
        };
        playback.picture = playback.read()?;
        if playback.picture.is_none() {
            playback.state = CinPlaybackState::Ended;
        }
        Ok(playback)
    }

    /// Dimensions.
    pub fn dimensions(&self) -> (i32, i32) {
        (self.decoder.width, self.decoder.height)
    }

    /// Presented frame, or None.
    pub fn presentation(&self) -> Option<PlaybackFrame> {
        let picture = self.picture.as_ref()?;
        let rgba = cin_rgba(&picture.pixels, &self.decoder.palette()).ok()?;
        Some(PlaybackFrame {
            rgba,
            width: self.decoder.width,
            height: self.decoder.height,
            index: picture.index,
            source_time: picture.time,
            time: self.epoch as f64 + picture.time,
            loop_index: self.pass,
        })
    }

    /// Rewinds and restarts.
    pub fn restart(&mut self, now: f64) -> Result<(), String> {
        self.decoder.rewind();
        self.epoch = milliseconds(now)?;
        self.pending = None;
        self.state = CinPlaybackState::Playing;
        self.picture = self.read()?;
        if self.picture.is_none() {
            self.state = CinPlaybackState::Ended;
        }
        Ok(())
    }

    /// Runs playback up to a clock reading.
    pub fn run(&mut self, now: f64, focus_game: bool) -> Result<CinPlaybackTick, String> {
        if matches!(self.state, CinPlaybackState::Ended | CinPlaybackState::Held) {
            return Ok(CinPlaybackTick { status: self.state, frame: self.presentation(), changed: false });
        }
        let time = milliseconds(now)?;
        let decoded = self.decoder.next_frame_index();
        if !focus_game {
            self.epoch = time - (decoded * 1000) / 14;
            return Ok(CinPlaybackTick { status: self.state, frame: self.presentation(), changed: false });
        }
        let frame = (((time - self.epoch) * 14) / 1000) as f64;
        if (frame as i64) <= decoded {
            return Ok(CinPlaybackTick { status: self.state, frame: self.presentation(), changed: false });
        }
        if (frame as i64) > decoded + 1 {
            self.prints.push(format!("Dropped frame: {} > {}\n", frame as i64, decoded + 1));
            self.epoch = time - (decoded * 1000) / 14;
        }
        let previous = self.picture.take();
        self.picture = self.pending.take();
        self.pending = self.read()?;
        if self.pending.is_none() {
            if self.hold {
                if self.picture.is_none() {
                    self.picture = previous;
                }
                self.state = CinPlaybackState::Held;
            } else if self.should_loop {
                self.pass += 1;
                self.restart(now)?;
                self.state = CinPlaybackState::Looped;
            } else {
                self.picture = None;
                self.state = CinPlaybackState::Ended;
            }
        } else {
            self.state = CinPlaybackState::Playing;
        }
        Ok(CinPlaybackTick { status: self.state, frame: self.presentation(), changed: true })
    }

    /// Closes playback.
    pub fn close(&mut self) {
        self.state = CinPlaybackState::Ended;
        self.decoder.close();
    }

    fn read(&mut self) -> Result<Option<StoredFrame>, String> {
        let frame = self.decoder.next()?;
        match frame {
            CinFrame::End => Ok(None),
            CinFrame::Frame { pixels, index, time, audio, .. } => {
                if let Some(audio) = audio {
                    if !self.silent {
                        let words = match &audio.samples {
                            CinSamples::Words(words) => words.clone(),
                            CinSamples::Bytes(bytes) => bytes.iter().map(|byte| *byte as i16).collect(),
                        };
                        let source_time = (audio.source_sample * 1000) as f64 / audio.sample_rate as f64;
                        self.audio_events.push(CinPlaybackAudio {
                            samples: CinSamples::Words(words),
                            channels: audio.channels,
                            sample_rate: audio.sample_rate,
                            source_sample: audio.source_sample,
                            source_time,
                            time: self.epoch as f64 + source_time,
                            loop_index: self.pass,
                            reset_stream: audio.source_sample == 0,
                        });
                    }
                    let words = match &audio.samples {
                        CinSamples::Words(words) => words.clone(),
                        CinSamples::Bytes(bytes) => bytes.iter().map(|byte| *byte as i16).collect(),
                    };
                    Ok(Some(StoredFrame { pixels, index, time, audio_samples: words, audio_channels: audio.channels, audio_rate: audio.sample_rate, audio_sample: audio.source_sample, has_audio: true }))
                } else {
                    Ok(Some(StoredFrame { pixels, index, time, audio_samples: Vec::new(), audio_channels: 0, audio_rate: 0, audio_sample: 0, has_audio: false }))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header_only() -> Vec<u8> {
        let mut data = vec![0u8; 20 + 65536 + 4];
        data[0..4].copy_from_slice(&1i32.to_le_bytes());
        data[4..8].copy_from_slice(&1i32.to_le_bytes());
        data[20 + 65536..20 + 65536 + 4].copy_from_slice(&2i32.to_le_bytes());
        data
    }

    #[test]
    fn empty_ends() {
        let mut playback = CinPlayback::from_bytes(header_only(), false, false, false, 0.0).unwrap();
        assert_eq!(playback.state, CinPlaybackState::Ended);
        assert!(playback.run(0.0, true).unwrap().frame.is_none());
    }

    #[test]
    fn clock_validation() {
        assert!(milliseconds(-1.0).is_err());
        assert!(milliseconds(f64::NAN).is_err());
    }
}
