// SPDX-License-Identifier: GPL-2.0-or-later
//! Cinematic playback.
//! Pure core of `src/media/playback.ts`: the per-movie pause clock, the
//! format-dispatch state machine, and save checkpoint capture/restore.
//! CIN and OGV owners live alongside RoQ; OGV frame timing is
//! elapsed-relative (Theora pixel decode stays host-side, so OGV ticks
//! track status only).

use crate::cin_playback::{CinPlayback, CinPlaybackState};
use crate::ogg::OggMovie;
use crate::ogg_playback::{OgvPlayback, OgvStatus};
use crate::roq_playback::{PlaybackState, RoqPlayback};
use serde_json::{json, Value};

/// Playback status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CinematicStatus {
    Playing,
    Paused,
    Held,
    Ended,
    Stopped,
}

/// Decoder status including looped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecoderStatus {
    Playing,
    Paused,
    Held,
    Ended,
    Stopped,
    Looped,
}

/// Cinematic frame.
#[derive(Clone, Debug)]
pub struct CinematicFrame {
    pub rgba: Vec<u8>,
    pub width: usize,
    pub height: usize,
    pub index: i64,
    pub loop_index: i64,
    pub source_time: i64,
    pub time: f64,
}

/// Tick result.
#[derive(Clone, Debug)]
pub struct CinematicTick {
    pub status: CinematicStatus,
    pub frame: Option<CinematicFrame>,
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

fn read_literal_string(
    value: Option<&Value>,
    path: &str,
    expected: &str,
) -> Result<String, String> {
    match value {
        Some(Value::String(text)) if text == expected => Ok(text.clone()),
        _ => Err(err(path, &format!("expected {expected}"))),
    }
}

fn read_literal_bool(value: Option<&Value>, path: &str, expected: bool) -> Result<bool, String> {
    match value {
        Some(Value::Bool(flag)) if *flag == expected => Ok(expected),
        _ => Err(err(path, &format!("expected {expected}"))),
    }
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

/// Per-movie wall clock with pause accounting.
pub struct PlaybackClock {
    start: f64,
    paused_at: Option<f64>,
    paused_duration: f64,
    offset: f64,
}

impl PlaybackClock {
    /// New clock starting at a wall reading.
    pub fn new(wall_start: f64) -> Result<Self, String> {
        if !wall_start.is_finite() || wall_start < 0.0 {
            return Err("Media clock must be finite and nonnegative".to_string());
        }
        Ok(PlaybackClock {
            start: wall_start,
            paused_at: None,
            paused_duration: 0.0,
            offset: 0.0,
        })
    }

    /// Samples elapsed milliseconds.
    pub fn sample(&self, wall: f64) -> f64 {
        let current = self.paused_at.unwrap_or(wall);
        (self.offset + current - self.start - self.paused_duration).max(0.0)
    }

    /// Pauses or resumes.
    pub fn pause(&mut self, paused: bool, wall: f64) {
        if paused && self.paused_at.is_none() {
            self.paused_at = Some(wall);
        } else if !paused && self.paused_at.is_some() {
            self.paused_duration += wall - self.paused_at.unwrap();
            self.paused_at = None;
        }
    }

    /// Captures the clock checkpoint (`PlaybackClock.captureCheckpoint`
    /// in TS) at a wall reading.
    pub fn capture_checkpoint(&self, wall: f64) -> Value {
        json!({ "elapsed": self.sample(wall), "paused": self.paused_at.is_some() })
    }

    /// Restores the clock checkpoint (`PlaybackClock` in TS).
    pub fn restore_checkpoint(&mut self, value: &Value) -> Result<(), String> {
        let root = "cinematic-clock";
        let elapsed = read_finite(field(value, root, "elapsed")?, &format!("{root}.elapsed"))?;
        if elapsed < 0.0 {
            return Err(err(&format!("{root}.elapsed"), "negative elapsed time"));
        }
        let paused = read_bool(field(value, root, "paused")?, &format!("{root}.paused"))?;
        self.offset = elapsed;
        self.paused_duration = 0.0;
        self.paused_at = if paused { Some(self.start) } else { None };
        Ok(())
    }
}

/// Cinematic movie kinds.
pub enum Movie {
    Roq(Box<RoqPlayback>),
    Cin(Box<CinPlayback>),
    Ogv(Box<OgvPlayback>),
    Image(CinematicFrame),
}

/// Cinematic playback over a bytes movie.
pub struct CinematicPlayback {
    movie: Movie,
    clock: PlaybackClock,
    should_loop: bool,
    hold: bool,
    state: CinematicStatus,
    decoder_status: DecoderStatus,
    picture: Option<CinematicFrame>,
    dirty: bool,
    revision: i64,
    completed: bool,
    closed: bool,
    /// Completion reason, if finished.
    pub completion: Option<String>,
    /// Audio resets observed.
    pub audio_resets: usize,
}

impl CinematicPlayback {
    /// New image-still playback.
    pub fn image(
        width: usize,
        height: usize,
        rgba: Vec<u8>,
        wall_start: f64,
    ) -> Result<Self, String> {
        if width == 0 || height == 0 || rgba.len() != width * height * 4 {
            return Err("Invalid cinematic still image".to_string());
        }
        let frame = CinematicFrame {
            rgba,
            width,
            height,
            index: 0,
            loop_index: 0,
            source_time: 0,
            time: 0.0,
        };
        let mut clock = PlaybackClock::new(wall_start)?;
        clock.pause(true, wall_start);
        Ok(CinematicPlayback {
            movie: Movie::Image(frame.clone()),
            clock,
            should_loop: false,
            hold: false,
            state: CinematicStatus::Held,
            decoder_status: DecoderStatus::Held,
            picture: Some(frame),
            dirty: true,
            revision: 0,
            completed: false,
            closed: false,
            completion: None,
            audio_resets: 0,
        })
    }

    /// New RoQ playback over bytes.
    pub fn roq(
        data: Vec<u8>,
        should_loop: bool,
        hold: bool,
        silent: bool,
        shader: bool,
        wall_start: f64,
    ) -> Result<Self, String> {
        let playback =
            RoqPlayback::from_bytes(data, should_loop, hold, silent, shader, wall_start)?;
        Ok(CinematicPlayback {
            movie: Movie::Roq(Box::new(playback)),
            clock: PlaybackClock::new(wall_start)?,
            should_loop,
            hold,
            state: CinematicStatus::Playing,
            decoder_status: DecoderStatus::Playing,
            picture: None,
            dirty: false,
            revision: 0,
            completed: false,
            closed: false,
            completion: None,
            audio_resets: 0,
        })
    }

    /// New CIN playback over bytes.
    pub fn cin(
        data: Vec<u8>,
        should_loop: bool,
        hold: bool,
        silent: bool,
        wall_start: f64,
    ) -> Result<Self, String> {
        let playback = CinPlayback::from_bytes(data, should_loop, hold, silent, wall_start)?;
        let picture = playback.presentation().map(|frame| CinematicFrame {
            rgba: frame.rgba,
            width: frame.width as usize,
            height: frame.height as usize,
            index: frame.index,
            loop_index: frame.loop_index,
            source_time: frame.source_time as i64,
            time: frame.time,
        });
        Ok(CinematicPlayback {
            movie: Movie::Cin(Box::new(playback)),
            clock: PlaybackClock::new(wall_start)?,
            should_loop,
            hold,
            state: CinematicStatus::Playing,
            decoder_status: DecoderStatus::Playing,
            picture,
            dirty: true,
            revision: 0,
            completed: false,
            closed: false,
            completion: None,
            audio_resets: 0,
        })
    }

    /// New OGV playback over a movie. Frame timing is elapsed-relative
    /// (Theora pixel decode stays host-side, so ticks track status only).
    pub fn ogv(
        movie: OggMovie,
        frame_milliseconds: f64,
        width: u32,
        height: u32,
        should_loop: bool,
        hold: bool,
        wall_start: f64,
    ) -> Result<Self, String> {
        let playback = OgvPlayback::new(movie, frame_milliseconds, width, height, 0.0)?;
        let picture = playback.current_frame().map(|frame| CinematicFrame {
            rgba: frame.rgba,
            width: frame.width as usize,
            height: frame.height as usize,
            index: frame.index,
            loop_index: frame.loop_index,
            source_time: frame.source_time as i64,
            time: frame.time,
        });
        Ok(CinematicPlayback {
            movie: Movie::Ogv(Box::new(playback)),
            clock: PlaybackClock::new(wall_start)?,
            should_loop,
            hold,
            state: CinematicStatus::Playing,
            decoder_status: DecoderStatus::Playing,
            picture,
            dirty: true,
            revision: 0,
            completed: false,
            closed: false,
            completion: None,
            audio_resets: 0,
        })
    }

    /// New image-still playback with a restored checkpoint.
    pub fn image_with_checkpoint(
        width: usize,
        height: usize,
        rgba: Vec<u8>,
        wall_start: f64,
        checkpoint: Option<&Value>,
    ) -> Result<Self, String> {
        let mut playback = Self::image(width, height, rgba, wall_start)?;
        if let Some(checkpoint) = checkpoint {
            playback.restore_checkpoint(checkpoint)?;
        }
        Ok(playback)
    }

    /// New RoQ playback over bytes with a restored checkpoint.
    pub fn roq_with_checkpoint(
        data: Vec<u8>,
        should_loop: bool,
        hold: bool,
        silent: bool,
        shader: bool,
        wall_start: f64,
        checkpoint: Option<&Value>,
    ) -> Result<Self, String> {
        let playback =
            RoqPlayback::from_bytes(data, should_loop, hold, silent, shader, wall_start)?;
        let mut value = CinematicPlayback {
            movie: Movie::Roq(Box::new(playback)),
            clock: PlaybackClock::new(wall_start)?,
            should_loop,
            hold,
            state: CinematicStatus::Playing,
            decoder_status: DecoderStatus::Playing,
            picture: None,
            dirty: false,
            revision: 0,
            completed: false,
            closed: false,
            completion: None,
            audio_resets: 0,
        };
        if let Some(checkpoint) = checkpoint {
            value.restore_checkpoint(checkpoint)?;
        }
        Ok(value)
    }

    /// New CIN playback over bytes with a restored checkpoint.
    pub fn cin_with_checkpoint(
        data: Vec<u8>,
        should_loop: bool,
        hold: bool,
        silent: bool,
        wall_start: f64,
        checkpoint: Option<&Value>,
    ) -> Result<Self, String> {
        let playback =
            CinPlayback::from_bytes_unprimed(data, should_loop, hold, silent, wall_start)?;
        let mut value = CinematicPlayback {
            movie: Movie::Cin(Box::new(playback)),
            clock: PlaybackClock::new(wall_start)?,
            should_loop,
            hold,
            state: CinematicStatus::Playing,
            decoder_status: DecoderStatus::Playing,
            picture: None,
            dirty: false,
            revision: 0,
            completed: false,
            closed: false,
            completion: None,
            audio_resets: 0,
        };
        if let Some(checkpoint) = checkpoint {
            value.restore_checkpoint(checkpoint)?;
        }
        Ok(value)
    }

    /// New OGV playback over a movie with a restored checkpoint.
    pub fn ogv_with_checkpoint(
        movie: OggMovie,
        frame_milliseconds: f64,
        width: u32,
        height: u32,
        should_loop: bool,
        hold: bool,
        wall_start: f64,
        checkpoint: Option<&Value>,
    ) -> Result<Self, String> {
        let playback = OgvPlayback::new(movie, frame_milliseconds, width, height, 0.0)?;
        let mut value = CinematicPlayback {
            movie: Movie::Ogv(Box::new(playback)),
            clock: PlaybackClock::new(wall_start)?,
            should_loop,
            hold,
            state: CinematicStatus::Playing,
            decoder_status: DecoderStatus::Playing,
            picture: None,
            dirty: false,
            revision: 0,
            completed: false,
            closed: false,
            completion: None,
            audio_resets: 0,
        };
        if let Some(checkpoint) = checkpoint {
            value.restore_checkpoint(checkpoint)?;
        }
        Ok(value)
    }

    /// Playback status.
    pub fn status(&self) -> CinematicStatus {
        self.state
    }

    /// Frame revision.
    pub fn revision(&self) -> i64 {
        self.revision
    }

    /// Current frame copy.
    pub fn current_frame(&self) -> Option<CinematicFrame> {
        self.picture.clone()
    }

    /// Captures the playback checkpoint (`CinematicPlayback.captureCheckpoint`
    /// in TS) at a wall reading. The source string is not stored in
    /// Rust, so format and option literals identify the movie instead.
    pub fn capture_checkpoint(&self, wall: f64) -> Value {
        let format = match &self.movie {
            Movie::Roq(_) => "roq",
            Movie::Cin(_) => "cin",
            Movie::Ogv(_) => "ogv",
            Movie::Image(_) => "image",
        };
        let silent = match &self.movie {
            Movie::Roq(playback) => playback.is_silent(),
            Movie::Cin(playback) => playback.is_silent(),
            Movie::Ogv(_) | Movie::Image(_) => false,
        };
        let shader = match &self.movie {
            Movie::Roq(playback) => playback.is_shader(),
            Movie::Cin(_) | Movie::Ogv(_) | Movie::Image(_) => false,
        };
        let state = match self.state {
            CinematicStatus::Playing => "playing",
            CinematicStatus::Paused => "paused",
            CinematicStatus::Held => "held",
            CinematicStatus::Ended => "ended",
            CinematicStatus::Stopped => "stopped",
        };
        let decoder_status = match self.decoder_status {
            DecoderStatus::Playing => "playing",
            DecoderStatus::Paused => "paused",
            DecoderStatus::Held => "held",
            DecoderStatus::Ended => "ended",
            DecoderStatus::Stopped => "stopped",
            DecoderStatus::Looped => "looped",
        };
        let decoder = match &self.movie {
            Movie::Roq(playback) => playback.capture_checkpoint(),
            Movie::Cin(playback) => playback.capture_checkpoint(),
            Movie::Ogv(playback) => playback.capture_checkpoint(),
            Movie::Image(_) => Value::Null,
        };
        json!({
            "version": 1,
            "format": format,
            "loop": self.should_loop,
            "hold": self.hold,
            "silent": silent,
            "shader": shader,
            "clock": self.clock.capture_checkpoint(wall),
            "state": state,
            "decoderStatus": decoder_status,
            "picture": save_frame(self.picture.as_ref()),
            "dirty": self.dirty,
            "frameRevision": self.revision,
            "completed": self.completed,
            "closed": self.closed,
            "decoder": decoder,
        })
    }

    /// Restores a checkpoint (`CinematicPlayback` in TS). Option literals
    /// must match this instance, and the nested decoder checkpoint is
    /// restored by replay in the owning playback.
    pub fn restore_checkpoint(&mut self, value: &Value) -> Result<(), String> {
        let root = "cinematic";
        read_literal_i64(
            field(value, root, "version")?,
            &format!("{root}.version"),
            1,
        )?;
        let format = match &self.movie {
            Movie::Roq(_) => "roq",
            Movie::Cin(_) => "cin",
            Movie::Ogv(_) => "ogv",
            Movie::Image(_) => "image",
        };
        read_literal_string(
            field(value, root, "format")?,
            &format!("{root}.format"),
            format,
        )?;
        read_literal_bool(
            field(value, root, "loop")?,
            &format!("{root}.loop"),
            self.should_loop,
        )?;
        read_literal_bool(
            field(value, root, "hold")?,
            &format!("{root}.hold"),
            self.hold,
        )?;
        let silent = match &self.movie {
            Movie::Roq(playback) => playback.is_silent(),
            Movie::Cin(playback) => playback.is_silent(),
            Movie::Ogv(_) | Movie::Image(_) => false,
        };
        read_literal_bool(
            field(value, root, "silent")?,
            &format!("{root}.silent"),
            silent,
        )?;
        let shader = match &self.movie {
            Movie::Roq(playback) => playback.is_shader(),
            Movie::Cin(_) | Movie::Ogv(_) | Movie::Image(_) => false,
        };
        read_literal_bool(
            field(value, root, "shader")?,
            &format!("{root}.shader"),
            shader,
        )?;
        let state_text = read_choice(
            field(value, root, "state")?,
            &format!("{root}.state"),
            &["playing", "paused", "held", "ended", "stopped"],
        )?;
        let state = match state_text.as_str() {
            "playing" => CinematicStatus::Playing,
            "paused" => CinematicStatus::Paused,
            "held" => CinematicStatus::Held,
            "ended" => CinematicStatus::Ended,
            _ => CinematicStatus::Stopped,
        };
        let decoder_status_text = read_choice(
            field(value, root, "decoderStatus")?,
            &format!("{root}.decoderStatus"),
            &["playing", "paused", "held", "ended", "stopped", "looped"],
        )?;
        let decoder_status = match decoder_status_text.as_str() {
            "playing" => DecoderStatus::Playing,
            "paused" => DecoderStatus::Paused,
            "held" => DecoderStatus::Held,
            "ended" => DecoderStatus::Ended,
            "looped" => DecoderStatus::Looped,
            _ => DecoderStatus::Stopped,
        };
        let picture = read_frame(field(value, root, "picture")?, &format!("{root}.picture"))?;
        let dirty = read_bool(field(value, root, "dirty")?, &format!("{root}.dirty"))?;
        let revision = read_int(
            field(value, root, "frameRevision")?,
            &format!("{root}.frameRevision"),
            0,
        )?;
        let completed = read_bool(
            field(value, root, "completed")?,
            &format!("{root}.completed"),
        )?;
        let closed = read_bool(field(value, root, "closed")?, &format!("{root}.closed"))?;
        let clock_value = field(value, root, "clock")?;
        let Some(clock_raw) = clock_value else {
            return Err(err("cinematic-clock", "expected a record"));
        };
        self.clock.restore_checkpoint(clock_raw)?;
        self.state = state;
        self.decoder_status = decoder_status;
        self.picture = picture;
        self.dirty = dirty;
        self.revision = revision;
        self.completed = completed;
        self.closed = closed;
        if let Movie::Image(frame) = &mut self.movie {
            if let Some(picture) = self.picture.clone() {
                *frame = picture;
            }
        }
        match &mut self.movie {
            Movie::Roq(playback) => {
                let raw = field(value, root, "decoder")?;
                let Some(decoder_value) = raw else {
                    return Err(err("roq-playback", "expected a record"));
                };
                if decoder_value.is_null() {
                    return Err(err("roq-playback", "expected a record"));
                }
                playback.restore_checkpoint(decoder_value)?;
            }
            Movie::Cin(playback) => {
                let raw = field(value, root, "decoder")?;
                let Some(decoder_value) = raw else {
                    return Err(err("cin-playback", "expected a record"));
                };
                if decoder_value.is_null() {
                    return Err(err("cin-playback", "expected a record"));
                }
                playback.restore_checkpoint(decoder_value)?;
            }
            Movie::Ogv(playback) => {
                let raw = field(value, root, "decoder")?;
                let Some(decoder_value) = raw else {
                    return Err(err("ogv-playback", "expected a record"));
                };
                if decoder_value.is_null() {
                    return Err(err("ogv-playback", "expected a record"));
                }
                playback.restore_checkpoint(decoder_value)?;
            }
            Movie::Image(_) => {}
        }
        Ok(())
    }

    /// Advances playback to a wall reading.
    pub fn tick(&mut self, wall: f64) -> Result<CinematicTick, String> {
        let mut changed = self.dirty;
        self.dirty = false;
        if matches!(self.state, CinematicStatus::Playing) {
            let elapsed = self.clock.sample(wall);
            match &mut self.movie {
                Movie::Roq(playback) => match playback.run(elapsed)? {
                    crate::roq_playback::PlaybackTick::Unchanged { status } => {
                        self.decoder_status = match status {
                            PlaybackState::Playing => DecoderStatus::Playing,
                            PlaybackState::Held => DecoderStatus::Held,
                            PlaybackState::Ended => DecoderStatus::Ended,
                            PlaybackState::Looped => DecoderStatus::Looped,
                        };
                    }
                    crate::roq_playback::PlaybackTick::Frame { status, frame } => {
                        self.decoder_status = match status {
                            PlaybackState::Playing => DecoderStatus::Playing,
                            PlaybackState::Held => DecoderStatus::Held,
                            PlaybackState::Ended => DecoderStatus::Ended,
                            PlaybackState::Looped => DecoderStatus::Looped,
                        };
                        self.picture = Some(CinematicFrame {
                            rgba: frame.rgba,
                            width: frame.width as usize,
                            height: frame.height as usize,
                            index: frame.index,
                            loop_index: frame.loop_index,
                            source_time: frame.source_time,
                            time: frame.time,
                        });
                        self.revision += 1;
                        changed = true;
                    }
                },
                Movie::Cin(playback) => {
                    let tick = playback.run(elapsed, true)?;
                    self.decoder_status = match tick.status {
                        CinPlaybackState::Playing => DecoderStatus::Playing,
                        CinPlaybackState::Held => DecoderStatus::Held,
                        CinPlaybackState::Ended => DecoderStatus::Ended,
                        CinPlaybackState::Looped => DecoderStatus::Looped,
                    };
                    if tick.changed {
                        if let Some(frame) = tick.frame {
                            self.picture = Some(CinematicFrame {
                                rgba: frame.rgba,
                                width: frame.width as usize,
                                height: frame.height as usize,
                                index: frame.index,
                                loop_index: frame.loop_index,
                                source_time: frame.source_time as i64,
                                time: frame.time,
                            });
                            self.revision += 1;
                            changed = true;
                        }
                    }
                }
                Movie::Ogv(playback) => {
                    let tick = playback.run(elapsed, self.should_loop, self.hold)?;
                    self.decoder_status = match tick.status {
                        OgvStatus::Playing => DecoderStatus::Playing,
                        OgvStatus::Looped => DecoderStatus::Looped,
                        OgvStatus::Held => DecoderStatus::Held,
                        OgvStatus::Ended => DecoderStatus::Ended,
                    };
                    if tick.changed {
                        if let Some(frame) = playback.current_frame() {
                            self.picture = Some(CinematicFrame {
                                rgba: frame.rgba,
                                width: frame.width as usize,
                                height: frame.height as usize,
                                index: frame.index,
                                loop_index: frame.loop_index,
                                source_time: frame.source_time as i64,
                                time: frame.time,
                            });
                            self.revision += 1;
                            changed = true;
                        }
                    }
                }
                Movie::Image(_) => {}
            }
            match self.decoder_status {
                DecoderStatus::Held => {
                    self.state = CinematicStatus::Held;
                    self.clock.pause(true, wall);
                }
                DecoderStatus::Ended => {
                    self.state = CinematicStatus::Ended;
                    self.finish("finished", wall);
                }
                _ => {}
            }
        }
        Ok(CinematicTick {
            status: self.state,
            frame: self.picture.clone(),
            changed,
        })
    }

    /// Pauses or resumes.
    pub fn pause(&mut self, paused: bool, wall: f64) {
        if paused && !matches!(self.state, CinematicStatus::Playing) {
            return;
        }
        if !paused && !matches!(self.state, CinematicStatus::Paused) {
            return;
        }
        self.clock.pause(paused, wall);
        self.state = if paused {
            CinematicStatus::Paused
        } else {
            CinematicStatus::Playing
        };
    }

    /// Skips to the end.
    pub fn skip(&mut self, wall: f64) {
        if self.completed {
            return;
        }
        self.state = CinematicStatus::Ended;
        self.finish("skipped", wall);
    }

    /// Stops playback.
    pub fn stop(&mut self, wall: f64) {
        if self.completed {
            return;
        }
        self.state = CinematicStatus::Stopped;
        self.finish("stopped", wall);
    }

    /// Closes the playback.
    pub fn close(&mut self, wall: f64) {
        self.stop(wall);
        self.release_input();
    }

    fn finish(&mut self, reason: &str, wall: f64) {
        if self.completed {
            return;
        }
        self.completed = true;
        self.clock.pause(true, wall);
        self.release_input();
        self.audio_resets += 1;
        self.completion = Some(reason.to_string());
    }

    fn release_input(&mut self) {
        match &mut self.movie {
            Movie::Cin(playback) => playback.close(),
            Movie::Ogv(playback) => playback.close(),
            Movie::Roq(_) | Movie::Image(_) => {}
        }
        self.closed = true;
    }
}

fn save_frame(frame: Option<&CinematicFrame>) -> Value {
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

fn read_frame(value: Option<&Value>, path: &str) -> Result<Option<CinematicFrame>, String> {
    let Some(value) = value else {
        return Err(err(path, "expected a record"));
    };
    if value.is_null() {
        return Ok(None);
    }
    let width = read_int(field(value, path, "width")?, &format!("{path}.width"), 1)?;
    let height = read_int(field(value, path, "height")?, &format!("{path}.height"), 1)?;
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
    Ok(Some(CinematicFrame {
        rgba,
        width: width as usize,
        height: height as usize,
        index,
        loop_index,
        source_time: source_time as i64,
        time,
    }))
}
