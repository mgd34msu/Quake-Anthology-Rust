// SPDX-License-Identifier: GPL-2.0-or-later
//! OGV playback drive loop.
//! Port of `src/media/ogv-playback.ts`: Theora frame stepping from
//! elapsed time, Vorbis audio queued 200 ms ahead, the loop/hold
//! state machines over an `OggMovie`, and save checkpoint
//! capture/restore by packet-prefix reconstruction. Pixel decode
//! (libtheoradec FFI) and Vorbis decode stay behind the
//! [`TheoraHost`] and [`OgvAudioHost`] traits, so a playback without
//! hosts keeps timing-only status tracking while a host-primed
//! playback decodes real frames and submits audio.

use crate::ogg::OggMovie;
use serde_json::{json, Value};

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
    pub fn new(
        movie: OggMovie,
        frame_milliseconds: f64,
        width: u32,
        height: u32,
        now: f64,
    ) -> Result<Self, String> {
        if !now.is_finite() || now < 0.0 {
            return Err("OGV clock must be finite and monotonic".to_string());
        }
        Ok(OgvPlayback {
            movie,
            epoch: now,
            pass: 0,
            next_index: 0,
            state: OgvStatus::Playing,
            closed: false,
            frame_milliseconds,
            width,
            height,
            theora: None,
            theora_factory: None,
            audio: None,
            picture: None,
            audio_events: Vec::new(),
            reset_audio: true,
            closed_audio_position: None,
        })
    }

    /// New playback over a movie with a restored checkpoint.
    pub fn new_with_checkpoint(
        movie: OggMovie,
        frame_milliseconds: f64,
        width: u32,
        height: u32,
        now: f64,
        checkpoint: Option<&Value>,
    ) -> Result<Self, String> {
        let mut playback = Self::new(movie, frame_milliseconds, width, height, now)?;
        if let Some(checkpoint) = checkpoint {
            playback.restore_checkpoint(checkpoint)?;
        }
        Ok(playback)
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
            return Ok(OgvTick {
                status: self.state,
                frame_index: self.next_index,
                frame: self.picture.clone(),
                changed: false,
            });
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
                return Ok(OgvTick {
                    status: self.state,
                    frame_index: self.next_index,
                    frame: self.picture.clone(),
                    changed: true,
                });
            }
            if !should_loop {
                self.state = OgvStatus::Ended;
                return Ok(OgvTick {
                    status: self.state,
                    frame_index: self.next_index,
                    frame: self.picture.clone(),
                    changed: false,
                });
            }
            let passes = (elapsed / duration).floor();
            self.pass += passes as i64;
            self.epoch += passes * duration;
            elapsed = now - self.epoch;
            if self.theora.is_some() {
                let factory = self
                    .theora_factory
                    .as_ref()
                    .ok_or_else(|| "Theora host factory is required to loop".to_string())?;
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
        let target = (elapsed / self.frame_milliseconds)
            .floor()
            .clamp(0.0, (count - 1) as f64) as i64;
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
        Ok(OgvTick {
            status: if looped {
                OgvStatus::Looped
            } else {
                OgvStatus::Playing
            },
            frame_index: self.next_index,
            frame: self.picture.clone(),
            changed,
        })
    }

    /// Decodes the packet at the next index into the picture.
    fn decode_frame(&mut self) -> Result<(), String> {
        let packet = self
            .movie
            .video
            .get((self.next_index + 3) as usize)
            .ok_or_else(|| "Missing Theora frame packet".to_string())?;
        let rgba = self
            .theora
            .as_mut()
            .ok_or_else(|| "Theora host is not attached".to_string())?
            .decode(&packet.data)?;
        let source_time = self.next_index as f64 * self.frame_milliseconds;
        self.picture = Some(OgvFrame {
            rgba,
            width: self.width,
            height: self.height,
            index: self.next_index,
            loop_index: self.pass,
            source_time,
            time: self.epoch + source_time,
        });
        self.next_index += 1;
        Ok(())
    }

    /// Submits audio up to `elapsed + 200` ms (the TS lookahead).
    fn queue_audio(&mut self, elapsed: f64) -> Result<(), String> {
        let wanted = match self.audio.as_ref() {
            None => return Ok(()),
            Some(audio) => audio
                .frame_count()
                .min(((elapsed + 200.0) * audio.sample_rate() as f64 / 1000.0).ceil() as i64),
        };
        loop {
            let position = match self.audio.as_ref() {
                None => break,
                Some(audio) => audio.position_frames(),
            };
            if position >= wanted {
                break;
            }
            let chunk = match self
                .audio
                .as_mut()
                .expect("presence checked above")
                .read(4096.min(wanted - position))?
            {
                None => break,
                Some(chunk) => chunk,
            };
            let source_time = (position as f64 * 1000.0) / chunk.sample_rate as f64;
            let reset = self.reset_audio;
            self.audio_events.push(OgvAudioEvent {
                samples: chunk.samples,
                channels: chunk.channels,
                sample_rate: chunk.sample_rate,
                source_sample: position,
                source_time,
                time: self.epoch + source_time,
                loop_index: self.pass,
                reset_stream: reset,
            });
            self.reset_audio = false;
        }
        Ok(())
    }

    /// Captures the playback checkpoint (`OgvPlayback.captureCheckpoint`
    /// in TS).
    pub fn capture_checkpoint(&self) -> Value {
        let state = match self.state {
            OgvStatus::Playing | OgvStatus::Looped => "playing",
            OgvStatus::Held => "held",
            OgvStatus::Ended => "ended",
        };
        let audio_position = if self.closed {
            self.closed_audio_position
        } else {
            self.audio.as_ref().map(|audio| audio.position_frames())
        };
        json!({
            "epoch": self.epoch,
            "pass": self.pass,
            "nextIndex": self.next_index,
            "picture": save_frame(self.picture.as_ref()),
            "state": state,
            "closed": self.closed,
            "resetAudio": self.reset_audio,
            "audioPosition": audio_position,
        })
    }

    /// Restores a checkpoint by reconstructing the exact Theora packet
    /// prefix and Vorbis prefix without emitting callbacks, then
    /// verifying the rebuilt frame before installing the saved picture.
    /// Theora hosts without a factory can only be restored from a
    /// fresh (never-decoded) state.
    pub fn restore_checkpoint(&mut self, value: &Value) -> Result<(), String> {
        let root = "ogv-playback";
        let epoch = read_finite(field(value, root, "epoch")?, &format!("{root}.epoch"))?;
        let pass = read_int(field(value, root, "pass")?, &format!("{root}.pass"), 0)?;
        let next_index = read_int(
            field(value, root, "nextIndex")?,
            &format!("{root}.nextIndex"),
            0,
        )?;
        if (self.movie.video.len() as i64 - 3) < next_index {
            return Err(err(
                &format!("{root}.nextIndex"),
                "video packet cursor exceeds movie",
            ));
        }
        let picture = read_frame(field(value, root, "picture")?, &format!("{root}.picture"))?;
        let state_text = read_choice(
            field(value, root, "state")?,
            &format!("{root}.state"),
            &["playing", "held", "ended"],
        )?;
        let state = match state_text.as_str() {
            "playing" => OgvStatus::Playing,
            "held" => OgvStatus::Held,
            _ => OgvStatus::Ended,
        };
        let closed = read_bool(field(value, root, "closed")?, &format!("{root}.closed"))?;
        let reset_audio = read_bool(
            field(value, root, "resetAudio")?,
            &format!("{root}.resetAudio"),
        )?;
        let audio_position = match field(value, root, "audioPosition")? {
            None => return Err(err(&format!("{root}.audioPosition"), "expected a record")),
            Some(Value::Null) => None,
            Some(raw) => {
                let raw_path = format!("{root}.audioPosition");
                Some(read_int(Some(raw), &raw_path, 0)?)
            }
        };
        if (audio_position.is_none()) != self.audio.is_none() {
            return Err(err(
                &format!("{root}.audioPosition"),
                "Vorbis stream ownership differs",
            ));
        }
        if let (Some(wanted), Some(audio)) = (audio_position, self.audio.as_ref()) {
            if wanted > audio.frame_count() {
                return Err(err(
                    &format!("{root}.audioPosition"),
                    "Vorbis sample cursor exceeds movie",
                ));
            }
        }
        self.epoch = epoch;
        self.pass = pass;
        if self.theora.is_some() {
            let fresh = self.next_index == 0 && self.picture.is_none();
            if !fresh {
                let factory = self
                    .theora_factory
                    .as_ref()
                    .ok_or_else(|| "Theora host factory is required to restore".to_string())?;
                let next = factory()?;
                let mut old = self.theora.take().expect("theora presence checked above");
                old.close();
                self.width = next.width();
                self.height = next.height();
                self.frame_milliseconds = next.frame_milliseconds();
                self.theora = Some(next);
                self.next_index = 0;
                self.picture = None;
            } else {
                self.next_index = 0;
                self.picture = None;
            }
            while self.next_index < next_index {
                self.decode_frame()?;
            }
            let actual = self.picture.clone();
            let same = match (&picture, &actual) {
                (None, None) => true,
                (Some(saved), Some(now)) => {
                    saved.index == now.index
                        && saved.width == now.width
                        && saved.height == now.height
                        && saved.rgba.len() == now.rgba.len()
                        && saved.rgba == now.rgba
                }
                _ => false,
            };
            if !same {
                return Err(err(
                    root,
                    "reconstructed Theora frame differs from checkpoint",
                ));
            }
        } else {
            if picture.is_some() {
                return Err(err(
                    root,
                    "Theora host is required to restore the checkpoint picture",
                ));
            }
            self.next_index = next_index;
            self.picture = None;
        }
        if let (Some(wanted), Some(audio)) = (audio_position, self.audio.as_mut()) {
            if audio.position_frames() > wanted {
                audio.seek(0)?;
            }
            while audio.position_frames() < wanted {
                let position = audio.position_frames();
                if audio.read(4096.min(wanted - position))?.is_none() {
                    return Err(err(
                        &format!("{root}.audioPosition"),
                        "Vorbis prefix ended early",
                    ));
                }
            }
        }
        self.picture = picture;
        self.state = state;
        self.reset_audio = reset_audio;
        if closed {
            self.close();
        }
        Ok(())
    }
}

fn save_frame(frame: Option<&OgvFrame>) -> Value {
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

fn read_frame(value: Option<&Value>, path: &str) -> Result<Option<OgvFrame>, String> {
    let Some(value) = value else {
        return Err(err(path, "expected a record"));
    };
    if value.is_null() {
        return Ok(None);
    }
    let width = read_int(field(value, path, "width")?, &format!("{path}.width"), 1)?;
    let height = read_int(field(value, path, "height")?, &format!("{path}.height"), 1)?;
    if width > 4294967295 || height > 4294967295 {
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
    Ok(Some(OgvFrame {
        rgba,
        width: width as u32,
        height: height as u32,
        index,
        loop_index,
        source_time,
        time,
    }))
}
