// SPDX-License-Identifier: GPL-2.0-or-later
//! CIN playback.
//! Pure core of `src/media/cin-playback.ts`: SCR_ReadNextFrame prefetch
//! with focus rebasing, frame-drop diagnostics, loop/hold states, and
//! save checkpoint capture/restore. Decoder framing state (offset,
//! ended) is reconstructed deterministically from the retained bytes.

use crate::cin::{cin_rgba, CinDecoder, CinFrame, CinSamples};
use serde_json::{json, Value};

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

fn read_bool(value: Option<&Value>, path: &str) -> Result<bool, String> {
    match value {
        Some(Value::Bool(flag)) => Ok(*flag),
        _ => Err(err(path, "expected a boolean")),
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

fn read_literal_i64(value: Option<&Value>, path: &str, expected: i64) -> Result<i64, String> {
    match value {
        Some(Value::Number(number)) if number.as_f64() == Some(expected as f64) => Ok(expected),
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

/// CIN playback controller.
pub struct CinPlayback {
    decoder: CinDecoder,
    data: Vec<u8>,
    epoch: i64,
    picture: Option<StoredFrame>,
    pending: Option<StoredFrame>,
    state: CinPlaybackState,
    pass: i64,
    silent: bool,
    hold: bool,
    should_loop: bool,
    closed: bool,
    decoder_ended: bool,
    /// Collected audio events.
    pub audio_events: Vec<CinPlaybackAudio>,
    /// Collected developer prints.
    pub prints: Vec<String>,
}

#[derive(Clone)]
struct StoredFrame {
    pixels: Vec<u8>,
    palette: Vec<u8>,
    index: i64,
    time: f64,
    audio_samples: Vec<i16>,
    audio_signed: bool,
    audio_channels: u32,
    audio_rate: i32,
    audio_sample: i64,
    has_audio: bool,
}

impl CinPlayback {
    /// New playback over bytes.
    pub fn from_bytes(
        data: Vec<u8>,
        should_loop: bool,
        hold: bool,
        silent: bool,
        now: f64,
    ) -> Result<Self, String> {
        let epoch = milliseconds(now)?;
        let decoder = CinDecoder::from_bytes(data.clone())?;
        let mut playback = CinPlayback {
            decoder,
            data,
            epoch,
            picture: None,
            pending: None,
            state: CinPlaybackState::Playing,
            pass: 0,
            silent,
            hold,
            should_loop,
            closed: false,
            decoder_ended: false,
            audio_events: Vec::new(),
            prints: Vec::new(),
        };
        playback.picture = playback.read()?;
        if playback.picture.is_none() {
            playback.state = CinPlaybackState::Ended;
        }
        Ok(playback)
    }

    /// New playback over bytes with a restored checkpoint. The fresh
    /// instance is primed only through checkpoint replay, with no
    /// spurious first-frame audio.
    pub fn from_bytes_with_checkpoint(
        data: Vec<u8>,
        should_loop: bool,
        hold: bool,
        silent: bool,
        now: f64,
        checkpoint: Option<&Value>,
    ) -> Result<Self, String> {
        let Some(checkpoint) = checkpoint else {
            return Self::from_bytes(data, should_loop, hold, silent, now);
        };
        let mut playback = Self::from_bytes_unprimed(data, should_loop, hold, silent, now)?;
        playback.restore_checkpoint(checkpoint)?;
        Ok(playback)
    }

    /// New playback over bytes without priming a first frame. Used to
    /// build a fresh instance for checkpoint restore.
    pub fn from_bytes_unprimed(
        data: Vec<u8>,
        should_loop: bool,
        hold: bool,
        silent: bool,
        now: f64,
    ) -> Result<Self, String> {
        let epoch = milliseconds(now)?;
        let decoder = CinDecoder::from_bytes(data.clone())?;
        Ok(CinPlayback {
            decoder,
            data,
            epoch,
            picture: None,
            pending: None,
            state: CinPlaybackState::Playing,
            pass: 0,
            silent,
            hold,
            should_loop,
            closed: false,
            decoder_ended: false,
            audio_events: Vec::new(),
            prints: Vec::new(),
        })
    }

    /// Whether the playback runs silent.
    pub fn is_silent(&self) -> bool {
        self.silent
    }

    /// Whether playback was closed.
    pub fn is_closed(&self) -> bool {
        self.closed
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
        self.decoder_ended = false;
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
            return Ok(CinPlaybackTick {
                status: self.state,
                frame: self.presentation(),
                changed: false,
            });
        }
        let time = milliseconds(now)?;
        let decoded = self.decoder.next_frame_index();
        if !focus_game {
            self.epoch = time - (decoded * 1000) / 14;
            return Ok(CinPlaybackTick {
                status: self.state,
                frame: self.presentation(),
                changed: false,
            });
        }
        let frame = (((time - self.epoch) * 14) / 1000) as f64;
        if (frame as i64) <= decoded {
            return Ok(CinPlaybackTick {
                status: self.state,
                frame: self.presentation(),
                changed: false,
            });
        }
        if (frame as i64) > decoded + 1 {
            self.prints.push(format!(
                "Dropped frame: {} > {}\n",
                frame as i64,
                decoded + 1
            ));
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
        Ok(CinPlaybackTick {
            status: self.state,
            frame: self.presentation(),
            changed: true,
        })
    }

    /// Closes playback.
    pub fn close(&mut self) {
        self.state = CinPlaybackState::Ended;
        self.closed = true;
        self.decoder.close();
    }

    fn read(&mut self) -> Result<Option<StoredFrame>, String> {
        let frame = self.decoder.next()?;
        match frame {
            CinFrame::End => {
                self.decoder_ended = true;
                Ok(None)
            }
            CinFrame::Frame {
                pixels,
                palette,
                index,
                time,
                audio,
            } => {
                if let Some(audio) = audio {
                    if !self.silent {
                        let words = match &audio.samples {
                            CinSamples::Words(words) => words.clone(),
                            CinSamples::Bytes(bytes) => {
                                bytes.iter().map(|byte| *byte as i16).collect()
                            }
                        };
                        let source_time =
                            (audio.source_sample * 1000) as f64 / audio.sample_rate as f64;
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
                    let signed = matches!(audio.samples, CinSamples::Words(_));
                    Ok(Some(StoredFrame {
                        pixels,
                        palette,
                        index,
                        time,
                        audio_samples: words,
                        audio_signed: signed,
                        audio_channels: audio.channels,
                        audio_rate: audio.sample_rate,
                        audio_sample: audio.source_sample,
                        has_audio: true,
                    }))
                } else {
                    Ok(Some(StoredFrame {
                        pixels,
                        palette,
                        index,
                        time,
                        audio_samples: Vec::new(),
                        audio_signed: false,
                        audio_channels: 0,
                        audio_rate: 0,
                        audio_sample: 0,
                        has_audio: false,
                    }))
                }
            }
        }
    }

    /// Deterministic decoder cursor for the consumed prefix: framing
    /// bytes only, mirroring `CinDecoder::next` lengths. Reaching the
    /// same cursor by replay reproduces palette and offset exactly.
    fn decoder_cursor(&self) -> (usize, bool) {
        let frame_index = self.decoder.next_frame_index();
        let mut offset = 20usize + 65536;
        let data = &self.data;
        let read_i32 = |offset: usize| -> Option<i32> {
            let bytes = data.get(offset..offset + 4)?;
            Some(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        };
        for index in 0..frame_index {
            let Some(command) = read_i32(offset) else {
                return (data.len(), self.decoder_ended);
            };
            offset += 4;
            if command == 2 {
                return (data.len(), self.decoder_ended);
            }
            if command == 1 {
                if offset + 768 > data.len() {
                    return (data.len(), self.decoder_ended);
                }
                offset += 768;
            }
            let Some(size) = read_i32(offset) else {
                return (data.len(), self.decoder_ended);
            };
            offset += 4;
            if !(4..=0x20000).contains(&size) {
                return (data.len(), self.decoder_ended);
            }
            if offset + size as usize > data.len() {
                return (data.len(), self.decoder_ended);
            }
            offset += size as usize;
            if let Some(format) = self.decoder.audio_format {
                let Ok((start, end)) =
                    crate::cin::cin_sample_range(index, format.sample_rate as i64)
                else {
                    return (data.len(), self.decoder_ended);
                };
                let bytes = (end - start) as usize
                    * format.sample_bytes as usize
                    * format.channels as usize;
                if offset + bytes > data.len() {
                    return (data.len(), self.decoder_ended);
                }
                offset += bytes;
            }
        }
        if self.decoder_ended {
            let Some(command) = read_i32(offset) else {
                return (data.len(), true);
            };
            if command != 2 {
                return (data.len(), true);
            }
            offset += 4;
        }
        (offset, self.decoder_ended)
    }

    /// Captures the playback checkpoint (`CinPlayback.captureCheckpoint`
    /// in TS). Byte buffers use the `bytes:` base64 envelope form.
    pub fn capture_checkpoint(&self) -> Value {
        let (offset, _) = self.decoder_cursor();
        let state = match self.state {
            CinPlaybackState::Playing => "playing",
            CinPlaybackState::Held => "held",
            CinPlaybackState::Ended => "ended",
            CinPlaybackState::Looped => "looped",
        };
        json!({
            "decoder": {
                "width": self.decoder.width,
                "height": self.decoder.height,
                "inputLength": self.data.len() as i64,
                "offset": offset as i64,
                "frameIndex": self.decoder.next_frame_index(),
                "ended": self.decoder_ended,
                "closed": self.closed,
                "palette": bytes_value(&self.decoder.palette()),
            },
            "epoch": self.epoch,
            "picture": save_stored(self.picture.as_ref()),
            "pending": save_stored(self.pending.as_ref()),
            "state": state,
            "pass": self.pass,
        })
    }

    /// Restores a checkpoint by rewinding and replaying the decoder
    /// prefix to the captured frame index, then installing the saved
    /// picture/pending verbatim. Replaying through `decoder.next`
    /// directly suppresses audio callbacks, mirroring the TS restore.
    pub fn restore_checkpoint(&mut self, value: &Value) -> Result<(), String> {
        let decoder_path = "cin-decoder";
        let root = "cin-playback";
        let decoder_raw = field(value, root, "decoder")?;
        let Some(decoder_value) = decoder_raw else {
            return Err(err(decoder_path, "expected a record"));
        };
        if !decoder_value.is_object() {
            return Err(err(decoder_path, "expected a record"));
        }
        let decoder_obj = decoder_value.clone();
        let width = self.decoder.width as i64;
        let height = self.decoder.height as i64;
        let input_len = self.data.len() as i64;
        read_literal_i64(
            field(&decoder_obj, decoder_path, "width")?,
            &format!("{decoder_path}.width"),
            width,
        )?;
        read_literal_i64(
            field(&decoder_obj, decoder_path, "height")?,
            &format!("{decoder_path}.height"),
            height,
        )?;
        read_literal_i64(
            field(&decoder_obj, decoder_path, "inputLength")?,
            &format!("{decoder_path}.inputLength"),
            input_len,
        )?;
        let offset = read_int(
            field(&decoder_obj, decoder_path, "offset")?,
            &format!("{decoder_path}.offset"),
            20 + 65536,
        )?;
        let palette = read_bytes(
            field(&decoder_obj, decoder_path, "palette")?,
            &format!("{decoder_path}.palette"),
        )?;
        if offset > input_len || palette.len() != 768 {
            return Err(err(decoder_path, "invalid CIN cursor or palette"));
        }
        let frame_index = read_int(
            field(&decoder_obj, decoder_path, "frameIndex")?,
            &format!("{decoder_path}.frameIndex"),
            0,
        )?;
        let ended = read_bool(
            field(&decoder_obj, decoder_path, "ended")?,
            &format!("{decoder_path}.ended"),
        )?;
        let closed = read_bool(
            field(&decoder_obj, decoder_path, "closed")?,
            &format!("{decoder_path}.closed"),
        )?;
        let epoch = read_int(field(value, root, "epoch")?, &format!("{root}.epoch"), 0)?;
        let pass = read_int(field(value, root, "pass")?, &format!("{root}.pass"), 0)?;
        let state_text = read_choice(
            field(value, root, "state")?,
            &format!("{root}.state"),
            &["playing", "held", "ended", "looped"],
        )?;
        let state = match state_text.as_str() {
            "playing" => CinPlaybackState::Playing,
            "held" => CinPlaybackState::Held,
            "ended" => CinPlaybackState::Ended,
            _ => CinPlaybackState::Looped,
        };
        let expected_pixels = (width as usize) * (height as usize);
        let picture = read_stored(
            field(value, root, "picture")?,
            &format!("{root}.picture"),
            expected_pixels,
        )?;
        let pending = read_stored(
            field(value, root, "pending")?,
            &format!("{root}.pending"),
            expected_pixels,
        )?;
        // Validate the decoder cursor before mutating: the captured
        // framing must equal the deterministic scan of retained bytes.
        {
            let mut probe_offset = 20usize + 65536;
            let read_i32 = |offset: usize| -> Option<i32> {
                let bytes = self.data.get(offset..offset + 4)?;
                Some(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            };
            for index in 0..frame_index {
                let Some(command) = read_i32(probe_offset) else {
                    return Err(err(decoder_path, "invalid CIN cursor or palette"));
                };
                probe_offset += 4;
                if command == 2 {
                    return Err(err(decoder_path, "invalid CIN cursor or palette"));
                }
                if command == 1 {
                    if probe_offset + 768 > self.data.len() {
                        return Err(err(decoder_path, "invalid CIN cursor or palette"));
                    }
                    probe_offset += 768;
                }
                let Some(size) = read_i32(probe_offset) else {
                    return Err(err(decoder_path, "invalid CIN cursor or palette"));
                };
                probe_offset += 4;
                if !(4..=0x20000).contains(&size) || probe_offset + size as usize > self.data.len()
                {
                    return Err(err(decoder_path, "invalid CIN cursor or palette"));
                }
                probe_offset += size as usize;
                if let Some(format) = self.decoder.audio_format {
                    let Ok((start, end)) =
                        crate::cin::cin_sample_range(index, format.sample_rate as i64)
                    else {
                        return Err(err(decoder_path, "invalid CIN cursor or palette"));
                    };
                    let bytes = (end - start) as usize
                        * format.sample_bytes as usize
                        * format.channels as usize;
                    if probe_offset + bytes > self.data.len() {
                        return Err(err(decoder_path, "invalid CIN cursor or palette"));
                    }
                    probe_offset += bytes;
                }
            }
            if ended {
                match read_i32(probe_offset) {
                    Some(2) => probe_offset += 4,
                    _ => return Err(err(decoder_path, "invalid CIN cursor or palette")),
                }
            }
            if probe_offset as i64 != offset {
                return Err(err(decoder_path, "invalid CIN cursor or palette"));
            }
        }
        self.decoder.rewind();
        self.decoder_ended = false;
        for _ in 0..frame_index {
            match self.decoder.next()? {
                CinFrame::Frame { .. } => {}
                CinFrame::End => return Err(err(decoder_path, "invalid CIN cursor or palette")),
            }
        }
        if ended {
            match self.decoder.next()? {
                CinFrame::End => {}
                CinFrame::Frame { .. } => {
                    return Err(err(decoder_path, "invalid CIN cursor or palette"))
                }
            }
            self.decoder_ended = true;
        }
        if self.decoder.palette() != palette {
            return Err(err(decoder_path, "invalid CIN cursor or palette"));
        }
        self.epoch = epoch;
        self.pass = pass;
        self.state = state;
        self.picture = picture;
        self.pending = pending;
        if closed {
            self.decoder.close();
            self.closed = true;
        } else {
            self.closed = false;
        }
        Ok(())
    }
}

fn save_stored(frame: Option<&StoredFrame>) -> Value {
    match frame {
        None => Value::Null,
        Some(frame) => {
            let audio = if frame.has_audio {
                json!({
                    "signed": frame.audio_signed,
                    "channels": frame.audio_channels,
                    "sampleRate": frame.audio_rate,
                    "sourceSample": frame.audio_sample,
                    "samples": frame.audio_samples,
                })
            } else {
                Value::Null
            };
            json!({
                "pixels": bytes_value(&frame.pixels),
                "palette": bytes_value(&frame.palette),
                "index": frame.index,
                "time": frame.time,
                "audio": audio,
            })
        }
    }
}

fn read_stored(
    value: Option<&Value>,
    path: &str,
    expected_pixels: usize,
) -> Result<Option<StoredFrame>, String> {
    let Some(value) = value else {
        return Err(err(path, "expected a record"));
    };
    if value.is_null() {
        return Ok(None);
    }
    let pixels = read_bytes(field(value, path, "pixels")?, &format!("{path}.pixels"))?;
    let palette = read_bytes(field(value, path, "palette")?, &format!("{path}.palette"))?;
    if pixels.len() != expected_pixels || palette.len() != 768 {
        return Err(err(path, "CIN frame size differs"));
    }
    let index = read_int(field(value, path, "index")?, &format!("{path}.index"), 0)?;
    let time = read_finite(field(value, path, "time")?, &format!("{path}.time"))?;
    let audio_path = format!("{path}.audio");
    let audio_raw = field(value, path, "audio")?;
    let (audio_samples, audio_signed, audio_channels, audio_rate, audio_sample, has_audio) =
        match audio_raw {
            None => return Err(err(&audio_path, "expected a record")),
            Some(Value::Null) => (Vec::new(), false, 0, 0, 0, false),
            Some(audio) => {
                let signed = read_bool(
                    field(audio, &audio_path, "signed")?,
                    &format!("{audio_path}.signed"),
                )?;
                let channels = match field(audio, &audio_path, "channels")? {
                    Some(Value::Number(number)) => {
                        let v = number.as_f64().unwrap_or(f64::NAN);
                        if v == 1.0 {
                            1
                        } else if v == 2.0 {
                            2
                        } else {
                            return Err(err(&format!("{audio_path}.channels"), "expected 1 or 2"));
                        }
                    }
                    _ => return Err(err(&format!("{audio_path}.channels"), "expected 1 or 2")),
                };
                let samples_path = format!("{audio_path}.samples");
                let samples_value = field(audio, &audio_path, "samples")?;
                let Value::Array(items) =
                    samples_value.ok_or_else(|| err(&samples_path, "expected an array"))?
                else {
                    return Err(err(&samples_path, "expected an array"));
                };
                let minimum = if signed { -32768 } else { 0 };
                let upper = if signed { 32767 } else { 255 };
                let mut words = Vec::with_capacity(items.len());
                for (i, item) in items.iter().enumerate() {
                    let item_path = format!("{samples_path}[{i}]");
                    let sample = read_int(Some(item), &item_path, minimum)?;
                    if sample > upper {
                        return Err(err(&item_path, "PCM sample outside range"));
                    }
                    words.push(sample as i16);
                }
                if words.len() % channels as usize != 0 {
                    return Err(err(&audio_path, "partial PCM frame"));
                }
                let sample_rate = read_int(
                    field(audio, &audio_path, "sampleRate")?,
                    &format!("{audio_path}.sampleRate"),
                    1,
                )?;
                let source_sample = read_int(
                    field(audio, &audio_path, "sourceSample")?,
                    &format!("{audio_path}.sourceSample"),
                    0,
                )?;
                (
                    words,
                    signed,
                    channels,
                    sample_rate as i32,
                    source_sample,
                    true,
                )
            }
        };
    Ok(Some(StoredFrame {
        pixels,
        palette,
        index,
        time,
        audio_samples,
        audio_signed,
        audio_channels: audio_channels as u32,
        audio_rate,
        audio_sample,
        has_audio,
    }))
}
