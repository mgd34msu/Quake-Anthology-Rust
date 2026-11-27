// SPDX-License-Identifier: GPL-2.0-or-later
//! RoQ playback.
//! Pure core of `src/media/roq-playback.ts`: CIN_RunCinematic timing at a
//! fixed 30 fps, loop/hold/end states, audio accounting, diagnostics,
//! and save checkpoint capture/restore. Scratch and stream buffers are
//! reconstructed deterministically by prefix replay from the retained
//! bytes instead of being serialized.

use crate::roq_decoder::{RoqChunkEvent, RoqDecoder};
use crate::roq_stream::{EndPolicy, RoqStream};
use serde_json::{json, Value};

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
    Unchanged {
        status: PlaybackState,
    },
    Frame {
        status: PlaybackState,
        frame: PlaybackFrame,
    },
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

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.len();
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let v = (b0 << 16) | (b1 << 8) | b2;
        out.push(BASE64[(v >> 18) as usize & 63] as char);
        out.push(BASE64[(v >> 12) as usize & 63] as char);
        if n > 1 {
            out.push(BASE64[(v >> 6) as usize & 63] as char);
        } else {
            out.push('=');
        }
        if n > 2 {
            out.push(BASE64[v as usize & 63] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn canonical_base64(value: &str) -> bool {
    if !value.len().is_multiple_of(4) {
        return false;
    }
    let padding = if value.ends_with("==") {
        2
    } else if value.ends_with('=') {
        1
    } else {
        0
    };
    let end = value.len() - padding;
    let mut last_digit = 0u8;
    for code in &value.as_bytes()[..end] {
        let digit = match code {
            b'A'..=b'Z' => code - b'A',
            b'a'..=b'z' => code - b'a' + 26,
            b'0'..=b'9' => code - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return false,
        };
        last_digit = digit;
    }
    match padding {
        2 => (last_digit & 15) == 0,
        1 => (last_digit & 3) == 0,
        _ => true,
    }
}

fn base64_decode(value: &str) -> Option<Vec<u8>> {
    if !canonical_base64(value) {
        return None;
    }
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(value.len() / 4 * 3);
    let (chunks, _) = bytes.as_chunks::<4>();
    for chunk in chunks {
        let v = |b: u8| -> u32 {
            match b {
                b'A'..=b'Z' => (b - b'A') as u32,
                b'a'..=b'z' => (b - b'a' + 26) as u32,
                b'0'..=b'9' => (b - b'0' + 52) as u32,
                b'+' => 62,
                b'/' => 63,
                _ => 0,
            }
        };
        let pad = chunk.iter().filter(|&&c| c == b'=').count();
        let n = (v(chunk[0]) << 18) | (v(chunk[1]) << 12) | (v(chunk[2]) << 6) | v(chunk[3]);
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Some(out)
}

fn bytes_value(bytes: &[u8]) -> Value {
    Value::String(format!("bytes:{}", base64_encode(bytes)))
}

fn is_safe_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0
}

fn err(path: &str, message: &str) -> String {
    format!("{}: {}", path, message)
}

fn field<'a>(obj: &'a Value, parent: &str, name: &str) -> Result<Option<&'a Value>, String> {
    match obj {
        Value::Object(map) => Ok(map.get(name)),
        _ => Err(err(parent, "expected a record")),
    }
}

fn read_f64(value: Option<&Value>, path: &str) -> Result<f64, String> {
    match value {
        Some(Value::Number(number)) => Ok(number.as_f64().unwrap_or(0.0)),
        _ => Err(err(path, "expected a number")),
    }
}

fn read_finite(value: Option<&Value>, path: &str) -> Result<f64, String> {
    let number = read_f64(value, path)?;
    if !number.is_finite() {
        return Err(err(path, "expected a finite number"));
    }
    Ok(number)
}

fn read_int(value: Option<&Value>, path: &str, minimum: i64) -> Result<i64, String> {
    let number = read_f64(value, path)?;
    if !is_safe_integer(number) || number < minimum as f64 {
        return Err(err(path, "expected an integer in range"));
    }
    Ok(number as i64)
}

fn read_literal_bool(value: Option<&Value>, path: &str, expected: bool) -> Result<bool, String> {
    match value {
        Some(Value::Bool(flag)) if *flag == expected => Ok(expected),
        _ => Err(err(path, &format!("expected {expected}"))),
    }
}

fn read_choice(value: Option<&Value>, path: &str, choices: &[&str]) -> Result<String, String> {
    match value {
        Some(Value::String(text)) if choices.contains(&text.as_str()) => Ok(text.clone()),
        _ => Err(err(path, &format!("expected {}", choices.join(" or ")))),
    }
}

fn read_bytes(value: Option<&Value>, path: &str) -> Result<Vec<u8>, String> {
    match value {
        Some(Value::String(text)) => match text.strip_prefix("bytes:") {
            Some(encoded) => {
                base64_decode(encoded).ok_or_else(|| err(path, "expected raw checkpoint bytes"))
            }
            None => Err(err(path, "expected raw checkpoint bytes")),
        },
        _ => Err(err(path, "expected raw checkpoint bytes")),
    }
}

/// RoQ playback controller.
pub struct RoqPlayback {
    decoder: RoqDecoder,
    data: Vec<u8>,
    should_loop: bool,
    hold: bool,
    silent: bool,
    shader: bool,
    cinematic_lookahead: bool,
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
    /// New playback over bytes.
    pub fn from_bytes(
        data: Vec<u8>,
        should_loop: bool,
        hold: bool,
        silent: bool,
        shader: bool,
        now: f64,
    ) -> Result<Self, String> {
        let decoder = RoqDecoder::from_bytes(data.clone(), EndPolicy::CinematicLookahead, silent)?;
        let epoch = clock_time(now)?.trunc() as u32;
        Ok(RoqPlayback {
            decoder,
            data,
            should_loop,
            hold,
            silent,
            shader,
            cinematic_lookahead: true,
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
    pub fn from_reset(
        mut stream: RoqStream,
        should_loop: bool,
        hold: bool,
        silent: bool,
        shader: bool,
        now: f64,
    ) -> Result<Self, String> {
        stream.rewind()?;
        let mut playback =
            RoqPlayback::from_stream(stream, EndPolicy::CinematicLookahead, silent, now)?;
        playback.should_loop = should_loop;
        playback.hold = hold;
        playback.shader = shader;
        // The decoder was built over placeholder bytes; swap in the stream.
        playback.state = PlaybackState::Looped;
        Ok(playback)
    }

    /// New playback over bytes with a restored checkpoint.
    pub fn from_bytes_with_checkpoint(
        data: Vec<u8>,
        should_loop: bool,
        hold: bool,
        silent: bool,
        shader: bool,
        now: f64,
        checkpoint: Option<&Value>,
    ) -> Result<Self, String> {
        let mut playback = Self::from_bytes(data, should_loop, hold, silent, shader, now)?;
        if let Some(checkpoint) = checkpoint {
            playback.restore_checkpoint(checkpoint)?;
        }
        Ok(playback)
    }

    fn from_stream(
        stream: RoqStream,
        _policy: EndPolicy,
        silent: bool,
        now: f64,
    ) -> Result<Self, String> {
        let cinematic_lookahead = matches!(stream.end_policy(), EndPolicy::CinematicLookahead);
        let decoder = RoqDecoder::from_stream(stream, silent)?;
        let epoch = clock_time(now)?.trunc() as u32;
        Ok(RoqPlayback {
            decoder,
            data: Vec::new(),
            should_loop: false,
            hold: false,
            silent,
            shader: false,
            cinematic_lookahead,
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
        if self.decoder.width() == 0 {
            None
        } else {
            Some((self.decoder.width(), self.decoder.height()))
        }
    }

    /// Whether the shader timing path is active.
    pub fn is_shader(&self) -> bool {
        self.shader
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
        self.decoder = RoqDecoder::from_bytes(
            self.data.clone(),
            EndPolicy::CinematicLookahead,
            self.silent,
        )?;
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
        while matches!(self.state, PlaybackState::Playing)
            && (target != self.decoded_frames
                || self.decoder.in_packet()
                || self.decoder.has_invalid_lookahead())
        {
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
                RoqChunkEvent::Frame {
                    rgba,
                    index,
                    time: source_time,
                } => {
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
                    let byte_length =
                        self.decoder.width() as u64 * self.decoder.height() as u64 * 4;
                    self.pointer = Some(PlaybackPointer {
                        offset: byte_length * (index & 1) as u64,
                        byte_length,
                    });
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
                RoqChunkEvent::Audio { .. }
                | RoqChunkEvent::Metadata
                | RoqChunkEvent::Info { .. } => {}
            }
            if !had_invalid
                && self.decoder.has_invalid_lookahead()
                && !self.decoder.reset_after_run()
            {
                self.prints
                    .push("roq_size>65536||roq_id==0x1084\n".to_string());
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
            Some(frame) => PlaybackTick::Frame {
                status: self.state,
                frame,
            },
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

    /// Captures the playback checkpoint (`RoqPlayback.captureCheckpoint`
    /// in TS). The decoder scratch/stream buffers are not serialized:
    /// they are rebuilt deterministically by prefix replay from the
    /// retained bytes. `frameIndex` tracks `decodedFrames` identically
    /// and is stored for shape parity with the TS decoder object.
    pub fn capture_checkpoint(&self) -> Value {
        let unknown = if self.decoder.has_invalid_lookahead() {
            "interrupt"
        } else if self.decoder.reset_after_run() {
            "run-tail"
        } else {
            "none"
        };
        let state = match self.state {
            PlaybackState::Playing => "playing",
            PlaybackState::Held => "held",
            PlaybackState::Ended => "ended",
            PlaybackState::Looped => "looped",
        };
        json!({
            "decoder": {
                "rate": self.decoder.frame_rate(),
                "width": self.decoder.width(),
                "height": self.decoder.height(),
                "frameIndex": self.decoded_frames,
                "unknownChunk": unknown,
                "cinematicLookahead": self.cinematic_lookahead,
                "silent": self.silent,
            },
            "epoch": self.epoch,
            "lastTime": self.last_time,
            "state": state,
            "frame": save_frame(self.frame.as_ref()),
            "pointer": save_pointer(self.pointer),
            "decodedFrames": self.decoded_frames,
            "sourceSample": self.source_sample,
            "loopIndex": self.loop_index,
        })
    }

    /// Restores a checkpoint by rewinding the decoder and replaying the
    /// chunk prefix to the captured counters. Replay suppresses audio,
    /// info and diagnostic callbacks; the published frame/pointer are
    /// installed from the checkpoint after vertical verification.
    pub fn restore_checkpoint(&mut self, value: &Value) -> Result<(), String> {
        let root = "roq-playback";
        let decoder_path = "roq-decoder";
        let decoder_raw = field(value, root, "decoder")?;
        let Some(decoder_value) = decoder_raw else {
            return Err(err(decoder_path, "expected a record"));
        };
        if !decoder_value.is_object() {
            return Err(err(decoder_path, "expected a record"));
        }
        read_literal_bool(
            field(decoder_value, decoder_path, "cinematicLookahead")?,
            &format!("{decoder_path}.cinematicLookahead"),
            self.cinematic_lookahead,
        )?;
        read_literal_bool(
            field(decoder_value, decoder_path, "silent")?,
            &format!("{decoder_path}.silent"),
            self.silent,
        )?;
        let width = read_int(
            field(decoder_value, decoder_path, "width")?,
            &format!("{decoder_path}.width"),
            0,
        )?;
        let height = read_int(
            field(decoder_value, decoder_path, "height")?,
            &format!("{decoder_path}.height"),
            0,
        )?;
        if (width == 0) != (height == 0)
            || width % 8 != 0
            || height % 8 != 0
            || (width as i128) * (height as i128) > 512 * 512
        {
            return Err(err(decoder_path, "invalid frame dimensions"));
        }
        let rate = read_int(
            field(decoder_value, decoder_path, "rate")?,
            &format!("{decoder_path}.rate"),
            1,
        )?;
        let frame_index = read_int(
            field(decoder_value, decoder_path, "frameIndex")?,
            &format!("{decoder_path}.frameIndex"),
            -1,
        )?;
        let unknown_chunk = read_choice(
            field(decoder_value, decoder_path, "unknownChunk")?,
            &format!("{decoder_path}.unknownChunk"),
            &["none", "interrupt", "run-tail"],
        )?;
        let epoch = read_int(field(value, root, "epoch")?, &format!("{root}.epoch"), 0)?;
        let last_time = read_int(
            field(value, root, "lastTime")?,
            &format!("{root}.lastTime"),
            0,
        )?;
        let state_text = read_choice(
            field(value, root, "state")?,
            &format!("{root}.state"),
            &["playing", "held", "ended", "looped"],
        )?;
        let state = match state_text.as_str() {
            "playing" => PlaybackState::Playing,
            "held" => PlaybackState::Held,
            "ended" => PlaybackState::Ended,
            _ => PlaybackState::Looped,
        };
        let frame = read_frame(field(value, root, "frame")?, &format!("{root}.frame"))?;
        let pointer = read_pointer(field(value, root, "pointer")?, &format!("{root}.pointer"))?;
        let decoded_frames = read_int(
            field(value, root, "decodedFrames")?,
            &format!("{root}.decodedFrames"),
            -1,
        )?;
        let source_sample = read_int(
            field(value, root, "sourceSample")?,
            &format!("{root}.sourceSample"),
            0,
        )?;
        let loop_index = read_int(
            field(value, root, "loopIndex")?,
            &format!("{root}.loopIndex"),
            0,
        )?;
        if frame_index != decoded_frames {
            return Err(err(decoder_path, "invalid frame dimensions"));
        }
        if (rate as u16 as i64) != rate || !(1..=65535).contains(&rate) {
            return Err(err(
                &format!("{decoder_path}.rate"),
                "expected an integer in range",
            ));
        }
        self.decoder.rewind()?;
        let mut shadow: i64 = -1;
        let mut shadow_sample: i64 = 0;
        let mut last_frame: Option<(Vec<u8>, i64, i64)> = None;
        let mut saw_end = false;
        let terminal = matches!(state, PlaybackState::Held | PlaybackState::Ended);
        let cap = self.data.len() / 2 + 1_000_000;
        let mut steps: usize = 0;
        while steps < cap {
            let done = if terminal {
                saw_end
            } else {
                shadow == decoded_frames
                    && !self.decoder.in_packet()
                    && !self.decoder.has_invalid_lookahead()
            };
            if done {
                break;
            }
            steps += 1;
            match self.decoder.next_chunk()? {
                RoqChunkEvent::Info { .. } => {
                    if shadow != 1 {
                        shadow = 0;
                    }
                }
                RoqChunkEvent::Frame { rgba, index, time } => {
                    shadow += 1;
                    last_frame = Some((rgba, index, time));
                }
                RoqChunkEvent::Audio { samples, channels } => {
                    shadow_sample += (samples.len() / channels as usize) as i64;
                }
                RoqChunkEvent::Metadata => {}
                RoqChunkEvent::End => {
                    saw_end = true;
                    if !terminal {
                        return Err(err(root, "checkpoint frame cursor exceeds movie"));
                    }
                    break;
                }
            }
            // A Playing checkpoint stops exactly when the run loop
            // stops; a terminal checkpoint stops at the End chunk.
            if !terminal
                && shadow == decoded_frames
                && !self.decoder.in_packet()
                && !self.decoder.has_invalid_lookahead()
            {
                let _ = saw_end;
            }
        }
        if shadow != decoded_frames || shadow_sample != source_sample {
            return Err(err(root, "checkpoint frame cursor exceeds movie"));
        }
        if terminal && !saw_end {
            return Err(err(root, "checkpoint frame cursor exceeds movie"));
        }
        if unknown_chunk != "none" {
            let derived = if self.decoder.has_invalid_lookahead() {
                "interrupt"
            } else if self.decoder.reset_after_run() {
                "run-tail"
            } else {
                "none"
            };
            if derived != unknown_chunk {
                return Err(err(decoder_path, "checkpoint decoder state differs"));
            }
        } else if self.decoder.has_invalid_lookahead() || self.decoder.reset_after_run() {
            return Err(err(decoder_path, "checkpoint decoder state differs"));
        }
        if self.decoder.width() as i64 != width || self.decoder.height() as i64 != height {
            return Err(err(decoder_path, "invalid frame dimensions"));
        }
        if self.decoder.frame_rate() as i64 != rate {
            return Err(err(decoder_path, "checkpoint decoder state differs"));
        }
        if let Some(saved) = frame.as_ref() {
            let Some((rgba, index, _time)) = last_frame.as_ref() else {
                return Err(err(root, "checkpoint frame cursor exceeds movie"));
            };
            if *rgba != saved.rgba
                || *index != saved.index
                || saved.width as i64 != width
                || saved.height as i64 != height
            {
                return Err(err(root, "reconstructed frame differs from checkpoint"));
            }
        } else if decoded_frames >= 1 && last_frame.is_some() {
            return Err(err(root, "reconstructed frame differs from checkpoint"));
        }
        self.epoch = epoch as u32;
        self.last_time = last_time as i32;
        self.state = state;
        self.frame = frame;
        self.pointer = pointer;
        self.decoded_frames = decoded_frames;
        self.source_sample = source_sample;
        self.loop_index = loop_index;
        Ok(())
    }
}

fn save_frame(frame: Option<&PlaybackFrame>) -> Value {
    match frame {
        None => Value::Null,
        Some(frame) => json!({
            "width": frame.width,
            "height": frame.height,
            "rgba": bytes_value(&frame.rgba),
            "index": frame.index,
            "loop": frame.loop_index,
            "sourceTime": frame.source_time,
            "time": frame.time,
        }),
    }
}

fn save_pointer(pointer: Option<PlaybackPointer>) -> Value {
    match pointer {
        None => Value::Null,
        Some(pointer) => json!({ "offset": pointer.offset, "byteLength": pointer.byte_length }),
    }
}

fn read_frame(value: Option<&Value>, path: &str) -> Result<Option<PlaybackFrame>, String> {
    let Some(value) = value else {
        return Err(err(path, "expected a record"));
    };
    if value.is_null() {
        return Ok(None);
    }
    let width = read_int(field(value, path, "width")?, &format!("{path}.width"), 1)?;
    let height = read_int(field(value, path, "height")?, &format!("{path}.height"), 1)?;
    if width > 65535 || height > 65535 {
        return Err(err(path, "frame dimensions differ from pixels"));
    }
    let rgba = read_bytes(field(value, path, "rgba")?, &format!("{path}.rgba"))?;
    if (width as i128) * (height as i128) * 4 != rgba.len() as i128 {
        return Err(err(path, "frame dimensions differ from pixels"));
    }
    let index = read_int(field(value, path, "index")?, &format!("{path}.index"), 0)?;
    let loop_index = read_int(field(value, path, "loop")?, &format!("{path}.loop"), 0)?;
    let source_time = read_finite(
        field(value, path, "sourceTime")?,
        &format!("{path}.sourceTime"),
    )?;
    let time = read_finite(field(value, path, "time")?, &format!("{path}.time"))?;
    Ok(Some(PlaybackFrame {
        rgba,
        width: width as u16,
        height: height as u16,
        index,
        loop_index,
        source_time: source_time as i64,
        time,
    }))
}

fn read_pointer(value: Option<&Value>, path: &str) -> Result<Option<PlaybackPointer>, String> {
    let Some(value) = value else {
        return Err(err(path, "expected a record"));
    };
    if value.is_null() {
        return Ok(None);
    }
    Ok(Some(PlaybackPointer {
        offset: read_int(field(value, path, "offset")?, &format!("{path}.offset"), 0)? as u64,
        byte_length: read_int(
            field(value, path, "byteLength")?,
            &format!("{path}.byteLength"),
            0,
        )? as u64,
    }))
}
