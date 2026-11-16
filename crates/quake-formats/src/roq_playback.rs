// SPDX-License-Identifier: GPL-2.0-or-later
//! RoQ playback.
//! Pure core of `src/media/roq-playback.ts`: CIN_RunCinematic timing at a
//! fixed 30 fps, loop/hold/end states, audio accounting, and diagnostics.

use crate::roq_decoder::{RoqChunkEvent, RoqDecoder};
use crate::roq_stream::{EndPolicy, RoqStream};

/// Playback status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackState {
    Playing,
    Held,
    Ended,
    Looped,
}

/// Playback frame.
#[derive(Clone, Debug)]
pub struct PlaybackFrame {
    pub rgba: Vec<u8>,
    pub width: u16,
    pub height: u16,
    pub index: i64,
    pub loop_index: i64,
    pub source_time: i64,
    pub time: f64,
}

/// Frame pointer into the linbuf.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaybackPointer {
    pub offset: u64,
    pub byte_length: u64,
}

/// Playback audio callback event.
#[derive(Clone, Debug)]
pub struct PlaybackAudio {
    pub samples: Vec<i16>,
    pub channels: u32,
    pub loop_index: i64,
    pub source_sample: i64,
    pub source_time: f64,
    pub time: f64,
    pub reset_stream: bool,
}

/// Playback tick result.
#[derive(Clone, Debug)]
pub enum PlaybackTick {
    Unchanged { status: PlaybackState },
    Frame { status: PlaybackState, frame: PlaybackFrame },
}

fn f(value: f64) -> f64 {
    (value as f32) as f64
}

fn clock_time(time: f64) -> Result<f64, String> {
    if !time.is_finite() || time < 0.0 || f(time) > 0x7fff_ffffu32 as f64 {
        return Err("Cinematic clock must fit finite nonnegative signed milliseconds".to_string());
    }
    Ok(time)
}

/// RoQ playback controller.
pub struct RoqPlayback {
    decoder: RoqDecoder,
    data: Vec<u8>,
    should_loop: bool,
    hold: bool,
    silent: bool,
    shader: bool,
    epoch: u32,
    last_time: i32,
    state: PlaybackState,
    frame: Option<PlaybackFrame>,
    pointer: Option<PlaybackPointer>,
    decoded_frames: i64,
    source_sample: i64,
    loop_index: i64,
    /// Raw-stream resets observed (`beforeRawStreamReset` callback count).
    audio_resets: usize,
    /// Collected audio events.
    pub audio_events: Vec<PlaybackAudio>,
    /// Collected developer prints.
    pub prints: Vec<String>,
    /// Collected info dimensions.
    pub infos: Vec<(u16, u16)>,
}

impl RoqPlayback {
    /// New playback over bytes. Checkpoints are deferred.
    pub fn from_bytes(data: Vec<u8>, should_loop: bool, hold: bool, silent: bool, shader: bool, now: f64) -> Result<Self, String> {
        let decoder = RoqDecoder::from_bytes(data.clone(), EndPolicy::CinematicLookahead, silent)?;
        let epoch = clock_time(now)?.trunc() as u32;
        Ok(RoqPlayback {
            decoder,
            data,
            should_loop,
            hold,
            silent,
            shader,
            epoch,
            last_time: epoch as i32,
            state: PlaybackState::Playing,
            frame: None,
            pointer: None,
            decoded_frames: -1,
            source_sample: 0,
            loop_index: 0,
            audio_resets: 0,
            audio_events: Vec::new(),
            prints: Vec::new(),
            infos: Vec::new(),
        })
    }

    /// New playback from a reset stream.
    pub fn from_reset(mut stream: RoqStream, should_loop: bool, hold: bool, silent: bool, shader: bool, now: f64) -> Result<Self, String> {
        stream.rewind()?;
        let mut playback = RoqPlayback::from_stream(stream, EndPolicy::CinematicLookahead, silent, now)?;
        playback.should_loop = should_loop;
        playback.hold = hold;
        playback.shader = shader;
        // The decoder was built over placeholder bytes; swap in the stream.
        playback.state = PlaybackState::Looped;
        Ok(playback)
    }

    fn from_stream(stream: RoqStream, _policy: EndPolicy, silent: bool, now: f64) -> Result<Self, String> {
        let decoder = RoqDecoder::from_stream(stream, silent)?;
        let epoch = clock_time(now)?.trunc() as u32;
        Ok(RoqPlayback {
            decoder,
            data: Vec::new(),
            should_loop: false,
            hold: false,
            silent,
            shader: false,
            epoch,
            last_time: epoch as i32,
            state: PlaybackState::Playing,
            frame: None,
            pointer: None,
            decoded_frames: -1,
            source_sample: 0,
            loop_index: 0,
            audio_resets: 0,
            audio_events: Vec::new(),
            prints: Vec::new(),
            infos: Vec::new(),
        })
    }

    /// Frame rate.
    pub fn frame_rate(&self) -> u16 {
        self.decoder.frame_rate()
    }

    /// Current published frame.
    pub fn current_frame(&self) -> Option<&PlaybackFrame> {
        self.frame.as_ref()
    }

    /// Current frame pointer.
    pub fn current_pointer(&self) -> Option<PlaybackPointer> {
        self.pointer
    }

    /// Dimensions, or None before info.
    pub fn dimensions(&self) -> Option<(u16, u16)> {
        if self.decoder.width() == 0 { None } else { Some((self.decoder.width(), self.decoder.height())) }
    }

    /// Rewinds the decoder and restarts.
    pub fn restart(&mut self, now: f64) -> Result<(), String> {
        self.decoder.rewind()?;
        self.epoch = clock_time(now)?.trunc() as u32;
        self.last_time = self.epoch as i32;
        self.state = PlaybackState::Looped;
        self.decoded_frames = -1;
        self.source_sample = 0;
        self.loop_index = 0;
        Ok(())
    }

    /// Rewinds with a fresh decoder and restarts.
    pub fn reset(&mut self, now: f64) -> Result<(), String> {
        self.decoder = RoqDecoder::from_bytes(self.data.clone(), EndPolicy::CinematicLookahead, self.silent)?;
        self.frame = None;
        self.pointer = None;
        self.restart(now)?;
        self.state = PlaybackState::Playing;
        Ok(())
    }

    /// Runs playback up to a clock reading.
    pub fn run(&mut self, now: f64) -> Result<PlaybackTick, String> {
        if matches!(self.state, PlaybackState::Held | PlaybackState::Ended) {
            return Ok(PlaybackTick::Unchanged { status: self.state });
        }
        let this_time = clock_time(now)?.trunc() as i32;
        let gap = this_time.wrapping_sub(self.last_time);
        if self.shader && gap.wrapping_abs() > 100 {
            self.epoch = self.epoch.wrapping_add(gap as u32);
        }
        let mut target = self.target_frames(now)?;
        let mut epoch = self.epoch;
        let mut dirty: Option<PlaybackFrame> = None;
        while matches!(self.state, PlaybackState::Playing) && (target != self.decoded_frames || self.decoder.in_packet() || self.decoder.has_invalid_lookahead()) {
            let had_invalid = self.decoder.has_invalid_lookahead();
            let reset_before = !self.silent_flag() && self.decoded_frames == -1;
            let event = self.next_with_audio(reset_before, now)?;
            if let RoqChunkEvent::Info { width, height } = event {
                if self.decoded_frames == -1 {
                    self.infos.push((width, height));
                    self.epoch = clock_time(now)?.trunc() as u32;
                    self.last_time = self.epoch as i32;
                }
                if self.decoded_frames != 1 {
                    self.decoded_frames = 0;
                }
                continue;
            }
            match event {
                RoqChunkEvent::Frame { rgba, index, time: source_time } => {
                    self.decoded_frames += 1;
                    let frame = PlaybackFrame {
                        rgba,
                        width: self.decoder.width(),
                        height: self.decoder.height(),
                        index,
                        loop_index: self.loop_index,
                        source_time,
                        time: self.epoch as f64 + (self.decoded_frames as f64 * 1000.0) / 30.0,
                    };
                    let byte_length = self.decoder.width() as u64 * self.decoder.height() as u64 * 4;
                    self.pointer = Some(PlaybackPointer { offset: byte_length * (index & 1) as u64, byte_length });
                    dirty = Some(frame.clone());
                    self.frame = Some(frame);
                }
                RoqChunkEvent::End => {
                    if self.hold && !self.decoder.has_invalid_lookahead() {
                        self.state = PlaybackState::Held;
                    } else if self.should_loop && !self.decoder.reset_after_run() {
                        self.reset_loop(now)?;
                    } else {
                        self.state = PlaybackState::Ended;
                    }
                }
                RoqChunkEvent::Audio { .. } | RoqChunkEvent::Metadata | RoqChunkEvent::Info { .. } => {}
            }
            if !had_invalid && self.decoder.has_invalid_lookahead() && !self.decoder.reset_after_run() {
                self.prints.push("roq_size>65536||roq_id==0x1084\n".to_string());
            }
            if !self.decoder.in_packet() && epoch != self.epoch {
                target = self.target_frames(now)?;
                epoch = self.epoch;
            }
        }
        self.last_time = this_time;
        if matches!(self.state, PlaybackState::Looped) {
            self.state = PlaybackState::Playing;
        }
        if matches!(self.state, PlaybackState::Ended) && self.should_loop {
            self.reset_loop(now)?;
        }
        Ok(match dirty {
            Some(frame) => PlaybackTick::Frame { status: self.state, frame },
            None => PlaybackTick::Unchanged { status: self.state },
        })
    }

    fn target_frames(&self, now: f64) -> Result<i64, String> {
        Ok(f(((clock_time(now)? - self.epoch as f64) * 3.0) / 100.0).trunc() as i64)
    }

    fn reset_loop(&mut self, now: f64) -> Result<(), String> {
        self.decoder.rewind()?;
        self.epoch = clock_time(now)?.trunc() as u32;
        self.last_time = self.epoch as i32;
        self.state = PlaybackState::Looped;
        self.decoded_frames = -1;
        self.source_sample = 0;
        self.loop_index += 1;
        Ok(())
    }

    /// Whether the playback runs silent.
    pub fn is_silent(&self) -> bool {
        self.silent
    }

    /// Raw-stream resets observed (`beforeRawStreamReset` count).
    pub fn audio_resets(&self) -> usize {
        self.audio_resets
    }

    fn silent_flag(&self) -> bool {
        self.silent
    }

    fn next_with_audio(&mut self, reset_before: bool, _now: f64) -> Result<RoqChunkEvent, String> {
        if reset_before {
            self.audio_resets += 1;
        }
        // Audio accounting happens inside next_chunk; audio events are
        // re-read here for playback bookkeeping.
        let event = self.decoder.next_chunk()?;
        if let RoqChunkEvent::Audio { samples, channels } = &event {
            let source_time = (self.source_sample * 1000) as f64 / 22050.0;
            self.audio_events.push(PlaybackAudio {
                samples: samples.clone(),
                channels: *channels,
                loop_index: self.loop_index,
                source_sample: self.source_sample,
                source_time,
                time: self.epoch as f64 + source_time,
                reset_stream: *channels == 2 && self.decoded_frames == -1,
            });
            self.source_sample += (samples.len() / *channels as usize) as i64;
        }
        Ok(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info_file() -> Vec<u8> {
        let mut data = vec![0u8; 8];
        data[0..2].copy_from_slice(&0x1084u16.to_le_bytes());
        data.extend_from_slice(&0x1001u16.to_le_bytes());
        data.extend_from_slice(&8u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&[0, 0]);
        data.extend_from_slice(&64u16.to_le_bytes());
        data.extend_from_slice(&64u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&0x1013u16.to_le_bytes());
        data.extend_from_slice(&8u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&[0u8; 8]);
        data
    }

    #[test]
    fn runs_info_only() {
        let mut playback = RoqPlayback::from_bytes(info_file(), false, false, false, false, 1000.0).unwrap();
        let tick = playback.run(1000.0).unwrap();
        assert!(!playback.infos.is_empty());
        assert!(matches!(tick, PlaybackTick::Unchanged { .. }));
    }
}
