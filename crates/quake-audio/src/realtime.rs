// SPDX-License-Identifier: GPL-2.0-or-later
//! Lock-free SPSC ring buffer, unified `f32` real-time audio mixer, actor-tracked 3D
//! spatialization with classic Q1/Q2/Q3 channel preemption, seamless looping, Q1 BSP
//! leaf ambients, 1-pole low-pass wall occlusion, optional binaural HRTF (ITD + ILD +
//! elevation cueing), and smoothly lerped zero-allocation `f32` stereo EFX reverb.

use std::cell::{Cell, UnsafeCell};
use std::marker::PhantomData;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use quake_contracts::math::{Axis, Vec3};

pub use crate::geometry::{
    geometry_occlusion_lpf, probe_acoustic_environment, AcousticProbeHit,
    ACOUSTIC_PROBE_MAX_DISTANCE,
};

/// Classic Quake sound channels (`q_shared.h` / `WinQuake/snd_dma.c`).
/// `CHAN_AUTO` (`0`) never preempts an active voice on the same actor.
pub const CHAN_AUTO: i32 = 0;
/// Weapon fire / reload channel (preempts prior `CHAN_WEAPON` on the same actor).
pub const CHAN_WEAPON: i32 = 1;
/// Voice / pain / taunt channel (preempts prior `CHAN_VOICE` on the same actor).
pub const CHAN_VOICE: i32 = 2;
/// Item pickup / powerup channel (preempts prior `CHAN_ITEM` on the same actor).
pub const CHAN_ITEM: i32 = 3;
/// Body / footsteps / impact channel (preempts prior `CHAN_BODY` on the same actor).
pub const CHAN_BODY: i32 = 4;
/// Special Q1 channel value (`-1`) that preempts all active channels on the same actor.
pub const CHAN_REPLACE_ACTOR: i32 = -1;

/// Number of Q1 BSP leaf ambient sound slots (`NUM_AMBIENTS = 4`: water, sky, slime, lava).
pub const NUM_LEAF_AMBIENTS: usize = 4;

/// Continuous ambient fade rate matching `WinQuake/snd_dma.c` (`ambient_fade = 100` / 255 per sec).
pub const LEAF_AMBIENT_FADE_RATE: f32 = 100.0 / 255.0;

/// Maximum simultaneous dynamic/looping voices mixed without heap allocation.
pub const MAX_ACTIVE_VOICES: usize = 64;

/// Minimum 1-pole low-pass alpha (`y += alpha * (x - y)`) for fully occluded (`occlusion_lpf = 1.0`)
/// sources behind solid walls.
const MIN_OCCLUSION_LP_ALPHA: f32 = 0.12;

/// Time constant (seconds) for per-voice occlusion LPF slewing when `update_actor_occlusion` changes.
const OCCLUSION_SLEW_SECONDS: f32 = 0.015;

/// Default exponential smoothing time constant (seconds) for EFX reverb preset transitions.
const DEFAULT_REVERB_LERP_TAU_SECONDS: f32 = 0.12;

/// Wait-free single-producer, single-consumer (SPSC) ring buffer backed by a fixed
/// power-of-two array. Zero locks, zero heap allocations on push/pop — designed to
/// bridge the simulation thread to a dedicated real-time SDL2 audio callback thread.
pub struct SpscRingBuffer<T> {
    mask: usize,
    buf: Box<[UnsafeCell<MaybeUninit<T>>]>,
    head: AtomicUsize,
    tail: AtomicUsize,
}

// Safety: SPSC discipline guarantees only the producer writes `buf[tail & mask]` and
// only the consumer reads `buf[head & mask]`, synchronized via Acquire/Release atomics.
unsafe impl<T: Send> Send for SpscRingBuffer<T> {}
unsafe impl<T: Send> Sync for SpscRingBuffer<T> {}

/// Producer endpoint of [`SpscRingBuffer`]. `Send` but intentionally `!Sync` to uphold SPSC.
pub struct SpscProducer<T> {
    inner: Arc<SpscRingBuffer<T>>,
    _not_sync: PhantomData<Cell<()>>,
}

/// Consumer endpoint of [`SpscRingBuffer`]. `Send` but intentionally `!Sync` to uphold SPSC.
pub struct SpscConsumer<T> {
    inner: Arc<SpscRingBuffer<T>>,
    _not_sync: PhantomData<Cell<()>>,
}

/// Create a bounded lock-free SPSC channel (capacity rounded up to the next power of two).
pub fn spsc_channel<T>(min_capacity: usize) -> (SpscProducer<T>, SpscConsumer<T>) {
    let cap = min_capacity.max(2).next_power_of_two();
    let mut vec = Vec::with_capacity(cap);
    for _ in 0..cap {
        vec.push(UnsafeCell::new(MaybeUninit::uninit()));
    }
    let inner = Arc::new(SpscRingBuffer {
        mask: cap - 1,
        buf: vec.into_boxed_slice(),
        head: AtomicUsize::new(0),
        tail: AtomicUsize::new(0),
    });
    (
        SpscProducer {
            inner: inner.clone(),
            _not_sync: PhantomData,
        },
        SpscConsumer {
            inner,
            _not_sync: PhantomData,
        },
    )
}

impl<T> SpscProducer<T> {
    /// Non-blocking push. Returns `Err(value)` if the ring is full.
    pub fn try_push(&self, value: T) -> Result<(), T> {
        let tail = self.inner.tail.load(Ordering::Relaxed);
        let head = self.inner.head.load(Ordering::Acquire);
        if tail.wrapping_sub(head) > self.inner.mask {
            return Err(value);
        }
        let slot = tail & self.inner.mask;
        // Safety: producer exclusively owns `slot` while `tail - head <= mask`.
        unsafe {
            (*self.inner.buf[slot].get()).write(value);
        }
        self.inner
            .tail
            .store(tail.wrapping_add(1), Ordering::Release);
        Ok(())
    }

    pub fn capacity(&self) -> usize {
        self.inner.mask + 1
    }

    pub fn len(&self) -> usize {
        let tail = self.inner.tail.load(Ordering::Relaxed);
        let head = self.inner.head.load(Ordering::Acquire);
        tail.wrapping_sub(head)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<T> SpscConsumer<T> {
    /// Non-blocking pop. Returns `None` if the ring is empty.
    pub fn try_pop(&self) -> Option<T> {
        let head = self.inner.head.load(Ordering::Relaxed);
        let tail = self.inner.tail.load(Ordering::Acquire);
        if head == tail {
            return None;
        }
        let slot = head & self.inner.mask;
        // Safety: consumer exclusively owns `slot` while `head != tail`.
        let value = unsafe { (*self.inner.buf[slot].get()).assume_init_read() };
        self.inner
            .head
            .store(head.wrapping_add(1), Ordering::Release);
        Some(value)
    }

    pub fn capacity(&self) -> usize {
        self.inner.mask + 1
    }

    pub fn len(&self) -> usize {
        let tail = self.inner.tail.load(Ordering::Acquire);
        let head = self.inner.head.load(Ordering::Relaxed);
        tail.wrapping_sub(head)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<T> Drop for SpscRingBuffer<T> {
    fn drop(&mut self) {
        let mut head = *self.head.get_mut();
        let tail = *self.tail.get_mut();
        while head != tail {
            let slot = head & self.mask;
            // Safety: initialized items in `[head, tail)` are dropped exactly once.
            unsafe {
                (*self.buf[slot].get()).assume_init_drop();
            }
            head = head.wrapping_add(1);
        }
    }
}

/// Producer endpoint for [`AudioCommandQueue`].
pub type AudioCommandProducer = SpscProducer<RealtimeAudioCommand>;

/// Consumer endpoint for [`AudioCommandQueue`].
pub type AudioCommandConsumer = SpscConsumer<RealtimeAudioCommand>;

/// Lock-free single-producer, single-consumer (SPSC) command ring buffer feeding
/// [`RealtimeAudioMixer`]. Uses `AtomicUsize` Acquire/Release ordering with zero
/// mutexes and zero heap allocations on push/pop so one SDL2 audio thread can drive
/// both Classic Stereo and Enhanced HRTF/EFX modes.
pub struct AudioCommandQueue {
    producer: AudioCommandProducer,
    consumer: AudioCommandConsumer,
}

impl AudioCommandQueue {
    /// Allocate a bounded lock-free command queue (capacity rounded up to a power of two).
    pub fn new(min_capacity: usize) -> Self {
        let (producer, consumer) = spsc_channel(min_capacity);
        Self { producer, consumer }
    }

    /// Create paired lock-free `(producer, consumer)` endpoints for cross-thread audio driving.
    pub fn channel(min_capacity: usize) -> (AudioCommandProducer, AudioCommandConsumer) {
        spsc_channel(min_capacity)
    }

    /// Consume this queue into separate `(producer, consumer)` endpoints so the consumer
    /// can be moved onto the real-time SDL2 audio thread.
    pub fn split(self) -> (AudioCommandProducer, AudioCommandConsumer) {
        (self.producer, self.consumer)
    }

    /// Non-blocking enqueue. Returns `Err(cmd)` if the ring is full.
    pub fn try_push(&self, cmd: RealtimeAudioCommand) -> Result<(), RealtimeAudioCommand> {
        self.producer.try_push(cmd)
    }

    /// Non-blocking dequeue. Returns `None` if empty.
    pub fn try_pop(&self) -> Option<RealtimeAudioCommand> {
        self.consumer.try_pop()
    }

    pub fn capacity(&self) -> usize {
        self.producer.capacity()
    }

    pub fn len(&self) -> usize {
        self.producer.len()
    }

    pub fn is_empty(&self) -> bool {
        self.producer.is_empty()
    }

    pub fn producer(&self) -> &AudioCommandProducer {
        &self.producer
    }

    pub fn consumer(&self) -> &AudioCommandConsumer {
        &self.consumer
    }
}

/// Room acoustic preset for the real-time `f32` EFX reverb processor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcousticEnvironment {
    /// Classic dry output (no added room reverb).
    ClassicDry,
    /// Small metal/tech corridor (Q2 base / Q3 tech).
    MetalCorridor,
    /// Stone gothic chamber / castle hall (Q1 / Q3 gothic).
    StoneHall,
    /// Large open cavern or arena.
    Cavern,
    /// Submerged underwater low-pass + damped tail.
    Underwater,
}

impl AcousticEnvironment {
    /// Target `(feedback, damp, wet)` parameters for the lightweight real-time EFX reverb.
    pub const fn reverb_params(self) -> (f32, f32, f32) {
        match self {
            AcousticEnvironment::ClassicDry => (0.50, 0.50, 0.0),
            AcousticEnvironment::MetalCorridor => (0.72, 0.18, 0.14),
            AcousticEnvironment::StoneHall => (0.82, 0.30, 0.22),
            AcousticEnvironment::Cavern => (0.88, 0.22, 0.30),
            AcousticEnvironment::Underwater => (0.76, 0.72, 0.24),
        }
    }
}

/// Per-voice spatial attenuation and stereo panning curve so Q1, Q2, Q3, and custom voices
/// mix simultaneously in the same audio buffer without any session-wide family lock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialVoiceProfile {
    /// Distance within which sound stays at full volume (`0.0` Q1, `80.0` Q2/Q3).
    pub full_volume_dist: f32,
    /// Linear distance falloff multiplier (`0.001` Q1, `0.0005` Q2, `0.0008` Q3).
    pub dist_mult: f32,
    /// Linear distance falloff multiplier when `attenuation == 3.0` (`ATTN_STATIC`: `0.001` in Q2).
    pub static_dist_mult: f32,
    /// Stereo pan gain multiplier (`1.0` for Q1 `1.0 ± pan`, `0.5` for Q2/Q3 `0.5 * (1.0 ± pan)`).
    pub stereo_pan_scale: f32,
    /// Enable Doppler pitch shifting for moving voices (`false` Q1/Q2, `true` Q3).
    pub doppler: bool,
}

impl SpatialVoiceProfile {
    /// Quake 1 (`WinQuake/snd_dma.c:558-568`): `0u` full-volume, `0.001` falloff (`1000u`), `1.0 ± pan`.
    pub const fn q1() -> Self {
        Self {
            full_volume_dist: 0.0,
            dist_mult: 0.001,
            static_dist_mult: 0.001,
            stereo_pan_scale: 1.0,
            doppler: false,
        }
    }

    /// Quake 2 (`quake-2/client/snd_dma.c:660-715`): `80u` full-volume, `0.0005` (`0.001` at `attn=3`), `0.5 * (1.0 ± pan)`.
    pub const fn q2() -> Self {
        Self {
            full_volume_dist: 80.0,
            dist_mult: 0.0005,
            static_dist_mult: 0.001,
            stereo_pan_scale: 0.5,
            doppler: false,
        }
    }

    /// Quake III Arena (`quake-iii-arena/code/client/snd_dma.c:1005-1035`): `80u` full-volume, `0.0008` (`1330u`), `0.5 * (1.0 ± pan)`.
    pub const fn q3() -> Self {
        Self {
            full_volume_dist: 80.0,
            dist_mult: 0.0008,
            static_dist_mult: 0.0008,
            stereo_pan_scale: 0.5,
            doppler: true,
        }
    }

    /// Select the exact `qsrc` spatial profile for a [`crate::types::SoundFamily`].
    pub const fn for_family(family: crate::types::SoundFamily) -> Self {
        match family {
            crate::types::SoundFamily::Q1 => Self::q1(),
            crate::types::SoundFamily::Q2 => Self::q2(),
            crate::types::SoundFamily::Q3 => Self::q3(),
        }
    }
}

impl Default for SpatialVoiceProfile {
    fn default() -> Self {
        Self::q1()
    }
}

/// Shared immutable `f32` PCM clip backed directly by `Arc<[f32]>` so cloning and
/// queuing clips across the SPSC command ring performs zero heap allocations.
#[derive(Clone, Debug)]
pub struct SharedPcmClip {
    pub sample_rate: u32,
    pub channels: u16,
    /// Normalized `[-1.0, 1.0]` samples (`len == frame_count * channels`).
    pub samples: Arc<[f32]>,
    /// Optional WAV `cue`/`smpl` loop-start frame index so looped clips wrap seamlessly
    /// to `loop_start` instead of restarting at frame `0`.
    pub loop_start: Option<usize>,
}

impl SharedPcmClip {
    /// Wrap a pre-converted `Arc<[f32]>` buffer with zero heap allocation.
    pub fn from_arc_f32(samples: Arc<[f32]>, sample_rate: u32, channels: u16) -> Self {
        Self {
            sample_rate: sample_rate.max(8000),
            channels: channels.clamp(1, 2),
            samples,
            loop_start: None,
        }
    }

    /// Construct from a borrowed `f32` slice (allocates once into `Arc<[f32]>`).
    pub fn from_f32_slice(samples: &[f32], sample_rate: u32, channels: u16) -> Self {
        Self::from_arc_f32(Arc::from(samples), sample_rate, channels)
    }

    /// Compatibility helper converting signed 16-bit integer PCM into `Arc<[f32]>`.
    pub fn from_i16(sample_rate: u32, channels: u16, samples: &[i16]) -> Self {
        let inv = 1.0f32 / 32768.0;
        let floats: Vec<f32> = samples.iter().map(|&s| s as f32 * inv).collect();
        Self::from_arc_f32(Arc::from(floats), sample_rate, channels)
    }

    /// Construct from a decoded [`crate::wav::PcmSound`], preserving `cue`/`smpl` `loop_start`.
    pub fn from_pcm_sound(pcm: &crate::wav::PcmSound) -> Self {
        Self::from_i16(pcm.sample_rate, pcm.channels, &pcm.samples).with_loop_start(pcm.loop_start)
    }

    /// Attach a WAV `cue`/`smpl` loop-start frame offset.
    pub fn with_loop_start(mut self, loop_start: Option<usize>) -> Self {
        let total = self.frame_count();
        self.loop_start = loop_start.filter(|&ls| ls < total);
        self
    }

    pub fn frame_count(&self) -> usize {
        self.samples.len() / usize::from(self.channels.max(1))
    }
}

/// Spatialized audio command sent over the lock-free SPSC ring buffer to [`RealtimeAudioMixer`].
#[derive(Clone, Debug)]
pub enum RealtimeAudioCommand {
    /// Legacy one-shot/looping voice play command (kept for compatibility).
    /// `occlusion` is a transmission multiplier in `(0.05..=1.0]` (`1.0` = open/clear).
    PlayVoice {
        clip: SharedPcmClip,
        origin: Option<Vec3>,
        volume: f32,
        attenuation: f32,
        occlusion: f32,
        looping: bool,
    },
    /// Full actor-tracked voice command with Quake channel preemption and LPF occlusion.
    /// `occlusion_lpf` is in `[0.0..=1.0]` (`0.0` = clear/open, `1.0` = heavily occluded).
    PlayActorVoice {
        clip: SharedPcmClip,
        actor_slot: Option<usize>,
        channel: i32,
        origin: Option<Vec3>,
        volume: f32,
        attenuation: f32,
        occlusion_lpf: f32,
        looping: bool,
    },
    /// Start or seamlessly refresh a looping voice (`target_speaker`, Q3 LG hum, movers).
    PlayLooping {
        clip: SharedPcmClip,
        actor_slot: Option<usize>,
        channel: i32,
        origin: Option<Vec3>,
        volume: f32,
        attenuation: f32,
        occlusion_lpf: f32,
    },
    /// Full actor-tracked voice command with explicit per-voice [`SpatialVoiceProfile`].
    PlayProfiledVoice {
        clip: SharedPcmClip,
        actor_slot: Option<usize>,
        channel: i32,
        origin: Option<Vec3>,
        volume: f32,
        attenuation: f32,
        occlusion_lpf: f32,
        looping: bool,
        profile: SpatialVoiceProfile,
    },
    /// Start or seamlessly refresh a looping voice with an explicit [`SpatialVoiceProfile`].
    PlayProfiledLooping {
        clip: SharedPcmClip,
        actor_slot: Option<usize>,
        channel: i32,
        origin: Option<Vec3>,
        volume: f32,
        attenuation: f32,
        occlusion_lpf: f32,
        profile: SpatialVoiceProfile,
    },
    /// Stop looping voice(s) matching `(actor_slot, channel)` (or all loops on `actor_slot` if
    /// `channel == CHAN_REPLACE_ACTOR`).
    StopLooping {
        actor_slot: usize,
        channel: i32,
    },
    /// Stop any voice(s) matching `(actor_slot, channel)` (or all voices on `actor_slot` if
    /// `channel == CHAN_REPLACE_ACTOR`).
    StopActorChannel {
        actor_slot: usize,
        channel: i32,
    },
    /// Update live 3D position for all active voices attached to `actor_slot`.
    UpdateActorPosition {
        actor_slot: usize,
        origin: Vec3,
    },
    /// Update live wall low-pass occlusion (`0.0` open .. `1.0` heavily occluded) for `actor_slot`.
    UpdateActorOcclusion {
        actor_slot: usize,
        occlusion: f32,
    },
    /// Configure one of the 4 Q1 BSP leaf ambient sound clips (`0..4`).
    SetLeafAmbientClip {
        slot: usize,
        clip: Option<SharedPcmClip>,
    },
    /// Set target Q1 BSP leaf ambient levels (`[0.0..=1.0]` for water, sky, slime, lava).
    SetLeafAmbientLevels([f32; NUM_LEAF_AMBIENTS]),
    SetListener {
        origin: Vec3,
        axis: Axis,
        underwater: bool,
    },
    SetEnvironment(AcousticEnvironment),
    SetSpatialMode {
        hrtf_enabled: bool,
        reverb_enabled: bool,
    },
    SetMasterVolume(f32),
    ClearVoices,
}

struct ActiveVoice {
    clip: SharedPcmClip,
    pos_frames: f32,
    step_frames: f32,
    actor_slot: Option<usize>,
    channel: i32,
    origin: Option<Vec3>,
    volume: f32,
    attenuation: f32,
    /// Per-voice spatial falloff & panning curve (Q1 / Q2 / Q3 / custom simultaneously).
    profile: SpatialVoiceProfile,
    /// Target low-pass wall occlusion in `[0.0, 1.0]` (`0.0` = clear/open, `1.0` = heavily occluded).
    occlusion_lpf: f32,
    /// Smoothed per-sample occlusion value to prevent clicks when crossing wall edges.
    current_occlusion_lpf: f32,
    looping: bool,
    lp_state: f32,
    lp_state_r: f32,
    /// Short per-voice ITD delay line (max 36 samples @ 48 kHz = 0.75 ms) for binaural HRTF.
    itd_buf: [f32; 40],
    itd_write: usize,
}

struct LeafAmbientChannel {
    clip: Option<SharedPcmClip>,
    pos_frames: f32,
    step_frames: f32,
    current_level: f32,
    target_level: f32,
}

impl LeafAmbientChannel {
    fn new() -> Self {
        Self {
            clip: None,
            pos_frames: 0.0,
            step_frames: 1.0,
            current_level: 0.0,
            target_level: 0.0,
        }
    }
}

struct FastCombF32 {
    buf: Vec<f32>,
    idx: usize,
    store: f32,
    feedback: f32,
    damp: f32,
}

impl FastCombF32 {
    fn new(len: usize, feedback: f32, damp: f32) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            idx: 0,
            store: 0.0,
            feedback,
            damp,
        }
    }

    #[inline(always)]
    fn process(&mut self, input: f32) -> f32 {
        let out = self.buf[self.idx];
        self.store = out * (1.0 - self.damp) + self.store * self.damp;
        self.buf[self.idx] = input + self.store * self.feedback;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }
}

struct FastAllpassF32 {
    buf: Vec<f32>,
    idx: usize,
}

impl FastAllpassF32 {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            idx: 0,
        }
    }

    #[inline(always)]
    fn process(&mut self, input: f32) -> f32 {
        let old = self.buf[self.idx];
        self.buf[self.idx] = input + old * 0.5;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        old - input
    }
}

/// Lightweight zero-allocation `f32` stereo Freeverb/Schroeder EFX reverb with smooth
/// per-sample parameter lerping so room transitions never click.
struct FastStereoReverbF32 {
    combs_l: [FastCombF32; 4],
    combs_r: [FastCombF32; 4],
    allpass_l: [FastAllpassF32; 2],
    allpass_r: [FastAllpassF32; 2],
    wet: f32,
    target_wet: f32,
    feedback: f32,
    target_feedback: f32,
    damp: f32,
    target_damp: f32,
    smooth_coeff: f32,
}

impl FastStereoReverbF32 {
    fn new(sample_rate: u32) -> Self {
        let scale = sample_rate as f32 / 44100.0;
        let scaled = |n: usize| ((n as f32 * scale).round() as usize).max(16);
        let (feedback, damp, wet) = AcousticEnvironment::ClassicDry.reverb_params();
        let smooth_coeff =
            1.0 - (-1.0 / (DEFAULT_REVERB_LERP_TAU_SECONDS * sample_rate as f32)).exp();
        Self {
            combs_l: [
                FastCombF32::new(scaled(1116), feedback, damp),
                FastCombF32::new(scaled(1277), feedback, damp),
                FastCombF32::new(scaled(1422), feedback, damp),
                FastCombF32::new(scaled(1557), feedback, damp),
            ],
            combs_r: [
                FastCombF32::new(scaled(1139), feedback, damp),
                FastCombF32::new(scaled(1300), feedback, damp),
                FastCombF32::new(scaled(1445), feedback, damp),
                FastCombF32::new(scaled(1580), feedback, damp),
            ],
            allpass_l: [
                FastAllpassF32::new(scaled(556)),
                FastAllpassF32::new(scaled(341)),
            ],
            allpass_r: [
                FastAllpassF32::new(scaled(579)),
                FastAllpassF32::new(scaled(364)),
            ],
            wet,
            target_wet: wet,
            feedback,
            target_feedback: feedback,
            damp,
            target_damp: damp,
            smooth_coeff,
        }
    }

    fn set_target_environment(&mut self, env: AcousticEnvironment) {
        let (feedback, damp, wet) = env.reverb_params();
        self.target_feedback = feedback;
        self.target_damp = damp;
        self.target_wet = wet;
    }

    #[inline(always)]
    fn is_active(&self) -> bool {
        self.wet > 0.0001 || self.target_wet > 0.0001
    }

    #[inline(always)]
    fn step_lerp(&mut self) {
        let c = self.smooth_coeff;
        self.wet += (self.target_wet - self.wet) * c;
        if (self.target_wet - self.wet).abs() < 1e-6 {
            self.wet = self.target_wet;
        }
        let fb_changed = (self.target_feedback - self.feedback).abs() > 1e-6;
        let damp_changed = (self.target_damp - self.damp).abs() > 1e-6;
        if fb_changed || damp_changed {
            self.feedback += (self.target_feedback - self.feedback) * c;
            self.damp += (self.target_damp - self.damp) * c;
            for comb in self.combs_l.iter_mut().chain(self.combs_r.iter_mut()) {
                comb.feedback = self.feedback;
                comb.damp = self.damp;
            }
        }
    }

    #[inline(always)]
    fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        self.step_lerp();
        if self.wet <= 0.0001 && self.target_wet <= 0.0001 {
            return (l, r);
        }
        let mono_in = (l + r) * 0.15;
        let mut wl = 0.0f32;
        let mut wr = 0.0f32;
        for c in &mut self.combs_l {
            wl += c.process(mono_in);
        }
        for c in &mut self.combs_r {
            wr += c.process(mono_in);
        }
        for a in &mut self.allpass_l {
            wl = a.process(wl);
        }
        for a in &mut self.allpass_r {
            wr = a.process(wr);
        }
        (l + wl * self.wet, r + wr * self.wet)
    }
}

/// Map normalized low-pass wall occlusion `[0.0, 1.0]` to a 1-pole LPF coefficient `alpha`
/// in `[MIN_OCCLUSION_LP_ALPHA, 1.0]` (`0.0` -> exact `1.0` flat pass-through; `1.0` -> `0.12`).
#[inline(always)]
fn occlusion_lpf_alpha(occlusion_lpf: f32) -> f32 {
    let occ = occlusion_lpf.clamp(0.0, 1.0);
    if occ <= 1e-5 {
        1.0
    } else {
        MIN_OCCLUSION_LP_ALPHA.powf(occ)
    }
}

/// Mild volume attenuation paired with wall LPF occlusion (`0.0` -> `1.0`, `1.0` -> `0.55`).
#[inline(always)]
fn occlusion_gain_multiplier(occlusion_lpf: f32) -> f32 {
    1.0 - 0.45 * occlusion_lpf.clamp(0.0, 1.0)
}

/// Dedicated `f32` real-time stereo audio mixer (48 kHz default, up to 64 active voices +
/// 4 Q1 BSP leaf ambient channels, zero heap allocations during `mix_f32_stereo` / `mix_i16_stereo`).
pub struct RealtimeAudioMixer {
    pub sample_rate: u32,
    voices: Vec<ActiveVoice>,
    leaf_ambients: [LeafAmbientChannel; NUM_LEAF_AMBIENTS],
    listener_origin: Vec3,
    listener_axis: Axis,
    underwater: bool,
    master_volume: f32,
    hrtf_enabled: bool,
    reverb_enabled: bool,
    environment: AcousticEnvironment,
    reverb: FastStereoReverbF32,
    underwater_lp_l: f32,
    underwater_lp_r: f32,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
}

impl RealtimeAudioMixer {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.clamp(11025, 96000);
        Self {
            sample_rate: sr,
            voices: Vec::with_capacity(MAX_ACTIVE_VOICES),
            leaf_ambients: [
                LeafAmbientChannel::new(),
                LeafAmbientChannel::new(),
                LeafAmbientChannel::new(),
                LeafAmbientChannel::new(),
            ],
            listener_origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            listener_axis: Axis {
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
            },
            underwater: false,
            master_volume: 0.7,
            hrtf_enabled: false,
            reverb_enabled: false,
            environment: AcousticEnvironment::ClassicDry,
            reverb: FastStereoReverbF32::new(sr),
            underwater_lp_l: 0.0,
            underwater_lp_r: 0.0,
            scratch_l: vec![0.0; 2048],
            scratch_r: vec![0.0; 2048],
        }
    }

    pub fn active_voice_count(&self) -> usize {
        self.voices.len()
    }

    pub fn environment(&self) -> AcousticEnvironment {
        self.environment
    }

    /// Current smoothly-lerped EFX reverb wet send level.
    pub fn reverb_wet(&self) -> f32 {
        self.reverb.wet
    }

    /// Current smoothly-faded Q1 BSP leaf ambient levels (`[water, sky, slime, lava]`).
    pub fn leaf_ambient_levels(&self) -> [f32; NUM_LEAF_AMBIENTS] {
        [
            self.leaf_ambients[0].current_level,
            self.leaf_ambients[1].current_level,
            self.leaf_ambients[2].current_level,
            self.leaf_ambients[3].current_level,
        ]
    }

    fn sync_reverb_target(&mut self) {
        let target = if self.reverb_enabled {
            if self.underwater {
                AcousticEnvironment::Underwater
            } else {
                self.environment
            }
        } else {
            AcousticEnvironment::ClassicDry
        };
        self.reverb.set_target_environment(target);
    }

    pub fn set_listener(&mut self, origin: Vec3, axis: Axis, underwater: bool) {
        self.listener_origin = origin;
        self.listener_axis = axis;
        self.underwater = underwater;
        self.sync_reverb_target();
    }

    pub fn set_environment(&mut self, env: AcousticEnvironment) {
        self.environment = env;
        self.sync_reverb_target();
    }

    pub fn set_spatial_mode(&mut self, hrtf_enabled: bool, reverb_enabled: bool) {
        self.hrtf_enabled = hrtf_enabled;
        self.reverb_enabled = reverb_enabled;
        self.sync_reverb_target();
    }

    pub fn set_master_volume(&mut self, volume: f32) {
        self.master_volume = volume.clamp(0.0, 1.0);
    }

    pub fn clear_voices(&mut self) {
        self.voices.clear();
    }

    /// Enforce classic Q1/Q2/Q3 channel preemption before inserting a new voice:
    /// - `CHAN_AUTO` (`0`) never preempts.
    /// - `CHAN_REPLACE_ACTOR` (`-1`) replaces all active voices on `actor_slot`.
    /// - Any non-zero channel (`CHAN_WEAPON`, `CHAN_VOICE`, `CHAN_ITEM`, `CHAN_BODY`, etc.)
    ///   replaces any active voice matching `(actor_slot, channel)`.
    fn preempt_channel(&mut self, actor_slot: Option<usize>, channel: i32) {
        if channel == CHAN_AUTO {
            return;
        }
        let mut i = 0;
        while i < self.voices.len() {
            let v = &self.voices[i];
            let matches = v.actor_slot == actor_slot
                && (channel == CHAN_REPLACE_ACTOR || v.channel == channel);
            if matches {
                self.voices.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    fn ensure_voice_capacity(&mut self) {
        if self.voices.len() < MAX_ACTIVE_VOICES {
            return;
        }
        // Prefer evicting the oldest non-looping voice so ambient/mover loops persist.
        if let Some(idx) = self.voices.iter().position(|v| !v.looping) {
            self.voices.remove(idx);
        } else {
            self.voices.remove(0);
        }
    }

    /// Start a voice with full actor tracking, Quake channel preemption, and low-pass occlusion.
    #[allow(clippy::too_many_arguments)]
    pub fn play_voice(
        &mut self,
        clip: SharedPcmClip,
        actor_slot: Option<usize>,
        channel: i32,
        origin: Option<Vec3>,
        volume: f32,
        attenuation: f32,
        occlusion_lpf: f32,
        looping: bool,
    ) {
        self.play_voice_with_profile(
            clip,
            actor_slot,
            channel,
            origin,
            volume,
            attenuation,
            occlusion_lpf,
            looping,
            SpatialVoiceProfile::default(),
        );
    }

    /// Start a voice with an explicit per-voice [`SpatialVoiceProfile`] (so Q1, Q2, and Q3
    /// voices mix simultaneously in the same buffer with exact `qsrc` curves).
    #[allow(clippy::too_many_arguments)]
    pub fn play_voice_with_profile(
        &mut self,
        clip: SharedPcmClip,
        actor_slot: Option<usize>,
        channel: i32,
        origin: Option<Vec3>,
        volume: f32,
        attenuation: f32,
        occlusion_lpf: f32,
        looping: bool,
        profile: SpatialVoiceProfile,
    ) {
        if clip.frame_count() == 0 {
            return;
        }
        self.preempt_channel(actor_slot, channel);
        self.ensure_voice_capacity();
        let step = clip.sample_rate as f32 / self.sample_rate as f32;
        let occ = occlusion_lpf.clamp(0.0, 1.0);
        self.voices.push(ActiveVoice {
            clip,
            pos_frames: 0.0,
            step_frames: step,
            actor_slot,
            channel,
            origin,
            volume: volume.clamp(0.0, 2.0),
            attenuation: attenuation.max(0.0),
            profile,
            occlusion_lpf: occ,
            current_occlusion_lpf: occ,
            looping,
            lp_state: 0.0,
            lp_state_r: 0.0,
            itd_buf: [0.0; 40],
            itd_write: 0,
        });
    }

    /// Start or seamlessly refresh a looping voice (`target_speaker`, Q3 LG hum, mover loops).
    ///
    /// If an active looping voice on `(actor_slot, channel)` is already playing the same
    /// [`SharedPcmClip`] (by `Arc::ptr_eq`), its playback phase and filter state are preserved
    /// in-place while updating `origin`, `volume`, `attenuation`, and `occlusion_lpf` — eliminating
    /// retriggering seams and clicks.
    #[allow(clippy::too_many_arguments)]
    pub fn play_looping(
        &mut self,
        clip: SharedPcmClip,
        actor_slot: Option<usize>,
        channel: i32,
        origin: Option<Vec3>,
        volume: f32,
        attenuation: f32,
        occlusion_lpf: f32,
    ) {
        self.play_looping_with_profile(
            clip,
            actor_slot,
            channel,
            origin,
            volume,
            attenuation,
            occlusion_lpf,
            SpatialVoiceProfile::default(),
        );
    }

    /// Start or seamlessly refresh a looping voice with an explicit [`SpatialVoiceProfile`].
    #[allow(clippy::too_many_arguments)]
    pub fn play_looping_with_profile(
        &mut self,
        clip: SharedPcmClip,
        actor_slot: Option<usize>,
        channel: i32,
        origin: Option<Vec3>,
        volume: f32,
        attenuation: f32,
        occlusion_lpf: f32,
        profile: SpatialVoiceProfile,
    ) {
        if clip.frame_count() == 0 {
            return;
        }
        let vol = volume.clamp(0.0, 2.0);
        let attn = attenuation.max(0.0);
        let occ = occlusion_lpf.clamp(0.0, 1.0);
        if let Some(existing) = self.voices.iter_mut().find(|v| {
            v.looping
                && v.actor_slot == actor_slot
                && v.channel == channel
                && Arc::ptr_eq(&v.clip.samples, &clip.samples)
        }) {
            existing.origin = origin;
            existing.volume = vol;
            existing.attenuation = attn;
            existing.profile = profile;
            existing.occlusion_lpf = occ;
            return;
        }
        self.play_voice_with_profile(
            clip, actor_slot, channel, origin, vol, attn, occ, true, profile,
        );
    }

    /// Stop active looping voice(s) matching `(actor_slot, channel)` (or all looping voices on
    /// `actor_slot` if `channel == CHAN_REPLACE_ACTOR`).
    pub fn stop_looping(&mut self, actor_slot: usize, channel: i32) {
        let mut i = 0;
        while i < self.voices.len() {
            let v = &self.voices[i];
            if v.looping
                && v.actor_slot == Some(actor_slot)
                && (channel == CHAN_REPLACE_ACTOR || v.channel == channel)
            {
                self.voices.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// Stop any active voice (one-shot or looping) matching `(actor_slot, channel)` (or all
    /// voices on `actor_slot` if `channel == CHAN_REPLACE_ACTOR`).
    pub fn stop_actor_channel(&mut self, actor_slot: usize, channel: i32) {
        let mut i = 0;
        while i < self.voices.len() {
            let v = &self.voices[i];
            if v.actor_slot == Some(actor_slot)
                && (channel == CHAN_REPLACE_ACTOR || v.channel == channel)
            {
                self.voices.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// Update live 3D world position for all active voices belonging to `actor_slot`.
    pub fn update_actor_position(&mut self, actor_slot: usize, origin: Vec3) {
        for voice in &mut self.voices {
            if voice.actor_slot == Some(actor_slot) {
                voice.origin = Some(origin);
            }
        }
    }

    /// Update live low-pass wall occlusion (`0.0` = clear/open, `1.0` = heavily occluded)
    /// for all active voices belonging to `actor_slot`.
    pub fn update_actor_occlusion(&mut self, actor_slot: usize, occlusion: f32) {
        let occ = occlusion.clamp(0.0, 1.0);
        for voice in &mut self.voices {
            if voice.actor_slot == Some(actor_slot) {
                voice.occlusion_lpf = occ;
            }
        }
    }

    /// Assign a looping PCM clip to one of the 4 Q1 BSP leaf ambient slots (`0..4`).
    pub fn set_leaf_ambient_clip(&mut self, slot: usize, clip: SharedPcmClip) {
        let Some(ch) = self.leaf_ambients.get_mut(slot) else {
            return;
        };
        if clip.frame_count() == 0 {
            ch.clip = None;
            return;
        }
        let same_clip = ch
            .clip
            .as_ref()
            .is_some_and(|existing| Arc::ptr_eq(&existing.samples, &clip.samples));
        ch.step_frames = clip.sample_rate as f32 / self.sample_rate as f32;
        if !same_clip {
            ch.pos_frames = 0.0;
            ch.clip = Some(clip);
        }
    }

    /// Clear a Q1 BSP leaf ambient slot (`0..4`).
    pub fn clear_leaf_ambient_clip(&mut self, slot: usize) {
        if let Some(ch) = self.leaf_ambients.get_mut(slot) {
            ch.clip = None;
            ch.current_level = 0.0;
            ch.target_level = 0.0;
            ch.pos_frames = 0.0;
        }
    }

    /// Update the 4 Q1 BSP leaf ambient target levels (`[0.0..=1.0]`). Actual channel volumes
    /// fade smoothly during mixing per `WinQuake/snd_dma.c` (`S_UpdateAmbientSounds`).
    pub fn set_leaf_ambient_levels(&mut self, levels: [f32; NUM_LEAF_AMBIENTS]) {
        for (ch, &level) in self.leaf_ambients.iter_mut().zip(levels.iter()) {
            ch.target_level = level.clamp(0.0, 1.0);
        }
    }

    pub fn apply_command(&mut self, cmd: RealtimeAudioCommand) {
        match cmd {
            RealtimeAudioCommand::PlayVoice {
                clip,
                origin,
                volume,
                attenuation,
                occlusion,
                looping,
            } => {
                // Legacy `occlusion` is a transmission gain `(0.05..=1.0]` (`1.0` = open).
                let occ_lpf = (1.0 - occlusion.clamp(0.0, 1.0)).clamp(0.0, 1.0);
                self.play_voice(
                    clip,
                    None,
                    CHAN_AUTO,
                    origin,
                    volume,
                    attenuation,
                    occ_lpf,
                    looping,
                );
            }
            RealtimeAudioCommand::PlayActorVoice {
                clip,
                actor_slot,
                channel,
                origin,
                volume,
                attenuation,
                occlusion_lpf,
                looping,
            } => {
                self.play_voice(
                    clip,
                    actor_slot,
                    channel,
                    origin,
                    volume,
                    attenuation,
                    occlusion_lpf,
                    looping,
                );
            }
            RealtimeAudioCommand::PlayLooping {
                clip,
                actor_slot,
                channel,
                origin,
                volume,
                attenuation,
                occlusion_lpf,
            } => {
                self.play_looping(
                    clip,
                    actor_slot,
                    channel,
                    origin,
                    volume,
                    attenuation,
                    occlusion_lpf,
                );
            }
            RealtimeAudioCommand::PlayProfiledVoice {
                clip,
                actor_slot,
                channel,
                origin,
                volume,
                attenuation,
                occlusion_lpf,
                looping,
                profile,
            } => {
                self.play_voice_with_profile(
                    clip,
                    actor_slot,
                    channel,
                    origin,
                    volume,
                    attenuation,
                    occlusion_lpf,
                    looping,
                    profile,
                );
            }
            RealtimeAudioCommand::PlayProfiledLooping {
                clip,
                actor_slot,
                channel,
                origin,
                volume,
                attenuation,
                occlusion_lpf,
                profile,
            } => {
                self.play_looping_with_profile(
                    clip,
                    actor_slot,
                    channel,
                    origin,
                    volume,
                    attenuation,
                    occlusion_lpf,
                    profile,
                );
            }
            RealtimeAudioCommand::StopLooping {
                actor_slot,
                channel,
            } => {
                self.stop_looping(actor_slot, channel);
            }
            RealtimeAudioCommand::StopActorChannel {
                actor_slot,
                channel,
            } => {
                self.stop_actor_channel(actor_slot, channel);
            }
            RealtimeAudioCommand::UpdateActorPosition { actor_slot, origin } => {
                self.update_actor_position(actor_slot, origin);
            }
            RealtimeAudioCommand::UpdateActorOcclusion {
                actor_slot,
                occlusion,
            } => {
                self.update_actor_occlusion(actor_slot, occlusion);
            }
            RealtimeAudioCommand::SetLeafAmbientClip { slot, clip } => match clip {
                Some(c) => self.set_leaf_ambient_clip(slot, c),
                None => self.clear_leaf_ambient_clip(slot),
            },
            RealtimeAudioCommand::SetLeafAmbientLevels(levels) => {
                self.set_leaf_ambient_levels(levels);
            }
            RealtimeAudioCommand::SetListener {
                origin,
                axis,
                underwater,
            } => {
                self.set_listener(origin, axis, underwater);
            }
            RealtimeAudioCommand::SetEnvironment(env) => {
                self.set_environment(env);
            }
            RealtimeAudioCommand::SetSpatialMode {
                hrtf_enabled,
                reverb_enabled,
            } => {
                self.set_spatial_mode(hrtf_enabled, reverb_enabled);
            }
            RealtimeAudioCommand::SetMasterVolume(v) => {
                self.set_master_volume(v);
            }
            RealtimeAudioCommand::ClearVoices => {
                self.clear_voices();
            }
        }
    }

    /// Drain all pending commands from a lock-free SPSC consumer without blocking.
    pub fn drain_commands(&mut self, rx: &SpscConsumer<RealtimeAudioCommand>) {
        while let Some(cmd) = rx.try_pop() {
            self.apply_command(cmd);
        }
    }

    /// Drain all pending commands from an [`AudioCommandQueue`] without blocking.
    pub fn drain_queue(&mut self, queue: &AudioCommandQueue) {
        while let Some(cmd) = queue.try_pop() {
            self.apply_command(cmd);
        }
    }

    /// Compute `(gain_left, gain_right, itd_delay_l, itd_delay_r, directional_lp_scale)` for a voice
    /// (independent of per-sample wall `occlusion_lpf`, which is applied continuously per frame).
    fn spatialize_params(
        sample_rate: u32,
        listener_origin: Vec3,
        listener_axis: &Axis,
        master_volume: f32,
        hrtf_enabled: bool,
        voice: &ActiveVoice,
    ) -> (f32, f32, usize, usize, f32) {
        let base_gain = voice.volume * master_volume;
        let Some(origin) = voice.origin else {
            return (base_gain, base_gain, 0, 0, 1.0);
        };
        let dx = origin.x - listener_origin.x;
        let dy = origin.y - listener_origin.y;
        let dz = origin.z - listener_origin.z;
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist < 1.0 {
            return (base_gain, base_gain, 0, 0, 1.0);
        }
        let profile = voice.profile;
        if voice.attenuation <= 0.0 {
            // `ATTN_NONE` (0.0): audible at full unattenuated mono regardless of distance.
            return (base_gain, base_gain, 0, 0, 1.0);
        }
        let eff_dist = (dist - profile.full_volume_dist).max(0.0);
        let mult = if (voice.attenuation - 3.0).abs() < 1e-3 {
            voice.attenuation * profile.static_dist_mult
        } else {
            voice.attenuation * profile.dist_mult
        };
        let dist_gain = (1.0 - eff_dist * mult).clamp(0.0, 1.0);
        if dist_gain <= 0.0001 {
            return (0.0, 0.0, 0, 0, 1.0);
        }
        let inv = 1.0 / dist;
        let nx = dx * inv;
        let ny = dy * inv;
        let nz = dz * inv;
        let right =
            -(nx * listener_axis.left.x + ny * listener_axis.left.y + nz * listener_axis.left.z);
        let forward = nx * listener_axis.forward.x
            + ny * listener_axis.forward.y
            + nz * listener_axis.forward.z;
        let up = nx * listener_axis.up.x + ny * listener_axis.up.y + nz * listener_axis.up.z;

        let gain = base_gain * dist_gain;
        let pan = right.clamp(-1.0, 1.0);
        if !hrtf_enabled {
            let gl = gain * ((1.0 - pan) * profile.stereo_pan_scale).clamp(0.0, 1.0);
            let gr = gain * ((1.0 + pan) * profile.stereo_pan_scale).clamp(0.0, 1.0);
            return (gl, gr, 0, 0, 1.0);
        }

        let max_itd_samples = (0.00065 * sample_rate as f32).min(36.0);
        let itd = (pan.abs() * max_itd_samples).round() as usize;
        let (delay_l, delay_r) = if pan >= 0.0 { (itd, 0) } else { (0, itd) };
        let ild_l = ((1.0 - pan) * 0.5).sqrt();
        let ild_r = ((1.0 + pan) * 0.5).sqrt();
        let rear_muffle = if forward < 0.0 {
            1.0 + forward * 0.35
        } else {
            1.0
        };
        let elev_muffle = 1.0 - up.abs() * 0.12;
        let dir_lp = (rear_muffle * elev_muffle).clamp(0.25, 1.0);
        (
            gain * ild_l * 1.2,
            gain * ild_r * 1.2,
            delay_l,
            delay_r,
            dir_lp,
        )
    }

    /// Core zero-allocation `f32` stereo mixing pass into `self.scratch_l[..frames]` and
    /// `self.scratch_r[..frames]`.
    fn mix_into_scratch(&mut self, frames: usize) {
        if self.scratch_l.len() < frames {
            self.scratch_l.resize(frames, 0.0);
            self.scratch_r.resize(frames, 0.0);
        }
        let mix_l = &mut self.scratch_l[..frames];
        let mix_r = &mut self.scratch_r[..frames];
        mix_l.fill(0.0);
        mix_r.fill(0.0);

        let sample_rate = self.sample_rate;
        let listener_origin = self.listener_origin;
        let listener_axis = self.listener_axis.clone();
        let master_volume = self.master_volume;
        let hrtf_enabled = self.hrtf_enabled;
        let occ_slew_step = 1.0 / (OCCLUSION_SLEW_SECONDS * sample_rate as f32);

        let mut i = 0;
        while i < self.voices.len() {
            let (gl_base, gr_base, delay_l, delay_r, dir_lp) = Self::spatialize_params(
                sample_rate,
                listener_origin,
                &listener_axis,
                master_volume,
                hrtf_enabled,
                &self.voices[i],
            );
            let voice = &mut self.voices[i];
            let total = voice.clip.frame_count();
            let total_f = total as f32;
            let loop_start = voice.clip.loop_start.filter(|&ls| ls < total).unwrap_or(0);
            let loop_len = (total - loop_start) as f32;
            let ch = usize::from(voice.clip.channels);
            let samples = &voice.clip.samples;
            let preserve_stereo = ch == 2 && voice.origin.is_none() && delay_l == 0 && delay_r == 0;
            let mut finished = false;

            for f in 0..frames {
                if voice.pos_frames >= total_f {
                    if voice.looping {
                        while voice.pos_frames >= total_f {
                            voice.pos_frames -= loop_len;
                        }
                    } else {
                        finished = true;
                        break;
                    }
                }

                // Slew occlusion_lpf smoothly per sample when updated mid-voice.
                let diff = voice.occlusion_lpf - voice.current_occlusion_lpf;
                if diff.abs() > 1e-6 {
                    if diff > occ_slew_step {
                        voice.current_occlusion_lpf += occ_slew_step;
                    } else if diff < -occ_slew_step {
                        voice.current_occlusion_lpf -= occ_slew_step;
                    } else {
                        voice.current_occlusion_lpf = voice.occlusion_lpf;
                    }
                }

                let occ = voice.current_occlusion_lpf;
                let occ_gain = occlusion_gain_multiplier(occ);
                let lp_alpha =
                    (dir_lp * occlusion_lpf_alpha(occ)).clamp(MIN_OCCLUSION_LP_ALPHA, 1.0);
                let gl = gl_base * occ_gain;
                let gr = gr_base * occ_gain;

                let idx = (voice.pos_frames as usize).min(total - 1);
                let next_idx = if idx + 1 < total {
                    idx + 1
                } else if voice.looping {
                    loop_start
                } else {
                    idx
                };
                let frac = (voice.pos_frames - (idx as f32)).clamp(0.0, 1.0);

                if preserve_stereo {
                    let sl_raw =
                        samples[idx * 2] + (samples[next_idx * 2] - samples[idx * 2]) * frac;
                    let sr_raw = samples[idx * 2 + 1]
                        + (samples[next_idx * 2 + 1] - samples[idx * 2 + 1]) * frac;
                    let (sl, sr) = if lp_alpha < 0.999 {
                        voice.lp_state += (sl_raw - voice.lp_state) * lp_alpha;
                        voice.lp_state_r += (sr_raw - voice.lp_state_r) * lp_alpha;
                        (voice.lp_state, voice.lp_state_r)
                    } else {
                        voice.lp_state = sl_raw;
                        voice.lp_state_r = sr_raw;
                        (sl_raw, sr_raw)
                    };
                    mix_l[f] += sl * gl;
                    mix_r[f] += sr * gr;
                } else {
                    let raw = if ch == 1 {
                        let s0 = samples[idx];
                        let s1 = samples[next_idx];
                        s0 + (s1 - s0) * frac
                    } else {
                        let s0 = 0.5 * (samples[idx * 2] + samples[idx * 2 + 1]);
                        let s1 = 0.5 * (samples[next_idx * 2] + samples[next_idx * 2 + 1]);
                        s0 + (s1 - s0) * frac
                    };
                    let filtered = if lp_alpha < 0.999 {
                        voice.lp_state += (raw - voice.lp_state) * lp_alpha;
                        voice.lp_state
                    } else {
                        // Track raw signal so engaging occlusion later never clicks.
                        voice.lp_state = raw;
                        raw
                    };
                    if delay_l > 0 || delay_r > 0 {
                        let buf_len = voice.itd_buf.len();
                        voice.itd_buf[voice.itd_write] = filtered;
                        let sl = voice.itd_buf[(voice.itd_write + buf_len - delay_l) % buf_len];
                        let sr = voice.itd_buf[(voice.itd_write + buf_len - delay_r) % buf_len];
                        voice.itd_write = (voice.itd_write + 1) % buf_len;
                        mix_l[f] += sl * gl;
                        mix_r[f] += sr * gr;
                    } else {
                        mix_l[f] += filtered * gl;
                        mix_r[f] += filtered * gr;
                    }
                }

                voice.pos_frames += voice.step_frames;
            }

            if finished {
                self.voices.swap_remove(i);
            } else {
                i += 1;
            }
        }

        // Mix the 4 Q1 BSP leaf ambient channels with WinQuake continuous fade.
        let ambient_fade_step = LEAF_AMBIENT_FADE_RATE / sample_rate as f32;
        for ch_amb in &mut self.leaf_ambients {
            let Some(clip) = ch_amb.clip.as_ref() else {
                continue;
            };
            let total = clip.frame_count();
            if total == 0 {
                continue;
            }
            let total_f = total as f32;
            let loop_start = clip.loop_start.filter(|&ls| ls < total).unwrap_or(0);
            let loop_len = (total - loop_start) as f32;
            let ch = usize::from(clip.channels);
            let samples = &clip.samples;

            for f in 0..frames {
                if ch_amb.current_level < ch_amb.target_level {
                    ch_amb.current_level =
                        (ch_amb.current_level + ambient_fade_step).min(ch_amb.target_level);
                } else if ch_amb.current_level > ch_amb.target_level {
                    ch_amb.current_level =
                        (ch_amb.current_level - ambient_fade_step).max(ch_amb.target_level);
                }

                if ch_amb.current_level <= 1e-5 {
                    continue;
                }

                if ch_amb.pos_frames >= total_f {
                    while ch_amb.pos_frames >= total_f {
                        ch_amb.pos_frames -= loop_len;
                    }
                }
                let idx = (ch_amb.pos_frames as usize).min(total - 1);
                let next_idx = if idx + 1 < total { idx + 1 } else { loop_start };
                let frac = (ch_amb.pos_frames - (idx as f32)).clamp(0.0, 1.0);
                let gain = ch_amb.current_level * master_volume;
                if ch == 1 {
                    let s = samples[idx] + (samples[next_idx] - samples[idx]) * frac;
                    let scaled = s * gain;
                    mix_l[f] += scaled;
                    mix_r[f] += scaled;
                } else {
                    let sl = samples[idx * 2] + (samples[next_idx * 2] - samples[idx * 2]) * frac;
                    let sr = samples[idx * 2 + 1]
                        + (samples[next_idx * 2 + 1] - samples[idx * 2 + 1]) * frac;
                    mix_l[f] += sl * gain;
                    mix_r[f] += sr * gain;
                }
                ch_amb.pos_frames += ch_amb.step_frames;
            }
        }

        // Apply smoothly lerped EFX reverb + underwater low-pass in place.
        let run_reverb = self.reverb.is_active();
        for f in 0..frames {
            let (mut l, mut r) = (self.scratch_l[f], self.scratch_r[f]);
            if run_reverb {
                (l, r) = self.reverb.process_stereo(l, r);
            }
            if self.underwater {
                self.underwater_lp_l += (l - self.underwater_lp_l) * 0.14;
                self.underwater_lp_r += (r - self.underwater_lp_r) * 0.14;
                l = self.underwater_lp_l;
                r = self.underwater_lp_r;
            } else {
                self.underwater_lp_l = l;
                self.underwater_lp_r = r;
            }
            self.scratch_l[f] = l.clamp(-1.0, 1.0);
            self.scratch_r[f] = r.clamp(-1.0, 1.0);
        }
    }

    /// Mix `frames` stereo frames into `out_interleaved_f32` (`len >= frames * 2`) using
    /// pre-allocated scratch planes and zero heap allocations (for `frames <= 2048`).
    pub fn mix_f32_stereo(&mut self, frames: usize, out_interleaved_f32: &mut [f32]) {
        if frames == 0 || out_interleaved_f32.len() < frames * 2 {
            return;
        }
        self.mix_into_scratch(frames);
        for f in 0..frames {
            out_interleaved_f32[f * 2] = self.scratch_l[f];
            out_interleaved_f32[f * 2 + 1] = self.scratch_r[f];
        }
    }

    /// Mix `frames` stereo frames into `out_interleaved_i16` (`len >= frames * 2`) using `f32`
    /// SIMD-friendly scratch planes and zero heap allocations (for `frames <= 2048`).
    pub fn mix_i16_stereo(&mut self, frames: usize, out_interleaved_i16: &mut [i16]) {
        if frames == 0 || out_interleaved_i16.len() < frames * 2 {
            return;
        }
        self.mix_into_scratch(frames);
        for f in 0..frames {
            out_interleaved_i16[f * 2] = (self.scratch_l[f] * 32767.0) as i16;
            out_interleaved_i16[f * 2 + 1] = (self.scratch_r[f] * 32767.0) as i16;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn sine_clip(sample_rate: u32, freq_hz: f32, frames: usize, amp: f32) -> SharedPcmClip {
        let samples: Arc<[f32]> = (0..frames)
            .map(|i| (TAU * freq_hz * (i as f32) / (sample_rate as f32)).sin() * amp)
            .collect::<Vec<_>>()
            .into();
        SharedPcmClip::from_arc_f32(samples, sample_rate, 1)
    }

    #[test]
    fn spsc_ring_preserves_fifo_and_bounds() {
        let (tx, rx) = spsc_channel::<u32>(4);
        assert_eq!(tx.capacity(), 4);
        assert!(tx.try_push(10).is_ok());
        assert!(tx.try_push(20).is_ok());
        assert!(tx.try_push(30).is_ok());
        assert!(tx.try_push(40).is_ok());
        assert_eq!(tx.try_push(50), Err(50));
        assert_eq!(rx.try_pop(), Some(10));
        assert_eq!(rx.try_pop(), Some(20));
        assert!(tx.try_push(50).is_ok());
        assert_eq!(rx.try_pop(), Some(30));
        assert_eq!(rx.try_pop(), Some(40));
        assert_eq!(rx.try_pop(), Some(50));
        assert_eq!(rx.try_pop(), None);
    }

    #[test]
    fn zero_alloc_arc_f32_clip_shares_buffer_across_queue() {
        let raw: Arc<[f32]> = Arc::from(vec![0.25f32; 256]);
        let ptr_before = Arc::as_ptr(&raw);
        let clip = SharedPcmClip::from_arc_f32(Arc::clone(&raw), 48_000, 1);
        assert_eq!(Arc::as_ptr(&clip.samples), ptr_before);
        assert_eq!(clip.frame_count(), 256);

        let queue = AudioCommandQueue::new(16);
        assert!(queue
            .try_push(RealtimeAudioCommand::PlayActorVoice {
                clip: clip.clone(),
                actor_slot: Some(7),
                channel: CHAN_WEAPON,
                origin: None,
                volume: 1.0,
                attenuation: 1.0,
                occlusion_lpf: 0.0,
                looping: false,
            })
            .is_ok());
        let Some(RealtimeAudioCommand::PlayActorVoice { clip: popped, .. }) = queue.try_pop()
        else {
            panic!("expected PlayActorVoice from AudioCommandQueue");
        };
        assert_eq!(Arc::as_ptr(&popped.samples), ptr_before);
    }

    #[test]
    fn audio_command_queue_delivers_commands_across_threads() {
        let (tx, rx) = AudioCommandQueue::channel(64);
        let clip = sine_clip(48_000, 440.0, 2400, 0.5);
        let producer_clip = clip.clone();
        let handle = std::thread::spawn(move || {
            tx.try_push(RealtimeAudioCommand::SetMasterVolume(0.8))
                .unwrap();
            tx.try_push(RealtimeAudioCommand::SetEnvironment(
                AcousticEnvironment::StoneHall,
            ))
            .unwrap();
            tx.try_push(RealtimeAudioCommand::PlayActorVoice {
                clip: producer_clip,
                actor_slot: Some(3),
                channel: CHAN_VOICE,
                origin: Some(Vec3 {
                    x: 100.0,
                    y: 0.0,
                    z: 0.0,
                }),
                volume: 1.0,
                attenuation: 1.0,
                occlusion_lpf: 0.0,
                looping: false,
            })
            .unwrap();
            tx.try_push(RealtimeAudioCommand::UpdateActorPosition {
                actor_slot: 3,
                origin: Vec3 {
                    x: 0.0,
                    y: -150.0,
                    z: 0.0,
                },
            })
            .unwrap();
        });
        handle.join().unwrap();

        let mut mixer = RealtimeAudioMixer::new(48_000);
        mixer.drain_commands(&rx);
        assert_eq!(mixer.environment(), AcousticEnvironment::StoneHall);
        assert_eq!(mixer.active_voice_count(), 1);
        let mut out = vec![0.0f32; 512 * 2];
        mixer.mix_f32_stereo(512, &mut out);
        let energy_l: f32 = out.iter().step_by(2).map(|s| s.abs()).sum();
        let energy_r: f32 = out.iter().skip(1).step_by(2).map(|s| s.abs()).sum();
        assert!(
            energy_r > energy_l * 4.0,
            "updated actor origin at -Y (right) must pan to right channel (L={energy_l}, R={energy_r})"
        );
    }

    #[test]
    fn channel_preemption_replaces_same_actor_channel_and_preserves_chan_auto() {
        let mut mixer = RealtimeAudioMixer::new(48_000);
        let clip_a = sine_clip(48_000, 300.0, 4800, 0.4);
        let clip_b = sine_clip(48_000, 600.0, 4800, 0.4);

        // Two CHAN_VOICE sounds on actor 10 -> second replaces first.
        mixer.play_voice(
            clip_a.clone(),
            Some(10),
            CHAN_VOICE,
            None,
            1.0,
            1.0,
            0.0,
            false,
        );
        assert_eq!(mixer.active_voice_count(), 1);
        mixer.play_voice(
            clip_b.clone(),
            Some(10),
            CHAN_VOICE,
            None,
            1.0,
            1.0,
            0.0,
            false,
        );
        assert_eq!(
            mixer.active_voice_count(),
            1,
            "CHAN_VOICE must preempt existing CHAN_VOICE on the same actor"
        );

        // CHAN_WEAPON, CHAN_ITEM, CHAN_BODY on the same actor coexist with CHAN_VOICE.
        mixer.play_voice(
            clip_a.clone(),
            Some(10),
            CHAN_WEAPON,
            None,
            1.0,
            1.0,
            0.0,
            false,
        );
        mixer.play_voice(
            clip_a.clone(),
            Some(10),
            CHAN_ITEM,
            None,
            1.0,
            1.0,
            0.0,
            false,
        );
        mixer.play_voice(
            clip_a.clone(),
            Some(10),
            CHAN_BODY,
            None,
            1.0,
            1.0,
            0.0,
            false,
        );
        assert_eq!(mixer.active_voice_count(), 4);

        // Same channel on a different actor (actor 11) must NOT preempt actor 10.
        mixer.play_voice(
            clip_b.clone(),
            Some(11),
            CHAN_VOICE,
            None,
            1.0,
            1.0,
            0.0,
            false,
        );
        assert_eq!(mixer.active_voice_count(), 5);

        // CHAN_AUTO never preempts, even on the exact same actor.
        mixer.play_voice(
            clip_a.clone(),
            Some(10),
            CHAN_AUTO,
            None,
            1.0,
            1.0,
            0.0,
            false,
        );
        mixer.play_voice(
            clip_b.clone(),
            Some(10),
            CHAN_AUTO,
            None,
            1.0,
            1.0,
            0.0,
            false,
        );
        assert_eq!(
            mixer.active_voice_count(),
            7,
            "CHAN_AUTO voices must coexist without preempting each other"
        );

        // CHAN_REPLACE_ACTOR (-1) preempts all channels on actor 10, leaving actor 11 intact.
        mixer.play_voice(
            clip_b,
            Some(10),
            CHAN_REPLACE_ACTOR,
            None,
            1.0,
            1.0,
            0.0,
            false,
        );
        assert_eq!(
            mixer.active_voice_count(),
            2,
            "CHAN_REPLACE_ACTOR must replace all actor 10 voices while preserving actor 11"
        );
    }

    #[test]
    fn actor_position_tracking_updates_pan_and_distance_gain() {
        for hrtf in [false, true] {
            let mut mixer = RealtimeAudioMixer::new(48_000);
            mixer.set_spatial_mode(hrtf, false);
            let clip = sine_clip(48_000, 440.0, 9600, 0.6);

            // Start actor 42 on the LEFT (+Y).
            mixer.play_voice(
                clip,
                Some(42),
                CHAN_BODY,
                Some(Vec3 {
                    x: 0.0,
                    y: 150.0,
                    z: 0.0,
                }),
                1.0,
                1.0,
                0.0,
                false,
            );
            let mut buf = vec![0.0f32; 480 * 2];
            mixer.mix_f32_stereo(480, &mut buf);
            let left_l: f32 = buf.iter().step_by(2).map(|s| s.abs()).sum();
            let left_r: f32 = buf.iter().skip(1).step_by(2).map(|s| s.abs()).sum();
            assert!(
                left_l > left_r * 2.0,
                "hrtf={hrtf}: actor at +Y must be louder in left ear (L={left_l}, R={left_r})"
            );

            // Move actor 42 to the RIGHT (-Y) while still playing.
            mixer.update_actor_position(
                42,
                Vec3 {
                    x: 0.0,
                    y: -150.0,
                    z: 0.0,
                },
            );
            mixer.mix_f32_stereo(480, &mut buf);
            let right_l: f32 = buf.iter().step_by(2).map(|s| s.abs()).sum();
            let right_r: f32 = buf.iter().skip(1).step_by(2).map(|s| s.abs()).sum();
            assert!(
                right_r > right_l * 2.0,
                "hrtf={hrtf}: moved actor at -Y must pan to right ear (L={right_l}, R={right_r})"
            );

            // Move actor 42 far away (850 units) -> total energy drops dramatically.
            mixer.update_actor_position(
                42,
                Vec3 {
                    x: 0.0,
                    y: -850.0,
                    z: 0.0,
                },
            );
            mixer.mix_f32_stereo(480, &mut buf);
            let far_energy: f32 = buf.iter().map(|s| s.abs()).sum();
            let near_energy = right_l + right_r;
            assert!(
                far_energy < near_energy * 0.35,
                "hrtf={hrtf}: distant actor must attenuate (near={near_energy}, far={far_energy})"
            );
        }
    }

    #[test]
    fn low_pass_occlusion_attenuates_high_frequencies_more_than_low_frequencies() {
        let measure_rms = |freq_hz: f32, occlusion_lpf: f32| -> f32 {
            let mut mixer = RealtimeAudioMixer::new(48_000);
            mixer.set_master_volume(1.0);
            let clip = sine_clip(48_000, freq_hz, 4800, 0.8);
            mixer.play_voice(
                clip,
                Some(5),
                CHAN_VOICE,
                None,
                1.0,
                0.0,
                occlusion_lpf,
                false,
            );
            let mut out = vec![0.0f32; 2400 * 2];
            mixer.mix_f32_stereo(2400, &mut out);
            // Measure steady-state second half on left channel.
            let steady = &out[2400..];
            let sum_sq: f32 = steady.iter().step_by(2).map(|s| s * s).sum();
            (sum_sq / 1200.0).sqrt()
        };

        let lf_open = measure_rms(150.0, 0.0);
        let hf_open = measure_rms(8000.0, 0.0);
        // Classic flat audio when occlusion_lpf == 0.0: HF and LF have matching RMS.
        assert!(
            (hf_open / lf_open - 1.0).abs() < 0.05,
            "open audio must be frequency-flat (lf={lf_open}, hf={hf_open})"
        );

        let lf_occ = measure_rms(150.0, 1.0);
        let hf_occ = measure_rms(8000.0, 1.0);
        let lf_ratio = lf_occ / lf_open;
        let hf_ratio = hf_occ / hf_open;
        assert!(
            hf_ratio < lf_ratio * 0.25,
            "occluded 1-pole LPF must attenuate 8 kHz far more than 150 Hz (lf_ratio={lf_ratio}, hf_ratio={hf_ratio})"
        );

        // Verify live `update_actor_occlusion` muffles an already-playing high-frequency voice.
        let mut live = RealtimeAudioMixer::new(48_000);
        live.set_master_volume(1.0);
        live.play_voice(
            sine_clip(48_000, 8000.0, 9600, 0.8),
            Some(9),
            CHAN_BODY,
            None,
            1.0,
            0.0,
            0.0,
            false,
        );
        let mut open_buf = vec![0.0f32; 1200 * 2];
        live.mix_f32_stereo(1200, &mut open_buf);
        live.update_actor_occlusion(9, 1.0);
        let mut slew_buf = vec![0.0f32; 1200 * 2];
        live.mix_f32_stereo(1200, &mut slew_buf);
        let mut occ_buf = vec![0.0f32; 1200 * 2];
        live.mix_f32_stereo(1200, &mut occ_buf);
        let rms_open: f32 =
            (open_buf.iter().step_by(2).map(|s| s * s).sum::<f32>() / 1200.0).sqrt();
        let rms_occ: f32 = (occ_buf.iter().step_by(2).map(|s| s * s).sum::<f32>() / 1200.0).sqrt();
        assert!(
            rms_occ < rms_open * 0.15,
            "live update_actor_occlusion must muffle HF voice (open={rms_open}, occ={rms_occ})"
        );
    }

    #[test]
    fn seamless_looping_wraps_cleanly_and_stop_looping_removes_voice() {
        let mut mixer = RealtimeAudioMixer::new(48_000);
        mixer.set_master_volume(1.0);
        // Exact integer number of sine periods in 480 frames (100 Hz @ 48 kHz = 480 samples/cycle).
        let clip = sine_clip(48_000, 100.0, 480, 0.5);

        mixer.play_looping(clip.clone(), Some(7), CHAN_WEAPON, None, 1.0, 0.0, 0.0);
        assert_eq!(mixer.active_voice_count(), 1);

        // Mix 1200 frames (2.5 full loops), calling `play_looping` mid-way to verify phase is kept.
        let mut part1 = vec![0.0f32; 600 * 2];
        mixer.mix_f32_stereo(600, &mut part1);
        mixer.play_looping(clip, Some(7), CHAN_WEAPON, None, 1.0, 0.0, 0.0);
        assert_eq!(
            mixer.active_voice_count(),
            1,
            "refreshing same loop must update in place without stacking voices"
        );
        let mut part2 = vec![0.0f32; 600 * 2];
        mixer.mix_f32_stereo(600, &mut part2);

        // Concatenate left channel and check maximum sample-to-sample derivative across loop seams.
        let mut left: Vec<f32> = part1.iter().step_by(2).copied().collect();
        left.extend(part2.iter().step_by(2).copied());
        let expected_max_step = TAU * 100.0 / 48_000.0 * 0.5;
        let max_delta = left
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_delta <= expected_max_step * 1.15,
            "loop wrap & refresh must be seamless (max_delta={max_delta}, expected<={expected_max_step})"
        );

        // Stop looping removes only the matching loop.
        mixer.stop_looping(7, CHAN_WEAPON);
        assert_eq!(mixer.active_voice_count(), 0);
    }

    #[test]
    fn leaf_ambient_channels_mix_and_fade_smoothly() {
        let mut mixer = RealtimeAudioMixer::new(48_000);
        mixer.set_master_volume(1.0);
        let water_clip = SharedPcmClip::from_arc_f32(Arc::from(vec![0.5f32; 256]), 48_000, 1);
        mixer.set_leaf_ambient_clip(0, water_clip);
        mixer.set_leaf_ambient_levels([0.6, 0.0, 0.0, 0.0]);

        let mut ramp_up = vec![0.0f32; 4800 * 2];
        mixer.mix_f32_stereo(4800, &mut ramp_up);
        let first = ramp_up[0];
        let mid = ramp_up[2400 * 2];
        let last = ramp_up[4799 * 2];
        assert!(
            first < mid && mid < last,
            "leaf ambient must fade in monotonically (first={first}, mid={mid}, last={last})"
        );
        assert!(mixer.leaf_ambient_levels()[0] > 0.03);

        // Fade back down to zero when leaving water leaf.
        mixer.set_leaf_ambient_levels([0.0, 0.0, 0.0, 0.0]);
        let mut ramp_down = vec![0.0f32; 4800 * 2];
        mixer.mix_f32_stereo(4800, &mut ramp_down);
        assert!(
            ramp_down[4799 * 2] < last,
            "leaf ambient must fade out smoothly after target drops to 0"
        );
        assert!(
            mixer.leaf_ambient_levels()[0] <= 0.001,
            "leaf ambient should reach 0 after fading down"
        );
    }

    #[test]
    fn reverb_environment_transitions_lerp_smoothly() {
        let mut mixer = RealtimeAudioMixer::new(48_000);
        mixer.set_spatial_mode(false, true);
        mixer.set_environment(AcousticEnvironment::Cavern);

        let mut buf = vec![0.0f32; 480 * 2];
        let mut prev_wet = mixer.reverb_wet();
        assert_eq!(prev_wet, 0.0);
        for _ in 0..8 {
            mixer.mix_f32_stereo(480, &mut buf);
            let wet = mixer.reverb_wet();
            assert!(
                wet > prev_wet && wet - prev_wet < 0.08,
                "reverb wet must ramp smoothly without jumps (prev={prev_wet}, wet={wet})"
            );
            prev_wet = wet;
        }
        assert!(prev_wet > 0.12);

        // Switch back to ClassicDry and verify smooth decay toward 0.0.
        mixer.set_environment(AcousticEnvironment::ClassicDry);
        for _ in 0..8 {
            mixer.mix_f32_stereo(480, &mut buf);
            let wet = mixer.reverb_wet();
            assert!(
                wet < prev_wet,
                "reverb wet must decay smoothly back to ClassicDry (prev={prev_wet}, wet={wet})"
            );
            prev_wet = wet;
        }
    }

    #[test]
    fn hrtf_and_reverb_spatialize_right_ear_louder_and_add_tail() {
        let mut mixer = RealtimeAudioMixer::new(48000);
        mixer.apply_command(RealtimeAudioCommand::SetSpatialMode {
            hrtf_enabled: true,
            reverb_enabled: true,
        });
        mixer.apply_command(RealtimeAudioCommand::SetEnvironment(
            AcousticEnvironment::StoneHall,
        ));
        let pcm: Vec<i16> = (0..480)
            .map(|i| (((i as f32) * 0.15).sin() * 16000.0) as i16)
            .collect();
        let clip = SharedPcmClip::from_i16(48000, 1, &pcm);
        // Listener faces +X, left is +Y, so right is -Y.
        mixer.apply_command(RealtimeAudioCommand::PlayVoice {
            clip,
            origin: Some(Vec3 {
                x: 0.0,
                y: -200.0,
                z: 0.0,
            }),
            volume: 1.0,
            attenuation: 1.0,
            occlusion: 1.0,
            looping: false,
        });
        let mut out = vec![0i16; 2400 * 2];
        mixer.mix_i16_stereo(2400, &mut out);
        let energy_l: i64 = out[..960]
            .iter()
            .step_by(2)
            .map(|&s| i64::from(s).abs())
            .sum();
        let energy_r: i64 = out[..960]
            .iter()
            .skip(1)
            .step_by(2)
            .map(|&s| i64::from(s).abs())
            .sum();
        assert!(
            energy_r > energy_l * 2,
            "right-side sound should be significantly louder in right channel (L={energy_l}, R={energy_r})"
        );
        // Reverb tail should still carry non-zero energy after the 480-sample clip ends
        // and the ~25ms (~1215 sample at 48 kHz) stone-hall comb reflections return.
        let tail_energy: i64 = out[2400..].iter().map(|&s| i64::from(s).abs()).sum();
        assert!(
            tail_energy > 0,
            "stone hall reverb must produce audible tail"
        );
    }

    #[test]
    fn simultaneous_q1_q2_q3_spatial_profiles_match_qsrc_curves() {
        let mut mixer = RealtimeAudioMixer::new(48000);
        mixer.set_master_volume(1.0);
        mixer.set_spatial_mode(false, false);

        // Constant DC clip of +1.0 for exact amplitude assertions.
        let dc = SharedPcmClip::from_arc_f32(Arc::from(vec![1.0f32; 256]), 48000, 1);

        // 1) At distance 1100u straight ahead (+X):
        //    - Q1 (max 1000u): silent (0.0)
        //    - Q3 (80 + 1/0.0008 = 1330u): audible (~(1 - 1020*0.0008)*0.5 = 0.092)
        //    - Q2 (80 + 1/0.0005 = 2080u): louder (~(1 - 1020*0.0005)*0.5 = 0.245)
        let ahead_1100 = Some(Vec3 {
            x: 1100.0,
            y: 0.0,
            z: 0.0,
        });
        let measure = |profile: SpatialVoiceProfile,
                       origin: Option<Vec3>,
                       attn: f32|
         -> (f32, f32) {
            let mut m = RealtimeAudioMixer::new(48000);
            m.set_master_volume(1.0);
            m.set_spatial_mode(false, false);
            m.play_voice_with_profile(dc.clone(), None, 0, origin, 1.0, attn, 0.0, false, profile);
            let mut buf = vec![0.0f32; 16];
            m.mix_f32_stereo(8, &mut buf);
            (buf[0], buf[1])
        };

        let (q1_l, _) = measure(SpatialVoiceProfile::q1(), ahead_1100, 1.0);
        let (q2_l, _) = measure(SpatialVoiceProfile::q2(), ahead_1100, 1.0);
        let (q3_l, _) = measure(SpatialVoiceProfile::q3(), ahead_1100, 1.0);
        assert!(q1_l.abs() < 1e-4, "Q1 must be silent at 1100u, got {q1_l}");
        assert!(
            (q3_l - 0.092).abs() < 0.01,
            "Q3 at 1100u ahead should be ~0.092, got {q3_l}"
        );
        assert!(
            (q2_l - 0.245).abs() < 0.01,
            "Q2 at 1100u ahead should be ~0.245, got {q2_l}"
        );

        // 2) Q2 ATTN_STATIC (3.0) uses 0.001 multiplier (clips at 80 + 333.3 = 413.3u).
        let (q2_static_near, _) = measure(
            SpatialVoiceProfile::q2(),
            Some(Vec3 {
                x: 200.0,
                y: 0.0,
                z: 0.0,
            }),
            3.0,
        );
        let (q2_static_far, _) = measure(
            SpatialVoiceProfile::q2(),
            Some(Vec3 {
                x: 450.0,
                y: 0.0,
                z: 0.0,
            }),
            3.0,
        );
        assert!(q2_static_near > 0.25);
        assert!(q2_static_far.abs() < 1e-4);

        // 3) All 3 profiles mix simultaneously in one mixer buffer without session lock.
        mixer.apply_command(RealtimeAudioCommand::PlayProfiledVoice {
            clip: dc.clone(),
            actor_slot: Some(1),
            channel: 1,
            origin: ahead_1100,
            volume: 1.0,
            attenuation: 1.0,
            occlusion_lpf: 0.0,
            looping: false,
            profile: SpatialVoiceProfile::q1(),
        });
        mixer.apply_command(RealtimeAudioCommand::PlayProfiledVoice {
            clip: dc.clone(),
            actor_slot: Some(2),
            channel: 1,
            origin: ahead_1100,
            volume: 1.0,
            attenuation: 1.0,
            occlusion_lpf: 0.0,
            looping: false,
            profile: SpatialVoiceProfile::q2(),
        });
        mixer.apply_command(RealtimeAudioCommand::PlayProfiledVoice {
            clip: dc,
            actor_slot: Some(3),
            channel: 1,
            origin: ahead_1100,
            volume: 1.0,
            attenuation: 1.0,
            occlusion_lpf: 0.0,
            looping: false,
            profile: SpatialVoiceProfile::q3(),
        });
        let mut mixed = vec![0.0f32; 16];
        mixer.mix_f32_stereo(8, &mut mixed);
        assert!(
            (mixed[0] - (q2_l + q3_l)).abs() < 0.01,
            "simultaneous mix should equal Q1(0)+Q2+Q3, got {}",
            mixed[0]
        );
    }

    #[test]
    fn loop_start_wraps_to_cue_offset_instead_of_zero() {
        let mut raw = vec![0.25f32; 16];
        raw.extend(vec![0.75f32; 16]);
        let clip = SharedPcmClip::from_arc_f32(Arc::from(raw), 48000, 1).with_loop_start(Some(16));
        assert_eq!(clip.loop_start, Some(16));

        let mut mixer = RealtimeAudioMixer::new(48000);
        mixer.set_master_volume(1.0);
        mixer.set_spatial_mode(false, false);
        mixer.play_voice(clip, None, 0, None, 1.0, 0.0, 0.0, true);

        let mut out = vec![0.0f32; 64 * 2];
        mixer.mix_f32_stereo(64, &mut out);
        // First 16 frames play intro (0.25).
        assert!((out[0] - 0.25).abs() < 1e-4);
        assert!((out[15 * 2] - 0.25).abs() < 1e-4);
        // After frame 16, including after wrapping past frame 32, samples stay in loop body (0.75).
        for f in 16..64 {
            assert!(
                (out[f * 2] - 0.75).abs() < 1e-4,
                "frame {f} should be in loop body 0.75, got {}",
                out[f * 2]
            );
        }
    }
}
