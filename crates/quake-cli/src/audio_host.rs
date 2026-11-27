// SPDX-License-Identifier: GPL-2.0-or-later
//! Live audio output host bridging `quake-audio`'s [`UnifiedAudio`] + [`MusicPlayer`]
//! to `quake-platform`'s [`NativeSdlAudioDevice`] and [`NativeVorbisDecoder`]
//! (with silent buffered fallback for headless runs).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use quake_audio::engine::{
    AudioAudience, AudioDevice, AudioDeviceError, AudioDeviceFactory, AudioDeviceOptions,
    AudioDeviceState, AudioListener, AudioStreamTarget, BufferedAudioDevice, PlaySound, SoundAsset,
    SoundOrigin, UnifiedAudio, UnifiedAudioOptions,
};
use quake_audio::geometry::{geometry_transmission, AudioGeometryHit};
use quake_audio::music::{BoxStream, MusicPlayer, MusicVolumeMode, PcmStream, SharedStream};
use quake_audio::output::{AudioOutputFormat, EncodedPcm, DEFAULT_AUDIO_OUTPUT_FORMAT};
use quake_audio::realtime::{
    geometry_occlusion_lpf, probe_acoustic_environment, spsc_channel, AcousticEnvironment,
    AcousticProbeHit, RealtimeAudioCommand, RealtimeAudioMixer, SharedPcmClip, SpatialVoiceProfile,
    SpscConsumer, SpscProducer,
};
use quake_audio::streams::MemoryPcmStream;
use quake_audio::types::SoundFamily;
use quake_audio::wav::{decode_q3_wav, decode_quake_wav, PcmSound};
use quake_cli::catalog_reader::CatalogSceneAssetReader;
use quake_content::catalog_index::SyncInstalledCatalog;
use quake_contracts::content::GameFamily;
use quake_contracts::identity::{create_identity_owner, ActorId, IdentityOwner, SeatId};
use quake_contracts::math::{Axis, Vec3};
use quake_platform::sdl::{SdlAudioOptions, SdlAudioState};
use quake_platform::sdl_audio_native::NativeSdlAudioDevice;
use quake_platform::vorbis_native::NativeVorbisDecoder;
use quake_render::textures::SceneAssetReader;

/// Adapter implementing `quake-audio`'s [`AudioDevice`] over `NativeSdlAudioDevice`.
pub struct SdlAudioDeviceAdapter {
    inner: NativeSdlAudioDevice,
}

impl AudioDevice for SdlAudioDeviceAdapter {
    fn queued_frames(&self) -> Result<i64, String> {
        self.inner.queued_frames()
    }

    fn playback_frames(&self) -> Result<i64, String> {
        self.inner.playback_frames()
    }

    fn queue(&mut self, pcm: &EncodedPcm) -> Result<(), String> {
        match pcm {
            EncodedPcm::I16(samples) => self.inner.queue_i16(samples),
            EncodedPcm::U8(samples) => self.inner.queue_u8(samples),
        }
    }

    fn clear(&mut self) -> Result<(), String> {
        self.inner.clear()
    }

    fn pause(&mut self) -> Result<(), String> {
        self.inner.pause()
    }

    fn resume(&mut self) -> Result<(), String> {
        self.inner.resume()
    }

    fn state(&self) -> AudioDeviceState {
        match self.inner.state() {
            SdlAudioState::Paused => AudioDeviceState::Paused,
            SdlAudioState::Playing => AudioDeviceState::Playing,
            SdlAudioState::Closed => AudioDeviceState::Closed,
        }
    }

    fn device_name(&self) -> Option<String> {
        self.inner.device_name.clone()
    }

    fn sample_rate(&self) -> i64 {
        self.inner.sample_rate
    }

    fn channels(&self) -> u16 {
        u16::from(self.inner.channels)
    }

    fn sample_bits(&self) -> u16 {
        u16::from(self.inner.sample_bits)
    }

    fn buffer_frames(&self) -> i64 {
        self.inner.buffer_frames
    }

    fn max_queued_frames(&self) -> i64 {
        self.inner.max_queued_frames
    }

    fn removed(&self) -> Result<bool, String> {
        Ok(false)
    }

    fn close(&mut self) -> Result<(), String> {
        self.inner.close()
    }
}

/// Streaming OGG Vorbis [`PcmStream`] backed by [`NativeVorbisDecoder`].
struct NativeVorbisStream {
    decoder: NativeVorbisDecoder,
    pos_frames: usize,
}

impl NativeVorbisStream {
    fn open_bytes(bytes: Vec<u8>) -> Result<Self, String> {
        let decoder = NativeVorbisDecoder::open_bytes(bytes)?;
        Ok(Self {
            decoder,
            pos_frames: 0,
        })
    }
}

impl PcmStream for NativeVorbisStream {
    fn sample_rate(&self) -> u32 {
        self.decoder.sample_rate
    }

    fn channels(&self) -> u16 {
        u16::from(self.decoder.channels)
    }

    fn frame_count(&self) -> usize {
        self.decoder.total_frames.max(0) as usize
    }

    fn position_frames(&self) -> usize {
        self.pos_frames
    }

    fn read(&mut self, max_frames: i64) -> Result<Option<PcmSound>, String> {
        let want = max_frames.clamp(1, 65536) as usize;
        let Some(samples) = self.decoder.read(want)? else {
            return Ok(None);
        };
        let ch = usize::from(self.decoder.channels).max(1);
        let frames = samples.len() / ch;
        self.pos_frames += frames;
        Ok(Some(PcmSound {
            sample_rate: self.decoder.sample_rate,
            channels: u16::from(self.decoder.channels),
            samples,
            frame_count: frames,
            loop_start: None,
        }))
    }

    fn seek(&mut self, frame: i64) -> Result<(), String> {
        self.decoder.seek(frame)?;
        self.pos_frames = frame.max(0) as usize;
        Ok(())
    }

    fn close(&mut self) {
        self.decoder.close();
    }

    fn stream_identity(&self) -> *const () {
        self as *const Self as *const ()
    }
}

/// Factory opening a real SDL2 hardware audio device, or falling back to an
/// in-memory buffered sink when no audio driver is available.
pub struct NativeOrSilentAudioFactory {
    pub allow_hardware: bool,
    pub opened_hardware: bool,
}

impl AudioDeviceFactory for NativeOrSilentAudioFactory {
    fn open(
        &mut self,
        options: AudioDeviceOptions,
        format: AudioOutputFormat,
    ) -> Result<Box<dyn AudioDevice>, AudioDeviceError> {
        if self.allow_hardware {
            let sdl_opts = SdlAudioOptions {
                sample_rate: format.sample_rate,
                channels: format.channels as u8,
                sample_bits: format.sample_bits as u8,
                device_name: options.device_name.clone(),
                buffer_frames: options.buffer_frames.unwrap_or(1024),
            };
            if let Ok(device) = NativeSdlAudioDevice::open(sdl_opts) {
                self.opened_hardware = true;
                return Ok(Box::new(SdlAudioDeviceAdapter { inner: device }));
            }
        }
        self.opened_hardware = false;
        let buffered = BufferedAudioDevice::new(options, format)?;
        Ok(Box::new(buffered))
    }

    fn output_device_names(&self) -> Vec<String> {
        if self.allow_hardware {
            NativeSdlAudioDevice::output_device_names()
        } else {
            Vec::new()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct SoundCacheKey {
    family: u8,
    bank: String,
    path: String,
}

fn family_tag(family: GameFamily) -> u8 {
    match family {
        GameFamily::Q1 => 1,
        GameFamily::Q2 => 2,
        GameFamily::Q3 => 3,
    }
}

/// Unified continuous [`PcmStream`] feeding [`RealtimeAudioMixer`] directly into [`UnifiedAudio`]'s
/// single SDL2 output device so Classic SFX, music, and HRTF/EFX spatial SFX share one output
/// device, sample rate, and lifecycle.
struct RealtimeDspStream {
    mixer: RealtimeAudioMixer,
    rx: SpscConsumer<RealtimeAudioCommand>,
    active: Arc<AtomicBool>,
    buf: Vec<i16>,
    pos_frames: usize,
}

impl RealtimeDspStream {
    fn new(
        sample_rate: u32,
        rx: SpscConsumer<RealtimeAudioCommand>,
        active: Arc<AtomicBool>,
    ) -> Self {
        Self {
            mixer: RealtimeAudioMixer::new(sample_rate),
            rx,
            active,
            buf: Vec::new(),
            pos_frames: 0,
        }
    }
}

impl PcmStream for RealtimeDspStream {
    fn sample_rate(&self) -> u32 {
        self.mixer.sample_rate
    }

    fn channels(&self) -> u16 {
        2
    }

    fn frame_count(&self) -> usize {
        usize::MAX
    }

    fn position_frames(&self) -> usize {
        self.pos_frames
    }

    fn read(&mut self, max_frames: i64) -> Result<Option<PcmSound>, String> {
        self.mixer.drain_commands(&self.rx);
        let want = max_frames.clamp(1, 2048) as usize;
        self.buf.resize(want * 2, 0);
        if self.active.load(Ordering::Relaxed) {
            self.mixer.mix_i16_stereo(want, &mut self.buf);
        } else {
            self.buf.fill(0);
        }
        self.pos_frames = self.pos_frames.wrapping_add(want);
        Ok(Some(PcmSound {
            sample_rate: self.mixer.sample_rate,
            channels: 2,
            samples: self.buf.clone(),
            frame_count: want,
            loop_start: None,
        }))
    }

    fn seek(&mut self, _frame: i64) -> Result<(), String> {
        Ok(())
    }

    fn close(&mut self) {
        self.mixer.clear_voices();
    }

    fn stream_identity(&self) -> *const () {
        self as *const Self as *const ()
    }
}

/// Live audio controller for the graphical CLI session (SFX + OGG/WAV streaming music +
/// unified `f32` spatial HRTF/EFX reverb DSP stream on one SDL2 output device).
pub struct LiveAudioHost {
    engine: UnifiedAudio<'static>,
    identity: IdentityOwner,
    seat: SeatId,
    /// Pre-converted cache storing both classic `PcmSound` and zero-alloc `Arc<[f32]>` [`SharedPcmClip`].
    wav_cache: HashMap<SoundCacheKey, Option<(PcmSound, SharedPcmClip)>>,
    /// Lock-free SPSC channel feeding the unified `RealtimeDspStream` attached to `self.engine`.
    realtime_tx: SpscProducer<RealtimeAudioCommand>,
    dsp_active: Arc<AtomicBool>,
    pub hrtf_enabled: bool,
    pub reverb_enabled: bool,
    pub geometry_occlusion: bool,
    pub environment: AcousticEnvironment,
    pub last_listener_origin: Vec3,
    last_listener_axis: Axis,
    last_listener_underwater: bool,
    pub volume: f64,
    pub music_volume: f64,
    pub selected_device: Option<String>,
    pub output_format: AudioOutputFormat,
    pub allow_hardware: bool,
    pub hardware_active: bool,
    pub active_music_track: Option<String>,
    /// Opt-in flag allowing Classic editions to fall back to Rerelease `.ogg` music tracks.
    /// Defaults to `false` so Classic Q1/QW/Q2/Q3 never bleed Rerelease music unexpectedly.
    pub allow_rerelease_music_fallback: bool,
    last_music_key: Option<String>,
}

fn family_to_sound_family(family: GameFamily) -> SoundFamily {
    match family {
        GameFamily::Q1 => SoundFamily::Q1,
        GameFamily::Q2 => SoundFamily::Q2,
        GameFamily::Q3 => SoundFamily::Q3,
    }
}

fn decode_family_wav(bytes: &[u8], family: GameFamily, source: &str) -> Result<PcmSound, String> {
    let decoded = match family {
        GameFamily::Q3 => decode_q3_wav(bytes, source),
        GameFamily::Q1 | GameFamily::Q2 => decode_quake_wav(bytes, source),
    }
    .map_err(|e| e.to_string())?;
    Ok(decoded.pcm)
}

fn open_music_stream_from_bytes(
    bytes: Vec<u8>,
    path: &str,
    family: GameFamily,
) -> Result<BoxStream, String> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".ogg") || bytes.starts_with(b"OggS") {
        let stream = NativeVorbisStream::open_bytes(bytes)?;
        return Ok(Box::new(stream));
    }
    let pcm = decode_family_wav(&bytes, family, path)?;
    Ok(Box::new(MemoryPcmStream::new(pcm)))
}

/// Xatrix remastered soundtrack remap (`remapQ2MusicTrack` in TS `audio/music.ts`).
fn remap_q2_track(track: i64, remastered: bool, campaign: &str) -> i64 {
    const XATRIX_TRACKS: [i64; 10] = [2, 3, 5, 7, 9, 11, 13, 15, 17, 19];
    if !remastered || !(2..=11).contains(&track) {
        return track;
    }
    if campaign == "rogue" {
        return track + 10;
    }
    if campaign == "xatrix" {
        if let Some(&mapped) = XATRIX_TRACKS.get((track - 2) as usize) {
            return mapped;
        }
    }
    track
}

fn is_classic_edition_product(product: &str) -> bool {
    product.starts_with("q1-classic")
        || product.starts_with("q2-classic")
        || product == "qw"
        || product.starts_with("q3-")
}

fn alternate_music_product(product: &str) -> Option<&'static str> {
    match product {
        "q1-classic-id1" => Some("q1-rerelease-id1"),
        "q1-rerelease-id1" => Some("q1-classic-id1"),
        "q1-classic-hipnotic" => Some("q1-rerelease-hipnotic"),
        "q1-rerelease-hipnotic" => Some("q1-classic-hipnotic"),
        "q1-classic-rogue" => Some("q1-rerelease-rogue"),
        "q1-rerelease-rogue" => Some("q1-classic-rogue"),
        p if p.starts_with("q2-classic-") => Some("q2-rerelease-baseq2"),
        _ => None,
    }
}

impl LiveAudioHost {
    fn attach_realtime_dsp_bus(
        engine: &mut UnifiedAudio<'static>,
        dsp_active: &Arc<AtomicBool>,
    ) -> SpscProducer<RealtimeAudioCommand> {
        let (realtime_tx, realtime_rx) = spsc_channel::<RealtimeAudioCommand>(256);
        let stream =
            RealtimeDspStream::new(engine.sample_rate, realtime_rx, Arc::clone(dsp_active));
        let mut player = MusicPlayer::new(
            i64::from(engine.sample_rate),
            SoundFamily::Q1,
            MusicVolumeMode::Immediate,
        );
        let _ = player.set_volume(1.0);
        player.start(Box::new(stream), None);
        let target = AudioStreamTarget {
            id: "realtime-dsp".to_string(),
            audience: AudioAudience::World,
            gain: 1.0,
        };
        let _ = engine.attach_music(target, player);
        realtime_tx
    }

    fn sync_realtime_dsp_state(&mut self) {
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetSpatialMode {
                hrtf_enabled: self.hrtf_enabled,
                reverb_enabled: self.reverb_enabled,
            });
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetEnvironment(self.environment));
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetMasterVolume(self.volume as f32));
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetListener {
                origin: self.last_listener_origin,
                axis: self.last_listener_axis.clone(),
                underwater: self.last_listener_underwater,
            });
    }

    /// Open audio output (real SDL2 hardware when interactive, silent when hidden/headless).
    pub fn open(interactive: bool) -> Self {
        let start = Instant::now();
        let rng_state = Rc::new(AtomicU64::new(0x9e37_79b9_7f4a_7c15));
        let options = UnifiedAudioOptions {
            sample_rate: Some(DEFAULT_AUDIO_OUTPUT_FORMAT.sample_rate as u32),
            output_format: Some(DEFAULT_AUDIO_OUTPUT_FORMAT),
            milliseconds: Rc::new(move || start.elapsed().as_millis() as f64),
            random: Rc::new(move || {
                let prev = rng_state.load(Ordering::Relaxed);
                let next = prev
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                rng_state.store(next, Ordering::Relaxed);
                ((next >> 33) & 0x7fff_ffff) as i64
            }),
            max_actors: Some(1024),
            on_sound: None,
        };
        let mut engine = UnifiedAudio::new(options).expect("default audio options valid");
        let mut factory = NativeOrSilentAudioFactory {
            allow_hardware: interactive,
            opened_hardware: false,
        };
        let _ = engine.open_device(
            AudioDeviceOptions {
                device_name: None,
                buffer_frames: Some(1024),
            },
            &mut factory,
        );
        let identity = create_identity_owner("cli-audio");
        let seat = identity.seat(0);
        let default_axis = Axis {
            forward: Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            left: Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            up: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        };
        let _ = engine.set_effects_volume(0.7);
        let _ = engine.set_listeners(&[AudioListener {
            seat: seat.clone(),
            actor: None,
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            axis: default_axis.clone(),
            gain: 1.0,
            underwater: false,
        }]);
        let dsp_active = Arc::new(AtomicBool::new(false));
        let realtime_tx = Self::attach_realtime_dsp_bus(&mut engine, &dsp_active);
        let mut host = Self {
            engine,
            identity,
            seat,
            wav_cache: HashMap::new(),
            realtime_tx,
            dsp_active,
            hrtf_enabled: false,
            reverb_enabled: false,
            geometry_occlusion: false,
            environment: AcousticEnvironment::ClassicDry,
            last_listener_origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            last_listener_axis: default_axis,
            last_listener_underwater: false,
            volume: 0.7,
            music_volume: 0.25,
            selected_device: None,
            output_format: DEFAULT_AUDIO_OUTPUT_FORMAT,
            allow_hardware: interactive,
            hardware_active: factory.opened_hardware,
            active_music_track: None,
            allow_rerelease_music_fallback: false,
            last_music_key: None,
        };
        host.sync_realtime_dsp_state();
        host
    }

    /// Opt in or out of falling back to Rerelease `.ogg` music when running Classic editions.
    #[allow(dead_code)]
    pub fn set_allow_rerelease_music_fallback(&mut self, allow: bool) {
        self.allow_rerelease_music_fallback = allow;
    }

    /// Configure enhanced spatial audio (HRTF binaural + BSP room EFX reverb, Item 22).
    #[allow(dead_code)]
    pub fn set_spatial_options(
        &mut self,
        hrtf_enabled: bool,
        reverb_enabled: bool,
        geometry_occlusion: bool,
        env: AcousticEnvironment,
    ) {
        self.hrtf_enabled = hrtf_enabled;
        self.reverb_enabled = reverb_enabled;
        self.geometry_occlusion = geometry_occlusion;
        self.environment = env;
        self.dsp_active
            .store(hrtf_enabled || reverb_enabled, Ordering::Relaxed);
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetSpatialMode {
                hrtf_enabled,
                reverb_enabled,
            });
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetEnvironment(env));
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetMasterVolume(self.volume as f32));
    }

    /// Compute BSP wall-occlusion gain (`0.08..=1.0`) between listener and sound origin.
    #[allow(dead_code)]
    pub fn compute_occlusion<F>(&self, sound_origin: Vec3, trace: F) -> f64
    where
        F: Fn(Vec3, Vec3) -> AudioGeometryHit,
    {
        if !self.geometry_occlusion {
            return 1.0;
        }
        geometry_transmission(self.last_listener_origin, sound_origin, trace).clamp(0.08, 1.0)
    }

    /// Compute frequency-dependent low-pass occlusion factor (`0.0` clear .. `1.0` muffled behind wall).
    #[allow(dead_code)]
    pub fn compute_occlusion_lpf<F>(&self, sound_origin: Vec3, trace: F) -> f32
    where
        F: Fn(Vec3, Vec3) -> AudioGeometryHit,
    {
        if !self.geometry_occlusion {
            return 0.0;
        }
        geometry_occlusion_lpf(self.last_listener_origin, sound_origin, trace)
    }

    /// Probe surrounding BSP room geometry via 8 rays to dynamically smoothly lerp EFX reverb preset!
    #[allow(dead_code)]
    pub fn probe_room_environment<F>(&mut self, trace: F)
    where
        F: Fn(Vec3, Vec3) -> AcousticProbeHit,
    {
        if !self.reverb_enabled {
            return;
        }
        let detected = probe_acoustic_environment(self.last_listener_origin, trace);
        if detected != self.environment {
            self.environment = detected;
            let _ = self
                .realtime_tx
                .try_push(RealtimeAudioCommand::SetEnvironment(detected));
        }
    }

    /// Stable [`ActorId`] for an entity slot (1..=1000) so enemy sounds track and replace cleanly.
    pub fn actor_id(&self, slot: usize) -> ActorId {
        self.identity.actor(slot.clamp(1, 1000) as u32, 1)
    }

    /// Update a moving entity's 3D audio position in BOTH classic and real-time HRTF/EFX mixers!
    pub fn update_actor(&mut self, slot: usize, origin: Vec3) {
        let actor = self.actor_id(slot);
        let _ = self.engine.update_actor(&actor, origin);
        if self.hrtf_enabled || self.reverb_enabled {
            let _ = self
                .realtime_tx
                .try_push(RealtimeAudioCommand::UpdateActorPosition {
                    actor_slot: slot,
                    origin,
                });
        }
    }

    /// Update a moving entity's live wall low-pass occlusion factor (`0.0..=1.0`).
    #[allow(dead_code)]
    pub fn update_actor_occlusion(&mut self, slot: usize, occlusion_lpf: f32) {
        if self.hrtf_enabled || self.reverb_enabled {
            let _ = self
                .realtime_tx
                .try_push(RealtimeAudioCommand::UpdateActorOcclusion {
                    actor_slot: slot,
                    occlusion: occlusion_lpf.clamp(0.0, 1.0),
                });
        }
    }

    /// Update Q1 BSP leaf ambient levels (`[water, sky, slime, lava]` `0.0..=1.0`).
    #[allow(dead_code)]
    pub fn set_leaf_ambient_levels(&mut self, levels: [f32; 4]) {
        if self.hrtf_enabled || self.reverb_enabled {
            let _ = self
                .realtime_tx
                .try_push(RealtimeAudioCommand::SetLeafAmbientLevels(levels));
        }
    }

    /// List available hardware audio output device names.
    pub fn output_device_names(&self) -> Vec<String> {
        if self.allow_hardware {
            NativeSdlAudioDevice::output_device_names()
        } else {
            Vec::new()
        }
    }

    /// Reopen the unified audio output device with a new device name and/or format,
    /// synchronizing both Classic SFX/music and the realtime HRTF/EFX DSP bus onto one device.
    pub fn reopen_output(
        &mut self,
        device_name: Option<String>,
        format: AudioOutputFormat,
    ) -> Result<(), String> {
        let mut factory = NativeOrSilentAudioFactory {
            allow_hardware: self.allow_hardware,
            opened_hardware: false,
        };
        self.engine
            .select_output(device_name.as_deref(), Some(format), false, &mut factory)?;
        self.selected_device = device_name;
        self.output_format = format;
        self.hardware_active = factory.opened_hardware;
        let _ = self.engine.set_effects_volume(self.volume);
        let _ = self.engine.set_music_volume("world", self.music_volume);
        self.realtime_tx = Self::attach_realtime_dsp_bus(&mut self.engine, &self.dsp_active);
        self.sync_realtime_dsp_state();
        Ok(())
    }

    /// Clear cached decoded WAV assets and active realtime DSP voices (e.g., after switching products).
    pub fn clear_cache(&mut self) {
        self.wav_cache.clear();
        let _ = self.realtime_tx.try_push(RealtimeAudioCommand::ClearVoices);
    }

    /// Set master effects volume (`0.0..=1.0`) across both Classic and realtime DSP mixers.
    pub fn set_volume(&mut self, volume: f64) {
        let clamped = volume.clamp(0.0, 1.0);
        self.volume = clamped;
        let _ = self.engine.set_effects_volume(clamped);
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetMasterVolume(clamped as f32));
    }

    /// Set live music volume (`0.0..=1.0`).
    pub fn set_music_volume(&mut self, volume: f64) {
        let clamped = volume.clamp(0.0, 1.0);
        self.music_volume = clamped;
        let _ = self.engine.set_music_volume("world", clamped);
    }

    /// Stop active music cleanly.
    pub fn stop_music(&mut self) {
        self.engine.stop_music("world");
        self.active_music_track = None;
        self.last_music_key = None;
    }

    fn attach_looping_music(
        &mut self,
        stream: BoxStream,
        loop_stream: Option<BoxStream>,
        family: GameFamily,
        label: String,
        key: &str,
    ) -> bool {
        let mut player = MusicPlayer::new(
            i64::from(self.engine.sample_rate),
            family_to_sound_family(family),
            MusicVolumeMode::Immediate,
        );
        let _ = player.set_volume(self.music_volume);
        if let Some(lp) = loop_stream {
            player.start(stream, Some(lp));
        } else {
            let shared = SharedStream(Rc::new(RefCell::new(stream)));
            let intro: BoxStream = Box::new(shared.clone());
            let lp: BoxStream = Box::new(shared);
            player.start(intro, Some(lp));
        }
        let target = AudioStreamTarget {
            id: "world".to_string(),
            audience: AudioAudience::World,
            gain: 1.0,
        };
        if self.engine.attach_music(target, player).is_ok() {
            self.active_music_track = Some(label);
            self.last_music_key = Some(key.to_string());
            true
        } else {
            false
        }
    }

    /// Start startup/menu music strictly respecting Classic vs Rerelease edition isolation:
    /// - Classic Q1 (`q1-classic-*`), QuakeWorld (`qw`), and Classic Q2 (`q2-classic-*`) menus are
    ///   silent by default (`WinQuake/menu.c`, `quake-2/client/menu.c`), never pulling Q2 Rerelease
    ///   `track77.ogg` unless explicitly requested.
    /// - Q3 (`q3-*`) plays `music/fla22k_02` from the active Q3 product (`q3_ui/ui_menu.c`).
    /// - Q2 Rerelease (`q2-rerelease-*`) plays `q2-rerelease-baseq2` `music/track77`.
    pub fn start_menu_music(
        &mut self,
        catalog: Option<&SyncInstalledCatalog>,
        active_product: &str,
        menu_track: &str,
    ) {
        let key = format!(
            "menu:{active_product}:{menu_track}:{}",
            self.allow_rerelease_music_fallback
        );
        if self.last_music_key.as_deref() == Some(key.as_str()) {
            return;
        }
        let trimmed = menu_track.trim();
        if trimmed == "0" || trimmed.eq_ignore_ascii_case("off") {
            self.stop_music();
            self.last_music_key = Some(key);
            return;
        }
        let is_auto = trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto");
        // Classic Q1 / QW / Classic Q2 have silent main menus by default (no Q2 Rerelease bleed!).
        if is_auto
            && (active_product.starts_with("q1-classic")
                || active_product.starts_with("q2-classic")
                || active_product == "qw")
        {
            self.stop_music();
            self.last_music_key = Some(key);
            return;
        }
        let Some(cat) = catalog else {
            return;
        };

        let mut sources: Vec<(&str, GameFamily, Vec<String>)> = Vec::new();
        let active_fam = if active_product.starts_with("q2-") {
            GameFamily::Q2
        } else if active_product.starts_with("q3-") {
            GameFamily::Q3
        } else {
            GameFamily::Q1
        };

        let allow_q2r_theme = active_product.starts_with("q2-rerelease")
            || ((active_product.is_empty() || active_product == "anthology")
                && self.allow_rerelease_music_fallback);
        if allow_q2r_theme
            && cat.products.iter().any(|p| {
                p.expectation_id == "q2-rerelease-baseq2"
                    && matches!(
                        p.availability,
                        quake_content::catalog_index::SyncAvailability::Installed
                    )
            })
        {
            sources.push((
                "q2-rerelease-baseq2",
                GameFamily::Q2,
                vec!["music/track77".to_string()],
            ));
        }

        if !active_product.is_empty() {
            let fallback_names = match active_fam {
                GameFamily::Q1 => vec!["music/track02".to_string(), "music/02".to_string()],
                GameFamily::Q2 => vec!["music/02".to_string(), "music/track02".to_string()],
                GameFamily::Q3 => vec!["music/fla22k_02".to_string()],
            };
            sources.push((active_product, active_fam, fallback_names));
            if self.allow_rerelease_music_fallback {
                if let Some(alt) = alternate_music_product(active_product) {
                    sources.push((
                        alt,
                        active_fam,
                        vec!["music/track02".to_string(), "music/02".to_string()],
                    ));
                }
            }
        }

        let explicit_num = trimmed
            .parse::<u32>()
            .ok()
            .filter(|&n| (1..=255).contains(&n));
        for (prod_id, fam, auto_names) in sources {
            let Ok(reader) = CatalogSceneAssetReader::from_catalog(cat, prod_id) else {
                continue;
            };
            let names: Vec<String> = if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
                auto_names
            } else if let Some(n) = explicit_num {
                vec![format!("music/{n:02}"), format!("music/track{n:02}")]
            } else if trimmed.starts_with("music/") {
                vec![trimmed.to_string()]
            } else {
                vec![format!("music/{trimmed}")]
            };
            for name in names {
                let candidates: Vec<String> = if name.to_ascii_lowercase().ends_with(".ogg")
                    || name.to_ascii_lowercase().ends_with(".wav")
                {
                    vec![name]
                } else {
                    vec![format!("{name}.ogg"), format!("{name}.wav")]
                };
                for path in candidates {
                    if let Ok(Some(asset)) = reader.read(&path) {
                        if !asset.bytes.is_empty() {
                            if let Ok(stream) =
                                open_music_stream_from_bytes(asset.bytes, &path, fam)
                            {
                                let label = format!("{prod_id}:{path}");
                                if self.attach_looping_music(stream, None, fam, label, &key) {
                                    return;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// Start in-game level soundtrack from worldspawn `sounds` / `music` matching TS
    /// `ApplicationMusic.play` + `worldMusicTrack` + alternate-edition soundtrack fallback.
    #[allow(clippy::too_many_arguments)]
    pub fn start_level_music(
        &mut self,
        catalog: Option<&SyncInstalledCatalog>,
        map_product: &str,
        family: GameFamily,
        worldspawn_sounds: Option<&str>,
        worldspawn_music: Option<&str>,
    ) {
        let is_rerelease = map_product.contains("rerelease");
        let cue = match family {
            GameFamily::Q3 => worldspawn_music.unwrap_or("").trim().to_string(),
            GameFamily::Q2 if is_rerelease => {
                let m = worldspawn_music.unwrap_or("").trim();
                if !m.is_empty() {
                    m.to_string()
                } else {
                    worldspawn_sounds.unwrap_or("").trim().to_string()
                }
            }
            _ => worldspawn_sounds.unwrap_or("").trim().to_string(),
        };
        let key = format!("level:{map_product}:{cue}");
        if self.last_music_key.as_deref() == Some(key.as_str()) {
            return;
        }
        if cue.is_empty() || cue == "0" {
            self.stop_music();
            self.last_music_key = Some(key);
            return;
        }
        let Some(cat) = catalog else {
            return;
        };

        let campaign = quake_content::catalog_products::EXPECTED_PRODUCTS
            .iter()
            .find(|p| p.id == map_product)
            .map(|p| p.campaign)
            .unwrap_or("");

        // Build ordered readers: primary product first; only fall back to Rerelease `.ogg`
        // tracks on Classic editions when explicitly opted in via `allow_rerelease_music_fallback`.
        let mut prod_chain = vec![map_product];
        if !is_classic_edition_product(map_product) || self.allow_rerelease_music_fallback {
            if let Some(alt) = alternate_music_product(map_product) {
                prod_chain.push(alt);
            }
        }

        // Q3 `music` field can be `"intro loop"` (two space-separated paths) or a single path.
        let parts: Vec<&str> = cue.split_whitespace().collect();
        if parts.len() == 1 {
            if let Ok(track_num) = parts[0].parse::<i64>() {
                if (1..=255).contains(&track_num) {
                    for &prod_id in &prod_chain {
                        let Ok(reader) = CatalogSceneAssetReader::from_catalog(cat, prod_id) else {
                            continue;
                        };
                        let remastered = family == GameFamily::Q2 && prod_id.contains("rerelease");
                        let mapped = if family == GameFamily::Q2 {
                            remap_q2_track(track_num, remastered, campaign)
                        } else {
                            track_num
                        };
                        let candidates = [
                            format!("music/{mapped:02}.ogg"),
                            format!("music/track{mapped:02}.ogg"),
                            format!("music/{mapped:02}.wav"),
                            format!("music/track{mapped:02}.wav"),
                        ];
                        for path in &candidates {
                            if let Ok(Some(asset)) = reader.read(path) {
                                if !asset.bytes.is_empty() {
                                    if let Ok(stream) =
                                        open_music_stream_from_bytes(asset.bytes, path, family)
                                    {
                                        let label = format!("{prod_id}:{path}");
                                        if self
                                            .attach_looping_music(stream, None, family, label, &key)
                                        {
                                            return;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    self.stop_music();
                    self.last_music_key = Some(key);
                    return;
                }
            }
        }

        // File-based cue (Q3 `music/sonic5.wav` or Q2 rerelease `music/track07.ogg` or `intro loop`).
        let open_cue_file = |reader: &CatalogSceneAssetReader,
                             raw: &str|
         -> Option<(BoxStream, String)> {
            let norm = raw.replace('\\', "/");
            let base = norm.trim_start_matches('/');
            let prefixed = if base.starts_with("music/") {
                base.to_string()
            } else {
                format!("music/{base}")
            };
            let candidates = if prefixed.to_ascii_lowercase().ends_with(".ogg")
                || prefixed.to_ascii_lowercase().ends_with(".wav")
            {
                vec![prefixed]
            } else {
                vec![format!("{prefixed}.ogg"), format!("{prefixed}.wav")]
            };
            for p in candidates {
                if let Ok(Some(asset)) = reader.read(&p) {
                    if !asset.bytes.is_empty() {
                        if let Ok(stream) = open_music_stream_from_bytes(asset.bytes, &p, family) {
                            return Some((stream, p));
                        }
                    }
                }
            }
            None
        };

        for &prod_id in &prod_chain {
            let Ok(reader) = CatalogSceneAssetReader::from_catalog(cat, prod_id) else {
                continue;
            };
            if let Some((intro_stream, intro_path)) = open_cue_file(&reader, parts[0]) {
                let loop_stream = parts
                    .get(1)
                    .and_then(|lp| open_cue_file(&reader, lp))
                    .map(|(s, _)| s);
                let label = format!("{prod_id}:{intro_path}");
                if self.attach_looping_music(intro_stream, loop_stream, family, label, &key) {
                    return;
                }
            }
        }
        self.stop_music();
        self.last_music_key = Some(key);
    }

    /// Update 3D listener pose **before** playing this frame's sounds (prevents stale origin drops
    /// and enables underwater low-pass filtering when submerged).
    pub fn set_listener(&mut self, origin: Vec3, axis: Axis, underwater: bool) {
        self.last_listener_origin = origin;
        self.last_listener_axis = axis.clone();
        self.last_listener_underwater = underwater;
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetListener {
                origin,
                axis: axis.clone(),
                underwater,
            });
        let _ = self.engine.set_listeners(&[AudioListener {
            seat: self.seat.clone(),
            actor: None,
            origin,
            axis,
            gain: 1.0,
            underwater,
        }]);
    }

    /// Play a local (head-relative) sound resource from the product catalog.
    #[allow(dead_code)]
    pub fn play_local(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        resource: &str,
        volume: f64,
    ) {
        self.play_ex(
            reader,
            family,
            resource,
            SoundOrigin::Local,
            None,
            None,
            0,
            volume,
            0.0,
            0.0,
            None,
        );
    }

    /// Play a local sound on an explicit Quake channel (e.g., `CHAN_WEAPON = 1`, `CHAN_VOICE = 2`).
    pub fn play_local_channel(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        resource: &str,
        channel: i64,
        volume: f64,
        character_model: Option<&str>,
    ) {
        self.play_ex(
            reader,
            family,
            resource,
            SoundOrigin::Local,
            None,
            None,
            channel,
            volume,
            0.0,
            0.0,
            character_model,
        );
    }

    /// Play a world-positioned sound resource from the product catalog (default `attenuation = 1.0`, `channel = 0`).
    pub fn play_at(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        resource: &str,
        position: Vec3,
        volume: f64,
    ) {
        self.play_at_with_attenuation(reader, family, resource, position, volume, 1.0, 0);
    }

    /// Play a world-positioned sound resource with explicit Quake attenuation (`0=ATTN_NONE`,
    /// `1=ATTN_NORM`, `2=ATTN_IDLE`, `3=ATTN_STATIC`) and channel.
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn play_at_with_attenuation(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        resource: &str,
        position: Vec3,
        volume: f64,
        attenuation: f64,
        channel: i64,
    ) {
        self.play_ex(
            reader,
            family,
            resource,
            SoundOrigin::Fixed { position },
            None,
            None,
            channel,
            volume,
            attenuation,
            0.0,
            None,
        );
    }

    /// Play a sound attached to an entity slot (`ActorId`) on an explicit channel & attenuation.
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn play_entity(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        resource: &str,
        actor_slot: usize,
        position: Vec3,
        channel: i64,
        volume: f64,
        attenuation: f64,
    ) {
        let actor = self.actor_id(actor_slot);
        let _ = self.engine.update_actor(&actor, position);
        self.play_ex(
            reader,
            family,
            resource,
            SoundOrigin::Actor {
                actor: actor.clone(),
            },
            Some(actor),
            Some((actor_slot, position)),
            channel,
            volume,
            attenuation,
            0.0,
            None,
        );
    }

    /// Play a sound attached to an entity slot with explicit low-pass wall occlusion (`0.0..=1.0`).
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn play_entity_occluded(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        resource: &str,
        actor_slot: usize,
        position: Vec3,
        channel: i64,
        volume: f64,
        attenuation: f64,
        occlusion_lpf: f32,
    ) {
        let actor = self.actor_id(actor_slot);
        let _ = self.engine.update_actor(&actor, position);
        self.play_ex(
            reader,
            family,
            resource,
            SoundOrigin::Actor {
                actor: actor.clone(),
            },
            Some(actor),
            Some((actor_slot, position)),
            channel,
            volume,
            attenuation,
            occlusion_lpf,
            None,
        );
    }

    /// Resolve the canonical UI menu sound path per `WinQuake/menu.c`, `quake-2/client/menu.c`,
    /// and `quake-iii-arena/code/q3_ui/ui_qmenu.c:1733-1736`.
    pub fn ui_sound_path(family: GameFamily, event: &str) -> &'static str {
        match (family, event) {
            (GameFamily::Q1 | GameFamily::Q2, "move") => "misc/menu1.wav",
            (GameFamily::Q1 | GameFamily::Q2, "enter" | "open" | "change" | "confirm") => {
                "misc/menu2.wav"
            }
            (GameFamily::Q1 | GameFamily::Q2, "back" | "close" | "reject" | "buzz") => {
                "misc/menu3.wav"
            }
            (GameFamily::Q3, "enter" | "open" | "change" | "confirm") => "sound/misc/menu1.wav",
            (GameFamily::Q3, "move") => "sound/misc/menu2.wav",
            (GameFamily::Q3, "back" | "close") => "sound/misc/menu3.wav",
            (GameFamily::Q3, "reject" | "buzz") => "sound/misc/menu4.wav",
            (GameFamily::Q3, _) => "sound/misc/menu2.wav",
            _ => "misc/menu1.wav",
        }
    }

    /// Play a UI menu sound (`enter`/`open`, `move`, `back`/`close`, `reject`/`buzz`).
    #[allow(dead_code)]
    pub fn play_ui_sound(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        event: &str,
    ) {
        let path = Self::ui_sound_path(family, event);
        self.play_local(reader, family, path, 0.75);
    }

    #[allow(clippy::too_many_arguments)]
    fn play_ex(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        resource: &str,
        origin: SoundOrigin,
        actor: Option<ActorId>,
        actor_slot_pos: Option<(usize, Vec3)>,
        channel: i64,
        volume: f64,
        attenuation: f64,
        occlusion_lpf: f32,
        character_model: Option<&str>,
    ) {
        let raw = resource.trim().replace('\\', "/");
        if raw.is_empty() {
            return;
        }
        // Resolve `#` root-relative paths and `*` sexed/character voice sounds (`bank.ts`).
        let mut candidates: Vec<String> = Vec::new();
        if let Some(rest) = raw.strip_prefix('#') {
            candidates.push(rest.trim_start_matches('/').to_string());
        } else if let Some(voice) = raw.strip_prefix('*') {
            let model = character_model.unwrap_or(match family {
                GameFamily::Q2 => "male",
                GameFamily::Q3 => "sarge",
                GameFamily::Q1 => "player",
            });
            match family {
                GameFamily::Q2 => {
                    candidates.push(format!("players/{model}/{voice}"));
                    candidates.push(format!("sound/player/{model}/{voice}"));
                    candidates.push(format!("sound/player/male/{voice}"));
                }
                GameFamily::Q3 => {
                    candidates.push(format!("sound/player/{model}/{voice}"));
                    candidates.push(format!("sound/player/sarge/{voice}"));
                    candidates.push(format!("sound/player/james/{voice}"));
                }
                GameFamily::Q1 => {
                    candidates.push(format!("sound/player/{voice}"));
                }
            }
        } else if raw.starts_with("sound/") {
            candidates.push(raw.clone());
        } else {
            candidates.push(format!("sound/{raw}"));
            candidates.push(raw.clone());
        }

        let cache_key = SoundCacheKey {
            family: family_tag(family),
            bank: reader.product_id().to_string(),
            path: format!("{raw}@{}", character_model.unwrap_or("")),
        };
        let sound = if let Some(cached) = self.wav_cache.get(&cache_key) {
            cached.clone()
        } else {
            let mut decoded = None;
            for path in &candidates {
                if let Ok(Some(asset)) = reader.read(path) {
                    match decode_family_wav(&asset.bytes, family, path) {
                        Ok(pcm) => {
                            // `AudioMixer` enforces mono SFX (`S_LoadSound`); reject stereo cleanly.
                            if pcm.channels == 1 && pcm.frame_count > 0 {
                                // Pre-convert ONCE into zero-alloc `Arc<[f32]>` `SharedPcmClip`
                                // preserving WAV `cue`/`smpl` `loop_start`.
                                let clip = SharedPcmClip::from_pcm_sound(&pcm);
                                decoded = Some((pcm, clip));
                                break;
                            }
                        }
                        Err(err) => {
                            eprintln!("Audio decode failed for {path}: {err}");
                        }
                    }
                }
            }
            self.wav_cache.insert(cache_key, decoded.clone());
            decoded
        };
        if let Some((pcm, clip)) = sound {
            if self.hrtf_enabled || self.reverb_enabled {
                let (actor_slot, pos) = match (actor_slot_pos, &origin) {
                    (Some((slot, p)), _) => (Some(slot), Some(p)),
                    (None, SoundOrigin::Fixed { position }) => (None, Some(*position)),
                    _ => (None, None),
                };
                let profile = SpatialVoiceProfile::for_family(family_to_sound_family(family));
                let _ = self
                    .realtime_tx
                    .try_push(RealtimeAudioCommand::PlayProfiledVoice {
                        clip,
                        actor_slot,
                        channel: channel as i32,
                        origin: pos,
                        volume: volume.clamp(0.0, 1.0) as f32,
                        attenuation: attenuation.max(0.0) as f32,
                        occlusion_lpf: occlusion_lpf.clamp(0.0, 1.0),
                        looping: false,
                        profile,
                    });
                return;
            }
            let request = PlaySound {
                owner: None,
                sound: SoundAsset { name: raw, pcm },
                family: family_to_sound_family(family),
                actor,
                origin,
                audience: AudioAudience::World,
                channel,
                volume: volume.clamp(0.0, 1.0),
                attenuation: attenuation.max(0.0),
                delay_seconds: None,
                server_milliseconds: None,
            };
            let _ = self.engine.play(&request);
        }
    }

    /// Update listener pose, step music volume smoothing, and pump mixed PCM into SDL2
    /// (the real-time `f32` HRTF/EFX thread consumes `realtime_tx` asynchronously without locks).
    pub fn pump(&mut self, origin: Vec3, axis: Axis, underwater: bool, work_ms: f64) {
        self.set_listener(origin, axis, underwater);
        self.engine.update_music();
        let _ = self.engine.pump(None, work_ms.max(0.0));
    }

    /// Close the unified audio output device and all attached streams cleanly.
    pub fn close(&mut self) {
        self.dsp_active.store(false, Ordering::Relaxed);
        self.engine.stop_music("realtime-dsp");
        self.stop_music();
        self.engine.close();
    }
}

impl Drop for LiveAudioHost {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q3_ui_menu_sound_paths_match_ui_qmenu_c() {
        assert_eq!(
            LiveAudioHost::ui_sound_path(GameFamily::Q3, "enter"),
            "sound/misc/menu1.wav"
        );
        assert_eq!(
            LiveAudioHost::ui_sound_path(GameFamily::Q3, "move"),
            "sound/misc/menu2.wav"
        );
        assert_eq!(
            LiveAudioHost::ui_sound_path(GameFamily::Q3, "back"),
            "sound/misc/menu3.wav"
        );
        assert_eq!(
            LiveAudioHost::ui_sound_path(GameFamily::Q3, "reject"),
            "sound/misc/menu4.wav"
        );
    }

    #[test]
    fn classic_menu_music_does_not_bleed_rerelease_track77() {
        let mut host = LiveAudioHost::open(false);
        assert!(!host.geometry_occlusion);
        assert!(!host.allow_rerelease_music_fallback);
        host.start_menu_music(None, "q1-classic-id1", "auto");
        assert!(host.active_music_track.is_none());
        host.start_menu_music(None, "q2-classic-baseq2", "auto");
        assert!(host.active_music_track.is_none());
        host.set_volume(0.5);
        assert!((host.volume - 0.5).abs() < 1e-6);
        host.clear_cache();
        host.close();
    }
}
