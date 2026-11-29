// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified audio engine (port of `src/audio/engine.ts`).
//!
//! The engine owns one [`AudioMixer`] voice core per listener seat plus
//! acoustic state (reverb, underwater, environment) and orchestrates actor
//! entity allocation, loops, streams, music and the final PCM summation.
//!
//! The SDL output device (`platform/audio.ts`) is host-shaped; the device
//! members `open_device`, `select_output`, `detach_output`, `pump`,
//! `prepare_output_transfer` and `output_device_names` operate over the
//! [`AudioDevice`] seam. [`BufferedAudioDevice`] implements that seam
//! in-memory (mirroring the buffered `SdlAudioDevice`), so frame
//! submission executes live without SDL.
//!
//! [`UnifiedAudioEngine`] is the live frame driver over this core plus
//! a [`SoundBank`](crate::sound_bank::SoundBank): bank-resolved
//! play/loop/static/music requests and whole-frame execution
//! (`begin_frame` → requests → `run_frame`/`submit_frame`), mirroring
//! how `ApplicationAudio` drives the pair in `app/bootstrap/audio.ts`.
//!
//! Divergences from TS worth noting:
//! - Start voice events carry [`PcmSound`] instead of `SoundAsset`: the
//!   mixer port does not retain asset identities in voices, only PCM.
//! - Voice ids are assigned engine-wide on first observation (TS assigns
//!   them in the mixer via the engine-owned counter). Sequences match;
//!   ids appear at Start-event time rather than allocation time, which is
//!   the same observable order.
//! - `attach_music` always closes a prior player for the same lane: by
//!   value, the caller cannot re-attach the identical instance, so the TS
//!   reference-inequality no-op case is unobservable.
//! - `prepare_output_transfer` transfers immediately after validation
//!   (TS defers via a returned closure); the observable state transition
//!   is identical when the closure is invoked.

use crate::environments::{AudioTraceQuery, EnvironmentReverb, ReverbEnvironment};
use crate::mixer::{AudioMixer, SourceLoopEntry, VoiceOrigin};
use crate::music::{BoxStream, MusicPlayer, MusicVolumeMode};
use crate::output::{
    audio_output_format, encode_output_pcm, resample_queued_pcm, AudioOutputFormat, EncodedPcm,
    DEFAULT_AUDIO_OUTPUT_FORMAT,
};
use crate::reverb::{StereoReverb, UnderwaterFilter};
use crate::sound_bank::{open_music, ContentId, SoundBank};
use crate::streams::{RawAudioStream, SaveError, StreamPcm, StreamSamples};
use crate::types::{source_sound_channel, SoundFamily, Vec3f64};
use crate::wav::PcmSound;
use quake_contracts::identity::{ActorId, ProviderId, SeatId};
use quake_contracts::math::{Axis, Vec3};
use quake_foundation::BoundedQueue;
use quake_foundation::IdIndex;
use quake_foundation::StampSet;
use quake_foundation::StringTable;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// `SdlAudioDevice.state` in `platform/audio.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioDeviceState {
    Paused,
    Playing,
    Closed,
}

impl AudioDeviceState {
    pub fn as_str(&self) -> &'static str {
        match self {
            AudioDeviceState::Paused => "paused",
            AudioDeviceState::Playing => "playing",
            AudioDeviceState::Closed => "closed",
        }
    }
}

/// Host seam for `SdlAudioDevice` (`platform/audio.ts`). The buffered
/// `quake-platform::sdl::SdlAudioDevice` implements it; tests use fakes.
pub trait AudioDevice {
    fn queued_frames(&self) -> Result<i64, String>;
    fn playback_frames(&self) -> Result<i64, String>;
    fn queue(&mut self, pcm: &EncodedPcm) -> Result<(), String>;
    fn clear(&mut self) -> Result<(), String>;
    fn pause(&mut self) -> Result<(), String>;
    fn resume(&mut self) -> Result<(), String>;
    fn state(&self) -> AudioDeviceState;
    fn device_name(&self) -> Option<String>;
    fn sample_rate(&self) -> i64;
    fn channels(&self) -> u16;
    fn sample_bits(&self) -> u16;
    fn buffer_frames(&self) -> i64;
    fn max_queued_frames(&self) -> i64;
    fn removed(&self) -> Result<bool, String>;
    fn close(&mut self) -> Result<(), String>;
}

/// `SdlAudioUnavailableError` vs plain `Error` in `platform/audio.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum AudioDeviceError {
    Unavailable(String),
    Invalid(String),
}

impl std::fmt::Display for AudioDeviceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AudioDeviceError::Unavailable(m) => write!(f, "{}", m),
            AudioDeviceError::Invalid(m) => write!(f, "{}", m),
        }
    }
}

impl std::error::Error for AudioDeviceError {}

impl AudioDeviceError {
    pub fn is_unavailable(&self) -> bool {
        matches!(self, AudioDeviceError::Unavailable(_))
    }
}

/// Options for opening a device (platform `SdlAudioOptions` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct AudioDeviceOptions {
    pub device_name: Option<String>,
    pub buffer_frames: Option<i64>,
}

/// Factory for the platform seam (the TS `SdlAudioDevice.open` static).
pub trait AudioDeviceFactory {
    fn open(
        &mut self,
        options: AudioDeviceOptions,
        format: AudioOutputFormat,
    ) -> Result<Box<dyn AudioDevice>, AudioDeviceError>;
    fn output_device_names(&self) -> Vec<String>;
}

/// In-memory [`AudioDevice`] for hosts without SDL: a byte queue with
/// the buffered `SdlAudioDevice` semantics (`platform/audio.ts`):
/// exact queued-frame accounting, a two-second queue cap, and a
/// logical playback clock that advances while playing (including
/// empty-queue silence). Hosts drain the queue through
/// [`BufferedAudioDevice::take_queued`] as their sink consumes it.
pub struct BufferedAudioDevice {
    queue: VecDeque<u8>,
    sample_rate: i64,
    channels: u16,
    sample_bits: u16,
    device_name: Option<String>,
    buffer_frames: i64,
    max_queued_frames: i64,
    closed: bool,
    removed: bool,
    elapsed_playing: Duration,
    playing_since: Option<Instant>,
}

impl BufferedAudioDevice {
    /// Open a buffered device (`SdlAudioDevice.open` defaults:
    /// `buffer_frames` falls back to 1024 and must lie in 1..=32768).
    pub fn new(
        options: AudioDeviceOptions,
        format: AudioOutputFormat,
    ) -> Result<Self, AudioDeviceError> {
        let format = audio_output_format(
            format.sample_rate,
            i64::from(format.channels),
            i64::from(format.sample_bits),
        )
        .map_err(AudioDeviceError::Invalid)?;
        if let Some(name) = &options.device_name {
            if name.is_empty() || name.contains('\0') {
                return Err(AudioDeviceError::Invalid(
                    "Audio device name must be nonempty and contain no NUL".to_string(),
                ));
            }
        }
        let buffer_frames = options.buffer_frames.unwrap_or(1024);
        if !(1..=32768).contains(&buffer_frames) {
            return Err(AudioDeviceError::Invalid(
                "Audio buffer frames must be an integer in 1..32768".to_string(),
            ));
        }
        Ok(Self {
            queue: VecDeque::new(),
            sample_rate: format.sample_rate,
            channels: format.channels,
            sample_bits: format.sample_bits,
            device_name: options.device_name,
            buffer_frames,
            max_queued_frames: format.sample_rate * 2,
            closed: false,
            removed: false,
            elapsed_playing: Duration::ZERO,
            playing_since: None,
        })
    }

    fn opened(&self) -> Result<(), String> {
        if self.closed {
            return Err("Audio device is closed".to_string());
        }
        Ok(())
    }

    fn frame_bytes(&self) -> usize {
        usize::from(self.channels) * (usize::from(self.sample_bits) / 8)
    }

    fn playing_duration(&self) -> Duration {
        match self.playing_since {
            None => self.elapsed_playing,
            Some(started) => self.elapsed_playing + started.elapsed(),
        }
    }

    /// Mark the (named) output as no longer enumerated, mirroring
    /// SDL's device-removed event; `pump` then detaches.
    pub fn set_removed(&mut self, removed: bool) {
        self.removed = removed;
    }

    /// Drain up to `frames` queued frames as raw device bytes, as a
    /// host sink consuming the queue would.
    pub fn take_queued(&mut self, frames: i64) -> Vec<u8> {
        let wanted = (frames.max(0) as usize) * self.frame_bytes();
        let count = wanted.min(self.queue.len());
        self.queue.drain(..count).collect()
    }

    /// Bytes currently queued.
    pub fn queued_bytes(&self) -> usize {
        self.queue.len()
    }
}

impl AudioDevice for BufferedAudioDevice {
    fn queued_frames(&self) -> Result<i64, String> {
        self.opened()?;
        let frame_bytes = self.frame_bytes();
        if frame_bytes == 0 || !self.queue.len().is_multiple_of(frame_bytes) {
            return Err("Queued audio size is not frame aligned".to_string());
        }
        Ok((self.queue.len() / frame_bytes) as i64)
    }

    fn playback_frames(&self) -> Result<i64, String> {
        self.opened()?;
        let nanos = self.playing_duration().as_nanos();
        let frames = nanos * self.sample_rate as u128 / 1_000_000_000u128;
        if frames > i64::MAX as u128 {
            return Err("Playback clock exceeds safe frame positions".to_string());
        }
        Ok(frames as i64)
    }

    fn queue(&mut self, pcm: &EncodedPcm) -> Result<(), String> {
        self.opened()?;
        let bytes: Vec<u8> = match (pcm, self.sample_bits) {
            (EncodedPcm::I16(samples), 16) => {
                let mut bytes = Vec::with_capacity(samples.len() * 2);
                for sample in samples {
                    bytes.extend_from_slice(&sample.to_le_bytes());
                }
                bytes
            }
            (EncodedPcm::U8(samples), 8) => samples.clone(),
            _ => return Err("Audio samples do not match the device format".to_string()),
        };
        let frame_bytes = self.frame_bytes();
        if frame_bytes == 0 || !bytes.len().is_multiple_of(frame_bytes) {
            return Err("Audio sample count is not channel aligned".to_string());
        }
        let frames = (bytes.len() / frame_bytes) as i64;
        if self.queued_frames()? + frames > self.max_queued_frames {
            return Err("Audio queue exceeds the two-second limit".to_string());
        }
        self.queue.extend(bytes);
        Ok(())
    }

    fn clear(&mut self) -> Result<(), String> {
        self.opened()?;
        self.queue.clear();
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        self.opened()?;
        if self.playing_since.is_some() {
            self.elapsed_playing = self.playing_duration();
            self.playing_since = None;
        }
        Ok(())
    }

    fn resume(&mut self) -> Result<(), String> {
        self.opened()?;
        if self.playing_since.is_none() {
            self.playing_since = Some(Instant::now());
        }
        Ok(())
    }

    fn state(&self) -> AudioDeviceState {
        if self.closed {
            AudioDeviceState::Closed
        } else if self.playing_since.is_none() {
            AudioDeviceState::Paused
        } else {
            AudioDeviceState::Playing
        }
    }

    fn device_name(&self) -> Option<String> {
        self.device_name.clone()
    }

    fn sample_rate(&self) -> i64 {
        self.sample_rate
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn sample_bits(&self) -> u16 {
        self.sample_bits
    }

    fn buffer_frames(&self) -> i64 {
        self.buffer_frames
    }

    fn max_queued_frames(&self) -> i64 {
        self.max_queued_frames
    }

    fn removed(&self) -> Result<bool, String> {
        self.opened()?;
        Ok(self.device_name.is_some() && self.removed)
    }

    fn close(&mut self) -> Result<(), String> {
        self.closed = true;
        self.playing_since = None;
        self.queue.clear();
        Ok(())
    }
}

/// Factory opening [`BufferedAudioDevice`]s: the no-SDL live output
/// path. `device_names` is the enumerated set hosts may select from;
/// opening an unknown name fails unavailable, like the SDL backend.
#[derive(Clone, Debug, Default)]
pub struct BufferedAudioDeviceFactory {
    pub device_names: Vec<String>,
}

impl AudioDeviceFactory for BufferedAudioDeviceFactory {
    fn open(
        &mut self,
        options: AudioDeviceOptions,
        format: AudioOutputFormat,
    ) -> Result<Box<dyn AudioDevice>, AudioDeviceError> {
        if let Some(name) = &options.device_name {
            if !self.device_names.iter().any(|known| known == name) {
                return Err(AudioDeviceError::Unavailable(format!(
                    "Audio output device not found: {name}"
                )));
            }
        }
        Ok(Box::new(BufferedAudioDevice::new(options, format)?))
    }

    fn output_device_names(&self) -> Vec<String> {
        self.device_names.clone()
    }
}

/// `AudioAudience` in `audio/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum AudioAudience {
    World,
    Seat(SeatId),
}

/// `AudioListener` in `audio/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioListener {
    pub seat: SeatId,
    pub actor: Option<ActorId>,
    pub origin: Vec3,
    pub axis: Axis,
    pub gain: f64,
    pub underwater: bool,
}

/// `SoundAsset` in `audio/types.ts` (only `name` and `pcm` reach the
/// mixer; `reference`/`resource` are provider identities the engine never
/// reads).
#[derive(Clone, Debug, PartialEq)]
pub struct SoundAsset {
    pub name: String,
    pub pcm: PcmSound,
}

/// `SoundOrigin` in `audio/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundOrigin {
    Local,
    Fixed { position: Vec3 },
    Actor { actor: ActorId },
}

/// `PlaySound` in `audio/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaySound {
    pub owner: Option<ProviderId>,
    pub sound: SoundAsset,
    pub family: SoundFamily,
    pub actor: Option<ActorId>,
    pub origin: SoundOrigin,
    pub audience: AudioAudience,
    pub channel: i64,
    pub volume: f64,
    pub attenuation: f64,
    pub delay_seconds: Option<f64>,
    pub server_milliseconds: Option<f64>,
}

/// `LoopSound` in `audio/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct LoopSound {
    pub owner: Option<ProviderId>,
    pub sound: SoundAsset,
    pub family: SoundFamily,
    pub actor: ActorId,
    pub origin: SoundOrigin,
    pub audience: AudioAudience,
    pub volume: f64,
    pub attenuation: f64,
    pub velocity: Vec3,
    pub frame_number: i64,
    pub lifetime: LoopLifetime,
}

/// `LoopSound.lifetime` in `audio/types.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LoopLifetime {
    Frame,
    Persistent,
}

/// `AudioStreamTarget` in `audio/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioStreamTarget {
    pub id: String,
    pub audience: AudioAudience,
    pub gain: f64,
}

/// `AudioVoiceClock` in `audio/types.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioVoiceClock {
    pub output_sample: i64,
    pub sample_rate: u32,
    pub paused: bool,
}

/// Engine voice event: the mixer event plus the seat. The `sound` is the
/// [`PcmSound`] (see module docs).
#[derive(Clone, Debug, PartialEq)]
pub enum AudioVoiceEvent {
    Start {
        seat: SeatId,
        voice_id: u64,
        sound: PcmSound,
        output_sample: i64,
        sample_rate: i64,
        source_offset_seconds: f64,
    },
    Stop {
        seat: SeatId,
        voice_id: u64,
        output_sample: i64,
        reason: crate::types::VoiceStopReason,
    },
}

/// `UnifiedAudioOptions` in `audio/engine.ts`. `milliseconds` is the
/// source-allocation clock in whole milliseconds (returned as `f64`, the
/// mixer wants `f64`); `random` is the Q1 phase-offset integer source.
/// All callbacks are `'static`: they are copied into per-seat mixers and
/// called for the engine lifetime.
pub struct UnifiedAudioOptions {
    pub sample_rate: Option<u32>,
    pub output_format: Option<AudioOutputFormat>,
    pub milliseconds: MillisecondsFn,
    pub random: RandomFn,
    pub max_actors: Option<i64>,
    pub on_sound: Option<OnSoundFn>,
}

fn to_vec3f64(value: Vec3) -> Vec3f64 {
    Vec3f64 {
        x: f64::from(value.x),
        y: f64::from(value.y),
        z: f64::from(value.z),
    }
}

fn to_mixer_axis(axis: &Axis) -> [Vec3f64; 3] {
    [
        to_vec3f64(axis.forward),
        to_vec3f64(axis.left),
        to_vec3f64(axis.up),
    ]
}

fn selected(audience: &AudioAudience, seat: &SeatId) -> bool {
    match audience {
        AudioAudience::World => true,
        AudioAudience::Seat(id) => id == seat,
    }
}

/// `add` in `audio/engine.ts` (f64 accumulation).
fn add_f64(output: &mut [f64], input: &[f64], gain: f64) -> Result<(), String> {
    if output.len() != input.len() {
        return Err("Audio bus length mismatch".to_string());
    }
    for (out, value) in output.iter_mut().zip(input) {
        *out += value * gain;
    }
    Ok(())
}

fn add_i16(output: &mut [f64], input: &[i16], gain: f64) -> Result<(), String> {
    if output.len() != input.len() {
        return Err("Audio bus length mismatch".to_string());
    }
    for (out, value) in output.iter_mut().zip(input) {
        *out += f64::from(*value) * gain;
    }
    Ok(())
}

type Observer = Rc<RefCell<dyn FnMut(AudioVoiceEvent)>>;

/// `((listener, position) => transmission)` in `audio/engine.ts`.
pub type GeometryFn = Rc<dyn Fn(&AudioListener, Vec3) -> f64>;
/// Source-allocation clock (whole milliseconds as `f64`).
pub type MillisecondsFn = Rc<dyn Fn() -> f64>;
/// Session-owned integer random source for Q1 phase offsets.
pub type RandomFn = Rc<dyn Fn() -> i64>;
/// Optional accepted-sound callback.
pub type OnSoundFn = Rc<dyn Fn(&PlaySound)>;

/// Per-seat loop table in insertion order, mirroring a TS `Map`:
/// re-setting a key keeps its position.
type LoopTable = Vec<(i64, LoopSound)>;

fn loops_get(table: &[(i64, LoopSound)], key: i64) -> Option<&LoopSound> {
    table
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, loop_sound)| loop_sound)
}

fn loops_set(table: &mut LoopTable, key: i64, value: LoopSound) {
    if let Some((_, current)) = table.iter_mut().find(|(k, _)| *k == key) {
        *current = value;
    } else {
        table.push((key, value));
    }
}

fn loops_remove(table: &mut LoopTable, key: i64) -> Option<LoopSound> {
    table
        .iter()
        .position(|(k, _)| *k == key)
        .map(|position| table.remove(position).1)
}

struct SeatAudio<'a> {
    listener: AudioListener,
    geometry_listener: Rc<RefCell<AudioListener>>,
    mixer: AudioMixer,
    reverb: StereoReverb,
    underwater: UnderwaterFilter,
    environment: Option<EnvironmentReverb<'a>>,
    loops: LoopTable,
}

struct StreamBus {
    target: AudioStreamTarget,
    stream: RawAudioStream,
}

struct MusicBus {
    target: AudioStreamTarget,
    player: MusicPlayer,
}

struct ActorEntry {
    actor: ActorId,
    owner: Option<ProviderId>,
}

/// Detached output record (`detachedOutput` in `audio/engine.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct DetachedOutput {
    pub playing: bool,
    pub buffer_frames: i64,
    pub device_name: Option<String>,
}

/// One output device; each listener owns a shared voice core and acoustic state.
pub struct UnifiedAudio<'a> {
    pub sample_rate: u32,
    next_voice_id: Rc<Cell<u64>>,
    voice_observers: Rc<RefCell<Vec<(usize, Observer)>>>,
    next_observer_id: usize,
    geometry: Option<GeometryFn>,
    seats: Vec<SeatAudio<'a>>,
    round_mixers: Vec<(SeatId, AudioMixer)>,
    actors: Vec<Option<ActorEntry>>,
    actor_entities: IdIndex,
    kept_entities: StampSet,
    free_actor_entities: Vec<i64>,
    actor_aliases: HashMap<i64, Vec<i64>>,
    doppler_enabled: bool,
    positions: HashMap<i64, Vec3>,
    streams: Vec<(String, StreamBus)>,
    music: Vec<(String, MusicBus)>,
    device: Option<Box<dyn AudioDevice>>,
    detached_output: Option<DetachedOutput>,
    queued_pcm: Vec<i16>,
    format: AudioOutputFormat,
    output_stream: RawAudioStream,
    output_source_frame: i64,
    closed: bool,
    paused: bool,
    effects_gain: f64,
    frame: i64,
    output_started: bool,
    output_handoff_pending: bool,
    previous_pump_frame: Option<i64>,
    pump_intervals: BoundedQueue<i64>,
    next_removal_check: Option<Instant>,
    loop_owners: StringTable,
    loop_keys: HashMap<u32, HashMap<i64, i64>>,
    next_loop_key: i64,
    milliseconds: MillisecondsFn,
    random: RandomFn,
    max_actors: i64,
    on_sound: Option<OnSoundFn>,
}

fn dispatch(observers: &[Observer], event: AudioVoiceEvent) {
    // Clone the Rc handles first so observers cannot deadlock the list
    // borrow (TS allows mutating the Set during iteration).
    let snapshot: Vec<Observer> = observers.to_vec();
    for observer in snapshot {
        observer.borrow_mut()(event.clone());
    }
}

fn encode_i16(value: f64) -> i16 {
    // `Math.max(-32768, Math.min(32767, Math.trunc(value)))`.
    value.trunc().clamp(-32768.0, 32767.0) as i16
}

impl<'a> UnifiedAudio<'a> {
    pub fn new(options: UnifiedAudioOptions) -> Result<Self, String> {
        let sample_rate = options.sample_rate.unwrap_or(44100);
        let format = match options.output_format {
            Some(format) => audio_output_format(
                format.sample_rate,
                i64::from(format.channels),
                i64::from(format.sample_bits),
            )?,
            None => audio_output_format(
                i64::from(sample_rate),
                i64::from(DEFAULT_AUDIO_OUTPUT_FORMAT.channels),
                i64::from(DEFAULT_AUDIO_OUTPUT_FORMAT.sample_bits),
            )?,
        };
        let output_stream = RawAudioStream::new(format.sample_rate);
        if !(8000..=192000).contains(&sample_rate) {
            return Err("Invalid audio output rate".to_string());
        }
        Ok(Self {
            sample_rate,
            next_voice_id: Rc::new(Cell::new(0)),
            voice_observers: Rc::new(RefCell::new(Vec::new())),
            next_observer_id: 0,
            geometry: None,
            seats: Vec::new(),
            round_mixers: Vec::new(),
            actors: Vec::new(),
            actor_entities: IdIndex::new(),
            kept_entities: StampSet::new(0),
            free_actor_entities: Vec::new(),
            actor_aliases: HashMap::new(),
            doppler_enabled: true,
            positions: HashMap::new(),
            streams: Vec::new(),
            music: Vec::new(),
            device: None,
            detached_output: None,
            queued_pcm: Vec::new(),
            format,
            output_stream,
            output_source_frame: 0,
            closed: false,
            paused: false,
            effects_gain: 0.7,
            frame: 0,
            output_started: false,
            output_handoff_pending: false,
            previous_pump_frame: None,
            pump_intervals: BoundedQueue::new(8),
            next_removal_check: None,
            loop_owners: StringTable::new(),
            loop_keys: HashMap::new(),
            next_loop_key: 1,
            milliseconds: options.milliseconds,
            random: options.random,
            max_actors: options.max_actors.unwrap_or(65536),
            on_sound: options.on_sound,
        })
    }

    fn check(&self) -> Result<(), String> {
        if self.closed {
            return Err("Audio engine closed".to_string());
        }
        Ok(())
    }

    pub fn observe_voices(
        &mut self,
        observer: Box<dyn FnMut(AudioVoiceEvent)>,
    ) -> Result<usize, String> {
        self.check()?;
        let id = self.next_observer_id;
        self.next_observer_id += 1;
        self.voice_observers
            .borrow_mut()
            .push((id, Rc::new(RefCell::new(observer)) as Observer));
        Ok(id)
    }

    pub fn unobserve_voices(&mut self, id: usize) {
        self.voice_observers
            .borrow_mut()
            .retain(|(kept, _)| *kept != id);
    }

    /// `voiceClock` in `audio/engine.ts`.
    pub fn voice_clock(&self) -> AudioVoiceClock {
        let queued = match &self.device {
            Some(device) => device.queued_frames().unwrap_or(0),
            None => {
                if self.detached_output.is_none() {
                    0
                } else {
                    (self.queued_pcm.len() / 2) as i64
                }
            }
        };
        let queued_secs =
            (queued as f64 * self.sample_rate as f64) / self.format.sample_rate as f64;
        let output_sample = (self.frame as f64 - queued_secs.ceil()).max(0.0) as i64;
        AudioVoiceClock {
            output_sample,
            sample_rate: self.sample_rate,
            paused: self.paused,
        }
    }

    pub fn set_geometry_transmission(
        &mut self,
        geometry: Option<GeometryFn>,
    ) -> Result<(), String> {
        self.check()?;
        self.geometry = geometry;
        for state in &mut self.seats {
            Self::bind_geometry(state, &self.geometry);
        }
        Ok(())
    }

    fn bind_geometry<'x>(state: &mut SeatAudio<'x>, geometry: &Option<GeometryFn>) {
        let transmission = geometry.as_ref().map(|geometry| {
            let geometry = Rc::clone(geometry);
            let listener = Rc::clone(&state.geometry_listener);
            Box::new(move |position: Vec3f64| {
                let position = Vec3 {
                    x: position.x as f32,
                    y: position.y as f32,
                    z: position.z as f32,
                };
                geometry(&listener.borrow(), position)
            }) as Box<dyn Fn(Vec3f64) -> f64>
        });
        state.mixer.set_geometry_transmission(transmission);
    }

    fn loop_key(&mut self, family: SoundFamily, entity: i64, owner: &Option<ProviderId>) -> i64 {
        let owner_id = match owner {
            None => 0,
            Some(owner) => self.loop_owners.intern(owner),
        };
        let by_entity = self.loop_keys.entry(owner_id).or_default();
        let packed = entity * 4
            + match family {
                SoundFamily::Q1 => 0,
                SoundFamily::Q2 => 1,
                SoundFamily::Q3 => 2,
            };
        if let Some(&key) = by_entity.get(&packed) {
            return key;
        }
        let key = self.next_loop_key;
        self.next_loop_key += 1;
        by_entity.insert(packed, key);
        key
    }

    fn find_entity(&self, actor: &ActorId, owner: &Option<ProviderId>) -> i64 {
        let mut cursor = self.actor_entities.begin(actor.slot(), actor.generation());
        loop {
            let entity = self.actor_entities.next(&mut cursor);
            if entity < 0 {
                return 0;
            }
            if self
                .actors
                .get((entity as usize).checked_sub(1).unwrap_or(usize::MAX))
                .and_then(|entry| entry.as_ref())
                .is_some_and(|entry| &entry.actor == actor && &entry.owner == owner)
            {
                return entity as i64;
            }
        }
    }

    /// Entity number of an admitted actor, or 0.
    fn entity(&mut self, actor: &ActorId, owner: Option<ProviderId>) -> i64 {
        let known = self.find_entity(actor, &owner);
        if known > 0 {
            return known;
        }
        // `owner === undefined ? null : this.entity(actor)`: creates the
        // unowned entry when missing.
        let original = if owner.is_none() {
            None
        } else {
            Some(self.entity(actor, None))
        };
        let maximum = self.max_actors;
        let mut entity = self.free_actor_entities.pop();
        if entity.is_none() {
            if self.actors.len() as i64 + 1 >= maximum {
                panic!("Audio actor capacity exhausted");
            }
            self.actors.push(None);
            entity = Some(self.actors.len() as i64);
        }
        let entity = entity.unwrap();
        self.actors[(entity - 1) as usize] = Some(ActorEntry {
            actor: actor.clone(),
            owner,
        });
        self.actor_entities.reserve(1);
        self.actor_entities
            .insert(actor.slot(), actor.generation(), entity as i32);
        if original.is_none_or(|original| original <= 0) {
            self.actor_aliases.insert(entity, vec![entity]);
        }
        if let Some(original) = original {
            if original > 0 {
                let aliases = self.actor_aliases.entry(original).or_default();
                aliases.push(entity);
                if let Some(position) = self.positions.get(&original) {
                    let position = *position;
                    self.positions.insert(entity, position);
                    for state in &mut self.seats {
                        state
                            .mixer
                            .update_entity_position(entity, to_vec3f64(position));
                    }
                }
            }
        }
        entity
    }

    /// Actors spawn with new generations for the whole life of a world, so entries leave once nothing can still hear them.
    pub fn retire_absent_actors(&mut self, live: &[ActorId]) -> Result<(), String> {
        self.check()?;
        if self.kept_entities.capacity() <= self.actors.len() {
            let capacity = (self.actors.len() * 2).max(64);
            self.kept_entities = StampSet::new(capacity);
        }
        self.kept_entities.begin();
        for actor in live {
            let entity = self.find_entity(actor, &None);
            if entity > 0 {
                self.kept_entities.mark(entity as usize);
            }
        }
        let listener_actors: Vec<ActorId> = self
            .seats
            .iter()
            .filter_map(|state| state.listener.actor.clone())
            .collect();
        for actor in &listener_actors {
            let entity = self.find_entity(actor, &None);
            if entity > 0 {
                self.kept_entities.mark(entity as usize);
            }
        }
        let mut retired_any = false;
        let mut to_retire: Vec<i64> = Vec::new();
        for (index, entry) in self.actors.iter().enumerate() {
            let Some(entry) = entry else { continue };
            if entry.owner.is_some() || self.kept_entities.test(index + 1) {
                continue;
            }
            let entities = self
                .actor_aliases
                .get(&(index as i64 + 1))
                .cloned()
                .unwrap_or_else(|| vec![index as i64 + 1]);
            let mut heard = false;
            for state in &self.seats {
                if state
                    .loops
                    .iter()
                    .any(|(_, loop_sound)| loop_sound.actor == entry.actor)
                {
                    heard = true;
                    break;
                }
                if entities
                    .iter()
                    .any(|entity| state.mixer.entity_active(*entity))
                {
                    heard = true;
                    break;
                }
            }
            if heard {
                continue;
            }
            to_retire.extend(entities);
            self.actor_aliases.remove(&(index as i64 + 1));
        }
        for entity in to_retire {
            let slot = (entity - 1) as usize;
            if self.actors[slot].is_some() {
                retired_any = true;
            }
            self.actors[slot] = None;
            self.positions.remove(&entity);
            self.free_actor_entities.push(entity);
        }
        if retired_any {
            let alive: Vec<bool> = self.actors.iter().map(|entry| entry.is_some()).collect();
            self.actor_entities
                .retain(|_, _, entity| entity >= 1 && alive[(entity - 1) as usize]);
        }
        Ok(())
    }

    fn seat_index(&self, id: &SeatId) -> Option<usize> {
        self.seats
            .iter()
            .position(|state| &state.listener.seat == id)
    }

    pub fn set_listeners(&mut self, listeners: &[AudioListener]) -> Result<(), String> {
        self.check()?;
        for (index, listener) in listeners.iter().enumerate() {
            if listeners[..index]
                .iter()
                .any(|prior| prior.seat == listener.seat)
            {
                return Err("Duplicate audio seat".to_string());
            }
            if !listener.gain.is_finite() || listener.gain < 0.0 {
                return Err("Invalid listener gain".to_string());
            }
        }
        for index in (0..self.seats.len()).rev() {
            if !listeners
                .iter()
                .any(|listener| listener.seat == self.seats[index].listener.seat)
            {
                self.seats[index].mixer.stop_all();
                self.seats.remove(index);
            }
        }
        let effects_gain = self.effects_gain;
        let doppler_enabled = self.doppler_enabled;
        let frame = self.frame;
        let positions: Vec<(i64, Vec3)> = self
            .positions
            .iter()
            .map(|(entity, position)| (*entity, *position))
            .collect();
        let milliseconds = Rc::clone(&self.milliseconds);
        let next_voice_id = Rc::clone(&self.next_voice_id);
        let observers = Rc::clone(&self.voice_observers);
        let geometry = self.geometry.clone();
        let max_actors = self.max_actors;
        let sample_rate = self.sample_rate;
        for listener in listeners {
            let entity = match &listener.actor {
                None => 0,
                Some(actor) => {
                    let actor = actor.clone();
                    self.entity(&actor, None)
                }
            };
            let state: &mut SeatAudio<'a> = match self.seat_index(&listener.seat) {
                Some(index) => &mut self.seats[index],
                None => {
                    let retained = self
                        .round_mixers
                        .iter()
                        .position(|(seat, _)| seat == &listener.seat);
                    let mixer = match retained {
                        Some(index) => self.round_mixers.remove(index).1,
                        None => AudioMixer::new(
                            sample_rate,
                            {
                                let milliseconds = Rc::clone(&milliseconds);
                                Box::new(move || milliseconds())
                            },
                            96,
                            2,
                            max_actors as usize,
                        ),
                    };
                    let geometry_listener = Rc::new(RefCell::new(listener.clone()));
                    let mut state = SeatAudio {
                        listener: listener.clone(),
                        geometry_listener,
                        mixer,
                        reverb: StereoReverb::new(sample_rate),
                        underwater: UnderwaterFilter::new(sample_rate),
                        environment: None,
                        loops: Vec::new(),
                    };
                    state.mixer.set_effects_volume(effects_gain);
                    state.mixer.set_doppler_enabled(doppler_enabled);
                    // A new seat starts at the host paint epoch; it has no prior source channels.
                    state.mixer.select_time(frame, frame);
                    for (entity, position) in &positions {
                        state
                            .mixer
                            .update_entity_position(*entity, to_vec3f64(*position));
                    }
                    let seat_id = listener.seat.clone();
                    let next_voice_id = Rc::clone(&next_voice_id);
                    let observers = Rc::clone(&observers);
                    let voice_ids = Rc::new(RefCell::new(HashMap::<u64, u64>::new()));
                    state.mixer.set_voice_observer(Some(Box::new(move |event| {
                        let mapped = match event {
                            crate::types::AudioVoiceEvent::Start {
                                voice_id,
                                sound,
                                output_sample,
                                sample_rate,
                                source_offset_seconds,
                            } => {
                                let engine_id = next_voice_id.get() + 1;
                                next_voice_id.set(engine_id);
                                voice_ids.borrow_mut().insert(voice_id, engine_id);
                                AudioVoiceEvent::Start {
                                    seat: seat_id.clone(),
                                    voice_id: engine_id,
                                    sound,
                                    output_sample,
                                    sample_rate: i64::from(sample_rate),
                                    source_offset_seconds,
                                }
                            }
                            crate::types::AudioVoiceEvent::Stop {
                                voice_id,
                                output_sample,
                                reason,
                            } => {
                                let engine_id =
                                    voice_ids.borrow_mut().remove(&voice_id).unwrap_or(voice_id);
                                AudioVoiceEvent::Stop {
                                    seat: seat_id.clone(),
                                    voice_id: engine_id,
                                    output_sample,
                                    reason,
                                }
                            }
                        };
                        let list = observers.borrow();
                        dispatch(
                            &list
                                .iter()
                                .map(|(_, observer)| observer.clone())
                                .collect::<Vec<_>>(),
                            mapped,
                        );
                    })));
                    Self::bind_geometry(&mut state, &geometry);
                    self.seats.push(state);
                    self.seats.last_mut().unwrap()
                }
            };
            state.listener = listener.clone();
            *state.geometry_listener.borrow_mut() = listener.clone();
            state.mixer.set_listener(
                entity,
                to_vec3f64(listener.origin),
                to_mixer_axis(&listener.axis),
            );
            if let Some(environment) = &mut state.environment {
                environment.update(
                    [
                        f64::from(listener.origin.x),
                        f64::from(listener.origin.y),
                        f64::from(listener.origin.z),
                    ],
                    milliseconds(),
                )?;
            }
        }
        self.round_mixers.clear();
        Ok(())
    }

    pub fn set_effects_volume(&mut self, gain: f64) -> Result<(), String> {
        if !gain.is_finite() || gain < 0.0 {
            return Err("Invalid effects gain".to_string());
        }
        self.effects_gain = gain;
        for state in &mut self.seats {
            state.mixer.set_effects_volume(gain);
        }
        Ok(())
    }

    pub fn set_doppler_enabled(&mut self, enabled: bool) -> Result<(), String> {
        self.check()?;
        self.doppler_enabled = enabled;
        for state in &mut self.seats {
            state.mixer.set_doppler_enabled(enabled);
        }
        Ok(())
    }

    pub fn update_actor(&mut self, actor: &ActorId, origin: Vec3) -> Result<(), String> {
        self.check()?;
        let entity = self.entity(actor, None);
        let numbers = self.actor_aliases.get(&entity).cloned().unwrap_or_default();
        for number in numbers {
            self.positions.insert(number, origin);
            for state in &mut self.seats {
                state
                    .mixer
                    .update_entity_position(number, to_vec3f64(origin));
            }
        }
        Ok(())
    }

    pub fn update_q3_seat_actor(
        &mut self,
        seat: &SeatId,
        actor: &ActorId,
        origin: Vec3,
        owner: Option<ProviderId>,
    ) -> Result<(), String> {
        self.check()?;
        let index = self
            .seat_index(seat)
            .ok_or_else(|| "Unknown audio seat".to_string())?;
        let entity = self.entity(actor, owner);
        self.seats[index]
            .mixer
            .update_entity_position(entity, to_vec3f64(origin));
        Ok(())
    }

    fn mixer_origin(&mut self, request: &PlaySound) -> VoiceOrigin {
        match &request.origin {
            SoundOrigin::Local => VoiceOrigin::Local,
            SoundOrigin::Fixed { position } => VoiceOrigin::Fixed {
                position: to_vec3f64(*position),
            },
            SoundOrigin::Actor { actor } => {
                let owner = if request.family == SoundFamily::Q3 {
                    request.owner.clone()
                } else {
                    None
                };
                VoiceOrigin::Entity {
                    entity: self.entity(actor, owner),
                }
            }
        }
    }

    pub fn play(&mut self, request: &PlaySound) -> Result<i64, String> {
        self.check()?;
        if !request.volume.is_finite() || request.volume < 0.0 || request.volume > 1.0 {
            return Err("Sound volume must be 0..1".to_string());
        }
        let channel_command = source_sound_channel(request.family, request.channel);
        let owner = if request.family == SoundFamily::Q3 {
            request.owner.clone()
        } else {
            None
        };
        let origin_origin = matches!(request.origin, SoundOrigin::Local);
        let origin = self.mixer_origin(request);
        let entity = match &request.actor {
            None => -1,
            Some(actor) => {
                let actor = actor.clone();
                let owner = owner.clone();
                self.entity(&actor, owner)
            }
        };
        let random = Rc::clone(&self.random);
        let mut playing = 0i64;
        for index in 0..self.seats.len() {
            if !selected(&request.audience, &self.seats[index].listener.seat) {
                continue;
            }
            let listener_actor = self.seats[index].listener.actor.clone();
            let local = match listener_actor {
                None => 0,
                Some(ref actor) => {
                    let owner = owner.clone();
                    self.entity(actor, owner)
                }
            };
            let personal =
                owner.is_some() && request.actor.is_some() && listener_actor == request.actor;
            let options_entity = if origin_origin { local } else { entity };
            let voice_origin = if personal {
                VoiceOrigin::Local
            } else {
                origin.clone()
            };
            let state = &mut self.seats[index];
            let accepted = match request.family {
                SoundFamily::Q3 => state.mixer.start_shared_sound(
                    request.sound.pcm.clone(),
                    options_entity,
                    voice_origin,
                    (request.volume * 127.0).trunc() as i64,
                    channel_command.clone(),
                    Some(&request.sound.name),
                ),
                SoundFamily::Q1 => {
                    let random = Rc::clone(&random);
                    state.mixer.start_q1_sound(
                        request.sound.pcm.clone(),
                        options_entity,
                        voice_origin,
                        request.volume,
                        request.attenuation,
                        channel_command.clone(),
                        Some(Box::new(move || random() as f64)),
                    )
                }
                SoundFamily::Q2 => state.mixer.start_q2_sound(
                    request.sound.pcm.clone(),
                    options_entity,
                    voice_origin,
                    request.volume,
                    request.attenuation,
                    request.delay_seconds.unwrap_or(0.0),
                    request.server_milliseconds,
                    channel_command.clone(),
                ),
            };
            if accepted {
                playing += 1;
            }
        }
        if playing > 0 {
            if let Some(on_sound) = &self.on_sound {
                on_sound(request);
            }
        }
        Ok(playing)
    }

    pub fn stop_sound(
        &mut self,
        actor: &ActorId,
        channel: Option<crate::types::SharedSoundChannel>,
        audience: &AudioAudience,
    ) {
        let entity = self.entity(actor, None);
        for state in &mut self.seats {
            if selected(audience, &state.listener.seat) {
                state.mixer.stop_shared_channel(entity, channel.clone());
            }
        }
    }

    /// Stop a local (listener-entity) channel on a specific seat without affecting other voices.
    pub fn stop_local_channel(&mut self, seat: &SeatId, family: SoundFamily, channel: i64) {
        let cmd = source_sound_channel(family, channel);
        let crate::types::SoundChannelCommand::Channel(shared_ch) = cmd else {
            return;
        };
        for index in 0..self.seats.len() {
            if &self.seats[index].listener.seat != seat {
                continue;
            }
            let local_entity = match self.seats[index].listener.actor.clone() {
                None => 0,
                Some(actor) => self.entity(&actor, None),
            };
            self.seats[index]
                .mixer
                .stop_shared_channel(local_entity, Some(shared_ch.clone()));
        }
    }

    fn loop_position(
        &mut self,
        request: &LoopSound,
        listener: &AudioListener,
    ) -> Result<Vec3, String> {
        match &request.origin {
            SoundOrigin::Local => Ok(listener.origin),
            SoundOrigin::Fixed { position } => Ok(*position),
            SoundOrigin::Actor { actor } => {
                let actor = actor.clone();
                let entity = self.entity(&actor, None);
                self.positions
                    .get(&entity)
                    .copied()
                    .ok_or_else(|| "Loop requires an actor position".to_string())
            }
        }
    }

    pub fn r#loop(&mut self, request: &LoopSound) -> Result<(), String> {
        self.check()?;
        let entity = self.entity(&request.actor, None);
        let key = self.loop_key(request.family, entity, &request.owner);
        for index in 0..self.seats.len() {
            if !selected(&request.audience, &self.seats[index].listener.seat) {
                continue;
            }
            let listener = self.seats[index].listener.clone();
            let origin = self.loop_position(request, &listener)?;
            let origin64 = to_vec3f64(origin);
            let q3_entity = if request.family == SoundFamily::Q3 {
                Some(self.entity(&request.actor, request.owner.clone()))
            } else {
                None
            };
            let state = &mut self.seats[index];
            loops_set(&mut state.loops, key, request.clone());
            if let Some(q3_entity) = q3_entity {
                let volume = (request.volume
                    * if request.lifetime == LoopLifetime::Frame {
                        127.0
                    } else {
                        90.0
                    })
                .trunc() as i64;
                match request.lifetime {
                    LoopLifetime::Frame => state.mixer.update_looping_sound(
                        request.sound.pcm.clone(),
                        q3_entity,
                        origin64,
                        to_vec3f64(request.velocity),
                        request.frame_number,
                        Some(volume),
                    ),
                    LoopLifetime::Persistent => state.mixer.update_real_looping_sound(
                        request.sound.pcm.clone(),
                        q3_entity,
                        origin64,
                        to_vec3f64(request.velocity),
                        Some(volume),
                    ),
                }
            }
        }
        Ok(())
    }

    pub fn begin_loop_frame(&mut self) {
        for state in &mut self.seats {
            state.mixer.clear_looping_sounds(false);
            let frame_keys: Vec<i64> = state
                .loops
                .iter()
                .filter(|(_, loop_sound)| loop_sound.lifetime == LoopLifetime::Frame)
                .map(|(key, _)| *key)
                .collect();
            for key in frame_keys {
                loops_remove(&mut state.loops, key);
            }
        }
    }

    pub fn end_loop_frame(&mut self) -> Result<(), String> {
        for index in 0..self.seats.len() {
            let listener = self.seats[index].listener.clone();
            let mut entries: Vec<SourceLoopEntry> = Vec::new();
            let loops: Vec<LoopSound> = self.seats[index]
                .loops
                .iter()
                .map(|(_, loop_sound)| loop_sound.clone())
                .collect();
            for loop_sound in &loops {
                if loop_sound.family != SoundFamily::Q1 && loop_sound.family != SoundFamily::Q2 {
                    continue;
                }
                let entity = self.entity(&loop_sound.actor, None);
                let origin = self.loop_position(loop_sound, &listener)?;
                entries.push((
                    if loop_sound.family == SoundFamily::Q1 {
                        1
                    } else {
                        0
                    },
                    entity,
                    loop_sound.sound.pcm.clone(),
                    to_vec3f64(origin),
                    loop_sound.volume,
                    Some(loop_sound.attenuation),
                ));
            }
            let entity = match &listener.actor {
                None => 0,
                Some(actor) => {
                    let actor = actor.clone();
                    self.entity(&actor, None)
                }
            };
            let state = &mut self.seats[index];
            state.mixer.set_source_loop_sounds(&entries);
            state.mixer.set_listener(
                entity,
                to_vec3f64(listener.origin),
                to_mixer_axis(&listener.axis),
            );
        }
        Ok(())
    }

    pub fn stop_loop(
        &mut self,
        actor: &ActorId,
        audience: &AudioAudience,
        owner: &Option<ProviderId>,
    ) -> Result<(), String> {
        let entity = self.entity(actor, None);
        // The owned entity is created only when a q3 loop is removed (TS).
        let needs_q3 = self.seats.iter().any(|state| {
            selected(audience, &state.listener.seat)
                && state.loops.iter().any(|(_, loop_sound)| {
                    loop_sound.actor == *actor
                        && &loop_sound.owner == owner
                        && loop_sound.family == SoundFamily::Q3
                })
        });
        let q3_entity = if needs_q3 {
            self.entity(actor, owner.clone())
        } else {
            0
        };
        for state in &mut self.seats {
            if !selected(audience, &state.listener.seat) {
                continue;
            }
            let keys: Vec<i64> = state
                .loops
                .iter()
                .filter(|(_, loop_sound)| loop_sound.actor == *actor && &loop_sound.owner == owner)
                .map(|(key, _)| *key)
                .collect();
            let mut stop_q3 = false;
            for key in keys {
                if let Some(loop_sound) = loops_remove(&mut state.loops, key) {
                    if loop_sound.family == SoundFamily::Q3 {
                        stop_q3 = true;
                    }
                }
            }
            if stop_q3 {
                state.mixer.stop_looping_sound(q3_entity);
            }
            if owner.is_none() {
                state.mixer.stop_looping_sound(entity);
            }
        }
        self.end_loop_frame()
    }

    pub fn clear_q3_seat_loops(
        &mut self,
        seat: &SeatId,
        kill_all: bool,
        owner: &Option<ProviderId>,
    ) -> Result<(), String> {
        let index = self
            .seat_index(seat)
            .ok_or_else(|| "Unknown audio seat".to_string())?;
        let mut to_stop: Vec<ActorId> = Vec::new();
        {
            let state = &self.seats[index];
            for (_, loop_sound) in &state.loops {
                if loop_sound.family == SoundFamily::Q3
                    && &loop_sound.owner == owner
                    && matches!(&loop_sound.audience, AudioAudience::Seat(id) if id == seat)
                    && (kill_all || loop_sound.lifetime == LoopLifetime::Frame)
                {
                    to_stop.push(loop_sound.actor.clone());
                }
            }
        }
        let mut stop_entities: Vec<i64> = Vec::new();
        for actor in &to_stop {
            stop_entities.push(self.entity(actor, owner.clone()));
        }
        let state = &mut self.seats[index];
        let keys: Vec<i64> = state
            .loops
            .iter()
            .filter(|(_, loop_sound)| {
                loop_sound.family == SoundFamily::Q3
                    && &loop_sound.owner == owner
                    && matches!(&loop_sound.audience, AudioAudience::Seat(id) if id == seat)
                    && (kill_all || loop_sound.lifetime == LoopLifetime::Frame)
            })
            .map(|(key, _)| *key)
            .collect();
        for key in keys {
            loops_remove(&mut state.loops, key);
        }
        for stop_entity in stop_entities {
            state.mixer.stop_looping_sound(stop_entity);
        }
        Ok(())
    }

    pub fn stop_q3_seat_loop(
        &mut self,
        seat: &SeatId,
        actor: &ActorId,
        owner: &Option<ProviderId>,
    ) -> Result<(), String> {
        let index = self
            .seat_index(seat)
            .ok_or_else(|| "Unknown audio seat".to_string())?;
        let stop_entity = self.entity(actor, owner.clone());
        let seat_entity = self.entity(actor, None);
        let key = self.loop_key(SoundFamily::Q3, seat_entity, owner);
        let world_loop = matches!(loops_get(&self.seats[index].loops, key), Some(loop_sound) if loop_sound.audience == AudioAudience::World);
        if world_loop {
            return Ok(());
        }
        let seat_loop = matches!(
            loops_get(&self.seats[index].loops, key),
            Some(loop_sound) if matches!(&loop_sound.audience, AudioAudience::Seat(id) if id == seat)
        );
        if seat_loop {
            loops_remove(&mut self.seats[index].loops, key);
        }
        self.seats[index].mixer.stop_looping_sound(stop_entity);
        Ok(())
    }

    pub fn release_q3_seat_owner(
        &mut self,
        seat: &SeatId,
        owner: &ProviderId,
    ) -> Result<(), String> {
        self.clear_q3_seat_loops(seat, true, &Some(owner.clone()))?;
        let index = self
            .seat_index(seat)
            .ok_or_else(|| "Unknown audio seat".to_string())?;
        let entities: Vec<i64> = self
            .actors
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                entry
                    .as_ref()
                    .is_some_and(|entry| entry.owner.as_ref() == Some(owner))
            })
            .map(|(index, _)| index as i64 + 1)
            .collect();
        let state = &mut self.seats[index];
        for entity in entities {
            state.mixer.stop_entity(entity);
        }
        Ok(())
    }

    pub fn add_static_sound(
        &mut self,
        seat: &SeatId,
        sound: &SoundAsset,
        origin: Vec3,
        volume: f64,
        attenuation: f64,
        key: i64,
    ) -> Result<bool, String> {
        let index = self
            .seat_index(seat)
            .ok_or_else(|| "Unknown audio seat".to_string())?;
        Ok(self.seats[index].mixer.add_static_sound(
            sound.pcm.clone(),
            to_vec3f64(origin),
            volume,
            attenuation,
            key,
        ))
    }

    pub fn remove_static_sound(&mut self, seat: &SeatId, key: i64) -> Result<(), String> {
        let index = self
            .seat_index(seat)
            .ok_or_else(|| "Unknown audio seat".to_string())?;
        self.seats[index].mixer.remove_static_sound(key);
        Ok(())
    }

    pub fn update_ambient(
        &mut self,
        seat: &SeatId,
        sounds: &[SoundAsset],
        levels: &[f64],
        elapsed_seconds: f64,
        level: f64,
        fade: f64,
    ) -> Result<(), String> {
        let index = self
            .seat_index(seat)
            .ok_or_else(|| "Unknown audio seat".to_string())?;
        let pcm: Vec<PcmSound> = sounds.iter().map(|sound| sound.pcm.clone()).collect();
        self.seats[index]
            .mixer
            .update_ambient(&pcm, levels, elapsed_seconds, level, fade);
        Ok(())
    }

    pub fn set_environment(
        &mut self,
        seat: &SeatId,
        environments: Vec<ReverbEnvironment>,
        trace: AudioTraceQuery<'a>,
    ) -> Result<(), String> {
        let index = self
            .seat_index(seat)
            .ok_or_else(|| "Unknown audio seat".to_string())?;
        let state = &mut self.seats[index];
        state.environment = Some(EnvironmentReverb::new(environments, trace)?);
        state.reverb.reset();
        let origin = state.listener.origin;
        let milliseconds = (self.milliseconds)();
        if let Some(environment) = &mut state.environment {
            environment.update(
                [
                    f64::from(origin.x),
                    f64::from(origin.y),
                    f64::from(origin.z),
                ],
                milliseconds,
            )?;
        }
        Ok(())
    }

    pub fn queue_stream(
        &mut self,
        target: AudioStreamTarget,
        chunk: &StreamPcm,
    ) -> Result<(), String> {
        self.check()?;
        let sample_rate = self.sample_rate;
        let index = self.streams.iter().position(|(id, _)| *id == target.id);
        let bus = match index {
            Some(index) => {
                self.streams[index].1.target = target;
                &mut self.streams[index].1
            }
            None => {
                let stream = RawAudioStream::new(i64::from(sample_rate));
                self.streams
                    .push((target.id.clone(), StreamBus { target, stream }));
                &mut self.streams.last_mut().unwrap().1
            }
        };
        bus.stream.queue(chunk)
    }

    pub fn capture_stream_checkpoint(&self, id: &str) -> Result<Option<Value>, String> {
        self.check()?;
        Ok(self
            .streams
            .iter()
            .find(|(key, _)| key == id)
            .map(|(_, bus)| bus.stream.capture_checkpoint()))
    }

    pub fn restore_stream_checkpoint(
        &mut self,
        target: AudioStreamTarget,
        value: Option<&Value>,
    ) -> Result<(), String> {
        self.check()?;
        if self.streams.iter().any(|(id, _)| *id == target.id) {
            return Err("PCM restore requires an unused stream lane".to_string());
        }
        if let Some(value) = value {
            let stream = RawAudioStream::restore_checkpoint(value, i64::from(self.sample_rate))
                .map_err(|error: SaveError| error.to_string())?;
            self.streams
                .push((target.id.clone(), StreamBus { target, stream }));
        }
        Ok(())
    }

    pub fn pause_stream(&mut self, id: &str, paused: bool) {
        if let Some((_, bus)) = self.streams.iter_mut().find(|(key, _)| key == id) {
            bus.stream.paused = paused;
        }
    }

    pub fn stop_stream(&mut self, id: &str) {
        self.streams.retain(|(key, _)| key != id);
    }

    pub fn attach_music(
        &mut self,
        target: AudioStreamTarget,
        player: MusicPlayer,
    ) -> Result<(), String> {
        if player.output_rate != i64::from(self.sample_rate) {
            return Err("Music output rate differs from device mix".to_string());
        }
        match self.music.iter_mut().find(|(key, _)| *key == target.id) {
            Some((_, bus)) => {
                bus.player.close();
                bus.target = target;
                bus.player = player;
            }
            None => {
                self.music
                    .push((target.id.clone(), MusicBus { target, player }));
            }
        }
        Ok(())
    }

    pub fn stop_music(&mut self, id: &str) {
        if let Some(index) = self.music.iter().position(|(key, _)| key == id) {
            let (_, mut bus) = self.music.remove(index);
            bus.player.close();
        }
    }

    pub fn update_music(&mut self) {
        for (_, bus) in &mut self.music {
            bus.player.update();
        }
    }

    pub fn set_music_volume(&mut self, id: &str, volume: f64) -> Result<(), String> {
        for (key, bus) in &mut self.music {
            if key == id {
                bus.player.set_volume(volume)?;
            }
        }
        Ok(())
    }

    pub fn set_music_paused(&mut self, id: &str, paused: bool) {
        for (key, bus) in &mut self.music {
            if key == id {
                bus.player.paused = paused;
            }
        }
    }

    pub fn music_paused(&self, id: &str) -> bool {
        self.music
            .iter()
            .find(|(key, _)| key == id)
            .is_some_and(|(_, bus)| bus.player.paused)
    }

    pub fn music_playing(&self, id: &str) -> bool {
        self.music
            .iter()
            .find(|(key, _)| key == id)
            .is_some_and(|(_, bus)| bus.player.playing())
    }

    pub fn music_completed_plays(&self, id: &str) -> i64 {
        self.music
            .iter()
            .find(|(key, _)| key == id)
            .map_or(0, |(_, bus)| bus.player.completed_plays())
    }

    fn audience_gain(&self, audience: &AudioAudience) -> f64 {
        match audience {
            AudioAudience::World => 1.0,
            AudioAudience::Seat(seat) => self
                .seats
                .iter()
                .find(|state| &state.listener.seat == seat)
                .map_or(0.0, |state| state.listener.gain),
        }
    }

    pub fn mix(&mut self, frames: i64) -> Result<Vec<i16>, String> {
        self.check()?;
        if !(0..=i64::from(self.sample_rate) * 2).contains(&frames) {
            return Err("Mix request exceeds two seconds".to_string());
        }
        let width = frames as usize * 2;
        if self.paused {
            return Ok(vec![0; width]);
        }
        let mut output = vec![0.0f64; width];
        for state in &mut self.seats {
            let mut seat = vec![0.0f64; width];
            add_i16(&mut seat, &state.mixer.mix(frames as usize), 1.0)?;
            let params = state
                .environment
                .as_ref()
                .and_then(|env| env.params().cloned());
            if let Some(params) = params {
                state.reverb.process(&mut seat, &params);
            }
            if state.listener.underwater {
                state.underwater.process(&mut seat, 0.25);
            } else {
                state.underwater.reset();
            }
            add_f64(&mut output, &seat, state.listener.gain)?;
        }
        let stream_gains: Vec<f64> = self
            .streams
            .iter()
            .map(|(_, bus)| self.audience_gain(&bus.target.audience))
            .collect();
        for ((_, bus), gain) in self.streams.iter_mut().zip(stream_gains) {
            let mixed = bus.stream.mix(frames, bus.target.gain, None)?;
            add_f64(&mut output, &mixed, gain)?;
        }
        let music_gains: Vec<f64> = self
            .music
            .iter()
            .map(|(_, bus)| bus.target.gain * self.audience_gain(&bus.target.audience))
            .collect();
        for ((_, bus), gain) in self.music.iter_mut().zip(music_gains) {
            let mixed = bus.player.mix(frames)?;
            add_f64(&mut output, &mixed, gain)?;
        }
        self.frame += frames;
        Ok(output.iter().map(|value| encode_i16(*value)).collect())
    }

    /// Pure resampling leg of `pump` (`mixOutput` in `audio/engine.ts`):
    /// the output stream pulls freshly mixed source chunks on demand,
    /// one refill per underrun, exactly like the TS refill closure.
    pub fn mix_output(&mut self, frames: i64) -> Result<Vec<i16>, String> {
        if self.format.sample_rate == i64::from(self.sample_rate)
            && !self.output_stream.initialized()
        {
            self.output_source_frame += frames;
            return self.mix(frames);
        }
        // Take the stream out so the refill closure can borrow `self`
        // for `mix` while the stream consumes the chunks.
        let mut stream = std::mem::replace(
            &mut self.output_stream,
            RawAudioStream::new(self.format.sample_rate),
        );
        let sample_rate = i64::from(self.sample_rate);
        let format_rate = self.format.sample_rate;
        let mut failure: Option<String> = None;
        let result = {
            let this = &mut *self;
            let failure = &mut failure;
            let mut refill = move || -> Option<StreamPcm> {
                if failure.is_some() {
                    return None;
                }
                let source_sample = this.output_source_frame;
                let source_frames = ((frames as f64 * sample_rate as f64) / format_rate as f64)
                    .ceil()
                    .max(1.0) as i64;
                match this.mix(source_frames) {
                    Ok(samples) => {
                        this.output_source_frame += source_frames;
                        Some(StreamPcm {
                            samples: StreamSamples::I16(samples),
                            channels: 2,
                            sample_rate,
                            source_sample,
                            reset_stream: false,
                        })
                    }
                    Err(error) => {
                        *failure = Some(error);
                        None
                    }
                }
            };
            stream.mix(frames, 1.0, Some(&mut refill))
        };
        self.output_stream = stream;
        if let Some(error) = failure {
            return Err(error);
        }
        let output = result?;
        Ok(output.iter().map(|value| encode_i16(*value)).collect())
    }

    pub fn output_format(&self) -> AudioOutputFormat {
        self.format
    }

    pub fn sample_clock(&self) -> i64 {
        self.frame
    }

    pub fn queued_frames(&self) -> i64 {
        match &self.device {
            Some(device) => device.queued_frames().unwrap_or(0),
            None => 0,
        }
    }

    pub fn selected_output(&self) -> Option<String> {
        match &self.device {
            Some(device) => device.device_name(),
            None => self
                .detached_output
                .as_ref()
                .and_then(|d| d.device_name.clone()),
        }
    }

    pub fn pending_output(&self) -> Vec<i16> {
        let samples = match &self.device {
            Some(device) => (device.queued_frames().unwrap_or(0) * 2).max(0) as usize,
            None => self.queued_pcm.len(),
        };
        if self.queued_pcm.len() <= samples {
            self.queued_pcm.clone()
        } else {
            self.queued_pcm[self.queued_pcm.len() - samples..].to_vec()
        }
    }

    pub fn output_state(&self) -> &'static str {
        if self.closed {
            "closed"
        } else {
            match &self.device {
                Some(device) => device.state().as_str(),
                None => "detached",
            }
        }
    }

    pub fn output_configuration(&self) -> Option<AudioOutputFormat> {
        let device = self.device.as_ref()?;
        Some(AudioOutputFormat {
            sample_rate: device.sample_rate(),
            channels: device.channels(),
            sample_bits: device.sample_bits(),
        })
    }

    pub fn output_device_names(&self, factory: &dyn AudioDeviceFactory) -> Vec<String> {
        factory.output_device_names()
    }

    /// `openDevice` in `audio/engine.ts` over the platform seam.
    pub fn open_device(
        &mut self,
        options: AudioDeviceOptions,
        factory: &mut dyn AudioDeviceFactory,
    ) -> Result<(), String> {
        self.check()?;
        if self.device.is_some() {
            return Err("Audio output already open".to_string());
        }
        let device = factory
            .open(options, self.format)
            .map_err(|e| e.to_string())?;
        self.device = Some(device);
        self.detached_output = None;
        Ok(())
    }

    /// `prepareOutputTransfer` in `audio/engine.ts`: validates then transfers
    /// device state to the replacement engine immediately.
    pub fn prepare_output_transfer(&mut self, next: &mut UnifiedAudio) -> Result<(), String> {
        self.check()?;
        next.check()?;
        if next.device.is_some() || next.detached_output.is_some() {
            return Err("Replacement audio already owns an output".to_string());
        }
        if next.sample_rate != self.sample_rate {
            return Err("Replacement audio requires the same device sample rate".to_string());
        }
        next.device = self.device.take();
        next.detached_output = self.detached_output.take();
        next.queued_pcm = std::mem::take(&mut self.queued_pcm);
        next.format = self.format;
        // The resampling stream moves verbatim (TS assigns the same object).
        next.output_stream = std::mem::replace(
            &mut self.output_stream,
            RawAudioStream::new(self.format.sample_rate),
        );
        next.output_source_frame = self.output_source_frame;
        next.paused = self.paused;
        next.output_started = self.output_started;
        next.previous_pump_frame = None;
        next.pump_intervals.clear();
        next.output_handoff_pending = true;
        self.detached_output = None;
        self.queued_pcm = Vec::new();
        self.previous_pump_frame = None;
        self.pump_intervals.clear();
        Ok(())
    }

    /// `detachOutput` in `audio/engine.ts`.
    pub fn detach_output(&mut self) -> Result<(), String> {
        self.check()?;
        let Some(mut device) = self.device.take() else {
            return Ok(());
        };
        let playing = device.state() == AudioDeviceState::Playing;
        let buffer_frames = device.buffer_frames();
        let device_name = device.device_name();
        let _ = device.pause();
        self.queued_pcm = self.pending_output();
        let _ = device.close();
        self.detached_output = Some(DetachedOutput {
            playing,
            buffer_frames,
            device_name,
        });
        self.previous_pump_frame = None;
        self.pump_intervals.clear();
        Ok(())
    }

    /// Submission leg of `pump`: encode `samples` for the device format,
    /// queue them, and retain exactly the device-queue tail of
    /// old-plus-new PCM in `queued_pcm` (one allocation, as in TS).
    fn encode_and_queue(&mut self, samples: &[i16]) -> Result<(), String> {
        let encoded = encode_output_pcm(samples, &self.format)?;
        let device = self
            .device
            .as_mut()
            .ok_or_else(|| "Audio output is not open".to_string())?;
        let previous = std::mem::take(&mut self.queued_pcm);
        device.queue(&encoded)?;
        let keep = (previous.len() + samples.len())
            .min((device.queued_frames().unwrap_or(0) * 2).max(0) as usize);
        let from_new = keep.min(samples.len());
        let mut queued = vec![0i16; keep];
        if from_new > 0 {
            queued[keep - from_new..].copy_from_slice(&samples[samples.len() - from_new..]);
        }
        if keep > from_new {
            let need = keep - from_new;
            queued[..need].copy_from_slice(&previous[previous.len() - need..]);
        }
        self.queued_pcm = queued;
        Ok(())
    }

    /// `selectOutput` in `audio/engine.ts`.
    pub fn select_output(
        &mut self,
        device_name: Option<&str>,
        requested: Option<AudioOutputFormat>,
        restart: bool,
        factory: &mut dyn AudioDeviceFactory,
    ) -> Result<(), String> {
        self.check()?;
        let format = match requested {
            Some(req) => audio_output_format(
                req.sample_rate,
                i64::from(req.channels),
                i64::from(req.sample_bits),
            )?,
            None => self.format,
        };
        let previous_state = self
            .device
            .as_ref()
            .map(|d| (d.state(), d.buffer_frames(), d.device_name()));
        // Fast path: same device/format
        if !restart {
            if let Some((_, _, name)) = &previous_state {
                if name.as_deref() == device_name
                    && format.sample_rate == self.format.sample_rate
                    && format.channels == self.format.channels
                    && format.sample_bits == self.format.sample_bits
                {
                    return Ok(());
                }
            }
        }
        let detached = self.detached_output.clone();
        let playing = match &self.device {
            Some(device) => device.state() == AudioDeviceState::Playing,
            None => detached.as_ref().map(|d| d.playing).unwrap_or(false),
        };
        if let Some(device) = &mut self.device {
            let _ = device.pause();
        }
        let retained = self.pending_output();
        let converted =
            resample_queued_pcm(&retained, self.format.sample_rate, format.sample_rate)?;
        let old_format = self.format;
        let old_buffer = match &self.device {
            Some(d) => Some(d.buffer_frames()),
            None => detached.as_ref().map(|d| d.buffer_frames),
        };
        let open_one = |factory: &mut dyn AudioDeviceFactory,
                        name: Option<String>,
                        fmt: AudioOutputFormat,
                        pcm: &Vec<i16>,
                        buffer: Option<i64>|
         -> Result<Box<dyn AudioDevice>, AudioDeviceError> {
            let mut device = factory.open(
                AudioDeviceOptions {
                    device_name: name,
                    buffer_frames: buffer,
                },
                fmt,
            )?;
            let encoded = encode_output_pcm(pcm, &fmt).map_err(AudioDeviceError::Invalid)?;
            device.queue(&encoded).map_err(AudioDeviceError::Invalid)?;
            Ok(device)
        };
        let replacement: Box<dyn AudioDevice>;
        let mut previous_device = self.device.take();
        match open_one(
            factory,
            device_name.map(str::to_string),
            format,
            &converted,
            old_buffer,
        ) {
            Ok(dev) => {
                replacement = dev;
            }
            Err(e) => {
                if !e.is_unavailable() || previous_device.is_none() {
                    if playing {
                        if let Some(dev) = previous_device.as_mut() {
                            let _ = dev.resume();
                        }
                    }
                    self.device = previous_device;
                    return Err(e.to_string());
                }
                // Single-output drivers require releasing the old device before retrying.
                if let Some(mut old) = previous_device.take() {
                    let _ = old.close();
                }
                self.device = None;
                match open_one(
                    factory,
                    device_name.map(str::to_string),
                    format,
                    &converted,
                    old_buffer,
                ) {
                    Ok(dev) => {
                        replacement = dev;
                    }
                    Err(selection_error) => {
                        // Try to restore previous
                        let restore_name = previous_state.as_ref().and_then(|(_, _, n)| n.clone());
                        match open_one(factory, restore_name, old_format, &retained, old_buffer) {
                            Ok(mut restored) => {
                                if playing && !self.paused {
                                    let _ = restored.resume();
                                }
                                self.device = Some(restored);
                                self.previous_pump_frame = None;
                                self.pump_intervals.clear();
                                return Err(selection_error.to_string());
                            }
                            Err(restore_error) => {
                                self.device = None;
                                let prev_buffer = previous_state
                                    .as_ref()
                                    .map(|(_, b, _)| *b)
                                    .unwrap_or(old_buffer.unwrap_or(1024));
                                let prev_name =
                                    previous_state.as_ref().and_then(|(_, _, n)| n.clone());
                                self.detached_output = Some(DetachedOutput {
                                    playing,
                                    buffer_frames: prev_buffer,
                                    device_name: prev_name,
                                });
                                self.previous_pump_frame = None;
                                self.pump_intervals.clear();
                                return Err(format!(
                                    "Audio output selection and recovery failed: {} / {}",
                                    selection_error, restore_error
                                ));
                            }
                        }
                    }
                }
            }
        }
        if let Some(mut previous) = previous_device.take() {
            let _ = previous.close();
        }
        self.device = Some(replacement);
        self.detached_output = None;
        self.format = format;
        self.queued_pcm = converted;
        if format.sample_rate != old_format.sample_rate {
            self.output_stream = self.output_stream.with_output_rate(format.sample_rate);
        }
        self.previous_pump_frame = None;
        self.pump_intervals.clear();
        if playing && !self.paused {
            if let Some(dev) = &mut self.device {
                let _ = dev.resume();
            }
        }
        Ok(())
    }

    /// `outputRemoved` in `audio/engine.ts`: unnamed (system-default)
    /// outputs follow the backend's own rerouting and never count as
    /// removed; named outputs are probed at most once per second.
    fn output_removed(next_check: &mut Option<Instant>, device: &dyn AudioDevice) -> bool {
        if device.device_name().is_none() {
            return false;
        }
        let now = Instant::now();
        if let Some(next) = *next_check {
            if now < next {
                return false;
            }
        }
        *next_check = Some(now + Duration::from_millis(1000));
        device.removed().unwrap_or(false)
    }

    /// `pump` in `audio/engine.ts`. The TS removal path first retries
    /// the system default via `selectOutput`, which needs a device
    /// factory this signature does not carry; hosts recover by calling
    /// [`UnifiedAudio::select_output`] after the detach this returns.
    pub fn pump(
        &mut self,
        ahead_frames: Option<i64>,
        measured_work_ms: f64,
    ) -> Result<i64, String> {
        self.check()?;
        if self.device.is_none() {
            return Err("Audio output is not open".to_string());
        }
        if self.paused {
            return Ok(0);
        }
        let removed = {
            let device = self.device.as_ref().unwrap().as_ref();
            Self::output_removed(&mut self.next_removal_check, device)
        };
        if removed {
            self.detach_output()?;
            return Ok(0);
        }

        if !measured_work_ms.is_finite() || measured_work_ms < 0.0 {
            return Err("Invalid measured audio frame work".to_string());
        }
        let device_rate = self.device.as_ref().unwrap().sample_rate();
        let work_frames = ((measured_work_ms * device_rate as f64) / 1000.0).ceil() as i64;
        let queued = self.device.as_ref().unwrap().queued_frames().unwrap_or(0);
        let state = self.device.as_ref().unwrap().state();
        let initial_fill = self.output_handoff_pending
            || (!self.output_started && state == AudioDeviceState::Paused && queued == 0);
        let playback_frame = self.device.as_ref().unwrap().playback_frames().unwrap_or(0);
        let interval = match self.previous_pump_frame {
            None => 0,
            Some(prev) => playback_frame - prev,
        };
        if !initial_fill {
            self.pump_intervals.push(interval.max(work_frames));
        }
        let mut longest: i64 = i64::MIN;
        self.pump_intervals.for_each(|value, _| {
            if *value > longest {
                longest = *value;
            }
        });
        if longest == i64::MIN {
            longest = 0;
        }
        let max_queued = self.device.as_ref().unwrap().max_queued_frames();
        let buffer_frames = self.device.as_ref().unwrap().buffer_frames();
        let target = match ahead_frames {
            Some(ahead) => ahead,
            None => {
                let horizon = if initial_fill {
                    ((device_rate as f64 * 0.2).ceil() as i64).max(buffer_frames * 2)
                } else {
                    ((device_rate as f64 * 0.08).ceil() as i64).max(longest + buffer_frames * 2)
                };
                horizon.min(max_queued)
            }
        };
        if target < 0 || target > max_queued {
            return Err("Invalid audio lookahead".to_string());
        }
        self.previous_pump_frame = Some(playback_frame);
        // Trim retained PCM to device queue tail (`queued_pcm` is always interleaved stereo).
        let keep_samples =
            (self.device.as_ref().unwrap().queued_frames().unwrap_or(0) * 2).max(0) as usize;
        if self.queued_pcm.len() > keep_samples {
            let excess = self.queued_pcm.len() - keep_samples;
            self.queued_pcm.drain(..excess);
        }
        let queued_after_trim = self.device.as_ref().unwrap().queued_frames().unwrap_or(0);
        let frames = (target - queued_after_trim).max(0);
        if frames > 0 {
            let samples = self.mix_output(frames)?;
            self.encode_and_queue(&samples)?;
        }
        let _ = self.device.as_mut().unwrap().resume();
        self.output_started = true;
        self.output_handoff_pending = false;
        Ok(frames)
    }

    pub fn pause(&mut self, paused: bool) -> Result<(), String> {
        self.check()?;
        self.paused = paused;
        self.previous_pump_frame = None;
        self.pump_intervals.clear();
        if paused {
            if let Some(device) = &mut self.device {
                let _ = device.pause();
            }
        } else if self.device.is_some() {
            if let Some(device) = &mut self.device {
                let _ = device.resume();
            }
            self.output_started = true;
        }
        Ok(())
    }

    /// Stop all active SFX, static sounds, leaf ambients, and entity loops across all seats
    /// while leaving attached music/DSP buses and the hardware output device open.
    pub fn stop_all_effects(&mut self) {
        for state in &mut self.seats {
            state.mixer.stop_all();
            state.loops.clear();
            state.reverb.reset();
            state.underwater.reset();
        }
    }

    pub fn stop_all(&mut self) {
        for state in &mut self.seats {
            state.mixer.stop_all();
            state.loops.clear();
            state.reverb.reset();
            state.underwater.reset();
        }
        self.streams.clear();
        for (_, bus) in &mut self.music {
            bus.player.close();
        }
        self.music.clear();
        if let Some(device) = &mut self.device {
            let _ = device.clear();
        }
        self.queued_pcm = Vec::new();
        self.output_stream = RawAudioStream::new(self.format.sample_rate);
        self.output_source_frame = 0;
    }

    pub fn reset_round(&mut self) -> Result<(), String> {
        self.check()?;
        self.stop_all();
        for state in std::mem::take(&mut self.seats) {
            let seat_id = state.listener.seat.clone();
            match self
                .round_mixers
                .iter()
                .position(|(seat, _)| *seat == seat_id)
            {
                Some(index) => self.round_mixers[index] = (seat_id, state.mixer),
                None => self.round_mixers.push((seat_id, state.mixer)),
            }
        }
        self.seats.clear();
        self.actors.clear();
        self.actor_entities.clear();
        self.free_actor_entities.clear();
        self.actor_aliases.clear();
        self.positions.clear();
        self.previous_pump_frame = None;
        self.pump_intervals.clear();
        Ok(())
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.stop_all();
        self.closed = true;
        self.geometry = None;
        self.voice_observers.borrow_mut().clear();
        for state in &mut self.seats {
            state.mixer.set_geometry_transmission(None);
        }
        for (_, mixer) in &mut self.round_mixers {
            mixer.set_geometry_transmission(None);
        }
        self.round_mixers.clear();
        if let Some(mut device) = self.device.take() {
            let _ = device.close();
        }
        self.detached_output = None;
    }
}

impl Drop for UnifiedAudio<'_> {
    fn drop(&mut self) {
        self.close();
    }
}

/// One headless frame produced by [`UnifiedAudioEngine::run_frame`].
#[derive(Clone, Debug, PartialEq)]
pub struct AudioFrame {
    /// Interleaved stereo PCM at the engine sample rate.
    pub samples: Vec<i16>,
    /// Frames mixed into `samples`.
    pub frames: i64,
    /// Engine sample clock after the mix (`UnifiedAudio::sample_clock`).
    pub sample_clock: i64,
    /// Voice clock after the mix (`UnifiedAudio::voice_clock`).
    pub voice_clock: AudioVoiceClock,
}

/// One device submission produced by [`UnifiedAudioEngine::submit_frame`].
#[derive(Clone, Debug, PartialEq)]
pub struct AudioSubmission {
    /// Frames mixed and queued by this submission (`pump` result).
    pub submitted_frames: i64,
    /// Device queue depth after submission.
    pub queued_frames: i64,
    /// Engine sample clock after submission.
    pub sample_clock: i64,
    /// Output state after submission (`detached`/`paused`/`playing`/`closed`).
    pub output_state: &'static str,
}

/// Live audio engine: a [`UnifiedAudio`] voice core driven over a
/// [`SoundBank`], executing whole presentation frames (loop bracket,
/// music update, seat mixing, output submission) the way
/// `ApplicationAudio` drives `UnifiedAudio` + `SoundBank` in
/// `app/bootstrap/audio.ts`. Unresolvable sounds are silence (the
/// source `S_LoadSound` skip), never frame failures. The full
/// [`UnifiedAudio`] surface is reachable through `Deref`/`DerefMut`
/// and [`UnifiedAudioEngine::audio_mut`].
pub struct UnifiedAudioEngine<'a> {
    audio: UnifiedAudio<'a>,
    bank: SoundBank,
}

impl<'a> UnifiedAudioEngine<'a> {
    /// Engine with an empty sound bank.
    pub fn new(options: UnifiedAudioOptions) -> Result<Self, String> {
        Ok(Self {
            audio: UnifiedAudio::new(options)?,
            bank: SoundBank::new(),
        })
    }

    /// Engine over a prepared sound bank.
    pub fn with_bank(options: UnifiedAudioOptions, bank: SoundBank) -> Result<Self, String> {
        Ok(Self {
            audio: UnifiedAudio::new(options)?,
            bank,
        })
    }

    /// Engine from existing parts.
    pub fn from_parts(audio: UnifiedAudio<'a>, bank: SoundBank) -> Self {
        Self { audio, bank }
    }

    /// Split back into the voice core and the bank.
    pub fn into_parts(self) -> (UnifiedAudio<'a>, SoundBank) {
        (self.audio, self.bank)
    }

    pub fn audio(&self) -> &UnifiedAudio<'a> {
        &self.audio
    }

    pub fn audio_mut(&mut self) -> &mut UnifiedAudio<'a> {
        &mut self.audio
    }

    pub fn bank(&self) -> &SoundBank {
        &self.bank
    }

    pub fn bank_mut(&mut self) -> &mut SoundBank {
        &mut self.bank
    }

    /// `SoundBank.beginRegistration`: restart the touched set.
    pub fn begin_registration(&mut self) {
        self.bank.begin_registration();
    }

    /// `SoundBank.endRegistration`: sweep untouched registrations.
    pub fn end_registration(&mut self) {
        self.bank.end_registration();
    }

    /// `SoundBank.register` over pre-resolved bytes; `false` is the
    /// silence result (missing/undecodable/non-mono).
    pub fn register(
        &mut self,
        resource: &str,
        name: &str,
        bytes: &[u8],
        family: SoundFamily,
    ) -> bool {
        self.bank
            .register(resource, name, bytes, family.into())
            .is_some()
    }

    /// `SoundBank.register` over an already-decoded sound.
    pub fn register_decoded(
        &mut self,
        resource: &str,
        name: &str,
        pcm: PcmSound,
        family: SoundFamily,
    ) -> bool {
        self.bank
            .register_decoded(resource, name, pcm, family.into())
            .is_some()
    }

    /// `SoundBank.registerSexedSound` over the `content.open` host step.
    pub fn register_sexed_sound(
        &mut self,
        base: &str,
        model: &str,
        open: crate::sound_bank::SoundOpener<'_>,
    ) -> bool {
        self.bank.register_sexed_sound(base, model, open).is_some()
    }

    /// Resolve a registered sound by resource into an engine asset.
    pub fn resolve(&self, resource: &str, family: SoundFamily) -> Option<SoundAsset> {
        self.bank
            .get(resource, family.into())
            .map(|asset| SoundAsset {
                name: asset.name.clone(),
                pcm: asset.pcm.clone(),
            })
    }

    /// Resolve a registered sound by source name into an engine asset.
    pub fn resolve_named(&self, name: &str, family: SoundFamily) -> Option<SoundAsset> {
        self.bank
            .find_by_name(name, family.into())
            .map(|asset| SoundAsset {
                name: asset.name.clone(),
                pcm: asset.pcm.clone(),
            })
    }

    /// Play a bank sound resolved by resource. A miss plays nothing
    /// and returns `Ok(0)`, matching the bank's silence contract.
    #[allow(clippy::too_many_arguments)]
    pub fn play_resource(
        &mut self,
        resource: &str,
        family: SoundFamily,
        owner: Option<ProviderId>,
        actor: Option<ActorId>,
        origin: SoundOrigin,
        audience: AudioAudience,
        channel: i64,
        volume: f64,
        attenuation: f64,
    ) -> Result<i64, String> {
        let Some(sound) = self.resolve(resource, family) else {
            return Ok(0);
        };
        self.audio.play(&PlaySound {
            owner,
            sound,
            family,
            actor,
            origin,
            audience,
            channel,
            volume,
            attenuation,
            delay_seconds: None,
            server_milliseconds: None,
        })
    }

    /// Play a bank sound resolved by source name.
    #[allow(clippy::too_many_arguments)]
    pub fn play_named(
        &mut self,
        name: &str,
        family: SoundFamily,
        owner: Option<ProviderId>,
        actor: Option<ActorId>,
        origin: SoundOrigin,
        audience: AudioAudience,
        channel: i64,
        volume: f64,
        attenuation: f64,
    ) -> Result<i64, String> {
        let Some(sound) = self.resolve_named(name, family) else {
            return Ok(0);
        };
        self.audio.play(&PlaySound {
            owner,
            sound,
            family,
            actor,
            origin,
            audience,
            channel,
            volume,
            attenuation,
            delay_seconds: None,
            server_milliseconds: None,
        })
    }

    /// Start/refresh a bank loop resolved by resource.
    #[allow(clippy::too_many_arguments)]
    pub fn loop_resource(
        &mut self,
        resource: &str,
        family: SoundFamily,
        owner: Option<ProviderId>,
        actor: ActorId,
        origin: SoundOrigin,
        audience: AudioAudience,
        volume: f64,
        attenuation: f64,
        velocity: Vec3,
        frame_number: i64,
        lifetime: LoopLifetime,
    ) -> Result<bool, String> {
        let Some(sound) = self.resolve(resource, family) else {
            return Ok(false);
        };
        self.audio.r#loop(&LoopSound {
            owner,
            sound,
            family,
            actor,
            origin,
            audience,
            volume,
            attenuation,
            velocity,
            frame_number,
            lifetime,
        })?;
        Ok(true)
    }

    /// Start/refresh a bank loop resolved by source name.
    #[allow(clippy::too_many_arguments)]
    pub fn loop_named(
        &mut self,
        name: &str,
        family: SoundFamily,
        owner: Option<ProviderId>,
        actor: ActorId,
        origin: SoundOrigin,
        audience: AudioAudience,
        volume: f64,
        attenuation: f64,
        velocity: Vec3,
        frame_number: i64,
        lifetime: LoopLifetime,
    ) -> Result<bool, String> {
        let Some(sound) = self.resolve_named(name, family) else {
            return Ok(false);
        };
        self.audio.r#loop(&LoopSound {
            owner,
            sound,
            family,
            actor,
            origin,
            audience,
            volume,
            attenuation,
            velocity,
            frame_number,
            lifetime,
        })?;
        Ok(true)
    }

    /// Add a bank static sound resolved by source name (`Ok(false)`
    /// when unregistered or the mixer refuses it).
    #[allow(clippy::too_many_arguments)]
    pub fn add_static_named(
        &mut self,
        seat: &SeatId,
        name: &str,
        family: SoundFamily,
        origin: Vec3,
        volume: f64,
        attenuation: f64,
        key: i64,
    ) -> Result<bool, String> {
        let Some(sound) = self.resolve_named(name, family) else {
            return Ok(false);
        };
        self.audio
            .add_static_sound(seat, &sound, origin, volume, attenuation, key)
    }

    /// `SoundBank.openMusic` + `MusicPlayer.start` + `attachMusic`:
    /// open pre-resolved music bytes and start them on `target`.
    /// `Ok(false)` is the missing/foreign-track silence result.
    #[allow(clippy::too_many_arguments)]
    pub fn play_music(
        &mut self,
        target: AudioStreamTarget,
        bytes: Option<&[u8]>,
        source: Option<&ContentId>,
        actual_content: &ContentId,
        path: &str,
        family: SoundFamily,
        volume_mode: MusicVolumeMode,
    ) -> Result<bool, String> {
        let Some(stream) = open_music(bytes, source, actual_content, path) else {
            return Ok(false);
        };
        let mut player = MusicPlayer::new(i64::from(self.audio.sample_rate), family, volume_mode);
        player.start(Box::new(stream) as BoxStream, None);
        self.audio.attach_music(target, player)?;
        Ok(true)
    }

    /// Open the buffered (no-SDL) output so [`Self::submit_frame`]
    /// executes live against an in-memory device queue.
    pub fn open_buffered_output(
        &mut self,
        device_name: Option<String>,
        buffer_frames: Option<i64>,
    ) -> Result<(), String> {
        let mut factory = BufferedAudioDeviceFactory {
            device_names: device_name.iter().cloned().collect(),
        };
        self.audio.open_device(
            AudioDeviceOptions {
                device_name,
                buffer_frames,
            },
            &mut factory,
        )
    }

    /// Frame start: clear last frame's loops (`beginLoopFrame`).
    /// Hosts then issue this frame's play/loop requests.
    pub fn begin_frame(&mut self) {
        self.audio.begin_loop_frame();
    }

    /// Execute one headless frame: publish source loops, advance
    /// music, then mix `frames` of seat/stream/music PCM.
    pub fn run_frame(&mut self, frames: i64) -> Result<AudioFrame, String> {
        self.audio.end_loop_frame()?;
        self.audio.update_music();
        let samples = self.audio.mix(frames)?;
        Ok(AudioFrame {
            samples,
            frames,
            sample_clock: self.audio.sample_clock(),
            voice_clock: self.audio.voice_clock(),
        })
    }

    /// Execute one device frame: publish source loops, advance music,
    /// then mix and submit through `pump` (lookahead-sized, encoded
    /// for the device format, retained-tail bookkeeping included).
    pub fn submit_frame(
        &mut self,
        ahead_frames: Option<i64>,
        measured_work_ms: f64,
    ) -> Result<AudioSubmission, String> {
        self.audio.end_loop_frame()?;
        self.audio.update_music();
        let submitted_frames = self.audio.pump(ahead_frames, measured_work_ms)?;
        Ok(AudioSubmission {
            submitted_frames,
            queued_frames: self.audio.queued_frames(),
            sample_clock: self.audio.sample_clock(),
            output_state: self.audio.output_state(),
        })
    }
}

impl<'a> std::ops::Deref for UnifiedAudioEngine<'a> {
    type Target = UnifiedAudio<'a>;

    fn deref(&self) -> &Self::Target {
        &self.audio
    }
}

impl<'a> std::ops::DerefMut for UnifiedAudioEngine<'a> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.audio
    }
}
