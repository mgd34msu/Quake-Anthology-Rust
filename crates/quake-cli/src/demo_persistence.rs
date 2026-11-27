// SPDX-License-Identifier: GPL-2.0-or-later
//! Demo recording/playback (`.dem`, `.dm2`, `.dm_68`), cinematics playback
//! (`.roq` / `.cin`), legacy Quake I `.sav` compatibility, add-on/mod registry
//! (`addons.json`), and Q3 Arena progression & achievements (`arena_profile.json`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use quake_formats::cin::CinSamples;
use quake_formats::cin_playback::{CinPlayback, CinPlaybackState};
use quake_formats::roq_playback::{PlaybackState as RoqPlaybackState, PlaybackTick, RoqPlayback};
use quake_network::q1_demo::{
    write_net_quake_demo_header, write_net_quake_demo_record, NetQuakeDemoReader,
    NetQuakeDemoRecord,
};
use quake_network::q2_demo::{finish_q2_demo, read_q2_demo, write_q2_demo_record};
use quake_network::q3_demo::{
    encode_demo, DemoMessage, DemoReader as Q3DemoReader, DemoStep as Q3DemoStep,
};
use quake_persistence::q1_save::{
    decode_q1_save, encode_q1_save, Q1SaveData, Q1SaveFormat, QcTextPair,
};
use serde_json::{json, Value};

/// Magic prefix for Anthology camera/state keyframes embedded inside demo payloads.
const KEYFRAME_MAGIC: &[u8; 5] = b"QAKF\x01";

/// Supported native Quake demo container formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemoFormat {
    /// Quake 1 / NetQuake `.dem` (CD-track line + `[u32 len][f32 angles x3][payload]`).
    Q1Dem,
    /// Quake II `.dm2` (`[u32 len][payload]` blocks terminated by `-1i32`).
    Q2Dm2,
    /// Quake III Arena `.dm_68` (`[i32 seq][i32 len][payload]` blocks terminated by `-1/-1`).
    Q3Dm68,
}

impl DemoFormat {
    /// Infer demo format from a filename or extension (case-insensitive).
    pub fn from_extension(ext_or_path: &str) -> Option<Self> {
        let lower = ext_or_path.to_ascii_lowercase();
        let ext = lower.rsplit('.').next().unwrap_or(&lower);
        match ext {
            "dem" => Some(Self::Q1Dem),
            "dm2" => Some(Self::Q2Dm2),
            "dm_68" | "dm68" => Some(Self::Q3Dm68),
            _ => None,
        }
    }

    /// Canonical file extension (without leading dot).
    pub fn extension(self) -> &'static str {
        match self {
            Self::Q1Dem => "dem",
            Self::Q2Dm2 => "dm2",
            Self::Q3Dm68 => "dm_68",
        }
    }
}

/// Anthology camera & player state keyframe embedded inside native demo packets.
#[derive(Clone, Debug, PartialEq)]
pub struct DemoKeyframe {
    pub time_secs: f32,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub weapon_slot: u8,
    pub health: i16,
    pub armor: i16,
    pub map_name: String,
}

impl DemoKeyframe {
    /// Encode this keyframe as a self-identifying binary payload.
    pub fn encode(&self) -> Vec<u8> {
        let map_bytes = self.map_name.as_bytes();
        let map_len = map_bytes.len().min(u16::MAX as usize);
        let mut out = Vec::with_capacity(KEYFRAME_MAGIC.len() + 35 + map_len);
        out.extend_from_slice(KEYFRAME_MAGIC);
        out.extend_from_slice(&self.time_secs.to_le_bytes());
        for v in self.origin {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in self.angles {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.push(self.weapon_slot);
        out.extend_from_slice(&self.health.to_le_bytes());
        out.extend_from_slice(&self.armor.to_le_bytes());
        out.extend_from_slice(&(map_len as u16).to_le_bytes());
        out.extend_from_slice(&map_bytes[..map_len]);
        out
    }

    /// Attempt to decode an embedded Anthology keyframe from a demo payload.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < KEYFRAME_MAGIC.len() + 35 || !bytes.starts_with(KEYFRAME_MAGIC) {
            return None;
        }
        let mut off = KEYFRAME_MAGIC.len();
        let read_f32 = |buf: &[u8], pos: &mut usize| -> f32 {
            let v = f32::from_le_bytes([buf[*pos], buf[*pos + 1], buf[*pos + 2], buf[*pos + 3]]);
            *pos += 4;
            v
        };
        let time_secs = read_f32(bytes, &mut off);
        let origin = [
            read_f32(bytes, &mut off),
            read_f32(bytes, &mut off),
            read_f32(bytes, &mut off),
        ];
        let angles = [
            read_f32(bytes, &mut off),
            read_f32(bytes, &mut off),
            read_f32(bytes, &mut off),
        ];
        let weapon_slot = bytes[off];
        off += 1;
        let health = i16::from_le_bytes([bytes[off], bytes[off + 1]]);
        off += 2;
        let armor = i16::from_le_bytes([bytes[off], bytes[off + 1]]);
        off += 2;
        let map_len = u16::from_le_bytes([bytes[off], bytes[off + 1]]) as usize;
        off += 2;
        if off + map_len > bytes.len() {
            return None;
        }
        let map_name = String::from_utf8_lossy(&bytes[off..off + map_len]).into_owned();
        if ![
            time_secs, origin[0], origin[1], origin[2], angles[0], angles[1], angles[2],
        ]
        .iter()
        .all(|v| v.is_finite())
        {
            return None;
        }
        Some(Self {
            time_secs,
            origin,
            angles,
            weapon_slot,
            health,
            armor,
            map_name,
        })
    }
}

/// One decoded block from a `.dem`, `.dm2`, or `.dm_68` demo stream.
#[derive(Clone, Debug, PartialEq)]
pub struct DemoFrame {
    pub sequence: i32,
    pub view_angles: [f32; 3],
    pub payload: Vec<u8>,
    pub keyframe: Option<DemoKeyframe>,
}

/// Records native `.dem`, `.dm2`, or `.dm_68` demo streams with optional Anthology keyframes.
#[derive(Clone, Debug)]
pub struct DemoRecorder {
    format: DemoFormat,
    cd_track: i32,
    next_sequence: i32,
    frames: Vec<DemoFrame>,
}

impl DemoRecorder {
    /// Start a new demo recorder for `format` (with optional Q1 CD track, usually `-1` or `0`).
    pub fn new(format: DemoFormat, cd_track: i32) -> Self {
        Self {
            format,
            cd_track,
            next_sequence: 1,
            frames: Vec::new(),
        }
    }

    /// Demo container format.
    pub fn format(&self) -> DemoFormat {
        self.format
    }

    /// Number of recorded blocks so far.
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// Record a raw protocol block with view angles (stored in `.dem` headers).
    pub fn record_block(&mut self, view_angles: [f32; 3], payload: &[u8]) {
        let seq = self.next_sequence;
        self.next_sequence = self.next_sequence.saturating_add(1);
        let keyframe = DemoKeyframe::decode(payload);
        self.frames.push(DemoFrame {
            sequence: seq,
            view_angles,
            payload: payload.to_vec(),
            keyframe,
        });
    }

    /// Record an Anthology camera & player state keyframe.
    pub fn record_keyframe(&mut self, keyframe: &DemoKeyframe) {
        let payload = keyframe.encode();
        let seq = self.next_sequence;
        self.next_sequence = self.next_sequence.saturating_add(1);
        self.frames.push(DemoFrame {
            sequence: seq,
            view_angles: keyframe.angles,
            payload,
            keyframe: Some(keyframe.clone()),
        });
    }

    /// Serialize the recorded demo into its native wire/file byte format.
    pub fn finish_bytes(&self) -> Result<Vec<u8>, String> {
        match self.format {
            DemoFormat::Q1Dem => {
                let mut out = write_net_quake_demo_header(self.cd_track as i64);
                for frame in &self.frames {
                    let rec = NetQuakeDemoRecord {
                        view_angles: [
                            frame.view_angles[0] as f64,
                            frame.view_angles[1] as f64,
                            frame.view_angles[2] as f64,
                        ],
                        message: frame.payload.clone(),
                    };
                    out.extend_from_slice(&write_net_quake_demo_record(&rec));
                }
                Ok(out)
            }
            DemoFormat::Q2Dm2 => {
                let mut out = Vec::new();
                for frame in &self.frames {
                    out.extend_from_slice(&write_q2_demo_record(&frame.payload));
                }
                out.extend_from_slice(&finish_q2_demo());
                Ok(out)
            }
            DemoFormat::Q3Dm68 => {
                let messages: Vec<DemoMessage> = self
                    .frames
                    .iter()
                    .map(|frame| DemoMessage {
                        sequence: frame.sequence,
                        payload: frame.payload.clone(),
                    })
                    .collect();
                encode_demo(&messages)
            }
        }
    }

    /// Atomically persist the finalized demo to `path`.
    pub fn write_to_file(&self, path: &Path) -> Result<(), String> {
        let bytes = self.finish_bytes()?;
        atomic_write_bytes(path, &bytes)
    }
}

/// Plays back recorded `.dem`, `.dm2`, and `.dm_68` demos with smooth keyframe interpolation.
#[derive(Clone, Debug)]
pub struct DemoPlayer {
    format: DemoFormat,
    cd_track: i32,
    frames: Vec<DemoFrame>,
    cursor: usize,
    elapsed_secs: f32,
    frame_interval_secs: f32,
    finished: bool,
}

impl DemoPlayer {
    /// Decode a demo from raw bytes using `format`.
    pub fn from_bytes(format: DemoFormat, bytes: &[u8]) -> Result<Self, String> {
        let mut cd_track = -1;
        let mut frames = Vec::new();
        match format {
            DemoFormat::Q1Dem => {
                let mut reader = NetQuakeDemoReader::new(bytes, 65536)?;
                cd_track = reader.forced_track as i32;
                let mut seq = 1i32;
                while let Some(rec) = reader.next()? {
                    let keyframe = DemoKeyframe::decode(&rec.message);
                    frames.push(DemoFrame {
                        sequence: seq,
                        view_angles: [
                            rec.view_angles[0] as f32,
                            rec.view_angles[1] as f32,
                            rec.view_angles[2] as f32,
                        ],
                        payload: rec.message,
                        keyframe,
                    });
                    seq = seq.saturating_add(1);
                }
            }
            DemoFormat::Q2Dm2 => {
                let records = read_q2_demo(bytes)?;
                for (idx, rec) in records.into_iter().enumerate() {
                    let keyframe = DemoKeyframe::decode(&rec.bytes);
                    let view_angles = keyframe.as_ref().map(|k| k.angles).unwrap_or([0.0; 3]);
                    frames.push(DemoFrame {
                        sequence: (idx + 1) as i32,
                        view_angles,
                        payload: rec.bytes,
                        keyframe,
                    });
                }
            }
            DemoFormat::Q3Dm68 => {
                let mut reader = Q3DemoReader::new(bytes);
                loop {
                    let step = reader.next(&mut |_| {})?;
                    match step {
                        Q3DemoStep::Message(msg) => {
                            let keyframe = DemoKeyframe::decode(&msg.payload);
                            let view_angles =
                                keyframe.as_ref().map(|k| k.angles).unwrap_or([0.0; 3]);
                            frames.push(DemoFrame {
                                sequence: msg.sequence,
                                view_angles,
                                payload: msg.payload,
                                keyframe,
                            });
                        }
                        Q3DemoStep::End(_, _) => break,
                    }
                }
            }
        }
        let frame_interval_secs = match format {
            DemoFormat::Q1Dem => 1.0 / 20.0,
            DemoFormat::Q2Dm2 => 1.0 / 10.0,
            DemoFormat::Q3Dm68 => 1.0 / 20.0,
        };
        let finished = frames.is_empty();
        Ok(Self {
            format,
            cd_track,
            frames,
            cursor: 0,
            elapsed_secs: 0.0,
            frame_interval_secs,
            finished,
        })
    }

    /// Load and decode a demo file from disk, inferring format from extension.
    pub fn load(path: &Path) -> Result<Self, String> {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("Demo path {} has no extension", path.display()))?;
        let format = DemoFormat::from_extension(ext)
            .ok_or_else(|| format!("Unsupported demo extension .{ext}"))?;
        let bytes = fs::read(path)
            .map_err(|err| format!("Failed to read demo {}: {err}", path.display()))?;
        Self::from_bytes(format, &bytes)
    }

    pub fn format(&self) -> DemoFormat {
        self.format
    }

    pub fn cd_track(&self) -> i32 {
        self.cd_track
    }

    pub fn frames(&self) -> &[DemoFrame] {
        &self.frames
    }

    pub fn current_index(&self) -> usize {
        self.cursor
    }

    pub fn elapsed_secs(&self) -> f32 {
        self.elapsed_secs
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Rewind playback to the start.
    pub fn rewind(&mut self) {
        self.cursor = 0;
        self.elapsed_secs = 0.0;
        self.finished = self.frames.is_empty();
    }

    /// Advance demo playback by `dt_secs` and return the active frame, if any.
    pub fn advance(&mut self, dt_secs: f32) -> Option<&DemoFrame> {
        if self.frames.is_empty() {
            self.finished = true;
            return None;
        }
        if dt_secs.is_finite() && dt_secs > 0.0 {
            self.elapsed_secs += dt_secs;
        }
        let has_timestamps = self.frames.iter().any(|f| f.keyframe.is_some());
        if has_timestamps {
            while self.cursor + 1 < self.frames.len() {
                let next_time = self.frames[self.cursor + 1]
                    .keyframe
                    .as_ref()
                    .map(|k| k.time_secs)
                    .unwrap_or((self.cursor + 1) as f32 * self.frame_interval_secs);
                if self.elapsed_secs >= next_time {
                    self.cursor += 1;
                } else {
                    break;
                }
            }
            let last_time = self
                .frames
                .last()
                .and_then(|f| f.keyframe.as_ref().map(|k| k.time_secs))
                .unwrap_or(self.frames.len().saturating_sub(1) as f32 * self.frame_interval_secs);
            if self.cursor + 1 >= self.frames.len() && self.elapsed_secs >= last_time {
                self.finished = true;
            }
        } else {
            let idx = (self.elapsed_secs / self.frame_interval_secs).floor() as usize;
            if idx >= self.frames.len() {
                self.cursor = self.frames.len() - 1;
                self.finished = true;
            } else {
                self.cursor = idx;
            }
        }
        self.frames.get(self.cursor)
    }

    /// Sample the current (interpolated) camera/player keyframe at `elapsed_secs`.
    pub fn sample_camera(&self) -> Option<DemoKeyframe> {
        let current = self.frames.get(self.cursor)?;
        let Some(cur_kf) = current.keyframe.as_ref() else {
            return Some(DemoKeyframe {
                time_secs: self.elapsed_secs,
                origin: [0.0; 3],
                angles: current.view_angles,
                weapon_slot: 1,
                health: 100,
                armor: 0,
                map_name: String::new(),
            });
        };
        if let Some(next_kf) = self
            .frames
            .get(self.cursor + 1)
            .and_then(|f| f.keyframe.as_ref())
        {
            let span = next_kf.time_secs - cur_kf.time_secs;
            if span > 1e-5 {
                let t = ((self.elapsed_secs - cur_kf.time_secs) / span).clamp(0.0, 1.0);
                let lerp = |a: f32, b: f32| a + (b - a) * t;
                return Some(DemoKeyframe {
                    time_secs: self.elapsed_secs,
                    origin: [
                        lerp(cur_kf.origin[0], next_kf.origin[0]),
                        lerp(cur_kf.origin[1], next_kf.origin[1]),
                        lerp(cur_kf.origin[2], next_kf.origin[2]),
                    ],
                    angles: [
                        lerp(cur_kf.angles[0], next_kf.angles[0]),
                        lerp_angle_deg(cur_kf.angles[1], next_kf.angles[1], t),
                        lerp(cur_kf.angles[2], next_kf.angles[2]),
                    ],
                    weapon_slot: cur_kf.weapon_slot,
                    health: cur_kf.health,
                    armor: cur_kf.armor,
                    map_name: cur_kf.map_name.clone(),
                });
            }
        }
        Some(cur_kf.clone())
    }
}

fn lerp_angle_deg(a: f32, b: f32, t: f32) -> f32 {
    let mut delta = (b - a) % 360.0;
    if delta > 180.0 {
        delta -= 360.0;
    } else if delta < -180.0 {
        delta += 360.0;
    }
    a + delta * t
}

// ============================================================================
// Cinematics Wrapper (RoQ & CIN)
// ============================================================================

/// Supported cinematic stream kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CinematicKind {
    Roq,
    Cin,
}

/// Decoded PCM audio chunk emitted alongside a cinematic video frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CinematicAudioChunk {
    pub samples: Vec<i16>,
    pub channels: u32,
    pub sample_rate: i32,
}

/// Decoded RGBA video frame plus any audio chunks decoded during the step.
#[derive(Clone, Debug)]
pub struct CinematicVideoFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub frame_index: i64,
    pub audio: Vec<CinematicAudioChunk>,
}

enum CinematicBackend {
    Roq(Box<RoqPlayback>),
    Cin(Box<CinPlayback>),
}

/// Live frame-advancing wrapper around `quake-formats`'s `.roq` and `.cin` decoders.
pub struct CinematicPlayer {
    kind: CinematicKind,
    backend: CinematicBackend,
    elapsed_ms: f64,
    audio_cursor: usize,
    initial_cin_emitted: bool,
    finished: bool,
}

impl CinematicPlayer {
    /// Create a live `.roq` cinematic player.
    pub fn from_roq(bytes: Vec<u8>, looping: bool, silent: bool) -> Result<Self, String> {
        let playback = RoqPlayback::from_bytes(bytes, looping, false, silent, false, 0.0)?;
        Ok(Self {
            kind: CinematicKind::Roq,
            backend: CinematicBackend::Roq(Box::new(playback)),
            elapsed_ms: 0.0,
            audio_cursor: 0,
            initial_cin_emitted: true,
            finished: false,
        })
    }

    /// Create a live `.cin` cinematic player.
    pub fn from_cin(bytes: Vec<u8>, looping: bool, silent: bool) -> Result<Self, String> {
        let playback = CinPlayback::from_bytes(bytes, looping, false, silent, 0.0)?;
        let finished = playback.presentation().is_none();
        Ok(Self {
            kind: CinematicKind::Cin,
            backend: CinematicBackend::Cin(Box::new(playback)),
            elapsed_ms: 0.0,
            audio_cursor: 0,
            initial_cin_emitted: false,
            finished,
        })
    }

    /// Create a cinematic player from raw bytes and explicit kind.
    pub fn from_bytes(
        kind: CinematicKind,
        bytes: Vec<u8>,
        looping: bool,
        silent: bool,
    ) -> Result<Self, String> {
        match kind {
            CinematicKind::Roq => Self::from_roq(bytes, looping, silent),
            CinematicKind::Cin => Self::from_cin(bytes, looping, silent),
        }
    }

    /// Open a `.roq` or `.cin` file from disk based on its file extension.
    pub fn from_path(path: &Path, looping: bool, silent: bool) -> Result<Self, String> {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let kind = match ext.as_str() {
            "roq" => CinematicKind::Roq,
            "cin" => CinematicKind::Cin,
            other => return Err(format!("Unsupported cinematic extension .{other}")),
        };
        let bytes = fs::read(path)
            .map_err(|err| format!("Failed to read cinematic {}: {err}", path.display()))?;
        Self::from_bytes(kind, bytes, looping, silent)
    }

    pub fn kind(&self) -> CinematicKind {
        self.kind
    }

    /// Native playback frame rate (30 fps for RoQ by default, 14 fps for Quake II CIN).
    pub fn native_fps(&self) -> f32 {
        match &self.backend {
            CinematicBackend::Roq(roq) => roq.frame_rate().max(1) as f32,
            CinematicBackend::Cin(_) => 14.0,
        }
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Known frame dimensions `(width, height)`, if already decoded from the header.
    pub fn dimensions(&self) -> Option<(u32, u32)> {
        match &self.backend {
            CinematicBackend::Roq(roq) => roq.dimensions().map(|(w, h)| (w as u32, h as u32)),
            CinematicBackend::Cin(cin) => {
                let (w, h) = cin.dimensions();
                if w > 0 && h > 0 {
                    Some((w as u32, h as u32))
                } else {
                    None
                }
            }
        }
    }

    /// Rewind the cinematic back to frame 0.
    pub fn restart(&mut self) -> Result<(), String> {
        self.elapsed_ms = 0.0;
        self.finished = false;
        match &mut self.backend {
            CinematicBackend::Roq(roq) => {
                roq.reset(0.0)?;
                self.audio_cursor = roq.audio_events.len();
            }
            CinematicBackend::Cin(cin) => {
                cin.restart(0.0)?;
                self.audio_cursor = 0;
                self.initial_cin_emitted = false;
                self.finished = cin.presentation().is_none();
            }
        }
        Ok(())
    }

    /// Advance the cinematic clock by `dt_secs` and return an RGBA video frame
    /// (plus newly decoded PCM audio chunks) when a new frame becomes due.
    pub fn advance(&mut self, dt_secs: f64) -> Result<Option<CinematicVideoFrame>, String> {
        if self.finished {
            return Ok(None);
        }
        if dt_secs.is_finite() && dt_secs > 0.0 {
            self.elapsed_ms += dt_secs * 1000.0;
        }
        match &mut self.backend {
            CinematicBackend::Roq(roq) => {
                let tick = roq.run(self.elapsed_ms)?;
                let audio = drain_roq_audio(roq, &mut self.audio_cursor);
                match tick {
                    PlaybackTick::Frame { status, frame } => {
                        if status == RoqPlaybackState::Ended {
                            self.finished = true;
                        }
                        Ok(Some(CinematicVideoFrame {
                            width: frame.width as u32,
                            height: frame.height as u32,
                            rgba: frame.rgba,
                            frame_index: frame.index,
                            audio,
                        }))
                    }
                    PlaybackTick::Unchanged { status } => {
                        if status == RoqPlaybackState::Ended {
                            self.finished = true;
                        }
                        Ok(None)
                    }
                }
            }
            CinematicBackend::Cin(cin) => {
                if !self.initial_cin_emitted {
                    self.initial_cin_emitted = true;
                    let audio = drain_cin_audio(cin, &mut self.audio_cursor);
                    if let Some(frame) = cin.presentation() {
                        return Ok(Some(CinematicVideoFrame {
                            width: frame.width.max(0) as u32,
                            height: frame.height.max(0) as u32,
                            rgba: frame.rgba,
                            frame_index: frame.index,
                            audio,
                        }));
                    }
                    self.finished = true;
                    return Ok(None);
                }
                let tick = cin.run(self.elapsed_ms, true)?;
                let audio = drain_cin_audio(cin, &mut self.audio_cursor);
                if tick.status == CinPlaybackState::Ended {
                    self.finished = true;
                }
                if tick.changed {
                    if let Some(frame) = tick.frame {
                        return Ok(Some(CinematicVideoFrame {
                            width: frame.width.max(0) as u32,
                            height: frame.height.max(0) as u32,
                            rgba: frame.rgba,
                            frame_index: frame.index,
                            audio,
                        }));
                    }
                }
                Ok(None)
            }
        }
    }
}

fn drain_roq_audio(roq: &RoqPlayback, cursor: &mut usize) -> Vec<CinematicAudioChunk> {
    let mut chunks = Vec::new();
    while *cursor < roq.audio_events.len() {
        let ev = &roq.audio_events[*cursor];
        *cursor += 1;
        chunks.push(CinematicAudioChunk {
            samples: ev.samples.clone(),
            channels: ev.channels,
            sample_rate: 22050,
        });
    }
    chunks
}

fn drain_cin_audio(cin: &CinPlayback, cursor: &mut usize) -> Vec<CinematicAudioChunk> {
    let mut chunks = Vec::new();
    while *cursor < cin.audio_events.len() {
        let ev = &cin.audio_events[*cursor];
        *cursor += 1;
        let samples = match &ev.samples {
            CinSamples::Words(w) => w.clone(),
            CinSamples::Bytes(b) => b.iter().map(|&v| ((v as i16) - 128) * 256).collect(),
        };
        chunks.push(CinematicAudioChunk {
            samples,
            channels: ev.channels,
            sample_rate: ev.sample_rate,
        });
    }
    chunks
}

// ============================================================================
// Legacy Quake I `.sav` Save Compatibility
// ============================================================================

/// Classic Quake 1 `.sav` savegame representation (version 5 / KEX version 6).
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyQ1Save {
    pub version: u32,
    pub comment: String,
    pub spawn_parms: [f32; 16],
    pub skill: i32,
    pub mapname: String,
    pub time: f32,
    pub lightstyles: Vec<String>,
    pub globals: Vec<(String, String)>,
    pub edicts: Vec<Vec<(String, String)>>,
}

impl LegacyQ1Save {
    /// Construct a valid Quake 1 version 5 save with 16 zeroed spawn parms and 64 `"m"` lightstyles.
    pub fn new(
        mapname: impl Into<String>,
        comment: impl Into<String>,
        skill: i32,
        time: f32,
    ) -> Self {
        Self {
            version: 5,
            comment: comment.into(),
            spawn_parms: [0.0; 16],
            skill,
            mapname: mapname.into(),
            time,
            lightstyles: vec!["m".to_string(); 64],
            globals: Vec::new(),
            edicts: Vec::new(),
        }
    }
}

/// Parse a classic Quake 1 `.sav` text file (version 5 or KEX version 6).
pub fn parse_legacy_q1_sav(text: &str) -> Result<LegacyQ1Save, String> {
    let parsed = decode_q1_save(text.as_bytes()).map_err(|err| err.to_string())?;
    let version = match parsed.format {
        Q1SaveFormat::V5 => 5,
        Q1SaveFormat::V6 { .. } => 6,
    };
    let mut spawn_parms = [0.0f32; 16];
    for (slot, val) in spawn_parms.iter_mut().zip(parsed.spawn_parameters.iter()) {
        *slot = *val as f32;
    }
    let globals = parsed
        .globals
        .into_iter()
        .map(|p| (p.key, p.value))
        .collect();
    let edicts = parsed
        .entities
        .into_iter()
        .map(|ent| ent.into_iter().map(|p| (p.key, p.value)).collect())
        .collect();
    Ok(LegacyQ1Save {
        version,
        comment: parsed.comment,
        spawn_parms,
        skill: parsed.skill as i32,
        mapname: parsed.map,
        time: parsed.time as f32,
        lightstyles: parsed.light_styles,
        globals,
        edicts,
    })
}

/// Serialize a `LegacyQ1Save` into classic Quake 1 version 5 `.sav` text.
pub fn write_legacy_q1_sav(save: &LegacyQ1Save) -> String {
    let sanitized_comment = sanitize_sav_token(&save.comment, "Untitled");
    let sanitized_map = sanitize_sav_token(&save.mapname, "start");
    let mut light_styles = Vec::with_capacity(64);
    for i in 0..64 {
        let style = save
            .lightstyles
            .get(i)
            .map(|s| sanitize_sav_token(s, "m"))
            .unwrap_or_else(|| "m".to_string());
        light_styles.push(style);
    }
    let data = Q1SaveData {
        format: Q1SaveFormat::V5,
        comment: sanitized_comment,
        spawn_parameters: save
            .spawn_parms
            .iter()
            .map(|&v| if v.is_finite() { v as f64 } else { 0.0 })
            .collect(),
        skill: save.skill as i64,
        map: sanitized_map,
        time: if save.time.is_finite() {
            save.time as f64
        } else {
            0.0
        },
        light_styles,
        globals: save
            .globals
            .iter()
            .map(|(k, v)| QcTextPair {
                key: sanitize_sav_quoted(k),
                value: sanitize_sav_quoted(v),
            })
            .collect(),
        entities: save
            .edicts
            .iter()
            .map(|edict| {
                edict
                    .iter()
                    .map(|(k, v)| QcTextPair {
                        key: sanitize_sav_quoted(k),
                        value: sanitize_sav_quoted(v),
                    })
                    .collect()
            })
            .collect(),
        extension_text: String::new(),
    };
    match encode_q1_save(&data) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(_) => String::new(),
    }
}

fn sanitize_sav_token(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|&c| c != '\0' && c != '"')
        .map(|c| if c.is_whitespace() { '_' } else { c })
        .collect();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

fn sanitize_sav_quoted(raw: &str) -> String {
    raw.chars()
        .filter(|&c| c != '\0')
        .map(|c| if c == '"' { '\'' } else { c })
        .collect()
}

// ============================================================================
// Add-on / Mod Activation Registry (`addons.json`)
// ============================================================================

/// One registered mod or community add-on entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddonEntry {
    pub id: String,
    pub game: String,
    pub title: String,
    pub enabled: bool,
    pub load_order: usize,
    pub source_path: Option<String>,
}

/// Persistent registry of enabled add-ons/mods and their deterministic load order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddonStateStore {
    pub schema_version: u32,
    pub addons: Vec<AddonEntry>,
}

impl Default for AddonStateStore {
    fn default() -> Self {
        Self::new()
    }
}

impl AddonStateStore {
    pub fn new() -> Self {
        Self {
            schema_version: 1,
            addons: Vec::new(),
        }
    }

    pub fn path_in(user_data_dir: &Path) -> PathBuf {
        user_data_dir.join("addons.json")
    }

    /// Load add-on state from `<user_data_dir>/addons.json` (defaults to empty if missing).
    pub fn load(user_data_dir: &Path) -> Result<Self, String> {
        let path = Self::path_in(user_data_dir);
        if !path.exists() {
            return Ok(Self::new());
        }
        let text = fs::read_to_string(&path)
            .map_err(|err| format!("Failed to read {}: {err}", path.display()))?;
        let root: Value = serde_json::from_str(&text)
            .map_err(|err| format!("Malformed {}: {err}", path.display()))?;
        let schema_version = root
            .get("schema_version")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as u32;
        let mut addons = Vec::new();
        if let Some(arr) = root.get("addons").and_then(|v| v.as_array()) {
            for (idx, item) in arr.iter().enumerate() {
                let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
                    continue;
                };
                let game = item
                    .get("game")
                    .and_then(|v| v.as_str())
                    .unwrap_or("q1")
                    .to_string();
                let title = item
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id)
                    .to_string();
                let enabled = item
                    .get("enabled")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let load_order = item
                    .get("load_order")
                    .and_then(|v| v.as_u64())
                    .map(|n| n as usize)
                    .unwrap_or(idx);
                let source_path = item
                    .get("source_path")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                addons.push(AddonEntry {
                    id: id.to_string(),
                    game,
                    title,
                    enabled,
                    load_order,
                    source_path,
                });
            }
        }
        let mut store = Self {
            schema_version,
            addons,
        };
        store.normalize_order();
        Ok(store)
    }

    /// Atomically persist `<user_data_dir>/addons.json`.
    pub fn save(&self, user_data_dir: &Path) -> Result<(), String> {
        let path = Self::path_in(user_data_dir);
        let items: Vec<Value> = self
            .addons
            .iter()
            .map(|a| {
                json!({
                    "id": a.id,
                    "game": a.game,
                    "title": a.title,
                    "enabled": a.enabled,
                    "load_order": a.load_order,
                    "source_path": a.source_path,
                })
            })
            .collect();
        let doc = json!({
            "schema_version": self.schema_version,
            "addons": items,
        });
        let text = serde_json::to_string_pretty(&doc)
            .map_err(|err| format!("Failed to serialize addons.json: {err}"))?;
        atomic_write_bytes(&path, text.as_bytes())
    }

    /// Register or update an add-on entry while preserving existing enable/order state.
    pub fn register(
        &mut self,
        id: impl Into<String>,
        game: impl Into<String>,
        title: impl Into<String>,
        source_path: Option<String>,
    ) {
        let id = id.into();
        let game = game.into();
        let title = title.into();
        if let Some(existing) = self.addons.iter_mut().find(|a| a.id == id) {
            existing.game = game;
            existing.title = title;
            existing.source_path = source_path;
        } else {
            let load_order = self.addons.len();
            self.addons.push(AddonEntry {
                id,
                game,
                title,
                enabled: false,
                load_order,
                source_path,
            });
        }
    }

    /// Enable or disable a registered add-on by `id`.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> bool {
        if let Some(entry) = self.addons.iter_mut().find(|a| a.id == id) {
            entry.enabled = enabled;
            true
        } else {
            false
        }
    }

    /// Reposition an add-on to `new_index` in the load order and renormalize indices.
    pub fn set_load_order(&mut self, id: &str, new_index: usize) -> bool {
        let Some(pos) = self.addons.iter().position(|a| a.id == id) else {
            return false;
        };
        let entry = self.addons.remove(pos);
        let clamped = new_index.min(self.addons.len());
        self.addons.insert(clamped, entry);
        for (i, item) in self.addons.iter_mut().enumerate() {
            item.load_order = i;
        }
        true
    }

    pub fn move_up(&mut self, id: &str) -> bool {
        let Some(pos) = self.addons.iter().position(|a| a.id == id) else {
            return false;
        };
        if pos == 0 {
            return false;
        }
        self.set_load_order(id, pos - 1)
    }

    pub fn move_down(&mut self, id: &str) -> bool {
        let Some(pos) = self.addons.iter().position(|a| a.id == id) else {
            return false;
        };
        if pos + 1 >= self.addons.len() {
            return false;
        }
        self.set_load_order(id, pos + 1)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.addons.len();
        self.addons.retain(|a| a.id != id);
        if self.addons.len() != before {
            for (i, item) in self.addons.iter_mut().enumerate() {
                item.load_order = i;
            }
            true
        } else {
            false
        }
    }

    /// Return all enabled add-ons sorted by `load_order`, optionally filtered by `game`.
    pub fn enabled_in_order(&self, game: Option<&str>) -> Vec<&AddonEntry> {
        let mut list: Vec<&AddonEntry> = self
            .addons
            .iter()
            .filter(|a| a.enabled && game.is_none_or(|g| a.game.eq_ignore_ascii_case(g)))
            .collect();
        list.sort_by_key(|a| a.load_order);
        list
    }

    fn normalize_order(&mut self) {
        self.addons.sort_by_key(|a| a.load_order);
        for (i, item) in self.addons.iter_mut().enumerate() {
            item.load_order = i;
        }
    }
}

// ============================================================================
// Arena Progression & Achievements Persistence (`arena_profile.json`)
// ============================================================================

/// Classic Quake III Arena awards/medals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArenaMedals {
    pub excellent: u32,
    pub impressive: u32,
    pub humiliation: u32,
    pub accuracy: u32,
    pub perfect: u32,
}

/// Per-map completion record and best stats.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArenaMapRecord {
    pub map: String,
    pub best_skill: u32,
    pub wins: u32,
    pub best_frags: u32,
    pub best_time_secs: Option<f32>,
    pub medals: ArenaMedals,
}

/// Unlocked cross-game achievement metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AchievementRecord {
    pub id: String,
    pub title: String,
    pub unlocked_at_epoch_secs: u64,
}

/// Persistent Q3 Arena tier progression, medals, career stats, and cross-game achievements.
#[derive(Clone, Debug, PartialEq)]
pub struct ArenaProfile {
    pub schema_version: u32,
    pub player_name: String,
    pub unlocked_tier: u32,
    pub map_completions: BTreeMap<String, ArenaMapRecord>,
    pub medals: ArenaMedals,
    pub total_frags: u64,
    pub total_deaths: u64,
    pub total_captures: u64,
    pub horde_best_wave: u32,
    pub achievements: BTreeMap<String, AchievementRecord>,
}

impl Default for ArenaProfile {
    fn default() -> Self {
        Self::new("Player")
    }
}

impl ArenaProfile {
    pub fn new(player_name: impl Into<String>) -> Self {
        Self {
            schema_version: 1,
            player_name: player_name.into(),
            unlocked_tier: 0,
            map_completions: BTreeMap::new(),
            medals: ArenaMedals::default(),
            total_frags: 0,
            total_deaths: 0,
            total_captures: 0,
            horde_best_wave: 0,
            achievements: BTreeMap::new(),
        }
    }

    pub fn path_in(user_data_dir: &Path) -> PathBuf {
        user_data_dir.join("arena_profile.json")
    }

    /// Load `<user_data_dir>/arena_profile.json` (returns default profile if missing).
    pub fn load(user_data_dir: &Path) -> Result<Self, String> {
        let path = Self::path_in(user_data_dir);
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(&path)
            .map_err(|err| format!("Failed to read {}: {err}", path.display()))?;
        let root: Value = serde_json::from_str(&text)
            .map_err(|err| format!("Malformed {}: {err}", path.display()))?;
        let mut profile = Self::new(
            root.get("player_name")
                .and_then(|v| v.as_str())
                .unwrap_or("Player"),
        );
        profile.schema_version = root
            .get("schema_version")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as u32;
        profile.unlocked_tier = root
            .get("unlocked_tier")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        profile.total_frags = root
            .get("total_frags")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        profile.total_deaths = root
            .get("total_deaths")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        profile.total_captures = root
            .get("total_captures")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        profile.horde_best_wave = root
            .get("horde_best_wave")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        if let Some(m) = root.get("medals") {
            profile.medals = parse_medals(m);
        }
        if let Some(maps) = root.get("map_completions").and_then(|v| v.as_object()) {
            for (map_key, val) in maps {
                let record = ArenaMapRecord {
                    map: val
                        .get("map")
                        .and_then(|v| v.as_str())
                        .unwrap_or(map_key)
                        .to_string(),
                    best_skill: val.get("best_skill").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                    wins: val.get("wins").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                    best_frags: val.get("best_frags").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                    best_time_secs: val
                        .get("best_time_secs")
                        .and_then(|v| v.as_f64())
                        .map(|n| n as f32),
                    medals: val.get("medals").map(parse_medals).unwrap_or_default(),
                };
                profile.map_completions.insert(map_key.clone(), record);
            }
        }
        if let Some(achs) = root.get("achievements").and_then(|v| v.as_object()) {
            for (ach_id, val) in achs {
                let title = val
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or(ach_id)
                    .to_string();
                let unlocked_at_epoch_secs = val
                    .get("unlocked_at_epoch_secs")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                profile.achievements.insert(
                    ach_id.clone(),
                    AchievementRecord {
                        id: ach_id.clone(),
                        title,
                        unlocked_at_epoch_secs,
                    },
                );
            }
        }
        Ok(profile)
    }

    /// Atomically persist `<user_data_dir>/arena_profile.json`.
    pub fn save(&self, user_data_dir: &Path) -> Result<(), String> {
        let path = Self::path_in(user_data_dir);
        let mut map_obj = serde_json::Map::new();
        for (k, rec) in &self.map_completions {
            map_obj.insert(
                k.clone(),
                json!({
                    "map": rec.map,
                    "best_skill": rec.best_skill,
                    "wins": rec.wins,
                    "best_frags": rec.best_frags,
                    "best_time_secs": rec.best_time_secs,
                    "medals": medals_json(&rec.medals),
                }),
            );
        }
        let mut ach_obj = serde_json::Map::new();
        for (k, ach) in &self.achievements {
            ach_obj.insert(
                k.clone(),
                json!({
                    "id": ach.id,
                    "title": ach.title,
                    "unlocked_at_epoch_secs": ach.unlocked_at_epoch_secs,
                }),
            );
        }
        let doc = json!({
            "schema_version": self.schema_version,
            "player_name": self.player_name,
            "unlocked_tier": self.unlocked_tier,
            "map_completions": map_obj,
            "medals": medals_json(&self.medals),
            "total_frags": self.total_frags,
            "total_deaths": self.total_deaths,
            "total_captures": self.total_captures,
            "horde_best_wave": self.horde_best_wave,
            "achievements": ach_obj,
        });
        let text = serde_json::to_string_pretty(&doc)
            .map_err(|err| format!("Failed to serialize arena_profile.json: {err}"))?;
        atomic_write_bytes(&path, text.as_bytes())
    }

    /// Record a frag and award applicable Q3 Arena medals and milestone achievements.
    pub fn record_kill(
        &mut self,
        weapon: &str,
        gauntlet_humiliation: bool,
        rail_streak: bool,
        rapid_double: bool,
    ) {
        self.total_frags = self.total_frags.saturating_add(1);
        if self.total_frags == 1 {
            self.unlock_achievement("first_blood", "First Blood");
        }
        if self.total_frags >= 100 {
            self.unlock_achievement("centurion", "Centurion (100 Frags)");
        }
        let is_gauntlet = gauntlet_humiliation
            || weapon.eq_ignore_ascii_case("gauntlet")
            || weapon.eq_ignore_ascii_case("axe");
        if is_gauntlet {
            self.medals.humiliation = self.medals.humiliation.saturating_add(1);
            self.unlock_achievement("humiliation", "Humiliation!");
        }
        if rail_streak {
            self.medals.impressive = self.medals.impressive.saturating_add(1);
            self.unlock_achievement("impressive", "Impressive!");
        }
        if rapid_double {
            self.medals.excellent = self.medals.excellent.saturating_add(1);
            self.unlock_achievement("excellent", "Excellent!");
        }
    }

    /// Record a player death.
    pub fn record_death(&mut self) {
        self.total_deaths = self.total_deaths.saturating_add(1);
    }

    /// Record a CTF flag capture.
    pub fn record_capture(&mut self) {
        self.total_captures = self.total_captures.saturating_add(1);
        if self.total_captures == 1 {
            self.unlock_achievement("first_capture", "Flag Runner");
        }
    }

    /// Update best Horde wave reached.
    pub fn record_horde_wave(&mut self, wave: u32) {
        if wave > self.horde_best_wave {
            self.horde_best_wave = wave;
        }
        if wave >= 5 {
            self.unlock_achievement("horde_survivor", "Horde Survivor (Wave 5)");
        }
        if wave >= 10 {
            self.unlock_achievement("horde_champion", "Horde Champion (Wave 10)");
        }
    }

    /// Record a map victory, update tier unlocks, per-map medals, and achievements.
    #[allow(clippy::too_many_arguments)]
    pub fn record_map_win(
        &mut self,
        map: &str,
        tier: u32,
        skill: u32,
        frags: u32,
        deaths: u32,
        accuracy_pct: f32,
        elapsed_secs: f32,
    ) {
        let key = map.to_ascii_lowercase();
        let entry = self
            .map_completions
            .entry(key.clone())
            .or_insert_with(|| ArenaMapRecord {
                map: map.to_string(),
                ..ArenaMapRecord::default()
            });
        entry.wins = entry.wins.saturating_add(1);
        entry.best_skill = entry.best_skill.max(skill);
        entry.best_frags = entry.best_frags.max(frags);
        if elapsed_secs.is_finite() && elapsed_secs > 0.0 {
            entry.best_time_secs = Some(match entry.best_time_secs {
                Some(prev) => prev.min(elapsed_secs),
                None => elapsed_secs,
            });
        }
        if deaths == 0 {
            entry.medals.perfect = entry.medals.perfect.saturating_add(1);
            self.medals.perfect = self.medals.perfect.saturating_add(1);
        }
        if accuracy_pct.is_finite() && accuracy_pct >= 50.0 {
            entry.medals.accuracy = entry.medals.accuracy.saturating_add(1);
            self.medals.accuracy = self.medals.accuracy.saturating_add(1);
        }
        if tier >= self.unlocked_tier {
            self.unlocked_tier = (tier + 1).min(7);
        }
        if deaths == 0 {
            self.unlock_achievement("flawless_victory", "Perfect Match");
        }
        if accuracy_pct.is_finite() && accuracy_pct >= 50.0 {
            self.unlock_achievement("sharpshooter", "Accuracy Award");
        }
        if tier >= 7 {
            self.unlock_achievement("arena_eternal_champion", "Arena Eternal Champion");
        }
    }

    /// Unlock an achievement by `id`; returns `true` if newly unlocked.
    pub fn unlock_achievement(&mut self, id: &str, title: &str) -> bool {
        if self.achievements.contains_key(id) {
            return false;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.achievements.insert(
            id.to_string(),
            AchievementRecord {
                id: id.to_string(),
                title: title.to_string(),
                unlocked_at_epoch_secs: now,
            },
        );
        true
    }

    pub fn has_achievement(&self, id: &str) -> bool {
        self.achievements.contains_key(id)
    }
}

fn parse_medals(val: &Value) -> ArenaMedals {
    ArenaMedals {
        excellent: val.get("excellent").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        impressive: val.get("impressive").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        humiliation: val.get("humiliation").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        accuracy: val.get("accuracy").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        perfect: val.get("perfect").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
    }
}

fn medals_json(m: &ArenaMedals) -> Value {
    json!({
        "excellent": m.excellent,
        "impressive": m.impressive,
        "humiliation": m.humiliation,
        "accuracy": m.accuracy,
        "perfect": m.perfect,
    })
}

fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("Failed to create dir {}: {err}", parent.display()))?;
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let tmp = path.with_file_name(format!(".{file_name}.tmp.{pid}.{nanos}"));
    fs::write(&tmp, bytes)
        .map_err(|err| format!("Failed to write temp file {}: {err}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        format!("Failed to rename temp file to {}: {err}", path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "quake_anthology_dp_{tag}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn demo_record_and_playback_roundtrip_all_formats() {
        for format in [DemoFormat::Q1Dem, DemoFormat::Q2Dm2, DemoFormat::Q3Dm68] {
            let mut recorder = DemoRecorder::new(format, 2);
            let kf0 = DemoKeyframe {
                time_secs: 0.0,
                origin: [10.0, 20.0, 30.0],
                angles: [0.0, 45.0, 0.0],
                weapon_slot: 2,
                health: 100,
                armor: 50,
                map_name: "maps/e1m1.bsp".to_string(),
            };
            let kf1 = DemoKeyframe {
                time_secs: 1.0,
                origin: [110.0, 220.0, 30.0],
                angles: [10.0, 135.0, 0.0],
                weapon_slot: 5,
                health: 85,
                armor: 25,
                map_name: "maps/e1m1.bsp".to_string(),
            };
            recorder.record_keyframe(&kf0);
            recorder.record_keyframe(&kf1);
            assert_eq!(recorder.frame_count(), 2);

            let bytes = recorder.finish_bytes().expect("finish demo bytes");
            match format {
                DemoFormat::Q1Dem => assert!(bytes.starts_with(b"2\n")),
                DemoFormat::Q2Dm2 => assert!(bytes.ends_with(&[0xff, 0xff, 0xff, 0xff])),
                DemoFormat::Q3Dm68 => assert!(bytes.ends_with(&[0xff; 8])),
            }

            let mut player = DemoPlayer::from_bytes(format, &bytes).expect("decode demo");
            assert_eq!(player.frames().len(), 2);
            if format == DemoFormat::Q1Dem {
                assert_eq!(player.cd_track(), 2);
            }

            // Advance halfway to verify smooth camera interpolation between kf0 and kf1.
            let _ = player.advance(0.5);
            let cam = player.sample_camera().expect("camera sample");
            assert!((cam.origin[0] - 60.0).abs() < 0.01);
            assert!((cam.origin[1] - 120.0).abs() < 0.01);
            assert!((cam.angles[1] - 90.0).abs() < 0.01);
            assert_eq!(cam.map_name, "maps/e1m1.bsp");

            // Advance to end.
            let _ = player.advance(0.6);
            assert!(player.is_finished());
            assert_eq!(player.current_index(), 1);
        }
    }

    #[test]
    fn legacy_q1_sav_parse_and_write_roundtrip() {
        let mut save = LegacyQ1Save::new("e1m2", "Castle of the Damned", 2, 142.5);
        save.spawn_parms[0] = 100.0;
        save.spawn_parms[1] = 75.0;
        save.spawn_parms[7] = 15.0;
        save.lightstyles[0] = "m".to_string();
        save.lightstyles[1] = "mmnmmommommnonmmonqnmmo".to_string();
        save.globals.push(("time".into(), "142.5".into()));
        save.globals.push(("mapname".into(), "e1m2".into()));
        save.edicts.push(vec![
            ("classname".into(), "worldspawn".into()),
            ("message".into(), "Castle of the Damned".into()),
        ]);
        save.edicts.push(vec![
            ("classname".into(), "player".into()),
            ("origin".into(), "128 -64 32".into()),
            ("health".into(), "100".into()),
        ]);

        let text = write_legacy_q1_sav(&save);
        assert!(text.starts_with("5\nCastle_of_the_Damned\n"));

        let parsed = parse_legacy_q1_sav(&text).expect("parse written legacy sav");
        assert_eq!(parsed.version, 5);
        assert_eq!(parsed.comment, "Castle_of_the_Damned");
        assert_eq!(parsed.skill, 2);
        assert_eq!(parsed.mapname, "e1m2");
        assert!((parsed.time - 142.5).abs() < 1e-3);
        assert!((parsed.spawn_parms[0] - 100.0).abs() < 1e-3);
        assert!((parsed.spawn_parms[1] - 75.0).abs() < 1e-3);
        assert_eq!(parsed.lightstyles.len(), 64);
        assert_eq!(parsed.lightstyles[1], "mmnmmommommnonmmonqnmmo");
        assert_eq!(parsed.globals.len(), 2);
        assert_eq!(parsed.edicts.len(), 2);
        assert_eq!(parsed.edicts[1][0], ("classname".into(), "player".into()));
    }

    #[test]
    fn addon_state_store_persistence_and_load_order() {
        let dir = temp_test_dir("addons");
        let mut store = AddonStateStore::new();
        store.register("ad", "q1", "Arcane Dimensions", Some("/mods/ad".into()));
        store.register("copper", "q1", "Copper", Some("/mods/copper".into()));
        store.register("osp", "q3", "OSP Tourney", None);
        assert!(store.set_enabled("ad", true));
        assert!(store.set_enabled("copper", true));
        assert!(store.set_enabled("osp", true));
        assert!(store.move_up("copper"));
        store.save(&dir).expect("save addons.json");

        let reloaded = AddonStateStore::load(&dir).expect("reload addons.json");
        assert_eq!(reloaded, store);
        let q1_enabled: Vec<&str> = reloaded
            .enabled_in_order(Some("q1"))
            .into_iter()
            .map(|a| a.id.as_str())
            .collect();
        assert_eq!(q1_enabled, vec!["copper", "ad"]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn arena_profile_progression_medals_and_achievements_persistence() {
        let dir = temp_test_dir("arena");
        let mut profile = ArenaProfile::new("Ranger");
        profile.record_kill("gauntlet", true, false, false);
        profile.record_kill("railgun", false, true, true);
        profile.record_capture();
        profile.record_horde_wave(7);
        profile.record_map_win("q3dm1", 0, 4, 20, 0, 58.0, 115.2);
        assert_eq!(profile.unlocked_tier, 1);
        assert_eq!(profile.total_frags, 2);
        assert_eq!(profile.total_captures, 1);
        assert_eq!(profile.horde_best_wave, 7);
        assert_eq!(profile.medals.humiliation, 1);
        assert_eq!(profile.medals.impressive, 1);
        assert_eq!(profile.medals.excellent, 1);
        assert_eq!(profile.medals.perfect, 1);
        assert_eq!(profile.medals.accuracy, 1);
        assert!(profile.has_achievement("first_blood"));
        assert!(profile.has_achievement("humiliation"));
        assert!(profile.has_achievement("flawless_victory"));
        assert!(profile.has_achievement("horde_survivor"));
        assert!(profile.unlock_achievement("slipgate_master", "Slipgate Master"));
        assert!(!profile.unlock_achievement("slipgate_master", "Slipgate Master"));

        profile.save(&dir).expect("save arena_profile.json");
        let loaded = ArenaProfile::load(&dir).expect("load arena_profile.json");
        assert_eq!(loaded, profile);

        let _ = fs::remove_dir_all(&dir);
    }

    fn synthetic_cin_bytes() -> Vec<u8> {
        let width: i32 = 4;
        let height: i32 = 4;
        let sample_rate: i32 = 11025;
        let sample_bytes: i32 = 2;
        let channels: i32 = 1;
        let mut data = Vec::new();
        for v in [width, height, sample_rate, sample_bytes, channels] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        // 65536 Huffman counts: symbols 1 and 2 active in every context -> 1 bit per pixel.
        let mut counts = vec![0u8; 65536];
        for ctx in 0..256 {
            counts[ctx * 256 + 1] = 1;
            counts[ctx * 256 + 2] = 1;
        }
        data.extend_from_slice(&counts);

        // Two frames followed by end command (2).
        for frame_idx in 0..2i64 {
            data.extend_from_slice(&0i32.to_le_bytes()); // not end
            data.extend_from_slice(&1i32.to_le_bytes()); // palette update
            let mut palette = vec![0u8; 768];
            palette[3] = if frame_idx == 0 { 200 } else { 50 };
            palette[4] = 100;
            palette[5] = 25;
            data.extend_from_slice(&palette);

            // Compressed frame: 4-byte pixel count (16) + 2 bytes of zero bits (16 pixels of symbol 1).
            let comp_size: i32 = 6;
            data.extend_from_slice(&comp_size.to_le_bytes());
            data.extend_from_slice(&(width * height).to_le_bytes());
            data.extend_from_slice(&[0u8, 0u8]);

            let start = (frame_idx * sample_rate as i64) / 14;
            let end = ((frame_idx + 1) * sample_rate as i64) / 14;
            let audio_samples = (end - start) as usize;
            for i in 0..audio_samples {
                let sample = ((i as i16) % 64) * 16;
                data.extend_from_slice(&sample.to_le_bytes());
            }
        }
        data.extend_from_slice(&2i32.to_le_bytes()); // end
        data
    }

    #[test]
    fn cinematic_player_decodes_cin_frames_and_audio() {
        let bytes = synthetic_cin_bytes();
        let mut player = CinematicPlayer::from_cin(bytes, false, false).expect("open cin");
        assert_eq!(player.kind(), CinematicKind::Cin);
        assert_eq!(player.native_fps(), 14.0);
        assert_eq!(player.dimensions(), Some((4, 4)));

        let f0 = player
            .advance(0.0)
            .expect("frame 0")
            .expect("expected initial cin frame");
        assert_eq!(f0.width, 4);
        assert_eq!(f0.height, 4);
        assert_eq!(f0.rgba.len(), 4 * 4 * 4);
        assert_eq!(f0.rgba[0], 200);
        assert_eq!(f0.rgba[3], 255);
        assert!(!f0.audio.is_empty());
        assert_eq!(f0.audio[0].sample_rate, 11025);
    }

    #[test]
    fn cinematic_player_rejects_invalid_roq_header() {
        let err = CinematicPlayer::from_roq(vec![0u8; 16], false, true)
            .err()
            .expect("invalid roq should fail");
        assert!(err.contains("Invalid RoQ magic") || err.contains("RoQ"));
    }
}
