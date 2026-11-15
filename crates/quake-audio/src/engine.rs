// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified audio engine (port of `src/audio/engine.ts`).
//!
//! The engine owns one [`AudioMixer`] voice core per listener seat plus
//! acoustic state (reverb, underwater, environment) and orchestrates actor
//! entity allocation, loops, streams, music and the final PCM summation.
//!
//! The SDL output device (`platform/audio.ts`) is not yet ported, so the
//! device-bound members (`open_device`, `select_output`, `detach_output`,
//! `pump`, `prepare_output_transfer`) are absent; getters that read device
//! state report the detached/no-device form exactly as the TS does when no
//! device is open. `pending_output` and `queued_pcm` stay empty until the
//! SDL phase. `mix_output` is pure (format/stream resampling) and is kept,
//! though only the SDL phase calls it.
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

use crate::environments::{AudioTraceQuery, EnvironmentReverb, ReverbEnvironment};
use crate::mixer::{AudioMixer, SourceLoopEntry, VoiceOrigin};
use crate::music::MusicPlayer;
use crate::output::{audio_output_format, AudioOutputFormat, DEFAULT_AUDIO_OUTPUT_FORMAT};
use crate::reverb::{StereoReverb, UnderwaterFilter};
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
use std::collections::HashMap;
use std::rc::Rc;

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
    format: AudioOutputFormat,
    output_stream: RawAudioStream,
    output_source_frame: i64,
    closed: bool,
    paused: bool,
    effects_gain: f64,
    frame: i64,
    // Pump-loop state; read only once the SDL phase lands.
    #[allow(dead_code)]
    output_started: bool,
    #[allow(dead_code)]
    output_handoff_pending: bool,
    previous_pump_frame: Option<i64>,
    pump_intervals: BoundedQueue<i64>,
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

    /// No-device voice clock: queued PCM is empty without an SDL output.
    pub fn voice_clock(&self) -> AudioVoiceClock {
        AudioVoiceClock {
            output_sample: self.frame.max(0),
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

    /// Pure resampling leg of `pump`; only the SDL phase calls it.
    pub fn mix_output(&mut self, frames: i64) -> Result<Vec<i16>, String> {
        if self.format.sample_rate == i64::from(self.sample_rate)
            && !self.output_stream.initialized()
        {
            self.output_source_frame += frames;
            return self.mix(frames);
        }
        let source_sample = self.output_source_frame;
        let source_frames = ((frames as f64 * f64::from(self.sample_rate))
            / self.format.sample_rate as f64)
            .ceil()
            .max(1.0) as i64;
        let samples = self.mix(source_frames)?;
        self.output_source_frame += source_frames;
        let chunk = StreamPcm {
            samples: StreamSamples::I16(samples),
            channels: 2,
            sample_rate: i64::from(self.sample_rate),
            source_sample,
            reset_stream: false,
        };
        let mut chunk = Some(chunk);
        let mut refill = move || chunk.take();
        let output = self.output_stream.mix(frames, 1.0, Some(&mut refill))?;
        Ok(output.iter().map(|value| encode_i16(*value)).collect())
    }

    pub fn output_format(&self) -> AudioOutputFormat {
        self.format
    }

    pub fn sample_clock(&self) -> i64 {
        self.frame
    }

    pub fn queued_frames(&self) -> i64 {
        0
    }

    pub fn selected_output(&self) -> Option<String> {
        None
    }

    pub fn pending_output(&self) -> Vec<i16> {
        Vec::new()
    }

    pub fn output_state(&self) -> &'static str {
        if self.closed {
            "closed"
        } else {
            "detached"
        }
    }

    pub fn output_configuration(&self) -> Option<AudioOutputFormat> {
        None
    }

    pub fn pause(&mut self, paused: bool) -> Result<(), String> {
        self.check()?;
        self.paused = paused;
        self.previous_pump_frame = None;
        self.pump_intervals.clear();
        // Without a device there is nothing to pause or resume.
        Ok(())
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
    }
}

impl Drop for UnifiedAudio<'_> {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests;
