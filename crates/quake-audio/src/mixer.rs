// SPDX-License-Identifier: GPL-2.0-or-later
//! PCM mixing translated from id Software's snd_mix.c, snd_dma.c, and
//! snd_mem.c. Port of `src/audio/mixer.ts`. All math matches TS exactly,
//! including fround (f32) at the same call sites.

use crate::source_paint::write_linear_blast_stereo16_f64;
use crate::types::{
    dot3, fround, source_sound_channel, spatialize_sound_origin, AudioVoiceEvent, Axis,
    SharedSoundChannel, SoundChannelCommand, Vec3f64, VoiceStopReason,
};
use crate::wav::PcmSound;
use std::collections::HashMap;

/// `SOUND_TIME_EPOCH` in `audio/mixer.ts`.
pub const SOUND_TIME_EPOCH: i64 = 0x40000000;

const _SOUND_ATTENUATE: f64 = 0.0008;
const RAW_SAMPLE_CAPACITY: usize = 16384;
const PAINTBUFFER_SIZE: usize = 4096;
const SND_CHUNK_SIZE: f64 = 1024.0;

fn int32(value: f64) -> i32 {
    value as i32
}

fn require_positive_integer(value: i64, name: &str) {
    assert!(value > 0, "{name} must be a positive safe integer");
}

fn require_entity(entity: i64, limit: usize) {
    assert!(
        entity >= 0 && entity < limit as i64,
        "entity must be an integer from 0 through {}",
        limit - 1
    );
}

fn require_channel(channel: i64) {
    assert!(
        int32(channel as f64) as i64 == channel,
        "channel must be a signed 32-bit integer"
    );
}

fn require_frame_number(frame_number: i64) {
    assert!(
        int32(frame_number as f64) as i64 == frame_number,
        "frame number must be a signed 32-bit integer"
    );
}

fn require_channel_volume(volume: i64) {
    assert!(
        (0..=255).contains(&volume),
        "channel volume must be an integer from 0 through 255"
    );
}

fn require_gain(gain: f64, name: &str) {
    assert!(
        gain.is_finite() && gain >= 0.0,
        "{name} must be a finite nonnegative number"
    );
}

fn checked_sample(samples: &[i16], index: f64) -> i16 {
    let index = index as usize;
    samples[index]
}

fn validate_sound(sound: &PcmSound, allow_stereo: bool, sample_rate: i64, frame_count: i64) {
    require_positive_integer(sample_rate, "PCM sample rate");
    if allow_stereo {
        assert!(
            frame_count >= 0,
            "PCM frame count must be a nonnegative safe integer"
        );
    } else {
        require_positive_integer(frame_count, "PCM frame count");
    }
    assert!(
        sound.channels == 1 || sound.channels == 2,
        "PCM channel count must be one or two"
    );
    if !allow_stereo {
        assert!(
            sound.channels == 1,
            "sound effects must be mono, matching Quake S_LoadSound"
        );
    }
    let expected = frame_count * sound.channels as i64;
    assert!(
        sound.samples.len() as i64 == expected,
        "PCM has {} samples, expected {expected}",
        sound.samples.len()
    );
    if let Some(loop_start) = sound.loop_start {
        assert!(
            (loop_start as i64) >= 0 && (loop_start as i64) < frame_count,
            "PCM loop start is outside the sound"
        );
    }
}

/// `PreparedSound` in `audio/mixer.ts`.
#[derive(Clone, Debug)]
#[allow(clippy::too_many_arguments)]
pub struct PreparedSound {
    pub sound: PcmSound,
    pub step256: f64,
    pub output_frames: usize,
}

/// `VoicePolicy` in `audio/mixer.ts`.
#[derive(Clone, Debug)]
pub struct VoicePolicy {
    pub attenuation: f64,
    pub distance_offset: f64,
    pub stereo_scale: f64,
    pub unattenuated_mono: bool,
    pub loop_start: Option<usize>,
    pub synchronized_gain_limit: Option<i64>,
    pub role: VoiceRole,
    pub key: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VoiceRole {
    Effect,
    Static,
    Ambient,
    EntityLoop,
}

/// `VoiceOrigin` in `audio/mixer.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum VoiceOrigin {
    Local,
    Fixed { position: Vec3f64 },
    Entity { entity: i64 },
}

/// `StereoVolume` in `audio/mixer.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StereoVolume {
    pub left: f64,
    pub right: f64,
}

impl StereoVolume {
    pub fn new(left: f64, right: f64) -> Self {
        Self { left, right }
    }
}

/// `Start` in `OneShotVoice`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VoiceStart {
    Pending,
    Started { sample: i64 },
    Scheduled { sample: i64, order: i64 },
}

/// One entry of `S_UpdateAmbientSounds`' synchronized loop list.
pub type SourceLoopEntry = (u8, i64, PcmSound, Vec3f64, f64, Option<f64>);

/// `OneShotVoice` in `audio/mixer.ts`.
#[derive(Clone, Debug)]
pub struct OneShotVoice {
    pub voice_id: u64,
    pub notification: Notification,
    pub prepared: PreparedSound,
    pub entity: i64,
    pub channel: Option<SharedSoundChannel>,
    pub policy: Option<VoicePolicy>,
    pub origin: VoiceOrigin,
    pub volume: i64,
    pub stereo_volume: StereoVolume,
    pub start: VoiceStart,
    pub allocated_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Notification {
    Pending,
    Started,
    Stopped,
}

/// `LoopVoice` in `audio/mixer.ts`.
#[derive(Clone, Debug)]
pub struct LoopVoice {
    pub prepared: PreparedSound,
    pub entity: i64,
    pub velocity: Vec3f64,
    pub volume: i64,
    pub lifetime: LoopLifetime,
    pub active: bool,
    pub doppler: bool,
    pub doppler_scale: f64,
    pub old_doppler_scale: f64,
    pub frame_number: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LoopLifetime {
    Frame,
    Persistent,
}

/// `LoopMix` in `audio/mixer.ts`.
#[derive(Clone, Debug)]
pub struct LoopMix {
    pub prepared: PreparedSound,
    pub left_volume: i64,
    pub right_volume: i64,
    pub doppler: bool,
    pub doppler_scale: f64,
    pub old_doppler_scale: f64,
}

/// Position-to-gain transmission callback (occlusion probe result).
pub type TransmissionFn = Box<dyn Fn(Vec3f64) -> f64>;

/// `AudioMixer` in `audio/mixer.ts`: PCM mixing with a borrowed allocation
/// clock and no device ownership.
pub struct AudioMixer {
    pub output_rate: u32,
    pub output_channels: u32,
    pub capacity: usize,
    pub raw_capacity: usize,
    effects_volume: f64,
    next_voice: u64,
    voice_observer: Option<Box<dyn FnMut(AudioVoiceEvent)>>,
    transmission: Option<TransmissionFn>,
    transmission_cache: HashMap<String, f64>,
    doppler_enabled: bool,
    listener_entity: i64,
    listener_origin: Vec3f64,
    listener_axis: Axis,
    entity_positions: Vec<Vec3f64>,
    entity_capacity: usize,
    voices: Vec<Option<OneShotVoice>>,
    free_channels: Vec<usize>,
    loops: HashMap<i64, LoopVoice>,
    loop_channels: Vec<LoopMix>,
    raw_samples: Vec<i32>,
    paint_scratch: Vec<f64>,
    painted_time: i64,
    source_begin_offset: i64,
    source_schedule_order: i64,
    sound_time: i64,
    raw_end_time: i64,
    enabled: bool,
    start_time_us: Box<dyn Fn() -> f64>,
    s_show: i32,
    s_testsound: i32,
    s_doppler: Option<i32>,
    developer: i32,
    console_output: Option<Box<dyn FnMut(String)>>,
}

impl AudioMixer {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        output_rate: u32,
        milliseconds: Box<dyn Fn() -> f64>,
        capacity: usize,
        output_channels: u32,
        entity_capacity: usize,
    ) -> Self {
        require_positive_integer(output_rate as i64, "output rate");
        require_positive_integer(capacity as i64, "channel capacity");
        require_positive_integer(entity_capacity as i64, "entity capacity");
        Self {
            output_rate,
            output_channels,
            capacity,
            raw_capacity: RAW_SAMPLE_CAPACITY,
            effects_volume: 0.8,
            next_voice: 0,
            voice_observer: None,
            transmission: None,
            transmission_cache: HashMap::new(),
            doppler_enabled: true,
            listener_entity: 0,
            listener_origin: Vec3f64::default(),
            listener_axis: [
                Vec3f64 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: 1.0,
                    z: 0.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            ],
            entity_positions: vec![Vec3f64::default(); entity_capacity],
            entity_capacity,
            voices: (0..capacity).map(|_| None).collect(),
            free_channels: (0..capacity).rev().collect(),
            loops: HashMap::new(),
            loop_channels: Vec::new(),
            raw_samples: vec![0; RAW_SAMPLE_CAPACITY * 2],
            paint_scratch: vec![0.0; PAINTBUFFER_SIZE * 2],
            painted_time: 0,
            source_begin_offset: 0,
            source_schedule_order: 0,
            sound_time: 0,
            raw_end_time: 0,
            enabled: true,
            start_time_us: milliseconds,
            s_show: 0,
            s_testsound: 0,
            s_doppler: None,
            developer: 0,
            console_output: None,
        }
    }

    pub fn set_voice_observer(&mut self, observer: Option<Box<dyn FnMut(AudioVoiceEvent)>>) {
        self.voice_observer = observer;
    }

    fn allocate_voice_id(&mut self) -> u64 {
        self.next_voice += 1;
        self.next_voice
    }

    pub fn bind_console_output(&mut self, output: Box<dyn FnMut(String)>) {
        self.console_output = Some(output);
    }

    pub fn set_geometry_transmission(&mut self, transmission: Option<TransmissionFn>) {
        self.transmission = transmission;
        self.transmission_cache.clear();
    }

    fn transmit(&mut self, position: Vec3f64, volume: StereoVolume) -> StereoVolume {
        if self.transmission.is_none() || (volume.left == 0.0 && volume.right == 0.0) {
            return volume;
        }
        let key = format!("{},{},{}", position.x, position.y, position.z);
        let gain = match self.transmission_cache.get(&key) {
            Some(gain) => *gain,
            None => {
                let gain = (self.transmission.as_ref().unwrap())(position);
                self.transmission_cache.insert(key, gain);
                gain
            }
        };
        if gain == 1.0 {
            volume
        } else {
            StereoVolume {
                left: (volume.left * gain).trunc(),
                right: (volume.right * gain).trunc(),
            }
        }
    }

    fn voice_started(&mut self, voice: &mut OneShotVoice) {
        if voice.notification != Notification::Pending {
            return;
        }
        if !matches!(voice.start, VoiceStart::Started { .. }) {
            return;
        }
        voice.notification = Notification::Started;
        let started_sample = match voice.start {
            VoiceStart::Started { sample } => sample,
            _ => unreachable!(),
        };
        let event = AudioVoiceEvent::Start {
            voice_id: voice.voice_id,
            sound: voice.prepared.sound.clone(),
            output_sample: self.painted_time,
            sample_rate: self.output_rate,
            source_offset_seconds: ((self.painted_time - started_sample).max(0) as f64)
                / self.output_rate as f64,
        };
        if let Some(observer) = self.voice_observer.as_mut() {
            observer(event);
        }
    }

    fn voice_stopped(&mut self, voice: &mut OneShotVoice, reason: VoiceStopReason, sample: i64) {
        if voice.notification != Notification::Started {
            return;
        }
        voice.notification = Notification::Stopped;
        if let Some(observer) = self.voice_observer.as_mut() {
            observer(AudioVoiceEvent::Stop {
                voice_id: voice.voice_id,
                output_sample: sample,
                reason,
            });
        }
    }

    pub fn sample_clock(&self) -> i64 {
        self.painted_time
    }

    pub fn sound_clock(&self) -> i64 {
        self.sound_time
    }

    pub fn playback_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_playback_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn set_sound_cvars(
        &mut self,
        s_show: i32,
        s_testsound: i32,
        s_doppler: Option<i32>,
        developer: i32,
    ) {
        self.s_show = s_show;
        self.s_testsound = s_testsound;
        self.s_doppler = s_doppler;
        self.developer = developer;
    }

    pub fn channel_volumes(&self) -> Vec<(PcmSound, StereoVolume)> {
        let mut out = Vec::new();
        for voice in self.voices.iter().flatten() {
            if matches!(voice.start, VoiceStart::Scheduled { .. }) {
                continue;
            }
            if voice.stereo_volume.left == 0.0 && voice.stereo_volume.right == 0.0 {
                continue;
            }
            out.push((voice.prepared.sound.clone(), voice.stereo_volume));
        }
        out
    }

    pub fn select_time(&mut self, sound_time: i64, paint_time: i64) {
        assert!(
            sound_time >= self.sound_time,
            "sound time must advance monotonically and paint time must be a safe integer"
        );
        self.sound_time = sound_time;
        self.painted_time = paint_time;
    }

    pub fn rebase_time(&mut self, delivered_time: i64) -> i64 {
        assert!(
            delivered_time > self.sound_time && delivered_time >= SOUND_TIME_EPOCH,
            "sound epoch rebase requires advancing delivery beyond a complete epoch"
        );
        let offset =
            (delivered_time as f64 / SOUND_TIME_EPOCH as f64).trunc() as i64 * SOUND_TIME_EPOCH;
        let paint_time = self.painted_time - offset;
        self.sound_time = delivered_time - offset;
        self.painted_time = paint_time;
        // The raw PCM allocation survives the source stop, but its old
        // absolute-frame tags cannot establish overwritten history in this
        // new clock epoch.
        self.sound_time
    }

    pub fn raw_end(&self) -> i64 {
        self.raw_end_time
    }

    pub fn set_listener(&mut self, entity: i64, origin: Vec3f64, axis: Axis) {
        self.transmission_cache.clear();
        if !self.enabled {
            return;
        }
        assert!(
            int32(entity as f64) as i64 == entity,
            "listener entity must be a signed 32-bit integer"
        );
        self.listener_entity = entity;
        self.listener_origin = origin;
        self.listener_axis = axis;
        // S_Respatialize owns these cells; painting must not observe newer
        // entity positions until the next respatialization.
        let active: Vec<usize> = self
            .voices
            .iter()
            .enumerate()
            .filter(|(_, voice)| {
                voice
                    .as_ref()
                    .is_some_and(|voice| !matches!(voice.start, VoiceStart::Scheduled { .. }))
            })
            .map(|(index, _)| index)
            .collect();
        for index in active {
            let mut voice = self.voices[index].take().unwrap();
            if voice.policy.is_none() {
                let origin = voice.origin.clone();
                let entity = voice.entity;
                let volume = voice.volume;
                voice.stereo_volume = self.spatialize_values(entity, &origin, volume);
            } else {
                voice.stereo_volume = self.policy_spatialize_values(&voice);
            }
            self.voices[index] = Some(voice);
        }
        self.loop_channels = self.collect_loop_mixes();
    }

    fn spatialize_values(
        &mut self,
        entity: i64,
        origin: &VoiceOrigin,
        volume: i64,
    ) -> StereoVolume {
        if matches!(origin, VoiceOrigin::Local) || entity == self.listener_entity {
            return StereoVolume::new(volume as f64, volume as f64);
        }
        let position = self.resolve_origin(origin);
        self.spatialize_origin_values(position, volume as f64)
    }

    fn policy_spatialize_values(&mut self, voice: &OneShotVoice) -> StereoVolume {
        let policy = voice.policy.as_ref().unwrap();
        if policy.role == VoiceRole::Ambient {
            return voice.stereo_volume;
        }
        if matches!(voice.origin, VoiceOrigin::Local) || voice.entity == self.listener_entity {
            return StereoVolume::new(voice.volume as f64, voice.volume as f64);
        }
        let position = self.resolve_origin(&voice.origin);
        let delta = Vec3f64 {
            x: position.x - self.listener_origin.x,
            y: position.y - self.listener_origin.y,
            z: position.z - self.listener_origin.z,
        };
        let distance = crate::types::length3(delta);
        let pan = if distance == 0.0 {
            0.0
        } else {
            -dot3(delta, self.listener_axis[1]) / distance
        };
        let gain = voice.volume as f64
            * (1.0 - (distance - policy.distance_offset).max(0.0) * policy.attenuation);
        let mono =
            self.output_channels == 1 || (policy.unattenuated_mono && policy.attenuation == 0.0);
        let volume = StereoVolume::new(
            (gain
                * if mono {
                    1.0
                } else {
                    policy.stereo_scale * (1.0 - pan)
                })
            .trunc()
            .max(0.0),
            (gain
                * if mono {
                    1.0
                } else {
                    policy.stereo_scale * (1.0 + pan)
                })
            .trunc()
            .max(0.0),
        );
        if policy.attenuation == 0.0 {
            volume
        } else {
            self.transmit(position, volume)
        }
    }

    pub fn update_entity_position(&mut self, entity: i64, origin: Vec3f64) {
        require_entity(entity, self.entity_capacity);
        self.entity_positions[entity as usize] = origin;
    }

    pub fn set_effects_volume(&mut self, volume: f64) {
        let gain = (fround(fround(volume) * 255.0)).trunc();
        assert!(
            (i32::MIN..=i32::MAX).contains(&(gain as i32)),
            "effects volume has an undefined signed-int gain conversion"
        );
        self.effects_volume = fround(volume);
    }

    pub fn set_music_volume(&mut self, volume: f64) {
        require_gain(volume, "music volume");
    }

    pub fn set_doppler_enabled(&mut self, enabled: bool) {
        self.doppler_enabled = enabled;
    }

    pub fn start_local_sound(
        &mut self,
        sound: PcmSound,
        channel: i64,
        source_name: Option<&str>,
    ) -> bool {
        require_channel(channel);
        self.start_shared_sound(
            sound,
            self.listener_entity,
            VoiceOrigin::Entity {
                entity: self.listener_entity,
            },
            127,
            source_sound_channel(crate::types::SoundFamily::Q3, channel),
            source_name,
        )
    }

    pub fn start_sound(
        &mut self,
        sound: PcmSound,
        entity: i64,
        channel: i64,
        origin: VoiceOrigin,
        volume: i64,
        source_name: Option<&str>,
    ) -> bool {
        if !self.enabled {
            return false;
        }
        require_channel(channel);
        let command = source_sound_channel(crate::types::SoundFamily::Q3, channel);
        self.start_shared_sound_with_command(sound, entity, origin, volume, command, source_name)
    }

    pub fn start_shared_sound(
        &mut self,
        sound: PcmSound,
        entity: i64,
        origin: VoiceOrigin,
        volume: i64,
        channel_command: SoundChannelCommand,
        source_name: Option<&str>,
    ) -> bool {
        self.start_shared_sound_with_command(
            sound,
            entity,
            origin,
            volume,
            channel_command,
            source_name,
        )
    }

    fn start_shared_sound_with_command(
        &mut self,
        sound: PcmSound,
        entity: i64,
        origin: VoiceOrigin,
        volume: i64,
        channel_command: SoundChannelCommand,
        source_name: Option<&str>,
    ) -> bool {
        if !self.enabled {
            return false;
        }
        validate_sound(
            &sound,
            false,
            sound.sample_rate as i64,
            sound.frame_count as i64,
        );
        if matches!(origin, VoiceOrigin::Fixed { .. }) {
            assert!(
                int32(entity as f64) as i64 == entity,
                "fixed-origin entity must be a signed 32-bit integer"
            );
        } else {
            assert!(
                entity >= 0 && entity <= self.entity_capacity as i64,
                "entity must be an integer from 0 through {}",
                self.entity_capacity
            );
        }
        require_channel_volume(volume);
        let prepared = self.prepare(&sound);
        // S_StartSound prints after memory preparation, before either clock read
        // or duplicate/allocation decision, including sounds that will be dropped.
        if self.diagnostic_setting("s_show") == 1 {
            assert!(
                source_name.is_some() && self.console_output.is_some(),
                "Sound start diagnostics require a registered name and console output"
            );
            let source_name = source_name.unwrap();
            (self.console_output.as_mut().unwrap())(format!(
                "{} : {}\n",
                self.painted_time, source_name
            ));
            if !self.enabled {
                panic!("Sound playback ended during start diagnostics");
            }
        }
        let time = self.allocation_time();
        let mut same_sound_count = 0;
        // The native loop increments ch and also indexes ch[i], reading beyond
        // s_channels. Scan each actual slot once instead of reproducing that UB.
        for voice in self.voices.iter().flatten() {
            if voice.policy.is_some() || voice.entity != entity || voice.prepared.sound != sound {
                continue;
            }
            if int32((time - voice.allocated_at) as f64) < 50 {
                return false;
            }
            same_sound_count += 1;
        }
        let allowed = if entity == self.listener_entity { 8 } else { 4 };
        if same_sound_count > allowed {
            return false;
        }
        self.replace_channel(entity, &channel_command, false, VoiceStopReason::Replaced);
        let acquired = self.acquire_channel();
        let channel = acquired.0;
        // Sample the allocation clock again when reusing a free slot.
        let allocated_at = if acquired.1 {
            self.allocation_time()
        } else {
            time
        };
        self.voices[channel] = Some(OneShotVoice {
            voice_id: self.allocate_voice_id(),
            notification: Notification::Pending,
            prepared,
            entity,
            channel: match channel_command {
                SoundChannelCommand::Channel(ref channel) => Some(channel.clone()),
                _ => None,
            },
            policy: None,
            origin: origin.clone(),
            volume,
            stereo_volume: StereoVolume::new(volume as f64, volume as f64),
            start: VoiceStart::Pending,
            allocated_at,
        });
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_q1_sound(
        &mut self,
        sound: PcmSound,
        entity: i64,
        origin: VoiceOrigin,
        volume: f64,
        attenuation: f64,
        command: SoundChannelCommand,
        random: Option<Box<dyn FnMut() -> f64>>,
    ) -> bool {
        self.admit_source_sound(
            sound,
            entity,
            origin,
            volume,
            attenuation,
            command,
            VoicePolicy {
                attenuation: attenuation / 1000.0,
                distance_offset: 0.0,
                stereo_scale: 1.0,
                unattenuated_mono: false,
                loop_start: None,
                synchronized_gain_limit: None,
                role: VoiceRole::Effect,
                key: 0,
            },
            random,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_q2_sound(
        &mut self,
        sound: PcmSound,
        entity: i64,
        origin: VoiceOrigin,
        volume: f64,
        attenuation: f64,
        delay_seconds: f64,
        server_milliseconds: Option<f64>,
        command: SoundChannelCommand,
    ) -> bool {
        if !self.enabled {
            return false;
        }
        let server = server_milliseconds
            .unwrap_or((self.painted_time as f64 * 1000.0) / self.output_rate as f64)
            * 0.001
            * self.output_rate as f64;
        assert!(
            delay_seconds.is_finite() && server.is_finite(),
            "Invalid source sound timestamp"
        );
        let mut offset = self.source_begin_offset;
        let mut begin = (server + offset as f64).trunc() as i64;
        if begin < self.painted_time {
            begin = self.painted_time;
            offset = (begin as f64 - server).trunc() as i64;
        } else if begin as f64 > self.painted_time as f64 + 0.3 * self.output_rate as f64 {
            begin = (self.painted_time as f64 + 0.1 * self.output_rate as f64).trunc() as i64;
            offset = (begin as f64 - server).trunc() as i64;
        } else {
            offset -= 10;
        }
        let begin = if delay_seconds == 0.0 {
            self.painted_time
        } else {
            (begin as f64 + delay_seconds * self.output_rate as f64).trunc() as i64
        };
        let scheduled = VoiceStart::Scheduled {
            sample: begin,
            order: self.source_schedule_order,
        };
        let accepted = self.admit_source_sound(
            sound,
            entity,
            origin,
            volume,
            attenuation,
            command,
            VoicePolicy {
                attenuation: attenuation * if attenuation == 3.0 { 0.001 } else { 0.0005 },
                distance_offset: 80.0,
                stereo_scale: 0.5,
                unattenuated_mono: true,
                loop_start: None,
                synchronized_gain_limit: None,
                role: VoiceRole::Effect,
                key: 0,
            },
            None,
            Some(scheduled),
        );
        if accepted {
            self.source_begin_offset = offset;
            self.source_schedule_order += 1;
        }
        accepted
    }

    #[allow(clippy::too_many_arguments)]
    fn admit_source_sound(
        &mut self,
        sound: PcmSound,
        entity: i64,
        origin: VoiceOrigin,
        volume: f64,
        attenuation: f64,
        command: SoundChannelCommand,
        policy: VoicePolicy,
        random: Option<Box<dyn FnMut() -> f64>>,
        scheduled: Option<VoiceStart>,
    ) -> bool {
        let mut random = random;
        if !self.enabled {
            return false;
        }
        validate_sound(
            &sound,
            false,
            sound.sample_rate as i64,
            sound.frame_count as i64,
        );
        assert!(
            sound.channels == 1 && sound.frame_count >= 1,
            "Source effects require nonempty mono PCM"
        );
        assert!(
            volume.is_finite() && volume >= 0.0 && attenuation.is_finite() && attenuation >= 0.0,
            "Invalid source sound gain or attenuation"
        );
        let ratio = sound.sample_rate as f64 / self.output_rate as f64;
        let output_frames = (sound.frame_count as f64 / ratio).trunc();
        assert!(output_frames >= 1.0, "Sound resamples to zero frames");
        let prepared = PreparedSound {
            sound: sound.clone(),
            step256: ratio * 256.0,
            output_frames: output_frames as usize,
        };
        let marker = policy.loop_start.or(sound
            .loop_start
            .map(|loop_start| (loop_start as f64 / ratio).trunc() as usize));
        if let Some(marker) = marker {
            assert!(marker < prepared.output_frames, "Sound loop outside PCM");
        }
        let mut offset = 0i64;
        if random.is_some()
            && self.voices.iter().flatten().any(|voice| {
                voice
                    .policy
                    .as_ref()
                    .is_some_and(|policy| policy.role == VoiceRole::Effect)
                    && voice.prepared.sound == sound
                    && voice.start_sample() == self.painted_time
            })
        {
            let Some(random) = random.as_mut() else {
                unreachable!()
            };
            let value = random();
            assert!(
                value.fract() == 0.0 && value >= 0.0,
                "Sound random source must return a nonnegative integer"
            );
            offset = ((value as i64) % (0.1 * self.output_rate as f64).trunc().max(1.0) as i64)
                .min(prepared.output_frames as i64 - 1)
                .max(0);
        }
        let mut voice = OneShotVoice {
            voice_id: self.allocate_voice_id(),
            notification: Notification::Pending,
            prepared: prepared.clone(),
            entity,
            channel: match command {
                SoundChannelCommand::Channel(ref channel) => Some(channel.clone()),
                _ => None,
            },
            policy: Some(VoicePolicy {
                loop_start: marker,
                ..policy.clone()
            }),
            origin,
            volume: (volume * 255.0).trunc() as i64,
            stereo_volume: StereoVolume::new(0.0, 0.0),
            start: match scheduled {
                Some(start) => start,
                None => VoiceStart::Started {
                    sample: if policy.role == VoiceRole::EntityLoop {
                        0
                    } else {
                        self.painted_time - offset
                    },
                },
            },
            allocated_at: self.allocation_time(),
        };
        if scheduled.is_none() {
            voice.stereo_volume = self.policy_spatialize_values(&voice);
        }
        if scheduled.is_none()
            && policy.role == VoiceRole::Effect
            && voice.stereo_volume.left == 0.0
            && voice.stereo_volume.right == 0.0
        {
            return false;
        }
        if scheduled.is_none() {
            self.replace_channel(entity, &command, false, VoiceStopReason::Replaced);
        }
        let acquired = self.acquire_channel();
        self.voices[acquired.0] = Some(voice);
        let mut stored = self.voices[acquired.0].take().unwrap();
        self.voice_started(&mut stored);
        self.voices[acquired.0] = Some(stored);
        true
    }

    pub fn add_static_sound(
        &mut self,
        sound: PcmSound,
        origin: Vec3f64,
        volume: f64,
        attenuation: f64,
        key: i64,
    ) -> bool {
        assert!(
            sound.loop_start.is_some(),
            "Static sound requires a WAV loop marker"
        );
        self.admit_source_sound(
            sound,
            -1,
            VoiceOrigin::Fixed { position: origin },
            volume / 255.0,
            attenuation,
            SoundChannelCommand::Auto,
            VoicePolicy {
                attenuation: attenuation / 64000.0,
                distance_offset: 0.0,
                stereo_scale: 1.0,
                unattenuated_mono: false,
                loop_start: None,
                synchronized_gain_limit: None,
                role: VoiceRole::Static,
                key,
            },
            None,
            None,
        )
    }

    pub fn remove_static_sound(&mut self, key: i64) {
        let indices: Vec<usize> =
            self.voices
                .iter()
                .enumerate()
                .filter(|(_, voice)| {
                    voice.as_ref().is_some_and(|voice| {
                        voice.policy.as_ref().is_some_and(|policy| {
                            policy.role == VoiceRole::Static && policy.key == key
                        })
                    })
                })
                .map(|(index, _)| index)
                .collect();
        for index in indices {
            self.free_channel(index, VoiceStopReason::Stopped);
        }
    }

    pub fn update_ambient(
        &mut self,
        sounds: &[PcmSound],
        levels: &[f64],
        elapsed_seconds: f64,
        level: f64,
        fade: f64,
    ) {
        if !self.enabled {
            return;
        }
        for key in 0..2 {
            let sound = sounds.get(key);
            let amount = levels.get(key);
            let mut index = self.voices.iter().position(|voice| {
                voice.as_ref().is_some_and(|voice| {
                    voice.policy.as_ref().is_some_and(|policy| {
                        policy.role == VoiceRole::Ambient && policy.key == key as i64
                    })
                })
            });
            if sound.is_none() || amount.is_none() || level == 0.0 {
                if let Some(index) = index {
                    self.free_channel(index, VoiceStopReason::Stopped);
                }
                continue;
            }
            if index.is_none()
                || self.voices[index.unwrap()].as_ref().unwrap().prepared.sound != *sound.unwrap()
            {
                if let Some(old) = index {
                    self.free_channel(old, VoiceStopReason::Stopped);
                }
                self.admit_source_sound(
                    sound.unwrap().clone(),
                    -1,
                    VoiceOrigin::Local,
                    0.0,
                    0.0,
                    SoundChannelCommand::Auto,
                    VoicePolicy {
                        attenuation: 0.0,
                        distance_offset: 0.0,
                        stereo_scale: 1.0,
                        unattenuated_mono: false,
                        loop_start: Some(0),
                        synchronized_gain_limit: None,
                        role: VoiceRole::Ambient,
                        key: key as i64,
                    },
                    None,
                    None,
                );
                index = self.voices.iter().position(|voice| {
                    voice.as_ref().is_some_and(|voice| {
                        voice.policy.as_ref().is_some_and(|policy| {
                            policy.role == VoiceRole::Ambient && policy.key == key as i64
                        })
                    })
                });
            }
            let index = index.expect("Ambient voice admission failed");
            let voice = self.voices[index].as_mut().unwrap();
            let target = if level * amount.unwrap() < 8.0 {
                0.0
            } else {
                level * amount.unwrap()
            };
            let current = voice.stereo_volume.left;
            let step = (elapsed_seconds * fade).max(0.0);
            let gain = if current < target {
                target.min(current + step)
            } else {
                target.max(current - step)
            };
            voice.stereo_volume = StereoVolume::new(gain, gain);
        }
    }

    pub fn set_source_loop_sounds(&mut self, entries: &[SourceLoopEntry]) {
        let indices: Vec<usize> = self
            .voices
            .iter()
            .enumerate()
            .filter(|(_, voice)| {
                voice.as_ref().is_some_and(|voice| {
                    voice
                        .policy
                        .as_ref()
                        .is_some_and(|policy| policy.role == VoiceRole::EntityLoop)
                })
            })
            .map(|(index, _)| index)
            .collect();
        for index in indices {
            self.free_channel(index, VoiceStopReason::Stopped);
        }
        for &(family, entity, ref sound, origin, volume, attenuation) in entries {
            let attenuation = attenuation.unwrap_or(1.0);
            let is_q1 = family == 1;
            self.admit_source_sound(
                sound.clone(),
                entity,
                VoiceOrigin::Fixed { position: origin },
                volume,
                attenuation,
                SoundChannelCommand::Auto,
                VoicePolicy {
                    attenuation: attenuation * if is_q1 { 0.001 } else { 0.003 },
                    distance_offset: if is_q1 { 0.0 } else { 80.0 },
                    stereo_scale: if is_q1 { 1.0 } else { 0.5 },
                    unattenuated_mono: !is_q1,
                    loop_start: Some(0),
                    synchronized_gain_limit: if is_q1 { None } else { Some(255) },
                    role: VoiceRole::EntityLoop,
                    key: entity,
                },
                None,
                None,
            );
        }
    }

    pub fn update_looping_sound(
        &mut self,
        sound: PcmSound,
        entity: i64,
        origin: Vec3f64,
        velocity: Vec3f64,
        frame_number: i64,
        volume: Option<i64>,
    ) {
        if !self.enabled {
            return;
        }
        validate_sound(
            &sound,
            false,
            sound.sample_rate as i64,
            sound.frame_count as i64,
        );
        require_entity(entity, self.entity_capacity);
        require_frame_number(frame_number);
        require_channel_volume(volume.unwrap_or(127));
        let prepared = self.prepare(&sound);
        if prepared.output_frames == 0 {
            panic!("loop sound has length 0");
        }
        let previous = self.loops.get(&entity).cloned();
        self.entity_positions[entity as usize] = origin;
        let mut doppler = false;
        let mut doppler_scale = 1.0f64;
        let mut old_doppler_scale = 1.0f64;
        let doppler_enabled = self.doppler_enabled && self.s_doppler.is_none_or(|value| value != 0);
        let velocity_squared = dot3(velocity, velocity);
        if doppler_enabled && velocity_squared > 0.0 {
            doppler = true;
            let listener_position = self.position_for_entity(self.listener_entity);
            let before = Vec3f64 {
                x: listener_position.x - origin.x,
                y: listener_position.y - origin.y,
                z: listener_position.z - origin.z,
            };
            let after = Vec3f64 {
                x: listener_position.x - (origin.x + velocity.x),
                y: listener_position.y - (origin.y + velocity.y),
                z: listener_position.z - (origin.z + velocity.z),
            };
            let distance_before = dot3(before, before);
            let distance_after = dot3(after, after);
            // The source resets dopplerScale to 1 before reading it into oldDopplerScale.
            if previous
                .as_ref()
                .is_some_and(|previous| (previous.frame_number + 1) == frame_number)
            {
                old_doppler_scale = 1.0;
            }
            doppler_scale = fround(distance_after / fround(distance_before * fround(100.0)));
            if !doppler_scale.is_finite() {
                doppler_scale = 1.0;
            }
            if doppler_scale <= 1.0 {
                doppler = false;
            }
        }
        self.loops.insert(
            entity,
            LoopVoice {
                prepared,
                entity,
                velocity,
                volume: volume.unwrap_or(127),
                lifetime: LoopLifetime::Frame,
                active: true,
                doppler,
                doppler_scale,
                old_doppler_scale,
                frame_number,
            },
        );
    }

    pub fn update_real_looping_sound(
        &mut self,
        sound: PcmSound,
        entity: i64,
        origin: Vec3f64,
        velocity: Vec3f64,
        volume: Option<i64>,
    ) {
        if !self.enabled {
            return;
        }
        validate_sound(
            &sound,
            false,
            sound.sample_rate as i64,
            sound.frame_count as i64,
        );
        require_entity(entity, self.entity_capacity);
        require_channel_volume(volume.unwrap_or(90));
        let prepared = self.prepare(&sound);
        if prepared.output_frames == 0 {
            panic!("loop sound has length 0");
        }
        let previous = self.loops.get(&entity).cloned();
        self.entity_positions[entity as usize] = origin;
        self.loops.insert(
            entity,
            LoopVoice {
                prepared,
                entity,
                velocity,
                volume: volume.unwrap_or(90),
                lifetime: LoopLifetime::Persistent,
                active: true,
                doppler: false,
                doppler_scale: previous
                    .as_ref()
                    .map_or(1.0, |previous| previous.doppler_scale),
                old_doppler_scale: previous
                    .as_ref()
                    .map_or(1.0, |previous| previous.old_doppler_scale),
                frame_number: previous
                    .as_ref()
                    .map_or(0, |previous| previous.frame_number),
            },
        );
    }

    pub fn clear_looping_sounds(&mut self, kill_all: bool) {
        for (entity, loop_voice) in self.loops.iter_mut() {
            if kill_all
                || loop_voice.lifetime == LoopLifetime::Frame
                || loop_voice.prepared.output_frames == 0
            {
                loop_voice.active = false;
            }
            let _ = entity;
        }
        self.loop_channels = Vec::new();
    }

    pub fn stop_looping_sound(&mut self, entity: i64) {
        require_entity(entity, self.entity_capacity);
        if let Some(loop_voice) = self.loops.get_mut(&entity) {
            loop_voice.active = false;
        }
    }

    pub fn stop_channel(&mut self, entity: i64, channel: i64) {
        let command = source_sound_channel(crate::types::SoundFamily::Q3, channel);
        self.replace_channel(entity, &command, false, VoiceStopReason::Stopped);
    }

    pub fn stop_shared_channel(&mut self, entity: i64, channel: Option<SharedSoundChannel>) {
        match channel {
            None => {
                if let Some(index) = self.voices.iter().position(|voice| {
                    voice.as_ref().is_some_and(|voice| {
                        voice.entity == entity
                            && voice.channel.is_none()
                            && (voice.policy.is_none()
                                || voice
                                    .policy
                                    .as_ref()
                                    .is_some_and(|policy| policy.role == VoiceRole::Effect))
                    })
                }) {
                    self.free_channel(index, VoiceStopReason::Stopped);
                }
            }
            Some(channel) => {
                let command = SoundChannelCommand::Channel(channel);
                self.replace_channel(entity, &command, true, VoiceStopReason::Stopped);
            }
        }
    }

    fn replace_channel(
        &mut self,
        entity: i64,
        command: &SoundChannelCommand,
        cancel_scheduled: bool,
        reason: VoiceStopReason,
    ) {
        let indices: Vec<usize> = self
            .voices
            .iter()
            .enumerate()
            .filter(|(_, voice)| {
                voice.as_ref().is_some_and(|voice| {
                    (cancel_scheduled || !matches!(voice.start, VoiceStart::Scheduled { .. }))
                        && voice.entity == entity
                        && (voice.policy.is_none()
                            || voice
                                .policy
                                .as_ref()
                                .is_some_and(|policy| policy.role == VoiceRole::Effect))
                        && (matches!(command, SoundChannelCommand::ReplaceActor)
                            || voice.channel.as_ref()
                                == match command {
                                    SoundChannelCommand::Channel(channel) => Some(channel),
                                    _ => None,
                                })
                })
            })
            .map(|(index, _)| index)
            .collect();
        for index in indices {
            self.free_channel(index, reason);
            if matches!(command, SoundChannelCommand::ReplaceActor) {
                return;
            }
        }
    }

    pub fn entity_active(&self, entity: i64) -> bool {
        self.loops
            .get(&entity)
            .is_some_and(|loop_voice| loop_voice.active)
            || self
                .voices
                .iter()
                .flatten()
                .any(|voice| voice.entity == entity)
    }

    pub fn stop_entity(&mut self, entity: i64) {
        require_entity(entity, self.entity_capacity);
        let indices: Vec<usize> = self
            .voices
            .iter()
            .enumerate()
            .filter(|(_, voice)| voice.as_ref().is_some_and(|voice| voice.entity == entity))
            .map(|(index, _)| index)
            .collect();
        for index in indices {
            self.free_channel(index, VoiceStopReason::Stopped);
        }
        self.stop_looping_sound(entity);
    }

    pub fn stop_all(&mut self) {
        self.reset_channels();
        self.source_begin_offset = 0;
        self.source_schedule_order = 0;
        self.loops.clear();
        self.loop_channels = Vec::new();
        self.entity_positions.fill(Vec3f64::default());
        self.clear_raw();
    }

    pub fn clear_sound_buffer(&mut self) {
        self.loops.clear();
        self.loop_channels = Vec::new();
        self.entity_positions.fill(Vec3f64::default());
        self.reset_channels();
        self.raw_end_time = 0;
    }

    pub fn clear_raw(&mut self) {
        self.raw_end_time = self.painted_time;
    }

    pub fn reset_raw_to_sound_time(&mut self) {
        self.raw_end_time = self.sound_time;
    }

    pub fn stop_raw(&mut self) {
        self.raw_end_time = 0;
    }

    pub fn queue_raw(&mut self, sound: PcmSound, volume: f64) {
        if !self.enabled {
            return;
        }
        validate_sound(
            &sound,
            true,
            sound.sample_rate as i64,
            sound.frame_count as i64,
        );
        require_gain(volume, "raw volume");
        let integer_volume = (fround(volume) * 256.0).trunc() as i64;
        assert!(
            (i32::MIN as i64..=i32::MAX as i64).contains(&integer_volume),
            "raw volume has an undefined signed-int gain conversion"
        );
        self.begin_raw_write();
        let output_frames = self.raw_output_frames(&sound);
        self.append_raw(&sound, integer_volume as i32, output_frames);
        if self.raw_end_time > self.sound_time + RAW_SAMPLE_CAPACITY as i64 {
            self.raw_debug_print(&format!(
                "S_RawSamples: overflowed {} > {}\n",
                self.raw_end_time, self.sound_time
            ));
        }
    }

    fn raw_output_frames(&self, sound: &PcmSound) -> usize {
        let scale = fround(sound.sample_rate as f64 / self.output_rate as f64);
        if sound.channels == 2 && scale == 1.0 {
            return sound.frame_count;
        }
        let mut output_frames = (sound.frame_count as f64 / scale).ceil() as usize;
        while output_frames > 0
            && (fround((output_frames - 1) as f64 * scale).trunc() as usize) >= sound.frame_count
        {
            output_frames -= 1;
        }
        while (fround(output_frames as f64 * scale).trunc() as usize) < sound.frame_count {
            output_frames += 1;
        }
        output_frames
    }

    fn begin_raw_write(&mut self) {
        if self.raw_end_time < self.sound_time {
            self.raw_debug_print(&format!(
                "S_RawSamples: resetting minimum: {} < {}\n",
                self.raw_end_time, self.sound_time
            ));
            self.raw_end_time = self.sound_time;
        }
    }

    fn raw_debug_print(&mut self, text: &str) {
        if self.developer == 0 {
            return;
        }
        assert!(
            self.console_output.is_some(),
            "Raw sound diagnostics require console output"
        );
        (self.console_output.as_mut().unwrap())(text.to_string());
    }

    fn append_raw(&mut self, sound: &PcmSound, integer_volume: i32, count: usize) {
        let scale = fround(sound.sample_rate as f64 / self.output_rate as f64);
        for offset in 0..count {
            let source_frame = if sound.channels == 2 && scale == 1.0 {
                offset
            } else {
                (fround(offset as f64 * scale).trunc()) as usize
            };
            let destination = (self.raw_end_time as usize) & (RAW_SAMPLE_CAPACITY - 1);
            self.raw_end_time += 1;
            let source_index = source_frame * sound.channels as usize;
            let left = checked_sample(&sound.samples, source_index as f64);
            let right = if sound.channels == 1 {
                left
            } else {
                checked_sample(&sound.samples, (source_index + 1) as f64)
            };
            self.raw_samples[destination * 2] = left as i32 * integer_volume;
            self.raw_samples[destination * 2 + 1] = right as i32 * integer_volume;
        }
    }

    pub fn mix(&mut self, frames: usize) -> Vec<i16> {
        self.mix_range(self.painted_time, self.painted_time + frames as i64, true)
    }

    pub fn mix_range(&mut self, start_frame: i64, end_frame: i64, consume: bool) -> Vec<i16> {
        let frames = (end_frame - start_frame) as usize;
        let sample_count = frames * 2;
        let mut output = vec![0i16; sample_count];
        self.painted_time = start_frame;
        self.scan_channel_starts();
        let effects_gain = (fround(self.effects_volume) * 255.0).trunc();
        while self.painted_time < end_frame {
            self.issue_scheduled_sounds();
            let mut count = (PAINTBUFFER_SIZE as i64).min(end_frame - self.painted_time);
            for voice in self.voices.iter().flatten() {
                if let VoiceStart::Scheduled { sample, .. } = voice.start {
                    count = count.min(sample - self.painted_time);
                }
            }
            let mut paint_buf = std::mem::take(&mut self.paint_scratch);
            if paint_buf.len() < count as usize * 2 {
                paint_buf.resize(count as usize * 2, 0.0);
            }
            let paint = &mut paint_buf[..count as usize * 2];
            for value in paint.iter_mut() {
                *value = 0.0;
            }
            self.paint_raw(paint, count as usize);
            let mut merged: Vec<usize> = Vec::new();
            for voice_index in 0..self.voices.len() {
                let voice = match self.voices[voice_index].as_ref() {
                    Some(voice) => voice,
                    None => continue,
                };
                if matches!(voice.start, VoiceStart::Scheduled { .. })
                    || merged.contains(&voice_index)
                {
                    continue;
                }
                if matches!(voice.start, VoiceStart::Pending) {
                    panic!("Channel scan left a pending sound");
                }
                let mut stereo_volume = voice.stereo_volume;
                if let Some(gain_limit) = voice
                    .policy
                    .as_ref()
                    .and_then(|policy| policy.synchronized_gain_limit)
                {
                    let mut left = stereo_volume.left;
                    let mut right = stereo_volume.right;
                    merged.push(voice_index);
                    for candidate_index in 0..self.voices.len() {
                        let candidate = match self.voices[candidate_index].as_ref() {
                            Some(candidate) => candidate,
                            None => continue,
                        };
                        if merged.contains(&candidate_index)
                            || !matches!(candidate.start, VoiceStart::Started { .. })
                            || candidate.policy.as_ref().is_some_and(|policy| {
                                policy.synchronized_gain_limit != Some(gain_limit)
                            })
                            || candidate.prepared.sound != voice.prepared.sound
                        {
                            continue;
                        }
                        if candidate.policy.is_none() {
                            continue;
                        }
                        merged.push(candidate_index);
                        left += candidate.stereo_volume.left;
                        right += candidate.stereo_volume.right;
                    }
                    stereo_volume = StereoVolume::new(
                        (gain_limit as f64).min(left),
                        (gain_limit as f64).min(right),
                    );
                }
                if stereo_volume.left == 0.0 && stereo_volume.right == 0.0 {
                    continue;
                }
                let first_offset = self.painted_time - voice.start_sample();
                let output_frames = voice.prepared.output_frames;
                let loop_start = voice.policy.as_ref().and_then(|policy| policy.loop_start);
                for output_frame in 0..count {
                    let mut sound_frame = first_offset + output_frame;
                    if let Some(loop_start) = loop_start {
                        if sound_frame as usize >= output_frames {
                            sound_frame = loop_start as i64
                                + ((sound_frame - output_frames as i64)
                                    % (output_frames as i64 - loop_start as i64));
                        }
                    }
                    if sound_frame < 0 || sound_frame as usize >= output_frames {
                        continue;
                    }
                    let sample = self.effect_sample(&voice.prepared, sound_frame as f64);
                    self.paint_effect(
                        paint,
                        output_frame as usize,
                        sample as f64,
                        stereo_volume,
                        effects_gain,
                    );
                }
            }
            let loop_channels = self.loop_channels.clone();
            for loop_mix in &loop_channels {
                self.paint_loop(paint, count as usize, loop_mix, effects_gain);
            }
            // S_TransferPaintBuffer replaces each completed source paint block.
            if self.diagnostic_setting("s_testsound") != 0 {
                for frame in 0..count {
                    let sample =
                        (((self.painted_time + frame) as f64 * 0.1).sin() * 20000.0 * 256.0)
                            .trunc();
                    paint[frame as usize * 2] = sample;
                    paint[frame as usize * 2 + 1] = sample;
                }
            }
            let output_offset = ((self.painted_time - start_frame) * 2) as usize;
            write_linear_blast_stereo16_f64(paint, &mut output[output_offset..], paint.len());
            self.paint_scratch = paint_buf;
            self.painted_time += count;
            let ended: Vec<usize> = self
                .voices
                .iter()
                .enumerate()
                .filter(|(_, voice)| {
                    voice.as_ref().is_some_and(|voice| {
                        matches!(voice.start, VoiceStart::Started { .. })
                            && (voice.policy.is_none()
                                || voice
                                    .policy
                                    .as_ref()
                                    .is_none_or(|policy| policy.loop_start.is_none()))
                            && voice.start_sample() + voice.prepared.output_frames as i64
                                <= self.painted_time
                    })
                })
                .map(|(index, _)| index)
                .collect();
            for index in ended {
                if let Some(mut voice) = self.voices[index].take() {
                    // S_Update only marks ended voices; scanChannelStarts at
                    // the next mix frees the slot.
                    let end = voice.start_sample() + voice.prepared.output_frames as i64;
                    self.voice_stopped(&mut voice, VoiceStopReason::Ended, end);
                    self.voices[index] = Some(voice);
                }
            }
        }
        if consume {
            self.sound_time = end_frame;
        }
        output
    }

    fn diagnostic_setting(&self, name: &str) -> i32 {
        match name {
            "s_show" => self.s_show,
            "s_testsound" => self.s_testsound,
            _ => panic!("Missing sound cvar {name}"),
        }
    }

    fn prepare(&self, sound: &PcmSound) -> PreparedSound {
        let scale = fround(sound.sample_rate as f64 / self.output_rate as f64);
        let output_frames = (fround(sound.frame_count as f64) / scale).trunc();
        PreparedSound {
            sound: sound.clone(),
            step256: (scale * 256.0).trunc(),
            output_frames: output_frames as usize,
        }
    }

    fn allocation_time(&self) -> i64 {
        let time = (self.start_time_us)();
        assert!(
            time.fract() == 0.0 && (i32::MIN as i64..=i32::MAX as i64).contains(&(time as i64)),
            "sound allocation clock requires signed-int milliseconds"
        );
        time as i64
    }

    fn reset_channels(&mut self) {
        let painted = self.painted_time;
        let empty = self.empty_voice();
        for index in 0..self.voices.len() {
            if let Some(mut voice) = self.voices[index].take() {
                self.voice_stopped(&mut voice, VoiceStopReason::Stopped, painted);
                self.voices[index] = None;
                let _ = &empty;
            }
        }
        self.free_channels = (0..self.capacity).rev().collect();
        self.raw_debug_print("Channel memory manager started\n");
    }

    fn empty_voice(&self) -> OneShotVoice {
        OneShotVoice {
            voice_id: 0,
            notification: Notification::Stopped,
            prepared: PreparedSound {
                sound: PcmSound {
                    sample_rate: self.output_rate,
                    channels: 1,
                    samples: Vec::new(),
                    frame_count: 0,
                    loop_start: None,
                },
                step256: 0.0,
                output_frames: 0,
            },
            entity: -1,
            channel: None,
            policy: None,
            origin: VoiceOrigin::Local,
            volume: 0,
            stereo_volume: StereoVolume::new(0.0, 0.0),
            start: VoiceStart::Pending,
            allocated_at: 0,
        }
    }

    fn acquire_channel(&mut self) -> (usize, bool) {
        match self.free_channels.pop() {
            Some(free) => (free, true),
            None => {
                let index = self.voices.len();
                self.voices.push(None);
                (index, false)
            }
        }
    }

    fn free_channel(&mut self, index: usize, reason: VoiceStopReason) {
        if let Some(mut voice) = self.voices[index].take() {
            self.voice_stopped(&mut voice, reason, self.painted_time);
        }
        self.free_channels.push(index);
    }

    /// S_ScanChannelStarts is separate from clock selection, including no-paint updates.
    pub fn scan_channel_starts(&mut self) -> bool {
        let mut new_samples = false;
        for index in 0..self.voices.len() {
            let voice = match self.voices[index].as_ref() {
                Some(voice) => voice.clone(),
                None => continue,
            };
            if matches!(voice.start, VoiceStart::Pending) {
                let mut started = voice.clone();
                started.start = VoiceStart::Started {
                    sample: self.painted_time,
                };
                self.voices[index] = Some(started.clone());
                self.voice_started(&mut started.clone());
                new_samples = true;
            } else if matches!(voice.start, VoiceStart::Started { .. })
                && voice
                    .policy
                    .as_ref()
                    .is_none_or(|policy| policy.loop_start.is_none())
                && voice.start_sample() + voice.prepared.output_frames as i64 <= self.painted_time
            {
                let mut voice = voice.clone();
                let end = voice.start_sample() + voice.prepared.output_frames as i64;
                self.voice_stopped(&mut voice, VoiceStopReason::Ended, end);
                self.free_channel(index, VoiceStopReason::Ended);
            }
        }
        new_samples
    }

    fn issue_scheduled_sounds(&mut self) {
        let mut due: Vec<(usize, i64, i64)> = self
            .voices
            .iter()
            .enumerate()
            .filter_map(|(index, voice)| match voice {
                Some(voice) => match voice.start {
                    VoiceStart::Scheduled { sample, order } if sample <= self.painted_time => {
                        Some((index, sample, order))
                    }
                    _ => None,
                },
                None => None,
            })
            .collect();
        due.sort_by_key(|entry| (entry.1, -entry.2));
        for (index, _, _) in due {
            let voice = match self.voices[index].clone() {
                Some(voice) => voice,
                None => continue,
            };
            if !matches!(voice.start, VoiceStart::Scheduled { .. }) {
                continue;
            }
            if let Some(channel) = voice.channel.clone() {
                self.replace_channel(
                    voice.entity,
                    &SoundChannelCommand::Channel(channel),
                    false,
                    VoiceStopReason::Replaced,
                );
            }
            let mut started = voice.clone();
            started.start = VoiceStart::Started {
                sample: self.painted_time,
            };
            started.stereo_volume = self.policy_spatialize_values(&started);
            self.voices[index] = Some(started.clone());
            self.voice_started(&mut started.clone());
        }
    }

    fn position_for_entity(&self, entity: i64) -> Vec3f64 {
        self.entity_positions[entity as usize]
    }

    fn resolve_origin(&mut self, origin: &VoiceOrigin) -> Vec3f64 {
        match origin {
            VoiceOrigin::Local => self.listener_origin,
            VoiceOrigin::Fixed { position } => *position,
            VoiceOrigin::Entity { entity } => {
                require_entity(*entity, self.entity_capacity);
                self.position_for_entity(*entity)
            }
        }
    }

    fn spatialize_origin_values(&mut self, position: Vec3f64, volume: f64) -> StereoVolume {
        let (left, right) = spatialize_sound_origin(
            position,
            self.listener_origin,
            self.listener_axis,
            volume,
            self.output_channels,
        );
        self.transmit(position, StereoVolume::new(left, right))
    }

    fn effect_sample(&self, prepared: &PreparedSound, output_frame: f64) -> i16 {
        let source_frame = ((output_frame as i64 * prepared.step256 as i64) / 256) as f64;
        checked_sample(&prepared.sound.samples, source_frame)
    }

    fn paint_loop(&self, paint: &mut [f64], frames: usize, loop_mix: &LoopMix, effects_gain: f64) {
        let mut output_frame = 0usize;
        while output_frame < frames {
            let absolute_frame = self.painted_time as usize + output_frame;
            let sample_offset = absolute_frame % loop_mix.prepared.output_frames;
            let count =
                (frames - output_frame).min(loop_mix.prepared.output_frames - sample_offset);
            if !self.doppler_enabled || !loop_mix.doppler || loop_mix.doppler_scale == 1.0 {
                let volume =
                    StereoVolume::new(loop_mix.left_volume as f64, loop_mix.right_volume as f64);
                for index in 0..count {
                    let sample =
                        self.effect_sample(&loop_mix.prepared, (sample_offset + index) as f64);
                    self.paint_effect(
                        paint,
                        output_frame + index,
                        sample as f64,
                        volume,
                        effects_gain,
                    );
                }
            } else {
                self.paint_doppler_loop(
                    paint,
                    output_frame,
                    count,
                    sample_offset,
                    loop_mix,
                    effects_gain,
                );
            }
            output_frame += count;
        }
    }

    fn paint_doppler_loop(
        &self,
        paint: &mut [f64],
        output_frame: usize,
        count: usize,
        source_offset: usize,
        loop_mix: &LoopMix,
        effects_gain: f64,
    ) {
        if loop_mix.doppler_scale > SND_CHUNK_SIZE {
            self.paint_wide_doppler_loop(
                paint,
                output_frame,
                count,
                source_offset,
                loop_mix,
                effects_gain,
            );
            return;
        }
        let scaled_offset =
            (fround(source_offset as f64) * loop_mix.old_doppler_scale).trunc() as i64;
        let chunk_count = (loop_mix.prepared.output_frames as f64 / SND_CHUNK_SIZE).ceil() as i64;
        let mut chunk = if scaled_offset < 0 {
            0
        } else {
            scaled_offset / SND_CHUNK_SIZE as i64 % chunk_count
        };
        let mut offset = fround(if scaled_offset < 0 {
            scaled_offset as f64
        } else {
            (scaled_offset as f64) % SND_CHUNK_SIZE
        });
        let left_volume = fround(loop_mix.left_volume as f64 * effects_gain);
        let right_volume = fround(loop_mix.right_volume as f64 * effects_gain);
        for index in 0..count {
            let first = offset.trunc() as i64;
            offset = fround(offset + loop_mix.doppler_scale);
            let last = offset.trunc() as i64;
            let mut sample_total = 0.0;
            for source in first..last {
                if source as f64 == SND_CHUNK_SIZE {
                    chunk = (chunk + 1) % chunk_count;
                    offset = fround(offset - SND_CHUNK_SIZE);
                }
                sample_total = fround(
                    sample_total + self.doppler_sample(&loop_mix.prepared, chunk, source) as f64,
                );
            }
            let divisor = fround(256.0 * (last - first) as f64);
            let left_contribution = fround(fround(sample_total * left_volume) / divisor);
            let right_contribution = fround(fround(sample_total * right_volume) / divisor);
            add_float_paint(paint, (output_frame + index) * 2, left_contribution);
            add_float_paint(paint, (output_frame + index) * 2 + 1, right_contribution);
        }
    }

    fn paint_wide_doppler_loop(
        &self,
        paint: &mut [f64],
        output_frame: usize,
        count: usize,
        source_offset: usize,
        loop_mix: &LoopMix,
        effects_gain: f64,
    ) {
        let prepared = loop_mix.prepared.clone();
        let period =
            ((prepared.output_frames as f64 / SND_CHUNK_SIZE).ceil() * SND_CHUNK_SIZE) as usize;
        let sums = loop_doppler_sums(&prepared);
        let sum = |index: usize| sums[index];
        let cycles = (loop_mix.doppler_scale / period as f64).floor() as usize;
        let remainder = loop_mix.doppler_scale % period as f64;
        let cycle_samples = cycles * period;
        let cycle_total = cycles as f64 * sum(period);
        let mut offset = (source_offset % period) as f64;
        for index in 0..count {
            let end = offset + remainder;
            let first = offset.trunc() as usize;
            let last = end.trunc() as usize;
            let tail = sum(last.min(period)) - sum(first)
                + if last > period {
                    sum(last - period)
                } else {
                    0.0
                };
            let average = (cycle_total + tail) / (cycle_samples as f64 + (last - first) as f64);
            add_float_paint(
                paint,
                (output_frame + index) * 2,
                (average * loop_mix.left_volume as f64 * effects_gain) / 256.0,
            );
            add_float_paint(
                paint,
                (output_frame + index) * 2 + 1,
                (average * loop_mix.right_volume as f64 * effects_gain) / 256.0,
            );
            offset = end % period as f64;
        }
        let _ = sums;
    }

    fn doppler_sample(&self, prepared: &PreparedSound, chunk: i64, sample_offset: i64) -> i16 {
        let output_frame =
            chunk * SND_CHUNK_SIZE as i64 + (sample_offset & (SND_CHUNK_SIZE as i64 - 1));
        // The source reads uninitialized tail storage in the final sndBuffer
        // when Doppler outruns soundLength. Deterministic mixing explicitly
        // stabilizes that undefined memory as zero.
        if output_frame < 0 || output_frame as usize >= prepared.output_frames {
            return 0;
        }
        self.effect_sample(prepared, output_frame as f64)
    }

    fn paint_effect(
        &self,
        paint: &mut [f64],
        output_frame: usize,
        sample: f64,
        volume: StereoVolume,
        effects_gain: f64,
    ) {
        let left_gain = volume.left * effects_gain;
        let right_gain = volume.right * effects_gain;
        add_paint(
            paint,
            output_frame * 2,
            ((sample * left_gain) / 256.0).floor(),
        );
        add_paint(
            paint,
            output_frame * 2 + 1,
            ((sample * right_gain) / 256.0).floor(),
        );
    }

    fn collect_loop_mixes(&mut self) -> Vec<LoopMix> {
        let mut loops: Vec<LoopVoice> = self
            .loops
            .values()
            .filter(|loop_voice| loop_voice.active)
            .cloned()
            .collect();
        loops.sort_by_key(|entry| entry.entity);
        let mut merged: Vec<i64> = Vec::new();
        let mut mixes: Vec<LoopMix> = Vec::new();
        for index in 0..loops.len() {
            let loop_voice = loops[index].clone();
            if merged.contains(&loop_voice.entity) {
                continue;
            }
            let position = self.position_for_entity(loop_voice.entity);
            let volume = self.spatialize_origin_values(position, loop_voice.volume as f64);
            let mut left_volume = volume.left;
            let mut right_volume = volume.right;
            for candidate in loops.iter().skip(index + 1) {
                let candidate = candidate.clone();
                if candidate.doppler || candidate.prepared.sound != loop_voice.prepared.sound {
                    continue;
                }
                merged.push(candidate.entity);
                let candidate_position = self.position_for_entity(candidate.entity);
                let candidate_volume =
                    self.spatialize_origin_values(candidate_position, candidate.volume as f64);
                left_volume += candidate_volume.left;
                right_volume += candidate_volume.right;
            }
            if left_volume == 0.0 && right_volume == 0.0 {
                continue;
            }
            mixes.push(LoopMix {
                prepared: loop_voice.prepared.clone(),
                left_volume: (255.0f64).min(left_volume) as i64,
                right_volume: (255.0f64).min(right_volume) as i64,
                doppler: loop_voice.doppler,
                doppler_scale: loop_voice.doppler_scale,
                old_doppler_scale: loop_voice.old_doppler_scale,
            });
        }
        mixes
    }

    fn paint_raw(&self, paint: &mut [f64], frames: usize) {
        let stop = (self.painted_time as usize + frames).min(self.raw_end_time as usize);
        for absolute_frame in self.painted_time as usize..stop {
            let output_frame = absolute_frame - self.painted_time as usize;
            let raw_index = absolute_frame & (RAW_SAMPLE_CAPACITY - 1);
            paint[output_frame * 2] = self.raw_samples[raw_index * 2] as f64;
            paint[output_frame * 2 + 1] = self.raw_samples[raw_index * 2 + 1] as f64;
        }
    }
}

impl OneShotVoice {
    pub fn start_sample(&self) -> i64 {
        match self.start {
            VoiceStart::Started { sample } => sample,
            VoiceStart::Scheduled { sample, .. } => sample,
            VoiceStart::Pending => 0,
        }
    }
}

fn loop_doppler_sums(prepared: &PreparedSound) -> Vec<f64> {
    let period =
        ((prepared.output_frames as f64 / SND_CHUNK_SIZE).ceil() * SND_CHUNK_SIZE) as usize;
    let mut sums = vec![0.0; period + 1];
    let mut total = 0.0;
    for frame in 0..period {
        // Retain the common sampler's deterministic zero-filled final chunk.
        if frame < prepared.output_frames {
            total += effect_sample(prepared, frame as f64);
        }
        sums[frame + 1] = total;
    }
    sums
}

fn effect_sample(prepared: &PreparedSound, output_frame: f64) -> f64 {
    let source_frame = ((output_frame as i64 * prepared.step256 as i64) / 256) as f64;
    checked_sample(&prepared.sound.samples, source_frame) as f64
}

fn checked_paint(paint: &[f64], index: usize) -> f64 {
    paint[index]
}

fn add_paint(paint: &mut [f64], index: usize, contribution: f64) {
    paint[index] = checked_paint(paint, index) + contribution;
}

fn add_float_paint(paint: &mut [f64], index: usize, contribution: f64) {
    paint[index] = checked_paint(paint, index) + contribution.trunc();
}

#[cfg(test)]
mod tests;
